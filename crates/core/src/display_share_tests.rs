//! The display's pipelines (one for each average it takes of the canvas pixels under a screen
//! pixel, picked by the zoom: see the GPU crate's `display_pipeline`) as artworks are opened one
//! after another on a phone (Discord, 12-18): a Galaxy A36's (an Adreno 710, its compiled pipelines
//! not kept between runs) took 45 to 50 ms over each, made by the frame that first wanted it. Each
//! canvas made its own: every artwork's first frame held the canvas 144 to 188 ms, and its first
//! frame at each new zoom (under 100%, a third, a quarter and past) 54 to 94 ms, in every artwork
//! opened. Now each is made once on the device, and every canvas takes it from there.

// (the helpers too are the test's)
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use procraft_engine::geom::Affine;
use procraft_engine::profile::Profile;
use procraft_engine::view::View;
use procraft_gpu::{Gpu, wgpu};

use crate::CanvasSession;

/// The phone's screen, pixels, and the canvas made its size.
const PHONE: (u32, u32) = (1080, 2340);

/// What making a display pipeline took that phone, ms (its log: the canvas's first two 44 to 50 ms
/// apart).
const MS_A_PIPELINE: f64 = 47.0;

/// Zooms that take each of the display's averages of the canvas: 100% and closer, a little under
/// (two canvas pixels a screen pixel at most), under half, under a third, just past a quarter, and
/// a fifth.
const ZOOMS: [f32; 6] = [1.0, 0.75, 0.45, 0.3, 0.249, 0.2];

/// An artwork the phone's screen size opened on `gpu` and shown at each of [`ZOOMS`], a frame each:
/// how many display pipelines its frames made.
fn shown_at_each_zoom(gpu: &Gpu) -> u64 {
    let s = CanvasSession::new(PHONE.0, PHONE.1);
    {
        let mut st = s.shared.lock();
        st.window_size = PHONE;
        st.view = Some(View::fit(PHONE, PHONE));
        st.gpu = Some(gpu.clone());
        st.ensure_canvas();
    }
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
    let started = std::time::Instant::now();
    let made = |s: &CanvasSession| s.shared.lock().canvas.as_ref().map_or(0, |c| c.display_pipelines_made());
    let before = made(&s);
    for z in ZOOMS {
        let mut st = s.shared.lock();
        // zoomed about the screen's middle
        let (cx, cy) = (PHONE.0 as f32 / 2.0, PHONE.1 as f32 / 2.0);
        st.view = Some(View::from_affine(Affine { a: z, b: 0.0, c: 0.0, d: z, e: cx * (1.0 - z), f: cy * (1.0 - z) }));
        st.needs_frame = true;
        st.draw_frame(&view, wgpu::TextureFormat::Rgba8Unorm, PHONE, Profile::Srgb, started);
        drop(st);
        gpu.wait().unwrap();
    }
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
    made(&s) - before
}

/// An artwork opened after another on the same device, shown at the zooms the first was, makes no
/// display pipeline (each, on the phone, about 47 ms of the frame that wanted it): the first made
/// them. Before, every artwork made its own, at its first frame and at each new zoom.
#[test]
fn an_artwork_opened_after_another_makes_no_display_pipelines() {
    let gpu = match Gpu::headless() {
        Ok(gpu) => gpu,
        Err(e) => {
            eprintln!("skipped: {e}");
            return;
        }
    };
    let first = shown_at_each_zoom(&gpu);
    let second = shown_at_each_zoom(&gpu);
    let third = shown_at_each_zoom(&gpu);
    println!(
        "display pipelines made by the first artwork's frames: {first} ({:.0} ms on the phone); by the second's: \
         {second} ({:.0} ms); by the third's: {third}",
        first as f64 * MS_A_PIPELINE,
        second as f64 * MS_A_PIPELINE
    );
    // (six on the PC's own backend, three on OpenGL)
    assert!(first >= 2, "the first artwork made {first}");
    assert_eq!(second, 0, "the second artwork made {second}");
    assert_eq!(third, 0, "the third artwork made {third}");
}
