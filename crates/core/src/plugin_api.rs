//! The API a version 2 plugin calls through `procraft@1`'s `call(method, args)`, JSON in and JSON
//! out (`docs/plugins/v2.md`, section 5). Methods are only ever added: none is taken away or changes
//! what it does, a reply may gain fields but never loses one, and an argument added is optional.
//! An unknown method answers `unknown_method`, so a plugin can tell what a newer app offers.
//!
//! Each method that changes the artwork begins the message's step ([`HostState::changing`]): what
//! one message changes is one step undo takes back.

mod files;
mod pictures;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Map, Value, json};

use crate::plugin_file::{safe_path, shows_plainly, valid_key};
use crate::plugin_host::{HostShared, HostState, MenuItem, OwnCommand, PluginEvent, ShownPanel};
use crate::plugins::{
    PluginAction, PluginColour, PluginControl, PluginFileKind, PluginPlace, PluginSlider, PluginSwitch,
};
use crate::{CanvasSession, ToolKind};

/// What went wrong with a call: a code a plugin can act on, and words for a person.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ApiError {
    code: &'static str,
    message: String,
}

impl ApiError {
    fn new(code: &'static str, message: impl Into<String>) -> ApiError {
        ApiError { code, message: message.into() }
    }

    pub(crate) fn bad(message: impl Into<String>) -> ApiError {
        ApiError::new("bad_arguments", message)
    }

    pub(crate) fn too_big() -> ApiError {
        ApiError::new("too_big", "the reply is too big")
    }

    fn no_document() -> ApiError {
        ApiError::new("no_document", "no artwork is open")
    }

    fn not_found(what: impl Into<String>) -> ApiError {
        ApiError::new("not_found", what)
    }

    fn refused(what: impl Into<String>) -> ApiError {
        ApiError::new("refused", what)
    }

    fn unsupported(what: impl Into<String>) -> ApiError {
        ApiError::new("unsupported", what)
    }

    pub(crate) fn to_json(&self) -> Value {
        json!({ "error": self.code, "message": self.message })
    }
}

type Answer = Result<Value, ApiError>;

/// What a plugin stores and its settings' values, kept whole in `storage.json` beside its versions,
/// with its settings' rows as it last gave them (`ui.settings`), so its card shows them while it is
/// off and a value set then is kept for it.
#[derive(Debug, Default)]
pub(crate) struct Kept {
    pub settings: Map<String, Value>,
    pub storage: Map<String, Value>,
    pub rows: Vec<Value>,
    /// The menu items it last had once it had started, for its card while it is off.
    pub items: Vec<Value>,
}

/// The most bytes of all a plugin stores.
const MOST_KEPT: usize = 1 << 20;
/// The most bytes of a file a plugin reads or writes through the API, and of a request's body.
const MOST_FILE: usize = 32 << 20;
/// The most files and folders deep a plugin's folder holds, as listed.
const MOST_LISTED: usize = 10_000;
/// The most menu items kept for a plugin's card while it is off.
const MOST_ITEMS: usize = 32;
/// The shortest time a timer waits.
const LEAST_TIMER: Duration = Duration::from_millis(10);

fn storage_path(store: &Path, id: &str) -> PathBuf {
    store.join(id).join(crate::plugin_v2::STORAGE)
}

pub(crate) fn data_folder(store: &Path, id: &str) -> PathBuf {
    store.join(id).join(crate::plugin_v2::DATA)
}

/// `bytes` written to `path` whole: beside it first (a name starting with a dot, which a start
/// clears if it is left), then moved into place.
pub(crate) fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use craft_plugin_host::app::Storage as _;
    AppStorage.write_whole(path, bytes)
}

/// Files the plugin host writes, written as the app writes its own (a full storage noted).
pub(crate) struct AppStorage;

impl craft_plugin_host::app::Storage for AppStorage {
    fn write(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        crate::storage::write(path, bytes)
    }
}

impl Kept {
    /// What plugin `id` kept in `store`; nothing if there is nothing, or it doesn't read.
    pub(crate) fn read(store: Option<&Path>, id: &str) -> Kept {
        let read = store.and_then(|store| crate::plugin_file::read_capped(&storage_path(store, id), MOST_KEPT * 2));
        let value: Value = read.and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or(Value::Null);
        let part = |name: &str| value.get(name).and_then(Value::as_object).cloned().unwrap_or_default();
        let list = |name: &str| value.get(name).and_then(Value::as_array).cloned().unwrap_or_default();
        Kept { settings: part("settings"), storage: part("storage"), rows: list("rows"), items: list("items") }
    }

    fn bytes(&self) -> Vec<u8> {
        let mut all = Map::new();
        all.insert("settings".into(), Value::Object(self.settings.clone()));
        all.insert("storage".into(), Value::Object(self.storage.clone()));
        if !self.rows.is_empty() {
            all.insert("rows".into(), Value::Array(self.rows.clone()));
        }
        if !self.items.is_empty() {
            all.insert("items".into(), Value::Array(self.items.clone()));
        }
        serde_json::to_vec(&Value::Object(all)).unwrap_or_default()
    }

    /// Plugin `id`'s settings as its card shows them, of the rows it last gave, at the values kept.
    pub(crate) fn controls(&self, id: &str) -> Vec<PluginControl> {
        self.rows.iter().filter_map(|row| setting_row(id, row, &self.rows, &self.settings).ok()).collect()
    }

    /// Plugin `id`'s menu items, as it last had them once it had started.
    pub(crate) fn actions(&self, id: &str) -> Vec<PluginAction> {
        let field = |item: &Value, name: &str| item.get(name).and_then(Value::as_str).map(str::to_owned);
        let action = |item: &Value| {
            let short = field(item, "key").filter(|key| valid_key(key))?;
            let label = field(item, "label").filter(|label| !label.is_empty())?;
            let place = PluginPlace::named(&field(item, "place")?)?;
            Some(PluginAction { key: format!("{id}.{short}"), label, place })
        };
        self.items.iter().filter_map(action).collect()
    }

    /// Plugin `id`'s setting `key` set to `value`, as its rows say it goes: the value it is set to;
    /// none if it isn't one of its settings or not of its kind.
    fn set(&mut self, id: &str, key: &str, value: &Value) -> Option<Value> {
        let short = key.strip_prefix(id)?.strip_prefix('.')?;
        let row = self.rows.iter().find(|row| row.get("key").and_then(Value::as_str) == Some(short))?;
        let mut control = setting_control(id, row, &self.settings).ok()?;
        match (&mut control, value) {
            (PluginControl::Switch { control }, Value::Bool(on)) => control.on = *on,
            (PluginControl::Slider { control }, Value::Number(n)) => {
                control.value = control.stepped(n.as_f64().unwrap_or(f64::from(control.value)) as f32);
            }
            _ => return None,
        }
        let set = setting_value(&control);
        self.settings.insert(short.to_owned(), set.clone());
        Some(set)
    }

    /// Kept whole in `store` for `id`; false if it couldn't be.
    pub(crate) fn write(&self, store: Option<&Path>, id: &str) -> bool {
        let Some(store) = store else { return true };
        write_whole(&storage_path(store, id), &self.bytes())
            .map_err(|e| log::warn!("a plugin's storage couldn't be kept: {id}: {e}"))
            .is_ok()
    }
}

// ---- arguments

fn arg<'a>(args: &'a Value, name: &str) -> Option<&'a Value> {
    args.get(name).filter(|v| !v.is_null())
}

fn text<'a>(args: &'a Value, name: &str) -> Result<&'a str, ApiError> {
    arg(args, name).and_then(Value::as_str).ok_or_else(|| ApiError::bad(format!("`{name}` must be text")))
}

fn opt_text<'a>(args: &'a Value, name: &str) -> Result<Option<&'a str>, ApiError> {
    arg(args, name).map(|v| v.as_str().ok_or_else(|| ApiError::bad(format!("`{name}` must be text")))).transpose()
}

fn number(args: &Value, name: &str) -> Result<f64, ApiError> {
    opt_number(args, name)?.ok_or_else(|| ApiError::bad(format!("`{name}` must be a number")))
}

fn opt_number(args: &Value, name: &str) -> Result<Option<f64>, ApiError> {
    arg(args, name)
        .map(|v| {
            v.as_f64().filter(|n| n.is_finite()).ok_or_else(|| ApiError::bad(format!("`{name}` must be a number")))
        })
        .transpose()
}

fn whole(args: &Value, name: &str) -> Result<u64, ApiError> {
    arg(args, name).and_then(Value::as_u64).ok_or_else(|| ApiError::bad(format!("`{name}` must be a whole number")))
}

fn flag(args: &Value, name: &str) -> Result<Option<bool>, ApiError> {
    arg(args, name)
        .map(|v| v.as_bool().ok_or_else(|| ApiError::bad(format!("`{name}` must be true or false"))))
        .transpose()
}

/// Words fit to show: some, at most `most` characters, nothing hidden or reordering.
fn plain(words: &str, most: usize) -> bool {
    !words.trim().is_empty() && shows_plainly(words, most)
}

fn labelled(args: &Value, name: &str, most: usize) -> Result<String, ApiError> {
    let words = text(args, name)?;
    plain(words, most).then(|| words.to_owned()).ok_or_else(|| ApiError::bad(format!("`{name}` isn't plain words")))
}

/// A name a plugin gives one of its own (a command, a menu item, a panel, a setting): lowercase
/// letters, digits, `-` and `_`, starting with a letter, at most 40.
fn own_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= 40
        && bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

// ---- base64, for files and bodies

pub(crate) use craft_plugin_host::text::{base64_decode as unbase64, base64_encode as base64};

// ---- the methods

/// Runs `method` with `args` for the plugin `state` is.
pub(crate) fn call(state: &mut HostState, method: &str, args: Value) -> Answer {
    match method {
        "app.info" => {
            let app = crate::plugin_v2::app();
            Ok(json!({
                "id": app.id,
                "version": crate::plugin_v2::APP_VERSION,
                "api": [crate::plugin_v2::API],
                "platform": std::env::consts::OS,
                "documents": app.documents,
                "document_extensions": crate::folders::BROUGHT_EXTENSIONS,
            }))
        }
        // the interface showing: a host without one of its own (the desktop's, the iPad's) is full
        "app.interface" => Ok(json!(
            state.shared.plugins.upgrade().map_or(crate::plugins::PluginInterface::Full, |p| p.interface()).name()
        )),
        "app.values" => {
            let registry = state.shared.registry();
            let values: Vec<Value> =
                crate::app_values::VALUES.iter().map(|v| v.described(registry.held.get(v.key))).collect();
            Ok(json!(values))
        }
        "app.hold" | "app.release" => app_hold(state, method, &args),
        // the generated methods (they may change with the app), and their list
        "app.api" => Ok(crate::app_api::listing()),
        _ if method.starts_with("app.canvas.") || method.starts_with("app.plugins.") => {
            app_method(state, method, &args)
        }
        "doors.open" | "doors.close" => doors_change(state, method, &args),
        "doors.give" => {
            let data = match opt_text(&args, "data")? {
                Some(data) => Some(unbase64(data).ok_or_else(|| ApiError::bad("`data` is base64"))?),
                None => None,
            };
            if data.as_ref().is_some_and(|data| data.len() > crate::plugin_run::MOST_KEPT) {
                return Err(ApiError::new("too_big", "a plugin gives its doors at most 64 KiB"));
            }
            let plugins = state.shared.plugins.upgrade().ok_or_else(|| ApiError::refused("the app is closing"))?;
            plugins.give_doors(&state.shared, data);
            mark(state);
            Ok(json!({}))
        }
        "shortcuts.list" => {
            let drags = flag(&args, "drags")?.unwrap_or(false);
            let told = crate::keys::shortcuts_listed(crate::keys::DESKTOP, crate::keys::MAC, drags);
            let listed: Vec<Value> = told
                .into_iter()
                .map(|s| json!({ "group": s.group, "does": s.does, "presses": s.presses, "fixed": s.fixed }))
                .collect();
            Ok(Value::Array(listed))
        }
        "doors.list" => {
            let names: Vec<&str> = state.shared.registry().doors.iter().filter_map(|d| d.door_name()).collect();
            Ok(json!(names))
        }
        "commands.list" => commands_list(state),
        "commands.run" => commands_run(state, &args),
        "commands.register" => commands_register(state, &args),
        "commands.wrap" | "commands.replace" | "commands.unwrap" | "commands.pass" | "commands.wrapped" => {
            let plugins = state.shared.plugins.upgrade().ok_or_else(|| ApiError::refused("the app is closing"))?;
            plugins.dispatch_call(&state.shared.id, method, &args).map_err(|e| ApiError::new(e.code, e.message))
        }
        "document.info" => document_info(state),
        "layers.list" => layers_list(state),
        "layers.add" => layers_add(state, &args),
        "layers.delete" => with_layer(state, &args, |s, id| s.delete_layer(id)),
        "layers.duplicate" => {
            let id = whole(&args, "id")?;
            let session = state.changing().ok_or_else(ApiError::no_document)?;
            let copy =
                session.duplicate_layer(id).ok_or_else(|| ApiError::refused("that layer can't be duplicated"))?;
            Ok(json!({ "id": copy }))
        }
        "layers.move" => {
            let to = u32::try_from(whole(&args, "to")?).map_err(|_| ApiError::bad("`to` is too far"))?;
            with_layer(state, &args, |s, id| s.move_layer(id, to))
        }
        "layers.select" => with_layer(state, &args, |s, id| s.select_layer(id)),
        "layers.set" => layers_set(state, &args),
        "layers.mark" => {
            let id = whole(&args, "id")?;
            let owner = marks_owner(state)?;
            let session = state.reading().ok_or_else(ApiError::no_document)?;
            if !session.layers().iter().any(|l| l.id == id) {
                return Err(ApiError::not_found("no such layer"));
            }
            Ok(json!({ "mark": session.layer_mark(&owner, id) }))
        }
        "layers.set_mark" => {
            let mark = arg(&args, "mark")
                .and_then(Value::as_i64)
                .ok_or_else(|| ApiError::bad("`mark` must be a whole number: 0 takes it off"))?;
            let owner = marks_owner(state)?;
            with_layer(state, &args, |s, id| s.set_layer_mark(&owner, id, mark))
        }
        "selection.get" => {
            let session = state.reading().ok_or_else(ApiError::no_document)?;
            let bounds = session.plugin_selection_bounds();
            Ok(json!({ "active": bounds.is_some(), "bounds": bounds }))
        }
        "selection.set_rect" => selection_set_rect(state, &args),
        "selection.clear" => {
            state.changing().ok_or_else(ApiError::no_document)?.select_none();
            Ok(json!({}))
        }
        "selection.invert" => {
            state.changing().ok_or_else(ApiError::no_document)?.select_invert();
            Ok(json!({}))
        }
        "brush.get" => {
            let session = state.reading().ok_or_else(ApiError::no_document)?;
            let (info, brush) = (session.info(), session.current_brush());
            Ok(json!({
                "name": brush.name, "set": brush.set, "index": brush.index,
                "brush": session.plugin_current_brush(), "size": info.size, "opacity": info.opacity, "tool": tool_name(info.tool),
            }))
        }
        "brush.set" => {
            let (size, opacity) = (opt_number(&args, "size")?, opt_number(&args, "opacity")?);
            let session = state.reading().ok_or_else(ApiError::no_document)?;
            if let Some(size) = size {
                session.set_brush_size(size as f32);
            }
            if let Some(opacity) = opacity {
                session.set_brush_opacity(opacity as f32);
            }
            mark(state);
            Ok(json!({}))
        }
        "brushes.recent" => {
            let session = state.reading().ok_or_else(ApiError::no_document)?;
            let brushes: Vec<Value> = session
                .recent_brushes()
                .into_iter()
                .map(|b| {
                    let key = crate::brushes::plugin_brush_key(b.set, b.index);
                    json!({ "brush": key, "name": b.name, "set": b.set, "index": b.index, "pinned": b.pinned })
                })
                .collect();
            Ok(json!({ "brushes": brushes }))
        }
        "brushes.choose" => {
            let key = arg(&args, "brush").and_then(Value::as_i64).ok_or_else(|| {
                ApiError::bad("`brush` is a brush's key, as `brush.get` and `brushes.recent` give it")
            })?;
            let session = state.reading().ok_or_else(ApiError::no_document)?;
            if !session.plugin_choose_brush(key) {
                return Err(ApiError::not_found("there is no such brush in the library now"));
            }
            mark(state);
            Ok(json!({}))
        }
        "brush.data" => {
            let session = state.reading().ok_or_else(ApiError::no_document)?;
            let data = session
                .edited_brush_data(&state.shared.id)
                .ok_or_else(|| ApiError::not_found("the brush isn't one of this plugin's brush engines' brushes"))?;
            Ok(json!({ "data": base64(&data) }))
        }
        "brush.set_data" => {
            let data = unbase64(text(&args, "data")?).ok_or_else(|| ApiError::bad("`data` is base64"))?;
            let session = state.reading().ok_or_else(ApiError::no_document)?;
            if !session.set_edited_brush_data(&state.shared.id, data) {
                return Err(ApiError::not_found("the brush isn't one of this plugin's brush engines' brushes"));
            }
            mark(state);
            Ok(json!({}))
        }
        "colour.get" => {
            let session = state.reading().ok_or_else(ApiError::no_document)?;
            let c = session.color();
            let byte = |i: usize| (c.get(i).copied().unwrap_or(0.0).clamp(0.0, 1.0) * 255.0).round() as u32;
            Ok(json!({ "rgb": (byte(0) << 16) | (byte(1) << 8) | byte(2) }))
        }
        "colour.recent" => {
            let session = state.reading().ok_or_else(ApiError::no_document)?;
            Ok(json!({ "colours": session.plugin_recent_colours() }))
        }
        "colour.set" => {
            let rgb = whole(&args, "rgb")
                .ok()
                .filter(|&rgb| rgb <= 0xFF_FFFF)
                .ok_or_else(|| ApiError::bad("`rgb` is 0xRRGGBB"))?;
            let session = state.reading().ok_or_else(ApiError::no_document)?;
            let part = |shift: u64| ((rgb >> shift) & 0xFF) as f32 / 255.0;
            session.set_color(part(16), part(8), part(0));
            mark(state);
            Ok(json!({}))
        }
        "view.get" => {
            let session = state.reading().ok_or_else(ApiError::no_document)?;
            Ok(json!({ "turn": session.view_turn() }))
        }
        "view.set" => {
            let turn = opt_number(&args, "turn")?;
            let session = state.reading().ok_or_else(ApiError::no_document)?;
            if let Some(turn) = turn.filter(|t| t.is_finite()) {
                session.turn_view_to(turn as f32);
            }
            mark(state);
            Ok(json!({}))
        }
        "view.show" => {
            let rect = pictures::numbers::<4>(&args, "rect")?
                .filter(|[.., w, h]| *w > 0.0 && *h > 0.0)
                .ok_or_else(|| ApiError::bad("`rect` is left, top, width and height, canvas pixels"))?; // i18n: literal
            state.reading().ok_or_else(ApiError::no_document)?.settle_to_show(rect);
            mark(state);
            Ok(json!({}))
        }
        "tool.get" => {
            let session = state.reading().ok_or_else(ApiError::no_document)?;
            Ok(json!({ "tool": tool_name(session.info().tool) }))
        }
        "tool.set" => {
            let tool = text(&args, "tool")?;
            if !matches!(tool, "paint" | "erase" | "smudge") {
                return Err(ApiError::bad("`tool` is paint, erase or smudge"));
            }
            // as the person would choose it, so the interface shows it chosen
            run_app_command(state, &format!("tool.{tool}"), &Value::Null)
        }
        "ui.menu_item" => ui_menu_item(state, &args),
        "ui.remove_menu_item" => {
            let key = format!("{}.{}", state.shared.id, text(&args, "id")?);
            let removed = {
                let mut registry = state.shared.registry();
                let before = registry.menu_items.len();
                registry.menu_items.retain(|m| m.action.key != key);
                registry.menu_items.len() != before
            };
            mark(state);
            Ok(json!({ "removed": removed }))
        }
        "ui.show_panel" => ui_show_panel(state, &args),
        "ui.draw_panel" => ui_draw_panel(state, &args),
        "ui.draw" => ui_draw(state, &args),
        "ui.web_panel" => ui_web_panel(state, &args),
        "ui.web_post" => {
            let post = craft_plugin_host::web::read_post(&args).map_err(|e| ApiError::new(e.code, e.message))?;
            let ready = {
                let mut registry = state.shared.registry();
                let web = registry.web.as_mut().filter(|w| w.asked.id == post.panel);
                let web = web.ok_or_else(|| ApiError::not_found(format!("no web panel `{}` shows", post.panel)))?;
                web.post(post.data)
            };
            if ready {
                // (the interface takes it as it is woken)
                mark(state);
            }
            Ok(json!({}))
        }
        "ui.redraw" => {
            let panel = text(&args, "panel")?;
            let message = {
                let mut registry = state.shared.registry();
                let drawn = registry.drawn.as_mut().filter(|d| d.asked.id == panel);
                drawn.ok_or_else(|| ApiError::not_found(format!("no drawn panel `{panel}` shows")))?.ask()
            };
            if let Some(message) = message {
                state.shared.post(message);
            }
            Ok(json!({}))
        }
        "ui.close_panel" => {
            {
                let mut registry = state.shared.registry();
                registry.panel = None;
                registry.drawn = None;
                registry.web = None;
            }
            if let Some(plugins) = state.shared.plugins.upgrade() {
                plugins.release_panel(&state.shared);
            }
            mark(state);
            Ok(json!({}))
        }
        "ui.translate" => {
            let source = text(&args, "text")?;
            let values = arg(&args, "values")
                .and_then(Value::as_array)
                .ok_or_else(|| ApiError::bad("values must be strings"))?; // i18n: literal
            if source.chars().count() > 400 || values.len() > 16 || values.iter().any(|v| !v.is_string()) {
                return Err(ApiError::bad("the message is too long or has invalid arguments")); // i18n: literal
            }
            let encoded = format!("{}{}", crate::i18n::PLUGIN_TEMPLATE, json!([source, values]));
            Ok(json!({ "text": state.shared.messages.text(encoded), "language": crate::app_language() }))
        }
        "ui.notice" => {
            let words = state.shared.messages.text(labelled(&args, "text", 200)?);
            if let Some(plugins) = state.shared.plugins.upgrade() {
                plugins.say(&words);
            }
            mark(state);
            Ok(json!({}))
        }
        "ui.settings" => ui_settings(state, &args),
        "settings.get" => {
            let mut values = Map::new();
            let card = state.shared.plugins.upgrade().map(|p| p.card_controls(&state.shared.id)).unwrap_or_default();
            let registry = state.shared.registry();
            // (a colour is its sliders)
            let valued = |c: &&PluginControl| !matches!(c, PluginControl::Colour { .. });
            for control in registry.settings.iter().chain(&card).filter(valued) {
                let short = control.key().rsplit('.').next().unwrap_or_default().to_owned();
                values.insert(short, setting_value(control));
            }
            Ok(Value::Object(values))
        }
        "settings.set" => {
            let key = text(&args, "key")?;
            let value = arg(&args, "value").ok_or_else(|| ApiError::bad("`value` is what the control is set to"))?;
            let plugins = state.shared.plugins.upgrade().ok_or_else(|| ApiError::refused("the app is closing"))?;
            let set = plugins.set_own_control(&state.shared, key, value).ok_or_else(|| {
                ApiError::bad(format!("`{key}` is no switch, slider or texture of this plugin's that takes that value"))
            })?;
            mark(state);
            Ok(json!({ "value": set }))
        }
        "events.subscribe" | "events.unsubscribe" => {
            let names =
                arg(&args, "events").and_then(Value::as_array).ok_or_else(|| ApiError::bad("`events` is a list"))?;
            let mut bits = 0;
            for name in names {
                let event = name.as_str().and_then(PluginEvent::named).filter(|e| crate::plugin_host::TOLD.contains(e));
                bits |= event.ok_or_else(|| ApiError::bad(format!("no event {name}")))?.bit();
            }
            let now = state.shared.events();
            state.shared.set_events(if method == "events.subscribe" { now | bits } else { now & !bits });
            if let Some(plugins) = state.shared.plugins.upgrade() {
                plugins.rehook_v2();
            }
            Ok(json!({}))
        }
        "storage.get" => {
            let key = text(&args, "key")?;
            Ok(json!({ "value": state.shared.kept.lock().map(|k| k.storage.get(key).cloned()).ok().flatten() }))
        }
        "storage.set" | "storage.delete" => storage_change(state, method, &args),
        "storage.version_1" => {
            let kept = state.shared.store.as_deref().and_then(|s| crate::plugin_file::read_kept(s, &state.shared.id));
            Ok(json!({ "data": kept.map(|data| base64(&data)) }))
        }
        "storage.keys" => {
            let keys: Vec<String> =
                state.shared.kept.lock().map(|k| k.storage.keys().cloned().collect()).unwrap_or_default();
            Ok(json!(keys))
        }
        "files.read" | "files.write" | "files.list" | "files.rename" if arg(&args, "folder").is_some() => {
            not_counted(state, |state| folder_call(state, method, &args))
        }
        "files.folders" | "files.note" | "files.set_note" => folder_call(state, method, &args),
        "files.copy" => {
            state.before_long_call();
            not_counted(state, |state| folder_call(state, method, &args))
        }
        "gallery.list" => not_counted(state, |state| documents_call(state, method, &args)),
        "document.export" | "gallery.import" => {
            state.before_long_call();
            not_counted(state, |state| documents_call(state, method, &args))
        }
        "files.read" => {
            let path = data_path(state, &args)?;
            let bytes =
                crate::plugin_file::read_capped(&path, MOST_FILE).ok_or_else(|| ApiError::not_found("no such file"))?;
            Ok(json!({ "data": base64(&bytes) }))
        }
        "files.write" => {
            let path = data_path(state, &args)?;
            let data = unbase64(text(&args, "data")?).ok_or_else(|| ApiError::bad("`data` is base64"))?;
            if data.len() > MOST_FILE {
                return Err(ApiError::new("too_big", "the file is too big"));
            }
            write_whole(&path, &data).map_err(|e| ApiError::refused(format!("it couldn't be written: {e}")))?;
            Ok(json!({}))
        }
        "files.delete" => {
            let path = data_path(state, &args)?;
            let gone = std::fs::remove_file(&path).or_else(|_| std::fs::remove_dir_all(&path)).is_ok();
            Ok(json!({ "deleted": gone }))
        }
        "files.list" => files_list(state, &args),
        "assets.read" => {
            let path = text(&args, "path")?;
            let store = state.shared.store.clone().ok_or_else(|| ApiError::unsupported("no plugin folder"))?;
            let bytes = crate::plugin_v2::read_asset(&store, &state.shared.id, &state.shared.version, path)
                .ok_or_else(|| ApiError::not_found("no such asset"))?;
            Ok(json!({ "data": base64(&bytes) }))
        }
        "files.pick" => files::pick(state, &args),
        "files.save" => files::save(state, &args),
        "files.zip" | "files.unzip" => {
            state.before_long_call();
            not_counted(state, |state| files::packed(state, method, &args))
        }
        "files.pick_folder" => {
            let platform = state.shared.plugins.upgrade().and_then(|p| p.platform());
            let platform = platform.map(crate::plugins::HostPlatform);
            let platform = platform.as_ref().map(|p| p as &dyn craft_plugin_host::app::PluginPlatform);
            let request = state.shared.number();
            craft_plugin_host::folders::pick_folder(platform, &state.shared.id, request)
                .map_err(|e| ApiError::new(e.code, e.message))
        }
        "timers.after" | "timers.every" => {
            let ms = number(&args, "ms")?;
            let wait = Duration::from_secs_f64((ms / 1000.0).clamp(0.0, 86_400.0));
            // (a test's app may run plugins' timers sooner)
            #[cfg(test)]
            let wait = state.shared.plugins.upgrade().map_or(wait, |p| wait.mul_f64(p.timer_scale()));
            let wait = wait.max(LEAST_TIMER);
            let every = (method == "timers.every").then_some(wait);
            Ok(json!({ "timer": state.shared.set_timer(wait, every) }))
        }
        "timers.cancel" => Ok(json!({ "cancelled": state.shared.cancel_timer(whole(&args, "timer")?) })),
        "http.request" => http_request(state, &args),
        "jobs.start" | "jobs.cancel" | "jobs.list" => {
            crate::plugin_work::jobs_call(state, method, &args).map_err(|(code, why)| ApiError::new(code, why))
        }
        _ if method.starts_with("pictures.") => pictures::call(state, method, &args),
        "gpu.compute" => crate::plugin_work::compute(state, &args).map_err(|(code, why)| ApiError::new(code, why)),
        _ => Err(ApiError::new("unknown_method", format!("this app has no method `{method}`"))),
    }
}

/// A value of the app's own feature held (`app.hold { key, value }`) or let go (`app.release { key }`):
/// it lasts while the plugin runs, the app's usual coming back as it stops.
fn app_hold(state: &HostState, method: &str, args: &Value) -> Answer {
    let key = text(args, "key")?;
    let feature = crate::app_values::named(key).ok_or_else(|| ApiError::not_found(format!("no value `{key}`")))?;
    if method == "app.hold" && feature.kind == crate::app_values::Kind::Picture {
        let plugins = state.shared.plugins.upgrade().ok_or_else(|| ApiError::refused("the app is closing"))?;
        let control = arg(args, "value").and_then(Value::as_str).unwrap_or_default();
        if !plugins.card_controls(&state.shared.id).iter().any(|c| takes_pictures(c, control)) {
            return Err(ApiError::bad(format!(
                "`value` is the key of a `file` control on the plugin's card that takes pictures, and `{control}` is none"
            )));
        }
    }
    let changed = {
        let mut registry = state.shared.registry();
        if method == "app.hold" {
            let value = arg(args, "value")
                .and_then(|v| feature.take(v))
                .ok_or_else(|| ApiError::bad(format!("`value` isn't one `{key}` takes: see app.values")))?;
            registry.held.insert(key.to_owned(), value.clone()) != Some(value)
        } else {
            registry.held.remove(key).is_some()
        }
    };
    if changed && let Some(plugins) = state.shared.plugins.upgrade() {
        plugins.held_changed();
    }
    mark(state);
    Ok(json!({}))
}

/// Whether `control` is the `file` control a plugin knows as `key`, one of pictures.
fn takes_pictures(control: &PluginControl, key: &str) -> bool {
    let picks = matches!(control, PluginControl::File { control } if control.accepts == PluginFileKind::Picture);
    picks && crate::plugins::short_key(control.key()) == key
}

/// The id the marks this plugin keeps with layers go by.
fn marks_owner(state: &HostState) -> Result<String, ApiError> {
    let plugins = state.shared.plugins.upgrade().ok_or_else(|| ApiError::refused("the app is closing"))?;
    Ok(plugins.marks_id(&state.shared.id))
}

/// One of the generated methods (`app.canvas.<method>` on the artwork open, as one step of its
/// history, or `app.plugins.<method>`): its answer, or why it has none.
fn app_method(state: &mut HostState, method: &str, args: &Value) -> Answer {
    let unknown = || ApiError::new("unknown_method", format!("this app has no method `{method}`"));
    let answered = if let Some(name) = method.strip_prefix("app.canvas.") {
        let session = state.changing().ok_or_else(ApiError::no_document)?;
        crate::app_api::call_canvas(&session, name, args).ok_or_else(unknown)?
    } else {
        let name = method.strip_prefix("app.plugins.").ok_or_else(unknown)?;
        let plugins = state.shared.plugins.upgrade().ok_or_else(|| ApiError::refused("the app is ending"))?;
        crate::app_api::call_plugins(&plugins, name, args).ok_or_else(unknown)?
    };
    mark(state);
    answered.map_err(ApiError::bad)
}

/// A door opened (`doors.open { door }`) or closed (`doors.close { door }`): the copy of the plugin's
/// code its doors go through started again on those open, told its settings.
fn doors_change(state: &HostState, method: &str, args: &Value) -> Answer {
    let name = text(args, "door")?;
    let door =
        crate::plugin_run::Hook::door_named(name).ok_or_else(|| ApiError::not_found(format!("no door `{name}`")))?;
    let plugins = state.shared.plugins.upgrade().ok_or_else(|| ApiError::refused("the app is closing"))?;
    let doors = {
        let registry = state.shared.registry();
        let mut doors = registry.doors.clone();
        if method == "doors.open" {
            if doors.contains(&door) {
                return Ok(json!({}));
            }
            doors.push(door);
        } else {
            if !doors.contains(&door) {
                return Ok(json!({}));
            }
            doors.retain(|d| *d != door);
        }
        doors
    };
    plugins.open_doors(&state.shared, doors).map_err(ApiError::refused)?;
    mark(state);
    Ok(json!({}))
}

/// Something the interface shows changed: it is woken once the message is done.
fn mark(state: &HostState) {
    state.shared.mark_dirty();
}

pub(crate) fn tool_name(tool: ToolKind) -> &'static str {
    match tool {
        ToolKind::Paint => "paint",
        ToolKind::Erase => "erase",
        ToolKind::Smudge => "smudge",
    }
}

fn commands_list(state: &HostState) -> Answer {
    let listed = state.shared.plugins.upgrade().map(|p| p.commands()).unwrap_or_default();
    let listed: Vec<Value> = listed
        .into_iter()
        .map(|c| json!({ "name": c.name, "label": c.label, "group": c.group, "args": c.args }))
        .collect();
    Ok(Value::Array(listed))
}

/// Where a canvas point (`x`, `y`) shows in the window, if it does.
type WindowPoint = Box<dyn Fn(f32, f32) -> Option<(f32, f32)>>;

/// The window point where canvas point (`x`, `y`) shows in `session`, and the window's middle.
fn window_of(session: Option<&Arc<CanvasSession>>) -> (WindowPoint, (f32, f32)) {
    let Some(session) = session else { return (Box::new(|_, _| None), (0.0, 0.0)) };
    let st = session.shared.lock();
    let (w, h) = st.window_size;
    let view = st.view;
    let at = move |x: f32, y: f32| {
        let p = view?.to_screen().apply(procraft_engine::geom::Vec2::new(x, y));
        p.is_finite().then_some((p.x, p.y))
    };
    (Box::new(at), (w as f32 / 2.0, h as f32 / 2.0))
}

fn run_app_command(state: &HostState, name: &str, args: &Value) -> Answer {
    let session = state.reading();
    let (at, middle) = window_of(session.as_ref());
    let command = crate::commands::resolve(name, args, &at, middle).map_err(|why| match why {
        crate::commands::CommandRefused::Unknown => ApiError::not_found(format!("no command `{name}`")),
        crate::commands::CommandRefused::BadArguments => {
            ApiError::bad(format!("`{name}` was given arguments it can't take"))
        }
    })?;
    let plugins = state.shared.plugins.upgrade().ok_or_else(|| ApiError::refused("the app is closing"))?;
    plugins.queue_command(command);
    mark(state);
    Ok(json!({ "queued": true }))
}

fn commands_run(state: &HostState, args: &Value) -> Answer {
    let name = text(args, "name")?;
    let given = arg(args, "args").cloned().unwrap_or(Value::Null);
    if name.contains(':') {
        let plugins = state.shared.plugins.upgrade().ok_or_else(|| ApiError::refused("the app is closing"))?;
        return if plugins.run_plugin_command(name, given) {
            Ok(json!({ "queued": true }))
        } else {
            Err(ApiError::not_found(format!("no plugin that's on has the command `{name}`")))
        };
    }
    run_app_command(state, name, &given)
}

fn commands_register(state: &HostState, args: &Value) -> Answer {
    let name = text(args, "name")?;
    if !own_name(name) {
        return Err(ApiError::bad("a command's name is lowercase letters, digits, - and _"));
    }
    let label = state.shared.messages.text(labelled(args, "label", 60)?);
    let group = match opt_text(args, "group")? {
        Some(group) if plain(group, 40) => state.shared.messages.text(group.to_owned()),
        Some(_) => return Err(ApiError::bad("`group` isn't plain words")),
        None => crate::tr("Plugins").to_owned(),
    };
    let full = format!("{}:{name}", state.shared.id);
    {
        let mut registry = state.shared.registry();
        registry.commands.retain(|c| c.name != full);
        registry.commands.push(OwnCommand { name: full.clone(), label, group });
    }
    mark(state);
    Ok(json!({ "name": full }))
}

fn document_info(state: &HostState) -> Answer {
    let Some(session) = state.reading() else { return Ok(json!({ "open": false })) };
    let info = session.info();
    Ok(json!({ "open": true, "width": info.width, "height": info.height, "dpi": info.dpi, "revision": info.revision }))
}

fn layers_list(state: &HostState) -> Answer {
    let session = state.reading().ok_or_else(ApiError::no_document)?;
    let layers: Vec<Value> = session
        .layers()
        .into_iter()
        .map(|l| {
            let kind = match l.kind {
                crate::layers::LayerType::Paint if l.text => "text",
                crate::layers::LayerType::Paint if l.plugin_kind.is_some() => "plugin",
                crate::layers::LayerType::Paint => "paint",
                crate::layers::LayerType::Group => "group",
                crate::layers::LayerType::Mask => "mask",
            };
            json!({
                "id": l.id, "name": l.name, "kind": kind, "visible": l.visible, "opacity": l.opacity,
                "blend": l.blend, "alpha_lock": l.alpha_lock, "clipped": l.clipped, "locked": l.locked,
                "current": l.current, "parent": l.parent, "depth": l.depth, "reference": l.reference,
            })
        })
        .collect();
    Ok(Value::Array(layers))
}

fn layer_name(args: &Value) -> Result<Option<String>, ApiError> {
    match opt_text(args, "name")? {
        Some(name) if plain(name, 200) => Ok(Some(name.to_owned())),
        Some(_) => Err(ApiError::bad("`name` isn't plain words")),
        None => Ok(None),
    }
}

fn layers_add(state: &mut HostState, args: &Value) -> Answer {
    let name = layer_name(args)?;
    let session = state.changing().ok_or_else(ApiError::no_document)?;
    let id = session.add_layer_quietly();
    if id == 0 {
        return Err(ApiError::refused("there's no room for another layer"));
    }
    if let Some(name) = name {
        session.rename_layer(id, name);
    }
    Ok(json!({ "id": id }))
}

/// `change` made to layer `args.id`: an answer of whether it did.
fn with_layer(state: &mut HostState, args: &Value, change: impl FnOnce(&CanvasSession, u64) -> bool) -> Answer {
    let id = whole(args, "id")?;
    let session = state.changing().ok_or_else(ApiError::no_document)?;
    if !session.layers().iter().any(|l| l.id == id) {
        return Err(ApiError::not_found("no such layer"));
    }
    Ok(json!({ "done": change(&session, id) }))
}

fn layers_set(state: &mut HostState, args: &Value) -> Answer {
    let id = whole(args, "id")?;
    let name = layer_name(args)?;
    let opacity = opt_number(args, "opacity")?;
    let blend = arg(args, "blend")
        .map(|b| {
            b.as_u64()
                .and_then(|b| u32::try_from(b).ok())
                .ok_or_else(|| ApiError::bad("`blend` is a blend mode's number"))
        })
        .transpose()?;
    let (visible, alpha_lock, clipped, locked) =
        (flag(args, "visible")?, flag(args, "alpha_lock")?, flag(args, "clipped")?, flag(args, "locked")?);
    let session = state.changing().ok_or_else(ApiError::no_document)?;
    if !session.layers().iter().any(|l| l.id == id) {
        return Err(ApiError::not_found("no such layer"));
    }
    if let Some(name) = name {
        session.rename_layer(id, name);
    }
    if let Some(opacity) = opacity {
        session.set_layer_opacity(id, opacity.clamp(0.0, 1.0) as f32, true);
    }
    if let Some(blend) = blend {
        session.set_layer_blend(id, blend);
    }
    if let Some(on) = visible {
        session.set_layer_visible(id, on);
    }
    if let Some(on) = alpha_lock {
        session.set_layer_alpha_lock(id, on);
    }
    if let Some(on) = clipped {
        session.set_layer_clipped(id, on);
    }
    if let Some(on) = locked {
        session.set_layer_locked(id, on);
    }
    Ok(json!({}))
}

fn selection_set_rect(state: &mut HostState, args: &Value) -> Answer {
    use procraft_engine::geom::Vec2;
    use procraft_engine::selection::Mask;
    let (x, y, w, h) = (number(args, "x")?, number(args, "y")?, number(args, "w")?, number(args, "h")?);
    if w <= 0.0 || h <= 0.0 {
        return Err(ApiError::bad("a rectangle has a width and a height"));
    }
    let ellipse = flag(args, "ellipse")?.unwrap_or(false);
    let session = state.changing().ok_or_else(ApiError::no_document)?;
    let info = session.info();
    let (x, y, w, h) = (x as f32, y as f32, w as f32, h as f32);
    let mask = if ellipse {
        let (cx, cy, rx, ry) = (x + w / 2.0, y + h / 2.0, w / 2.0, h / 2.0);
        let points: Vec<Vec2> = (0..256)
            .map(|i| {
                let t = i as f32 / 256.0 * std::f32::consts::TAU;
                Vec2::new(cx + rx * t.cos(), cy + ry * t.sin())
            })
            .collect();
        Mask::polygon(info.width, info.height, &points)
    } else {
        Mask::rect(info.width, info.height, Vec2::new(x, y), Vec2::new(x + w, y + h))
    };
    session.plugin_set_selection(Some(mask));
    Ok(json!({}))
}

fn ui_menu_item(state: &HostState, args: &Value) -> Answer {
    let id = text(args, "id")?;
    if !valid_key(id) {
        return Err(ApiError::bad("a menu item's id is lowercase letters, digits and _"));
    }
    let label = state.shared.messages.text(labelled(args, "label", 40)?);
    let command = text(args, "command")?;
    if command.is_empty() || command.len() > 200 {
        return Err(ApiError::bad("`command` names a command"));
    }
    let place = match opt_text(args, "place")? {
        None => PluginPlace::Card,
        Some(name) => PluginPlace::named(name).ok_or_else(|| ApiError::bad(format!("no place `{name}`")))?,
    };
    let key = format!("{}.{id}", state.shared.id);
    // its own command by its name alone, or anyone's by its whole name
    let command = if command.contains(':') || crate::commands::is_app_command(command) {
        command.to_owned()
    } else {
        format!("{}:{command}", state.shared.id)
    };
    {
        let mut registry = state.shared.registry();
        let item = MenuItem { action: PluginAction { key: key.clone(), label, place }, command };
        match registry.menu_items.iter_mut().find(|m| m.action.key == key) {
            Some(was) => *was = item,
            None => registry.menu_items.push(item),
        }
    }
    mark(state);
    Ok(json!({ "key": key }))
}

fn ui_show_panel(state: &HostState, args: &Value) -> Answer {
    let id = text(args, "id")?;
    if !own_name(id) {
        return Err(ApiError::bad("a panel's id is lowercase letters, digits, - and _"));
    }
    let title = text(args, "title")?;
    let rows = arg(args, "rows").and_then(Value::as_array).ok_or_else(|| ApiError::bad("`rows` is a list"))?;
    let ring = flag(args, "ring")?.unwrap_or(false);
    // it asks for the next key pressed, with `key_drags` modifier keys alone counting as one
    let drags = flag(args, "key_drags")?.unwrap_or(false);
    let key_press = flag(args, "key_press")?.unwrap_or(false);
    // shown again only if the person hasn't closed it meanwhile
    let closed = || state.shared.registry().panel.as_ref().is_none_or(|p| p.id != id);
    if flag(args, "if_open")?.unwrap_or(false) && closed() {
        return Ok(json!({ "shown": false }));
    }
    let card = state.shared.plugins.upgrade().map(|p| p.card_controls(&state.shared.id)).unwrap_or_default();
    // each row's key kept here, the rest drawn as version 1's panels are
    let mut keys = Vec::with_capacity(rows.len());
    let mut plain_rows = Vec::with_capacity(rows.len());
    for row in rows {
        let mut row = row.as_object().cloned().ok_or_else(|| ApiError::bad("a row is an object"))?;
        // (a `control` row's key is the control it shows: nothing is told of it but its setting)
        let own = row.get("type").and_then(Value::as_str) == Some("control");
        let key = match if own { None } else { row.remove("key") } {
            None | Some(Value::Null) => None,
            Some(Value::String(key)) if own_name(&key) => Some(key),
            Some(_) => return Err(ApiError::bad("a row's key is lowercase letters, digits, - and _")),
        };
        keys.push(key);
        plain_rows.push(Value::Object(row));
    }
    let described = json!({ "title": title, "rows": plain_rows, "ring": ring, "key_press": key_press }).to_string();
    let session = state.reading();
    let brush = |key: i64| session.as_ref().and_then(|s| s.plugin_brush(key));
    // (a texture's alone: what the interfaces draw in a panel as a card does)
    let control = |key: &str| {
        let textures = card.iter().filter(|c| matches!(c, PluginControl::Texture { .. })).map(PluginControl::key);
        textures.into_iter().find(|kept| crate::plugins::short_key(kept) == key).map(str::to_owned)
    };
    let mut shows = crate::plugin_panel::read_panel_with(&described, &brush, &control)
        .ok_or_else(|| ApiError::bad("the panel doesn't hold up: see the rows a panel may have"))?;
    shows.localize(&state.shared.messages);
    {
        let mut registry = state.shared.registry();
        shows.at = if ring { registry.at } else { None };
        // (closed while it was read: it stays closed)
        if flag(args, "if_open")?.unwrap_or(false) && registry.panel.as_ref().is_none_or(|p| p.id != id) {
            return Ok(json!({ "shown": false }));
        }
        registry.panel = Some(ShownPanel { id: id.to_owned(), keys, shows, drags });
        registry.drawn = None;
        registry.web = None;
    }
    if let Some(plugins) = state.shared.plugins.upgrade() {
        plugins.claim_panel(&state.shared);
    }
    mark(state);
    Ok(json!({ "shown": true }))
}

/// `ui.draw_panel { id, title?, size }`: a panel it draws itself shown (in place of any panel it
/// showed), asked for its picture with a `draw` message. Shown again with the same id, it keeps
/// its picture until it draws anew.
fn ui_draw_panel(state: &HostState, args: &Value) -> Answer {
    let mut asked = craft_plugin_host::draw::read_panel(args).map_err(|e| ApiError::new(e.code, e.message))?;
    asked.title = asked.title.map(|title| state.shared.messages.text(title));
    let message = {
        let mut registry = state.shared.registry();
        registry.panel = None;
        registry.web = None;
        let drawn = match registry.drawn.take() {
            Some(mut was) if was.asked.id == asked.id => {
                (was.width, was.height) = (asked.width, asked.height);
                was.asked = asked;
                was
            }
            _ => crate::plugin_host::DrawnState::new(asked),
        };
        registry.drawn.insert(drawn).ask()
    };
    if let Some(message) = message {
        state.shared.post(message);
    }
    if let Some(plugins) = state.shared.plugins.upgrade() {
        plugins.claim_panel(&state.shared);
    }
    mark(state);
    Ok(json!({ "shown": true }))
}

/// `ui.web_panel { id, title?, html, size }`: a panel of its own page shown in the platform's web
/// view (in place of any panel it showed), the page a file in its assets. Shown again with the same
/// id, its page keeps what it was posted.
fn ui_web_panel(state: &HostState, args: &Value) -> Answer {
    let mut asked = craft_plugin_host::web::read_panel(args).map_err(|e| ApiError::new(e.code, e.message))?;
    asked.title = asked.title.map(|title| state.shared.messages.text(title));
    let shared = &state.shared;
    let store = shared.store.as_deref().ok_or_else(|| ApiError::unsupported("no plugin folder"))?;
    if crate::plugin_v2::read_asset(store, &shared.id, &shared.version, &asked.html).is_none() {
        return Err(ApiError::not_found(format!("its assets hold no page `{}`", asked.html)));
    }
    {
        let mut registry = shared.registry();
        registry.panel = None;
        registry.drawn = None;
        match registry.web.as_mut() {
            Some(was) if was.asked.id == asked.id => was.asked = asked,
            _ => registry.web = Some(crate::plugin_host::WebState::new(asked)),
        }
    }
    if let Some(plugins) = shared.plugins.upgrade() {
        plugins.claim_panel(shared);
    }
    mark(state);
    Ok(json!({ "shown": true }))
}

/// `ui.draw { panel, ops }`, on a `draw` message for that panel: its picture, shown once it holds
/// up (else the last good one stays, and the error says what doesn't). One answers each `draw`.
fn ui_draw(state: &HostState, args: &Value) -> Answer {
    let panel = text(args, "panel")?;
    let (next, problem) = {
        let mut registry = state.shared.registry();
        let drawn = registry.drawn.as_mut().filter(|d| d.asked.id == panel);
        let drawn = drawn.ok_or_else(|| ApiError::not_found(format!("no drawn panel `{panel}` shows")))?;
        if !drawn.on_draw || drawn.drew {
            return Err(ApiError::bad("`ui.draw` answers a `draw` message for its panel, once"));
        }
        drawn.drew = true;
        let next = drawn.drawing.answered(Some(args)).then(|| drawn.message());
        (next, drawn.drawing.problem().is_some())
    };
    if let Some(next) = next {
        state.shared.post(next);
    }
    if problem {
        // (read again for its error: only when it doesn't hold up)
        if let Err(e) = craft_plugin_host::draw::read(args) {
            return Err(ApiError::new(e.code, e.message));
        }
    }
    mark(state);
    Ok(json!({}))
}

/// A setting's value as a plugin is told it: a switch true or false, a slider its number.
pub(crate) fn setting_value(control: &PluginControl) -> Value {
    match control {
        PluginControl::Switch { control } => json!(control.on),
        PluginControl::Slider { control } => json!(control.value),
        // (a folder: whether one is chosen; the plugin reaches it through `files.*` by its key)
        PluginControl::Folder { control } => json!(control.location.is_some()),
        // (a file: whether one is picked; the copy behind its doors is handed it)
        PluginControl::File { control } => json!(control.chosen.is_some()),
        PluginControl::Texture { control } => json!(control.value),
        // (a colour is its sliders, told each by itself)
        PluginControl::Colour { .. } => Value::Null,
    }
}

fn ui_settings(state: &HostState, args: &Value) -> Answer {
    let rows = arg(args, "rows").and_then(Value::as_array).ok_or_else(|| ApiError::bad("`rows` is a list"))?;
    if rows.len() > 32 {
        return Err(ApiError::bad("a plugin has at most 32 settings"));
    }
    let id = &state.shared.id;
    let kept = state.shared.kept.lock().map(|k| k.settings.clone()).unwrap_or_default();
    let mut controls = Vec::with_capacity(rows.len());
    let mut seen = std::collections::HashSet::new();
    for row in rows {
        let short = text(row, "key")?;
        if !seen.insert(short.to_owned()) {
            return Err(ApiError::bad("each setting has a key of its own: lowercase letters, digits and _"));
        }
        let mut control = setting_row(id, row, rows, &kept)?;
        crate::i18n::with_languages(|languages| control.localize(&state.shared.messages, languages));
        controls.push(control);
    }
    // the rows kept, for its card while it is off
    if let Ok(mut kept) = state.shared.kept.lock()
        && kept.rows != *rows
    {
        kept.rows.clone_from(rows);
        kept.write(state.shared.store.as_deref(), id);
    }
    let doors = {
        let mut registry = state.shared.registry();
        registry.settings = controls;
        registry.doors.clone()
    };
    if !doors.is_empty()
        && let Some(plugins) = state.shared.plugins.upgrade()
    {
        plugins.open_doors(&state.shared, doors).map_err(ApiError::refused)?;
    }
    mark(state);
    Ok(json!({}))
}

/// Plugin `id`'s setting `row` as its card shows it, among all its `rows`: a `colour` standing for the
/// three sliders among them it names (`hue`, `saturation`, `brightness`), or as [`setting_control`]
/// has it.
fn setting_row(id: &str, row: &Value, rows: &[Value], kept: &Map<String, Value>) -> Result<PluginControl, ApiError> {
    if text(row, "type")? != "colour" {
        return setting_control(id, row, kept);
    }
    let short = text(row, "key")?;
    if !valid_key(short) {
        return Err(ApiError::bad("each setting has a key of its own: lowercase letters, digits and _"));
    }
    let named = [text(row, "hue")?, text(row, "saturation")?, text(row, "brightness")?];
    let is = |r: &&Value| r.get("key").and_then(Value::as_str).is_some_and(|key| named.contains(&key));
    let sliders = rows.iter().filter(is).filter(|r| r.get("type").and_then(Value::as_str) == Some("slider"));
    let sliders = sliders.map(|r| setting_control(id, r, kept)).collect::<Result<Vec<_>, _>>()?;
    let once = rows.iter().filter(|r| r.get("type").and_then(Value::as_str) == Some("colour")).all(|r| {
        let others = ["hue", "saturation", "brightness"].map(|part| r.get(part).and_then(Value::as_str));
        r.get("key").and_then(Value::as_str) == Some(short) || !others.iter().flatten().any(|k| named.contains(k))
    });
    let colour = PluginColour::of(
        format!("{id}.{short}"),
        labelled(row, "label", 40)?,
        named.map(|key| format!("{id}.{key}")),
        &sliders,
    );
    let control = colour.filter(|_| once).ok_or_else(|| {
        ApiError::bad(
            "a colour names three sliders of its own: `hue` 0 to 360, `saturation` and `brightness` within 0 to 1", // i18n: literal
        )
    })?;
    Ok(PluginControl::Colour { control: Box::new(control) })
}

/// Plugin `id`'s setting `row` (of `ui.settings`) as its card shows it, at the value `kept` for it if
/// there is one of its kind.
pub(crate) fn setting_control(id: &str, row: &Value, kept: &Map<String, Value>) -> Result<PluginControl, ApiError> {
    let short = text(row, "key")?;
    if !valid_key(short) {
        return Err(ApiError::bad("each setting has a key of its own: lowercase letters, digits and _")); // i18n: literal
    }
    let key = format!("{id}.{short}");
    let label = labelled(row, "label", 40)?;
    let was = kept.get(short);
    Ok(match text(row, "type")? {
        "switch" => {
            let starts = flag(row, "value")?.unwrap_or(false);
            let on = was.and_then(Value::as_bool).unwrap_or(starts);
            PluginControl::Switch { control: PluginSwitch { key, label, on, starts } }
        }
        "slider" => {
            let (least, most) = (number(row, "least")?, number(row, "most")?);
            let step = opt_number(row, "step")?.unwrap_or(1.0);
            if least >= most || step <= 0.0 || (most - least) / step > 100_000.0 {
                return Err(ApiError::bad("a slider runs from `least` to `most` in steps"));
            }
            let unit = opt_text(row, "unit")?.unwrap_or_default().to_owned();
            if !shows_plainly(&unit, 8) {
                return Err(ApiError::bad("`unit` is a few plain characters"));
            }
            // shown as its value times this (a share as a percentage), 1 to 1000
            let shown_times = opt_number(row, "shown_times")?.unwrap_or(1.0);
            if !(1.0..=1000.0).contains(&shown_times) {
                return Err(ApiError::bad("`shown_times` is 1 to 1000"));
            }
            // a word shown in place of its least value ("None")
            let at_least = match opt_text(row, "least_label")? {
                Some(words) if plain(words, 20) => Some(words.to_owned()),
                Some(_) => return Err(ApiError::bad("`least_label` is a word or two")),
                None => None,
            };
            let mut slider = PluginSlider {
                key,
                label,
                least: least as f32,
                most: most as f32,
                step: step as f32,
                value: 0.0,
                starts: 0.0,
                shown_times: shown_times as f32,
                unit,
                at_least,
                names: Vec::new(),
                live: false,
                // dragged in a small window over everything, rather than in its row
                lifts: flag(row, "lifts")?.unwrap_or(false),
                resets_to: None,
            };
            // what a double-tap on its knob sets it to; without one a double-tap does nothing
            slider.resets_to = opt_number(row, "default")?.map(|v| slider.stepped(v as f32));
            slider.starts = slider.stepped(opt_number(row, "value")?.unwrap_or(least) as f32);
            let value = was.and_then(Value::as_f64).map_or(slider.starts, |v| slider.stepped(v as f32));
            slider.value = value;
            PluginControl::Slider { control: slider }
        }
        other => return Err(ApiError::bad(format!("no kind of setting `{other}`: switch, slider or colour"))), // i18n: literal
    })
}

/// `value` set for plugin `id`'s setting `key` while it is off, as [`set_setting`] sets one while it
/// runs: kept in `store` for it, to read as it next starts. The value it is set to; none if it isn't
/// one of its settings or not of its kind.
pub(crate) fn set_kept_setting(store: Option<&Path>, id: &str, key: &str, value: Value) -> Option<Value> {
    let mut kept = Kept::read(store, id);
    let set = kept.set(id, key, &value)?;
    kept.write(store, id).then_some(set)
}

/// The same for plugin `shared` turned on and still starting, its settings not given yet: it reads
/// the value as it gives them.
pub(crate) fn set_starting_setting(shared: &HostShared, key: &str, value: &Value) -> Option<Value> {
    let mut kept = shared.kept.lock().ok()?;
    let set = kept.set(&shared.id, key, value)?;
    kept.write(shared.store.as_deref(), &shared.id).then_some(set)
}

/// The menu items plugin `shared` has now that it has started, kept for its card while it is off.
pub(crate) fn keep_items(shared: &HostShared) {
    let short = |key: &str| key.rsplit('.').next().unwrap_or_default().to_owned();
    let item = |a: &PluginAction| json!({ "key": short(&a.key), "label": a.label, "place": a.place.name() });
    let items: Vec<Value> = shared.registry().menu_items.iter().take(MOST_ITEMS).map(|m| item(&m.action)).collect();
    if let Ok(mut kept) = shared.kept.lock()
        && kept.items != items
    {
        kept.items = items;
        kept.write(shared.store.as_deref(), &shared.id);
    }
}

/// A setting of plugin `shared` set from its card (kept under `key`): kept, and the plugin told.
/// The value it is set to; none if it isn't one of its settings.
pub(crate) fn set_setting(shared: &HostShared, key: &str, value: Value) -> Option<Value> {
    set_setting_told(shared, key, value, true)
}

/// The same; the plugin's own code told only if `tell` (not of what it set itself).
pub(crate) fn set_setting_told(shared: &HostShared, key: &str, value: Value, tell: bool) -> Option<Value> {
    let set = {
        let mut registry = shared.registry();
        let control = registry.settings.iter_mut().find(|c| c.key() == key)?;
        match (control, &value) {
            (PluginControl::Switch { control }, Value::Bool(on)) => control.on = *on,
            (PluginControl::Slider { control }, Value::Number(n)) => {
                control.value = control.stepped(n.as_f64().unwrap_or(f64::from(control.value)) as f32);
            }
            _ => return None,
        }
        let control = registry.settings.iter().find(|c| c.key() == key)?;
        setting_value(control)
    };
    let short = key.rsplit('.').next().unwrap_or_default().to_owned();
    if let Ok(mut kept) = shared.kept.lock() {
        kept.settings.insert(short.clone(), set.clone());
        kept.write(shared.store.as_deref(), &shared.id);
    }
    // its doors told it, by its place among the settings, as version 1's controls are
    let told = {
        let registry = shared.registry();
        let at = registry.settings.iter().position(|c| c.key() == key).filter(|_| !registry.doors.is_empty());
        at.and_then(|at| Some((at, registry.settings.get(at)?.number())))
    };
    if let (Some((at, number)), Some(plugins)) = (told, shared.plugins.upgrade()) {
        plugins.tell_doors(&shared.id, at, number);
    }
    if tell {
        shared.post(json!({ "type": "setting", "key": short, "value": set }));
    }
    Some(set)
}

fn storage_change(state: &HostState, method: &str, args: &Value) -> Answer {
    let key = text(args, "key")?;
    if key.is_empty() || key.len() > 200 {
        return Err(ApiError::bad("`key` is 1 to 200 characters"));
    }
    let Ok(mut kept) = state.shared.kept.lock() else { return Err(ApiError::refused("storage is unavailable")) };
    let before = kept.storage.get(key).cloned();
    if method == "storage.set" {
        kept.storage.insert(key.to_owned(), arg(args, "value").cloned().unwrap_or(Value::Null));
    } else {
        kept.storage.remove(key);
    }
    if kept.bytes().len() > MOST_KEPT {
        match before {
            Some(was) => kept.storage.insert(key.to_owned(), was),
            None => kept.storage.remove(key),
        };
        return Err(ApiError::new("too_big", "a plugin stores at most 1 MiB"));
    }
    if !kept.write(state.shared.store.as_deref(), &state.shared.id) {
        return Err(ApiError::refused("it couldn't be kept"));
    }
    Ok(json!({}))
}

/// `call` made, its time not counted against the message's: the app's own work (a document
/// opened and written out, a folder of another app's reached) is no mistake of the plugin's.
fn not_counted(state: &mut HostState, call: impl FnOnce(&HostState) -> Answer) -> Answer {
    let started = std::time::Instant::now();
    let answer = call(state);
    state.not_counted(started.elapsed());
    answer
}

/// What the shared host's file methods need of this app for plugin `state`: its folders granted,
/// the app's way into them, its own folder and a scratch one beside it; `f` given them.
fn with_folders(state: &HostState, f: impl FnOnce(&craft_plugin_host::folders::FolderCall<'_>) -> Answer) -> Answer {
    let plugins = state.shared.plugins.upgrade().ok_or_else(|| ApiError::refused("the app is closing"))?;
    let store = state.shared.store.as_deref().ok_or_else(|| ApiError::unsupported("no plugin folder"))?;
    let grants = plugins.folder_grants(&state.shared.id);
    let access = plugins.folder_access().map(crate::folders::HostAccess);
    let scratch = store.join(&state.shared.id).join(crate::plugin_file::PASSING);
    let data = data_folder(store, &state.shared.id);
    let at = craft_plugin_host::folders::FolderCall {
        grants: &grants,
        access: access.as_ref().map(|a| a as &dyn craft_plugin_host::folders::FolderAccess),
        scratch: &scratch,
        data: Some(data.as_path()),
        storage: &AppStorage,
    };
    f(&at)
}

/// `method` on a folder granted to the plugin (a `folder` control on its card, by its key), or a
/// file copied between its folders: through the shared host, and the app's way into folders.
fn folder_call(state: &HostState, method: &str, args: &Value) -> Answer {
    with_folders(state, |at| {
        craft_plugin_host::folders::call(method, args, at).map_err(|e| ApiError::new(e.code, e.message))
    })
}

/// `method` on the artworks (`gallery.list`, `document.export`, `gallery.import`): through the
/// shared host, the artworks as `documents.rs` reaches them.
fn documents_call(state: &HostState, method: &str, args: &Value) -> Answer {
    let plugins = state.shared.plugins.upgrade().ok_or_else(|| ApiError::refused("the app is closing"))?;
    let folders = plugins.folders();
    let documents = crate::documents::AppDocuments { folders: &folders, open: state.shared.artwork() };
    with_folders(state, |at| {
        craft_plugin_host::documents::call(method, args, Some(&documents), at)
            .map_err(|e| ApiError::new(e.code, e.message))
    })
}

/// Where `args.path` is in the plugin's own folder: never out of it.
fn data_path(state: &HostState, args: &Value) -> Result<PathBuf, ApiError> {
    let path = text(args, "path")?;
    if !safe_path(path) {
        return Err(ApiError::bad("a path is plain names, `/` between them, inside the plugin's folder"));
    }
    let store = state.shared.store.as_deref().ok_or_else(|| ApiError::unsupported("no plugin folder"))?;
    Ok(data_folder(store, &state.shared.id).join(path))
}

fn files_list(state: &HostState, args: &Value) -> Answer {
    let store = state.shared.store.as_deref().ok_or_else(|| ApiError::unsupported("no plugin folder"))?;
    let folder = match opt_text(args, "path")? {
        Some(path) if safe_path(path) => data_folder(store, &state.shared.id).join(path),
        Some(_) => return Err(ApiError::bad("a path is plain names inside the plugin's folder")),
        None => data_folder(store, &state.shared.id),
    };
    let mut listed = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&folder) {
        for entry in entries.flatten().take(MOST_LISTED) {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else { continue };
            // (what is being written beside a file)
            if name.starts_with('.') {
                continue;
            }
            let meta = entry.metadata().ok();
            listed.push(json!({
                "name": name,
                "folder": meta.as_ref().is_some_and(std::fs::Metadata::is_dir),
                "size": meta.map_or(0, |m| m.len()),
            }));
        }
    }
    Ok(Value::Array(listed))
}

fn http_request(state: &HostState, args: &Value) -> Answer {
    let url = text(args, "url")?;
    if !(url.starts_with("https://") || url.starts_with("http://"))
        || url.len() > craft_plugin_host::network::LONGEST_URL
    {
        return Err(ApiError::bad("`url` is an http or https address"));
    }
    let method = opt_text(args, "method")?.unwrap_or("GET").to_ascii_uppercase();
    if !matches!(method.as_str(), "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS") {
        return Err(ApiError::bad("no such method"));
    }
    let headers: Vec<(String, String)> = match arg(args, "headers") {
        None => Vec::new(),
        Some(Value::Object(headers)) => headers
            .iter()
            .map(|(name, value)| {
                value
                    .as_str()
                    .map(|v| (name.clone(), v.to_owned()))
                    .ok_or_else(|| ApiError::bad("a header's value is text"))
            })
            .collect::<Result<_, _>>()?,
        Some(_) => return Err(ApiError::bad("`headers` is an object")),
    };
    let body = match opt_text(args, "body")? {
        Some(body) => unbase64(body).ok_or_else(|| ApiError::bad("`body` is base64"))?,
        None => Vec::new(),
    };
    if body.len() > MOST_FILE {
        return Err(ApiError::new("too_big", "the body is too big"));
    }
    let (plugins, platform) = state
        .shared
        .plugins
        .upgrade()
        .and_then(|p| p.platform().map(|platform| (p, platform)))
        .ok_or_else(|| ApiError::unsupported("this app can't make requests for plugins yet"))?;
    // made only once the person let it, to the domains its manifest names
    let store = state.shared.store.as_deref().ok_or_else(|| ApiError::unsupported("no plugin folder"))?;
    let (name, domains) =
        plugins.network_of(&state.shared.id).ok_or_else(|| ApiError::new("not_allowed", "this plugin isn't listed"))?;
    let check = craft_plugin_host::network::check(&AppStorage, store, &state.shared.id, &domains, url);
    if check == craft_plugin_host::network::Check::Asking {
        plugins.network_asked(&name);
    }
    if let Some(error) = check.error() {
        return Err(ApiError::new(error.code, error.message));
    }
    drop(plugins);
    let request = state.shared.number();
    let asked = craft_plugin_host::app::Request { method, url: url.to_owned(), headers, body };
    let shared = Arc::downgrade(&state.shared);
    let spawned = std::thread::Builder::new().name("plugin request".into()).spawn(move || {
        let message = fetched(platform, &domains, request, asked);
        if let Some(shared) = shared.upgrade() {
            shared.post(message);
        }
    });
    spawned.map_err(|_| ApiError::refused("the request couldn't start"))?;
    Ok(json!({ "request": request }))
}

/// The `http` message plugin request `request` comes back as: made through `platform` (which
/// follows no redirect), each redirect followed only to an address within `domains`
/// (`craft_plugin_host::network::follow`), with the address its answer came from.
pub(crate) fn fetched(
    platform: Arc<dyn crate::plugins::PluginPlatform>,
    domains: &[String],
    request: u64,
    asked: craft_plugin_host::app::Request,
) -> Value {
    use craft_plugin_host::app::PluginPlatform as _;
    let platform = crate::plugins::HostPlatform(platform);
    let followed = craft_plugin_host::network::follow(domains, asked, |hop| platform.fetch(hop));
    let answer = followed.response;
    let headers: Map<String, Value> =
        answer.headers.into_iter().map(|(name, value)| (name.to_ascii_lowercase(), Value::String(value))).collect();
    let mut message = json!({
        "type": "http", "request": request, "status": answer.status, "headers": headers,
        "body": base64(&answer.body), "url": followed.url,
    });
    if let (Some(error), Some(m)) = (answer.error, message.as_object_mut()) {
        m.insert("error".into(), Value::String(error));
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_s_slider_lifts_and_goes_back_only_as_its_row_says() {
        let row = |more: Value| {
            let mut row = json!({ "type": "slider", "key": "size", "label": "Size", "least": 0, "most": 1, "step": 0.1, "value": 0.2 });
            row.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            match setting_control("a.b", &row, &Map::new()) {
                Ok(PluginControl::Slider { control }) => Ok((control.lifts, control.resets_to)),
                Ok(other) => panic!("{other:?}"),
                Err(e) => Err(e),
            }
        };
        assert_eq!(row(json!({})).unwrap(), (false, None));
        assert_eq!(row(json!({ "lifts": true, "default": 0.5 })).unwrap(), (true, Some(0.5)));
        assert_eq!(row(json!({ "default": 7 })).unwrap(), (false, Some(1.0)), "kept to its range");
        assert!(row(json!({ "default": "half" })).is_err() && row(json!({ "lifts": 1 })).is_err());
    }

    #[test]
    fn a_plugin_is_told_which_interface_shows_full_until_the_app_says_pocket() {
        use crate::plugins::{PluginInterface, Plugins};
        // no app around it (the desktop's and the iPad's hosts say nothing): full
        assert_eq!(call(&mut crate::plugin_host::tests::state(), "app.interface", Value::Null).unwrap(), json!("full"));
        let plugins = Plugins::new();
        let shared = crate::plugin_host::HostShared::new(
            "jane.test".into(),
            "1.0.0".into(),
            None,
            Arc::downgrade(&plugins),
            Default::default(),
        );
        let mut state = crate::plugin_host::tests::state_of(shared);
        assert_eq!(call(&mut state, "app.interface", Value::Null).unwrap(), json!("full"));
        plugins.set_interface(PluginInterface::Pocket);
        assert_eq!(call(&mut state, "app.interface", Value::Null).unwrap(), json!("pocket"));
        plugins.set_interface(PluginInterface::Full);
        assert_eq!(call(&mut state, "app.interface", json!({})).unwrap(), json!("full"));
    }

    #[test]
    fn base64_goes_there_and_back() {
        for bytes in [&b""[..], b"f", b"fo", b"foo", b"foob", b"fooba", b"foobar", &[0, 255, 128, 7]] {
            let text = base64(bytes);
            assert_eq!(unbase64(&text).unwrap(), bytes, "{text}");
        }
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(unbase64("Zm9v YmE=").unwrap(), b"fooba");
        assert!(unbase64("Zm9v*").is_none());
    }

    /// The functions the language-neutral description (docs/plugins/procraft-plugin.wit) gives
    /// through `call`, as methods: `interface.function`, in snake_case.
    fn described() -> Vec<String> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/plugins/procraft-plugin.wit");
        let text = std::fs::read_to_string(path).unwrap();
        let mut methods = Vec::new();
        let mut interface = String::new();
        for line in text.lines().map(str::trim) {
            if let Some(name) = line.strip_prefix("interface ").and_then(|l| l.strip_suffix(" {")) {
                interface = name.to_owned();
            } else if let Some((name, _)) = line.split_once(": func(") {
                // its own core functions, and what the plugin exports, aren't methods
                if !matches!(interface.as_str(), "pixels" | "masks" | "guest") {
                    methods.push(format!("{interface}.{}", name.trim_start_matches('%').replace('-', "_")));
                }
            }
        }
        methods
    }

    #[test]
    fn every_method_the_interface_describes_is_one_the_app_answers() {
        let methods = described();
        assert!(methods.len() > 40, "{methods:?}");
        let mut state = crate::plugin_host::tests::state();
        for method in &methods {
            if let Err(e) = call(&mut state, method, Value::Null) {
                assert_ne!(e.code, "unknown_method", "{method} is described but the app doesn't answer it");
            }
        }
        assert_eq!(call(&mut state, "layers.explode", Value::Null).unwrap_err().code, "unknown_method");
    }

    #[test]
    fn own_names_are_plain() {
        assert!(own_name("add-grid") && own_name("a_1"));
        assert!(!own_name("Add") && !own_name("1a") && !own_name("a.b") && !own_name("") && !own_name(&"a".repeat(41)));
    }

    #[test]
    fn what_a_plugin_stores_is_kept_whole_and_read_again() {
        let dir = std::env::temp_dir().join(format!("procraft-kept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut kept = Kept::default();
        kept.storage.insert("count".into(), json!(3));
        kept.settings.insert("spacing".into(), json!(24.0));
        assert!(kept.write(Some(&dir), "jane.grid"));
        let read = Kept::read(Some(&dir), "jane.grid");
        assert_eq!(read.storage.get("count"), Some(&json!(3)));
        assert_eq!(read.settings.get("spacing"), Some(&json!(24.0)));
        // nothing left beside it
        let names: Vec<String> = std::fs::read_dir(dir.join("jane.grid"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, ["storage.json"]);
        // a file that doesn't read is nothing kept
        std::fs::write(dir.join("jane.grid").join("storage.json"), b"{").unwrap();
        assert!(Kept::read(Some(&dir), "jane.grid").storage.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
