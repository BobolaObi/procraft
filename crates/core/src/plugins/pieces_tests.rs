//! What a version 2 plugin has of what version 1's hooks and calls give (`docs/plugins/v2.md`): the
//! code its file brings checked as it comes in, the files picked on its card, its rows in the brush
//! studio and its picker's picture behind its doors, the marks it keeps with layers, a panel that
//! asks for a key, what it gives its doors, the shortcuts, a control of its own set, and what its
//! version 1 file kept. Each with what a plugin that asks wrongly gets.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::*;
use crate::plugin_api::base64;
use crate::plugin_host::HostShared;
use crate::plugin_migrate_tests::settled;

const ID: &str = "jane.pieces";

fn store(name: &str) -> String {
    let dir = std::env::temp_dir().join(format!("procraft-pieces-{name}-{}", std::process::id()));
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

/// A version 2 plugin's file: its manifest given `more`, and `files` beside its module.
fn package(module: &[u8], more: &Value, files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut manifest = json!({
        "id": ID, "name": "Pieces", "version": "1.0.0", "minAppVersion": "0.0.1", "api": 1,
        "author": "Jane Doe", "description": "A plugin of the tests."
    });
    if let (Some(manifest), Some(more)) = (manifest.as_object_mut(), more.as_object()) {
        manifest.extend(more.clone());
    }
    let mut zip = procraft_engine::zip::ZipWriter::new();
    zip.add(crate::plugin_v2::MANIFEST, manifest.to_string().as_bytes());
    zip.add(crate::plugin_run::MODULE, module);
    for (path, data) in files {
        zip.add(path, data);
    }
    zip.finish()
}

/// A module that does nothing of its own, with `extra` its other functions (doors): the tests make
/// its calls.
fn module(extra: &str) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module
            (memory (export "memory") 4)
            (func (export "procraft_alloc") (param i32) (result i32) (i32.const 32768))
            (func (export "procraft_start") (result i32) (i32.const 0))
            (func (export "procraft_message") (param i32 i32) (result i32) (i32.const 0))
            {extra})"#
    ))
    .unwrap()
}

/// The position door answering `x`, `y` for any sample: how a door's copy says what it was handed.
fn says(x: &str, y: &str) -> String {
    format!(
        r#"(func (export "procraft_position") (param f32 f32) (result i64)
            (i64.or
                (i64.extend_i32_u (i32.reinterpret_f32 (f32.convert_i32_s {x})))
                (i64.shl (i64.extend_i32_u (i32.reinterpret_f32 (f32.convert_i32_s {y}))) (i64.const 32))))"#
    )
}

/// The plugin of `module`, its manifest given `more` and `files` beside it, on in the folder `dir`.
fn on(dir: &str, module: &[u8], more: &Value, files: &[(&str, &[u8])]) -> (Arc<Plugins>, Arc<HostShared>) {
    let plugins = Plugins::with_store(dir.to_owned());
    assert!(plugins.set_restricted(false));
    assert_eq!(plugins.install(package(module, more, files)), None);
    assert!(plugins.set_on(ID.into(), true));
    until("it started", || plugins.hooks.v2_host(ID).is_some());
    settled(&plugins);
    let host = plugins.hooks.v2_host(ID).unwrap();
    (plugins, host)
}

/// `method` called as the plugin's own code calls it; the error's code if it is refused.
fn call(host: &Arc<HostShared>, method: &str, args: Value) -> Result<Value, String> {
    let mut state = crate::plugin_host::tests::state_of(Arc::clone(host));
    crate::plugin_api::call(&mut state, method, args)
        .map_err(|e| e.to_json()["error"].as_str().unwrap_or("?").to_owned())
}

fn door(host: &Arc<HostShared>, door: &str) -> Result<Value, String> {
    call(host, "doors.open", json!({ "door": door }))
}

fn card(plugins: &Plugins) -> PluginInfo {
    plugins.plugins().into_iter().find(|p| p.id == ID).unwrap()
}

/// What waits to be told the plugin, of type `kind`.
fn told(host: &HostShared, kind: &str) -> Vec<Value> {
    host.take_waiting().into_iter().filter(|m| m["type"] == kind).collect()
}

/// The host of a plugin with no thread: what is posted to it waits to be read.
fn waiting(plugins: &Arc<Plugins>, dir: &str) -> Arc<HostShared> {
    let host = HostShared::new(
        ID.into(),
        "1.0.0".into(),
        Some(PathBuf::from(dir)),
        Arc::downgrade(plugins),
        Default::default(),
    );
    plugins.hooks.put_on_v2(Arc::clone(&host));
    host
}

/// A slider of a card, from 0 to 1.
fn red() -> Value {
    json!({ "key": "red", "type": "slider", "label": "Red", "least": 0, "most": 1, "step": 0.25, "starts": 0.25 })
}

/// A picture a pixel wide and high.
fn a_png() -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, 1, 1);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[10, 20, 30, 255]).unwrap();
    writer.finish().unwrap();
    out
}

// ---- A: what its file brings

#[test]
fn the_filters_the_picture_and_the_brushes_in_a_file_are_checked_as_it_comes_in() {
    const GOOD: &str = include_str!("../../../../plugins/layer-toolbox/filters/posterise.wgsl");
    let refused = |more: Value, files: &[(&str, &[u8])]| {
        let dir = store("brought");
        let plugins = Plugins::with_store(dir.clone());
        let refused = plugins.install(package(&module(""), &more, files));
        let kept = plugins.plugins().iter().any(|p| p.id == ID);
        assert_eq!(kept, refused.is_none(), "kept only if taken");
        let _ = std::fs::remove_dir_all(&dir);
        refused
    };
    let text = |refusal: Refusal| Some(refusal.text().to_owned());
    let filter = json!({
        "controls": [{ "key": "steps", "type": "slider", "label": "Steps", "least": 2, "most": 8, "starts": 4 }],
        "filters": [{ "key": "posterise", "label": "Posterise", "controls": ["steps"] }]
    });
    let at = "filters/posterise.wgsl";
    assert_eq!(refused(filter.clone(), &[(at, GOOD.as_bytes())]), None);
    let broken = b"fn filter_at(at: vec2<f32>) -> vec4<f32> { return nothing; }";
    assert_eq!(refused(filter.clone(), &[(at, broken)]), text(Refusal::FilterCode));
    assert_eq!(refused(filter.clone(), &[(at, b"\xff\xfe")]), text(Refusal::FilterCode));
    // listed, but not there
    assert!(refused(filter, &[]).is_some());
    let slider = json!({ "controls": [red()] });
    let picture = "picture.wgsl";
    let good = b"fn picture(at: vec2<f32>) -> vec4<f32> { return vec4<f32>(v.red, at.x, hue(), 1.0); }";
    assert_eq!(refused(slider.clone(), &[(picture, good)]), None);
    let reaches = b"fn picture(at: vec2<f32>) -> vec4<f32> { return layer_at(at); }";
    assert_eq!(refused(slider.clone(), &[(picture, reaches)]), text(Refusal::Code));
    // a set of brushes that is none
    assert_eq!(refused(slider, &[("brushes.brushset", b"not a set")]), text(Refusal::Brushes));
}

// ---- B: the files picked on its card

/// Two rows of files, and a door's copy that says the first byte it was handed for each row and how
/// often it was handed a file.
fn picking() -> (Vec<u8>, Value) {
    let file = r#"
        (func (export "procraft_file_buffer") (param i32 i32) (result i32) (i32.const 1024))
        (func (export "procraft_file") (param $row i32) (param $len i32)
            (global.set $times (i32.add (global.get $times) (i32.const 1)))
            (global.set $last (if (result i32) (local.get $len)
                (then (i32.add (i32.mul (local.get $row) (i32.const 1000)) (i32.load8_u (i32.const 1024))))
                (else (i32.const -1)))))
        (global $times (mut i32) (i32.const 0)) (global $last (mut i32) (i32.const 0))"#;
    let row = |key: &str| json!({ "key": key, "type": "file", "label": "A picture", "accepts": "picture" });
    let module = module(&format!("{file}{}", says("(global.get $last)", "(global.get $times)")));
    (module, json!({ "controls": [row("first"), row("second")] }))
}

#[test]
fn a_door_s_copy_is_handed_the_files_picked_on_the_card_as_it_starts_and_as_they_change() {
    let dir = store("files");
    let (code, card) = picking();
    let (plugins, host) = on(&dir, &code, &card, &[]);
    let png = a_png();
    // picked before the door opens, on the second row
    assert!(plugins.set_picture_file(format!("{ID}.second"), "a.png".into(), png.clone()));
    let first = f32::from(png[0]);
    assert_eq!(call(&host, "settings.get", json!({})), Ok(json!({ "first": false, "second": true })));
    assert!(door(&host, "position").is_ok());
    let hooks = plugins.hooks();
    assert_eq!(hooks.position(5.0, 5.0), (1000.0 + first, 1.0), "handed the one picked, once");
    // picked while it is open
    assert!(plugins.set_picture_file(format!("{ID}.first"), "b.png".into(), png.clone()));
    assert_eq!(hooks.position(5.0, 5.0), (first, 2.0));
    // let go
    assert!(plugins.clear_file(format!("{ID}.first")));
    assert_eq!(hooks.position(5.0, 5.0), (-1.0, 3.0));
    drop(plugins);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_picked_while_a_door_s_copy_starts_reaches_the_copy() {
    let dir = store("files-slow");
    let (code, card) = picking();
    let (plugins, host) = on(&dir, &code, &card, &[]);
    let png = a_png();
    assert!(plugins.set_picture_file(format!("{ID}.first"), "a.png".into(), png.clone()));
    super::v2::SLOW_DOOR_START.lock().unwrap().push((ID.to_owned(), Duration::from_millis(600)));
    let opening = {
        let host = Arc::clone(&host);
        std::thread::spawn(move || door(&host, "position"))
    };
    std::thread::sleep(Duration::from_millis(200));
    // one picked and one let go while it starts
    assert!(plugins.set_picture_file(format!("{ID}.second"), "b.png".into(), png.clone()));
    assert!(plugins.clear_file(format!("{ID}.first")));
    assert!(opening.join().unwrap().is_ok());
    super::v2::SLOW_DOOR_START.lock().unwrap().retain(|(slow, _)| slow != ID);
    // three times: the one picked before, then what changed of both rows, in their order
    assert_eq!(plugins.hooks().position(5.0, 5.0), (1000.0 + f32::from(png[0]), 3.0));
    drop(plugins);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- C: its rows in the brush studio

#[test]
fn a_door_is_told_the_brush_s_choices_in_the_rows_its_card_adds_to_the_brush_studio() {
    let dir = store("brush-rows");
    // fills as the brush's choice in its second row says
    let fills = r#"(global $second (mut i32) (i32.const 0))
        (func (export "procraft_brush_control") (param i32 f32)
            (if (i32.eq (local.get 0) (i32.const 1))
                (then (global.set $second (i32.trunc_f32_s (local.get 1))))))
        (func (export "procraft_stroke_fill") (param i32 i32) (result i32) (global.get $second))"#;
    let row = |key: &str| json!({ "key": key, "label": key, "choices": ["Off", "Shown", "At its end"] });
    let more = json!({ "brush_controls": [row("sound"), row("fill")] });
    let (plugins, host) = on(&dir, &module(fills), &more, &[]);
    assert!(door(&host, "stroke_fill").is_ok());
    let rows: Vec<String> = card(&plugins).brush_controls.into_iter().map(|r| r.key).collect();
    assert_eq!(rows.len(), 2);
    let hooks = plugins.hooks();
    let asked = std::cell::RefCell::new(Vec::new());
    let said = hooks.stroke_fill(0, 0, |keys| {
        *asked.borrow_mut() = keys.to_vec();
        crate::stroke_sound::SoundBrush { name: "Ink".into(), set: "Pens".into(), controls: vec![0.0, 2.0], key: 1 }
    });
    assert_eq!((asked.into_inner(), said), (rows, 2), "asked by its rows' keys, and told each row's choice");
    drop(plugins);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- D: a picker with its picture, and the values

fn picks() -> &'static str {
    use crate::plugin_run::tests::PICKS;
    &PICKS["(module".len()..PICKS.len() - 1]
}

#[test]
fn a_picker_door_draws_the_file_s_picture_by_the_card_s_controls() {
    let dir = store("picker");
    let more = json!({ "controls": [red()] });
    let picture = "fn picture(at: vec2<f32>) -> vec4<f32> { return vec4<f32>(v.red, at.x, hue(), 1.0); }";
    let (plugins, host) = on(&dir, &module(picks()), &more, &[("picture.wgsl", picture.as_bytes())]);
    let hooks = plugins.hooks();
    assert!(hooks.picker().is_none());
    assert!(door(&host, "picker").is_ok());
    let (id, drawn) = hooks.picker().expect("it draws Classic");
    assert_eq!((id.as_str(), &*drawn.text, drawn.keys.as_deref()), (ID, picture, Some(&["red".to_owned()][..])));
    assert_eq!(drawn.values, [0.25]);
    assert_eq!(hooks.picker_pick(0.25, 0.25), Some((0.25, 0.75)));
    // set on the card, it is drawn so
    assert!(plugins.set_slider(format!("{ID}.red"), 0.75).is_some());
    assert_eq!(hooks.picker().unwrap().1.values, [0.75]);
    assert!(call(&host, "doors.close", json!({ "door": "picker" })).is_ok());
    assert!(hooks.picker().is_none());
    drop(plugins);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_picker_door_with_no_picture_or_one_that_can_t_be_drawn_is_refused_and_the_plugin_runs_on() {
    // (with no card, a picture's code is read as the door opens)
    let odd = "fn picture(at: vec2<f32>) -> vec4<f32> { return layer_at(at); }";
    let with = [("picture.wgsl", odd.as_bytes())];
    for (name, files) in [("picker-none", &[][..]), ("picker-odd", &with[..])] {
        let dir = store(name);
        let (plugins, host) = on(&dir, &module(picks()), &json!({}), files);
        assert_eq!(door(&host, "picker"), Err("refused".to_owned()), "{name}");
        assert!(plugins.hooks().picker().is_none(), "{name}");
        assert!(card(&plugins).on && card(&plugins).problem.is_none(), "{name}");
        drop(plugins);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn the_colour_window_the_notices_and_the_clear_edge_go_by_what_is_held() {
    let dir = store("held");
    let (plugins, host) = on(&dir, &module(""), &json!({}), &[]);
    let hooks = plugins.hooks();
    let said = || {
        [
            hooks.floating_picker_only(),
            hooks.colour_panel(crate::hooks::COLOUR_STEPS),
            hooks.colour_panel(crate::hooks::COLOUR_BEFORE),
            hooks.keep_clear(),
            hooks.hide_notice(NoticeKind::Done as i32),
        ]
    };
    let keys = [
        "colours.floating_picker_only",
        "colours.slider_steps",
        "colours.before_shown",
        "interface.keep_clear",
        "notices.done_hidden",
    ];
    assert_eq!(said(), [false; 5]);
    for (at, key) in keys.iter().enumerate() {
        assert_eq!(call(&host, "app.hold", json!({ "key": key, "value": 1 })), Err("bad_arguments".into()), "{key}");
        assert!(call(&host, "app.hold", json!({ "key": key, "value": true })).is_ok(), "{key}");
        let mut only = [false; 5];
        only[at] = true;
        assert_eq!(said(), only, "{key}");
        assert!(call(&host, "app.release", json!({ "key": key })).is_ok());
        assert_eq!(said(), [false; 5], "{key} let go");
    }
    drop(plugins);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_notice_of_something_gone_wrong_shows_whatever_is_held() {
    let dir = store("held-notices");
    let (plugins, host) = on(&dir, &module(""), &json!({}), &[]);
    assert!(call(&host, "app.hold", json!({ "key": "notices.done_hidden", "value": true })).is_ok());
    let done = [NoticeKind::Step as i32, NoticeKind::Done as i32];
    for kind in 0..16 {
        assert_eq!(plugins.hooks().hide_notice(kind), done.contains(&kind), "{kind}");
    }
    drop(plugins);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_picture_round_the_canvas_is_the_one_picked_on_the_control_a_plugin_holds_it_at() {
    let dir = store("surround");
    let file = |key: &str, accepts: &str| json!({ "key": key, "type": "file", "label": key, "accepts": accepts });
    let more = json!({ "controls": [red(), file("sound", "sound"), file("round", "picture")] });
    let (plugins, host) = on(&dir, &module(""), &more, &[]);
    let hold = |value: Value| call(&host, "app.hold", json!({ "key": "canvas.surround_picture", "value": value }));
    // only a control of its own that takes pictures
    for wrong in [json!("red"), json!("sound"), json!("none"), json!(2), json!(null), json!("../round")] {
        assert_eq!(hold(wrong.clone()), Err("bad_arguments".to_owned()), "{wrong}");
    }
    assert_eq!(plugins.hooks().surround_picture(), None);
    assert!(hold(json!("round")).is_ok());
    assert_eq!(plugins.hooks().surround_picture(), Some((ID.to_owned(), 2)));
    assert_eq!(plugins.surround_picture_file(), None, "none picked");
    let png = a_png();
    assert!(plugins.set_picture_file(format!("{ID}.round"), "sky.png".into(), png.clone()));
    let shown = plugins.surround_picture_file().expect("the one picked");
    assert_eq!(std::fs::read(shown).unwrap(), png);
    assert!(call(&host, "app.release", json!({ "key": "canvas.surround_picture" })).is_ok());
    assert_eq!(plugins.surround_picture_file(), None);
    // and gone as the plugin stops
    assert!(hold(json!("round")).is_ok());
    assert!(plugins.set_on(ID.into(), false));
    assert_eq!(plugins.hooks().surround_picture(), None);
    drop(plugins);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- E: marks kept with layers

#[test]
fn marks_are_kept_with_layers_under_the_id_of_the_plugin_it_takes_the_place_of() {
    let dir = store("marks");
    // a label for each mark
    let label = r#"(func (export "procraft_layer_label") (param i64) (result i32) (i32.wrap_i64 (local.get 0)))"#;
    let more = json!({ "replaces": [{ "id": "jane.before", "marks": true }] });
    for (more, owner) in [(json!({}), ID), (more, "jane.before")] {
        let (plugins, host) = on(&dir, &module(label), &more, &[]);
        assert_eq!(call(&host, "layers.mark", json!({ "id": 1 })), Err("no_document".to_owned()));
        // (the canvas keeps the steps to undo)
        let Some(s) = crate::tests::session(40, 40) else { return };
        s.use_plugins(Arc::clone(&plugins));
        let layer = s.layers()[0].id;
        let mark = |id: u64| call(&host, "layers.mark", json!({ "id": id }));
        let set = |id: u64, mark: Value| call(&host, "layers.set_mark", json!({ "id": id, "mark": mark }));
        assert_eq!(mark(layer), Ok(json!({ "mark": 0 })));
        assert_eq!(set(layer, json!(0xFF_0000)), Ok(json!({ "done": true })));
        assert_eq!((mark(layer), s.layer_mark(owner, layer)), (Ok(json!({ "mark": 0xFF_0000 })), 0xFF_0000));
        // its label door is told the mark kept so
        assert!(door(&host, "layer_label").is_ok());
        let marks = std::collections::BTreeMap::from([(owner.to_owned(), 0xFF_0000)]);
        assert_eq!(plugins.hooks().layer_label(&marks), Some(0xFF_0000), "{owner}");
        // one step to undo; nothing done where nothing changes
        assert_eq!(set(layer, json!(0xFF_0000)), Ok(json!({ "done": false })));
        assert!(s.undo().is_some());
        assert_eq!(mark(layer), Ok(json!({ "mark": 0 })));
        assert_eq!((mark(9999), set(9999, json!(1))), (Err("not_found".into()), Err("not_found".into())));
        for wrong in [json!(1.5), json!("red"), json!(null)] {
            assert_eq!(set(layer, wrong), Err("bad_arguments".to_owned()));
        }
        drop((s, plugins));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// ---- F: a panel that asks for a key, and a control in a panel

#[test]
fn a_panel_that_asks_for_a_key_is_told_the_next_one_and_no_other() {
    let dir = store("panel-key");
    let plugins = Plugins::with_store(dir.clone());
    let host = waiting(&plugins, &dir);
    let s = crate::CanvasSession::new(10, 10);
    let press = |text: &str| plugins.panel_key(crate::KeyCombo::read(text).unwrap(), Arc::clone(&s));
    let rows = json!([{ "type": "button", "label": "Stop", "key": "stop" }]);
    let show = |more: Value| {
        let mut args = json!({ "id": "keys", "title": "Keys", "rows": rows });
        args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        call(&host, "ui.show_panel", args)
    };
    let shown = Ok(json!({ "shown": true }));
    // one that asks for none is told none
    assert_eq!(show(json!({})), shown);
    assert!(!plugins.panel().unwrap().key_press && !press("command+y"));
    // one that asks is told the next, in the presses' own words, then no other
    assert_eq!(show(json!({ "key_press": true })), shown);
    assert!(plugins.panel().unwrap().key_press);
    let _ = told(&host, "key");
    assert!(!press("shift+drag"), "modifier keys alone are no key to it");
    assert!(press("command+y"));
    assert!(!plugins.panel().unwrap().key_press && !press("command+x"));
    assert_eq!(told(&host, "key"), [json!({ "type": "key", "panel": "keys", "press": "command+y" })]);
    // nor the app's own names for the view's moves and its drags, which no keyboard sends
    assert_eq!(show(json!({ "key_press": true, "key_drags": true })), shown);
    assert!(!press("view:fit") && !press("shift+drag:brush-size"));
    assert!(press("shift+drag"), "asked for, they are");
    assert_eq!(told(&host, "key"), [json!({ "type": "key", "panel": "keys", "press": "shift+drag" })]);
    for wrong in [json!({ "key_press": 1 }), json!({ "key_drags": "yes" }), json!({ "if_open": 0 })] {
        assert_eq!(show(wrong.clone()), Err("bad_arguments".to_owned()), "{wrong}");
    }
    // shown again only while it is open: closed by the person, it stays closed
    assert_eq!(show(json!({ "if_open": true })), shown);
    plugins.close_panel();
    assert_eq!(show(json!({ "if_open": true, "key_press": true })), Ok(json!({ "shown": false })));
    assert_eq!(plugins.panel(), None);
    assert!(!press("command+y"));
    drop(plugins);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_panel_shows_a_texture_of_the_plugin_s_card_and_no_other_control() {
    let dir = store("panel-control");
    let texture = json!({ "key": "paper", "type": "texture", "label": "Paper" });
    let more = json!({ "controls": [{ "key": "wide", "type": "switch", "label": "Wide" }, texture] });
    let (plugins, host) = on(&dir, &module(""), &more, &[]);
    let show = |key: &str| {
        let rows = json!([{ "type": "text", "text": "Pick" }, { "type": "control", "key": key }]);
        call(&host, "ui.show_panel", json!({ "id": "paper", "title": "Paper", "rows": rows }))
    };
    assert_eq!(show("paper"), Ok(json!({ "shown": true })));
    assert_eq!(plugins.panel().unwrap().rows[1], crate::PanelRow::Control { key: format!("{ID}.paper") });
    for wrong in ["wide", "none", "jane.pieces.paper"] {
        assert_eq!(show(wrong), Err("bad_arguments".to_owned()), "{wrong}");
    }
    drop(plugins);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- G: what it gives its doors, the shortcuts, its controls, and what version 1 kept

/// A door's copy saying how much it was given last (what is over whole thousands of it: a sample may
/// move only so far), and the first byte of it.
fn given() -> Vec<u8> {
    let kept = r#"(global $len (mut i32) (i32.const -1))
        (func (export "procraft_kept_buffer") (param i32) (result i32) (i32.const 1024))
        (func (export "procraft_kept") (param i32) (global.set $len (local.get 0))
            (if (i32.eq (i32.load8_u (i32.const 1024)) (i32.const 33)) (then unreachable)))"#;
    module(&format!(
        "{kept}{}",
        says("(i32.rem_u (global.get $len) (i32.const 1000))", "(i32.load8_u (i32.const 1024))")
    ))
}

#[test]
fn a_door_s_copy_is_handed_what_the_plugin_gives_it_now_and_each_time_it_starts() {
    let dir = store("give");
    let (plugins, host) = on(&dir, &given(), &json!({}), &[]);
    let hooks = plugins.hooks();
    let give_any = |data: Value| call(&host, "doors.give", json!({ "data": data }));
    let give = |data: String| give_any(data.into());
    // given before a door is open: it starts with it
    assert!(give(base64(b"Abc")).is_ok());
    assert!(door(&host, "position").is_ok());
    assert_eq!(hooks.position(0.0, 0.0), (3.0, 65.0));
    // given while it is open: at once
    assert!(give(base64(b"Be")).is_ok());
    assert_eq!(hooks.position(0.0, 0.0), (2.0, 66.0));
    // another door opened starts the copy again, with the last given
    assert!(call(&host, "doors.close", json!({ "door": "position" })).is_ok());
    assert!(door(&host, "position").is_ok());
    assert_eq!(hooks.position(0.0, 0.0), (2.0, 66.0));
    assert!(give_any(Value::Null).is_ok());
    assert_eq!(hooks.position(0.0, 0.0).0, 0.0);
    // too much, and what isn't base64
    let most = crate::plugin_run::MOST_KEPT;
    assert_eq!(give(base64(&vec![65; most + 1])), Err("too_big".to_owned()));
    assert_eq!(give_any(json!("not base64!")), Err("bad_arguments".to_owned()));
    assert_eq!(give_any(json!(3)), Err("bad_arguments".to_owned()));
    assert!(give(base64(&vec![65; most])).is_ok());
    assert_eq!(hooks.position(0.0, 0.0), ((most % 1000) as f32, 65.0));
    // a copy that breaks on it stops the plugin whole, as any door that breaks
    let _ = give(base64(b"!"));
    assert!(!card(&plugins).on && card(&plugins).problem.is_some());
    assert!(!hooks.listens(Hook::Position));
    drop(plugins);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_shortcuts_a_plugin_lists_are_those_the_key_door_is_told() {
    let dir = store("shortcuts");
    let plugins = Plugins::with_store(dir.clone());
    let host = waiting(&plugins, &dir);
    for drags in [false, true] {
        let listed = call(&host, "shortcuts.list", json!({ "drags": drags })).unwrap();
        let line = |s: &Value| {
            let presses: Vec<&str> = s["presses"].as_array().unwrap().iter().map(|p| p.as_str().unwrap()).collect();
            let (group, does) = (s["group"].as_str().unwrap(), s["does"].as_str().unwrap());
            format!("{group}\t{does}\t{}\t{}\n", presses.join(" "), u8::from(s["fixed"].as_bool().unwrap()))
        };
        let lines: String = listed.as_array().unwrap().iter().map(line).collect();
        assert_eq!(lines, crate::keys::shortcuts_told(crate::keys::DESKTOP, crate::keys::MAC, drags));
        assert!(lines.lines().count() > 20);
    }
    let undo = call(&host, "shortcuts.list", Value::Null).unwrap();
    let undo = undo.as_array().unwrap().iter().find(|s| s["does"] == "Undo").unwrap().clone();
    assert!(undo["presses"].as_array().unwrap().contains(&json!("command+z")), "{undo}");
    drop(plugins);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A card with a control of each kind a plugin can set, and one it can't; its door says the first
/// two.
fn setting() -> (Vec<u8>, Value) {
    let controls = r#"(global $c0 (mut f32) (f32.const 0)) (global $c1 (mut f32) (f32.const 0))
        (func (export "procraft_control") (param i32 f32)
            (if (i32.eqz (local.get 0)) (then (global.set $c0 (local.get 1))))
            (if (i32.eq (local.get 0) (i32.const 1)) (then (global.set $c1 (local.get 1)))))"#;
    let says = says("(i32.trunc_f32_s (global.get $c0))", "(i32.trunc_f32_s (global.get $c1))");
    let more = json!({ "controls": [
        { "key": "wide", "type": "switch", "label": "Wide", "starts": false },
        { "key": "size", "type": "slider", "label": "Size", "least": 0, "most": 10, "step": 1, "starts": 5 },
        { "key": "paper", "type": "texture", "label": "Paper" },
        { "key": "own", "type": "file", "label": "Own", "accepts": "picture" }
    ] });
    (module(&format!("{controls}{says}")), more)
}

#[test]
fn a_plugin_sets_the_controls_of_its_card_and_its_doors_and_the_app_follow() {
    let dir = store("set");
    let (code, more) = setting();
    let (plugins, host) = on(&dir, &code, &more, &[]);
    assert!(door(&host, "position").is_ok());
    let hooks = plugins.hooks();
    let set = |key: &str, value: Value| call(&host, "settings.set", json!({ "key": key, "value": value }));
    assert_eq!(hooks.position(0.0, 0.0), (0.0, 5.0));
    let _ = plugins.take_controls_set();
    let before = hooks.generation();
    assert_eq!(set("wide", json!(true)), Ok(json!({ "value": true })));
    // a number out of its range or off its steps lands on the nearest it has
    assert_eq!(set("size", json!(7.4)), Ok(json!({ "value": 7.0 })));
    assert_eq!(set("size", json!(1e30)), Ok(json!({ "value": 10.0 })));
    assert_eq!(hooks.position(0.0, 0.0), (1.0, 10.0));
    assert!(hooks.generation() != before, "the interface reads what plugins do again");
    // the app keeps each as set on the card, the last of each
    let keys = |set: Vec<PluginControl>| set.iter().map(|c| (c.key().to_owned(), c.number())).collect::<Vec<_>>();
    let kept = [(format!("{ID}.wide"), 1.0), (format!("{ID}.size"), 10.0)];
    assert_eq!(keys(plugins.take_controls_set()), kept);
    assert!(plugins.kept_lines().contains(&format!("{ID}.size 10")));
    // the same again: nothing changes, so nothing is read again
    let before = hooks.generation();
    assert_eq!(set("size", json!(10)), Ok(json!({ "value": 10.0 })));
    assert_eq!((hooks.generation(), plugins.take_controls_set().len()), (before, 0));
    // what it can't set, and values of another kind
    let wrong = [
        ("wide", json!(1)),
        ("size", json!(true)),
        ("size", json!("7")),
        ("paper", json!("wood")),
        ("own", json!(true)),
        ("none", json!(1)),
        ("jane.pieces.size", json!(1)),
        ("", json!(1)),
    ];
    for (key, value) in wrong {
        assert_eq!(set(key, value.clone()), Err("bad_arguments".to_owned()), "{key} {value}");
    }
    assert_eq!(hooks.position(0.0, 0.0), (1.0, 10.0));
    assert!(set("paper", json!(1)).is_ok());
    drop(plugins);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_plugin_isn_t_told_what_it_set_itself_but_is_told_what_the_person_sets() {
    let dir = store("set-told");
    let (code, more) = setting();
    let plugins = Plugins::with_store(dir.clone());
    assert!(plugins.set_restricted(false));
    assert_eq!(plugins.install(package(&code, &more, &[])), None);
    let host = waiting(&plugins, &dir);
    let _ = told(&host, "setting");
    assert!(call(&host, "settings.set", json!({ "key": "size", "value": 3 })).is_ok());
    assert_eq!(told(&host, "setting"), [] as [Value; 0]);
    assert!(plugins.set_slider(format!("{ID}.size"), 4.0).is_some());
    assert_eq!(told(&host, "setting"), [json!({ "type": "setting", "key": "size", "value": 4.0 })]);
    // so with the settings its code gave
    let row = json!({ "key": "own_size", "type": "slider", "label": "Own", "least": 0, "most": 10, "value": 0 });
    assert!(call(&host, "ui.settings", json!({ "rows": [row] })).is_ok());
    let set = call(&host, "settings.set", json!({ "key": "own_size", "value": 6 }));
    assert_eq!(set, Ok(json!({ "value": 6.0 })));
    assert_eq!(told(&host, "setting"), [] as [Value; 0]);
    drop(plugins);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_the_version_1_plugin_of_its_id_kept_is_there_to_read() {
    let dir = store("before");
    let (plugins, host) = on(&dir, &module(""), &json!({}), &[]);
    let before = || call(&host, "storage.version_1", json!({}));
    assert_eq!(before(), Ok(json!({ "data": null })));
    assert!(crate::plugin_file::write_kept(std::path::Path::new(&dir), ID, b"as it was"));
    assert_eq!(before(), Ok(json!({ "data": base64(b"as it was") })));
    // read, it stays: the version 1 file goes on from it if it comes back
    assert_eq!(before(), Ok(json!({ "data": base64(b"as it was") })));
    drop(plugins);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- K: the interface follows what a plugin changes as it runs

/// What an interface goes by to read again how plugins have it look (`Plugins::generation`) is
/// another number by the time it is woken for a value held, a door opened or a control set.
#[test]
fn the_app_is_woken_with_another_generation_for_whatever_a_plugin_changes_of_its_looks() {
    struct Woken(std::sync::Weak<Plugins>, std::sync::Mutex<Vec<u64>>);
    impl PluginPlatform for Woken {
        fn wake(&self) {
            if let Some(plugins) = self.0.upgrade() {
                self.1.lock().unwrap().push(plugins.generation());
            }
        }
        fn fetch(&self, _: PluginRequest) -> PluginResponse {
            PluginResponse { status: 0, headers: Vec::new(), body: Vec::new(), error: Some("none".into()) }
        }
        fn pick_file(&self, _: String, _: u64, _: PluginPick) -> bool {
            false
        }
        fn save_file(&self, _: String, _: u64, _: String, _: String) -> bool {
            false
        }
        fn pick_folder(&self, _: String, _: u64) -> bool {
            false
        }
    }
    // each makes its one call on its command
    for (name, method, args) in [
        ("hold", "app.hold", r#"{"key":"interface.keep_clear","value":true}"#),
        ("door", "doors.open", r#"{"door":"position"}"#),
        ("set", "settings.set", r#"{"key":"wide","value":true}"#),
    ] {
        let dir = store(&format!("woken-{name}"));
        let quoted = args.replace('"', "\\\"");
        let code = wat::parse_str(format!(
            r#"(module
                (import "procraft@1" "call" (func $call (param i32 i32 i32 i32) (result i32)))
                (memory (export "memory") 2)
                (data (i32.const 64) "{method}") (data (i32.const 128) "{quoted}")
                (func (export "procraft_alloc") (param i32) (result i32) (i32.const 32768))
                (func (export "procraft_start") (result i32) (i32.const 0))
                (func (export "procraft_message") (param i32 i32) (result i32)
                    (drop (call $call (i32.const 64) (i32.const {}) (i32.const 128) (i32.const {}))) (i32.const 0))
                (func (export "procraft_control") (param i32 f32))
                {})"#,
            method.len(),
            args.len(),
            says("(i32.const 1)", "(i32.const 1)")
        ))
        .unwrap();
        let more = json!({
            "controls": [{ "key": "wide", "type": "switch", "label": "Wide", "starts": false }],
            "actions": [{ "key": "go", "label": "Go" }]
        });
        let (plugins, _host) = on(&dir, &code, &more, &[]);
        let woken = Arc::new(Woken(Arc::downgrade(&plugins), std::sync::Mutex::new(Vec::new())));
        plugins.use_platform(Arc::clone(&woken) as Arc<dyn PluginPlatform>);
        let before = plugins.generation();
        assert!(plugins.run_action(format!("{ID}.go"), crate::CanvasSession::new(10, 10)));
        settled(&plugins);
        until("it was woken", || woken.1.lock().unwrap().iter().any(|now| *now != before));
        drop(plugins);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// The iPad's model (the Swift isn't compiled here): woken, it reads its looks again whenever the
/// generation isn't the one they were read at.
#[test]
fn the_ipad_reads_its_looks_again_as_it_is_woken() {
    let swift = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ios/ProCraft/PluginsModel.swift");
    let swift = std::fs::read_to_string(swift).unwrap();
    let body = |of: &str| {
        let from = &swift[swift.find(of).unwrap_or_else(|| panic!("no {of}"))..];
        from[..from.find("\n    }").unwrap()].to_owned()
    };
    let woke = body("    func woke() {");
    assert!(woke.contains("if store.generation() != looksAt {\n            changed()"), "{woke}");
    let looks = body("    private func followLooks(");
    let (kept, read) = (looks.find("looksAt = store.generation()"), looks.find("Look.shared"));
    assert!(kept.is_some() && kept < read, "read before the looks are: {looks}");
}
