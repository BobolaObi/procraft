//! The canvas zoomed out, kept as the screen shows it while the view stands still (`kept_view.rs`):
//! what a frame reads, and that what shows is the same to the byte as drawn anew. And a zoom's frames,
//! shown from smaller copies of the canvas (`copies.rs`), as every tablet shows them.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use procraft_engine::document::Document;
use procraft_engine::geom::{IRect, Vec2};
use procraft_engine::stroke::Stamp;
use procraft_engine::view::View;
use procraft_gpu::{Backdrop, Canvas, GREY_LOOK, Gpu, ShownCost, StrokeStyle, StrokeTool, SurroundGrid, Target, wgpu};

/// The zooms measured: 100%, and those of the reports and further out.
const ZOOMS: [f32; 6] = [1.0, 0.78, 0.52, 0.36, 0.24, 0.12];

fn gpu() -> Option<Gpu> {
    match Gpu::headless() {
        Ok(g) => Some(g),
        Err(e) => {
            eprintln!("skipped: {e}");
            None
        }
    }
}

/// Fails the test if the GPU reported validation errors by its end.
struct NoErrors<'a>(&'a Gpu);

impl Drop for NoErrors<'_> {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            assert_eq!(self.0.errors(), 0, "GPU validation errors");
        }
    }
}

/// A screen of `size` pixels.
fn screen(gpu: &Gpu, size: (u32, u32), format: wgpu::TextureFormat) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("screen"),
        size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

/// `texture`'s pixels, four bytes each as it keeps them.
fn read(gpu: &Gpu, texture: &wgpu::Texture) -> Vec<u8> {
    let (width, height) = (texture.width(), texture.height());
    let row = (width * 4).div_ceil(256) * 256;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("read"),
        size: u64::from(row) * u64::from(height),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(height) },
        },
        texture.size(),
    );
    gpu.queue.submit([encoder.finish()]);
    buffer.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
    gpu.flush();
    let mapped = buffer.slice(..).get_mapped_range().unwrap();
    mapped.chunks(row as usize).flat_map(|r| r[..width as usize * 4].iter().copied()).collect()
}

/// Opaque greys at random (premultiplied RGBA8) on a canvas of `size`, but where `at` gives a pixel.
fn noise(size: (u32, u32), at: impl Fn(u32, u32) -> Option<[u8; 4]>) -> Vec<u8> {
    let mut seed = 0x9e37_79b9_u32;
    (0..size.1)
        .flat_map(|y| (0..size.0).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let v = (seed >> 24) as u8;
            at(x, y).unwrap_or([v, v, v, 255])
        })
        .collect()
}

/// How a canvas is shown: its view, and what its target has of its own.
#[derive(Clone, Copy)]
struct Shown {
    view: View,
    surround: [f32; 3],
    grid: Option<SurroundGrid>,
    grey: bool,
}

/// `canvas` (of `doc`) shown as `shown` on `target`.
fn frame(gpu: &Gpu, canvas: &mut Canvas, doc: &mut Document, target: &wgpu::Texture, shown: Shown) {
    frame_behind(gpu, canvas, doc, target, shown, None);
}

/// [`frame`], with the frosted panels `glass` over it.
fn frame_behind(
    gpu: &Gpu,
    canvas: &mut Canvas,
    doc: &mut Document,
    target: &wgpu::Texture,
    shown: Shown,
    glass: Option<Backdrop<'_>>,
) {
    let view = target.create_view(&Default::default());
    canvas.render(
        gpu,
        doc,
        Some(Target {
            view: &view,
            format: target.format(),
            size: (target.width(), target.height()),
            to_screen: shown.view.to_screen(),
            surround: shown.surround,
            grid: shown.grid,
            selection: None,
            backdrop: glass,
            convert: None,
            lut: None,
            crisp_from: f32::INFINITY,
            look: shown.grey.then_some(GREY_LOOK),
            traced: true,
        }),
    );
}

/// A dot of the open stroke's.
fn dot(canvas: &mut Canvas, at: Vec2, radius: f32) {
    canvas.add_stamps(&[Stamp::round(at, radius, 1.0)]);
}

fn begin(canvas: &mut Canvas, doc: &Document) {
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.8, 0.1, 0.2], 1.0));
}

/// The bytes `a` and `b` differ in, and by how much at most.
fn apart(a: &[u8], b: &[u8]) -> (usize, u8) {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).fold((0, 0), |(n, most), (x, y)| (n + usize::from(x != y), most.max(x.abs_diff(*y))))
}

/// A stroke's frames over a canvas of the report's size (3067 by 4076, #632) at each of [`ZOOMS`],
/// the canvas covering the screen: shown from the kept picture, a frame reads 1.35 times a screen
/// pixel at most, all it draws into the picture with it, where drawn anew each takes the 4 to 16 of
/// its zoom's average; from copies of the composite, as a weak GPU shows it, and from the composite
/// itself, as others do. What shows is the same to the byte in every frame. A checkerboard of single
/// pixels still comes out as the grey between (#545): from copies within 3 levels of 255 from 52%
/// out. Printed: each zoom's reads a screen pixel, and how far off the checkerboard is.
#[test]
fn zoomed_out_a_stroke_s_frames_read_the_canvas_about_once_a_screen_pixel() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (canvas_size, size) = ((3067u32, 4076u32), (320u32, 400u32));
    let centre = Vec2::new(1533.3, 2037.7);
    // a checkerboard above the middle, hairlines below it
    let board = IRect::new(1370, 1850, 1520, 2020);
    let layer = noise(canvas_size, |x, y| {
        let (xi, yi) = (x as i32, y as i32);
        if xi >= board.x0 && xi < board.x1 && yi >= board.y0 && yi < board.y1 {
            let v = if (x + y) % 2 == 0 { 0 } else { 255 };
            return Some([v, v, v, 255]);
        }
        (yi >= 2040).then_some(if x % 7 == 0 || y % 11 == 0 { [0, 0, 0, 255] } else { [0; 4] })
    });
    let mut wrong = Vec::new();
    for copies in [true, false] {
        let mut made = [true, false].map(|keep| {
            let doc = Document::new(canvas_size.0, canvas_size.1);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            canvas.show_from_copies(copies);
            canvas.keep_shown(keep);
            canvas.put_layer(doc.current(), layer.clone());
            (canvas, doc, screen(&gpu, size, wgpu::TextureFormat::Rgba8Unorm))
        });
        for (nth, zoom) in ZOOMS.into_iter().enumerate() {
            let shown = Shown {
                view: View::centred(centre, zoom, 0.0, size).unwrap(),
                surround: [0.2, 0.2, 0.2],
                grid: None,
                grey: false,
            };
            let frames = 12;
            let mut reads = [0u64; 2];
            let mut taps = 0;
            let mut last = Vec::new();
            for k in -3..frames {
                for (canvas, doc, target) in &mut made {
                    if k == 0 {
                        begin(canvas, doc);
                    }
                    if k >= 0 {
                        dot(canvas, Vec2::new(1480.0 + k as f32 * 9.0, 2110.0 + (nth * 20 + k as usize) as f32), 10.0);
                    }
                    if k == frames - 1 {
                        canvas.end_stroke();
                    }
                    frame(&gpu, canvas, doc, target, shown);
                }
                let pictures = [0, 1].map(|i| read(&gpu, &made[i].2));
                let (n, by) = apart(&pictures[0], &pictures[1]);
                if n > 0 {
                    wrong.push(format!("copies {copies}, {zoom}, frame {k}: {n} bytes differ, by {by} at most"));
                }
                if k >= 0 {
                    let cost = [0, 1].map(|i| made[i].0.last_shown_cost());
                    reads = [reads[0] + cost[0].reads(), reads[1] + cost[1].reads()];
                    taps = cost[1].taps;
                }
                last.clone_from(&pictures[0]);
            }
            let screen_pixels = u64::from(size.0 * size.1) * frames as u64;
            let [kept, anew] = reads.map(|r| r as f64 / screen_pixels as f64);
            // how far from the grey between the checkerboard shows, 3 target pixels in from its sides
            let mut off = 0.0f32;
            for (i, px) in last.chunks(4).enumerate() {
                let at = |i: u32, side: u32, c: f32| c + (i as f32 + 0.5 - side as f32 / 2.0) / zoom;
                let (x, y) = (at(i as u32 % size.0, size.0, centre.x), at(i as u32 / size.0, size.1, centre.y));
                let edge = 3.0 / zoom;
                let inside = x > board.x0 as f32 + edge
                    && x < board.x1 as f32 - edge
                    && y > board.y0 as f32 + edge
                    && y < board.y1 as f32 - edge;
                if inside {
                    off = off.max((f32::from(px[0]) - 127.5).abs());
                }
            }
            println!(
                "{:?}, copies {copies}, {:.0}%: {kept:.3} reads a screen pixel kept, {anew:.3} anew ({taps} taps); a \
                 checkerboard's grey off by {off:.1} of 255",
                gpu.backend(),
                zoom * 100.0
            );
            assert!((anew - f64::from(taps)).abs() < 1e-9, "the canvas doesn't cover the screen: {anew}");
            let most = if taps == 1 { 1.0 } else { 1.35 };
            if kept > most {
                wrong.push(format!("copies {copies}, {zoom}: {kept:.3} reads a screen pixel, {most} at most"));
            }
            if copies && zoom <= 0.52 && off > 3.0 {
                wrong.push(format!("copies {copies}, {zoom}: the checkerboard's grey is off by {off}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The kept picture shows the canvas's edge, turned, over the surround's grid, see-through and
/// through a look, to the byte as drawn anew, in frame after frame of a stroke that runs off the
/// canvas's sides (each a part drawn straight onto the target, or drawn into the picture), in the
/// screen's plain and sRGB formats; and another surround or grid shows in the next frame.
#[test]
fn the_kept_picture_is_the_canvas_drawn_anew_to_the_byte() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (canvas_size, size) = ((513u32, 386u32), (200u32, 170u32));
    let layer = noise(canvas_size, |x, y| (x > 300 && y > 100).then_some([20, 40, 60, 90]));
    let mut wrong = Vec::new();
    let (mut parts, mut wholes) = (0, 0);
    for format in [wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureFormat::Rgba8UnormSrgb] {
        for (span, turned, copies) in [
            (1.3, 0.0, true),
            (1.97, 0.4, true),
            (2.7, -0.9, true),
            (3.93, 0.3, true),
            (7.0, 1.1, true),
            (1.6, 0.7, false),
            (2.7, 0.2, false),
            (3.5, -0.3, false),
            (4.05, 0.5, false),
            (6.0, 2.0, false),
        ] {
            let mut made = [true, false].map(|keep| {
                let mut doc = Document::new(canvas_size.0, canvas_size.1);
                doc.background_visible = false;
                let mut canvas = Canvas::new(&gpu, &doc).unwrap();
                canvas.show_from_copies(copies);
                canvas.keep_shown(keep);
                canvas.put_layer(doc.current(), layer.clone());
                begin(&mut canvas, &doc);
                (canvas, doc, screen(&gpu, size, format))
            });
            let grid = SurroundGrid { spacing: 9.0, width: 1.0, color: [0.4, 0.5, 0.6], ..Default::default() };
            let mut shown = Shown {
                view: View::centred(Vec2::new(256.0, 190.0), 1.0 / span, turned, size).unwrap(),
                surround: [51.0 / 255.0, 51.0 / 255.0, 60.0 / 255.0],
                grid: Some(grid),
                grey: turned > 1.0,
            };
            for k in 0..30 {
                if k == 24 {
                    shown.surround = [0.6, 0.6, 0.6];
                }
                for (canvas, doc, target) in &mut made {
                    // (off the left side and in again, then on over the right one)
                    dot(canvas, Vec2::new(-20.0 + k as f32 * 19.0, 330.0 - k as f32 * 9.0), 7.0);
                    frame(&gpu, canvas, doc, target, shown);
                }
                let (n, by) = apart(&read(&gpu, &made[0].2), &read(&gpu, &made[1].2));
                let cost: ShownCost = made[0].0.last_shown_cost();
                if cost.made > 0 {
                    if k == 2 || k == 26 {
                        wholes += 1;
                    } else {
                        parts += 1;
                    }
                }
                let kept = k >= 2 && !(24..26).contains(&k);
                assert_eq!(cost.kept > 0, kept, "{span}, frame {k}: {cost:?}");
                if n > 0 {
                    wrong.push(format!("{format:?}, {span}, copies {copies}, frame {k}: {n} bytes, by {by} at most"));
                }
            }
        }
    }
    println!("{:?}: {wholes} pictures made whole, {parts} drawn into again", gpu.backend());
    assert!(wrong.is_empty(), "{} frames differ: {:#?}", wrong.len(), &wrong[..wrong.len().min(12)]);
    assert!(wholes == 40 && parts >= 20, "{wholes} whole, {parts} drawn into again");
}

/// A GPU on which the kept picture draws nothing (as a PowerVR drew nothing of the canvas's display)
/// is found out before the canvas is first shown from it: the canvas is drawn anew each frame.
#[test]
fn a_kept_picture_that_draws_nothing_is_left() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (canvas_size, size) = ((512u32, 512u32), (200u32, 200u32));
    let layer = noise(canvas_size, |_, _| None);
    let pictures = [false, true].map(|blank| {
        let mut doc = Document::new(canvas_size.0, canvas_size.1);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        if blank {
            canvas.emulate_blank_kept_view();
        }
        canvas.put_layer(doc.current(), layer.clone());
        let target = screen(&gpu, size, wgpu::TextureFormat::Rgba8Unorm);
        let view = View::centred(Vec2::new(256.0, 256.0), 0.39, 0.0, size).unwrap();
        for _ in 0..5 {
            frame(&gpu, &mut canvas, &mut doc, &target, Shown { view, surround: [0.2; 3], grid: None, grey: false });
        }
        assert_eq!(canvas.keeps_shown(), !blank);
        assert_eq!(canvas.last_shown_cost().kept > 0, !blank, "{:?}", canvas.last_shown_cost());
        read(&gpu, &target)
    });
    assert_eq!(apart(&pictures[0], &pictures[1]), (0, 0));
}

/// What a frame that paints a dot costs on a tablet's screen (1600 by 2560) over a canvas of 3067
/// by 4076 at each of [`ZOOMS`], kept and drawn anew, from copies (as a weak GPU shows it) and from
/// the composite: 20 frames sent and waited for at once, the middle of 9 tries. Printed, held to
/// nothing. Run alone with `--ignored --nocapture`, on a tablet with its screen on.
#[test]
#[ignore]
fn a_view_at_rest_costs() {
    let Some(gpu) = gpu() else { return };
    let (canvas_size, size) = ((3067u32, 4076u32), (1600u32, 2560u32));
    let layer = noise(canvas_size, |_, _| None);
    println!("{} on {:?}", gpu.adapter.get_info().name, gpu.backend());
    for copies in [true, false] {
        let mut made = [true, false].map(|keep| {
            let doc = Document::new(canvas_size.0, canvas_size.1);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            canvas.show_from_copies(copies);
            canvas.keep_shown(keep);
            canvas.put_layer(doc.current(), layer.clone());
            (canvas, doc)
        });
        let target = screen(&gpu, size, wgpu::TextureFormat::Rgba8Unorm);
        for zoom in ZOOMS {
            let view = View::centred(Vec2::new(1533.0, 2038.0), zoom, 0.0, size).unwrap();
            let shown = Shown { view, surround: [0.2; 3], grid: None, grey: false };
            let ms = [0, 1].map(|i| {
                let (canvas, doc) = &mut made[i];
                begin(canvas, doc);
                for _ in 0..4 {
                    frame(&gpu, canvas, doc, &target, shown);
                }
                gpu.flush();
                let mut tries: Vec<f64> = (0..9)
                    .map(|n| {
                        let t = std::time::Instant::now();
                        for k in 0..20 {
                            dot(canvas, Vec2::new(1000.0 + k as f32 * 12.0, 1600.0 + n as f32 * 40.0), 10.0);
                            frame(&gpu, canvas, doc, &target, shown);
                        }
                        gpu.flush();
                        t.elapsed().as_secs_f64() * 50.0
                    })
                    .collect();
                canvas.end_stroke();
                tries.sort_by(f64::total_cmp);
                tries[tries.len() / 2]
            });
            println!("copies {copies}, {:.0}%: {:.3} ms a frame kept, {:.3} anew", zoom * 100.0, ms[0], ms[1]);
        }
    }
}

/// A canvas `size` pixels like a drawing: soft shading all over, hairlines a pixel or two wide in
/// ink across it at several slants, and patches of flat colour with hard sides.
fn drawing(size: (u32, u32)) -> Vec<u8> {
    noise(size, |x, y| {
        let (fx, fy) = (x as f32, y as f32);
        let hair = |a: f32, b: f32, every: f32, wide: f32| (fx * a + fy * b).rem_euclid(every) < wide;
        if hair(1.0, 0.0, 61.0, 1.0) || hair(0.31, 0.95, 47.0, 1.5) || hair(0.71, -0.71, 83.0, 2.0) {
            return Some([18, 16, 24, 255]);
        }
        if (x / 90 + y / 70) % 5 == 0 {
            return Some([210, 60, 40, 255]);
        }
        let shade = |k: f32| (150.0 + 70.0 * (fx * 0.011 * k).sin() * (fy * 0.013).cos()) as u8;
        Some([shade(1.0), shade(1.3), shade(0.7), 255])
    })
}

/// How a canvas is shown zoomed out: from its composite itself (a computer's strong GPU), from copies
/// at 4 taps (OpenGL ES, a weak GPU), or from finer ones (a tablet's strong GPU).
#[derive(Clone, Copy, PartialEq, Debug)]
enum From {
    Composite,
    Copies,
    FinerCopies,
}

/// A canvas of `layer`, `size` pixels, shown `from`.
fn canvas_shown(gpu: &Gpu, size: (u32, u32), layer: &[u8], from: From) -> (Canvas, Document) {
    let doc = Document::new(size.0, size.1);
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    match from {
        From::Composite => canvas.show_from_copies(false),
        From::Copies => canvas.show_from_copies(true),
        From::FinerCopies => canvas.show_from_fine_copies(),
    }
    canvas.put_layer(doc.current(), layer.to_vec());
    (canvas, doc)
}

/// The canvas about `centre` at `zoom`, turned by `turned`, on a screen of `size`.
fn about(centre: (f32, f32), zoom: f32, turned: f32, size: (u32, u32)) -> Shown {
    let view = View::centred(Vec2::new(centre.0, centre.1), zoom, turned, size).unwrap();
    Shown { view, surround: [0.2; 3], grid: None, grey: false }
}

/// The zoom at frame `k` of `frames` of a pinch from `from` to `to`, by as much each frame.
fn pinched(from: f32, to: f32, k: usize, frames: usize) -> f32 {
    from * (to / from).powf(k as f32 / (frames - 1) as f32)
}

/// A pinch out from 100% to 8% and in again, frame by frame, frosted panels over it: what a frame
/// reads of the canvas a screen pixel past 33%. From the composite itself 16 (32 in a sliver); from
/// finer copies, as a strong tablet shows it, 4 to 9 (13 in slivers), under half of that; from the 4
/// taps' copies 4 (8 in slivers). The copies are made once, a third of the canvas's pixels in all;
/// the second pinch makes none, the canvas not having changed. Printed.
#[test]
fn a_zoom_s_frames_read_half_as_much_of_the_canvas_from_copies() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (canvas_size, size) = ((3067u32, 4076u32), (320u32, 214u32));
    let layer = drawing(canvas_size);
    let target = screen(&gpu, size, wgpu::TextureFormat::Rgba8Unorm);
    let (panels, sliders) = ([[200.0, 10.0, 310.0, 200.0, 6.0, 1.0]], [[4.0, 40.0, 12.0, 170.0, 3.0, 1.0]]);
    let glass = Backdrop { regions: &panels, windows: &sliders, sigma: 9.0, window_sigma: 1.0 };
    let frames = 120;
    let [exact, coarse, fine] = [From::Composite, From::Copies, From::FinerCopies].map(|from| {
        let (mut canvas, mut doc) = canvas_shown(&gpu, canvas_size, &layer, from);
        let (mut past, mut taps, mut most) = (0u32, 0u32, 0u32);
        let mut made = Vec::new();
        for (out, to) in [(1.0, 0.08), (0.08, 1.0)] {
            for k in 0..frames {
                let zoom = pinched(out, to, k, frames);
                let shown = about((1533.0, 2038.0), zoom, 0.0, size);
                frame_behind(&gpu, &mut canvas, &mut doc, &target, shown, Some(glass));
                let cost = canvas.last_shown_cost();
                assert_eq!((cost.kept, cost.made), (0, 0), "a picture kept while the view moves");
                if zoom < 1.0 / 3.0 {
                    (past, taps, most) = (past + 1, taps + cost.taps, most.max(cost.taps));
                }
            }
            made.push(canvas.copied_pixels());
        }
        let mean = f64::from(taps) / f64::from(past);
        println!(
            "{:?}, {from:?}: {mean:.2} taps a screen pixel past 33%, {most} at most; copies' pixels made {made:?} of \
             the canvas's {}",
            gpu.backend(),
            canvas_size.0 * canvas_size.1
        );
        if from != From::Composite {
            let third = u64::from(canvas_size.0 * canvas_size.1) * 34 / 100;
            assert!(made[0] <= third && made[1] == made[0], "{made:?}");
        }
        (mean, most)
    });
    assert!(coarse.0 <= 4.5 && coarse.1 <= 8, "{coarse:?}");
    assert!(fine.0 <= 8.0 && fine.1 <= 13, "{fine:?}");
    assert!(exact.0 >= 2.0 * fine.0, "{exact:?} {fine:?}");
}

/// When a zoom ends nothing changes on the screen: the frames after its last one, the view at rest
/// (drawn as before, then the kept picture made, then read), show the same to the byte, frosted glass
/// and all, upright and turned, at 50%, 33% and 25% and between, just short of a copy's blend and in it.
#[test]
fn when_a_zoom_ends_the_canvas_goes_on_showing_the_same() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (canvas_size, size) = ((1201u32, 903u32), (240u32, 200u32));
    let target = screen(&gpu, size, wgpu::TextureFormat::Rgba8Unorm);
    let layer = drawing(canvas_size);
    let (panels, sliders) = ([[140.0, 10.0, 230.0, 190.0, 6.0, 1.0]], [[4.0, 40.0, 24.0, 170.0, 3.0, 1.0]]);
    let glass = Backdrop { regions: &panels, windows: &sliders, sigma: 9.0, window_sigma: 3.0 };
    let mut ends = 0;
    for from in [From::Copies, From::FinerCopies] {
        let (mut canvas, mut doc) = canvas_shown(&gpu, canvas_size, &layer, from);
        for turned in [0.0, 0.37] {
            for end in [0.78f32, 0.51, 0.5, 0.49, 0.39, 0.337, 1.0 / 3.0, 0.3, 0.256, 0.25, 0.168, 0.125, 0.1] {
                let shown = |zoom: f32| about((600.3, 451.7), zoom, turned, size);
                for k in 0..6 {
                    let at = shown(pinched(end * 1.2, end, k, 6));
                    frame_behind(&gpu, &mut canvas, &mut doc, &target, at, Some(glass));
                }
                let moving = read(&gpu, &target);
                let mut kept = false;
                for rest in 1..=4 {
                    frame_behind(&gpu, &mut canvas, &mut doc, &target, shown(end), Some(glass));
                    kept |= canvas.last_shown_cost().kept > 0;
                    let off = apart(&moving, &read(&gpu, &target));
                    assert_eq!(off, (0, 0), "{from:?}, {end}, turned {turned}, {rest} frames on");
                }
                assert!(kept, "{end}: never shown from the kept picture");
                ends += 1;
            }
        }
    }
    println!("{:?}: {ends} zooms ended, each showing on what it showed", gpu.backend());
}

/// A drawing shown as a strong tablet shows it, from finer copies, against the composite itself
/// (whose average is exact to 4 canvas pixels a screen pixel), upright and turned: the very same to
/// 34%; past that a mean of 2 levels of 255 a colour at most, never more than 36 (at a
/// hairline of 234 levels' side), and as much ink in all, to a quarter of a level (8 bits
/// round halves up, an eighth more in the mean of four pixels: once in a copy, once on the screen). The 4 taps' copies are printed beside:
/// up to 72 levels off at 45%, 86 turned at 50%.
#[test]
fn from_finer_copies_a_drawing_shows_as_from_the_canvas_itself() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (canvas_size, size) = ((1201u32, 903u32), (220u32, 170u32));
    let target = screen(&gpu, size, wgpu::TextureFormat::Rgba8Unorm);
    let layer = drawing(canvas_size);
    let mut made = [From::Composite, From::Copies, From::FinerCopies]
        .map(|from| (from, canvas_shown(&gpu, canvas_size, &layer, from)));
    let mut wrong = Vec::new();
    for turned in [0.0, 0.37] {
        for span in [1.6f32, 1.97, 2.0, 2.2, 2.56, 2.94, 2.97, 3.0, 3.2, 3.5, 3.97, 4.0] {
            let shown = about((600.3, 451.7), 1.0 / span, turned, size);
            let [exact, coarse, fine] = [0, 1, 2].map(|i| {
                let (_, (canvas, doc)) = &mut made[i];
                frame(&gpu, canvas, doc, &target, shown);
                read(&gpu, &target)
            });
            let [_, (mean, most, ink)] = [("copies", &coarse), ("finer copies", &fine)].map(|(name, ours)| {
                let (_, most) = apart(ours, &exact);
                let off = |f: fn(f64) -> f64| {
                    // (the colours: alpha is whole everywhere)
                    let colours = ours.iter().zip(&exact).enumerate().filter(|(i, _)| i % 4 != 3);
                    let all: f64 = colours.map(|(_, (a, b))| f(f64::from(*a) - f64::from(*b))).sum();
                    all / (ours.len() / 4 * 3) as f64
                };
                let (mean, ink) = (off(f64::abs), off(|d| d).abs());
                println!(
                    "{:?}, {:.0}%, turned {turned}, {name}: {mean:.3} levels apart, {most} at most, {ink:.4} in all",
                    gpu.backend(),
                    100.0 / span
                );
                (mean, most, ink)
            });
            let same = span <= 2.94;
            if (same && most > 0) || mean > 2.0 || most > 36 || ink > 0.25 {
                wrong.push((turned, span, mean, most, ink));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// Zoomed through where a finer copy blends into the next (2.95 to 3 canvas pixels a screen pixel, 5.9
/// to 6, 11.8 to 12) and where its taps go from 4 to 9 (4 and 8), nothing jumps: noise a pixel apart
/// shows within 3 levels just short of each and just past it.
#[test]
fn zooming_through_the_finer_copies_nothing_jumps() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (canvas_size, size) = ((512u32, 512u32), (64u32, 64u32));
    let layer = noise(canvas_size, |x, y| {
        let v = (x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77)).wrapping_mul(0xC2B2_AE35);
        let v = ((v ^ (v >> 15)).wrapping_mul(0x27D4_EB2F) >> 24) as u8;
        Some([v, v, v, 255])
    });
    let target = screen(&gpu, size, wgpu::TextureFormat::Rgba8Unorm);
    let (mut canvas, mut doc) = canvas_shown(&gpu, canvas_size, &layer, From::FinerCopies);
    let jumps = [2.95f32, 3.0, 4.0, 5.9, 6.0, 8.0, 11.8, 12.0].map(|span| {
        let [short, past] = [0.9999f32, 1.0001].map(|by| {
            frame(&gpu, &mut canvas, &mut doc, &target, about((256.37, 255.71), 1.0 / (span * by), 0.0, size));
            read(&gpu, &target)
        });
        (span, apart(&short, &past).1)
    });
    println!("{:?}: across each, levels at most: {jumps:?}", gpu.backend());
    assert!(jumps.iter().all(|&(_, most)| most <= 3), "{jumps:?}");
}

/// The frosted glass over a drawing, read from the 4 taps' copies on every tablet, shows as read from
/// the composite: the sliders' (its blur 4 screen pixels wide) within 4 levels. The panels' far
/// smaller picture, whose 16 taps of the composite miss pixels, is printed. From 80% to 25%.
#[test]
fn glass_read_from_copies_shows_as_read_from_the_canvas_itself() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (canvas_size, size) = ((1601u32, 1203u32), (240u32, 200u32));
    let target = screen(&gpu, size, wgpu::TextureFormat::Rgba8Unorm);
    let layer = drawing(canvas_size);
    let (panels, sliders) = ([[130.0, 10.0, 230.0, 190.0, 6.0, 1.0]], [[10.0, 20.0, 90.0, 180.0, 6.0, 1.0]]);
    let glass = Backdrop { regions: &panels, windows: &sliders, sigma: 40.0, window_sigma: 3.8 };
    let mut made = [From::Composite, From::FinerCopies].map(|from| canvas_shown(&gpu, canvas_size, &layer, from));
    let mut most = 0;
    for zoom in [0.8f32, 0.6, 0.5, 0.45, 0.39, 0.3, 0.25] {
        let [exact, ours] = [0, 1].map(|i| {
            let (canvas, doc) = &mut made[i];
            frame_behind(&gpu, canvas, doc, &target, about((800.3, 601.7), zoom, 0.0, size), Some(glass));
            read(&gpu, &target)
        });
        // (short of its rounded corners, outside which the canvas itself shows)
        let within = |[x0, y0, x1, y1, round, _]: [f32; 6]| {
            let (y0, y1) = (y0 + round + 1.0, y1 - round - 1.0);
            let row =
                |px: &[u8], y: u32| px[((y * size.0 + x0 as u32) * 4) as usize..][..(x1 - x0) as usize * 4].to_vec();
            (y0 as u32..y1 as u32).map(|y| apart(&row(&ours, y), &row(&exact, y)).1).max().unwrap()
        };
        let (slider, panel) = (within(sliders[0]), within(panels[0]));
        println!(
            "{:?}, {:.0}%: sliders' glass {slider} levels apart at most, panels' {panel}",
            gpu.backend(),
            zoom * 100.0
        );
        most = most.max(slider);
    }
    assert!(most <= 4, "{most} levels");
}

/// A canvas the GPU has no room to copy smaller is shown from its composite, the same as without
/// copies, no error left; and one whose memory is trimmed lets its copies go and shows the same, made
/// again.
#[test]
fn copies_there_is_no_room_for_are_done_without_and_a_trim_lets_them_go() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (canvas_size, size) = ((1024u32, 768u32), (220u32, 170u32));
    let target = screen(&gpu, size, wgpu::TextureFormat::Rgba8Unorm);
    let layer = drawing(canvas_size);
    let shown = about((500.0, 380.0), 0.3, 0.0, size);
    let canvas_with = |from: From, no_room: bool| {
        let (mut canvas, mut doc) = canvas_shown(&gpu, canvas_size, &layer, from);
        if no_room {
            canvas.emulate_no_room_for_copies();
        }
        frame(&gpu, &mut canvas, &mut doc, &target, shown);
        let picture = read(&gpu, &target);
        (canvas, doc, picture)
    };
    let (_, _, exact) = canvas_with(From::Composite, false);
    let (canvas, _, without) = canvas_with(From::FinerCopies, true);
    assert!(!canvas.shows_from_copies(), "goes on asking for copies there is no room for");
    assert_eq!(apart(&exact, &without), (0, 0));
    let (mut canvas, mut doc, from_copies) = canvas_with(From::FinerCopies, false);
    let held = canvas.texture_bytes();
    canvas.let_go_of_spares();
    let trimmed = canvas.texture_bytes();
    assert!(held - trimmed >= 512 * 384 * 4, "{held} bytes held, {trimmed} trimmed");
    frame(&gpu, &mut canvas, &mut doc, &target, shown);
    assert_eq!(canvas.last_copies_read(), Some((1, false)));
    assert_eq!(apart(&from_copies, &read(&gpu, &target)), (0, 0));
}

/// What a pinch's frame costs on a big tablet's screen (3200 by 2136) over a canvas of 4096 by 4096,
/// a panel's frosted glass and the sliders' over it, from the composite itself, from finer copies and
/// from the 4 taps': 60 frames of a pinch from 100% to 15% sent and waited for ten at a time, in turns,
/// the middle of 7 pinches at each stretch of the zoom; and what the first frame at 30% costs, its
/// copies made. Printed, held to nothing. Run alone with `--ignored --nocapture`.
#[test]
#[ignore]
fn a_pinch_costs() {
    let Some(gpu) = gpu() else { return };
    let (canvas_size, size) = ((4096u32, 4096u32), (3200u32, 2136u32));
    let layer = drawing(canvas_size);
    let target = screen(&gpu, size, wgpu::TextureFormat::Rgba8Unorm);
    println!("{} on {:?}", gpu.adapter.get_info().name, gpu.backend());
    let panels = [[2300.0, 120.0, 3160.0, 1900.0, 30.0, 1.0]];
    let sliders = [[20.0, 600.0, 100.0, 1040.0, 20.0, 1.0], [20.0, 1100.0, 100.0, 1540.0, 20.0, 1.0]];
    let glass = Backdrop { regions: &panels, windows: &sliders, sigma: 47.0, window_sigma: 3.8 };
    let at = |zoom: f32| about((2048.0, 2048.0), zoom, 0.0, size);
    let ways = [From::Composite, From::FinerCopies, From::Copies];
    let mut made = ways.map(|from| canvas_shown(&gpu, canvas_size, &layer, from));
    for (from, (canvas, doc)) in ways.iter().zip(&mut made) {
        frame_behind(&gpu, canvas, doc, &target, at(1.0), Some(glass));
        // (every pipeline made, and every copy, then the copies let go)
        for k in 0..60 {
            frame_behind(&gpu, canvas, doc, &target, at(pinched(1.0, 0.15, k, 60)), Some(glass));
        }
        gpu.flush();
        let held = canvas.texture_bytes();
        canvas.let_go_of_spares();
        let copies = held - canvas.texture_bytes();
        frame_behind(&gpu, canvas, doc, &target, at(1.0), Some(glass));
        gpu.flush();
        let firsts = [0.3, 0.31].map(|zoom| {
            let t = std::time::Instant::now();
            frame_behind(&gpu, canvas, doc, &target, at(zoom), Some(glass));
            gpu.flush();
            t.elapsed().as_secs_f64() * 1e3
        });
        let mb = copies as f64 / 1048576.0;
        println!("{from:?}: the first frame at 30% {:.2} ms, the next {:.2}; {mb:.1} MB let go", firsts[0], firsts[1]);
    }
    for glassy in [true, false] {
        let mut ms = [const { [const { Vec::new() }; 6] }; 3];
        for _ in 0..7 {
            for ((canvas, doc), ms) in made.iter_mut().zip(&mut ms) {
                for (stretch, ms) in ms.iter_mut().enumerate() {
                    let t = std::time::Instant::now();
                    for k in 0..10 {
                        let shown = at(pinched(1.0, 0.15, stretch * 10 + k, 60));
                        frame_behind(&gpu, canvas, doc, &target, shown, glassy.then_some(glass));
                    }
                    gpu.flush();
                    ms.push(t.elapsed().as_secs_f64() * 100.0);
                }
            }
        }
        let middle = ms.map(|way| {
            way.map(|mut ms| {
                ms.sort_by(f64::total_cmp);
                ms[ms.len() / 2]
            })
        });
        let [exact, fine, coarse] = &middle;
        for (stretch, ((exact, fine), coarse)) in exact.iter().zip(fine).zip(coarse).enumerate() {
            let [from, to] = [0, 9].map(|k| pinched(1.0, 0.15, stretch * 10 + k, 60) * 100.0);
            println!(
                "glass {glassy}, {from:.0}% to {to:.0}%: {exact:.2} ms a frame, {fine:.2} from finer copies, {coarse:.2} \
                 from copies"
            );
        }
    }
}
