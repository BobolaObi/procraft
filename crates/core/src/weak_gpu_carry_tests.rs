//! A light pen's stroke drawn right after a heavy brush's on a weak tablet (a Mali-G57 MC2 on OpenGL
//! ES as a tester's log had it, modelled: see the GPU crate's `slow_model`), by the render loop: the
//! heavy stroke is still being laid again, seconds after its lift, as the light one is drawn, so
//! the light one waits behind it and lifts with none of its stamps laid. From there it must cost
//! what it costs drawn alone. The tablet's processor recorded about 100 of the pen's stamps in the
//! share a render gives a stroke laid again as it ends: modelled as a piece of work a render (some
//! 60 of the pen's stamps), so the renders are counted, whatever this computer's speed.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use procraft_engine::geom::Vec2;
use procraft_engine::view::View;
use procraft_gpu::{Gpu, SlowModel, wgpu};

use crate::slow_gpu_hold_tests::SlowScreen;
use crate::{CanvasSession, PenSample, PointerKind};

const CANVAS: (u32, u32) = (3067, 4076);
const SCREEN: (u32, u32) = (1600, 2560);
const PEN_HZ: f64 = 240.0;
/// The work the modelled tablet records in a render's share of a stroke laid again as it ends (a
/// piece of it), and about how many of the light pen's stamps that is.
const WORK_A_SHARE: u64 = 16 << 20;
const STAMPS_A_SHARE: u64 = 60;
/// The most renders the light stroke may take from the heavy stroke's end to being all laid, drawn
/// behind it: what holds today. Over eight runs it took 91 to 109 (249 to 251 where it was laid a
/// short share a render as a stroke laid again is, which this guards). Compared with its end drawn
/// alone the count told nothing: alone took 51 to 85 from one run to the next, by this computer's
/// own clock. STILL SLOW, and open: alone, the lifted stroke's end is itself laid again in short
/// shares (those 51 to 85 renders where 3 would do, as after a heavy stroke); behind, its renders
/// lay about two pieces each where the GPU's pace allows some twenty (about 100 renders where 12
/// would do), the GPU's rate being seen two renders late.
const BEHIND_MOST: u64 = 130;

const HEAVY: (&str, f32, usize) = ("Arame", 235.0, 240);
const LIGHT: (&str, f32, usize) = ("Lundy", 12.0, 144);

fn mali_g57_gl() -> SlowModel {
    SlowModel { in_place_rate: 3e6, dry_rate: 40e3, render_ms: 35.0, pass_rate: f64::INFINITY, queue_ms: Some(33.0) }
}

fn choose(s: &CanvasSession, (brush, across, _): (&str, f32, usize)) {
    let found = {
        let st = s.shared.lock();
        st.library.iter().enumerate().find_map(|(i, entry)| {
            let j = entry.brushes.iter().position(|b| b.name == brush)?;
            Some((i as u32, j as u32))
        })
    };
    let (set, index) = found.unwrap_or_else(|| panic!("no brush {brush}"));
    assert!(s.select_brush(set, index));
    crate::big_pictures::wait_for_big_pictures(Duration::from_secs(60));
    s.shared.lock().load_brush_pictures();
    let b = s.shared.lock().brush(crate::ToolKind::Paint).clone();
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        if b.diameter(mid) < across { lo = mid } else { hi = mid }
    }
    s.set_brush_size(hi);
}

fn laying(s: &CanvasSession) -> bool {
    let st = s.shared.lock();
    st.needs_frame || st.canvas.as_deref().is_some_and(|c| c.lays_over_frames() || c.catching_up())
}

/// Draws a stroke of `samples` along row `row` of the canvas at the pen's rate, and lifts.
fn draw(s: &CanvasSession, row: usize, samples: usize) {
    let to_screen = s.shared.lock().view.unwrap().to_screen();
    let (w, h) = (CANVAS.0 as f32, CANVAS.1 as f32);
    let sample = |k: usize| {
        let t = k as f32 / samples as f32;
        let p = to_screen.apply(Vec2::new(w * (0.2 + 0.6 * t), h * (0.3 + 0.1 * row as f32 + 0.03 * (t * 6.0).sin())));
        let time_ms = 50_000.0 + 20_000.0 * row as f64 + k as f64 * 1000.0 / PEN_HZ;
        PenSample { x: p.x, y: p.y, pressure: 0.7, tilt: 0.0, orientation: 0.0, time_ms, roll: 0.0 }
    };
    let began = Instant::now();
    drop(s.touch_down(1, PointerKind::Stylus, vec![sample(0)]));
    for k in 1..samples {
        let due = began + Duration::from_secs_f64(k as f64 / PEN_HZ);
        if let Some(wait) = due.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
        drop(s.touch_move(1, vec![sample(k)]));
        if s.kept_input_due().is_some() {
            drop(s.touch_tick(sample(k).time_ms + 1.0));
        }
    }
    drop(s.touch_up(1, vec![sample(samples)]));
    for k in 0..2000 {
        if s.kept_input_due().is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(4));
        drop(s.touch_tick(sample(samples).time_ms + 4.0 * f64::from(k + 1)));
    }
}

/// How the light stroke went: whether the heavy one was still being laid as it lifted, the renders
/// and the while (the model's GPU, this computer's recording) from where its turn came (its lift,
/// or the heavy stroke's end if that came later) to all of it laid, the same from its lift, the
/// longest a frame held the canvas meanwhile, its stamps, and the layer at the end.
struct Went {
    behind: bool,
    renders: u64,
    ms: f64,
    renders_from_lift: u64,
    ms_from_lift: f64,
    hold_ms: f64,
    stamps: u64,
    pixels: Vec<u8>,
}

/// The light stroke drawn alone (`heavy` none), or after the heavy one: as soon as that lifted
/// (`Some(true)`), or once it was all laid (`Some(false)`).
fn light_stroke(heavy: Option<bool>) -> Option<Went> {
    let gpu = Gpu::headless().ok()?;
    let s = CanvasSession::new(CANVAS.0, CANVAS.1);
    {
        let mut st = s.shared.lock();
        st.window_size = SCREEN;
        st.view = Some(View::fit(CANVAS, SCREEN));
        st.gpu = Some(gpu.clone());
        st.ensure_canvas();
        let canvas = st.canvas.as_mut().expect("a canvas");
        canvas.pace_as_on_gl(true);
        canvas.set_relay_at_once(Duration::ZERO);
        canvas.set_work_at_once(WORK_A_SHARE);
    }
    s.shared.set_touch_mail_on(true);
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("window"),
        size: wgpu::Extent3d { width: SCREEN.0, height: SCREEN.1, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let mut window = SlowScreen::new(texture, gpu.clone(), true);
    {
        let mut st = s.shared.lock();
        st.reconfigure = true;
        st.needs_frame = true;
        st.frame_spacing = crate::frame::frame_spacing(90.0);
    }
    // each stroke's line, as it is told (all of it laid)
    let lines = Arc::new(Mutex::new(Vec::<String>::new()));
    let render = {
        let (shared, lines) = (Arc::clone(&s.shared), Arc::clone(&lines));
        std::thread::Builder::new()
            .name("render".into())
            .spawn(move || {
                crate::frame_loop::draw_loop(&shared, &mut window, || {
                    if let Some(line) = crate::stroke_lag::TOLD.with(|told| told.borrow_mut().take()) {
                        lines.lock().unwrap_or_else(PoisonError::into_inner).push(line);
                    }
                });
            })
            .unwrap()
    };
    let told = || lines.lock().unwrap_or_else(PoisonError::into_inner).len();
    // (both brushes' pictures made before the GPU is slow)
    choose(&s, HEAVY);
    crate::tests::settled(&s);
    choose(&s, LIGHT);
    crate::tests::settled(&s);
    procraft_gpu::model_slow_by_piece(&gpu.device, mali_g57_gl());
    if let Some(at_once) = heavy {
        choose(&s, HEAVY);
        draw(&s, 0, HEAVY.2);
        let deadline = Instant::now() + Duration::from_secs(120);
        while !at_once && (told() < 1 || laying(&s)) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(4));
        }
        choose(&s, LIGHT);
    }
    let heavies = usize::from(heavy.is_some());
    let stamps_before = s.shared.lock().canvas.as_deref().map_or(0, procraft_gpu::Canvas::stamps_queued);
    let _ = crate::frame_loop::holds::take();
    draw(&s, 1, LIGHT.2);
    let (lifted, at_lift) = (Instant::now(), s.activity());
    let behind = told() < heavies;
    // where its turn came: the heavy stroke's end
    let mut turn = (!behind).then_some((lifted, at_lift));
    let deadline = lifted + Duration::from_secs(120);
    let mut end = None;
    while Instant::now() < deadline {
        if turn.is_none() && told() >= heavies {
            turn = Some((Instant::now(), s.activity()));
        }
        if told() > heavies && !laying(&s) {
            end = Some((Instant::now(), s.activity()));
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let ((hold, ..), _) = crate::frame_loop::holds::take();
    let stamps = s.shared.lock().canvas.as_deref().map_or(0, procraft_gpu::Canvas::stamps_queued) - stamps_before;
    procraft_gpu::model_slow(&gpu.device, None);
    crate::tests::settled(&s);
    let _ = gpu.wait();
    let pixels = {
        let st = s.shared.lock();
        st.canvas.as_ref().unwrap().read_layer(&gpu, st.doc.current()).unwrap()
    };
    {
        let mut st = s.shared.lock();
        st.stop = true;
        s.shared.wake.notify_all();
    }
    render.join().unwrap();
    for line in lines.lock().unwrap_or_else(PoisonError::into_inner).iter() {
        println!("  line: {line}");
    }
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
    let ((turned, at_turn), (ended, at_end)) = (turn.expect("the heavy stroke was laid"), end.expect("all laid"));
    Some(Went {
        behind,
        renders: at_end.since(&at_turn).frames,
        ms: (ended - turned).as_secs_f64() * 1e3,
        renders_from_lift: at_end.since(&at_lift).frames,
        ms_from_lift: (ended - lifted).as_secs_f64() * 1e3,
        hold_ms: hold.as_secs_f64() * 1e3,
        stamps,
        pixels,
    })
}

/// A light pen's stroke drawn while a heavy brush's stroke is still being laid again after its lift
/// waits for that one's end (its paint goes over it), and from there takes no more than
/// [`BEHIND_MOST`] renders (see there for what is still slow): it is laid as a drawn stroke's
/// stamps are, not a short share a render as a stroke laid again is (it took a render for every
/// share of its stamps: 36 to 40 on the tablet, 1.6 to 2.2 s, where alone it took 2). The
/// heavy stroke is laid whole first, and the picture is the same to the byte as with the light
/// stroke drawn once the heavy one was all laid.
#[test]
fn a_light_pen_drawn_behind_a_heavy_brush_still_being_laid_is_laid_as_a_drawn_stroke_from_its_turn() {
    let Some(alone) = light_stroke(None) else { return eprintln!("skipped: no GPU") };
    let said = |name: &str, w: &Went| {
        println!(
            "{name}: {} stamps; from its turn {} renders, {:.0} ms; from its lift {} renders, {:.0} ms; longest hold \
             {:.0} ms; behind the heavy stroke at its lift: {}",
            w.stamps, w.renders, w.ms, w.renders_from_lift, w.ms_from_lift, w.hold_ms, w.behind
        );
    };
    said("alone", &alone);
    let behind = light_stroke(Some(true)).unwrap();
    said("behind the heavy stroke", &behind);
    let apart = light_stroke(Some(false)).unwrap();
    said("after the heavy stroke was laid", &apart);
    assert!(behind.behind, "the heavy stroke was all laid before the light one lifted: nothing told");
    assert!(!apart.behind);
    let by_shares = behind.stamps / STAMPS_A_SHARE;
    assert!(by_shares >= BEHIND_MOST + 60, "too few stamps to tell: {by_shares} shares");
    assert!(
        behind.renders <= BEHIND_MOST,
        "{} renders from the heavy stroke's end, {} alone ({} shares of its stamps)",
        behind.renders,
        alone.renders,
        by_shares
    );
    let painted = apart.pixels.chunks(4).filter(|p| p[3] > 0).count();
    assert!(painted > 100_000, "{painted} pixels painted");
    let differ = behind.pixels.chunks(4).zip(apart.pixels.chunks(4)).filter(|(a, b)| a != b).count();
    assert_eq!(differ, 0, "{differ} pixels differ from the strokes drawn one after the other");
}
