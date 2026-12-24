//! Keyboard shortcuts: pick one of the app's shortcuts and press the new keys for it. It's a plugin,
//! not part of the app: `tools/pack_plugin.py` makes a `.procraft-plugin` file of it.
//!
//! A version 2 plugin (`docs/plugins/v2.md`). Two copies of this code run. The one behind the
//! `key_shortcut` door is told the app's shortcuts as it starts (what each does and the keys that do
//! it by default), handed what is bound (`doors.give`), and asked about every press on the canvas
//! before the app's own shortcuts see it. The other shows the panel, and keeps what is bound: the
//! first time, from what the version 1 file kept.
//!
//! Each press bound to a shortcut anew is taken as that shortcut's own key, and a key a shortcut no
//! longer has does nothing; anything else is left as it is. Its panel lists the shortcuts with their keys now, a
//! group at a time; one tapped asks for the next key press, and has a way back to its keys as they
//! came, or none. What it binds it keeps, so it holds through a restart; turned off, every key is
//! as it came again.
//!
//! The app tells it the view's own moves too (zooming, fitting, turning and panning the canvas),
//! which have no keys as they come: each by a press no keyboard sends, which a key bound to it is
//! taken as. A turn goes by a step it keeps, chosen where the turning shortcuts take their keys.
//!
//! So with the drags the app has (sizing the brush): each is taken from a drag on the canvas with the
//! modifier keys given it held, which the app tells as a press of the key "drag". Sizing the brush
//! comes with two of those here ([`SIZE_KEYS`]), as the app itself has none for it; its panel waits
//! for modifier keys held and let go.

use std::sync::{Mutex, MutexGuard};

use kit::app::Panel;
use kit::keys::{Press, Shortcut, Taken};
use procraft_plugin::serde_json::{Value, json};
use procraft_plugin::{Message, base64, call, doors, storage};

kit::key_shortcut!(|press| state().bindings.taken(press), |press| state().bindings.keys_for(press));
kit::key_shortcuts!(|list| state().bindings.told(list));
kit::kept!(|data| state().bindings.read(data));

/// What is bound, kept: under this in its storage, as [`Bindings::written`] writes it.
const BOUND: &str = "bound";
/// Its panel's name.
const PANEL: &str = "shortcuts";

/// What is bound, as it was kept; the first time, as the version 1 file kept it.
fn kept() -> procraft_plugin::Result<String> {
    if let Some(kept) = storage::get(BOUND)? {
        return Ok(kept.as_str().unwrap_or_default().to_owned());
    }
    let before = call("storage.version_1", &Value::Null)?;
    let before = before.get("data").and_then(Value::as_str).and_then(base64::decode).unwrap_or_default();
    let before = String::from_utf8_lossy(&before).into_owned();
    storage::set(BOUND, before.as_str().into())?;
    Ok(before)
}

/// `bound` handed to the copy behind the door.
fn give(bound: &[u8]) -> procraft_plugin::Result<()> {
    call("doors.give", &json!({ "data": base64::encode(bound) })).map(|_| ())
}

/// The app's shortcuts, its drags too.
fn shortcuts() -> procraft_plugin::Result<Vec<Shortcut>> {
    let listed = call("shortcuts.list", &json!({ "drags": true }))?;
    let text = |s: &Value, name: &str| s.get(name).and_then(Value::as_str).unwrap_or_default().to_owned();
    let read = |s: &Value| Shortcut {
        group: text(s, "group"),
        does: text(s, "does"),
        presses: s
            .get("presses")
            .and_then(Value::as_array)
            .map(|presses| presses.iter().filter_map(|p| Press::read(p.as_str()?)).collect())
            .unwrap_or_default(),
        fixed: s.get("fixed").and_then(Value::as_bool).unwrap_or(false),
    };
    Ok(listed.as_array().map(|all| all.iter().map(read).collect()).unwrap_or_default())
}

#[derive(Default)]
struct KeyboardShortcuts;

impl procraft_plugin::Plugin for KeyboardShortcuts {
    fn start(&mut self) -> procraft_plugin::Result<()> {
        let kept = kept()?;
        state().bindings.read(kept.as_bytes());
        // what is bound first, so the door answers by it from the first key it is asked about
        give(kept.as_bytes())?;
        doors::open("key_shortcut")
    }

    fn command(&mut self, name: &str, _args: Value) {
        if name != "change" {
            return;
        }
        // the list from its first page, what it binds as it is
        let mut state = state();
        *state = State { bindings: std::mem::take(&mut state.bindings), ..State::new() };
        // (told again: in the language the app shows now)
        if let Ok(shortcuts) = shortcuts() {
            state.bindings.told(shortcuts);
        }
        state.show(false);
    }

    fn panel(&mut self, _panel: &str, key: Option<&str>, value: f64) {
        if let Some(row) = key.and_then(Row::named) {
            state().touched(row, value as f32);
        }
    }

    fn other(&mut self, message: Message) {
        let Message::Other(told) = message else { return };
        if told.get("type").and_then(Value::as_str) == Some("key")
            && let Some(press) = told.get("press").and_then(Value::as_str).and_then(Press::read)
        {
            state().pressed(press);
        }
    }
}

procraft_plugin::export!(KeyboardShortcuts);

/// The app asks about drags with modifier keys held too, a plugin having this.
#[unsafe(no_mangle)]
pub extern "C" fn procraft_key_drags() {}

/// The most shortcuts a page of the panel lists: with its group, Reset all and a note, a panel's 16
/// rows.
const PAGE: usize = 13;
/// The most words a label, and a choice's option, may have.
const LABEL: usize = 40;
const OPTION: usize = 24;

/// What the presses of the view's own moves start with: presses no keyboard sends, shown as none.
const VIEW: &str = "view:";
/// What the view's turning presses start with, the degrees after it (below 0: back).
const TURN: &str = "view:turn:";
/// What the presses of the app's drags start with (presses no keyboard sends either), the one sizing
/// the brush, and the key a drag with modifier keys held is told as.
const DRAGGED: &str = "drag:";
const SIZE: &str = "drag:brush-size";
const DRAG: &str = "drag";
/// The drags that size the brush until it is bound anew: the app does nothing of its own with
/// either's keys as it paints.
const SIZE_KEYS: [&str; 2] = ["shift+drag", "command+alt+drag"];
/// The steps a turn may go by (degrees), and the one it goes by as it comes.
const TURN_STEPS: [u32; 6] = [5, 10, 15, 30, 45, 90];
const TURN_STEP: u32 = 15;
/// What the step is kept under, among what it binds: no press reads so.
const STEP_KEPT: &str = "Turn step";

/// Whether `press` is a view's own move, or a drag of the app's: no keyboard sends it.
fn is_unsent(press: &Press) -> bool {
    press.key.starts_with(VIEW) || press.key.starts_with(DRAGGED)
}

/// Whether `shortcut` is a drag, given modifier keys rather than a key press.
fn is_drag(shortcut: &Shortcut) -> bool {
    shortcut.presses.first().is_some_and(|p| p.key.starts_with(DRAGGED))
}

/// The keys `shortcut` has until it is bound anew: a keyboard's that the app has for it, or for
/// sizing the brush, this plugin's own.
fn as_it_came(shortcut: &Shortcut) -> Vec<Press> {
    if shortcut.presses.first().is_some_and(|p| p.key == SIZE) {
        return SIZE_KEYS.iter().filter_map(|keys| Press::read(keys)).collect();
    }
    sent(&shortcut.presses)
}

/// Those of `presses` a keyboard sends.
fn sent(presses: &[Press]) -> Vec<Press> {
    presses.iter().filter(|p| !is_unsent(p)).cloned().collect()
}

/// Whether the shortcut named `named` turns the canvas: back (true) if its degrees are below 0.
fn turns(named: &str) -> Option<bool> {
    let degrees: i32 = named.strip_prefix(TURN)?.parse().ok()?;
    Some(degrees < 0)
}

/// The app's shortcuts with each one's name (see [`name`], worked out once as they are told: a
/// press looks through them all), and those bound anew: each by its name, with its keys now; and
/// the step a turn goes by (degrees).
struct Bindings {
    shortcuts: Vec<Shortcut>,
    names: Vec<Option<String>>,
    bound: Vec<(String, Vec<Press>)>,
    turn_step: u32,
}

impl Default for Bindings {
    fn default() -> Bindings {
        Bindings::new()
    }
}

impl Bindings {
    const fn new() -> Bindings {
        Bindings { shortcuts: Vec::new(), names: Vec::new(), bound: Vec::new(), turn_step: TURN_STEP }
    }

    /// The app's shortcuts as it tells them, their names with them.
    fn told(&mut self, shortcuts: Vec<Shortcut>) {
        self.names = shortcuts.iter().map(name).collect();
        self.shortcuts = shortcuts;
    }

    /// The name of shortcut `at`, if it has one.
    fn name_of(&self, at: usize) -> Option<&str> {
        self.names.get(at).and_then(Option::as_deref)
    }

    /// Whether a shortcut is named `named`.
    fn known(&self, named: &str) -> bool {
        self.names.iter().any(|n| n.as_deref() == Some(named))
    }
}

/// A shortcut's name here: its first key as it came. One with no key, or kept as it is, has none.
fn name(shortcut: &Shortcut) -> Option<String> {
    (!shortcut.fixed).then(|| shortcut.presses.first().map(Press::text)).flatten()
}

impl Bindings {
    /// The shortcut a press is a key of as it came, if one can be bound anew.
    fn came_with(&self, press: &Press) -> Option<usize> {
        self.shortcuts.iter().position(|s| !s.fixed && s.presses.contains(press))
    }

    /// The keys bound anew to the shortcut named `name`, if it has been.
    fn bound_to(&self, name: &str) -> Option<&Vec<Press>> {
        self.bound.iter().find(|(n, _)| n == name).map(|(_, presses)| presses)
    }

    /// The keys shortcut `at` has now (a keyboard's: a view's own move as it came has none).
    fn now(&self, at: usize) -> Vec<Press> {
        let Some(shortcut) = self.shortcuts.get(at) else { return Vec::new() };
        match self.name_of(at).and_then(|n| self.bound_to(n)) {
            Some(presses) => presses.clone(),
            None => as_it_came(shortcut),
        }
    }

    /// The press that does what the shortcut named `named` does: its first key as it came, or for a
    /// turn, the turn by the step chosen.
    fn done_by(&self, named: &str) -> Option<Press> {
        match turns(named) {
            Some(back) => Press::read(&format!("{TURN}{}{}", if back { "-" } else { "" }, self.turn_step)),
            None => Press::read(named),
        }
    }

    /// What `press` is taken as: a key bound anew to a shortcut is that shortcut's first key as it
    /// came, and a key a shortcut had and doesn't now is none (with Shift too, where the app takes a
    /// key with Shift as it is without it). Anything else is as it is.
    fn taken(&self, press: &Press) -> Taken {
        for (named, presses) in &self.bound {
            if presses.contains(press) && self.known(named) {
                return self.done_by(named).map_or(Taken::AsItIs, Taken::As);
            }
        }
        // a drag nothing is bound to: one still as it came, if it came with these keys
        if press.key == DRAG {
            let came = |s: &&Shortcut| is_drag(s) && as_it_came(s).contains(press);
            let named = self.shortcuts.iter().find(came).and_then(name);
            let as_before = named.filter(|named| self.bound_to(named).is_none());
            return as_before.and_then(|named| self.done_by(&named)).map_or(Taken::AsItIs, Taken::As);
        }
        let gone = |press: &Press| {
            self.came_with(press).is_some_and(|at| self.name_of(at).is_some_and(|n| self.bound_to(n).is_some()))
        };
        if self.came_with(press).is_some() {
            return if gone(press) { Taken::Nothing } else { Taken::AsItIs };
        }
        if press.shift && gone(&press.without_shift()) { Taken::Nothing } else { Taken::AsItIs }
    }

    /// The keys that now do what `press` does as it came: none if it is as it came.
    fn keys_for(&self, press: &Press) -> Option<Vec<Press>> {
        let at = self.came_with(press)?;
        let bound = self.bound_to(self.name_of(at)?).cloned();
        bound.or_else(|| self.shortcuts.get(at).filter(|s| is_drag(s)).map(as_it_came))
    }

    /// `press` bound to shortcut `at`, in place of the keys it had: what it was taken from, if it
    /// was another shortcut's; or why it can't be (a key the app keeps as it is).
    fn bind(&mut self, at: usize, press: Press) -> Result<Option<String>, String> {
        if let Some(kept) = self.shortcuts.iter().find(|s| s.fixed && s.presses.contains(&press)) {
            return Err(kit::message!("That key stays as it is: {0}.", kept.does));
        }
        let Some(named) = self.name_of(at).map(str::to_owned) else { return Ok(None) };
        let mut from = None;
        // another shortcut with it gives it up, keeping its other keys
        for other in 0..self.shortcuts.len() {
            let Some(other_name) = self.name_of(other).map(str::to_owned) else { continue };
            if other == at || !self.now(other).contains(&press) {
                continue;
            }
            let left: Vec<Press> = self.now(other).into_iter().filter(|p| *p != press).collect();
            self.set(&other_name, left);
            from = self.shortcuts.get(other).map(|s| s.does.clone());
        }
        self.set(&named, vec![press]);
        Ok(from)
    }

    /// Shortcut `at` with no keys.
    fn unbind(&mut self, at: usize) {
        if let Some(named) = self.name_of(at).map(str::to_owned) {
            self.set(&named, Vec::new());
        }
    }

    /// Shortcut `at` with its keys as they came, taken back from any other bound to them.
    fn reset(&mut self, at: usize) {
        let Some(shortcut) = self.shortcuts.get(at).cloned() else { return };
        let Some(named) = self.name_of(at).map(str::to_owned) else { return };
        self.bound.retain(|(n, _)| *n != named);
        let came = as_it_came(&shortcut);
        for (_, presses) in &mut self.bound {
            presses.retain(|p| !came.contains(p));
        }
        self.settle();
    }

    /// The shortcut named `named` with `presses` for keys.
    fn set(&mut self, named: &str, presses: Vec<Press>) {
        match self.bound.iter_mut().find(|(n, _)| n == named) {
            Some((_, now)) => *now = presses,
            None => self.bound.push((named.to_owned(), presses)),
        }
        self.settle();
    }

    /// A shortcut back to its keys as they came is no longer bound anew.
    fn settle(&mut self) {
        let (shortcuts, names) = (&self.shortcuts, &self.names);
        self.bound.retain(|(named, presses)| {
            let came = names.iter().position(|n| n.as_deref() == Some(named.as_str()));
            came.and_then(|at| shortcuts.get(at))
                .is_none_or(|s| if is_drag(s) { as_it_came(s) != *presses } else { s.presses != *presses })
        });
    }

    /// What it binds, to keep: a line a shortcut, its name, a tab, then its keys a space apart; and
    /// a turn's step, if it isn't as it came, under [`STEP_KEPT`].
    fn written(&self) -> Vec<u8> {
        let mut lines: Vec<String> = self
            .bound
            .iter()
            .map(|(named, presses)| {
                let keys: Vec<String> = presses.iter().map(Press::text).collect();
                format!("{named}\t{}", keys.join(" "))
            })
            .collect();
        if self.turn_step != TURN_STEP {
            lines.push(format!("{STEP_KEPT}\t{}", self.turn_step));
        }
        lines.join("\n").into_bytes()
    }

    /// What it kept, as [`Bindings::written`] writes it, each line that reads as one.
    fn read(&mut self, data: &[u8]) {
        let text = String::from_utf8_lossy(data);
        let step = text.lines().find_map(|line| line.strip_prefix(STEP_KEPT)?.strip_prefix('\t')?.parse().ok());
        self.turn_step = step.filter(|s| TURN_STEPS.contains(s)).unwrap_or(TURN_STEP);
        self.bound = text
            .lines()
            .filter_map(|line| {
                let (named, keys) = line.split_once('\t')?;
                Press::read(named)?;
                Some((named.to_owned(), Press::read_all(keys)))
            })
            .collect();
    }
}

/// What a row of the panel shown does when tapped.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Row {
    Page,
    Shortcut(usize),
    ResetAll,
    AsItCame,
    NoKeys,
    Back,
    TurnStep,
    Nothing,
}

impl Row {
    /// Each row but a shortcut's by the key a touch on it is told with.
    const NAMED: [(&'static str, Row); 6] = [
        ("page", Row::Page),
        ("reset_all", Row::ResetAll),
        ("as_it_came", Row::AsItCame),
        ("no_keys", Row::NoKeys),
        ("back", Row::Back),
        ("turn_step", Row::TurnStep),
    ];

    /// The key a touch on it is told with: by what it does, so one on a row of a panel that has
    /// changed since does what it said. None for one that does nothing.
    fn key(self) -> Option<String> {
        match self {
            Row::Shortcut(at) => Some(format!("shortcut_{at}")),
            _ => Row::NAMED.iter().find(|(_, row)| *row == self).map(|(key, _)| (*key).to_owned()),
        }
    }

    /// The row of that key.
    fn named(key: &str) -> Option<Row> {
        match key.strip_prefix("shortcut_") {
            Some(at) => at.parse().ok().map(Row::Shortcut),
            None => Row::NAMED.iter().find(|(named, _)| *named == key).map(|(_, row)| *row),
        }
    }
}

/// The panel: which page it shows, the shortcut waiting for its new keys, a note to show, and what
/// its rows do.
struct State {
    bindings: Bindings,
    page: usize,
    waiting: Option<usize>,
    note: Option<String>,
    rows: Vec<Row>,
}

static STATE: Mutex<State> = Mutex::new(State::new());

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// `text` cut to `most` characters, an ellipsis ending what was cut.
fn short(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_owned();
    }
    let mut cut: String = text.chars().take(most - 1).collect();
    cut.push('…');
    cut
}

impl State {
    const fn new() -> State {
        State { bindings: Bindings::new(), page: 0, waiting: None, note: None, rows: Vec::new() }
    }

    /// The pages, by name: each group's shortcuts that can be bound anew, [`PAGE`] at most a page
    /// (a group of more goes on over pages of its own), eight pages at most.
    fn pages(&self) -> Vec<(String, Vec<usize>)> {
        let mut groups: Vec<(&str, Vec<usize>)> = Vec::new();
        let named = |at: &usize| self.bindings.name_of(*at).is_some();
        for (at, shortcut) in self.bindings.shortcuts.iter().enumerate().filter(|(at, _)| named(at)) {
            match groups.iter_mut().find(|(group, _)| *group == shortcut.group) {
                Some((_, rows)) => rows.push(at),
                None => groups.push((&shortcut.group, vec![at])),
            }
        }
        let mut pages = Vec::new();
        for (group, rows) in groups {
            for (i, part) in rows.chunks(PAGE).enumerate() {
                let title = if i == 0 { group.to_owned() } else { format!("{group} {}", i + 1) };
                pages.push((short(&title, OPTION), part.to_vec()));
            }
        }
        pages.truncate(8);
        pages
    }

    /// Shows the panel as it stands: a shortcut's own, while one waits for its keys, else the list.
    /// `again` after a touch on it: not if it was closed meanwhile.
    fn show(&mut self, again: bool) {
        let _ = call("ui.show_panel", &self.described(again));
    }

    /// What [`State::show`] shows: the panel, each row with its key.
    fn described(&mut self, again: bool) -> Value {
        let shown = match self.waiting {
            Some(at) => self.waiting_panel(at),
            None => self.list_panel(),
        };
        let mut panel: Value = procraft_plugin::serde_json::from_str(&shown.json()).unwrap_or(Value::Null);
        if let Some(rows) = panel.get_mut("rows").and_then(Value::as_array_mut) {
            for (row, does) in rows.iter_mut().zip(&self.rows) {
                if let (Some(row), Some(key)) = (row.as_object_mut(), does.key()) {
                    row.insert("key".to_owned(), key.into());
                }
            }
        }
        if let Some(panel) = panel.as_object_mut() {
            panel.insert("id".to_owned(), PANEL.into());
            panel.insert("key_drags".to_owned(), true.into());
            panel.insert("if_open".to_owned(), again.into());
        }
        panel
    }

    fn list_panel(&mut self) -> Panel {
        let pages = self.pages();
        self.page = self.page.min(pages.len().saturating_sub(1));
        let mut panel = Panel::new(kit::message!("Keyboard shortcuts"));
        self.rows.clear();
        if pages.is_empty() {
            self.rows.push(Row::Nothing);
            return panel.text(kit::message!("There are no shortcuts to change."));
        }
        let names: Vec<&str> = pages.iter().map(|(name, _)| name.as_str()).collect();
        panel = panel.choice(kit::message!("Shortcuts"), &names, self.page);
        self.rows.push(Row::Page);
        for &at in pages.get(self.page).map(|(_, rows)| rows.as_slice()).unwrap_or_default() {
            panel = panel.keys(&self.label(at), &self.bindings.now(at));
            self.rows.push(Row::Shortcut(at));
        }
        if !self.bindings.bound.is_empty() {
            panel = panel.button(kit::message!("Reset all"));
            self.rows.push(Row::ResetAll);
        }
        if let Some(note) = &self.note {
            panel = panel.text(note);
            self.rows.push(Row::Nothing);
        }
        panel
    }

    /// What shortcut `at` does, as its row in the list says: a turn with its step.
    fn label(&self, at: usize) -> String {
        let Some(shortcut) = self.bindings.shortcuts.get(at) else { return String::new() };
        if self.bindings.name_of(at).and_then(turns).is_some() {
            return short(&format!("{} ({}°)", shortcut.does, self.bindings.turn_step), LABEL);
        }
        short(&shortcut.does, LABEL)
    }

    fn waiting_panel(&mut self, at: usize) -> Panel {
        let Some(shortcut) = self.bindings.shortcuts.get(at) else { return self.list_panel() };
        let mut panel = Panel::new(&short(&shortcut.does, LABEL))
            .text(if is_drag(shortcut) {
                kit::message!("Hold Shift, Ctrl (⌘) or Alt (⌥), or some together, and let go. Escape goes back.")
            } else {
                kit::message!("Press the new keys. Escape goes back.")
            })
            .keys(kit::message!("Now"), &self.bindings.now(at))
            .keys(kit::message!("As it came"), &as_it_came(shortcut))
            .button(kit::message!("No keys"))
            .button(kit::message!("Back"))
            .key_press();
        self.rows = vec![Row::Nothing, Row::Nothing, Row::AsItCame, Row::NoKeys, Row::Back];
        // a turn's step, for both ways round
        if self.bindings.name_of(at).and_then(turns).is_some() {
            let steps: Vec<String> = TURN_STEPS.iter().map(|s| format!("{s}°")).collect();
            let steps: Vec<&str> = steps.iter().map(String::as_str).collect();
            let chosen = TURN_STEPS.iter().position(|&s| s == self.bindings.turn_step).unwrap_or(0);
            panel = panel.choice(kit::message!("Step"), &steps, chosen);
            self.rows.push(Row::TurnStep);
        }
        if let Some(note) = &self.note {
            panel = panel.text(note);
            self.rows.push(Row::Nothing);
        }
        panel
    }

    /// What it binds kept for the next start, and handed to the copy behind the door.
    fn changed(&mut self) {
        let bound = self.bindings.written();
        let _ = storage::set(BOUND, String::from_utf8_lossy(&bound).as_ref().into());
        let _ = give(&bound);
    }

    fn touched(&mut self, doing: Row, value: f32) {
        match (doing, self.waiting) {
            (Row::Page, _) => {
                self.page = value.max(0.0) as usize;
                self.note = None;
            }
            (Row::Shortcut(at), _) => {
                self.waiting = Some(at);
                self.note = None;
            }
            (Row::ResetAll, _) => {
                self.bindings.bound.clear();
                self.changed();
                self.note = Some(kit::message!("Every shortcut is as it came.").to_owned());
            }
            (Row::AsItCame, Some(at)) => {
                self.bindings.reset(at);
                self.changed();
                self.waiting = None;
                self.note = None;
            }
            (Row::NoKeys, Some(at)) => {
                self.bindings.unbind(at);
                self.changed();
                self.waiting = None;
                self.note = None;
            }
            (Row::Back, _) => {
                self.waiting = None;
                self.note = None;
            }
            (Row::TurnStep, _) => {
                if let Some(&step) = TURN_STEPS.get(value.max(0.0) as usize) {
                    self.bindings.turn_step = step;
                    self.changed();
                }
            }
            _ => {}
        }
        self.show(true);
    }

    fn pressed(&mut self, press: Press) {
        let Some(at) = self.waiting else { return };
        if press == Press::new("escape") {
            self.waiting = None;
            self.note = None;
            self.show(true);
            return;
        }
        // a drag takes modifier keys alone, and nothing else does: it goes on asking
        if self.bindings.shortcuts.get(at).is_some_and(|s| is_drag(s) != (press.key == DRAG)) {
            self.show(true);
            return;
        }
        match self.bindings.bind(at, press) {
            Ok(from) => {
                self.changed();
                self.waiting = None;
                self.note = from.map(|does| kit::message!("Taken from {0}.", does));
            }
            Err(why) => self.note = Some(why),
        }
        self.show(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl State {
        /// Row `row` of the panel shown touched.
        fn tapped(&mut self, row: usize, value: f32) {
            let key = self.rows.get(row).and_then(|row| row.key()).unwrap_or_default();
            self.touched(Row::named(&key).unwrap_or(Row::Nothing), value);
        }
    }

    fn press(text: &str) -> Press {
        Press::read(text).unwrap()
    }

    /// The app's shortcuts, a few of them, as it tells them.
    fn bindings() -> Bindings {
        let told = "Edit\tUndo\tcommand+z\t0\n\
                    Edit\tDuplicate the layer\tj command+j\t0\n\
                    Tools\tHue, Saturation, Brightness\tu command+u\t0\n\
                    Tools\tPaint\tb\t0\n\
                    View\tTurn the canvas\tr shift+r\t1\n";
        let mut bindings = Bindings::new();
        bindings.told(kit::keys::read_shortcuts(told));
        bindings
    }

    #[test]
    fn as_it_came_every_press_is_as_it_is() {
        let b = bindings();
        for p in ["command+z", "j", "u", "q", "command+shift+z"] {
            assert_eq!(b.taken(&press(p)), Taken::AsItIs, "{p}");
            assert_eq!(b.keys_for(&press(p)), None, "{p}");
        }
    }

    #[test]
    fn a_key_bound_anew_does_its_shortcut_and_its_old_key_nothing() {
        let mut b = bindings();
        assert_eq!(b.bind(0, press("command+y")), Ok(None));
        assert_eq!(b.taken(&press("command+y")), Taken::As(press("command+z")));
        assert_eq!(b.taken(&press("command+z")), Taken::Nothing);
        assert_eq!(b.keys_for(&press("command+z")), Some(vec![press("command+y")]));
        // a shortcut of two keys bound anew loses both
        assert_eq!(b.bind(1, press("shift+d")), Ok(None));
        assert_eq!(b.taken(&press("j")), Taken::Nothing);
        assert_eq!(b.taken(&press("command+j")), Taken::Nothing);
        assert_eq!(b.taken(&press("shift+d")), Taken::As(press("j")));
        // the app takes B with Shift as B: gone with it
        b.unbind(3);
        assert_eq!(b.taken(&press("b")), Taken::Nothing);
        assert_eq!(b.taken(&press("shift+b")), Taken::Nothing);
        assert_eq!(b.keys_for(&press("b")), Some(Vec::new()));
    }

    #[test]
    fn a_key_taken_from_another_shortcut_leaves_it_its_others() {
        let mut b = bindings();
        assert_eq!(b.bind(0, press("u")), Ok(Some("Hue, Saturation, Brightness".to_owned())));
        assert_eq!(b.taken(&press("u")), Taken::As(press("command+z")));
        // Hue, Saturation, Brightness keeps Ctrl+U, which goes as its first key did
        assert_eq!(b.now(2), [press("command+u")]);
        assert_eq!(b.taken(&press("command+u")), Taken::As(press("u")));
        assert_eq!(b.keys_for(&press("u")), Some(vec![press("command+u")]));
        // back as it came, it takes its key back
        b.reset(2);
        assert_eq!(b.now(2), [press("u"), press("command+u")]);
        assert_eq!(b.now(0), Vec::<Press>::new());
        assert_eq!(b.taken(&press("u")), Taken::AsItIs);
        assert_eq!(b.taken(&press("command+z")), Taken::Nothing);
        b.reset(0);
        assert!(b.bound.is_empty());
    }

    #[test]
    fn a_key_the_app_keeps_can_t_be_bound() {
        let mut b = bindings();
        assert_eq!(b.bind(0, press("r")), Err(kit::message!("That key stays as it is: {0}.", "Turn the canvas")));
        assert!(b.bound.is_empty());
    }

    #[test]
    fn what_it_binds_is_kept_and_read_back() {
        let mut b = bindings();
        b.bind(0, press("command+y")).unwrap();
        b.unbind(3);
        let kept = b.written();
        let mut again = bindings();
        again.read(&kept);
        assert_eq!(again.bound, b.bound);
        assert_eq!(again.taken(&press("command+y")), Taken::As(press("command+z")));
        // what doesn't read is passed over
        again.read(b"nonsense\ncommand+x\tcommand+q\n");
        assert_eq!(again.bound, [("command+x".to_owned(), vec![press("command+q")])]);
        // a shortcut the app no longer has binds nothing
        assert_eq!(again.taken(&press("command+q")), Taken::AsItIs);
    }

    #[test]
    fn the_list_goes_a_group_a_page_and_a_tap_waits_for_keys() {
        let mut state = State { bindings: bindings(), ..State::new() };
        let pages = state.pages();
        let names: Vec<&str> = pages.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["Edit", "Tools"], "a group of kept keys has none to change");
        let json = state.list_panel().json();
        assert!(json.contains(r#""options":["Edit","Tools"],"chosen":0"#), "{json}");
        assert!(json.contains(r#"{"type":"keys","label":"Undo","keys":["command+z"]}"#), "{json}");
        assert_eq!(state.rows, [Row::Page, Row::Shortcut(0), Row::Shortcut(1)]);
        state.tapped(1, 1.0);
        assert_eq!(state.waiting, Some(0));
        assert!(state.waiting_panel(0).json().ends_with(r#""key_press":true}"#));
        state.pressed(press("command+y"));
        assert_eq!(state.waiting, None);
        assert_eq!(state.bindings.now(0), [press("command+y")]);
        // with something bound, Reset all
        let json = state.list_panel().json();
        assert!(json.contains("Reset all"), "{json}");
        state.tapped(state.rows.iter().position(|r| *r == Row::ResetAll).unwrap(), 1.0);
        assert!(state.bindings.bound.is_empty());
        // Escape goes back without binding
        state.tapped(1, 1.0);
        state.pressed(Press::new("escape"));
        assert_eq!(state.waiting, None);
        assert!(state.bindings.bound.is_empty());
    }

    /// A tablet's shortcuts, a few of them, with the view's own moves as the app tells them there.
    fn tablet() -> Bindings {
        let told = "Edit\tUndo\tcommand+z\t0\n\
                    Tools\tTransforming: move it left\tleft\t0\n\
                    View\tGrey view, to check values\tcommand+g\t0\n\
                    View\tZoom in\tview:zoom-in\t0\n\
                    View\tZoom out\tview:zoom-out\t0\n\
                    View\tFit the canvas\tview:fit\t0\n\
                    View\tTurn the canvas a step\tview:turn:15\t0\n\
                    View\tTurn it back a step\tview:turn:-15\t0\n\
                    View\tPan left\tview:pan-left\t0\n";
        let mut bindings = Bindings::new();
        bindings.told(kit::keys::read_shortcuts(told));
        bindings
    }

    /// Where the shortcut that does `does` is.
    fn at(b: &Bindings, does: &str) -> usize {
        b.shortcuts.iter().position(|s| s.does == does).unwrap()
    }

    #[test]
    fn the_view_s_own_moves_have_no_keys_until_bound_and_then_are_taken_as_their_press() {
        let mut b = tablet();
        let zoom = at(&b, "Zoom in");
        assert_eq!(b.now(zoom), Vec::<Press>::new());
        assert_eq!(b.taken(&press("command+=")), Taken::AsItIs);
        assert_eq!(b.keys_for(&press("view:zoom-in")), None);
        assert_eq!(b.bind(zoom, press("command+=")), Ok(None));
        assert_eq!(b.taken(&press("command+=")), Taken::As(press("view:zoom-in")));
        assert_eq!(b.now(zoom), [press("command+=")]);
        assert_eq!(b.keys_for(&press("view:zoom-in")), Some(vec![press("command+=")]));
        // an arrow taken from moving what is transformed
        let left = at(&b, "Pan left");
        assert_eq!(b.bind(left, press("left")), Ok(Some("Transforming: move it left".to_owned())));
        assert_eq!(b.taken(&press("left")), Taken::As(press("view:pan-left")));
        // back as it came: no keys again, and the arrow moves what is transformed
        b.reset(left);
        assert_eq!(b.now(left), Vec::<Press>::new());
        assert_eq!(b.taken(&press("left")), Taken::Nothing, "the arrow went with the binding");
        b.reset(at(&b, "Transforming: move it left"));
        assert_eq!(b.taken(&press("left")), Taken::AsItIs);
        // kept and read back
        let mut again = tablet();
        again.read(&b.written());
        assert_eq!(again.taken(&press("command+=")), Taken::As(press("view:zoom-in")));
    }

    /// A desktop's shortcuts, a few of them, with the drag that sizes the brush.
    fn desktop() -> Bindings {
        let told = "Edit\tUndo\tcommand+z\t0\n\
                    Brush size\tBigger by 10%\tshift+]\t0\n\
                    Brush size\tBrush size: drag\tdrag:brush-size\t0\n";
        let mut bindings = Bindings::new();
        bindings.told(kit::keys::read_shortcuts(told));
        bindings
    }

    #[test]
    fn the_drag_that_sizes_the_brush_comes_with_two_and_takes_the_one_bound() {
        let mut b = desktop();
        let size = at(&b, "Brush size: drag");
        let sized = Taken::As(press("drag:brush-size"));
        for keys in SIZE_KEYS {
            assert_eq!(b.taken(&press(keys)), sized, "{keys}");
        }
        assert_eq!(b.now(size), [press("shift+drag"), press("command+alt+drag")]);
        assert_eq!(b.keys_for(&press("drag:brush-size")), Some(b.now(size)));
        for keys in ["command+drag", "alt+drag", "command+shift+drag"] {
            assert_eq!(b.taken(&press(keys)), Taken::AsItIs, "{keys}");
        }
        assert!(b.written().is_empty());
        // bound anew: that one alone, kept and read back
        assert_eq!(b.bind(size, press("command+drag")), Ok(None));
        assert_eq!(b.taken(&press("command+drag")), sized);
        assert_eq!(b.taken(&press("shift+drag")), Taken::AsItIs, "it paints");
        let mut again = desktop();
        again.read(&b.written());
        assert_eq!(again.taken(&press("command+drag")), sized);
        assert_eq!(again.keys_for(&press("drag:brush-size")), Some(vec![press("command+drag")]));
        // with none; and as it came
        b.unbind(size);
        assert_eq!(b.taken(&press("shift+drag")), Taken::AsItIs);
        assert_eq!(b.keys_for(&press("drag:brush-size")), Some(Vec::new()));
        b.reset(size);
        assert_eq!(b.taken(&press("shift+drag")), sized);
        assert!(b.bound.is_empty());
        // an app with no such drag tells of none: every drag is as it is
        assert_eq!(tablet().taken(&press("shift+drag")), Taken::AsItIs);
    }

    #[test]
    fn a_drag_s_panel_takes_modifier_keys_alone_and_a_key_s_panel_none() {
        let mut state = State { bindings: desktop(), ..State::new() };
        let size = at(&state.bindings, "Brush size: drag");
        state.waiting = Some(size);
        let json = state.waiting_panel(size).json();
        assert!(json.contains("and let go") && json.contains(r#""key_press":true"#), "{json}");
        assert!(json.contains(r#""keys":["shift+drag","command+alt+drag"]"#), "{json}");
        state.pressed(press("command+k"));
        assert_eq!(state.waiting, Some(size), "still asking");
        state.pressed(press("alt+drag"));
        assert_eq!((state.waiting, state.bindings.now(size)), (None, vec![press("alt+drag")]));
        let undo = at(&state.bindings, "Undo");
        state.waiting = Some(undo);
        state.pressed(press("shift+drag"));
        assert_eq!(state.waiting, Some(undo));
        assert_eq!(state.bindings.now(undo), [press("command+z")]);
    }

    #[test]
    fn a_row_is_told_by_what_it_does_and_the_panel_asks_for_drags_too() {
        let mut state = State { bindings: desktop(), ..State::new() };
        for row in [Row::Page, Row::Shortcut(41), Row::ResetAll, Row::AsItCame, Row::NoKeys, Row::Back, Row::TurnStep] {
            assert_eq!(row.key().as_deref().and_then(Row::named), Some(row));
        }
        assert_eq!((Row::Nothing.key(), Row::named("shortcut_"), Row::named("gone")), (None, None, None));
        let list = state.described(false);
        assert_eq!((&list["id"], &list["if_open"]), (&json!(PANEL), &json!(false)));
        assert_eq!((&list["rows"][0]["key"], &list["rows"][1]["key"]), (&json!("page"), &json!("shortcut_0")));
        assert!(list.get("key_press").is_none(), "{list}");
        state.waiting = Some(0);
        let asking = state.described(true);
        assert_eq!((&asking["key_press"], &asking["key_drags"]), (&json!(true), &json!(true)));
        assert_eq!((&asking["if_open"], &asking["rows"][0].get("key")), (&json!(true), &None));
        assert_eq!(asking["rows"][3]["key"], json!("no_keys"));
    }

    #[test]
    fn a_turn_goes_by_the_step_chosen_both_ways_round_and_keeps_it() {
        let mut b = tablet();
        b.bind(at(&b, "Turn the canvas a step"), press("r")).unwrap();
        b.bind(at(&b, "Turn it back a step"), press("shift+r")).unwrap();
        assert_eq!(b.taken(&press("r")), Taken::As(press("view:turn:15")));
        assert_eq!(b.taken(&press("shift+r")), Taken::As(press("view:turn:-15")));
        b.turn_step = 10;
        assert_eq!(b.taken(&press("r")), Taken::As(press("view:turn:10")));
        assert_eq!(b.taken(&press("shift+r")), Taken::As(press("view:turn:-10")));
        let kept = b.written();
        assert!(String::from_utf8_lossy(&kept).ends_with("\nTurn step\t10"));
        let mut again = tablet();
        again.read(&kept);
        assert_eq!(again.turn_step, 10);
        assert_eq!(again.bound, b.bound, "the step is no binding");
        assert_eq!(again.taken(&press("shift+r")), Taken::As(press("view:turn:-10")));
        // a step it doesn't offer is the one it came with; as it came, it isn't written
        again.read(b"Turn step\t7");
        assert_eq!(again.turn_step, TURN_STEP);
        assert!(again.written().is_empty());
    }

    #[test]
    fn the_view_page_lists_the_moves_with_no_keys_and_a_turn_chooses_its_step() {
        let mut state = State { bindings: tablet(), ..State::new() };
        let pages = state.pages();
        let view = pages.iter().position(|(name, _)| name == "View").unwrap();
        state.list_panel();
        state.tapped(0, view as f32);
        let json = state.list_panel().json();
        assert!(json.contains(r#"{"type":"keys","label":"Zoom in","keys":[]}"#), "{json}");
        assert!(json.contains(r#"{"type":"keys","label":"Turn the canvas a step (15°)","keys":[]}"#), "{json}");
        assert!(!json.contains("view:"), "{json}");
        // tapped, a turn asks for its keys and offers its steps
        let turn = state.rows.iter().position(|r| *r == Row::Shortcut(at(&state.bindings, "Turn it back a step")));
        state.tapped(turn.unwrap(), 1.0);
        let json = state.waiting_panel(state.waiting.unwrap()).json();
        assert!(json.contains(r#"{"type":"keys","label":"As it came","keys":[]}"#), "{json}");
        assert!(json.contains(r#""label":"Step","options":["5°","10°","15°","30°","45°","90°"],"chosen":2"#), "{json}");
        let step = state.rows.iter().position(|r| *r == Row::TurnStep).unwrap();
        state.tapped(step, 1.0);
        assert_eq!(state.bindings.turn_step, 10);
        assert!(state.waiting.is_some(), "still asking for its keys");
        state.pressed(press("shift+r"));
        assert_eq!(state.bindings.taken(&press("shift+r")), Taken::As(press("view:turn:-10")));
        let json = state.list_panel().json();
        assert!(json.contains(r#""label":"Turn it back a step (10°)","keys":["shift+r"]"#), "{json}");
        // another shortcut's waiting panel has no step
        state.tapped(state.rows.iter().position(|r| *r == Row::Shortcut(at(&state.bindings, "Zoom in"))).unwrap(), 1.0);
        let json = state.waiting_panel(state.waiting.unwrap()).json();
        assert!(!json.contains("Step"), "{json}");
    }
}
