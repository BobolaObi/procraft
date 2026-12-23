//! Undo and redo while Crop and Resize or the guide editor is open, by each way in (the session's
//! own, as a key, a button or a plugin asks for them, and fingers tapped): the artwork under the
//! editor stays as it is, and the editor's own changes go back and come again one at a time (on a
//! headless GPU; skipped without one).

use std::sync::Arc;

use crate::tests::{pixel, sample, session, text_info};
use crate::{CanvasSession, GuideType, PointerKind, TouchCommand};

/// The editors open over the artwork.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Editor {
    Crop,
    Guide,
}

const EDITORS: [Editor; 2] = [Editor::Crop, Editor::Guide];

/// Opens `editor` as the apps do, the canvas where it moves to.
fn open(s: &CanvasSession, editor: Editor) {
    match editor {
        Editor::Crop => {
            s.crop_begin();
            s.set_touch_cropping(true);
        }
        Editor::Guide => {
            s.guide_edit_begin();
            s.set_touch_guide_editing(true);
        }
    }
    let mut st = s.shared.lock();
    st.view = st.view_motion.take().map(|m| m.to).or(st.view);
}

/// Closes it: Cancel, or Done.
fn close(s: &CanvasSession, editor: Editor, keep: bool) {
    match editor {
        Editor::Crop => {
            s.set_touch_cropping(false);
            s.crop_end(keep);
        }
        Editor::Guide => {
            s.set_touch_guide_editing(false);
            s.guide_edit_end(keep);
        }
    }
    let mut st = s.shared.lock();
    st.view = st.view_motion.take().map(|m| m.to).or(st.view);
}

/// `fingers` tapped, and what the app does of what the touches ask.
fn tap(s: &CanvasSession, fingers: u8, ms: f64) {
    let mut out = Vec::new();
    for i in 0..fingers {
        out.extend(s.touch_down(u64::from(i), PointerKind::Finger, vec![sample(15.0 + 20.0 * f32::from(i), 90.0, ms)]));
    }
    for i in 0..fingers {
        out.extend(s.touch_up(u64::from(i), vec![sample(15.0 + 20.0 * f32::from(i), 90.0, ms + 60.0)]));
    }
    for command in out {
        match command {
            TouchCommand::Undo => _ = s.undo(),
            TouchCommand::Redo => _ = s.redo(),
            _ => {}
        }
    }
}

fn dot(s: &CanvasSession, x: f32, y: f32) {
    s.stroke_begin(PointerKind::Finger, vec![sample(x, y, 0.0)]);
    s.stroke_end(vec![]);
}

/// Two dots drawn, the second undone: a step to undo and one to redo.
fn drawn() -> Option<Arc<CanvasSession>> {
    let s = session(100, 100)?;
    s.set_color(0.0, 0.0, 0.0);
    s.set_brush_size(0.3);
    dot(&s, 20.0, 20.0);
    dot(&s, 80.0, 80.0);
    s.undo();
    Some(s)
}

/// Whether each dot shows.
fn dots(s: &CanvasSession) -> (bool, bool) {
    (pixel(s, 20, 20)[0] < 128, pixel(s, 80, 80)[0] < 128)
}

#[test]
fn undo_and_redo_in_crop_and_the_guide_editor_leave_the_artwork_alone() {
    for editor in EDITORS {
        let Some(s) = drawn() else { return };
        assert_eq!(dots(&s), (true, false));
        open(&s, editor);
        for _ in 0..3 {
            assert_eq!(s.undo(), None, "{editor:?}");
        }
        assert_eq!(dots(&s), (true, false), "undone under {editor:?}");
        for _ in 0..3 {
            assert_eq!(s.redo(), None, "{editor:?}");
        }
        assert_eq!(dots(&s), (true, false), "redone under {editor:?}");
        // fingers tapped, two and three
        tap(&s, 2, 1000.0);
        assert_eq!(dots(&s), (true, false), "two fingers in {editor:?}");
        tap(&s, 3, 3000.0);
        assert_eq!(dots(&s), (true, false), "three fingers in {editor:?}");
        // no step is offered of the artwork's
        let info = s.info();
        assert_eq!((info.can_undo, info.can_redo), (false, false), "{editor:?}");
        // closed, the artwork's steps are all there still
        close(&s, editor, false);
        let info = s.info();
        assert_eq!((info.can_undo, info.can_redo), (true, true), "{editor:?}");
        s.redo();
        assert_eq!(dots(&s), (true, true));
        s.undo();
        s.undo();
        assert_eq!(dots(&s), (false, false));
    }
}

/// The apps ask for a finished text's step first, to edit that text again: not under an editor.
#[test]
fn undo_in_crop_and_the_guide_editor_doesn_t_open_a_text_under_them() {
    for editor in EDITORS {
        let Some(s) = session(100, 100) else { return };
        let text = s.text_begin(None, text_info("Hi")).expect("a text layer");
        s.text_end(true);
        assert_eq!(s.text_undo_layer(), Some(text));
        open(&s, editor);
        assert_eq!(s.text_undo_layer(), None, "{editor:?}");
        close(&s, editor, false);
        assert_eq!(s.text_undo_layer(), Some(text));
        s.undo();
        assert_eq!(s.text_redo_layer(), Some(text));
        open(&s, editor);
        assert_eq!(s.text_redo_layer(), None, "{editor:?}");
        close(&s, editor, false);
        assert_eq!(s.text_redo_layer(), Some(text));
    }
}

/// One finger dragged from `from` to `to`, begun at `ms`.
fn drag(s: &CanvasSession, from: (f32, f32), to: (f32, f32), ms: f64) {
    s.touch_down(0, PointerKind::Finger, vec![sample(from.0, from.1, ms)]);
    for k in 1..=4u8 {
        let t = f32::from(k) / 4.0;
        let at = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
        s.touch_move(0, vec![sample(at.0, at.1, ms + 16.0 * f64::from(k))]);
    }
    s.touch_up(0, vec![sample(to.0, to.1, ms + 90.0)]);
}

/// `states` stepped back through from the last, and forward again, by two and three fingers tapped,
/// `now` telling the state: each a step, and past either end nothing.
fn stepped<T: PartialEq + std::fmt::Debug>(s: &CanvasSession, states: &[T], now: impl Fn() -> T) {
    let mut ms = 100_000.0;
    let mut tapped = |fingers| {
        ms += 2000.0;
        tap(s, fingers, ms);
    };
    assert_eq!(Some(&now()), states.last());
    for (i, state) in states.iter().enumerate().rev().skip(1) {
        tapped(2);
        assert_eq!(&now(), state, "undone to {i}");
    }
    tapped(2);
    assert_eq!(Some(&now()), states.first(), "nothing before the first");
    assert_eq!((s.info().can_undo, s.info().can_redo), (false, true));
    for (i, state) in states.iter().enumerate().skip(1) {
        tapped(3);
        assert_eq!(&now(), state, "redone to {i}");
    }
    tapped(3);
    assert_eq!(Some(&now()), states.last(), "nothing after the last");
    assert_eq!((s.info().can_undo, s.info().can_redo), (true, false));
}

#[test]
fn undo_in_crop_goes_back_a_change_at_a_time_and_redo_makes_them_again() {
    let Some(s) = session(400, 400) else { return };
    s.set_brush_size(0.3);
    dot(&s, 200.0, 200.0);
    open(&s, Editor::Crop);
    // the frame, the settings, and where the canvas and its frame show, to a hundredth of a pixel
    let now = || {
        let c = s.crop_shown().expect("open");
        let places: Vec<i32> = c.corners.iter().chain(&[c.angle * 100.0]).map(|v| (v * 100.0).round() as i32).collect();
        (c.width as u32, c.height as u32, c.resample, (c.size_width, c.size_height), c.dpi as u32, places)
    };
    let side = || {
        let c = s.crop_shown().expect("open").corners;
        ((c[2] + c[4]) / 2.0, (c[3] + c[5]) / 2.0)
    };
    let mut states = vec![now()];
    // the right side dragged in, twice: a step each
    for ms in [0.0, 1000.0] {
        let (x, y) = side();
        drag(&s, (x, y), (x - 30.0, y), ms);
        states.push(now());
    }
    // the turn's slider dragged: one step however many moves, and let go, another drag another
    for turns in [[0.05, 0.1, 0.2], [0.25, 0.3, 0.4]] {
        for angle in turns {
            s.crop_set_angle(angle);
        }
        s.editor_let_go();
        states.push(now());
    }
    // a width typed, digit by digit
    for typed in [1, 12, 123] {
        s.crop_set_size(Some(typed), None);
    }
    states.push(now());
    s.crop_set_dpi(300.0);
    states.push(now());
    s.crop_set_resample(true);
    states.push(now());
    s.crop_reset();
    {
        let mut st = s.shared.lock();
        st.view = st.view_motion.take().map(|m| m.to).or(st.view);
    }
    states.push(now());
    // the lock and snapping are no steps, nor a drag a second finger called off
    s.crop_set_aspect_locked(true);
    s.crop_set_aspect_locked(false);
    s.crop_set_snapping(true);
    let (x, y) = side();
    s.touch_down(0, PointerKind::Finger, vec![sample(x, y, 5000.0)]);
    s.touch_move(0, vec![sample(x - 40.0, y, 5016.0)]);
    s.touch_down(1, PointerKind::Finger, vec![sample(50.0, 350.0, 5400.0)]);
    s.touch_up(1, vec![sample(50.0, 350.0, 5900.0)]);
    s.touch_up(0, vec![sample(x - 40.0, y, 5910.0)]);
    stepped(&s, &states, now);
    // a change after an undo is the end of what could be redone
    s.undo();
    s.crop_set_dpi(72.0);
    assert_eq!(s.redo(), None);
    // Done is one step of the artwork, taken back whole
    s.undo();
    s.undo();
    s.undo();
    let kept = s.crop_shown().expect("open").width as u32;
    assert_ne!(kept, 400);
    close(&s, Editor::Crop, true);
    assert_eq!(s.undo().as_deref(), Some("Crop canvas"));
    assert_eq!((s.info().width, s.crop_shown()), (400, None));
    assert_eq!(s.undo().as_deref(), Some("Paint stroke"));
}

/// Undone while a finger still drags the frame, the drag goes back, and moving on moves nothing.
#[test]
fn undo_under_a_held_drag_in_crop_takes_the_drag_back() {
    let Some(s) = session(400, 400) else { return };
    open(&s, Editor::Crop);
    let c = s.crop_shown().expect("open").corners;
    let (x, y) = ((c[2] + c[4]) / 2.0, (c[3] + c[5]) / 2.0);
    let width = || s.crop_shown().map_or(0.0, |c| c.width);
    s.touch_down(0, PointerKind::Finger, vec![sample(x, y, 0.0)]);
    s.touch_move(0, vec![sample(x - 40.0, y, 16.0)]);
    assert!(width() < 400.0 && s.info().can_undo);
    assert_eq!(s.undo().as_deref(), Some("Crop and Resize"));
    assert_eq!(width(), 400.0);
    s.touch_move(0, vec![sample(x - 60.0, y, 32.0)]);
    s.touch_up(0, vec![sample(x - 60.0, y, 48.0)]);
    assert_eq!(width(), 400.0);
    assert_eq!((s.undo(), s.redo()), (None, None));
}

#[test]
fn undo_in_the_guide_editor_goes_back_a_change_at_a_time_and_done_is_one_step() {
    let Some(s) = session(400, 400) else { return };
    let layer = s.layers()[0].id;
    let assisted = || s.layers().iter().any(|l| l.id == layer && l.assisted);
    s.set_guide_on(true);
    let first = s.guide();
    open(&s, Editor::Guide);
    let now = || {
        let g = s.guide();
        (g.kind, g.assisted, [g.opacity, g.thickness, g.size, g.hue], g.symmetry, g.centre, g.handle, g.vanishing)
    };
    let mut states = vec![now()];
    let look = |opacity: Option<f32>, thickness: Option<f32>, hue: Option<f32>| {
        let g = s.guide();
        s.set_guide_look(opacity.unwrap_or(g.opacity), thickness.unwrap_or(g.thickness), g.size, hue.unwrap_or(g.hue));
    };
    // a slider dragged is one step, another slider another
    for v in [0.5, 0.6, 0.7] {
        look(Some(v), None, None);
    }
    states.push(now());
    for v in [0.1, 0.2] {
        look(None, Some(v), None);
    }
    states.push(now());
    look(None, None, Some(0.8));
    states.push(now());
    // a size typed
    for typed in ["5", "50"] {
        s.set_guide_length(typed.to_owned(), crate::GuideUnit::Pixels);
    }
    states.push(now());
    // the centre dragged, twice: a step each
    for ms in [0.0, 1000.0] {
        let c = s.guide().centre;
        drag(&s, (c[0], c[1]), (c[0] + 30.0, c[1] + 10.0), ms);
        states.push(now());
    }
    // points added by taps, one of them deleted
    s.set_guide_kind(GuideType::Perspective);
    states.push(now());
    for (x, ms) in [(150.0, 3000.0), (250.0, 4000.0)] {
        tap(&s, 1, ms);
        s.touch_down(0, PointerKind::Finger, vec![sample(x, 200.0, ms + 500.0)]);
        s.touch_up(0, vec![sample(x, 200.0, ms + 550.0)]);
        if x < 200.0 {
            // (the first tap gave a point too)
            assert_eq!(s.guide().vanishing.len(), 4);
        }
    }
    assert_eq!(s.guide().vanishing.len(), 6);
    let all = s.guide().vanishing;
    s.undo();
    let two = now();
    s.undo();
    states.push(now());
    s.redo();
    states.push(two);
    s.redo();
    assert_eq!(s.guide().vanishing, all);
    states.push(now());
    s.remove_vanishing_point(1);
    states.push(now());
    // Symmetry puts Assisted Drawing on with it, and undone takes it off
    s.set_guide_kind(GuideType::Symmetry);
    states.push(now());
    s.set_guide_assisted(false);
    states.push(now());
    s.set_guide_assisted(true);
    states.push(now());
    stepped(&s, &states, now);
    // Done: one step of the artwork, the layer's Drawing Assist in it
    close(&s, Editor::Guide, true);
    assert!(assisted() && s.guide().kind == GuideType::Symmetry);
    assert_eq!(s.undo().as_deref(), Some("Edit Drawing Guide"));
    let back = s.guide();
    assert!(!assisted() && back.on);
    assert_eq!((back.kind, back.opacity, back.size, back.hue), (first.kind, first.opacity, first.size, first.hue));
    assert_eq!(s.redo().as_deref(), Some("Edit Drawing Guide"));
    assert!(assisted() && s.guide().kind == GuideType::Symmetry);
    // cancelled, or closed as it was: no step
    let steps = || s.shared.lock().canvas.as_deref().map(procraft_gpu::Canvas::steps_ahead);
    let before = steps();
    open(&s, Editor::Guide);
    s.set_guide_kind(GuideType::Grid);
    close(&s, Editor::Guide, false);
    open(&s, Editor::Guide);
    close(&s, Editor::Guide, true);
    assert_eq!(steps(), before);
    assert_eq!(s.guide().kind, GuideType::Symmetry);
}

#[test]
fn showing_and_hiding_the_guide_are_steps_of_the_artwork() {
    let Some(s) = session(100, 100) else { return };
    s.set_color(0.0, 0.0, 0.0);
    s.set_brush_size(0.3);
    s.set_guide_on(true);
    s.set_guide_on(true);
    dot(&s, 20.0, 20.0);
    s.set_guide_on(false);
    assert_eq!(s.undo().as_deref(), Some("Drawing Guide off"));
    assert!(s.guide().on && dots(&s).0);
    assert_eq!(s.redo().as_deref(), Some("Drawing Guide off"));
    assert!(!s.guide().on && dots(&s).0);
    s.undo();
    assert_eq!(s.undo().as_deref(), Some("Paint stroke"));
    assert!(s.guide().on && !dots(&s).0);
    assert_eq!(s.undo().as_deref(), Some("Drawing Guide on"));
    assert!(!s.guide().on);
    assert_eq!(s.undo(), None);
}

/// Two fingers held still in the editors undo its changes again and again, three redo them, as
/// outside them; the artwork under them stays as it is.
#[test]
fn fingers_held_in_the_editors_step_again_and_again() {
    for editor in EDITORS {
        let Some(s) = drawn() else { return };
        open(&s, editor);
        let start = match editor {
            Editor::Crop => s.crop_shown().unwrap().dpi,
            Editor::Guide => s.guide().opacity,
        };
        for i in 1..=5u8 {
            match editor {
                Editor::Crop => s.crop_set_dpi(100.0 + 10.0 * f32::from(i)),
                Editor::Guide => _ = s.set_guide_look(0.1 * f32::from(i), 0.5, 100.0, 0.5),
            }
            s.editor_let_go();
        }
        let now = || match editor {
            Editor::Crop => s.crop_shown().unwrap().dpi,
            Editor::Guide => s.guide().opacity,
        };
        let last = now();
        assert_ne!(start, last);
        let hold = |fingers: u8, ms: f64| {
            let mut out = Vec::new();
            for i in 0..fingers {
                let at = 15.0 + 20.0 * f32::from(i);
                out.extend(s.touch_down(u64::from(i), PointerKind::Finger, vec![sample(at, 90.0, ms)]));
            }
            // (held 5 s: the steps run out long before)
            for _ in 0..40 {
                let Some(due) = s.touch_deadline().filter(|due| *due < ms + 5000.0) else { break };
                out.extend(s.touch_tick(due));
            }
            for i in 0..fingers {
                let at = 15.0 + 20.0 * f32::from(i);
                out.extend(s.touch_up(u64::from(i), vec![sample(at, 90.0, ms + 5000.0)]));
            }
            let steps = out.iter().filter(|c| matches!(c, TouchCommand::Undo | TouchCommand::Redo)).count();
            for command in out {
                match command {
                    TouchCommand::Undo => _ = s.undo(),
                    TouchCommand::Redo => _ = s.redo(),
                    _ => {}
                }
            }
            steps
        };
        assert!(hold(2, 10_000.0) > 5, "{editor:?}");
        assert_eq!(now(), start, "{editor:?}: all undone");
        assert!(hold(3, 20_000.0) > 5, "{editor:?}");
        assert_eq!(now(), last, "{editor:?}: all redone");
        assert_eq!(dots(&s), (true, false), "{editor:?}");
        close(&s, editor, false);
        assert_eq!((s.info().can_undo, s.info().can_redo), (true, true), "{editor:?}");
    }
}

/// With an editor open the app is told to do undo, redo and the view's moves alone, whether a key,
/// a QuickMenu button, a pen's button or a plugin asks; closed, all of them again.
#[test]
fn only_undo_redo_and_the_view_s_moves_are_done_in_the_editors() {
    use crate::{AppCommand, KeyShortcut as K, QuickAction as Q, TouchSettings};
    let dir = std::env::temp_dir().join(format!("procraft-editor-commands-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let plugins = crate::Plugins::with_store(dir.to_string_lossy().into_owned());
    let quick = |action| AppCommand::Quick { action, x: 5.0, y: 5.0 };
    let key = |shortcut| AppCommand::Key { shortcut };
    let done =
        [quick(Q::Undo), quick(Q::Redo), quick(Q::FitCanvas), key(K::Undo), key(K::Redo), key(K::ZoomView { by: 1.1 })];
    let not = [
        quick(Q::ClearLayer),
        quick(Q::NewLayer),
        quick(Q::FlipHorizontal),
        quick(Q::Liquify),
        quick(Q::GuidePerspective),
        quick(Q::CopyPasteMenu),
        key(K::CopyLayer),
        key(K::CutLayer),
        key(K::Paste),
        key(K::ClearLayer),
        key(K::DuplicateLayer),
        key(K::Paint),
        key(K::Erase),
        key(K::Transform),
        key(K::QuickMenu),
        key(K::BrushSize { by: 0.05 }),
        key(K::Nudge { dx: 1.0, dy: 0.0 }),
    ];
    for editor in EDITORS {
        let Some(s) = drawn() else { return };
        s.use_plugins(Arc::clone(&plugins));
        open(&s, editor);
        for command in &done {
            assert!(plugins.dispatch(command.clone()), "{editor:?} {command:?}");
        }
        for command in &not {
            assert!(!plugins.dispatch(command.clone()), "{editor:?} {command:?}");
        }
        // a plugin's own
        assert!(plugins.run_command("layer.new".into(), String::new()));
        assert!(plugins.run_command("edit.undo".into(), String::new()));
        assert_eq!(plugins.take_commands().len(), 1, "{editor:?}");
        // a pen's buttons, double-tap and squeeze
        s.set_touch_settings(TouchSettings {
            pen_button_does: Some(Q::ClearLayer),
            pen_second_button_runs: Some("org.example.paint".to_owned()),
            ..TouchSettings::default()
        });
        assert_eq!(s.touch_pen_button(false, 5.0, 5.0), vec![], "{editor:?}");
        assert_eq!(s.touch_pen_button(true, 5.0, 5.0), vec![], "{editor:?}");
        assert_eq!(s.touch_pen_double_tap(crate::PenPreferred::SwitchEraser, 5.0, 5.0), vec![], "{editor:?}");
        s.set_touch_settings(TouchSettings { pen_button_does: Some(Q::Undo), ..TouchSettings::default() });
        assert_eq!(s.touch_pen_button(false, 5.0, 5.0), vec![TouchCommand::Undo], "{editor:?}");
        s.set_touch_settings(TouchSettings::default());
        let tool = s.info().tool;
        assert_eq!(s.touch_pen_button(false, 5.0, 5.0), vec![], "{editor:?}");
        assert_eq!(s.info().tool, tool, "{editor:?}: the eraser isn't taken");
        close(&s, editor, false);
        for command in done.iter().chain(&not) {
            assert!(plugins.dispatch(command.clone()), "closed: {command:?}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Drawing Assist turned on and off changes no pixel: the pictures made of the other layers are
/// kept, and none of them is drawn again.
#[test]
fn drawing_assist_turned_over_draws_no_layer_again() {
    let Some(s) = session(100, 100) else { return };
    s.set_brush_size(0.3);
    for i in 0..12u8 {
        s.add_layer();
        dot(&s, 10.0 + 6.0 * f32::from(i), 50.0);
    }
    // (as a big artwork on a small device, which draws around what it keeps of the other layers)
    s.shared.lock().canvas.as_mut().unwrap().set_resident_budget(5 * 100 * 100 * 4);
    pixel(&s, 50, 50);
    let middle = s.layers()[6].id;
    s.select_layer(middle);
    // (they are made a part a render)
    let before = std::iter::repeat_with(|| {
        let shown = pixel(&s, 50, 50);
        (s.shared.lock().canvas.as_deref().unwrap().composites_cached(), shown)
    })
    .take(200)
    .skip_while(|(made, _)| !made)
    .map(|(_, shown)| shown)
    .next()
    .expect("made around pictures of the other layers");
    let made = || {
        let st = s.shared.lock();
        let canvas = st.canvas.as_deref().unwrap();
        canvas.layers_composited()
    };
    let mut drawn = Vec::new();
    let mut step = |what: &dyn Fn()| {
        let from = made();
        what();
        assert_eq!(pixel(&s, 50, 50), before);
        drawn.push(made() - from);
    };
    step(&|| assert!(s.set_guide_assisted(true).assisted));
    step(&|| assert_eq!(s.undo().as_deref(), Some("Drawing Assist on")));
    assert!(!s.guide().assisted);
    step(&|| assert_eq!(s.redo().as_deref(), Some("Drawing Assist on")));
    assert!(s.guide().assisted);
    eprintln!("layers drawn again: {drawn:?}");
    assert!(drawn.iter().all(|n| *n <= 1), "layers drawn again: {drawn:?}");
}
