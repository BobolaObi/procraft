//! A shape snapped from a stroke of a heavy brush (the stock Dunlin: wet paint laid in place, with
//! a second) and dragged on by the finger that drew it, on a phone's screen-sized canvas at 100%, as
//! a Galaxy A36 user drew (Discord, 12-18). Its drag is shown from a smaller canvas (see
//! `quickshape/provisional.rs`), here as big as the canvas (a canvas pixel a screen pixel): made by
//! the frame showing the drag's first move, with the textures it is shown by, that frame held the
//! phone's canvas 73 to 127 ms with no stamps laid (the GPU waited on for 0 to 7 of them), at every
//! shape snapped, and the shape stood still as the finger set off with it. Its memory comes from the
//! system, which clears every page of it first: the same phone made a canvas its size with no layers
//! (49 MB on the GPU) in 59 ms. Now it is made once, ahead, with the canvas let go, and kept.

// (the helpers too are the test's)
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use procraft_engine::profile::Profile;
use procraft_engine::view::View;
use procraft_gpu::{Gpu, wgpu};

use crate::{CanvasSession, PenSample, PointerKind, TouchCommand};

/// The phone's screen, pixels (a Galaxy A36's), and the canvas made its size.
const PHONE: (u32, u32) = (1080, 2340);

/// What new texture memory costs that phone (an Adreno 710, the battery saver on), ms a MB: its log's
/// canvas of 1080×2340 with no layers, 49 MB on the GPU, made in 59 ms.
const MS_PER_MB: f64 = 59.0 / 49.0;

/// A frame's own time with the brush on that phone, ms (its log's Dunlin strokes: 4 to 5 ms a frame).
const FRAME_MS: f64 = 4.5;

/// The most a frame from the snap through the drag may hold the canvas there, modelled, ms.
const HOLD_MOST_MS: f64 = 25.0;

/// A frame's hold of the canvas on the phone, modelled: its own time and the memory of every texture
/// it made. (More than it takes where as much was let go of just before: an ordinary stroke of the
/// brush makes some 30 MB here as it begins, and the phone's frames took 4 to 8 ms over those.)
fn modelled_ms(bytes: u64) -> f64 {
    FRAME_MS + mb(bytes) * MS_PER_MB
}

fn mb(bytes: u64) -> f64 {
    bytes as f64 / f64::from(1 << 20)
}

fn touch(x: f32, y: f32, time_ms: f64) -> Vec<PenSample> {
    vec![PenSample { x, y, pressure: 1.0, tilt: 0.0, orientation: 0.0, time_ms, roll: 0.0 }]
}

/// A session on a headless GPU with the phone's screen and a canvas its size, fitted (100%), the
/// stock Dunlin chosen at about the size drawn with (7 px); or none without a GPU.
fn phone_session() -> Option<(Arc<CanvasSession>, Gpu)> {
    let gpu = match Gpu::headless() {
        Ok(gpu) => gpu,
        Err(e) => {
            eprintln!("skipped: {e}");
            return None;
        }
    };
    let s = CanvasSession::new(PHONE.0, PHONE.1);
    {
        let mut st = s.shared.lock();
        st.window_size = PHONE;
        st.view = Some(View::fit(PHONE, PHONE));
        st.gpu = Some(gpu.clone());
        st.ensure_canvas();
    }
    s.set_display_scale(2.8);
    let library = s.brush_library();
    let (set, at) = library
        .iter()
        .enumerate()
        .find_map(|(i, set)| set.brushes.iter().position(|b| b.name == "Dunlin").map(|j| (i as u32, j as u32)))
        .expect("no Dunlin in the library");
    assert!(s.select_brush(set, at));
    let brush = s.shared.lock().brush(crate::ToolKind::Paint).clone();
    assert!(brush.secondary.is_some(), "Dunlin is a dual brush");
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        if brush.diameter(mid) < 7.0 { lo = mid } else { hi = mid }
    }
    s.set_brush_size(hi);
    s.set_color(0.2, 0.3, 0.7);
    Some((s, gpu))
}

/// What one frame did: its new textures' bytes, how long it held the canvas here (ms), whether it
/// showed the shape from a smaller canvas, and its new textures of a MB or more, by label.
#[derive(Clone, Debug)]
struct Frame {
    bytes: u64,
    hold_ms: f64,
    aside: bool,
    made: Vec<(String, u64)>,
}

/// Frames drawn into a window as the render thread draws them: each, and then (`ahead`) what the
/// render thread does once it is shown, the canvas let go (see `frame_loop::draw_loop`), the new
/// textures' bytes and time that took summed in `ahead_made`.
struct Window {
    view: wgpu::TextureView,
    started: Instant,
    ahead: bool,
    ahead_made: std::cell::Cell<(u64, f64)>,
}

impl Window {
    fn new(gpu: &Gpu, ahead: bool) -> Window {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("phone window"),
            size: wgpu::Extent3d { width: PHONE.0, height: PHONE.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        Window { view, started: Instant::now(), ahead, ahead_made: std::cell::Cell::new((0, 0.0)) }
    }

    fn frame(&self, s: &CanvasSession, gpu: &Gpu) -> Frame {
        let bytes = gpu.texture_bytes_made();
        gpu.note_textures(true);
        let t = Instant::now();
        let mut st = s.shared.lock();
        s.shared.take_queued_input(&mut st);
        st.draw_frame(&self.view, wgpu::TextureFormat::Rgba8Unorm, PHONE, Profile::Srgb, self.started);
        let hold_ms = t.elapsed().as_secs_f64() * 1e3;
        let aside = st.canvas.as_ref().is_some_and(|c| c.shows_provisional());
        drop(st);
        let made = gpu.note_textures(false).into_iter().filter(|(_, b)| *b >= 1 << 20).collect();
        let frame = Frame { bytes: gpu.texture_bytes_made() - bytes, hold_ms, aside, made };
        gpu.wait().unwrap();
        if self.ahead {
            let (bytes, t) = (gpu.texture_bytes_made(), Instant::now());
            s.shared.ready_aside();
            let (b, ms) = self.ahead_made.get();
            self.ahead_made.set((b + gpu.texture_bytes_made() - bytes, ms + t.elapsed().as_secs_f64() * 1e3));
            gpu.wait().unwrap();
        }
        frame
    }

    /// Frames until the canvas has laid all it was given.
    fn settle(&self, s: &CanvasSession, gpu: &Gpu) {
        for _ in 0..300 {
            self.frame(s, gpu);
            let st = s.shared.lock();
            let busy = st.needs_frame
                || st.shape.as_ref().is_some_and(|e| e.moves_behind() > 0)
                || st.canvas.as_ref().is_some_and(|c| c.lays_over_frames() || c.relaying() || c.catching_up());
            if !busy {
                return;
            }
        }
    }
}

/// A loop drawn by a finger round (`cx`, `cy`) and held still till it snaps, then dragged on, a move
/// a frame, and let go: the frames from the snap's on (the snap's first, then one a move).
fn snap_and_drag(s: &CanvasSession, gpu: &Gpu, window: &Window, t: &mut f64, (cx, cy): (f32, f32)) -> Vec<Frame> {
    let (rx, ry) = (260.0f32, 190.0f32);
    let at = |a: f32| (cx + rx * a.cos(), cy + ry * a.sin());
    let (x, y) = at(0.0);
    s.touch_down(1, PointerKind::Finger, touch(x, y, *t));
    for k in 1..=90 {
        *t += 8.0;
        let (x, y) = at(k as f32 / 90.0 * std::f32::consts::TAU * 1.02);
        s.touch_move(1, touch(x, y, *t));
        if k % 2 == 0 {
            window.frame(s, gpu);
        }
    }
    let end = at(std::f32::consts::TAU * 1.02);
    for _ in 0..10 {
        *t += 8.0;
        s.touch_move(1, touch(end.0, end.1, *t));
    }
    window.frame(s, gpu);
    *t += 700.0;
    assert!(s.touch_tick(*t).contains(&TouchCommand::ShapeSnapped), "the loop snapped");
    let mut frames = vec![window.frame(s, gpu)];
    // dragged on, a move a frame (the shape turning and growing with the finger)
    for k in 1..=12 {
        *t += 16.0;
        s.touch_move(1, touch(end.0 + 4.0 * k as f32, end.1 + 3.0 * k as f32, *t));
        frames.push(window.frame(s, gpu));
    }
    *t += 16.0;
    s.touch_up(1, touch(end.0 + 48.0, end.1 + 36.0, *t));
    window.settle(s, gpu);
    s.quickshape_done();
    window.settle(s, gpu);
    frames
}

/// An ordinary stroke of the brush: a finger's wave across the canvas.
fn a_stroke(s: &CanvasSession, gpu: &Gpu, window: &Window, t: &mut f64) {
    s.touch_down(1, PointerKind::Finger, touch(200.0, 300.0, *t));
    for k in 1..=60 {
        *t += 8.0;
        s.touch_move(1, touch(200.0 + 10.0 * k as f32, 300.0 + 80.0 * (k as f32 * 0.3).sin(), *t));
        if k % 2 == 0 {
            window.frame(s, gpu);
        }
    }
    *t += 8.0;
    s.touch_up(1, touch(800.0, 300.0, *t));
    window.settle(s, gpu);
    *t += 1000.0;
}

/// What [`two_shapes`] saw: each shape's frames, and the new textures made once frames were shown
/// (bytes, ms on the PC) as it snapped.
type TwoShapes = (Vec<Vec<Frame>>, Vec<(u64, f64)>);

/// An ordinary stroke of Dunlin (what the canvas keeps for every stroke made by it), then two shapes
/// of it snapped and dragged one after the other on the phone's canvas, with the render thread's work
/// once each frame is shown (`ahead`).
fn two_shapes(ahead: bool) -> Option<TwoShapes> {
    let (s, gpu) = phone_session()?;
    let window = Window::new(&gpu, ahead);
    window.settle(&s, &gpu);
    let mut t = 0.0;
    a_stroke(&s, &gpu, &window, &mut t);
    let (mut shapes, mut made) = (Vec::new(), Vec::new());
    for centre in [(540.0, 700.0), (540.0, 1600.0)] {
        window.ahead_made.set((0, 0.0));
        shapes.push(snap_and_drag(&s, &gpu, &window, &mut t, centre));
        made.push(window.ahead_made.get());
        t += 1000.0;
    }
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
    Some((shapes, made))
}

/// Every frame from a heavy shape's snap through its drag holds the phone's canvas no longer than
/// 25 ms, modelled (its own 4.5 ms, and the memory of every texture it makes at the phone's 1.2 ms a
/// MB): what the drag is shown from (a canvas as big as this one, k being one, the textures it is
/// shown by, and what a stroke on it works in) is made ahead, once the snap is shown, with the canvas
/// let go, and kept for the next shape, which makes none of it again. The drag is still shown from
/// it. Before, the frame showing the first move made it all, at every shape (142 MB).
#[test]
fn a_heavy_shapes_drag_begins_without_a_frame_making_its_canvas() {
    let Some((shapes, made)) = two_shapes(true) else { return };
    for (n, (frames, &(ahead_bytes, ahead_ms))) in shapes.iter().zip(&made).enumerate() {
        let worst = frames.iter().map(|f| f.bytes).max().unwrap_or(0);
        let held = frames.iter().map(|f| f.hold_ms).fold(0.0, f64::max);
        println!(
            "shape {}: a frame from the snap through the drag made {:.1} MB of textures at most (modelled on the \
             phone {:.0} ms held, the bound {HOLD_MOST_MS:.0}); held {held:.1} ms here at most; {} of {} shown from \
             the smaller canvas; made ahead with the canvas let go: {:.1} MB ({ahead_ms:.0} ms here)",
            n + 1,
            mb(worst),
            modelled_ms(worst),
            frames.iter().filter(|f| f.aside).count(),
            frames.len(),
            mb(ahead_bytes),
        );
        for (i, f) in frames.iter().enumerate() {
            let ms = modelled_ms(f.bytes);
            assert!(
                ms <= HOLD_MOST_MS,
                "shape {}, frame {i}: {:.1} MB made ({:?}), {ms:.0} ms held on the phone",
                n + 1,
                mb(f.bytes),
                f.made
            );
        }
        assert!(frames.iter().skip(1).all(|f| f.aside), "shape {}: the drag not shown from the smaller canvas", n + 1);
    }
    // the first shape's made ahead, the second's kept
    assert!(made[0].0 > 16 << 20, "made ahead for the first: {:.1} MB", mb(made[0].0));
    assert_eq!(made[1].0, 0, "made ahead again for the second: {:.1} MB", mb(made[1].0));
}

/// The smaller canvas made ahead and kept from one heavy shape's drag, and what its strokes worked in
/// (wet paint's textures, the marks to go back to), shows the next as a fresh one does: two shapes
/// dragged one after the other, the second over the first, against the same with nothing made ahead
/// and everything kept let go between them (made as each drag begins, as before); the layers kept
/// are the same byte for byte, as are those shown by the first and last frames of the second's drag.
#[test]
fn a_kept_aside_shows_and_keeps_the_next_shape_as_a_fresh_one() {
    let run = |let_go: bool| -> Option<([Vec<u8>; 2], Vec<u8>)> {
        let (s, gpu) = phone_session()?;
        let window = Window::new(&gpu, !let_go);
        window.settle(&s, &gpu);
        let mut t = 0.0;
        snap_and_drag(&s, &gpu, &window, &mut t, (540.0, 700.0));
        if let_go {
            s.shared.lock().trim_memory_now();
            assert!(s.shared.lock().shape_aside.is_none(), "let go of");
        } else {
            assert!(s.shared.lock().shape_aside.is_some(), "kept");
        }
        t += 1000.0;
        // the second snapped and dragged, the layer read as its drag's last frame shows it
        // (over the first, where what the first left in what is kept would show)
        let (cx, cy) = (600.0f32, 790.0f32);
        let end =
            (cx + 260.0 * (std::f32::consts::TAU * 1.02).cos(), cy + 190.0 * (std::f32::consts::TAU * 1.02).sin());
        s.touch_down(1, PointerKind::Finger, touch(cx + 260.0, cy, t));
        for k in 1..=90 {
            t += 8.0;
            let a = k as f32 / 90.0 * std::f32::consts::TAU * 1.02;
            s.touch_move(1, touch(cx + 260.0 * a.cos(), cy + 190.0 * a.sin(), t));
            if k % 2 == 0 {
                window.frame(&s, &gpu);
            }
        }
        for _ in 0..10 {
            t += 8.0;
            s.touch_move(1, touch(end.0, end.1, t));
        }
        window.frame(&s, &gpu);
        t += 700.0;
        assert!(s.touch_tick(t).contains(&TouchCommand::ShapeSnapped));
        window.frame(&s, &gpu);
        let layer = procraft_engine::document::LayerId(s.layers().iter().find(|l| l.current)?.id);
        let mut shown = [Vec::new(), Vec::new()];
        for k in 1..=8 {
            t += 16.0;
            s.touch_move(1, touch(end.0 + 5.0 * k as f32, end.1 + 2.0 * k as f32, t));
            window.frame(&s, &gpu);
            // (the first, which takes up what was kept; those after lay the stroke again from scratch)
            if k == 1 || k == 8 {
                let mut st = s.shared.lock();
                assert!(st.canvas.as_ref()?.shows_provisional(), "shown from the smaller canvas");
                shown[usize::from(k == 8)] = st.canvas.as_mut()?.read_layer(&gpu, layer).ok()?;
            }
        }
        t += 16.0;
        s.touch_up(1, touch(end.0 + 40.0, end.1 + 16.0, t));
        window.settle(&s, &gpu);
        s.quickshape_done();
        window.settle(&s, &gpu);
        assert_eq!(gpu.errors(), 0, "GPU validation errors");
        Some((shown, s.shared.lock().layer_pixels(layer)?))
    };
    let (Some(kept), Some(fresh)) = (run(false), run(true)) else { return };
    let differ = |a: &[u8], b: &[u8]| a.chunks(4).zip(b.chunks(4)).filter(|(a, b)| a != b).count();
    let shown = [0, 1].map(|i| differ(&kept.0[i], &fresh.0[i]));
    let laid = differ(&kept.1, &fresh.1);
    let painted = kept.1.chunks(4).filter(|p| p[3] > 0).count();
    println!(
        "the second shape, its smaller canvas kept against made afresh: {shown:?} pixels shown \
         otherwise in its drag's first and last frames, {laid} kept otherwise ({painted} painted)"
    );
    assert!(painted > 1000, "painted {painted} pixels");
    assert_eq!(shown, [0, 0], "shown otherwise from the kept canvas");
    assert_eq!(laid, 0, "kept otherwise");
}

/// The render thread makes a heavy shape's smaller canvas once the frame showing its snap is shown,
/// the finger still held where it snapped: before its drag begins, with no frame of its own.
#[test]
fn the_render_loop_makes_a_heavy_shapes_canvas_once_its_snap_is_shown() {
    let Some((s, gpu)) = phone_session() else { return };
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("window"),
        size: wgpu::Extent3d { width: PHONE.0, height: PHONE.1, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let mut window = crate::slow_gpu_hold_tests::SlowScreen::new(texture, gpu.clone(), false);
    {
        let mut st = s.shared.lock();
        st.reconfigure = true;
        st.needs_frame = true;
    }
    let shared = Arc::clone(&s.shared);
    let render = std::thread::Builder::new()
        .name("render".into())
        .spawn(move || {
            crate::frame_loop::draw_loop(&shared, &mut window, || {});
        })
        .unwrap();
    crate::tests::settled(&s);
    let (cx, cy, rx, ry) = (540.0f32, 1100.0f32, 260.0f32, 190.0f32);
    let mut t = 0.0;
    s.touch_down(1, PointerKind::Finger, touch(cx + rx, cy, t));
    for k in 1..=90 {
        t += 8.0;
        let a = k as f32 / 90.0 * std::f32::consts::TAU * 1.02;
        s.touch_move(1, touch(cx + rx * a.cos(), cy + ry * a.sin(), t));
        std::thread::sleep(Duration::from_millis(2));
    }
    crate::tests::settled(&s);
    assert!(s.shared.lock().shape_aside.is_none(), "made before a shape snapped");
    t += 700.0;
    assert!(s.touch_tick(t).contains(&TouchCommand::ShapeSnapped), "the loop snapped");
    let began = Instant::now();
    let ready = loop {
        let ready = {
            let st = s.shared.lock();
            st.shape_aside.is_some() && st.canvas.as_ref().is_some_and(|c| c.has_provisional_room(PHONE))
        };
        if ready || began.elapsed() > Duration::from_secs(20) {
            break ready;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    println!("the smaller canvas made ahead {:.0} ms after the snap", began.elapsed().as_secs_f64() * 1e3);
    {
        let mut st = s.shared.lock();
        st.stop = true;
        s.shared.wake.notify_all();
    }
    render.join().unwrap();
    assert!(ready, "the render loop made no smaller canvas ahead of the drag");
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
}
