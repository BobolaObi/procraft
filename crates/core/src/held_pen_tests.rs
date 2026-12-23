use std::sync::Arc;

use procraft_engine::document::LayerId;

use crate::tests::{no_streamline, pixel, sample, session};
use crate::{CanvasSession, PointerKind, ToolKind};

const PEN: PointerKind = PointerKind::Stylus;

fn canvas() -> Option<(Arc<CanvasSession>, u64)> {
    let s = session(96, 96)?;
    no_streamline(&s);
    s.set_color(1.0, 0.0, 0.0);
    s.set_brush_size(0.1);
    let layer = s.layers()[0].id;
    Some((s, layer))
}

/// The layer's own pixel at `x`, `y`.
fn at(s: &CanvasSession, layer: u64, x: usize, y: usize) -> [u8; 4] {
    let _ = pixel(s, 0, 0);
    let px = s.shared.lock().layer_pixels(LayerId(layer)).unwrap();
    px[(y * 96 + x) * 4..][..4].try_into().unwrap()
}

/// How much paint lies along a stroke across at `y`.
fn along(s: &CanvasSession, layer: u64, y: usize) -> [u8; 5] {
    [10, 30, 50, 70, 86].map(|x| at(s, layer, x, y)[3])
}

fn moves(s: &CanvasSession, y: f32, steps: std::ops::RangeInclusive<u8>) {
    for i in steps {
        s.stroke_add(vec![sample(6.0 + f32::from(i) * 4.0, y, f64::from(i) * 8.0)]);
    }
}

fn across(s: &CanvasSession, y: f32) {
    s.stroke_begin(PEN, vec![sample(6.0, y, 0.0)]);
    moves(s, y, 1..=20);
    s.stroke_end(vec![sample(88.0, y, 168.0)]);
}

fn name(s: &CanvasSession, layer: u64) -> String {
    s.layers().into_iter().find(|l| l.id == layer).unwrap().name
}

#[test]
fn a_stroke_drawn_inside_a_plugins_step_is_whole_once_it_ends_and_a_step_of_its_own() {
    let Some((s, layer)) = canvas() else { return };
    let was = name(&s, layer);
    let step = s.plugin_step();
    assert!(s.rename_layer(layer, "Before".into()));
    across(&s, 48.0);
    assert_eq!(along(&s, layer, 48), [0; 5], "nothing is drawn inside the step");
    assert!(s.rename_layer(layer, "The plugin's".into()));
    // what the painter sets once the pen lifted is for the next stroke
    s.set_color(0.0, 0.0, 1.0);
    s.shared.lock().tool = ToolKind::Erase;
    drop(step);
    assert!(along(&s, layer, 48).iter().all(|&a| a > 0), "{:?}", along(&s, layer, 48));
    let paint = at(&s, layer, 50, 48);
    assert!(paint[0] > 0 && paint[1..3] == [0, 0], "the colour the pen came down with: {paint:?}");
    assert_eq!(s.shared.lock().color, [0.0, 0.0, 1.0]);
    assert!(s.shared.lock().tool == ToolKind::Erase && s.shared.lock().held_pen.is_empty());
    s.undo();
    assert_eq!((along(&s, layer, 48), name(&s, layer).as_str()), ([0; 5], "The plugin's"));
    s.undo();
    assert_eq!(name(&s, layer), was, "the plugin's changes are one step");
    s.redo();
    s.redo();
    assert!(along(&s, layer, 48).iter().all(|&a| a > 0));
}

#[test]
fn a_stroke_still_drawn_as_the_step_ends_goes_on_from_where_it_began() {
    let Some((s, layer)) = canvas() else { return };
    // the pen's input taken as it comes, and by the frames
    for (frames, y) in [(false, 30.0), (true, 60.0)] {
        s.shared.set_frames_take_pen(frames);
        let step = s.plugin_step();
        s.stroke_begin(PEN, vec![sample(6.0, y, 0.0)]);
        moves(&s, y, 1..=8);
        assert!(s.shared.lock().stroke.is_none());
        drop(step);
        assert!(s.shared.lock().stroke.is_some(), "it began as the step ended");
        moves(&s, y, 9..=20);
        s.stroke_lift(vec![sample(88.0, y, 168.0)]);
        let paint = along(&s, layer, y as usize);
        assert!(paint.iter().all(|&a| a > 0), "taken by the frames {frames}: {paint:?}");
        // and one that lifts inside the step, the next begun before it ends
        let step = s.plugin_step();
        for y in [y + 10.0, y + 20.0] {
            s.stroke_begin(PEN, vec![sample(6.0, y, 0.0)]);
            moves(&s, y, 1..=20);
            s.stroke_lift(vec![sample(88.0, y, 168.0)]);
        }
        drop(step);
        for y in [y as usize + 10, y as usize + 20] {
            let paint = along(&s, layer, y);
            assert!(paint.iter().all(|&a| a > 0), "taken by the frames {frames}, at {y}: {paint:?}");
        }
    }
}

#[test]
fn undo_and_redo_inside_a_plugins_step_are_done_in_turn_as_it_ends() {
    let Some((s, layer)) = canvas() else { return };
    let was = name(&s, layer);
    across(&s, 20.0);
    let step = s.plugin_step();
    s.rename_layer(layer, "The plugin's".into());
    // from the plugin's own thread it is turned away; from another it waits, without a wait there
    assert_eq!(s.undo(), None);
    assert!(s.shared.lock().held_pen.is_empty());
    let elsewhere = |undo: bool| {
        std::thread::scope(|t| {
            t.spawn(|| if undo { s.undo() } else { s.redo() }).join().unwrap();
        });
    };
    elsewhere(true);
    assert_eq!(name(&s, layer), "The plugin's");
    drop(step);
    assert_eq!(name(&s, layer), was, "the plugin's step taken back");
    assert!(along(&s, layer, 20).iter().all(|&a| a > 0), "and only that");
    let step = s.plugin_step();
    elsewhere(false);
    drop(step);
    assert_eq!(name(&s, layer), "The plugin's", "and made again");
    // a stroke, undo, another stroke: each in its turn
    let step = s.plugin_step();
    across(&s, 48.0);
    elsewhere(true);
    across(&s, 76.0);
    drop(step);
    assert_eq!(along(&s, layer, 48), [0; 5], "the stroke undone");
    assert!(along(&s, layer, 76).iter().all(|&a| a > 0), "the one after it kept");
    assert!(along(&s, layer, 20).iter().all(|&a| a > 0));
}

#[test]
fn a_stroke_called_off_inside_a_plugins_step_is_never_drawn() {
    let Some((s, layer)) = canvas() else { return };
    let step = s.plugin_step();
    across(&s, 20.0);
    s.stroke_begin(PEN, vec![sample(6.0, 48.0, 0.0)]);
    moves(&s, 48.0, 1..=10);
    s.stroke_cancel();
    drop(step);
    assert_eq!(along(&s, layer, 48), [0; 5]);
    assert!(along(&s, layer, 20).iter().all(|&a| a > 0), "the one before it stays");
    assert!(s.shared.lock().held_pen.is_empty());
}
