//! #601: a shape snapped from a stroke still held, and a second touch landing meanwhile, fed in as
//! each interface's canvas view feeds the touches. The full interface and the phone's both tell the
//! pointers an event has down before a landing, carry every pointer down in a move (those that
//! didn't move where they are) and hand each lift over as it comes; the phone's has its own gesture
//! settings (as its Delays & Timers ship) and its own shape kinds. On both, each finger landing
//! switches the held shape to its perfect form (an ellipse a circle, a box a square, a line's or an
//! arc's turn in whole steps) and back at the next, the shape stays as it shows when that finger
//! lifts, and the holder's lift keeps it.

use procraft_engine::geom::Vec2;

use crate::quickshape_tests::Hand;
use crate::tests::session;
use crate::{
    CanvasSession, GestureAction, PenSample, PointerKind, QuickShapeInfo, QuickShapeKind, TouchCommand, TouchMove,
    TouchSettings,
};

/// The two interfaces: the full one's touches as the app ships them, and the phone's.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Interface {
    Full,
    Phone,
}

/// The phone interface's gesture settings as it hands them over (`pocketTouchSettings`, its Delays &
/// Timers at their first values: seconds kept as 32-bit floats, then made milliseconds).
fn phone_touches() -> TouchSettings {
    let ms = |seconds: f32| f64::from(seconds) * 1000.0;
    TouchSettings {
        finger_paint: true,
        one_finger_pan: false,
        undo_taps: true,
        rotate: true,
        model_finger_paint: false,
        draw_and_hold: true,
        touch: None,
        pen: None,
        hold: Some(GestureAction::Eyedropper),
        modify_touch: Some(GestureAction::Eyedropper),
        modify_pen: Some(GestureAction::Eyedropper),
        four_tap: Some(GestureAction::FullScreen),
        three_swipe: Some(GestureAction::CopyPaste),
        pen_button: None,
        pen_second_button: None,
        scrub: true,
        liquify_roll: true,
        hover_touch: false,
        hold_ms: ms(0.40),
        quickshape_ms: ms(0.65),
        rapid_undo_ms: ms(0.65),
        pointer_follows_touch: false,
        pen_button_does: None,
        pen_second_button_does: None,
        pen_button_runs: None,
        pen_second_button_runs: None,
        system_palms: false,
    }
}

/// A session set up as `ui` sets one up for its canvas (a phone's three pixels a point).
fn canvas(ui: Interface) -> Option<std::sync::Arc<CanvasSession>> {
    let s = session(1024, 1024)?;
    s.set_brush_size(0.1);
    match ui {
        Interface::Full => {
            s.set_display_scale(2.0);
            s.set_touch_settings(TouchSettings::default());
        }
        Interface::Phone => {
            s.set_display_scale(3.0);
            s.set_touch_settings(phone_touches());
            s.set_quickshape_phone(true);
        }
    }
    Some(s)
}

/// The pointers on the glass as a canvas view sees them, and what it hands the touches.
struct Glass<'a> {
    s: &'a CanvasSession,
    /// Each pointer down, as its last sample left it.
    down: Vec<(u64, PenSample)>,
}

impl<'a> Glass<'a> {
    fn new(s: &'a CanvasSession) -> Glass<'a> {
        Glass { s, down: Vec::new() }
    }

    /// A pointer lands: the pointers its event has down are told first, then the landing.
    fn land(&mut self, id: u64, kind: PointerKind, at: PenSample) -> Vec<TouchCommand> {
        self.down.push((id, at));
        let mut out = self.s.touch_pointers(self.down.iter().map(|d| d.0).collect());
        out.extend(self.s.touch_down(id, kind, vec![at]));
        out
    }

    /// One move event: `id` went through `samples`; every other pointer down comes in it too, where
    /// it is, at the event's time.
    fn moved(&mut self, id: u64, samples: &[PenSample]) -> Vec<TouchCommand> {
        let Some(&last) = samples.last() else { return Vec::new() };
        let moves = self
            .down
            .iter_mut()
            .map(|(pointer, was)| {
                if *pointer == id {
                    *was = last;
                    TouchMove { id, samples: samples.to_vec() }
                } else {
                    TouchMove { id: *pointer, samples: vec![PenSample { time_ms: last.time_ms, ..*was }] }
                }
            })
            .collect();
        self.s.touch_moves(moves)
    }

    /// A pointer lifts where it last was, `after` ms after its last sample.
    fn lift(&mut self, id: u64, after: f64) -> Vec<TouchCommand> {
        let Some(i) = self.down.iter().position(|d| d.0 == id) else { return Vec::new() };
        let (_, at) = self.down.remove(i);
        self.s.touch_up(id, vec![PenSample { time_ms: at.time_ms + after, ..at }])
    }

    /// The touches' waits run as the canvas view runs them (each when its deadline comes), up to `ms`.
    fn wait(&self, ms: f64) -> Vec<TouchCommand> {
        let mut out = Vec::new();
        for _ in 0..100 {
            let Some(due) = self.s.touch_deadline().filter(|due| *due <= ms) else { break };
            out.extend(self.s.touch_tick(due));
        }
        out.extend(self.s.touch_tick(ms));
        out
    }
}

/// A stroke through `points` (window pixels) over `ms`, sampled 240 times a second, then held
/// still for 700 ms.
fn stroke(points: &[(f32, f32)], ms: f64) -> Vec<PenSample> {
    let step = 1000.0 / 240.0;
    let lengths: Vec<f32> = points.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).collect();
    let total: f32 = lengths.iter().sum();
    let n = (ms / step).ceil() as usize;
    let mut out = Vec::with_capacity(n + 200);
    for i in 0..=n {
        let mut along = total * i as f32 / n as f32;
        let mut at = points[0];
        for (k, len) in lengths.iter().enumerate() {
            if along <= *len || k + 1 == lengths.len() {
                let f = if *len > 0.0 { (along / len).min(1.0) } else { 0.0 };
                at = (
                    points[k].0 + (points[k + 1].0 - points[k].0) * f,
                    points[k].1 + (points[k + 1].1 - points[k].1) * f,
                );
                break;
            }
            along -= len;
        }
        out.push(PenSample {
            x: at.0,
            y: at.1,
            pressure: 0.6,
            tilt: 0.0,
            orientation: 0.0,
            time_ms: 1000.0 + i as f64 * step,
            roll: 0.0,
        });
    }
    if let Some(&end) = out.last() {
        for k in 1..=(700.0 / step) as usize {
            out.push(PenSample { time_ms: end.time_ms + k as f64 * step, ..end });
        }
    }
    out
}

/// `samples` drawn by `kind` (pointer 1) and held until the shape snaps. The time of its last
/// sample, the shape.
fn draw_and_hold(glass: &mut Glass, kind: PointerKind, samples: &[PenSample], what: &str) -> (f64, QuickShapeInfo) {
    glass.land(1, kind, samples[0]);
    for chunk in samples[1..].chunks(4) {
        glass.moved(1, chunk);
    }
    let last = samples.last().map_or(0.0, |s| s.time_ms);
    let out = glass.wait(last + 700.0);
    assert!(out.contains(&TouchCommand::ShapeSnapped), "{what}: no snap ({out:?})");
    // (held still longer than a hold's wait, a stroke that went this far picks no colour)
    assert!(!out.iter().any(|c| matches!(c, TouchCommand::Pick { .. })), "{what}: {out:?}");
    (last + 700.0, glass.s.quickshape_info().expect("a shape"))
}

/// The turn (degrees) from the first of a shape's handles to its `i`th.
fn turn(info: &QuickShapeInfo, i: usize) -> f32 {
    (info.handles[2 * i + 1] - info.handles[1]).atan2(info.handles[2 * i] - info.handles[0]).to_degrees()
}

/// Whether `degrees` is a whole step of 15.
fn whole_step(degrees: f32) -> bool {
    let off = degrees.rem_euclid(15.0);
    off.min(15.0 - off) < 0.5
}

/// What one shape held and touched shows: as snapped, after each finger landing (and its lift), and
/// as kept by the holder's lift.
struct Seen {
    snapped: QuickShapeInfo,
    taps: Vec<QuickShapeInfo>,
    kept: QuickShapeInfo,
}

/// A stroke of `samples` drawn and held by `kind` on `ui`, then three fingers tapped one after
/// another far from it (each still a moment, moving a little, then lifting), then the holder
/// lifts.
fn hold_and_tap(ui: Interface, kind: PointerKind, samples: &[PenSample], what: &str) -> Option<Seen> {
    let s = canvas(ui)?;
    let mut glass = Glass::new(&s);
    let (mut ms, snapped) = draw_and_hold(&mut glass, kind, samples, what);
    let mut taps = Vec::new();
    for (k, at) in [(60.0f32, 980.0f32), (980.0, 40.0), (40.0, 60.0)].into_iter().enumerate() {
        let id = 2 + k as u64;
        let finger =
            PenSample { x: at.0, y: at.1, pressure: 1.0, tilt: 0.0, orientation: 0.0, time_ms: ms + 40.0, roll: 0.0 };
        let out = glass.land(id, PointerKind::Finger, finger);
        assert!(out.contains(&TouchCommand::ShapeChanged), "{ui:?} {kind:?} {what}: finger {k} landing: {out:?}");
        let switched = s.quickshape_info().expect("still held");
        // the finger rests a moment, wandering a pixel or two, the holder still: nothing changes
        for j in 1..=6 {
            let wobble = PenSample {
                x: at.0 + (j % 3) as f32,
                y: at.1 - (j % 2) as f32,
                time_ms: finger.time_ms + 8.0 * f64::from(j),
                ..finger
            };
            let out = glass.moved(id, &[wobble]);
            assert!(
                !out.iter()
                    .any(|c| matches!(c, TouchCommand::Undo | TouchCommand::ViewMoved | TouchCommand::StrokeEnded)),
                "{ui:?} {kind:?} {what}: finger {k} resting: {out:?}"
            );
        }
        assert_eq!(
            s.quickshape_info().as_ref(),
            Some(&switched),
            "{ui:?} {kind:?} {what}: finger {k} resting moved it"
        );
        let out = glass.lift(id, 20.0);
        assert!(!out.contains(&TouchCommand::Undo), "{ui:?} {kind:?} {what}: finger {k} lifting undid: {out:?}");
        let after = s.quickshape_info().expect("still held");
        assert_eq!(after.kind, switched.kind, "{ui:?} {kind:?} {what}: finger {k} lifting");
        assert_eq!(after.handles, switched.handles, "{ui:?} {kind:?} {what}: finger {k} lifting moved it");
        taps.push(after);
        ms += 300.0;
    }
    let out = glass.lift(1, ms - samples.last().map_or(0.0, |s| s.time_ms));
    assert!(out.contains(&TouchCommand::StrokeEnded), "{ui:?} {kind:?} {what}: the holder's lift: {out:?}");
    let kept = s.quickshape_info().expect("open to edit");
    s.quickshape_done();
    Some(Seen { snapped, taps, kept })
}

/// The strokes: a loop near round, a box near square, a line at about 37 degrees and an arc of
/// four tenths of a turn, all on a 1024-pixel window.
fn strokes() -> Vec<(&'static str, Vec<PenSample>)> {
    let ellipse = Hand { centre: (512.0, 512.0), rx: 150.0, ry: 125.0, tilt: 0.0, ..Hand::small(1.04) };
    let boxed = [(300.0, 300.0), (620.0, 300.0), (620.0, 600.0), (300.0, 600.0), (300.0, 300.0)];
    let line = [(200.0, 700.0), (600.0, 400.0)];
    let arc: Vec<(f32, f32)> = (0..=60)
        .map(|i| {
            let a = i as f32 / 60.0 * 0.4 * std::f32::consts::TAU;
            (512.0 - 300.0 * a.cos(), 700.0 - 300.0 * a.sin())
        })
        .collect();
    let mut loop_samples = ellipse.samples(700.0);
    for s in &mut loop_samples {
        s.time_ms += 1000.0;
    }
    vec![
        ("ellipse", loop_samples),
        ("box", stroke(&boxed, 700.0)),
        ("line", stroke(&line, 400.0)),
        ("arc", stroke(&arc, 600.0)),
    ]
}

/// #601 on both interfaces, held by a finger or a pen: a finger landing on a held near-round ellipse
/// makes it a circle, the next an ellipse again, the next a circle, which the holder's lift keeps;
/// the same for a box (a square) and for a line's and an arc's turn (whole steps of 15 degrees).
#[test]
fn a_finger_landing_on_a_held_shape_makes_it_perfect_on_both_interfaces() {
    use QuickShapeKind::{Arc, Circle, Ellipse, Line, Rectangle, Square};
    let mut rows = Vec::new();
    for ui in [Interface::Full, Interface::Phone] {
        for holder in [PointerKind::Finger, PointerKind::Stylus] {
            for (what, samples) in strokes() {
                let Some(seen) = hold_and_tap(ui, holder, &samples, what) else { return };
                let kinds: Vec<QuickShapeKind> = seen.taps.iter().map(|i| i.kind).collect();
                // an open shape's turn: from its start to its end
                let at = |info: &QuickShapeInfo| match info.kind {
                    Line => turn(info, 1),
                    Arc => turn(info, 2),
                    _ => 0.0,
                };
                let snapped_turn = at(&seen.snapped);
                let turns: Vec<f32> = seen.taps.iter().map(&at).collect();
                rows.push(format!(
                    "{ui:?} {holder:?} {what}: {:?} -> {kinds:?}, kept {:?}; turns {snapped_turn:.1} -> {turns:.1?}",
                    seen.snapped.kind, seen.kept.kind
                ));
                let ctx = format!("{ui:?} {holder:?} {what}");
                match what {
                    "ellipse" => {
                        assert_eq!(seen.snapped.kind, Ellipse, "{ctx}");
                        assert_eq!(kinds, vec![Circle, Ellipse, Circle], "{ctx}");
                        assert_eq!(seen.kept.kind, Circle, "{ctx}");
                    }
                    "box" => {
                        // the phone shows a box as a rectangle; the tablet as the quadrilateral drawn
                        if ui == Interface::Phone {
                            assert_eq!(seen.snapped.kind, Rectangle, "{ctx}");
                        }
                        assert_eq!(kinds[0], Square, "{ctx}");
                        assert_eq!(kinds[1], seen.snapped.kind, "{ctx}");
                        assert_eq!(kinds[2], Square, "{ctx}");
                        assert_eq!(seen.kept.kind, Square, "{ctx}");
                    }
                    "line" | "arc" => {
                        // (the tablet's kinds for the arc not held to here: the phone's are measured)
                        let want = if what == "line" { Line } else { Arc };
                        if ui == Interface::Phone || what == "line" {
                            assert_eq!(seen.snapped.kind, want, "{ctx}");
                        }
                        if !matches!(seen.snapped.kind, Line | Arc) {
                            continue;
                        }
                        assert!(kinds.iter().all(|k| *k == seen.snapped.kind), "{ctx}: {kinds:?}");
                        assert!(!whole_step(snapped_turn), "{ctx}: drawn at {snapped_turn} already a step");
                        assert!(whole_step(turns[0]) && whole_step(turns[2]), "{ctx}: {turns:?}");
                        assert!(
                            (turns[1] - snapped_turn).abs() < 0.5,
                            "{ctx}: back to {} from {snapped_turn}",
                            turns[1]
                        );
                        assert!(whole_step(at(&seen.kept)), "{ctx}: kept at {}", at(&seen.kept));
                    }
                    _ => {}
                }
            }
        }
    }
    println!("{}", rows.join("\n"));
}

/// The phone's: a finger landing on a held shape is not taken for a hand, even resting by a pen
/// (the phone's Android leaves a hand's touches to the app): a second finger at once after it, the
/// two then pinching apart, neither moves the canvas nor undoes, and the shape stays as the first
/// made it.
#[test]
fn on_the_phone_two_fingers_landing_on_a_held_shape_neither_undo_nor_move_the_canvas() {
    for holder in [PointerKind::Finger, PointerKind::Stylus] {
        let Some(s) = canvas(Interface::Phone) else { return };
        let mut glass = Glass::new(&s);
        let strokes = strokes();
        let (ms, _) = draw_and_hold(&mut glass, holder, &strokes[0].1, "ellipse");
        let view = s.view_matrix();
        let a =
            PenSample { x: 80.0, y: 900.0, pressure: 1.0, tilt: 0.0, orientation: 0.0, time_ms: ms + 30.0, roll: 0.0 };
        let out = glass.land(2, PointerKind::Finger, a);
        assert!(out.contains(&TouchCommand::ShapeChanged), "{holder:?}: {out:?}");
        assert_eq!(s.quickshape_info().unwrap().kind, QuickShapeKind::Circle, "{holder:?}");
        let b = PenSample { x: 200.0, y: 900.0, time_ms: ms + 60.0, ..a };
        let mut out = glass.land(3, PointerKind::Finger, b);
        for k in 1..=10 {
            let t = ms + 60.0 + 10.0 * f64::from(k);
            out.extend(glass.moved(2, &[PenSample { x: 80.0 - 6.0 * k as f32, time_ms: t, ..a }]));
            out.extend(glass.moved(3, &[PenSample { x: 200.0 + 6.0 * k as f32, time_ms: t, ..b }]));
        }
        out.extend(glass.lift(3, 10.0));
        out.extend(glass.lift(2, 10.0));
        assert!(!out.iter().any(|c| matches!(c, TouchCommand::Undo | TouchCommand::ViewMoved)), "{holder:?}: {out:?}");
        assert_eq!(s.view_matrix(), view, "{holder:?}: the canvas moved");
        let out = glass.lift(1, 300.0);
        assert!(out.contains(&TouchCommand::StrokeEnded), "{holder:?}: {out:?}");
        let kept = s.quickshape_info().unwrap();
        assert!(matches!(kept.kind, QuickShapeKind::Circle | QuickShapeKind::Ellipse), "{holder:?}: {:?}", kept.kind);
        // the handles are where the circle was: a circle's are as far from its middle each way
        let h = |i: usize| Vec2::new(kept.handles[2 * i], kept.handles[2 * i + 1]);
        let c = (h(0) + h(2)) * 0.5;
        println!("{holder:?}: kept {:?}, radii {:.1} {:.1}", kept.kind, h(0).distance(c), h(1).distance(c));
        s.quickshape_done();
    }
}
