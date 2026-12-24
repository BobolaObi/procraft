//! A plugin's settings while it is off: its card shows them all, each kind can be set, what was set
//! is there once it is on and after a restart, and none of it reaches the app until then.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::*;
use crate::plugin_file::tests::{coded, pack};
use crate::plugin_host::tests::module;
use crate::plugin_run::MODULE;
use crate::plugin_run::tests::position_module;

const ID: &str = "org.example.off";
const INTERFACE_LOOK: &str = "io.github.artcraftandroid.interface-look";

fn store(name: &str) -> String {
    let dir = std::env::temp_dir().join(format!("procraft-off-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir.to_string_lossy().into_owned()
}

fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let started = Instant::now();
    while !ok() {
        assert!(started.elapsed() < Duration::from_secs(30), "waited too long for: {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn card(plugins: &Plugins) -> PluginInfo {
    plugins.plugins().into_iter().find(|p| p.id == ID).unwrap()
}

/// The three sliders a colour stands for, and the colour, under `key` and names after it.
fn colour(key: &str) -> Vec<Value> {
    let part = |name: &str, most: f32, step: f32| {
        let words = format!("{key} {name}");
        json!({ "key": format!("{key}_{name}"), "type": "slider", "label": words, "least": 0, "most": most, "step": step })
    };
    let names = ["hue", "saturation", "brightness"].map(|name| format!("{key}_{name}"));
    let [hue, saturation, brightness] = &names;
    let stands = json!({
        "key": key, "type": "colour", "label": "Colour",
        "hue": hue, "saturation": saturation, "brightness": brightness
    });
    vec![part("hue", 360.0, 1.0), part("saturation", 1.0, 0.01), part("brightness", 1.0, 0.01), stands]
}

/// A card with a control of every kind.
fn every_kind() -> Value {
    let mut controls = vec![
        json!({ "key": "wide", "type": "switch", "label": "Wide", "starts": false }),
        json!({ "key": "size", "type": "slider", "label": "Size", "least": 0, "most": 10, "step": 1, "starts": 5 }),
        json!({ "key": "paper", "type": "texture", "label": "Paper", "own": ["own"] }),
        json!({ "key": "own", "type": "file", "label": "Own", "accepts": "picture" }),
        json!({ "key": "sound", "type": "file", "label": "Sound", "accepts": "sound" }),
        json!({ "key": "folder", "type": "folder", "label": "Folder" }),
    ];
    for mut control in colour("tint") {
        if control["type"] == "slider" {
            control["starts"] = json!(0);
        }
        controls.push(control);
    }
    Value::Array(controls)
}

/// Each kind set on the card: each taken.
fn set_every_kind(plugins: &Plugins) {
    let key = |name: &str| format!("{ID}.{name}");
    assert!(plugins.set_switch(key("wide"), true));
    assert_eq!(plugins.set_slider(key("size"), 7.2), Some(7.0));
    let png = crate::project::png_of(1, 1, &[10, 20, 30, 255]).unwrap();
    assert!(plugins.set_picture_file(key("own"), "weave.png".into(), png));
    assert_eq!(plugins.set_texture(key("paper"), -1), Some(-1));
    let wav = crate::sound_file::write_wav(&[0.25; 800], 8000);
    assert!(plugins.set_sound_file(key("sound"), "Pen".into(), wav));
    assert!(plugins.set_folder(key("folder"), "/somewhere/else".into(), "Else".into()));
    assert_eq!(plugins.set_colour(key("tint"), 0.5, 0.25, 0.75).len(), 3);
}

/// The card has each as [`set_every_kind`] set it.
fn has_every_kind(plugins: &Plugins, when: &str) {
    let shown = card(plugins);
    let found: Vec<String> = shown
        .controls
        .iter()
        .map(|c| match c {
            PluginControl::Switch { control } => format!("switch {}", control.on),
            PluginControl::Slider { control } => format!("slider {}", control.value),
            PluginControl::Texture { control } => format!("texture {}", control.value),
            PluginControl::File { control } => format!("file {}", control.chosen.as_deref().unwrap_or("-")),
            PluginControl::Folder { control } => format!("folder {}", control.chosen.as_deref().unwrap_or("-")),
            PluginControl::Colour { control } => {
                let [h, s, b] = control.sliders().map(|s| (s.value * 100.0).round());
                format!("colour {h} {s} {b}")
            }
        })
        .collect();
    let set = ["switch true", "slider 7", "texture -1", "file weave.png", "file Pen", "folder Else"];
    assert_eq!(found, [&set[..], &["colour 18000 25 75"]].concat(), "{when}");
}

/// The app started again on the same folder, given the settings it kept.
fn restarted(dir: &str, plugins: &Plugins) -> Arc<Plugins> {
    let next = Plugins::with_store(dir.to_owned());
    for line in plugins.kept_lines() {
        let (key, value) = line.split_once(' ').unwrap();
        next.read_kept(key.to_owned(), value.to_owned());
    }
    next
}

/// `file` imported and off, its card set, then a restart, turned on, and another restart.
fn set_while_off(name: &str, file: Vec<u8>) {
    let dir = store(name);
    let plugins = Plugins::with_store(dir.clone());
    plugins.set_restricted(false);
    assert_eq!(plugins.install(file), None);
    assert!(plugins.set_on(ID.into(), false));
    assert!(!card(&plugins).on);
    set_every_kind(&plugins);
    has_every_kind(&plugins, "off");
    let again = restarted(&dir, &plugins);
    assert!(!card(&again).on);
    has_every_kind(&again, "off, after a restart");
    drop(plugins);
    assert!(again.set_on(ID.into(), true));
    let _ = again.hooks();
    assert!(card(&again).on, "{:?}", card(&again).problem);
    has_every_kind(&again, "on");
    let last = restarted(&dir, &again);
    drop(again);
    has_every_kind(&last, "on, after a restart");
    drop(last);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_kind_of_control_set_while_a_version_1_plugin_is_off_is_there_once_it_is_on() {
    let code = position_module(r#"(func (export "procraft_control") (param i32 f32))"#, "(i64.const 0)");
    let mut manifest = coded(ID, &code);
    manifest["compat"]["procraft"]["interface"] = json!(25);
    manifest["controls"] = every_kind();
    set_while_off("one", pack(&manifest, &[(MODULE, &code)]));
}

/// A version 2 plugin's file: its manifest given `more`, giving `rows` as its settings as it starts
/// and a menu item.
fn version_2(more: &Value, rows: Option<Value>) -> Vec<u8> {
    let mut calls = Vec::new();
    if let Some(rows) = rows {
        calls.push(("ui.settings", json!({ "rows": rows })));
        calls.push(("ui.menu_item", json!({ "id": "go", "label": "Go", "command": "go" })));
    }
    let (mut data, mut code, mut at) = (String::new(), String::new(), 16);
    for (method, args) in calls {
        let args = args.to_string();
        let (m, a) = (at, at + method.len());
        at = a + args.len();
        data.push_str(&format!("(data (i32.const {m}) \"{method}{}\")\n", args.replace('"', "\\\"")));
        let (method, args) = (method.len(), args.len());
        code.push_str(&format!(
            "(drop (call $call (i32.const {m}) (i32.const {method}) (i32.const {a}) (i32.const {args})))\n"
        ));
    }
    let code = module(&format!(
        r#"{data}
        (func (export "procraft_start") (result i32) {code} i32.const 0)
        (func (export "procraft_message") (param i32 i32) (result i32) i32.const 0)"#
    ));
    let mut manifest = json!({
        "id": ID, "name": "Off", "version": "1.0.0", "minAppVersion": "0.0.1", "api": 1,
        "author": "Jane Doe", "description": "A plugin of the tests."
    });
    if let (Some(manifest), Some(more)) = (manifest.as_object_mut(), more.as_object()) {
        manifest.extend(more.clone());
    }
    let mut zip = procraft_engine::zip::ZipWriter::new();
    zip.add(crate::plugin_v2::MANIFEST, manifest.to_string().as_bytes());
    zip.add(MODULE, &code);
    zip.finish()
}

#[test]
fn every_kind_of_control_set_while_a_version_2_plugin_is_off_is_there_once_it_is_on() {
    set_while_off("two", version_2(&json!({ "controls": every_kind() }), None));
}

/// A version 2 plugin that gives its settings and menu items as it runs: once it ran, they stay on
/// its card while it is off, set as when it is on; turned on, the card never goes without them.
#[test]
fn the_settings_a_plugin_gives_as_it_runs_are_set_while_it_is_off_and_never_leave_its_card() {
    let dir = store("rows");
    let plugins = Plugins::with_store(dir.clone());
    plugins.set_restricted(false);
    let mut rows = vec![
        json!({ "key": "wide", "type": "switch", "label": "Wide" }),
        json!({ "key": "size", "type": "slider", "label": "Size", "least": 0, "most": 10, "value": 5 }),
    ];
    rows.extend(colour("tint"));
    assert_eq!(plugins.install(version_2(&json!({}), Some(Value::Array(rows)))), None);
    let started = |plugins: &Plugins| plugins.hooks.v2_host(ID).is_some_and(|host| host.has_started());
    assert!(plugins.set_on(ID.into(), true));
    until("it started", || started(&plugins));
    let there = card(&plugins);
    assert_eq!((there.controls.len(), there.actions.len()), (3, 1), "{there:?}");
    assert!(plugins.set_on(ID.into(), false));
    let off = card(&plugins);
    assert_eq!((off.on, &off.controls, &off.actions), (false, &there.controls, &there.actions), "the same rows");
    // what it does when tapped does nothing while it is off
    assert!(!plugins.run_v2_action(&off.actions[0].key, None));
    let set = |plugins: &Plugins, on: bool, size: f32, hue: f32| {
        assert!(plugins.set_switch(format!("{ID}.wide"), on));
        assert_eq!(plugins.set_slider(format!("{ID}.size"), size), Some(size));
        assert!(!plugins.set_colour(format!("{ID}.tint"), hue, 0.25, 0.75).is_empty());
    };
    let shows = |plugins: &Plugins| {
        let numbers = |c: &PluginControl| match c {
            PluginControl::Colour { control } => control.sliders().map(|s| (s.value * 100.0).round()).to_vec(),
            other => vec![other.number()],
        };
        card(plugins).controls.iter().flat_map(numbers).collect::<Vec<_>>()
    };
    set(&plugins, true, 8.0, 0.5);
    let kept = [1.0, 8.0, 18000.0, 25.0, 75.0];
    assert_eq!(shows(&plugins), kept);
    let again = restarted(&dir, &plugins);
    drop(plugins);
    assert_eq!(shows(&again), kept, "off, after a restart");
    // turned on: its rows are there at every moment until it has given them itself
    assert!(again.set_on(ID.into(), true));
    until("it started", || {
        let done = started(&again);
        let now = card(&again);
        assert_eq!((now.controls.len(), now.actions.len()), (3, 1), "started: {done}");
        assert_eq!(shows(&again), kept, "started: {done}");
        done
    });
    drop(again);
    let _ = std::fs::remove_dir_all(&dir);
}

/// One set while the plugin is still starting is what it starts with.
#[test]
fn a_setting_set_as_a_plugin_starts_is_kept_for_it() {
    let dir = store("starting");
    let plugins = Plugins::with_store(dir.clone());
    plugins.set_restricted(false);
    let rows = json!([{ "key": "size", "type": "slider", "label": "Size", "least": 0, "most": 10, "value": 5 }]);
    assert_eq!(plugins.install(version_2(&json!({}), Some(rows.clone()))), None);
    let folder = std::path::Path::new(&dir);
    let kept = crate::plugin_api::Kept { rows: rows.as_array().unwrap().clone(), ..Default::default() };
    assert!(kept.write(Some(folder), ID));
    // (a host with no thread: it never gets further than starting)
    let messages = crate::i18n::PluginMessages::default();
    let host = crate::plugin_host::HostShared::new(
        ID.into(),
        "1.0.0".into(),
        Some(folder.to_path_buf()),
        Arc::downgrade(&plugins),
        messages,
    );
    plugins.hooks.put_on_v2(Arc::clone(&host));
    assert_eq!(plugins.set_slider(format!("{ID}.size"), 9.0), Some(9.0));
    assert_eq!(host.kept.lock().unwrap().settings.get("size"), Some(&json!(9.0)), "what it reads as it starts");
    assert_eq!(crate::plugin_api::Kept::read(Some(folder), ID).settings.get("size"), Some(&json!(9.0)));
    assert_eq!(plugins.set_slider(format!("{ID}.none"), 9.0), None);
    drop(plugins);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a setting does to the interface waits for its plugin: the size and the colours stay the app's
/// own while Interface look is off, whatever its card is set to, and are what was set at once as it is
/// turned on.
#[test]
fn a_setting_changes_the_interface_only_once_its_plugin_is_on() {
    let dir = store("look");
    let plugins = Plugins::with_bundled(dir.clone());
    let (w, h) = (1280.0, 800.0);
    let key = |name: &str| format!("{INTERFACE_LOOK}.{name}");
    let look = || {
        let _ = plugins.hooks();
        (plugins.interface_scale(w, h), plugins.accent_colour())
    };
    assert!(!plugins.plugins().iter().any(|p| p.id == INTERFACE_LOOK && p.on), "off as it comes");
    let own = look();
    let settings = |plugins: &Plugins| {
        for switch in ["interface", "size_on", "colour"] {
            assert!(plugins.set_switch(key(switch), true), "{switch}");
        }
    };
    settings(&plugins);
    let size = match plugins.control("interface_size") {
        Some(PluginControl::Slider { control }) => control,
        other => panic!("{other:?}"),
    };
    assert!(plugins.size_drag(size.clone(), w, h).is_none(), "dragged while off, it sizes nothing");
    assert_eq!(plugins.set_slider(size.key, 0.9), Some(0.9));
    assert!(!plugins.set_colour(key("accent"), 0.0, 1.0, 1.0).is_empty());
    assert_eq!(look(), own, "off, the interface is the app's own");
    assert!(plugins.set_on(INTERFACE_LOOK.into(), true));
    // (at full brightness, its red is as bright as the app's own blue: 253 of 255)
    assert_eq!(look(), (0.9, Some(0xFD_0000)), "at once");
    assert!(plugins.set_on(INTERFACE_LOOK.into(), false));
    assert_eq!(look(), own, "and off again");
    let _ = std::fs::remove_dir_all(&dir);
}
