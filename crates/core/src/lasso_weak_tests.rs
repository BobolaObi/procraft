//! A fill growing on a weak tablet, measured (#644): the strokes of its log (an Adreno 615 on
//! Vulkan, a 4000 × 4000 canvas zoomed out to a quarter, a finger's 100 samples a second, a frame
//! every 90 to 300 ms while the frames' own work took 10 to 125) drawn through the app's own frames.
//! What a frame makes, uploads, composites and copies is counted, so the counts are the same on any
//! GPU; the time they take is modelled, from what fits that log's frames ([`OWN_MS`], [`RATES`]).
//! That GPU's own way with tiles isn't in the model: the tiles a frame's composite touches are
//! counted beside.

// (the helpers too are the test's)
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use procraft_engine::document::LayerId;
use procraft_engine::geom::{IRect, Vec2};
use procraft_engine::view::View;
use procraft_gpu::{Gpu, PixelRates, SlowModel, wgpu};

use crate::hooks::Hooks;
use crate::plugin_run::{Hook, Running};
use crate::slow_gpu_hold_tests::SlowScreen;
use crate::tests::{no_streamline, sample};
use crate::{CanvasSession, PenSample, PointerKind};

const SIDE: u32 = 4000;
const SCREEN: (u32, u32) = (2560, 1600);

/// Fill strokes of the log: the samples of each, how long it took (s), the frames shown meanwhile.
const STROKES: [(usize, f64, usize); 6] =
    [(346, 3.40, 13), (214, 2.11, 7), (481, 4.36, 24), (157, 2.37, 24), (294, 3.01, 18), (89, 0.79, 9)];

/// What a frame of that tablet takes beside the pixels below (ms), and how many of each its GPU goes
/// through in a millisecond.
const OWN_MS: f64 = 20.0;
const RATES: PixelRates = PixelRates { composited: 1e4, uploaded: 5e4, copied: 2e5 };

/// A finger's path of `n` samples round the middle of the canvas (canvas pixels), a turn but for a
/// little of it, 26 pixels a sample until it would leave the canvas.
fn path(n: usize) -> Vec<Vec2> {
    let turn = std::f32::consts::TAU * 0.97;
    let r = (n as f32 * 26.0 / turn).min(1800.0);
    let middle = SIDE as f32 / 2.0;
    (0..n)
        .map(|i| {
            let a = i as f32 / n as f32 * turn;
            Vec2::new(middle + r * a.cos(), middle + 0.85 * r * a.sin())
        })
        .collect()
}

/// A layer's picture, see-through here and there (premultiplied RGBA8).
fn picture(seed: u32) -> Vec<u8> {
    let of = |i: u32| {
        let (x, y) = (i % SIDE, i / SIDE);
        let a = (x * (seed + 2) / 9 + y * seed / 5) % 256;
        [(a * (60 * seed % 256) / 255) as u8, (a * 180 / 255) as u8, (a / 2) as u8, a as u8]
    };
    (0..SIDE * SIDE).flat_map(of).collect()
}

/// That tablet's canvas on this GPU, as the log has it: three layers, the middle one drawn on, room
/// for one layer's textures, shown at a quarter from the composite's smaller copies, the brush
/// stabilised by 45%, every stroke a fill shown as it grows, its input taken by the frames; and a
/// window to draw into. None without a GPU.
fn weak() -> Option<(Arc<CanvasSession>, Gpu, wgpu::Texture)> {
    let gpu = match Gpu::headless() {
        Ok(gpu) => gpu,
        Err(e) => {
            eprintln!("skipped: {e}");
            return None;
        }
    };
    let s = CanvasSession::new(SIDE, SIDE);
    {
        let mut st = s.shared.lock();
        st.window_size = SCREEN;
        let middle = SIDE as f32 / 2.0;
        st.view = View::centred(Vec2::new(middle, middle), 0.25, 0.0, SCREEN);
        st.gpu = Some(gpu.clone());
        st.ensure_canvas();
        st.canvas.as_mut().unwrap().show_from_copies(true);
    }
    let below = s.shared.lock().doc.current();
    let on = s.add_layer();
    let above = s.add_layer();
    {
        let mut st = s.shared.lock();
        let canvas = st.canvas.as_mut().unwrap();
        canvas.put_layer(below, picture(1));
        canvas.put_layer(LayerId(above), picture(3));
        canvas.set_resident_budget(u64::from(SIDE * SIDE * 4));
        st.doc.set_current(LayerId(on));
    }
    no_streamline(&s);
    s.studio_begin();
    s.set_studio_setting("stabilization".to_owned(), 0.45);
    s.studio_end(true);
    s.set_color(1.0, 0.3, 0.0);
    let hooks = Arc::new(Hooks::default());
    let text = r#"(module (func (export "procraft_stroke_fill") (param i32 i32) (result i32) (i32.const 1)))"#;
    let running = Running::start(&wat::parse_str(text).unwrap(), &[]).unwrap();
    hooks.put_on("org.example.fill".to_owned(), running, &[Hook::StrokeFill]);
    s.shared.lock().hooks = Some(hooks);
    let window = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("window"),
        size: wgpu::Extent3d { width: SCREEN.0, height: SCREEN.1, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    Some((s, gpu, window))
}

/// Where canvas point `p` shows, as a sample at `ms`.
fn shown_at(s: &CanvasSession, p: Vec2, ms: f64) -> PenSample {
    let at = s.shared.lock().view.unwrap().to_screen().apply(p);
    sample(at.x, at.y, ms)
}

/// Which of `path` is nearest `at` (canvas pixels).
fn nearest(path: &[Vec2], at: Vec2) -> usize {
    let off = |p: &Vec2| (*p - at).length();
    path.iter().enumerate().min_by(|a, b| off(a.1).total_cmp(&off(b.1))).map_or(0, |(i, _)| i)
}

fn middle(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}

fn most(v: &[f64]) -> f64 {
    v.iter().copied().fold(0.0, f64::max)
}

/// Frames drawn into `window` until the canvas wants no more.
fn settle(s: &CanvasSession, window: &wgpu::Texture) {
    let view = window.create_view(&Default::default());
    for _ in 0..500 {
        let mut st = s.shared.lock();
        let colours = procraft_engine::profile::Profile::Srgb;
        st.draw_frame(&view, wgpu::TextureFormat::Rgba8Unorm, SCREEN, colours, Instant::now());
        st.gpu.as_ref().unwrap().wait().unwrap();
        if !st.canvas.as_ref().unwrap().wants_render() {
            return;
        }
        drop(st);
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The pixels uploaded for the region, composited and copied so far.
fn pixels(s: &CanvasSession) -> [u64; 3] {
    let st = s.shared.lock();
    let canvas = st.canvas.as_ref().unwrap();
    [canvas.region_pixels_laid(), canvas.composited_pixels(), canvas.copied_pixels()]
}

/// How many squares 256 pixels a side `rects` meet, each square once (a GPU that draws in tiles
/// loads and stores each one a pass touches whole).
fn tiles(rects: &[IRect]) -> usize {
    let mut met = std::collections::HashSet::new();
    for r in rects.iter().filter(|r| !r.is_empty()) {
        for y in r.y0 / 256..=(r.y1 - 1) / 256 {
            met.extend((r.x0 / 256..=(r.x1 - 1) / 256).map(|x| (x, y)));
        }
    }
    met.len()
}

/// A frame of a stroke: the pixels it uploaded, composited and copied, the tiles its composite met,
/// how many frames behind the pen the region it shows is, and how long (ms, once the frame is done).
/// The time it took is `ms`; it was done at `done` (ms from the stroke's first sample), showing the
/// region to where the pen was at `pen`.
struct Frame {
    pixels: [u64; 3],
    ms: f64,
    tiles: usize,
    behind: usize,
    late_ms: f64,
    done: f64,
    pen: f64,
}

/// How far behind the pen what shows is, ms, looked at each millisecond of a stroke of `long` ms: in
/// the middle of the stroke's while, and the most. `shown`: when each frame was done, and when the
/// pen was where it shows the region to. (By the frame instead, the many quick ones of a fill still
/// small hide the few long ones later, which are most of the while.)
fn age(shown: &[(f64, f64)], long: f64) -> (f64, f64) {
    let ages: Vec<f64> = (0..long as usize)
        .map(|t| {
            let t = t as f64;
            t - shown.iter().filter(|(done, _)| *done <= t).map(|(_, pen)| *pen).fold(0.0, f64::max)
        })
        .collect();
    (middle(ages.clone()), most(&ages))
}

/// When a stroke's frames are drawn.
#[derive(Clone, Copy, PartialEq)]
enum Frames {
    /// As many as the log's stroke had, evenly.
    AsLogged(usize),
    /// Each once the GPU, as modelled, is done with the one before.
    AsDone,
}

/// A fill of `n` samples in `secs` drawn as `frames` says, the clock the model's; its frames, those
/// after the lift last. The region made beside a frame is there by the next.
fn drawn(s: &CanvasSession, window: &wgpu::Texture, (n, secs): (usize, f64), frames: Frames) -> Vec<Frame> {
    let path = path(n);
    let every = secs * 1e3 / n as f64;
    let view = window.create_view(&Default::default());
    let mut all: Vec<Frame> = Vec::new();
    // the newest sample each frame had, and when it is drawn
    let mut newest: Vec<usize> = Vec::new();
    let mut frame = |newest: Option<usize>, at: f64, had: &mut Vec<usize>| -> f64 {
        let before = pixels(s);
        let (parts, shown) = {
            let mut st = s.shared.lock();
            st.wait_for_fill();
            let colours = procraft_engine::profile::Profile::Srgb;
            st.draw_frame(&view, wgpu::TextureFormat::Rgba8Unorm, SCREEN, colours, Instant::now());
            let gpu = st.gpu.as_ref().unwrap();
            gpu.wait().unwrap();
            assert_eq!(gpu.errors(), 0, "GPU validation errors");
            let parts = st.canvas.as_ref().unwrap().last_composited_parts().to_vec();
            (parts, st.fill_shown_to().map(|(shown, _)| shown.map_or(0, |p| nearest(&path, p))))
        };
        let after = pixels(s);
        let pixels = [after[0] - before[0], after[1] - before[1], after[2] - before[2]];
        let [uploaded, composited, copied] = pixels.map(|p| p as f64);
        let done = at + OWN_MS + composited / RATES.composited + uploaded / RATES.uploaded + copied / RATES.copied;
        had.extend(newest);
        let shown = shown.or(newest).unwrap_or(n - 1);
        let behind = had.iter().filter(|&&h| h > shown).count();
        let late_ms = done - shown as f64 * every;
        all.push(Frame {
            pixels,
            ms: done - at,
            tiles: if pixels[1] > 0 { tiles(&parts) } else { 0 },
            behind,
            late_ms,
            done,
            pen: shown as f64 * every,
        });
        done
    };
    s.stroke_begin(PointerKind::Stylus, vec![shown_at(s, path[0], 0.0)]);
    let (mut given, mut free) = (0, 0.0f64);
    let mut k = 0;
    loop {
        // the samples there when the frame begins
        let at = match frames {
            Frames::AsLogged(count) => (k + 1) as f64 * secs * 1e3 / count as f64,
            Frames::AsDone => free.max((given + 1) as f64 * every),
        };
        let now = ((at / every) as usize).min(n - 1);
        let came = path[given + 1..=now].iter().enumerate();
        let came: Vec<PenSample> = came.map(|(i, p)| shown_at(s, *p, (given + 1 + i) as f64 * every)).collect();
        if now == n - 1 {
            s.stroke_end(came);
            frame(None, at, &mut newest);
            return all;
        }
        s.stroke_add(came);
        given = now;
        free = frame(Some(now), at, &mut newest);
        k += 1;
    }
}

/// #644: what the frames of the log's fills cost, drawn when that tablet drew them and as fast as
/// its GPU, modelled, gets through them. Printed, for each stroke: a frame's time, its pixels uploaded,
/// composited and copied (the middle one and the most), the tiles of its composite, how many frames
/// and how long behind the pen it shows the region; and the layer after, summed up, the same however
/// it was drawn and before and after a change here. Bounds: over all the strokes, half as many pixels
/// again composited as uploaded at most (the rest is what parts taken together spare) and fewer
/// copied than uploaded; with the frames as fast as they are done, the middle frame shows the region
/// to where the pen was as it began (it was a frame behind) and no more than 80 ms late. The same is
/// drawn with the parts composited as the rectangle about them, as it was: twice as many pixels
/// composited for each uploaded at the least, and what shows twice as far behind the pen in the
/// middle of the longest stroke's while.
#[test]
fn a_growing_fill_s_frames_on_a_weak_tablet_cost_what_it_grew_by() {
    let Some((s, _gpu, window)) = weak() else { return };
    // (the caches of the layers round it made first, as they are before a stroke)
    settle(&s, &window);
    let mut wrong = Vec::new();
    // the pixels composited for each uploaded, and how far behind what shows is, in parts and as one
    let (mut each, mut ages) = (Vec::new(), Vec::new());
    for (as_logged, parted) in [(true, true), (false, true), (false, false)] {
        println!(
            "{}, {}:",
            if as_logged { "drawn when the tablet drew" } else { "drawn as the modelled GPU is done" },
            if parted { "in parts" } else { "as one" }
        );
        s.shared.lock().canvas.as_mut().unwrap().set_parted_composite(parted);
        let mut longest = (0.0, 0.0);
        let mut all = [0u64; 3];
        let (mut behind, mut late) = (Vec::new(), Vec::new());
        for (n, secs, count) in STROKES {
            let frames = if as_logged { Frames::AsLogged(count) } else { Frames::AsDone };
            let mut drawn = drawn(&s, &window, (n, secs), frames);
            let lift = drawn.pop().unwrap();
            let of = |i: usize| drawn.iter().map(|f| f.pixels[i] as f64 / 1e3).collect::<Vec<f64>>();
            let [up, comp, copied] = [of(0), of(1), of(2)];
            let tiles: Vec<f64> = drawn.iter().map(|f| f.tiles as f64).collect();
            behind.extend(drawn.iter().map(|f| f.behind as f64));
            let own_late: Vec<f64> = drawn.iter().map(|f| f.late_ms).collect();
            let took: Vec<f64> = drawn.iter().map(|f| f.ms).collect();
            println!(
                "  {n} samples in {secs} s: a frame takes {:.0} ms ({:.0} most); the log's came {:.0} ms apart",
                middle(took.clone()),
                most(&took),
                secs * 1e3 / count as f64
            );
            println!(
                "  {n} samples in {secs} s, {} frames: uploaded {:.0}k px ({:.0}k most), composited {:.0}k ({:.0}k), \
                 copied {:.0}k ({:.0}k), tiles {:.0} ({:.0}); {} frames behind the pen at most, shown {:.0} ms late \
                 ({:.0} most); the lift composited {:.0}k",
                drawn.len(),
                middle(up.clone()),
                most(&up),
                middle(comp.clone()),
                most(&comp),
                middle(copied.clone()),
                most(&copied),
                middle(tiles.clone()),
                most(&tiles),
                drawn.iter().map(|f| f.behind).max().unwrap_or(0),
                middle(own_late.clone()),
                most(&own_late),
                lift.pixels[1] as f64 / 1e3
            );
            late.extend(own_late);
            let shown: Vec<(f64, f64)> = drawn.iter().map(|f| (f.done, f.pen)).collect();
            let behind = age(&shown, secs * 1e3);
            println!(
                "  {n} samples in {secs} s: what shows is {:.0} ms behind the pen ({:.0} most)",
                behind.0, behind.1
            );
            if n == STROKES[2].0 {
                longest = behind;
            }
            for f in &drawn {
                for (sum, p) in all.iter_mut().zip(f.pixels) {
                    *sum += p;
                }
            }
            let layer = s.shared.lock().doc.current();
            let laid = s.shared.lock().layer_pixels(layer).unwrap();
            let mut summed = std::hash::DefaultHasher::new();
            std::hash::Hasher::write(&mut summed, &laid);
            println!("  the layer after {n} samples: {:016x}", std::hash::Hasher::finish(&summed));
            s.undo();
            settle(&s, &window);
        }
        let [up, comp, copied] = all.map(|p| p as f64 / 1e6);
        let (behind, late) = (middle(behind), middle(late));
        println!(
            "  all: {up:.1}M px uploaded, {comp:.1}M composited, {copied:.1}M copied; the middle frame {behind} behind \
             the pen, {late:.0} ms late"
        );
        if !as_logged {
            each.push(comp / up);
            ages.push(longest.0);
        }
        if !parted {
            continue;
        }
        if comp > up * 1.5 || copied > up {
            wrong.push(format!("as logged {as_logged}: {comp:.1}M composited, {copied:.1}M copied, {up:.1}M uploaded"));
        }
        if !as_logged && (behind > 0.0 || late > 80.0) {
            wrong.push(format!("the middle frame {behind} behind the pen, {late:.0} ms late"));
        }
    }
    println!("composited for each pixel uploaded, in parts and as one: {each:.2?}; behind the pen: {ages:.0?} ms");
    if each[1] < each[0] * 2.0 || ages[1] < ages[0] * 2.0 {
        wrong.push(format!("in parts no better than as one: {each:.2?} composited, {ages:.0?} ms behind"));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("; "));
}

/// What a fill drawn by the render loop on the modelled tablet came to: the frames shown while it
/// was drawn, how long apart they were done (the middle one and the most), how far behind the pen
/// what shows was (see [`age`]), and how long after the lift it was all laid, ms; and the pixels
/// composited for each uploaded until the lift.
#[derive(Debug)]
#[allow(dead_code)] // (printed whole)
struct Lived {
    frames: usize,
    apart: (f64, f64),
    behind: (f64, f64),
    after: f64,
    composited: f64,
}

/// The strokes drawn by [`lived`] so far, each's touches 20 s after the one's before.
static STROKES_LIVED: AtomicU64 = AtomicU64::new(1);

/// A fill of `n` samples in `secs`, its touches handed over by this thread as they come, drawn by the
/// render loop on a thread of its own, the GPU as slow as that tablet's.
fn lived(s: &CanvasSession, gpu: &Gpu, shown: &Mutex<Vec<(Instant, Vec2)>>, (n, secs): (usize, f64)) -> Lived {
    let path = path(n);
    let every = secs / n as f64;
    procraft_gpu::model_slow(&gpu.device, None);
    crate::tests::settled(s);
    let model = SlowModel {
        in_place_rate: f64::INFINITY,
        dry_rate: f64::INFINITY,
        render_ms: OWN_MS,
        pass_rate: f64::INFINITY,
        queue_ms: None,
    };
    procraft_gpu::model_slow(&gpu.device, Some(model));
    procraft_gpu::model_pixels(&gpu.device, Some(RATES));
    shown.lock().unwrap_or_else(PoisonError::into_inner).clear();
    let before = pixels(s);
    let from = 20_000.0 * STROKES_LIVED.fetch_add(1, Ordering::Relaxed) as f64;
    let touches: Vec<PenSample> =
        path.iter().enumerate().map(|(i, p)| shown_at(s, *p, from + i as f64 * every * 1e3)).collect();
    let began = Instant::now();
    drop(s.touch_down(1, PointerKind::Stylus, vec![touches[0]]));
    for (k, touch) in touches.iter().enumerate().skip(1) {
        if let Some(wait) = (began + Duration::from_secs_f64(k as f64 * every)).checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
        drop(s.touch_move(1, vec![*touch]));
        if s.kept_input_due().is_some() {
            drop(s.touch_tick(touch.time_ms + 1.0));
        }
    }
    // (the lift lays all of the fill again, however it was shown)
    let after = pixels(s);
    let composited = (after[1] - before[1]) as f64 / (after[0] - before[0]).max(1) as f64;
    drop(s.touch_up(1, vec![]));
    let lifted = Instant::now();
    while lifted.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(2));
        if s.kept_input_due().is_some() {
            drop(s.touch_tick(from + secs * 1e3 + lifted.elapsed().as_secs_f64() * 1e3));
        }
        let st = s.shared.lock();
        let owed = st.needs_frame || st.filling.is_some() || st.canvas.as_ref().is_some_and(|c| c.wants_frame());
        if !owed && !s.shared.input_waiting() && gpu.idle() {
            break;
        }
    }
    let after = lifted.elapsed().as_secs_f64() * 1e3;
    let frames: Vec<(Instant, Vec2)> = std::mem::take(&mut *shown.lock().unwrap_or_else(PoisonError::into_inner));
    procraft_gpu::model_pixels(&gpu.device, None);
    procraft_gpu::model_slow(&gpu.device, None);
    let ms = |d: Duration| d.as_secs_f64() * 1e3;
    let apart: Vec<f64> = frames.windows(2).map(|w| ms(w[1].0.saturating_duration_since(w[0].0))).collect();
    let done: Vec<(f64, f64)> = frames
        .iter()
        .map(|(at, pen)| (ms(at.saturating_duration_since(began)), nearest(&path, *pen) as f64 * every * 1e3))
        .collect();
    Lived {
        frames: frames.len(),
        apart: (middle(apart.clone()), most(&apart)),
        behind: age(&done, secs * 1e3),
        after,
        composited,
    }
}

/// #644, as it is lived: the log's fills drawn by the render loop at the speed they were drawn, on a
/// GPU modelled as that tablet's, the changed region shown again in its parts and, as it was, in the
/// rectangle about them. Printed: the frames, how far apart they are done, how far behind the pen what
/// shows is, the while after the lift, and the pixels composited for each uploaded. Bounds: in parts,
/// what shows is 200 ms behind at most in the middle of the stroke's while (about 100 on a fast PC; in
/// the rectangle 300 and 660), and half as many pixels are composited for each uploaded as in the rectangle, at
/// most. (Not frames counted against the rectangle's: how many there are goes by the computer too.)
#[test]
fn a_fill_keeps_up_with_the_pen_on_a_weak_tablet() {
    let Some((s, gpu, window)) = weak() else { return };
    s.shared.set_touch_mail_on(true);
    s.shared.set_frames_take_pen(true);
    {
        let mut st = s.shared.lock();
        st.reconfigure = true;
        st.needs_frame = true;
        st.frame_spacing = crate::frame::frame_spacing(60.0);
    }
    // where the pen was as each frame's region was made
    let shown: Arc<Mutex<Vec<(Instant, Vec2)>>> = Arc::default();
    let render = {
        let (shared, shown, device) = (Arc::clone(&s.shared), Arc::clone(&shown), gpu.device.clone());
        let mut screen = SlowScreen::new(window, gpu.clone(), true);
        std::thread::Builder::new()
            .name("render".into())
            .spawn(move || {
                crate::frame_loop::draw_loop(&shared, &mut screen, || {
                    let pen = shared.lock().fill_shown_to().and_then(|(pen, _)| pen);
                    let mut shown = shown.lock().unwrap_or_else(PoisonError::into_inner);
                    // (seen once the GPU is done with it)
                    let done = Instant::now() + Duration::from_secs_f64(procraft_gpu::take_most_behind(&device) / 1e3);
                    shown.extend(pen.map(|p| (done, p)));
                });
            })
            .unwrap()
    };
    let mut wrong = Vec::new();
    for (n, secs, _) in [STROKES[0], STROKES[1]] {
        let of = |parted: bool| {
            s.shared.lock().canvas.as_mut().unwrap().set_parted_composite(parted);
            let lived = lived(&s, &gpu, &shown, (n, secs));
            println!("{n} samples in {secs} s, {}: {lived:.0?}", if parted { "in parts" } else { "as one" });
            lived
        };
        let (was, now) = (of(false), of(true));
        if now.behind.0 > 200.0 || now.composited * 2.0 > was.composited {
            wrong.push(format!("{n} samples: {now:.0?} against {was:.0?}"));
        }
    }
    s.shared.lock().stop = true;
    s.shared.wake.notify_all();
    render.join().unwrap();
    assert_eq!(gpu.errors(), 0);
    assert!(wrong.is_empty(), "{}", wrong.join("; "));
}
