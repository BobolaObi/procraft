//! Keyboard shortcuts, moved to version 2 (`docs/plugins/v2.md`): its panel and every key are as its
//! version 1 file had them, and the keys someone bound on that file are bound after the update.

use super::moved_tests::{before_and_now, card, carried_across};
use super::*;
use crate::PanelRow;
use crate::plugin_migrate_tests::{bundled_id, settled};

const NAME: &str = "keyboard-shortcuts";
const VERSION: &str = "1.2.1";

fn combo(text: &str) -> crate::KeyCombo {
    crate::KeyCombo::read(text).unwrap()
}

/// Every key a few of the shortcuts and the bindings here go by, as the plugin takes it now, and the
/// list of shortcuts with it on.
fn keys(plugins: &Plugins) -> String {
    let presses = [
        "command+z",
        "command+shift+z",
        "command+y",
        "command+shift+alt+k",
        "shift+r",
        "e",
        "b",
        "[",
        "]",
        "left",
        "shift+drag",
        "alt+drag",
        "command+alt+drag",
        "command+drag",
    ];
    let taken: Vec<String> = presses.iter().map(|p| format!("{p}: {:?}", plugins.key_press(combo(p)))).collect();
    format!("{taken:?} {:?}", plugins.key_shortcut_list(true, false))
}

/// The row of the panel showing that says `label`.
fn row(plugins: &Plugins, label: &str) -> u32 {
    let rows = plugins.panel().expect("a panel shows").rows;
    let says = |r: &PanelRow| match r {
        PanelRow::Keys { label, .. } | PanelRow::Button { label, .. } | PanelRow::Choice { label, .. } => label.clone(),
        _ => String::new(),
    };
    rows.iter().position(|r| says(r).starts_with(label)).unwrap_or_else(|| panic!("no {label}: {rows:?}")) as u32
}

/// The panel opened, shortcut `does` on its first page tapped, and `press` pressed for it.
fn bind(plugins: &Plugins, id: &str, does: &str, press: &str) {
    let s = crate::CanvasSession::new(10, 10);
    assert!(plugins.run_action(format!("{id}.change"), Arc::clone(&s)));
    settled(plugins);
    assert!(plugins.panel_touched(row(plugins, does), 1.0, Arc::clone(&s)));
    settled(plugins);
    assert!(plugins.panel().unwrap().key_press, "it asks for the keys");
    assert!(plugins.panel_key(combo(press), Arc::clone(&s)));
    settled(plugins);
    plugins.close_panel();
}

#[test]
fn keyboard_shortcuts_on_version_2_shows_and_takes_keys_as_its_version_1_file_did() {
    let id = bundled_id(NAME);
    let both = before_and_now(NAME, VERSION);
    let mut answers = Vec::new();
    for (plugins, _) in &both {
        let s = crate::CanvasSession::new(10, 10);
        let change = format!("{id}.change");
        let mut said = vec![keys(plugins)];
        assert!(plugins.set_on(id.clone(), true));
        settled(plugins);
        said.push(keys(plugins));
        assert!(plugins.run_action(change.clone(), Arc::clone(&s)));
        settled(plugins);
        // each page of the list, by its choice at the top
        let Some(PanelRow::Choice { options, .. }) = plugins.panel().unwrap().rows.first().cloned() else {
            panic!("{:?}", plugins.panel());
        };
        for page in 0..options.len() {
            assert!(plugins.panel_touched(0, page as f32, Arc::clone(&s)));
            settled(plugins);
            said.push(format!("page {page}: {:?}", plugins.panel()));
        }
        assert!(plugins.panel_touched(0, 0.0, Arc::clone(&s)));
        settled(plugins);
        // Undo asked for its keys, and given keys Redo has; then Redo its own, a key none has
        for (does, press) in [("Undo", "command+shift+z"), ("Redo", "command+shift+alt+k"), ("Undo", "command+y")] {
            assert!(plugins.panel_touched(row(plugins, does), 1.0, Arc::clone(&s)));
            settled(plugins);
            said.push(format!("{does} asks: {:?}", plugins.panel()));
            // (modifier keys alone are a drag's keys, and this asks for a key)
            plugins.panel_key(combo("shift+drag"), Arc::clone(&s));
            settled(plugins);
            said.push(format!("{does} still asks: {:?}", plugins.panel()));
            assert!(plugins.panel_key(combo(press), Arc::clone(&s)));
            settled(plugins);
            said.push(format!("{does} is {press}: {:?} {}", plugins.panel(), keys(plugins)));
        }
        // a press while the list shows goes to no one; then each of what else a shortcut's panel does
        said.push(format!("{}", plugins.panel_key(combo("command+z"), Arc::clone(&s))));
        for button in ["No keys", "As it came", "Back"] {
            assert!(plugins.panel_touched(row(plugins, "Undo"), 1.0, Arc::clone(&s)));
            settled(plugins);
            plugins.panel_touched(row(plugins, button), 1.0, Arc::clone(&s));
            settled(plugins);
            said.push(format!("{button}: {:?} {}", plugins.panel(), keys(plugins)));
        }
        plugins.close_panel();
        said.push(format!("closed: {:?}", plugins.panel()));
        // off: every key as it came; on again, as bound
        assert!(plugins.set_on(id.clone(), false));
        said.push(keys(plugins));
        assert!(plugins.set_on(id.clone(), true));
        settled(plugins);
        said.push(keys(plugins));
        answers.push(said);
    }
    for (old, new) in answers[0].iter().zip(&answers[1]) {
        assert_eq!(old, new);
    }
    assert_eq!(answers[0].len(), answers[1].len());
    for (plugins, dir) in both {
        drop(plugins);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn the_keys_someone_bound_on_keyboard_shortcuts_version_1_are_bound_on_version_2() {
    let taken = |plugins: &Plugins| {
        assert_eq!(plugins.key_press(combo("command+y")), Some(combo("command+z")), "Undo, as bound before");
        assert_eq!(plugins.key_press(combo("command+z")), None, "it has these keys no more");
    };
    carried_across(NAME, VERSION, &|plugins, id| bind(plugins, id, "Undo", "command+y"), &|plugins, id| {
        assert_eq!(card(plugins, id).api, 1);
        taken(plugins);
        // bound again on version 2: that is kept from now on, not what version 1 kept
        bind(plugins, id, "Undo", "command+shift+alt+k");
        assert_eq!(plugins.key_press(combo("command+shift+alt+k")), Some(combo("command+z")));
        assert!(plugins.set_on(id.to_owned(), false));
        assert!(plugins.set_on(id.to_owned(), true));
        settled(plugins);
        assert_eq!(plugins.key_press(combo("command+shift+alt+k")), Some(combo("command+z")));
        assert_ne!(plugins.key_press(combo("command+y")), Some(combo("command+z")));
    });
}

/// Someone who never bound a key has none bound, and a panel closed while the plugin takes a key in
/// turn stays closed.
#[test]
fn keyboard_shortcuts_on_version_2_starts_with_every_key_as_it_came_and_a_closed_panel_stays_closed() {
    let dir = std::env::temp_dir().join(format!("procraft-moved-keys-none-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let plugins = Plugins::with_bundled(dir.to_string_lossy().into_owned());
    let id = bundled_id(NAME);
    let before = keys(&plugins);
    assert!(plugins.set_on(id.clone(), true));
    settled(&plugins);
    let shown = keys(&plugins);
    assert!(shown.contains("command+z: Some") && !before.is_empty(), "{shown}");
    let s = crate::CanvasSession::new(10, 10);
    assert!(plugins.run_action(format!("{id}.change"), Arc::clone(&s)));
    settled(&plugins);
    assert!(plugins.panel_touched(row(&plugins, "Undo"), 1.0, Arc::clone(&s)));
    settled(&plugins);
    // the key told it, and the panel closed before it could answer
    assert!(plugins.panel_key(combo("command+y"), Arc::clone(&s)));
    plugins.close_panel();
    settled(&plugins);
    assert_eq!(plugins.panel(), None, "it stays closed");
    assert_eq!(plugins.key_press(combo("command+y")), Some(combo("command+z")), "the key is bound");
    drop(plugins);
    let _ = std::fs::remove_dir_all(&dir);
}
