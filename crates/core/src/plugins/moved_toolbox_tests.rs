//! Layer tools, moved to version 2 (`docs/plugins/v2.md`): it answers, shows and draws as its
//! version 1 file did, and what someone set on it is there after the update.

use super::moved_tests::{before_and_now, carried_across};
use super::*;
use crate::plugin_migrate_tests::{bundled_id, settled};

const NAME: &str = "layer-toolbox";
const VERSION: &str = "1.3.25";

#[test]
fn layer_tools_on_version_2_answers_as_its_version_1_file_did_switch_by_switch() {
    let id = bundled_id(NAME);
    let both = before_and_now(NAME, VERSION);
    let mut answers = Vec::new();
    for (plugins, _) in &both {
        let hooks = plugins.hooks();
        // four pixels, a row of them as pasted: opaque white, grey, a half clear white, clear
        let row = [255, 255, 255, 255, 128, 128, 128, 255, 255, 255, 255, 128, 9, 9, 9, 0];
        let said = || {
            settled(plugins);
            let mut pasted = row.to_vec();
            let done = hooks.paste_mask() && hooks.paste_rows(&mut pasted, 4);
            let filters: Vec<String> = plugins.filters().into_iter().map(|f| f.name).collect();
            let actions = plugins.actions_in(PluginPlace::Card);
            let answers = (hooks.opacity_together(), hooks.pick_layer(), hooks.paste_mask(), done, pasted);
            format!("{answers:?} {filters:?} {actions:?}")
        };
        let mut all = vec![said()];
        assert!(plugins.set_on(id.clone(), true));
        all.push(said());
        let switches = [
            format!("{id}.opacity"),
            "paste_into_mask".to_owned(),
            "eyedropper_layer".to_owned(),
            format!("{id}.layer_tools"),
            format!("{id}.paper"),
            format!("{id}.grid"),
            format!("{id}.layer_fills"),
            format!("{id}.outline"),
            format!("{id}.effects"),
        ];
        // each on in turn, then each off, the features among them
        for on in [true, false] {
            for switch in &switches {
                assert!(plugins.set_switch(switch.clone(), on), "{switch}");
                all.push(format!("{switch} {on}: {}", said()));
            }
        }
        for switch in &switches[..4] {
            assert!(plugins.set_switch(switch.clone(), true));
        }
        all.push(said());
        assert!(plugins.set_on(id.clone(), false));
        all.push(said());
        answers.push(all);
    }
    for (old, new) in answers[0].iter().zip(&answers[1]) {
        assert_eq!(old, new);
    }
    assert_eq!(answers[0].len(), answers[1].len());
    let all_on = &answers[1][answers[1].len() - 2];
    assert!(all_on.starts_with("(true, true, true, true, "), "{all_on}");
    for (plugins, dir) in both {
        drop(plugins);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn layer_tools_on_version_2_adds_the_grid_its_version_1_file_did_in_one_step() {
    let id = bundled_id(NAME);
    let both = before_and_now(NAME, VERSION);
    let mut drawn = Vec::new();
    for (plugins, _) in &both {
        let Some(s) = crate::tests::session(120, 120) else { return };
        s.use_plugins(Arc::clone(plugins));
        assert!(plugins.set_on(id.clone(), true));
        for switch in ["layer_fills", "grid"] {
            assert!(plugins.set_switch(format!("{id}.{switch}"), true));
        }
        s.set_color(1.0, 0.5, 0.0);
        let mut grids = Vec::new();
        for (spacing, line) in [(20.0, 1.0), (31.0, 7.0), (500.0, 3.0), (8.0, 20.0)] {
            assert!(plugins.set_slider(format!("{id}.spacing"), spacing).is_some());
            assert!(plugins.set_slider(format!("{id}.line"), line).is_some());
            let before = s.layers().len();
            // (run at once: the sliders it goes by are those of the card as it was tapped)
            assert!(plugins.run_action(format!("{id}.add"), Arc::clone(&s)));
            settled(plugins);
            let layer = s.layers().into_iter().find(|l| l.current).unwrap();
            let pixels = crate::plugin_migrate_tests::layer_pixels(&s, layer.id);
            grids.push((s.layers().len() - before, layer.name, pixels));
            assert!(s.undo().is_some());
            assert_eq!(s.layers().len(), before, "one step takes the whole grid back");
        }
        drawn.push(grids);
    }
    for ((old, new), at) in drawn[0].iter().zip(&drawn[1]).zip(0..) {
        assert_eq!((old.0, &old.1), (1, &"Grid".to_owned()));
        assert_eq!((new.0, &new.1), (1, &"Grid".to_owned()));
        assert!(old.2 == new.2, "grid {at} is drawn otherwise");
        assert!(old.2.iter().any(|b| *b != 0), "grid {at} is empty");
    }
    for (plugins, dir) in both {
        drop(plugins);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn what_someone_set_on_layer_tools_version_1_comes_across_to_version_2() {
    let set = |plugins: &Plugins, id: &str| {
        for switch in ["layer_tools", "opacity", "layer_fills", "grid", "effects", "posterise"] {
            assert!(plugins.set_switch(format!("{id}.{switch}"), true));
        }
        // (two kept under the settings the app had before)
        assert!(plugins.set_switch("eyedropper_layer".to_owned(), true));
        assert!(plugins.set_switch("paste_into_mask".to_owned(), true));
        assert!(plugins.set_slider(format!("{id}.spacing"), 40.0).is_some());
        assert!(plugins.set_slider(format!("{id}.steps"), 6.0).is_some());
    };
    carried_across(NAME, VERSION, &set, &|plugins, id| {
        let hooks = plugins.hooks();
        assert!(hooks.opacity_together() && hooks.pick_layer() && hooks.paste_mask());
        assert!(plugins.filters().iter().any(|f| f.id == format!("{id}.posterise")));
        assert_eq!(plugins.actions_in(PluginPlace::Card).len(), 1);
        // let go again as it is turned off
        assert!(plugins.set_switch("eyedropper_layer".to_owned(), false));
        assert!(plugins.set_switch(format!("{id}.layer_tools"), false));
        settled(plugins);
        assert!(!hooks.opacity_together() && !hooks.pick_layer() && !hooks.paste_mask());
        assert!(plugins.set_switch(format!("{id}.layer_tools"), true));
        assert!(plugins.set_switch("eyedropper_layer".to_owned(), true));
        settled(plugins);
    });
}
