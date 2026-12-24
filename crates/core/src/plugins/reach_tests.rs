//! How much of a plugin an interface lacking some of the app's parts has (`Plugins::reach`): the
//! phone interface lacks the tablet's layout parts, its sizes and slider look, hardware keys and
//! pen buttons.

use super::*;
use crate::plugin_migrate_tests::bundled_id;

/// The hooks the phone interface lacks, as its Plugins page passes them.
const PHONE_LACKS: [&str; 20] = [
    "floating_panels",
    "pin_panels",
    "panel_layout",
    "key_shortcut",
    "interface_scale",
    "interface_part_scale",
    "keep_clear",
    "slider_look",
    "picker",
    "colour_triangle",
    "colour_panel",
    "floating_picker_only",
    "randomise_brush",
    "stroke_sound",
    "inbetween",
    "brush_preview_colour",
    "layer_label",
    "reference_windows",
    "hide_notices",
    "hide_undo_notice",
];
const PHONE_LACKS_PLACES: [PluginPlace; 5] =
    [PluginPlace::Pen, PluginPlace::Adjustments, PluginPlace::Layer, PluginPlace::Layers, PluginPlace::Frame];
const PHONE_LACKS_PARTS: [&str; 6] = ["filters", "layer_kinds", "kinds", "brush_controls", "menu", "keys"];

fn store(name: &str) -> String {
    let dir = std::env::temp_dir().join(format!("procraft-reach-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir.to_string_lossy().into_owned()
}

fn phone_fit(plugins: &Plugins, name: &str) -> PluginFit {
    plugins.reach(
        bundled_id(name),
        PluginInterface::Pocket,
        PHONE_LACKS.iter().map(|h| h.to_string()).collect(),
        PHONE_LACKS_PLACES.to_vec(),
        PHONE_LACKS_PARTS.iter().map(|h| h.to_string()).collect(),
    )
}

#[test]
fn the_phone_has_none_of_the_layout_and_keys_plugins_and_names_what_it_lacks_of_the_others() {
    let dir = store("bundled");
    let plugins = Plugins::with_bundled(dir.clone());
    for name in ["edit-layout", "pop-up-palette"] {
        let fit = phone_fit(&plugins, name);
        assert_eq!(fit.reach, PluginReach::Nothing, "{name}: {fit:?}");
        assert!(!fit.lacking.is_empty(), "{name}");
    }
    // (version 2, its door opened as it runs: its manifest says which interface it is made for)
    let keys = phone_fit(&plugins, "keyboard-shortcuts");
    assert_eq!((keys.reach, keys.made_for), (PluginReach::Nothing, vec![PluginInterface::Full]));
    // a ring opened only by a pen button
    assert_eq!(phone_fit(&plugins, "pop-up-palette").lacking, ["pen"]);
    // some of these: what they lack named, nothing they don't
    for (name, lacks) in [
        ("interface-look", "slider_look"),
        ("brush-extras", "randomise_brush"),
        ("brush-extras", "stroke_sound"),
        ("colour-tools", "picker"),
        // (version 2, their hooks those their features name)
        ("layer-toolbox", "filters"),
        ("view-tools", "reference_windows"),
    ] {
        let fit = phone_fit(&plugins, name);
        assert_eq!(fit.reach, PluginReach::Part, "{name}: {fit:?}");
        assert!(fit.lacking.iter().any(|l| l == lacks), "{name}: {fit:?}");
    }
    assert_eq!(phone_fit(&plugins, "layer-toolbox").lacking, ["filters"], "its other tools are there");
    // the folder and the guide's segments (version 2, their parts at run time) reach it all
    for name in ["storage-folder", "radial-segments"] {
        assert_eq!(phone_fit(&plugins, name), PluginFit { reach: PluginReach::All, lacking: vec![], made_for: vec![] });
    }
    // every bundled plugin: all of it exactly when it lacks nothing and is made for it, and only
    // what was said lacking
    for (name, _) in crate::bundled::BUNDLED {
        let fit = phone_fit(&plugins, name);
        assert_eq!(fit.reach == PluginReach::All, fit.lacking.is_empty() && fit.made_for.is_empty(), "{name}: {fit:?}");
        for l in &fit.lacking {
            let said = PHONE_LACKS.contains(&l.as_str())
                || PHONE_LACKS_PARTS.contains(&l.as_str())
                || PHONE_LACKS_PLACES.iter().any(|p| p.name() == l);
            assert!(said, "{name}: {l}");
        }
    }
    // lacking nothing (the full interface), everything reaches; an id not imported too
    let full = plugins.reach(bundled_id("edit-layout"), PluginInterface::Full, vec![], vec![], vec![]);
    assert_eq!(full.reach, PluginReach::All);
    let none =
        plugins.reach("org.example.none".into(), PluginInterface::Pocket, vec!["key_shortcut".into()], vec![], vec![]);
    assert_eq!(none.reach, PluginReach::All);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_rule_counts_hooks_places_off_the_card_and_parts_and_a_manifest_s_interfaces_come_first() {
    use crate::plugin_run::Hook;
    let lacking = [Hook::InterfaceScale, Hook::KeepClear];
    let pen = [PluginPlace::Pen];
    let fit = |hooks: &[Hook], places: &[PluginPlace], parts: &[&str], made_for: Vec<PluginInterface>| {
        plugin_fit(
            (hooks, places, parts),
            (&lacking[..], &pen[..], &["filters".to_owned()][..]),
            made_for,
            PluginInterface::Pocket,
        )
    };
    let reach = |hooks: &[Hook], places: &[PluginPlace], parts: &[&str]| fit(hooks, places, parts, vec![]).reach;
    assert_eq!(reach(&[Hook::InterfaceScale], &[], &[]), PluginReach::Nothing);
    assert_eq!(reach(&[Hook::InterfaceScale, Hook::Position], &[], &[]), PluginReach::Part);
    assert_eq!(fit(&[Hook::InterfaceScale, Hook::Position], &[], &[], vec![]).lacking, ["interface_scale"]);
    assert_eq!(reach(&[Hook::Position], &[PluginPlace::Pen], &[]), PluginReach::Part);
    assert_eq!(reach(&[], &[PluginPlace::Pen], &[]), PluginReach::Nothing);
    // its card is always there: an action only there counts for nothing
    assert_eq!(reach(&[], &[PluginPlace::Pen, PluginPlace::Card], &[]), PluginReach::Nothing);
    assert_eq!(reach(&[], &[PluginPlace::Card], &[]), PluginReach::All);
    assert_eq!(reach(&[], &[], &[]), PluginReach::All);
    // a place named twice is one part
    assert_eq!(fit(&[], &[PluginPlace::Pen, PluginPlace::Pen, PluginPlace::Canvas], &[], vec![]).lacking, ["pen"]);
    assert_eq!(reach(&[Hook::Position], &[], &["filters"]), PluginReach::Part);
    assert_eq!(reach(&[], &[], &["filters", "layer_kinds"]), PluginReach::Part);
    // made for the full interface alone: none of it here, whatever it uses
    let full_only = fit(&[Hook::Position], &[], &[], vec![PluginInterface::Full]);
    assert_eq!((full_only.reach, full_only.made_for), (PluginReach::Nothing, vec![PluginInterface::Full]));
    // made for both: by what it uses
    assert_eq!(
        fit(&[Hook::Position], &[], &[], vec![PluginInterface::Full, PluginInterface::Pocket]).reach,
        PluginReach::All
    );
    assert_eq!(fit(&[Hook::KeepClear], &[], &[], vec![PluginInterface::Pocket]).reach, PluginReach::Nothing);
}

#[test]
fn a_manifest_s_interfaces_are_read_once_each_and_names_the_app_doesn_t_know_passed_over() {
    use serde_json::json;
    let read = |v: serde_json::Value| crate::plugin_file::interfaces_of(Some(&v));
    assert_eq!(read(json!(["full", "pocket"])), [PluginInterface::Full, PluginInterface::Pocket]);
    assert_eq!(read(json!(["pocket", "watch", "pocket"])), [PluginInterface::Pocket]);
    assert!(read(json!("full")).is_empty());
    assert!(read(json!([1, null])).is_empty());
    assert!(crate::plugin_file::interfaces_of(None).is_empty());
    for (name, interface) in [("full", PluginInterface::Full), ("pocket", PluginInterface::Pocket)] {
        assert_eq!(PluginInterface::named(name), Some(interface));
        assert_eq!(interface.name(), name);
    }
    // every hook's name is its own
    for name in crate::plugin_run::HOOK_NAMES {
        assert_eq!(crate::plugin_run::Hook::named(name).map(crate::plugin_run::Hook::name), Some(name));
    }
}
