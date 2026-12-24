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

/// What the artwork saved in `path` says: the layers its file has as rough, and how many saves changed it.
fn said(path: &str) -> (Vec<u64>, u64) {
    let json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(format!("{path}/artwork.json")).unwrap()).unwrap();
    let rough = json.get("rough").and_then(|r| r.as_array()).map(|r| r.iter().filter_map(|id| id.as_u64()).collect());
    (rough.unwrap_or_default(), json.get("changes").and_then(|c| c.as_u64()).unwrap_or_default())
}

/// The folder `from` as it is now at `to` too, as the app ended now would leave it.
fn copied(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().map(Result::unwrap) {
        let to = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copied(&entry.path(), &to);
        } else {
            std::fs::copy(entry.path(), to).unwrap();
        }
    }
}

/// The artwork saved in `path` opened again, with `d`'s plugins and GPU, no frames drawn.
fn opened(d: &Drawing, path: &str) -> Arc<CanvasSession> {
    let o = CanvasSession::open(path.to_owned()).unwrap();
    o.use_plugins(Arc::clone(&d.plugins));
    {
        let mut st = o.shared.lock();
        st.window_size = WINDOW;
        st.view = Some(View::fit(CANVAS, WINDOW));
        st.gpu = Some(d.gpu.clone());
        st.ensure_canvas();
    }
    o
}

impl Drawing {
    /// `stroke`, through the touches a pen makes over 100 ms: the longest call on this thread, the most
    /// of the GPU's time one sent, ms, and the longest its input was kept.
    fn pen(&self, k: usize, n: usize, began_ms: f64) -> (Duration, f64, Duration) {
        const SAMPLES: usize = 24;
        let s = &self.s;
        let (w, h) = (WINDOW.0 as f32, WINDOW.1 as f32);
        let (x, y) = (w * (0.12 + 0.12 * (k % 6) as f32), h * (0.25 + 0.45 * (k / 6) as f32 / n.div_ceil(6) as f32));
        let at = |i: usize| {
            let t = i as f32 / SAMPLES as f32;
            sample(x + w * 0.16 * t, y + h * 0.03 * (t * 6.0).sin(), began_ms + i as f64 / 0.24)
        };
        let (mut longest, mut most) = (Duration::ZERO, 0.0f64);
        let mut timed = |f: &mut dyn FnMut()| {
            let (t, before) = (Instant::now(), work_here());
            f();
            longest = longest.max(t.elapsed());
            most = most.max(work_here().since(before).gpu_ms);
        };
        let (mut since, mut kept) = (None::<Instant>, Duration::ZERO);
        let mut look = || {
            let waits = s.kept_input_due().is_some();
            since = waits.then(|| since.unwrap_or_else(Instant::now));
            kept = since.map_or(kept, |since| kept.max(since.elapsed()));
            waits
        };
        let began = Instant::now();
        timed(&mut || drop(s.touch_down(1, PointerKind::Stylus, vec![at(0)])));
        for i in 1..SAMPLES {
            let due = began + Duration::from_secs_f64(i as f64 / 240.0);
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
            timed(&mut || drop(s.touch_move(1, vec![at(i)])));
            if look() {
                timed(&mut || drop(s.touch_tick(at(i).time_ms + 1.0)));
            }
        }
        timed(&mut || drop(s.touch_up(1, vec![at(SAMPLES)])));
        for i in 0..2000 {
            if !look() {
                break;
            }
            std::thread::sleep(Duration::from_millis(4));
            timed(&mut || drop(s.touch_tick(at(SAMPLES).time_ms + 4.0 * f64::from(i + 1))));
        }
        (longest, most, kept)
    }
}

/// Drawn on and on after a transform, on a GPU with no time over to lay its strokes again, a vector
/// layer is saved within seconds all the same: as it shows, the artwork's file saying so. The pen waits
/// for none of the laying.
#[test]
fn an_autosave_comes_while_a_turned_layer_is_drawn_on() {
    let Some(mut d) = Drawing::new("Dunlin", 40, "autosave") else { return eprintln!("skipped: no GPU") };
    d.shown();
    procraft_gpu::model_slow_by_piece(&d.gpu.device, weak());
    let path = format!("{}/art", d.dir);
    d.s.save(path.clone()).unwrap();
    // (none of it laid before the drawing begins, however long this thread is kept from going on)
    let shared = Arc::clone(&d.s.shared);
    let way = shared.beside_makes_way();
    d.transformed(20.0);
    assert!(d.s.shared.lock().laid_beside.waiting(), "still being laid");
    d.s.shared.set_touch_mail_on(true);
    drop(way);
    let before = d.s.edits_saved();
    Arc::clone(&d.s).keep_saved(path.clone(), Duration::from_millis(300), Duration::from_millis(50));
    let (t, mut k) = (Instant::now(), 0);
    let (mut call, mut sent, mut kept) = (Duration::ZERO, 0.0f64, Duration::ZERO);
    while d.s.edits_saved() == before && t.elapsed() < Duration::from_secs(60) {
        let took = d.pen(k % 40, 40, 1000.0 + 300.0 * k as f64);
        (call, sent, kept) = (call.max(took.0), sent.max(took.1), kept.max(took.2));
        std::thread::sleep(Duration::from_millis(120));
        k += 1;
    }
    let after = t.elapsed();
    d.s.stop_autosave();
    let laid = d.s.shared.lock().laid_beside.made;
    println!(
        "saved after {k} strokes, {after:.1?}, {laid} laid beside; a call {call:.0?} ({sent:.0} ms of the GPU), \
         input kept {kept:.0?}"
    );
    assert!(d.s.edits_saved() != before, "never saved over {k} strokes");
    assert!(after < Duration::from_secs(10), "saved only after {after:?}");
    // (on this GPU a pen's lift at times lays its own stroke whole, on a vector layer no transform turned
    // too: 138 ms of the GPU, 131 to 140 ms. The input waits for the save's moment 29 to 36 ms there,
    // and 42 to 58 here; 243 and more while the frames laid beside the canvas in the save's way)
    assert!(sent < 1.5 * 138.0, "a call of the pen's laid more than its stroke: {sent:.0} ms of the GPU");
    assert!(call < Duration::from_millis(500) && kept < Duration::from_millis(500), "the pen held: {call:?}, {kept:?}");
    assert!(laid > 0 || said(&path).0 == [d.layer], "saved as the transform turned it, and nothing says so");
}

/// While a save long overdue keeps the pen waiting, the frames lay nothing beside the canvas, and go on
/// with it after.
#[test]
fn the_laying_makes_way_for_a_save_the_pen_waits_for() {
    let Some(d) = Drawing::new("Dunlin", 6, "way") else { return eprintln!("skipped: no GPU") };
    d.s.shared.lock().laid_beside.set_rough(LayerId(d.layer), true);
    let lay = || {
        let mut st = d.s.shared.lock();
        st.lay_beside();
        st.laid_beside.progress().is_some() || !st.laid_beside.waiting()
    };
    let way = d.s.shared.beside_makes_way();
    for _ in 0..100 {
        assert!(!lay(), "laid in the save's way");
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(way);
    wait_for("the laying gone on with", lay);
}

/// With a transform open on the turned layer itself, what was painted before it is saved, the layer
/// said to be rough.
#[test]
fn an_autosave_comes_with_a_transform_open_on_the_turned_layer() {
    let Some(mut d) = Drawing::new("Dunlin", 40, "held") else { return eprintln!("skipped: no GPU") };
    d.shown();
    procraft_gpu::model_slow_by_piece(&d.gpu.device, weak());
    let path = format!("{}/art", d.dir);
    d.s.save(path.clone()).unwrap();
    // (there before the change, as in the app: it saves what changes from then on)
    Arc::clone(&d.s).keep_saved(path.clone(), Duration::from_millis(300), Duration::from_millis(50));
    d.transformed(20.0);
    assert!(d.s.transform_begin().is_some());
    d.s.transform_nudge(50.0, 10.0);
    wait_for("a save with the transform open", || said(&path).0 == [d.layer]);
    assert!(d.s.transform_open(), "the save ended the transform");
    d.s.stop_autosave();
    d.s.transform_end(false);
}

/// The app ended between a save of a layer still as a transform turned it, drawn on since, and its
/// laying: opened again it is laid as if it had never been closed. That is no undo step and no change
/// of the artwork's, and the next save says no more of it; a picture made of the folder without opening
/// it to paint (an export, a preview) is laid first; and a mark that can't be read opens all the same.
#[test]
fn a_layer_saved_as_turned_is_laid_once_opened() {
    let Some(whole) = Drawing::new("Dunlin", 40, "whole") else { return eprintln!("skipped: no GPU") };
    whole.transformed(20.0);
    whole.stroke(3, 40, Duration::ZERO);
    let once = whole.pixels();
    let mut d = Drawing::new("Dunlin", 40, "killed").unwrap();
    d.shown();
    procraft_gpu::model_slow_by_piece(&d.gpu.device, weak());
    d.transformed(20.0);
    d.stroke(3, 40, Duration::ZERO);
    let (path, killed) = (format!("{}/art", d.dir), format!("{}/killed", d.dir));
    let t = Instant::now();
    d.s.save(path.clone()).unwrap();
    println!("saved in {:.1?}", t.elapsed());
    copied(path.as_ref(), killed.as_ref());
    procraft_gpu::model_slow(&d.gpu.device, None);
    let (rough, changes) = said(&killed);
    assert_eq!(rough, [d.layer], "the save says which layer is rough");
    let layer = LayerId(d.layer);

    // a picture of it, with no plugins of its own
    let read = CanvasSession::open_to_read(killed.clone()).unwrap();
    assert!(read.prepare_offscreen() && !read.shared.lock().laid_beside.waiting(), "exported as turned");
    as_laid(&read.shared.lock().layer_pixels(layer).unwrap(), &once, "exported");
    read.release_canvas();

    let long_ago = std::time::SystemTime::now() - Duration::from_secs(3600);
    let file = format!("{killed}/artwork.json");
    std::fs::File::options().write(true).open(&file).unwrap().set_modified(long_ago).unwrap();
    let edited = || std::fs::metadata(&file).unwrap().modified().unwrap();
    let was = edited();
    let o = opened(&d, &killed);
    assert!(o.shared.lock().laid_beside.is_rough(layer), "opened as if laid");
    let edits = o.edits();
    drop(o.shared.lock_finished());
    assert!(!o.shared.lock().laid_beside.waiting());
    assert_eq!(o.edits(), edits + 1, "laying it is to be saved, and is no step");
    as_laid(&o.shared.lock().layer_pixels(layer).unwrap(), &once, "opened");
    o.save(killed.clone()).unwrap();
    assert_eq!(said(&killed), (Vec::new(), changes), "saved laid, nothing of it changed");
    assert_eq!(edited(), was, "shown as edited when it was only laid");
    assert!(o.rename_layer(d.layer, "Ink".to_owned()));
    o.save(killed.clone()).unwrap();
    assert!(said(&killed).1 == changes + 1 && edited() > was, "an edit is one");
    let again = opened(&d, &killed);
    as_laid(&again.shared.lock().layer_pixels(layer).unwrap(), &once, "saved laid");

    // marks that say nothing, and a layer that isn't there
    let json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(format!("{path}/artwork.json")).unwrap()).unwrap();
    for bad in [serde_json::json!("all"), serde_json::json!([{}]), serde_json::json!([999_999])] {
        let mut json = json.clone();
        json["rough"] = bad.clone();
        std::fs::write(&file, serde_json::to_vec(&json).unwrap()).unwrap();
        let o = opened(&d, &killed);
        assert!(!o.shared.lock().lays_left() && o.layers().len() == d.s.layers().len(), "opened with {bad}");
    }
}

/// A save made between two transforms' ends and their laying, and the undo history with it: after
/// opening, the layer and each step say which pictures are only turned, undone and
/// redone, and once laid they are as in the drawing never closed. (Not held against transforms laid at
/// once: the second's box is round what the first left showing, turned or laid, and a box a part of a
/// pixel apart carries the items elsewhere.)
#[test]
fn the_history_and_the_mark_agree_after_opening() {
    let Some(whole) = Drawing::new("Dunlin", 40, "both") else { return eprintln!("skipped: no GPU") };
    let plain = whole.pixels();
    whole.transformed(20.0);
    let once = whole.pixels();
    let mut d = Drawing::new("Dunlin", 40, "agree").unwrap();
    d.shown();
    procraft_gpu::model_slow_by_piece(&d.gpu.device, weak());
    d.transformed(20.0);
    d.transformed(-35.0);
    let path = format!("{}/art", d.dir);
    d.s.save(path.clone()).unwrap();
    procraft_gpu::model_slow(&d.gpu.device, None);
    assert_eq!(said(&path).0, [d.layer]);
    d.laid();
    let twice = d.pixels();
    let o = opened(&d, &path);
    let layer = LayerId(d.layer);
    let rough = || o.shared.lock().laid_beside.is_rough(layer);
    let laid = || {
        drop(o.shared.lock_finished());
        assert!(!rough());
        o.shared.lock().layer_pixels(layer).unwrap()
    };
    assert!(rough() && o.undo().is_some() && rough(), "the first transform's picture is only turned");
    as_laid(&laid(), &once, "undone");
    assert!(o.redo().is_some() && rough(), "the second's too");
    as_laid(&laid(), &twice, "redone");
    let data = |s: &CanvasSession| s.shared.lock().doc.layer(layer)?.plugin.as_ref()?.data.clone();
    assert!(data(&o).is_some() && data(&o) == data(&d.s), "the same items");
    whole.transformed(-35.0);
    println!("laid at once, the second transform's items are the same: {}", data(&whole.s) == data(&d.s));
    assert!(o.undo().is_some() && o.undo().is_some());
    assert!(!rough(), "before both it was as laid");
    as_laid(&laid(), &plain, "both undone");
}

/// Right after a transform, layers chosen, hidden, renamed and added are the document's alone: none
/// has the app's thread lay the turned layer.
#[test]
fn another_layer_chosen_after_a_transform_waits_for_none_of_the_laying() {
    let Some(mut d) = Drawing::new("Dunlin", 40, "chosen") else { return eprintln!("skipped: no GPU") };
    let other = d.s.add_layer();
    assert!(d.s.select_layer(d.layer));
    d.shown();
    procraft_gpu::model_slow_by_piece(&d.gpu.device, weak());
    d.transformed(20.0);
    let before = work_here();
    assert!(d.s.select_layer(other));
    assert!(d.s.set_layer_visible(d.layer, false) && d.s.set_layer_visible(d.layer, true));
    assert!(d.s.rename_layer(other, "Colour".to_owned()));
    d.s.add_layer();
    let took = work_here().since(before);
    println!("  on the app's thread: {took:?}");
    assert!(took.gpu_ms < APP_GPU_MS && took.waits == 0, "the app's thread laid it: {took:?}");
    assert!(d.s.shared.lock().laid_beside.waiting(), "still being laid");
}

/// A turned layer deleted before it was laid, and brought back, is laid then.
#[test]
fn a_turned_layer_deleted_and_brought_back_is_laid() {
    let Some(once) = turned_at_once(24) else { return eprintln!("skipped: no GPU") };
    let mut d = Drawing::new("Dunlin", 24, "deleted").unwrap();
    d.shown();
    procraft_gpu::model_slow_by_piece(&d.gpu.device, weak());
    d.transformed(20.0);
    assert!(d.s.delete_layer(d.layer));
    assert!(!d.s.shared.lock().lays_left(), "a layer that isn't there can't be laid");
    assert!(d.s.undo().is_some());
    d.laid();
    as_laid(&d.pixels(), &once, "brought back");
}

/// Rasterized, a turned layer is laid first: it has no items to lay after.
#[test]
fn a_turned_layer_rasterized_is_laid_first() {
    let Some(once) = turned_at_once(24) else { return eprintln!("skipped: no GPU") };
    let mut d = Drawing::new("Dunlin", 24, "rasterized").unwrap();
    d.shown();
    d.transformed(20.0);
    assert!(d.s.shared.lock().laid_beside.waiting(), "still being laid");
    assert!(d.s.rasterize_layer(d.layer));
    assert!(!d.s.shared.lock().laid_beside.waiting(), "left as turned");
    as_laid(&d.pixels(), &once, "rasterized");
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
    let o = opened(&d, &path);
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
