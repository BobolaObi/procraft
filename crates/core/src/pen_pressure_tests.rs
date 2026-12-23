//! What a brush's pressure settings do to a pen's stroke and a finger's (#642): its Size by
//! pressure and its curve, on the brush studio's pad as the stroke is drawn and as it is laid
//! again, on the canvas, and on the canvas with the brush library opened again.

use std::sync::Arc;

use crate::tests::{no_streamline, sample, session};
use crate::{CanvasSession, PenSample, PointerKind};

/// The canvases' and the pads' side, pixels.
const SIDE: u32 = 400;
/// Where strokes are measured: pressed about 0.2, 0.55 and 0.9.
const COLUMNS: [usize; 3] = [80, 200, 320];
/// Samples in a stroke.
const SAMPLES: u32 = 120;
/// The brush's curve pulled up, as the issue's video pulls it: a light press counts as a hard one.
const PULLED: [f32; 6] = [0.0, 0.0, 0.3, 0.85, 1.0, 1.0];
const STRAIGHT: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

/// A stroke across the middle by `pointer`, pressed from 0.1 to 1 of an ordinary press by a pen
/// whose pressure reaches `scale` times its share of its most force, four samples at a time.
fn stroke(s: &CanvasSession, pointer: PointerKind, scale: f32) {
    let samples: Vec<PenSample> = (0..=SAMPLES)
        .map(|i| {
            let t = i as f32 / SAMPLES as f32;
            let at = sample(20.0 + 360.0 * t, SIDE as f32 / 2.0, f64::from(i) * 4.0);
            PenSample { pressure: (0.1 + 0.9 * t) / scale, ..at }
        })
        .collect();
    s.set_pen_pressure_scale(scale);
    let (first, rest) = samples.split_at(1);
    let (rest, last) = rest.split_at(rest.len() - 1);
    s.stroke_begin(pointer, first.to_vec());
    for few in rest.chunks(4) {
        s.stroke_add(few.to_vec());
    }
    s.stroke_end(last.to_vec());
}

/// How many rows are painted at each of [`COLUMNS`].
fn thickness(s: &CanvasSession) -> [usize; 3] {
    let mut st = s.shared.lock();
    let layer = st.doc.current();
    let pixels = st.layer_pixels(layer).expect("the layer's pixels");
    let side = SIDE as usize;
    COLUMNS.map(|x| (0..side).filter(|y| pixels.get((y * side + x) * 4 + 3).is_some_and(|&a| a > 0)).count())
}

fn alike(a: [usize; 3], b: [usize; 3]) -> bool {
    a.iter().zip(&b).all(|(a, b)| a.abs_diff(*b) <= 1)
}

/// The pad painting like the studio's brush, its strokes laid again with it.
fn synced(pad: &Arc<CanvasSession>, studio: &Arc<CanvasSession>) {
    Arc::clone(pad).sync_pad(Arc::clone(studio), 1.0, 1.0, 1.0);
    for _ in 0..1000 {
        if !pad.pad_syncing() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the pad is still being drawn again");
}

fn new_pad(studio: &Arc<CanvasSession>) -> Option<Arc<CanvasSession>> {
    let pad = session(SIDE, SIDE)?;
    pad.keep_strokes();
    synced(&pad, studio);
    pad.begin_own_stroke();
    Some(pad)
}

/// A canvas painting with a plain brush whose ends don't taper.
fn plain_canvas() -> Option<Arc<CanvasSession>> {
    let s = session(SIDE, SIDE)?;
    no_streamline(&s);
    s.studio_begin();
    for taper in ["pen_taper_start", "pen_taper_end", "touch_taper_start", "touch_taper_end"] {
        s.set_studio_setting(taper.to_owned(), 0.0);
    }
    s.set_studio_setting("preview_size".to_owned(), 0.6);
    s.studio_end(true);
    Some(s)
}

/// The issue's steps with a pen: its pressure sizes the stroke as Size and the curve say, and the
/// stroke is as thick as it is drawn on the pad, laid again there on the second picture and in
/// place, and when drawn before the settings changed; so too on the canvas, and with the library
/// opened again. By a pen whose pressure is its share of full (Android's) and by one whose
/// pressure reaches past it (an iPad's).
#[test]
fn a_pen_s_stroke_is_sized_by_its_pressure_alike_live_laid_again_and_reopened() {
    for scale in [1.0, 25.0 / 6.0] {
        let Some(studio) = plain_canvas() else { return };
        studio.studio_begin();
        // drawn with Size at nothing, and laid again with each setting after
        studio.set_studio_setting("pressure_size".to_owned(), 0.0);
        let Some(before) = new_pad(&studio) else { return };
        stroke(&before, PointerKind::Stylus, scale);
        let even = thickness(&before);
        println!("reach {scale:.2}, Size 0: {even:?}");
        assert!(even[0] >= 20 && even[0].abs_diff(even[2]) <= 1, "an even stroke to compare with: {even:?}");
        let mut straight = [0; 3];
        for (size, curve) in [(0.85, &STRAIGHT[..]), (-0.57, &STRAIGHT[..]), (-1.0, &STRAIGHT[..]), (-1.0, &PULLED[..])]
        {
            studio.studio_begin();
            studio.set_studio_setting("pressure_size".to_owned(), size);
            studio.set_studio_curve(curve.to_vec());
            let Some(pad) = new_pad(&studio) else { return };
            stroke(&pad, PointerKind::Stylus, scale);
            let live = thickness(&pad);
            synced(&pad, &studio);
            let again = thickness(&pad);
            pad.replay_strokes();
            let in_place = thickness(&pad);
            synced(&before, &studio);
            let drawn_before = thickness(&before);
            // on the canvas, and with the library as it was kept
            studio.studio_end(true);
            let Some(reopened) = session(SIDE, SIDE) else { return };
            assert!(reopened.load_brush_library(studio.saved_brush_library()));
            let Some(canvas) = session(SIDE, SIDE) else { return };
            canvas.shared.lock().library = studio.shared.lock().library.clone();
            let [canvas, reopened] = [canvas, reopened].map(|s| {
                s.set_brush_size(0.35);
                stroke(&s, PointerKind::Stylus, scale);
                thickness(&s)
            });
            let pulled = curve.len() > 4;
            println!(
                "reach {scale:.2}, Size {size}, curve pulled {pulled}: live {live:?}, laid again {again:?}, in place \
                 {in_place:?}, drawn before {drawn_before:?}, canvas {canvas:?}, reopened {reopened:?}"
            );
            for other in [again, in_place, drawn_before] {
                assert!(alike(live, other), "laid again otherwise than drawn: {live:?} and {other:?}");
            }
            assert!(alike(canvas, reopened), "reopened otherwise: {canvas:?} and {reopened:?}");
            for [light, middle, hard] in [live, canvas] {
                if size > 0.0 {
                    assert!(hard * 2 > light * 3 && middle > light, "thicker as it is pressed");
                } else if !pulled {
                    let least = if size > -0.9 { 6 } else { 10 };
                    assert!(light * 5 > hard * least && light > middle, "thinner as it is pressed");
                }
            }
            if pulled {
                assert!(live[0] * 5 < straight[0] * 4 && live[1] * 5 < straight[1] * 4, "{live:?}, {straight:?}");
            }
            straight = live;
        }
        studio.studio_end(false);
    }
}

/// A finger presses fully and senses nothing: whatever the pressure settings, its stroke keeps the
/// brush's whole size, as it is drawn on the pad and as it is laid again.
#[test]
fn a_finger_s_stroke_keeps_its_whole_size_live_and_laid_again() {
    let Some(studio) = plain_canvas() else { return };
    studio.studio_begin();
    studio.set_studio_setting("pressure_size".to_owned(), 0.0);
    let Some(before) = new_pad(&studio) else { return };
    stroke(&before, PointerKind::Finger, 1.0);
    let whole = thickness(&before);
    assert!(whole[0] >= 20, "{whole:?}");
    for size in [0.85, -0.57, -1.0] {
        studio.set_studio_setting("pressure_size".to_owned(), size);
        studio.set_studio_curve(PULLED.to_vec());
        let Some(pad) = new_pad(&studio) else { return };
        stroke(&pad, PointerKind::Finger, 1.0);
        let live = thickness(&pad);
        synced(&pad, &studio);
        synced(&before, &studio);
        let (again, drawn_before) = (thickness(&pad), thickness(&before));
        println!("a finger, Size {size}: live {live:?}, laid again {again:?}, drawn before {drawn_before:?}");
        for now in [live, again, drawn_before] {
            assert!(alike(whole, now), "Size {size}: {now:?}, not {whole:?}");
        }
    }
    studio.studio_end(false);
}
