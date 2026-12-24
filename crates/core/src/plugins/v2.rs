//! Version 2 plugins on the list (`docs/plugins/v2.md`), Restricted mode and safe mode.
//!
//! - A version 2 plugin runs on a thread of its own (`plugin_host.rs`). What it puts in the app (its
//!   commands, menu items, settings and panel) is read from it as the list is asked, so the pages
//!   draw it as they draw version 1's actions, controls and panels.
//! - The app's commands it runs are queued here, for the app to take on its next turn
//!   ([`Plugins::take_commands`]) and do as its QuickMenu or keyboard does them.
//! - The app hands over a [`PluginPlatform`]: woken when a plugin changed something off the
//!   interface's thread, and making requests and showing pickers for plugins.
//! - **Restricted mode**: while it's on, plugins from outside the app (anything kept from a file
//!   other than the app's own file of it, known by what the file holds) don't run. It's on as the app is installed; an install that already had imported plugins
//!   finds it off, decided once and kept.
//! - **Safe mode**: while the app is in the foreground with plugins running, a note in the plugin
//!   folder names them. Found on a start, the app ended in the foreground with them running; until
//!   the app asks whether to start with them off ([`Plugins::safe_mode_offer`]), they don't start.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::{Value, json};

use super::{Listed, PluginInfo, PluginPlace, Plugins};
use crate::commands::{AppCommand, CommandInfo};
use crate::plugin_host::{HostShared, PluginEvent};
use crate::plugin_run::Stop;

/// The app's way to do what plugins ask that only the platform can: woken to read what a plugin
/// changed, a request made, a file picked. Called from plugins' threads, never the interface's.
#[uniffi::export(with_foreign)]
pub trait PluginPlatform: Send + Sync {
    /// A plugin changed something the interface shows (a panel, a menu item, a notice, a command
    /// for the app to do): the app reads it again on its own thread, soon.
    fn wake(&self);
    /// An HTTP request a plugin made, done whole, waiting for the answer (on a thread of its own).
    /// A request that couldn't be made answers status 0 and why. It follows no redirect: a
    /// redirect comes back as it was answered, and the core follows it only to an address the
    /// plugin may reach.
    fn fetch(&self, request: PluginRequest) -> PluginResponse;
    /// The system's picker of files or of photos shown for plugin `plugin`'s request `request`, or
    /// the picture on the clipboard taken, as `pick` says; false if this app can't. What was picked
    /// comes back through [`Plugins::files_picked`] (or a file's bytes through
    /// [`Plugins::file_picked`]), always, once: nothing if it was cancelled.
    fn pick_file(&self, plugin: String, request: u64, pick: PluginPick) -> bool;
    /// The file at `path` (the plugin's own) saved where the person chooses, `name` offered as what
    /// to call it, for plugin `plugin`'s request `request`; false if this app can't. Whether it was
    /// comes back through [`Plugins::file_saved`], always, once.
    fn save_file(&self, plugin: String, request: u64, path: String, name: String) -> bool;
    /// The system's folder picker shown for plugin `plugin`'s request `request`
    /// (`files.pick_folder`); false if this app can't show one. The folder picked (a document
    /// tree's address on Android, a bookmark on the iPad, a path on the desktop, as the app's
    /// [`crate::folders::FolderAccess`] reaches it), or none if it was cancelled, comes back
    /// through [`Plugins::folder_picked`], always, once.
    fn pick_folder(&self, plugin: String, request: u64) -> bool;
}

/// Where a plugin has files picked from (`files.pick`'s `from`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum PluginPickFrom {
    Files,
    /// The system's own picker of photos, where it has one (else that of files).
    Photos,
    /// What is on the clipboard, with nothing to pick.
    Clipboard,
}

/// What a plugin asks a picker for (`files.pick`).
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PluginPick {
    /// The types it takes (MIME types; none: any).
    pub accept: Vec<String>,
    pub from: PluginPickFrom,
    /// Whether more than one may be picked.
    pub many: bool,
    /// Pictures are handed over with their longer side at most this many pixels (none: as they are).
    pub most_side: Option<u32>,
}

/// A file picked for a plugin: what it is called, and where it is now for the app to copy it from.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PickedFile {
    pub name: String,
    pub path: String,
    /// A picture's size as it was picked, before it was made smaller (0: not told).
    pub width: u32,
    pub height: u32,
}

/// A header of a request or an answer.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PluginHeader {
    pub name: String,
    pub value: String,
}

/// An HTTP request a plugin made.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PluginRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<PluginHeader>,
    pub body: Vec<u8>,
}

/// Its answer: `status` 0 and `error` if it couldn't be made.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PluginResponse {
    pub status: u16,
    pub headers: Vec<PluginHeader>,
    pub body: Vec<u8>,
    pub error: Option<String>,
}

/// What the app asks on a start after it ended in the foreground with plugins running: which, and
/// the question.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SafeModeOffer {
    pub ids: Vec<String>,
    pub names: Vec<String>,
    pub message: String,
}

/// What a plugin from outside the app shows on its card while Restricted mode is on.
pub(crate) use craft_plugin_host::trust::RESTRICTED_NOTE;

/// What turning Restricted mode off asks first.
pub const FULL_ACCESS_WARNING: &str = crate::message!(
    "Plugins can do anything ProCraft can do, including reading and changing your artworks, and use the internet once you let each one. Only turn on plugins from people you trust."
);

/// What the import screen says a version 2 plugin can do.
pub(crate) const FULL_ACCESS_SENTENCE: &str = crate::message!(
    "This plugin can do anything ProCraft can do, including reading and changing your artworks and reading and writing its own files, and it can use the internet once you let it. Only turn it on if you trust who made it."
);

/// What it adds to the import screen while Restricted mode is on.
const RESTRICTED_OFFER: &str =
    crate::message!("Restricted mode is on: turn it off on the Plugins page to use this plugin.");

/// The most files one pick hands a plugin, and the most bytes of each.
const MOST_PICKED: usize = 64;
const MOST_PICKED_BYTES: u64 = 1 << 30;

/// `name` as a file in a plugin's own folder is called.
fn plain_name(name: &str) -> String {
    let plain: String =
        name.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' }).collect();
    let plain: String = plain.trim_start_matches('.').chars().take(100).collect();
    if crate::plugin_file::safe_path(&plain) { plain } else { "picked".to_owned() }
}

/// The app's platform, held for plugins.
pub(crate) struct Platform(pub(crate) Arc<dyn PluginPlatform>);

impl std::fmt::Debug for Platform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Platform")
    }
}

/// The app's platform as the shared host asks it.
pub(crate) struct HostPlatform(pub(crate) Arc<dyn PluginPlatform>);

impl craft_plugin_host::app::PluginPlatform for HostPlatform {
    fn wake(&self) {
        self.0.wake();
    }

    fn fetch(&self, request: craft_plugin_host::app::Request) -> craft_plugin_host::app::Response {
        let headers = request.headers.into_iter().map(|(name, value)| PluginHeader { name, value }).collect();
        let request = PluginRequest { method: request.method, url: request.url, headers, body: request.body };
        let answer = self.0.fetch(request);
        craft_plugin_host::app::Response {
            status: answer.status,
            headers: answer.headers.into_iter().map(|h| (h.name, h.value)).collect(),
            body: answer.body,
            error: answer.error,
        }
    }

    fn pick_file(&self, plugin: &str, request: u64, accept: &[String]) -> bool {
        let pick = PluginPick { accept: accept.to_vec(), from: PluginPickFrom::Files, many: false, most_side: None };
        self.0.pick_file(plugin.to_owned(), request, pick)
    }

    fn pick_folder(&self, plugin: &str, request: u64) -> bool {
        self.0.pick_folder(plugin.to_owned(), request)
    }

    fn say(&self, _words: &str) {}
}

/// What a folder granted to a plugin (`files.pick_folder`) is labelled on its card.
pub(crate) const GRANTED_FOLDER: &str = crate::message!("Folder access");

/// The key plugin `id`'s Network switch shows by on its card: no control's (a control's key has no
/// `/`).
fn network_key(id: &str) -> String {
    format!("{id}/network")
}

/// The plugin whose Network switch's key on a card `key` is.
pub(crate) fn network_of_key(key: &str) -> Option<&str> {
    key.strip_suffix("/network").filter(|id| !id.is_empty() && !id.contains('/'))
}

/// The key a folder granted to plugin `id` under `handle` shows by on its card: no control's (a
/// control's key has no `/`).
fn granted_key(id: &str, handle: &str) -> String {
    format!("{id}/folders/{handle}")
}

/// The plugin and handle of a granted folder's key on a card.
pub(crate) fn granted_of(key: &str) -> Option<(&str, &str)> {
    let (id, handle) = key.split_once("/folders/")?;
    (!id.is_empty() && !handle.is_empty() && !handle.contains('/')).then_some((id, handle))
}

/// A folder's name as a card shows it: no control characters, at most 80, "Folder" for none.
pub(crate) fn folder_label(name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).take(80).collect();
    if name.trim().is_empty() { crate::tr("Folder").to_owned() } else { name.trim().to_owned() }
}

/// Safe mode's state, Restricted mode as written down, and the plugins noted running.
pub(crate) use craft_plugin_host::trust::{SafeMode, read_live, read_restricted};

fn write_restricted(store: &Path, on: bool) -> bool {
    let written = craft_plugin_host::trust::write_restricted(&crate::plugin_api::AppStorage, store, on);
    written.map_err(|e| log::warn!("Restricted mode couldn't be kept: {e}")).is_ok()
}

/// Whether plugin `id` is from outside the app: kept from any file but the app's own file of it,
/// known by what the file holds ([`crate::plugin_file::Shape::digest`]) and nothing else, whatever
/// its id or where it came from.
pub(super) fn community(list: &Listed, id: &str) -> bool {
    let kept = list.shapes.get(id).map(|shape| shape.digest.as_str());
    list.shipped.community(id, kept)
}

/// The plugins whose door copies start slowly, as compiling one under load does, and how slowly:
/// for the tests that change its settings meanwhile, or bring a file in as it starts (several
/// such tests run at once, each with a plugin of its own).
#[cfg(test)]
pub(crate) static SLOW_DOOR_START: std::sync::Mutex<Vec<(String, std::time::Duration)>> =
    std::sync::Mutex::new(Vec::new());

#[cfg(test)]
fn slow_door_start(id: &str) {
    let slow = SLOW_DOOR_START.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(slow, _)| slow == id).cloned();
    if let Some((_, wait)) = slow {
        std::thread::sleep(wait);
    }
}

/// What a plugin knows its control kept under `key` by: the key without the plugin's id.
pub(crate) fn short_key(key: &str) -> &str {
    key.rsplit('.').next().unwrap_or(key)
}

/// A file control of a version 2 plugin's card: its place there, where the file picked for it is kept
/// (none while none is picked), and when that was written with its size, which tell one file picked
/// from another.
type Picked = (usize, Option<PathBuf>, Option<(std::time::SystemTime, u64)>);

/// The file controls among `controls`, plugin `id`'s kept in `store`.
fn picked_files(store: &Path, id: &str, controls: &[super::PluginControl]) -> Vec<Picked> {
    let files = controls.iter().enumerate().filter_map(|(at, control)| match control {
        super::PluginControl::File { control } => Some((at, control)),
        _ => None,
    });
    let picked = files.map(|(at, control)| {
        let path = control.chosen.is_some().then(|| crate::plugin_file::chosen_paths(store, id, &control.key).0);
        let stamp = path.as_deref().and_then(|path| std::fs::metadata(path).ok());
        (at, path, stamp.and_then(|m| Some((m.modified().ok()?, m.len()))))
    });
    picked.collect()
}

/// The picture version 2 plugin `host`'s picker is drawn with (the `picture.wgsl` in its file), read
/// by the keys of `controls`, at their `values`. Why not, if it has none or its code doesn't hold up.
fn picture_of(
    store: &Path,
    host: &HostShared,
    controls: &[super::PluginControl],
    values: &[f32],
) -> Result<crate::hooks::Picture, String> {
    let (text, _) = crate::plugin_file::read_picture_code(store, &host.id, &host.version)
        .ok_or("the picker door draws the plugin's picture.wgsl, and its file has none")?;
    let keys = crate::plugin_file::value_names(controls);
    procraft_gpu::read_picture_given(&text, &keys).map_err(|why| format!("its picture.wgsl can't be drawn: {why}"))?;
    Ok(crate::hooks::Picture { text: text.into(), keys: Some(keys.into()), values: values.to_vec() })
}

impl Plugins {
    // ---- Restricted mode

    pub(crate) fn is_restricted(&self) -> bool {
        self.restricted.load(Ordering::Relaxed)
    }

    /// While Restricted mode is on, each plugin from outside the app off (remembering that it was on),
    /// saying why; one that stopped keeps saying that.
    pub(super) fn hold_community(&self, list: &mut Listed) {
        if !self.is_restricted() {
            return;
        }
        let ids: Vec<String> = list.files.iter().filter(|p| community(list, &p.id)).map(|p| p.id.clone()).collect();
        for id in ids {
            let Some(plugin) = list.files.iter_mut().find(|p| p.id == id) else { continue };
            if plugin.on {
                list.restricted_on.insert(id.clone());
            }
            if plugin.problem.is_none() || plugin.problem.as_deref() == Some(RESTRICTED_NOTE) {
                plugin.on = false;
                plugin.problem = Some(RESTRICTED_NOTE.to_owned());
            }
            self.take_off(&id);
        }
    }

    /// Restricted mode as the app comes to it the first time: on, unless plugins from outside the
    /// app were imported before (they go on as they were). Written down once, and kept.
    pub(crate) fn settle_restricted_default(&self) {
        let Some(store) = self.store.as_deref() else { return };
        if read_restricted(store).is_some() {
            return;
        }
        let on = {
            let list = self.listed();
            !list.files.iter().any(|p| community(&list, &p.id))
        };
        write_restricted(store, on);
        self.restricted.store(on, Ordering::Relaxed);
        let mut list = self.listed();
        self.hold_community(&mut list);
    }

    // ---- safe mode

    fn safe(&self) -> std::sync::MutexGuard<'_, SafeMode> {
        self.safe.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether plugin `id` waits for the app to ask about safe mode.
    pub(crate) fn held_by_safe_mode(&self, id: &str) -> bool {
        self.safe().offer.as_ref().is_some_and(|ids| ids.iter().any(|held| held == id))
    }

    /// The note of the plugins running in the foreground, written down again if it changed: none
    /// while the app is in the background or a question about it is waiting.
    pub(crate) fn note_live(&self) {
        let Some(store) = self.store.as_deref() else { return };
        let running = self.hooks.running_ids();
        let noted = self.safe().note(&crate::plugin_api::AppStorage, store, running);
        if let Err(e) = noted {
            log::warn!("the running plugins couldn't be noted: {e}");
        }
    }

    // ---- what plugins reach

    /// The artwork open, the last to take the plugins up.
    pub(crate) fn open_artwork(&self) -> Option<Arc<crate::CanvasSession>> {
        self.artwork.lock().unwrap_or_else(|e| e.into_inner()).upgrade()
    }

    /// The app woken to read what plugins changed.
    pub(crate) fn wake(&self) {
        let platform = self.platform();
        if let Some(platform) = platform {
            platform.wake();
        }
    }

    pub(crate) fn platform(&self) -> Option<Arc<dyn PluginPlatform>> {
        self.platform.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|p| Arc::clone(&p.0))
    }

    /// A short notice, as the app's own.
    pub(crate) fn say(&self, words: &str) {
        self.hooks.say(words);
    }

    /// One of the app's commands, for the app to do on its next turn.
    pub(crate) fn queue_command(&self, command: AppCommand) {
        let mut queue = self.commands_queue.lock().unwrap_or_else(|e| e.into_inner());
        // (an app that never takes them doesn't keep them for ever)
        if queue.len() < 4096 {
            queue.push(command);
        }
    }

    /// Something of `kind` was exported to `path`, of the artwork named `name`: each version 2
    /// plugin subscribed told, with a copy of the file in its own folder (`exports/…`) for it to
    /// take.
    pub(crate) fn export_done(&self, kind: &str, path: &std::path::Path, name: &str) {
        let event = crate::plugin_host::PluginEvent::ExportDone;
        if !self.hooks.v2_listens(event) {
            return;
        }
        static EXPORTED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let n = EXPORTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let ext =
            path.extension().map(|e| e.to_string_lossy().to_lowercase()).filter(|e| crate::plugin_file::safe_path(e));
        let ext = ext.unwrap_or_else(|| "bin".to_owned());
        let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        let file = format!("{}/{}-{n}.{ext}", crate::plugin_host::EXPORTS, since.as_millis());
        let fields = serde_json::json!({
            "kind": kind,
            "name": name,
            "file_name": crate::project::export_file_name(name.to_owned(), false),
            "extension": ext,
        });
        for host in self.hooks.v2_hosts().into_iter().filter(|h| h.events() & event.bit() != 0) {
            let mut told = fields.clone();
            let copied = self.store.as_deref().is_some_and(|store| {
                let to = crate::plugin_api::data_folder(store, &host.id).join(&file);
                let made = to.parent().is_some_and(|folder| std::fs::create_dir_all(folder).is_ok());
                made && std::fs::copy(path, &to).map_err(|e| log::warn!("an export for a plugin: {e}")).is_ok()
            });
            if copied && let Some(told) = told.as_object_mut() {
                told.insert("file".into(), serde_json::json!(file));
            }
            host.post_event(event, &told);
        }
    }

    /// The events the version 2 plugins subscribed to, gathered again.
    pub(crate) fn rehook_v2(&self) {
        self.hooks.v2_rehook();
    }

    /// Version 2 plugin `host`'s doors, `doors` open now (`doors.open`): a copy of its code of its
    /// own put on the hooks they are, told its settings in their order, in place of the one before;
    /// none open, none. Why not, if they can't be: its code doesn't answer one, or doesn't start.
    pub(crate) fn open_doors(&self, host: &Arc<HostShared>, doors: Vec<crate::plugin_run::Hook>) -> Result<(), String> {
        // its card's controls, as version 1's are told them, or the settings it gave
        let card = self.card_controls(&host.id);
        let controls = if card.is_empty() { host.registry().settings.clone() } else { card };
        let values: Vec<f32> = controls.iter().map(super::PluginControl::number).collect();
        let marks = self.marks_id(&host.id);
        let picks = doors.contains(&crate::plugin_run::Hook::Picker);
        let mut handed = Vec::new();
        let mut picture = None;
        let started = if doors.is_empty() {
            None
        } else {
            let store = self.store.as_deref().ok_or("there is no plugin folder")?;
            let (bytes, messages) =
                crate::plugin_v2::read_code(store, &host.id, &host.version).ok_or("its code couldn't be read again")?;
            if !crate::plugin_run::doors_fit(&bytes, &doors) {
                return Err("its code doesn't answer that door: see the exports each door calls".to_owned());
            }
            if picks {
                picture = Some(picture_of(store, host, &controls, &values)?);
            }
            let stopped = |stop: Stop| format!("its doors couldn't start: {}", stop.text());
            let gave = host.registry().gave.clone();
            let mut running =
                crate::plugin_run::Running::start_door(&bytes, &values, &doors, gave.as_deref()).map_err(stopped)?;
            running.own(&host.id, messages);
            running.own_marks(&marks);
            running.reach_assets(store, &host.id, &host.version);
            // the files picked on its card, handed over before anything asks it
            if running.takes_files() {
                handed = picked_files(store, &host.id, &controls);
                for (at, path, _) in &handed {
                    if let Some(bytes) = path.as_deref().and_then(|path| std::fs::read(path).ok()) {
                        running.give_file(*at, Some(&bytes)).map_err(stopped)?;
                    }
                }
            }
            #[cfg(test)]
            slow_door_start(&host.id);
            Some(running)
        };
        host.registry().doors.clone_from(&doors);
        self.hooks.take_off(&host.id);
        if let Some(running) = started {
            let copy = crate::hooks::OnCopy { id: host.id.clone(), feature: None, features: Arc::from([]), marks };
            // a brush engine's engines and imports there as soon as its copy is; so with its rows in
            // the brush studio, and a picker's picture
            let (brush_engines, copier) = if doors.contains(&crate::plugin_run::Hook::Brushes) {
                self.brush_engines_of(host, values)
            } else {
                (Vec::new(), None)
            };
            let brush_keys = self.brush_rows(&host.id);
            let beside = crate::hooks::Beside { brush_engines, copier, brush_keys, picture };
            self.hooks.put_on_copy_with(copy, running, &doors, beside);
            self.tell_doors_again(host, &handed);
        }
        self.note_live();
        Ok(())
    }

    /// Version 2 plugin `host`'s copy behind its doors, just put on, told its settings as they are
    /// now: one changed while the copy was starting (compiling it can take a second) told only the
    /// copy that was on then. Each is read and told under the lock its changes are told under (a
    /// card's under the list's, its own settings' under its registry's), so the last word is the
    /// latest value either way. So with the files picked on its card: one picked or let go since the
    /// copy was `handed` them is handed to it again.
    fn tell_doors_again(&self, host: &Arc<HostShared>, handed: &[Picked]) {
        // (as `open_doors` read them: its card's controls, or the settings it gave if it has none)
        let list = self.listed();
        let card = list.shapes.get(&host.id).is_some_and(|shape| shape.card);
        let plugin = list.files.iter().find(|p| p.id == host.id && card && !p.controls.is_empty());
        if let Some(plugin) = plugin {
            for (at, control) in plugin.controls.iter().enumerate() {
                self.hooks.control(&host.id, at, control.number());
            }
            // (a copy that takes no files was handed none, and has none to be handed again)
            if let Some(store) = self.store.as_deref().filter(|_| !handed.is_empty()) {
                let now = picked_files(store, &host.id, &plugin.controls);
                for (at, path, _) in now.iter().filter(|now| !handed.contains(now)) {
                    let bytes = path.as_deref().and_then(|path| std::fs::read(path).ok());
                    self.hooks.give_file(&host.id, None, *at, bytes.as_deref());
                }
            }
            return;
        }
        drop(list);
        let registry = host.registry();
        for (at, control) in registry.settings.iter().enumerate() {
            self.hooks.control(&host.id, at, control.number());
        }
    }

    /// Version 2 plugin `host` opening the brush engine door: the engines its card declares, and
    /// how their imports are made on a copy of its code of their own (as version 1's are), told its
    /// settings `values`.
    fn brush_engines_of(
        &self,
        host: &Arc<HostShared>,
        values: Vec<f32>,
    ) -> (Vec<crate::plugin_brushes::BrushEngine>, Option<crate::hooks::Copier>) {
        let Some(store) = self.store.as_deref() else { return (Vec::new(), None) };
        let engines = crate::plugin_file::read_brush_engines(store, &host.id, &host.version);
        let copier = crate::plugin_v2::read_code(store, &host.id, &host.version).map(|(bytes, messages)| {
            let (id, version, store) = (host.id.clone(), host.version.clone(), store.to_path_buf());
            let host = Arc::clone(host);
            let copier: crate::hooks::Copier = Arc::new(move |memory| {
                let mut running = crate::plugin_run::Running::start_door_within(&bytes, &values, memory)?;
                let gave = host.registry().gave.clone();
                if let Some(gave) = gave {
                    running.give_kept(&gave)?;
                }
                running.own(&id, messages.clone());
                running.reach_assets(&store, &id, &version);
                Ok(running)
            });
            copier
        });
        (engines, copier)
    }

    /// The id the marks version 2 plugin `id` keeps with layers go by: that of a plugin its card says
    /// it takes the place of with its marks, or its own.
    pub(crate) fn marks_id(&self, id: &str) -> String {
        self.listed().shapes.get(id).map_or(id, |shape| shape.marks_id(id)).to_owned()
    }

    /// The keys of the rows version 2 plugin `id`'s card puts in the brush studio, in their order.
    fn brush_rows(&self, id: &str) -> Vec<String> {
        let list = self.listed();
        let card = list.shapes.get(id).is_some_and(|shape| shape.card);
        let plugin = list.files.iter().find(|p| p.id == id && card);
        plugin.map(|p| p.brush_controls.iter().map(|c| c.key.clone()).collect()).unwrap_or_default()
    }

    /// What version 2 plugin `host`'s own code gives the copy behind its doors (`doors.give`): kept
    /// for each copy started while it runs, and handed to the one on now.
    pub(crate) fn give_doors(&self, host: &Arc<HostShared>, data: Option<Vec<u8>>) {
        let data = data.map(Arc::<[u8]>::from);
        let open = {
            let mut registry = host.registry();
            registry.gave.clone_from(&data);
            !registry.doors.is_empty()
        };
        if open {
            self.hooks.give_kept(&host.id, data.as_deref().unwrap_or_default());
            self.hooks.bump();
        }
    }

    /// The control `short` of version 2 plugin `host`'s own card (a switch, a slider or a texture),
    /// or of the settings it gave, set to `value` by the plugin itself (`settings.set`): as on the
    /// card, its doors told and the interface to keep it, but the plugin not told what it did. What
    /// it landed on; none if it has no such control, or `value` isn't its kind.
    pub(crate) fn set_own_control(&self, host: &Arc<HostShared>, short: &str, value: &Value) -> Option<Value> {
        use super::PluginControl;
        let Some(key) = self.card_key(&host.id, short) else {
            return crate::plugin_api::set_setting_told(host, &format!("{}.{short}", host.id), value.clone(), false);
        };
        let mut set = None;
        let changed = self.change_told(&key, false, |control| {
            let was = control.clone();
            match (&mut *control, value) {
                (PluginControl::Switch { control }, Value::Bool(on)) => control.on = *on,
                (PluginControl::Slider { control }, Value::Number(n)) => {
                    control.value = control.stepped(n.as_f64().filter(|n| n.is_finite())? as f32);
                }
                (PluginControl::Texture { control }, Value::Number(n)) => {
                    control.value = control.within(n.as_f64()? as f32);
                }
                _ => return None,
            }
            set = Some(control.clone());
            // (set as it is already: nothing for its doors or the interface to follow, or to keep)
            (*control != was).then_some(())
        });
        let set = set?;
        let value = crate::plugin_api::setting_value(&set);
        if changed.is_none() {
            return Some(value);
        }
        let mut kept = self.controls_set.lock().unwrap_or_else(|e| e.into_inner());
        kept.retain(|c| c.key() != key);
        kept.push(set);
        Some(value)
    }

    /// The key the control its plugin knows as `short` is kept under, among those of version 2 plugin
    /// `id`'s card.
    fn card_key(&self, id: &str, short: &str) -> Option<String> {
        let card = self.card_controls(id);
        card.iter().map(super::PluginControl::key).find(|key| short_key(key) == short).map(str::to_owned)
    }

    /// The folders granted to plugin `id`: those it was given (kept with it) and its card's folder
    /// controls with a folder chosen, by their keys (`folder` for `<id>.folder`).
    pub(crate) fn folder_grants(&self, id: &str) -> craft_plugin_host::folders::Grants {
        let mut grants =
            self.store.as_deref().map(|store| craft_plugin_host::folders::Grants::read(store, id)).unwrap_or_default();
        let list = self.listed();
        if let Some(plugin) = list.files.iter().find(|p| p.id == id) {
            for control in &plugin.controls {
                if let super::PluginControl::Folder { control } = control
                    && let Some(location) = control.location.clone()
                {
                    let short = control.key.strip_prefix(id).and_then(|k| k.strip_prefix('.')).unwrap_or(&control.key);
                    let label = control.chosen.clone().unwrap_or_else(|| control.label.clone());
                    let grant = craft_plugin_host::folders::Grant { location, label };
                    // its notes where the app keeps what it notes of a card's folder (version 1's
                    // too), gone when another folder is chosen
                    match self.store.as_deref() {
                        Some(store) => {
                            let notes = crate::plugin_file::chosen_folder_paths(store, id, &control.key).2;
                            grants.insert_noted(short, grant, notes);
                        }
                        None => grants.insert(short, grant),
                    }
                }
            }
        }
        grants
    }

    /// The app's way into folders, if it gave one.
    pub(crate) fn folder_access(&self) -> Option<Arc<dyn crate::folders::FolderAccess>> {
        self.folders.access()
    }

    /// The folders granted to version 2 plugin `id` (`files.pick_folder`), as rows of its card: each
    /// its name, Clear taking it back, a tap picking it again ([`Plugins::regrant_folder`]).
    fn granted_rows(&self, id: &str) -> Vec<super::PluginControl> {
        let Some(store) = self.store.as_deref() else { return Vec::new() };
        let grants = craft_plugin_host::folders::Grants::read(store, id);
        let rows = grants.all().map(|(handle, grant)| super::PluginControl::Folder {
            control: super::PluginFolder {
                key: granted_key(id, handle),
                label: crate::tr(GRANTED_FOLDER).to_owned(),
                chosen: Some(grant.label.clone()),
                location: Some(grant.location.clone()),
            },
        });
        rows.collect()
    }

    /// A folder granted to a plugin, by its key on the card, taken back (with what the plugin noted
    /// of it); false if it isn't one.
    pub(crate) fn revoke_folder(&self, key: &str) -> bool {
        let (Some((id, handle)), Some(store)) = (granted_of(key), self.store.as_deref()) else { return false };
        let revoked = craft_plugin_host::folders::revoke(&crate::plugin_api::AppStorage, store, id, handle);
        if revoked {
            self.hooks.bump();
        }
        revoked
    }

    /// A folder granted to a plugin, by its key on the card, picked again at `location` (shown as
    /// `name`): the plugin's handle reaches it. False if it isn't one, or it couldn't be kept.
    pub(crate) fn regrant_folder(&self, key: &str, location: &str, name: &str) -> bool {
        let (Some((id, handle)), Some(store)) = (granted_of(key), self.store.as_deref()) else { return false };
        if location.trim().is_empty() || location.contains('\0') {
            return false;
        }
        let storage = &crate::plugin_api::AppStorage;
        let kept = craft_plugin_host::folders::regrant(storage, store, id, handle, location, &folder_label(name));
        if kept {
            self.folders.chosen_again();
            self.hooks.bump();
        }
        kept
    }

    /// Version 2 plugin `id`'s name and the domains its manifest lets its requests reach (none:
    /// any); none if it isn't one.
    pub(crate) fn network_of(&self, id: &str) -> Option<(String, Vec<String>)> {
        let list = self.listed();
        let plugin = list.files.iter().find(|p| p.id == id && p.api > 0)?;
        Some((plugin.name.clone(), list.shapes.get(id)?.network.clone()))
    }

    /// Version 2 plugin `name` made its first request before the person chose whether it may use
    /// the network: said, and its card (now showing its Network switch) shown again.
    pub(crate) fn network_asked(&self, name: &str) {
        self.say(&crate::trf(
            "{0} asks to use the internet. To let it, turn on Network on its card in Plugins.",
            &[("0", &name)],
        ));
        self.hooks.bump();
    }

    /// The person turned the Network switch on a version 2 plugin's card (by its key) on or off:
    /// kept, and the plugin told if it runs. None if `key` isn't one, or it couldn't be kept.
    pub(crate) fn set_network(&self, key: &str, on: bool) -> Option<bool> {
        let id = network_of_key(key)?;
        let store = self.store.as_deref()?;
        self.network_of(id)?;
        let told = craft_plugin_host::network::set(&crate::plugin_api::AppStorage, store, id, on).ok()?;
        if let Some(host) = self.hooks.v2_host(id) {
            host.post(told);
        }
        self.hooks.bump();
        Some(on)
    }

    /// Plugin `id`'s Network switch, once it asked to use the network or its manifest names
    /// `domains` for it: as its card shows it, beside the folders granted to it.
    fn network_row(&self, id: &str, domains: &[String]) -> Option<super::PluginControl> {
        let store = self.store.as_deref()?;
        let grant = craft_plugin_host::network::Grant::read(store, id);
        (grant.asked || !domains.is_empty()).then(|| super::PluginControl::Switch {
            control: super::PluginSwitch {
                key: network_key(id),
                label: {
                    let shown = domains.iter().take(3).map(String::as_str).collect::<Vec<_>>().join(", ");
                    match domains.len() {
                        0 => crate::tr("Network").to_owned(),
                        1..=3 => crate::trf("Network: {0}", &[("0", &shown)]),
                        n => crate::trf("Network: {0} and {1} more", &[("0", &shown), ("1", &(n - 3))]),
                    }
                },
                on: grant.allowed,
                starts: false,
            },
        })
    }

    /// Version 2 plugin `id`'s doors told its setting at `at` is `value` now.
    pub(crate) fn tell_doors(&self, id: &str, at: usize, value: f32) {
        self.hooks.control(id, at, value);
    }

    /// A value of the app's own a version 2 plugin holds changed: gathered again, and what was
    /// worked out from the plugins worked out again.
    pub(crate) fn held_changed(&self) {
        self.hooks.v2_rehook();
        self.hooks.bump();
    }

    /// The plugin command `name` (`<plugin id>:<name>`) sent to the plugin that registered it, with
    /// `args`; false if no plugin that runs has it.
    pub(crate) fn run_plugin_command(&self, name: &str, args: Value) -> bool {
        let Some(host) =
            self.hooks.v2_hosts().into_iter().find(|h| h.registry().commands.iter().any(|c| c.name == name))
        else {
            return false;
        };
        host.post(json!({ "type": "command", "command": name, "args": args }));
        true
    }

    /// The app's command `name` with `args` queued for the app, as the artwork open shows the
    /// canvas; false if there's no such command or its arguments make no sense.
    fn run_app_command(&self, name: &str, args: &Value) -> bool {
        let session = self.open_artwork();
        let (view, middle) = match &session {
            Some(s) => {
                let st = s.shared.lock();
                (st.view, (st.window_size.0 as f32 / 2.0, st.window_size.1 as f32 / 2.0))
            }
            None => (None, (0.0, 0.0)),
        };
        let at = |x: f32, y: f32| {
            let p = view?.to_screen().apply(procraft_engine::geom::Vec2::new(x, y));
            p.is_finite().then_some((p.x, p.y))
        };
        match crate::commands::resolve(name, args, &at, middle) {
            Ok(command) => {
                self.queue_command(command);
                true
            }
            Err(_) => false,
        }
    }

    /// The version 2 plugin running whose menu item is `key`, and what it runs.
    pub(crate) fn v2_menu_item(&self, key: &str) -> Option<(Arc<HostShared>, String)> {
        self.hooks.v2_hosts().into_iter().find_map(|host| {
            let command = host.registry().menu_items.iter().find(|m| m.action.key == key).map(|m| m.command.clone())?;
            Some((host, command))
        })
    }

    /// A version 2 plugin's menu item `key` tapped, come from window point `at` (a pen's button):
    /// what it runs is run. False if it is no plugin's menu item.
    pub(crate) fn run_v2_action(&self, key: &str, at: Option<crate::PanelPoint>) -> bool {
        let Some((host, command)) = self.v2_menu_item(key) else { return false };
        host.registry().at = at;
        let args = at.map_or(Value::Null, |at| json!({ "x": at.x, "y": at.y }));
        let ran = if command.contains(':') {
            self.run_plugin_command(&command, args)
        } else {
            self.run_app_command(&command, &Value::Null)
        };
        self.wake();
        ran
    }

    /// `value` set for a version 2 plugin's setting `key` while it isn't running, or is still
    /// starting, kept for it: the value it is set to, if `key` is one of a version 2 plugin's settings.
    pub(crate) fn set_off_v2_setting(&self, key: &str, value: Value) -> Option<Value> {
        let id = {
            let list = self.listed();
            // (a card's own controls aren't among those it keeps: they go on to the card)
            let plugin =
                list.files.iter().find(|p| p.api > 0 && key.strip_prefix(&p.id).is_some_and(|k| k.starts_with('.')));
            plugin.map(|p| p.id.clone())?
        };
        if let Some(host) = self.hooks.v2_host(&id) {
            if host.has_started() {
                return None;
            }
            return crate::plugin_api::set_starting_setting(&host, key, &value);
        }
        crate::plugin_api::set_kept_setting(self.store.as_deref(), &id, key, value)
    }

    /// The version 2 plugin running that has the setting kept under `key`.
    pub(crate) fn v2_setting_host(&self, key: &str) -> Option<Arc<HostShared>> {
        let id = key.rsplit_once('.').map(|(id, _)| id)?;
        let host = self.hooks.v2_host(id)?;
        let has = host.registry().settings.iter().any(|c| c.key() == key);
        has.then_some(host)
    }

    /// Each version 2 plugin's card, as its plugin has it now: its settings, and its menu items.
    pub(crate) fn overlay_v2(&self, shown: &mut [PluginInfo]) {
        let cards: std::collections::HashMap<_, _> = self
            .listed()
            .shapes
            .iter()
            .map(|(id, shape)| (id.clone(), (shape.card, shape.network.clone(), shape.messages.clone())))
            .collect();
        for plugin in shown.iter_mut().filter(|p| p.api > 0) {
            // a card's controls and actions are its manifest's, as version 1's; the settings and menu
            // items it gives as it runs come after; the folders granted to it, then its Network
            // switch, last
            let shape = cards.get(&plugin.id);
            let card = shape.is_some_and(|(card, _, _)| *card);
            let host = self.hooks.v2_host(&plugin.id).filter(|_| plugin.on);
            let (mut settings, mut items) = (Vec::new(), Vec::new());
            if let Some(host) = &host {
                let registry = host.registry();
                settings.clone_from(&registry.settings);
                items.extend(registry.menu_items.iter().map(|m| m.action.clone()));
            }
            // off, or on and still starting (so nothing on its card goes and comes back as it is
            // turned on): its settings as it last gave them, at the values kept, and its menu items,
            // which do nothing until it runs
            if host.is_none_or(|host| !host.has_started()) {
                let kept = crate::plugin_api::Kept::read(self.store.as_deref(), &plugin.id);
                if settings.is_empty() {
                    settings = kept.controls(&plugin.id);
                    if let Some((_, _, messages)) = shape {
                        crate::i18n::with_languages(|languages| {
                            for control in &mut settings {
                                control.localize(messages, languages);
                            }
                        });
                    }
                }
                let last = kept.actions(&plugin.id);
                if !last.is_empty() {
                    items = last;
                }
            }
            if card {
                plugin.controls.extend(settings);
                plugin.actions.extend(items);
            } else {
                plugin.controls = settings;
                plugin.actions = items;
            }
            let granted = self.granted_rows(&plugin.id);
            plugin.controls.extend(granted);
            plugin.controls.extend(crate::plugin_work::job_rows(&plugin.id));
            let network = shape.map_or(&[][..], |(_, network, _)| network.as_slice());
            plugin.controls.extend(self.network_row(&plugin.id, network));
            // a colour among its settings, in place of the sliders it stands for
            plugin.controls = super::card_rows(&plugin.controls);
        }
    }

    /// Version 2 plugin `id`'s card's controls (none without a card), at their values.
    pub(crate) fn card_controls(&self, id: &str) -> Vec<super::PluginControl> {
        let list = self.listed();
        let card = list.shapes.get(id).is_some_and(|shape| shape.card);
        let plugin = list.files.iter().find(|p| p.id == id && card);
        plugin.map(|p| p.controls.clone()).unwrap_or_default()
    }

    /// One of a version 2 plugin's card's controls changed (`at` among them, `control` as it is
    /// now): the plugin told, as a `setting` message.
    pub(crate) fn tell_card_setting(&self, id: &str, control: &super::PluginControl) {
        if let Some(host) = self.hooks.v2_host(id) {
            let short = short_key(control.key());
            host.post(json!({ "type": "setting", "key": short, "value": crate::plugin_api::setting_value(control) }));
        }
    }

    /// A version 2 plugin's card's action `key`, run: sent to it as a command of its action's key
    /// (with where it came from, window pixels); false if `key` is no action of a version 2 plugin
    /// running, or one under a switch that is off, which isn't there.
    pub(crate) fn run_card_action(&self, key: &str, at: Option<crate::PanelPoint>) -> bool {
        let Some((id, short)) = key.rsplit_once('.') else { return false };
        let Some(host) = self.hooks.v2_host(id) else { return false };
        let there = {
            let list = self.listed();
            list.files.iter().filter(|p| p.id == id && p.api > 0).any(|p| {
                let Some(at) = p.actions.iter().position(|a| a.key == key) else { return false };
                list.shapes
                    .get(&p.id)
                    .is_none_or(|shape| shape.shows(shape.action_under.get(at).copied().flatten(), &p.controls))
            })
        };
        if !there {
            return false;
        }
        host.registry().at = at;
        let args = at.map_or(Value::Null, |at| json!({ "x": at.x, "y": at.y }));
        host.post(json!({ "type": "command", "command": format!("{id}:{short}"), "args": args }));
        self.wake();
        true
    }

    // ---- the dispatcher (`craft_plugin_host::dispatch`)

    /// `commands.wrap`, `commands.replace`, `commands.unwrap`, `commands.pass` or `commands.wrapped`
    /// of plugin `id`.
    pub(crate) fn dispatch_call(&self, id: &str, method: &str, args: &Value) -> craft_plugin_host::app::Answer {
        self.dispatcher.call(id, method, args, &crate::commands::is_app_command)
    }

    /// How long a plugin replacing a command has to answer (sooner in a test's app).
    fn instead_budget(&self) -> Duration {
        let budget = craft_plugin_host::dispatch::INSTEAD_BUDGET;
        #[cfg(test)]
        let budget = budget.mul_f64(self.timer_scale());
        budget
    }

    /// Each message to its plugin, if it runs.
    fn post_dispatched(&self, messages: Vec<(String, Value)>) {
        for (id, message) in messages {
            if let Some(host) = self.hooks.v2_host(&id) {
                host.post(message);
            }
        }
    }

    /// The commands a person ran that plugins replaced, going ahead after all: queued for the app's
    /// next turn (done as plugins' commands are, without asking plugins again), the app woken.
    fn go_ahead(&self, settled: Vec<craft_plugin_host::dispatch::Waiting>) {
        if settled.is_empty() {
            return;
        }
        let commands: Vec<AppCommand> = {
            let mut waiting = self.instead.lock().unwrap_or_else(|e| e.into_inner());
            settled.iter().filter_map(|w| waiting.remove(&w.call)).collect()
        };
        for command in commands {
            self.queue_command(command);
        }
        self.wake();
    }

    /// Plugin `id` finished message `text` (`ok`: to its end): a command it replaced, if that was
    /// its `instead`, taken (done with) or going ahead.
    pub(crate) fn settle_instead(&self, id: &str, text: &str, ok: bool) {
        if !self.dispatcher.waits_on(id) {
            return;
        }
        if let Some((waiting, ahead)) = self.dispatcher.settled(id, text, ok) {
            if ahead {
                self.go_ahead(vec![waiting]);
            } else {
                self.instead.lock().unwrap_or_else(|e| e.into_inner()).remove(&waiting.call);
            }
        }
    }

    /// Plugin `id` stopped: the commands it stepped in on the app's again, and those waiting on it
    /// going ahead.
    pub(crate) fn dispatcher_gone(&self, id: &str) {
        let left = self.dispatcher.gone(id);
        self.go_ahead(left);
    }

    /// The menu items in `place` of the version 2 plugins running.
    pub(crate) fn v2_actions_in(&self, place: PluginPlace) -> Vec<crate::plugins::PluginAction> {
        let hosts = self.hooks.v2_hosts();
        hosts
            .iter()
            .flat_map(|h| {
                let registry = h.registry();
                registry
                    .menu_items
                    .iter()
                    .filter(|m| m.action.place == place)
                    .map(|m| m.action.clone())
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    // ---- panels

    fn v2_panel_slot(&self) -> std::sync::MutexGuard<'_, Option<Arc<HostShared>>> {
        self.v2_panel.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `host`'s panel is the one showing: any other closes (another plugin's told so).
    pub(crate) fn claim_panel(&self, host: &Arc<HostShared>) {
        *self.open_panel() = None;
        let was = self.v2_panel_slot().replace(Arc::clone(host));
        if let Some(was) = was.filter(|was| !Arc::ptr_eq(was, host)) {
            let closed = was.registry().close_panel();
            if let Some(closed) = closed {
                was.post(json!({ "type": "panel_closed", "panel": closed }));
            }
        }
    }

    /// `host`'s panel no longer shows.
    pub(crate) fn release_panel(&self, host: &Arc<HostShared>) {
        let mut slot = self.v2_panel_slot();
        if slot.as_ref().is_some_and(|h| Arc::ptr_eq(h, host)) {
            *slot = None;
        }
    }

    /// The plugin whose panel shows, if a version 2 plugin's does.
    pub(crate) fn v2_panel_host(&self) -> Option<Arc<HostShared>> {
        self.v2_panel_slot().clone()
    }

    /// The version 2 panel showing, if one is.
    pub(crate) fn v2_panel(&self) -> Option<crate::PluginPanel> {
        let host = self.v2_panel_slot().clone()?;
        let registry = host.registry();
        registry.panel.as_ref().map(|p| p.shows.clone())
    }

    /// Row `row` of the version 2 panel showing touched with `value`: shown at once, and the plugin
    /// told. None if no version 2 panel shows.
    pub(crate) fn v2_panel_touched(&self, row: usize, value: f32) -> Option<bool> {
        let host = self.v2_panel_slot().clone()?;
        let told = {
            let mut registry = host.registry();
            let panel = registry.panel.as_mut()?;
            match crate::plugin_panel::touched(&panel.shows, row, value) {
                Some(value) => {
                    panel.shows = crate::plugin_panel::with_value(panel.shows.clone(), row, value);
                    Some((panel.id.clone(), panel.keys.get(row).cloned().flatten(), value))
                }
                None => None,
            }
        };
        if let Some((panel, key, value)) = told {
            host.post(json!({ "type": "panel", "panel": panel, "row": row, "key": key, "value": value }));
        }
        Some(true)
    }

    /// The key `press` while a version 2 panel that asks for one shows: its plugin told, as a `key`
    /// message, and the panel asks for no other until it is shown again. False if none asks for it.
    pub(crate) fn v2_panel_key(&self, press: &crate::KeyCombo) -> bool {
        let Some(host) = self.v2_panel_slot().clone() else { return false };
        let id = {
            let mut registry = host.registry();
            let drag = crate::keys::is_drag(press);
            let Some(panel) = registry.panel.as_mut().filter(|p| p.shows.key_press && (p.drags || !drag)) else {
                return false;
            };
            panel.shows.key_press = false;
            panel.id.clone()
        };
        host.post(json!({ "type": "key", "panel": id, "press": press.text() }));
        true
    }

    /// The version 2 panel showing closed by the person: its plugin told.
    pub(crate) fn close_v2_panel(&self) {
        let Some(host) = self.v2_panel_slot().take() else { return };
        let closed = host.registry().close_panel();
        if let Some(closed) = closed {
            host.post(json!({ "type": "panel_closed", "panel": closed }));
        }
    }

    // ---- running

    /// Puts version 2 plugin `plugin` on, on a thread of its own, if it isn't already. One whose
    /// code doesn't hold up goes off, and says why; one that stops later is taken off as it does.
    pub(crate) fn start_v2(&self, plugin: &mut PluginInfo) {
        if self.hooks.v2_host(&plugin.id).is_some() {
            return;
        }
        let code = self.store.as_deref().and_then(|s| crate::plugin_v2::read_code(s, &plugin.id, &plugin.version));
        let Some((bytes, messages)) = code else {
            self.hooks.failed(&plugin.id, Stop::Damaged);
            plugin.on = false;
            plugin.problem = Some(crate::plugin_run::stop_message(Stop::Damaged).to_owned());
            return;
        };
        let shared =
            HostShared::new(plugin.id.clone(), plugin.version.clone(), self.store.clone(), self.me.clone(), messages);
        self.hooks.put_on_v2(Arc::clone(&shared));
        let (me, host) = (self.me.clone(), Arc::clone(&shared));
        let ended = Box::new(move |stop: Option<Stop>| {
            if let Some(plugins) = me.upgrade() {
                plugins.v2_ended(&host, stop);
            }
        });
        if !crate::plugin_host::run(shared, bytes, ended) {
            self.hooks.take_off_v2(&plugin.id);
            self.hooks.failed(&plugin.id, Stop::Damaged);
            plugin.on = false;
            plugin.problem = Some(crate::plugin_run::stop_message(Stop::Damaged).to_owned());
            return;
        }
        self.note_live();
    }

    /// Version 2 plugin `host` ended by itself (`stop` says why; none: asked to).
    fn v2_ended(&self, host: &Arc<HostShared>, stop: Option<Stop>) {
        // (not a copy of it started since: the commands that one steps in on stay)
        if self.hooks.v2_host(&host.id).is_none_or(|running| Arc::ptr_eq(&running, host)) {
            self.dispatcher_gone(&host.id);
        }
        self.hooks.v2_ended(host, stop);
        self.release_panel(host);
        self.note_live();
        self.wake();
    }

    /// The artwork `session` was taken up: version 2 plugins subscribed are told it opened.
    pub(crate) fn tell_opened(&self, session: &crate::CanvasSession) {
        let event = PluginEvent::DocumentOpen;
        if self.hooks.v2_listens(event) {
            let info = session.info();
            self.hooks.post_v2(event, &json!({ "width": info.width, "height": info.height }));
        }
    }

    /// What the import screen adds about Restricted mode, for a file from outside the app.
    pub(crate) fn restricted_offer(&self, manifest: &crate::plugin_file::Manifest) -> Option<&'static str> {
        let list = self.listed();
        let own = list.shipped.apps_own(&manifest.id, Some(&manifest.shape.digest));
        (self.is_restricted() && !own).then(|| crate::tr(RESTRICTED_OFFER))
    }
}

#[uniffi::export]
impl Plugins {
    /// Every command there is to run (`docs/plugins/v2.md`): the app's, then those of the version 2
    /// plugins running.
    pub fn commands(&self) -> Vec<CommandInfo> {
        let mut listed = crate::commands::app_commands();
        for host in self.hooks.v2_hosts() {
            let registry = host.registry();
            listed.extend(registry.commands.iter().map(|c| CommandInfo {
                name: c.name.clone(),
                label: c.label.clone(),
                group: c.group.clone(),
                args: Vec::new(),
            }));
        }
        listed
    }

    /// Runs the command `name` with `args` (JSON text; empty for none): a plugin's is sent to it, the
    /// app's is queued for the app to take ([`Plugins::take_commands`]). False if there's no such
    /// command, or its arguments make no sense.
    pub fn run_command(&self, name: String, args: String) -> bool {
        let args: Value = if args.trim().is_empty() {
            Value::Null
        } else {
            match serde_json::from_str(&args) {
                Ok(args) => args,
                Err(_) => return false,
            }
        };
        if name.contains(':') { self.run_plugin_command(&name, args) } else { self.run_app_command(&name, &args) }
    }

    /// A command a person ran (a QuickMenu button, a key, a gesture), before the app does it: the
    /// plugins stepping in on it told (`commands.wrap`, `commands.replace`). True: the app does its
    /// own now, and tells [`Plugins::command_done`] after; false: a plugin replaced it, and the
    /// app's own comes back through [`Plugins::take_commands`] if the plugin lets it go ahead, fails
    /// on it or takes too long. False too for one not done with an editor open over the artwork (Crop
    /// and Resize, the drawing guide's): nothing comes of it.
    pub fn dispatch(&self, command: AppCommand) -> bool {
        if self.open_artwork().is_some_and(|artwork| !artwork.takes_command(&command)) {
            return false;
        }
        if !self.dispatcher.any() {
            return true;
        }
        let Some((name, args)) = crate::commands::named(&command) else { return true };
        let dispatch = self.dispatcher.dispatch(name, &args);
        if let Some(call) = dispatch.call {
            self.instead.lock().unwrap_or_else(|e| e.into_inner()).insert(call, command);
            // one that doesn't answer in time lets the app's own go ahead
            let (me, budget) = (self.me.clone(), self.instead_budget());
            let waits = std::thread::Builder::new().name("plugin command".into()).spawn(move || {
                std::thread::sleep(budget);
                if let Some(plugins) = me.upgrade() {
                    let late = plugins.dispatcher.overdue(budget);
                    plugins.go_ahead(late);
                }
            });
            if waits.is_err() {
                self.go_ahead(self.dispatcher.overdue(Duration::ZERO));
            }
        }
        self.post_dispatched(dispatch.messages);
        dispatch.run_own
    }

    /// The app did its own of `command`, one a person ran ([`Plugins::dispatch`]): the plugins
    /// wrapping it told.
    pub fn command_done(&self, command: AppCommand) {
        if !self.dispatcher.any() {
            return;
        }
        if let Some((name, args)) = crate::commands::named(&command) {
            let after = self.dispatcher.done(name, &args);
            self.post_dispatched(after);
        }
    }

    /// The app's commands plugins ran since this was last asked, in order, for the app to do as its
    /// QuickMenu's buttons and its keyboard's shortcuts do them (without those not done with an
    /// editor open over the artwork, as [`Plugins::dispatch`]).
    pub fn take_commands(&self) -> Vec<AppCommand> {
        let mut commands = std::mem::take(&mut *self.commands_queue.lock().unwrap_or_else(|e| e.into_inner()));
        if !commands.is_empty()
            && let Some(artwork) = self.open_artwork()
        {
            commands.retain(|command| artwork.takes_command(command));
        }
        commands
    }

    /// The app's way to do what plugins ask that only it can (see [`PluginPlatform`]).
    pub fn use_platform(&self, platform: Arc<dyn PluginPlatform>) {
        *self.platform.lock().unwrap_or_else(|e| e.into_inner()) = Some(Platform(platform));
    }

    /// The file picked for plugin `plugin`'s request `request` (none: the picker was cancelled):
    /// copied into the plugin's folder (`picked/`) and the plugin told.
    pub fn file_picked(&self, plugin: String, request: u64, name: String, bytes: Option<Vec<u8>>) {
        let Some(host) = self.hooks.v2_host(&plugin) else { return };
        let mut files = Vec::new();
        if let (Some(bytes), Some(store)) = (bytes, self.store.as_deref()) {
            let path = format!("picked/{}", plain_name(&name));
            let to = store.join(&plugin).join(crate::plugin_v2::DATA).join(&path);
            let written =
                to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| crate::storage::write(&to, &bytes));
            if written.is_ok() {
                files.push(json!({ "name": name, "path": path }));
            }
        }
        host.post(json!({ "type": "picked", "request": request, "files": files }));
    }

    /// The files picked for plugin `plugin`'s request `request` (none: the picker was cancelled):
    /// each copied into the plugin's folder (`picked/<request>/`), never through memory, and the
    /// plugin told. The copies the app made to hand over are its own to delete.
    pub fn files_picked(&self, plugin: String, request: u64, files: Vec<PickedFile>) {
        let Some(host) = self.hooks.v2_host(&plugin) else { return };
        let mut told = Vec::new();
        if let Ok(mut sizes) = host.picked_sizes.lock() {
            // (those of a pick before this one were read by now, or never will be)
            sizes.clear();
        }
        for (i, file) in files.iter().take(MOST_PICKED).enumerate() {
            let Some(store) = self.store.as_deref() else { break };
            let path = format!("picked/{request}/{i}-{}", plain_name(&file.name));
            let to = store.join(&plugin).join(crate::plugin_v2::DATA).join(&path);
            let small = std::fs::metadata(&file.path).is_ok_and(|m| m.len() <= MOST_PICKED_BYTES);
            let copied = small
                && to
                    .parent()
                    .map_or(Ok(()), std::fs::create_dir_all)
                    .and_then(|()| std::fs::copy(&file.path, &to).map_err(crate::storage::noted))
                    .inspect_err(|e| log::warn!("a file picked for a plugin wasn't handed to it: {e}"))
                    .is_ok();
            if copied {
                let mut entry = json!({ "name": file.name, "path": path });
                if file.width > 0
                    && file.height > 0
                    && let Ok(mut sizes) = host.picked_sizes.lock()
                {
                    sizes.insert(path.clone(), [file.width as f32, file.height as f32]);
                }
                if let Some(entry) = entry.as_object_mut().filter(|_| file.width > 0 && file.height > 0) {
                    entry.insert("width".into(), file.width.into());
                    entry.insert("height".into(), file.height.into());
                }
                told.push(entry);
            }
        }
        host.post(json!({ "type": "picked", "request": request, "files": told }));
    }

    /// Whether the file plugin `plugin` had saved (`files.save`, request `request`) was: the plugin
    /// told.
    pub fn file_saved(&self, plugin: String, request: u64, saved: bool) {
        let Some(host) = self.hooks.v2_host(&plugin) else { return };
        host.post(json!({ "type": "saved", "request": request, "saved": saved }));
    }

    /// The folder picked for plugin `plugin`'s request `request` (`files.pick_folder`) at
    /// `location`, shown as `name`, or none if the picker was cancelled: granted to the plugin and
    /// kept with it (a row on its card takes it back), and the plugin told its handle, as a
    /// `folder_picked` message. Nothing for a plugin that stopped meanwhile.
    pub fn folder_picked(&self, plugin: String, request: u64, location: Option<String>, name: String) {
        let Some(host) = self.hooks.v2_host(&plugin) else { return };
        let location = location.filter(|l| !l.trim().is_empty() && !l.contains('\0'));
        let label = folder_label(&name);
        let told = match self.store.as_deref() {
            Some(store) => {
                let picked = location.as_deref().map(|l| (l, label.as_str()));
                craft_plugin_host::folders::picked(&crate::plugin_api::AppStorage, store, &plugin, request, picked)
            }
            None => json!({ "type": "folder_picked", "request": request, "folder": null }),
        };
        host.post(told);
        self.hooks.bump();
    }

    /// Whether Restricted mode is on: plugins from outside the app don't run.
    pub fn restricted(&self) -> bool {
        self.is_restricted()
    }

    /// Whether plugin `id` is kept on while Restricted mode holds it off (it isn't running, and
    /// is on again when Restricted mode is turned off).
    pub(crate) fn kept_on_while_restricted(&self, id: &str) -> bool {
        self.listed().restricted_on.contains(id)
    }

    /// Turns Restricted mode on or off, written down for the next start. On, every plugin from
    /// outside the app stops at once (what each had set kept); off, those that were on start again.
    /// False if it couldn't be written down (it is as asked meanwhile).
    pub fn set_restricted(&self, on: bool) -> bool {
        let kept = self.store.as_deref().is_none_or(|store| write_restricted(store, on));
        self.restricted.store(on, Ordering::Relaxed);
        let mut list = self.listed();
        if on {
            self.hold_community(&mut list);
        } else {
            let ids: Vec<String> = list.files.iter().map(|p| p.id.clone()).collect();
            let was_on = std::mem::take(&mut list.restricted_on);
            let Listed { files, shapes, .. } = &mut *list;
            for id in ids {
                let Some(plugin) = files.iter_mut().find(|p| p.id == id) else { continue };
                if plugin.problem.as_deref() == Some(RESTRICTED_NOTE) {
                    plugin.problem = None;
                    plugin.on = was_on.contains(&id);
                    self.start(plugin, shapes.get(&id));
                }
            }
        }
        drop(list);
        self.hooks.bump();
        kept
    }

    /// What turning Restricted mode off asks first.
    pub fn full_access_warning(&self) -> String {
        crate::tr(FULL_ACCESS_WARNING).to_owned()
    }

    /// What to ask on this start, if the app last ended in the foreground with plugins running:
    /// whether to start with them off. Until it's answered ([`Plugins::answer_safe_mode`]), they
    /// don't start.
    pub fn safe_mode_offer(&self) -> Option<SafeModeOffer> {
        let ids = self.safe().offer.clone()?;
        let names: Vec<String> = {
            let list = self.listed();
            ids.iter().filter_map(|id| list.files.iter().find(|p| p.id == *id).map(|p| p.name.clone())).collect()
        };
        let names_told = match names.split_last() {
            None => crate::tr("some plugins").to_owned(),
            Some((name, [])) => name.clone(),
            Some((last, rest)) => crate::trf("{0} and {1}", &[("0", &rest.join(", ")), ("1", last)]),
        };
        let message = crate::trf(
            "ProCraft closed unexpectedly while these plugins were on: {0}. Start with them turned off? You can turn each on again on the Plugins page.",
            &[("0", &names_told)],
        );
        Some(SafeModeOffer { ids, names, message })
    }

    /// The answer to [`Plugins::safe_mode_offer`]: `turn_off` switches those plugins off (the keys to
    /// write `false` under, where on and off are kept), else they start as usual.
    pub fn answer_safe_mode(&self, turn_off: bool) -> Vec<String> {
        let Some(ids) = self.safe().offer.take() else { return Vec::new() };
        let mut keys = Vec::new();
        {
            let mut list = self.listed();
            let Listed { files, shapes, .. } = &mut *list;
            for id in &ids {
                let Some(plugin) = files.iter_mut().find(|p| p.id == *id) else { continue };
                if turn_off {
                    plugin.on = false;
                    self.take_off(id);
                    keys.push(plugin.on_key.clone());
                } else {
                    self.start(plugin, shapes.get(id));
                }
            }
        }
        self.note_live();
        self.hooks.bump();
        keys
    }

    /// The app came to the foreground (`true`), or went to the background or is closing as it
    /// should (`false`): the note safe mode reads is kept, or cleared.
    pub fn set_foreground(&self, foreground: bool) {
        self.safe().foreground = foreground;
        self.note_live();
    }
}

/// Safe mode as a start finds it: the plugins noted as running (`live`) that are `here` still are
/// held until the app asks about them, unless it ended to be `updated`.
pub(crate) fn safe_at_start(live: Vec<String>, updated: bool, here: impl Fn(&str) -> bool) -> SafeMode {
    let held: Vec<String> = live.iter().filter(|id| !updated && here(id)).cloned().collect();
    SafeMode { offer: (!held.is_empty()).then_some(held), foreground: false, noted: live }
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft_plugin_host::trust::{LIVE_FILE, RESTRICTED_FILE};

    #[test]
    fn an_app_ended_to_be_updated_starts_its_plugins_without_asking() {
        let live = || vec!["jane.grid".to_owned(), "bob.gone".to_owned()];
        let here = |id: &str| id == "jane.grid";
        assert_eq!(safe_at_start(live(), false, here).offer, Some(vec!["jane.grid".to_owned()]));
        let after = safe_at_start(live(), true, here);
        // (the note in the folder is still the old one, so it is written again)
        assert_eq!((after.offer, after.noted), (None, live()));
    }

    #[test]
    fn only_on_and_off_are_read_as_restricted_mode() {
        let dir = std::env::temp_dir().join(format!("procraft-restricted-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(read_restricted(&dir), None);
        assert!(write_restricted(&dir, true));
        assert_eq!(read_restricted(&dir), Some(true));
        assert!(write_restricted(&dir, false));
        assert_eq!(read_restricted(&dir), Some(false));
        std::fs::write(dir.join(RESTRICTED_FILE), "maybe").unwrap();
        assert_eq!(read_restricted(&dir), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_live_note_keeps_only_ids() {
        let dir = std::env::temp_dir().join(format!("procraft-live-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(read_live(&dir).is_empty());
        std::fs::write(dir.join(LIVE_FILE), "jane.grid\n\nnot an id\nbob.tools\n").unwrap();
        assert_eq!(read_live(&dir), ["jane.grid", "bob.tools"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
