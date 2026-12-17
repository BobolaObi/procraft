//! The selection tool's Freehand worked with a finger, as the phone interface works it (its touch
//! settings are the app's own): a path drawn and tapped out, closed on its first point, and what
//! becomes of one left open when the tool closes or another way of selecting is chosen.

use crate::selection::SelectionJoin;
use crate::tests::{sample, session};
use crate::touch::{SelectKind, SelectTouch, TouchCommand};
use crate::{CanvasSession, PointerKind};

fn tool(kind: SelectKind) -> Option<SelectTouch> {
    Some(SelectTouch { kind, join: SelectionJoin::Add, threshold: 0.5 })
}

/// A finger drawn from (`x0`, `y`) to (`x1`, `y`) from `ms` on, resting for a second where it
/// lands first; what it asked of the app.
fn stretch(s: &CanvasSession, x0: f32, x1: f32, y: f32, ms: f64) -> Vec<TouchCommand> {
    let mut out = s.touch_down(1, PointerKind::Finger, vec![sample(x0, y, ms)]);
    out.extend(s.touch_tick(ms + 1000.0));
    for i in 1..=20 {
        let x = x0 + (x1 - x0) * i as f32 / 20.0;
        out.extend(s.touch_move(1, vec![sample(x, y, ms + 1000.0 + f64::from(i) * 16.0)]));
    }
    out.extend(s.touch_up(1, vec![sample(x1, y, ms + 1336.0)]));
    out
}

fn tap(s: &CanvasSession, x: f32, y: f32, ms: f64) -> Vec<TouchCommand> {
    let mut out = s.touch_down(1, PointerKind::Finger, vec![sample(x, y, ms)]);
    out.extend(s.touch_up(1, vec![sample(x, y, ms + 40.0)]));
    out
}

#[test]
fn a_finger_draws_a_lasso_taps_its_sides_and_closes_it_on_its_first_point() {
    let Some(s) = session(300, 300) else { return };
    s.set_touch_selecting(tool(SelectKind::Freehand));
    let points = || s.freehand_path().len() / 2;
    let out = stretch(&s, 50.0, 250.0, 50.0, 1000.0);
    // told as it is drawn, for the app to show it; held first, it is no eyedropper's touch
    assert!(out.iter().filter(|c| **c == TouchCommand::FreehandChanged).count() >= 15, "{out:?}");
    assert!(!out.iter().any(|c| matches!(c, TouchCommand::Pick { .. })), "{out:?}");
    let drawn = points();
    assert!(drawn >= 15, "{drawn}");
    // lifted, it stays open: nothing is selected yet
    assert!(!s.has_selection());
    // two taps quickly after one another, close together: a point each, joined by straight sides
    assert!(tap(&s, 250.0, 250.0, 4000.0).contains(&TouchCommand::FreehandChanged));
    assert!(tap(&s, 220.0, 250.0, 4150.0).contains(&TouchCommand::FreehandChanged));
    assert_eq!(points(), drawn + 2);
    assert_eq!(&s.freehand_path()[drawn * 2..], &[250.0, 250.0, 220.0, 250.0]);
    // a tap by its first point closes it
    let out = tap(&s, 55.0, 53.0, 6000.0);
    assert!(out.contains(&TouchCommand::SelectionChanged), "{out:?}");
    assert!(s.has_selection() && s.freehand_path().is_empty());
    // its path shows until it is settled
    assert_eq!(s.selection_outlines().len(), 1);
    s.set_touch_selecting(None);
}

/// A path still open is closed into the selection by the tool closing, told before the touches are
/// told to paint again; told those first, the path is gone. Another way of selecting told on its
/// own (never closed in between) leaves it open to be closed.
#[test]
fn an_open_lasso_is_kept_by_closing_the_tool_before_the_touches() {
    for closed_first in [true, false] {
        let Some(s) = session(300, 300) else { return };
        s.set_touch_selecting(tool(SelectKind::Freehand));
        let _ = stretch(&s, 50.0, 250.0, 50.0, 1000.0);
        let _ = tap(&s, 250.0, 250.0, 4000.0);
        if closed_first {
            assert!(s.close_selection_tool(false));
        }
        s.set_touch_selecting(None);
        if !closed_first {
            let _ = s.close_selection_tool(false);
        }
        assert_eq!(s.has_selection(), closed_first);
        assert!(s.freehand_path().is_empty());
    }
    let Some(s) = session(300, 300) else { return };
    s.set_touch_selecting(tool(SelectKind::Freehand));
    let _ = stretch(&s, 50.0, 250.0, 50.0, 1000.0);
    let _ = tap(&s, 250.0, 250.0, 4000.0);
    let open = s.freehand_path();
    s.set_touch_selecting(tool(SelectKind::Rectangle));
    assert_eq!(s.freehand_path(), open);
    s.close_freehand();
    assert!(s.has_selection());
}
