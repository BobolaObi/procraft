//! A weak tablet's strokes, measured: a Mali-G57 MC2 on OpenGL ES as a tester's log had it (a 90 Hz
//! screen, a canvas of 3067×4076 shown whole, light pens' frames 34 to 36 ms apart, paint laid in
//! place at up to 3.6M work a millisecond and a stroke's textures at 5k to 42k, a driver whose
//! queue blocks), modelled (see the GPU crate's `slow_model`) and drawn on by the render loop, the
//! strokes of that log one after another on one canvas. Each stroke's own line (as the log has it)
//! is printed with the frames' longest hold of the canvas and what the renders after the lift laid,
//! to fit the model to the log and to find what keeps a stroke from catching up.
//!
//! Run alone: `cargo test -p procraft-core --lib a_weak_tablet_s_strokes_measured -- --ignored
//! --nocapture --test-threads=1`. From the environment: `WEAK_GPU_MODELS`
//! (`name:in place a ms:dry a ms:a frame's own ms:pixels a ms through a rule's passes (0: free):the
//! queue's ms (0: never blocks)[:the whiles its frames take in turn, ms, apart by `/`, in place of the
//! one]`, apart by `;`), `WEAK_GPU_STROKES` (`brush:pixels across`, apart by commas), `WEAK_GPU_SPAN`
//! (the stroke's length, of the canvas's width), `WEAK_GPU_RULE` (`keep-up-off`, `dry-unpaced`,
//! `pieces-unproven`: one of the pacing's rules off, to tell which holds a share where it is).
//!
//! The models: the log's frames of dual wet brushes held the canvas some 240 ms whether they laid
//! 1.2M or 32.9M work in the stroke's textures, and came 100 to 340 ms apart: a frame's own while
//! of 200 ms (`own200`), or one swinging between 100 and 330 (`swing`), beside work the GPU gets
//! through at 1M a millisecond, or (`-dry40k`) at the 40k the log's lines say it was seen at; and
//! light pens' 35 ms (`own35`).

// (the helpers too are the test's)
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
const SAMPLES: usize = 240;
/// The fixed least shares a frame laid (in place, in the stroke's textures), work.
const FIXED: (f64, f64) = ((64u64 << 20) as f64, (16u64 << 20) as f64);

fn models() -> Vec<(String, SlowModel, Vec<f64>)> {
    let given = std::env::var("WEAK_GPU_MODELS").unwrap_or_else(|_| {
        "own35:3e6:40e3:35:0:33;own200:3e6:1e6:200:0:33;own200-dry40k:3e6:40e3:200:0:33;\
         swing:3e6:1e6:200:0:33:110/240/100/330/120/220/100/140;\
         swing-dry40k:3e6:40e3:200:0:33:110/240/100/330/120/220/100/140"
            .into()
    });
    given
        .split(';')
        .filter_map(|m| {
            let v: Vec<&str> = m.split(':').collect();
            let n = |i: usize| v.get(i).and_then(|x| x.trim().parse::<f64>().ok());
            let (pass, queue) = (n(4)?, n(5)?);
            let model = SlowModel {
                in_place_rate: n(1)?,
                dry_rate: n(2)?,
                render_ms: n(3)?,
                pass_rate: if pass > 0.0 { pass } else { f64::INFINITY },
                queue_ms: (queue > 0.0).then_some(queue),
            };
            let own = v.get(6).map(|o| o.split('/').filter_map(|x| x.trim().parse().ok()).collect());
            Some((v.first()?.trim().to_owned(), model, own.unwrap_or_default()))
        })
        .collect()
}

fn strokes() -> Vec<(String, f32)> {
    let given = std::env::var("WEAK_GPU_STROKES").unwrap_or_else(|_| "Arame:235,Lundy:12,Daphne:121,Dunlin:9.8".into());
    given
        .split(',')
        .filter_map(|s| {
            let (name, across) = s.split_once(':')?;
            Some((name.trim().to_owned(), across.trim().parse().ok()?))
        })
        .collect()
}

fn choose(s: &CanvasSession, brush: &str, across: f32) {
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

/// What a render's share of a stroke's textures' stamps went by, said short.
fn said(s: &procraft_gpu::ShareSaid) -> String {
    let m = |w: u64| if w == u64::MAX { "all".to_owned() } else { format!("{:.2}M", w as f64 / 1e6) };
    format!(
        "share {} (least {}, kept up {}, kept beside {}; waiting {}, left {}; rate {:.0}k, beside {:.0}k{}; {} seen, \
         newest {} in {:.0} ms)",
        m(s.most),
        m(s.least),
        m(s.kept_up),
        m(s.kept_beside),
        m(s.queued),
        m(s.held),
        s.rate.unwrap_or(0.0) / 1e3,
        s.beside / 1e3,
        if s.unproven { ", another brush's" } else { "" },
        s.seen,
        m(s.newest.0),
        s.newest.1
    )
}

/// The frames and the while after the lift (ms) a stroke of `work` (in place, in its textures)
/// drawn in `pen_ms` takes on a GPU of `rates` (work a millisecond) whose frames take `own` ms
/// beside their work, each frame laying what has come, 64M in place and 16M in the stroke's
/// textures at most: the fixed least shares a frame laid however slow the GPU seemed.
fn by_fixed_shares(own: f64, rates: (f64, f64), work: (f64, f64), pen_ms: f64) -> (u32, f64) {
    let (mut at, mut laid, mut frames) = (0.0f64, (0.0f64, 0.0f64), 0u32);
    while laid.0 < work.0 || laid.1 < work.1 {
        let come = (at / pen_ms).min(1.0);
        let now = ((work.0 * come - laid.0).min(FIXED.0), (work.1 * come - laid.1).min(FIXED.1));
        at += own.max(1.0) + now.0 / rates.0 + now.1 / rates.1;
        laid = (laid.0 + now.0, laid.1 + now.1);
        frames += u32::from(at > pen_ms);
    }
    (frames, (at - pen_ms).max(0.0))
}

/// The strokes drawn one after another on a canvas whose GPU is modelled as `model` (its frames'
/// own whiles `own` in turn, if any), each printed.
fn measure(name: &str, model: SlowModel, own: &[f64]) {
    let Ok(gpu) = Gpu::headless() else { return };
    let s = CanvasSession::new(CANVAS.0, CANVAS.1);
    {
        let mut st = s.shared.lock();
        st.window_size = SCREEN;
        st.view = Some(View::fit(CANVAS, SCREEN));
        st.gpu = Some(gpu.clone());
        st.ensure_canvas();
        let canvas = st.canvas.as_mut().expect("a canvas");
        canvas.pace_as_on_gl(true);
        match std::env::var("WEAK_GPU_RULE").as_deref() {
            Ok("keep-up-off") => canvas.keep_up_proven(false),
            Ok("dry-unpaced") => canvas.set_dry_paced(false, None),
            Ok("pieces-unproven") => canvas.set_pieces_proven(false),
            _ => {}
        }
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
    crate::tests::settled(&s);
    let span = std::env::var("WEAK_GPU_SPAN").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.5);
    let to_screen = s.shared.lock().view.unwrap().to_screen();
    for (i, (brush, across)) in strokes().into_iter().enumerate() {
        procraft_gpu::model_slow(&gpu.device, None);
        choose(&s, &brush, across);
        crate::tests::settled(&s);
        procraft_gpu::model_slow_by_piece(&gpu.device, model);
        procraft_gpu::model_own_whiles(&gpu.device, own);
        let _ =
            (crate::frame_loop::holds::take(), procraft_gpu::take_most_behind(&gpu.device), gpu.take_flight_notes());
        let before = s.activity();
        let (w, h) = (CANVAS.0 as f32, CANVAS.1 as f32);
        let sample = |k: usize| {
            let t = k as f32 / SAMPLES as f32;
            let p =
                to_screen.apply(Vec2::new(w * (0.2 + span * t), h * (0.15 + 0.12 * i as f32 + 0.03 * (t * 6.0).sin())));
            PenSample {
                x: p.x,
                y: p.y,
                pressure: 0.7,
                tilt: 0.0,
                orientation: 0.0,
                time_ms: 50_000.0 + 20_000.0 * i as f64 + k as f64 * 1000.0 / PEN_HZ,
                roll: 0.0,
            }
        };
        let began = Instant::now();
        drop(s.touch_down(1, PointerKind::Stylus, vec![sample(0)]));
        for k in 1..SAMPLES {
            let due = began + Duration::from_secs_f64(k as f64 / PEN_HZ);
            if let Some(wait) = due.checked_duration_since(Instant::now()) {
                std::thread::sleep(wait);
            }
            drop(s.touch_move(1, vec![sample(k)]));
            if s.kept_input_due().is_some() {
                drop(s.touch_tick(sample(k).time_ms + 1.0));
            }
        }
        drop(s.touch_up(1, vec![sample(SAMPLES)]));
        for k in 0..2000 {
            if s.kept_input_due().is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(4));
            drop(s.touch_tick(sample(SAMPLES).time_ms + 4.0 * f64::from(k + 1)));
        }
        let lifted = Instant::now();
        // what each render after the lift laid, as the log's line of a held frame says it
        let mut notes: Vec<(f64, procraft_gpu::RenderNote, procraft_gpu::ShareSaid)> = Vec::new();
        let deadline = lifted + Duration::from_secs(40);
        while Instant::now() < deadline {
            let now = s.shared.lock().canvas.as_deref().map(|c| (c.last_render(), c.dry_share_said()));
            let (note, went_by) = now.unwrap_or_default();
            if notes.last().is_none_or(|(_, last, by)| (*last, *by) != (note, went_by)) {
                notes.push((lifted.elapsed().as_secs_f64() * 1e3, note, went_by));
            }
            if !laying(&s) && (gpu.is_lost() || gpu.idle()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        let after_ms = lifted.elapsed().as_secs_f64() * 1e3;
        let (in_flight, waits, longest_wait, waited) = gpu.take_flight_notes();
        std::thread::sleep(Duration::from_millis(300));
        let after = s.activity().since(&before);
        let ((hold, hold_waited, holds, _, work), longest) = crate::frame_loop::holds::take();
        let ms = |d: Duration| d.as_secs_f64() * 1e3;
        let told = std::mem::take(&mut *lines.lock().unwrap_or_else(PoisonError::into_inner));
        println!(
            "[{name}] \"{brush}\" {across} px: all laid {after_ms:.0} ms after the lift; {} frames in all",
            after.frames
        );
        println!(
            "[{name}]   in flight at most {in_flight} (the wait begins past 32), {waits} submits waited, \
             longest {longest_wait:.1} ms, {waited:.1} ms in all"
        );
        println!(
            "[{name}]   longest hold {:.0} ms ({:.0} ms of it waiting for the GPU), holds together {:.0} ms, spent {longest}",
            ms(hold),
            ms(hold_waited),
            ms(holds)
        );
        println!(
            "[{name}]   laid {:.1}M in place, {:.1}M in the stroke's textures",
            work.0 as f64 / 1e6,
            work.1 as f64 / 1e6
        );
        let behind = procraft_gpu::take_most_behind(&gpu.device);
        let own_ms = if own.is_empty() { model.render_ms } else { own.iter().sum::<f64>() / own.len() as f64 };
        let rates = (model.in_place_rate, model.dry_rate);
        let pen_ms = SAMPLES as f64 * 1000.0 / PEN_HZ;
        let (fixed_frames, fixed_ms) = by_fixed_shares(own_ms, rates, (work.0 as f64, work.1 as f64), pen_ms);
        let alone = (work.0 as f64 / rates.0 + work.1 as f64 / rates.1 - pen_ms).max(0.0);
        println!(
            "[{name}]   the GPU at most {behind:.0} ms behind as work was sent; by the fixed least shares {fixed_frames} \
             frames and {fixed_ms:.0} ms after the lift; at the GPU's own speed {alone:.0} ms"
        );
        let shares: Vec<String> = notes.iter().map(|(_, note, _)| format!("{:.1}", note.dry as f64 / 1e6)).collect();
        println!("[{name}]   laid in the stroke's textures a render after the lift, M: {}", shares.join(" "));
        for line in told {
            println!("[{name}]   line: {line}");
        }
        println!("[{name}]   {} renders' notes after the lift:", notes.len());
        let n = notes.len();
        for (k, (at, note, by)) in notes.iter().enumerate() {
            if k < 10 || k + 3 > n {
                println!("[{name}]     {at:.0} ms: {note}; {}", said(by));
            }
        }
    }
    procraft_gpu::model_slow(&gpu.device, None);
    {
        let mut st = s.shared.lock();
        st.stop = true;
        s.shared.wake.notify_all();
    }
    render.join().unwrap();
    println!("[{name}] GPU validation errors: {}", gpu.errors());
}

#[test]
#[ignore = "a measurement on a modelled tablet: run alone with --ignored --nocapture"]
fn a_weak_tablet_s_strokes_measured() {
    for (name, model, own) in models() {
        let name = std::env::var("WEAK_GPU_RULE").map_or(name.clone(), |rule| format!("{name} {rule}"));
        println!("[{name}] {model:?}, a frame's own whiles {own:?}");
        measure(&name, model, &own);
    }
}
