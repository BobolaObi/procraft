//! The selection tool's Color Fill, as the app works it: a lasso drawn with the pen and closed by
//! a tap on its first point shows filled with the colour, the tool closing fills it, and one undo
//! takes the fill back, every time, with the frames drawn on a thread of their own or not.

use crate::selection::{SelectionDisplay, SelectionJoin};
use crate::tests::{READY, frame_of, run_loop, sample, session};
use crate::touch::{SelectKind, SelectTouch};
use crate::{CanvasSession, PointerKind};

/// The composite as it is once what is queued is laid (what the screen shows, but for bands).
fn composite(s: &CanvasSession) -> Vec<u8> {
    let mut guard = s.shared.lock();
    let st = &mut *guard;
    let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
    canvas.render(gpu, &mut st.doc, None);
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
    canvas.read_composite(gpu).unwrap()
}

/// Waits (a few seconds at most) until the render loop owes the canvas nothing: no frame asked
/// for, nothing it lays a part at a time. (Not until no frame comes: a selection shown in bands
/// drifts, a frame each time they move a pixel.)
fn laid(s: &CanvasSession) {
    let began = std::time::Instant::now();
    while began.elapsed() < std::time::Duration::from_secs(5) {
        std::thread::sleep(std::time::Duration::from_millis(5));
        let st = s.shared.lock();
        let owed = st.needs_frame || st.canvas.as_ref().is_some_and(|c| c.wants_frame() || c.lays_over_frames());
        if !owed && !s.shared.input_waiting() {
            return;
        }
    }
}

/// The layer's own pixels.
fn layer_pixels(s: &CanvasSession) -> Vec<u8> {
    let mut guard = s.shared.lock();
    let st = &mut *guard;
    let current = st.doc.current();
    let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
    canvas.render(gpu, &mut st.doc, None);
    canvas.read_layer(gpu, current).unwrap()
}

/// Pixel (`x`, `y`) of an RGBA8 picture `side` pixels wide.
fn at(picture: &[u8], side: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * side + x) * 4) as usize;
    [picture[i], picture[i + 1], picture[i + 2], picture[i + 3]]
}

/// How many pixels two pictures differ in, by more than a level.
fn differing(a: &[u8], b: &[u8]) -> usize {
    a.chunks(4).zip(b.chunks(4)).filter(|(p, q)| p.iter().zip(*q).any(|(x, y)| x.abs_diff(*y) > 1)).count()
}

/// The selection tool opening with Color Fill on, freehand, adding: as the app opens it.
fn open_tool(s: &CanvasSession) {
    s.set_touch_selecting(Some(SelectTouch { kind: SelectKind::Freehand, join: SelectionJoin::Add, threshold: 0.5 }));
    s.set_selection_display(SelectionDisplay::ColourFill);
}

/// The tool closing (another tool chosen), as the app closes it; true if it filled.
fn close_tool(s: &CanvasSession) -> bool {
    let changed = s.close_selection_tool(true);
    s.set_touch_selecting(None);
    s.set_selection_display(SelectionDisplay::Stripes);
    changed
}

/// A lasso drawn with the pen round (`cx`, `cy`), `r` across, from `*ms` on: dragged most of the
/// way round, lifted (the path left open), then closed by a tap on its first point.
fn lasso(s: &CanvasSession, cx: f32, cy: f32, r: f32, ms: &mut f64) {
    let point = |k: usize| {
        let a = k as f32 / 40.0 * std::f32::consts::TAU;
        (cx + r * a.cos(), cy + r * 0.8 * a.sin())
    };
    let (x0, y0) = point(0);
    let _ = s.touch_down(1, PointerKind::Stylus, vec![sample(x0, y0, *ms)]);
    for k in 1..=36 {
        *ms += 8.0;
        let (x, y) = point(k);
        let _ = s.touch_move(1, vec![sample(x, y, *ms)]);
    }
    *ms += 8.0;
    let (x, y) = point(36);
    let _ = s.touch_up(1, vec![sample(x, y, *ms)]);
    // the tap on its first point closes it
    *ms += 300.0;
    let _ = s.touch_down(1, PointerKind::Stylus, vec![sample(x0 + 1.0, y0, *ms)]);
    *ms += 40.0;
    let _ = s.touch_up(1, vec![sample(x0 + 1.0, y0, *ms)]);
    *ms += 300.0;
}

/// Draws the lasso's fills on a canvas with a line of ink across it, each closed, filled as the
/// tool closes and then undone (`frames`: the render loop drawing on a thread of its own as the
/// app's does, else a frame drawn here after each call); some redone and undone again, some undone
/// with the tool opened again. Returns, for each round, whether the undo left the canvas as it was
/// before the fill (its composite and the layer).
fn fill_and_undo(frames: bool, rounds: usize) -> Option<Vec<(bool, bool)>> {
    let s = session(300, 300)?;
    let running = frames.then(|| run_loop(&s, READY));
    let frame = |s: &CanvasSession| {
        if frames {
            std::thread::sleep(std::time::Duration::from_millis(4));
        } else {
            frame_of(s, 300);
        }
    };
    // ink across the middle
    s.set_color(0.0, 0.0, 0.0);
    s.set_brush_size(0.3);
    s.stroke_begin(PointerKind::Finger, vec![sample(20.0, 150.0, 0.0)]);
    s.stroke_add((1..=20).map(|i| sample(20.0 + i as f32 * 13.0, 150.0, i as f64 * 16.0)).collect());
    s.stroke_end(vec![sample(280.0, 150.0, 340.0)]);
    s.set_color(1.0, 0.0, 0.0);
    let mut ms = 1000.0;
    let mut out = Vec::new();
    for round in 0..rounds {
        if frames {
            laid(&s);
        }
        let before = composite(&s);
        let layer_before = layer_pixels(&s);
        let (cx, cy) = (60.0 + (round % 4) as f32 * 60.0, 70.0 + (round % 3) as f32 * 70.0);
        open_tool(&s);
        frame(&s);
        lasso(&s, cx, cy, 30.0, &mut ms);
        frame(&s);
        assert!(s.has_selection(), "round {round}: the lasso closed into a selection");
        assert!(close_tool(&s), "round {round}: the tool closing filled it");
        frame(&s);
        let filled = composite(&s);
        assert_eq!(at(&filled, 300, cx as u32, cy as u32 - 10), [255, 0, 0, 255], "round {round}: filled");
        assert!(!s.has_selection(), "round {round}: the fill ended the selection");
        assert!(s.info().can_undo, "round {round}");
        // undone: at once, or with the tool opened again first, or after a redo
        match round % 3 {
            1 => {
                s.undo();
                frame(&s);
                s.redo();
                frame(&s);
                s.undo();
            }
            2 => {
                open_tool(&s);
                frame(&s);
                s.undo();
                frame(&s);
                // the selection back with the tool open shows covered by the colour again, as
                // any selection does with Color Fill on (the layer itself as it was)
                if round == 2 {
                    let shown = at(&composite(&s), 300, cx as u32, cy as u32 - 10);
                    eprintln!("undone with the tool open again: {shown:?} shows where the fill was");
                }
                // (closed without filling it again: as another tool chosen would close it, which
                // fills it again only with Color Fill still on)
                s.set_touch_selecting(None);
                s.set_selection_display(SelectionDisplay::Stripes);
            }
            _ => {
                s.undo();
            }
        }
        frame(&s);
        if frames {
            laid(&s);
        }
        let undone = composite(&s);
        let layer = layer_pixels(&s);
        let (shown, laid) = (differing(&before, &undone), differing(&layer_before, &layer));
        if shown > 0 || laid > 0 {
            eprintln!("round {round}: after the undo {shown} pixels show otherwise, {laid} differ on the layer");
        }
        out.push((shown == 0, laid == 0));
        assert!(s.has_selection(), "round {round}: the undo brought the selection back");
        s.select_none();
        frame(&s);
    }
    drop(running);
    Some(out)
}

/// Thellme_14 (discord): a lasso filled by the selection tool's Color Fill could sometimes not be
/// undone. Twenty fills, each undone (some after a redo, some with the tool opened again), leave the
/// canvas as it was each time, its layer and what shows; with frames drawn here after each call.
#[test]
fn a_lasso_filled_by_color_fill_is_undone_every_time() {
    let Some(rounds) = fill_and_undo(false, 20) else { return };
    let missed: Vec<usize> = rounds.iter().enumerate().filter(|(_, r)| **r != (true, true)).map(|(i, _)| i).collect();
    eprintln!("color fill undone, frames drawn here: {} rounds, {} missed {missed:?}", rounds.len(), missed.len());
    assert!(missed.is_empty(), "undo left the fill in rounds {missed:?}: {rounds:?}");
}

/// As [`a_lasso_filled_by_color_fill_is_undone_every_time`], the render loop drawing the frames on
/// a thread of its own as the app's does.
#[test]
fn a_lasso_filled_by_color_fill_is_undone_every_time_as_the_frames_draw() {
    let Some(rounds) = fill_and_undo(true, 20) else { return };
    let missed: Vec<usize> = rounds.iter().enumerate().filter(|(_, r)| **r != (true, true)).map(|(i, _)| i).collect();
    eprintln!(
        "color fill undone, the render loop drawing: {} rounds, {} missed {missed:?}",
        rounds.len(),
        missed.len()
    );
    assert!(missed.is_empty(), "undo left the fill in rounds {missed:?}: {rounds:?}");
}

/// A lasso closed with Color Fill on, the tool still open (its colour showing over the layer),
/// then undone before the tool closes, `rounds` times (`frames`: the render loop drawing on a
/// thread of its own as the app's does, else a frame drawn here after each call). Returns, for
/// each round, how many pixels showed the preview and how many still showed otherwise than before
/// once the undo took the selection away, and how many differ on the layer.
fn preview_undone(frames: bool, rounds: usize) -> Option<Vec<(usize, usize, usize)>> {
    let s = session(300, 300)?;
    let running = frames.then(|| run_loop(&s, READY));
    let frame = |s: &CanvasSession| {
        if frames {
            std::thread::sleep(std::time::Duration::from_millis(4));
            laid(s);
        } else {
            frame_of(s, 300);
        }
    };
    // ink across the middle, then the colour the lassos fill with
    s.set_color(0.0, 0.0, 0.0);
    s.set_brush_size(0.3);
    s.stroke_begin(PointerKind::Finger, vec![sample(20.0, 150.0, 0.0)]);
    s.stroke_add((1..=20).map(|i| sample(20.0 + i as f32 * 13.0, 150.0, i as f64 * 16.0)).collect());
    s.stroke_end(vec![sample(280.0, 150.0, 340.0)]);
    s.set_color(1.0, 0.0, 0.0);
    frame(&s);
    let mut ms = 1000.0;
    let mut out = Vec::new();
    for round in 0..rounds {
        open_tool(&s);
        frame(&s);
        let before = composite(&s);
        let layer_before = layer_pixels(&s);
        let (cx, cy) = (90.0 + (round % 3) as f32 * 60.0, 110.0 + (round % 2) as f32 * 80.0);
        lasso(&s, cx, cy, 40.0, &mut ms);
        frame(&s);
        assert!(s.has_selection(), "round {round}: the lasso closed into a selection");
        let shown = differing(&before, &composite(&s));
        assert_eq!(at(&composite(&s), 300, cx as u32, cy as u32 - 10), [255, 0, 0, 255], "round {round}: shown filled");
        // undone with the tool still open: the selection goes, and the colour with it
        s.undo();
        frame(&s);
        assert!(!s.has_selection(), "round {round}: the undo took the selection away");
        let left = differing(&before, &composite(&s));
        let laid_on = differing(&layer_before, &layer_pixels(&s));
        if left > 0 || laid_on > 0 {
            eprintln!(
                "round {round}: {shown} pixels showed the fill; after the undo {left} still show it, {laid_on} differ on the layer"
            );
        }
        out.push((shown, left, laid_on));
        // the path the undo opened again goes as the tool closes (another tool chosen)
        let _ = s.close_selection_tool(false);
        s.set_touch_selecting(None);
        s.set_selection_display(SelectionDisplay::Stripes);
        s.select_none();
        frame(&s);
    }
    drop(running);
    Some(out)
}

/// A lasso closed with Color Fill on and undone while the tool was still open left its colour
/// showing over the drawing until each part of it was drawn again (undoing strokes showed holes
/// in it). Ten rounds, frames drawn here: each undo leaves the canvas showing as it was.
#[test]
fn color_fill_shown_while_the_tool_is_open_goes_when_the_lasso_is_undone() {
    let Some(rounds) = preview_undone(false, 10) else { return };
    eprintln!("color fill shown, then undone with the tool open (frames drawn here): {rounds:?}");
    assert!(rounds.iter().all(|r| r.0 > 1000), "each lasso showed filled: {rounds:?}");
    assert!(rounds.iter().all(|r| r.1 == 0 && r.2 == 0), "the fill stayed shown after the undo: {rounds:?}");
}

/// As [`color_fill_shown_while_the_tool_is_open_goes_when_the_lasso_is_undone`], the render loop
/// drawing the frames on a thread of its own as the app's does.
#[test]
fn color_fill_shown_while_the_tool_is_open_goes_when_the_lasso_is_undone_as_the_frames_draw() {
    let Some(rounds) = preview_undone(true, 10) else { return };
    eprintln!("color fill shown, then undone with the tool open (the render loop drawing): {rounds:?}");
    assert!(rounds.iter().all(|r| r.0 > 1000), "each lasso showed filled: {rounds:?}");
    assert!(rounds.iter().all(|r| r.1 == 0 && r.2 == 0), "the fill stayed shown after the undo: {rounds:?}");
}

/// How many pixels of an RGBA8 frame are within 24 levels of `colour` (red, green and blue).
fn coloured(frame: &[u8], colour: [u8; 3]) -> usize {
    frame.chunks(4).filter(|p| p.iter().zip(colour).all(|(a, b)| a.abs_diff(b) <= 24)).count()
}

/// A ring of ink on the current layer, the paint colour then pure blue: what is outside the ring
/// is what a colour selection at (10, 10) takes.
fn ring_then_blue(s: &CanvasSession) {
    s.set_brush_size(0.05);
    s.set_color(0.0, 0.0, 0.0);
    let ring: Vec<_> = (0..=64)
        .map(|i| {
            let t = i as f32 / 64.0 * std::f32::consts::TAU;
            sample(50.0 + 30.0 * t.cos(), 50.0 + 30.0 * t.sin(), f64::from(i) * 8.0)
        })
        .collect();
    s.stroke_begin(PointerKind::Finger, ring[..1].to_vec());
    s.stroke_add(ring[1..].to_vec());
    s.stroke_end(vec![]);
    s.set_color(0.0, 0.0, 1.0);
}

/// The colour a selection being slid shows covered in (the selection blue, as the screen shows it).
const SLID_COVER: [u8; 3] = [50, 117, 247];
const PAINT_BLUE: [u8; 3] = [0, 0, 255];

/// Discord, 2026-12-07 (flashing): an automatic selection's threshold dragged with Color Fill on
/// flashed the canvas between two blues several times a second, as the app set the selection's
/// look to covered for each step of the drag and back to Color Fill's right after, a frame drawn
/// between them now and then. The look is now the engine's to keep through the drag: each step
/// shown as the app works it (the step shown, a frame, the app's look set again, a frame), every
/// frame shows the same, Color Fill's paint colour; and without Color Fill, the selection blue
/// while it is dragged and the tint once it is let go.
#[test]
fn a_colour_selection_dragged_shows_one_look_every_frame() {
    use crate::touch::TouchCommand;
    let Some(s) = session(100, 100) else { return };
    ring_then_blue(&s);
    for colour_fill in [true, false] {
        let look = if colour_fill { SelectionDisplay::ColourFill } else { SelectionDisplay::Tint };
        s.set_touch_selecting(Some(SelectTouch {
            kind: SelectKind::Automatic,
            join: SelectionJoin::Add,
            threshold: 0.2,
        }));
        s.set_selection_display(look);
        let _ = s.touch_down(1, PointerKind::Finger, vec![sample(10.0, 10.0, 0.0)]);
        let (mut frames, mut changes, mut last) = (0, 0, None);
        for step in 1..=20 {
            let ms = f64::from(step) * 30.0;
            let out = s.touch_move(1, vec![sample(10.0 + step as f32 * 2.0, 10.0, ms)]);
            let Some(threshold) = out.iter().find_map(|c| match c {
                TouchCommand::SelectionThreshold { threshold, done: false, .. } => Some(*threshold),
                _ => None,
            }) else {
                continue;
            };
            for host_step in 0..2 {
                if host_step == 0 {
                    s.show_colour_selection(10.0, 10.0, threshold);
                } else {
                    s.set_selection_display(look);
                }
                let frame = frame_of(&s, 100);
                let shown = (coloured(&frame, PAINT_BLUE) > 1000, coloured(&frame, SLID_COVER) > 1000);
                frames += 1;
                if last.is_some_and(|l| l != shown) {
                    changes += 1;
                }
                last = Some(shown);
                let want = if colour_fill { (true, false) } else { (false, true) };
                assert_eq!(shown, want, "Color Fill {colour_fill}, step {step}.{host_step}: (paint blue, cover blue)");
            }
        }
        let _ = s.touch_up(1, vec![sample(50.0, 10.0, 700.0)]);
        s.set_selection_display(look);
        let after = frame_of(&s, 100);
        eprintln!("Color Fill {colour_fill}: {frames} frames while dragged, the look changed {changes} times");
        assert!(frames >= 8, "the drag showed {frames} frames");
        assert_eq!(changes, 0, "the look flashed");
        // let go: Color Fill's colour stays; the tint takes the cover's place
        assert_eq!(coloured(&after, PAINT_BLUE) > 1000, colour_fill);
        assert_eq!(coloured(&after, SLID_COVER), 0, "the cover went with the drag");
        s.select_none();
    }
}

/// Discord, 2026-12-07 (undo): an automatic selection shown filled by Color Fill, undone, left the
/// fill on the screen (the composite redrawn only where the selection put back reached), blocks of
/// it going as later undos redrew their parts. Undone, no pixel of the fill shows.
#[test]
fn an_automatic_selection_shown_filled_and_undone_leaves_no_fill() {
    let Some(s) = session(100, 100) else { return };
    ring_then_blue(&s);
    s.set_touch_selecting(Some(SelectTouch { kind: SelectKind::Automatic, join: SelectionJoin::Add, threshold: 0.2 }));
    s.set_selection_display(SelectionDisplay::ColourFill);
    let before = coloured(&frame_of(&s, 100), PAINT_BLUE);
    s.select_by_colour(10.0, 10.0, 0.2, SelectionJoin::Add, false);
    let filled = coloured(&frame_of(&s, 100), PAINT_BLUE);
    s.undo();
    assert!(!s.has_selection(), "the undo took the selection back");
    let undone = coloured(&frame_of(&s, 100), PAINT_BLUE);
    eprintln!("paint blue pixels: {before} before, {filled} shown filled, {undone} after the undo");
    assert_eq!(before, 0);
    assert!(filled > 4000, "the fill showed outside the ring: {filled}");
    assert_eq!(undone, 0, "the undo left the fill showing");
}
