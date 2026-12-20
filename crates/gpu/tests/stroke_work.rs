//! What a canvas counts of a stroke's work for its line in the log (see
//! `Canvas::take_stroke_work`): counted as the work is recorded, on any device.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use procraft_engine::document::Document;
use procraft_engine::geom::Vec2;
use procraft_engine::stroke::Stamp;
use procraft_gpu::{Canvas, Gpu, StrokeStyle, StrokeTool};

/// The stamps a stamp pass draws are counted with the pixels of their quads on the canvas, the
/// passes and submissions they went in, and nothing twice: forty round stamps 100 px across count
/// forty and their pictures' squares (within a hundredth), the same half off the canvas half the
/// pixels, a count taken again nothing; a smudge counts the pixels it is laid in place over; and
/// work sent says when it was seen done once it is.
#[test]
fn a_stroke_s_stamps_pixels_and_passes_are_counted_as_they_are_recorded() {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    let side = 1024u32;
    let mut doc = Document::new(side, side);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.render(&gpu, &mut doc, None);
    gpu.wait().unwrap();
    let _ = canvas.take_stroke_work();
    let row = |y: f32| -> Vec<Stamp> {
        (0..40).map(|i| Stamp::round(Vec2::new(200.0 + 15.0 * i as f32, y), 50.0, 0.5)).collect()
    };
    // each quad its picture's square: the disc over its share of it, and what the quad reaches past;
    // a hard tip of 50 px drawn at 49.16, its edge built up the rest (see `drawn_radius`)
    let quad = 2.0 * (49.16 / 0.797 + std::f64::consts::FRAC_1_SQRT_2);
    let squares = 40.0 * quad * quad;
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.8, 0.2, 0.1], 1.0));
    canvas.add_stamps(&row(500.0));
    canvas.render(&gpu, &mut doc, None);
    gpu.wait().unwrap();
    let laid = canvas.take_stroke_work();
    println!("on the canvas: {}", laid.said());
    assert_eq!(laid.stamps, 40);
    assert!(
        (laid.stamp_pixels as f64 - squares).abs() <= 0.01 * squares,
        "{} px counted for {squares:.0} of quads",
        laid.stamp_pixels
    );
    assert_eq!((laid.in_place_pixels, laid.frames, laid.screen_pixels), (0, 0, 0), "{laid:?}");
    assert!(laid.submissions >= 1 && laid.passes >= 1, "{laid:?}");
    let none = canvas.take_stroke_work();
    assert_eq!((none.stamps, none.stamp_pixels, none.submissions, none.passes), (0, 0, 0, 0), "{none:?}");
    // their middles on the canvas's top side: half of each quad's reach off it
    canvas.add_stamps(&row(0.0));
    canvas.render(&gpu, &mut doc, None);
    gpu.wait().unwrap();
    let half = canvas.take_stroke_work();
    println!("half off it: {}", half.said());
    assert_eq!(half.stamps, 40);
    assert!(
        (half.stamp_pixels as f64 - 0.5 * squares).abs() <= 0.03 * squares,
        "{} px counted for half of {squares:.0}",
        half.stamp_pixels
    );
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    gpu.wait().unwrap();
    let _ = canvas.take_stroke_work();
    // a smudge over the paint just laid
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Smudge, [0.0; 3], 1.0));
    canvas.add_stamps(&row(500.0)[..10]);
    canvas.render(&gpu, &mut doc, None);
    gpu.wait().unwrap();
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    gpu.wait().unwrap();
    let smudged = canvas.take_stroke_work();
    println!("a smudge: {}", smudged.said());
    assert!(smudged.in_place_pixels > 0, "no pixels counted of a smudge: {smudged:?}");
    // work sent is seen done once the device has been waited on, no sooner than it was sent
    let before = std::time::Instant::now();
    let sent = gpu.sent();
    gpu.wait().unwrap();
    assert!(gpu.finished(&sent));
    assert!(sent.seen_done().is_some_and(|at| at >= before), "not seen done: {:?}", sent.seen_done());
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
}
