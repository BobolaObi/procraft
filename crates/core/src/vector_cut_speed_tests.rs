//! How long a cut with the eraser takes on a vector layer holding a drawing's worth of strokes,
//! and what shows while it is made: the time from the pen lifting to the layer drawn without what
//! the eraser passed over, on a layer laid in this session and on one just opened.

use std::sync::Arc;
use std::time::Instant;

use procraft_engine::document::LayerId;

use crate::tests::{frame_of, sample, session};
use crate::{CanvasSession, PointerKind, ToolKind};

const VECTOR_ID: &str = "io.github.artcraftandroid.vector-layers";
const VECTOR_KIND: &str = "io.github.artcraftandroid.vector-layers.vector";

/// A session on a `side` canvas with the vector layers plugin on, its eraser cutting.
fn cutting(side: u32, name: &str) -> Option<(Arc<CanvasSession>, Arc<crate::Plugins>, String)> {
    let s = session(side, side)?;
    let dir = std::env::temp_dir().join(format!("procraft-cut-speed-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dir = dir.to_string_lossy().into_owned();
    let plugins = crate::Plugins::with_store(dir.clone());
    let (_, file) = crate::bundled::BUNDLED.iter().find(|(folder, _)| *folder == "vector-layers").unwrap();
    assert_eq!(plugins.install(file.to_vec()), None);
    assert!(plugins.set_on(VECTOR_ID.to_owned(), true));
    s.use_plugins(Arc::clone(&plugins));
    assert!(plugins.set_slider(format!("{VECTOR_ID}.eraser"), 2.0).is_some());
    Some((s, plugins, dir))
}

/// A stroke through `points` (window pixels, as the canvas here), 8 ms apart.
fn stroke(s: &CanvasSession, points: &[(f32, f32)]) {
    let at = |i: usize| sample(points[i].0, points[i].1, i as f64 * 8.0);
    s.stroke_begin(PointerKind::Stylus, vec![at(0)]);
    s.stroke_add((1..points.len() - 1).map(at).collect());
    s.stroke_end(vec![at(points.len() - 1)]);
}

/// A drawing's worth of strokes on a `side` canvas: `n` short strokes in rows of ten, each from
/// near its cell's left to near its right, slanting down, of 30 samples a pen's few pixels apart
/// (the eraser cuts away the samples it reaches).
fn drawing(s: &CanvasSession, side: f32, n: usize) {
    let rows = n.div_ceil(10);
    let (w, h) = (side / 10.0, side / rows as f32);
    for k in 0..n {
        let (x0, y0) = ((k % 10) as f32 * w, (k / 10) as f32 * h);
        let points: Vec<(f32, f32)> = (0..30)
            .map(|i| {
                let t = i as f32 / 29.0;
                (x0 + w * (0.12 + 0.76 * t), y0 + h * (0.3 + 0.4 * t))
            })
            .collect();
        stroke(s, &points);
    }
}

/// A short eraser stroke down across the drawing's middle at `x`, timed from the pen lifting to
/// the call's return (the layer laid again by then): ms.
fn timed_cut(s: &CanvasSession, x: f32, side: f32) -> f64 {
    let points: Vec<(f32, f32)> = (0..12).map(|i| (x, side * (0.3 + 0.4 * i as f32 / 11.0))).collect();
    let at = |i: usize| sample(points[i].0, points[i].1, i as f64 * 8.0);
    s.stroke_begin(PointerKind::Stylus, vec![at(0)]);
    s.stroke_add((1..points.len() - 1).map(at).collect());
    let t = Instant::now();
    s.stroke_end(vec![at(points.len() - 1)]);
    t.elapsed().as_secs_f64() * 1000.0
}

fn layer_rgba(s: &CanvasSession, id: u64) -> Vec<u8> {
    s.shared.lock().layer_pixels(LayerId(id)).unwrap()
}

/// How many items layer `id` holds.
fn items(s: &CanvasSession, id: u64) -> usize {
    s.shared.lock().layer_items(LayerId(id)).map_or(0, |items| items.len())
}

/// Laid in part or whole since the session began: (whole, in part).
fn lays(s: &CanvasSession) -> (u64, u64) {
    let st = s.shared.lock();
    (st.lays[0], st.lays[1])
}

/// How an opened artwork's canvas is made.
#[derive(Clone, Copy)]
enum Made {
    /// All at once under the state's hold ([`crate::State::ensure_canvas`]).
    Held,
    /// As the window's thread (and the desktop app) make it, the hold let go between layers
    /// ([`crate::Shared::make_canvas`]).
    ForWindow,
}

/// `path` opened in a new session on the GPU of `s`, with `plugins` on, as the app opens it on a
/// `side` x `side` window, its canvas `made` so; its eraser cutting, on `layer`.
fn opened_beside(
    s: &CanvasSession,
    path: &str,
    plugins: &Arc<crate::Plugins>,
    side: u32,
    layer: u64,
    made: Made,
) -> Arc<CanvasSession> {
    let opened = CanvasSession::open(path.to_owned()).unwrap();
    let gpu = s.shared.lock().gpu.clone().unwrap();
    opened.use_plugins(Arc::clone(plugins));
    {
        let mut st = opened.shared.lock();
        st.window_size = (side, side);
        st.view = Some(procraft_engine::view::View::fit((side, side), (side, side)));
        st.gpu = Some(gpu);
        if let Made::Held = made {
            st.ensure_canvas();
        }
    }
    if let Made::ForWindow = made {
        opened.shared.make_canvas();
    }
    assert!(opened.shared.lock().canvas.is_some(), "a canvas made");
    assert!(opened.select_layer(layer));
    opened.set_tool(ToolKind::Erase);
    opened.set_brush_size(0.05);
    opened
}

/// A cut on a vector layer of 160 strokes takes little time from the pen lifting, laid in this
/// session or just opened from its file, and lays again only where the cut reached: the layer
/// comes out as laying it all again would, and the first frame after shows it cut (no frame after
/// lays more of it, so the line as it was before the cut never shows meanwhile). Before, a layer
/// just opened was laid again whole at its first cut: timed here too, as such a layer is laid
/// with nothing known of where its items reached.
#[test]
fn a_cut_on_a_full_vector_layer_lays_only_what_it_reached_and_takes_little_time() {
    const SIDE: u32 = 1024;
    let side = SIDE as f32;
    let Some((s, plugins, dir)) = cutting(SIDE, "full") else { return };
    let vector = s.add_plugin_layer(VECTOR_KIND.to_owned());
    s.set_brush_size(0.15);
    drawing(&s, side, 160);
    let drawn = items(&s, vector);
    s.set_tool(ToolKind::Erase);
    s.set_brush_size(0.05);
    let (whole0, part0) = lays(&s);
    let here = timed_cut(&s, side * 0.55, side);
    let (whole1, part1) = lays(&s);
    let cut_here = items(&s, vector);
    // saved and opened again: the layer's pixels from its file, its items from its data
    let path = std::path::Path::new(&dir).join("artwork").to_string_lossy().into_owned();
    s.save(path.clone()).unwrap();
    let opened = opened_beside(&s, &path, &plugins, SIDE, vector, Made::Held);
    let uncut = frame_of(&opened, SIDE);
    let first_opened = timed_cut(&opened, side * 0.35, side);
    let (whole2, part2) = lays(&opened);
    let cut_opened = items(&opened, vector);
    let laid_over_frames = opened.shared.lock().canvas.as_deref().is_some_and(procraft_gpu::Canvas::lays_over_frames);
    let shown = frame_of(&opened, SIDE);
    let shown_next = frame_of(&opened, SIDE);
    let again_opened = timed_cut(&opened, side * 0.75, side);
    let (whole3, part3) = lays(&opened);
    let cut = layer_rgba(&opened, vector);
    let steps = opened.shared.lock().canvas.as_deref().map(procraft_gpu::Canvas::steps_ahead);
    let undone = opened.undo();
    let redone = opened.redo();
    let undone_and_done = layer_rgba(&opened, vector);
    // the same items laid again whole
    let relaid = opened.draw_plugin_layer_again(vector);
    let cut_whole = layer_rgba(&opened, vector);
    // as it was before: opened, nothing known of where its items reached, laid again whole
    let before = opened_beside(&s, &path, &plugins, SIDE, vector, Made::Held);
    before.shared.lock().opened_laid.clear();
    let whole_opened = timed_cut(&before, side * 0.35, side);
    let laid_whole = lays(&before);
    println!(
        "cut on 160 strokes: laid this session {here:.0} ms (whole {} part {}); first after opening \
         {first_opened:.0} ms (whole {whole2} part {part2}), laid whole as before {whole_opened:.0} ms \
         ({laid_whole:?}); again {again_opened:.0} ms (whole {} part {}); undone {undone:?}, done again \
         {redone:?}, laid again whole {relaid}, steps {steps:?}; frames laying after the cut {laid_over_frames}; \
         items drawn {drawn}, cut here {cut_here}, cut opened {cut_opened}",
        whole1 - whole0,
        part1 - part0,
        whole3 - whole2,
        part3 - part2
    );
    assert!(drawn == 160 && cut_here > drawn && cut_opened > cut_here, "each cut cuts strokes in two");
    assert_eq!(laid_whole, (1, 0), "as before: laid whole");
    assert!(undone.is_some() && redone.is_some() && relaid);
    assert_eq!(cut, cut_whole, "laid in part as laying it whole would");
    assert_eq!(undone_and_done, cut, "undone and done again, as it was");
    assert_eq!((whole1 - whole0, part1 - part0), (0, 1), "laid in part where it reached");
    assert_eq!((whole2, part2, whole3 - whole2, part3 - part2), (0, 1, 0, 1), "a layer just opened laid in part too");
    assert!(!laid_over_frames && shown == shown_next, "the first frame shows it cut, none after lays more");
    assert!(shown != uncut, "the cut shows");
    // a cut lays a few strokes again, not 160: a third of the time laying them all took at most;
    // the first after opening measures where they all reach first (no drawing), still less
    assert!(
        here * 3.0 < whole_opened && again_opened * 3.0 < whole_opened && first_opened < whole_opened,
        "{here:.0} / {first_opened:.0} / {again_opened:.0} ms, laid whole {whole_opened:.0} ms"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A vector layer of 160 strokes opened as the tablets and the desktop app open it, its canvas made
/// as the window's thread makes it (the hold let go between layers), is known as its items laid it
/// too: its first cut lays it again only where it reached, as laying it whole would (in about half
/// the time on a quiet PC: 24 against 43 ms). Before, only a canvas made all at once under the hold
/// knew it: in the apps every opened plugin layer was laid again whole at its first such edit (timed
/// here as before too).
#[test]
fn a_vector_layer_opened_as_the_window_makes_its_canvas_is_laid_in_part_at_its_first_cut() {
    const SIDE: u32 = 1024;
    let side = SIDE as f32;
    let Some((s, plugins, dir)) = cutting(SIDE, "for-window") else { return };
    let vector = s.add_plugin_layer(VECTOR_KIND.to_owned());
    s.set_brush_size(0.15);
    drawing(&s, side, 160);
    let path = std::path::Path::new(&dir).join("artwork").to_string_lossy().into_owned();
    s.save(path.clone()).unwrap();
    let opened = opened_beside(&s, &path, &plugins, SIDE, vector, Made::ForWindow);
    let known = opened.shared.lock().as_opened(LayerId(vector));
    let first = timed_cut(&opened, side * 0.35, side);
    let laid = lays(&opened);
    let cut = layer_rgba(&opened, vector);
    let cut_items = items(&opened, vector);
    // as before: opened so, nothing known of where its items reached
    let before = opened_beside(&s, &path, &plugins, SIDE, vector, Made::ForWindow);
    before.shared.lock().opened_laid.clear();
    let whole = timed_cut(&before, side * 0.35, side);
    let laid_whole = lays(&before);
    let cut_whole = layer_rgba(&before, vector);
    println!(
        "first cut on 160 strokes opened as the window makes the canvas: {first:.0} ms (whole, in part: {laid:?}); \
         laid whole as before {whole:.0} ms ({laid_whole:?}); known as opened {known}; items after the cut {cut_items}"
    );
    assert!(known, "its layer known as its items laid it");
    assert!(cut_items > 160, "the cut cuts strokes in two");
    assert_eq!(laid_whole, (1, 0), "as before: laid whole");
    assert_eq!(laid, (0, 1), "laid in part where it reached");
    assert_eq!(cut, cut_whole, "laid in part as laying it whole would");
    // (measuring where every item reaches is the CPU's, laying them the GPU's: a PC loaded by
    // other builds took 83 against 77 ms, so only never much slower is held here)
    assert!(first < whole * 1.5, "{first:.0} ms, laid whole {whole:.0} ms");
    let _ = std::fs::remove_dir_all(&dir);
}
