//! The interface and the touches on a GPU as slow as a budget tablet's (modelled: see the GPU
//! crate's `slow_model`): a heavy brush's stroke drawn by the render loop as on a tablet, the
//! touches handed over by the app's thread as they come, and the interface reading the canvas as
//! it lays itself out and its Layers panel reads thumbnails. What matters is how long each waited
//! for the canvas: a frame holding it while it waited for the GPU to get through the frames before
//! (2 to 5 s on a tablet's Mali on OpenGL ES) froze the interface. Frames now wait for the GPU with
//! the canvas let go, and reads and saves beside them likewise.

// (the helpers too are the test's)
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use procraft_engine::view::View;
use procraft_gpu::{Gpu, SlowModel, wgpu};

use crate::frame_loop::{Acquired, Screen};
use crate::{CanvasSession, PenSample, PointerKind};

/// The window the render loop draws into, an offscreen texture; whether its frames wait for the
/// GPU to get through the ones before (`coalesce`), as the tablets' window does, and how (see
/// `InFlight`: one at a time, or two after a frame of light work, as on OpenGL ES); and the processor's
/// while each frame takes before it sends its work, ms (an OpenGL ES driver's own, as it turns a
/// frame's commands into its GPU's).
pub(crate) struct SlowScreen {
    texture: wgpu::Texture,
    gpu: Gpu,
    coalesce: bool,
    in_flight: crate::frame_loop::InFlight<procraft_gpu::Sent>,
    cpu_ms: u64,
}

impl SlowScreen {
    /// A window as the tablets' on OpenGL ES (frames two at a time after a frame of light work).
    pub(crate) fn new(texture: wgpu::Texture, gpu: Gpu, coalesce: bool) -> SlowScreen {
        SlowScreen { texture, gpu, coalesce, in_flight: crate::frame_loop::InFlight::new(true), cpu_ms: 0 }
    }
}

impl Screen for SlowScreen {
    type Image = wgpu::Texture;

    fn configure(
        &mut self,
        _gpu: &Gpu,
        _size: (u32, u32),
        _wide: bool,
    ) -> Option<(wgpu::TextureFormat, procraft_engine::profile::Profile)> {
        Some((wgpu::TextureFormat::Rgba8Unorm, procraft_engine::profile::Profile::Srgb))
    }

    fn acquire(&mut self) -> Acquired<wgpu::Texture> {
        std::thread::sleep(Duration::from_millis(self.cpu_ms));
        Acquired::Ready(self.texture.clone())
    }

    fn view(&self, image: &wgpu::Texture) -> wgpu::TextureView {
        image.create_view(&Default::default())
    }

    fn present(&mut self, _image: wgpu::Texture) {
        self.in_flight.shown(self.gpu.sent());
    }

    fn laid(&mut self, load: crate::frame_loop::Load) {
        self.in_flight.laid(load);
    }

    fn gpu_idle(&mut self) -> bool {
        self.gpu.idle()
    }

    fn behind(&mut self) -> bool {
        let gpu = &self.gpu;
        self.coalesce && self.in_flight.behind(|s| gpu.finished(s))
    }
}

/// How long the touches and the interface waited for the canvas, at most, ms, and what held it as
/// each's longest wait ended (see `held::longest_wait_behind`); and the longest any call of theirs
/// took, ms.
#[derive(Debug, Default)]
struct Waits {
    touch_wait: f64,
    touch_behind: String,
    touch_call: f64,
    interface_wait: f64,
    interface_behind: String,
    interface_call: f64,
    thumbnail_wait: f64,
    thumbnail_behind: String,
    frames: u64,
    coalesced: u64,
    /// When the stroke was all laid, from the lift and from its first sample (the lift comes late
    /// where the app's thread waited for the canvas meanwhile), ms.
    laid_after_ms: f64,
    laid_ms: f64,
    /// The frames' longest hold of the canvas (ms), how much of it was a wait for the GPU, and their
    /// holds together.
    frame_hold: f64,
    frame_hold_waited: f64,
    frame_holds: f64,
    /// The furthest the modelled GPU was behind as work was sent to it, ms (see `take_most_behind`).
    behind: f64,
    /// The work the stroke's tips were last given a render, and their stamps given and laid.
    tips: (u64, (u64, u64)),
    /// The strokes' work the frames' renders laid, all told: paint laid in place, the rest.
    work: (u64, u64),
}

fn longest_wait() -> f64 {
    crate::held::take_longest_wait().map_or(0.0, |(d, _)| d.as_secs_f64() * 1e3)
}

/// A stroke of `brush` across a canvas, a second at 240 samples a second, the render loop
/// drawing it into a window as the GPU, modelled as `model`, gets through it (`coalesce`: frames
/// wait for it with the canvas let go); the interface reading the canvas each 8 ms meanwhile, and
/// its Layers panel's thumbnail every 100 ms on a thread of their own.
fn stroke_on_a_slow_gpu(brush: &str, diameter: f32, model: SlowModel, coalesce: bool) -> Option<Waits> {
    stroke_framed(brush, diameter, model, Framing { coalesce, overlap: true, cpu_ms: 0, hz: 60.0 })
}

/// How [`stroke_framed`]'s window frames: see `SlowScreen` (`overlap`: two frames at a time after
/// a frame of light work), at most `hz` frames a second.
#[derive(Clone, Copy)]
struct Framing {
    coalesce: bool,
    overlap: bool,
    cpu_ms: u64,
    hz: f32,
}

/// [`stroke_on_a_slow_gpu`], the window framing as `framing` says.
fn stroke_framed(brush: &str, diameter: f32, model: SlowModel, framing: Framing) -> Option<Waits> {
    let Framing { coalesce, overlap, cpu_ms, hz } = framing;
    let gpu = Gpu::headless().ok()?;
    let canvas = (2048u32, 1536u32);
    let screen = (2000u32, 1200u32);
    let s = CanvasSession::new(canvas.0, canvas.1);
    {
        let mut st = s.shared.lock();
        st.window_size = screen;
        st.view = Some(View::fit(canvas, screen));
        st.gpu = Some(gpu.clone());
        st.ensure_canvas();
    }
    s.shared.set_touch_mail_on(true);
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
        if b.diameter(mid) < diameter { lo = mid } else { hi = mid }
    }
    s.set_brush_size(hi);
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("window"),
        size: wgpu::Extent3d { width: screen.0, height: screen.1, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let mut window = SlowScreen {
        in_flight: crate::frame_loop::InFlight::new(overlap),
        cpu_ms,
        ..SlowScreen::new(texture, gpu.clone(), coalesce)
    };
    {
        let mut st = s.shared.lock();
        st.reconfigure = true;
        st.needs_frame = true;
        st.frame_spacing = crate::frame::frame_spacing(hz);
    }
    let shared = Arc::clone(&s.shared);
    let render = std::thread::Builder::new()
        .name("render".into())
        .spawn(move || {
            crate::frame_loop::draw_loop(&shared, &mut window, || {});
        })
        .unwrap();
    crate::tests::settled(&s);
    procraft_gpu::model_slow(&gpu.device, Some(model));
    let before = s.activity();
    let _ = crate::frame_loop::holds::take();
    let drawing = Arc::new(AtomicBool::new(true));
    // the interface: what it reads of the canvas each frame as it lays itself out, and the
    // layers' list; its Layers panel's thumbnails on a thread of their own
    let interface = {
        let (s, drawing) = (Arc::clone(&s), Arc::clone(&drawing));
        std::thread::Builder::new()
            .name("interface".into())
            .spawn(move || {
                let _ = longest_wait();
                let mut call = 0.0f64;
                while drawing.load(Ordering::Relaxed) {
                    let t = Instant::now();
                    let _ = s.view_matrix();
                    let _ = s.layers();
                    call = call.max(t.elapsed().as_secs_f64() * 1e3);
                    std::thread::sleep(Duration::from_millis(8));
                }
                (longest_wait(), call, crate::held::longest_wait_behind())
            })
            .unwrap()
    };
    let thumbnails = {
        let (s, drawing) = (Arc::clone(&s), Arc::clone(&drawing));
        std::thread::Builder::new()
            .name("thumbnails".into())
            .spawn(move || {
                let _ = longest_wait();
                let id = s.layers().first().map(|l| l.id).unwrap_or_default();
                while drawing.load(Ordering::Relaxed) {
                    let _ = s.layer_versions();
                    let _ = s.layer_thumbnail(id, 96);
                    std::thread::sleep(Duration::from_millis(100));
                }
                (longest_wait(), crate::held::longest_wait_behind())
            })
            .unwrap()
    };
    // the app's thread: the pen, a sample each 1/240 s, handed over as it comes
    let to_screen = s.shared.lock().view.unwrap().to_screen();
    let (w, h) = (canvas.0 as f32, canvas.1 as f32);
    let sample = |k: usize| {
        let t = k as f32 / 240.0;
        let p = to_screen.apply(procraft_engine::geom::Vec2::new(
            w * (0.15 + 0.7 * (0.5 + 0.5 * (t * 2.3).sin())),
            h * (0.2 + 0.6 * (t / 1.5)),
        ));
        PenSample {
            x: p.x,
            y: p.y,
            pressure: 0.7,
            tilt: 0.0,
            orientation: 0.0,
            time_ms: 50_000.0 + k as f64 * 1000.0 / 240.0,
            roll: 0.0,
        }
    };
    const SAMPLES: usize = 240;
    let _ = longest_wait();
    let mut touch_call = 0.0f64;
    let began = Instant::now();
    let mut timed = |f: &mut dyn FnMut()| {
        let t = Instant::now();
        f();
        touch_call = touch_call.max(t.elapsed().as_secs_f64() * 1e3);
    };
    timed(&mut || drop(s.touch_down(1, PointerKind::Stylus, vec![sample(0)])));
    for k in 1..SAMPLES {
        let due = began + Duration::from_secs_f64(k as f64 / 240.0);
        if let Some(wait) = due.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
        timed(&mut || drop(s.touch_move(1, vec![sample(k)])));
        if let Some(due) = s.kept_input_due() {
            let _ = due;
            timed(&mut || drop(s.touch_tick(sample(k).time_ms + 1.0)));
        }
    }
    timed(&mut || drop(s.touch_up(1, vec![sample(SAMPLES)])));
    // the kept input taken, as the app's ticks would
    for k in 0..2000 {
        if s.kept_input_due().is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(4));
        timed(&mut || drop(s.touch_tick(sample(SAMPLES).time_ms + 4.0 * f64::from(k + 1))));
    }
    let lifted = Instant::now();
    let (touch_wait, touch_behind) = (longest_wait(), crate::held::longest_wait_behind());
    // until the stroke is all laid (the frames drawn as the GPU gets through them)
    let deadline = Instant::now() + Duration::from_secs(60);
    while Instant::now() < deadline {
        let laying = {
            let st = s.shared.lock();
            st.needs_frame || st.canvas.as_deref().is_some_and(|c| c.lays_over_frames() || c.catching_up())
        };
        if !laying && (gpu.is_lost() || gpu.idle()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let laid_after_ms = lifted.elapsed().as_secs_f64() * 1e3;
    let laid_ms = began.elapsed().as_secs_f64() * 1e3;
    drawing.store(false, Ordering::Relaxed);
    let (interface_wait, interface_call, interface_behind) = interface.join().unwrap();
    let (thumbnail_wait, thumbnail_behind) = thumbnails.join().unwrap();
    let after = s.activity().since(&before);
    let ((hold, hold_waited, holds, _, work), longest) = crate::frame_loop::holds::take();
    println!("the longest frame ({:.0} ms) spent {longest}", hold.as_secs_f64() * 1e3);
    let tips = s.shared.lock().canvas.as_ref().map(|c| c.tip_work()).unwrap_or_default();
    let ms = |d: Duration| d.as_secs_f64() * 1e3;
    let behind = procraft_gpu::take_most_behind(&gpu.device);
    procraft_gpu::model_slow(&gpu.device, None);
    {
        let mut st = s.shared.lock();
        st.stop = true;
        s.shared.wake.notify_all();
    }
    render.join().unwrap();
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
    Some(Waits {
        touch_wait,
        touch_behind,
        touch_call,
        interface_wait,
        interface_behind,
        interface_call,
        thumbnail_wait,
        thumbnail_behind,
        frames: after.frames,
        coalesced: after.coalesced,
        laid_after_ms,
        laid_ms,
        frame_hold: ms(hold),
        frame_hold_waited: ms(hold_waited),
        frame_holds: ms(holds),
        behind,
        tips,
        work,
    })
}

/// A phone's Mali-G52 on OpenGL ES, as its logs had it: a frame's own while (compositing, the screen)
/// beside paint laid in place at 200k work a millisecond and stamps at 20k, its driver holding a
/// call that sends work while what was sent before is more than two refreshes ahead.
fn mali_gl() -> SlowModel {
    SlowModel {
        in_place_rate: 200_000.0,
        dry_rate: 20_000.0,
        render_ms: 40.0,
        pass_rate: f64::INFINITY,
        queue_ms: Some(33.0),
    }
}

/// The interface never freezes because the GPU is slow: on a modelled Mali on OpenGL ES, a wet dual
/// brush's heavy stroke drawn by the render loop, the app's thread (the touches) waits for the
/// canvas no longer than a frame usually holds it, and the interface's reads (the view, the layers,
/// the thumbnails beside the frames) no more than 50 ms; frames wait for the GPU instead, the canvas
/// let go, and take all that came meanwhile; and the stroke is all laid in the end. With frames not
/// waiting (as before), the same stroke kept the canvas for the GPU's backlog: printed beside, for
/// the numbers.
#[test]
fn on_a_slow_gpu_the_interface_and_touches_never_wait_on_its_backlog() {
    let Some(before) = stroke_on_a_slow_gpu("Grey Heron", 90.0, mali_gl(), false) else {
        return eprintln!("skipped: no GPU");
    };
    let Some(now) = stroke_on_a_slow_gpu("Grey Heron", 90.0, mali_gl(), true) else { return };
    println!("frames drawn at once (as before): {before:?}");
    println!("frames waiting for the GPU:       {now:?}");
    assert!(now.coalesced > 0 && now.frames > 0, "no frame waited for the GPU: {now:?}");
    // no frame held the canvas while it waited for the GPU (only its own recording)
    assert!(
        now.frame_hold_waited <= 50.0,
        "a frame held the canvas {:.0} ms waiting for the GPU",
        now.frame_hold_waited
    );
    println!(
        "frames held the canvas {:.0} ms at most ({:.0} in all) before, {:.0} ms ({:.0}) now; the tips {:?} before, {:?} \
         now; their renders laid {:.0}M work in place and {:.0}M the rest before, {:.0}M and {:.0}M now; all laid \
         {:.0} ms after the first sample before, {:.0} ms now; the longest call of the touches {:.0} ms before, {:.0} \
         ms now, of the interface {:.0} ms before, {:.0} ms now",
        before.frame_hold,
        before.frame_holds,
        now.frame_hold,
        now.frame_holds,
        before.tips,
        now.tips,
        before.work.0 as f64 / 1e6,
        before.work.1 as f64 / 1e6,
        now.work.0 as f64 / 1e6,
        now.work.1 as f64 / 1e6,
        before.laid_ms,
        now.laid_ms,
        before.touch_call,
        now.touch_call,
        before.interface_call,
        now.interface_call
    );
    assert!(now.touch_wait <= 50.0, "the touches waited {:.0} ms for the canvas, {}", now.touch_wait, now.touch_behind);
    assert!(
        now.interface_wait <= 50.0,
        "the interface waited {:.0} ms for the canvas, {}",
        now.interface_wait,
        now.interface_behind
    );
    assert!(
        now.thumbnail_wait <= 50.0,
        "the thumbnails waited {:.0} ms for the canvas, {}",
        now.thumbnail_wait,
        now.thumbnail_behind
    );
    assert!(now.laid_after_ms < 60_000.0, "the stroke wasn't all laid: {now:?}");
}

/// A system slow to say what memory the app holds never holds the canvas: the frames look at it
/// each second, and asked while a frame held the canvas, a system that took its time held the
/// canvas as long, the interface waiting on it (a Windows PC with its disk busy took up to 14 s
/// to say the file it was asked for wasn't there). With the system taking 300 ms over each answer
/// and frames drawn by the render loop for three seconds, the interface reading the layers each
/// 4 ms and the thread asking for the frames never wait more than 100 ms for the canvas, while the
/// app's memory is looked at all the same, twice or more.
#[test]
fn a_system_slow_to_tell_the_app_s_memory_never_holds_the_canvas() {
    const ANSWER: Duration = Duration::from_millis(300);
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    let side = 256u32;
    let s = CanvasSession::new(side, side);
    {
        let mut st = s.shared.lock();
        st.window_size = (side, side);
        st.view = Some(View::fit((side, side), (side, side)));
        st.gpu = Some(gpu.clone());
        st.ensure_canvas();
        st.reconfigure = true;
        st.needs_frame = true;
    }
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("window"),
        size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let mut window = SlowScreen::new(texture, gpu.clone(), false);
    let shared = Arc::clone(&s.shared);
    // the render thread, the system slow to answer it: how many times it asked
    let render = std::thread::Builder::new()
        .name("render".into())
        .spawn(move || {
            let _ = crate::log_notes::asking::take_asked();
            crate::log_notes::asking::takes(ANSWER);
            crate::frame_loop::draw_loop(&shared, &mut window, || {});
            crate::log_notes::asking::take_asked()
        })
        .unwrap();
    // (the canvas's first frames, which pay its one-offs with the canvas held, drawn first)
    crate::tests::settled(&s);
    let drawing = Arc::new(AtomicBool::new(true));
    let interface = {
        let (s, drawing) = (Arc::clone(&s), Arc::clone(&drawing));
        std::thread::Builder::new()
            .name("interface".into())
            .spawn(move || {
                let _ = longest_wait();
                while drawing.load(Ordering::Relaxed) {
                    let _ = s.layers();
                    std::thread::sleep(Duration::from_millis(4));
                }
                longest_wait()
            })
            .unwrap()
    };
    // frames asked for, for three seconds
    let _ = longest_wait();
    let until = Instant::now() + Duration::from_secs(3);
    while Instant::now() < until {
        s.shared.lock().needs_frame = true;
        s.shared.wake.notify_all();
        std::thread::sleep(Duration::from_millis(8));
    }
    let asking_wait = longest_wait();
    drawing.store(false, Ordering::Relaxed);
    let interface_wait = interface.join().unwrap();
    s.shared.lock().stop = true;
    s.shared.wake.notify_all();
    let asked = render.join().unwrap();
    println!(
        "the system {ANSWER:?} over each answer, asked {asked} times in three seconds of frames: the interface waited \
         {interface_wait:.1} ms for the canvas at most, the thread asking for frames {asking_wait:.1} ms"
    );
    assert!(asked >= 2, "the app's memory was looked at {asked} times");
    assert!(interface_wait <= 100.0, "the interface waited {interface_wait:.0} ms for the canvas");
    assert!(asking_wait <= 100.0, "the thread asking for frames waited {asking_wait:.0} ms for the canvas");
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
}

/// A read beside the frames whose wait runs out just as the frames have laid all their work, the
/// GPU still at the last of it, waits a little longer for the GPU alone, and sends none of its own
/// work behind the frame's with the canvas held (a driver whose queue is full holds the call that
/// sends it: in the first test above, a thumbnail's read begun as its wait ran out just after the
/// stroke's last frame held the canvas 115 ms, the interface waiting 95 ms). A frame's work 800 ms
/// of a modelled GPU's and the read's wait 500 ms: a layer's thumbnail read just after the frame
/// comes once the GPU is through, and the interface, reading the layers each 4 ms meanwhile, never
/// waits more than 100 ms for the canvas (the read begun as its wait ran out, it waited the rest
/// of the frame's work, some 270 ms).
#[test]
fn a_read_whose_wait_runs_out_as_the_frames_have_laid_all_waits_for_the_gpu() {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    let side = 256u32;
    let s = CanvasSession::new(side, side);
    {
        let mut st = s.shared.lock();
        st.window_size = (side, side);
        st.view = Some(View::fit((side, side), (side, side)));
        st.gpu = Some(gpu.clone());
        st.ensure_canvas();
    }
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("window"),
        size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    // a frame, drawn on a thread of its own as the frames are (the read's is another)
    let frame = || {
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let profile = procraft_engine::profile::Profile::Srgb;
                let mut st = s.shared.lock();
                st.draw_frame(&view, wgpu::TextureFormat::Rgba8Unorm, (side, side), profile, Instant::now());
            });
        });
    };
    // (the canvas's first frame, with its one-offs)
    frame();
    let _ = gpu.wait();
    let id = s.layers().first().map(|l| l.id).unwrap_or_default();
    assert!(s.layer_thumbnail(id, 64).is_some(), "no thumbnail of the layer");
    s.shared.set_read_wait(Duration::from_millis(500));
    let slow = SlowModel {
        in_place_rate: 1e9,
        dry_rate: 1e9,
        render_ms: 800.0,
        pass_rate: f64::INFINITY,
        queue_ms: Some(33.0),
    };
    procraft_gpu::model_slow(&gpu.device, Some(slow));
    frame();
    assert!(!gpu.idle(), "the modelled GPU is through the frame's work at once");
    let drawing = Arc::new(AtomicBool::new(true));
    let interface = {
        let (s, drawing) = (Arc::clone(&s), Arc::clone(&drawing));
        std::thread::Builder::new()
            .name("interface".into())
            .spawn(move || {
                let _ = longest_wait();
                while drawing.load(Ordering::Relaxed) {
                    let _ = s.layers();
                    std::thread::sleep(Duration::from_millis(4));
                }
                longest_wait()
            })
            .unwrap()
    };
    let began = Instant::now();
    let thumbnail = s.layer_thumbnail(id, 64);
    let took = began.elapsed();
    drawing.store(false, Ordering::Relaxed);
    let interface_wait = interface.join().unwrap();
    procraft_gpu::model_slow(&gpu.device, None);
    println!(
        "a thumbnail read just after a frame of 800 ms of the GPU's, its wait 500 ms: read in {:.0} ms, the interface \
         waiting {interface_wait:.1} ms for the canvas at most",
        took.as_secs_f64() * 1e3
    );
    assert!(thumbnail.is_some(), "no thumbnail read");
    assert!(interface_wait <= 100.0, "the interface waited {interface_wait:.0} ms for the canvas");
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
}

/// A phone's PowerVR B-Series BXM-8-256 on OpenGL ES, roughly, as its log had it: paint laid in
/// place seen at 1.7 to 7.2M work a millisecond (2M here), a frame's own while beside it, and a
/// driver holding a call that sends work while what was sent before is more than two refreshes
/// ahead.
fn powervr_gl() -> SlowModel {
    SlowModel {
        in_place_rate: 2_000_000.0,
        dry_rate: 20_000.0,
        render_ms: 30.0,
        pass_rate: f64::INFINITY,
        queue_ms: Some(33.0),
    }
}

/// What leaving the app just after a wet stroke held up (see [`left_after_a_wet_stroke`]), ms.
#[derive(Debug, Default)]
struct Leaving {
    /// The longest the canvas was held at once while the app saved as it went away (seen from a
    /// thread looking each millisecond), and the save's whole while (the GPU's backlog laid).
    hold: f64,
    save: f64,
    /// The longest the app's thread and the brush library waited for the canvas meanwhile.
    app_wait: f64,
    library_wait: f64,
    /// Whether the time-lapse frame asked for as the pen lifted was kept by the save.
    kept: bool,
    /// The strokes' work the frames laid before the app went away: paint laid in place, the rest.
    laid: (u64, u64),
}

/// "Water Pen" 249 px wide (wet paint, laid in place) drawn quickly up and down a 2048 px square
/// canvas shown at half its size, by the render loop on a GPU modelled as `model`; the app asks for
/// a time-lapse frame as the pen lifts and goes away at once, the frames stopped with much of the
/// stroke still to lay; then it saves as the app does as it goes away, the app's thread and the
/// brush library asking for the canvas every 4 ms meanwhile.
fn left_after_a_wet_stroke(model: SlowModel) -> Option<Leaving> {
    let gpu = Gpu::headless().ok()?;
    let canvas = (2048u32, 2048u32);
    let screen = (1080u32, 2400u32);
    let s = CanvasSession::new(canvas.0, canvas.1);
    {
        let mut st = s.shared.lock();
        st.window_size = screen;
        st.view = Some(View::fit(canvas, screen));
        st.gpu = Some(gpu.clone());
        st.ensure_canvas();
    }
    s.shared.set_touch_mail_on(true);
    let found = {
        let st = s.shared.lock();
        st.library.iter().enumerate().find_map(|(i, entry)| {
            let j = entry.brushes.iter().position(|b| b.name == "Water Pen")?;
            Some((i as u32, j as u32))
        })
    };
    let (set, index) = found.expect("no Water Pen");
    assert!(s.select_brush(set, index));
    crate::big_pictures::wait_for_big_pictures(Duration::from_secs(60));
    s.shared.lock().load_brush_pictures();
    let b = s.shared.lock().brush(crate::ToolKind::Paint).clone();
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        if b.diameter(mid) < 249.0 { lo = mid } else { hi = mid }
    }
    s.set_brush_size(hi);
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("window"),
        size: wgpu::Extent3d { width: screen.0, height: screen.1, depth_or_array_layers: 1 },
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
    let shared = Arc::clone(&s.shared);
    let render = std::thread::Builder::new()
        .name("render".into())
        .spawn(move || crate::frame_loop::draw_loop(&shared, &mut window, || {}))
        .unwrap();
    crate::tests::settled(&s);
    // an artwork saved before, with its time-lapse
    let dir = std::env::temp_dir().join(format!("procraft-left-after-a-wet-stroke-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.to_string_lossy().into_owned();
    s.save(path.clone()).unwrap();
    let lapse = crate::TimeLapse::new(path.clone());
    procraft_gpu::model_slow(&gpu.device, Some(model));
    let _ = crate::frame_loop::holds::take();
    // the pen up and down the canvas four times a second, a sample each 1/240 s, handed over as it
    // comes
    let to_screen = s.shared.lock().view.unwrap().to_screen();
    let (w, h) = (canvas.0 as f32, canvas.1 as f32);
    const SAMPLES: usize = 360;
    let sample = |k: usize| {
        let t = k as f32 / 240.0;
        let across = (t * 4.0).fract();
        let up = if across < 0.5 { 2.0 * across } else { 2.0 - 2.0 * across };
        let p = to_screen
            .apply(procraft_engine::geom::Vec2::new(w * (0.1 + 0.8 * k as f32 / SAMPLES as f32), h * (0.1 + 0.8 * up)));
        PenSample {
            x: p.x,
            y: p.y,
            pressure: 0.7,
            tilt: 0.0,
            orientation: 0.0,
            time_ms: 50_000.0 + k as f64 * 1000.0 / 240.0,
            roll: 0.0,
        }
    };
    let began = Instant::now();
    drop(s.touch_down(1, PointerKind::Stylus, vec![sample(0)]));
    for k in 1..SAMPLES {
        let due = began + Duration::from_secs_f64(k as f64 / 240.0);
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
    // the app asks for a time-lapse frame as the pen lifts, and goes away at once (the frames stop)
    let before = lapse.count();
    assert!(s.record_time_lapse(Arc::clone(&lapse)), "no time-lapse frame asked for");
    s.set_shown(false);
    let ((_, _, _, _, laid), _) = crate::frame_loop::holds::take();
    let done = Arc::new(AtomicBool::new(false));
    // a thread looking at the canvas each millisecond: the longest it found it held at once
    let watch = {
        let (s, done) = (Arc::clone(&s), Arc::clone(&done));
        std::thread::Builder::new()
            .name("watch".into())
            .spawn(move || {
                let (mut most, mut since) = (Duration::ZERO, None::<Instant>);
                while !done.load(Ordering::Relaxed) {
                    let free = s.shared.state.try_lock().is_some();
                    let now = Instant::now();
                    match (free, since) {
                        (true, Some(at)) => {
                            most = most.max(now - at);
                            since = None;
                        }
                        (false, None) => since = Some(now),
                        _ => {}
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                most.as_secs_f64() * 1e3
            })
            .unwrap()
    };
    // the app's thread, and the brush library keeping its choices as the app goes away
    let asking = |name: &str, ask: fn(&CanvasSession)| {
        let (s, done) = (Arc::clone(&s), Arc::clone(&done));
        std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                let _ = longest_wait();
                while !done.load(Ordering::Relaxed) {
                    ask(&s);
                    std::thread::sleep(Duration::from_millis(4));
                }
                longest_wait()
            })
            .unwrap()
    };
    let app = asking("app", |s| s.set_orientation_memory(true));
    let library = asking("library", |s| drop(s.saved_brush_choices()));
    let saving = Instant::now();
    let saved = s.save(path.clone());
    let save = saving.elapsed().as_secs_f64() * 1e3;
    done.store(true, Ordering::Relaxed);
    let hold = watch.join().unwrap();
    let (app_wait, library_wait) = (app.join().unwrap(), library.join().unwrap());
    procraft_gpu::model_slow(&gpu.device, None);
    {
        let mut st = s.shared.lock();
        st.stop = true;
        s.shared.wake.notify_all();
    }
    render.join().unwrap();
    let kept = lapse.count() > before;
    let _ = std::fs::remove_dir_all(&dir);
    assert!(saved.is_ok(), "the save failed: {saved:?}");
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
    Some(Leaving { hold, save, app_wait, library_wait, kept, laid })
}

/// Leaving the app just after a wet brush's heavy stroke never holds the canvas for the stroke's
/// backlog (Discord: on a moto g56's PowerVR on OpenGL ES, the save as the app went away took the
/// time-lapse frame asked for as the pen lifted with the canvas held, laying at once all that the
/// stopped frames had left, and held it 6.6 and 10.4 s, the app's thread, the autosave and the brush
/// library waiting on it). On the modelled GPU, "Water Pen" 249 px drawn up and down a 2048 px
/// canvas leaves a second and more of the GPU's work as the app goes away; the save lays it a share
/// at a time, the canvas let go between, so it is never held more than 400 ms at once, nor do the
/// app's thread and the brush library wait longer for it; and the time-lapse frame is kept.
#[test]
fn leaving_the_app_after_a_wet_stroke_never_holds_the_canvas_for_its_backlog() {
    let Some(left) = left_after_a_wet_stroke(powervr_gl()) else { return eprintln!("skipped: no GPU") };
    println!(
        "leaving after a wet stroke: the frames laid {:.0}M work in place and {:.0}M the rest; the save took {:.0} ms, \
         the canvas held {:.0} ms at most at once, the app's thread waiting {:.0} ms and the brush library {:.0} ms \
         at most; the time-lapse frame kept: {}",
        left.laid.0 as f64 / 1e6,
        left.laid.1 as f64 / 1e6,
        left.save,
        left.hold,
        left.app_wait,
        left.library_wait,
        left.kept
    );
    assert!(left.kept, "the time-lapse frame asked for wasn't kept: {left:?}");
    // (the model as slow as the phone: the frames left a backlog that the save lays)
    assert!(left.save >= 1000.0, "the save laid only {:.0} ms of the GPU's backlog: {left:?}", left.save);
    assert!(left.hold <= 400.0, "the canvas was held {:.0} ms at once as the app went away", left.hold);
    assert!(left.app_wait <= 400.0, "the app's thread waited {:.0} ms for the canvas", left.app_wait);
    assert!(left.library_wait <= 400.0, "the brush library waited {:.0} ms for the canvas", left.library_wait);
}

/// A stroke's look doesn't depend on how its input falls into frames: frames that wait for the GPU
/// take all the input that came meanwhile at once (see `frame_loop::COALESCE_MOST`), so the same
/// samples are laid by fewer, fuller renders on a slow GPU than on a fast one. Wet, dual wet, dry
/// laid in place (Uniform Blending) and dual built up by its rule: the same samples handed over a
/// few at a time with a frame after each, a sixtieth of a second's at a time, and all at once before
/// a frame, come out bit for bit alike. (Uniform Blending is tried on the library's first plain
/// dry brush: no grain at all, neither ours nor a stock picture, as the stock brushes have drawn
/// with the recreated pictures since.)
#[test]
fn a_stroke_comes_out_alike_however_its_input_falls_into_frames() {
    let brushes: [(&str, f32, Option<f32>); 4] =
        [("Belmont", 70.0, None), ("Grey Heron", 60.0, None), ("Ironwood", 80.0, None), ("Uniform", 18.0, Some(4.0))];
    for (brush, diameter, rendering) in brushes {
        let laid = |batch: usize| -> Option<Vec<u8>> {
            let gpu = Gpu::headless().ok()?;
            let (canvas, screen) = ((600u32, 400u32), (600u32, 400u32));
            let s = CanvasSession::new(canvas.0, canvas.1);
            {
                let mut st = s.shared.lock();
                st.window_size = screen;
                st.view = Some(View::fit(canvas, screen));
                st.gpu = Some(gpu.clone());
                st.ensure_canvas();
            }
            let found = {
                let st = s.shared.lock();
                st.library.iter().enumerate().find_map(|(i, entry)| {
                    let j = entry.brushes.iter().position(|b| match rendering {
                        Some(_) => {
                            b.secondary.is_none()
                                && !b.mixes_wet()
                                && b.grain.image.is_none()
                                && b.grain.source.is_none()
                                && !b.laid_in_place()
                        }
                        None => b.name == brush,
                    })?;
                    Some((i as u32, j as u32))
                })
            };
            let (set, index) = found.unwrap_or_else(|| panic!("no brush {brush}"));
            if batch == 1 && rendering.is_some() {
                eprintln!("{brush}: {}", s.shared.lock().library[set as usize].brushes[index as usize].name);
            }
            assert!(s.select_brush(set, index));
            crate::big_pictures::wait_for_big_pictures(Duration::from_secs(60));
            {
                let mut st = s.shared.lock();
                if let (Some(mode), Some(b)) = (rendering, st.brush_mut(crate::ToolKind::Paint)) {
                    b.set_setting("rendering_mode", mode);
                    b.set_setting("blend_mode", 0.0);
                }
                st.load_brush_pictures();
            }
            let b = s.shared.lock().brush(crate::ToolKind::Paint).clone();
            let (mut lo, mut hi) = (0.0f32, 1.0f32);
            for _ in 0..40 {
                let mid = 0.5 * (lo + hi);
                if b.diameter(mid) < diameter { lo = mid } else { hi = mid }
            }
            s.set_brush_size(hi);
            s.set_color(0.3, 0.2, 0.6);
            let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("window"),
                size: wgpu::Extent3d { width: screen.0, height: screen.1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let view = target.create_view(&Default::default());
            let began = Instant::now();
            let frame = |s: &CanvasSession| -> bool {
                let mut st = s.shared.lock();
                let profile = procraft_engine::profile::Profile::Srgb;
                st.draw_frame(&view, wgpu::TextureFormat::Rgba8Unorm, screen, profile, began);
                let c = st.canvas.as_deref();
                st.needs_frame || c.is_some_and(|c| c.lays_over_frames() || c.catching_up())
            };
            let to_screen = s.shared.lock().view.unwrap().to_screen();
            let sample = |k: usize| {
                let t = k as f32 / 240.0;
                let p = to_screen
                    .apply(procraft_engine::geom::Vec2::new(60.0 + 480.0 * t / 1.5, 200.0 + 120.0 * (t * 5.0).sin()));
                PenSample {
                    x: p.x,
                    y: p.y,
                    pressure: 0.4 + 0.5 * (t * 3.0).sin().abs(),
                    tilt: 0.0,
                    orientation: 0.0,
                    time_ms: 1000.0 + k as f64 * 1000.0 / 240.0,
                    roll: 0.0,
                }
            };
            const SAMPLES: usize = 360;
            s.stroke_begin(PointerKind::Stylus, vec![sample(0)]);
            let mut k = 1;
            while k < SAMPLES {
                let next = (k + batch).min(SAMPLES);
                s.stroke_add((k..next).map(sample).collect());
                k = next;
                if batch < SAMPLES {
                    frame(&s);
                }
            }
            s.stroke_end(vec![sample(SAMPLES)]);
            for _ in 0..20_000 {
                if !frame(&s) {
                    break;
                }
            }
            let _ = gpu.wait();
            let st = s.shared.lock();
            let (Some(c), Some(gpu)) = (st.canvas.as_ref(), st.gpu.as_ref()) else { return None };
            c.read_layer(gpu, st.doc.current()).ok()
        };
        let Some(one) = laid(1) else { return eprintln!("skipped: no GPU") };
        let painted = one.chunks(4).filter(|p| p[3] > 0).count();
        assert!(painted > 5000, "{brush}: {painted} pixels laid");
        for batch in [4, 360] {
            let other = laid(batch).unwrap();
            let apart = one.chunks(4).zip(other.chunks(4)).filter(|(a, b)| a != b).count();
            assert_eq!(apart, 0, "{brush}: a sample a frame and {batch} a frame laid {apart} pixels apart");
        }
    }
}

/// The system short of memory asks the app's own thread to let go of what it keeps to be quicker
/// (`trim_memory`): with the canvas held a while (a frame on a slow GPU), it doesn't wait, and the
/// next frame lets it go instead. (A tablet short of memory had its interface wait 2 s here, and
/// the system asked whether to close the app.)
#[test]
fn trimming_memory_never_waits_on_a_held_canvas() {
    let s = CanvasSession::new(64, 64);
    let holder = {
        let s = Arc::clone(&s);
        std::thread::spawn(move || {
            let _held = s.shared.lock();
            std::thread::sleep(Duration::from_millis(400));
        })
    };
    while !s.shared.state_locked() {
        std::thread::yield_now();
    }
    let t = Instant::now();
    s.trim_memory();
    let took = t.elapsed();
    holder.join().unwrap();
    assert!(took < Duration::from_millis(100), "trimming waited {took:?} for the canvas");
    assert!(s.shared.trim_wanted.load(Ordering::Acquire), "left to the next frame");
    // free, it's done at once
    s.shared.trim_wanted.store(false, Ordering::Release);
    s.trim_memory();
    assert!(!s.shared.trim_wanted.load(Ordering::Acquire));
}

/// A tablet's Adreno 619 on Vulkan, roughly: the Mali's rates four times over, its frame's own
/// while a third of the Mali's, and a driver that never holds a call that sends work.
fn adreno_619_vulkan() -> SlowModel {
    SlowModel {
        in_place_rate: 800_000.0,
        dry_rate: 80_000.0,
        render_ms: 13.0,
        pass_rate: f64::INFINITY,
        queue_ms: None,
    }
}

/// Watercolour strokes don't freeze a tablet with an Adreno 619 on Vulkan (Discord: on a Tab S7
/// FE, Watercolor strokes' frames held the canvas 200 to 400 ms, once 1.1 s): on the modelled
/// GPU, Watercolor strokes 60, 200 and 400 px wide drawn by the render loop never have a frame hold
/// the canvas more than 50 ms waiting for the GPU, the touches and the interface wait no more than
/// 50 ms, and each is all laid within half a second of the lift. With frames drawn at once (as
/// before), the widest stroke's frames leave the GPU far behind, counted by the work sent (they held
/// the canvas for it too, as the tablet's did, until frames waited for none of the GPU's work with the
/// canvas held): checked, so the model stays as slow as the tablet, and printed beside for the numbers.
#[test]
fn watercolour_strokes_on_a_modelled_adreno_619_never_hold_the_canvas_for_the_gpu() {
    // the first stroke drawn in the test's process pays its one-offs (a frame and a touch of it
    // held the canvas 80 to 100 ms on the PC, none of it waiting for the GPU): drawn first, only
    // its waits for the GPU held to the bound
    let Some(first) = stroke_on_a_slow_gpu("Watercolor", 60.0, adreno_619_vulkan(), true) else {
        return eprintln!("skipped: no GPU");
    };
    println!("Watercolor 60 px, the process's first stroke: {first:?}");
    assert!(
        first.frame_hold_waited <= 50.0,
        "the first stroke: a frame held the canvas {:.0} ms waiting for the GPU",
        first.frame_hold_waited
    );
    for (diameter, before_too) in [(60.0, false), (200.0, false), (400.0, true)] {
        let Some(now) = stroke_on_a_slow_gpu("Watercolor", diameter, adreno_619_vulkan(), true) else {
            return eprintln!("skipped: no GPU");
        };
        println!("Watercolor {diameter} px, frames waiting for the GPU: {now:?}");
        if before_too {
            let before = stroke_on_a_slow_gpu("Watercolor", diameter, adreno_619_vulkan(), false).unwrap();
            println!("Watercolor {diameter} px, frames drawn at once (as before): {before:?}");
            println!(
                "Watercolor {diameter} px: a frame held the canvas {:.0} ms ({:.0} waiting for the GPU) before, {:.1} ms \
                 ({:.0}) now; the interface waited {:.0} ms before, {:.1} ms now; all laid {:.0} ms after the lift \
                 before, {:.0} ms now",
                before.frame_hold,
                before.frame_hold_waited,
                now.frame_hold,
                now.frame_hold_waited,
                before.interface_wait,
                now.interface_wait,
                before.laid_after_ms,
                now.laid_after_ms
            );
            assert!(
                before.behind > 100.0,
                "the model's GPU is quicker than the tablet's: frames drawn at once left it only {:.0} ms behind",
                before.behind
            );
        }
        assert!(now.frames > 0, "no frame drawn: {now:?}");
        assert!(
            now.frame_hold_waited <= 50.0,
            "{diameter} px: a frame held the canvas {:.0} ms waiting for the GPU",
            now.frame_hold_waited
        );
        assert!(now.touch_wait <= 50.0, "{diameter} px: the touches waited {:.0} ms for the canvas", now.touch_wait);
        assert!(
            now.interface_wait <= 50.0,
            "{diameter} px: the interface waited {:.0} ms for the canvas",
            now.interface_wait
        );
        assert!(
            now.thumbnail_wait <= 50.0,
            "{diameter} px: the thumbnails waited {:.0} ms for the canvas",
            now.thumbnail_wait
        );
        assert!(
            now.laid_after_ms < 500.0,
            "{diameter} px: the stroke was all laid {:.0} ms after the lift",
            now.laid_after_ms
        );
    }
}

/// What a stroke's frames did after its lift (see [`tapered_dual_after_the_lift`]).
#[derive(Debug, Default)]
struct AfterLift {
    /// Whether both of its parts ended laying only their rest (see the canvas's `laid_count`).
    carried: bool,
    /// Its stamps still queued as the pen lifted, and those it had given (both parts).
    queued_at_lift: usize,
    given_at_lift: usize,
    /// The work of its stamps laid in its textures after the lift (see the canvas's `stamp_work`).
    work_after: u64,
    /// The longest the picture was held as it was after the lift (a stroke being laid again), and
    /// the longest the canvas had work left with no frame wanted, ms.
    held_ms: f64,
    stalled_ms: f64,
    /// When it was all laid, from the lift, ms (none: not within the wait).
    laid_after_ms: Option<f64>,
    /// The frames shown after the lift until then.
    frames_after: u64,
    layer: Vec<u8>,
}

/// A stroke of a dual brush built up by its rule (Ironwood) given an end taper as long as a
/// reporter's brush's, thinning it (so its end changes the stamps it reaches back over), 160 px
/// across, drawn round most of a circle in a second by the render loop as the pen's
/// samples come (frames waiting for the GPU, the canvas let go meanwhile), the GPU modelled as
/// `model`; the stroke laid whole again at its end where `whole`. Then frames, with no more input,
/// until it is all laid.
fn tapered_dual_after_the_lift(model: Option<SlowModel>, whole: bool) -> Option<AfterLift> {
    let gpu = Gpu::headless().ok()?;
    let canvas = (2048u32, 1536u32);
    let screen = (2000u32, 1200u32);
    let s = CanvasSession::new(canvas.0, canvas.1);
    {
        let mut st = s.shared.lock();
        st.window_size = screen;
        st.view = Some(View::fit(canvas, screen));
        st.gpu = Some(gpu.clone());
        st.ensure_canvas();
    }
    s.shared.set_touch_mail_on(true);
    let (set, index) = {
        let mut st = s.shared.lock();
        let (i, j) = st
            .library
            .iter()
            .enumerate()
            .find_map(|(i, entry)| Some((i, entry.brushes.iter().position(|b| b.name == "Ironwood")?)))?;
        let brush = st.library.get_mut(i)?.brushes.get_mut(j)?;
        // (the reporter's brush's start taper and its untapered size and opacity left out: neither
        // changes a stamp given, so its end lays only the rest whatever the GPU)
        let taper = procraft_engine::brush::Taper { start: 0.0, end: 0.2, size: 0.6, opacity: 0.0 };
        if let Some(second) = brush.secondary.as_deref_mut() {
            second.pen_taper = taper.clone();
        }
        brush.pen_taper = taper;
        (i as u32, j as u32)
    };
    assert!(s.select_brush(set, index));
    crate::big_pictures::wait_for_big_pictures(Duration::from_secs(60));
    s.shared.lock().load_brush_pictures();
    let b = s.shared.lock().brush(crate::ToolKind::Paint).clone();
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        if b.diameter(mid) < 160.0 { lo = mid } else { hi = mid }
    }
    s.set_brush_size(hi);
    s.set_color(0.9, 0.2, 0.1);
    {
        let mut st = s.shared.lock();
        let c = st.canvas.as_mut()?;
        c.lay_ends_whole(whole);
        // (no tips ahead of the stroke: only the stroke's own work is counted)
        c.set_tips_ahead(false);
    }
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("window"),
        size: wgpu::Extent3d { width: screen.0, height: screen.1, depth_or_array_layers: 1 },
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
        st.frame_spacing = crate::frame::frame_spacing(60.0);
    }
    let shared = Arc::clone(&s.shared);
    let render = std::thread::Builder::new()
        .name("render".into())
        .spawn(move || {
            crate::frame_loop::draw_loop(&shared, &mut window, || {});
        })
        .unwrap();
    crate::tests::settled(&s);
    procraft_gpu::model_slow(&gpu.device, model);
    // the pen round most of a circle in a second, a sample each 1/240 s, handed over as it comes
    let to_screen = s.shared.lock().view.unwrap().to_screen();
    let sample = |k: usize| {
        let t = k as f32 / 240.0;
        let turn = std::f32::consts::TAU * 0.85 * t;
        let p =
            to_screen.apply(procraft_engine::geom::Vec2::new(1024.0 + 520.0 * turn.cos(), 768.0 + 520.0 * turn.sin()));
        PenSample {
            x: p.x,
            y: p.y,
            pressure: 0.6 + 0.3 * (t * 7.0).sin().abs(),
            tilt: 0.0,
            orientation: 0.0,
            time_ms: 50_000.0 + k as f64 * 1000.0 / 240.0,
            roll: 0.0,
        }
    };
    const SAMPLES: usize = 240;
    let began = Instant::now();
    drop(s.touch_down(1, PointerKind::Stylus, vec![sample(0)]));
    for k in 1..SAMPLES {
        let due = began + Duration::from_secs_f64(k as f64 / 240.0);
        if let Some(wait) = due.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
        drop(s.touch_move(1, vec![sample(k)]));
        if s.kept_input_due().is_some() {
            drop(s.touch_tick(sample(k).time_ms + 1.0));
        }
    }
    // what the frames have yet to lay of it as the pen lifts
    let frames_at_lift = s.activity().frames;
    let (carried, queued_at_lift, given_at_lift, work_at_lift) = {
        let st = s.shared.lock();
        let c = st.canvas.as_deref()?;
        let ((q1, g1), (q2, g2)) = (c.part_stamps_queued(false), c.part_stamps_queued(true));
        let carried = c.laid_count().is_some() && c.laid_second_count().is_some();
        (carried, q1 + q2, g1 + g2, c.work_laid().1)
    };
    let lifted = Instant::now();
    drop(s.touch_up(1, vec![sample(SAMPLES)]));
    for k in 0..2000 {
        if s.kept_input_due().is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(4));
        drop(s.touch_tick(sample(SAMPLES).time_ms + 4.0 * f64::from(k + 1)));
    }
    // frames until it is all laid, nothing more coming: how long the picture was held, and how long
    // work was left with no frame wanted
    let (mut held, mut held_ms) = (None::<Instant>, 0.0f64);
    let (mut stalled, mut stalled_ms) = (None::<Instant>, 0.0f64);
    let ms = |since: Instant| since.elapsed().as_secs_f64() * 1e3;
    let mut laid_after_ms = None;
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        let (relaying, left, wanted) = {
            let st = s.shared.lock();
            let c = st.canvas.as_deref();
            let relaying = c.is_some_and(procraft_gpu::Canvas::relaying);
            let left = st.stroke.is_some()
                || c.is_some_and(|c| c.lays_over_frames() || c.catching_up() || c.relaying() || c.wants_frame());
            (relaying, left, st.needs_frame || s.shared.input_waiting())
        };
        match (relaying, held) {
            (true, None) => held = Some(Instant::now()),
            (false, Some(at)) => {
                held_ms = held_ms.max(ms(at));
                held = None;
            }
            _ => {}
        }
        match (left && !wanted, stalled) {
            (true, None) => stalled = Some(Instant::now()),
            (false, Some(at)) => {
                stalled_ms = stalled_ms.max(ms(at));
                stalled = None;
            }
            _ => {}
        }
        if !left && !wanted && (gpu.is_lost() || gpu.idle()) {
            laid_after_ms = Some(ms(lifted));
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    held_ms = held_ms.max(held.map_or(0.0, ms));
    stalled_ms = stalled_ms.max(stalled.map_or(0.0, ms));
    procraft_gpu::model_slow(&gpu.device, None);
    let work_after = s.shared.lock().canvas.as_deref().map_or(0, |c| c.work_laid().1).saturating_sub(work_at_lift);
    let frames_after = s.activity().frames.saturating_sub(frames_at_lift);
    {
        let mut st = s.shared.lock();
        st.stop = true;
        s.shared.wake.notify_all();
    }
    render.join().unwrap();
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
    let current = s.layers().iter().find(|l| l.current).map_or(0, |l| l.id);
    let layer = s.shared.lock().layer_pixels(procraft_engine::document::LayerId(current)).unwrap();
    Some(AfterLift {
        carried,
        queued_at_lift,
        given_at_lift,
        work_after,
        held_ms,
        stalled_ms,
        laid_after_ms,
        frames_after,
        layer,
    })
}

/// A heavy dual brush trailing a slow GPU goes on showing after the lift (a reporter's tablet,
/// an Exynos with an Xclipse 540, and a watercolour set's dual brushes built up by their rule: the
/// canvas showed nothing more for 4.9 s after the lift, then the rest of the stroke at once). Its
/// end taper reached back over stamps it had given, so its end laid the whole stroke again from
/// its start, the picture held as it was until all of it was laid. Now its parts hold back what
/// their end tapers may still change (shown in their tips meanwhile), so its end changes none given
/// and lays only the rest: on a GPU modelled
/// to take two seconds over the stroke's work, drawn in one, the picture is never held after the
/// lift (bound 100 ms), the frames never stop with work left (bound 100 ms), what is laid after the
/// lift is what was left of the stroke and its end (bound: the share of its stamps still queued at
/// the lift and 15% of the whole stroke's work, against all of it again before), and the stroke
/// comes out bit for bit as laid whole again on a fast GPU. Printed: the numbers of both.
#[test]
fn a_heavy_dual_brush_trailing_a_slow_gpu_goes_on_showing_after_the_lift() {
    // laid whole again at its end on this GPU: the picture it comes to, and the whole stroke's work
    let Some(whole) = tapered_dual_after_the_lift(None, true) else {
        return eprintln!("skipped: no GPU (or no Ironwood)");
    };
    let all = whole.work_after;
    assert!(all > 0, "the stroke laid whole again laid nothing: {:?}", AfterLift { layer: Vec::new(), ..whole });
    // the GPU modelled to take two seconds over the whole stroke's work
    let rate = all as f64 / 2000.0;
    let model = SlowModel {
        in_place_rate: rate * 10.0,
        dry_rate: rate,
        render_ms: 8.0,
        pass_rate: f64::INFINITY,
        queue_ms: None,
    };
    let Some(now) = tapered_dual_after_the_lift(Some(model), false) else { return };
    let shown = |a: &AfterLift| format!("{:?}", AfterLift { layer: Vec::new(), ..*a });
    println!("laid whole again on this GPU: {}", shown(&whole));
    println!("on the slow GPU ({:.0}k work a ms): {}", rate / 1e3, shown(&now));
    if !now.carried {
        return println!("skipped: its parts aren't carried on this GPU (each ends laid whole again)");
    }
    let queued = now.queued_at_lift as f64 / now.given_at_lift.max(1) as f64;
    println!(
        "{:.0}% of its stamps still queued at the lift; after it the picture held {:.0} ms at most, frames wanted none with work left {:.0} ms at most, {:.0}% of the whole stroke's work laid, all laid {:?} ms after it, in {} frames",
        queued * 100.0,
        now.held_ms,
        now.stalled_ms,
        now.work_after as f64 * 100.0 / all as f64,
        now.laid_after_ms.map(f64::round),
        now.frames_after,
    );
    assert!(
        queued > 0.25,
        "the modelled GPU kept up with the stroke: only {:.0}% of it queued at the lift",
        queued * 100.0
    );
    assert!(now.laid_after_ms.is_some(), "not all laid within 30 s of the lift: {}", shown(&now));
    assert!(now.stalled_ms < 100.0, "no frame wanted for {:.0} ms with work left", now.stalled_ms);
    assert!(now.held_ms < 100.0, "the picture held {:.0} ms after the lift (the stroke laid again)", now.held_ms);
    let bound = (queued + 0.15) * all as f64;
    assert!(
        (now.work_after as f64) < bound.min(0.95 * all as f64),
        "{} work laid after the lift, of {all} for the whole stroke, {:.0}% of its stamps queued at it",
        now.work_after,
        queued * 100.0
    );
    let apart = now.layer.iter().zip(&whole.layer).filter(|(a, b)| a != b).count();
    assert!(whole.layer.iter().skip(3).step_by(4).any(|&a| a > 0), "the stroke laid nothing");
    assert_eq!(apart, 0, "{apart} channels apart from the stroke laid whole again");
}

/// A heavy dual brush's stroke keeping up with the GPU ends laying only its end. Its end taper,
/// thinning it, reached back over stamps laid, so its end laid the whole stroke again from its
/// start (the GPU's work for all of it once more), the picture held as it was until it was. Now
/// its parts hold back what their end tapers may still change: on this GPU what is laid after the
/// lift is the stroke's end alone (bound: 25% of the whole stroke's work, against all of it again
/// before), the picture is never held after it (bound 100 ms), and the stroke comes out bit for
/// bit as laid whole again. Printed: the work laid after the lift, and how long it took.
#[test]
fn a_heavy_dual_brush_keeping_up_with_the_gpu_ends_laying_only_its_end() {
    let Some(whole) = tapered_dual_after_the_lift(None, true) else {
        return eprintln!("skipped: no GPU (or no Ironwood)");
    };
    let all = whole.work_after;
    assert!(all > 0, "the stroke laid whole again laid nothing: {:?}", AfterLift { layer: Vec::new(), ..whole });
    let Some(now) = tapered_dual_after_the_lift(None, false) else { return };
    let shown = |a: &AfterLift| format!("{:?}", AfterLift { layer: Vec::new(), ..*a });
    println!("laid whole again: {}", shown(&whole));
    println!("ending with the rest: {}", shown(&now));
    if !now.carried {
        return println!("skipped: its parts aren't carried on this GPU (each ends laid whole again)");
    }
    let queued = now.queued_at_lift as f64 / now.given_at_lift.max(1) as f64;
    let share = now.work_after as f64 / all as f64;
    println!(
        "{:.0}% of its stamps still queued at the lift; after it {:.0}% of the whole stroke's work laid, all laid {:?} ms after it (laid whole again: {:?} ms), the picture held {:.0} ms at most",
        queued * 100.0,
        share * 100.0,
        now.laid_after_ms.map(f64::round),
        whole.laid_after_ms.map(f64::round),
        now.held_ms,
    );
    assert!(now.laid_after_ms.is_some(), "not all laid within 30 s of the lift: {}", shown(&now));
    assert!(share < 0.25, "{:.0}% of the whole stroke's work laid after the lift", share * 100.0);
    assert!(now.held_ms < 100.0, "the picture held {:.0} ms after the lift (the stroke laid again)", now.held_ms);
    let apart = now.layer.iter().zip(&whole.layer).filter(|(a, b)| a != b).count();
    assert!(whole.layer.iter().skip(3).step_by(4).any(|&a| a > 0), "the stroke laid nothing");
    assert_eq!(apart, 0, "{apart} channels apart from the stroke laid whole again");
}

/// A light brush (a 12 px Round Pen) on a GPU taking 10 ms over each frame, its driver taking 6 ms
/// of the processor's before each frame's work goes to it (a Galaxy Tab S9 FE's OpenGL ES: a 12 px
/// pen's frames 32 ms apart, each holding the canvas 14 ms, #592), the screen at 90 Hz. With the
/// window's frames two at a time after a frame of light work (each of this stroke's frames lays
/// little), the stroke's frames come at least 1.3 times as often as with each frame waiting for the
/// GPU to get through the one before (the processor's while and the GPU's then add up), and no
/// frame holds the canvas longer for the GPU. Printed: the frames a second either way.
#[test]
fn a_light_brush_s_frames_overlap_a_gpu_that_keeps_up() {
    let model = SlowModel {
        in_place_rate: 1e9,
        dry_rate: 1e9,
        render_ms: 10.0,
        pass_rate: f64::INFINITY,
        queue_ms: Some(33.0),
    };
    let framing = |overlap| Framing { coalesce: true, overlap, cpu_ms: 6, hz: 90.0 };
    let Some(alone) = stroke_framed("Round Pen", 12.0, model, framing(false)) else {
        return eprintln!("skipped: no GPU");
    };
    let Some(two) = stroke_framed("Round Pen", 12.0, model, framing(true)) else { return };
    let rate = |w: &Waits| w.frames as f64 * 1000.0 / w.laid_ms.max(1.0);
    println!(
        "a light brush's frames: {:.0} a second one at a time ({} in {:.0} ms), {:.0} two at a time ({} in {:.0} \
         ms); the canvas held for the GPU {:.0} ms at most one at a time, {:.0} two at a time",
        rate(&alone),
        alone.frames,
        alone.laid_ms,
        rate(&two),
        two.frames,
        two.laid_ms,
        alone.frame_hold_waited,
        two.frame_hold_waited
    );
    assert!(rate(&two) >= 1.3 * rate(&alone), "{:.0} frames a second against {:.0}", rate(&two), rate(&alone));
    assert!(two.frame_hold_waited <= 50.0, "a frame held the canvas {:.0} ms for the GPU", two.frame_hold_waited);
}

/// A tablet's Xclipse 540 on Vulkan, roughly, as a reporter's log had it with a watercolour set's
/// dual brushes built up by their rule on a canvas 2000 × 3000 (#554): a 587 px one's strokes
/// showed 6 to 12 frames in about a second and a half, the pen's samples shown 76 to 109 ms after
/// they came (median), 210 to 334 ms (95th percentile); a frame's stamps at 1.5M work a
/// millisecond, the passes of its parts laid by their rule (each pixel of a part read, written
/// out and copied into the stroke) at 600k pixels, a frame's own while 8 ms, a driver that never
/// holds a call that sends work. (Each submission's own cost on the processor isn't modelled.)
fn xclipse_540() -> SlowModel {
    SlowModel { in_place_rate: 15e6, dry_rate: 1.5e6, render_ms: 8.0, pass_rate: 600_000.0, queue_ms: None }
}

/// A frame [`light_then_heavy`] saw shown: when (ms from the pen's first sample) it was shown and
/// the GPU done with it, its submissions and the work of the stroke's stamps it laid, the time of
/// the newest sample it took (as the pen's clock has it), each part's stamps given by then and of
/// them laid, and whether the stroke was all laid by it (ended, nothing left).
#[derive(Clone, Debug, Default)]
struct Framed {
    shown_ms: f64,
    done_ms: f64,
    sent: u64,
    work: u64,
    newest: f64,
    given: [usize; 2],
    laid: [usize; 2],
    settled: bool,
}

/// The window [`light_then_heavy`] draws into: as [`SlowScreen`], each frame shown noted (see
/// [`Framed`]) and handed to a thread that waits for the GPU to be done with it.
struct TimedScreen {
    inner: SlowScreen,
    shared: Arc<crate::Shared>,
    began: Instant,
    frames: std::sync::mpsc::Sender<(Framed, procraft_gpu::Sent)>,
}

impl Screen for TimedScreen {
    type Image = wgpu::Texture;

    fn configure(
        &mut self,
        gpu: &Gpu,
        size: (u32, u32),
        wide: bool,
    ) -> Option<(wgpu::TextureFormat, procraft_engine::profile::Profile)> {
        self.inner.configure(gpu, size, wide)
    }

    fn acquire(&mut self) -> Acquired<wgpu::Texture> {
        self.inner.acquire()
    }

    fn view(&self, image: &wgpu::Texture) -> wgpu::TextureView {
        self.inner.view(image)
    }

    fn present(&mut self, image: wgpu::Texture) {
        let mut framed = {
            let st = self.shared.lock();
            let c = st.canvas.as_deref();
            let part = |second: bool| c.map_or((0, 0), |c| c.part_stamps_queued(second));
            let ((q1, g1), (q2, g2)) = (part(false), part(true));
            let note = c.map(procraft_gpu::Canvas::last_render).unwrap_or_default();
            let left = c.is_some_and(|c| c.lays_over_frames() || c.catching_up() || c.relaying());
            Framed {
                sent: note.sent,
                work: note.in_place + note.dry,
                newest: st.drawn_at,
                given: [g1, g2],
                laid: [g1.saturating_sub(q1), g2.saturating_sub(q2)],
                settled: st.stroke.is_none() && !left,
                ..Framed::default()
            }
        };
        self.inner.present(image);
        framed.shown_ms = self.began.elapsed().as_secs_f64() * 1e3;
        let _ = self.frames.send((framed, self.inner.gpu.sent()));
    }

    fn laid(&mut self, load: crate::frame_loop::Load) {
        self.inner.laid(load);
    }

    fn gpu_idle(&mut self) -> bool {
        self.inner.gpu_idle()
    }

    fn behind(&mut self) -> bool {
        self.inner.behind()
    }
}

/// What [`light_then_heavy`]'s stroke came to: when its first sample came (ms, as [`Framed`]
/// times are), the frames (see [`Framed`]), each sample's pen to paint (ms: from its being handed
/// over to the GPU done with the frame that laid all the stamps given with it) in the stroke's
/// light part and its heavy part, the samples never painted, when the stroke was all laid from the
/// lift (the GPU done), ms, and the layer it left.
#[derive(Debug, Default)]
struct Natural {
    start_ms: f64,
    frames: Vec<Framed>,
    light: Vec<f64>,
    heavy: Vec<f64>,
    unpainted: usize,
    laid_after_ms: f64,
    layer: Vec<u8>,
}

/// The canvas laying a dual brush's parts by their rule as before #554's rounds 3 and 4: every
/// stamp read on every pixel of the square about it, a frame's work cut in pieces by the last
/// sighting's rate alone, each pass over the squares about its stamps, the second shown again
/// wherever it reaches; and before its round 6, the second laid wherever it reaches, its stroke
/// there or not.
fn as_it_was(c: &mut procraft_gpu::Canvas) {
    c.set_passes_near(false);
    c.set_lists_tight(false);
    c.set_pieces_proven(false);
    c.set_lists_about(false);
    c.set_second_within_first(false);
    c.set_second_waits(false);
    c.set_passes_tiles(false);
}

/// A reporter's watercolour dual brush (#554) set `diameter` px across on their canvas, 2000 ×
/// 3000, on a tablet's screen (2304 × 1440, upright, 90 Hz), the render loop drawing as the
/// pen's samples come (480 a second, handed over as they come; frames waiting for the GPU, the
/// canvas let go): the stroke begins lightly and slowly for `light` seconds (a few light stamps,
/// as a stroke's start often is: the GPU then seen at its rate over the wait for the next frame,
/// a small part of what it gets through), then is pressed and drawn fast for `heavy` seconds, and
/// lifts; then frames until it is all laid. The brush: eight of its own stamps a step, a step every
/// 1.3% of its size, thrown about, through a shape and a grain; its second two and a half times
/// its size, sixteen a step every 2%, a soft round tip; both built up towards their transfer, the
/// second cutting the first (no tapers, no StreamLine). `was`: the canvas as before (see
/// [`as_it_was`]). The GPU as `model` says (none: as it is); `overlap`: the window draws a frame
/// while the GPU is still at one of light work, as on OpenGL ES and weak GPUs (see
/// `frame_loop::overlaps`), else one at a time, as on a Vulkan GPU that isn't weak (the
/// reporter's).
fn light_then_heavy(
    gpu: Gpu,
    model: Option<SlowModel>,
    diameter: f32,
    (light, heavy): (f64, f64),
    (was, overlap): (bool, bool),
) -> Natural {
    use procraft_engine::brush::{Rendering, Taper};
    use procraft_engine::curve::Curve;
    let canvas = (2000u32, 3000u32);
    let screen = (1440u32, 2304u32);
    let s = CanvasSession::new(canvas.0, canvas.1);
    {
        let mut st = s.shared.lock();
        st.window_size = screen;
        st.view = Some(View::fit(canvas, screen));
        st.gpu = Some(gpu.clone());
        st.ensure_canvas();
    }
    s.shared.set_touch_mail_on(true);
    let (set, index) = {
        let mut st = s.shared.lock();
        let (i, j) = st
            .library
            .iter()
            .enumerate()
            .find_map(|(i, entry)| Some((i, entry.brushes.iter().position(|b| b.name == "Ironwood")?)))
            .expect("Ironwood");
        let b = &mut st.library[i].brushes[j];
        let none = Taper { start: 0.0, end: 0.0, size: 0.0, opacity: 0.0 };
        let like = |b: &mut procraft_engine::brush::Brush, most: f32, spacing: f32, count: u32, throw: f32| {
            b.set_setting("rendering_mode", 1.0);
            assert_eq!(b.rendering, Rendering::Capped);
            (b.spacing, b.streamline, b.pressure_smoothing) = (spacing, 0.0, 0.0);
            (b.min_size, b.max_size, b.flow) = (most * 0.0044, most, 1.0);
            (b.shape.count, b.shape.throw, b.shape.scatter) = (count, throw, 0.0);
            (b.pen_taper, b.touch_taper) = (none.clone(), none.clone());
            (b.pressure_curve, b.size_curve, b.opacity_curve) = (Curve::linear(), Curve::linear(), Curve::linear());
        };
        like(b, 587.24, 0.0129, 8, 0.18);
        (b.pressure_size, b.pressure_opacity) = (0.5, 1.0);
        b.set_setting("dual_blend", 28.0);
        let second = b.secondary.as_deref_mut().expect("Ironwood's second");
        like(second, 1462.2, 0.02, 16, 0.6);
        (second.pressure_size, second.pressure_opacity, second.hardness) = (0.0, 0.0, 0.3);
        second.shape.image = None;
        (i as u32, j as u32)
    };
    assert!(s.select_brush(set, index));
    crate::big_pictures::wait_for_big_pictures(Duration::from_secs(60));
    s.shared.lock().load_brush_pictures();
    let b = s.shared.lock().brush(crate::ToolKind::Paint).clone();
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        if b.diameter(mid) < diameter { lo = mid } else { hi = mid }
    }
    s.set_brush_size(hi);
    s.set_color(0.9, 0.2, 0.1);
    {
        let mut st = s.shared.lock();
        let c = st.canvas.as_mut().expect("a canvas");
        if was {
            as_it_was(c);
        }
    }
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("window"),
        size: wgpu::Extent3d { width: screen.0, height: screen.1, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let began = Instant::now();
    let (tx, rx) = std::sync::mpsc::channel::<(Framed, procraft_gpu::Sent)>();
    // the GPU's end of each frame shown, looked for in turn
    let ends = {
        let gpu = gpu.clone();
        std::thread::Builder::new()
            .name("ends".into())
            .spawn(move || {
                let mut frames = Vec::new();
                for (mut f, sent) in rx {
                    while !gpu.finished(&sent) && !gpu.is_lost() {
                        std::thread::sleep(Duration::from_micros(250));
                    }
                    f.done_ms = began.elapsed().as_secs_f64() * 1e3;
                    frames.push(f);
                }
                frames
            })
            .unwrap()
    };
    let mut window = TimedScreen {
        inner: SlowScreen {
            in_flight: crate::frame_loop::InFlight::new(overlap),
            ..SlowScreen::new(texture, gpu.clone(), true)
        },
        shared: Arc::clone(&s.shared),
        began,
        frames: tx,
    };
    {
        let mut st = s.shared.lock();
        st.reconfigure = true;
        st.needs_frame = true;
        st.frame_spacing = crate::frame::frame_spacing(90.0);
    }
    let shared = Arc::clone(&s.shared);
    let render = std::thread::Builder::new()
        .name("render".into())
        .spawn(move || {
            crate::frame_loop::draw_loop(&shared, &mut window, || {});
        })
        .unwrap();
    crate::tests::settled(&s);
    procraft_gpu::model_slow(&gpu.device, model);
    let to_screen = s.shared.lock().view.unwrap().to_screen();
    let pen = |(x, y): (f64, f64), pressure: f64, time_ms: f64| {
        let p = to_screen.apply(procraft_engine::geom::Vec2::new(x as f32, y as f32));
        PenSample { x: p.x, y: p.y, pressure: pressure as f32, tilt: 0.0, orientation: 0.0, time_ms, roll: 0.0 }
    };
    // first a stroke pressed and fast all along, as the brush's strokes before were: the canvas
    // has seen what the GPU keeps up with of its work
    let warm = |k: usize| {
        let t = k as f64 / PEN_RATE;
        pen((300.0 + 1200.0 * t, 1900.0 + 700.0 * t), 0.95, 40_000.0 + t * 1e3)
    };
    let _ = pen_stroke(&s, &gpu, &warm, (0.5 * PEN_RATE) as usize, began);
    // then the stroke: a few light stamps, the pen resting a moment, then pressed and fast down
    // the canvas
    let light_n = (light * PEN_RATE) as usize;
    let sample = |k: usize| {
        let t = k as f64 / PEN_RATE;
        if k < light_n {
            let moved = t.min(0.05);
            return pen((400.0 + 600.0 * moved, 500.0 + 400.0 * moved), 0.12, 50_000.0 + t * 1e3);
        }
        let u = t - light;
        let pressure = 0.12 + 0.83 * (u / 0.08).min(1.0);
        pen((430.0 + 1200.0 * u, 520.0 + 1600.0 * u + 220.0 * (u * 9.0).sin()), pressure, 50_000.0 + t * 1e3)
    };
    let total = light_n + (heavy * PEN_RATE) as usize;
    let (arrived, laid_after_ms) = pen_stroke(&s, &gpu, &sample, total, began);
    procraft_gpu::model_slow(&gpu.device, None);
    {
        let mut st = s.shared.lock();
        st.stop = true;
        s.shared.wake.notify_all();
    }
    render.join().unwrap();
    let frames = ends.join().unwrap();
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
    // each sample: the first frame to take it, then the first from there to lay all the stamps
    // given by then (or the stroke all laid)
    let (mut light_p2p, mut heavy_p2p, mut unpainted) = (Vec::new(), Vec::new(), 0);
    for (k, &came) in arrived.iter().enumerate().take(total) {
        let time = sample(k).time_ms;
        let Some(f) = frames.iter().position(|f| f.shown_ms >= came && (f.newest >= time - 1e-6 || f.settled)) else {
            unpainted += 1;
            continue;
        };
        let given = frames[f].given;
        let laid = frames[f..].iter().find(|g| g.settled || (g.laid[0] >= given[0] && g.laid[1] >= given[1]));
        match laid {
            Some(g) if k < light_n => light_p2p.push(g.done_ms - came),
            Some(g) => heavy_p2p.push(g.done_ms - came),
            None => unpainted += 1,
        }
    }
    let current = s.layers().iter().find(|l| l.current).map_or(0, |l| l.id);
    let layer = s.shared.lock().layer_pixels(procraft_engine::document::LayerId(current)).unwrap();
    let start_ms = arrived.first().copied().unwrap_or(0.0);
    Natural { start_ms, frames, light: light_p2p, heavy: heavy_p2p, unpainted, laid_after_ms, layer }
}

/// The pen's samples a second in [`light_then_heavy`].
const PEN_RATE: f64 = 480.0;

/// A stroke of `total` samples (`sample`: the `k`th), each handed over as it comes, [`PEN_RATE`]
/// a second, through the touches as the app's thread hands them over; then frames until it is
/// all laid and the GPU done with it. When each sample came (ms from `began`), and when the stroke
/// was all laid, ms from the lift.
fn pen_stroke(
    s: &CanvasSession,
    gpu: &Gpu,
    sample: &dyn Fn(usize) -> PenSample,
    total: usize,
    began: Instant,
) -> (Vec<f64>, f64) {
    stroke_by((PointerKind::Stylus, PEN_RATE), s, gpu, sample, total, began)
}

/// [`pen_stroke`] by a pointer of a kind, `rate` samples a second.
fn stroke_by(
    (kind, rate): (PointerKind, f64),
    s: &CanvasSession,
    gpu: &Gpu,
    sample: &dyn Fn(usize) -> PenSample,
    total: usize,
    began: Instant,
) -> (Vec<f64>, f64) {
    let at = |since: Instant| since.duration_since(began).as_secs_f64() * 1e3;
    let mut arrived = Vec::with_capacity(total + 1);
    let pen = Instant::now();
    arrived.push(at(Instant::now()));
    drop(s.touch_down(1, kind, vec![sample(0)]));
    for k in 1..total {
        let due = pen + Duration::from_secs_f64(k as f64 / rate);
        if let Some(wait) = due.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
        arrived.push(at(Instant::now()));
        drop(s.touch_move(1, vec![sample(k)]));
        if s.kept_input_due().is_some() {
            drop(s.touch_tick(sample(k).time_ms + 1.0));
        }
    }
    let lifted = Instant::now();
    arrived.push(at(lifted));
    drop(s.touch_up(1, vec![sample(total)]));
    for k in 0..2000 {
        if s.kept_input_due().is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(4));
        drop(s.touch_tick(sample(total).time_ms + 4.0 * f64::from(k + 1)));
    }
    let deadline = Instant::now() + Duration::from_secs(900);
    while Instant::now() < deadline {
        let laying = {
            let st = s.shared.lock();
            st.stroke.is_some()
                || st.needs_frame
                || st.canvas.as_deref().is_some_and(|c| c.lays_over_frames() || c.catching_up() || c.relaying())
        };
        if !laying && (gpu.is_lost() || gpu.idle()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    (arrived, lifted.elapsed().as_secs_f64() * 1e3)
}

/// The frames of [`light_then_heavy`]'s stroke, from its first sample on (not the stroke before it).
fn stroke_frames(n: &Natural) -> Vec<&Framed> {
    n.frames.iter().filter(|f| f.shown_ms >= n.start_ms).collect()
}

/// The median, 95th percentile and most of `v`.
fn spread(v: &[f64]) -> [f64; 3] {
    let mut v = v.to_vec();
    v.sort_by(f64::total_cmp);
    let at = |q: f64| v.get(((v.len().max(1) - 1) as f64 * q).round() as usize).copied().unwrap_or(0.0);
    [at(0.5), at(0.95), v.last().copied().unwrap_or(0.0)]
}

/// [`light_then_heavy`]'s stroke as a line: its frames while the pen was pressed and fast (how
/// many, apart at the median and at most, the GPU's while for each at most), its submissions a
/// frame (median and most), and the pen to paint of its light and heavy parts.
fn natural_said(n: &Natural, light: f64, heavy: f64) -> String {
    let (from, to) = (n.start_ms + light * 1e3, n.start_ms + (light + heavy) * 1e3);
    let pressed: Vec<&Framed> = n.frames.iter().filter(|f| f.shown_ms >= from && f.shown_ms <= to).collect();
    let apart: Vec<f64> = pressed.windows(2).map(|w| w[1].shown_ms - w[0].shown_ms).collect();
    let its = stroke_frames(n);
    let gpu: Vec<f64> = its.windows(2).map(|w| w[1].done_ms - w[1].shown_ms.max(w[0].done_ms)).collect();
    let sent: Vec<f64> = its.iter().filter(|f| f.work > 0).map(|f| f.sent as f64).collect();
    let [am, _, ax] = spread(&apart);
    let [_, _, gx] = spread(&gpu);
    let [sm, _, sx] = spread(&sent);
    let [lm, _, _] = spread(&n.light);
    let [hm, h95, hx] = spread(&n.heavy);
    format!(
        "{} frames while pressed ({:.0} a second), {am:.0} ms apart (median), {ax:.0} at most; a frame's GPU \
         while {gx:.0} ms at most; {sm:.0} submissions a frame (median), {sx:.0} at most; pen to paint {lm:.0} \
         ms lightly (median), {hm:.0} ms pressed (median), {h95:.0} (95th), {hx:.0} at most; {} samples never \
         painted; all laid {:.0} ms after the lift",
        pressed.len(),
        pressed.len() as f64 / heavy.max(1e-3),
        n.unpainted,
        n.laid_after_ms
    )
}

/// A reporter's watercolour dual brush 587 px across, a stroke begun as strokes often are, a few
/// light stamps and the pen resting a moment, then pressed and fast, after a stroke of the same
/// brush, on a GPU modelled as their tablet's ([`xclipse_540`]), through the render loop as on the
/// tablet (see [`light_then_heavy`]). The render of the light stamps was seen done only as the
/// next began, after the rest: its rate, its work over that wait, a small part of what the GPU gets
/// through; the frame after still laid what the GPU was seen to keep up with, but cut by that rate
/// into a submission for each million of work, each a pass and a copy over the squares about its
/// stamps (the reporter's log: 38 in a frame of 26.7M). Now no frame of the stroke sends more than
/// 8 submissions (as it was: 8 at least and twice as many, which shows the model brings the cut
/// about), the heavy part's pen to paint (to the GPU done with the frame laying a sample's stamps)
/// is shorter at the 95th percentile, the stroke is all laid sooner after the lift, and it comes out
/// the same byte for byte either way. Printed: each way's frames, submissions and pen to paint.
#[test]
fn a_heavy_glaze_after_a_light_start_on_a_modelled_tablet_comes_in_few_pieces_and_sooner() {
    let (light, heavy) = (0.4, 1.2);
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    if gpu.is_gl() || !gpu.check_carry() {
        return eprintln!("skipped: its parts aren't carried here");
    }
    let was = light_then_heavy(gpu, Some(xclipse_540()), 587.0, (light, heavy), (true, false));
    let Ok(gpu) = Gpu::headless() else { return };
    let now = light_then_heavy(gpu, Some(xclipse_540()), 587.0, (light, heavy), (false, false));
    println!("as it was: {}", natural_said(&was, light, heavy));
    println!("now:       {}", natural_said(&now, light, heavy));
    let most = |n: &Natural| stroke_frames(n).iter().map(|f| f.sent).max().unwrap_or(0);
    // (how fine the light render's rate cut the frames after goes by the clock about the pen's
    // rest: 10 to 28 submissions a frame at most, as it was, on this machine)
    assert!(
        most(&was) >= 8 && most(&was) >= 2 * most(&now),
        "as it was, {} submissions a frame at most ({} now): the model never cut a frame fine",
        most(&was),
        most(&now)
    );
    assert!(most(&now) <= 8, "{} submissions in a frame", most(&now));
    let (was_heavy, now_heavy) = (spread(&was.heavy), spread(&now.heavy));
    assert!(now.unpainted == 0 && !now.heavy.is_empty(), "{} samples never painted", now.unpainted);
    println!(
        "pen to paint pressed {:.2} of what it was (95th percentile; median {:.2}), all laid after the lift {:.2} of it",
        now_heavy[1] / was_heavy[1].max(1e-3),
        now_heavy[0] / was_heavy[0].max(1e-3),
        now.laid_after_ms / was.laid_after_ms.max(1e-3)
    );
    // (the 95th percentile: cut fine, a stroke's first pressed samples were sometimes laid sooner
    // as it was, its median the lower, while the rest waited seconds longer: 2.4 s at the median and
    // 19.5 s at the 95th percentile as it was, 7.2 and 7.7 s now)
    assert!(
        now_heavy[1] < was_heavy[1],
        "pen to paint {:.0} ms pressed (95th percentile), {:.0} as it was",
        now_heavy[1],
        was_heavy[1]
    );
    assert!(
        now.laid_after_ms < was.laid_after_ms,
        "all laid {:.0} ms after the lift, {:.0} as it was",
        now.laid_after_ms,
        was.laid_after_ms
    );
    let apart = was.layer.iter().zip(&now.layer).filter(|(a, b)| a != b).count();
    assert!(was.layer.iter().skip(3).step_by(4).any(|&a| a > 0), "the stroke laid nothing");
    assert_eq!(apart, 0, "{apart} channels apart from the stroke as it was laid");
}

/// [`light_then_heavy`]'s stroke on the system's software GPU, whose time goes into each pixel
/// shaded and copied as a tablet's does (its real clock, no model), or on this machine's GPU
/// modelled as `NATURAL_MODEL` says (`dry,pass,render`: see [`SlowModel`]): each way's frames,
/// submissions and pen to paint, printed. Run alone with `--ignored --nocapture`; `NATURAL_SIZE`
/// (px across, 236 unless said), `NATURAL_LIGHT` and `NATURAL_HEAVY` (seconds, 0.4 and 0.5),
/// `NATURAL_WAYS` (`was,now`), `NATURAL_OVERLAP` (1: frames overlap after light ones, as on a weak
/// GPU; else one at a time).
#[test]
#[ignore = "a timing on the software GPU: run alone with --ignored --nocapture"]
fn a_heavy_glaze_after_a_light_start_on_the_software_gpu() {
    let env = |name: &str, default: f64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default);
    let (size, light, heavy) =
        (env("NATURAL_SIZE", 236.0) as f32, env("NATURAL_LIGHT", 0.4), env("NATURAL_HEAVY", 0.5));
    let ways = std::env::var("NATURAL_WAYS").unwrap_or_else(|_| "was,now".to_owned());
    let overlap = env("NATURAL_OVERLAP", 0.0) > 0.5;
    let model = std::env::var("NATURAL_MODEL").ok().map(|m| {
        let v: Vec<f64> = m.split(',').filter_map(|v| v.parse().ok()).collect();
        let at = |i: usize, default: f64| v.get(i).copied().unwrap_or(default);
        SlowModel { dry_rate: at(0, 1.5e6), pass_rate: at(1, 600_000.0), render_ms: at(2, 8.0), ..xclipse_540() }
    });
    let mut layers = Vec::new();
    for way in ways.split(',') {
        let gpu = if model.is_some() { Gpu::headless() } else { Gpu::headless_software() };
        let Ok(gpu) = gpu else { return eprintln!("skipped: no such GPU") };
        let n = light_then_heavy(gpu, model, size, (light, heavy), (way == "was", overlap));
        println!("{size} px, {way}: {}", natural_said(&n, light, heavy));
        layers.push(n.layer);
    }
    if let [a, b] = &layers[..] {
        println!("{} channels apart", a.iter().zip(b).filter(|(a, b)| a != b).count());
    }
}

/// What [`smoothed_chalk`]'s stroke came to: the frames shown a second while it was drawn and the most
/// of them apart (ms), when it was all laid from the lift (the GPU done), ms, the GPU's time over all
/// the stamps laid for it, ms over a millisecond of it, and the layer it left.
struct Chalk {
    frames: f64,
    apart_most_ms: f64,
    laid_after_ms: f64,
    load: f64,
    layer: Vec<u8>,
}

/// A phone's Adreno 710 at a reporter's chalk brush 229 px across (Discord): some 0.45 ms of its time
/// over the stamps of a millisecond of their stroke laid once, as their log's after-lift times have it,
/// of [`smoothed_chalk`]'s stroke here (its brush's stamps 3.15 px apart at 2 px a millisecond, each
/// 106,000 work); 4 ms a frame besides.
fn adreno_710() -> SlowModel {
    SlowModel {
        in_place_rate: 15e6,
        dry_rate: 2.0 / 3.15 * 106_000.0 / 0.45,
        render_ms: 4.0,
        pass_rate: f64::INFINITY,
        queue_ms: None,
    }
}

/// A finger's stroke (120 samples a second) with a brush 229 px across, its stamps as close as they go, smoothed by 82% and not tapered, up and down a phone's canvas (1080 x
/// 2340) at 2 px a millisecond for 2 s, on a GPU as `model` says, the render loop drawing as the
/// samples come; then frames until it is all laid. `paced`: its tip laid as it is now, else whole each
/// frame and left queued as it was.
fn smoothed_chalk(gpu: Gpu, model: SlowModel, paced: bool) -> Chalk {
    use procraft_engine::brush::{Brush, Rendering, Taper};
    const RATE: f64 = 120.0;
    let size = (1080u32, 2340u32);
    let s = CanvasSession::new(size.0, size.1);
    {
        let mut st = s.shared.lock();
        st.window_size = size;
        st.view = Some(View::fit(size, size));
        st.gpu = Some(gpu.clone());
        st.ensure_canvas();
        *st.brush_mut(crate::ToolKind::Paint).expect("a brush") = Brush {
            spacing: 0.01,
            streamline: 0.82,
            pen_taper: Taper::NONE,
            touch_taper: Taper::NONE,
            rendering: Rendering::BuildUp,
            max_size: 400.0,
            ..Brush::round_pen()
        };
    }
    s.shared.set_touch_mail_on(true);
    let brush = s.shared.lock().brush(crate::ToolKind::Paint).clone();
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        if brush.diameter(mid) < 229.0 { lo = mid } else { hi = mid }
    }
    assert!((brush.diameter(hi) - 229.0).abs() < 1.0, "{} px across", brush.diameter(hi));
    s.set_brush_size(hi);
    s.set_color(0.0, 0.0, 0.0);
    s.shared.lock().canvas.as_mut().expect("a canvas").set_own_tips_paced(paced);
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("window"),
        size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let began = Instant::now();
    let (tx, rx) = std::sync::mpsc::channel::<(Framed, procraft_gpu::Sent)>();
    let mut window = TimedScreen {
        inner: SlowScreen {
            in_flight: crate::frame_loop::InFlight::new(false),
            ..SlowScreen::new(texture, gpu.clone(), true)
        },
        shared: Arc::clone(&s.shared),
        began,
        frames: tx,
    };
    {
        let mut st = s.shared.lock();
        st.reconfigure = true;
        st.needs_frame = true;
        st.frame_spacing = crate::frame::frame_spacing(60.0);
    }
    let shared = Arc::clone(&s.shared);
    let render = std::thread::Builder::new()
        .name("render".into())
        .spawn(move || {
            crate::frame_loop::draw_loop(&shared, &mut window, || {});
        })
        .unwrap();
    crate::tests::settled(&s);
    procraft_gpu::model_slow(&gpu.device, Some(model));
    let seconds = 2.0;
    let sample = |k: usize| {
        let ms = k as f64 * 1e3 / RATE;
        // (1600 px up, then down, and slowly across)
        let way = (2.0 * ms) % 3200.0;
        PenSample {
            x: (250.0 + 0.28 * ms) as f32,
            y: (370.0 + if way < 1600.0 { way } else { 3200.0 - way }) as f32,
            pressure: 1.0,
            tilt: 0.0,
            orientation: 0.0,
            time_ms: 50_000.0 + ms,
            roll: 0.0,
        }
    };
    let total = (seconds * RATE) as usize;
    let (arrived, laid_after_ms) = stroke_by((PointerKind::Finger, RATE), &s, &gpu, &sample, total, began);
    procraft_gpu::model_slow(&gpu.device, None);
    {
        let mut st = s.shared.lock();
        st.stop = true;
        s.shared.wake.notify_all();
    }
    render.join().unwrap();
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
    let (from, to) = (arrived[0], arrived[arrived.len() - 1]);
    let frames: Vec<Framed> = rx.iter().map(|(f, _)| f).filter(|f| f.shown_ms >= from).collect();
    let shown: Vec<f64> = frames.iter().map(|f| f.shown_ms).filter(|&at| at <= to).collect();
    let apart = shown.windows(2).map(|w| w[1] - w[0]).fold(0.0, f64::max);
    let load = frames.iter().map(|f| f.work as f64).sum::<f64>() / model.dry_rate / (seconds * 1e3);
    let current = s.layers().iter().find(|l| l.current).map_or(0, |l| l.id);
    let layer = s.shared.lock().layer_pixels(procraft_engine::document::LayerId(current)).unwrap();
    Chalk { frames: shown.len() as f64 / seconds, apart_most_ms: apart, laid_after_ms, load, layer }
}

/// A reporter's chalk brush, 229 px across and smoothed by 82%, drawn with a finger on a phone's GPU
/// ([`adreno_710`]), through the render loop (see [`smoothed_chalk`]): 8 frames a second in their log,
/// each laying the last 180 ms of the stroke anew as its tip, and more to lay long after the lift. Now
/// at least three times the frames, all laid sooner after the lift; the stroke comes out the same.
/// Printed: the frames a second, the most apart, how long after the lift it was all laid, and the GPU's
/// time over its stamps, as it was and as it is.
#[test]
fn a_big_smoothed_brush_on_a_modelled_adreno_710_keeps_its_frames() {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    let was = smoothed_chalk(gpu, adreno_710(), false);
    let Ok(gpu) = Gpu::headless() else { return };
    let is = smoothed_chalk(gpu, adreno_710(), true);
    for (when, c) in [("was", &was), ("is", &is)] {
        println!(
            "as it {when}: {:.0} frames a second, {:.0} ms apart at most; all laid {:.0} ms after the lift; {:.2} ms of \
             the GPU over its stamps a millisecond of it",
            c.frames, c.apart_most_ms, c.laid_after_ms, c.load
        );
    }
    assert!(was.layer == is.layer, "the stroke came out otherwise");
    assert!(is.layer.iter().any(|&v| v > 200), "it laid nothing");
    // (the model brings the lag about: the GPU at its stamps all the while, 13 frames a second here, 8
    // in their log)
    assert!(
        was.load > 0.9 && was.frames < 20.0,
        "as it was, {:.0} frames a second, the GPU at it {:.2} of the while: no lag to see here",
        was.frames,
        was.load
    );
    assert!(is.frames >= 3.0 * was.frames, "{:.0} frames a second against {:.0}", is.frames, was.frames);
    assert!(is.laid_after_ms < was.laid_after_ms, "{:.0} ms after the lift", is.laid_after_ms);
}
