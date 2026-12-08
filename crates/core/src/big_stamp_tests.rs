//! One stroke of a brush brought in with a big shape of its own, at the greatest size it goes to,
//! across a canvas of a usual size (each stamp covers all of it): glazed, laid by its rule, laid in
//! place, and wet. What it lays stays between the layer as it was and the paint (nothing from
//! elsewhere), comes out alike where copies between textures and buffers are placed as Direct3D 12
//! without unrestricted copy pitches places them, and undoing it gives the layer back bit for bit.
//!
//! On a GPU whose new textures start stale (see `procraft_gpu::StaleTextures`), each texture is
//! cleared as it is made. Left stale, as computers had them until each new texture was cleared
//! (only Iris Xe on Direct3D 12 was), such a stroke made the biggest new textures there are, a
//! layer's size, and filled them by copies: the undo step of the whole layer, the tiles wet paint
//! keeps, the shape itself. Every block of 4 by 4 a copy wrote all zero kept what the memory
//! held, other textures' pixels, so the stroke wrote another texture's pixels into the layer's
//! clear parts and undoing it put them back. The runs left stale tell how much (they are only
//! told, not held to: the emulated driver, not the app, makes them).

use procraft_engine::brush::Brush;
use procraft_engine::keyed::Builder;
use procraft_engine::plist::Value;
use procraft_engine::view::View;
use procraft_engine::zip::ZipWriter;
use procraft_gpu::{Gpu, StaleTextures};

use crate::tests::sample;
use crate::{CanvasSession, PenSample, PointerKind};

/// The canvas: a usual portrait one.
const WIDTH: u32 = 1536;
const HEIGHT: u32 = 2048;
/// The brush file's shape, square: as big as brought-in shapes come.
const SHAPE: u32 = 2048;
/// The greatest diameter a shape brush goes to (canvas pixels): every stamp covers the canvas.
const GREATEST: f32 = procraft_engine::studio::MOST_SIZE * procraft_engine::brushfile::PIXELS_PER_SIZE;
/// The paint, as the colour sliders give it, and as the layer keeps it (bytes).
const PAINT: [f32; 3] = [0.8, 0.15, 0.1];

/// How a brush lays its paint.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// Drawn "over", glazed (the light glaze).
    Glazed,
    /// Laid by its rule (the uniform glaze, towards its transfer and never past it).
    Ruled,
    /// Laid in place (dry, uniform blending).
    InPlace,
    /// Wet paint, mixing with what is under it.
    Wet,
}

/// A grey shape `SHAPE` square: a disc whose inside is speckled (most of each stamp partly
/// covered) and whose corners are clear.
fn big_shape() -> Vec<u8> {
    let n = SHAPE as usize;
    let half = n as f32 / 2.0;
    let mut px = vec![0u8; n * n * 4];
    for (i, p) in px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i % n) as f32 + 0.5 - half, (i / n) as f32 + 0.5 - half);
        let r = (x * x + y * y).sqrt() / half;
        let speck = (i as u32).wrapping_mul(2_654_435_761) >> 24;
        let v = ((1.0 - r) * 1.6).clamp(0.0, 1.0) * (0.55 + 0.45 * speck as f32 / 255.0);
        let v = (v * 255.0).round() as u8;
        *p = [v, v, v, 255];
    }
    crate::project::rgba_png(SHAPE, SHAPE, &px)
}

/// A brush file of [`big_shape`] at the most size files keep.
fn brush_file() -> Vec<u8> {
    let mut b = Builder::new();
    let root = b.reserve();
    let name = b.string("Big shape");
    let fields = vec![
        ("name", name),
        ("bundledShapePath", Builder::null()),
        ("maxSize", Value::Real(f64::from(procraft_engine::studio::MOST_SIZE))),
    ];
    b.fill(&root, &["SilicaBrush", "ValkyrieBrush", "NSObject"], fields);
    let mut zip = ZipWriter::new();
    zip.add("Brush.archive", &b.finish(root));
    zip.add("Shape.png", &big_shape());
    zip.finish()
}

/// `brush` made to lay as `kind` says, spaced roomily enough to go to [`GREATEST`] and as big as
/// that, following the pen straight.
fn dress(brush: &mut Brush, kind: Kind) {
    brush.spacing = 0.12;
    brush.max_size = GREATEST;
    brush.streamline = 0.0;
    let (mode, dilution) = match kind {
        Kind::Glazed => (0.0, 0.0),
        Kind::Ruled => (1.0, 0.0),
        Kind::InPlace => (4.0, 0.0),
        Kind::Wet => (5.0, 0.45),
    };
    brush.set_setting("rendering_mode", mode);
    brush.set_setting("wet_dilution", dilution);
    if kind == Kind::Wet {
        brush.set_setting("wet_charge", 0.7);
        brush.set_setting("wet_pull", 0.5);
        brush.set_setting("wet_attack", 0.4);
    }
}

/// A layer's picture `WIDTH` by `HEIGHT`: every other square of 64 pixels clear (the blocks a
/// copy writes all zero), the rest colours of their own.
fn picture() -> Vec<u8> {
    let (w, h) = (WIDTH as usize, HEIGHT as usize);
    let mut rgba = vec![0u8; w * h * 4];
    for (i, px) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i % w, i / w);
        if (x / 64 + y / 64) % 2 == 0 {
            *px = [(x / 7 % 200) as u8 + 30, (y / 9 % 200) as u8 + 30, 120, 255];
        }
    }
    rgba
}

/// A session on `gpu`, the canvas filling its "screen".
fn session_on(gpu: Gpu) -> std::sync::Arc<CanvasSession> {
    let s = CanvasSession::new(WIDTH, HEIGHT);
    {
        let mut st = s.shared.lock();
        st.window_size = (WIDTH, HEIGHT);
        st.view = Some(View::fit((WIDTH, HEIGHT), (WIDTH, HEIGHT)));
        st.gpu = Some(gpu);
        st.ensure_canvas();
    }
    s
}

/// What was queued drawn, as the app's frames draw it while the stroke goes on.
fn drawn(s: &CanvasSession) {
    let mut guard = s.shared.lock();
    let st = &mut *guard;
    let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
    canvas.render(gpu, &mut st.doc, None);
}

/// A stroke's run: the layer before it, after it, and undone.
struct Run {
    before: Vec<u8>,
    after: Vec<u8>,
    undone: Vec<u8>,
}

/// One stroke of the brush as `kind` lays it across [`picture`] at the greatest size, on `gpu`:
/// set up with each new texture cleared as made, the stroke and its undo with new textures as
/// `how` says, and copies placed as Direct3D 12 without unrestricted pitches places them if
/// `placed` says.
fn run(gpu: &Gpu, kind: Kind, how: StaleTextures, placed: bool) -> Run {
    // (what the last run kept let go of first)
    gpu.emulate_stale_textures(StaleTextures::Fresh);
    gpu.emulate_stale_textures(StaleTextures::Cleared);
    gpu.emulate_placed_copies(placed);
    let s = session_on(gpu.clone());
    let image = crate::layers::ThumbnailImage { width: WIDTH, height: HEIGHT, rgba: picture() };
    let layer = s.insert_image(image, false).expect("the picture put in");
    let set = s.import_brushes(brush_file()).expect("the brush file read");
    dress(&mut s.shared.lock().library[set as usize].brushes[0], kind);
    assert!(s.select_brush(set, 0));
    s.set_brush_size(1.0);
    let [r, g, b] = PAINT;
    s.set_color(r, g, b);
    let before = s.copy_layer_contents(layer).expect("the layer read").rgba;
    {
        let st = s.shared.lock();
        let brush = &st.library[set as usize].brushes[0];
        assert!((brush.diameter(1.0) - GREATEST).abs() < 1.0, "the greatest size: {}", brush.diameter(1.0));
    }
    gpu.emulate_stale_textures(how);
    let (w, h) = (WIDTH as f32, HEIGHT as f32);
    let at = |e: usize| {
        let t = e as f32 / 30.0;
        let (x, y) = (0.1 * w + t * 0.8 * w, 0.1 * h + t * 0.8 * h + (t * 7.0).sin() * 0.08 * h);
        PenSample { pressure: 1.0, ..sample(x, y, e as f64 * 8.0) }
    };
    s.stroke_begin(PointerKind::Stylus, vec![at(0)]);
    for e in 1..30 {
        s.stroke_add(vec![at(e)]);
        if e % 5 == 0 {
            drawn(&s);
        }
    }
    s.stroke_end(vec![at(30)]);
    drawn(&s);
    let after = s.copy_layer_contents(layer).expect("the layer read").rgba;
    assert!(s.undo().is_some(), "the stroke undone");
    let undone = s.copy_layer_contents(layer).expect("the layer read").rgba;
    let errors = gpu.errors();
    gpu.emulate_stale_textures(StaleTextures::Fresh);
    gpu.emulate_placed_copies(false);
    assert_eq!(errors, 0, "GPU validation errors");
    Run { before, after, undone }
}

/// How two pictures differ: channels that differ at all, those more than 16 levels apart, the
/// most any does, and the 512-pixel rows of the canvas that hold the far ones.
fn differ(a: &[u8], b: &[u8]) -> (usize, usize, u8, Vec<usize>) {
    assert_eq!(a.len(), b.len());
    let row_bytes = WIDTH as usize * 4;
    let mut bands = std::collections::BTreeSet::new();
    let (mut any, mut far, mut most) = (0, 0, 0);
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        let d = x.abs_diff(*y);
        any += usize::from(d > 0);
        if d > 16 {
            far += 1;
            bands.insert(i / row_bytes / 512);
        }
        most = most.max(d);
    }
    (any, far, most, bands.into_iter().collect())
}

/// Channels of `after` outside what laying the paint over `before` can make: between each
/// channel as it was and the paint's (opaque), a couple of levels to spare.
fn past_the_paint(before: &[u8], after: &[u8]) -> usize {
    let paint = [PAINT[0], PAINT[1], PAINT[2], 1.0].map(|c| (c * 255.0).round() as u8);
    before
        .as_chunks::<4>()
        .0
        .iter()
        .zip(after.as_chunks::<4>().0)
        .map(|(was, now)| {
            (0..4)
                .filter(|&c| {
                    let (lo, hi) = (was[c].min(paint[c]), was[c].max(paint[c]));
                    now[c].saturating_add(2) < lo || now[c] > hi.saturating_add(2)
                })
                .count()
        })
        .sum()
}

/// Runs the stroke as `kind` lays it every way (see the module's note), tells what each came
/// to, and holds the runs as the app makes them now to what they must be.
fn a_big_stroke_comes_out_whole(kind: Kind) {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    let info = gpu.adapter.get_info();
    eprintln!("{kind:?} on {} ({:?})", info.name, info.backend);
    let made = run(&gpu, kind, StaleTextures::Cleared, false);
    let placed = run(&gpu, kind, StaleTextures::Cleared, true);
    // as computers had them before each new texture was cleared: wgpu's own (this GPU's
    // driver's), and the driver of one whose new textures start stale
    let own = run(&gpu, kind, StaleTextures::Fresh, false);
    let left = run(&gpu, kind, StaleTextures::Left, false);
    let tell = |name: &str, r: &Run| {
        eprintln!(
            "{kind:?} {name}: laid against cleared (any, far, most, 512-px rows) {:?}; undone against before {:?}; \
             channels past the paint {}",
            differ(&made.after, &r.after),
            differ(&r.before, &r.undone),
            past_the_paint(&r.before, &r.after),
        );
    };
    tell("cleared", &made);
    tell("placed copies", &placed);
    tell("wgpu's own textures", &own);
    tell("left stale", &left);
    // undone, the layer as it was, bit for bit
    for (name, r) in [("cleared", &made), ("placed copies", &placed)] {
        let (any, far, most, rows) = differ(&r.before, &r.undone);
        assert_eq!(any, 0, "{kind:?} {name}: undone, {far} channels far off (most {most}) in rows {rows:?}");
    }
    // the stroke changed the layer, and only towards the paint (dry: no colour from elsewhere)
    assert!(differ(&made.before, &made.after).1 > 10_000, "{kind:?}: the stroke laid little");
    if kind != Kind::Wet {
        for (name, r) in [("cleared", &made), ("placed copies", &placed)] {
            let past = past_the_paint(&r.before, &r.after);
            assert!(past <= 64, "{kind:?} {name}: {past} channels past the paint");
        }
    }
    // placed as Direct3D 12 places copies, alike but for a level or two at a few channels
    let (any, far, most, rows) = differ(&made.after, &placed.after);
    assert!(
        most <= 2 || (far == 0 && any <= 1_000),
        "{kind:?}: placed copies laid otherwise: {any} channels, {far} far off (most {most}) in rows {rows:?}"
    );
    // left stale (each new texture not cleared, as the app had them), undoing the stroke put
    // another texture's pixels into the layer's clear squares: what the test is there to see
    let (_, far, _, rows) = differ(&left.before, &left.undone);
    assert!(far > 10_000, "{kind:?}: left stale, undone with only {far} channels far off (rows {rows:?})");
}

#[test]
fn a_big_brought_in_shape_at_the_greatest_size_glazed_lays_and_undoes_whole() {
    a_big_stroke_comes_out_whole(Kind::Glazed);
}

#[test]
fn a_big_brought_in_shape_at_the_greatest_size_laid_by_its_rule_lays_and_undoes_whole() {
    a_big_stroke_comes_out_whole(Kind::Ruled);
}

#[test]
fn a_big_brought_in_shape_at_the_greatest_size_laid_in_place_lays_and_undoes_whole() {
    a_big_stroke_comes_out_whole(Kind::InPlace);
}

#[test]
fn a_big_brought_in_shape_at_the_greatest_size_wet_lays_and_undoes_whole() {
    a_big_stroke_comes_out_whole(Kind::Wet);
}
