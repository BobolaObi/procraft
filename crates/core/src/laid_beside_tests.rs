//! Vector layers moved, turned and scaled on a GPU as slow as a phone's (modelled): how long the
//! app's thread waits as the transform ends, how long a frame holds the canvas while the strokes
//! are laid again, what the history takes, and that the layer comes out as laying it at once does.

// (the helpers too are the test's)
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use procraft_engine::document::LayerId;
use procraft_engine::view::View;
use procraft_gpu::{Gpu, SlowModel, WorkHere, wgpu, work_here};

use crate::slow_gpu_hold_tests::SlowScreen;
use crate::tests::sample;
use crate::{CanvasSession, PointerKind};

const VECTOR_ID: &str = "io.github.artcraftandroid.vector-layers";
const VECTOR_KIND: &str = "io.github.artcraftandroid.vector-layers.vector";
const CANVAS: (u32, u32) = (2480, 3508);
const WINDOW: (u32, u32) = (1080, 2340);
/// The brush's size, canvas pixels across (the log's).
const DIAMETER: f32 = 9.3;

/// A phone's GPU on Vulkan as the log of the freeze had it: a layer's strokes laid at once in some
/// seconds (a Mali on OpenGL ES's model, as `slow_gpu_hold_tests` has it, took 250 s over 150 of
/// them, its frame's own while counted for every piece).
fn phone() -> SlowModel {
    SlowModel {
        in_place_rate: 10_000_000.0,
        dry_rate: 1_000_000.0,
        render_ms: 4.0,
        pass_rate: f64::INFINITY,
        queue_ms: None,
    }
}

/// The most of the phone's GPU's time a call on the app's thread sends, ms.
const APP_GPU_MS: f64 = 100.0;
/// The most a frame sends while the strokes are laid beside: a share's most (150 ms), the least it
/// may lay whatever the rate seen, and the frame's own.
const FRAME_GPU_MS: f64 = 200.0;

/// A GPU a fifth as fast at strokes as [`phone`]'s, as a weak tablet's.
fn weak() -> SlowModel {
    SlowModel { in_place_rate: 2_000_000.0, dry_rate: 200_000.0, ..phone() }
}

struct Drawing {
    s: Arc<CanvasSession>,
    plugins: Arc<crate::Plugins>,
    dir: String,
    layer: u64,
    gpu: Gpu,
    render: Option<std::thread::JoinHandle<()>>,
}

impl Drawing {
    /// `n` strokes of `brush` on a vector layer, no frames drawn yet.
    fn new(brush: &str, n: usize, name: &str) -> Option<Drawing> {
        let gpu = Gpu::headless().ok()?;
        let s = CanvasSession::new(CANVAS.0, CANVAS.1);
        {
            let mut st = s.shared.lock();
            st.window_size = WINDOW;
            st.view = Some(View::fit(CANVAS, WINDOW));
            st.gpu = Some(gpu.clone());
            st.ensure_canvas();
        }
        let dir = std::env::temp_dir().join(format!("procraft-beside-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let dir = dir.to_string_lossy().into_owned();
        let plugins = crate::Plugins::with_store(dir.clone());
        let (_, file) = crate::bundled::BUNDLED.iter().find(|(folder, _)| *folder == "vector-layers").unwrap();
        assert_eq!(plugins.install(file.to_vec()), None);
        assert!(plugins.set_on(VECTOR_ID.to_owned(), true));
        s.use_plugins(Arc::clone(&plugins));
        let (set, index) = {
            let st = s.shared.lock();
            st.library
                .iter()
                .enumerate()
                .find_map(|(i, e)| Some((i as u32, e.brushes.iter().position(|b| b.name == brush)? as u32)))
                .unwrap_or_else(|| panic!("no brush {brush}"))
        };
        assert!(s.select_brush(set, index));
        crate::big_pictures::wait_for_big_pictures(Duration::from_secs(60));
        s.shared.lock().load_brush_pictures();
        let layer = s.add_plugin_layer(VECTOR_KIND.to_owned());
        // the size the log's strokes were drawn at
        let b = s.shared.lock().brush(crate::ToolKind::Paint).clone();
        let (mut lo, mut hi) = (0.0f32, 1.0f32);
        for _ in 0..40 {
            let mid = 0.5 * (lo + hi);
            if b.diameter(mid) < DIAMETER { lo = mid } else { hi = mid }
        }
        s.set_brush_size(hi);
        let d = Drawing { s, plugins, dir, layer, gpu, render: None };
        for k in 0..n {
            d.stroke(k, n, Duration::ZERO);
        }
        Some(d)
    }

    /// The `k`th of `n` strokes over the layer, its pen down for `lasts`.
    fn stroke(&self, k: usize, n: usize, lasts: Duration) {
        let (w, h) = (WINDOW.0 as f32, WINDOW.1 as f32);
        let (column, row) = ((k % 6) as f32, (k / 6) as f32 / n.div_ceil(6) as f32);
        let (x, y) = (w * (0.12 + 0.12 * column), h * (0.25 + 0.45 * row));
        let at = |i: usize| {
            let t = i as f32 / 29.0;
            sample(x + w * 0.16 * t, y + h * 0.03 * (t * 6.0).sin(), i as f64 * 8.0)
        };
        self.s.stroke_begin(PointerKind::Stylus, vec![at(0)]);
        self.s.stroke_add((1..29).map(at).collect());
        std::thread::sleep(lasts);
        self.s.stroke_end(vec![at(29)]);
    }

    /// The render loop begun, as the app draws, on the GPU as slow as a phone's.
    fn shown(&mut self) {
        let texture = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("window"),
            size: wgpu::Extent3d { width: WINDOW.0, height: WINDOW.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let mut window = SlowScreen::new(texture, self.gpu.clone(), true);
        {
            let mut st = self.s.shared.lock();
            st.reconfigure = true;
            st.needs_frame = true;
            st.frame_spacing = crate::frame::frame_spacing(60.0);
        }
        let shared = Arc::clone(&self.s.shared);
        self.render = Some(std::thread::spawn(move || {
            crate::frame_loop::draw_loop(&shared, &mut window, || {});
        }));
        crate::tests::settled(&self.s);
        self.slow();
    }

    /// The layer moved, scaled and turned: what the end of it did on this thread.
    fn transformed(&self, degrees: f32) -> WorkHere {
        assert!(self.s.transform_begin().is_some());
        self.s.transform_nudge(37.0, -21.0);
        self.s.transform_set_angle(degrees);
        let before = work_here();
        self.s.transform_end(true);
        work_here().since(before)
    }

    /// Waits till all is laid.
    fn laid(&self) {
        let t = Instant::now();
        let mut told = Instant::now();
        while self.s.shared.lock().laid_beside.waiting() {
            if told.elapsed() >= Duration::from_secs(10) {
                told = Instant::now();
                let (progress, frames) = {
                    let st = self.s.shared.lock();
                    (st.laid_beside.progress(), st.frames)
                };
                eprintln!("  laying beside {:.0} s: {progress:?}, {frames} frames", t.elapsed().as_secs_f64());
            }
            assert!(t.elapsed() < Duration::from_secs(300), "never all laid");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn pixels(&self) -> Vec<u8> {
        procraft_gpu::model_slow(&self.gpu.device, None);
        self.s.shared.lock().layer_pixels(LayerId(self.layer)).unwrap()
    }

    /// The GPU as slow as a phone's, and the frames counted from now on.
    fn slow(&self) {
        self.s.shared.lock().laid_beside.frames = Some(Vec::new());
        procraft_gpu::model_slow_by_piece(&self.gpu.device, phone());
    }

    /// What the frames did since last asked, each the most of its kind in any one of them, and all
    /// the GPU's time those that laid strokes took together, ms; the heaviest and the longest printed.
    fn frames(&self, what: &str) -> (WorkHere, f64) {
        let mut frames = self.s.shared.lock().laid_beside.frames.replace(Vec::new()).unwrap_or_default();
        let mut most = WorkHere::default();
        for (w, _) in &frames {
            most.submissions = most.submissions.max(w.submissions);
            most.passes = most.passes.max(w.passes);
            most.stamps = most.stamps.max(w.stamps);
            most.canvases = most.canvases.max(w.canvases);
            most.gpu_ms = most.gpu_ms.max(w.gpu_ms);
            most.waits = most.waits.max(w.waits);
            most.waited_ms = most.waited_ms.max(w.waited_ms);
            most.waited_at = w.waited_at.or(most.waited_at);
        }
        let all = frames.iter().filter(|(w, _)| w.stamps > 0).map(|(w, _)| w.gpu_ms).sum();
        println!("  {what}: {} frames, {all:.0} ms of the GPU, at most {most:?}", frames.len());
        frames.sort_by_key(|f| std::cmp::Reverse(f.1));
        for (w, held) in frames.iter().take(3) {
            println!("    held {:.0} ms: {w:?}", held.as_secs_f64() * 1e3);
        }
        (most, all)
    }
}

/// The layer as `want` has it, laid with frames drawn: to the byte but for a channel a step apart
/// here and there, where the frames' shares cut its wet paint where one render doesn't (3 pixels
/// of half a million, of 150 strokes; laid at once with frames drawn, and in
/// `strokes_laid_a_share_at_a_time_come_out_as_laid_at_once`, so too at times).
fn as_laid(got: &[u8], want: &[u8], what: &str) {
    let (mut apart, mut most) = (0usize, 0u8);
    for (p, q) in got.chunks(4).zip(want.chunks(4)) {
        if p != q {
            apart += 1;
            most = p.iter().zip(q).map(|(a, b)| a.abs_diff(*b)).fold(most, u8::max);
        }
    }
    let inked = want.chunks(4).filter(|p| p[3] > 0).count();
    assert!(got.len() == want.len() && most <= 1 && apart * 10_000 <= inked, "{what}: {apart} pixels apart by {most}");
}

impl Drop for Drawing {
    fn drop(&mut self) {
        procraft_gpu::model_slow(&self.gpu.device, None);
        self.s.shared.lock().stop = true;
        self.s.shared.wake.notify_all();
        if let Some(render) = self.render.take() {
            let _ = render.join();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A transform of a vector layer of heavy strokes gives the app's thread back at once, the frames
/// lay the strokes in shares, and the layer comes out to the byte as laid at once; undone or
/// transformed again while they are being laid, it comes out so too.
#[test]
fn a_transform_of_a_full_vector_layer_never_holds_the_app() {
    let mut did = Vec::new();
    for (brush, n) in [("Dunlin", 150), ("Grey Heron", 60)] {
        // laid at once, no frames drawn: the pictures to match
        let Some(whole) = Drawing::new(brush, n, "whole") else { return eprintln!("skipped: no GPU") };
        let first = whole.pixels();
        whole.transformed(20.0);
        let once = whole.pixels();
        whole.transformed(-35.0);
        let twice = whole.pixels();
        assert!(first != once && once != twice, "it moved");
        drop(whole);

        let mut at_once = Drawing::new(brush, n, "at-once").unwrap();
        at_once.s.shared.lock().laid_beside.off = true;
        at_once.shown();
        let mut before = at_once.transformed(20.0);
        // (on a busy computer the frames lay some of it: counted with the app's thread's)
        crate::tests::settled(&at_once.s);
        before.gpu_ms += at_once.frames("laid at once").1;
        drop(at_once);

        // laid beside, the GPU unpaced
        let mut quick = Drawing::new(brush, n, "quick").unwrap();
        quick.shown();
        procraft_gpu::model_slow(&quick.gpu.device, None);
        quick.transformed(20.0);
        quick.laid();
        as_laid(&quick.pixels(), &once, &format!("{brush}: as laid at once"));
        drop(quick);

        let mut d = Drawing::new(brush, n, "beside").unwrap();
        d.shown();
        let wait = d.transformed(20.0);
        d.laid();
        let (frame, laid) = d.frames("laid beside");
        println!("{brush} x {n}: the transform's end on the app's thread: {before:?} laid at once, {wait:?} now");
        as_laid(&d.pixels(), &once, &format!("{brush}: as laid at once, paced"));
        d.slow();
        // again, and undone before its strokes are laid
        let again = d.transformed(-35.0);
        assert!(d.s.shared.lock().laid_beside.waiting(), "still being laid");
        let from = work_here();
        assert!(d.s.undo().is_some());
        let undo = work_here().since(from);
        d.laid();
        as_laid(&d.pixels(), &once, &format!("{brush}: undone"));
        assert!(d.s.redo().is_some());
        d.laid();
        as_laid(&d.pixels(), &twice, &format!("{brush}: redone"));
        println!("{brush}: the second's end {again:?}, its undo {undo:?}");
        // a third begun and kept while the second's strokes are still being laid, then all undone
        d.slow();
        d.transformed(10.0);
        let over = d.transformed(10.0);
        for _ in 0..4 {
            d.s.undo();
        }
        d.laid();
        as_laid(&d.pixels(), &first, &format!("{brush}: back to the start"));
        println!("{brush}: a third's end while the second's are laid {over:?}");
        let (later, _) = d.frames("undone, redone, transformed over");
        assert_eq!(d.gpu.errors(), 0, "GPU validation errors");
        did.push((before, [(wait, "first"), (again, "second"), (undo, "undo"), (over, "third")], laid, [frame, later]));
    }
    for (before, calls, laid, frames) in did {
        for (did, what) in calls {
            assert!(did.gpu_ms < APP_GPU_MS && did.canvases == 0, "the {what} on the app's thread: {did:?}");
            assert!(did.gpu_ms * 20.0 < before.gpu_ms, "the {what} on the app's thread: {did:?}, at once {before:?}");
        }
        assert!(laid < 2.0 * before.gpu_ms, "all laid in {laid:.0} ms of the GPU, {:.0} at once", before.gpu_ms);
        for most in frames {
            assert!(most.gpu_ms < FRAME_GPU_MS, "a frame gave the GPU too much: {most:?}");
            assert!(most.waits == 0, "a frame waited for the GPU holding the canvas: {most:?}");
            assert!(most.canvases == 0, "a frame made a canvas holding the other: {most:?}");
        }
    }
}

/// On a GPU a fifth as fast a frame still lays a share and no more, however many it has the time to
/// hand over.
#[test]
fn a_weak_gpu_s_frames_lay_a_share_beside_and_no_more() {
    let Some(mut d) = Drawing::new("Dunlin", 40, "weak") else { return eprintln!("skipped: no GPU") };
    d.shown();
    procraft_gpu::model_slow_by_piece(&d.gpu.device, weak());
    d.transformed(20.0);
    d.laid();
    let (most, _) = d.frames("a weak GPU");
    assert!(most.gpu_ms < FRAME_GPU_MS, "a frame gave the GPU too much: {most:?}");
    assert!(most.waits == 0 && most.canvases == 0, "a frame held the canvas: {most:?}");
}

/// Zoomed in, the sharp picture of a heavy vector layer is made in frames that each lay a share and
/// wait for none of it (laid at once, frames waited for their own first shares). Not held
/// against one laid at once: what a frame hands over in its slice is more the freer the computer is.
#[test]
fn the_sharp_picture_of_heavy_strokes_holds_no_frame_long() {
    let Some(mut d) = Drawing::new("Dunlin", 150, "sharp") else { return eprintln!("skipped: no GPU") };
    d.shown();
    d.s.view_gesture(540.0, 1170.0, 0.0, 0.0, 4.0, 0.0);
    wait_for("the sharp picture", || d.s.shared.lock().sharp.made > 0);
    let (most, _) = d.frames("sharp");
    assert!(most.gpu_ms < FRAME_GPU_MS && most.waits == 0, "a frame of the sharp picture: {most:?}");
}

/// Waits till `done`.
fn wait_for(what: &str, done: impl Fn() -> bool) {
    let t = Instant::now();
    while !done() {
        assert!(t.elapsed() < Duration::from_secs(120), "{what}: never");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The layer of `n` strokes as a transform by 20 degrees leaves it, laid at once.
fn turned_at_once(n: usize) -> Option<Vec<u8>> {
    let whole = Drawing::new("Dunlin", n, "turned")?;
    whole.transformed(20.0);
    Some(whole.pixels())
}

/// Drawn on and on while its strokes are still being laid after a transform, a vector layer is
/// saved all the same, laid whole first.
#[test]
fn an_autosave_comes_while_a_turned_layer_is_drawn_on() {
    let Some(mut d) = Drawing::new("Dunlin", 40, "autosave") else { return eprintln!("skipped: no GPU") };
    d.shown();
    procraft_gpu::model_slow_by_piece(&d.gpu.device, weak());
    let path = format!("{}/art", d.dir);
    d.s.save(path.clone()).unwrap();
    d.transformed(20.0);
    assert!(d.s.shared.lock().laid_beside.waiting(), "still being laid");
    let before = d.s.edits_saved();
    Arc::clone(&d.s).keep_saved(path, Duration::from_millis(300), Duration::from_millis(50));
    d.s.set_brush_size(0.05);
    let (t, mut k) = (Instant::now(), 0);
    while d.s.edits_saved() == before && t.elapsed() < Duration::from_secs(60) {
        d.stroke(k % 40, 40, Duration::from_millis(100));
        std::thread::sleep(Duration::from_millis(40));
        k += 1;
    }
    d.s.stop_autosave();
    let laid = d.s.shared.lock().laid_beside.made;
    println!("saved after {k} strokes, {:.1} s, {laid} laid beside", t.elapsed().as_secs_f64());
    assert!(d.s.edits_saved() != before, "never saved over {k} strokes");
    assert!(laid > 0, "saved as the transform turned it");
}

/// A stroke added while a layer is being laid beside is laid after the rest, which isn't begun anew.
#[test]
fn a_stroke_added_is_laid_after_what_is_laid_beside_already() {
    let Some(d) = Drawing::new("Dunlin", 24, "added") else { return eprintln!("skipped: no GPU") };
    let layer = LayerId(d.layer);
    d.s.shared.lock().laid_beside.set_rough(layer, true);
    let share = || {
        let mut st = d.s.shared.lock();
        st.lay_beside_for(Duration::ZERO);
        st.laid_beside.progress().map_or((0, 0), |(laid, of, _)| (laid, of))
    };
    wait_for("ten items laid", || share().0 >= 10);
    d.stroke(3, 24, Duration::ZERO);
    let (laid, of) = share();
    assert!(laid >= 10 && of == 25, "{laid} of {of} laid after a stroke added");
    d.s.shared.lock().finish_beside();
    let went_on = d.pixels();
    {
        let mut st = d.s.shared.lock();
        st.laid_beside.set_rough(layer, true);
        st.finish_beside();
    }
    as_laid(&went_on, &d.pixels(), "as laid from the start");
}

/// A second transform begun before the first's strokes are laid, a save's look during it, and it is
/// cancelled: the layer is still laid whole after.
#[test]
fn a_transform_cancelled_over_a_turned_layer_leaves_it_to_be_laid() {
    let Some(once) = turned_at_once(40) else { return eprintln!("skipped: no GPU") };
    let mut d = Drawing::new("Dunlin", 40, "cancelled").unwrap();
    d.shown();
    procraft_gpu::model_slow_by_piece(&d.gpu.device, weak());
    d.transformed(20.0);
    assert!(d.s.transform_begin().is_some());
    d.s.transform_nudge(50.0, 10.0);
    assert!(d.s.shared.lock().laid_beside.waiting(), "still being laid");
    drop(d.s.shared.lock_finished());
    assert!(d.s.shared.lock().laid_beside.is_rough(LayerId(d.layer)), "laid under an open transform");
    d.s.transform_end(false);
    d.laid();
    as_laid(&d.pixels(), &once, "cancelled");
}

/// A turned layer goes on being laid while a transform is open on another, its box still.
#[test]
fn a_turned_layer_is_laid_while_a_transform_is_open_on_another() {
    let Some(once) = turned_at_once(24) else { return eprintln!("skipped: no GPU") };
    let mut d = Drawing::new("Dunlin", 24, "another").unwrap();
    let other = d.s.add_layer();
    d.stroke(0, 24, Duration::ZERO);
    assert!(d.s.select_layer(d.layer));
    d.shown();
    procraft_gpu::model_slow_by_piece(&d.gpu.device, weak());
    d.transformed(20.0);
    assert!(d.s.select_layer(other));
    assert!(d.s.transform_begin().is_some());
    d.s.transform_nudge(50.0, 10.0);
    assert!(d.s.shared.lock().laid_beside.waiting(), "still being laid");
    wait_for("the turned layer laid", || !d.s.shared.lock().laid_beside.waiting());
    assert!(d.s.transform_open());
    d.s.transform_end(false);
    as_laid(&d.pixels(), &once, "laid under another's transform");
}

/// A transform whose items can't be moved (their plugin can't take the change) leaves the layer as it
/// was, with nothing to redo.
#[test]
fn a_transform_that_moves_no_items_leaves_nothing_to_redo() {
    let Some(mut d) = Drawing::new("Dunlin", 6, "unmoved") else { return eprintln!("skipped: no GPU") };
    let before = d.pixels();
    d.shown();
    assert!(d.s.transform_begin().is_some());
    d.s.transform_nudge(50.0, 10.0);
    d.s.shared.lock().layer_data_unread.insert(LayerId(d.layer));
    d.s.transform_end(true);
    {
        let st = d.s.shared.lock();
        assert!(!st.canvas.as_deref().unwrap().can_redo(), "the turned picture to redo");
        assert!(!st.laid_beside.waiting());
    }
    assert!(d.pixels() == before, "as it was");
}

/// On a device lost, laying beside ends at once and the layer still waits to be laid.
#[test]
fn a_lost_device_ends_the_laying_and_leaves_the_layer_rough() {
    let Some(d) = Drawing::new("Dunlin", 6, "lost") else { return eprintln!("skipped: no GPU") };
    d.s.shared.lock().laid_beside.set_rough(LayerId(d.layer), true);
    d.gpu.device.destroy();
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| d.gpu.wait()));
    wait_for("the device lost", || {
        let _ = procraft_gpu::poll(&d.gpu.device, wgpu::PollType::Poll);
        d.gpu.is_lost()
    });
    let t = Instant::now();
    let _ = d.s.shared.lay_beside_with(|| Ok::<_, std::convert::Infallible>(d.s.shared.lock()));
    assert!(d.s.shared.lock().laid_beside.waiting(), "taken as laid on a lost device");
    assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
}

/// A step made while the layer was still as the transform before it turned it, saved and opened again:
/// undone, the layer it gives back is laid whole.
#[test]
fn a_step_read_back_says_which_layers_it_gives_back_only_turned() {
    let Some(once) = turned_at_once(24) else { return eprintln!("skipped: no GPU") };
    let mut d = Drawing::new("Dunlin", 24, "history").unwrap();
    d.shown();
    procraft_gpu::model_slow_by_piece(&d.gpu.device, weak());
    d.transformed(20.0);
    assert!(d.s.shared.lock().laid_beside.waiting(), "still being laid");
    d.transformed(-35.0);
    procraft_gpu::model_slow(&d.gpu.device, None);
    d.laid();
    let path = format!("{}/art", d.dir);
    d.s.save(path.clone()).unwrap();
    let o = CanvasSession::open(path).unwrap();
    o.use_plugins(Arc::clone(&d.plugins));
    {
        let mut st = o.shared.lock();
        st.window_size = WINDOW;
        st.view = Some(View::fit(CANVAS, WINDOW));
        st.gpu = Some(d.gpu.clone());
        st.ensure_canvas();
    }
    assert!(o.undo().is_some(), "the second transform undone");
    let mut st = o.shared.lock();
    assert!(st.laid_beside.is_rough(LayerId(d.layer)), "taken as laid");
    st.finish_beside();
    as_laid(&st.layer_pixels(LayerId(d.layer)).unwrap(), &once, "undone after opening");
}

/// A hundred transforms, each undone or kept: nothing laid beside stays, and the history keeps
/// within what a phone's may take.
#[test]
fn a_hundred_transforms_keep_the_memory_bounded() {
    let Some(mut d) = Drawing::new("Dunlin", 24, "memory") else { return eprintln!("skipped: no GPU") };
    if let Some(canvas) = d.s.shared.lock().canvas.as_mut() {
        canvas.set_resident_budget(1146 << 20);
    }
    d.shown();
    procraft_gpu::model_slow(&d.gpu.device, None);
    let (mut gpu, mut packed) = (0, 0);
    for k in 0..100 {
        d.transformed(if k % 2 == 0 { 3.0 } else { -3.0 });
        if k % 5 == 4 {
            d.s.undo();
        }
        let st = d.s.shared.lock();
        let canvas = st.canvas.as_deref().unwrap();
        (gpu, packed) = (gpu.max(canvas.history_bytes()), packed.max(canvas.history_packed_bytes()));
        assert!(canvas.history_bytes() + canvas.history_packed_bytes() <= canvas.history_most() + (40 << 20));
    }
    d.laid();
    assert!(d.s.shared.lock().laid_beside.made > 0, "none laid beside");
    println!("100 transforms: the history at most {} MB on the GPU, {} MB packed", gpu >> 20, packed >> 20);
    assert!(d.s.shared.lock().sharp.held_none());
}
