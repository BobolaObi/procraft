//! The autosave and the brush studio on a GPU as slow as a budget tablet's (modelled: see the GPU
//! crate's `slow_model`), a heavy dual brush's strokes still to be laid. The studio opened over the
//! canvas right after such strokes, the frames that laid them a share at a time stopped; the
//! autosave then laid all that was left in one hold of the canvas, more than ten seconds on a Galaxy
//! Tab S10 FE, while the studio's slider waited on the canvas on the app's own thread, and Android
//! ended the app as not responding. The autosave lays what is left a share at a time, the canvas
//! let go between and while the GPU gets through each; and the studio never waits on the canvas.

// (the helpers too are the test's)
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use procraft_engine::view::View;
use procraft_gpu::{Gpu, SlowModel, wgpu};

use crate::slow_gpu_hold_tests::SlowScreen;
use crate::{CanvasSession, PenSample, PointerKind};

/// The tablet's Xclipse 540 on Vulkan as its log had it at its slowest on these strokes: stamps in a
/// stroke's textures at some 12k work a millisecond (the log saw 6k), a frame's own while 13 ms.
fn xclipse_540() -> SlowModel {
    SlowModel {
        in_place_rate: 400_000.0,
        dry_rate: 12_000.0,
        render_ms: 13.0,
        pass_rate: f64::INFINITY,
        queue_ms: None,
    }
}

/// The longest the autosave may hold the canvas, and the longest a call of the studio's may take on
/// the app's own thread (the studio keeps its change once it has waited 20 ms).
const HOLD_MOST: Duration = Duration::from_millis(100);
const STUDIO_MOST: Duration = Duration::from_millis(60);

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

/// Each thread's longest hold of the canvas until `stop`, and where it took it, looked at each
/// millisecond without taking it (the same hold seen twice before it counts).
fn watch_holds(
    s: &Arc<CanvasSession>,
    stop: &Arc<AtomicBool>,
) -> std::thread::JoinHandle<BTreeMap<String, (Duration, String)>> {
    let (s, stop) = (Arc::clone(s), Arc::clone(stop));
    std::thread::Builder::new()
        .name("holds".into())
        .spawn(move || {
            let mut longest = BTreeMap::<String, (Duration, String)>::new();
            let mut last = Duration::MAX;
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(1));
                let held = s.shared.holder.taken_ago().unwrap_or_default();
                // (older than at the look before: not taken again since, and still held)
                if s.shared.state_locked() && held > last {
                    let thread = s.shared.holder.thread().map(|t| t.to_string()).unwrap_or_default();
                    let e = longest.entry(thread).or_default();
                    if held > e.0 {
                        *e = (held, s.shared.holder.said());
                    }
                }
                last = held;
            }
            longest
        })
        .unwrap()
}

/// Where the stock brush `name` is: its set and its place there.
fn find_brush(s: &CanvasSession, name: &str) -> (u32, u32) {
    let st = s.shared.lock();
    let found = st.library.iter().enumerate().find_map(|(i, entry)| {
        let j = entry.brushes.iter().position(|b| b.name == name)?;
        Some((i as u32, j as u32))
    });
    found.unwrap_or_else(|| panic!("no brush {name}"))
}

/// The brush in use `diameter` px across.
fn size_brush(s: &CanvasSession, diameter: f32) {
    let b = s.shared.lock().brush(crate::ToolKind::Paint).clone();
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        if b.diameter(mid) < diameter { lo = mid } else { hi = mid }
    }
    s.set_brush_size(hi);
}

/// A session on a canvas `canvas` drawn by the render loop into a window as the GPU gets through
/// it, its brush the stock `brush` at `diameter` px; `stop` ends the loop, as the window going does.
struct Painted {
    s: Arc<CanvasSession>,
    gpu: Gpu,
    render: Option<std::thread::JoinHandle<()>>,
}

impl Painted {
    fn new(canvas: (u32, u32), brush: &str, diameter: f32) -> Option<Painted> {
        let gpu = Gpu::headless().ok()?;
        let s = CanvasSession::new(canvas.0, canvas.1);
        let screen = (1440u32, 2160u32);
        {
            let mut st = s.shared.lock();
            st.window_size = screen;
            st.view = Some(View::fit(canvas, screen));
            st.gpu = Some(gpu.clone());
            st.ensure_canvas();
        }
        s.shared.set_touch_mail_on(true);
        let (set, index) = find_brush(&s, brush);
        assert!(s.select_brush(set, index));
        crate::big_pictures::wait_for_big_pictures(Duration::from_secs(60));
        s.shared.lock().load_brush_pictures();
        size_brush(&s, diameter);
        s.set_color(0.1, 0.2, 0.8);
        let mut painted = Painted { s, gpu, render: None };
        painted.show(screen);
        crate::tests::settled(&painted.s);
        Some(painted)
    }

    /// The render loop begun into a window `screen` big.
    fn show(&mut self, screen: (u32, u32)) {
        let texture = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("window"),
            size: wgpu::Extent3d { width: screen.0, height: screen.1, depth_or_array_layers: 1 },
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
            st.stop = false;
            st.reconfigure = true;
            st.needs_frame = true;
            st.frame_spacing = crate::frame::frame_spacing(60.0);
        }
        let shared = Arc::clone(&self.s.shared);
        let render = std::thread::Builder::new()
            .name("render".into())
            .spawn(move || {
                crate::frame_loop::draw_loop(&shared, &mut window, || {});
            })
            .unwrap();
        self.render = Some(render);
    }

    /// The window gone: no frame drawn from now on.
    fn cover(&mut self) {
        {
            let mut st = self.s.shared.lock();
            st.stop = true;
            self.s.shared.wake.notify_all();
        }
        if let Some(render) = self.render.take() {
            render.join().unwrap();
        }
    }

    /// A stroke through `at` (canvas pixels, by how far along it is, 0 to 1) over `ms`, a sample each
    /// 1/240 s handed over as it comes by the app's thread (this one): its longest call, and how long
    /// after the lift the last of its input was still kept (the canvas held, or a save waited for).
    fn stroke(&self, began_ms: f64, long_ms: f64, at: impl Fn(f32) -> (f32, f32)) -> (Duration, Duration) {
        let s = &self.s;
        let to_screen = s.shared.lock().view.unwrap().to_screen();
        let samples = (long_ms * 0.24) as usize;
        let sample = |k: usize| {
            let (x, y) = at(k as f32 / samples as f32);
            let p = to_screen.apply(procraft_engine::geom::Vec2::new(x, y));
            let time_ms = began_ms + k as f64 / 0.24;
            PenSample { x: p.x, y: p.y, pressure: 0.7, tilt: 0.0, orientation: 0.0, time_ms, roll: 0.0 }
        };
        let mut longest = Duration::ZERO;
        let mut timed = |f: &mut dyn FnMut()| {
            let t = Instant::now();
            f();
            longest = longest.max(t.elapsed());
        };
        let began = Instant::now();
        timed(&mut || drop(s.touch_down(1, PointerKind::Stylus, vec![sample(0)])));
        for k in 1..samples {
            let due = began + Duration::from_secs_f64(k as f64 / 240.0);
            if let Some(wait) = due.checked_duration_since(Instant::now()) {
                std::thread::sleep(wait);
            }
            timed(&mut || drop(s.touch_move(1, vec![sample(k)])));
            if s.kept_input_due().is_some() {
                timed(&mut || drop(s.touch_tick(sample(k).time_ms + 1.0)));
            }
        }
        timed(&mut || drop(s.touch_up(1, vec![sample(samples)])));
        let lifted = Instant::now();
        for k in 0..2000 {
            if s.kept_input_due().is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(4));
            timed(&mut || drop(s.touch_tick(sample(samples).time_ms + 4.0 * f64::from(k + 1))));
        }
        (longest, lifted.elapsed())
    }

    /// What the current layer holds on the GPU.
    fn layer(&self) -> Vec<u8> {
        let mut guard = self.s.shared.lock();
        let st = &mut *guard;
        let id = st.doc.current();
        let canvas = st.canvas.as_mut().unwrap();
        canvas.render(&self.gpu, &mut st.doc, None);
        canvas.start_reading_layer(&self.gpu, id).unwrap().pixels().unwrap()
    }
}

impl Drop for Painted {
    fn drop(&mut self) {
        procraft_gpu::model_slow(&self.gpu.device, None);
        if !std::thread::panicking() {
            self.cover();
        }
    }
}

fn folder(name: &str) -> (std::path::PathBuf, String) {
    let dir = std::env::temp_dir().join(format!("procraft-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.to_string_lossy().into_owned();
    (dir, path)
}

/// What came of the studio opened over strokes left to lay (see [`studio_over_strokes_left`]).
struct Over {
    /// The autosave's longest hold of the canvas, and where it took it.
    held: Duration,
    said: String,
    /// The studio's longest call on the app's own thread, and which it was.
    call: Duration,
    named: &'static str,
    /// When the save was made, from the last stroke's lift.
    saved_after: Duration,
}

/// Two heavy strokes of a dual brush built up by its rule, then the studio opened over the canvas
/// (its window gone) with most of them still to be laid, the autosave at work, and a slider of the
/// studio's dragged on the app's thread (this one) until the save is made. What it saved is the
/// layer as it is, with every stamp of both. `as_it_was`: all that was left laid under one hold, and
/// the studio's calls waiting for the canvas. None without a GPU.
fn studio_over_strokes_left(as_it_was: bool) -> Option<Over> {
    let mut p = Painted::new((2000, 3000), "Ironwood", 400.0)?;
    let s = Arc::clone(&p.s);
    s.shared.lays_whole.store(as_it_was, Ordering::Relaxed);
    s.shared.studio_waits.store(as_it_was, Ordering::Relaxed);
    let (dir, path) = folder(if as_it_was { "autosave-hold-was" } else { "autosave-hold" });
    procraft_gpu::model_slow_by_piece(&p.gpu.device, xclipse_540());
    for k in 0..2 {
        let top = 500.0 + 1100.0 * k as f32;
        p.stroke(50_000.0 + 3_000.0 * f64::from(k), 1_400.0, |t| {
            let turn = std::f32::consts::TAU * 3.0 * t;
            (300.0 + 1400.0 * t + 180.0 * turn.cos(), top + 700.0 * t + 300.0 * turn.sin())
        });
        std::thread::sleep(Duration::from_millis(150));
    }
    let lifted = Instant::now();
    // (once the frames have seen how fast the GPU lays the strokes, as the tablet's had: a render
    // laying all that is left cuts it in pieces by that)
    let rate = || s.shared.lock().canvas.as_deref().and_then(|c| c.last_render().dry_rate);
    while rate().is_none() && lifted.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(10));
    }
    // the studio opens: the canvas's window goes
    p.cover();
    drop(s.studio_begin());
    let left = s.shared.lock().canvas.as_deref().map(|c| (c.lays_over_frames(), c.paced_held(), c.work_laid()));
    println!("as the studio opened, work left to lay, held back, and laid: {left:?}; the GPU seen at {:?}", rate());
    assert!(left.is_some_and(|l| l.0), "nothing was left to lay: the model isn't as slow as the tablet");
    let stop = Arc::new(AtomicBool::new(false));
    let holds = watch_holds(&s, &stop);
    let unsaved = s.edits().wrapping_sub(1);
    Arc::clone(&s).keep_saved_since(path.clone(), Duration::from_millis(400), Duration::from_millis(50), unsaved);
    s.shared.nudge.nudge();
    // the app's thread: the slider dragged, and what its page shows read again
    let (mut call, mut named) = (Duration::ZERO, "");
    let mut timed = |name: &'static str, f: &mut dyn FnMut()| {
        let t = Instant::now();
        f();
        if t.elapsed() > call {
            (call, named) = (t.elapsed(), name);
        }
    };
    let mut value = 0.2f32;
    let mut saved_after = None;
    let deadline = Instant::now() + Duration::from_secs(120);
    while saved_after.is_none() && Instant::now() < deadline {
        value = if value > 0.8 { 0.2 } else { value + 0.01 };
        timed("set_studio_setting", &mut || s.set_studio_setting("flow".into(), value));
        timed("studio_settings", &mut || {
            assert!((s.studio_settings(vec!["flow".into()])[0] - value).abs() < 1e-3, "the slider's value kept");
        });
        std::thread::sleep(Duration::from_millis(8));
        // (looked at without the canvas's lock, which would wait here and not in the studio)
        if s.edits_saved().is_some() {
            saved_after = Some(lifted.elapsed());
        }
    }
    stop.store(true, Ordering::Relaxed);
    let holds = holds.join().unwrap();
    s.stop_autosave();
    println!(
        "every thread's longest hold: {:?}",
        holds.iter().map(|(t, (d, said))| format!("{t} {:.1} ms ({said})", ms(*d))).collect::<Vec<_>>()
    );
    let (held, said) = holds.get("autosave").cloned().unwrap_or_default();
    // (what its longest share did meanwhile, so that a hold past the bound tells a wait for the GPU, or
    // more work than a share's, from a thread kept from running)
    let (took, did, waited) = *s.shared.longest_share.lock();
    let said =
        format!("{said}; its longest share took {:.1} ms, {:.1} waiting for the GPU: {did:?}", ms(took), ms(waited));
    procraft_gpu::model_slow(&p.gpu.device, None);
    if saved_after.is_none() {
        let st = s.shared.lock();
        let (stroke, shape, settled, idle) = (st.stroke.is_some(), st.shape.is_some(), st.settled(), st.idle());
        panic!(
            "never saved: a stroke {stroke}, a shape {shape}, settled {settled}, idle {idle}; {:?}",
            s.take_save_failure()
        );
    }
    let saved_after = saved_after.unwrap();
    // what was saved is the layer as it is, with all of both strokes
    let shown = p.layer();
    let id = s.shared.lock().doc.current();
    let file = std::fs::read(dir.join("layers").join(format!("{}.png", id.0))).unwrap();
    let saved = crate::project::layer_png(&file, 2000, 3000).unwrap();
    let painted = shown.as_chunks::<4>().0.iter().filter(|px| px[3] > 0).count();
    assert!(painted > 300_000, "{painted} pixels painted: the strokes aren't there");
    assert_eq!(shown.iter().zip(&saved).filter(|(a, b)| a != b).count(), 0, "the save isn't the layer as it is");
    assert_eq!(p.gpu.errors(), 0);
    let _ = std::fs::remove_dir_all(&dir);
    Some(Over { held, said, call, named, saved_after })
}

/// The studio opened over heavy strokes still to be laid on a slow GPU (see
/// [`studio_over_strokes_left`]): the autosave holds the canvas [`HOLD_MOST`] at most, no call of the
/// studio's on the app's thread takes more than [`STUDIO_MOST`], and the save is made as soon, with
/// every stroke whole. As it was, the autosave held the canvas for seconds and the slider waited for
/// all of it: checked, so the model stays as slow as the tablet.
#[test]
fn an_autosave_with_strokes_left_to_lay_never_holds_up_the_brush_studio() {
    let Some(was) = studio_over_strokes_left(true) else { return eprintln!("skipped: no GPU") };
    let now = studio_over_strokes_left(false).unwrap();
    for (which, o) in [("as it was", &was), ("now", &now)] {
        println!(
            "{which}: the autosave held the canvas {:.1} ms at most ({}); the studio's longest call on the app's \
             thread {:.1} ms ({}); saved {:.0} ms after the last stroke",
            ms(o.held),
            o.said,
            ms(o.call),
            o.named,
            ms(o.saved_after)
        );
    }
    let seconds = Duration::from_secs(2);
    assert!(was.held >= seconds && was.call >= seconds, "the model isn't as slow as the tablet");
    assert!(now.held <= HOLD_MOST, "the autosave held the canvas {:.0} ms ({})", ms(now.held), now.said);
    assert!(now.call <= STUDIO_MOST, "{} took {:.0} ms on the app's thread", now.named, ms(now.call));
    assert!(now.saved_after <= was.saved_after * 3 / 2 + Duration::from_secs(1), "the save came late");
}

/// A GPU modelled that three fifths of the drawing's time go into the strokes of, 300 ms long and 40 ms
/// apart, besides its frames: it trails the pen, its work never done between two, and never falls far
/// behind. Measured by one such `stroke`.
fn trailing(p: &Painted, stroke: impl Fn()) {
    let laid = || p.s.shared.lock().canvas.as_deref().map(|c| c.work_laid().1).unwrap_or_default();
    let before = laid();
    stroke();
    crate::tests::settled(&p.s);
    let work = laid() - before;
    let dry_rate = work as f64 / (0.6 * 340.0);
    println!("a stroke's work is {:.1}M: the GPU modelled at {:.0}k a ms", work as f64 / 1e6, dry_rate / 1e3);
    procraft_gpu::model_slow_by_piece(&p.gpu.device, SlowModel { dry_rate, ..xclipse_540() });
}

/// How the autosave kept up with a drawing going on: its saves; the longest something drawn went
/// unsaved; the longest the autosave let pass of that, its files' time left out (a disk's own, which it
/// can't help, but not what it waits after a slow one), with what it waited for; and the looks for a
/// moment it gave up once a save had to make its own.
struct Kept {
    saves: usize,
    /// When each save's files began to be written, and when they were.
    written: Vec<(Instant, Instant)>,
    unsaved: Duration,
    let_pass: Duration,
    waited_for: String,
    gave_up: usize,
}

/// What came of the autosave of `s` since `began`, the drawing going on until now.
fn kept_up(s: &CanvasSession, began: Instant) -> Kept {
    use crate::project::{GAVE_UP, LISTING, WRITING};
    let steps = s.shared.counts.saver_steps();
    let mut kept = Kept {
        saves: 0,
        written: Vec::new(),
        unsaved: Duration::ZERO,
        let_pass: Duration::ZERO,
        waited_for: String::new(),
        gave_up: 0,
    };
    // since when what was drawn is in no save, and what passed since the last
    let (mut since, mut passed) = (began, BTreeMap::<&str, Duration>::new());
    let now = steps.last().map_or(began, |s| s.2);
    let mut span = |since: Instant, until: Instant, passed: &mut BTreeMap<&str, Duration>| {
        kept.unsaved = kept.unsaved.max(until - since);
        let all: Duration = passed.values().sum();
        if all > kept.let_pass {
            let mut parts: Vec<_> = passed.iter().map(|(what, d)| (*d, *what)).collect();
            parts.sort_unstable_by(|a, b| b.cmp(a));
            let parts: Vec<_> = parts.iter().take(4).map(|(d, what)| format!("{:.0} ms for {what}", ms(*d))).collect();
            (kept.let_pass, kept.waited_for) = (all, parts.join(", "));
        }
        passed.clear();
    };
    for &(what, from, to) in steps.iter().filter(|s| s.2 > began) {
        let from = from.max(began);
        match what {
            // (one still being written counts for what passed before it)
            WRITING => {
                span(since, to, &mut passed);
                since = from;
                kept.written.push((from, to));
                kept.saves += usize::from(to < now);
            }
            LISTING => {}
            _ => *passed.entry(what).or_default() += to - from,
        }
        kept.gave_up += usize::from(what == GAVE_UP && kept.saves > 0);
    }
    span(since, now, &mut passed);
    kept
}

/// The longest the autosave lets pass, its files' time left out, with something drawn unsaved: overdue
/// after 1 s in the tests (20 s in the app), then a stroke's end and the reads.
const LETS_PASS: Duration = Duration::from_secs(5);

/// Drawn on without a pause on a GPU that trails the pen, into a folder on a disk that stands still for
/// half a second to five every few seconds of its use, the artwork is saved again as soon as after a quick one: the
/// autosave neither waits longer after a slow disk nor looks first for a moment that such strokes never
/// leave. So what is drawn goes unsaved for no more than two saves' files and [`LETS_PASS`]. The pen
/// waits for none of the disk's time.
#[test]
fn a_disk_that_stands_still_doesnt_push_the_next_save_off() {
    const SAVES: usize = 6;
    let Some(p) = Painted::new((1600, 1600), "Ironwood", 110.0) else { return eprintln!("skipped: no GPU") };
    let s = Arc::clone(&p.s);
    let row = |k: usize| move |t: f32| (100.0 + 1400.0 * t, 100.0 + 170.0 * (k % 9) as f32 + 10.0 * (t * 12.0).sin());
    crate::tests::settled(&s);
    trailing(&p, || {
        p.stroke(40_000.0, 300.0, row(0));
    });
    let (dir, path) = folder("autosave-stalls");
    s.save(path.clone()).unwrap();
    // (the same each run)
    let mut seed = 20_261_223u64;
    let stalls: Vec<Duration> = std::iter::repeat_with(|| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        Duration::from_millis(500 + (seed >> 33) % 4500)
    })
    .take(SAVES)
    .collect();
    let disk = crate::storage::simulated::SlowDisk::at(&dir, Duration::from_secs(3), stalls.clone());
    let stop = Arc::new(AtomicBool::new(false));
    let holds = watch_holds(&s, &stop);
    Arc::clone(&s).keep_saved(path, Duration::from_millis(300), Duration::from_millis(50));
    let (mut call, mut late, mut k) = (Duration::ZERO, Duration::ZERO, 0);
    let began = Instant::now();
    let kept = loop {
        let took = p.stroke(50_000.0 + 1_000.0 * k as f64, 300.0, row(k));
        (call, late, k) = (call.max(took.0), late.max(took.1), k + 1);
        std::thread::sleep(Duration::from_millis(40));
        let kept = kept_up(&s, began);
        if kept.saves >= SAVES || began.elapsed() > Duration::from_secs(120) {
            break kept;
        }
    };
    let drew = began.elapsed();
    s.stop_autosave();
    stop.store(true, Ordering::Relaxed);
    let held = holds.join().unwrap().get("autosave").map(|h| h.0).unwrap_or_default();
    let written = kept.written.iter().map(|&(from, to)| format!("{} in {:.0} ms", disk.asked(from, to), ms(to - from)));
    println!("files made or flushed, save by save: {}", written.collect::<Vec<_>>().join(", "));
    drop(disk);
    let _ = std::fs::remove_dir_all(&dir);
    println!(
        "{} saves in {:.1} s over {k} strokes, the disk standing still {stalls:?}; unsaved for {:.0} \
         ms at most, {:.0} ms of the autosave's letting pass ({}); {} looks given up; the \
         canvas held {:.1} ms at most by a save; a touch's call took {:.1} ms at most, a stroke's input was kept {:.0} ms at most after it lifted",
        kept.saves,
        drew.as_secs_f64(),
        ms(kept.unsaved),
        ms(kept.let_pass),
        kept.waited_for,
        kept.gave_up,
        ms(held),
        ms(call),
        ms(late)
    );
    assert!(kept.saves >= SAVES, "{} saves in {:.0} s of drawing", kept.saves, drew.as_secs_f64());
    let waited = &kept.waited_for;
    assert!(kept.let_pass <= LETS_PASS, "the autosave let {:.0} ms pass: {waited}", ms(kept.let_pass));
    assert!(held <= HOLD_MOST, "a save held the canvas {:.0} ms", ms(held));
    assert!(call <= STUDIO_MOST, "a touch's call took {:.0} ms", ms(call));
    assert_eq!(p.gpu.errors(), 0);
}

/// A save made while heavy strokes are drawn one after another on a slow GPU is one moment of the
/// picture: across three layers each stroke goes to the next layer, and in each save every stroke is
/// there whole, as the finished layer has it to the bit, or not at all, the ones drawn before it all
/// there too; it opens whole; it never holds the canvas more than [`HOLD_MOST`]; and the autosave
/// goes on saving while the drawing goes on, the GPU never done between two strokes (the next stroke
/// waits for a save long overdue, its input kept: see `touch/mail.rs`; without that, none was made
/// until the drawing stopped).
#[test]
fn a_save_made_while_heavy_strokes_are_drawn_on_a_slow_gpu_is_one_whole_moment() {
    const LAYERS: usize = 3;
    const ROWS: usize = 15;
    const SIDE: (u32, u32) = (1600, 3200);
    let Some(p) = Painted::new(SIDE, "Ironwood", 110.0) else { return eprintln!("skipped: no GPU") };
    let s = Arc::clone(&p.s);
    for _ in 1..LAYERS {
        s.add_layer();
    }
    let ids: Vec<u64> = s.layers().iter().map(|l| l.id).collect();
    crate::tests::settled(&s);
    let (dir, path) = folder("autosave-moment");
    let band = |r: usize| (r * 190 + 10) as u32;
    trailing(&p, || {
        p.stroke(40_000.0, 300.0, |t| (100.0 + 1400.0 * t, band(ROWS) as f32 + 85.0 + 10.0 * (t * 12.0).sin()));
    });
    // saved once, blank (what a first save makes on the GPU isn't what is timed)
    s.save(path.clone()).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let holds = watch_holds(&s, &stop);
    let drawn = Arc::new(AtomicBool::new(false));
    Arc::clone(&s).keep_saved(path.clone(), Duration::from_millis(300), Duration::from_millis(50));
    // each save's layers as its files have them, read before the next begins
    let reader = {
        let (s, path, dir, ids, drawn) = (Arc::clone(&s), path.clone(), dir.clone(), ids.clone(), Arc::clone(&drawn));
        std::thread::spawn(move || {
            let (mut saves, mut times): (Vec<Vec<Vec<u8>>>, Vec<f64>) = Default::default();
            let began = Instant::now();
            let mut seen = s.edits_saved();
            while !drawn.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(5));
                if s.edits_saved() == seen {
                    continue;
                }
                let saving = s.shared.saving.lock().unwrap();
                seen = s.edits_saved();
                times.push((ms(began.elapsed())).round());
                let read = |id: &u64| {
                    let file = std::fs::read(dir.join("layers").join(format!("{id}.png"))).unwrap();
                    crate::project::layer_png(&file, SIDE.0, SIDE.1).unwrap()
                };
                saves.push(ids.iter().map(read).collect());
                assert_eq!(CanvasSession::open(path.clone()).unwrap().layers().len(), LAYERS);
                drop(saving);
            }
            (saves, times)
        })
    };
    // the app's thread: a stroke 300 ms long, 40 ms between, each on the layer after the last's
    let (mut call, mut late) = (Duration::ZERO, Duration::ZERO);
    let began = Instant::now();
    for r in 0..ROWS {
        for (l, &id) in ids.iter().enumerate() {
            assert!(s.select_layer(id));
            let at = 50_000.0 + 1_000.0 * (r * LAYERS + l) as f64;
            let y = band(r) as f32 + 85.0;
            let took = p.stroke(at, 300.0, |t| (100.0 + 1400.0 * t, y + 10.0 * (t * 12.0).sin()));
            (call, late) = (call.max(took.0), late.max(took.1));
            std::thread::sleep(Duration::from_millis(40));
        }
    }
    let drew = began.elapsed();
    let kept = kept_up(&s, began);
    drawn.store(true, Ordering::Relaxed);
    let (saves, times) = reader.join().unwrap();
    s.stop_autosave();
    stop.store(true, Ordering::Relaxed);
    let holds = holds.join().unwrap();
    procraft_gpu::model_slow(&p.gpu.device, None);
    s.shared.finish_caches();
    // the finished layers, which each save's strokes are to be as
    s.save(path.clone()).unwrap();
    let last: Vec<Vec<u8>> = ids
        .iter()
        .map(|id| {
            let file = std::fs::read(dir.join("layers").join(format!("{id}.png"))).unwrap();
            crate::project::layer_png(&file, SIDE.0, SIDE.1).unwrap()
        })
        .collect();
    let row = SIDE.0 as usize * 4;
    let of = |layer: &[u8], r: usize| layer[band(r) as usize * row..(band(r) as usize + 170) * row].to_vec();
    let mut counts = Vec::new();
    for (n, layers) in saves.iter().enumerate() {
        let strokes: Vec<usize> = layers
            .iter()
            .zip(&last)
            .map(|(saved, finished)| {
                let there = |r: usize| of(saved, r).as_chunks::<4>().0.iter().any(|px| px[3] > 0);
                let count = (0..ROWS).take_while(|&r| there(r)).count();
                for r in 0..ROWS {
                    assert_eq!(there(r), r < count, "save {n}: a stroke is missing before one drawn after it");
                    assert!(r >= count || of(saved, r) == of(finished, r), "save {n}: stroke {r} isn't whole");
                }
                count
            })
            .collect();
        let one = strokes.windows(2).all(|w| w[0] >= w[1]) && strokes.iter().all(|&c| c + 1 >= strokes[0]);
        assert!(one, "save {n} isn't one moment: strokes {strokes:?}");
        counts.push(strokes);
    }
    let (held, said) = holds.get("autosave").cloned().unwrap_or_default();
    println!(
        "{} saves while {} strokes were drawn in {:.1} s, at {times:?} ms: strokes {counts:?}; unsaved for \
         {:.0} ms at most, {:.0} ms of the autosave's letting pass ({}); the canvas held {:.1} ms at most \
         by a save ({said}); a touch's call took {:.1} ms at most, and a stroke's input was kept {:.0} \
         ms at most after it lifted",
        saves.len(),
        ROWS * LAYERS,
        drew.as_secs_f64(),
        ms(kept.unsaved),
        ms(kept.let_pass),
        kept.waited_for,
        ms(held),
        ms(call),
        ms(late)
    );
    let _ = std::fs::remove_dir_all(&dir);
    assert!(held <= HOLD_MOST, "a save held the canvas {:.0} ms ({said})", ms(held));
    assert!(call <= STUDIO_MOST, "a touch's call took {:.0} ms", ms(call));
    // (that much counted: how many saves come of it is the disk's to say, down to none)
    let waited = &kept.waited_for;
    assert!(kept.let_pass <= LETS_PASS, "the autosave let {:.0} ms pass: {waited}", ms(kept.let_pass));
    if saves.is_empty() {
        eprintln!("nothing to look at: the first save's files took all of the drawing ({:.0} ms)", ms(kept.unsaved));
    } else {
        assert!(counts.iter().any(|c| c[0] > 0 && c[0] < ROWS), "none made mid-way: {counts:?}");
    }
    assert_eq!(p.gpu.errors(), 0);
}

/// What shares laid one after another came to, as work (see `procraft_gpu::WorkHere::stamps`): how
/// many, all of it, the least and most of one that laid some, and how many in a row laid none, now and
/// at most.
#[derive(Debug, Default)]
struct Laid {
    shares: usize,
    work: u64,
    least: Option<u64>,
    most: u64,
    none_now: usize,
    none_most: usize,
}

impl Laid {
    /// The next share laid: whether more is left. However little each lays, all is laid in the end as
    /// long as each lays some: a share or two may only put a stroke into its layer, or begin the next.
    fn share(
        &mut self,
        brush: &str,
        canvas: &mut procraft_gpu::Canvas,
        gpu: &Gpu,
        doc: &mut procraft_engine::document::Document,
    ) -> bool {
        let from = procraft_gpu::work_here();
        let more = canvas.render_share(gpu, doc);
        let work = procraft_gpu::work_here().since(from).stamps;
        self.shares += 1;
        self.work += work;
        self.most = self.most.max(work);
        if work > 0 {
            self.least = Some(self.least.map_or(work, |l| l.min(work)));
            self.none_now = 0;
        } else {
            self.none_now += 1;
            self.none_most = self.none_most.max(self.none_now);
        }
        assert!(self.none_now < 8, "{brush}: shares that lay nothing, {} left: {self:?}", canvas.queued_work());
        more
    }
}

/// A save's share laid with the GPU far behind, the canvas held, waits for none of it: neither for room
/// in the queue, nor for the lists of the rule's tiles that earlier pieces took. Each other share is
/// begun as the queue has just the room left that one is begun with, behind slow work. (A share
/// waited there up to two seconds.) Counted, not timed. And no share lays nothing.
#[test]
fn a_share_waits_for_none_of_the_gpu_s_work() {
    // (the lists a render may have on their way: as many as in the app, where a share sends many pieces;
    // or a list or two, which each later piece would wait for)
    for (brush, diameter, lists) in
        [("Grey Heron", 160.0, None), ("Ironwood", 260.0, Some(64 << 10)), ("Watercolor", 260.0, None)]
    {
        let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
        let s = CanvasSession::new(1600, 1200);
        {
            let mut st = s.shared.lock();
            st.window_size = (1600, 1200);
            st.view = Some(View::fit((1600, 1200), (1600, 1200)));
            st.gpu = Some(gpu.clone());
            st.ensure_canvas();
        }
        let (set, index) = find_brush(&s, brush);
        assert!(s.select_brush(set, index));
        crate::big_pictures::wait_for_big_pictures(Duration::from_secs(60));
        s.shared.lock().load_brush_pictures();
        size_brush(&s, diameter);
        crate::tests::settled(&s);
        // (new textures cleared as they are made, as on many GPUs)
        gpu.emulate_stale_textures(procraft_gpu::StaleTextures::Cleared);
        for k in 0..4u32 {
            let at = |i: u32| {
                let t = i as f32 / 60.0;
                let (x, y) = (150.0 + 1300.0 * t, 150.0 + 290.0 * k as f32 + 100.0 * (t * 9.0 + k as f32).sin());
                let time_ms = f64::from(k * 2000 + i * 8);
                PenSample { x, y, pressure: 0.4 + 0.5 * t, tilt: 0.0, orientation: 0.0, time_ms, roll: 0.0 }
            };
            s.stroke_begin(PointerKind::Stylus, vec![at(0)]);
            s.stroke_add((1..60).map(at).collect());
            s.stroke_end(vec![at(60)]);
        }
        gpu.wait().unwrap();
        gpu.queue.seen_idle();
        procraft_gpu::model_slow_by_piece(&gpu.device, SlowModel { dry_rate: 200_000.0, ..xclipse_540() });
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        let canvas = st.canvas.as_mut().unwrap();
        if let Some(lists) = lists {
            canvas.set_rule_lists_at_once(lists);
        }
        // (by the model's rates: by those seen, each share timed with what is put behind it, a share
        // came to a fortieth of one laid alone, and there were thousands)
        canvas.set_dry_paced(true, Some(200_000.0));
        canvas.set_in_place_rate(Some(xclipse_540().in_place_rate));
        let (mut shares, mut most) = (0, procraft_gpu::WorkHere::default());
        let mut laid = Laid::default();
        loop {
            let from = procraft_gpu::work_here();
            let more = laid.share(brush, canvas, &gpu, &mut st.doc);
            // (the least room a share is begun with: 23 of 32 on their way)
            while more && procraft_gpu::work_here().since(from).submissions < 23 {
                gpu.queue.submit(std::iter::empty());
            }
            let from = procraft_gpu::work_here();
            let more = more && laid.share(brush, canvas, &gpu, &mut st.doc);
            let did = procraft_gpu::work_here().since(from);
            shares += 1;
            if (did.waits, did.submissions) > (most.waits, most.submissions) {
                most = did;
            }
            gpu.wait().unwrap();
            gpu.queue.seen_idle();
            if !more {
                break;
            }
        }
        drop(guard);
        procraft_gpu::model_slow(&gpu.device, None);
        println!("{brush}: {shares} pairs of shares, the most of one begun with the GPU behind {most:?}; {laid:?}");
        assert!(shares > 1, "{brush}: laid in one share");
        assert_eq!(most.waits, 0, "{brush}: a share waited for the GPU with the canvas held: {most:?}");
        assert_eq!(gpu.errors(), 0);
    }
}

/// Nor does a frame, the GPU given much else to do beside heavy strokes (a save's shares, thumbnails):
/// what it sends goes behind the rest, and it is waited for with the canvas let go.
#[test]
fn a_frame_waits_for_none_of_the_gpu_s_work_with_the_canvas_held() {
    let Some(p) = Painted::new((1600, 1600), "Ironwood", 260.0) else { return eprintln!("skipped: no GPU") };
    p.gpu.emulate_stale_textures(procraft_gpu::StaleTextures::Cleared);
    procraft_gpu::model_slow_by_piece(&p.gpu.device, xclipse_540());
    {
        let mut st = p.s.shared.lock();
        st.canvas.as_mut().unwrap().set_rule_lists_at_once(64 << 10);
        st.laid_beside.frames = Some(Vec::new());
    }
    for k in 0..4 {
        let y = 200.0 + 380.0 * k as f32;
        p.stroke(50_000.0 + 1_000.0 * f64::from(k), 500.0, |t| (100.0 + 1400.0 * t, y + 90.0 * (t * 12.0).sin()));
        std::thread::sleep(Duration::from_millis(40));
    }
    // now and then, before a frame, the queue filled behind slow work by another thread (this one)
    let (until, mut filled) = (Instant::now() + Duration::from_secs(60), 0);
    loop {
        {
            let st = p.s.shared.lock();
            if !st.canvas.as_deref().is_some_and(procraft_gpu::Canvas::lays_over_frames) {
                break;
            }
            let _waits = procraft_gpu::waits_for_none();
            procraft_gpu::model_work(&p.gpu.device, 60.0);
            for _ in 0..32 {
                p.gpu.queue.submit(std::iter::empty());
            }
            filled += 1;
        }
        assert!(Instant::now() < until, "never all laid");
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(filled > 2, "the strokes were laid before the GPU was given anything else");
    let frames = p.s.shared.lock().laid_beside.frames.take().unwrap();
    let most = frames.iter().max_by_key(|(did, _)| (did.waits, did.submissions)).unwrap();
    println!("{} frames, the GPU given other work {filled} times, the most of one {most:?}", frames.len());
    assert_eq!(most.0.waits, 0, "a frame waited for the GPU with the canvas held: {most:?}");
    assert_eq!(p.gpu.errors(), 0);
}

/// Strokes laid a share at a time with nothing shown (see `Canvas::render_share`) come out as laid
/// by one render: wet, wet dual, dual built up by its rule, and dry brushes; in more than
/// one share, each of few pieces.
#[test]
fn strokes_laid_a_share_at_a_time_come_out_as_laid_at_once() {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    for (brush, diameter) in [("Belmont", 160.0), ("Grey Heron", 160.0), ("Ironwood", 260.0), ("Watercolor", 260.0)] {
        let laid = |whole: bool| {
            let s = CanvasSession::new(1600, 1200);
            {
                let mut st = s.shared.lock();
                st.window_size = (1600, 1200);
                st.view = Some(View::fit((1600, 1200), (1600, 1200)));
                st.gpu = Some(gpu.clone());
                st.ensure_canvas();
            }
            let (set, index) = find_brush(&s, brush);
            assert!(s.select_brush(set, index));
            crate::big_pictures::wait_for_big_pictures(Duration::from_secs(60));
            s.shared.lock().load_brush_pictures();
            size_brush(&s, diameter);
            s.set_color(0.7, 0.3, 0.2);
            for k in 0..3u32 {
                let at = |i: u32| {
                    let t = i as f32 / 60.0;
                    let (x, y) = (150.0 + 1300.0 * t, 250.0 + 330.0 * k as f32 + 120.0 * (t * 9.0 + k as f32).sin());
                    let time_ms = f64::from(k * 2000 + i * 8);
                    PenSample { x, y, pressure: 0.4 + 0.5 * t, tilt: 0.0, orientation: 0.0, time_ms, roll: 0.0 }
                };
                s.stroke_begin(PointerKind::Stylus, vec![at(0)]);
                s.stroke_add((1..60).map(at).collect());
                s.stroke_end(vec![at(60)]);
            }
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let id = st.doc.current();
            let canvas = st.canvas.as_mut().unwrap();
            let (mut most, mut laid) = (0, Laid::default());
            if whole {
                canvas.render_finished(&gpu, &mut st.doc);
            } else {
                loop {
                    let before = canvas.pieces_sent();
                    let more = laid.share(brush, canvas, &gpu, &mut st.doc);
                    most = most.max(canvas.pieces_sent() - before);
                    if !more {
                        break;
                    }
                    // (waited for, and the queue let catch up, as a save does between two: to a queue
                    // counted full a share sends one piece)
                    gpu.wait().unwrap();
                    gpu.queue.catch_up();
                }
            }
            assert!(!canvas.lays_over_frames() && !canvas.catching_up() && !canvas.relaying());
            (canvas.start_reading_layer(&gpu, id).unwrap().pixels().unwrap(), laid, most)
        };
        let ((at_once, ..), (shared, laid, most)) = (laid(true), laid(false));
        let apart = at_once.iter().zip(&shared).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
        let differ = at_once.iter().zip(&shared).filter(|(a, b)| a != b).count();
        println!("{brush}: {most} pieces at most besides a share's last; {differ} bytes apart, by {apart}; {laid:?}");
        assert!(at_once.as_chunks::<4>().0.iter().filter(|px| px[3] > 0).count() > 50_000, "{brush}: nothing painted");
        assert!(laid.shares > 1, "{brush}: laid in one share");
        assert!(most <= 8, "{brush}: a share of {most} pieces");
        // (a byte in millions a step apart at times, where the shares, cut by how fast the GPU is seen
        // to be, cut wet paint where one render doesn't: so too as frames lay it)
        assert!(apart <= 1 && differ * 1_000_000 <= at_once.len(), "{brush}: {differ} bytes apart, by {apart}");
    }
    assert_eq!(gpu.errors(), 0);
}
