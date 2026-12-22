//! Undo and redo while Crop and Resize or the guide editor is open, by each way in (the session's
//! own, as a key, a button or a plugin asks for them, and fingers tapped): the artwork under the
//! editor stays as it is (on a headless GPU; skipped without one).

use std::sync::Arc;

use crate::tests::{pixel, sample, session, text_info};
use crate::{CanvasSession, PointerKind, TouchCommand};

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
