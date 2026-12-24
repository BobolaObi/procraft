//! The canvas zoomed out, kept as the screen shows it while the view stands still (`kept_view.rs`):
//! what a frame reads, and that what shows is the same to the byte as drawn anew.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use procraft_engine::document::Document;
use procraft_engine::geom::{IRect, Vec2};
use procraft_engine::stroke::Stamp;
use procraft_engine::view::View;
use procraft_gpu::{Canvas, GREY_LOOK, Gpu, ShownCost, StrokeStyle, StrokeTool, SurroundGrid, Target, wgpu};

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
            backdrop: None,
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
