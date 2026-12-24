//! The canvas on a real GPU (skipped where the machine has none).
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use procraft_engine::brush::{Brush, Rendering, Shape, Source, Taper};
use procraft_engine::document::Document;
use procraft_engine::geom::{Homography, Vec2};
use procraft_engine::input::{Pointer, Sample};
use procraft_engine::profile::Profile;
use procraft_engine::stroke::{PickUp, Warp, WarpKind};
use procraft_engine::stroke::{Stamp, StrokeBuilder, Tint};
use procraft_engine::textures::TEXTURE_SIZE;
use procraft_engine::view::View;
use procraft_gpu::{Backdrop, Canvas, Gpu, Resample, StrokeStyle, StrokeTool, SurroundGrid, Target, TipKind, wgpu};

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

fn style(tool: StrokeTool, opacity: f32) -> StrokeStyle {
    StrokeStyle::new(tool, [0.0; 3], opacity)
}

fn pixel(px: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * width + x) * 4) as usize;
    [px[i], px[i + 1], px[i + 2], px[i + 3]]
}

fn dot(at: Vec2, radius: f32) -> Stamp {
    Stamp::round(at, radius, 1.0)
}

#[test]
fn paint_undo_redo() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_composite(&gpu).unwrap(), 64, 32, 32), [255, 255, 255, 255]);

    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(32.0, 32.0), 8.0)]);
    canvas.render(&gpu, &mut doc, None);
    // drawn live, before the stroke ends
    assert_eq!(pixel(&canvas.read_composite(&gpu).unwrap(), 64, 32, 32), [0, 0, 0, 255]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_composite(&gpu).unwrap();
    assert_eq!(pixel(&px, 64, 32, 32), [0, 0, 0, 255]);
    assert_eq!(pixel(&px, 64, 2, 2), [255, 255, 255, 255]);
    assert_eq!(pixel(&canvas.read_layer(&gpu, doc.current()).unwrap(), 64, 32, 32), [0, 0, 0, 255]);
    assert!(canvas.can_undo());

    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_composite(&gpu).unwrap(), 64, 32, 32), [255, 255, 255, 255]);
    assert!(canvas.can_redo());
    canvas.redo();
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_composite(&gpu).unwrap(), 64, 32, 32), [0, 0, 0, 255]);
}

/// Queue snapshots of a red stroke on white before reading them, so a CPU wait between frames
/// cannot hide the flicker. Transparent regions reveal the dark surround grid in the displayed row.
#[test]
fn painting_frames_keep_the_rest_of_the_canvas_visible() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    if gpu.device.limits().max_texture_dimension_2d < 2880 {
        return;
    }
    let size = (1440, 960);
    let format = wgpu::TextureFormat::Bgra8Unorm;
    let (target, view) = window_target(&gpu, size, format);
    let mut doc = Document::new(2880, 1920);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let to_screen = View::centred(Vec2::new(1440.0, 960.0), 0.5, 0.0, size).unwrap().to_screen();
    let frames = 48;
    let row = (2880_u64 * 4).next_multiple_of(512); // D3D12 texture placement alignment
    let shots = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("painting frames"),
        size: frames * 2 * row,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let red = StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0);
    let layer = doc.current();
    canvas.begin_stroke(layer, red);
    for frame in 0..frames {
        if frame == frames / 2 {
            canvas.end_stroke();
            canvas.begin_dual_stroke(
                layer,
                StrokeStyle { color: red.color, ..long_wet_style() },
                procraft_gpu::SecondStroke { style: red, mode: 0, threshold: -1.0, classic: false },
            );
        }
        let stamps: Vec<_> =
            (0..6).map(|n| dot(Vec2::new(250.0 + (frame * 6 + n) as f32 * 8.0, 960.0), 75.0)).collect();
        if frame >= frames / 2 {
            canvas.add_second_stamps(&stamps);
        }
        canvas.add_stamps(&stamps);
        if frame + 1 == frames {
            canvas.end_stroke();
        }
        let mut shown = shown_on(&view, format, size, to_screen, None);
        shown.grid = Some(SurroundGrid { spacing: 24.0, width: 1.0, color: [0.3; 3], ..Default::default() });
        shown.backdrop =
            Some(Backdrop { regions: &[[0., 0., 90., 900., 12., 1.]], windows: &[], sigma: 24., window_sigma: 4. });
        canvas.render(&gpu, &mut doc, Some(shown));
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        for (index, texture) in [canvas.composite_texture(), &target].into_iter().enumerate() {
            let mut source = texture.as_image_copy();
            source.origin.y = texture.height() / 2;
            encoder.copy_texture_to_buffer(
                source,
                wgpu::TexelCopyBufferInfo {
                    buffer: &shots,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: (2 * frame + index as u64) * row,
                        ..Default::default()
                    },
                },
                wgpu::Extent3d { width: texture.width(), height: 1, depth_or_array_layers: 1 },
            );
        }
        gpu.queue.submit([encoder.finish()]);
    }
    shots.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    gpu.wait().unwrap();
    let bytes = shots.slice(..).get_mapped_range().unwrap();
    for (index, shot) in bytes.chunks_exact(row as usize).enumerate() {
        let composite = index % 2 == 0;
        let (width, red_channel) = if composite { (2880, 0) } else { (1440, 2) };
        let pixels = &shot[..4 * width];
        // Skip the antialiased edges and the frosted panel on the left.
        for (x, p) in pixels.as_chunks::<4>().0.iter().enumerate().take(width - 2).skip(100) {
            assert!(p[red_channel] >= 253 && p[3] >= 253, "frame {}, composite {composite}, x {x}: {p:?}", index / 2);
        }
        let painted_x = if composite { 250 } else { 125 };
        assert!(pixels[4 * painted_x + 1] < 10, "first stamp missing in row {index}");
    }
}

#[test]
fn steps_run_together_over_one_another_undo_and_redo_whole() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(96, 96);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    let stroke = |canvas: &mut Canvas, colour: [f32; 3], at: Vec2, radius: f32| {
        canvas.begin_stroke(layer, StrokeStyle::new(StrokeTool::Paint, colour, 1.0));
        canvas.add_stamps(&[dot(at, radius)]);
        canvas.end_stroke();
    };
    stroke(&mut canvas, [0.2, 0.2, 0.9], Vec2::new(30.0, 30.0), 20.0);
    canvas.render(&gpu, &mut doc, None);
    let before = canvas.read_layer(&gpu, layer).unwrap();
    // three strokes, each over the last, made one step
    canvas.mark_steps();
    stroke(&mut canvas, [0.9, 0.1, 0.1], Vec2::new(40.0, 40.0), 22.0);
    stroke(&mut canvas, [0.1, 0.8, 0.2], Vec2::new(50.0, 45.0), 18.0);
    stroke(&mut canvas, [0.9, 0.9, 0.1], Vec2::new(45.0, 55.0), 25.0);
    canvas.collapse_steps();
    canvas.render(&gpu, &mut doc, None);
    let after = canvas.read_layer(&gpu, layer).unwrap();
    assert!(after != before);
    // undone and redone twice: each time all three or none, every pixel as it was
    for _ in 0..2 {
        canvas.undo();
        canvas.render(&gpu, &mut doc, None);
        assert!(canvas.read_layer(&gpu, layer).unwrap() == before, "undone");
        canvas.redo();
        canvas.render(&gpu, &mut doc, None);
        assert!(canvas.read_layer(&gpu, layer).unwrap() == after, "redone");
    }
    // and the first stroke undone after them
    canvas.undo();
    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    assert!(canvas.read_layer(&gpu, layer).unwrap().iter().all(|&v| v == 0));
}

#[test]
fn a_whole_layer_kept_in_a_step_let_go_undoes_as_it_should() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(80, 80);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    let stroke = |canvas: &mut Canvas, colour: [f32; 3], at: Vec2| {
        canvas.begin_stroke(layer, StrokeStyle::new(StrokeTool::Paint, colour, 1.0));
        canvas.add_stamps(&[dot(at, 15.0)]);
        canvas.end_stroke();
    };
    stroke(&mut canvas, [0.9, 0.1, 0.1], Vec2::new(25.0, 25.0));
    canvas.render(&gpu, &mut doc, None);
    let red = canvas.read_layer(&gpu, layer).unwrap();
    // cleared and undone: the redo keeps the whole layer
    canvas.clear_layer(layer);
    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    assert!(canvas.read_layer(&gpu, layer).unwrap() == red);
    // another stroke drops that redo; cleared again, the whole layer kept in its texture
    stroke(&mut canvas, [0.1, 0.2, 0.9], Vec2::new(55.0, 50.0));
    canvas.render(&gpu, &mut doc, None);
    let both = canvas.read_layer(&gpu, layer).unwrap();
    canvas.clear_layer(layer);
    canvas.render(&gpu, &mut doc, None);
    assert!(canvas.read_layer(&gpu, layer).unwrap().iter().all(|&v| v == 0));
    for _ in 0..2 {
        canvas.undo();
        canvas.render(&gpu, &mut doc, None);
        assert!(canvas.read_layer(&gpu, layer).unwrap() == both, "undone");
        canvas.redo();
        canvas.render(&gpu, &mut doc, None);
        assert!(canvas.read_layer(&gpu, layer).unwrap().iter().all(|&v| v == 0), "redone");
    }
    canvas.undo();
    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    assert!(canvas.read_layer(&gpu, layer).unwrap() == red);
}

/// Both layers' pixels after each step.
type States = Vec<(Vec<u8>, Vec<u8>)>;

/// Nine steps over two layers on a canvas of a device whose layers' textures are given `budget`
/// bytes, its newest two steps kept on the GPU: strokes and a whole layer cleared (read back in
/// several bands as it is packed). The layers after each step.
fn steps_to_pack(gpu: &Gpu, budget: u64) -> (Document, Canvas, States) {
    let mut doc = Document::new(1100, 1000);
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    canvas.set_resident_budget(budget);
    canvas.keep_recent_history(Some(0));
    let first = doc.current();
    let second = doc.add_layer();
    let read = |canvas: &Canvas| (canvas.read_layer(gpu, first).unwrap(), canvas.read_layer(gpu, second).unwrap());
    canvas.render(gpu, &mut doc, None);
    let mut states = vec![read(&canvas)];
    for i in 0..9u8 {
        if i == 5 {
            canvas.clear_layer(first);
        } else {
            let layer = if i % 3 == 2 { second } else { first };
            let k = f32::from(i) / 9.0;
            canvas.begin_stroke(layer, StrokeStyle::new(StrokeTool::Paint, [k, 0.5, 1.0 - k], 0.8));
            canvas.add_stamps(&[dot(Vec2::new(10.0 + f32::from(i) * 11.0, 20.0 + f32::from(i) * 6.0), 9.0)]);
            canvas.end_stroke();
        }
        canvas.render(gpu, &mut doc, None);
        states.push(read(&canvas));
    }
    (doc, canvas, states)
}

/// The layers of `doc`'s canvas as each was after the steps `states` follows: undone all the way,
/// then redone.
fn undo_and_redo_through(gpu: &Gpu, doc: &mut Document, canvas: &mut Canvas, states: &[(Vec<u8>, Vec<u8>)]) {
    let ids: Vec<_> = doc.layers().iter().map(|l| l.id).collect();
    let read = |canvas: &Canvas| (canvas.read_layer(gpu, ids[0]).unwrap(), canvas.read_layer(gpu, ids[1]).unwrap());
    for i in (0..states.len() - 1).rev() {
        canvas.undo();
        canvas.render(gpu, doc, None);
        assert!(read(canvas) == states[i], "undone to {i}");
    }
    assert!(!canvas.can_undo());
    for (i, state) in states.iter().enumerate().skip(1) {
        canvas.redo();
        canvas.render(gpu, doc, None);
        assert!(read(canvas) == *state, "redone to {i}");
    }
}

#[test]
fn older_steps_kept_compressed_off_the_gpu_undo_and_redo_as_they_were() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (mut doc, mut canvas, states) = steps_to_pack(&gpu, 1 << 30);
    canvas.pack_history_now(&gpu);
    assert!(canvas.history_packed_bytes() > 0, "nothing packed");
    // the newest two left on the GPU, a stroke's region each: the whole layer cleared is packed
    let layer = 1100 * 1000 * 4;
    assert!(canvas.history_bytes() < layer / 4, "{} bytes still on the GPU", canvas.history_bytes());
    undo_and_redo_through(&gpu, &mut doc, &mut canvas, &states);
    // packed again once redone, and again as it was
    canvas.pack_history_now(&gpu);
    assert!(canvas.history_packed_bytes() > 0);
    undo_and_redo_through(&gpu, &mut doc, &mut canvas, &states);
}

/// A tablet of more memory (12 GB: its layers given 2.9 GB) keeps the older steps compressed off
/// the GPU too, as one of little memory does, and they undo and redo as they were: kept on the GPU,
/// a long session's history held 768 MB on such a tablet (one whose GPU shares its memory), which
/// the system closed for memory as soon as it was put away. Without a budget (a computer's GPU of
/// its own) they all stay on it.
#[test]
fn a_tablet_of_more_memory_keeps_older_steps_compressed_too() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (mut doc, mut canvas, states) = steps_to_pack(&gpu, 2900 << 20);
    canvas.pack_history_now(&gpu);
    let (_, mut computer, _) = steps_to_pack(&gpu, 0);
    computer.pack_history_now(&gpu);
    println!(
        "the history on the GPU {} KB, {} KB packed; without a budget {} KB on the GPU, {} KB packed",
        canvas.history_bytes() >> 10,
        canvas.history_packed_bytes() >> 10,
        computer.history_bytes() >> 10,
        computer.history_packed_bytes() >> 10
    );
    // the newest two left on the GPU, a stroke's region each: the whole layer cleared is packed
    let layer = 1100 * 1000 * 4;
    assert!(canvas.history_packed_bytes() > 0, "nothing packed");
    assert!(canvas.history_bytes() < layer / 4, "{} bytes still on the GPU", canvas.history_bytes());
    undo_and_redo_through(&gpu, &mut doc, &mut canvas, &states);
    assert_eq!(computer.history_packed_bytes(), 0, "packed without a budget");
    assert!(computer.history_bytes() >= layer, "the layer cleared not kept on the GPU without a budget");
}

#[test]
fn steps_undone_while_their_pixels_are_being_packed_come_back_as_they_were() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (mut doc, mut canvas, states) = steps_to_pack(&gpu, 1 << 30);
    // a lot being packed (started by the last render, as the app's would be), undone under it
    assert!(canvas.wants_render(), "no packing under way");
    undo_and_redo_through(&gpu, &mut doc, &mut canvas, &states);
    canvas.pack_history_now(&gpu);
    undo_and_redo_through(&gpu, &mut doc, &mut canvas, &states);
}

#[test]
fn stroke_opacity_caps_build_up() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 0.5));
    // forty overlapping stamps: the stroke still only reaches its opacity
    let stamps: Vec<Stamp> = (0..40).map(|i| dot(Vec2::new(30.0 + i as f32 * 0.1, 32.0), 10.0)).collect();
    canvas.add_stamps(&stamps);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let [r, g, b, a] = pixel(&canvas.read_composite(&gpu).unwrap(), 64, 32, 32);
    assert!((126..=129).contains(&r) && r == g && g == b && a == 255, "got {r} {g} {b} {a}");
}

#[test]
fn erase_and_cancel() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(32.0, 32.0), 12.0)]);
    canvas.end_stroke();
    canvas.begin_stroke(doc.current(), style(StrokeTool::Erase, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(32.0, 32.0), 4.0)]);
    canvas.render(&gpu, &mut doc, None);
    // the eraser shows while it is drawn
    assert_eq!(pixel(&canvas.read_composite(&gpu).unwrap(), 64, 32, 32), [255, 255, 255, 255]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    assert_eq!(pixel(&layer, 64, 32, 32)[3], 0);
    assert_eq!(pixel(&layer, 64, 32, 24), [0, 0, 0, 255]);

    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(5.0, 5.0), 3.0)]);
    canvas.cancel_stroke();
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_composite(&gpu).unwrap(), 64, 5, 5), [255, 255, 255, 255]);
}

#[test]
fn a_built_stroke_with_taper_and_clear() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(200, 100);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let brush = Brush {
        streamline: 0.0,
        pen_taper: Taper { start: 0.0, end: 0.3, size: 1.0, opacity: 0.0 },
        ..Brush::round_pen()
    };
    let mut stroke = StrokeBuilder::new(brush, 12.0, Pointer::Stylus);
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    let samples: Vec<Sample> =
        (0..=20).map(|i| Sample::at(Vec2::new(10.0 + i as f32 * 9.0, 50.0), 1.0, i as f64 * 8.0)).collect();
    canvas.add_stamps(&stroke.add(&samples));
    canvas.replace_stamps(&stroke.finish());
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_composite(&gpu).unwrap();
    // full width in the middle, tapered to nothing at the end
    assert_eq!(pixel(&px, 200, 60, 55), [0, 0, 0, 255]);
    assert_eq!(pixel(&px, 200, 188, 55), [255, 255, 255, 255]);

    canvas.clear_layer(doc.current());
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_composite(&gpu).unwrap(), 200, 60, 50), [255, 255, 255, 255]);
    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_composite(&gpu).unwrap(), 200, 60, 50), [0, 0, 0, 255]);
}

#[test]
fn draws_to_a_target_through_the_view() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(100, 100);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(25.0, 25.0), 10.0)]);
    canvas.end_stroke();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 200, height: 100, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    // the canvas fits the middle 100×100 of a 200×100 target
    let to_screen = View::fit((100, 100), (200, 100)).to_screen();
    canvas.render(
        &gpu,
        &mut doc,
        Some(Target {
            view: &view,
            format,
            size: (200, 100),
            to_screen,
            surround: [0.2, 0.2, 0.2],
            grid: None,
            selection: None,
            backdrop: None,
            convert: None,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
    let px = read(&gpu, &target, 200, 100);
    assert_eq!(pixel(&px, 200, 10, 50), [51, 51, 51, 255], "surround");
    assert_eq!(pixel(&px, 200, 75, 25), [0, 0, 0, 255], "the dot");
    assert_eq!(pixel(&px, 200, 125, 75), [255, 255, 255, 255], "canvas");
}

#[test]
fn zoomed_in_to_its_mark_the_canvas_shows_each_pixel_as_a_square() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(4, 4);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // the top row: two pixels painted, one partly, one not
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(0.0, 0.0), 2.5)]);
    canvas.end_stroke();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 100, height: 100, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    // 25 target pixels to a canvas pixel
    let to_screen = View::fit((4, 4), (100, 100)).to_screen();
    let mut row = |crisp_from: f32| {
        canvas.render(
            &gpu,
            &mut doc,
            Some(Target {
                view: &view,
                format,
                size: (100, 100),
                to_screen,
                surround: [0.2, 0.2, 0.2],
                grid: None,
                selection: None,
                backdrop: None,
                convert: None,
                lut: None,
                crisp_from,
                look: None,
                traced: false,
            }),
        );
        let px = read(&gpu, &target, 100, 100);
        (0..100).map(|x| pixel(&px, 100, x, 12)).collect::<Vec<_>>()
    };
    let crisp = row(25.0);
    for square in crisp.chunks(25) {
        assert!(square.iter().all(|p| Some(p) == square.first()), "{square:?}");
    }
    assert_ne!(crisp.first(), crisp.last());
    // short of the mark, smoothed between them
    let smooth = row(26.0);
    assert!(smooth.chunks(25).any(|square| square.iter().any(|p| Some(p) != square.first())), "{smooth:?}");
}

#[test]
fn zoomed_out_the_canvas_averages_its_pixels() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(16, 16);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // Alternating black and white columns on a 16x16 canvas: zoomed out 4x onto a 4x4 target,
    // a single bilinear sample aliases to mostly one colour, while multi-tap downsampling averages.
    let mut stamps = Vec::new();
    for y in 0..16 {
        for x in (0..16).step_by(2) {
            stamps.push(dot(Vec2::new(x as f32 + 0.5, y as f32 + 0.5), 0.5));
        }
    }
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&stamps);
    canvas.end_stroke();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 4, height: 4, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let to_screen = View::fit((16, 16), (4, 4)).to_screen();
    canvas.render(
        &gpu,
        &mut doc,
        Some(Target {
            view: &view,
            format,
            size: (4, 4),
            to_screen,
            surround: [0.2, 0.2, 0.2],
            grid: None,
            selection: None,
            backdrop: None,
            convert: None,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
    let px = read(&gpu, &target, 4, 4);
    let center = pixel(&px, 4, 1, 1);
    assert!(
        (40..=215).contains(&center[0]) && (40..=215).contains(&center[1]) && (40..=215).contains(&center[2]),
        "expected antialiased gray when zoomed out 4x, got {center:?}"
    );
}

/// A white canvas `side` pixels square with `layer` (premultiplied RGBA8) over it, shown through
/// each of `views` onto a white target `size` pixels: what each shows, zoomed out from smaller
/// copies of the composite (`copies`), as OpenGL ES shows it, or from the composite itself, as
/// other GPUs do.
fn shown_zoomed_from(
    gpu: &Gpu,
    side: u32,
    layer: Vec<u8>,
    size: (u32, u32),
    views: &[View],
    copies: bool,
) -> Vec<Vec<u8>> {
    let mut doc = Document::new(side, side);
    doc.background = [1.0, 1.0, 1.0];
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    canvas.show_from_copies(copies);
    canvas.put_layer(doc.current(), layer);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("zoomed out"),
        size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let target_view = target.create_view(&Default::default());
    views
        .iter()
        .map(|view| {
            canvas.render(
                gpu,
                &mut doc,
                Some(Target {
                    view: &target_view,
                    format,
                    size,
                    to_screen: view.to_screen(),
                    surround: [1.0, 1.0, 1.0],
                    grid: None,
                    selection: None,
                    backdrop: None,
                    convert: None,
                    lut: None,
                    crisp_from: f32::INFINITY,
                    look: None,
                    traced: false,
                }),
            );
            read(gpu, &target, size.0, size.1)
        })
        .collect()
}

/// A canvas `side` pixels square, a black line a pixel wide down its middle (premultiplied RGBA8).
fn line_down_the_middle(side: u32) -> Vec<u8> {
    let mut layer = vec![0u8; (side * side * 4) as usize];
    for y in 0..side {
        layer[((y * side + side / 2) * 4 + 3) as usize] = 255;
    }
    layer
}

/// How much ink a row of target pixels shows (each pixel's darkness, summed: the target pixels a
/// line takes up across it).
fn ink_along(px: &[u8], width: u32, y: u32) -> f32 {
    (0..width).map(|x| 1.0 - f32::from(pixel(px, width, x, y)[0]) / 255.0).sum()
}

/// Zoomed out to 4 canvas pixels a target pixel, a line a canvas pixel wide shows the same ink
/// (what its target pixels take of it, summed across it) wherever it lies against them: no gap
/// where it falls between their middles, no beat as it moves. One tap a target pixel showed it
/// whole at one place and not at all at another (from 1.6 canvas pixels a target pixel: between 2
/// middles), and a grid of 2 by 2 taps beat by a tenth (at 2.5). Turned, its ink along it keeps
/// within a tenth of what it should be (an average along the canvas's sides alone beat by up to
/// two fifths along a line turned an eighth).
#[test]
fn zoomed_out_a_thin_line_shows_the_same_ink_wherever_it_lies() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let upright = [1.1f32, 1.6, 2.5, 3.3, 4.0];
    let turned = [(4.0f32, 20.0f32), (4.0, 45.0), (2.5, 33.0), (3.0, 30.0), (1.6, 45.0)];
    a_thin_line_shows_the_same_ink(&gpu, &upright, &turned, false);
}

/// The same from smaller copies of the composite (as OpenGL ES shows the canvas zoomed out), to
/// the same bounds: where the composite blends into the first copy (1.95 to 2
/// canvas pixels a target pixel) and a copy into the next (3.9 to 4, 7.8 to 8), and further out
/// than the composite's own average goes exactly (past 4).
#[test]
fn from_copies_a_thin_line_shows_the_same_ink_wherever_it_lies() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let upright = [1.6f32, 1.97, 2.5, 3.3, 3.95, 4.0, 6.0, 7.9, 12.0];
    let turned = [(4.0f32, 20.0f32), (4.0, 45.0), (2.5, 33.0), (3.0, 30.0), (1.98, 45.0), (6.0, 30.0), (7.9, 20.0)];
    a_thin_line_shows_the_same_ink(&gpu, &upright, &turned, true);
}

/// The thin line's ink (see above) at each of `upright` spans as it moves, and along it at each
/// of `turned` (span, degrees), shown from copies (`copies`) or from the composite itself.
fn a_thin_line_shows_the_same_ink(gpu: &Gpu, upright: &[f32], turned: &[(f32, f32)], copies: bool) {
    let side = 512u32;
    let layer = line_down_the_middle(side);
    let middle = side as f32 / 2.0;
    // a level for each target pixel the line touches, and one more
    let slack = |span: f32| (2.0 + (1.0 / span).ceil()) / 255.0;
    let size = (48u32, 8u32);
    for &span in upright {
        // the line moved across a target pixel in sixteenths
        let views: Vec<View> = (0..16)
            .map(|p| View::centred(Vec2::new(middle + p as f32 / 16.0 * span, middle), 1.0 / span, 0.0, size).unwrap())
            .collect();
        let inks: Vec<f32> = shown_zoomed_from(gpu, side, layer.clone(), size, &views, copies)
            .iter()
            .map(|px| ink_along(px, size.0, size.1 / 2))
            .collect();
        let (least, most) = inks.iter().fold((f32::MAX, f32::MIN), |(l, m), &i| (l.min(i), m.max(i)));
        let wide = 1.0 / span;
        println!("{span} canvas pixels a target pixel: ink {least:.4} to {most:.4}, the line {wide:.4} wide");
        assert!(least >= wide - slack(span) && most <= wide + slack(span), "{span}: {least} to {most}, not {wide}");
    }
    // turned: each row of target pixels crosses the line once, slanting
    let size = (64u32, 64u32);
    for &(span, degrees) in turned {
        let turned = View::centred(Vec2::new(middle + 0.3, middle), 1.0 / span, degrees.to_radians(), size).unwrap();
        let px = shown_zoomed_from(gpu, side, layer.clone(), size, &[turned], copies).remove(0);
        let inks: Vec<f32> = (8..size.1 - 8).map(|y| ink_along(&px, size.0, y)).collect();
        let (least, most) = inks.iter().fold((f32::MAX, f32::MIN), |(l, m), &i| (l.min(i), m.max(i)));
        let wide = 1.0 / span / degrees.to_radians().cos();
        println!("{span} turned {degrees}°: ink along it {least:.4} to {most:.4}, the line {wide:.4} across");
        let off = (most - wide).max(wide - least);
        assert!(off <= wide * 0.1 + slack(span) * 2.0, "{span} turned {degrees}°: {least} to {most}, not {wide}");
    }
}

/// Zoomed further out than 4 canvas pixels a target pixel, 16 taps can't take in every canvas
/// pixel under a target pixel, and a thin line's ink beats as it moves: but by no more than a grid
/// of 4 by 4 taps along the target pixels' sides shows it (worked out here for the same views), or
/// than a twentieth of its true width where the exact average is blended into that (4 to 4.1).
#[test]
fn zoomed_far_out_a_thin_line_shows_no_worse_than_a_grid_of_taps() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    a_thin_line_far_out(&gpu, false);
}

/// The same from smaller copies of the composite, to the same bounds (each copy's pixels the
/// composite's average: no beat at all, as a grid's).
#[test]
fn from_copies_zoomed_far_out_a_thin_line_shows_no_worse_than_a_grid_of_taps() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    a_thin_line_far_out(&gpu, true);
}

/// The thin line's ink zoomed far out (see above), shown from copies (`copies`) or from the
/// composite itself.
fn a_thin_line_far_out(gpu: &Gpu, copies: bool) {
    let side = 512u32;
    let layer = line_down_the_middle(side);
    let middle = side as f32 / 2.0;
    let size = (48u32, 48u32);
    // the line's darkness a tap at canvas point `p` reads: canvas pixels' middles in proportion
    // (the line fills column side / 2, top to bottom)
    let column = (side / 2) as f32 + 0.5;
    let tap = |p: Vec2| (1.0 - (p.x - column).abs()).max(0.0);
    let cases = [(4.05f32, 0.0f32), (4.05, 20.0), (5.5, 0.0), (5.5, 20.0), (5.5, 45.0), (8.0, 0.0), (8.0, 30.0)];
    for (span, degrees) in cases.into_iter().chain([(12.0, 0.0), (12.0, 45.0)]) {
        let wide = 1.0 / span / degrees.to_radians().cos();
        // the worst either is off the line's true width, across 8 places a target pixel apart
        let (mut ours, mut grid) = (0.0f32, 0.0f32);
        let views: Vec<View> = (0..8)
            .map(|p| {
                let at = Vec2::new(middle + p as f32 / 8.0 * span, middle);
                View::centred(at, 1.0 / span, degrees.to_radians(), size).unwrap()
            })
            .collect();
        let shots = shown_zoomed_from(gpu, side, layer.clone(), size, &views, copies);
        for (view, px) in views.iter().zip(&shots) {
            let to_canvas = view.to_screen().inverse().unwrap();
            let on_canvas = |x: f32, y: f32| to_canvas.apply(Vec2::new(x, y));
            for y in 12..size.1 - 12 {
                let read: f32 = (0..size.0)
                    .map(|x| {
                        let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
                        let at = on_canvas(x, y);
                        let across = on_canvas(x + 1.0, y) - at;
                        let down = on_canvas(x, y + 1.0) - at;
                        let taps = (0..16).map(|k| {
                            let (i, j) = ((k % 4) as f32 - 1.5, (k / 4) as f32 - 1.5);
                            tap(at + across * (i / 4.0) + down * (j / 4.0))
                        });
                        taps.sum::<f32>() / 16.0
                    })
                    .sum();
                ours = ours.max((ink_along(px, size.0, y) - wide).abs());
                grid = grid.max((read - wide).abs());
            }
        }
        println!("{span} turned {degrees}°: ink off by {ours:.4} at most, a grid's by {grid:.4}, the line {wide:.4}");
        // a level for each target pixel the line touches, and two more
        let slack = (4.0 + wide.ceil()) / 255.0;
        assert!(ours <= grid.max(wide * 0.05) + slack, "{span} turned {degrees}°: {ours} off, a grid {grid}");
    }
}

/// Zooming out, nothing jumps: just under and just over the spans where the average starts (1
/// canvas pixel a target pixel), where it takes another tap (2, 3, 4), where it blends into a grid
/// of taps and where the grid alone takes over (4, 4.1), and where a grid of taps went from 2 by 2
/// to 4 by 4 (2.5), the view shows the same, to a level or three (the view itself moves a 300th
/// of a pixel at its sides, and a tap's weights are kept to 256ths). Further out the grid's taps
/// follow the view as it zooms, and noise a pixel apart moves with them, but nothing switches.
#[test]
fn zooming_out_the_canvas_changes_only_as_smoothly_as_the_view() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    zooming_out_changes_smoothly(&gpu, &[1.001f32, 2.0, 2.5, 3.0, 4.0, 4.1], false);
}

/// The same from smaller copies of the composite, to the same bound: where the composite starts
/// to blend into the first copy (1.95) and shows it alone (2), and the same of each copy into the
/// next (3.9 and 4, 7.8 and 8), and within each (2.5, 3, 6).
#[test]
fn from_copies_zooming_out_the_canvas_changes_only_as_smoothly_as_the_view() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    zooming_out_changes_smoothly(&gpu, &[1.001f32, 1.95, 2.0, 2.5, 3.0, 3.9, 4.0, 6.0, 7.8, 8.0], true);
}

/// What the canvas shows just under and just over each of `spans` (see above), shown from copies
/// (`copies`) or from the composite itself.
fn zooming_out_changes_smoothly(gpu: &Gpu, spans: &[f32], copies: bool) {
    let side = 512u32;
    // opaque greys at random, each pixel its own
    let mut seed = 0x2545_f491_u32;
    let layer: Vec<u8> = (0..side * side)
        .flat_map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let v = (seed >> 24) as u8;
            [v, v, v, 255]
        })
        .collect();
    let size = (64u32, 64u32);
    let centre = Vec2::new(256.37, 255.71);
    let mut views = Vec::new();
    for &span in spans {
        for by in [0.9999f32, 1.0001] {
            views.push(View::centred(centre, 1.0 / (span * by), 0.0, size).unwrap());
        }
    }
    let shots = shown_zoomed_from(gpu, side, layer, size, &views, copies);
    let jumps: Vec<(f32, u8)> = spans
        .iter()
        .zip(shots.chunks(2))
        .map(|(&span, pair)| {
            let most = pair[0].chunks(4).zip(pair[1].chunks(4)).map(|(a, b)| a[0].abs_diff(b[0])).max().unwrap();
            println!("across {span} canvas pixels a target pixel: {most} levels at most");
            (span, most)
        })
        .collect();
    assert!(jumps.iter().all(|&(_, most)| most <= 3), "{jumps:?}");
}

/// Opaque greys at random, `n` pixels of them (premultiplied RGBA8), from `seed`.
fn noise(n: u32, mut seed: u32) -> Vec<u8> {
    (0..n)
        .flat_map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let v = (seed >> 24) as u8;
            [v, v, v, 255]
        })
        .collect()
}

/// `canvas` (of `doc`) shown through `view` onto `target` (`size` pixels, RGBA8), and what shows.
fn shown_through(
    gpu: &Gpu,
    canvas: &mut Canvas,
    doc: &mut Document,
    target: &wgpu::Texture,
    size: (u32, u32),
    view: &View,
) -> Vec<u8> {
    let target_view = target.create_view(&Default::default());
    canvas.render(
        gpu,
        doc,
        Some(Target {
            view: &target_view,
            format: wgpu::TextureFormat::Rgba8Unorm,
            size,
            to_screen: view.to_screen(),
            surround: [0.3, 0.3, 0.3],
            grid: None,
            selection: None,
            backdrop: None,
            convert: None,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
    read(gpu, target, size.0, size.1)
}

/// A texture to show a canvas on, `size` pixels (RGBA8).
fn screen(gpu: &Gpu, size: (u32, u32)) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("screen"),
        size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

/// Shown zoomed out from smaller copies of the composite, a canvas painted on shows what a canvas
/// painted so from the start shows (the copies made again where the paint changed it, level for
/// level), and its copies are made again only about there: a 16th of the copy's pixels at most,
/// not all 65 536. Shown from the composite itself, both show the same as well (within a level of
/// the copies'). Printed: the copies' pixels made, at first and for the dot.
#[test]
fn from_copies_a_canvas_painted_on_shows_its_paint_and_remakes_only_there() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let side = 512u32;
    let size = (200u32, 200u32);
    let target = screen(&gpu, size);
    // 2.56 canvas pixels a target pixel (39%): the first copy, half the composite's size
    let view = View::centred(Vec2::new(256.0, 256.0), 1.0 / 2.56, 0.0, size).unwrap();
    let dot_at = |canvas: &mut Canvas, doc: &Document| {
        let mut s = style(StrokeTool::Paint, 1.0);
        s.color = [0.9, 0.1, 0.2];
        canvas.begin_stroke(doc.current(), s);
        canvas.add_stamps(&[dot(Vec2::new(201.3, 233.7), 6.0)]);
        canvas.end_stroke();
    };
    let shown = |copies: bool, painted_first: bool| {
        let mut doc = Document::new(side, side);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.show_from_copies(copies);
        canvas.put_layer(doc.current(), noise(side * side, 0x1234_5678));
        if painted_first {
            dot_at(&mut canvas, &doc);
        }
        let before = shown_through(&gpu, &mut canvas, &mut doc, &target, size, &view);
        let made_first = canvas.copied_pixels();
        if !painted_first {
            dot_at(&mut canvas, &doc);
        }
        let after = shown_through(&gpu, &mut canvas, &mut doc, &target, size, &view);
        (before, after, made_first, canvas.copied_pixels() - made_first, canvas.last_copies_read())
    };
    let (unpainted, painted_on, made, remade, read) = shown(true, false);
    let (_, painted_from_the_start, _, _, _) = shown(true, true);
    let (_, exact, _, _, _) = shown(false, true);
    println!("copies' pixels made at first {made}, for the dot {remade}; read {read:?}");
    assert_eq!(read, Some((1, false)), "the first copy alone, at 39%");
    assert_eq!(made, 256 * 256, "the first copy made whole, once");
    assert!(remade > 0 && remade <= 64 * 64, "{remade} of the copy's 65 536 pixels made again for a dot");
    let most = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0);
    assert!(most(&unpainted, &painted_on) > 30, "the dot doesn't show");
    assert!(most(&painted_on, &painted_from_the_start) <= 1, "{}", most(&painted_on, &painted_from_the_start));
    let off = unpainted.chunks(4).zip(exact.chunks(4)).filter(|(a, b)| a != b).count();
    println!("from copies against the composite itself: {off} of {} pixels differ", size.0 * size.1);
}

/// The copies of the composite are tried before they first show the canvas (a weak GPU's driver may
/// draw a pipeline wrong, #595): where one comes out with nothing in it, the canvas shows from the
/// composite itself from then on, the same picture as without copies, its display checked as any;
/// right, it goes on showing from them. Printed: what each check found.
#[test]
fn copies_that_come_out_wrong_are_left_for_the_composite() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (side, size) = (512u32, (200u32, 200u32));
    let target = screen(&gpu, size);
    let zoomed = |span: f32| View::centred(Vec2::new(256.0, 256.0), 1.0 / span, 0.0, size).unwrap();
    // (the copies on, and drawing nothing: what shows at 100%, then at 39%; whether still on)
    let shown = |copies: bool, blank: bool| {
        let mut doc = Document::new(side, side);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.show_from_copies(copies);
        canvas.emulate_blank_copies(blank);
        canvas.put_layer(doc.current(), noise(side * side, 0x1234_5678));
        // (the first frame whole: the copies are tried once they are wanted)
        let whole = shown_through(&gpu, &mut canvas, &mut doc, &target, size, &zoomed(1.0));
        let out = shown_through(&gpu, &mut canvas, &mut doc, &target, size, &zoomed(2.56));
        let read = canvas.last_copies_read();
        println!("copies {copies}, blank {blank}: the check found {:?}, read {read:?}", canvas.display_check());
        assert_eq!(canvas.display_check(), Some(procraft_gpu::DisplayCheck::Shows), "the canvas shows");
        (whole, out, canvas.shows_from_copies(), read)
    };
    let (whole, out, _, none) = shown(false, false);
    assert_eq!(none, None, "read from the composite");
    let (left_whole, left_out, still, read) = shown(true, true);
    assert!(!still && read.is_none(), "copies that drew nothing still read: {read:?}");
    assert!((left_whole, left_out) == (whole, out), "not the composite's own picture");
    let (.., still, read) = shown(true, false);
    assert!(still && read == Some((1, false)), "copies that draw left: {read:?}");
}

/// What showing the canvas costs a frame on a tablet's screen (2560 by 1600) zoomed out, a 4096
/// pixel square canvas of noise, from the composite itself and from smaller copies of it (as
/// OpenGL ES shows it), ten frames sent at a time and waited for: from copies 4 taps a target
/// pixel past 50% where the composite takes 9 to 16, so past 2 canvas pixels a target pixel no
/// frame reading one copy costs more than from the composite (with a quarter, or 0.15 ms, to spare
/// for noise) nor than the composite's own 4 taps (at 62.5%, with as much to spare). A copy
/// blending into the next (from 1.95 to 2 of its pixels a target pixel, 8 taps) is printed, not
/// held to that. Printed too: what making the first copy whole costs (a whole new canvas zoomed
/// out), and a frame in which a dot is painted, from each. Run alone, with `--ignored
/// --nocapture` (WGPU_BACKEND=gl for OpenGL's: on a PC's, a frame's cost is mostly its driver's,
/// about a millisecond whatever it draws).
#[test]
#[ignore]
fn from_copies_zoomed_out_cost() {
    let Some(gpu) = gpu() else { return };
    let (w, h) = (2560u32, 1600u32);
    let side = 4096u32;
    let target = screen(&gpu, (w, h));
    let view = target.create_view(&Default::default());
    let centre = Vec2::new(side as f32 / 2.0, side as f32 / 2.0);
    let layer = noise(side * side, 0x9e37_79b9);
    let canvas_with = |copies: bool| {
        let doc = Document::new(side, side);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.show_from_copies(copies);
        canvas.put_layer(doc.current(), layer.clone());
        (doc, canvas)
    };
    let target_at = |span: f32| Target {
        view: &view,
        format: wgpu::TextureFormat::Rgba8Unorm,
        size: (w, h),
        to_screen: View::centred(centre, 1.0 / span, 0.0, (w, h)).unwrap().to_screen(),
        surround: [0.15, 0.15, 0.15],
        grid: None,
        selection: None,
        backdrop: None,
        convert: None,
        lut: None,
        crisp_from: f32::INFINITY,
        look: None,
        traced: false,
    };
    // a frame's cost at `span`: of ten sent and waited for at once, the middle of 12 tries
    let frames = |canvas: &mut Canvas, doc: &mut Document, span: f32| {
        canvas.render(&gpu, doc, Some(target_at(span)));
        gpu.flush();
        let mut each: Vec<f64> = (0..12)
            .map(|_| {
                let t = std::time::Instant::now();
                for _ in 0..10 {
                    canvas.render(&gpu, doc, Some(target_at(span)));
                }
                gpu.flush();
                t.elapsed().as_secs_f64() * 100.0
            })
            .collect();
        each.sort_by(f64::total_cmp);
        each[each.len() / 2]
    };
    let (mut exact_doc, mut exact) = canvas_with(false);
    let (mut copies_doc, mut copies) = canvas_with(true);
    // what a whole new canvas costs its first frame at 39%, each way
    let first = |canvas: &mut Canvas, doc: &mut Document| {
        let t = std::time::Instant::now();
        canvas.render(&gpu, doc, Some(target_at(2.56)));
        gpu.flush();
        t.elapsed().as_secs_f64() * 1000.0
    };
    let (first_exact, first_copies) = (first(&mut exact, &mut exact_doc), first(&mut copies, &mut copies_doc));
    println!(
        "{:?}: a new canvas's first frame at 39%: {first_exact:.2} ms, {first_copies:.2} from copies",
        gpu.backend()
    );
    let whole = frames(&mut exact, &mut exact_doc, 1.0);
    let whole_copies = frames(&mut copies, &mut copies_doc, 1.0);
    println!("100%: {whole:.3} ms a frame, {whole_copies:.3} from copies");
    let mut over = Vec::new();
    // the composite's own 4 taps a target pixel
    let four = frames(&mut exact, &mut exact_doc, 1.6);
    let spare = |ms: f64| (ms * 0.25).max(0.15);
    for span in [1.6f32, 1.97, 2.56, 3.3, 3.95, 4.05, 5.5, 7.0, 15.0, 30.0] {
        let (alone, ours) = (frames(&mut exact, &mut exact_doc, span), frames(&mut copies, &mut copies_doc, span));
        let read = copies.last_copies_read();
        println!("{:.1}%: {alone:.3} ms a frame from the composite, {ours:.3} from copies ({read:?})", 100.0 / span);
        let blending = read.is_some_and(|(_, blend)| blend);
        if span > 2.0 && !blending && (ours > alone + spare(alone) || ours > four + spare(four)) {
            over.push((span, alone, ours));
        }
    }
    // a frame in which a dot is painted at 39%, each way (the copy made again about it)
    let painted = |canvas: &mut Canvas, doc: &mut Document| {
        let mut ms = Vec::new();
        for k in 0..20 {
            canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
            canvas.add_stamps(&[dot(Vec2::new(1000.0 + k as f32 * 40.0, 1500.0), 20.0)]);
            canvas.end_stroke();
            let t = std::time::Instant::now();
            canvas.render(&gpu, doc, Some(target_at(2.56)));
            gpu.flush();
            ms.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        ms.sort_by(f64::total_cmp);
        ms[ms.len() / 2]
    };
    let (dot_exact, dot_copies) = (painted(&mut exact, &mut exact_doc), painted(&mut copies, &mut copies_doc));
    println!("a frame painting a dot at 39%: {dot_exact:.3} ms, {dot_copies:.3} from copies");
    // (each printed before any fails)
    assert!(over.is_empty(), "from copies, dearer than the composite or its 4 taps (span, ms, ms): {over:?}");
}

/// What the canvas costs a frame on a tablet's screen (2560 by 1600) zoomed out, a 4096 pixel
/// square canvas of noise: at 100% (one tap a pixel, the whole screen), then further out, waiting
/// for the GPU each time. A target pixel takes 16 taps at most (32 while the exact average blends
/// into a grid of taps, from 4 to 4.1 canvas pixels a target pixel), however far out and however
/// large the canvas; past 100% each frame costs at most 4 ms more than at 100% (the blend's sliver
/// is printed, not held to that). Run with `--ignored --nocapture`.
#[test]
#[ignore]
fn zoomed_out_cost() {
    let Some(gpu) = gpu() else { return };
    let (w, h) = (2560u32, 1600u32);
    let side = 4096u32;
    let mut doc = Document::new(side, side);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let mut seed = 0x9e37_79b9_u32;
    let layer: Vec<u8> = (0..side * side)
        .flat_map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let v = (seed >> 24) as u8;
            [v, v, v, 255]
        })
        .collect();
    canvas.put_layer(doc.current(), layer);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("zoomed out cost"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let centre = Vec2::new(side as f32 / 2.0, side as f32 / 2.0);
    let mut frames = |span: f32| {
        let to_screen = View::centred(centre, 1.0 / span, 0.0, (w, h)).unwrap().to_screen();
        let mut each: Vec<f64> = (0..120)
            .map(|_| {
                let t = std::time::Instant::now();
                canvas.render(
                    &gpu,
                    &mut doc,
                    Some(Target {
                        view: &view,
                        format,
                        size: (w, h),
                        to_screen,
                        surround: [0.15, 0.15, 0.15],
                        grid: None,
                        selection: None,
                        backdrop: None,
                        convert: None,
                        lut: None,
                        crisp_from: f32::INFINITY,
                        look: None,
                        traced: false,
                    }),
                );
                gpu.flush();
                t.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        each.drain(..20);
        each.sort_by(f64::total_cmp);
        (each[each.len() / 2], each[each.len() * 9 / 10])
    };
    frames(1.0);
    let mut over = Vec::new();
    for round in 0..2 {
        let (whole, whole_90) = frames(1.0);
        println!("round {round}: 100% {whole:.3} ms (90% {whole_90:.3})");
        for span in [1.1f32, 1.6, 2.56, 4.0, 4.05, 4.25, 8.0, 15.0, 30.0] {
            let (ms, ms_90) = frames(span);
            println!("round {round}: {:.1}% {ms:.3} ms (90% {ms_90:.3}), {:+.3} ms", 100.0 / span, ms - whole);
            let blending = span > 4.0 && span < 4.1;
            if round == 1 && ms - whole > 4.0 && !blending {
                over.push((span, ms, whole));
            }
        }
    }
    // (each printed before any fails)
    assert!(over.is_empty(), "more than 4 ms over 100% (span, ms, ms at 100%): {over:?}");
}

#[test]
fn the_surround_grid_is_fixed_to_the_target() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(10, 10);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 100, height: 100, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    // a tiny canvas in the top-left corner, the rest surround with a line every 20 px from y = 10
    let to_screen = View::fit((10, 10), (10, 10)).to_screen();
    let grid = SurroundGrid {
        spacing: 20.0,
        origin: [0.0, 10.0],
        top: 10.0,
        width: 2.0,
        color: [1.0, 0.0, 0.0],
        picture: None,
        border: None,
    };
    canvas.render(
        &gpu,
        &mut doc,
        Some(Target {
            view: &view,
            format,
            size: (100, 100),
            to_screen,
            surround: [0.2, 0.2, 0.2],
            grid: Some(grid),
            selection: None,
            backdrop: None,
            convert: None,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
    let px = read(&gpu, &target, 100, 100);
    assert_eq!(pixel(&px, 100, 40, 30), [255, 0, 0, 255], "on a line across and down");
    assert_eq!(pixel(&px, 100, 39, 55), [255, 0, 0, 255], "on a line down, the pixel left of it");
    assert_eq!(pixel(&px, 100, 50, 45), [51, 51, 51, 255], "between lines");
    assert_eq!(pixel(&px, 100, 50, 5), [51, 51, 51, 255], "above the origin");
    assert_eq!(pixel(&px, 100, 5, 5), [255, 255, 255, 255], "the canvas covers the grid");
    // a line wider than its pixels smooths into the ones beside it
    let grid = SurroundGrid {
        spacing: 20.0,
        origin: [41.0, 0.0],
        top: 0.0,
        width: 8.0 / 3.0,
        color: [1.0, 0.0, 0.0],
        picture: None,
        border: None,
    };
    canvas.render(
        &gpu,
        &mut doc,
        Some(Target {
            view: &view,
            format,
            size: (100, 100),
            to_screen,
            surround: [0.2, 0.2, 0.2],
            grid: Some(grid),
            selection: None,
            backdrop: None,
            convert: None,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
    let px = read(&gpu, &target, 100, 100);
    assert_eq!(pixel(&px, 100, 40, 50), [255, 0, 0, 255]);
    assert_eq!(pixel(&px, 100, 41, 50), [255, 0, 0, 255]);
    for x in [39, 42] {
        let side = pixel(&px, 100, x, 50);
        // a third of the way from the surround (51) to the line
        assert!((side[0] as i32 - 119).abs() <= 2 && (side[1] as i32 - 34).abs() <= 2, "{x}: {side:?}");
    }
    assert_eq!(pixel(&px, 100, 43, 50), [51, 51, 51, 255]);
}

/// A canvas whose background is hidden shows the surround through it: a line round it, just
/// outside its edge, shows where it ends (#421), as wide as asked, its corners square, smoothed
/// where the edge falls between pixels; the canvas itself isn't touched, and without the line
/// nothing is drawn there.
#[test]
fn a_line_round_the_canvas_shows_just_outside_its_edge() {
    use procraft_engine::geom::Affine;
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(10, 10);
    doc.background_visible = false;
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 100, height: 100, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    // the canvas 40 pixels square from (30, 30) (from `left` across), no grid lines anywhere
    let mut draw = |left: f32, border: Option<procraft_gpu::CanvasBorder>| {
        let to_screen = Affine { a: 4.0, b: 0.0, c: 0.0, d: 4.0, e: left, f: 30.0 };
        let grid =
            SurroundGrid { spacing: 1000.0, origin: [500.0, 500.0], width: 0.0, border, ..SurroundGrid::default() };
        canvas.render(
            &gpu,
            &mut doc,
            Some(Target {
                view: &view,
                format,
                size: (100, 100),
                to_screen,
                surround: [0.2, 0.2, 0.2],
                grid: Some(grid),
                selection: None,
                backdrop: None,
                convert: None,
                lut: None,
                crisp_from: f32::INFINITY,
                look: None,
                traced: false,
            }),
        );
        read(&gpu, &target, 100, 100)
    };
    let red = Some(procraft_gpu::CanvasBorder { color: [1.0, 0.0, 0.0], width: 2.0 });
    let px = draw(30.0, red);
    let surround = [51, 51, 51, 255];
    // two pixels wide outside each side, the canvas inside showing the surround through it
    assert_eq!(pixel(&px, 100, 27, 50), surround);
    assert_eq!(pixel(&px, 100, 28, 50), [255, 0, 0, 255]);
    assert_eq!(pixel(&px, 100, 29, 50), [255, 0, 0, 255]);
    assert_eq!(pixel(&px, 100, 30, 50), surround, "the canvas's own edge");
    assert_eq!(pixel(&px, 100, 50, 50), surround);
    assert_eq!(pixel(&px, 100, 69, 50), surround);
    assert_eq!(pixel(&px, 100, 70, 50), [255, 0, 0, 255]);
    assert_eq!(pixel(&px, 100, 71, 50), [255, 0, 0, 255]);
    assert_eq!(pixel(&px, 100, 72, 50), surround);
    assert_eq!(pixel(&px, 100, 50, 28), [255, 0, 0, 255]);
    assert_eq!(pixel(&px, 100, 50, 71), [255, 0, 0, 255]);
    // square corners
    assert_eq!(pixel(&px, 100, 28, 28), [255, 0, 0, 255]);
    assert_eq!(pixel(&px, 100, 71, 71), [255, 0, 0, 255]);
    // half a pixel along: the edge between pixels, the line smoothed over three of them, as much
    // line in all
    let px = draw(30.5, red);
    let row: Vec<f32> = (26..32).map(|x| (f32::from(pixel(&px, 100, x, 50)[0]) - 51.0) / 204.0).collect();
    let line: f32 = row.iter().sum();
    assert!((line - 2.0).abs() < 0.05, "{row:?}");
    assert!((row[2] - 0.5).abs() < 0.05 && (row[3] - 1.0).abs() < 0.02 && (row[4] - 0.5).abs() < 0.05, "{row:?}");
    // none asked: nothing there
    let px = draw(30.0, None);
    for x in [28, 29, 70, 71] {
        assert_eq!(pixel(&px, 100, x, 50), surround, "{x}");
    }
}

#[test]
fn a_frosted_region_shows_what_is_behind_it_blurred() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(100, 100);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 400, height: 100, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    // the white canvas on the left quarter, the dark surround right of it from x = 100, and a
    // region across that edge
    let to_screen = View::fit((100, 100), (100, 100)).to_screen();
    let regions = [[40.0, 10.0, 300.0, 90.0, 12.0, 1.0]];
    canvas.render(
        &gpu,
        &mut doc,
        Some(Target {
            view: &view,
            format,
            size: (400, 100),
            to_screen,
            surround: [0.0, 0.0, 0.0],
            grid: None,
            selection: None,
            backdrop: Some(Backdrop { regions: &regions, windows: &[], sigma: 24.0, window_sigma: 2.0 }),
            convert: None,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
    let px = read(&gpu, &target, 400, 100);
    let red = |x: u32, y: u32| pixel(&px, 400, x, y)[0];
    // outside the region: as it was
    assert_eq!(red(20, 50), 255, "canvas left of the region");
    assert_eq!(red(350, 50), 0, "surround right of the region");
    assert_eq!(red(70, 5), 255, "canvas above the region");
    // inside: the edge spread out, falling from white to dark across it
    let (a, b, c, d) = (red(50, 50), red(90, 50), red(110, 50), red(150, 50));
    assert!(a > b && b > c && c > d, "{a} {b} {c} {d}");
    assert!((150..250).contains(&b) && (5..105).contains(&c), "{b} {c}");
    assert!(red(250, 50) < 3 && a > 240, "far from the edge: {}", red(250, 50));
    // the rounded corner leaves the canvas as it was
    assert_eq!(red(41, 11), 255);
}

/// The glass's blurred scene is drawn again only when what it shows could have changed: kept
/// while the canvas stays put and changes only far from the glass, drawn again when the view
/// moves or the canvas changes near it, and then as a canvas that never kept one shows it.
#[test]
fn the_glass_is_blurred_again_only_when_what_it_shows_changes() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let (w, h) = (400u32, 100u32);
    let make_target = || {
        gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glass kept"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        })
    };
    let target = make_target();
    let view = target.create_view(&Default::default());
    // a 300 square canvas a pixel to a pixel at the left of the window; the glass over its top
    // right corner (x 250 to 300, y 0 to 30) and the surround past it
    let regions = [[250.0, 0.0, 390.0, 30.0, 8.0, 1.0]];
    let backdrop = Some(Backdrop { regions: &regions, windows: &[], sigma: 24.0, window_sigma: 2.0 });
    let fitted = View::centred(Vec2::new(150.0, 150.0), 1.0, 0.0, (300, 300)).unwrap().to_screen();
    let show = |canvas: &mut Canvas, doc: &mut Document, view: &wgpu::TextureView, to_screen| {
        canvas.render(
            &gpu,
            doc,
            Some(Target {
                view,
                format,
                size: (w, h),
                to_screen,
                surround: [0.0, 0.0, 0.0],
                grid: None,
                selection: None,
                backdrop,
                convert: None,
                lut: None,
                crisp_from: f32::INFINITY,
                look: None,
                traced: false,
            }),
        );
    };
    let mut doc = Document::new(300, 300);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    show(&mut canvas, &mut doc, &view, fitted);
    assert_eq!(canvas.frosts(), 1);
    // nothing changed: kept
    show(&mut canvas, &mut doc, &view, fitted);
    assert_eq!(canvas.frosts(), 1);
    // a stroke at the bottom left, far from the glass: the canvas drawn again, the glass kept
    let layer = doc.current();
    canvas.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(40.0, 260.0), 10.0)]);
    let composites = canvas.composites();
    show(&mut canvas, &mut doc, &view, fitted);
    canvas.end_stroke();
    show(&mut canvas, &mut doc, &view, fitted);
    assert!(canvas.composites() > composites);
    assert_eq!(canvas.frosts(), 1, "a change far from the glass");
    // one under it: blurred again
    canvas.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(280.0, 20.0), 10.0)]);
    show(&mut canvas, &mut doc, &view, fitted);
    canvas.end_stroke();
    show(&mut canvas, &mut doc, &view, fitted);
    let after = canvas.frosts();
    assert!(after > 1, "a change under the glass");
    // the view moved: blurred again
    let moved = View::centred(Vec2::new(152.0, 150.0), 1.0, 0.0, (300, 300)).unwrap().to_screen();
    show(&mut canvas, &mut doc, &view, moved);
    assert_eq!(canvas.frosts(), after + 1);
    show(&mut canvas, &mut doc, &view, fitted);
    assert_eq!(canvas.frosts(), after + 2);
    // another far away, kept: what shows is as a canvas that drew its glass afresh shows it
    canvas.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(60.0, 240.0), 10.0)]);
    canvas.end_stroke();
    show(&mut canvas, &mut doc, &view, fitted);
    assert_eq!(canvas.frosts(), after + 2);
    let kept = read(&gpu, &target, w, h);
    let fresh_target = make_target();
    let fresh_view = fresh_target.create_view(&Default::default());
    let mut fresh = Canvas::new(&gpu, &doc).unwrap();
    for (at, r) in [(Vec2::new(40.0, 260.0), 10.0), (Vec2::new(280.0, 20.0), 10.0), (Vec2::new(60.0, 240.0), 10.0)] {
        fresh.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
        fresh.add_stamps(&[dot(at, r)]);
        fresh.end_stroke();
    }
    show(&mut fresh, &mut doc, &fresh_view, fitted);
    let drawn = read(&gpu, &fresh_target, w, h);
    assert_eq!(kept, drawn);
    // and the glass shows the stroke under it, blurred: darker than the white canvas there
    assert!(pixel(&kept, w, 280, 20)[0] < 250, "{:?}", pixel(&kept, w, 280, 20));
}

/// A canvas with a hard edge at x = 100 shown in a 400 x 100 target, under `backdrop`.
fn frosted_edge(gpu: &Gpu, regions: &[[f32; 6]], windows: &[[f32; 6]]) -> Vec<u8> {
    let mut doc = Document::new(100, 100);
    doc.background = [1.0, 1.0, 1.0];
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("glass target"),
        size: wgpu::Extent3d { width: 400, height: 100, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    canvas.render(
        gpu,
        &mut doc,
        Some(Target {
            view: &view,
            format,
            size: (400, 100),
            to_screen: View::fit((100, 100), (100, 100)).to_screen(),
            surround: [0.0, 0.0, 0.0],
            grid: None,
            selection: None,
            backdrop: Some(Backdrop { regions, windows, sigma: 24.0, window_sigma: 2.0 }),
            convert: None,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
    read(gpu, &target, 400, 100)
}

#[test]
fn a_window_in_the_glass_only_softens_what_is_behind() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // frost across the edge, and a window in it lower down
    let frost = [[40.0, 0.0, 300.0, 100.0, 0.0, 1.0]];
    let window = [[40.0, 50.0, 300.0, 100.0, 0.0, 1.0]];
    let px = frosted_edge(&gpu, &frost, &window);
    let red = |x: u32, y: u32| pixel(&px, 400, x, y)[0];
    // the frost spreads the edge far; through the window it stays near the edge
    assert!((30..240).contains(&red(120, 20)), "frost 20 past the edge: {}", red(120, 20));
    assert!(red(120, 75) < 10, "window 20 past the edge: {}", red(120, 75));
    assert!(red(80, 75) > 245, "window 20 short of the edge: {}", red(80, 75));
    // softened all the same: a pixel beside the edge is neither
    assert!((20..235).contains(&red(99, 75)), "at the edge: {}", red(99, 75));
    // a window with no frost anywhere still draws
    let alone = frosted_edge(&gpu, &[], &window);
    assert!((20..235).contains(&pixel(&alone, 400, 99, 75)[0]));
    assert_eq!(pixel(&alone, 400, 99, 25)[0], 255, "above the window: as it was");
}

/// The white canvas on black with its left edge at x = 200 of a 400 x 200 target, frost over the
/// target's left quarter and a window across the edge, as a screen of `density` pixels a point
/// has them (the frost blurred 23.5 points, the window `window_pt`); row 100 across the window
/// (x 150 to 250), and where it rises from 10% to 90% of white (target pixels, between pixels).
fn edge_through_a_window(gpu: &Gpu, density: f32, window_pt: f32) -> (Vec<u8>, f32, f32) {
    let mut doc = Document::new(100, 100);
    doc.background = [1.0, 1.0, 1.0];
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("thin glass"),
        size: wgpu::Extent3d { width: 400, height: 200, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let regions = [[0.0, 0.0, 100.0, 200.0, 0.0, 1.0]];
    let windows = [[150.0, 40.0, 250.0, 160.0, 0.0, 1.0]];
    canvas.render(
        gpu,
        &mut doc,
        Some(Target {
            view: &view,
            format,
            size: (400, 200),
            to_screen: procraft_engine::geom::Affine { a: 2.0, b: 0.0, c: 0.0, d: 2.0, e: 200.0, f: 0.0 },
            surround: [0.0, 0.0, 0.0],
            grid: None,
            selection: None,
            backdrop: Some(Backdrop {
                regions: &regions,
                windows: &windows,
                sigma: 23.5 * density,
                window_sigma: window_pt * density,
            }),
            convert: None,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
    let px = read(gpu, &target, 400, 200);
    let row: Vec<u8> = (150..250).map(|x| pixel(&px, 400, x, 100)[0]).collect();
    // where the row first reaches `v`, between the pixels either side
    let reaches = |v: f32| {
        let i = row.iter().position(|&p| f32::from(p) >= v).unwrap();
        let (a, b) = (f32::from(row[i.saturating_sub(1)]), f32::from(row[i]));
        150.0 + i as f32 - if b > a { (b - v) / (b - a) } else { 0.0 }
    };
    (row.clone(), reaches(0.1 * 255.0), reaches(0.9 * 255.0))
}

#[test]
fn the_slider_tracks_thin_glass_softens_an_edge_by_its_own_blur_at_every_density() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a Gaussian of sigma s takes an edge from 10% to 90% over 2.563 s
    for density in [1.0, 1.5, 2.0, 2.625, 3.0] {
        let sigma = 1.9 * density;
        let (row, x10, x90) = edge_through_a_window(&gpu, density, 1.9);
        let width = x90 - x10;
        // as the window's blur has it (and the canvas's own smoothed edge, about a pixel)
        let (least, most) = (0.7 * 2.563 * sigma, 1.25 * 2.563 * sigma + 1.5);
        // the panels' small scene spread over a texel, as the window showed it before (and still
        // does over a model)
        let (_, c10, c90) = edge_through_a_window(&gpu, density, 0.0);
        println!(
            "density {density}: 10-90% over {width:.2} px (sigma {sigma:.2}: {:.2}); over the panels' scene {:.2}",
            2.563 * sigma,
            c90 - c10
        );
        assert!((least..=most).contains(&width), "density {density}: {width:.2} px, not {least:.2}..{most:.2}");
        assert!(width < c90 - c10, "density {density}: no sharper than the panels' scene");
        // centred on the edge, at x 200 (pixel 199's middle is 199.5)
        assert!(((x10 + x90) / 2.0 - 200.0).abs() < 1.0, "density {density}: {x10} {x90}");
        // rising all the way, black to white, with no steps back
        assert!(row.windows(2).all(|w| u16::from(w[1]) + 1 >= u16::from(w[0])), "density {density}: {row:?}");
        assert_eq!((row[0], row[99]), (0, 255), "density {density}");
    }
}

#[test]
fn a_window_in_the_glass_shows_a_slanted_edge_without_steps() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // the white canvas turned 30 degrees on black, its edge running down through a window; the
    // frost's 24 px blur draws the scene four times smaller, whose texels would show as steps
    let mut doc = Document::new(100, 100);
    doc.background = [1.0, 1.0, 1.0];
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("slanted glass"),
        size: wgpu::Extent3d { width: 400, height: 200, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let turned =
        View::centred(procraft_engine::geom::Vec2::new(50.0, 50.0), 1.6, 30f32.to_radians(), (400, 200)).unwrap();
    let window = [[0.0, 0.0, 400.0, 200.0, 0.0, 1.0]];
    canvas.render(
        &gpu,
        &mut doc,
        Some(Target {
            view: &view,
            format,
            size: (400, 200),
            to_screen: turned.to_screen(),
            surround: [0.0, 0.0, 0.0],
            grid: None,
            selection: None,
            backdrop: Some(Backdrop { regions: &[], windows: &window, sigma: 24.0, window_sigma: 2.0 }),
            convert: None,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
    let px = read(&gpu, &target, 400, 200);
    // where each row first turns light, going in from the left: along a straight edge it moves
    // a little each row, never in jumps of a texel's size
    let crossing = |y: u32| (0..400u32).find(|&x| pixel(&px, 400, x, y)[0] >= 128);
    let rows: Vec<u32> = (60..140).filter_map(crossing).collect();
    assert!(rows.len() > 70, "the edge crosses the rows looked at");
    let jumps: Vec<u32> = rows.windows(2).map(|w| w[0].abs_diff(w[1])).collect();
    let most = jumps.iter().copied().max().unwrap_or(0);
    assert!(most <= 2, "the edge jumps {most} px between rows: {jumps:?}");
}

/// The white 100 square canvas shown on black in a 400 x 200 target through `view`, read back.
fn shown_on_black(gpu: &Gpu, view: &View) -> Vec<u8> {
    let mut doc = Document::new(100, 100);
    doc.background = [1.0, 1.0, 1.0];
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("canvas edge"),
        size: wgpu::Extent3d { width: 400, height: 200, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let target_view = target.create_view(&Default::default());
    canvas.render(
        gpu,
        &mut doc,
        Some(Target {
            view: &target_view,
            format,
            size: (400, 200),
            to_screen: view.to_screen(),
            surround: [0.0, 0.0, 0.0],
            grid: None,
            selection: None,
            backdrop: None,
            convert: None,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
    read(gpu, &target, 400, 200)
}

#[test]
fn a_turned_canvas_s_sides_are_smooth_and_an_upright_one_s_stay_sharp() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // turned 30 degrees: along each row its left side crosses, a pixel there is partly covered
    // (drawn all or nothing before: steps along the side)
    let turned =
        View::centred(procraft_engine::geom::Vec2::new(50.0, 50.0), 1.6, 30f32.to_radians(), (400, 200)).unwrap();
    let px = shown_on_black(&gpu, &turned);
    let red = |x: u32, y: u32| pixel(&px, 400, x, y)[0];
    let mut rows = 0;
    for y in 60..120 {
        let Some(x) = (0..400u32).find(|&x| red(x, y) > 0) else { continue };
        rows += 1;
        assert!(red(x, y) < 250, "row {y}: the first lit pixel ({x}) is all canvas: {}", red(x, y));
        // and past it, the canvas whole
        assert_eq!(red(x + 3, y), 255, "row {y}");
    }
    assert_eq!(rows, 60, "the side crosses every row looked at");
    // a pixel well outside is untouched, one well inside all canvas
    assert_eq!(red(200, 100), 255);
    assert_eq!(red(5, 5), 0);
    // upright, a whole pixel to a canvas pixel, on whole pixels: as sharp as ever
    let upright = View::centred(procraft_engine::geom::Vec2::new(50.0, 50.0), 1.0, 0.0, (400, 200)).unwrap();
    let px = shown_on_black(&gpu, &upright);
    assert!(px.chunks(4).all(|p| p[0] == 0 || p[0] == 255), "an upright canvas's edge stays hard");
    assert_eq!(pixel(&px, 400, 150, 50)[0], 255);
    assert_eq!(pixel(&px, 400, 249, 149)[0], 255);
    assert_eq!(pixel(&px, 400, 250, 150)[0], 0);
    assert_eq!(pixel(&px, 400, 149, 49)[0], 0);
}

/// A turned canvas, its edge worked out from the view as it is drawn (not by the shader's
/// derivatives, which a PowerVR B-Series' Vulkan drew nothing of the canvas with), covers as many
/// target pixels as its area at the zoom, at every turn: the white 100 square at 1.2, 14400
/// pixels (170 across its diagonal, within the 200 high target); within 0.2% (a wrong pixel size along the edge, the edge smoothed over a canvas pixel
/// in place of a target pixel, say, is 10 or more times that), and its middle all canvas.
#[test]
fn a_turned_canvas_covers_its_area_in_target_pixels_with_its_edge_smoothed_from_the_view() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let area = 100.0 * 100.0 * 1.2f64 * 1.2;
    for degrees in [0.0f32, 7.0, 30.0, 45.0, 90.0, 133.0] {
        let view =
            View::centred(procraft_engine::geom::Vec2::new(50.0, 50.0), 1.2, degrees.to_radians(), (400, 200)).unwrap();
        let px = shown_on_black(&gpu, &view);
        let covered: f64 = px.chunks(4).map(|p| f64::from(p[0]) / 255.0).sum();
        let off = (covered / area - 1.0).abs();
        println!("turned {degrees}°: {covered:.1} target pixels covered against {area:.1} ({:.3}% off)", off * 100.0);
        assert!(off < 0.002, "turned {degrees}°: {covered:.1} pixels covered against {area:.1}");
        assert_eq!(pixel(&px, 400, 200, 100)[0], 255, "turned {degrees}°: the middle");
    }
}

/// What the glass over the bars costs a frame: the canvas shown with and without it, at the
/// tablet's size, waiting for the GPU each time. Run with `--ignored --nocapture`.
#[test]
#[ignore]
fn glass_cost() {
    let Some(gpu) = gpu() else { return };
    let (w, h) = (2560u32, 1600u32);
    let mut doc = Document::new(2732, 2048);
    doc.background = [0.8, 0.7, 0.6];
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("glass cost"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let to_screen = View::fit((2732, 2048), (w, h)).to_screen();
    // the top bar and the side bar, 2 pixels a point, and its two tracks
    let regions = [[0.0, 0.0, 2560.0, 88.0, 0.0, 1.0], [-40.0, 260.0, 102.0, 1298.0, 40.0, 1.0]];
    let windows = [[10.0, 272.0, 90.0, 612.0, 26.0, 1.0], [10.0, 756.0, 90.0, 1096.0, 26.0, 1.0]];
    let sigma = 47.0;
    let mut frames = |backdrop: Option<Backdrop<'_>>| {
        let mut each: Vec<f64> = (0..240)
            .map(|_| {
                let t = std::time::Instant::now();
                canvas.render(
                    &gpu,
                    &mut doc,
                    Some(Target {
                        view: &view,
                        format,
                        size: (w, h),
                        to_screen,
                        surround: [0.15, 0.15, 0.15],
                        grid: None,
                        selection: None,
                        backdrop,
                        convert: None,
                        lut: None,
                        crisp_from: f32::INFINITY,
                        look: None,
                        traced: false,
                    }),
                );
                gpu.flush();
                t.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        each.drain(..40);
        each.sort_by(f64::total_cmp);
        (each[each.len() / 2], each[each.len() * 9 / 10])
    };
    let glass = Some(Backdrop { regions: &regions, windows: &windows, sigma, window_sigma: 3.8 });
    for round in 0..3 {
        let (none, none_90) = frames(None);
        let (with, with_90) = frames(glass);
        println!(
            "round {round}: no glass {none:.3} ms (90% {none_90:.3}), glass {with:.3} ms (90% {with_90:.3}), +{:.3} ms",
            with - none
        );
    }
}

#[test]
fn the_canvas_is_shown_in_the_targets_colour_space() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(10, 10);
    doc.background = [1.0, 0.0, 0.0];
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 10, height: 10, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    // an sRGB canvas on a Display P3 screen: its red is P3's (234, 51, 35)
    let convert = Some(Profile::Srgb.matrix_to(Profile::DisplayP3));
    canvas.render(
        &gpu,
        &mut doc,
        Some(Target {
            view: &view,
            format,
            size: (10, 10),
            to_screen: View::fit((10, 10), (10, 10)).to_screen(),
            surround: [0.0; 3],
            grid: None,
            selection: None,
            backdrop: None,
            convert,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
    let px = read(&gpu, &target, 10, 10);
    let [r, g, b, _] = pixel(&px, 10, 5, 5);
    assert!(r.abs_diff(234) <= 1 && g.abs_diff(51) <= 1 && b.abs_diff(35) <= 1, "{r} {g} {b}");
}

#[test]
fn a_colour_table_moves_the_canvas_colours() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(10, 10);
    doc.background = [1.0, 0.25, 0.0];
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 10, height: 10, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    // a table turning each colour round (red to green to blue to red) and inverting it
    let grid = 17;
    let mut values = Vec::new();
    for r in 0..grid {
        for g in 0..grid {
            for b in 0..grid {
                let v = |i: usize| 1.0 - i as f32 / (grid - 1) as f32;
                values.extend([v(b), v(r), v(g)]);
            }
        }
    }
    let lut = canvas.display_lut(&gpu, &procraft_engine::cms::Lut { grid, outputs: 3, values });
    canvas.render(
        &gpu,
        &mut doc,
        Some(Target {
            view: &view,
            format,
            size: (10, 10),
            to_screen: View::fit((10, 10), (10, 10)).to_screen(),
            surround: [0.0; 3],
            grid: None,
            selection: None,
            backdrop: None,
            convert: None,
            lut: Some(&lut),
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
    let px = read(&gpu, &target, 10, 10);
    let [r, g, b, _] = pixel(&px, 10, 5, 5);
    // (1, 0.25, 0) becomes (1 - 0, 1 - 1, 1 - 0.25)
    assert!(r >= 254 && g <= 1 && b.abs_diff(191) <= 2, "{r} {g} {b}");
}

/// The canvas's display is checked once before it is first shown, with the pipeline the screen
/// draws it with (discord: a moto g56's PowerVR B-Series showed nothing of the canvas, the
/// surround and its grid alone, build after build): here it draws, on each target format, zoomed
/// in or out to each of the display's averages, and through a colour table; and a display made to
/// draw nothing is found blank, which sends a Vulkan run to OpenGL ES (the core's frame loop).
#[test]
fn the_canvas_s_display_is_checked_before_it_is_first_shown() {
    use procraft_gpu::DisplayCheck;
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let side = 64u32;
    let formats = [
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Bgra8Unorm,
        wgpu::TextureFormat::Rgba8UnormSrgb,
        wgpu::TextureFormat::Bgra8UnormSrgb,
    ];
    // the canvas 6400 pixels on a side down to 16, each zoom a pipeline of its own; a table
    let canvases = [16u32, 64, 100, 160, 224, 259, 400];
    let mut checked = 0;
    for format in formats {
        for (k, canvas_side) in canvases.into_iter().enumerate() {
            let table = k == 2;
            let mut doc = Document::new(canvas_side, canvas_side);
            doc.background = [0.9, 0.3, 0.1];
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            let lut = table.then(|| {
                let values = (0..8).flat_map(|i| [(i >> 2) & 1, (i >> 1) & 1, i & 1].map(|c| c as f32)).collect();
                canvas.display_lut(&gpu, &procraft_engine::cms::Lut { grid: 2, outputs: 3, values })
            });
            let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let view = target.create_view(&Default::default());
            assert_eq!(canvas.display_check(), None, "checked before it was shown");
            let shown = |canvas: &mut Canvas, doc: &mut Document| {
                canvas.render(
                    &gpu,
                    doc,
                    Some(Target {
                        view: &view,
                        format,
                        size: (side, side),
                        to_screen: View::fit((canvas_side, canvas_side), (side, side)).to_screen(),
                        surround: [0.0; 3],
                        grid: None,
                        selection: None,
                        backdrop: None,
                        convert: None,
                        lut: lut.as_ref(),
                        crisp_from: f32::INFINITY,
                        look: None,
                        traced: false,
                    }),
                );
            };
            shown(&mut canvas, &mut doc);
            assert_eq!(
                canvas.display_check(),
                Some(DisplayCheck::Shows),
                "{format:?}, a canvas {canvas_side} pixels on a side, table {table}"
            );
            assert!(!canvas.display_blank());
            checked += 1;
            // made to draw nothing, as the phone's did: found blank at the next check
            canvas.emulate_blank_display(true);
            assert_eq!(canvas.display_check(), None);
            shown(&mut canvas, &mut doc);
            assert_eq!(canvas.display_check(), Some(DisplayCheck::Blank), "{format:?}, {canvas_side}");
            assert!(canvas.display_blank());
            // and checked once: the frames after it make no other
            canvas.emulate_blank_display(false);
            shown(&mut canvas, &mut doc);
            assert_eq!(canvas.display_check(), Some(DisplayCheck::Shows));
            shown(&mut canvas, &mut doc);
            assert_eq!(canvas.display_check(), Some(DisplayCheck::Shows));
        }
    }
    eprintln!("the display checked on {checked} formats and zooms, on {:?}", gpu.backend());
}

fn read(gpu: &Gpu, texture: &wgpu::Texture, width: u32, height: u32) -> Vec<u8> {
    let padded = (width * 4).div_ceil(256) * 256;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(padded * height),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
    gpu.queue.submit([encoder.finish()]);
    buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let mapped = buffer.slice(..).get_mapped_range().unwrap();
    mapped.chunks(padded as usize).flat_map(|row| row[..(width * 4) as usize].to_vec()).collect()
}

#[test]
fn the_predicted_tail_shows_but_never_paints() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(100, 100);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 100, height: 100, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let to_screen = View::fit((100, 100), (100, 100)).to_screen();
    let frame = |canvas: &mut Canvas, doc: &mut Document| {
        canvas.render(
            &gpu,
            doc,
            Some(Target {
                view: &view,
                format,
                size: (100, 100),
                to_screen,
                surround: [0.0; 3],
                grid: None,
                selection: None,
                backdrop: None,
                convert: None,
                lut: None,
                crisp_from: f32::INFINITY,
                look: None,
                traced: false,
            }),
        );
        read(&gpu, &target, 100, 100)
    };
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(20.0, 50.0), 5.0)]);
    canvas.set_prediction(&[dot(Vec2::new(80.0, 50.0), 5.0)]);
    let px = frame(&mut canvas, &mut doc);
    assert_eq!(pixel(&px, 100, 20, 50), [0, 0, 0, 255], "the stroke");
    assert_eq!(pixel(&px, 100, 80, 50), [0, 0, 0, 255], "the predicted tail");
    assert_eq!(pixel(&canvas.read_composite(&gpu).unwrap(), 100, 80, 50), [255, 255, 255, 255], "not in the canvas");
    canvas.end_stroke();
    let px = frame(&mut canvas, &mut doc);
    assert_eq!(pixel(&px, 100, 80, 50), [255, 255, 255, 255], "gone when the stroke ends");
    assert_eq!(pixel(&px, 100, 20, 50), [0, 0, 0, 255]);
}

#[test]
fn a_predicted_tail_shows_a_tiny_stamp_as_strong_as_the_stamp_that_replaces_it() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 100, height: 100, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let to_screen = View::fit((100, 100), (100, 100)).to_screen();
    // the round tip and a shape, the same stamp laid at one place and predicted at another, thinned
    // by a taper so that the round tip's rim doesn't take it past a pixel
    for shape in [None, Some(0)] {
        for radius in [0.3, 0.6, 3.0] {
            let thin = |x: f32| Stamp { taper: 0.0, ..dot(Vec2::new(x, 50.5), radius) };
            let mut doc = Document::new(100, 100);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            canvas.begin_stroke(doc.current(), StrokeStyle { shape, ..style(StrokeTool::Paint, 1.0) });
            canvas.add_stamps(&[thin(20.5)]);
            canvas.set_prediction(&[thin(80.5)]);
            canvas.render(
                &gpu,
                &mut doc,
                Some(Target {
                    view: &view,
                    format,
                    size: (100, 100),
                    to_screen,
                    surround: [0.0; 3],
                    grid: None,
                    selection: None,
                    backdrop: None,
                    convert: None,
                    lut: None,
                    crisp_from: f32::INFINITY,
                    look: None,
                    traced: false,
                }),
            );
            let px = read(&gpu, &target, 100, 100);
            let (laid, predicted) = (pixel(&px, 100, 20, 50)[0], pixel(&px, 100, 80, 50)[0]);
            assert!(laid < 250 && laid.abs_diff(predicted) < 8, "{shape:?} {radius}: {laid} {predicted}");
            canvas.end_stroke();
        }
    }
}

#[test]
fn a_round_tip_under_a_pixel_across_lays_only_its_area_of_one() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a taper's thinnest tip fades out, where over a pixel across the tip keeps its strength
    let middle = |radius: f32| {
        let mut doc = Document::new(16, 16);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
        canvas.add_stamps(&[Stamp { taper: 0.0, ..dot(Vec2::new(8.5, 8.5), radius) }]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        pixel(&layer, 16, 8, 8)[3]
    };
    let (thinnest, thin, full) = (middle(0.25), middle(0.4), middle(1.0));
    assert!(thinnest < 70 && thin > thinnest + 30 && full > 240, "{thinnest} {thin} {full}");
}

/// A hard round stamp's edge reads as a crisp disc picture's does through its levels, as every tip
/// of the reference's is read: it falls from nine tenths to a tenth over 1.1 to 1.9 px at radii of
/// 6, 20 and 60 (the reference's hard round, its picture read so: 1.30 to 1.57), where the
/// formula's one-pixel rim fell over 0.7 (a stroke of such stamps built its edge up to half a
/// pixel, a stair of whole pixels zoomed in). Read texel by texel (no filtering) it keeps that rim.
#[test]
fn a_round_stamp_s_edge_is_as_soft_as_a_disc_picture_s_read_through_its_levels() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let side = 160_u32;
    let ramp = |radius: f32, sharp: bool| {
        let mut doc = Document::new(side, side);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut s = style(StrokeTool::Paint, 1.0);
        s.hardness = 1.0;
        s.shape_sharp = sharp;
        canvas.begin_stroke(doc.current(), s);
        let c = Vec2::new(80.3, 80.6);
        canvas.add_stamps(&[dot(c, radius)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        // the coverage by distance from the middle: the median of each tenth of a pixel
        let mut bins = vec![Vec::new(); 1000];
        for y in 0..side {
            for x in 0..side {
                let d = ((x as f32 + 0.5 - c.x).powi(2) + (y as f32 + 0.5 - c.y).powi(2)).sqrt();
                if let Some(bin) = bins.get_mut((d * 10.0) as usize) {
                    bin.push(f32::from(pixel(&layer, side, x, y)[3]) / 255.0);
                }
            }
        }
        let profile: Vec<(f32, f32)> = bins
            .iter_mut()
            .enumerate()
            .filter(|(_, b)| !b.is_empty())
            .map(|(k, b)| {
                b.sort_by(f32::total_cmp);
                (k as f32 / 10.0 + 0.05, b[b.len() / 2])
            })
            .collect();
        let falls_below = |t: f32| {
            let k = profile.iter().position(|p| p.1 < t).unwrap();
            let (inner, outer) = (profile[k - 1], profile[k]);
            inner.0 + (inner.1 - t) / (inner.1 - outer.1).max(1e-6) * (outer.0 - inner.0)
        };
        falls_below(0.1) - falls_below(0.9)
    };
    for radius in [6.0, 20.0, 60.0] {
        let (soft, sharp) = (ramp(radius, false), ramp(radius, true));
        eprintln!("radius {radius}: edge {soft:.2} px read through its levels, {sharp:.2} texel by texel");
        assert!(soft > 1.1 && soft < 1.9, "radius {radius}: {soft}");
        assert!(sharp < 1.0, "radius {radius}: {sharp}");
    }
}

#[test]
fn a_leaning_pen_shades_a_stamp_down_its_shape_cubed() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a stamp 24 pixels in radius, whole and fully shaded by the lean: read down and across its
    // middle
    let laid = |gradation: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
        canvas.add_stamps(&[Stamp { gradation, ..dot(Vec2::new(32.5, 32.5), 24.0) }]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        [(32, 22), (32, 32), (32, 42), (22, 32), (42, 32)].map(|(x, y)| f32::from(pixel(&layer, 64, x, y)[3]))
    };
    let (whole, shaded) = (laid(0.0), laid(1.0));
    // the shading runs from none at the shape's top to all of it at its bottom, cubed: the
    // shape spans its quad less the quad's reach past it
    let fill = 24.0 / (24.0 + std::f32::consts::FRAC_1_SQRT_2);
    for (k, dy) in [(0, -10.0f32), (1, 0.0), (2, 10.0)] {
        let down = 0.5 + 0.5 * dy / 24.0 * fill;
        let wanted = whole[k] * down.powi(3);
        assert!((shaded[k] - wanted).abs() <= 3.0, "{dy}: {} against {wanted} ({whole:?} {shaded:?})", shaded[k]);
    }
    // the same across it
    assert!((shaded[3] - shaded[4]).abs() <= 1.0 && (shaded[3] - shaded[1]).abs() <= 1.0, "{shaded:?}");
}

#[test]
fn paint_laid_in_place_shows_no_predicted_tail_over_the_canvas() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(100, 100);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let style = StrokeStyle {
        rendering: Rendering::Gradual,
        laid_in_place: true,
        ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
    };
    canvas.begin_stroke(doc.current(), style);
    assert!(!canvas.shows_tip());
    canvas.add_stamps(&[dot(Vec2::new(20.0, 50.0), 5.0)]);
    canvas.set_prediction(&[dot(Vec2::new(80.0, 50.0), 5.0)]);
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_composite(&gpu).unwrap(), 100, 80, 50), [255, 255, 255, 255]);
    canvas.end_stroke();
}

#[test]
fn a_dual_brush_shows_no_tip_its_second_hasnt_reached() {
    let Some(gpu) = gpu() else { return };
    let doc = Document::new(100, 100);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let paint = style(StrokeTool::Paint, 1.0);
    canvas.begin_dual_stroke(
        doc.current(),
        paint,
        procraft_gpu::SecondStroke { style: paint, mode: 0, threshold: -1.0, classic: false },
    );
    assert!(!canvas.shows_tip());
    canvas.end_stroke();
}

#[test]
fn a_stroke_tip_shows_until_the_next_one_replaces_it() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(100, 100);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let at = |canvas: &mut Canvas, doc: &mut Document, x: u32| {
        canvas.render(&gpu, doc, None);
        pixel(&canvas.read_composite(&gpu).unwrap(), 100, x, 50)
    };
    let (black, white) = ([0, 0, 0, 255], [255, 255, 255, 255]);
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    assert!(canvas.shows_tip());
    canvas.add_stamps(&[dot(Vec2::new(20.0, 50.0), 5.0)]);
    canvas.set_tip(&[dot(Vec2::new(40.0, 50.0), 5.0)]);
    assert_eq!(at(&mut canvas, &mut doc, 40), black, "the tip");
    // the next tip takes the last one's place; stamps kept stay
    canvas.set_tip(&[dot(Vec2::new(60.0, 50.0), 5.0)]);
    assert_eq!(at(&mut canvas, &mut doc, 40), white, "the old tip gone");
    assert_eq!(at(&mut canvas, &mut doc, 60), black);
    canvas.add_stamps(&[dot(Vec2::new(80.0, 50.0), 5.0)]);
    assert_eq!(at(&mut canvas, &mut doc, 60), white, "stamps drawn for good take the tip off");
    assert_eq!(at(&mut canvas, &mut doc, 80), black);
    // a tip still showing as the stroke ends is not kept
    canvas.set_tip(&[dot(Vec2::new(60.0, 50.0), 5.0)]);
    canvas.end_stroke();
    assert_eq!(at(&mut canvas, &mut doc, 60), white);
    assert_eq!(at(&mut canvas, &mut doc, 20), black);
    canvas.undo();
    assert_eq!(at(&mut canvas, &mut doc, 20), white);
}

#[test]
fn paced_stamps_appear_as_soon_as_they_are_rendered() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let size = (620, 320);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let (_screen, view) = window_target(&gpu, size, format);
    let target = || shown_on(&view, format, size, procraft_engine::geom::Affine::IDENTITY, None);
    let mut doc = Document::new(size.0, size.1);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.set_dry_paced(true, Some(1.0));
    canvas.render(&gpu, &mut doc, Some(target()));

    let mut paint = style(StrokeTool::Paint, 1.0);
    paint.rendering = Rendering::Strongest;
    canvas.begin_stroke(doc.current(), paint);
    let at = |canvas: &Canvas, x, y| canvas.read_composite_pixel(&gpu, x, y).unwrap();
    let (black, white) = ([0, 0, 0, 255], [255, 255, 255, 255]);
    canvas.set_tip(&[dot(Vec2::new(550.0, 260.0), 8.0)]);
    canvas.render(&gpu, &mut doc, Some(target()));
    assert_eq!(at(&canvas, 550, 260), black);

    // The large stamps fill the first frame's budget. The connecting stamps must wait.
    let mut stamps = vec![dot(Vec2::new(170.0, 160.0), 135.0); 185];
    stamps.extend((300..=530).step_by(10).map(|x| dot(Vec2::new(x as f32, 160.0), 24.0)));
    canvas.add_stamps(&stamps);
    canvas.set_tip(&[dot(Vec2::new(570.0, 160.0), 25.0)]);

    canvas.render(&gpu, &mut doc, Some(target()));
    assert!(canvas.catching_up());
    assert_eq!(at(&canvas, 170, 160), black);
    assert_eq!(at(&canvas, 525, 160), white, "still queued");
    assert_eq!(at(&canvas, 550, 260), white, "old tip removed");

    canvas.render(&gpu, &mut doc, Some(target()));
    assert!(!canvas.catching_up());
    assert_eq!(at(&canvas, 525, 160), black, "the deferred stamps show while the stroke is open");
    assert_eq!(at(&canvas, 570, 160), black, "the deferred tip is visible");

    canvas.end_stroke();
    canvas.render_finished(&gpu, &mut doc);
    assert_eq!(at(&canvas, 525, 160), black, "the same stamps are committed on lift");
    assert_eq!(at(&canvas, 570, 160), white, "the temporary tip was removed");
}

/// A stroke of [`frames_after_the_lift`]: its style, its second, how far down it goes, how many stamps
/// it (and its second) has.
type Lifted = (StrokeStyle, Option<procraft_gpu::SecondStroke>, f32, usize);

/// What each frame after a stroke's lift shows, its canvas paced as on a slow GPU (a share of its
/// stamps a frame): over a painted layer, `strokes` drawn one after another (a style, its second, how
/// far down, how many stamps), each lifted long before it is all laid, the next begun in the gap;
/// then `after` (an undo, say), then frames until all is laid. The picture before, as each frame leaves it, and as laid at once by a canvas
/// that isn't paced.
fn frames_after_the_lift(
    gpu: &Gpu,
    strokes: &[Lifted],
    after: &dyn Fn(&mut Canvas),
) -> (Vec<u8>, Vec<Vec<u8>>, Vec<u8>) {
    let size = (640, 480);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let (_screen, view) = window_target(gpu, size, format);
    let target = || shown_on(&view, format, size, procraft_engine::geom::Affine::IDENTITY, None);
    let drawn = |paced: bool| {
        let mut doc = Document::new(size.0, size.1);
        let mut canvas = Canvas::new(gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.4, 0.7, 0.5], 1.0));
        let row = |y: f32| (0..16).map(move |i| Stamp::round(Vec2::new(i as f32 * 42.0, y), 60.0, 1.0));
        canvas.add_stamps(&row(120.0).chain(row(360.0)).collect::<Vec<_>>());
        canvas.end_stroke();
        canvas.render(gpu, &mut doc, Some(target()));
        let before = canvas.read_composite(gpu).unwrap();
        canvas.set_dry_paced(true, paced.then_some(1.0));
        canvas.set_in_place_rate(paced.then_some(1.0));
        let mut frames = Vec::new();
        let frame = |canvas: &mut Canvas, doc: &mut Document, frames: &mut Vec<Vec<u8>>| {
            canvas.render(gpu, doc, Some(target()));
            frames.push(canvas.read_composite(gpu).unwrap());
        };
        for &(style, second, y, n) in strokes {
            match second {
                Some(second) => canvas.begin_dual_stroke(doc.current(), style, second),
                None => canvas.begin_stroke(doc.current(), style),
            }
            let along = |radius: f32, y: f32| -> Vec<Stamp> {
                let at = |i: usize| 420.0 * i as f32 / n as f32;
                (0..n)
                    .map(|i| Stamp {
                        time_ms: i as f64 * 400.0 / n as f64,
                        distance: at(i),
                        ..Stamp::round(Vec2::new(110.0 + at(i), y), radius, 0.6)
                    })
                    .collect()
            };
            // (a dual brush's parts by turns, as its input comes)
            let (own, seconds) = (along(100.0, y), along(140.0, y + 10.0));
            for (own, seconds) in own.chunks(100).zip(seconds.chunks(100)) {
                if second.is_some() {
                    canvas.add_second_stamps(seconds);
                }
                canvas.add_stamps(own);
            }
            frame(&mut canvas, &mut doc, &mut frames);
            if !paced {
                canvas.end_stroke();
                continue;
            }
            canvas.end_stroke();
            frame(&mut canvas, &mut doc, &mut frames);
        }
        after(&mut canvas);
        for _ in 0..400 {
            let waits = canvas.lays_over_frames();
            frame(&mut canvas, &mut doc, &mut frames);
            if !waits {
                break;
            }
        }
        assert!(!canvas.lays_over_frames(), "all laid");
        canvas.render_finished(gpu, &mut doc);
        frames.push(canvas.read_composite(gpu).unwrap());
        (before, frames)
    };
    let (_, at_once) = drawn(false);
    let (before, frames) = drawn(true);
    (before, frames, at_once.last().cloned().unwrap())
}

/// How far apart two pictures' pixels come, a channel at most.
fn apart_by(a: &[u8], b: &[u8]) -> Vec<u8> {
    a.chunks(4).zip(b.chunks(4)).map(|(a, b)| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0)).collect()
}

/// A stroke goes on showing after the pen lifts while its last stamps are still being laid, on a
/// GPU that can't keep up (#554): no frame shows less of it than the one before it. The picture drew a
/// stroke over its layer only while it was open, so as the pen lifted it vanished, whole, and came
/// back once all of it was laid: 0.65 s of a blank canvas on a tablet, a watercolour brush 587 px
/// across; a plain heavy brush's, a glaze and an eraser's too, on any GPU that far behind. Each of
/// those and a smudge; and two strokes, the second begun while the first is still being laid. Each comes out as laid at once. Printed: the frames
/// after the lift of each.
#[test]
fn a_lifted_stroke_still_being_laid_goes_on_showing() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let paint = |colour: [f32; 3], opacity: f32, rendering| StrokeStyle {
        rendering,
        hardness: 0.7,
        ..StrokeStyle::new(StrokeTool::Paint, colour, opacity)
    };
    let heavy = paint([0.8, 0.1, 0.1], 1.0, Rendering::Strongest);
    let glaze = paint([0.8, 0.2, 0.1], 0.9, Rendering::Gradual);
    let dual = paint([0.7, 0.1, 0.2], 1.0, Rendering::Capped);
    let second = procraft_gpu::SecondStroke {
        style: StrokeStyle { hardness: 0.3, ..dual },
        mode: 1,
        threshold: -1.0,
        classic: false,
    };
    let blue = paint([0.1, 0.2, 0.9], 0.8, Rendering::Strongest);
    let erase = StrokeStyle { hardness: 0.7, ..StrokeStyle::new(StrokeTool::Erase, [0.0; 3], 1.0) };
    let smudge = StrokeStyle::new(StrokeTool::Smudge, [0.0; 3], 1.0);
    let kinds: [(&str, Vec<Lifted>); 7] = [
        ("a heavy brush", vec![(heavy, None, 240.0, 3000)]),
        ("a glaze", vec![(glaze, None, 240.0, 3000)]),
        ("a dual brush", vec![(dual, Some(second), 240.0, 1200)]),
        ("an eraser", vec![(erase, None, 240.0, 3000)]),
        ("a smudge", vec![(smudge, None, 240.0, 1500)]),
        ("a heavy brush, then another", vec![(heavy, None, 130.0, 3000), (blue, None, 350.0, 3000)]),
        ("a dual brush, then a heavy one", vec![(dual, Some(second), 130.0, 1200), (blue, None, 350.0, 3000)]),
    ];
    let mut wrong = Vec::new();
    for (name, styles) in kinds {
        let (before, frames, at_once) = frames_after_the_lift(&gpu, &styles, &|_| {});
        // what each frame shows of the strokes: where it is plainly apart from the picture before
        let shows: Vec<Vec<u8>> = frames.iter().map(|f| apart_by(f, &before)).collect();
        let pixels = |s: &[u8]| s.iter().filter(|d| **d > 24).count();
        let lost = shows.windows(2).map(|w| w[0].iter().zip(&w[1]).filter(|(a, b)| **a > 24 && **b < 6).count());
        let lost: Vec<usize> = lost.collect();
        let last = apart_by(frames.last().unwrap(), &at_once).into_iter().max().unwrap_or(0);
        println!(
            "{name}: {} frames from the lift, showing {:?} pixels; lost from one to the next {:?} at most; {last} \
             levels from laid at once",
            frames.len(),
            shows.iter().map(|s| pixels(s)).collect::<Vec<_>>(),
            lost.iter().max()
        );
        if frames.len() < 7 {
            wrong.push(format!("{name}: {} frames: it was laid too soon to tell", frames.len()));
        }
        // (a smudge of a layer mostly one colour changes it along its edges)
        let least = if name == "a smudge" { 200 } else { 20_000 };
        assert!(pixels(shows.last().unwrap()) > least, "{name}: laid");
        // (a smudge drags paint about: a pixel in a hundred may come back to near what it was)
        let may = if name == "a smudge" { pixels(shows.last().unwrap()) / 100 } else { 0 };
        if lost.iter().any(|&n| n > may) {
            wrong.push(format!("{name}: {lost:?} pixels of it gone from one frame to the next"));
        }
        if last > 2 {
            wrong.push(format!("{name}: {last} levels from it laid at once"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("; "));
}

/// A stroke undone while its last stamps are still being laid is off the picture in the next frame,
/// and stays off as the rest of it is laid (#554); redone in that gap as well, it shows again and
/// comes out as laid at once.
#[test]
fn a_lifted_stroke_undone_while_still_being_laid_is_gone_at_once() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let heavy = StrokeStyle {
        rendering: Rendering::Strongest,
        hardness: 0.7,
        ..StrokeStyle::new(StrokeTool::Paint, [0.8, 0.1, 0.1], 1.0)
    };
    let (before, frames, _) = frames_after_the_lift(&gpu, &[(heavy, None, 240.0, 3000)], &|c| c.undo());
    let shown: Vec<usize> =
        frames.iter().map(|f| apart_by(f, &before).into_iter().filter(|d| *d > 0).count()).collect();
    println!("undone after its 2nd frame: {shown:?} pixels of it shown");
    assert!(frames.len() >= 7, "{} frames: it was laid too soon to tell", frames.len());
    assert!(shown[0] > 1000 && shown[1] >= shown[0], "shown before: {shown:?}");
    assert!(shown.iter().skip(2).all(|n| *n == 0), "gone from the next frame on: {shown:?}");
    let redone = |c: &mut Canvas| {
        c.undo();
        c.redo();
    };
    let (_, frames, at_once) = frames_after_the_lift(&gpu, &[(heavy, None, 240.0, 3000)], &redone);
    let apart = apart_by(frames.last().unwrap(), &at_once).into_iter().max().unwrap_or(0);
    assert!(apart <= 1, "redone, {apart} levels from it laid at once");
}

/// A read beside the frames (a time-lapse frame, the autosave) waits for what they lay a share at
/// a time only as far as the stroke still open: an ended stroke's queued end counts, the open
/// stroke's own stamps don't (a read that counted them waited until that stroke ended).
#[test]
fn work_laid_over_frames_counts_an_ended_strokes_not_the_open_ones() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(100, 100);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.render(&gpu, &mut doc, None);
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(20.0, 50.0), 5.0)]);
    assert!(!canvas.lays_over_frames(), "an open stroke's own stamps");
    canvas.end_stroke();
    assert!(canvas.lays_over_frames(), "its end queued");
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(60.0, 50.0), 5.0)]);
    assert!(canvas.lays_over_frames(), "the ended stroke's end, queued before the open one's stamps");
    canvas.render(&gpu, &mut doc, None);
    canvas.add_stamps(&[dot(Vec2::new(70.0, 50.0), 5.0)]);
    assert!(!canvas.lays_over_frames(), "only the open stroke's stamps left");
    canvas.end_stroke();
    assert!(canvas.lays_over_frames());
    canvas.render(&gpu, &mut doc, None);
    assert!(!canvas.lays_over_frames());
}

#[test]
fn a_transform_moves_the_layer_and_undoes_as_one_step() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    canvas.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(16.0, 16.0), 4.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);

    let at = |x: f32, y: f32| {
        [Vec2::new(x, y), Vec2::new(x + 64.0, y), Vec2::new(x + 64.0, y + 64.0), Vec2::new(x, y + 64.0)]
    };
    // moved 20 right and 10 down: each layer pixel comes from 20 left and 10 up
    let to_source = Homography::quad_to_quad(at(20.0, 10.0), at(0.0, 0.0)).unwrap().to_f32();
    canvas.begin_transform(layer);
    assert!(canvas.is_transforming());
    canvas.set_transform(to_source, Resample::Nearest);
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_layer(&gpu, layer).unwrap();
    assert_eq!(pixel(&px, 64, 36, 26), [0, 0, 0, 255]);
    assert_eq!(pixel(&px, 64, 16, 16)[3], 0);
    // redrawn from the copy each time, so moving it again does not lose what left the canvas
    canvas.set_transform(Homography::quad_to_quad(at(60.0, 0.0), at(0.0, 0.0)).unwrap().to_f32(), Resample::Bilinear);
    canvas.set_transform(to_source, Resample::Bicubic);
    canvas.end_transform(true);
    canvas.render(&gpu, &mut doc, None);
    assert!(!canvas.is_transforming());
    let px = canvas.read_layer(&gpu, layer).unwrap();
    assert_eq!(pixel(&px, 64, 36, 26), [0, 0, 0, 255]);
    assert_eq!(pixel(&px, 64, 16, 16)[3], 0);

    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_layer(&gpu, layer).unwrap();
    assert_eq!(pixel(&px, 64, 16, 16), [0, 0, 0, 255]);
    assert_eq!(pixel(&px, 64, 36, 26)[3], 0);
    canvas.redo();
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_layer(&gpu, layer).unwrap(), 64, 36, 26), [0, 0, 0, 255]);

    // cancelled: put back, with no new step
    canvas.undo();
    canvas.begin_transform(layer);
    canvas.set_transform(to_source, Resample::Nearest);
    canvas.end_transform(false);
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_layer(&gpu, layer).unwrap();
    assert_eq!(pixel(&px, 64, 16, 16), [0, 0, 0, 255]);
    assert_eq!(pixel(&px, 64, 36, 26)[3], 0);
    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_layer(&gpu, layer).unwrap(), 64, 16, 16)[3], 0);
}

#[test]
fn a_warp_mesh_redraws_the_layer_from_its_copy() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    canvas.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(16.0, 16.0), 4.0)]);
    canvas.end_stroke();
    canvas.begin_transform(layer);
    // the copy's top-left 32 × 32 drawn 20 right and 10 down, as two triangles
    let corner = |x: f32, y: f32| [x + 20.0, y + 10.0, x, y];
    let mesh = [
        corner(0.0, 0.0),
        corner(32.0, 0.0),
        corner(32.0, 32.0),
        corner(0.0, 0.0),
        corner(32.0, 32.0),
        corner(0.0, 32.0),
    ];
    canvas.set_transform_mesh(&mesh, Resample::Nearest);
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_layer(&gpu, layer).unwrap();
    assert_eq!(pixel(&px, 64, 36, 26), [0, 0, 0, 255]);
    assert_eq!(pixel(&px, 64, 16, 16)[3], 0);
    canvas.end_transform(true);
    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_layer(&gpu, layer).unwrap(), 64, 16, 16), [0, 0, 0, 255]);
}

#[test]
fn a_selection_keeps_paint_inside_and_stripes_the_rest() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // the left half selected
    let coverage: Vec<u8> = (0..64 * 64).map(|i| if i % 64 < 32 { 255 } else { 0 }).collect();
    canvas.set_selection(&gpu, Some(&coverage));
    assert!(canvas.has_selection());
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(32.0, 32.0), 12.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_layer(&gpu, doc.current()).unwrap();
    assert_eq!(pixel(&px, 64, 26, 32), [0, 0, 0, 255]);
    assert_eq!(pixel(&px, 64, 38, 32)[3], 0);

    // white canvas shown 1:1: bands of grey over the right half only
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 64, height: 64, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let stripes = procraft_gpu::Stripes { period: 8.0, drift: 0.0, coverage: 0.5 };
    let to_screen = procraft_engine::geom::Affine::IDENTITY;
    canvas.render(
        &gpu,
        &mut doc,
        Some(Target {
            view: &view,
            format,
            size: (64, 64),
            to_screen,
            surround: [0.0; 3],
            grid: None,
            selection: Some(procraft_gpu::SelectionLook::Stripes(stripes)),
            backdrop: None,
            convert: None,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
    let shown = read(&gpu, &texture, 64, 64);
    let row: Vec<u8> = (32..48).map(|x| pixel(&shown, 64, x, 50)[0]).collect();
    // over white the dark bands show at half coverage, the light ones not at all
    assert!(row.contains(&255) && row.iter().any(|&v| (120..=135).contains(&v)), "{row:?}");
    assert!((0..16).all(|x| pixel(&shown, 64, x, 50)[0] == 255));
    canvas.set_selection(&gpu, None);
    assert!(!canvas.has_selection());
}

/// A feathered selection's edge, while its feathering is dragged: a dark line where it fades out
/// to a tenth selected, over the bands or alone (with no look, as Color Fill's fill shows it),
/// one canvas pixel wide on each row; none once let go.
#[test]
fn a_feathered_selection_shows_a_line_where_it_fades_to_a_tenth() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // fully selected up to x 20, fading out to nothing at x 40 (a tenth at x 38)
    let fade = |x: usize| (255.0 * (1.0 - (x as f32 - 20.0) / 20.0).clamp(0.0, 1.0)).round() as u8;
    let coverage: Vec<u8> = (0..64 * 64).map(|i| fade(i % 64)).collect();
    canvas.set_selection(&gpu, Some(&coverage));
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 64, height: 64, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let shown = |canvas: &mut Canvas, doc: &mut Document, look: Option<procraft_gpu::SelectionLook>| {
        canvas.render(
            &gpu,
            doc,
            Some(Target {
                view: &view,
                format,
                size: (64, 64),
                to_screen: procraft_engine::geom::Affine::IDENTITY,
                surround: [0.0; 3],
                grid: None,
                selection: look,
                backdrop: None,
                convert: None,
                lut: None,
                crisp_from: f32::INFINITY,
                look: None,
                traced: false,
            }),
        );
        let px = read(&gpu, &texture, 64, 64);
        (0..64).map(|x| pixel(&px, 64, x, 30)[0]).collect::<Vec<u8>>()
    };
    let tenth = (0..64).find(|&x| fade(x) < 26).unwrap();
    // with no look and no line, the white canvas alone
    assert!(shown(&mut canvas, &mut doc, None).iter().all(|&v| v == 255));
    // the line alone: the first pixel under a tenth, dark; the rest white
    canvas.set_selection_edge(true);
    let row = shown(&mut canvas, &mut doc, None);
    let dark: Vec<usize> = (0..64).filter(|&x| row[x] < 100).collect();
    assert_eq!(dark, vec![tenth], "{row:?}");
    // over the bands, there too
    let stripes = procraft_gpu::Stripes { period: 8.0, drift: 0.0, coverage: 0.5 };
    let row = shown(&mut canvas, &mut doc, Some(procraft_gpu::SelectionLook::Stripes(stripes)));
    assert!(row[tenth] < 40, "{row:?}");
    // let go: gone
    canvas.set_selection_edge(false);
    assert!(shown(&mut canvas, &mut doc, None).iter().all(|&v| v == 255));
}

#[test]
fn adjustments_redraw_the_layer_and_keep_to_the_selection() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    // a red square across the middle
    let mut red = StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0);
    red.hardness = 1.0;
    canvas.begin_stroke(layer, red);
    canvas.add_stamps(&[dot(Vec2::new(32.0, 32.0), 20.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);

    // no chroma left: the grey of red's luma
    canvas.begin_transform(layer);
    canvas.set_filter(procraft_gpu::Filter::Hsb { hue: 0.0, saturation: 0.0, brightness: 0.0 });
    canvas.render(&gpu, &mut doc, None);
    let [r, g, b, a] = pixel(&canvas.read_layer(&gpu, layer).unwrap(), 64, 32, 32);
    assert!(r.abs_diff(g) <= 1 && g.abs_diff(b) <= 1 && r.abs_diff(76) <= 2 && a == 255, "{r} {g} {b}");
    // half a turn: the opposite of red
    canvas.set_filter(procraft_gpu::Filter::Hsb { hue: std::f32::consts::PI, saturation: 1.0, brightness: 0.0 });
    canvas.render(&gpu, &mut doc, None);
    let [r, g, b, _] = pixel(&canvas.read_layer(&gpu, layer).unwrap(), 64, 32, 32);
    assert!(g > r && b > r, "{r} {g} {b}");
    // put back
    canvas.end_transform(false);
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_layer(&gpu, layer).unwrap(), 64, 32, 32), [255, 0, 0, 255]);

    // blurred, with the left half selected: only the left half softens
    let coverage: Vec<u8> = (0..64 * 64).map(|i| if i % 64 < 32 { 255 } else { 0 }).collect();
    canvas.set_selection(&gpu, Some(&coverage));
    canvas.begin_transform(layer);
    canvas.set_filter(procraft_gpu::Filter::Blur { sigma: 6.0 });
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_layer(&gpu, layer).unwrap();
    // the left edge of the disc spreads outwards, the right edge stays sharp (full a pixel inside
    // its edge's softening, nothing past it)
    assert!(pixel(&px, 64, 9, 32)[3] > 10, "{:?}", pixel(&px, 64, 9, 32));
    assert_eq!(pixel(&px, 64, 53, 32)[3], 0);
    assert_eq!(pixel(&px, 64, 49, 32), [255, 0, 0, 255]);
    canvas.end_transform(true);
    canvas.render(&gpu, &mut doc, None);
    assert!(canvas.can_undo());
    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_layer(&gpu, layer).unwrap(), 64, 9, 32)[3], 0);
    // a wide blur runs at a smaller size
    canvas.begin_transform(layer);
    canvas.set_filter(procraft_gpu::Filter::Blur { sigma: 60.0 });
    canvas.end_transform(true);
    canvas.render(&gpu, &mut doc, None);
}

#[test]
fn a_narrow_blur_is_a_gaussian_of_every_pixel_either_side() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (w, h) = (48u32, 40u32);
    let mut doc = Document::new(w, h);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    // noise, premultiplied: every pixel unlike its neighbours
    let mut seed = 7u32;
    let mut next = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 24) as u8
    };
    let picture: Vec<u8> = (0..w * h)
        .flat_map(|_| {
            let a = next();
            let c = [next(), next(), next()].map(|v| (u16::from(v) * u16::from(a) / 255) as u8);
            [c[0], c[1], c[2], a]
        })
        .collect();
    canvas.upload_layer(&gpu, layer, &picture).unwrap();
    // each pass a Gaussian out to three sigmas either side, the edges held, kept to 8 bits between
    let pass = |src: &[u8], across: bool, sigma: f32| -> Vec<u8> {
        let reach = (sigma * 3.0).ceil().min(64.0) as i32;
        let weights: Vec<f32> = (-reach..=reach).map(|k| (-((k * k) as f32) / (2.0 * sigma * sigma)).exp()).collect();
        let total: f32 = weights.iter().sum();
        let mut out = vec![0u8; src.len()];
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                for c in 0..4 {
                    let mut sum = 0.0;
                    for (k, wt) in (-reach..=reach).zip(&weights) {
                        let (sx, sy) = if across {
                            ((x + k).clamp(0, w as i32 - 1), y)
                        } else {
                            (x, (y + k).clamp(0, h as i32 - 1))
                        };
                        sum += f32::from(src[((sy * w as i32 + sx) * 4 + c) as usize]) * wt;
                    }
                    out[((y * w as i32 + x) * 4 + c) as usize] = (sum / total).round() as u8;
                }
            }
        }
        out
    };
    for sigma in [0.7, 2.5, 6.0, 7.9] {
        canvas.begin_transform(layer);
        canvas.set_filter(procraft_gpu::Filter::Blur { sigma });
        canvas.render(&gpu, &mut doc, None);
        let blurred = canvas.read_layer(&gpu, layer).unwrap();
        let expected = pass(&pass(&picture, true, sigma), false, sigma);
        let most = blurred.iter().zip(&expected).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
        assert!(most <= 2, "sigma {sigma}: off by {most}");
        canvas.end_transform(false);
        canvas.render(&gpu, &mut doc, None);
    }
}

/// The Gaussian blur painted on, worked out on the CPU along one row of a picture whose rows are
/// all alike (each pass kept to 8 bits as the GPU keeps them): the row halved for each level as
/// mip levels are, each level blurred by `3 + 2k` taps, read back between texels at the canvas's
/// pixels, between two levels by `amount`, and the least mixed into the row as it was.
fn pyramid_row(row: &[f32], amount: f32) -> Vec<f32> {
    let w = row.len();
    let levels = procraft_gpu::pyramid_levels(w as u32, 1) as usize;
    let blur = |src: &[f32], k: usize| -> Vec<f32> {
        let taps = (3 + 2 * k) as f32;
        let (sigma, reach) = (taps / 3.0, taps as i32 - 1);
        let weights: Vec<f32> = (-reach..=reach).map(|j| (-((j * j) as f32) / (2.0 * sigma * sigma)).exp()).collect();
        let total: f32 = weights.iter().sum();
        let n = src.len() as i32;
        (0..n)
            .map(|x| {
                let sum: f32 =
                    (-reach..=reach).zip(&weights).map(|(j, wt)| src[(x + j).clamp(0, n - 1) as usize] * wt).sum();
                (sum / total).round()
            })
            .collect()
    };
    let mut unblurred = row.to_vec();
    let mut pyramid = Vec::new();
    for k in 0..levels {
        if k > 0 {
            let lw = (w >> k).max(1);
            unblurred = (0..lw)
                .map(|i| ((unblurred[2 * i] + unblurred[(2 * i + 1).min(unblurred.len() - 1)]) / 2.0).round())
                .collect();
        }
        pyramid.push(blur(&unblurred, k));
    }
    let read = |level: &[f32], x: usize| -> f32 {
        let p = (x as f32 + 0.5) / w as f32 * level.len() as f32 - 0.5;
        let i = p.floor();
        let f = p - i;
        let at = |j: f32| level[(j.max(0.0) as usize).min(level.len() - 1)];
        at(i) * (1.0 - f) + at(i + 1.0) * f
    };
    let up = (levels as f32 + 1.0) * amount;
    let level = (up - 1.0).max(0.0);
    let low = level.floor().min(levels as f32 - 1.0) as usize;
    let high = (low + 1).min(levels - 1);
    let between = (level - level.floor()).clamp(0.0, 1.0);
    (0..w)
        .map(|x| {
            let blurred = read(&pyramid[low], x) * (1.0 - between) + read(&pyramid[high], x) * between;
            (row[x] + (blurred - row[x]) * up.min(1.0)).round()
        })
        .collect()
}

/// The standard deviation of the drops along `row` (an edge blurred: its blur's own spread).
fn spread(row: &[f32]) -> f32 {
    let drops: Vec<f32> = row.windows(2).map(|w| w[0] - w[1]).collect();
    let total: f32 = drops.iter().sum();
    let mean = drops.iter().enumerate().map(|(i, d)| i as f32 * d).sum::<f32>() / total;
    (drops.iter().enumerate().map(|(i, d)| (i as f32 - mean).powi(2) * d).sum::<f32>() / total).sqrt()
}

/// Painted on, the Gaussian blur reads each pixel from a pyramid of six ever wider blurs by its
/// amount: as worked out on the CPU, within a few levels of 8 bits; nothing at none, and at its
/// most only a quarter as wide as the plain blur at that amount was (the 60% it starts at: a
/// ninth).
#[test]
fn a_gaussian_blur_painted_on_reads_its_pyramid_as_worked_out() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    assert_eq!([1, 2, 3, 32, 33, 64, 1024, 4096].map(|s| procraft_gpu::pyramid_levels(s, 1)), [1, 1, 2, 5, 6, 6, 6, 6]);
    let (w, h) = (1024u32, 4u32);
    let mut doc = Document::new(w, h);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    // a hard edge: opaque black on the left half, clear on the right
    let picture: Vec<u8> = (0..w * h).flat_map(|i| if i % w < w / 2 { [0, 0, 0, 255] } else { [0; 4] }).collect();
    canvas.upload_layer(&gpu, layer, &picture).unwrap();
    let row: Vec<f32> = (0..w).map(|x| if x < w / 2 { 255.0 } else { 0.0 }).collect();
    println!("amount  spread (pyramid)  worked out  plain blur's sigma before");
    for amount in [0.0, 0.05, 0.1, 0.2, 0.35, 0.5, 0.6, 0.8, 1.0] {
        canvas.begin_transform(layer);
        canvas.set_filter(procraft_gpu::Filter::PyramidBlur { amount });
        canvas.render(&gpu, &mut doc, None);
        let px = canvas.read_layer(&gpu, layer).unwrap();
        canvas.end_transform(false);
        canvas.render(&gpu, &mut doc, None);
        let expected = pyramid_row(&row, amount);
        for y in 0..h {
            let got: Vec<f32> = (0..w).map(|x| f32::from(pixel(&px, w, x, y)[3])).collect();
            let most = got.iter().zip(&expected).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            assert!(most <= 3.0, "{amount}: row {y} off by {most}");
        }
        let got: Vec<f32> = (0..w).map(|x| f32::from(pixel(&px, w, x, 0)[3])).collect();
        let before = procraft_engine::selection::feather_radius(amount);
        println!("{amount:6.2} {:14.2} {:11.2} {before:12.2}", spread(&got), spread(&expected));
        if amount == 0.0 {
            assert!(got == row, "nothing at none");
        }
        if amount == 1.0 {
            assert!(spread(&got) * 4.0 < before, "{} against {before}", spread(&got));
        }
        if amount == 0.6 {
            assert!(spread(&got) * 9.0 < before, "{} against {before}", spread(&got));
        }
    }
}

#[test]
fn every_adjustment_draws_and_changes_the_layer() {
    use procraft_gpu::Filter;
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    let mut grey = StrokeStyle::new(StrokeTool::Paint, [0.5, 0.5, 0.5], 1.0);
    grey.hardness = 1.0;
    canvas.begin_stroke(layer, grey);
    canvas.add_stamps(&[dot(Vec2::new(32.0, 32.0), 14.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let original = canvas.read_layer(&gpu, layer).unwrap();
    let filters = [
        Filter::Sharpen { amount: 1.0 },
        Filter::Noise { amount: 1.0, frequency: 0.45, octaves: 3, turbulence: 0.2, kind: 0, multi: false, added: true },
        Filter::Noise { amount: 1.0, frequency: 0.2, octaves: 2, turbulence: 0.2, kind: 1, multi: true, added: false },
        Filter::Noise { amount: 1.0, frequency: 0.2, octaves: 1, turbulence: 0.2, kind: 2, multi: false, added: true },
        Filter::Motion { along: [20.0, 0.0] },
        Filter::Zoom { centre: [0.0, 0.0], amount: 0.3, toward: [0.0, 0.0] },
        Filter::Zoom { centre: [32.0, 64.0], amount: 0.3, toward: [0.0, -1.0] },
        Filter::Chromatic {
            centre: [0.0, 0.0],
            amount: 0.2,
            displace: false,
            offset: [0.0; 2],
            blur: 0.5,
            falloff: 0.2,
            transparency: 0.0,
        },
        Filter::Chromatic {
            centre: [0.0, 0.0],
            amount: 0.0,
            displace: true,
            offset: [6.0, 2.0],
            blur: 0.3,
            falloff: 0.0,
            transparency: 0.5,
        },
        Filter::Halftone { pitch: 8.0, kind: 0 },
        Filter::Halftone { pitch: 8.0, kind: 1 },
        Filter::Halftone { pitch: 8.0, kind: 2 },
        Filter::Bloom { sigma: 6.0, amount: 1.0, threshold: 0.0, transition: 1.0, burn: 0.15 },
        Filter::Glitch { kind: 0, amount: 1.0, values: [1.0, 0.3, 0.0], zoom: 1.0, seed: 0.5 },
        Filter::Glitch { kind: 1, amount: 1.0, values: [1.0, 0.5, 0.0], zoom: 0.2, seed: 0.5 },
        Filter::Glitch { kind: 2, amount: 1.0, values: [1.0, 0.3, 0.0], zoom: 1.0, seed: 0.5 },
        Filter::Glitch { kind: 3, amount: 1.0, values: [1.0, -0.5, 0.8], zoom: 0.5, seed: 0.5 },
    ];
    for f in filters {
        canvas.begin_transform(layer);
        canvas.set_filter(f);
        canvas.render(&gpu, &mut doc, None);
        let px = canvas.read_layer(&gpu, layer).unwrap();
        assert_ne!(px, original, "{f:?} changed nothing");
        canvas.end_transform(false);
        canvas.render(&gpu, &mut doc, None);
        assert_eq!(canvas.read_layer(&gpu, layer).unwrap(), original, "{f:?} was not put back");
    }
}

/// Noise's sliders as the adjustment gives them to the canvas (see the core's `adjust::noise`):
/// `amount`, `scale`, `octaves` and `turbulence` 0..1, added to the layer.
fn noise_filter(kind: u32, amount: f32, scale: f32, octaves: f32, turbulence: f32) -> procraft_gpu::Filter {
    procraft_gpu::Filter::Noise {
        amount: amount * 3.0,
        frequency: 0.0000517 + 0.4564 * (scale - 1.0).powi(4),
        octaves: (octaves * 4.0) as u32 + 1,
        turbulence: turbulence * 0.32,
        kind,
        multi: false,
        added: true,
    }
}

/// A grey layer `side` square through `filter`: its red channel.
fn noise_picture(gpu: &Gpu, side: u32, filter: procraft_gpu::Filter) -> Vec<f32> {
    let mut doc = Document::new(side, side);
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    let layer = doc.current();
    canvas.fill_layer(layer, [128, 128, 128]);
    canvas.render(gpu, &mut doc, None);
    canvas.begin_transform(layer);
    canvas.set_filter(filter);
    canvas.render(gpu, &mut doc, None);
    let px = canvas.read_layer(gpu, layer).unwrap();
    canvas.end_transform(false);
    px.as_chunks::<4>().0.iter().map(|p| f32::from(p[0])).collect()
}

/// Noise's turbulence swirls the noise, in every kind and at one octave as at many: where each
/// pixel's noise is read from moves, by about as much at the slider's least step as a pixel's worth
/// of the noise's change, by more at its full; how strong the noise is and the layer's grey stay as
/// they were. Nothing changes with no noise to swirl. Printed: the mean change of a pixel (0..255)
/// from none to this turbulence, and the noise's spread with none and with it.
#[test]
fn noise_turbulence_swirls_every_kind_without_changing_how_strong_it_is() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
    let spread = |v: &[f32]| {
        let m = mean(v);
        (v.iter().map(|x| (x - m) * (x - m)).sum::<f32>() / v.len() as f32).sqrt()
    };
    let apart = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f32>() / a.len() as f32;
    let mut wrong = Vec::new();
    println!("kind  scale  octaves  turbulence  mean |change|  spread (none -> this)");
    // scale 40%, about 17 pixels a lump, the noise's statistics over many lumps; and the tester's
    // 71%, about 300 pixels a lump, over a few
    for (side, scale, many) in [(256, 0.4, true), (512, 0.71, false)] {
        for kind in 0..3 {
            for octaves in [0.0, 0.85] {
                let still = noise_picture(&gpu, side, noise_filter(kind, 0.5, scale, octaves, 0.0));
                for turbulence in [0.2, 1.0] {
                    let swirled = noise_picture(&gpu, side, noise_filter(kind, 0.5, scale, octaves, turbulence));
                    let change = apart(&still, &swirled);
                    let (was, now) = (spread(&still), spread(&swirled));
                    println!("{kind} {scale:6.2} {octaves:8.2} {turbulence:11.1} {change:14.2} {was:10.2} -> {now:.2}");
                    let least = if turbulence < 0.5 { 1.0 } else { 4.0 };
                    if change <= least {
                        wrong.push(format!(
                            "kind {kind} scale {scale} octaves {octaves} turbulence {turbulence}: {change}"
                        ));
                    }
                    if many && (now / was - 1.0).abs() >= 0.25 {
                        wrong.push(format!(
                            "kind {kind} octaves {octaves} turbulence {turbulence}: spread {was} -> {now}"
                        ));
                    }
                    if many && (mean(&swirled) - mean(&still)).abs() >= 0.25 * was {
                        wrong.push(format!("kind {kind} octaves {octaves} turbulence {turbulence}: grey moved"));
                    }
                }
            }
            let none = noise_picture(&gpu, side, noise_filter(kind, 0.0, scale, 0.85, 0.0));
            let swirled = noise_picture(&gpu, side, noise_filter(kind, 0.0, scale, 0.85, 1.0));
            assert_eq!(none, swirled);
            assert!(none.iter().all(|&g| g == 128.0));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_zoom_blur_with_an_arrow_streaks_only_what_lies_ahead_of_its_centre() {
    use procraft_gpu::Filter;
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(128, 128);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    let mut ink = StrokeStyle::new(StrokeTool::Paint, [0.0; 3], 1.0);
    ink.hardness = 1.0;
    canvas.begin_stroke(layer, ink);
    // a dot ahead of the centre (64, 64) as the arrow points (up), one behind it, one to the side
    let (ahead, behind, side) = (Vec2::new(64.0, 24.0), Vec2::new(64.0, 104.0), Vec2::new(104.0, 62.0));
    canvas.add_stamps(&[dot(ahead, 5.0), dot(behind, 5.0), dot(side, 5.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let original = canvas.read_layer(&gpu, layer).unwrap();
    let alpha = |px: &[u8], x: u32, y: u32| pixel(px, 128, x, y)[3];
    let mut blurred = |toward: [f32; 2]| {
        canvas.begin_transform(layer);
        canvas.set_filter(Filter::Zoom { centre: [64.0, 64.0], amount: 0.5, toward });
        canvas.render(&gpu, &mut doc, None);
        let px = canvas.read_layer(&gpu, layer).unwrap();
        canvas.end_transform(false);
        canvas.render(&gpu, &mut doc, None);
        px
    };
    let one_way = blurred([0.0, -1.0]);
    // behind the centre and square to the arrow nothing moves
    let half = (64 * 128 * 4) as usize;
    assert_eq!(one_way[half..], original[half..], "behind the centre changed");
    assert!(alpha(&one_way, 104, 62).abs_diff(alpha(&original, 104, 62)) <= 16, "the side dot moved");
    // ahead, the dot is drawn out along its ray: thinner where it was, out beyond it
    assert_eq!(alpha(&original, 64, 10), 0);
    assert!(alpha(&one_way, 64, 10) > 40, "nothing streaked ahead: {}", alpha(&one_way, 64, 10));
    assert!(alpha(&one_way, 64, 24) < 200, "the dot ahead stayed: {}", alpha(&one_way, 64, 24));
    // all round, the dot behind streaks too
    let all_round = blurred([0.0, 0.0]);
    assert_eq!(alpha(&original, 64, 118), 0);
    assert!(alpha(&all_round, 64, 118) > 40, "nothing streaked all round: {}", alpha(&all_round, 64, 118));
}

#[test]
fn curves_gradient_maps_and_colour_balance_draw() {
    use procraft_gpu::Filter;
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(32, 32);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    let mut grey = StrokeStyle::new(StrokeTool::Paint, [0.5, 0.5, 0.5], 1.0);
    grey.hardness = 1.0;
    canvas.begin_stroke(layer, grey);
    canvas.add_stamps(&[dot(Vec2::new(16.0, 16.0), 12.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    // every channel to full: white
    let table: Vec<u8> = (0..256).flat_map(|_| [255u8, 255, 255, 255]).collect();
    canvas.set_table(&gpu, &table);
    canvas.begin_transform(layer);
    canvas.set_filter(Filter::Curves);
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_layer(&gpu, layer).unwrap(), 32, 16, 16), [255, 255, 255, 255]);
    // a red gradient, all the way
    let red: Vec<u8> = (0..256).flat_map(|_| [255u8, 0, 0, 255]).collect();
    canvas.set_table(&gpu, &red);
    canvas.set_filter(Filter::GradientMap { amount: 1.0 });
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_layer(&gpu, layer).unwrap(), 32, 16, 16), [255, 0, 0, 255]);
    // more red in the midtones: redder, as bright
    canvas.set_filter(Filter::ColorBalance { shadows: [0.0; 3], midtones: [1.0, 0.0, 0.0], highlights: [0.0; 3] });
    canvas.render(&gpu, &mut doc, None);
    let [r, g, _, _] = pixel(&canvas.read_layer(&gpu, layer).unwrap(), 32, 16, 16);
    assert!(r > g + 40, "{r} {g}");
    canvas.end_transform(false);
    canvas.render(&gpu, &mut doc, None);
}

/// A stamp of a liquify brush at (`x`, `y`), going right.
fn liquify_stamp(
    mode: procraft_gpu::LiquifyMode,
    [x, y]: [f32; 2],
    radius: f32,
    amount: f32,
) -> procraft_gpu::LiquifyStamp {
    procraft_gpu::LiquifyStamp { centre: [x, y], way: [1.0, 0.0], radius, amount, mode }
}

/// Where the paint in row `y` of `px` (`width` across) lies: the middle of each run of it.
fn runs_of_paint(px: &[u8], width: u32, y: u32) -> Vec<f32> {
    let row: Vec<f32> = (0..width).map(|x| f32::from(pixel(px, width, x, y)[3])).collect();
    let mut runs = Vec::new();
    let mut x = 0;
    while x < row.len() {
        if row[x] > 30.0 {
            let start = x;
            while x < row.len() && row[x] > 30.0 {
                x += 1;
            }
            let weight: f32 = row[start..x].iter().sum();
            runs.push(row[start..x].iter().enumerate().map(|(i, v)| (start + i) as f32 * v).sum::<f32>() / weight);
        }
        x += 1;
    }
    runs
}

#[test]
fn liquify_carries_the_picture_along_with_the_brush_as_measured() {
    use procraft_gpu::{Filter, LiquifyMode};
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(2048, 256);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    canvas.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
    let lines = [1284.0, 1339.0, 1404.0, 1459.0, 1524.0, 1579.0, 1637.0, 1695.0, 1756.0];
    for x in lines {
        canvas.add_stamps(&(0..256).step_by(2).map(|y| dot(Vec2::new(x, y as f32), 3.0)).collect::<Vec<_>>());
    }
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    canvas.begin_transform(layer);
    canvas.begin_liquify();
    // a brush of 351 from 600 to 1400 at full pressure, along the row looked at
    for k in 0..200 {
        let x = 600.0 + 4.0 * (k + 1) as f32;
        canvas.liquify_stamps(&[liquify_stamp(LiquifyMode::Push, [x, 128.0], 351.0, 4.0)]);
    }
    canvas.set_filter(Filter::Liquify { amount: 1.0 });
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_layer(&gpu, layer).unwrap();
    let runs = runs_of_paint(&px, 2048, 128);
    let measured = [1465.0, 1482.0, 1506.0, 1529.0, 1562.0, 1597.0, 1642.0, 1696.0, 1756.0];
    assert_eq!(runs.len(), measured.len(), "{runs:?}");
    for (run, wanted) in runs.iter().zip(measured) {
        assert!((run - wanted).abs() < 4.0, "{run} for {wanted}: {runs:?}");
    }
    canvas.end_transform(false);
    canvas.render(&gpu, &mut doc, None);
}

#[test]
fn liquify_twirls_as_long_as_it_works_and_rebuilds_as_fast_as_measured() {
    use procraft_gpu::{Filter, LiquifyMode};
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(256, 256);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    canvas.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(158.0, 128.0), 4.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    canvas.begin_transform(layer);
    canvas.begin_liquify();
    // 30 from the centre of a brush of 100: right turns clockwise on the screen, by 4 radians a
    // second at the centre and 0.82 of that there, so a quarter of a second takes it 0.82 round
    for _ in 0..25 {
        canvas.liquify_stamps(&[liquify_stamp(LiquifyMode::TwirlRight, [128.0, 128.0], 100.0, 0.01)]);
    }
    canvas.set_filter(Filter::Liquify { amount: 1.0 });
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_layer(&gpu, layer).unwrap();
    let (x, y) = (128.0 + 30.0 * 0.82f32.cos(), 128.0 + 30.0 * 0.82f32.sin());
    assert!(pixel(&px, 256, x as u32, y as u32)[3] > 100, "not at ({x}, {y})");
    assert!(pixel(&px, 256, 158, 128)[3] < 30, "still where it was");
    // half a second of rebuilding at the centre leaves 3% of it
    for _ in 0..50 {
        canvas.liquify_stamps(&[liquify_stamp(LiquifyMode::Reconstruct, [128.0, 128.0], 400.0, 0.01)]);
    }
    canvas.set_filter(Filter::Liquify { amount: 1.0 });
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_layer(&gpu, layer).unwrap();
    assert!(pixel(&px, 256, 158, 128)[3] > 100, "not back");
    canvas.end_transform(false);
    canvas.render(&gpu, &mut doc, None);
}

#[test]
fn liquify_held_long_goes_on_growing_and_doesnt_fold() {
    use procraft_gpu::{Filter, LiquifyMode};
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    canvas.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(32.0, 32.0), 6.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    canvas.begin_transform(layer);
    canvas.begin_liquify();
    for _ in 0..60 {
        canvas.liquify_stamps(&[liquify_stamp(LiquifyMode::Expand, [32.0, 32.0], 24.0, 0.05)]);
    }
    canvas.set_filter(Filter::Liquify { amount: 1.0 });
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_layer(&gpu, layer).unwrap();
    // all of it from the dot's middle: none from past the dot, as steps overshooting it would be
    for x in [32, 36, 40, 44] {
        assert!(pixel(&px, 64, x, 32)[3] > 200, "{x}: {:?}", pixel(&px, 64, x, 32));
    }
    canvas.liquify_clear();
    canvas.end_transform(true);
    canvas.render(&gpu, &mut doc, None);
}

#[test]
fn liquify_kept_at_part_of_itself_looks_as_it_did_shown_at_that_part() {
    use procraft_gpu::{Filter, LiquifyMode};
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(128, 128);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    canvas.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(50.0, 64.0), 8.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    canvas.begin_transform(layer);
    canvas.begin_liquify();
    for k in 0..30 {
        let x = 50.0 + k as f32;
        canvas.liquify_stamps(&[liquify_stamp(LiquifyMode::Push, [x, 64.0], 40.0, 1.0)]);
    }
    canvas.set_filter(Filter::Liquify { amount: 0.4 });
    canvas.render(&gpu, &mut doc, None);
    let shown = canvas.read_layer(&gpu, layer).unwrap();
    canvas.liquify_scale(0.4);
    canvas.set_filter(Filter::Liquify { amount: 1.0 });
    canvas.render(&gpu, &mut doc, None);
    let kept = canvas.read_layer(&gpu, layer).unwrap();
    let most = shown.iter().zip(&kept).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(most.is_some_and(|d| d <= 2), "{most:?}");
    canvas.end_transform(false);
    canvas.render(&gpu, &mut doc, None);
}

#[test]
fn liquify_steps_undo_and_redo_one_at_a_time_and_survive_the_edit_ending() {
    use procraft_gpu::{Filter, LiquifyMode};
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(128, 128);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    canvas.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(30.0, 40.0), 6.0), dot(Vec2::new(30.0, 90.0), 6.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let untouched = canvas.read_layer(&gpu, layer).unwrap();
    canvas.begin_transform(layer);
    canvas.begin_liquify();
    let push = |canvas: &mut Canvas, y: f32| {
        for k in 0..30 {
            canvas.liquify_stamps(&[liquify_stamp(LiquifyMode::Push, [30.0 + k as f32, y], 30.0, 1.0)]);
        }
    };
    let shown = |canvas: &mut Canvas, doc: &mut Document| {
        canvas.set_filter(Filter::Liquify { amount: 1.0 });
        canvas.render(&gpu, doc, None);
        canvas.read_layer(&gpu, layer).unwrap()
    };
    // two strokes, each its own step; a step that changed nothing is one too
    push(&mut canvas, 40.0);
    canvas.liquify_mark();
    let first = shown(&mut canvas, &mut doc);
    push(&mut canvas, 90.0);
    canvas.liquify_mark();
    let both = shown(&mut canvas, &mut doc);
    canvas.liquify_mark();
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(canvas.liquify_steps(), (3, 0));
    assert!(first != untouched && both != first);
    // back a step at a time, and forward again
    canvas.liquify_undo();
    assert!(shown(&mut canvas, &mut doc) == both, "the empty step undone changed the field");
    canvas.liquify_undo();
    assert!(shown(&mut canvas, &mut doc) == first, "the second stroke not undone alone");
    canvas.liquify_undo();
    assert!(shown(&mut canvas, &mut doc) == untouched, "the first stroke not undone");
    assert_eq!(canvas.liquify_steps(), (0, 3));
    canvas.liquify_redo();
    assert!(shown(&mut canvas, &mut doc) == first);
    canvas.liquify_redo();
    assert!(shown(&mut canvas, &mut doc) == both);
    // a new stroke after an undo leaves nothing to redo
    canvas.liquify_undo();
    push(&mut canvas, 40.0);
    canvas.liquify_mark();
    let again = shown(&mut canvas, &mut doc);
    assert_eq!(canvas.liquify_steps(), (2, 0));
    // set aside as the edit ends (kept), and taken up by the next: as it was, its steps with it
    canvas.keep_liquify();
    canvas.end_transform(true);
    canvas.render(&gpu, &mut doc, None);
    assert!(canvas.keeps_liquify());
    assert!(canvas.read_layer(&gpu, layer).unwrap() == again);
    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    assert!(canvas.read_layer(&gpu, layer).unwrap() == untouched);
    canvas.begin_transform(layer);
    canvas.resume_liquify();
    assert!(shown(&mut canvas, &mut doc) == again, "the field set aside didn't come back");
    assert!(!canvas.keeps_liquify());
    assert_eq!(canvas.liquify_steps(), (2, 0));
    canvas.liquify_undo();
    assert!(shown(&mut canvas, &mut doc) == first);
    canvas.keep_liquify();
    canvas.end_transform(false);
    canvas.forget_liquify();
    canvas.render(&gpu, &mut doc, None);
    assert!(!canvas.keeps_liquify());
    assert!(canvas.read_layer(&gpu, layer).unwrap() == untouched);
}

#[test]
fn an_adjustment_painted_on_shows_only_where_painted_and_clone_copies() {
    use procraft_gpu::Filter;
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    let mut red = StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0);
    red.hardness = 1.0;
    canvas.begin_stroke(layer, red);
    canvas.add_stamps(&[dot(Vec2::new(16.0, 32.0), 10.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);

    // brightness down everywhere, but painted on only at the left
    canvas.begin_transform(layer);
    canvas.begin_pencil();
    assert!(canvas.is_pencil());
    let mut white = StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0);
    white.hardness = 1.0;
    canvas.begin_pencil_stroke(layer, white);
    canvas.add_stamps(&[dot(Vec2::new(10.0, 32.0), 4.0)]);
    canvas.end_stroke();
    canvas.set_filter(Filter::Hsb { hue: 0.0, saturation: 1.0, brightness: -1.0 });
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_layer(&gpu, layer).unwrap();
    assert_eq!(pixel(&px, 64, 10, 32), [0, 0, 0, 255]);
    assert_eq!(pixel(&px, 64, 22, 32), [255, 0, 0, 255]);
    // clone: the red copied from 30 to the left onto where it is painted
    canvas.set_filter(Filter::Clone { offset: [6.0, 0.0] });
    canvas.begin_pencil_stroke(layer, white);
    canvas.add_stamps(&[dot(Vec2::new(10.0, 32.0), 4.0)]);
    canvas.end_stroke();
    canvas.set_filter(Filter::Clone { offset: [6.0, 0.0] });
    canvas.render(&gpu, &mut doc, None);
    canvas.end_transform(true);
    canvas.render(&gpu, &mut doc, None);
    assert!(!canvas.is_pencil());
    assert!(canvas.can_undo());
}

/// Strokes painting an adjustment on go into one mask, so the adjustment set after them reaches
/// every one; each is a step of the mask's, not the canvas's, undone and redone on its own, and one
/// taken back as it goes leaves the mask as it was. The edit's end keeps it all as one step.
#[test]
fn strokes_painting_an_adjustment_on_share_one_mask_and_step_one_at_a_time() {
    use procraft_gpu::Filter;
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    let mut paint = StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0);
    paint.hardness = 1.0;
    canvas.begin_stroke(layer, paint);
    canvas.add_stamps(&[dot(Vec2::new(16.0, 32.0), 10.0), dot(Vec2::new(48.0, 32.0), 10.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let steps = canvas.undo_steps();
    let darker = |brightness| Filter::Hsb { hue: 0.0, saturation: 1.0, brightness };
    let mut white = StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0);
    white.hardness = 1.0;
    let both = |canvas: &mut Canvas, doc: &mut Document, brightness| {
        canvas.set_filter(darker(brightness));
        canvas.render(&gpu, doc, None);
        let px = canvas.read_layer(&gpu, layer).unwrap();
        (pixel(&px, 64, 16, 32), pixel(&px, 64, 48, 32))
    };
    let (red, black) = ([255, 0, 0, 255], [0, 0, 0, 255]);
    canvas.begin_transform(layer);
    canvas.begin_pencil();
    // the left painted on at half the brightness, the right with it all the way down: both dark
    canvas.set_filter(darker(-0.5));
    canvas.begin_pencil_stroke(layer, white);
    canvas.add_stamps(&[dot(Vec2::new(16.0, 32.0), 4.0)]);
    canvas.end_stroke();
    let (half, _) = both(&mut canvas, &mut doc, -0.5);
    assert!(half != red && half != black, "{half:?}");
    canvas.begin_pencil_stroke(layer, white);
    canvas.add_stamps(&[dot(Vec2::new(48.0, 32.0), 4.0)]);
    canvas.end_stroke();
    assert_eq!(both(&mut canvas, &mut doc, -1.0), (black, black), "the left kept the brightness it was painted at");
    assert_eq!(canvas.pencil_steps(), (2, 0));
    assert_eq!(canvas.undo_steps(), steps, "a stroke painting it on made a step of the canvas's");
    assert!(canvas.pencil_step_name(true).is_none());
    // the right undone alone, and redone
    canvas.pencil_undo();
    assert_eq!(both(&mut canvas, &mut doc, -1.0), (black, red));
    assert_eq!(canvas.pencil_steps(), (1, 1));
    canvas.pencil_redo();
    assert_eq!(both(&mut canvas, &mut doc, -1.0), (black, black));
    assert_eq!(canvas.pencil_steps(), (2, 0));
    // taken back as it goes: as it was
    canvas.pencil_undo();
    canvas.begin_pencil_stroke(layer, white);
    canvas.add_stamps(&[dot(Vec2::new(48.0, 32.0), 4.0)]);
    canvas.cancel_stroke();
    assert_eq!(both(&mut canvas, &mut doc, -1.0), (black, red));
    assert_eq!(canvas.pencil_steps(), (1, 1));
    assert!(!canvas.pencil_bare());
    // undone to nothing: bare, its steps to redo
    canvas.pencil_undo();
    assert_eq!(both(&mut canvas, &mut doc, -1.0), (red, red));
    assert!(canvas.pencil_bare());
    canvas.pencil_redo();
    canvas.pencil_redo();
    assert_eq!(both(&mut canvas, &mut doc, -0.5).0, half);
    // kept: one step
    canvas.end_transform(true);
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(canvas.undo_steps(), steps + 1);
    assert_eq!(canvas.pencil_steps(), (0, 0));
    let px = canvas.read_layer(&gpu, layer).unwrap();
    assert_eq!((pixel(&px, 64, 16, 32), pixel(&px, 64, 48, 32)), (half, half));
    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_layer(&gpu, layer).unwrap();
    assert_eq!((pixel(&px, 64, 16, 32), pixel(&px, 64, 48, 32)), (red, red));
}

#[test]
fn a_stamps_colour_shift_turns_its_hue() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0));
    let mut turned = dot(Vec2::new(20.0, 32.0), 6.0);
    turned.tint = Tint { hue: 0.5, ..Tint::NONE };
    let mut drained = dot(Vec2::new(44.0, 32.0), 6.0);
    drained.tint = Tint { saturation: [0.0, 0.0], ..Tint::NONE };
    canvas.add_stamps(&[turned, drained]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_composite(&gpu).unwrap();
    // half a turn from red is cyan; drained of its colour, white
    assert_eq!(pixel(&px, 64, 20, 32), [0, 255, 255, 255]);
    assert_eq!(pixel(&px, 64, 44, 32), [255, 255, 255, 255]);
}

#[test]
fn wet_edges_pool_on_the_canvas_and_a_threshold_hardens() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let draw = |style: StrokeStyle| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), style);
        let mut soft = dot(Vec2::new(32.0, 32.0), 20.0);
        soft.alpha = 1.0;
        canvas.add_stamps(&[soft]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.read_composite(&gpu).unwrap()
    };
    let plain = StrokeStyle { hardness: 0.3, ..style(StrokeTool::Paint, 1.0) };
    let base = draw(plain);
    // on the canvas the full middle settles back to about 0.78 and a full ring forms where the
    // dot fades through about 0.7
    let wet = draw(StrokeStyle { wet_edges: 1.0, ..plain });
    let middle = pixel(&wet, 64, 32, 32)[0];
    assert!((45..=65).contains(&middle), "{middle}");
    let ring = (12..32).map(|x| pixel(&wet, 64, x, 32)[0]).min().unwrap();
    assert!(ring <= 3, "{ring}");
    // a preview leaves the middle as it was and makes the edge at most a little stronger (darker)
    let preview = draw(StrokeStyle { wet_edges: 1.0, preview: true, ..plain });
    assert!(pixel(&preview, 64, 32, 32)[0].abs_diff(pixel(&base, 64, 32, 32)[0]) <= 2);
    for x in 12..32 {
        let (w, b) = (pixel(&preview, 64, x, 32)[0], pixel(&base, 64, x, 32)[0]);
        assert!(w <= b && b - w <= 25, "{x}: {w} {b}");
    }
    // a threshold turns the soft edge either fully on or off
    let hard = draw(StrokeStyle { alpha_threshold: 0.5, ..plain });
    for x in 12..52 {
        let v = pixel(&hard, 64, x, 32)[0];
        assert!(!(2..=253).contains(&v), "{x}: {v}");
    }
}

#[test]
fn a_capped_stroke_builds_up_to_its_transfer() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.begin_stroke(doc.current(), StrokeStyle { rendering: Rendering::Capped, ..style(StrokeTool::Paint, 1.0) });
    // forty full stamps letting half through: black over white stops at half
    let stamps: Vec<Stamp> = (0..40).map(|_| Stamp { transfer: 0.5, ..dot(Vec2::new(32.0, 32.0), 10.0) }).collect();
    canvas.add_stamps(&stamps);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let middle = pixel(&canvas.read_composite(&gpu).unwrap(), 64, 32, 32)[0];
    assert!((120..=135).contains(&middle), "{middle}");
}

#[test]
fn a_gradual_stroke_builds_up_each_pixel_by_its_own_cover() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let lay = |stamps: &[Stamp], rendering: Rendering| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), StrokeStyle { rendering, hardness: 0.0, ..style(StrokeTool::Paint, 1.0) });
        canvas.add_stamps(stamps);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.read_layer(&gpu, doc.current()).unwrap()
    };
    let at = Vec2::new(32.0, 32.0);
    // how much a soft dot covers each pixel out from its middle
    let once = lay(&[dot(at, 24.0)], Rendering::BuildUp);
    // forty stamps of 0.3 over it, building up gradually
    let n = 40;
    let stamps: Vec<Stamp> = (0..n).map(|_| Stamp { overlap: n as f32, ..Stamp::round(at, 24.0, 0.3) }).collect();
    let built = lay(&stamps, Rendering::Gradual);
    for x in [32, 40, 46, 50, 53] {
        let cover = f32::from(pixel(&once, 64, x, 32)[3]) / 255.0;
        // the rule pixel by pixel: each stamp adds its share of what is left, squared, its share
        // as far as it covers the pixel (a faint edge builds up nearly as far as the middle)
        let mut rule = 0.0f32;
        for _ in 0..n {
            rule += 0.3 * cover * (1.0 - rule) * (1.0 - rule);
        }
        let got = f32::from(pixel(&built, 64, x, 32)[3]) / 255.0;
        assert!((got - rule).abs() < 0.02, "{x}: {got} for {rule} (cover {cover})");
    }
}

#[test]
fn each_rendering_builds_up_pixel_by_pixel_by_its_rule() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // wide enough that the stroke crosses from one part of the canvas laid at a time to the next
    let (w, h) = (1100u32, 48u32);
    let lay = |stamps: &[Stamp], rendering: Rendering| {
        let mut doc = Document::new(w, h);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), StrokeStyle { rendering, hardness: 0.0, ..style(StrokeTool::Paint, 1.0) });
        canvas.add_stamps(stamps);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.read_layer(&gpu, doc.current()).unwrap()
    };
    let (r, from) = (10.0, 980);
    // how much a soft dot covers each pixel around its middle
    let once = lay(&[dot(Vec2::new(from as f32, 24.0), r)], Rendering::BuildUp);
    let cover = |x: i32, y: u32, middle: i32| {
        let sx = x - middle + from;
        if (0..w as i32).contains(&sx) { f32::from(pixel(&once, w, sx as u32, y)[3]) / 255.0 } else { 0.0 }
    };
    // a pixel a stamp along, faint and strong by turns; the transfer high, low, then high again
    let n = 90;
    let stamps: Vec<Stamp> = (0..n)
        .map(|i| Stamp {
            transfer: [0.8, 0.3, 0.9][i / 30],
            ..Stamp::round(Vec2::new((from + i as i32) as f32, 24.0), r, [0.15, 0.7][i % 2])
        })
        .collect();
    for rendering in [Rendering::BuildUp, Rendering::Strongest, Rendering::Gradual, Rendering::Capped] {
        let got = lay(&stamps, rendering);
        for y in [24, 28, 31] {
            for x in (from - 12..from + n as i32 + 12).step_by(3) {
                // the rule, stamp by stamp, by how much each covers the pixel (a stroke other
                // than a capped one has its transfer in its stamps' alpha already)
                let mut a = 0.0f32;
                for (i, s) in stamps.iter().enumerate() {
                    let c = cover(x, y, from + i as i32) * s.alpha;
                    a = match rendering {
                        // "over": its cover of what is left
                        Rendering::BuildUp => a + c * (1.0 - a),
                        // the strongest stamp
                        Rendering::Strongest => a.max(c),
                        // its cover of what is left, squared
                        Rendering::Gradual => a + c * (1.0 - a) * (1.0 - a),
                        // towards the transfer by its cover, never back from what is there
                        Rendering::Capped => a.max(a + (s.transfer - a) * c),
                    };
                }
                let g = f32::from(pixel(&got, w, x as u32, y)[3]) / 255.0;
                assert!((g - a).abs() < 0.012, "{rendering:?} at {x}, {y}: {g} for {a}");
            }
        }
    }
}

#[test]
fn burnt_edges_burn_only_the_paint_under_a_thin_stroke() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let orange = StrokeStyle::new(StrokeTool::Paint, [0.86, 0.6, 0.42], 1.0);
    // burnt edges as given, or (negative) as much in a preview
    let draw = |burnt_edges: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        // an orange band down the middle
        canvas.begin_stroke(doc.current(), orange);
        canvas.add_stamps(&(0..64).map(|y| dot(Vec2::new(32.0, y as f32), 8.0)).collect::<Vec<_>>());
        canvas.end_stroke();
        // a soft orange dot across it and off it
        let preview = burnt_edges < 0.0;
        canvas.begin_stroke(
            doc.current(),
            StrokeStyle { hardness: 0.3, burnt_edges: burnt_edges.abs(), preview, ..orange },
        );
        canvas.add_stamps(&[dot(Vec2::new(32.0, 32.0), 20.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.read_layer(&gpu, doc.current()).unwrap()
    };
    let (base, burnt) = (draw(0.0), draw(1.0));
    // over the band, where the dot is thin, its paint is burnt darker
    let (b, p) = (pixel(&burnt, 64, 32, 47), pixel(&base, 64, 32, 47));
    assert!(b[1] + 10 < p[1], "{b:?} {p:?}");
    // off the band nothing burns, and the band away from the dot is as it was
    for (x, y) in [(47, 32), (50, 40), (32, 4)] {
        let (b, p) = (pixel(&burnt, 64, x, y), pixel(&base, 64, x, y));
        assert!(b.iter().zip(p).all(|(b, p)| b.abs_diff(p) <= 1), "{x},{y}: {b:?} {p:?}");
    }
    // a preview burns nothing
    let preview = draw(-1.0);
    assert_eq!(pixel(&preview, 64, 32, 47), pixel(&base, 64, 32, 47));
}

#[test]
fn a_dual_brush_s_burnt_edges_burn_where_its_second_took_paint_away() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let orange = StrokeStyle::new(StrokeTool::Paint, [0.86, 0.6, 0.42], 1.0);
    // a soft dot over an orange band, burnt edges on, as a dual brush whose second (by Normal)
    // went elsewhere: the second took nothing away there, so its soft rim isn't burnt
    let draw = |burnt_edges: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), orange);
        canvas.add_stamps(&(0..64).map(|y| dot(Vec2::new(32.0, y as f32), 8.0)).collect::<Vec<_>>());
        canvas.end_stroke();
        let second = procraft_gpu::SecondStroke { style: orange, mode: 0, threshold: -1.0, classic: false };
        canvas.begin_dual_stroke(doc.current(), StrokeStyle { hardness: 0.3, burnt_edges, ..orange }, second);
        canvas.add_stamps(&[dot(Vec2::new(32.0, 32.0), 20.0)]);
        canvas.add_second_stamps(&[dot(Vec2::new(4.0, 4.0), 2.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.read_layer(&gpu, doc.current()).unwrap()
    };
    let (base, burnt) = (draw(0.0), draw(1.0));
    let (b, p) = (pixel(&burnt, 64, 32, 47), pixel(&base, 64, 32, 47));
    assert!(b.iter().zip(p).all(|(b, p)| b.abs_diff(p) <= 1), "{b:?} {p:?}");
}

/// A dual brush whose paint mixes as it goes (Intense Blending), both parts cut at an alpha
/// threshold of nothing: an outline brush. On the clear layer the stroke is cut hard and its second
/// rings it in its own colour; over paint the layer already holds, the first's soft edge blends into
/// that paint and the second's rim doesn't show, so the stroke joins what it crosses. It comes out as
/// it showed while drawn.
#[test]
fn an_outline_brush_rings_only_the_clear_layer_and_blends_into_paint_already_there() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // a grey band down the middle, x 26 to 38
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.5; 3], 1.0));
    canvas.add_stamps(&(0..64).map(|y| dot(Vec2::new(32.0, y as f32), 6.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    // white across it at y 32, soft, and a black second reaching further
    let white = StrokeStyle {
        hardness: 0.3,
        mixes: true,
        alpha_threshold: 0.0,
        ..StrokeStyle::new(StrokeTool::Paint, [1.0; 3], 1.0)
    };
    let black = StrokeStyle { alpha_threshold: 0.0, ..StrokeStyle::new(StrokeTool::Paint, [0.0; 3], 1.0) };
    assert!(white.cut_as_mixed() && !black.cut_as_mixed());
    canvas.begin_dual_stroke(
        doc.current(),
        white,
        procraft_gpu::SecondStroke { style: black, mode: 0, threshold: 0.0, classic: false },
    );
    canvas.add_stamps(&(4..=60).map(|x| dot(Vec2::new(x as f32, 32.0), 7.0)).collect::<Vec<_>>());
    canvas.add_second_stamps(&(4..=60).map(|x| dot(Vec2::new(x as f32, 32.0), 12.0)).collect::<Vec<_>>());
    canvas.render(&gpu, &mut doc, None);
    let shown = canvas.read_composite(&gpu).unwrap();
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    // the rim on the clear layer, all black; over the band, the band as it was
    assert_eq!(pixel(&layer, 64, 10, 42), [0, 0, 0, 255]);
    let band = pixel(&layer, 64, 32, 42);
    assert!(band[3] == 255 && band[..3].iter().all(|&c| c.abs_diff(128) <= 2), "the rim over the band: {band:?}");
    // the first's soft edge: cut hard on the clear layer, white through to where the rim begins;
    // over the band, blended into the grey
    for y in 32..=44 {
        let p = pixel(&layer, 64, 10, y);
        assert!(p == [255; 4] || p == [0, 0, 0, 255], "on the clear layer at 10,{y}: {p:?}");
    }
    let blended = (33..=40).map(|y| pixel(&layer, 64, 32, y)).filter(|p| p[0] > 140 && p[0] < 240).count();
    assert!(blended >= 2, "the edge over the band blends over {blended} pixels");
    // as it showed while drawn
    canvas.render(&gpu, &mut doc, None);
    let done = canvas.read_composite(&gpu).unwrap();
    let most = shown.iter().zip(&done).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
    assert!(most <= 2, "drawn and committed differ by {most}");
}

#[test]
fn wet_paint_mixes_with_what_is_under_it() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // a grey band down the middle
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.5, 0.5, 0.5], 1.0));
    canvas.add_stamps(&(0..64).map(|y| dot(Vec2::new(32.0, y as f32), 8.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    // white across it, wet (half water, a little charge) with a strong pull, half a pixel a
    // millisecond (laid a display frame at a time): over the grey it mixes, and past it the grey
    // it picked up goes on with it
    let wet = StrokeStyle {
        wet_pull: Some(0.85),
        dilution: 0.5,
        load: 0.1,
        ..StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0)
    };
    canvas.begin_stroke(doc.current(), wet);
    canvas.add_stamps(
        &(0..120)
            .map(|i| Stamp {
                time_ms: f64::from(i),
                distance: i as f32 * 0.5,
                ..Stamp::round(Vec2::new(4.0 + i as f32 * 0.5, 32.0), 4.0, 0.5)
            })
            .collect::<Vec<_>>(),
    );
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    let over = pixel(&layer, 64, 32, 32);
    assert!(over[0] > 135 && over[0] < 250, "mixed over the band: {over:?}");
    // past it, the grey it carries as light as over it, within a few levels (225 over and 226 past
    // with the round tip's one-pixel rim, 224 and 222 read as a picture is)
    let past = pixel(&layer, 64, 50, 32);
    assert!(past[3] > 128 && past[0] < 250 && past[0] + 3 >= over[0], "past the band: {past:?}, over it {over:?}");
    // as one undo step
    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    let back = pixel(&canvas.read_layer(&gpu, doc.current()).unwrap(), 64, 32, 32);
    assert!((126..=130).contains(&back[0]), "{back:?}");
}

#[test]
fn paint_laid_in_place_comes_out_alike_cut_as_on_opengl_or_not() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // long strokes of paint laid in place (dry in Uniform Blending, and wet), laid in one render:
    // paced as on OpenGL, they go to the GPU in the same pieces as elsewhere and come out bit for
    // bit as not paced so (cut finer, an Adreno's OpenGL ES laid them otherwise: the dry one 8,858
    // pixels apart, the wet one even cut only where a pass of it began)
    let dry = StrokeStyle {
        rendering: Rendering::Gradual,
        laid_in_place: true,
        ..StrokeStyle::new(StrokeTool::Paint, [0.2, 0.4, 0.8], 0.6)
    };
    let wet = StrokeStyle {
        wet_pull: Some(0.96),
        dilution: 0.85,
        load: 0.46,
        ..StrokeStyle::new(StrokeTool::Paint, [0.1, 0.1, 0.1], 1.0)
    };
    for (name, style) in [("dry", dry), ("wet", wet)] {
        let laid = |as_on_gl: bool| {
            let mut doc = Document::new(400, 64);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            canvas.pace_as_on_gl(as_on_gl);
            canvas.begin_stroke(doc.current(), style);
            canvas.add_stamps(
                &(0..600)
                    .map(|i| {
                        let t = i as f32;
                        Stamp {
                            time_ms: f64::from(i) * 2.0,
                            distance: t * 0.6,
                            ..Stamp::round(
                                Vec2::new(8.0 + t * 0.6, 32.0 + 12.0 * (t * 0.05).sin()),
                                9.0,
                                0.3 + 0.5 * (t * 0.07).sin().abs(),
                            )
                        }
                    })
                    .collect::<Vec<_>>(),
            );
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            canvas.read_layer(&gpu, doc.current()).unwrap()
        };
        let (cut, whole) = (laid(true), laid(false));
        assert!(whole.chunks(4).filter(|p| p[3] > 0).count() > 4000, "{name}: laid");
        let apart = cut.chunks(4).zip(whole.chunks(4)).filter(|(a, b)| a != b).count();
        assert_eq!(apart, 0, "{name}: {apart} pixels apart");
    }
}

#[test]
fn a_slower_wet_stroke_runs_out_sooner() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // the same oily stroke drawn quickly and four times as slowly: laid a display frame at a
    // time, the slower one lays over what was under each frame's first stamp more often, so
    // once its charge has gone it thins sooner
    let laid = |ms_a_stamp: f64| {
        let mut doc = Document::new(400, 32);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let oily = StrokeStyle {
            wet_pull: Some(0.96),
            dilution: 0.85,
            load: 0.46,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), oily);
        canvas.add_stamps(
            &(0..720)
                .map(|i| Stamp {
                    time_ms: f64::from(i) * ms_a_stamp,
                    distance: i as f32 * 0.5,
                    ..Stamp::round(Vec2::new(4.0 + i as f32 * 0.5, 16.0), 6.0, 1.0)
                })
                .collect::<Vec<_>>(),
        );
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (pixel(&layer, 400, 60, 16)[3], pixel(&layer, 400, 340, 16)[3])
    };
    let (quick, slow) = (laid(0.5), laid(2.0));
    // both loaded early on; long after the charge has gone, the slow one has less left
    assert!(quick.0 > 150 && slow.0 > 150, "{quick:?} {slow:?}");
    assert!(slow.1 + 20 < quick.1, "{quick:?} {slow:?}");
}

#[test]
fn a_stamps_bleed_lays_its_strong_parts_whole_and_its_faint_ones_not_at_all() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // one soft dry stamp, without and with the pressure's bleed at its most
    let laid = |bleed: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(
            doc.current(),
            StrokeStyle { hardness: 0.0, ..StrokeStyle::new(StrokeTool::Paint, [0.0; 3], 1.0) },
        );
        canvas.add_stamps(&[Stamp { grain_bleed: bleed, ..dot(Vec2::new(32.0, 32.0), 24.0) }]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (pixel(&layer, 64, 33, 32)[3], pixel(&layer, 64, 50, 32)[3])
    };
    let (plain, bled) = (laid(0.0), laid(1.0));
    assert!(plain.0 > 240 && bled.0 > 240, "{plain:?} {bled:?}");
    assert!(plain.1 > 20 && bled.1 == 0, "{plain:?} {bled:?}");
}

#[test]
fn a_little_pressure_bleed_lays_even_a_stamp_s_whole_middle_short_of_full() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // the bleed's contrast is (1 + b) a - b / sqrt(b p), b eight times the bleed and p its
    // pressure: a little bleed cuts more than it lifts, so even a whole part lays 1 + b - sqrt(b)
    // at full pressure (0.815 for a bleed of 0.0075), less at a lighter one; a bleed of 1/8 or
    // more lays it whole
    let laid = |bleed: f32, press: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.0; 3], 1.0));
        canvas.add_stamps(&[Stamp { grain_bleed: bleed, grain_press: press, ..dot(Vec2::new(32.0, 32.0), 24.0) }]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        i32::from(pixel(&layer, 64, 32, 32)[3])
    };
    let contrast = |bleed: f32, press: f32| {
        let b = 8.0 * bleed;
        (((1.0 + b) - b / (b * press).sqrt()).clamp(0.0, 1.0) * 255.0).round() as i32
    };
    assert!(laid(0.0, 1.0) > 250, "{}", laid(0.0, 1.0));
    for (bleed, press) in [(0.0075, 1.0), (0.0075, 0.5), (0.125, 1.0)] {
        let (got, formula) = (laid(bleed, press), contrast(bleed, press));
        assert!((got - formula).abs() <= 3, "bleed {bleed} at {press}: {got}, formula {formula}");
    }
    assert!(contrast(0.0075, 1.0) < 210 && contrast(0.125, 1.0) == 255);
}

#[test]
fn a_wet_stamps_bleed_lays_its_strong_parts_whole_and_its_faint_ones_not_at_all() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // one soft wet stamp, fully charged, without and with the pressure's bleed at its most
    let laid = |bleed: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let wet = StrokeStyle {
            wet_pull: Some(0.5),
            dilution: 0.5,
            load: 1.0,
            hardness: 0.0,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0; 3], 1.0)
        };
        canvas.begin_stroke(doc.current(), wet);
        canvas.add_stamps(&[Stamp { grain_bleed: bleed, ..Stamp::round(Vec2::new(32.0, 32.0), 24.0, 1.0) }]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (pixel(&layer, 64, 33, 32)[3], pixel(&layer, 64, 50, 32)[3])
    };
    let (plain, bled) = (laid(0.0), laid(1.0));
    // the middle laid whole either way; the faint rim only without the bleed
    assert!(plain.0 > 240 && bled.0 > 240, "{plain:?} {bled:?}");
    assert!(plain.1 > 20 && bled.1 == 0, "{plain:?} {bled:?}");
}

#[test]
fn dry_paint_laid_in_place_builds_up_by_what_is_left() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // twenty stamps a quarter strong on one spot, each in a frame of its own: laid in place, each
    // adds a quarter of what is left, squared, as the rule says (drawn over, they would reach
    // 1 - 0.75^20)
    let mut doc = Document::new(32, 32);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let style = StrokeStyle {
        rendering: Rendering::Gradual,
        laid_in_place: true,
        ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
    };
    canvas.begin_stroke(doc.current(), style);
    canvas.add_stamps(
        &(0..20)
            .map(|i| Stamp { time_ms: f64::from(i) * 20.0, ..Stamp::round(Vec2::new(16.0, 16.0), 8.0, 0.25) })
            .collect::<Vec<_>>(),
    );
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let laid = f32::from(pixel(&canvas.read_layer(&gpu, doc.current()).unwrap(), 32, 16, 16)[3]) / 255.0;
    let mut built = 0.0f32;
    for _ in 0..20 {
        built += 0.25 * (1.0 - built) * (1.0 - built);
    }
    assert!((laid - built).abs() < 0.03, "{laid} for {built}");
    assert!(laid < 0.95);
}

#[test]
fn a_grain_s_levels_reach_paint_laid_in_place() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a dot laid in place through a moving grain: its brightness takes the grain to nothing or to
    // all, as a stamp drawn over would have it
    let cover = |grain_brightness: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let style = StrokeStyle {
            grain: Some(0),
            grain_mode: procraft_engine::brush::GrainMode::Moving,
            grain_depth: 1.0,
            grain_scale: 64.0,
            grain_blend: 1,
            grain_brightness,
            rendering: Rendering::Gradual,
            laid_in_place: true,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (24..40).map(|x| u32::from(pixel(&layer, 64, x, 32)[3])).sum::<u32>()
    };
    let (dark, plain, light) = (cover(-1.0), cover(0.0), cover(1.0));
    assert_eq!(dark, 0, "the grain taken to nothing lets nothing through");
    assert!(plain > 0 && light > plain + 16 * 20, "plain {plain}, light {light}");
}

#[test]
fn a_dual_brush_s_paint_laid_in_place_is_cut_by_its_second() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a dry brush laid in place on the right, its second on the left: by Multiply the paint shows
    // only where both went; by Normal the second shows on its own too, also when its stamps come
    // first; and undo takes it all back
    let laid = |mode: u32, second_first: bool| {
        let mut doc = Document::new(64, 32);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let first = StrokeStyle {
            rendering: Rendering::Gradual,
            laid_in_place: true,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        let second = procraft_gpu::SecondStroke {
            style: StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0),
            mode,
            threshold: -1.0,
            classic: false,
        };
        canvas.begin_dual_stroke(doc.current(), first, second);
        if second_first {
            canvas.add_second_stamps(&[Stamp::round(Vec2::new(24.0, 16.0), 12.0, 1.0)]);
            canvas.render(&gpu, &mut doc, None);
        }
        canvas.add_stamps(&[Stamp::round(Vec2::new(40.0, 16.0), 12.0, 1.0)]);
        if !second_first {
            canvas.add_second_stamps(&[Stamp::round(Vec2::new(24.0, 16.0), 12.0, 1.0)]);
        }
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        let shown = [16, 32, 48].map(|x| pixel(&layer, 64, x, 16)[3]);
        canvas.undo();
        canvas.render(&gpu, &mut doc, None);
        let undone = canvas.read_layer(&gpu, doc.current()).unwrap();
        (shown, [16, 32, 48].map(|x| pixel(&undone, 64, x, 16)[3]))
    };
    let (multiply, undone) = laid(1, false);
    assert!(multiply[0] == 0 && multiply[1] > 240 && multiply[2] == 0, "{multiply:?}");
    assert_eq!(undone, [0, 0, 0]);
    for second_first in [false, true] {
        let (normal, _) = laid(0, second_first);
        assert!(normal.iter().all(|&a| a > 240), "{normal:?} {second_first}");
    }
}

/// A grain fixed to the canvas, `tile` wide, in `style`: 512 square, its left half white and the
/// rest black, so that multiplied paint shows only on the left of each tile.
fn half_grain(canvas: &mut Canvas, gpu: &Gpu, style: &mut StrokeStyle, tile: f32) {
    style.grain_mode = procraft_engine::brush::GrainMode::Texturized;
    style.grain_depth = 1.0;
    style.grain_scale = tile;
    style.grain_blend = 1;
    let pixels: Vec<u8> = (0..512 * 512).map(|i| if i % 512 < 256 { 255 } else { 0 }).collect();
    canvas.use_full_grain(gpu, style, 7, 512, &pixels);
}

#[test]
fn a_stroke_reads_a_brush_file_s_grain_at_its_own_size() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // wet, dry laid in place and stamped: each reads the image it was given, not the brush images
    for (wet_pull, laid_in_place) in [(Some(0.5), false), (None, true), (None, false)] {
        let mut doc = Document::new(128, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut style = StrokeStyle {
            wet_pull,
            laid_in_place,
            rendering: Rendering::Gradual,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        half_grain(&mut canvas, &gpu, &mut style, 128.0);
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(64.0, 32.0), 60.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        let (left, right) = (pixel(&layer, 128, 32, 32)[3], pixel(&layer, 128, 96, 32)[3]);
        assert!(left > 200 && right < 40, "{wet_pull:?} {laid_in_place}: {left} {right}");
    }
    // a moving grain too, read as far from the stamp's middle as the pixel is: the stamp's right
    // falls on the tile's white half, its left on the black
    for (wet_pull, laid_in_place) in [(Some(0.5), false), (None, true), (None, false)] {
        let mut doc = Document::new(128, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut style = StrokeStyle {
            wet_pull,
            laid_in_place,
            rendering: Rendering::Gradual,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        half_grain(&mut canvas, &gpu, &mut style, 128.0);
        style.grain_mode = procraft_engine::brush::GrainMode::Moving;
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(64.0, 32.0), 60.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        let (left, right) = (pixel(&layer, 128, 32, 32)[3], pixel(&layer, 128, 96, 32)[3]);
        assert!(right > 200 && left < 40, "moving {wet_pull:?} {laid_in_place}: {left} {right}");
    }
    // a smudge too: paint dragged down off a black band goes only where the grain lets it
    let mut doc = Document::new(128, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.0; 3], 1.0));
    canvas.add_stamps(&(0..128).map(|x| dot(Vec2::new(x as f32, -8.0), 32.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    for x in [32.0, 96.0] {
        let mut style = StrokeStyle::new(StrokeTool::Smudge, [0.0; 3], 1.0);
        half_grain(&mut canvas, &gpu, &mut style, 128.0);
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&(0..30).map(|i| dot(Vec2::new(x, 12.0 + i as f32), 10.0)).collect::<Vec<_>>());
        canvas.end_stroke();
    }
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    let (left, right) = (pixel(&layer, 128, 32, 32)[3], pixel(&layer, 128, 96, 32)[3]);
    assert!(left > 60 && right < 10, "smudge: {left} {right}");
}

#[test]
fn a_moving_grain_at_its_own_size_is_read_at_the_level_its_tile_calls_for() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // stripes a texel wide, four texels to a canvas pixel: the right level averages them to grey,
    // where the finest would land on one stripe or the other. Sharp, the stripes of that level
    let pixels: Vec<u8> = (0..1024 * 1024).map(|i| if i % 2 == 0 { 255 } else { 0 }).collect();
    let middle = |grain_sharp: bool| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut style = StrokeStyle {
            grain_mode: procraft_engine::brush::GrainMode::Moving,
            grain_depth: 1.0,
            grain_scale: 256.0,
            grain_blend: 1,
            grain_sharp,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        canvas.use_full_grain(&gpu, &mut style, 8, 1024, &pixels);
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.125, 32.0), 24.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (24..40).map(|x| pixel(&layer, 64, x, 32)[3]).collect::<Vec<u8>>()
    };
    let (filtered, sharp) = (middle(false), middle(true));
    assert!(filtered.iter().all(|a| a.abs_diff(127) < 16), "{filtered:?}");
    assert!(sharp.iter().all(|a| a.abs_diff(127) < 16), "{sharp:?}");
}

#[test]
fn a_stroke_going_on_to_its_layer_keeps_its_grain_as_the_next_begins() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // both queued for one render: the first is put together with its own image, the next with none
    let mut doc = Document::new(128, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let mut first = StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0);
    half_grain(&mut canvas, &gpu, &mut first, 128.0);
    canvas.begin_stroke(doc.current(), first);
    canvas.add_stamps(&[Stamp::round(Vec2::new(64.0, 16.0), 12.0, 1.0)]);
    canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 16.0), 12.0, 1.0)]);
    canvas.add_stamps(&[Stamp::round(Vec2::new(96.0, 16.0), 12.0, 1.0)]);
    canvas.end_stroke();
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0));
    canvas.add_stamps(&[Stamp::round(Vec2::new(96.0, 48.0), 12.0, 1.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    let (left, right, next) =
        (pixel(&layer, 128, 32, 16)[3], pixel(&layer, 128, 96, 16)[3], pixel(&layer, 128, 96, 48)[3]);
    assert!(left > 200 && right < 40 && next > 200, "{left} {right} {next}");
}

#[test]
fn a_texturized_grain_on_paint_laid_in_place_goes_by_its_blend_mode() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a dot through a grain fixed to the canvas: multiplied it is thinned, and a grain taken as a
    // height, which the full dot stands well above, leaves it whole; wet or dry
    let cover = |grain_blend: u32, wet_pull: Option<f32>| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let style = StrokeStyle {
            wet_pull,
            laid_in_place: wet_pull.is_none(),
            rendering: Rendering::Gradual,
            grain: Some(0),
            grain_mode: procraft_engine::brush::GrainMode::Texturized,
            grain_depth: 1.0,
            grain_scale: 64.0,
            grain_blend,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        let shown = (24..40).map(|x| u32::from(pixel(&layer, 64, x, 32)[3])).sum::<u32>();
        canvas.undo();
        canvas.render(&gpu, &mut doc, None);
        let undone = canvas.read_layer(&gpu, doc.current()).unwrap();
        assert_eq!(pixel(&undone, 64, 32, 32)[3], 0);
        shown
    };
    for wet_pull in [Some(0.5), None] {
        let (multiply, height) = (cover(1, wet_pull), cover(27, wet_pull));
        assert!(height > 16 * 240 && multiply + 16 * 20 < height, "{wet_pull:?}: {multiply} {height}");
    }
}

#[test]
fn paint_laid_in_place_takes_each_stamp_s_own_colour() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // red paint: a stamp turned a third of the way round the hues is green, and one all of the
    // secondary colour is blue, wet or dry, and laid apart (for its wet edges) or not
    let shown = |wet_pull: Option<f32>, wet_edges: f32, stamp: Stamp| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let style = StrokeStyle {
            wet_pull,
            laid_in_place: wet_pull.is_none(),
            rendering: Rendering::Gradual,
            secondary: [0.0, 0.0, 1.0],
            wet_edges,
            ..StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[stamp]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        pixel(&layer, 64, 32, 32)
    };
    // as strong as the paint shows there, and none of the other two
    let near = |a: [u8; 4], channel: usize| {
        a[3] > 190 && (0..3).all(|c| a[c].abs_diff(if c == channel { a[3] } else { 0 }) < 8)
    };
    let plain = Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0);
    let turned = Stamp { tint: Tint { hue: 1.0 / 3.0, ..Tint::NONE }, ..plain };
    let second = Stamp { secondary: 1.0, ..plain };
    for wet_pull in [Some(0.5), None] {
        for wet_edges in [0.0, 0.5] {
            let [red, green, blue] = [plain, turned, second].map(|s| shown(wet_pull, wet_edges, s));
            assert!(
                near(red, 0) && near(green, 1) && near(blue, 2),
                "{wet_pull:?} {wet_edges}: {red:?} {green:?} {blue:?}"
            );
        }
    }
}

#[test]
fn wet_paint_with_luminance_blending_mixes_squared() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // white taking a quarter of the way over black: a quarter by plain mixing, a half squared
    let shown = |luminance: bool| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0));
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 24.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let style = StrokeStyle {
            wet_pull: Some(0.0),
            attack: 0.25,
            dilution: 1.0,
            rendering: Rendering::Gradual,
            luminance,
            ..StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        pixel(&layer, 64, 32, 32)
    };
    let (plain, squared) = (shown(false), shown(true));
    assert!(plain[0].abs_diff(64) < 6 && plain[3] > 250, "{plain:?}");
    assert!(squared[0].abs_diff(128) < 6 && squared[3] > 250, "{squared:?}");
}

#[test]
fn wet_paint_lays_as_far_as_its_wetness() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let shown = |wetness: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let style =
            StrokeStyle { wet_pull: Some(0.5), wetness, ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0) };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        pixel(&layer, 64, 32, 32)[3]
    };
    let (full, half) = (shown(1.0), shown(0.5));
    assert!(full > 250 && half.abs_diff(128) < 6, "{full} {half}");
    assert_eq!(StrokeStyle::wetness_at(1.0), 1.0);
    assert_eq!(StrokeStyle::wetness_at(0.0), 0.0);
    assert!((StrokeStyle::wetness_at(0.5) - (1.0 - 0.5f32.powf(2.2))).abs() < 1e-6);
}

#[test]
fn wet_paint_goes_over_the_layer_squared_only_when_it_mixes_with_the_layer_as_it_was() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // white over black, shown 0.78 of the way by its wet edges: plainly, or as its colours mix
    let shown = |wet_from_before: bool| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0));
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 24.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let style = StrokeStyle {
            wet_pull: Some(0.5),
            wet_from_before,
            wet_edges: 1.0,
            rendering: Rendering::Gradual,
            luminance: true,
            ..StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        pixel(&layer, 64, 32, 32)[0]
    };
    let (recursive, from_before) = (shown(false), shown(true));
    assert!(recursive.abs_diff(200) < 8 && from_before.abs_diff(226) < 8, "{recursive} {from_before}");
}

#[test]
fn burnt_edges_keep_the_squared_mix_of_a_glaze_with_luminance_blending() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // white over black, 0.78 of the way by its wet edges, mixing squared: burnt by a plain blend
    // the paint is what it was, so nothing shows, and the mix stays squared
    let shown = |burnt_edges: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0));
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 24.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let style = StrokeStyle {
            wet_pull: Some(0.5),
            wet_from_before: true,
            wet_edges: 1.0,
            rendering: Rendering::Gradual,
            luminance: true,
            burnt_edges,
            burnt_blend: 0,
            ..StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        pixel(&layer, 64, 32, 32)[0]
    };
    let (plain, burnt) = (shown(0.0), shown(1.0));
    assert!(plain.abs_diff(226) < 8 && burnt.abs_diff(plain) < 4, "{plain} {burnt}");
}

#[test]
fn a_stamp_under_a_pixel_across_lays_as_much_on_the_pixels_it_reaches() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // its quad reaches half a pixel past it, so a tiny stamp thins by that, not by its area as well:
    // the middle of one under a pixel across is as strong as the middle of one over
    let middle = |radius: f32| {
        let mut doc = Document::new(16, 16);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let style = StrokeStyle { shape: Some(0), ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0) };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(8.5, 8.5), radius, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        pixel(&layer, 16, 8, 8)[3]
    };
    let (under, over) = (middle(0.3), middle(0.6));
    assert!(over > 100 && u32::from(under) * 10 > u32::from(over) * 8, "{under} {over}");
}

#[test]
fn burnt_edges_burn_the_paint_wet_paint_goes_over_and_nothing_else() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // blue pooled to 0.78 over red, or over nothing: burnt by multiply, it goes darker where it is
    // thin over the red, and the same over nothing
    let shown = |burnt_edges: f32, over_red: bool| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        if over_red {
            canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0));
            canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 24.0, 1.0)]);
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
        }
        let style = StrokeStyle {
            wet_pull: Some(0.5),
            rendering: Rendering::Gradual,
            wet_edges: 1.0,
            burnt_edges,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 1.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        pixel(&layer, 64, 32, 32)
    };
    let (plain, burnt) = (shown(0.0, true), shown(1.0, true));
    assert!(plain[2].abs_diff(200) < 8 && burnt[2].abs_diff(156) < 8, "{plain:?} {burnt:?}");
    assert!(plain[0].abs_diff(burnt[0]) < 4, "{plain:?} {burnt:?}");
    let (bare, bare_burnt) = (shown(0.0, false), shown(1.0, false));
    assert!(bare.iter().zip(bare_burnt).all(|(a, b)| a.abs_diff(b) < 3), "{bare:?} {bare_burnt:?}");
}

#[test]
fn paint_laid_in_place_turns_a_mirrored_stamp_s_shape() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a shape with its ink on the left half only: mirrored, the ink is on the right, wet or dry
    for wet_pull in [Some(0.5), None] {
        let shown = |flip: [bool; 2]| {
            let mut doc = Document::new(64, 64);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            let pixels: Vec<u8> = (0..TEXTURE_SIZE * TEXTURE_SIZE)
                .map(|i| if i % TEXTURE_SIZE < TEXTURE_SIZE / 2 { 255 } else { 0 })
                .collect();
            let brush = Brush {
                shape: procraft_engine::brush::Shape {
                    source: procraft_engine::brush::Source::new(pixels),
                    ..Brush::round_pen().shape
                },
                ..Brush::round_pen()
            };
            let mut style = StrokeStyle {
                wet_pull,
                laid_in_place: wet_pull.is_none(),
                rendering: Rendering::Gradual,
                ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
            };
            canvas.use_sources(&gpu, &mut style, &brush);
            canvas.begin_stroke(doc.current(), style);
            canvas.add_stamps(&[Stamp { flip, ..Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0) }]);
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
            (pixel(&layer, 64, 22, 32)[3], pixel(&layer, 64, 42, 32)[3])
        };
        let (plain, mirrored) = (shown([false, false]), shown([true, false]));
        assert!(plain.0 > 200 && plain.1 < 40, "{wet_pull:?}: {plain:?}");
        assert!(mirrored.1 > 200 && mirrored.0 < 40, "{wet_pull:?}: {mirrored:?}");
    }
}

#[test]
fn a_shape_lies_upright_and_its_angle_turns_it_clockwise_on_the_canvas() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a shape with its ink in its top left quarter only, stamped turned by each quarter turn of a
    // brush file's shape orientation (1 upright, 3 a quarter turn, 2 a half, 4 three quarters):
    // which quarter of the stamp on the canvas holds the ink, wet, laid in place and drawn
    let n = TEXTURE_SIZE;
    let pixels: Vec<u8> = (0..n * n).map(|i| if i % n < n / 2 && i / n < n / 2 { 255 } else { 0 }).collect();
    let brush = Brush {
        shape: procraft_engine::brush::Shape {
            source: procraft_engine::brush::Source::new(pixels),
            ..Brush::round_pen().shape
        },
        ..Brush::round_pen()
    };
    for (wet_pull, laid_in_place) in [(None, false), (None, true), (Some(0.5), false)] {
        let inked = |angle: f32| {
            let mut doc = Document::new(64, 64);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            let mut style = StrokeStyle {
                wet_pull,
                laid_in_place,
                rendering: if laid_in_place || wet_pull.is_some() { Rendering::Gradual } else { Rendering::BuildUp },
                ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
            };
            canvas.use_sources(&gpu, &mut style, &brush);
            canvas.begin_stroke(doc.current(), style);
            canvas.add_stamps(&[Stamp { angle, ..Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0) }]);
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
            // the stamp's quarters on the canvas: top left, top right, bottom right, bottom left
            [(22, 22), (42, 22), (42, 42), (22, 42)].map(|(x, y)| pixel(&layer, 64, x, y)[3])
        };
        let quarter = std::f32::consts::FRAC_PI_2;
        for (turns, angle) in [(0, 0.0), (1, quarter), (2, 2.0 * quarter), (3, -quarter)] {
            let shown = inked(angle);
            for (k, &a) in shown.iter().enumerate() {
                if k == turns {
                    assert!(a > 200, "{wet_pull:?} {laid_in_place}: turned {turns}, {shown:?}");
                } else {
                    assert!(a < 40, "{wet_pull:?} {laid_in_place}: turned {turns}, {shown:?}");
                }
            }
        }
    }
}

#[test]
fn wet_edges_pool_wet_paint_by_how_far_its_stamps_built_up() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // light stamps of watery paint (as a light press lays) show only part of their paint, though
    // after a few the paper is touched all over: the wet edges pool by how far the stamps built
    // up there, whatever the water did to the paint (pooled by how thin it is, thin paint over most
    // of a stroke would go darker, a rim round each stroke)
    let shown = |load: f32, wet_edges: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let style = StrokeStyle {
            wet_pull: Some(0.5),
            dilution: 1.0,
            load,
            attack: 0.0,
            rendering: Rendering::Gradual,
            wet_edges,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        let stamps: Vec<Stamp> = (0..40)
            .map(|i| Stamp {
                time_ms: f64::from(i),
                distance: i as f32 * 0.5,
                ..Stamp::round(Vec2::new(28.0 + i as f32 * 0.2, 32.0), 20.0, 0.1)
            })
            .collect();
        canvas.add_stamps(&stamps);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        f32::from(pixel(&layer, 64, 32, 32)[3]) / 255.0
    };
    // less paint on the brush (its charge), thinner paint
    let (thin, thick) = (shown(0.2, 0.0), shown(1.0, 0.0));
    assert!(thin > 0.2 && thin + 0.1 < thick, "less paint shows less: {thin} against {thick}");
    // the same stamps built up as far: both pooled alike, the thin paint no darker for being thin
    let (thin_pooled, thick_pooled) = (shown(0.2, 1.0) / thin, shown(1.0, 1.0) / thick);
    assert!((thick_pooled - 1.0).abs() > 0.03, "the wet edges pool: {thick_pooled}");
    assert!((thin_pooled - thick_pooled).abs() < 0.03, "thin paint pooled to {thin_pooled}, thick {thick_pooled}");
}

/// A wet stroke whose stamps of a render go in more than one smudge window (three display frames'
/// passes laid at once) comes out as it does laid a pass a render, whether the windows go in one
/// submission or each after the first in one of its own (as on OpenGL: an Adreno 750's OpenGL ES
/// laid the second window as if the first's hadn't been copied back, and the stroke kept a pixel
/// in sixteen of its paint).
#[test]
fn a_wet_stroke_laid_in_several_windows_at_once_comes_out_as_laid_a_pass_a_render() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let laid = |renders: &[usize], apart: Option<bool>| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        if let Some(apart) = apart {
            canvas.set_windows_apart(apart);
        }
        let style = StrokeStyle {
            wet_pull: Some(0.5),
            dilution: 1.0,
            load: 1.0,
            attack: 0.0,
            rendering: Rendering::Gradual,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        let stamps: Vec<Stamp> = (0..40)
            .map(|i| Stamp {
                time_ms: f64::from(i),
                distance: i as f32 * 0.5,
                ..Stamp::round(Vec2::new(28.0 + i as f32 * 0.2, 32.0), 20.0, 0.1)
            })
            .collect();
        let mut from = 0;
        for &to in renders {
            canvas.add_stamps(&stamps[from..to]);
            if to < stamps.len() {
                canvas.render(&gpu, &mut doc, None);
            }
            from = to;
        }
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let windows = (canvas.smudge_windows(), canvas.windows_sent_apart());
        (canvas.read_layer(&gpu, doc.current()).unwrap(), windows)
    };
    // a display frame's input a render (its passes of 17, 17 and 6 stamps), a window each
    let (a_pass_a_render, _) = laid(&[17, 34, 40], None);
    let inked = a_pass_a_render.chunks(4).filter(|p| p[3] > 0).count();
    assert!(inked > 1500, "laid a pass a render: {inked} pixels inked");
    for apart in [None, Some(true)] {
        let (at_once, (windows, sent_apart)) = laid(&[40], apart);
        let off = at_once.chunks(4).zip(a_pass_a_render.chunks(4)).filter(|(a, b)| a != b).count();
        let inked_at_once = at_once.chunks(4).filter(|p| p[3] > 0).count();
        println!(
            "apart {apart:?}: {windows} windows, {sent_apart} sent apart; {inked_at_once} pixels inked, {off} unlike \
             laid a pass a render ({inked} inked)"
        );
        assert!(windows >= 2, "the render laid {windows} windows");
        if apart == Some(true) {
            assert!(sent_apart >= 1, "no window went in a submission of its own");
        }
        assert_eq!(off, 0, "apart {apart:?}: {off} pixels unlike the stroke laid a pass a render");
    }
}

/// Smudge windows drawn back into their textures (as on OpenGL, where a copy from a buffer a
/// compute pass has just written held the CPU until the GPU got through the pass) come out bit for
/// bit as copied back: wet paint laid apart (its tiles' colour and coverage drawn back too), paint
/// laid in place dry, and a smudge, over a painted layer, a render a few stamps at a time.
#[test]
fn smudge_windows_drawn_back_come_out_as_copied_back() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let wet = StrokeStyle {
        wet_pull: Some(0.6),
        dilution: 0.4,
        load: 0.5,
        rendering: Rendering::Gradual,
        wet_edges: 0.5,
        ..StrokeStyle::new(StrokeTool::Paint, [0.1, 0.3, 0.8], 1.0)
    };
    let dry = StrokeStyle {
        laid_in_place: true,
        rendering: Rendering::Gradual,
        ..StrokeStyle::new(StrokeTool::Paint, [0.7, 0.2, 0.1], 0.8)
    };
    let smudge = StrokeStyle::new(StrokeTool::Smudge, [0.0; 3], 1.0);
    for (name, stroke) in [("wet", wet), ("dry in place", dry), ("smudge", smudge)] {
        let laid = |drawn: bool| {
            let mut doc = Document::new(160, 96);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            canvas.set_windows_drawn_back(drawn);
            // (in windows on any GPU: where wet paint can keep its paint in textures, it does)
            canvas.set_wet_textures(false);
            let layer = doc.current();
            canvas.fill_layer(layer, [164, 92, 72]);
            canvas.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
            canvas.add_stamps(&[dot(Vec2::new(60.0, 40.0), 18.0)]);
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            canvas.begin_stroke(layer, stroke);
            let stamps: Vec<Stamp> = (0..36)
                .map(|i| Stamp {
                    time_ms: f64::from(i) * 9.0,
                    distance: i as f32 * 3.0,
                    ..Stamp::round(Vec2::new(24.0 + i as f32 * 3.0, 48.0 + (i as f32 * 0.4).sin() * 14.0), 14.0, 0.7)
                })
                .collect();
            for lot in stamps.chunks(5) {
                canvas.add_stamps(lot);
                canvas.render(&gpu, &mut doc, None);
            }
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            (canvas.read_layer(&gpu, layer).unwrap(), canvas.windows_drawn_back())
        };
        let ((copied, none), (drawn, parts)) = (laid(false), laid(true));
        let off = copied.chunks(4).zip(drawn.chunks(4)).filter(|(a, b)| a != b).count();
        println!("{name}: {parts} parts drawn back, {off} pixels unlike copied back");
        assert_eq!(none, 0, "{name}: drawn back though told not to");
        assert!(parts > 0, "{name}: nothing drawn back");
        assert_eq!(off, 0, "{name}: {off} pixels unlike copied back");
    }
}

/// A stroke as [`dragged_far`] lays it: the layer after, how many pixels it changed, and of the one
/// render that laid it, the submissions sent clearing new textures, the windows that needed new
/// ones, the tiles it entered, the textures made for those windows and tiles, and the rest made.
struct DraggedFar {
    layer: Vec<u8>,
    changed: usize,
    clears: u64,
    windows: u64,
    tiles: u64,
    textures: u64,
    others: u64,
}

/// A brush 600 pixels across dragged over 18 tiles (six across, three down) between two renders,
/// over blocks of paint and of nothing (where a texture left stale would show), in windows on any
/// GPU, their new textures cleared `together` or not (none: as a canvas does).
fn dragged_far(gpu: &Gpu, stroke: StrokeStyle, together: Option<bool>) -> DraggedFar {
    let (w, h) = (3072u32, 1536u32);
    let mut doc = Document::new(w, h);
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    if let Some(on) = together {
        canvas.set_clears_together(on);
    }
    canvas.set_wet_textures(false);
    let layer = doc.current();
    let mut under = vec![0u8; (w * h * 4) as usize];
    for (i, px) in under.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i as u32 % w, i as u32 / w);
        if (x / 64 + y / 64) % 2 == 1 {
            *px = [(x % 251) as u8, (y % 241) as u8, 90, 255];
        }
    }
    canvas.put_layer(layer, under);
    // (a dab first, so that what a canvas makes once for such strokes is made)
    canvas.begin_stroke(layer, stroke);
    canvas.add_stamps(&[dot(Vec2::new(256.0, 768.0), 20.0)]);
    canvas.end_stroke();
    canvas.render(gpu, &mut doc, None);
    let before = canvas.read_layer(gpu, layer).unwrap();
    canvas.begin_stroke(layer, stroke);
    let stamps: Vec<Stamp> = (0..26)
        .map(|i| Stamp {
            time_ms: f64::from(i) * 4.0,
            distance: i as f32 * 100.0,
            ..Stamp::round(Vec2::new(286.0 + i as f32 * 100.0, 768.0), 300.0, 0.7)
        })
        .collect();
    canvas.add_stamps(&stamps);
    canvas.end_stroke();
    let was = (gpu.texture_clears_sent(), canvas.windows_with_new());
    gpu.note_textures(true);
    canvas.render(gpu, &mut doc, None);
    let made = gpu.note_textures(false);
    let (clears, windows) = (gpu.texture_clears_sent() - was.0, canvas.windows_with_new() - was.1);
    let labelled = |labels: &[&str]| made.iter().filter(|(label, _)| labels.contains(&label.as_str())).count() as u64;
    let textures = labelled(&[
        "smudge before",
        "smudge grained",
        "smudge amount",
        "smudge shown",
        "smudge layer",
        "smudge window",
    ]);
    let after = canvas.read_layer(gpu, layer).unwrap();
    DraggedFar {
        changed: after.chunks(4).zip(before.chunks(4)).filter(|(a, b)| a != b).count(),
        layer: after,
        clears,
        windows,
        tiles: labelled(&["smudge before"]),
        textures,
        others: made.len() as u64 - textures,
    }
}

/// Wet paint laid apart (four textures a tile kept) and paint laid in place dry (two), for
/// [`dragged_far`].
fn paints_in_place() -> [(&'static str, StrokeStyle); 2] {
    let wet = StrokeStyle {
        wet_pull: Some(0.6),
        dilution: 0.4,
        load: 0.5,
        rendering: Rendering::Gradual,
        wet_edges: 0.5,
        ..StrokeStyle::new(StrokeTool::Paint, [0.1, 0.3, 0.8], 1.0)
    };
    let dry = StrokeStyle {
        laid_in_place: true,
        rendering: Rendering::Gradual,
        ..StrokeStyle::new(StrokeTool::Paint, [0.7, 0.2, 0.1], 0.8)
    };
    [("wet", wet), ("dry in place", dry)]
}

/// Where new textures are cleared as they are made, those a smudge window needs (its new tiles',
/// and its own as it grows) are cleared in one submission a window, not in one each: 11 to 19 of
/// them came together in the frames of a wet stroke that entered new tiles. Any other texture the
/// render makes may take one more.
#[test]
fn a_window_s_new_tiles_are_cleared_in_one_submission() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    if !gpu.textures_start_stale() {
        return eprintln!("skipped: new textures aren't cleared as they are made here");
    }
    for (name, stroke) in paints_in_place() {
        let (alone, now) = (dragged_far(&gpu, stroke, Some(false)), dragged_far(&gpu, stroke, None));
        let said = format!(
            "{name} ({:?}): {} tiles entered, {} textures made for {} windows and {} others; {} submissions clearing \
             them, {} each cleared alone",
            gpu.adapter.get_info().backend,
            now.tiles,
            now.textures,
            now.windows,
            now.others,
            now.clears,
            alone.clears
        );
        println!("{said}");
        assert!(now.tiles >= 12 && now.windows >= 1, "{said}");
        assert!(now.clears <= now.windows + now.others, "{said}");
        assert!(alone.clears > alone.windows + alone.others, "the bound tells the two apart: {said}");
    }
}

/// A stroke whose new tiles are cleared in one submission a window lays the same to the byte as
/// with each of them cleared in one of its own: wet paint laid apart, paint laid in place dry, and
/// a smudge.
#[test]
fn new_tiles_cleared_in_one_submission_lay_as_cleared_one_by_one() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let smudge = ("smudge", StrokeStyle::new(StrokeTool::Smudge, [0.0; 3], 1.0));
    for (name, stroke) in paints_in_place().into_iter().chain([smudge]) {
        let (alone, now) = (dragged_far(&gpu, stroke, Some(false)), dragged_far(&gpu, stroke, Some(true)));
        let off = now.layer.chunks(4).zip(alone.layer.chunks(4)).filter(|(a, b)| a != b).count();
        println!(
            "{name} ({:?}): {} pixels changed, {off} unlike cleared one by one; {} submissions clearing, {} one by one",
            gpu.adapter.get_info().backend,
            now.changed,
            now.clears,
            alone.clears
        );
        assert!(now.changed > 100_000, "{name}: the stroke changed {} pixels", now.changed);
        assert_eq!(off, 0, "{name}: {off} pixels unlike cleared one by one");
    }
}

/// Where new textures are cleared as they are made, those a canvas makes as it is made (the
/// stroke's, the composite, the brushes' pictures, the paper) are cleared in one submission, and its
/// layers' in one more: a frame that made a canvas sent some 43, each texture's its own and the
/// brushes' pictures' 37, past the submissions the GPU may have waiting, and stood for the older
/// ones. The rest of the frame may make a texture or two more.
#[test]
fn a_canvas_made_in_a_frame_is_cleared_in_a_submission_or_two() {
    const MOST: u64 = 4;
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    if !gpu.textures_start_stale() {
        return eprintln!("skipped: new textures aren't cleared as they are made here");
    }
    let frame = |(w, h): (u32, u32), layers: usize| {
        let mut doc = Document::new(w, h);
        for _ in 1..layers {
            doc.add_layer();
        }
        let was = gpu.texture_clears_sent();
        gpu.note_textures(true);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.render(&gpu, &mut doc, None);
        (gpu.texture_clears_sent() - was, gpu.note_textures(false).len())
    };
    // (one first, so that what the device makes once is made)
    frame((64, 64), 1);
    for (size, layers) in [((3067, 4076), 1), ((600, 400), 6)] {
        let (now, textures) = frame(size, layers);
        gpu.clear_textures_apart(true);
        let (alone, _) = frame(size, layers);
        gpu.clear_textures_apart(false);
        let said = format!(
            "{size:?}, {layers} layers ({:?}): {now} submissions clearing the {textures} textures of the frame that \
             makes a canvas, {alone} each cleared alone",
            gpu.adapter.get_info().backend
        );
        println!("{said}");
        assert!(now <= MOST, "{said}");
        assert!(alone >= 30, "the bound tells the two apart: {said}");
    }
}

/// What [`painted_on_a_new_canvas`] paints: the layer after its plain stroke, and after the wet one
/// too, the composite then, and the submissions sent clearing new textures as the canvas was made
/// and by the wet stroke.
struct PaintedOnNew {
    plain: Vec<u8>,
    wet: Vec<u8>,
    shown: Vec<u8>,
    made: u64,
    laid: u64,
}

/// A canvas made, a plain stroke of a stock shape and grain laid on it, then a wet one across it
/// and the clear parts beside it, a render a few stamps at a time (it keeps marks to go back to).
fn painted_on_a_new_canvas(gpu: &Gpu) -> PaintedOnNew {
    let mut doc = Document::new(1024, 768);
    let was = gpu.texture_clears_sent();
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    canvas.render(gpu, &mut doc, None);
    let made = gpu.texture_clears_sent() - was;
    let layer = doc.current();
    let across = |from: Vec2, step: Vec2| {
        (0..40).map(move |i| Stamp {
            time_ms: f64::from(i) * 9.0,
            distance: i as f32 * step.length(),
            ..Stamp::round(from + step * i as f32, 60.0, 0.7)
        })
    };
    let plain = StrokeStyle { shape: Some(1), grain: Some(1), ..style(StrokeTool::Paint, 1.0) };
    canvas.begin_stroke(layer, plain);
    canvas.add_stamps(&across(Vec2::new(120.0, 120.0), Vec2::new(20.0, 13.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    canvas.render(gpu, &mut doc, None);
    let plain = canvas.read_layer(gpu, layer).unwrap();
    let [(_, wet), _] = paints_in_place();
    let was = gpu.texture_clears_sent();
    canvas.begin_stroke(layer, wet);
    for lot in across(Vec2::new(900.0, 120.0), Vec2::new(-20.0, 13.0)).collect::<Vec<_>>().chunks(5) {
        canvas.add_stamps(lot);
        canvas.render(gpu, &mut doc, None);
    }
    canvas.end_stroke();
    canvas.render(gpu, &mut doc, None);
    let laid = gpu.texture_clears_sent() - was;
    let wet = canvas.read_layer(gpu, layer).unwrap();
    PaintedOnNew { plain, wet, shown: canvas.read_composite(gpu).unwrap(), made, laid }
}

/// A canvas made with its textures cleared in one submission paints the same to the byte as one
/// made with each cleared in one of its own: a plain stroke of a stock shape and grain (pictures
/// written into textures made with it) and a wet one, whose own textures and marks are cleared
/// together too.
#[test]
fn a_canvas_cleared_in_one_submission_paints_as_one_cleared_one_by_one() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    gpu.clear_textures_apart(true);
    let alone = painted_on_a_new_canvas(&gpu);
    gpu.clear_textures_apart(false);
    let now = painted_on_a_new_canvas(&gpu);
    let backend = gpu.adapter.get_info().backend;
    println!(
        "{backend:?}: submissions clearing as the canvas is made {}, {} one by one; by the wet stroke {}, {}",
        now.made, alone.made, now.laid, alone.laid
    );
    let unlike = |a: &[u8], b: &[u8]| a.chunks(4).zip(b.chunks(4)).filter(|(a, b)| a != b).count();
    let painted = now.plain.chunks(4).filter(|px| px[3] > 0).count();
    let wetted = unlike(&now.plain, &now.wet);
    assert!(painted > 10_000 && wetted > 10_000, "{painted} pixels painted, {wetted} by the wet stroke");
    for (name, a, b) in [
        ("the plain stroke", &now.plain, &alone.plain),
        ("the wet stroke", &now.wet, &alone.wet),
        ("the composite", &now.shown, &alone.shown),
    ] {
        assert_eq!(a.len(), b.len(), "{name}");
        let off = unlike(a, b);
        assert_eq!(off, 0, "{name}: {off} pixels unlike cleared one by one");
    }
    if gpu.textures_start_stale() {
        assert!(now.laid + 4 <= alone.laid, "the wet stroke's textures: {} and {}", now.laid, alone.laid);
    }
}

/// Each smudge stamp is worked out only where its tip can lay (#596), and comes out bit for bit as
/// over the whole square its quad fits in turned any way: the round tip drawn by its formula, hard,
/// soft and unfiltered, squashed and turned, and a tip picture, upright and turned, of 1 to 1200
/// pixels across (past the 1024 of the round tip's picture). Printed: the pixels worked out, of
/// those before; an upright round tip's of 60 pixels and more are 60% at most (the disc's own box is
/// half the square).
#[test]
fn smudge_stamps_worked_out_only_where_they_lay_come_out_the_same() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let round = |hardness: f32, sharp: bool| StrokeStyle {
        hardness,
        shape_sharp: sharp,
        pull: 0.6,
        ..StrokeStyle::new(StrokeTool::Smudge, [0.0; 3], 1.0)
    };
    let picture = StrokeStyle { shape: Some(procraft_engine::textures::shape::SMUDGE), ..round(1.0, false) };
    let mut worked = 0;
    for (name, style, roundness, angle) in [
        ("hard", round(1.0, false), 1.0, 0.0),
        ("soft", round(0.0, false), 1.0, 0.0),
        ("soft, turned", round(0.3, false), 1.0, 0.7),
        ("unfiltered", round(0.8, true), 1.0, 0.0),
        ("squashed, turned", round(0.5, false), 0.2, 1.1),
        ("squashed, unfiltered", round(0.5, true), 0.05, -2.3),
        ("a picture", picture, 1.0, 0.0),
        ("a picture squashed, turned", picture, 0.4, 2.6),
    ] {
        for diameter in [1.0f32, 5.0, 24.0, 60.0, 190.0, 1200.0] {
            let side = (diameter * 2.0).clamp(160.0, 1500.0) as u32;
            let laid = |loose: bool| {
                let mut doc = Document::new(side, side);
                let mut canvas = Canvas::new(&gpu, &doc).unwrap();
                canvas.smudge_loosely(loose);
                let layer = doc.current();
                canvas.put_layer(layer, noise(side * side, 0x596));
                canvas.render(&gpu, &mut doc, None);
                canvas.begin_stroke(layer, style);
                canvas.brush_across(diameter);
                let middle = side as f32 * 0.5;
                // (through pixels' middles and between them, a render a few stamps, passes of several)
                let stamps: Vec<Stamp> = (0..14)
                    .map(|i| {
                        let along = (i as f32 - 7.0) * (diameter * 0.07).max(0.37);
                        Stamp {
                            time_ms: f64::from(i) * 6.0,
                            distance: along + 1000.0,
                            roundness,
                            angle: angle + i as f32 * if angle == 0.0 { 0.0 } else { 0.11 },
                            ..Stamp::round(Vec2::new(middle + along, middle + along * 0.43), diameter * 0.5, 0.9)
                        }
                    })
                    .collect();
                for lot in stamps.chunks(5) {
                    canvas.add_stamps(lot);
                    canvas.render(&gpu, &mut doc, None);
                }
                canvas.end_stroke();
                canvas.render(&gpu, &mut doc, None);
                (canvas.read_layer(&gpu, layer).unwrap(), canvas.smudged_pixels())
            };
            let ((before, square), (after, tight)) = (laid(true), laid(false));
            let unlike = before.chunks(4).zip(after.chunks(4)).filter(|(a, b)| a != b).count();
            let share = tight as f64 / square.max(1) as f64;
            println!("{name}, {diameter} across: {:.0}% of the pixels worked out, {unlike} unlike", share * 100.0);
            assert_eq!(unlike, 0, "{name}, {diameter} across");
            assert!(tight <= square, "{name}, {diameter} across: {tight} of {square}");
            if style.shape.is_none() && roundness == 1.0 && angle == 0.0 && (60.0..1200.0).contains(&diameter) {
                assert!(share <= 0.6, "{name}, {diameter} across: {share:.2} of the pixels before");
            }
            worked += 1;
        }
    }
    assert_eq!(worked, 48);
}

/// What a smudge costs a frame, each stamp worked out only where it lays against over the whole
/// square (as before, #596), a display frame's stamps a render, on an A4 canvas, waiting for the GPU
/// each time; the two take turns frame by frame, so that a busy machine slows each alike. Printed:
/// the middle frame's time of each, and the pixels; a 500 pixel soft round tip's frames take less
/// time, and none take a fifth longer. (Alone: `--ignored --nocapture --test-threads=1`.)
#[test]
#[ignore = "times the GPU: run alone"]
fn smudge_stamps_worked_out_only_where_they_lay_take_less_time() {
    let Some(gpu) = gpu() else { return };
    let (width, height) = (2480u32, 3508u32);
    println!("{}", gpu.adapter.get_info().name);
    for diameter in [60.0f32, 190.0, 500.0] {
        let style = StrokeStyle { hardness: 0.1, pull: 0.5, ..StrokeStyle::new(StrokeTool::Smudge, [0.0; 3], 1.0) };
        let mut kinds: Vec<(Document, Canvas, Vec<f64>)> = [true, false]
            .into_iter()
            .map(|loose| {
                let mut doc = Document::new(width, height);
                let mut canvas = Canvas::new(&gpu, &doc).unwrap();
                canvas.smudge_loosely(loose);
                canvas.fill_layer(doc.current(), [164, 92, 72]);
                canvas.render(&gpu, &mut doc, None);
                canvas.begin_stroke(doc.current(), style);
                canvas.brush_across(diameter);
                (doc, canvas, Vec::new())
            })
            .collect();
        // 22,000 pixels a second, a stamp each twentieth of the tip, 60 frames a second
        let step = diameter * 0.05;
        let each = (22_000.0 / 60.0 / step) as usize;
        for frame in 0..80usize {
            let stamps: Vec<Stamp> = (frame * each..(frame + 1) * each)
                .map(|i| {
                    let along = i as f32 * step;
                    let (line, x) = ((along / 1600.0).floor(), along % 1600.0);
                    let x = if line as i32 % 2 == 0 { 400.0 + x } else { 2000.0 - x };
                    Stamp {
                        time_ms: f64::from(along) / 22.0,
                        distance: along,
                        ..Stamp::round(Vec2::new(x, 500.0 + along / 1600.0 * 130.0), diameter * 0.5, 0.7)
                    }
                })
                .collect();
            for (doc, canvas, times) in &mut kinds {
                let began = std::time::Instant::now();
                canvas.add_stamps(&stamps);
                canvas.render(&gpu, doc, None);
                gpu.wait().unwrap();
                times.push(began.elapsed().as_secs_f64() * 1e3);
            }
        }
        let middle: Vec<f64> = kinds.iter().map(|(_, _, times)| median_and_p90(times).0).collect();
        let pixels: Vec<u64> = kinds.iter().map(|(_, canvas, _)| canvas.smudged_pixels()).collect();
        println!(
            "a smudge {diameter} across: {:.2} ms a frame over the squares, {:.2} where it lays ({:.0}% of the pixels)",
            middle[0],
            middle[1],
            pixels[1] as f64 / pixels[0] as f64 * 100.0
        );
        assert!(middle[1] <= middle[0] * if diameter < 500.0 { 1.2 } else { 1.0 }, "{diameter} across: {middle:?}");
    }
}

/// A wet stroke's window parts copied back from offsets not placed go through a buffer the window
/// keeps (see the gpu crate's `placed.rs`), let go with the window as the stroke ends. Kept by the
/// device instead, the one made as a library drew its brushes' sample strokes stayed after all
/// else they made was let go, holding on to a block of 64 MB of the GPU's memory (the core's
/// `hundreds_of_brushes_...` test). Where the backend tells what wgpu's allocator holds (Direct3D
/// 12): one such buffer while the stroke is open, none once it has ended, nor with the canvas gone.
#[test]
fn a_wet_strokes_placed_copies_go_through_a_buffer_let_go_with_the_stroke() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let placed = |gpu: &Gpu| {
        let report = gpu.device.generate_allocator_report()?;
        Some(report.allocations.iter().filter(|a| a.name == "placed copy").count())
    };
    let Some(before) = placed(&gpu) else {
        return eprintln!("skipped: the backend tells nothing of what its allocator holds");
    };
    let wet = StrokeStyle {
        wet_pull: Some(0.6),
        dilution: 0.4,
        load: 0.5,
        rendering: Rendering::Gradual,
        wet_edges: 0.5,
        ..StrokeStyle::new(StrokeTool::Paint, [0.1, 0.3, 0.8], 1.0)
    };
    let mut doc = Document::new(160, 96);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // (parts copied back, not drawn; in windows on any GPU)
    canvas.set_windows_drawn_back(false);
    canvas.set_wet_textures(false);
    let layer = doc.current();
    canvas.fill_layer(layer, [164, 92, 72]);
    canvas.begin_stroke(layer, wet);
    let stamps: Vec<Stamp> = (0..36)
        .map(|i| Stamp {
            time_ms: f64::from(i) * 9.0,
            distance: i as f32 * 3.0,
            ..Stamp::round(Vec2::new(24.0 + i as f32 * 3.0, 48.0 + (i as f32 * 0.4).sin() * 14.0), 14.0, 0.7)
        })
        .collect();
    for lot in stamps.chunks(5) {
        canvas.add_stamps(lot);
        canvas.render(&gpu, &mut doc, None);
    }
    let _ = gpu.wait();
    let open = placed(&gpu).unwrap_or(0);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let _ = gpu.wait();
    let ended = placed(&gpu).unwrap_or(0);
    drop(canvas);
    let _ = gpu.wait();
    let gone = placed(&gpu).unwrap_or(0);
    println!(
        "buffers placed copies go through: {before} before the stroke, {open} with it open, {ended} once it \
         ended, {gone} with the canvas gone"
    );
    assert_eq!(open, before + 1, "the stroke's parts went through {} buffers", open - before.min(open));
    assert_eq!((ended, gone), (before, before), "buffers placed copies went through kept after the stroke");
}

#[test]
fn wet_edges_pool_paint_laid_in_place() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // full paint settles back to about 0.78 as it pools, wet or dry, and undo takes it all back
    let shown = |wet_edges: f32, wet_pull: Option<f32>| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let style = StrokeStyle {
            wet_pull,
            laid_in_place: wet_pull.is_none(),
            rendering: Rendering::Gradual,
            wet_edges,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        let middle = pixel(&layer, 64, 32, 32)[3];
        canvas.undo();
        canvas.render(&gpu, &mut doc, None);
        let undone = canvas.read_layer(&gpu, doc.current()).unwrap();
        assert_eq!(pixel(&undone, 64, 32, 32)[3], 0);
        middle
    };
    for wet_pull in [Some(0.5), None] {
        let (plain, pooled) = (shown(0.0, wet_pull), shown(1.0, wet_pull));
        assert!(plain > 250 && (190..=210).contains(&pooled), "{wet_pull:?}: {plain} {pooled}");
    }
}

#[test]
fn a_dual_brush_s_wet_paint_is_cut_by_its_second() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // wet paint on the right, its second on the left: by Multiply the paint shows only where both
    // went, and undo takes it all back
    let mut doc = Document::new(64, 32);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let first = StrokeStyle { wet_pull: Some(0.5), ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0) };
    assert!(first.takes_second());
    let second = procraft_gpu::SecondStroke {
        style: StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0),
        mode: 1,
        threshold: -1.0,
        classic: false,
    };
    canvas.begin_dual_stroke(doc.current(), first, second);
    canvas.add_stamps(&[Stamp::round(Vec2::new(40.0, 16.0), 12.0, 1.0)]);
    canvas.add_second_stamps(&[Stamp::round(Vec2::new(24.0, 16.0), 12.0, 1.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    let shown = [16, 32, 48].map(|x| pixel(&layer, 64, x, 16)[3]);
    assert!(shown[0] == 0 && shown[1] > 240 && shown[2] == 0, "{shown:?}");
    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    let undone = canvas.read_layer(&gpu, doc.current()).unwrap();
    assert_eq!([16, 32, 48].map(|x| pixel(&undone, 64, x, 16)[3]), [0, 0, 0]);
}

#[test]
fn a_dual_brush_in_a_height_mode_leaves_no_clear_pixel_where_both_painted() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // dots of 64 strengths, wet edged, through a deep grain taken as a height (which takes most of
    // them to full), all under a second that is full everywhere, by Height and by Linear Height:
    // each dot shows whole (a coverage a rounding past full once gave a clear pixel)
    for mode in [27, 28] {
        let mut doc = Document::new(128, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let first = StrokeStyle {
            wet_edges: 1.0,
            grain: Some(0),
            grain_mode: procraft_engine::brush::GrainMode::Texturized,
            grain_depth: 1.0,
            grain_scale: 64.0,
            grain_blend: 27,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        let second = procraft_gpu::SecondStroke {
            style: StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0),
            mode,
            threshold: -1.0,
            classic: false,
        };
        let at = |i: u32| (4 + (i % 16) * 8, 4 + (i / 16) * 8 + 16);
        canvas.begin_dual_stroke(doc.current(), first, second);
        let dots: Vec<Stamp> = (0..64)
            .map(|i| {
                let (x, y) = at(i);
                Stamp::round(Vec2::new(x as f32 + 0.5, y as f32 + 0.5), 3.0, (i + 1) as f32 / 64.0)
            })
            .collect();
        canvas.add_stamps(&dots);
        canvas.add_second_stamps(&[Stamp::round(Vec2::new(64.0, 32.0), 100.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        let clear: Vec<(u32, u32)> = (12..64)
            .flat_map(|i| {
                let (x, y) = at(i);
                [(x, y), (x + 1, y), (x, y + 1), (x - 1, y), (x, y - 1)]
            })
            .filter(|&(x, y)| pixel(&layer, 128, x, y)[3] == 0)
            .collect();
        assert!(clear.is_empty(), "mode {mode}: clear at {clear:?}");
    }
}

#[test]
fn a_dual_brush_s_second_adds_nothing_where_the_first_is_not() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // the first on the right, its second on the left, by Hard Mix, which fills what the two add up
    // to one: where only the second went nothing shows, by Normal it does
    let shown = |mode: u32| {
        let mut doc = Document::new(64, 32);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let second = procraft_gpu::SecondStroke {
            style: StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0),
            mode,
            threshold: -1.0,
            classic: false,
        };
        let first = StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0);
        canvas.begin_dual_stroke(doc.current(), first, second);
        canvas.add_stamps(&[Stamp::round(Vec2::new(40.0, 16.0), 12.0, 1.0)]);
        canvas.add_second_stamps(&[Stamp::round(Vec2::new(24.0, 16.0), 12.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        [16, 32, 48].map(|x| pixel(&layer, 64, x, 16)[3])
    };
    let hard_mix = shown(17);
    assert!(hard_mix[0] == 0 && hard_mix[1] > 240 && hard_mix[2] > 240, "{hard_mix:?}");
    let normal = shown(0);
    assert!(normal.iter().all(|&a| a > 240), "{normal:?}");
}

#[test]
fn a_dual_brush_s_first_fades_into_its_second_s_colour() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a soft red first inside a wide blue second, by Normal: where the first fades out its colour
    // gives way to the second's as far as the second shows past it, not all at once at its edge
    let laid = |dual: bool| {
        let mut doc = Document::new(64, 32);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let first = StrokeStyle { hardness: 0.1, ..StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0) };
        if dual {
            let second = procraft_gpu::SecondStroke {
                style: StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 1.0], 1.0),
                mode: 0,
                threshold: -1.0,
                classic: false,
            };
            canvas.begin_dual_stroke(doc.current(), first, second);
            canvas.add_second_stamps(&[Stamp::round(Vec2::new(32.0, 16.0), 30.0, 1.0)]);
        } else {
            canvas.begin_stroke(doc.current(), first);
        }
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 16.0), 12.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.read_layer(&gpu, doc.current()).unwrap()
    };
    let (alone, both) = (laid(false), laid(true));
    // where the first alone is about half there
    let x = (32..64).find(|&x| pixel(&alone, 64, x, 16)[3] < 140).unwrap();
    let [r, _, b, a] = pixel(&both, 64, x, 16);
    assert!(a > 250, "{a}");
    assert!(r > 60 && b > 60, "red {r} blue {b} at {x}");
    // the first's own colour in its middle, the second's past it (inside the second's edge,
    // which a read of its levels softens a texel and a half each way)
    assert_eq!(pixel(&both, 64, 32, 16), [255, 0, 0, 255]);
    assert_eq!(pixel(&both, 64, 59, 16), [0, 0, 255, 255]);
}

#[test]
fn a_wet_dual_brush_s_first_fades_into_its_second_s_colour() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // over red, a soft wet first that lays the red it picks up (no paint of its own), the stroke
    // blue, inside a wide second by Normal: where the first fades out its colour gives way to the
    // second's (the stroke's own) as far as the second shows past it
    let mut doc = Document::new(64, 32);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0));
    canvas.add_stamps(&(0..32).map(|y| dot(Vec2::new(32.0, y as f32), 48.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let first = StrokeStyle {
        hardness: 0.1,
        wet_pull: Some(0.5),
        dilution: 1.0,
        ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 1.0], 1.0)
    };
    let second = procraft_gpu::SecondStroke {
        style: StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 1.0], 1.0),
        mode: 0,
        threshold: -1.0,
        classic: false,
    };
    canvas.begin_dual_stroke(doc.current(), first, second);
    canvas.add_second_stamps(&[Stamp::round(Vec2::new(32.0, 16.0), 30.0, 1.0)]);
    canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 16.0), 12.0, 1.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    // the first's own (picked up) colour in its middle, the second's past it, and both between
    let [r, _, b, _] = pixel(&layer, 64, 32, 16);
    assert!(r > 200 && b < 60, "middle: red {r} blue {b}");
    assert_eq!(pixel(&layer, 64, 58, 16), [0, 0, 255, 255]);
    // (6 px out the first lays about 0.6: there the colour is about half the way to blue)
    let [r, _, b, a] = pixel(&layer, 64, 38, 16);
    assert!(a > 250 && r > 60 && b > 60, "red {r} blue {b} alpha {a}");
}

/// How a dual brush's first stroke's coverage `a` and its second's `b` combine by dual mode `mode`,
/// worked out here apart from the shaders: the blend modes' own rules on the one channel, the first
/// the backdrop and the second the source, but soft light from a quarter of the way in and hard
/// mix full where vivid light comes to half; the modes that only carry colour leave the first as
/// it is; the two heights cut the first by the second.
fn dual_combined(a: f32, b: f32, mode: u32) -> f32 {
    let burn =
        |a: f32, b: f32| if b <= 0.0 { if a >= 1.0 { 1.0 } else { 0.0 } } else { 1.0 - ((1.0 - a) / b).min(1.0) };
    let dodge = |a: f32, b: f32| if b >= 1.0 { if a > 0.0 { 1.0 } else { 0.0 } } else { (a / (1.0 - b)).min(1.0) };
    let vivid = |a: f32, b: f32| if b < 0.5 { burn(a, 2.0 * b) } else { dodge(a, 2.0 * b - 1.0) };
    let r = match mode {
        0 => a + (1.0 - a) * b,
        1 => a * b,
        2 => a.min(b),
        3 => burn(a, b),
        4 => a + b - 1.0,
        6 => a.max(b),
        7 => a + b - a * b,
        8 => dodge(a, b),
        9 => a + b,
        11 => {
            if a < 0.5 {
                2.0 * a * b
            } else {
                1.0 - 2.0 * (1.0 - a) * (1.0 - b)
            }
        }
        12 => {
            let k = 0.5 * a + 0.25;
            if b < 0.5 { 2.0 * b * k } else { 1.0 - 2.0 * (1.0 - b) * (1.0 - k) }
        }
        13 => {
            if b < 0.5 {
                2.0 * a * b
            } else {
                1.0 - 2.0 * (1.0 - a) * (1.0 - b)
            }
        }
        14 => vivid(a, b),
        15 => a + 2.0 * b - 1.0,
        16 => {
            if b < 0.5 {
                a.min(2.0 * b)
            } else {
                a.max(2.0 * b - 1.0)
            }
        }
        17 => {
            if vivid(a, b) >= 0.5 {
                1.0
            } else {
                0.0
            }
        }
        18 => (a - b).abs(),
        19 => a + b - 2.0 * a * b,
        20 => a - b,
        21 => {
            if b <= 0.0 {
                if a > 0.0 { 1.0 } else { 0.0 }
            } else {
                (a / b).min(1.0)
            }
        }
        27 | 28 => {
            let mid = 2.0 * (0.5 - (a - 0.5).abs());
            let rise = 40.0 * (0.2 - b).max(0.0) * (a.powi(6) + mid.powi(6));
            (rise + 0.5 * a).max((rise - a) * b + 2.0 * a)
        }
        _ => a,
    };
    r.clamp(0.0, 1.0)
}

/// A dual brush's two strokes combine by each dual mode's own rule, dry or wet
/// (paint laid in place): sixteen strengths of the first under a second of a quarter, a half and
/// three quarters, each read where it is laid alone and together.
#[test]
fn a_dual_brush_s_two_strokes_combine_by_each_mode_s_own_rule() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let at = |i: u32| Vec2::new(8.0 * i as f32 + 4.5, 16.5);
    let firsts: Vec<Stamp> = (0..16).map(|i| Stamp::round(at(i), 3.0, (i + 1) as f32 / 16.0)).collect();
    let read = |canvas: &mut Canvas, doc: &mut Document| {
        canvas.render(&gpu, doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        let alphas: Vec<f32> = (0..16).map(|i| f32::from(pixel(&layer, 128, 8 * i + 4, 16)[3]) / 255.0).collect();
        canvas.undo();
        alphas
    };
    let mut worst = (0.0f32, 0u32, 0.0f32, false);
    for wet in [false, true] {
        let first = StrokeStyle {
            wet_pull: wet.then_some(0.5),
            hardness: 1.0,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        let plain = StrokeStyle { hardness: 1.0, ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0) };
        let mut doc = Document::new(128, 32);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), first);
        canvas.add_stamps(&firsts);
        canvas.end_stroke();
        let alone = read(&mut canvas, &mut doc);
        for b in [0.25f32, 0.5, 0.75] {
            let whole = [Stamp::round(Vec2::new(64.0, 16.0), 200.0, b)];
            canvas.begin_stroke(doc.current(), plain);
            canvas.add_stamps(&whole);
            canvas.end_stroke();
            let second_alone = read(&mut canvas, &mut doc)[0];
            for mode in (0..=21).chain([27, 28]) {
                let second = procraft_gpu::SecondStroke { style: plain, mode, threshold: -1.0, classic: false };
                canvas.begin_dual_stroke(doc.current(), first, second);
                canvas.add_second_stamps(&whole);
                canvas.add_stamps(&firsts);
                canvas.end_stroke();
                let both = read(&mut canvas, &mut doc);
                for (i, (&a, &got)) in alone.iter().zip(&both).enumerate() {
                    let want = dual_combined(a, second_alone, mode);
                    // (where a step of a level in either moves the answer by much, it is no test:
                    // the steep dodges and burns, hard mix at its edge)
                    let steep = [-1.0f32, 1.0].iter().any(|d| {
                        let off = 1.0 / 255.0 * d;
                        (dual_combined(a + off, second_alone, mode) - want).abs() > 2.0 / 255.0
                            || (dual_combined(a, second_alone + off, mode) - want).abs() > 2.0 / 255.0
                    });
                    let off = (got - want).abs();
                    if !steep && off > worst.0 {
                        worst = (off, mode, a, wet);
                    }
                    assert!(
                        steep || off <= 3.0 / 255.0,
                        "mode {mode}, wet {wet}: first {a} second {second_alone}: {got} against {want} (stamp {i})"
                    );
                }
            }
        }
    }
    eprintln!("worst off by {:.4} (mode {}, first {}, wet {})", worst.0, worst.1, worst.2, worst.3);
}

/// A wet dual brush's second, wherever it raises how much of the first shows, shows more of the
/// paint the first laid there (the layer goes towards the stroke's mixed colour by the amount the
/// two make together): never the stroke's plain colour, which the first's thin rim once took past
/// four times what it laid, a dark ring of specks round a pale wash.
#[test]
fn a_wet_dual_brush_s_second_shows_more_of_its_wash_never_plain_paint() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // the stroke in black: a soft wet first along the middle, inside a wide solid second
    let stroke = |canvas: &mut Canvas, doc: &Document, dilution: f32, mode: u32| {
        let first = StrokeStyle {
            hardness: 0.1,
            wet_pull: Some(0.5),
            dilution,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        let second = procraft_gpu::SecondStroke {
            style: StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0),
            mode,
            threshold: -1.0,
            classic: false,
        };
        canvas.begin_dual_stroke(doc.current(), first, second);
        canvas.add_second_stamps(&[Stamp::round(Vec2::new(48.0, 24.0), 60.0, 1.0)]);
        canvas.add_stamps(&(0..9).map(|k| dot(Vec2::new(16.0 + k as f32 * 8.0, 24.0), 14.0)).collect::<Vec<_>>());
        canvas.end_stroke();
    };
    // every mode a second can raise the first by: Lighten, Screen, Colour Dodge, Add, Overlay, Soft
    // Light, Hard Light, Vivid Light, Linear Light, Pin Light, Hard Mix, Divide, the two heights
    let raising = [6, 7, 8, 9, 11, 12, 13, 14, 15, 16, 17, 21, 27, 28];
    for mode in raising {
        // water alone (all its paint is what it picks up) over white: the layer stays white
        let mut doc = Document::new(96, 48);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0));
        canvas.add_stamps(&(0..48).map(|y| dot(Vec2::new(48.0, y as f32), 80.0)).collect::<Vec<_>>());
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        stroke(&mut canvas, &doc, 1.0, mode);
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        let darkest = layer.chunks(4).map(|p| p[0].min(p[1]).min(p[2])).min().unwrap();
        assert!(darkest >= 250, "mode {mode}: water over white went down to {darkest}");
        // a thin wash over nothing: its rim, raised to full by the second, no stronger than its
        // middle raised to full (its own colour, about a fifth of the paint)
        let mut doc = Document::new(96, 48);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        stroke(&mut canvas, &doc, 0.5, mode);
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        let middle = pixel(&layer, 96, 48, 24)[3];
        let strongest = layer.chunks(4).map(|p| p[3]).max().unwrap();
        eprintln!("mode {mode}: wash middle {middle}, strongest {strongest}");
        assert!(middle > 0 && u32::from(strongest) <= u32::from(middle) + 24, "mode {mode}: {strongest} over {middle}");
    }
}

/// A wet dual brush's first, however thin, shows the colour it mixed at full strength as far as its
/// second raises it, pixel by pixel: a stamp that took a pixel `p` of the way and a second taking
/// it to `c` show the colour a full stamp lays, `c` of the way over the layer; that rise held to
/// `p + min(1, 63.75 p) (c - p)`, so none where nothing was laid and all of it from 4/255 up.
/// Before, past four times what it laid, it showed the wash as laid round about, whose change to
/// the layer, kept to 8 bits, was mostly rounding: specks a dozen levels off.
#[test]
fn a_wet_dual_brush_s_thin_first_raised_by_its_second_shows_its_own_colour_at_full_strength() {
    let backends: Vec<(&str, Gpu)> = [("compute", Gpu::headless()), ("fragments", Gpu::headless_old())]
        .into_iter()
        .filter_map(|(name, gpu)| Some((name, gpu.ok()?)))
        .collect();
    if backends.is_empty() {
        eprintln!("skipped: no GPU");
        return;
    }
    const SIDE: u32 = 64;
    const RADIUS: f32 = 24.0;
    let first = StrokeStyle {
        hardness: 1.0,
        wet_pull: Some(0.5),
        dilution: 0.3,
        ..StrokeStyle::new(StrokeTool::Paint, [0.1, 0.2, 1.0], 1.0)
    };
    let middle = Vec2::new(SIDE as f32 / 2.0, SIDE as f32 / 2.0);
    // the pixels well inside the stamp
    let inside: Vec<(u32, u32)> = (0..SIDE)
        .flat_map(|y| (0..SIDE).map(move |x| (x, y)))
        .filter(|&(x, y)| Vec2::new(x as f32 + 0.5, y as f32 + 0.5).distance(middle) < RADIUS - 3.0)
        .collect();
    for (name, gpu) in &backends {
        let _check = NoErrors(gpu);
        // over white
        let white = |canvas: &mut Canvas, doc: &mut Document| {
            canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0));
            canvas.add_stamps(&[dot(middle, 80.0)]);
            canvas.end_stroke();
            canvas.render(gpu, doc, None);
        };
        // the colour a full stamp lays
        let mut doc = Document::new(SIDE, SIDE);
        let mut canvas = Canvas::new(gpu, &doc).unwrap();
        white(&mut canvas, &mut doc);
        canvas.begin_stroke(doc.current(), first);
        canvas.add_stamps(&[dot(middle, RADIUS)]);
        canvas.end_stroke();
        canvas.render(gpu, &mut doc, None);
        let full = canvas.read_layer(gpu, doc.current()).unwrap();
        let colour = pixel(&full, SIDE, SIDE / 2, SIDE / 2);
        assert!(colour[0] < 230 && colour[2] > 250, "{name}: the full stamp's colour {colour:?}");
        let mut worst = 0u8;
        for p in [2.0f32 / 255.0, 3.0 / 255.0, 0.03, 0.2] {
            // Lighten with a whole second: `c` is 1
            let rise = p + (63.75 * p).min(1.0) * (1.0 - p);
            let second = procraft_gpu::SecondStroke {
                style: StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0),
                mode: 6,
                threshold: -1.0,
                classic: false,
            };
            let mut doc = Document::new(SIDE, SIDE);
            let mut canvas = Canvas::new(gpu, &doc).unwrap();
            white(&mut canvas, &mut doc);
            canvas.begin_dual_stroke(doc.current(), first, second);
            canvas.add_second_stamps(&[Stamp::round(middle, 60.0, 1.0)]);
            canvas.add_stamps(&[Stamp::round(middle, RADIUS, p)]);
            canvas.end_stroke();
            canvas.render(gpu, &mut doc, None);
            let raised = canvas.read_layer(gpu, doc.current()).unwrap();
            let mut off = 0u8;
            for &(x, y) in &inside {
                let (got, own) = (pixel(&raised, SIDE, x, y), pixel(&full, SIDE, x, y));
                for k in 0..3 {
                    let want = 255.0 + (f32::from(own[k]) - 255.0) * rise;
                    off = off.max((f32::from(got[k]) - want).abs().round() as u8);
                }
            }
            eprintln!("{name}: laid {p:.4}, raised to {rise:.3}: off by at most {off} levels");
            assert!(off <= 3, "{name}: laid {p}, raised to {rise}: off by {off} levels");
            worst = worst.max(off);
        }
        eprintln!("{name}: worst {worst} levels over {} pixels", inside.len());
    }
}

/// A dry first laid in place, raised by its second well past what it laid at its soft rim, shows its
/// own plain colour there whatever the layer under it: over stripes of red and blue a column wide
/// (where an average of what the paint changed, near and far, would bring the stripes in).
#[test]
fn a_dual_brush_s_dry_paint_raised_past_what_it_laid_is_its_own_colour_over_any_layer() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(48, 48);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    for (x, colour) in (0..48).map(|x| (x, if x % 2 == 0 { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] })) {
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, colour, 1.0));
        canvas.add_stamps(&(0..48).map(|y| dot(Vec2::new(x as f32 + 0.5, y as f32 + 0.5), 0.5)).collect::<Vec<_>>());
        canvas.end_stroke();
    }
    canvas.render(&gpu, &mut doc, None);
    let first = StrokeStyle {
        rendering: Rendering::Gradual,
        laid_in_place: true,
        hardness: 0.1,
        ..StrokeStyle::new(StrokeTool::Paint, [0.0, 1.0, 0.0], 1.0)
    };
    // Lighten by a full second: the first shows whole wherever it laid enough to be raised whole
    let second = procraft_gpu::SecondStroke {
        style: StrokeStyle::new(StrokeTool::Paint, [0.0, 1.0, 0.0], 1.0),
        mode: 6,
        threshold: -1.0,
        classic: false,
    };
    canvas.begin_dual_stroke(doc.current(), first, second);
    canvas.add_second_stamps(&[Stamp::round(Vec2::new(24.0, 24.0), 40.0, 1.0)]);
    canvas.add_stamps(&[Stamp::round(Vec2::new(24.0, 24.0), 12.0, 1.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    // the rim 9.5 to 10.5 out, where the soft first laid about a tenth (raised tenfold)
    let mut worst = [0u8, 255, 0];
    for y in 0..48u32 {
        for x in 0..48u32 {
            let d = (x as f32 + 0.5 - 24.0).hypot(y as f32 + 0.5 - 24.0);
            if (9.5..=10.5).contains(&d) {
                let [r, g, b, _] = pixel(&layer, 48, x, y);
                worst = [worst[0].max(r), worst[1].min(g), worst[2].max(b)];
            }
        }
    }
    assert!(worst[0] <= 6 && worst[1] >= 249 && worst[2] <= 6, "the rim strayed from green to {worst:?}");
}

/// A dual brush's second shows past its first's stamps as the stroke is drawn, and stays there as
/// it is kept: ended with only the rest, or laid whole again (its first changed at the end), paint
/// built up in the stroke or laid in place wet. Where only the second reaches, what is kept is what
/// showed.
#[test]
fn a_dual_brush_s_second_past_its_first_is_kept_as_it_showed() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let built = StrokeStyle { hardness: 0.1, ..StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0) };
    let wet = StrokeStyle { wet_pull: Some(0.5), dilution: 0.3, ..built };
    let firsts: Vec<Stamp> = (0..6).map(|i| Stamp::round(Vec2::new(20.0 + i as f32 * 4.0, 16.0), 8.0, 0.8)).collect();
    let seconds: Vec<Stamp> = (0..6).map(|i| Stamp::round(Vec2::new(20.0 + i as f32 * 4.0, 16.0), 26.0, 1.0)).collect();
    for (name, first) in [("built up", built), ("wet", wet)] {
        for laid_again in [false, true] {
            let mut doc = Document::new(96, 32);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            let second = procraft_gpu::SecondStroke {
                style: StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 1.0], 1.0),
                mode: 0,
                threshold: -1.0,
                classic: false,
            };
            canvas.begin_dual_stroke(doc.current(), first, second);
            for k in 0..firsts.len() {
                canvas.add_second_stamps(&seconds[k..=k]);
                canvas.add_stamps(&firsts[k..=k]);
            }
            canvas.render(&gpu, &mut doc, None);
            let shown = canvas.read_composite(&gpu).unwrap();
            // ended as a stroke ends: its final form given whole (the first's last stamp fainter,
            // when laid again)
            let mut last = firsts.clone();
            if laid_again && let Some(s) = last.first_mut() {
                s.alpha = 0.5;
            }
            canvas.replace_second_stamps(&seconds);
            canvas.replace_stamps(&last);
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            let kept = canvas.read_composite(&gpu).unwrap();
            // past the first's stamps (they reach x 48), within the second's (to x 66)
            for x in [54, 58, 62] {
                let (a, b) = (pixel(&shown, 96, x, 16), pixel(&kept, 96, x, 16));
                assert!(a != [255, 255, 255, 255], "{name}: the second shows at x {x} as drawn: {a:?}");
                assert_eq!(a, b, "{name} (laid again {laid_again}): kept at x {x} as it showed");
            }
        }
    }
}

#[test]
fn a_classic_normal_combine_keeps_the_first_s_colour_whole_beside_the_second_s_share() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a soft red first inside a wide blue second, by Normal, plain or as the classic combine has
    // it: where the first fades out, the classic one adds the second's share of blue to all of
    // the red, where the plain one gives up as much red for it
    let laid = |classic: bool| {
        let mut doc = Document::new(64, 32);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let first = StrokeStyle { hardness: 0.1, ..StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0) };
        let second = procraft_gpu::SecondStroke {
            style: StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 1.0], 1.0),
            mode: 0,
            threshold: -1.0,
            classic,
        };
        canvas.begin_dual_stroke(doc.current(), first, second);
        canvas.add_second_stamps(&[Stamp::round(Vec2::new(32.0, 16.0), 30.0, 1.0)]);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 16.0), 12.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.read_layer(&gpu, doc.current()).unwrap()
    };
    let (plain, classic) = (laid(false), laid(true));
    // 6 px out the first lays about half: there the plain combine is about half red, half blue,
    // the classic one two parts red to one blue
    let ([r, _, b, a], [cr, _, cb, ca]) = (pixel(&plain, 64, 38, 16), pixel(&classic, 64, 38, 16));
    assert!(a > 250 && ca > 250, "{a} {ca}");
    assert!(cr > r + 20 && cb + 20 < b, "plain {r}/{b}, classic {cr}/{cb}");
    // its middle and past it, the same
    for x in [32, 60] {
        assert_eq!(pixel(&classic, 64, x, 16), pixel(&plain, 64, x, 16), "at {x}");
    }
}

#[test]
fn a_wet_classic_normal_combine_adds_the_paint_as_laid_and_the_second_s_share() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // over red, a soft wet first that lays the red it picks up, the stroke blue, inside a wide
    // second by Normal, plain or as the classic combine has it: the classic one adds up the paint
    // as laid, by how much was, and the blue, by the second's share; where the second is whole
    // that is the plain one's mix, where it is partial the blue counts for more
    let laid = |classic: bool, second_alpha: f32| {
        let mut doc = Document::new(64, 32);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0));
        canvas.add_stamps(&(0..32).map(|y| dot(Vec2::new(32.0, y as f32), 48.0)).collect::<Vec<_>>());
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let first = StrokeStyle {
            hardness: 0.1,
            wet_pull: Some(0.5),
            dilution: 1.0,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 1.0], 1.0)
        };
        let second = procraft_gpu::SecondStroke {
            style: StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 1.0], 1.0),
            mode: 0,
            threshold: -1.0,
            classic,
        };
        canvas.begin_dual_stroke(doc.current(), first, second);
        canvas.add_second_stamps(&[Stamp::round(Vec2::new(32.0, 16.0), 30.0, second_alpha)]);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 16.0), 12.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        pixel(&layer, 64, 38, 16)
    };
    let (plain, classic) = (laid(false, 1.0), laid(true, 1.0));
    assert!(plain.iter().zip(classic).all(|(p, c)| p.abs_diff(c) <= 1), "{plain:?} {classic:?}");
    let (plain, classic) = (laid(false, 0.5), laid(true, 0.5));
    assert!(classic[2] > plain[2] + 4 && classic[0] + 4 < plain[0], "{plain:?} {classic:?}");
}

#[test]
fn a_glaze_shows_its_wet_paint_only_as_far_as_its_own_build_up() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // twenty half-strong wet stamps over one spot, a frame apart, each laying fresh black paint:
    // built up, the spot goes all but solid; the Light Glaze shows no more than its strongest
    // stamp, the Uniform Glaze no more than its transfer
    let spot = |rendering: Rendering, alpha: f32, transfer: f32| {
        let mut doc = Document::new(64, 32);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let wet = StrokeStyle {
            wet_pull: Some(0.0),
            load: 1.0,
            grade: 1.0,
            rendering,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), wet);
        canvas.add_stamps(
            &(0..20)
                .map(|i| Stamp {
                    time_ms: f64::from(i) * 20.0,
                    transfer,
                    ..Stamp::round(Vec2::new(32.0, 16.0), 10.0, alpha)
                })
                .collect::<Vec<_>>(),
        );
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        pixel(&layer, 64, 32, 16)[3]
    };
    let built = spot(Rendering::BuildUp, 0.5, 1.0);
    assert!(built > 245, "{built}");
    let strongest = spot(Rendering::Strongest, 0.5, 1.0);
    assert!((120..=136).contains(&strongest), "{strongest}");
    let capped = spot(Rendering::Capped, 1.0, 0.4);
    assert!((94..=110).contains(&capped), "{capped}");
}

#[test]
fn modulated_wet_paint_lays_a_pixel_once() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a long wet stroke whose charge runs out: building up, its later stamps keep laying the
    // paint they drag along over pixels already painted; building up by what is left (the
    // modulated mode), a pixel takes paint only from the first stamps to reach it, so the stroke
    // falls away towards its fresh paint
    let late = |rendering: Rendering| {
        let mut doc = Document::new(400, 32);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let wet = StrokeStyle {
            wet_pull: Some(0.8),
            dilution: 0.8,
            load: 0.45,
            grade: 1.0,
            rendering,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), wet);
        canvas.add_stamps(
            &(0..760)
                .map(|i| Stamp {
                    time_ms: f64::from(i),
                    distance: i as f32 * 0.5,
                    ..Stamp::round(Vec2::new(10.0 + i as f32 * 0.5, 16.0), 10.0, 1.0)
                })
                .collect::<Vec<_>>(),
        );
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (pixel(&layer, 400, 20, 16)[3], pixel(&layer, 400, 350, 16)[3])
    };
    let (built, kept) = (late(Rendering::BuildUp), late(Rendering::Gradual));
    assert!(built.0 > 100 && kept.0 > 100, "{built:?} {kept:?}");
    assert!(u16::from(kept.1) + 20 < u16::from(built.1), "{built:?} {kept:?}");
}

#[test]
fn the_wet_mix_blur_softens_what_a_smudge_lays_down() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // black on the left of x = 32, clear on the right; one smudge stamp over the edge lays back
    // what it picked up: the edge as sharp as it was, or blurred as far as the blur says
    let smudged = |blur: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.0; 3], 1.0));
        canvas.add_stamps(&(0..64).map(|y| dot(Vec2::new(-8.0, y as f32), 40.0)).collect::<Vec<_>>());
        canvas.end_stroke();
        let smudge = StrokeStyle { blur, ..StrokeStyle::new(StrokeTool::Smudge, [0.0; 3], 1.0) };
        canvas.begin_stroke(doc.current(), smudge);
        canvas.add_stamps(&[dot(Vec2::new(32.0, 32.0), 16.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (pixel(&layer, 64, 28, 32)[3], pixel(&layer, 64, 36, 32)[3])
    };
    let (inside, outside) = smudged(0.0);
    assert!(inside >= 250 && outside <= 5, "unblurred: {inside} {outside}");
    // a little blur is under a pixel's sigma: still sharp
    let (inside, outside) = smudged(0.1);
    assert!(inside >= 245 && outside <= 10, "a little: {inside} {outside}");
    // the whole blur spreads the edge across the stamp
    let (inside, outside) = smudged(1.0);
    assert!(inside < 230 && outside > 25, "blurred: {inside} {outside}");
}

#[test]
fn a_smudge_that_pulls_nothing_still_blurs_in_place_as_its_brush_says() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // black on the left of x = 64, clear on the right, and a smudge drawn down the edge: with no
    // smudge pull it drags nothing, and softens the edge as far as the brush's blur says
    let edge = |pull: f32, blur: f32, dilution: f32| {
        let mut brush = Brush::round_pen();
        for (key, value) in [("smudge_pull", pull), ("wet_blur", blur), ("wet_dilution", dilution)] {
            brush.set_setting(key, value);
        }
        let mut doc = Document::new(128, 128);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.0; 3], 1.0));
        canvas.add_stamps(&(0..128).map(|y| dot(Vec2::new(0.0, y as f32), 64.0)).collect::<Vec<_>>());
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let before = canvas.read_layer(&gpu, doc.current()).unwrap();
        canvas.begin_stroke(doc.current(), StrokeStyle::for_brush(&brush, StrokeTool::Smudge, [0.0; 3], 1.0, false));
        canvas.add_stamps(&(0..24).map(|i| dot(Vec2::new(64.0, 30.0 + i as f32 * 3.0), 24.0)).collect::<Vec<_>>());
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let after = canvas.read_layer(&gpu, doc.current()).unwrap();
        // how many pixels across the edge are neither paint nor clear
        let soft = (40..88).filter(|&x| (13..=242).contains(&pixel(&after, 128, x, 64)[3])).count();
        (before, after, soft)
    };
    let most = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
    // neither pull nor blur: nothing to do
    let (before, after, sharp) = edge(0.0, 0.0, 0.0);
    assert!(most(&before, &after) <= 1 && sharp <= 2, "{} {sharp}", most(&before, &after));
    // no pull, blurred by half and whole: softer and softer
    let (_, half, half_soft) = edge(0.0, 0.5, 0.0);
    let (_, _, whole_soft) = edge(0.0, 1.0, 0.0);
    println!("pixels softened across the edge: {sharp} unblurred, {half_soft} at 50%, {whole_soft} at 100%");
    assert!(half_soft >= sharp + 8 && whole_soft > half_soft, "{sharp} {half_soft} {whole_soft}");
    // the dilution is the painting's: a smudge is the same with it
    let (_, diluted, _) = edge(0.0, 0.5, 0.5);
    assert_eq!(most(&half, &diluted), 0);
}

#[test]
fn a_stamp_picking_up_behind_it_moves_what_lay_under_the_last() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // red on the left of x = 32, clear on the right; a smudge whose first stamp (laying nothing)
    // lies at one place and whose next lies at another, each picking up behind it
    let moved_from = |pick: PickUp, from: f32, to: f32| {
        let mut doc = Document::new(96, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0));
        canvas.add_stamps(&(0..64).map(|y| dot(Vec2::new(-8.0, y as f32), 40.0)).collect::<Vec<_>>());
        canvas.end_stroke();
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Smudge, [0.0, 0.0, 1.0], 1.0));
        let first = Stamp { alpha: 0.0, pick_up: Some(pick), ..dot(Vec2::new(from, 32.0), 8.0) };
        let next = Stamp { pick_up: Some(pick), ..dot(Vec2::new(to, 32.0), 8.0) };
        canvas.add_stamps(&[first, next]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (pixel(&layer, 96, to as u32, 32), pixel(&layer, 96, from as u32, 32))
    };
    // from the red into the clear
    let moved = |pick: PickUp| moved_from(pick, 16.0, 60.0);
    let clear = PickUp::default();
    // smeared: the red laid where it was clear, and where the first lay left as it was
    let (smeared, first) = moved(PickUp { over: false, ..clear });
    assert!(smeared[0] > 240 && smeared[2] < 16 && smeared[3] > 240, "{smeared:?}");
    assert!(first[0] > 240 && first[3] > 240, "{first:?}");
    // half the stroke's colour (blue) mixed in
    let (mixed, _) = moved(PickUp { paint_share: 0.5, ..clear });
    assert!(mixed[0].abs_diff(128) <= 12 && mixed[2].abs_diff(128) <= 12 && mixed[3] > 240, "{mixed:?}");
    // clear paint (an erasing brush's) mixed in: half the red taken away
    let (thinned, _) = moved(PickUp { paint_share: 0.5, clear: true, ..clear });
    assert!(thinned[3].abs_diff(128) <= 12 && thinned[2] < 16 && thinned[0] > 100, "{thinned:?}");
    // its own colour (green) a quarter opaque, laid in place over the red: the red thinned to a
    // quarter, green
    let own = PickUp { paint_share: 1.0, paint: Some([0.0, 1.0, 0.0]), thin: 0.75, here: true, ..clear };
    let (thin, _) = moved_from(own, 60.0, 16.0);
    assert!(thin[3].abs_diff(64) <= 12 && thin[1].abs_diff(thin[3]) <= 4 && thin[0] < 16, "{thin:?}");
    // the clear smeared into the red: in its place it clears it, laid over it the red stays
    let (cleared, _) = moved_from(clear, 60.0, 16.0);
    assert!(cleared[3] < 16, "{cleared:?}");
    let (kept, _) = moved_from(PickUp { over: true, ..clear }, 60.0, 16.0);
    assert!(kept[0] > 240 && kept[3] > 240, "{kept:?}");
    // dulled to one colour, then a quarter of its own colour (green) mixed in
    let (dulled, _) =
        moved(PickUp { paint_share: 0.25, paint: Some([0.0, 1.0, 0.0]), dull: Some((1.0, true)), ..clear });
    assert!(dulled[0].abs_diff(191) <= 12 && dulled[1].abs_diff(64) <= 12 && dulled[3] > 240, "{dulled:?}");
    // picking up where it lies: made one colour, the colour under its middle, wherever the last lay
    let here = PickUp { dull: Some((0.0, false)), here: true, ..clear };
    let (red, _) = moved_from(here, 60.0, 20.0);
    assert!(red[0] > 240 && red[3] > 240, "{red:?}");
    let (none, _) = moved_from(here, 20.0, 60.0);
    assert!(none[3] < 16, "{none:?}");
}

#[test]
fn a_stamp_picks_up_from_elsewhere_through_a_warp_or_blurred() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // red on the left of x = 32, clear on the right; one stamp picking up its own way
    let laid = |pick: PickUp, at: f32| {
        let mut doc = Document::new(96, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0));
        canvas.add_stamps(&(0..64).map(|y| dot(Vec2::new(-8.0, y as f32), 40.0)).collect::<Vec<_>>());
        canvas.end_stroke();
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Smudge, [0.0, 0.0, 1.0], 1.0));
        canvas.add_stamps(&[Stamp { pick_up: Some(pick), ..dot(Vec2::new(at, 32.0), 8.0) }]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.read_layer(&gpu, doc.current()).unwrap()
    };
    // a clone: the red 44 pixels to its left laid where it lies, over what is there
    let clone = PickUp { from: Some([-44.0, 0.0]), over: true, before: true, ..PickUp::default() };
    let cloned = pixel(&laid(clone, 60.0), 96, 60, 32);
    assert!(cloned[0] > 240 && cloned[2] < 16 && cloned[3] > 240, "{cloned:?}");
    // where the red's edge is along the middle row
    let edge = |layer: &[u8]| (20..48).find(|&x| pixel(layer, 96, x, 32)[3] < 128).unwrap_or(0);
    let here = PickUp { here: true, ..PickUp::default() };
    let plain = edge(&laid(here, 32.0));
    assert!((31..=33).contains(&plain), "{plain}");
    // shifted: what lies to the left taken at the middle, the edge moved right
    let shift = Warp { kind: WarpKind::Shift, amount: 1.0, shift: [6.0, 0.0], nearest: false };
    let moved = edge(&laid(PickUp { warp: Some(shift), ..here }, 32.0));
    assert!(moved >= plain + 2, "{plain} {moved}");
    // grown: the middle drawn from nearer it, the edge pushed out from the middle at 36
    let grow = Warp { kind: WarpKind::Scale, amount: 2.0, shift: [0.0; 2], nearest: false };
    let grown = edge(&laid(PickUp { warp: Some(grow), ..here }, 36.0));
    assert!(grown < plain, "{plain} {grown}");
    // blurred: the edge under it softened
    let blurred = laid(PickUp { blur: 0.5, ..here }, 32.0);
    let (inside, outside) = (pixel(&blurred, 96, 29, 32)[3], pixel(&blurred, 96, 35, 32)[3]);
    assert!(inside < 245 && outside > 10, "{inside} {outside}");
}

#[test]
fn a_smudge_from_the_image_picks_up_the_layers_under_its_own() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // red on the left of the layer below; a smudge on an empty layer over it, its first stamp in
    // the red, its next in the clear, picking up behind it
    let laid = |from_image: bool| {
        let mut doc = Document::new(96, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let below = doc.current();
        canvas.begin_stroke(below, StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0));
        canvas.add_stamps(&(0..64).map(|y| dot(Vec2::new(-8.0, y as f32), 40.0)).collect::<Vec<_>>());
        canvas.end_stroke();
        let top = doc.add_layer();
        canvas.render(&gpu, &mut doc, None);
        let pick = PickUp::default();
        let mut style = StrokeStyle::new(StrokeTool::Smudge, [0.0, 0.0, 1.0], 1.0);
        style.from_image = from_image;
        canvas.begin_stroke(top, style);
        let first = Stamp { alpha: 0.0, pick_up: Some(pick), ..dot(Vec2::new(16.0, 32.0), 8.0) };
        let next = Stamp { pick_up: Some(pick), ..dot(Vec2::new(60.0, 32.0), 8.0) };
        canvas.add_stamps(&[first, next]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        pixel(&canvas.read_layer(&gpu, top).unwrap(), 96, 60, 32)
    };
    // from its own layer: nothing there to move
    let own = laid(false);
    assert!(own[3] < 16, "{own:?}");
    // from the image: the red below moved onto its layer
    let image = laid(true);
    assert!(image[0] > 240 && image[2] < 16 && image[3] > 240, "{image:?}");
}

#[test]
fn a_smudge_carries_fine_detail_without_blurring_it() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a thin line down the middle; what a smudge carries is a pixel a cell, moving a whole pixel
    // at a time, so nothing it picks up and lays back down is resampled on the way
    let mut doc = Document::new(128, 128);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.0; 3], 1.0));
    canvas.add_stamps(&(0..128).map(|y| dot(Vec2::new(64.0, y as f32), 1.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let id = doc.current();
    let line = |canvas: &Canvas| {
        let layer = canvas.read_layer(&gpu, id).unwrap();
        (60..68).map(|x| pixel(&layer, 128, x, 64)[3]).collect::<Vec<_>>()
    };
    let lost = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
    let before = line(&canvas);
    // a big stamp held over it, twice (the second lays back what the first picked up)
    canvas.begin_stroke(id, StrokeStyle::new(StrokeTool::Smudge, [0.0; 3], 1.0));
    canvas.add_stamps(&[dot(Vec2::new(64.0, 64.0), 48.0), dot(Vec2::new(64.0, 64.0), 48.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let held = line(&canvas);
    assert!(lost(&before, &held) <= 2, "{before:?} {held:?}");
    canvas.undo();
    // a stroke along the line, its stamps anywhere between pixels: the line stays as sharp
    canvas.begin_stroke(id, StrokeStyle::new(StrokeTool::Smudge, [0.0; 3], 1.0));
    canvas.add_stamps(&(0..120).map(|i| dot(Vec2::new(64.3, 20.0 + i as f32 * 0.73), 12.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let along = line(&canvas);
    assert!(lost(&before, &along) <= 4, "{before:?} {along:?}");
}

#[test]
fn a_smudge_wider_than_what_it_carries_still_drags_colour() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // red on the left, blue on the right; a stamp wider than the carried grid (more than a pixel
    // a cell) dragged from the red into the blue takes red along
    let mut doc = Document::new(512, 128);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    for (rgb, x) in [([1.0, 0.0, 0.0], 128.0), ([0.0, 0.0, 1.0], 384.0)] {
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, rgb, 1.0));
        canvas.add_stamps(&(0..128).map(|y| dot(Vec2::new(x, y as f32), 128.0)).collect::<Vec<_>>());
        canvas.end_stroke();
    }
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Smudge, [0.0; 3], 1.0));
    canvas.add_stamps(&(0..40).map(|i| dot(Vec2::new(200.0 + i as f32 * 2.0, 64.0), 150.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    let dragged = pixel(&layer, 512, 290, 64);
    assert!(dragged[0] > 60, "red carried into the blue: {dragged:?}");
}

/// The smudge's diameter in the tests of how far it drags colour.
const SMUDGE_D: f32 = 32.0;

/// A hard round smudge `SMUDGE_D` pixels across, stamped every 2.5% of it at `speed` diameters a
/// second with smudge pull `pull`, from a diameter inside an orange band out across its edge to
/// eight diameters past it, the stamps given `at_once` at a time (a render after each). Returns the
/// layer before and after, and the edge's row (alpha only) from the edge on.
fn smudged_out_of_a_band(gpu: &Gpu, pull: f32, speed: f32, at_once: usize) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let d = SMUDGE_D;
    let edge = 2.0 * d;
    let (width, height) = ((edge + 10.0 * d) as u32, (3.0 * d) as u32);
    let mut doc = Document::new(width, height);
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [1.0, 0.54, 0.28], 1.0));
    canvas.add_stamps(&(0..height).map(|y| dot(Vec2::new(edge - 2.0 * d, y as f32), 2.0 * d)).collect::<Vec<_>>());
    canvas.end_stroke();
    canvas.render(gpu, &mut doc, None);
    let before = canvas.read_layer(gpu, doc.current()).unwrap();
    canvas.begin_stroke(doc.current(), StrokeStyle { pull, ..StrokeStyle::new(StrokeTool::Smudge, [0.0; 3], 1.0) });
    let step = 0.025 * d;
    let y = height as f32 / 2.0;
    let stamps: Vec<Stamp> = (0..=(9.0 * d / step) as usize)
        .map(|i| {
            let along = i as f32 * step;
            Stamp {
                time_ms: f64::from(along / (speed * d)) * 1000.0,
                distance: along,
                ..dot(Vec2::new(edge - d + along, y), d / 2.0)
            }
        })
        .collect();
    for some in stamps.chunks(at_once) {
        canvas.add_stamps(some);
        canvas.render(gpu, &mut doc, None);
    }
    canvas.end_stroke();
    canvas.render(gpu, &mut doc, None);
    let after = canvas.read_layer(gpu, doc.current()).unwrap();
    let row = (edge as u32..width).map(|x| pixel(&after, width, x, y as u32)[3]).collect();
    (before, after, row)
}

/// How far along `row` (pixels from the edge) the colour first falls under `share`, in diameters.
fn reach(row: &[u8], share: f32) -> f32 {
    row.iter().position(|&a| f32::from(a) < share * 255.0).unwrap_or(row.len()) as f32 / SMUDGE_D
}

#[test]
fn the_smudge_pull_sets_how_far_a_smudge_drags_colour() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // no pull: each stamp picks up what is under it and lays it back where it was
    let (before, after, _) = smudged_out_of_a_band(&gpu, 0.0, 15.0, usize::MAX);
    let moved = before.iter().zip(&after).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
    assert!(moved <= 1, "no pull moved paint by {moved}");
    // more pull, farther
    let reaches: Vec<(f32, f32)> = [0.25, 0.5, 0.75, 1.0]
        .iter()
        .map(|&pull| {
            let (_, _, row) = smudged_out_of_a_band(&gpu, pull, 15.0, usize::MAX);
            (reach(&row, 0.9), reach(&row, 0.5))
        })
        .collect();
    assert!(reaches.windows(2).all(|w| w[0].1 < w[1].1), "{reaches:?}");
    // a new brush's pull (its default) keeps the colour whole for two to three diameters past
    // the edge, and half of it for four and a half to almost six
    let (whole, half) = reaches[2];
    assert!((2.0..3.0).contains(&whole) && (4.5..5.75).contains(&half), "{whole} {half}");
    // all the pull: the colour goes all the way to the stroke's end
    assert!(reaches[3].0 > 8.0, "{reaches:?}");
}

#[test]
fn a_slower_smudge_drags_colour_farther() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // the stamps of a display frame pick up from the layer as the frame before left it: the
    // fewer of them a frame (the slower the stroke), the more of what the brush just laid each
    // picks up again
    let whole = |speed: f32| reach(&smudged_out_of_a_band(&gpu, 0.75, speed, usize::MAX).2, 0.9);
    let (slow, fast) = (whole(5.0), whole(15.0));
    assert!(slow > fast + 2.0, "{slow} {fast}");
}

#[test]
fn a_smudge_laid_a_render_at_a_time_is_the_smudge_laid_whole() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a display frame's stamps coming over several renders still pick up from the layer as the
    // frame before left it
    let (_, whole, _) = smudged_out_of_a_band(&gpu, 0.75, 15.0, usize::MAX);
    let (_, piece_by_piece, _) = smudged_out_of_a_band(&gpu, 0.75, 15.0, 3);
    assert!(whole == piece_by_piece, "the smudge came out differently laid a render at a time");
}

#[test]
fn a_wet_stroke_redrawn_whole_is_laid_once() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // faint stamps along a line, drawn live and then redrawn whole (as a stroke's end does), or
    // only drawn whole: the same paint either way, the faint stamps adding up as they should
    let stamps: Vec<Stamp> = (0..200).map(|i| Stamp::round(Vec2::new(4.0 + i as f32 * 0.3, 32.0), 6.0, 0.01)).collect();
    let paint = |live: bool| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let wet = StrokeStyle { wet_pull: Some(0.0), ..StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0) };
        canvas.begin_stroke(doc.current(), wet);
        if live {
            canvas.add_stamps(&stamps);
        }
        canvas.replace_stamps(&stamps);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        pixel(&canvas.read_layer(&gpu, doc.current()).unwrap(), 64, 32, 32)[3]
    };
    let (once, redrawn) = (paint(false), paint(true));
    assert!(once.abs_diff(redrawn) <= 2, "{once} {redrawn}");
    // about 40 stamps over the middle at 1% each
    let expected = 255.0 * (1.0 - 0.99f32.powf(12.0 * 1.0 / 0.3));
    assert!((f32::from(once) - expected).abs() < 8.0, "{once} {expected}");
}

/// A stroke redrawn from scratch more than once before a render (a shape dragged about faster
/// than frames come) is laid as its last drawing alone: the pixels that drawn once makes, and
/// none of the work of those before it.
#[test]
fn a_stroke_redrawn_twice_before_a_render_lays_only_the_last() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let line = |y: f32| -> Vec<Stamp> {
        (0..40)
            .map(|i| Stamp {
                time_ms: f64::from(i) * 4.0,
                distance: i as f32,
                ..Stamp::round(Vec2::new(12.0 + i as f32, y), 5.0, 0.5)
            })
            .collect()
    };
    let (first, last) = (line(20.0), line(44.0));
    let blue = StrokeStyle::new(StrokeTool::Paint, [0.2, 0.4, 0.8], 1.0);
    // built up in the stroke texture, and wet paint laid in place
    for style in [blue, StrokeStyle { wet_pull: Some(0.85), dilution: 0.5, load: 0.1, ..blue }] {
        let laid = |drawings: &[&[Stamp]]| {
            let mut doc = Document::new(64, 64);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            canvas.render(&gpu, &mut doc, None);
            // a piece sent for each stamp: the pieces count the stamps laid
            canvas.set_work_at_once(1);
            canvas.begin_stroke(doc.current(), style);
            for stamps in drawings {
                canvas.replace_stamps(stamps);
            }
            let sent = canvas.pieces_sent();
            canvas.render(&gpu, &mut doc, None);
            let pieces = canvas.pieces_sent() - sent;
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            (canvas.read_layer(&gpu, doc.current()).unwrap(), pieces)
        };
        let (once, once_pieces) = laid(&[&last]);
        let (twice, twice_pieces) = laid(&[&first, &last]);
        let wet = style.in_place();
        assert!(once == twice, "wet {wet}: laid twice, it came out differently");
        assert_eq!(twice_pieces, once_pieces, "wet {wet}: the first drawing was laid too");
    }
}

#[test]
fn a_wet_dual_shape_drops_obsolete_redraws_and_preserves_the_final_paint() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let paint = StrokeStyle::new(StrokeTool::Paint, [0.2, 0.4, 0.8], 1.0);
    let wet = StrokeStyle { wet_pull: Some(0.85), wet_from_before: true, dilution: 0.5, load: 0.1, ..paint };
    let second = procraft_gpu::SecondStroke { style: paint, mode: 0, threshold: -1.0, classic: false };
    let line = |y: f32, radius: f32| -> Vec<Stamp> {
        (0..40)
            .map(|i| Stamp {
                time_ms: f64::from(i) * 4.0,
                distance: i as f32,
                ..Stamp::round(Vec2::new(12.0 + i as f32, y), radius, 0.5)
            })
            .collect()
    };
    let coverage: Vec<u8> = (0..64 * 64).map(|i| if i % 64 < 24 { 0 } else { 190 }).collect();
    for selection in [None, Some(coverage.as_slice())] {
        let draw = |moves: &[(f32, bool)], redraw: bool| {
            let mut doc = Document::new(64, 64);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            canvas.fill_layer(doc.current(), [164, 92, 72]);
            canvas.render_finished(&gpu, &mut doc);
            canvas.set_selection(&gpu, selection);
            canvas.set_work_at_once(1);
            canvas.set_rewinds(false, None);
            canvas.begin_dual_stroke(doc.current(), wet, second);
            for &(y, show) in moves {
                let first = line(y, 8.0);
                let second = line(y + 2.0, 5.0);
                if redraw {
                    canvas.replace_shape_stamps(&first, Some(&second));
                } else {
                    canvas.add_second_stamps(&second);
                    canvas.add_stamps(&first);
                }
                if show {
                    canvas.render_finished(&gpu, &mut doc);
                }
            }
            let sent = canvas.pieces_sent();
            canvas.render_finished(&gpu, &mut doc);
            let pieces = canvas.pieces_sent() - sent;
            canvas.end_stroke();
            canvas.render_finished(&gpu, &mut doc);
            (canvas.read_layer(&gpu, doc.current()).unwrap(), pieces)
        };
        let (pixels, pieces) = draw(&[(44.0, false)], true);
        let (ordinary, _) = draw(&[(44.0, false)], false);
        assert!(ordinary == pixels, "batching layer synthesis during a redraw should produce the same pixels");
        let (queued, queued_pieces) = draw(&[(14.0, false), (39.0, false), (44.0, false)], true);
        assert!(queued == pixels);
        assert_eq!(queued_pieces, pieces, "only the final outline should reach the GPU");
        let (restored, _) = draw(&[(39.0, true), (14.0, false), (44.0, false)], true);
        assert!(restored == pixels, "redrawing over reused tiles should produce the same pixels");
    }
}

#[test]
fn a_wet_dual_tip_crossing_a_tile_edge_leaves_the_original_stroke_intact() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let paint = StrokeStyle::new(StrokeTool::Paint, [0.2, 0.4, 0.8], 1.0);
    let wet = StrokeStyle { wet_pull: Some(0.75), dilution: 0.5, ..paint };
    let second = procraft_gpu::SecondStroke { style: paint, mode: 0, threshold: -1.0, classic: false };
    let draw = |preview: bool| {
        let mut doc = Document::new(536, 100);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.fill_layer(doc.current(), [176, 92, 57]);
        canvas.render_finished(&gpu, &mut doc);
        canvas.set_smudge_tiles(Some(256));
        canvas.begin_dual_stroke(doc.current(), wet, second);
        let stamp = |x, time_ms| Stamp { time_ms, ..Stamp::round(Vec2::new(x, 50.0), 18.0, 0.7) };
        let start = [stamp(215.0, 0.0), stamp(229.0, 20.0), stamp(248.0, 40.0)];
        canvas.add_second_stamps(&start);
        canvas.add_stamps(&start);
        canvas.render_finished(&gpu, &mut doc);
        if preview && canvas.shows_in_place_tip() {
            let before = canvas.read_layer(&gpu, doc.current()).unwrap();
            canvas.set_in_place_tip(&[stamp(260.0, 45.0)], &[stamp(292.0, 47.0)]);
            canvas.render_finished(&gpu, &mut doc);
            assert!(canvas.read_layer(&gpu, doc.current()).unwrap() != before, "the live tip should be visible");
        }
        let last = [stamp(247.0, 60.0), stamp(255.0, 80.0)];
        canvas.add_second_stamps(&last);
        canvas.add_stamps(&last);
        canvas.end_stroke();
        canvas.render_finished(&gpu, &mut doc);
        canvas.read_layer(&gpu, doc.current()).unwrap()
    };
    assert!(draw(true) == draw(false), "removing the live tip changed the committed stroke");
}

#[test]
fn resident_wet_paint_matches_windows_through_a_tip_redraw_and_undo() {
    let Some(gpu) = gpu() else { return };
    if !gpu.device.features().contains(wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES)
        || gpu.device.limits().max_storage_textures_per_shader_stage < 4
    {
        return;
    }
    let _check = NoErrors(&gpu);
    let size = (536, 160);
    let paint = StrokeStyle::new(StrokeTool::Paint, [0.15, 0.36, 0.8], 0.85);
    let wet = StrokeStyle { wet_pull: Some(0.72), dilution: 0.54, load: 0.13, ..paint };
    let second = procraft_gpu::SecondStroke { style: paint, mode: 0, threshold: -1.0, classic: false };
    let stamps = |x: f32, y: f32, start: f64| -> Vec<Stamp> {
        (0..21)
            .map(|i| Stamp {
                time_ms: start + f64::from(i) * 4.0,
                distance: i as f32 * 4.0,
                ..Stamp::round(Vec2::new(x + i as f32 * 4.0, y), 29.0, 0.57)
            })
            .collect()
    };
    let selection: Vec<_> = (0..size.0 * size.1)
        .map(|i| {
            if i % size.0 > 264 {
                172
            } else if i / size.0 > 86 {
                0
            } else {
                255
            }
        })
        .collect();
    let draw = |textures: bool, masked: bool| {
        let mut doc = Document::new(size.0, size.1);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let layer = doc.current();
        canvas.set_wet_textures(textures);
        canvas.set_smudge_tiles(Some(256));
        canvas.set_work_at_once(1 << 19);
        canvas.fill_layer(layer, [156, 92, 54]);
        canvas.render_finished(&gpu, &mut doc);
        canvas.begin_stroke(layer, style(StrokeTool::Paint, 0.7));
        canvas.add_stamps(&[dot(Vec2::new(262.0, 56.0), 30.0)]);
        canvas.end_stroke();
        canvas.render_finished(&gpu, &mut doc);
        canvas.set_selection(&gpu, masked.then_some(selection.as_slice()));

        canvas.begin_dual_stroke(layer, wet, second);
        let first = stamps(197.0, 50.0, 0.0);
        canvas.add_second_stamps(&first);
        canvas.add_stamps(&first);
        canvas.render_finished(&gpu, &mut doc);
        assert_eq!(canvas.uses_wet_textures(), textures);
        let mut captures = vec![canvas.read_layer(&gpu, layer).unwrap()];

        let tip = stamps(265.0, 77.0, 84.0);
        canvas.set_in_place_tip(&tip, &tip);
        canvas.render_finished(&gpu, &mut doc);
        captures.push(canvas.read_layer(&gpu, layer).unwrap());

        for y in [75.0, 41.0] {
            canvas.replace_shape_stamps(&stamps(218.0, y, 0.0), Some(&stamps(225.0, y + 5.0, 0.0)));
            canvas.render_finished(&gpu, &mut doc);
            captures.push(canvas.read_layer(&gpu, layer).unwrap());
        }
        canvas.end_stroke();
        canvas.render_finished(&gpu, &mut doc);
        captures.push(canvas.read_layer(&gpu, layer).unwrap());
        canvas.undo();
        canvas.render_finished(&gpu, &mut doc);
        captures.push(canvas.read_layer(&gpu, layer).unwrap());
        canvas.redo();
        canvas.render_finished(&gpu, &mut doc);
        captures.push(canvas.read_layer(&gpu, layer).unwrap());
        captures
    };
    for masked in [false, true] {
        for (frame, (resident, window)) in draw(true, masked).into_iter().zip(draw(false, masked)).enumerate() {
            assert!(resident == window, "paint differed at frame {frame}, selection {masked}");
        }
    }
}

#[test]
fn wet_paint_region_grows_on_a_large_canvas_and_can_return_to_windows() {
    let Some(gpu) = gpu() else { return };
    if !gpu.device.features().contains(wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES)
        || gpu.device.limits().max_storage_textures_per_shader_stage < 4
    {
        return;
    }
    let _check = NoErrors(&gpu);
    let draw = |resident| {
        let mut doc = Document::new(4704, 1264);
        let layer = doc.current();
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.set_wet_textures(resident);
        canvas.set_smudge_tiles(Some(256));
        canvas.fill_layer(layer, [126, 91, 56]);
        canvas.render_finished(&gpu, &mut doc);
        let paint = StrokeStyle::new(StrokeTool::Paint, [0.12, 0.4, 0.8], 0.7);
        let wet = StrokeStyle { wet_pull: Some(0.72), dilution: 0.54, load: 0.13, ..paint };
        let tip = procraft_gpu::SecondStroke { style: paint, mode: 0, threshold: -1.0, classic: false };
        canvas.begin_dual_stroke(layer, wet, tip);
        for (phase, (x, y)) in [(4590.0, 1150.0), (2550.0, 860.0), (60.0, 70.0)].into_iter().enumerate() {
            let stamps: Vec<_> = (0..9)
                .map(|i| Stamp {
                    time_ms: phase as f64 * 64.0 + f64::from(i) * 5.0,
                    distance: i as f32 * 4.0,
                    ..Stamp::round(Vec2::new(x + i as f32 * 4.0, y), 21.0, 0.68)
                })
                .collect();
            canvas.add_second_stamps(&stamps);
            canvas.add_stamps(&stamps);
            canvas.render_finished(&gpu, &mut doc);
            assert_eq!(canvas.uses_wet_textures(), resident && phase < 2, "phase {phase}");
        }
        canvas.end_stroke();
        canvas.render_finished(&gpu, &mut doc);
        let image = canvas.read_layer(&gpu, layer).unwrap();
        canvas.undo();
        canvas.render_finished(&gpu, &mut doc);
        assert!(canvas.read_layer(&gpu, layer).unwrap().as_chunks::<4>().0.iter().all(|p| *p == [126, 91, 56, 255]));
        image
    };
    assert!(draw(true) == draw(false), "moving into and out of the resident region changed the painted layer");
}

/// A stroke redrawn whole as it ends, its stamps laid so far still at its start, lays only those
/// after them (a long stroke of wet paint took a tenth of a second at the lift), and comes out as
/// laid whole; with one of them changed (an end taper reaching back), it is laid whole again.
#[test]
fn a_stroke_ended_as_it_was_laid_lays_only_its_end() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let stamps = |n: usize| -> Vec<Stamp> {
        (0..n)
            .map(|i| Stamp {
                time_ms: i as f64 * 3.0,
                ..Stamp::round(Vec2::new(20.0 + i as f32 * 0.6, 40.0 + (i as f32 * 0.2).sin() * 20.0), 9.0, 0.4)
            })
            .collect()
    };
    let wet = StrokeStyle {
        wet_pull: Some(0.85),
        dilution: 0.5,
        load: 0.1,
        ..StrokeStyle::new(StrokeTool::Paint, [0.9, 0.2, 0.1], 1.0)
    };
    let styles = [("paint", StrokeStyle::new(StrokeTool::Paint, [0.1, 0.4, 0.9], 0.7)), ("wet paint", wet)];
    for (name, stroke) in styles {
        // drawn as it comes over a few renders, then ended with `last`; or laid whole at once
        let laid = |last: Option<&[Stamp]>| {
            let mut doc = Document::new(128, 96);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            canvas.set_work_at_once(1);
            canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.5, 0.6, 0.2], 1.0));
            canvas.add_stamps(&(0..96).map(|y| dot(Vec2::new(64.0, y as f32), 18.0)).collect::<Vec<_>>());
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            canvas.begin_stroke(doc.current(), stroke);
            let all = stamps(140);
            match last {
                Some(last) => {
                    for piece in all.get(..100).unwrap_or_default().chunks(25) {
                        canvas.add_stamps(piece);
                        canvas.render(&gpu, &mut doc, None);
                    }
                    let before = canvas.pieces_sent();
                    canvas.replace_stamps(last);
                    canvas.end_stroke();
                    canvas.render(&gpu, &mut doc, None);
                    (canvas.read_layer(&gpu, doc.current()).unwrap(), canvas.pieces_sent() - before)
                }
                None => {
                    canvas.add_stamps(&all);
                    canvas.end_stroke();
                    canvas.render(&gpu, &mut doc, None);
                    (canvas.read_layer(&gpu, doc.current()).unwrap(), 0)
                }
            }
        };
        let (whole, _) = laid(None);
        let (ended, sent) = laid(Some(&stamps(140)));
        assert!(ended == whole, "{name}: ended differently from laid whole");
        assert!(sent < 100, "{name}: {sent} pieces for the 40 stamps at the end");
        // the first stamp fainter at the end: all of it again, and as it ends
        let mut changed = stamps(140);
        if let Some(first) = changed.first_mut() {
            first.alpha = 0.1;
        }
        let (ended, sent) = laid(Some(&changed));
        assert!(sent > 100, "{name}: {sent} pieces, not the whole stroke again");
        let (before, _) = laid(None);
        assert!(ended != before, "{name}: the changed stamp shows");
    }
}

#[test]
fn wet_paint_thins_as_its_charge_runs_out() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // all water, loaded at a half: along an empty layer the paint goes on thinner as it goes
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let wet = StrokeStyle {
        wet_pull: Some(0.75),
        dilution: 1.0,
        load: 0.5,
        ..StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0)
    };
    canvas.begin_stroke(doc.current(), wet);
    canvas.add_stamps(
        &(0..140).map(|i| Stamp::round(Vec2::new(4.0 + i as f32 * 0.4, 32.0), 4.0, 0.1)).collect::<Vec<_>>(),
    );
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    let (start, end) = (pixel(&layer, 64, 10, 32), pixel(&layer, 64, 54, 32));
    assert!(end[3] > 0 && end[3] + 20 < start[3], "{start:?} {end:?}");
}

#[test]
fn wet_attack_puts_more_paint_over_what_is_there() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let glaze = |attack: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.5, 0.5, 0.5], 1.0));
        canvas.add_stamps(&(0..64).map(|y| dot(Vec2::new(32.0, y as f32), 8.0)).collect::<Vec<_>>());
        canvas.end_stroke();
        // all water, so the paint goes on only as far as the attack puts it
        let wet = StrokeStyle {
            wet_pull: Some(0.85),
            dilution: 1.0,
            attack,
            ..StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), wet);
        canvas.add_stamps(
            &(0..60).map(|i| Stamp::round(Vec2::new(10.0 + i as f32 * 0.7, 32.0), 4.0, 0.5)).collect::<Vec<_>>(),
        );
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        pixel(&canvas.read_layer(&gpu, doc.current()).unwrap(), 64, 32, 32)[0]
    };
    let soft = glaze(0.0);
    let hard = glaze(1.0);
    // nearly the paint, a little of the grey under it picked up on the way
    assert!(hard > soft, "attack {hard} vs none {soft}");
    assert!(hard >= 235, "attack {hard} vs none {soft}");
}

#[test]
fn wet_paint_runs_out_with_the_path_not_with_how_far_jitter_threw_its_stamps() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // the same path, its stamps kept on it or thrown from side to side
    let far_end = |thrown: f32| {
        let mut doc = Document::new(256, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let wet = StrokeStyle {
            wet_pull: Some(0.9),
            dilution: 0.8,
            load: 0.5,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), wet);
        let stamps: Vec<Stamp> = (0..400)
            .map(|i| {
                let y = 32.0 + if i % 2 == 0 { thrown } else { -thrown };
                Stamp {
                    time_ms: f64::from(i),
                    distance: i as f32 * 0.5,
                    ..Stamp::round(Vec2::new(20.0 + i as f32 * 0.5, y), 16.0, 1.0)
                }
            })
            .collect();
        canvas.add_stamps(&stamps);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        pixel(&layer, 256, 210, 32)[3]
    };
    let (kept, thrown) = (far_end(0.0), far_end(8.0));
    assert!(kept.abs_diff(thrown) < 10, "{kept} {thrown}");
}

/// Stripes four texels wide over an image 1024 a side, and a brush with the same at the size of
/// the brush images, where four pixels are one texel.
fn striped_shape() -> (Vec<u8>, Brush) {
    let side = 1024usize;
    let stripes = (0..side * side).map(|i| if (i % side / 4).is_multiple_of(2) { 255 } else { 0 }).collect();
    let small = (0..TEXTURE_SIZE * TEXTURE_SIZE).map(|i| if i.is_multiple_of(2) { 255 } else { 0 }).collect();
    let shape = Shape { source: Source::new(small), ..Shape::default() };
    (stripes, Brush { shape, ..Brush::round_pen() })
}

/// How many of a row's pixels are neither paint nor bare: a magnified shape's blur.
fn in_between(values: impl Iterator<Item = u8>) -> usize {
    values.filter(|a| (40..215).contains(a)).count()
}

#[test]
fn a_shape_at_its_own_size_stays_sharp_where_the_brush_images_would_be_magnified() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (stripes, brush) = striped_shape();
    let row = |wet_pull: Option<f32>, own: bool| {
        let mut doc = Document::new(1100, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut style = StrokeStyle { wet_pull, ..style(StrokeTool::Paint, 1.0) };
        canvas.use_sources(&gpu, &mut style, &brush);
        if own {
            canvas.use_full_shape(&gpu, &mut style, 7, 1024, &stripes);
        }
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(550.0, 32.0), 512.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        in_between((200..900).map(|x| pixel(&layer, 1100, x, 32)[3]))
    };
    // laid by the stamp pipeline, and wet
    for wet_pull in [None, Some(0.5)] {
        let (sharp, magnified) = (row(wet_pull, true), row(wet_pull, false));
        assert!(magnified > 300 && sharp * 3 < magnified, "{wet_pull:?}: {sharp} {magnified}");
    }
}

/// Strands of fur over an image `SIDE` square: lines `STRAND_WIDTH` texels wide, `STRAND_GAP` apart
/// across, leaning `STRAND_LEAN` across for each texel down (a little off upright).
const SIDE: usize = 1024;
const STRAND_WIDTH: f32 = 3.0;
const STRAND_GAP: f32 = 64.0;
const STRAND_LEAN: f32 = 0.36;

fn fur_strands() -> Vec<u8> {
    (0..SIDE * SIDE)
        .map(|i| {
            let (x, y) = ((i % SIDE) as f32 + 0.5, (i / SIDE) as f32 + 0.5);
            if (x - y * STRAND_LEAN).rem_euclid(STRAND_GAP) < STRAND_WIDTH { 255 } else { 0 }
        })
        .collect()
}

/// One stamp of [`fur_strands`] at `center`, `radius` across and squashed to `roundness`, turned
/// `angle`, laid by the stamp pipeline or as wet paint: the layer's coverage, 0..255.
fn fur_stamp(gpu: &Gpu, side: u32, stamp: Stamp, wet: bool, filtering: u32) -> Vec<u8> {
    let mut doc = Document::new(side, side);
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    let (stamp_sharp, cap) = match filtering {
        0 => (true, 5.0),
        1 => (false, 4.0),
        _ => (false, 5.0),
    };
    let mut style = StrokeStyle {
        shape_sharp: stamp_sharp,
        shape_lod_cap: cap,
        wet_pull: wet.then_some(0.5),
        dilution: 0.0,
        load: 1.0,
        ..style(StrokeTool::Paint, 1.0)
    };
    canvas.use_full_shape(gpu, &mut style, 7, SIDE as u32, &fur_strands());
    canvas.begin_stroke(doc.current(), style);
    canvas.add_stamps(&[stamp]);
    canvas.end_stroke();
    canvas.render(gpu, &mut doc, None);
    canvas.read_layer(gpu, doc.current()).unwrap().as_chunks::<4>().0.iter().map(|p| p[3]).collect()
}

/// What a strand of a [`fur_stamp`] shows along it, at the pixels it passes through (half a pixel's
/// steps, the stamp's edges left out): how many dashes it breaks into (runs of pixels with more than
/// a quarter of the strand's mean paint), how blotchy it is (the paint's spread over its mean) and
/// its mean paint (0..255).
#[derive(Clone, Copy, Default)]
struct Along {
    dashes: f32,
    blotchy: f32,
    paint: f32,
}

/// [`Along`] for the GPU's `coverage` of a [`fur_stamp`] (canvas `side` square), and for the stamp
/// worked out exactly (each pixel's share of strands, 16 × 16 points a pixel), each the strands'
/// mean; and how many strands, those wholly inside the stamp.
fn strands_along(coverage: &[u8], side: u32, stamp: &Stamp) -> (Along, Along, usize) {
    const QUAD_REACH: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let half = Vec2::new(stamp.radius + QUAD_REACH, stamp.radius * stamp.roundness + QUAD_REACH);
    let (c, s) = (stamp.angle.cos(), stamp.angle.sin());
    let n = SIDE as f32;
    // a texel place (across, down) of the image to the canvas point it is drawn at, and back
    let to_canvas = |u: f32, v: f32| {
        let local = Vec2::new((u / n - 0.5) * 2.0 * half.x, (v / n - 0.5) * 2.0 * half.y);
        stamp.center + Vec2::new(local.x * c - local.y * s, local.x * s + local.y * c)
    };
    let to_image = |p: Vec2| {
        let d = p - stamp.center;
        let local = Vec2::new(d.x * c + d.y * s, -d.x * s + d.y * c);
        ((local.x / (2.0 * half.x) + 0.5) * n, (local.y / (2.0 * half.y) + 0.5) * n)
    };
    let exact = |x: i64, y: i64| -> f32 {
        let mut on = 0;
        for k in 0..256 {
            let p = Vec2::new(
                x as f32 + (k % 16) as f32 / 16.0 + 1.0 / 32.0,
                y as f32 + (k / 16) as f32 / 16.0 + 1.0 / 32.0,
            );
            let (u, v) = to_image(p);
            if (0.0..n).contains(&u)
                && (0.0..n).contains(&v)
                && (u - v * STRAND_LEAN).rem_euclid(STRAND_GAP) < STRAND_WIDTH
            {
                on += 1;
            }
        }
        on as f32 / 256.0 * 255.0
    };
    let along = |values: &[f32]| {
        let mean = values.iter().sum::<f32>() / values.len().max(1) as f32;
        let spread = (values.iter().map(|a| (a - mean) * (a - mean)).sum::<f32>() / values.len().max(1) as f32).sqrt();
        let (mut runs, mut on) = (0, false);
        for &a in values {
            if a > 0.25 * mean && !on {
                runs += 1;
            }
            on = a > 0.25 * mean;
        }
        Along { dashes: runs as f32, blotchy: spread / mean.max(1e-3), paint: mean }
    };
    // the image's steps down a strand that move half a pixel along it on the canvas
    let step = 0.5 / (STRAND_LEAN * 2.0 * half.x / n).hypot(2.0 * half.y / n);
    let (mut gpu, mut truth, mut strands) = (Along::default(), Along::default(), 0usize);
    let mut first = STRAND_WIDTH * 0.5;
    while first < n {
        // (wholly inside the image from its top to its bottom)
        if first + n * STRAND_LEAN < n {
            let (mut got, mut want) = (Vec::new(), Vec::new());
            let mut v = 0.05 * n;
            while v < 0.95 * n {
                let p = to_canvas(first + v * STRAND_LEAN, v);
                let (x, y) = (p.x.floor() as i64, p.y.floor() as i64);
                if (0..i64::from(side)).contains(&x) && (0..i64::from(side)).contains(&y) {
                    got.push(f32::from(coverage[(y * i64::from(side) + x) as usize]));
                    want.push(exact(x, y));
                }
                v += step;
            }
            for (sum, one) in [(&mut gpu, along(&got)), (&mut truth, along(&want))] {
                sum.dashes += one.dashes;
                sum.blotchy += one.blotchy;
                sum.paint += one.paint;
            }
            strands += 1;
        }
        first += STRAND_GAP;
    }
    let mean = |a: Along| {
        let k = strands.max(1) as f32;
        Along { dashes: a.dashes / k, blotchy: a.blotchy / k, paint: a.paint / k }
    };
    (mean(gpu), mean(truth), strands)
}

/// A brush's shape squashed by its roundness is read from the mip level its squeezed height needs,
/// not the one its width needs: its thin strands stay whole lines (fainter, as thin as they are)
/// rather than breaking into dashes and dots, dry or wet, however the stamp is turned, and no
/// blotchier along them than the stamp worked out exactly. Read unfiltered they break up, as they
/// should. The strands keep their paint: as much ink as the image's share of strands over the
/// stamp's square. (Read at its width's level, a stamp squashed to a twentieth, as a fur brush's,
/// broke each strand into 28 dashes, blotchy 1.45 against exactly 0.24; to an eighth, into 20; to
/// a fifth, into 11.)
#[test]
fn a_squashed_shape_s_thin_strands_stay_whole_lines() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let side = 320u32;
    let mut wrong = Vec::new();
    println!("roundness angle   wet filtering | dashes blotchy paint | exact: dashes blotchy paint | ink / image's");
    for (roundness, angle) in [(0.05, 0.2), (0.12, 0.0), (0.2, 0.6), (0.35, -1.2), (1.0, 0.3)] {
        let stamp =
            Stamp { angle, roundness, ..Stamp::round(Vec2::new(side as f32 * 0.5, side as f32 * 0.5), 120.0, 1.0) };
        for wet in [false, true] {
            for filtering in [2, 1, 0] {
                let coverage = fur_stamp(&gpu, side, stamp, wet, filtering);
                let (got, exact, strands) = strands_along(&coverage, side, &stamp);
                let ink: f64 = coverage.iter().map(|&a| f64::from(a) / 255.0).sum();
                let reach = std::f64::consts::FRAC_1_SQRT_2;
                let quad = 4.0 * (120.0 + reach) * (120.0 * f64::from(roundness) + reach);
                let share = ink / (quad * f64::from(STRAND_WIDTH / STRAND_GAP));
                println!(
                    "{roundness:9.2} {angle:5.1} {wet:5} {filtering:9} | {:6.2} {:7.2} {:5.1} | {:13.2} {:7.2} {:5.1} | {share:5.2}",
                    got.dashes, got.blotchy, got.paint, exact.dashes, exact.blotchy, exact.paint
                );
                assert!(strands >= 8, "{strands} strands followed");
                if filtering > 0 && (got.dashes > 1.2 || got.blotchy > exact.blotchy * 1.25) {
                    wrong.push(format!(
                        "roundness {roundness} angle {angle} wet {wet} filtering {filtering}: {} dashes a strand, blotchy {} (exactly {})",
                        got.dashes, got.blotchy, exact.blotchy
                    ));
                }
                // (wet paint lays less than all of its load)
                let least = if wet { 0.5 } else { 0.85 };
                if filtering > 0 && !(least..1.15).contains(&share) {
                    wrong.push(format!("roundness {roundness} angle {angle} wet {wet}: ink {share}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Work a render holds back (no more of a stroke's stamps than it takes at once) is laid by renders
/// after it one after another: hundreds of a stroke's lots laid at once by a render that shows
/// nothing, on a thread of a small stack, come out as laid a render a lot, and the stack holds.
/// Each was laid within the one before, and the stack overflowed.
#[test]
fn hundreds_of_lots_held_back_are_laid_one_render_after_another() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let lots = 400;
    let laid = |at_once: bool| {
        let gpu = gpu.clone();
        std::thread::Builder::new()
            .stack_size(1 << 20)
            .spawn(move || {
                let mut doc = Document::new(256, 64);
                let mut canvas = Canvas::new(&gpu, &doc).unwrap();
                canvas.set_stamps_at_once(1);
                canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 0.2));
                for k in 0..lots {
                    let x = 8.0 + 240.0 * k as f32 / lots as f32;
                    canvas.add_stamps(&[Stamp::round(Vec2::new(x, 32.0), 6.0, 1.0)]);
                    if !at_once {
                        canvas.render(&gpu, &mut doc, None);
                    }
                }
                canvas.end_stroke();
                canvas.render(&gpu, &mut doc, None);
                canvas.read_layer(&gpu, doc.current()).unwrap()
            })
            .unwrap()
            .join()
            .expect("the render overflowed its thread's stack")
    };
    let (at_once, a_lot_a_render) = (laid(true), laid(false));
    assert!(at_once.iter().skip(3).step_by(4).filter(|&&a| a > 0).count() > 1000, "little laid");
    assert!(at_once == a_lot_a_render, "laid otherwise at once");
}

/// A stroke's own images given just before the render that lays it (a picture of the user's own
/// for its shape, a brush file's shape at its own size: put on the GPU by that render) lay it as
/// images put there by a render before it do: wet paint and dry, in runs and a stamp a dispatch (as
/// an Adreno's OpenGL lays wet paint), three times each. Printed: how many rows came out otherwise.
#[test]
fn images_given_just_before_the_render_lay_as_images_put_up_by_a_render_before() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let n = TEXTURE_SIZE;
    let small: Vec<u8> = (0..n * n).map(|i| if (i % n / 8 + i / n / 8).is_multiple_of(2) { 255 } else { 40 }).collect();
    let side = n * 4;
    let big: Vec<u8> = (0..side * side).map(|i| small[(i / side / 4) * n + i % side / 4]).collect();
    let brush = Brush { shape: Shape { source: Source::new(small), ..Shape::default() }, ..Brush::round_pen() };
    let row = |wet_pull: Option<f32>, by_stamp: bool, early: bool| {
        let mut doc = Document::new(256, 256);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.lay_stamp_by_stamp(by_stamp);
        let mut style = StrokeStyle { wet_pull, shape_lod_cap: 4.0, ..style(StrokeTool::Paint, 1.0) };
        canvas.use_sources(&gpu, &mut style, &brush);
        canvas.use_full_shape(&gpu, &mut style, 7, side as u32, &big);
        if early {
            canvas.render(&gpu, &mut doc, None);
        }
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(128.0, 128.0), 100.0, 1.0)]);
        canvas.add_stamps(&[Stamp::round(Vec2::new(150.0, 120.0), 40.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.read_layer(&gpu, doc.current()).unwrap()
    };
    let mut off = Vec::new();
    for wet_pull in [None, Some(0.5)] {
        for by_stamp in [false, true] {
            for _ in 0..3 {
                let (given, put) = (row(wet_pull, by_stamp, false), row(wet_pull, by_stamp, true));
                assert!(put.iter().skip(3).step_by(4).any(|&a| a > 0), "nothing laid");
                let most = given.iter().zip(&put).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
                if most > 0 {
                    off.push((wet_pull, by_stamp, most));
                }
            }
        }
    }
    println!("{} of 12 rows laid otherwise with their images given just before: {off:?}", off.len());
    assert!(off.is_empty(), "laid otherwise with the images given just before the render: {off:?}");
}

/// A wet stroke read through a brush image comes out the same each time it is laid, the edges of
/// the stamp laid last included: its own image or one in the brush images' spare layer, one stamp
/// or two over each other, a stamp a dispatch (as an Adreno's OpenGL ES lays wet paint) and in
/// runs. A checkerboard, as an image clear at the quad's edges (or white to them) hides what this
/// looks for: an Adreno 750's OpenGL ES copied a window back without some of its last dispatch's
/// writes (see `smudge.rs`), and the columns at that stamp's edge came out otherwise from one time
/// to the next. Printed: the pixels each way lays.
#[test]
fn a_wet_stroke_through_a_brush_image_comes_out_the_same_each_time_it_is_laid() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let n = TEXTURE_SIZE;
    let side = n * 4;
    let checker: Vec<u8> =
        (0..n * n).map(|i| if (i % n / 8 + i / n / 8).is_multiple_of(2) { 255 } else { 40 }).collect();
    let big: Vec<u8> = (0..side * side).map(|i| checker[(i / side / 4) * n + i % side / 4]).collect();
    let brush =
        Brush { shape: Shape { source: Source::new(checker.clone()), ..Shape::default() }, ..Brush::round_pen() };
    // its own image (else the spare layer's), two stamps (else one), a stamp a dispatch
    let row = |own: bool, two: bool, one_by_one: bool| {
        let mut doc = Document::new(256, 256);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.lay_stamp_by_stamp(one_by_one);
        let mut style = StrokeStyle { wet_pull: Some(0.5), shape_lod_cap: 4.0, ..style(StrokeTool::Paint, 1.0) };
        canvas.use_sources(&gpu, &mut style, &brush);
        if own {
            canvas.use_full_shape(&gpu, &mut style, 7, side as u32, &big);
        }
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(128.0, 128.0), 100.0, 1.0)]);
        if two {
            canvas.add_stamps(&[Stamp::round(Vec2::new(150.0, 120.0), 40.0, 1.0)]);
        }
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.read_layer(&gpu, doc.current()).unwrap()
    };
    let ways = [
        ("its own image, two stamps, a stamp a dispatch", true, true, true),
        ("its own image, one stamp", true, false, true),
        ("its own image, two stamps in a run", true, true, false),
        ("the spare layer's image, two stamps, a stamp a dispatch", false, true, true),
    ];
    for (name, own, two, one_by_one) in ways {
        let first = row(own, two, one_by_one);
        let laid = first.chunks(4).filter(|p| p[3] > 0).count();
        println!("{name}: {laid} pixels laid");
        assert!(laid > 30_000, "{name}: {laid} pixels laid");
        for time in 1..5 {
            let again = row(own, two, one_by_one);
            let apart: Vec<usize> =
                (0..256 * 256).filter(|&i| first.get(i * 4..i * 4 + 4) != again.get(i * 4..i * 4 + 4)).collect();
            let places: Vec<(usize, usize)> = apart.iter().take(8).map(|&i| (i % 256, i / 256)).collect();
            assert!(apart.is_empty(), "{name}, time {time}: {} pixels came out otherwise, at {places:?}", apart.len());
        }
    }
}

/// A stroke laid by its rule (the gradual and capped renderings: a compute pass a part of the
/// canvas, its buffer then copied into the stroke) through a brush image comes out the same each time,
/// as the wet one above: an Adreno's OpenGL ES copied a smudge window's buffer back without some
/// of its last dispatch's writes, and these passes copy theirs the same way. Ignored: for a GPU
/// that might (run it there); printed, the pixels that came out otherwise.
#[test]
#[ignore]
fn a_stroke_laid_by_its_rule_through_a_brush_image_comes_out_the_same_each_time() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let info = gpu.adapter.get_info();
    println!("on {:?} {}", info.backend, info.name);
    let n = TEXTURE_SIZE;
    let side = n * 4;
    let checker: Vec<u8> =
        (0..n * n).map(|i| if (i % n / 8 + i / n / 8).is_multiple_of(2) { 255 } else { 40 }).collect();
    let big: Vec<u8> = (0..side * side).map(|i| checker[(i / side / 4) * n + i % side / 4]).collect();
    let brush =
        Brush { shape: Shape { source: Source::new(checker.clone()), ..Shape::default() }, ..Brush::round_pen() };
    let stamps: Vec<Stamp> = (0..60)
        .map(|i| {
            let a = i as f32 * 0.1;
            Stamp::round(Vec2::new(256.0 + 150.0 * a.cos(), 256.0 + 150.0 * a.sin()), 40.0, 0.6)
        })
        .collect();
    let lay = |rendering: Rendering| {
        let mut doc = Document::new(512, 512);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut style = StrokeStyle { rendering, shape_lod_cap: 4.0, ..style(StrokeTool::Paint, 1.0) };
        canvas.use_sources(&gpu, &mut style, &brush);
        canvas.use_full_shape(&gpu, &mut style, 7, side as u32, &big);
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&stamps);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.read_layer(&gpu, doc.current()).unwrap()
    };
    let mut otherwise = Vec::new();
    for rendering in [Rendering::Gradual, Rendering::Capped] {
        let first = lay(rendering);
        let laid = first.chunks(4).filter(|p| p[3] > 0).count();
        let mut found = Vec::new();
        for _ in 1..5 {
            let again = lay(rendering);
            let apart: Vec<usize> =
                (0..512 * 512).filter(|&i| first.get(i * 4..i * 4 + 4) != again.get(i * 4..i * 4 + 4)).collect();
            if let Some(&i) = apart.first() {
                let places: Vec<(usize, usize)> = apart.iter().take(8).map(|&i| (i % 512, i / 512)).collect();
                println!("  {rendering:?}: {} pixels apart, first at {places:?}", apart.len());
                otherwise.push((rendering, i));
            }
            found.push(apart.len());
        }
        println!("{rendering:?}: {laid} pixels laid; again {found:?} pixels apart");
        assert!(laid > 10_000, "{rendering:?}: {laid} pixels laid");
    }
    assert!(otherwise.is_empty(), "came out otherwise: {otherwise:?}");
}

/// What the dispatch over no pixels that ends each window costs (see `smudge.rs`): a heavy wet
/// stroke through a brush image laid with it and without, a stamp a dispatch, the same either way
/// on a GPU whose copies need no help. Printed: each way's time, the windows and so the dispatches
/// it adds. Within half as much again (and 10 ms), though a dispatch of one workgroup is far less:
/// alone the two came out within a millisecond (11-14 ms on the PC), beside other tests' GPU work
/// up to 15 ms apart, either way round.
#[test]
fn a_dispatch_over_no_pixels_after_a_wet_windows_last_costs_little() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let n = TEXTURE_SIZE;
    let checker: Vec<u8> =
        (0..n * n).map(|i| if (i % n / 8 + i / n / 8).is_multiple_of(2) { 255 } else { 40 }).collect();
    let brush = Brush { shape: Shape { source: Source::new(checker), ..Shape::default() }, ..Brush::round_pen() };
    let stamps: Vec<Stamp> = (0..400)
        .map(|i| {
            let a = i as f32 * 0.05;
            Stamp::round(Vec2::new(512.0 + 300.0 * a.cos(), 512.0 + 300.0 * a.sin()), 24.0, 1.0)
        })
        .collect();
    let lay = |settle: bool| {
        let mut doc = Document::new(1024, 1024);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.lay_stamp_by_stamp(true);
        canvas.set_wet_settle(settle);
        let mut style = StrokeStyle { wet_pull: Some(0.5), ..style(StrokeTool::Paint, 1.0) };
        canvas.use_sources(&gpu, &mut style, &brush);
        canvas.render(&gpu, &mut doc, None);
        gpu.flush();
        let windows = canvas.smudge_windows();
        let started = std::time::Instant::now();
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&stamps);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        gpu.flush();
        let took = started.elapsed();
        (took, canvas.smudge_windows() - windows, canvas.read_layer(&gpu, doc.current()).unwrap())
    };
    // (each way's quickest of five, the two in turns, which goes first changing each time)
    let mut times = [std::time::Duration::MAX; 2];
    let mut windows = 0;
    let mut pictures: [Vec<u8>; 2] = [Vec::new(), Vec::new()];
    for round in 0..5 {
        for settle in if round % 2 == 0 { [false, true] } else { [true, false] } {
            let k = usize::from(settle);
            let (took, laid, picture) = lay(settle);
            times[k] = times[k].min(took);
            windows = laid;
            pictures[k] = picture;
        }
    }
    let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
    println!(
        "a heavy wet stroke a stamp a dispatch, {windows} windows: {:.1} ms as it was, {:.1} ms with a dispatch over \
         no pixels ending each",
        ms(times[0]),
        ms(times[1])
    );
    assert!(windows > 0, "no windows laid");
    assert!(pictures[0] == pictures[1], "laid otherwise with the dispatch after each window");
    assert!(
        times[1] <= times[0] * 3 / 2 + std::time::Duration::from_millis(10),
        "{:?} against {:?}",
        times[1],
        times[0]
    );
}

/// The history reads as it will be once the queued work is laid: what undo and redo can do and
/// the names of the steps they would take, with strokes, undos and redos still queued; and whether
/// the step either would take is a stroke still queued (an undo of it can wait behind it while
/// the frames lay it). Laid, it is as it read.
#[test]
fn the_history_reads_as_it_will_be_once_the_queued_work_is_laid() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    let stroke = |canvas: &mut Canvas, name: &str, x: f32| {
        canvas.name_next_step(name);
        canvas.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
        canvas.add_stamps(&[Stamp::round(Vec2::new(x, 32.0), 8.0, 1.0)]);
        canvas.end_stroke();
    };
    type Read = (bool, bool, Option<String>, Option<String>, bool, bool);
    let read = |c: &Canvas| -> Read {
        (
            c.can_undo(),
            c.can_redo(),
            c.undo_name_ahead(),
            c.redo_name_ahead(),
            c.steps_a_queued_stroke(true),
            c.steps_a_queued_stroke(false),
        )
    };
    let named = |n: &str| Some(n.to_owned());
    // a stroke queued, then laid
    stroke(&mut canvas, "one", 16.0);
    assert_eq!(read(&canvas), (true, false, named("one"), None, true, false));
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(read(&canvas), (true, false, named("one"), None, false, false));
    // another queued and undone behind it; redone; both undone
    stroke(&mut canvas, "two", 48.0);
    canvas.undo();
    assert_eq!(read(&canvas), (true, true, named("one"), named("two"), false, true));
    canvas.redo();
    assert_eq!(read(&canvas), (true, false, named("two"), None, true, false));
    canvas.undo();
    canvas.undo();
    let queued = read(&canvas);
    assert_eq!(queued, (false, true, None, named("one"), false, false));
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(read(&canvas), queued, "laid otherwise than it read");
    assert_eq!((canvas.undo_name(), canvas.redo_name()), (None, named("one")));
    // nothing painted: both undone
    let pixels = canvas.read_layer(&gpu, layer).unwrap();
    assert!(pixels.iter().skip(3).step_by(4).all(|&a| a == 0), "a stroke left painted");
}

/// A stroke's own brush images (a picture of the user's own for its shape and grain, a brush
/// file's shape at its own size, a big picture's levels) are sent to the GPU by the render that
/// lays the stroke, not as it begins (which may be on the app's own thread, which is to send the
/// GPU nothing: a phone's Vulkan driver crashed on such work there); and the stroke is laid as
/// ever, on a canvas that holds the brush images and one that goes without them until then (its
/// spare layers counted as the render makes them). Printed: what the stroke's beginning sent.
#[test]
fn a_strokes_own_brush_images_are_sent_by_the_render_that_lays_it() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    assert_eq!(procraft_engine::textures::shapes().len(), procraft_engine::textures::SHAPE_COUNT as usize);
    assert_eq!(procraft_engine::textures::grains().len(), procraft_engine::textures::GRAIN_COUNT as usize);
    let (stripes, mut brush) = striped_shape();
    let n = TEXTURE_SIZE;
    let tooth: Vec<u8> = (0..n * n).map(|i| if (i % n / 3 + i / n / 5).is_multiple_of(2) { 255 } else { 90 }).collect();
    brush.grain = procraft_engine::brush::Grain { source: Source::new(tooth), ..Brush::round_pen().grain };
    let levels = procraft_gpu::grey_levels(&stripes, 1024).unwrap();
    let shared = procraft_gpu::SharedStroke::new(&gpu, 600, 64);
    let row = |own: bool, made: bool| {
        let mut doc = Document::new(600, 64);
        let mut canvas =
            if made { Canvas::new(&gpu, &doc) } else { Canvas::for_drawn_strokes(&gpu, &doc, &shared) }.unwrap();
        assert_eq!(canvas.has_brush_images(), made);
        let mut style = StrokeStyle { grain: Some(0), ..style(StrokeTool::Paint, 1.0) };
        let before = procraft_gpu::work_sent_here();
        canvas.use_sources(&gpu, &mut style, &brush);
        if own {
            canvas.use_full_shape(&gpu, &mut style, 7, 1024, &stripes);
            canvas.use_full_grain_levels(&gpu, &mut style, 8, 1024, &levels);
        }
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(150.0, 32.0), 120.0, 1.0)]);
        canvas.add_stamps(&[Stamp::round(Vec2::new(450.0, 32.0), 120.0, 1.0)]);
        canvas.end_stroke();
        let sent = procraft_gpu::work_sent_here() - before;
        assert_eq!(canvas.full_images_held(), (0, 0), "held before the render");
        canvas.render(&gpu, &mut doc, None);
        assert!(canvas.has_brush_images());
        assert_eq!(canvas.full_images_held(), if own { (1, 1) } else { (0, 0) });
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (sent, (0..600).map(|x| pixel(&layer, 600, x, 32)[3]).collect::<Vec<u8>>())
    };
    for own in [false, true] {
        let (sent_made, made) = row(own, true);
        let (sent_later, later) = row(own, false);
        println!(
            "{}: the stroke's beginning sent {sent_made} and {sent_later}",
            if own { "own size" } else { "sources" }
        );
        assert_eq!((sent_made, sent_later), (0, 0), "sent as the stroke began");
        assert!(made.iter().filter(|&&a| a > 0).count() > 200, "nothing laid");
        assert_eq!(made, later, "laid otherwise without the brush images made first");
    }
}

#[test]
fn a_shape_at_its_own_size_lays_as_the_brush_images_do_where_they_hold_enough() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // the same picture at both sizes, each texel of the small one four of the big one's a side:
    // squares that a stamp of any size here reads through its mip levels and its coarsest
    let n = TEXTURE_SIZE;
    let small: Vec<u8> = (0..n * n).map(|i| if (i % n / 8 + i / n / 8).is_multiple_of(2) { 255 } else { 40 }).collect();
    let side = n * 4;
    let big: Vec<u8> = (0..side * side).map(|i| small[(i / side / 4) * n + i % side / 4]).collect();
    let brush = Brush { shape: Shape { source: Source::new(small), ..Shape::default() }, ..Brush::round_pen() };
    let row = |wet_pull: Option<f32>, radius: f32, cap: f32, own: bool| {
        let mut doc = Document::new(256, 256);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut style = StrokeStyle { wet_pull, shape_lod_cap: cap, ..style(StrokeTool::Paint, 1.0) };
        canvas.use_sources(&gpu, &mut style, &brush);
        if own {
            canvas.use_full_shape(&gpu, &mut style, 7, side as u32, &big);
        }
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(128.0, 128.0), radius, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (0..256).map(|x| pixel(&layer, 256, x, 128)[3]).collect::<Vec<u8>>()
    };
    // (both coarsest levels, and from stamps the cap holds to ones read near the images' full size)
    for wet_pull in [None, Some(0.5)] {
        for cap in [4.0, 5.0] {
            for radius in [3.0, 10.0, 40.0, 100.0] {
                let (own, shipped) = (row(wet_pull, radius, cap, true), row(wet_pull, radius, cap, false));
                let most = own.iter().zip(&shipped).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
                assert!(shipped.iter().any(|&a| a > 0) && most <= 6, "{wet_pull:?} {cap} {radius}: {most}");
            }
        }
    }
    // and as a predicted tail, which reads it for itself
    let (w, h) = (256u32, 256u32);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let predicted = |radius: f32, own: bool| {
        let mut doc = Document::new(w, h);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut style = style(StrokeTool::Paint, 1.0);
        canvas.use_sources(&gpu, &mut style, &brush);
        if own {
            canvas.use_full_shape(&gpu, &mut style, 7, side as u32, &big);
        }
        canvas.begin_stroke(doc.current(), style);
        canvas.set_prediction(&[Stamp::round(Vec2::new(128.0, 128.0), radius, 1.0)]);
        canvas.render(
            &gpu,
            &mut doc,
            Some(Target {
                view: &view,
                format,
                size: (w, h),
                to_screen: View::fit((w, h), (w, h)).to_screen(),
                surround: [0.0; 3],
                grid: None,
                selection: None,
                backdrop: None,
                convert: None,
                lut: None,
                crisp_from: f32::INFINITY,
                look: None,
                traced: false,
            }),
        );
        let px = read(&gpu, &target, w, h);
        canvas.end_stroke();
        (0..w).map(|x| pixel(&px, w, x, 128)[0]).collect::<Vec<u8>>()
    };
    for radius in [10.0, 40.0, 100.0] {
        let (own, shipped) = (predicted(radius, true), predicted(radius, false));
        let most = own.iter().zip(&shipped).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(most <= 6, "predicted {radius}: {most}");
    }
}

#[test]
fn a_smudge_goes_by_a_shape_at_its_own_size() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (stripes, brush) = striped_shape();
    let row = |own: bool| {
        let mut doc = Document::new(1100, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        // paint to the left of the middle, none to the right, and the first stamp carries it over
        canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
        let along = (0..55).map(|i| Stamp::round(Vec2::new(i as f32 * 10.0, 32.0), 40.0, 1.0)).collect::<Vec<_>>();
        canvas.add_stamps(&along);
        canvas.end_stroke();
        let mut smudge = style(StrokeTool::Smudge, 1.0);
        smudge.pull = 1.0;
        canvas.use_sources(&gpu, &mut smudge, &brush);
        if own {
            canvas.use_full_shape(&gpu, &mut smudge, 7, 1024, &stripes);
        }
        canvas.begin_stroke(doc.current(), smudge);
        canvas.add_stamps(&[
            Stamp::round(Vec2::new(300.0, 32.0), 512.0, 1.0),
            Stamp::round(Vec2::new(800.0, 32.0), 512.0, 1.0),
        ]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (600..1000).map(|x| pixel(&layer, 1100, x, 32)[3]).collect::<Vec<u8>>()
    };
    let (sharp, magnified) = (row(true), row(false));
    // the paint carried over shows through the shape, stripes and all
    assert!(sharp.iter().any(|&a| a > 200) && sharp.iter().any(|&a| a < 40), "{sharp:?}");
    let (a, b) = (in_between(sharp.iter().copied()), in_between(magnified.iter().copied()));
    assert!(a * 2 < b, "{a} {b}");
}

#[test]
fn a_predicted_tail_shows_a_shape_at_its_own_size() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (stripes, brush) = striped_shape();
    let (w, h) = (1100u32, 64u32);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let mut doc = Document::new(w, h);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let mut style = style(StrokeTool::Paint, 1.0);
    canvas.use_sources(&gpu, &mut style, &brush);
    canvas.use_full_shape(&gpu, &mut style, 7, 1024, &stripes);
    canvas.begin_stroke(doc.current(), style);
    canvas.set_prediction(&[Stamp::round(Vec2::new(550.0, 32.0), 512.0, 1.0)]);
    canvas.render(
        &gpu,
        &mut doc,
        Some(Target {
            view: &view,
            format,
            size: (w, h),
            to_screen: View::fit((w, h), (w, h)).to_screen(),
            surround: [0.0; 3],
            grid: None,
            selection: None,
            backdrop: None,
            convert: None,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
    let px = read(&gpu, &target, w, h);
    let row: Vec<u8> = (200..900).map(|x| pixel(&px, w, x, 32)[0]).collect();
    // on white, black paint in stripes: both, as the shape has them, and not the first brush image
    let (paint, bare) = (row.iter().filter(|&&v| v < 40).count(), row.iter().filter(|&&v| v > 215).count());
    assert!(paint > 200 && bare > 200, "{paint} {bare}");
    canvas.end_stroke();
}

#[test]
fn wet_paint_keeps_a_stroke_of_stamps_a_display_frame_apart() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // far apart, each stamp is a pass of its own, and with wet edges each lot of them is put
    // together as it comes: more slots a stamp than a closely spaced stroke takes
    let mut doc = Document::new(640, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let wet = StrokeStyle {
        wet_pull: Some(0.9),
        wet_edges: 0.5,
        grade: 1.0,
        rendering: Rendering::Gradual,
        ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
    };
    canvas.begin_stroke(doc.current(), wet);
    let stamps: Vec<Stamp> = (0..60)
        .map(|i| Stamp {
            time_ms: f64::from(i) * 20.0,
            distance: i as f32 * 10.0,
            ..Stamp::round(Vec2::new(20.0 + i as f32 * 10.0, 32.0), 8.0, 1.0)
        })
        .collect();
    for stamp in &stamps {
        canvas.add_stamps(std::slice::from_ref(stamp));
    }
    // and its end redraws it whole, all in the one render when frames have fallen behind
    canvas.replace_stamps(&stamps);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    assert!(pixel(&layer, 640, 300, 32)[3] > 100, "{:?}", pixel(&layer, 640, 300, 32));
}

#[test]
fn wet_paint_thins_over_bare_paper_as_far_as_its_pull_lets_it() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a wet stroke across bare paper: how covered it is near its start and at its far end
    let stroke = |pull: f32| {
        let mut doc = Document::new(128, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let wet = StrokeStyle {
            wet_pull: Some(pull),
            dilution: 0.84,
            load: 0.46,
            ..StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), wet);
        canvas.add_stamps(
            &(0..140)
                .map(|i| Stamp {
                    distance: i as f32 * 0.7,
                    ..Stamp::round(Vec2::new(10.0 + i as f32 * 0.7, 32.0), 4.0, 0.5)
                })
                .collect::<Vec<_>>(),
        );
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (pixel(&layer, 128, 14, 32)[3], pixel(&layer, 128, 100, 32)[3])
    };
    let (dry_start, dry_end) = stroke(0.0);
    let (kept_start, kept_end) = stroke(0.96);
    // loaded at the start either way; without pull the brush gives its paint up to the paper
    assert!(dry_start > 150 && kept_start > 150, "starts: {dry_start} and {kept_start}");
    assert!(dry_end + 20 < kept_end, "ends: no pull {dry_end}, pull {kept_end}");
    assert!(dry_end < dry_start, "no pull thins: {dry_start} to {dry_end}");
}

#[test]
fn a_stroke_blends_into_its_layer_by_its_mode() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // a blue band down the middle, a mid grey one across the top
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 1.0], 1.0));
    canvas.add_stamps(&(0..64).map(|y| dot(Vec2::new(32.0, y as f32), 8.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.5, 0.5, 0.5], 1.0));
    canvas.add_stamps(&(0..64).map(|x| dot(Vec2::new(x as f32, 6.0), 4.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    // red multiplied across the blue: black over it, red off it
    let multiply = StrokeStyle { blend: 1, ..StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0) };
    canvas.begin_stroke(doc.current(), multiply);
    canvas.add_stamps(&(0..64).map(|x| dot(Vec2::new(x as f32, 40.0), 4.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    // grey added to the grey: white
    let add = StrokeStyle { blend: 9, ..StrokeStyle::new(StrokeTool::Paint, [0.5, 0.5, 0.5], 1.0) };
    canvas.begin_stroke(doc.current(), add);
    canvas.add_stamps(&(0..20).map(|x| dot(Vec2::new(x as f32, 6.0), 4.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    let over = pixel(&layer, 64, 32, 40);
    assert!(over[0] < 8 && over[2] < 8 && over[3] == 255, "multiplied: {over:?}");
    let off = pixel(&layer, 64, 10, 40);
    assert!(off[0] > 248 && off[2] < 8, "red where nothing was: {off:?}");
    let added = pixel(&layer, 64, 10, 6);
    assert!(added[0] > 248 && added[1] > 248, "added: {added:?}");
    let plain = pixel(&layer, 64, 40, 6);
    assert!((120..=136).contains(&plain[0]), "grey not reached: {plain:?}");
}

#[test]
fn a_stroke_behind_goes_under_the_paint() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // a blue band down the middle, then red laid behind it across
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 1.0], 1.0));
    canvas.add_stamps(&(0..64).map(|y| dot(Vec2::new(32.0, y as f32), 8.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    let behind = StrokeStyle {
        blend: procraft_engine::brush::BRUSH_BEHIND,
        ..StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0)
    };
    canvas.begin_stroke(doc.current(), behind);
    canvas.add_stamps(&(0..64).map(|x| dot(Vec2::new(x as f32, 40.0), 4.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    assert_eq!(pixel(&layer, 64, 32, 40), [0, 0, 255, 255], "the band stays over it");
    let off = pixel(&layer, 64, 10, 40);
    assert!(off[0] > 248 && off[2] < 8 && off[3] > 248, "red where nothing was: {off:?}");
}

#[test]
fn stamps_mix_in_the_secondary_colour() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let style = StrokeStyle { secondary: [0.0, 0.0, 1.0], ..StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0) };
    canvas.begin_stroke(doc.current(), style);
    canvas.add_stamps(&[dot(Vec2::new(16.0, 32.0), 6.0), Stamp { secondary: 1.0, ..dot(Vec2::new(48.0, 32.0), 6.0) }]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    assert_eq!(pixel(&layer, 64, 16, 32), [255, 0, 0, 255]);
    assert_eq!(pixel(&layer, 64, 48, 32), [0, 0, 255, 255]);
}

#[test]
fn a_grain_combined_by_a_colour_only_mode_leaves_the_coverage_alone() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a half-strong dot over the paper grain: hue, saturation, colour, luminosity, darker and
    // lighter colour have nothing to say about how much paint there is, so it is as without grain
    let cover = |grain_blend: u32, grain_depth: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let style = StrokeStyle {
            grain: Some(0),
            grain_depth,
            grain_scale: 64.0,
            grain_blend,
            ..StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, 0.5)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (24..40).map(|x| pixel(&layer, 64, x, 32)[3]).collect::<Vec<_>>()
    };
    let bare = cover(1, 0.0);
    for mode in [5, 10, 22, 23, 24, 25] {
        assert_eq!(cover(mode, 1.0), bare, "mode {mode}");
    }
    // a mode that does combine amounts changes it
    assert_ne!(cover(1, 1.0), bare);
}

#[test]
fn the_grain_combines_with_the_stroke_by_its_blend_mode() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a half-strong dot over the paper grain, the grain multiplied or screened
    let cover = |grain_blend: u32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let style = StrokeStyle {
            grain: Some(0),
            grain_depth: 1.0,
            grain_scale: 64.0,
            grain_blend,
            ..StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, 0.5)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (24..40).map(|x| u32::from(pixel(&layer, 64, x, 32)[3])).sum::<u32>()
    };
    let (multiplied, screened) = (cover(1), cover(7));
    assert!(screened > multiplied + 16 * 40, "multiply {multiplied}, screen {screened}");
}

#[test]
fn a_grain_raises_faint_paint_only_in_part() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a faint dot and a light one laid normally over the paper grain: the grain lifts the light
    // one to about its own level, the faint one (a quarter of the way to full rise) far less
    let cover = |alpha: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let style = StrokeStyle {
            grain: Some(0),
            grain_depth: 1.0,
            grain_scale: 64.0,
            grain_blend: 0,
            ..StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, alpha)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (24..40).map(|x| u32::from(pixel(&layer, 64, x, 32)[3])).sum::<u32>()
    };
    let (faint, light) = (cover(0.004), cover(0.06));
    assert!(faint > 0 && faint * 2 < light, "faint {faint}, light {light}");
}

#[test]
fn a_moving_grain_raises_a_soft_stamp_s_faint_rim_whole_and_lays_nothing_past_it() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a soft stamp laid over a flat grain of a half by Normal: its rim, faint as it is (well under
    // a sixty-fourth), takes the grain whole, so shows about a half; past the stamp, nothing
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let mut style = StrokeStyle {
        grain_mode: procraft_engine::brush::GrainMode::Moving,
        grain_depth: 1.0,
        grain_scale: 256.0,
        grain_blend: 0,
        hardness: 0.0,
        ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
    };
    canvas.use_full_grain(&gpu, &mut style, 9, 512, &vec![128u8; 512 * 512]);
    canvas.begin_stroke(doc.current(), style);
    canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    // 19.5 px out (the soft falloff under a hundredth there), 30 px out (past the stamp)
    let (rim, outside) = (pixel(&layer, 64, 51, 32)[3], pixel(&layer, 64, 62, 32)[3]);
    assert!(rim.abs_diff(129) <= 8, "rim {rim}");
    assert_eq!(outside, 0);
}

#[test]
fn a_wet_edged_stroke_s_grain_rise_is_held_to_what_its_stamps_laid_not_to_its_pooled_rim() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a dot laid at 0.02 (over a sixty-fourth), its wet edges pooling it to near nothing, over a
    // flat grain of a half fixed to the canvas, by Normal: the grain's rise is taken whole, as
    // the dot laid more than a sixty-fourth, however little the pooling left
    let cover = |wet_edges: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut style = StrokeStyle {
            grain_mode: procraft_engine::brush::GrainMode::Texturized,
            grain_depth: 1.0,
            grain_scale: 64.0,
            grain_blend: 0,
            wet_edges,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        canvas.use_full_grain(&gpu, &mut style, 10, 512, &vec![128u8; 512 * 512]);
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, 0.02)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        pixel(&layer, 64, 32, 32)[3]
    };
    let (dry, wet) = (cover(0.0), cover(1.0));
    assert!(dry >= 120 && wet >= 120, "dry {dry}, wet {wet}");
}

#[test]
fn the_library_s_sample_stroke_pools_wet_edges_as_the_canvas_does_and_the_pad_keeps_its_middle() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // the middle of a wide dot laid fully with wet edges at full: pooled to about 0.78 on the
    // canvas and in the library's sample stroke, kept whole on the studio's pad
    let middle = |preview: bool, sample: bool| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let style = StrokeStyle {
            wet_edges: 1.0,
            preview,
            sample,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        pixel(&canvas.read_layer(&gpu, doc.current()).unwrap(), 64, 32, 32)[3]
    };
    let (on_canvas, pad, sample) = (middle(false, false), middle(true, false), middle(true, true));
    assert!(on_canvas.abs_diff(200) <= 4, "{on_canvas}");
    assert_eq!(sample, on_canvas);
    assert_eq!(pad, 255);
}

#[test]
fn a_tapered_round_tip_thins_its_rim_too() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // the same small stamp, as drawn and as a taper thinned a bigger one to: the tapered one
    // drawn as the whole stamp scaled down, reaching less far past its size (the ink across its
    // middle, in pixels of full paint: as its edge is softened, a count of the pixels past half
    // goes by whole pixels and can't tell them apart)
    let width = |taper: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut s = style(StrokeTool::Paint, 1.0);
        s.hardness = 0.95;
        canvas.begin_stroke(doc.current(), s);
        canvas.add_stamps(&[Stamp { taper, ..dot(Vec2::new(32.0, 32.0), 2.0) }]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let px = canvas.read_composite(&gpu).unwrap();
        (0..64).map(|x| f32::from(255 - pixel(&px, 64, x, 32)[0]) / 255.0).sum::<f32>()
    };
    let (whole, tapered) = (width(1.0), width(0.2));
    assert!(tapered + 0.2 < whole, "{tapered} {whole}");
}

#[test]
fn a_stamp_taller_than_wide_draws_in_full() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    // 8 px wide, 24 px tall
    canvas.add_stamps(&[Stamp { roundness: 3.0, ..dot(Vec2::new(32.0, 32.0), 4.0) }]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_composite(&gpu).unwrap();
    let painted = |x: u32, y: u32| pixel(&px, 64, x, y)[0] < 128;
    assert!(painted(32, 32 + 9) && painted(32, 32 - 9), "its height");
    assert!(!painted(32 + 7, 32), "its width");
}

#[test]
fn canvases_take_turns_with_a_shared_stroke_and_make_brush_images_when_wanted() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let shared = procraft_gpu::SharedStroke::new(&gpu, 64, 64);
    let mut docs = [Document::new(64, 64), Document::new(64, 64)];
    let mut a = Canvas::for_drawn_strokes(&gpu, &docs[0], &shared).unwrap();
    let mut b = Canvas::for_drawn_strokes(&gpu, &docs[1], &shared).unwrap();
    assert!(!a.has_brush_images() && !b.has_brush_images());
    assert!(a.textures().contains(shared.texture()) && b.textures().contains(shared.texture()));
    // a stroke on each in turn, through the one texture: each keeps only its own
    let [da, db] = &mut docs;
    a.begin_stroke(da.current(), style(StrokeTool::Paint, 1.0));
    a.add_stamps(&[dot(Vec2::new(16.0, 16.0), 6.0)]);
    a.end_stroke();
    a.render(&gpu, da, None);
    // stamps want the brush images: made then
    assert!(a.has_brush_images());
    b.begin_stroke(db.current(), style(StrokeTool::Paint, 1.0));
    b.add_stamps(&[dot(Vec2::new(48.0, 48.0), 6.0)]);
    b.end_stroke();
    b.render(&gpu, db, None);
    let (la, lb) = (a.read_layer(&gpu, da.current()).unwrap(), b.read_layer(&gpu, db.current()).unwrap());
    assert_eq!(pixel(&la, 64, 16, 16)[3], 255);
    assert_eq!(pixel(&la, 64, 48, 48)[3], 0);
    assert_eq!(pixel(&lb, 64, 48, 48)[3], 255);
    assert_eq!(pixel(&lb, 64, 16, 16)[3], 0);
    // let go, and an ordinary canvas made to draw in the shared texture
    a.let_go_of_brush_images(&gpu);
    assert!(!a.has_brush_images());
    let mut c = Canvas::new(&gpu, da).unwrap();
    assert!(c.draw_strokes_in(&gpu, &shared));
    assert!(c.textures().contains(shared.texture()));
}

#[test]
fn a_turned_grain_rolling_along_a_stroke_smears_along_it() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // how much the coverage changes from pixel to pixel along the middle of a straight stroke
    let roughness = |rotation: f32| {
        let mut doc = Document::new(400, 96);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let style = StrokeStyle {
            grain: Some(3),
            grain_mode: procraft_engine::brush::GrainMode::Moving,
            grain_depth: 1.0,
            grain_scale: 128.0,
            ..style(StrokeTool::Paint, 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        let stamps: Vec<Stamp> = (0..360)
            .map(|x| {
                let center = Vec2::new(20.0 + x as f32, 48.0);
                Stamp { grain_offset: center, grain_turn: rotation, ..Stamp::round(center, 30.0, 0.02) }
            })
            .collect();
        canvas.add_stamps(&stamps);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (120..280)
            .map(|x| i32::from(pixel(&layer, 400, x, 48)[3]).abs_diff(i32::from(pixel(&layer, 400, x + 1, 48)[3])))
            .sum::<u32>()
    };
    // unturned the grain stays put on the canvas, crisp under every stamp; turned half way round
    // each stamp reads it running the other way, so it blurs out along the stroke
    let (still, turned) = (roughness(0.0), roughness(std::f32::consts::PI));
    assert!(turned * 3 < still, "{turned} against {still}");
}

#[test]
fn a_drawn_stroke_takes_its_grain_from_a_picture_of_its_own() {
    use wgpu::util::DeviceExt;
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(32, 32);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // the grain: black on the left half, white on the right (in as many layers as an array
    // needs to be read on this backend, as the app's are)
    let layers = gpu.array_layers_least();
    let pixels: Vec<u8> = (0..32 * 32 * layers).map(|i| if i % 32 < 16 { 0 } else { 255 }).collect();
    let picture = gpu.device.create_texture_with_data(
        &gpu.queue,
        &wgpu::TextureDescriptor {
            label: Some("stroke grain"),
            size: wgpu::Extent3d { width: 32, height: 32, depth_or_array_layers: layers },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &pixels,
    );
    let grain = picture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    });
    // a stroke with a grain fixed to the canvas, all of it deep, drawn into from elsewhere: a
    // band across the middle
    let grained = StrokeStyle {
        grain: Some(3),
        grain_depth: 1.0,
        grain_scale: 7.0,
        grain_rotation: 0.4,
        ..StrokeStyle::new(StrokeTool::Paint, [0.0; 3], 1.0)
    };
    canvas.begin_drawn_stroke(doc.current(), grained);
    canvas.set_stroke_grain(&gpu.device, &grain);
    // stamped into the stroke here (as a projection would draw it)
    canvas.add_stamps(&(0..32).map(|x| dot(Vec2::new(x as f32, 16.0), 5.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    // painted where the picture is white, not where it is black, whatever the brush's own grain
    assert_eq!(pixel(&layer, 32, 24, 16)[3], 255);
    assert_eq!(pixel(&layer, 32, 8, 16)[3], 0);
    // the picture goes with the stroke: the next one reads the brush's grains again
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(8.0, 8.0), 3.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_layer(&gpu, doc.current()).unwrap(), 32, 8, 8)[3], 255);
}

#[test]
fn the_grey_view_shows_each_colour_as_the_grey_of_its_luminance() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    // a background of each sRGB primary, shown in colour and in greys
    for (colour, grey) in [([1.0, 0.0, 0.0], 0.2126f32), ([0.0, 1.0, 0.0], 0.7152), ([0.0, 0.0, 1.0], 0.0722)] {
        let mut doc = Document::new(10, 10);
        doc.background = colour;
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: 10, height: 10, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let to_screen = View::fit((10, 10), (10, 10)).to_screen();
        let shown = |canvas: &mut Canvas, doc: &mut Document, grey: bool| {
            canvas.render(
                &gpu,
                doc,
                Some(Target {
                    view: &view,
                    format,
                    size: (10, 10),
                    to_screen,
                    surround: [0.0; 3],
                    grid: None,
                    selection: None,
                    backdrop: None,
                    convert: None,
                    lut: None,
                    crisp_from: f32::INFINITY,
                    look: grey.then_some(procraft_gpu::GREY_LOOK),
                    traced: false,
                }),
            );
            pixel(&read(&gpu, &target, 10, 10), 10, 5, 5)
        };
        let byte = |c: f32| (c * 255.0).round() as u8;
        assert_eq!(shown(&mut canvas, &mut doc, false), [byte(colour[0]), byte(colour[1]), byte(colour[2]), 255]);
        // the grey of the same luminance, through sRGB's tone curve
        let encoded = if grey <= 0.003_130_8 { grey * 12.92 } else { 1.055 * grey.powf(1.0 / 2.4) - 0.055 };
        let [r, g, b, a] = shown(&mut canvas, &mut doc, true);
        assert!(r == g && g == b && a == 255, "{colour:?} shown {r} {g} {b}");
        assert!(i32::from(r).abs_diff(i32::from(byte(encoded))) <= 1, "{colour:?}: {r}, not {}", byte(encoded));
        // the composite itself (what's read and recorded) keeps its colour
        assert_eq!(
            pixel(&canvas.read_composite(&gpu).unwrap(), 10, 5, 5)[..3],
            [byte(colour[0]), byte(colour[1]), byte(colour[2])]
        );
    }
}

#[test]
fn a_look_shows_the_canvas_through_its_matrix_on_the_screen_alone() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let mut doc = Document::new(10, 10);
    doc.background = [1.0, 0.0, 0.0];
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 10, height: 10, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let to_screen = View::fit((10, 10), (10, 10)).to_screen();
    let mut shown = |look: Option<procraft_gpu::ViewLook>| {
        canvas.render(
            &gpu,
            &mut doc,
            Some(Target {
                view: &view,
                format,
                size: (10, 10),
                to_screen,
                surround: [0.0; 3],
                grid: None,
                selection: None,
                backdrop: None,
                convert: None,
                lut: None,
                crisp_from: f32::INFINITY,
                look,
                traced: false,
            }),
        );
        pixel(&read(&gpu, &target, 10, 10), 10, 5, 5)
    };
    // each colour taken from 1: red shows as cyan
    let invert = [[-1.0, 0.0, 0.0, 1.0], [0.0, -1.0, 0.0, 1.0], [0.0, 0.0, -1.0, 1.0]];
    assert_eq!(shown(Some(invert)), [0, 255, 255, 255]);
    // red and green swapped: red shows as green
    let swap = [[0.0, 1.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];
    assert_eq!(shown(Some(swap)), [0, 255, 0, 255]);
    // more than all of a colour is clipped; what is added is linear light (0.3185 is sRGB's 0.6)
    let brighter = [[4.0, 0.0, 0.0, 0.318_547], [0.0, 4.0, 0.0, 0.318_547], [0.0, 0.0, 4.0, 0.318_547]];
    let [r, g, b, a] = shown(Some(brighter));
    assert!(r == 255 && g.abs_diff(153) <= 1 && g == b && a == 255, "{r} {g} {b}");
    assert_eq!(shown(None), [255, 0, 0, 255]);
    // the composite itself (what's read, saved and picked from) keeps its colour
    assert_eq!(pixel(&canvas.read_composite(&gpu).unwrap(), 10, 5, 5)[..3], [255, 0, 0]);
}

#[test]
fn a_small_stamp_s_thin_shape_keeps_its_strength() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a shape that is an upright line, a sixteenth of its width across
    let n = procraft_engine::textures::TEXTURE_SIZE;
    let pixels: Vec<u8> = (0..n * n).map(|i| if (i % n).abs_diff(n / 2) < n / 32 { 255 } else { 0 }).collect();
    let laid = |filtering: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut brush = Brush::round_pen();
        brush.shape.source = procraft_engine::brush::Source::new(pixels.clone());
        brush.set_setting("shape_filtering", filtering);
        let mut s = StrokeStyle {
            rendering: Rendering::Strongest,
            ..StrokeStyle::for_brush(&brush, StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0, false)
        };
        canvas.use_sources(&gpu, &mut s, &brush);
        canvas.begin_stroke(doc.current(), s);
        // stamps 2 px across, a fifth of a pixel apart: each lays its line where it passes
        let stamps: Vec<Stamp> = (0..100).map(|k| dot(Vec2::new(22.0 + k as f32 * 0.2, 32.0), 1.0)).collect();
        canvas.add_stamps(&stamps);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (26..38).map(|x| pixel(&layer, 64, x, 32)[3]).min().unwrap()
    };
    // at the level the size alone would pick the line is averaged to almost nothing, which the
    // strongest stamp can't build past: no coarser than 8 texels a side a quarter of it stays, and
    // no coarser than 16 with classic filtering half
    let (improved, classic) = (laid(2.0), laid(1.0));
    assert!(improved.abs_diff(63) < 12 && classic.abs_diff(127) < 24, "{improved} {classic}");
}

#[test]
fn a_shape_fills_the_quad_that_reaches_past_its_stamp() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a full shape on a stamp 2 px across, in the middle of a pixel: the quad reaches 0.71 px past
    // it each way, so pixels 1.5 px off are laid and pixels 2 px off aren't; squashed to a sliver
    // the quad still reaches as far across it, and a shape's stamp too small to see still lays
    let n = procraft_engine::textures::TEXTURE_SIZE;
    let laid = |stamp: Stamp| {
        let mut doc = Document::new(16, 16);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut brush = Brush::round_pen();
        brush.shape.source = procraft_engine::brush::Source::new(vec![255; n * n]);
        let mut s = style(StrokeTool::Paint, 1.0);
        canvas.use_sources(&gpu, &mut s, &brush);
        canvas.begin_stroke(doc.current(), s);
        canvas.add_stamps(&[stamp]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (
            pixel(&layer, 16, 9, 8)[3],
            pixel(&layer, 16, 10, 8)[3],
            pixel(&layer, 16, 8, 9)[3],
            pixel(&layer, 16, 8, 8)[3],
        )
    };
    let whole = laid(dot(Vec2::new(8.5, 8.5), 1.0));
    assert!(whole.0 > 240 && whole.2 > 240, "{whole:?}");
    let far = laid(dot(Vec2::new(7.9, 8.5), 1.0));
    assert!(far.1 == 0 && far.0 > 240, "{far:?}");
    let sliver = laid(Stamp { roundness: 0.05, ..dot(Vec2::new(8.5, 8.5), 4.0) });
    assert!(sliver.2 < 5 && sliver.3 > 240, "{sliver:?}");
    let sliver = laid(Stamp { roundness: 0.05, ..dot(Vec2::new(8.5, 9.0), 4.0) });
    assert!(sliver.2 > 240, "{sliver:?}");
    let tiny = laid(dot(Vec2::new(8.6, 8.5), 0.02));
    assert!(tiny.3 > 240 && tiny.0 == 0, "{tiny:?}");
}

/// A driver stops work that runs too long, and the device with it. A long stroke goes to the GPU
/// in pieces, its redrawing at the end too, each of them laid as it would have been in one.
#[test]
fn a_stroke_sent_in_pieces_lays_what_it_would_in_one() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let stamps = |n: usize| -> Vec<Stamp> {
        (0..n)
            .map(|i| Stamp {
                time_ms: i as f64 * 3.0,
                ..Stamp::round(Vec2::new(20.0 + i as f32 * 0.6, 40.0 + (i as f32 * 0.2).sin() * 20.0), 9.0, 0.4)
            })
            .collect()
    };
    let wet = StrokeStyle {
        wet_pull: Some(0.85),
        dilution: 0.5,
        load: 0.1,
        ..StrokeStyle::new(StrokeTool::Paint, [0.9, 0.2, 0.1], 1.0)
    };
    let styles = [
        ("paint", StrokeStyle::new(StrokeTool::Paint, [0.1, 0.4, 0.9], 0.7)),
        ("erase", style(StrokeTool::Erase, 0.8)),
        ("smudge", StrokeStyle::new(StrokeTool::Smudge, [0.0; 3], 1.0)),
        ("wet paint", wet),
    ];
    for (name, stroke) in styles {
        let laid = |work: Option<u64>| {
            let mut doc = Document::new(128, 96);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            if let Some(work) = work {
                canvas.set_work_at_once(work);
            }
            // something to erase, smudge and mix with
            canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.5, 0.6, 0.2], 1.0));
            canvas.add_stamps(&(0..96).map(|y| dot(Vec2::new(64.0, y as f32), 18.0)).collect::<Vec<_>>());
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            let before = canvas.pieces_sent();
            // drawn as it comes, then again whole as a stroke's end does
            canvas.begin_stroke(doc.current(), stroke);
            canvas.add_stamps(&stamps(100));
            canvas.render(&gpu, &mut doc, None);
            canvas.replace_stamps(&stamps(140));
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            (canvas.read_layer(&gpu, doc.current()).unwrap(), canvas.pieces_sent() - before)
        };
        let (whole, sent) = laid(None);
        assert_eq!(sent, 0, "{name}: this little goes as one piece");
        let (cut, sent) = laid(Some(1));
        assert!(sent > 100, "{name}: {sent} pieces");
        assert!(whole == cut, "{name}: laid differently in pieces");
    }
}

/// A long stroke's end redraws all of it in one render: no more stamps go up at once than a
/// buffer holds (here 50), the rest in renders after it, and the stroke comes out the same, the
/// strokes after it too.
#[test]
fn a_stroke_of_more_stamps_than_one_upload_takes_is_laid_whole() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let stamps = |n: usize, y: f32| -> Vec<Stamp> {
        (0..n)
            .map(|i| Stamp {
                time_ms: i as f64 * 3.0,
                ..Stamp::round(Vec2::new(10.0 + i as f32 * 0.5, y + (i as f32 * 0.1).sin() * 12.0), 7.0, 0.35)
            })
            .collect()
    };
    let styles = [
        ("paint", StrokeStyle::new(StrokeTool::Paint, [0.1, 0.4, 0.9], 0.7)),
        ("smudge", StrokeStyle::new(StrokeTool::Smudge, [0.0; 3], 1.0)),
    ];
    for (name, stroke) in styles {
        let laid = |most: Option<u64>| {
            let mut doc = Document::new(128, 96);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            if let Some(most) = most {
                canvas.set_stamps_at_once(most);
            }
            canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.5, 0.6, 0.2], 1.0));
            canvas.add_stamps(&(0..96).map(|y| dot(Vec2::new(64.0, y as f32), 18.0)).collect::<Vec<_>>());
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            // drawn as it comes, then again whole as a stroke's end does: 220 stamps at once
            canvas.begin_stroke(doc.current(), stroke);
            canvas.add_stamps(&stamps(120, 30.0));
            canvas.render(&gpu, &mut doc, None);
            canvas.replace_stamps(&stamps(220, 30.0));
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            // and one after it
            canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.9, 0.1, 0.3], 1.0));
            canvas.add_stamps(&stamps(80, 70.0));
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            canvas.read_layer(&gpu, doc.current()).unwrap()
        };
        let whole = laid(None);
        assert!(whole.chunks(4).any(|p| p[3] > 0), "{name}: something laid");
        assert!(whole == laid(Some(50)), "{name}: laid differently 50 stamps at a time");
    }
}

/// Behind with a fast stroke, a frame finds a tip for each input event since the last: only the
/// last is ever seen, so the others are left out, and the stroke comes out the same.
#[test]
fn a_tip_taken_off_before_it_shows_is_not_drawn() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let laid = |frames: usize| {
        let mut doc = Document::new(128, 128);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.set_work_at_once(1);
        canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 0.6));
        for i in 0..60 {
            let at = Vec2::new(20.0 + i as f32, 40.0);
            canvas.add_stamps(&[dot(at, 6.0)]);
            canvas.set_tip(&[dot(at + Vec2::new(6.0, 12.0), 14.0), dot(at + Vec2::new(12.0, 16.0), 14.0)]);
            if i % frames == 0 {
                canvas.render(&gpu, &mut doc, None);
            }
        }
        canvas.render(&gpu, &mut doc, None);
        let sent = canvas.pieces_sent();
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        (canvas.read_layer(&gpu, doc.current()).unwrap(), sent)
    };
    // each event its own frame, then a frame every twenty
    let (each, sent_each) = laid(1);
    let (behind, sent_behind) = laid(20);
    assert!(each == behind, "the stroke came out differently");
    // in one frame, sixty stamps and at most the last tip's two: none of the others were sent
    assert!(sent_behind < sent_each / 2 + 8, "{sent_behind} pieces of {sent_each}");
}

/// What [`chalk_on_a_slow_gpu`]'s stroke came to: the frames shown while the pen was down, how long
/// a frame took (median) and how far behind the pen the line showed, ms (median, and the 95th
/// percentile), how long after the lift it was all laid, the work of its stamps laid to the work of
/// the stroke laid once, one in how many of its stamps the tip was laid with at the thinnest, and the
/// layer it left.
struct Chalked {
    frames: usize,
    apart_ms: f64,
    behind_ms: [f64; 2],
    after_ms: f64,
    work: f64,
    every: usize,
    layer: Vec<u8>,
}

/// The canvas [`chalk_on_a_slow_gpu`] draws on.
const CHALKED: (u32, u32) = (1600, 2000);

/// A brush `across` px wide, its stamps 1% of its size apart, drawn back and forth down the canvas for
/// 1.6 s at 4 px a millisecond, the last `held` ms of it (what its smoothing holds back and its end
/// taper reaches) its tip, on a GPU that takes `load` ms over the stamps of a millisecond of such a
/// stroke of a 229 px brush: in that
/// GPU's time, a frame beginning as it is done with the one before (and 60 a second at most), its
/// stamps' work at that rate and 4 ms more. How far the line shows is read from each frame's
/// picture. `paced`: the tip laid as it is now, else whole each frame and left queued as it was.
fn chalk_on_a_slow_gpu(gpu: &Gpu, style: StrokeStyle, (across, load, held): (f32, f64, f64), paced: bool) -> Chalked {
    const FRAME_MS: f64 = 1000.0 / 60.0;
    const SPEED: f32 = 4.0;
    let step = across * 0.01;
    const LASTS: f64 = 1600.0;
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let (_screen, view) = window_target(gpu, CHALKED, format);
    let target = || shown_on(&view, format, CHALKED, procraft_engine::geom::Affine::IDENTITY, None);
    let mut doc = Document::new(CHALKED.0, CHALKED.1);
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    let erase = style.tool == StrokeTool::Erase;
    if erase {
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.0; 3], 1.0));
        canvas.add_stamps(&[Stamp::round(Vec2::new(800.0, 1000.0), 1500.0, 1.0)]);
        canvas.end_stroke();
    }
    canvas.render(gpu, &mut doc, Some(target()));
    canvas.set_own_tips_paced(paced);
    // back and forth, each way well clear of the last: the line shows up to one place along it
    let place = |along: f32| {
        let (wide, down) = (1300.0f32, 260.0f32);
        let way = (along / (wide + down)).floor();
        let on = along - way * (wide + down);
        let x = on.min(wide);
        Vec2::new(150.0 + if way as i32 % 2 == 0 { x } else { wide - x }, 150.0 + way * down + (on - wide).max(0.0))
    };
    let count = |ms: f64| ((ms.max(0.0) as f32 * SPEED) / step) as usize;
    let total = count(LASTS);
    let stamp = |i: usize, end: usize| {
        let along = i as f32 * step;
        let thin = if end == usize::MAX { 1.0 } else { ((end - i) as f32 * step / 300.0).clamp(0.1, 1.0).sqrt() };
        Stamp {
            distance: along,
            time_ms: f64::from(along / SPEED),
            ..Stamp::round(place(along), across * 0.5 * thin, 0.35)
        }
    };
    let work_of = |n: f64, across: f64| n * ((across * std::f64::consts::SQRT_2).powi(2) + 1024.0);
    let rate = work_of(f64::from(SPEED / 2.29), 229.0) / load;
    canvas.set_dry_paced(true, Some(rate));
    canvas.begin_stroke(doc.current(), style);
    // how far along it the line shows: the last of its stamps' places painted
    let painted = |canvas: &Canvas, i: usize| {
        let at = place(i as f32 * step);
        (canvas.read_composite_pixel(gpu, at.x as u32, at.y as u32).unwrap()[0] < 235) != erase
    };
    let (mut now, mut gpu_ms, mut given, mut work, mut every) = (FRAME_MS, 0.0f64, 0usize, 0u64, 1usize);
    let (mut shown, mut apart) = (Vec::<(f64, usize)>::new(), Vec::new());
    while now < LASTS {
        let (kept, end) = (count(now - held), count(now));
        canvas.add_stamps(&(given..kept).map(|i| stamp(i, usize::MAX)).collect::<Vec<_>>());
        given = kept.max(given);
        canvas.set_tip(&(given..end).map(|i| stamp(i, end)).collect::<Vec<_>>());
        canvas.frame_waited_for_gpu(gpu_ms > FRAME_MS);
        canvas.render(gpu, &mut doc, Some(target()));
        work += canvas.last_render().dry;
        every = every.max(canvas.tip_thinned());
        gpu_ms = 4.0 + canvas.last_render().dry as f64 / rate;
        // (the line's end, thinned to nothing by its taper, a little short of the pen)
        let (mut lo, mut hi) = (0, end);
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if painted(&canvas, mid) { lo = mid } else { hi = mid - 1 }
        }
        shown.push((now + gpu_ms, lo));
        apart.push(gpu_ms.max(FRAME_MS));
        now += gpu_ms.max(FRAME_MS);
    }
    // the pen lifts: the rest of it laid for good, its end tapered
    canvas.end_with(&(given..total).map(|i| stamp(i, total)).collect::<Vec<_>>());
    canvas.end_stroke();
    let lifted = now;
    loop {
        canvas.render(gpu, &mut doc, Some(target()));
        work += canvas.last_render().dry;
        now += (4.0 + canvas.last_render().dry as f64 / rate).max(FRAME_MS);
        if !canvas.catching_up() && !canvas.relaying() && !canvas.lays_over_frames() {
            break;
        }
    }
    let after_ms = now - lifted;
    // each millisecond of the stroke: how long until a frame shows the line as far (within 20 px of
    // the place, which its taper thins away)
    let mut behind: Vec<f64> = (100..LASTS as usize)
        .step_by(5)
        .map(|t| {
            let want = count(t as f64).saturating_sub((20.0 / step) as usize);
            shown.iter().find(|s| s.1 >= want).map_or(now, |s| s.0) - t as f64
        })
        .collect();
    behind.sort_by(f64::total_cmp);
    apart.sort_by(f64::total_cmp);
    canvas.set_dry_paced(true, None);
    canvas.render_finished(gpu, &mut doc);
    Chalked {
        frames: shown.len(),
        apart_ms: apart[apart.len() / 2],
        behind_ms: [behind[behind.len() / 2], behind[behind.len() * 95 / 100]],
        after_ms,
        work: work as f64 / work_of(total as f64, f64::from(across)),
        every,
        layer: canvas.read_layer(gpu, doc.current()).unwrap(),
    }
}

/// A phone's Adreno 710 and a big chalk brush, 229 px across and smoothed by 82% (Discord): 8 frames a
/// second, and up to 2.8 s more to lay after the lift, the GPU at the stamps of the stroke's own tip
/// nearly all that while. Each frame laid the last 150 ms of the stroke anew as its tip; and the tip
/// left over by a frame that ran out of its share, cut in pieces, was laid whole before the next,
/// which took its place. On a GPU that slow (0.42 ms of its time over a millisecond of the stroke, as
/// that log's after-lift times have it, and half) the line now shows less than 60 ms behind the pen
/// (median) at 30 frames a second and more, all laid within 150 ms of the lift; the stroke comes out
/// the same. Painted over and kept strongest, erased, and at that log's smaller sizes, no further
/// behind than it was. A GPU that keeps up lays the tip whole, as ever; and a stroke with nothing held
/// back (no taper, no smoothing) has no tip, and costs what it did to the stamp. Printed: each, as it
/// was and as it is.
#[test]
fn a_big_smoothed_brush_on_a_slow_gpu_shows_under_the_pen() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let paint =
        |rendering| StrokeStyle { rendering, hardness: 0.6, ..StrokeStyle::new(StrokeTool::Paint, [0.0; 3], 1.0) };
    let over = paint(Rendering::BuildUp);
    let erase = StrokeStyle { tool: StrokeTool::Erase, ..over };
    let mut wrong = Vec::new();
    for (name, style, (across, load, held), slow) in [
        ("229 px painted over, 0.42 ms a ms", over, (229.0, 0.42, 150.0), true),
        ("229 px painted over, 0.5 ms a ms", over, (229.0, 0.5, 150.0), true),
        ("229 px kept strongest, 0.5 ms a ms", paint(Rendering::Strongest), (229.0, 0.5, 150.0), true),
        ("229 px erased, 0.5 ms a ms", erase, (229.0, 0.5, 150.0), true),
        ("111 px painted over, the same GPU", over, (111.0, 0.5, 150.0), true),
        ("22 px painted over, the same GPU", over, (22.0, 0.5, 150.0), true),
        ("229 px, a GPU ten times as fast", over, (229.0, 0.05, 150.0), false),
        ("229 px, nothing held back, 0.5 ms a ms", over, (229.0, 0.5, 0.0), false),
    ] {
        let was = chalk_on_a_slow_gpu(&gpu, style, (across, load, held), false);
        let is = chalk_on_a_slow_gpu(&gpu, style, (across, load, held), true);
        for (when, c) in [("was", &was), ("is", &is)] {
            println!(
                "{name}, as it {when}: {} frames, {:.0} ms apart; the line {:.0} ms behind the pen (95%: {:.0}), all \
                 laid {:.0} ms after the lift; {:.2} times the stroke's work; its tip one stamp in {} at the thinnest",
                c.frames, c.apart_ms, c.behind_ms[0], c.behind_ms[1], c.after_ms, c.work, c.every
            );
        }
        let differ = was.layer.iter().zip(&is.layer).filter(|(a, b)| a != b).count();
        let mut check = |ok: bool, what: &str| {
            if !ok {
                wrong.push(format!("{name}: {what}"));
            }
        };
        check(differ == 0, &format!("{differ} bytes of the stroke apart"));
        check(is.behind_ms[0] <= was.behind_ms[0] + 1.0, "further behind the pen than it was");
        if slow {
            check(is.behind_ms[0] < 60.0 && is.behind_ms[1] < 100.0, "the line shows far behind the pen");
            check(is.apart_ms < 35.0, "few frames");
            check(is.after_ms < 150.0, "long in laying after the lift");
        } else {
            check(is.every == 1, "its tip thinned for nothing");
            check((is.frames, is.work) == (was.frames, was.work), "other work than it was");
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("; "));
}

/// A stroke's tip laid thinner is laid whole once the pen rests; and the stroke ended, undone or let go
/// from there: ended it comes out as laid whole, undone or let go it leaves the picture as it was
/// before it, and the next stroke's tip shows.
#[test]
fn a_stroke_goes_on_as_ever_from_a_tip_laid_thinner() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let size = (900u32, 400u32);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let (_screen, view) = window_target(&gpu, size, format);
    let target = || shown_on(&view, format, size, procraft_engine::geom::Affine::IDENTITY, None);
    let stamps = |from: usize, to: usize| -> Vec<Stamp> {
        (from..to)
            .map(|i| Stamp {
                distance: i as f32 * 2.0,
                ..Stamp::round(Vec2::new(120.0 + i as f32 * 2.0, 200.0), 90.0, 0.2)
            })
            .collect()
    };
    let run = |slow: bool, lets_go: bool, rests: bool| {
        let mut doc = Document::new(size.0, size.1);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
        canvas.add_stamps(&[dot(Vec2::new(300.0, 200.0), 60.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, Some(target()));
        let before = canvas.read_composite(&gpu).unwrap();
        canvas.set_own_tips_paced(slow);
        canvas.set_dry_paced(true, slow.then_some(2e4));
        canvas.begin_stroke(doc.current(), StrokeStyle { hardness: 0.5, ..style(StrokeTool::Paint, 0.6) });
        let mut every = 1;
        for frame in 0..6usize {
            canvas.add_stamps(&stamps(frame * 12, frame * 12 + 12));
            canvas.set_tip(&stamps(frame * 12 + 12, frame * 12 + 160));
            canvas.frame_waited_for_gpu(slow);
            canvas.render(&gpu, &mut doc, Some(target()));
            every = every.max(canvas.tip_thinned());
        }
        // the pen rests: the tip laid whole soon after, and no frame asked for after that
        let rested = rests.then(|| {
            while canvas.catching_up() {
                canvas.render(&gpu, &mut doc, Some(target()));
            }
            assert_eq!(canvas.tip_rests_at().is_some(), canvas.tip_thinned() > 1, "a frame for a whole tip");
            std::thread::sleep(std::time::Duration::from_millis(120));
            canvas.render(&gpu, &mut doc, Some(target()));
            while canvas.catching_up() {
                canvas.render(&gpu, &mut doc, Some(target()));
            }
            assert!(canvas.tip_thinned() == 1 && canvas.tip_rests_at().is_none(), "at rest, still laid thinner");
            canvas.read_composite(&gpu).unwrap()
        });
        assert!(rests || !slow || canvas.tip_thinned() > 2, "its tip isn't laid thinner as it ends");
        if lets_go {
            canvas.cancel_stroke();
        } else {
            canvas.end_with(&stamps(72, 200));
            canvas.end_stroke();
        }
        for _ in 0..200 {
            canvas.render(&gpu, &mut doc, Some(target()));
        }
        let ended = canvas.read_composite(&gpu).unwrap();
        if !lets_go {
            canvas.undo();
            canvas.render(&gpu, &mut doc, Some(target()));
        }
        let back = canvas.read_composite(&gpu).unwrap();
        canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
        canvas.set_tip(&[dot(Vec2::new(700.0, 60.0), 20.0)]);
        canvas.render(&gpu, &mut doc, Some(target()));
        let next = pixel(&canvas.read_composite(&gpu).unwrap(), size.0, 700, 60);
        (every, before, ended, back, next, rested)
    };
    let (_, _, whole, _, _, rested_whole) = run(false, false, true);
    let (_, _, ended, _, _, rested) = run(true, false, true);
    assert!(rested.is_some() && rested == rested_whole, "the pen at rest, its tip shows otherwise than whole");
    assert!(ended == whole, "ended after a rest, it came out otherwise");
    let (every, before, ended, back, next, _) = run(true, false, false);
    assert!(every > 2, "its tip was laid one stamp in {every}: nothing to see here");
    assert!(ended == whole, "ended, it came out otherwise");
    assert!(ended != before, "it laid nothing");
    assert!(back == before, "undone, it left something");
    assert_eq!(next, [0, 0, 0, 255], "the next stroke's tip doesn't show");
    let (every, before, _, back, next, _) = run(true, true, false);
    assert!(every > 2 && back == before, "let go, it left something (one stamp in {every})");
    assert_eq!(next, [0, 0, 0, 255], "the next stroke's tip doesn't show");
}

/// A tip laid thinner on a GPU that is behind looks much as the whole one: one stamp in so many, each
/// as strong as those it stands for, over a shape and a soft round tip, painted over, kept strongest
/// and built up by the stroke's rule; with a symmetry's copies each thinned alike. Printed: how far
/// apart the two are, in levels of 255 (the mean over what the tip paints, and the 99th percentile).
#[test]
fn a_tip_laid_thinner_looks_much_as_the_whole_one() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let size = (1200u32, 500u32);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let (_screen, view) = window_target(&gpu, size, format);
    let target = || shown_on(&view, format, size, procraft_engine::geom::Affine::IDENTITY, None);
    let style = |rendering, shape| StrokeStyle {
        rendering,
        shape,
        hardness: 0.4,
        ..StrokeStyle::new(StrokeTool::Paint, [0.0; 3], 1.0)
    };
    let grained = |rendering| StrokeStyle {
        grain: Some(0),
        grain_mode: procraft_engine::brush::GrainMode::Moving,
        grain_depth: 1.0,
        opacity: 0.5,
        ..style(rendering, Some(0))
    };
    let drawn = |style: StrokeStyle, (copies, alpha): (usize, f32), slow: bool| {
        let mut doc = Document::new(size.0, size.1);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.render(&gpu, &mut doc, Some(target()));
        // (a GPU that falls behind every frame, and none of whose tips is cheap; or the tip laid whole)
        canvas.set_own_tips_paced(slow);
        canvas.set_dry_paced(true, slow.then_some(1e5));
        canvas.begin_stroke(doc.current(), style);
        let stamps = |from: usize, to: usize, end: Option<usize>| -> Vec<Stamp> {
            (from..to)
                .flat_map(|i| {
                    let along = i as f32 * 2.0;
                    let left = end.map_or(1.0, |end| ((end - i) as f32 / 120.0).clamp(0.1, 1.0).sqrt());
                    (0..copies).map(move |copy| Stamp {
                        distance: along,
                        copy: copy as _,
                        angle: i as f32 * 0.7,
                        transfer: 0.8,
                        ..Stamp::round(
                            Vec2::new(150.0 + along, if copy == 0 { 130.0 } else { 370.0 }),
                            90.0 * left,
                            alpha,
                        )
                    })
                })
                .collect()
        };
        for frame in 0..12usize {
            let (from, to) = (frame * 16, frame * 16 + 16);
            canvas.add_stamps(&stamps(from, to, None));
            canvas.set_tip(&stamps(to, to + 200, Some(to + 200)));
            canvas.frame_waited_for_gpu(slow);
            canvas.render(&gpu, &mut doc, Some(target()));
        }
        while canvas.catching_up() {
            canvas.render(&gpu, &mut doc, Some(target()));
        }
        (canvas.read_composite(&gpu).unwrap(), canvas.tip_thinned())
    };
    let mut wrong = Vec::new();
    for (name, style, copies) in [
        ("a soft round tip painted over", style(Rendering::BuildUp, None), (1usize, 0.2f32)),
        ("a shape painted over", style(Rendering::BuildUp, Some(0)), (1, 0.2)),
        ("a shape painted over, two copies", style(Rendering::BuildUp, Some(0)), (2, 0.2)),
        ("a faint shape with a grain painted over", grained(Rendering::BuildUp), (1, 0.03)),
        ("a shape with a grain painted over", grained(Rendering::BuildUp), (1, 0.4)),
        ("a shape kept strongest", style(Rendering::Strongest, Some(0)), (1, 0.2)),
        ("a shape with a grain kept strongest", grained(Rendering::Strongest), (1, 0.6)),
        ("a shape built up by its rule", style(Rendering::Gradual, Some(0)), (1, 0.2)),
        ("a shape towards its transfer", style(Rendering::Capped, Some(0)), (1, 0.2)),
    ] {
        let by_rule = matches!(style.rendering, Rendering::Gradual | Rendering::Capped);
        let ((whole, one), (thinner, every)) = (drawn(style, copies, false), drawn(style, copies, true));
        // where the tip is: past the stamps laid for good
        let mut apart: Vec<u8> = (0..size.1)
            .flat_map(|y| (560..size.0).map(move |x| (x, y)))
            .filter_map(|(x, y)| {
                let (a, b) = (pixel(&whole, size.0, x, y)[0], pixel(&thinner, size.0, x, y)[0]);
                (a < 250 || b < 250).then(|| a.abs_diff(b))
            })
            .collect();
        apart.sort_unstable();
        let mean = apart.iter().map(|&a| f64::from(a)).sum::<f64>() / apart.len().max(1) as f64;
        let far = apart.get(apart.len() * 99 / 100).copied().unwrap_or(0);
        println!(
            "{name}: one stamp in {every}; {mean:.1} levels apart on average over {} pixels, 99% within {far}",
            apart.len()
        );
        // (one laid by its rule takes its strength whole: not as close along a soft edge)
        let close = if by_rule { 14.0 } else { 8.0 };
        if one != 1 || every < 4 || mean > close || far > 64 || apart.len() < 10_000 {
            wrong.push(format!("{name}: 1 in {every} (whole: {one}), {mean:.1} apart, 99% within {far}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("; "));
}

/// A stroke redrawn at its end goes to the GPU as many pieces however it was drawn, and a stamp
/// reaching past the canvas counts only for what it covers on it.
#[test]
fn a_long_stroke_of_large_stamps_is_more_than_one_piece() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(1024, 1024);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let across =
        |n: usize| -> Vec<Stamp> { (0..n).map(|i| dot(Vec2::new(512.0, 300.0 + (i % 400) as f32), 300.0)).collect() };
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 0.5));
    canvas.replace_stamps(&across(4000));
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    assert!(canvas.pieces_sent() >= 16, "{} pieces", canvas.pieces_sent());
    assert!(pixel(&canvas.read_layer(&gpu, doc.current()).unwrap(), 1024, 512, 512)[3] > 100);
    // the same stamps all off the canvas are next to nothing
    let sent = canvas.pieces_sent();
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 0.5));
    canvas.replace_stamps(&(0..4000).map(|_| dot(Vec2::new(-400.0, -400.0), 300.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(canvas.pieces_sent(), sent);
}

#[test]
fn a_hard_round_tip_s_thinnest_line_keeps_close_to_its_size() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // the ink across a line of hard round stamps (pixels of full paint, wherever the line falls
    // on the pixels), laid as a stroke spaces them
    let ink = |radius: f32, gap: f32| {
        let offsets = [0.0, 0.25, 0.5, 0.75];
        let total: f32 = offsets
            .iter()
            .map(|&off| {
                let mut doc = Document::new(64, 64);
                let mut canvas = Canvas::new(&gpu, &doc).unwrap();
                let mut s = style(StrokeTool::Paint, 1.0);
                s.hardness = 0.98;
                canvas.begin_stroke(doc.current(), s);
                let stamps: Vec<Stamp> = (0..)
                    .map(|i| 8.0 + i as f32 * gap)
                    .take_while(|&x| x < 56.0)
                    .map(|x| dot(Vec2::new(x, 32.0 + off), radius))
                    .collect();
                canvas.add_stamps(&stamps);
                canvas.end_stroke();
                canvas.render(&gpu, &mut doc, None);
                let px = canvas.read_composite(&gpu).unwrap();
                (16..48).map(|y| f32::from(255 - pixel(&px, 64, 32, y)[0]) / 255.0).sum::<f32>()
            })
            .sum();
        total / offsets.len() as f32
    };
    // the least tip (half a pixel across) lays a line about one and a half pixels of paint, not
    // the two and a quarter a tip reaching as far as a big one's would
    let least = ink(0.25, 0.6);
    assert!(least > 1.2 && least < 1.8, "{least}");
    // from about 6 px across a line is as wide as before: d + 1.5 or so
    let wide = ink(4.0, 1.35);
    assert!((wide - 9.5).abs() < 0.3, "{wide}");
}

#[test]
fn each_stamp_draws_with_its_own_tip_from_the_stroke_s_set() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(128, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // two tips: a whole square, and its left half only
    let side = 32_usize;
    let whole = vec![255_u8; side * side];
    let half: Vec<u8> = (0..side * side).map(|i| if i % side < side / 2 { 255 } else { 0 }).collect();
    for rule in [None, Some(Rendering::Capped)] {
        let mut style = style(StrokeTool::Paint, 1.0);
        if let Some(r) = rule {
            style.rendering = r;
        }
        canvas.use_tip_set(&gpu, &mut style, 0x5e7, side as u32, &[&whole, &half], TipKind::Mask);
        assert_eq!(style.full_shape, Some(0x5e7));
        let layer = doc.add_layer();
        canvas.render(&gpu, &mut doc, None);
        canvas.begin_stroke(layer, style);
        let first = Stamp { tip: 0, ..Stamp::round(Vec2::new(32.0, 32.0), 16.0, 1.0) };
        let second = Stamp { tip: 1, ..Stamp::round(Vec2::new(96.0, 32.0), 16.0, 1.0) };
        canvas.add_stamps(&[first, second]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let px = canvas.read_layer(&gpu, layer).unwrap();
        let a = |x: u32| pixel(&px, 128, x, 32)[3];
        // the first whole, the second its left half (a tip past the set's last is its last)
        assert!(a(24) > 240 && a(40) > 240, "{rule:?}: {} {}", a(24), a(40));
        assert!(a(88) > 240 && a(104) < 16, "{rule:?}: {} {}", a(88), a(104));
    }
}

#[test]
fn a_tip_s_kind_colours_its_stamps_and_a_threshold_makes_them_hard() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let side = 32_usize;
    // one picture of a colour all over, opaque; drawn with a blue brush and a white secondary
    let tip = |rgba: [u8; 4]| rgba.repeat(side * side);
    let mut laid = |kind: TipKind, picture: &[u8], stamp: Stamp| {
        let mut s = style(StrokeTool::Paint, 1.0);
        s.color = [0.0, 0.0, 1.0];
        s.secondary = [1.0, 1.0, 1.0];
        canvas.use_tip_set(&gpu, &mut s, 0x7a0 + kind as u64 + u64::from(picture[0]), side as u32, &[picture], kind);
        assert_eq!(s.tip_kind, kind);
        let layer = doc.add_layer();
        canvas.render(&gpu, &mut doc, None);
        canvas.begin_stroke(layer, s);
        canvas.add_stamps(&[stamp]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        pixel(&canvas.read_layer(&gpu, layer).unwrap(), 64, 32, 32)
    };
    let stamp = Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0);
    // a picture in its own colour: red, whatever the brush's
    let red = laid(TipKind::Picture, &tip([255, 0, 0, 255]), stamp);
    assert!(red[0] > 240 && red[2] < 16 && red[3] > 240, "{red:?}");
    // a lightness map: a middle grey keeps the brush's blue; white makes it white; at no strength
    // white keeps it too
    let mid = laid(TipKind::Lightness, &tip([128, 128, 128, 255]), stamp);
    assert!(mid[2] > 240 && mid[0] < 16, "{mid:?}");
    let white = laid(TipKind::Lightness, &tip([255, 255, 255, 255]), stamp);
    assert!(white[0] > 240 && white[1] > 240 && white[2] > 240, "{white:?}");
    let weak = laid(TipKind::Lightness, &tip([254, 254, 254, 255]), Stamp { lightness: 0.0, ..stamp });
    assert!(weak[2] > 240 && weak[0] < 16, "{weak:?}");
    // a gradient map: black the colour, white the secondary, between them between
    let gradient = laid(TipKind::Gradient, &tip([128, 128, 128, 255]), stamp);
    assert!(gradient[0].abs_diff(128) <= 8 && gradient[2] > 240, "{gradient:?}");
    // a texture's grey as the colour's lightness: a middle grey keeps it, white whitens it
    let textured = |grey: u8, rule: u32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut s = style(StrokeTool::Paint, 1.0);
        s.color = [0.0, 0.0, 1.0];
        s.secondary = [1.0, 1.0, 1.0];
        canvas.use_full_grain(
            &gpu,
            &mut s,
            0x9e0 + u64::from(grey) + u64::from(rule),
            side as u32,
            &vec![grey; side * side],
        );
        s.grain_mode = procraft_engine::brush::GrainMode::Moving;
        s.grain_scale = 32.0;
        s.grain_depth = 1.0;
        s.grain_blend = rule;
        let layer = doc.add_layer();
        canvas.render(&gpu, &mut doc, None);
        canvas.begin_stroke(layer, s);
        canvas.add_stamps(&[Stamp {
            grain_offset: Vec2::new(32.0, 32.0),
            ..Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0)
        }]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        pixel(&canvas.read_layer(&gpu, layer).unwrap(), 64, 32, 32)
    };
    let kept = textured(128, 46);
    assert!(kept[2] > 240 && kept[0] < 16 && kept[3] > 240, "{kept:?}");
    let whitened = textured(255, 46);
    assert!(whitened[0] > 240 && whitened[1] > 240, "{whitened:?}");
    // its grey a colour between the colour and the secondary
    let between = textured(128, 47);
    assert!(between[0].abs_diff(128) <= 10 && between[2] > 240 && between[3] > 240, "{between:?}");
    // a soft mask a third there: as it is, then hard under a threshold below it, and gone under
    // one above it (none of it within its soft share)
    let third = vec![85_u8; side * side];
    let soft = laid(TipKind::Mask, &third, stamp);
    assert!(soft[3].abs_diff(85) <= 4, "{soft:?}");
    let hard = laid(TipKind::Mask, &third, Stamp { threshold: [0.8, 0.0], ..stamp });
    assert!(hard[3] > 250, "{hard:?}");
    let gone = laid(TipKind::Mask, &third, Stamp { threshold: [0.5, 0.0], ..stamp });
    assert!(gone[3] < 4, "{gone:?}");
    let kept = laid(TipKind::Mask, &third, Stamp { threshold: [0.5, 0.8], ..stamp });
    assert!(kept[3].abs_diff(85) <= 4, "{kept:?}");
}

#[test]
fn a_texture_rule_takes_a_dab_s_paint_by_its_strength() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // a texture half there, laid over the whole stamp: multiplied by strength (32), subtracted (33)
    let side = 64_usize;
    let grey = vec![128_u8; side * side];
    let laid = |canvas: &mut Canvas, doc: &mut Document, rule: u32, strength: f32| {
        let mut s = style(StrokeTool::Paint, 1.0);
        canvas.use_full_grain(&gpu, &mut s, 0x7e7 + u64::from(rule), side as u32, &grey);
        s.grain_mode = procraft_engine::brush::GrainMode::Moving;
        s.grain_scale = 64.0;
        s.grain_depth = 1.0;
        s.grain_blend = rule;
        let layer = doc.add_layer();
        canvas.render(&gpu, doc, None);
        canvas.begin_stroke(layer, s);
        let stamp = Stamp { grain_depth: strength, ..Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0) };
        canvas.add_stamps(&[Stamp { grain_offset: stamp.center, ..stamp }]);
        canvas.end_stroke();
        canvas.render(&gpu, doc, None);
        pixel(&canvas.read_layer(&gpu, layer).unwrap(), 64, 32, 32)[3]
    };
    // a half: multiplied at full strength, half the paint; at half strength a quarter
    assert!(laid(&mut canvas, &mut doc, 32, 1.0).abs_diff(128) <= 4);
    assert!(laid(&mut canvas, &mut doc, 32, 0.5).abs_diff(64) <= 4);
    // subtracted at full strength: half left; at half strength, the strength's shortfall too
    assert!(laid(&mut canvas, &mut doc, 33, 1.0).abs_diff(127) <= 4);
    assert!(laid(&mut canvas, &mut doc, 33, 0.5) <= 4);
    // softly, half strength takes half the texture: all but a quarter left
    assert!(laid(&mut canvas, &mut doc, 33 + 16, 0.5).abs_diff(191) <= 4);
}

#[test]
fn a_paper_takes_paint_in_its_hollows_shows_in_the_background_and_changes_nothing_when_none() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a tile whose left half is a hollow and right half a peak: across a canvas pixel a tile
    // pixel wide, its columns 0 to 127 hollow and 128 to 255 peak
    let n = TEXTURE_SIZE;
    let tile: Vec<u8> = (0..n * n).map(|i| if i % n < n / 2 { 0 } else { 255 }).collect();
    let paper = |strength: f32, depth: f32, colour: Option<[f32; 3]>| procraft_gpu::CanvasPaper {
        tile: tile.clone(),
        strength,
        scale: 1.0,
        depth,
        tooth: 0.0,
        colour,
    };
    // a stroke across the canvas (painted, or erased from black), what it laid and the canvas
    let laid = |paper: Option<&procraft_gpu::CanvasPaper>, tool: StrokeTool| {
        let mut doc = Document::new(256, 16);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        if tool == StrokeTool::Erase {
            canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
            canvas.add_stamps(&(0..33).map(|k| dot(Vec2::new(k as f32 * 8.0, 8.0), 12.0)).collect::<Vec<_>>());
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
        }
        canvas.set_paper(&gpu, paper);
        canvas.begin_stroke(doc.current(), style(tool, 1.0));
        canvas.add_stamps(&(0..33).map(|k| dot(Vec2::new(k as f32 * 8.0, 8.0), 6.0)).collect::<Vec<_>>());
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        (canvas.read_layer(&gpu, doc.current()).unwrap(), canvas.read_composite(&gpu).unwrap())
    };
    for tool in [StrokeTool::Paint, StrokeTool::Erase] {
        let (plain, plain_canvas) = laid(None, tool);
        // a paper that takes nothing (strength 0, flat background) changes not a pixel
        let (flat, flat_canvas) = laid(Some(&paper(0.0, 0.0, None)), tool);
        assert!(plain == flat && plain_canvas == flat_canvas, "{tool:?}");
        // a strong one: the hollows take three quarters of the paint, the peaks none
        let (taken, _) = laid(Some(&paper(0.75, 0.0, None)), tool);
        let (hollow, peak) = (pixel(&taken, 256, 60, 8), pixel(&taken, 256, 190, 8));
        assert_eq!(peak, pixel(&plain, 256, 190, 8), "{tool:?}");
        let before = f32::from(pixel(&plain, 256, 60, 8)[3]);
        let expected = match tool {
            // a quarter of what the eraser took is taken
            StrokeTool::Erase => 255.0 - (255.0 - before) * 0.25,
            _ => before * 0.25,
        };
        assert!((f32::from(hollow[3]) - expected).abs() <= 3.0, "{tool:?}: {hollow:?}, not {expected}");
        assert!(before > 200.0 || tool == StrokeTool::Erase, "{before}");
    }
    // shown under the art: its colour, its hollows darker as deep as it says; hidden with the
    // background
    let mut doc = Document::new(256, 16);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.set_paper(&gpu, Some(&paper(0.0, 0.5, Some([1.0, 0.0, 0.0]))));
    canvas.render(&gpu, &mut doc, None);
    let shown = canvas.read_composite(&gpu).unwrap();
    assert_eq!(pixel(&shown, 256, 190, 8), [255, 0, 0, 255]);
    let hollow = pixel(&shown, 256, 60, 8);
    assert!(hollow[0].abs_diff(128) <= 1 && hollow[1] == 0 && hollow[3] == 255, "{hollow:?}");
    canvas.set_paper(&gpu, None);
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_composite(&gpu).unwrap(), 256, 60, 8), [255, 255, 255, 255]);
}

#[test]
fn wet_paint_takes_the_paper_as_dry_paint_does_and_a_smudge_moves_paint_as_it_did() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a tile whose left half is a hollow and right half a peak, a canvas pixel a tile pixel: its
    // columns 0 to 127 hollow and 128 to 255 peak
    let n = TEXTURE_SIZE;
    let tile: Vec<u8> = (0..n * n).map(|i| if i % n < n / 2 { 0 } else { 255 }).collect();
    let paper = |strength: f32, tooth: f32| procraft_gpu::CanvasPaper {
        tile: tile.clone(),
        strength,
        scale: 1.0,
        depth: 0.0,
        tooth,
        colour: None,
    };
    // a wet stamp over the hollow (60, 32) and one over the peak (190, 32), as wet as `wetness`:
    // what each laid there
    let laid = |paper: Option<&procraft_gpu::CanvasPaper>, wetness: f32| {
        let mut doc = Document::new(256, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.set_paper(&gpu, paper);
        let style =
            StrokeStyle { wet_pull: Some(0.5), wetness, ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0) };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[
            Stamp::round(Vec2::new(60.0, 32.0), 20.0, 1.0),
            Stamp::round(Vec2::new(190.0, 32.0), 20.0, 1.0),
        ]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (pixel(&layer, 256, 60, 32)[3], pixel(&layer, 256, 190, 32)[3])
    };
    let (hollow, peak) = laid(None, 1.0);
    assert!(hollow > 250 && peak > 250, "{hollow} {peak}");
    // a paper that takes nothing changes not a pixel
    assert_eq!(laid(Some(&paper(0.0, 0.0)), 1.0), (hollow, peak));
    // a strong one: the hollow takes three quarters of the paint, the peak none, as a dry stroke's
    let (taken, kept) = laid(Some(&paper(0.75, 0.0)), 1.0);
    assert!(taken.abs_diff(64) <= 4 && kept == peak, "{taken} {kept}");
    // half as wet: a quarter of its half
    let (half, _) = laid(None, 0.5);
    let (taken, _) = laid(Some(&paper(0.75, 0.0)), 0.5);
    assert!(half.abs_diff(128) < 6 && taken.abs_diff(32) <= 4, "{half} {taken}");
    // with all its tooth, only where the paper stands above its strength: none in the hollow
    let (taken, kept) = laid(Some(&paper(0.5, 1.0)), 1.0);
    assert!(taken <= 2 && kept == peak, "{taken} {kept}");
    // a smudge moves what is there as it did, paper or not
    let smudged = |paper: Option<&procraft_gpu::CanvasPaper>| {
        let mut doc = Document::new(256, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
        canvas.add_stamps(&[dot(Vec2::new(60.0, 32.0), 16.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.set_paper(&gpu, paper);
        canvas.begin_stroke(doc.current(), style(StrokeTool::Smudge, 1.0));
        canvas.add_stamps(&(0..12).map(|k| dot(Vec2::new(60.0 + k as f32 * 4.0, 32.0), 12.0)).collect::<Vec<_>>());
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.read_layer(&gpu, doc.current()).unwrap()
    };
    assert!(smudged(None) == smudged(Some(&paper(0.75, 0.0))), "the smudge tool takes no paper");
}

#[test]
fn a_paper_s_tooth_takes_paint_only_above_its_strength_and_none_leaves_it_as_it_was() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a tile whose left half stands at .3 and right half at .7
    let n = TEXTURE_SIZE;
    let tile: Vec<u8> = (0..n * n).map(|i| if i % n < n / 2 { 77 } else { 179 }).collect();
    let paper = |tooth: f32| procraft_gpu::CanvasPaper {
        tile: tile.clone(),
        strength: 0.5,
        scale: 1.0,
        depth: 0.0,
        tooth,
        colour: None,
    };
    // a stroke across the canvas: what it laid, and its alpha over the low half and the high half
    let laid = |paper: Option<&procraft_gpu::CanvasPaper>| {
        let mut doc = Document::new(256, 16);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.set_paper(&gpu, paper);
        canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
        canvas.add_stamps(&(0..33).map(|k| dot(Vec2::new(k as f32 * 8.0, 8.0), 6.0)).collect::<Vec<_>>());
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        let (low, high) = (f32::from(pixel(&layer, 256, 60, 8)[3]), f32::from(pixel(&layer, 256, 190, 8)[3]));
        (layer, low, high)
    };
    let (_, plain_low, plain_high) = laid(None);
    assert!(plain_low > 200.0 && plain_high > 200.0, "{plain_low} {plain_high}");
    // `got` within 3 levels of `share` of what was laid with no paper
    let near = |got: f32, plain: f32, share: f32| (got - plain * share).abs() <= 3.0;
    // no tooth: a share by height, 1 - .5 × (1 - h): .65 low, .85 high
    let (soft, low, high) = laid(Some(&paper(0.0)));
    println!("tooth 0: {low} low, {high} high, of {plain_low} and {plain_high}");
    assert!(near(low, plain_low, 0.651) && near(high, plain_high, 0.851), "{low} {high}");
    // all tooth: none below the strength, all above
    let (_, low, high) = laid(Some(&paper(1.0)));
    println!("tooth 1: {low} low, {high} high");
    assert!(low == 0.0 && high == plain_high, "{low} {high}");
    // half: halfway between
    let (_, low, high) = laid(Some(&paper(0.5)));
    assert!(near(low, plain_low, 0.3255) && near(high, plain_high, 0.9255), "{low} {high}");
    // a tooth that isn't a number is none
    assert!(laid(Some(&paper(f32::NAN))).0 == soft);
}

/// A fill's grain fixed to the canvas starts where its style says, a share of a tile each way: a
/// quarter of a tile across, a grunge grain comes out as from no start moved a quarter of a tile (to
/// within two levels); a whole tile, as from none.
#[test]
fn a_fill_s_grain_starts_where_its_stroke_says() {
    use procraft_engine::geom::IRect;
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let side = 64u32;
    let laid = |start: [f32; 2]| {
        let mut doc = Document::new(side, side);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let style = StrokeStyle {
            grain: Some(procraft_engine::textures::grain::GRUNGE),
            grain_mode: procraft_engine::brush::GrainMode::Texturized,
            grain_scale: 64.0,
            grain_depth: 1.0,
            grain_start: start,
            ..style(StrokeTool::Paint, 1.0)
        };
        canvas.begin_stroke(doc.current(), style.as_fill());
        canvas.fill_stroke(IRect::new(0, 0, side as i32, side as i32), vec![255; (side * side) as usize]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.read_layer(&gpu, doc.current()).unwrap()
    };
    let alpha = |px: &[u8], x: u32, y: u32| pixel(px, side, x, y)[3];
    let none = laid([0.0, 0.0]);
    let (least, most) =
        (0..side * side).map(|i| alpha(&none, i % side, i / side)).fold((255, 0), |(l, m), a| (l.min(a), m.max(a)));
    assert!(most - least > 30, "the grain shows: {least} to {most}");
    // a quarter of a tile, 16 pixels across: each pixel as none's 16 to its right
    let half = laid([0.25, 0.0]);
    let off = (0..side)
        .flat_map(|y| (0..side - 16).map(move |x| (x, y)))
        .filter(|&(x, y)| alpha(&half, x, y).abs_diff(alpha(&none, x + 16, y)) > 2)
        .count();
    assert_eq!(off, 0, "a quarter of a tile across");
    assert!(half != none);
    // a whole tile is none
    assert!(laid([1.0, 0.0]) == none);
}

#[test]
fn a_fill_stroke_lays_its_region_in_place_of_its_stamps_as_its_paint_one_step_and_takes_the_paper() {
    use procraft_engine::geom::IRect;
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // stamps drawn first (a fill shown plainly), then its region, grown once: only the region,
    // as last given, is laid, at the stroke's opacity, its edge as covered
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 0.5).as_fill());
    canvas.add_stamps(&[dot(Vec2::new(8.0, 8.0), 6.0)]);
    canvas.fill_stroke(IRect::new(30, 30, 34, 34), vec![255; 16]);
    let mut coverage = vec![255_u8; 400];
    coverage[0] = 128;
    canvas.fill_stroke(IRect::new(20, 20, 40, 40), coverage);
    // a region of the wrong size is left out: the last one stands
    canvas.fill_stroke(IRect::new(0, 0, 10, 10), vec![255; 7]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    assert_eq!(pixel(&layer, 64, 8, 8)[3], 0, "the stamps went");
    assert!(pixel(&layer, 64, 30, 30)[3].abs_diff(128) <= 1, "{:?}", pixel(&layer, 64, 30, 30));
    assert!(pixel(&layer, 64, 20, 20)[3].abs_diff(64) <= 1, "{:?}", pixel(&layer, 64, 20, 20));
    assert_eq!((pixel(&layer, 64, 19, 30)[3], pixel(&layer, 64, 40, 30)[3]), (0, 0));
    // one step takes it back
    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    assert!(canvas.read_layer(&gpu, doc.current()).unwrap().iter().all(|&v| v == 0));
    // part of it off the canvas: the canvas's part laid
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0).as_fill());
    canvas.fill_stroke(IRect::new(-10, 60, 10, 70), vec![255; 200]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    assert_eq!((pixel(&layer, 64, 0, 63)[3], pixel(&layer, 64, 9, 60)[3], pixel(&layer, 64, 10, 60)[3]), (255, 255, 0));
    // with a paper whose left half is a hollow: three quarters taken there, as from a stroke
    let n = TEXTURE_SIZE;
    let tile: Vec<u8> = (0..n * n).map(|i| if i % n < n / 2 { 0 } else { 255 }).collect();
    let mut doc = Document::new(256, 16);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let paper = procraft_gpu::CanvasPaper { tile, strength: 0.75, scale: 1.0, depth: 0.0, tooth: 0.0, colour: None };
    canvas.set_paper(&gpu, Some(&paper));
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0).as_fill());
    canvas.fill_stroke(IRect::new(0, 0, 256, 16), vec![255; 256 * 16]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    assert!(pixel(&layer, 256, 60, 8)[3].abs_diff(64) <= 2, "{:?}", pixel(&layer, 256, 60, 8));
    assert_eq!(pixel(&layer, 256, 190, 8)[3], 255);
}

/// #411: a growing fill's region laid again only in parts (rectangles, odd sizes, several at once,
/// one over the canvas's edge left out) keeps the rest as it was laid, and is laid as one step as
/// if laid whole; the same where copies are placed as Direct3D 12 places them.
#[test]
fn a_fill_stroke_s_parts_lay_again_only_where_they_are_the_rest_kept() {
    use procraft_engine::geom::IRect;
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    for placed in [false, true] {
        gpu.emulate_placed_copies(placed);
        let mut doc = Document::new(96, 80);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0).as_fill());
        // all of it half covered, then shown a frame
        canvas.fill_stroke(IRect::new(0, 0, 96, 80), vec![128; 96 * 80]);
        canvas.render(&gpu, &mut doc, None);
        // then three parts covered fully, one a single pixel, one nothing; one off the canvas
        let parts = vec![
            (IRect::new(5, 3, 42, 33), vec![255; 37 * 30]),
            (IRect::new(60, 50, 61, 51), vec![255; 1]),
            (IRect::new(70, 10, 93, 41), vec![0; 23 * 31]),
            (IRect::new(90, 70, 100, 80), vec![255; 100]),
        ];
        canvas.fill_stroke_parts(parts);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        let a = |x: u32, y: u32| pixel(&layer, 96, x, y)[3];
        assert_eq!((a(5, 3), a(41, 32), a(20, 20)), (255, 255, 255), "placed {placed}");
        assert_eq!(a(60, 50), 255, "placed {placed}");
        assert_eq!((a(70, 10), a(92, 40)), (0, 0), "placed {placed}");
        // the rest as laid before, and the part off the canvas left out
        for (x, y) in [(4, 3), (42, 20), (20, 33), (61, 50), (60, 51), (69, 10), (93, 40), (95, 79), (0, 79)] {
            assert!(a(x, y).abs_diff(128) <= 1, "({x}, {y}) {} placed {placed}", a(x, y));
        }
        // one step takes it all back
        canvas.undo();
        canvas.render(&gpu, &mut doc, None);
        assert!(canvas.read_layer(&gpu, doc.current()).unwrap().iter().all(|&v| v == 0), "placed {placed}");
        gpu.emulate_placed_copies(false);
    }
}

/// A target `size` pixels of `format` to show a canvas on, as the window does, and its view.
fn window_target(gpu: &Gpu, size: (u32, u32), format: wgpu::TextureFormat) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("window"),
        size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    (texture, view)
}

/// The canvas shown on `view` as the window shows it, through `look`.
fn shown_on<'a>(
    view: &'a wgpu::TextureView,
    format: wgpu::TextureFormat,
    size: (u32, u32),
    to_screen: procraft_engine::geom::Affine,
    look: Option<procraft_gpu::ViewLook>,
) -> Target<'a> {
    Target {
        view,
        format,
        size,
        to_screen,
        surround: [0.15; 3],
        grid: None,
        selection: None,
        backdrop: None,
        convert: None,
        lut: None,
        crisp_from: f32::INFINITY,
        look,
        traced: true,
    }
}

/// The quickest of `each` (milliseconds), its first few (warming up) left out: other work on the
/// machine only adds to a frame, now and then many times what it costs.
fn quickest_ms(mut each: Vec<f64>) -> f64 {
    each.drain(..each.len().min(5));
    each.into_iter().reduce(f64::min).unwrap_or(0.0)
}

/// What a paper costs a frame against none, on a canvas of a tablet's size shown in its window,
/// waiting for the GPU each time: a stroke drawn across it (its live part composited each frame),
/// and the whole canvas composited again (as after a change to every layer). The three canvases (no
/// paper, one that takes nothing, a paper) take turns frame by frame, so a busy machine slows each
/// alike, and each is timed by its quickest frame. A paper that takes nothing is, pixel for pixel,
/// none. The times are printed; a frame with a paper may take at most half again as long, and a
/// little.
#[test]
fn a_paper_costs_a_frame_little_more_than_none_and_changes_no_pixel_when_off() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (size, format) = ((1280u32, 800u32), wgpu::TextureFormat::Rgba8Unorm);
    let (texture, view) = window_target(&gpu, size, format);
    let n = TEXTURE_SIZE;
    let tile: Vec<u8> = (0..n * n).map(|i| ((i * 37 + i / n * 11) % 256) as u8).collect();
    let paper = |strength: f32, depth: f32, colour: Option<[f32; 3]>| procraft_gpu::CanvasPaper {
        tile: tile.clone(),
        strength,
        scale: 1.5,
        depth,
        tooth: 0.0,
        colour,
    };
    let (w, h) = (2048, 1536);
    let to_screen = View::fit((w, h), size).to_screen();
    let papers = [None, Some(paper(0.0, 0.0, None)), Some(paper(0.6, 0.3, Some([0.96, 0.93, 0.85])))];
    let mut canvases: Vec<(Document, Canvas)> = papers
        .iter()
        .map(|p| {
            let mut doc = Document::new(w, h);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            canvas.set_paper(&gpu, p.as_ref());
            canvas.render(&gpu, &mut doc, Some(shown_on(&view, format, size, to_screen, None)));
            gpu.flush();
            canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
            (doc, canvas)
        })
        .collect();
    let mut drawing = [Vec::new(), Vec::new(), Vec::new()];
    let mut whole = [Vec::new(), Vec::new(), Vec::new()];
    let mut shown = Vec::new();
    for k in 0..45 {
        let stamps: Vec<Stamp> =
            (0..4).map(|j| dot(Vec2::new(150.0 + (k * 4 + j) as f32 * 9.0, 760.0), 40.0)).collect();
        for ((doc, canvas), times) in canvases.iter_mut().zip(drawing.iter_mut()) {
            canvas.add_stamps(&stamps);
            let t = std::time::Instant::now();
            canvas.render(&gpu, doc, Some(shown_on(&view, format, size, to_screen, None)));
            gpu.flush();
            times.push(t.elapsed().as_secs_f64() * 1000.0);
        }
    }
    for (doc, canvas) in &mut canvases {
        canvas.end_stroke();
        canvas.render(&gpu, doc, Some(shown_on(&view, format, size, to_screen, None)));
        shown.push((read(&gpu, &texture, size.0, size.1), canvas.read_layer(&gpu, doc.current()).unwrap()));
    }
    for _ in 0..45 {
        for ((doc, canvas), times) in canvases.iter_mut().zip(whole.iter_mut()) {
            canvas.invalidate();
            let t = std::time::Instant::now();
            canvas.render(&gpu, doc, Some(shown_on(&view, format, size, to_screen, None)));
            gpu.flush();
            times.push(t.elapsed().as_secs_f64() * 1000.0);
        }
    }
    assert!(shown[0] == shown[1], "a paper that takes nothing changes no pixel");
    assert!(shown[2].0 != shown[0].0 && shown[2].1 != shown[0].1, "a paper shows");
    let [none_drawing, off_drawing, on_drawing] = drawing.map(quickest_ms);
    let [none_whole, off_whole, on_whole] = whole.map(quickest_ms);
    println!(
        "a frame drawing: no paper {none_drawing:.3} ms, off {off_drawing:.3} ms, paper {on_drawing:.3} ms; \
         the whole canvas again: no paper {none_whole:.3} ms, off {off_whole:.3} ms, paper {on_whole:.3} ms"
    );
    assert!(
        on_drawing <= none_drawing * 1.5 + 2.0,
        "drawing: {on_drawing:.3} ms with a paper, {none_drawing:.3} without"
    );
    assert!(on_whole <= none_whole * 1.5 + 2.0, "whole: {on_whole:.3} ms with a paper, {none_whole:.3} without");
}

/// What a look on the screen costs a frame against none, on a canvas of a tablet's size in its
/// window, waiting for the GPU each time, the two taking turns frame by frame and each timed by its
/// quickest; printed, and at most half again as long (and a little).
#[test]
fn a_view_look_costs_a_frame_little_more_than_none() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (size, format) = ((1280u32, 800u32), wgpu::TextureFormat::Rgba8Unorm);
    let (_texture, view) = window_target(&gpu, size, format);
    let mut doc = Document::new(2048, 1536);
    doc.background = [0.8, 0.5, 0.2];
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let to_screen = View::fit((2048, 1536), size).to_screen();
    let looks = [None, Some(procraft_gpu::GREY_LOOK)];
    let mut times = [Vec::new(), Vec::new()];
    for _ in 0..60 {
        for (look, each) in looks.iter().zip(times.iter_mut()) {
            let t = std::time::Instant::now();
            canvas.render(&gpu, &mut doc, Some(shown_on(&view, format, size, to_screen, *look)));
            gpu.flush();
            each.push(t.elapsed().as_secs_f64() * 1000.0);
        }
    }
    let [none, grey] = times.map(quickest_ms);
    println!("a frame: no look {none:.3} ms, values {grey:.3} ms");
    assert!(grey <= none * 1.5 + 1.0, "{grey:.3} ms with a look, {none:.3} without");
}

/// Whether each channel of `a` is within `by` of `b`'s.
fn within(a: [u8; 4], b: [u8; 4], by: u8) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= by)
}

/// Traced, the screen shows the layers but the current one faded toward the background by the
/// dim, and the current one as it is: what is read from the canvas stays as it is, and with no dim
/// the screen is again, byte for byte, as it was. Only while traced does the canvas hold a texture
/// more.
#[test]
fn traced_the_layers_but_the_current_one_show_dimmed_on_the_screen_alone() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (side, format) = (32u32, wgpu::TextureFormat::Rgba8Unorm);
    let (target, view) = window_target(&gpu, (side, side), format);
    let to_screen = View::fit((side, side), (side, side)).to_screen();
    let mut doc = Document::new(side, side);
    doc.background = [1.0; 3];
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let under = doc.current();
    let over = doc.add_layer();
    // a red dot on the layer below, a blue one beside it on the layer above, which is current
    for (layer, colour, x) in [(under, [1.0, 0.0, 0.0], 8.0), (over, [0.0, 0.0, 1.0], 24.0)] {
        canvas.begin_stroke(layer, StrokeStyle::new(StrokeTool::Paint, colour, 1.0));
        canvas.add_stamps(&[dot(Vec2::new(x, 16.0), 6.0)]);
        canvas.end_stroke();
    }
    assert!(doc.set_current(over));
    let shown = |canvas: &mut Canvas, doc: &mut Document| {
        canvas.render(&gpu, doc, Some(shown_on(&view, format, (side, side), to_screen, None)));
        read(&gpu, &target, side, side)
    };
    let at = |px: &[u8], x: u32, y: u32| pixel(px, side, x, y);
    let plain = shown(&mut canvas, &mut doc);
    let textures = canvas.textures().len();
    assert_eq!((at(&plain, 8, 16), at(&plain, 24, 16)), ([255, 0, 0, 255], [0, 0, 255, 255]));
    assert!(!canvas.traced());

    // half dimmed: the red halfway to white, the blue as it is, the white as it is
    canvas.set_dim_others(0.5);
    let traced = shown(&mut canvas, &mut doc);
    assert!(within(at(&traced, 8, 16), [255, 128, 128, 255], 2), "{:?}", at(&traced, 8, 16));
    assert_eq!(at(&traced, 24, 16), [0, 0, 255, 255]);
    assert_eq!(at(&traced, 2, 2), [255, 255, 255, 255]);
    assert!(canvas.traced());
    // a target that isn't the window's own view (a loupe, a second display) shows it as it is
    let plain_target = Target { traced: false, ..shown_on(&view, format, (side, side), to_screen, None) };
    canvas.render(&gpu, &mut doc, Some(plain_target));
    assert!(read(&gpu, &target, side, side) == plain);
    assert_eq!(canvas.textures().len(), textures + 1);
    // what is read is the canvas as it is
    let composite = canvas.read_composite(&gpu).unwrap();
    assert_eq!((pixel(&composite, side, 8, 16), pixel(&composite, side, 24, 16)), ([255, 0, 0, 255], [0, 0, 255, 255]));
    // the other layer current: the red as it is, the blue halfway to white
    assert!(doc.set_current(under));
    let other = shown(&mut canvas, &mut doc);
    assert_eq!(at(&other, 8, 16), [255, 0, 0, 255]);
    assert!(within(at(&other, 24, 16), [128, 128, 255, 255], 2), "{:?}", at(&other, 24, 16));
    // dimmed all the way, the others show not at all
    canvas.set_dim_others(1.0);
    let alone = shown(&mut canvas, &mut doc);
    assert_eq!((at(&alone, 8, 16), at(&alone, 24, 16)), ([255, 0, 0, 255], [255, 255, 255, 255]));

    // no dim: as it was, byte for byte, and the texture let go
    assert!(doc.set_current(over));
    canvas.set_dim_others(0.0);
    assert!(shown(&mut canvas, &mut doc) == plain);
    assert!(!canvas.traced());
    assert_eq!(canvas.textures().len(), textures);
    // nor is a dim that isn't a number one
    canvas.set_dim_others(f32::NAN);
    assert!(shown(&mut canvas, &mut doc) == plain);

    // a stroke being drawn on the current layer shows as it is too
    canvas.set_dim_others(0.5);
    canvas.begin_stroke(over, StrokeStyle::new(StrokeTool::Paint, [0.0, 1.0, 0.0], 1.0));
    canvas.add_stamps(&[dot(Vec2::new(16.0, 4.0), 3.0)]);
    let drawing = shown(&mut canvas, &mut doc);
    assert_eq!(at(&drawing, 16, 4), [0, 255, 0, 255]);
    canvas.end_stroke();
    // the current layer hidden: it shows nowhere
    assert!(doc.set_visible(over, false));
    canvas.invalidate();
    let hidden = shown(&mut canvas, &mut doc);
    assert_eq!((at(&hidden, 24, 16), at(&hidden, 16, 4)), ([255, 255, 255, 255], [255, 255, 255, 255]));
    assert!(within(at(&hidden, 8, 16), [255, 128, 128, 255], 2), "{:?}", at(&hidden, 8, 16));
}

/// Traced, the current layer shows over the layers above it too: a blue dot under a red layer
/// covering everything shows blue, the red round it dimmed, while the canvas read is all red.
#[test]
fn traced_the_current_layer_shows_over_the_layers_above_it() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (side, format) = (16u32, wgpu::TextureFormat::Rgba8Unorm);
    let (target, view) = window_target(&gpu, (side, side), format);
    let to_screen = View::fit((side, side), (side, side)).to_screen();
    let mut doc = Document::new(side, side);
    doc.background = [1.0; 3];
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let under = doc.current();
    let over = doc.add_layer();
    for (layer, colour, radius) in [(under, [0.0, 0.0, 1.0], 4.0), (over, [1.0, 0.0, 0.0], 600.0)] {
        canvas.begin_stroke(layer, StrokeStyle::new(StrokeTool::Paint, colour, 1.0));
        canvas.add_stamps(&[dot(Vec2::new(8.0, 8.0), radius)]);
        canvas.end_stroke();
    }
    assert!(doc.set_current(under));
    canvas.set_dim_others(0.6);
    canvas.render(&gpu, &mut doc, Some(shown_on(&view, format, (side, side), to_screen, None)));
    let shown = read(&gpu, &target, side, side);
    assert_eq!(pixel(&shown, side, 8, 8), [0, 0, 255, 255]);
    // 40% of the red over white
    assert!(within(pixel(&shown, side, 1, 1), [255, 153, 153, 255], 2), "{:?}", pixel(&shown, side, 1, 1));
    let composite = canvas.read_composite(&gpu).unwrap();
    assert_eq!((pixel(&composite, side, 8, 8), pixel(&composite, side, 1, 1)), ([255, 0, 0, 255], [255, 0, 0, 255]));
}

/// What tracing costs a frame against none, on a canvas of a tablet's size in its window, waiting
/// for the GPU each time: a stroke drawn across it on the current layer (its live part composited,
/// and traced, each frame), and the whole canvas again (as when another layer becomes current).
/// The two canvases take turns frame by frame, each timed by its quickest; printed, and a traced
/// frame at most half again as long (and a little).
#[test]
fn a_traced_frame_costs_little_more_than_a_plain_one() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (size, format) = ((1280u32, 800u32), wgpu::TextureFormat::Rgba8Unorm);
    let (_texture, view) = window_target(&gpu, size, format);
    let (w, h) = (2048, 1536);
    let to_screen = View::fit((w, h), size).to_screen();
    let mut canvases: Vec<(Document, Canvas)> = [0.0, 0.7]
        .into_iter()
        .map(|dim| {
            let mut doc = Document::new(w, h);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            let under = doc.current();
            canvas.begin_stroke(under, StrokeStyle::new(StrokeTool::Paint, [0.8, 0.3, 0.1], 1.0));
            canvas.add_stamps(&[dot(Vec2::new(1024.0, 768.0), 500.0)]);
            canvas.end_stroke();
            doc.add_layer();
            canvas.set_dim_others(dim);
            canvas.render(&gpu, &mut doc, Some(shown_on(&view, format, size, to_screen, None)));
            gpu.flush();
            canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
            (doc, canvas)
        })
        .collect();
    let mut drawing = [Vec::new(), Vec::new()];
    let mut whole = [Vec::new(), Vec::new()];
    for k in 0..45 {
        let stamps: Vec<Stamp> =
            (0..4).map(|j| dot(Vec2::new(150.0 + (k * 4 + j) as f32 * 9.0, 760.0), 40.0)).collect();
        for ((doc, canvas), times) in canvases.iter_mut().zip(drawing.iter_mut()) {
            canvas.add_stamps(&stamps);
            let t = std::time::Instant::now();
            canvas.render(&gpu, doc, Some(shown_on(&view, format, size, to_screen, None)));
            gpu.flush();
            times.push(t.elapsed().as_secs_f64() * 1000.0);
        }
    }
    for (doc, canvas) in &mut canvases {
        canvas.end_stroke();
        canvas.render(&gpu, doc, Some(shown_on(&view, format, size, to_screen, None)));
    }
    assert!(canvases[1].1.traced() && !canvases[0].1.traced());
    for _ in 0..45 {
        for ((doc, canvas), times) in canvases.iter_mut().zip(whole.iter_mut()) {
            canvas.invalidate();
            let t = std::time::Instant::now();
            canvas.render(&gpu, doc, Some(shown_on(&view, format, size, to_screen, None)));
            gpu.flush();
            times.push(t.elapsed().as_secs_f64() * 1000.0);
        }
    }
    let [plain_drawing, traced_drawing] = drawing.map(quickest_ms);
    let [plain_whole, traced_whole] = whole.map(quickest_ms);
    println!(
        "a frame drawing: plain {plain_drawing:.3} ms, traced {traced_drawing:.3} ms; the whole canvas again: \
         plain {plain_whole:.3} ms, traced {traced_whole:.3} ms"
    );
    assert!(
        traced_drawing <= plain_drawing * 1.5 + 2.0,
        "drawing: {traced_drawing:.3} ms traced, {plain_drawing:.3} plain"
    );
    assert!(traced_whole <= plain_whole * 1.5 + 2.0, "whole: {traced_whole:.3} ms traced, {plain_whole:.3} plain");
}

/// How much of canvas point `p` a veil covers when every pixel is tested against its hole
/// (`hole`, canvas pixels), the hole's edge smoothed over `across` canvas pixels: as the veil's
/// shader works it out in a cell the edge passes near.
fn veil_cover(p: [f32; 2], hole: &[[f32; 2]], across: f32) -> f32 {
    let n = hole.len();
    let mut inside = false;
    let mut near = f32::MAX;
    for k in 0..n {
        let (a, b) = (hole[k], hole[(k + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let x = a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if p[0] < x {
                inside = !inside;
            }
        }
        let ab = [b[0] - a[0], b[1] - a[1]];
        let t = (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-12))
            .clamp(0.0, 1.0);
        let d = [p[0] - a[0] - ab[0] * t, p[1] - a[1] - ab[1] * t];
        near = near.min((d[0] * d[0] + d[1] * d[1]).sqrt());
    }
    ((if inside { -near } else { near }) / across + 0.5).clamp(0.0, 1.0)
}

/// A wavy hole of 60 points round (`cx`, `cy`), `r` across give or take a third.
fn wavy_hole(cx: f32, cy: f32, r: f32) -> Vec<[f32; 2]> {
    (0..60)
        .map(|i| {
            let a = i as f32 / 60.0 * std::f32::consts::TAU;
            let k = r * (1.0 + 0.3 * (3.0 * a).sin() + 0.1 * (7.0 * a).cos());
            [cx + k * a.cos(), cy + k * 0.8 * a.sin()]
        })
        .collect()
}

#[test]
fn a_veil_drawn_a_cell_at_a_time_shows_its_hole_as_testing_every_pixel_does() {
    use procraft_engine::geom::IRect;
    use procraft_gpu::{VeilCell, VeilCells};
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let side = 256;
    let mut doc = Document::new(side, side);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // black all over, kept as the veil; then rubbed out, so white shows through the hole
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(128.0, 128.0), 600.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let all = IRect::new(0, 0, side as i32, side as i32);
    canvas.veil_begin(&gpu, all, 1.0);
    canvas.begin_stroke(doc.current(), style(StrokeTool::Erase, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(128.0, 128.0), 600.0)]);
    canvas.end_stroke();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    // a hole well inside, and one running off the veil's side; shown pixel for pixel, and zoomed
    // in twice (the edge smoothed over half a canvas pixel)
    for (hole, zoom) in
        [(wavy_hole(120.0, 130.0, 70.0), 1), (wavy_hole(40.0, 200.0, 90.0), 1), (wavy_hole(120.0, 130.0, 70.0), 2)]
    {
        let cells = VeilCells::of(all, &hole, 1.0 / zoom as f32);
        let edge = cells.share(VeilCell::Edge);
        assert!(edge < 0.3 && cells.share(VeilCell::Open) > 0.05, "{edge}");
        canvas.veil_hole(&hole);
        let size = side * zoom;
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        canvas.render(
            &gpu,
            &mut doc,
            Some(Target {
                view: &view,
                format,
                size: (size, size),
                to_screen: View::fit((side, side), (size, size)).to_screen(),
                surround: [0.2, 0.2, 0.2],
                grid: None,
                selection: None,
                backdrop: None,
                convert: None,
                lut: None,
                crisp_from: f32::INFINITY,
                look: None,
                traced: false,
            }),
        );
        let px = read(&gpu, &target, size, size);
        let mut worst = 0;
        for y in 0..size {
            for x in 0..size {
                let p = [(x as f32 + 0.5) / zoom as f32, (y as f32 + 0.5) / zoom as f32];
                let expected = (255.0 * (1.0 - veil_cover(p, &hole, 1.0 / zoom as f32))).round() as u8;
                worst = worst.max(pixel(&px, size, x, y)[0].abs_diff(expected));
            }
        }
        assert!(worst <= 3, "zoom {zoom}: a pixel {worst} levels from testing every pixel");
    }
}

/// A GPU whose shader compiler lays the carried rule pass wrong (emulated here: its half floats a
/// quarter of the paint, as the Adreno 750's came out next to nothing of a dual brush cut by its
/// second) is found out by a check made before its first dual stroke that would carry a part (not
/// as a canvas is made, nor for another stroke), and lays such strokes by the plain rule pass: the
/// same pixels as a device made to lay them so, where carried as it is the stroke came out
/// thousands of pixels apart and fainter. This GPU, laying it right, keeps the carry. A check that
/// can't be made turns the carry off as well.
#[test]
fn a_gpu_laying_the_carried_rule_pass_wrong_lays_dual_brushes_by_the_plain_pass() {
    use procraft_gpu::{CarryFault, SecondStroke};
    let side = 128u32;
    // a wavy stroke of stamps of all sizes, turns, squashes, alphas and transfers
    let stamps = |n: usize, second: bool| -> Vec<Stamp> {
        (0..n)
            .map(|i| {
                let t = i as f32 + if second { 0.5 } else { 0.0 };
                let x = 12.0 + (t * 0.35) % 104.0;
                let y = 64.0 + (t * 0.05).sin() * 40.0 + if second { (t * 0.31).cos() * 8.0 } else { 0.0 };
                let radius = 3.0 + 14.0 * (t * 0.023).sin().abs() + if second { 3.0 } else { 0.0 };
                Stamp {
                    angle: t * 0.37,
                    roundness: 0.35 + 0.65 * (t * 0.11).sin().abs(),
                    transfer: 0.3 + 0.7 * (t * 0.07).cos().abs(),
                    grain_offset: Vec2::new(t * 1.7, t * 0.9),
                    time_ms: f64::from(t) * 4.0,
                    ..Stamp::round(Vec2::new(x, y), radius, 0.15 + 0.8 * (t * 0.061).cos().abs())
                }
            })
            .collect()
    };
    let first = StrokeStyle {
        rendering: Rendering::Gradual,
        shape: Some(0),
        grain: Some(0),
        grain_mode: procraft_engine::brush::GrainMode::Moving,
        grain_depth: 0.8,
        grain_scale: 40.0,
        ..StrokeStyle::new(StrokeTool::Paint, [0.7, 0.25, 0.1], 1.0)
    };
    let second = StrokeStyle {
        rendering: Rendering::Capped,
        hardness: 0.6,
        ..StrokeStyle::new(StrokeTool::Paint, [0.1, 0.3, 0.8], 1.0)
    };
    // on a device of its own made as `make` says: the layer once the stroke, drawn a few stamps a
    // frame, ends; what the check found; and how long it took, where it was made before the stroke
    let laid = |make: &dyn Fn(&Gpu), timed: bool| -> Option<(Vec<u8>, Option<bool>, Option<f64>)> {
        let gpu = gpu()?;
        let _check = NoErrors(&gpu);
        make(&gpu);
        let mut doc = Document::new(side, side);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        // (neither a canvas made nor a stroke of one part asks for the check)
        canvas.begin_stroke(doc.current(), first);
        canvas.add_stamps(&stamps(20, false));
        canvas.render(&gpu, &mut doc, None);
        canvas.cancel_stroke();
        canvas.render(&gpu, &mut doc, None);
        let settled = gpu.carry_checked();
        let mut ms = None;
        if timed {
            assert_eq!(settled, None, "checked before a dual stroke");
            let started = std::time::Instant::now();
            gpu.check_carry();
            ms = Some(started.elapsed().as_secs_f64() * 1e3);
        }
        canvas.begin_dual_stroke(
            doc.current(),
            first,
            SecondStroke { style: second, mode: 1, threshold: -1.0, classic: false },
        );
        for (f, s) in stamps(300, false).chunks(6).zip(stamps(300, true).chunks(6)) {
            canvas.add_second_stamps(s);
            canvas.add_stamps(f);
            canvas.render(&gpu, &mut doc, None);
        }
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        Some((canvas.read_layer(&gpu, doc.current()).unwrap(), gpu.carry_checked(), ms))
    };
    let Some((plain, found, _)) = laid(&|g| g.settle_carry(false), false) else { return };
    assert_eq!(found, Some(false));
    let apart = |a: &[u8], b: &[u8]| a.chunks(4).zip(b.chunks(4)).filter(|(x, y)| x != y).count();
    let most = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0);
    let ink = |a: &[u8]| a.iter().skip(3).step_by(4).map(|&v| u64::from(v)).sum::<u64>();
    assert!(plain.chunks(4).filter(|p| p[3] > 0).count() > 3000, "little laid");
    let (carried, found, _) = laid(&|g| g.settle_carry(true), false).unwrap();
    assert_eq!(found, Some(true));
    let (wrong, found, _) = laid(
        &|g| {
            g.emulate_carry_fault(CarryFault::Miscompiled);
            g.settle_carry(true);
        },
        false,
    )
    .unwrap();
    assert_eq!(found, Some(true));
    let (checked, found_here, ms_here) = laid(&|_| {}, true).unwrap();
    let (wrong_checked, found_wrong, ms_wrong) =
        laid(&|g| g.emulate_carry_fault(CarryFault::Miscompiled), true).unwrap();
    let (unchecked, found_failing, _) = laid(&|g| g.emulate_carry_fault(CarryFault::CheckFails), true).unwrap();
    println!(
        "plain pass: ink {}; carried here: {} px apart (by {} at most); carried as the miscompiled GPU lays it: {} px apart, ink {}; \
         checked here: {found_here:?} in {ms_here:.1?} ms, {} px apart; checked on the miscompiled GPU: \
         {found_wrong:?} in {ms_wrong:.1?} ms, {} px apart; check failing: {found_failing:?}, {} px apart",
        ink(&plain),
        apart(&carried, &plain),
        most(&carried, &plain),
        apart(&wrong, &plain),
        ink(&wrong),
        apart(&checked, &plain),
        apart(&wrong_checked, &plain),
        apart(&unchecked, &plain),
    );
    // carried as it is, the miscompiled pass lays the stroke wrong (what the check keeps from happening)
    assert!(apart(&wrong, &plain) > 1000 && ink(&wrong) * 10 < ink(&plain) * 9, "the emulated fault shows");
    // this GPU lays the carried pass as the plain pass does, and keeps the carry: the stroke as it
    // was carried (within the level here and there that a stroke laid whole again as it ends
    // comes to, its lots' sums rounded where its frames cut them)
    assert!(most(&carried, &plain) <= 1, "carried unlike the plain pass here");
    assert_eq!((found_here, apart(&checked, &carried)), (Some(true), 0));
    // the miscompiled GPU, and one that can't be checked, lay it by the plain pass
    assert_eq!((found_wrong, apart(&wrong_checked, &plain)), (Some(false), 0));
    assert_eq!((found_failing, apart(&unchecked, &plain)), (Some(false), 0));
    // (how long the check takes goes by what else the PC is at, and isn't held to a bound: no stroke
    // waits for it, see carry_check.rs's tests)
}

/// On a device of little memory (a canvas given the layers' budget a 4 GB phone gets) a dual brush
/// laid by its rule isn't carried: neither part's full floats are made (four layers' worth each,
/// made at the stroke's start: a 4 GB phone's Mali lost its device a few seconds into every such
/// stroke), nor is the carry checked, and the stroke comes out as the plain rule pass lays it,
/// pixel for pixel. Without a budget (a tablet of more memory, the desktop) it is carried as before.
#[test]
fn a_device_of_little_memory_lays_dual_brushes_without_carrying_them() {
    use procraft_gpu::SecondStroke;
    let side = 256u32;
    let stamps = |n: usize, second: bool| -> Vec<Stamp> {
        (0..n)
            .map(|i| {
                let t = i as f32 + if second { 0.5 } else { 0.0 };
                let x = 20.0 + (t * 0.7) % 216.0;
                let y = 128.0 + (t * 0.04).sin() * 80.0 + if second { (t * 0.31).cos() * 10.0 } else { 0.0 };
                let radius = 6.0 + 20.0 * (t * 0.023).sin().abs() + if second { 4.0 } else { 0.0 };
                Stamp {
                    transfer: 0.3 + 0.7 * (t * 0.07).cos().abs(),
                    time_ms: f64::from(t) * 4.0,
                    ..Stamp::round(Vec2::new(x, y), radius, 0.15 + 0.8 * (t * 0.061).cos().abs())
                }
            })
            .collect()
    };
    let first =
        StrokeStyle { rendering: Rendering::Gradual, ..StrokeStyle::new(StrokeTool::Paint, [0.7, 0.25, 0.1], 1.0) };
    let second = StrokeStyle {
        rendering: Rendering::Capped,
        hardness: 0.6,
        ..StrokeStyle::new(StrokeTool::Paint, [0.1, 0.3, 0.8], 1.0)
    };
    // the layer once the stroke, drawn a few stamps a frame, ends; the most the canvas's textures
    // took while it was drawn over what they took before; how many of them held full floats then;
    // and what the carry's check found
    let laid = |budget: u64, carry: Option<bool>| -> Option<(Vec<u8>, u64, usize, Option<bool>)> {
        let gpu = gpu()?;
        let _check = NoErrors(&gpu);
        if let Some(carry) = carry {
            gpu.settle_carry(carry);
        }
        let mut doc = Document::new(side, side);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.set_resident_budget(budget);
        canvas.render(&gpu, &mut doc, None);
        let before = canvas.texture_bytes();
        canvas.begin_dual_stroke(
            doc.current(),
            first,
            SecondStroke { style: second, mode: 1, threshold: -1.0, classic: false },
        );
        let (mut most, mut full) = (before, 0);
        for (f, s) in stamps(240, false).chunks(8).zip(stamps(240, true).chunks(8)) {
            canvas.add_second_stamps(s);
            canvas.add_stamps(f);
            canvas.render(&gpu, &mut doc, None);
            most = most.max(canvas.texture_bytes());
            full = full.max(canvas.textures().iter().filter(|t| t.format() == wgpu::TextureFormat::Rgba32Uint).count());
        }
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        Some((canvas.read_layer(&gpu, doc.current()).unwrap(), most - before, full, gpu.carry_checked()))
    };
    // a 4 GB phone's: a quarter of its memory, less what the canvas holds besides its layers
    let phone = 900u64 << 20;
    let Some((plain, plain_more, plain_full, _)) = laid(0, Some(false)) else { return };
    let (carried, carried_more, carried_full, carried_check) = laid(0, None).unwrap();
    let (low, low_more, low_full, low_check) = laid(phone, None).unwrap();
    let layer = u64::from(side * side) * 4;
    let apart = |a: &[u8], b: &[u8]| a.chunks(4).zip(b.chunks(4)).filter(|(x, y)| x != y).count();
    let most = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0);
    println!(
        "while the stroke is drawn, in layers' worth: plain pass +{:.1}, carried +{:.1} ({carried_full} \
         full-float textures), little memory +{:.1} ({low_full}); little memory {} px apart from the plain pass",
        plain_more as f64 / layer as f64,
        carried_more as f64 / layer as f64,
        low_more as f64 / layer as f64,
        apart(&low, &plain)
    );
    assert!(plain.chunks(4).filter(|p| p[3] > 0).count() > 5000, "little laid");
    assert_eq!(plain_full, 0, "the plain pass holds no full floats");
    // carried as before where memory isn't short: both parts' full floats, four layers' worth each
    assert_eq!((carried_check, carried_full), (Some(true), 2));
    assert!(carried_more >= plain_more + 8 * layer, "carried: +{carried_more} bytes, plain +{plain_more}");
    // (within the level here and there a stroke laid whole again as it ends comes to)
    assert!(most(&carried, &plain) <= 1, "carried unlike the plain pass");
    // short of memory: no full floats, no check, the plain pass's pixels
    assert_eq!((low_check, low_full), (None, 0));
    assert!(low_more + 8 * layer <= carried_more, "little memory: +{low_more} bytes, carried +{carried_more}");
    assert_eq!(apart(&low, &plain), 0, "little memory lays the stroke as the plain pass does");
}

/// A ring of `count` round stamps of `size` about (128, 128), `r` out.
fn ring(r: f32, size: f32, count: usize) -> Vec<Stamp> {
    (0..count)
        .map(|i| {
            let a = i as f32 / count as f32 * std::f32::consts::TAU;
            let mut s = Stamp::round(Vec2::new(128.0 + r * a.cos(), 128.0 + r * a.sin()), size, 0.8);
            s.time_ms = f64::from(i as u32) * 4.0;
            s
        })
        .collect()
}

/// Wet paint laid in place, and a second, for a dual brush's stroke.
fn wet_dual() -> (StrokeStyle, procraft_gpu::SecondStroke) {
    let first = StrokeStyle {
        hardness: 0.3,
        wet_pull: Some(0.5),
        dilution: 0.3,
        ..StrokeStyle::new(StrokeTool::Paint, [0.8, 0.1, 0.1], 1.0)
    };
    let second = procraft_gpu::SecondStroke {
        style: StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 1.0], 1.0),
        mode: 0,
        threshold: -1.0,
        classic: false,
    };
    (first, second)
}

/// A dual brush's stroke drawn again from scratch over and over before a render (a shape dragged
/// about faster than the frames lay it) keeps only its last drawing of each part queued: the second
/// is drawn again first, so the first's stamps never came last and neither was let go, and every
/// move was laid whole one after another long after the drag (28 moves of a big brush's shape a
/// minute and a half on a tablet). Laid, it comes out as its last drawing alone does.
#[test]
fn a_dual_stroke_drawn_again_from_scratch_over_and_over_queues_only_its_last() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (first, second) = wet_dual();
    let laid = |moves: &[f32]| -> (Vec<u8>, (usize, usize)) {
        let mut doc = Document::new(256, 256);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_dual_stroke(doc.current(), first, second);
        canvas.add_second_stamps(&ring(40.0, 20.0, 40));
        canvas.add_stamps(&ring(40.0, 8.0, 40));
        canvas.render(&gpu, &mut doc, None);
        for &r in moves {
            canvas.replace_second_stamps(&ring(r, 20.0, 40));
            canvas.replace_stamps(&ring(r, 8.0, 40));
        }
        let queued = canvas.queued_stamps();
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        (canvas.read_layer(&gpu, doc.current()).unwrap(), queued)
    };
    let moves: Vec<f32> = (0..30).map(|k| 42.0 + k as f32 * 2.0).collect();
    let (dragged, queued) = laid(&moves);
    println!("30 moves queued {queued:?} stamps (first, second)");
    assert_eq!(queued, (40, 40), "every move queued");
    let (last, _) = laid(&moves[moves.len() - 1..]);
    let differ = dragged.iter().zip(&last).filter(|(a, b)| a != b).count();
    assert_eq!(differ, 0, "laid otherwise than its last drawing alone");
}

/// A render that shows the canvas, laying a long stroke a share at a time (a slow GPU's, set),
/// uploads only about that share of its stamps: it took them all (up to a million), uploading and
/// sizing for all of them each frame and putting them back after, however little it laid, a big
/// shape's queued moves keeping a tablet's frames at a minute's work. However short a while it is
/// given to record them in, a render lays some, and the stroke comes out as laid at once.
#[test]
fn a_render_that_shows_the_canvas_takes_only_its_share_of_a_long_stroke() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let size = (512, 512);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let (_screen, view) = window_target(&gpu, size, format);
    let target = || shown_on(&view, format, size, procraft_engine::geom::Affine::IDENTITY, None);
    // a long stroke of big stamps kept strongest (cut anywhere, it comes out the same)
    let stamps: Vec<Stamp> = (0..20_000)
        .map(|i| {
            let t = i as f32 * 0.01;
            dot(Vec2::new(256.0 + 200.0 * t.cos(), 256.0 + 200.0 * (1.3 * t).sin()), 30.0)
        })
        .collect();
    // (`slow`: a slow GPU's pace, set; `record`: how long a render records stamps for)
    let laid = |slow: bool, record: std::time::Duration| -> (Vec<u8>, u64, usize) {
        let mut doc = Document::new(size.0, size.1);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.set_dry_paced(slow, slow.then_some(1.0));
        canvas.set_record_most(record);
        canvas.render(&gpu, &mut doc, Some(target()));
        let mut paint = style(StrokeTool::Paint, 1.0);
        paint.rendering = Rendering::Strongest;
        canvas.begin_stroke(doc.current(), paint);
        canvas.add_stamps(&stamps);
        canvas.render(&gpu, &mut doc, Some(target()));
        let (_, uploaded) = canvas.paced_spent();
        let mut renders = 1;
        while canvas.catching_up() && renders < 1000 {
            canvas.render(&gpu, &mut doc, Some(target()));
            renders += 1;
        }
        canvas.end_stroke();
        canvas.render_finished(&gpu, &mut doc);
        (canvas.read_layer(&gpu, doc.current()).unwrap(), uploaded, renders)
    };
    let long = std::time::Duration::from_secs(3600);
    let (at_once, all, _) = laid(false, long);
    let (slow, uploaded, renders) = laid(true, long);
    let (quick, _, quick_renders) = laid(false, std::time::Duration::ZERO);
    println!(
        "20000 stamps: {all} uploaded at once; paced, {uploaded} uploaded by the first render, laid in {renders}; \
         recorded for no while, laid in {quick_renders}"
    );
    assert_eq!(all, 20_000);
    assert!(renders > 2, "paced, laid in {renders} renders");
    assert!(uploaded * 4 <= all, "a paced render uploaded {uploaded} of {all} stamps");
    assert!(quick_renders > 1, "recorded for no while, laid in {quick_renders} renders");
    assert_eq!(at_once, slow, "laid a share at a time otherwise than at once");
    assert_eq!(at_once, quick, "laid a lot a render otherwise than at once");
}

/// A dual brush's stroke laid again from scratch is shown as it was until all of it is laid: also
/// while the part laid again first is laid and the other hasn't begun (its second laid again, its
/// paint still as it was), which showed the one with the other as it was, a frame at a time.
#[test]
fn a_dual_stroke_laid_again_holds_its_picture_until_both_parts_are_laid() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let size = (256, 256);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let (_screen, view) = window_target(&gpu, size, format);
    let target = || shown_on(&view, format, size, procraft_engine::geom::Affine::IDENTITY, None);
    let (first, second) = wet_dual();
    let mut doc = Document::new(size.0, size.1);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.begin_dual_stroke(doc.current(), first, second);
    canvas.add_second_stamps(&ring(40.0, 20.0, 40));
    canvas.add_stamps(&ring(40.0, 8.0, 40));
    canvas.render(&gpu, &mut doc, Some(target()));
    let before = canvas.read_composite(&gpu).unwrap();
    // each render records the stamps of one lot alone
    canvas.set_record_most(std::time::Duration::ZERO);
    canvas.replace_second_stamps(&ring(80.0, 20.0, 40));
    canvas.replace_stamps(&ring(80.0, 8.0, 40));
    canvas.render(&gpu, &mut doc, Some(target()));
    assert!(canvas.relaying(), "the picture let go with the second laid again alone");
    assert_eq!(canvas.read_composite(&gpu).unwrap(), before, "shown half laid again");
    let mut renders = 1;
    while (canvas.relaying() || canvas.catching_up()) && renders < 100 {
        canvas.render(&gpu, &mut doc, Some(target()));
        renders += 1;
    }
    assert!(renders < 100);
    assert_ne!(canvas.read_composite(&gpu).unwrap(), before, "never shown laid again");
}

/// A dual brush's stroke replaced by the QuickShape it snapped to shows as far as the shape is laid,
/// the stroke as drawn gone once both parts have begun again (see
/// `Canvas::replace_drawn_with_shape`): here the first render lays its second's start alone, which
/// holds the picture, and none after it shows the stroke as drawn. Laid over several renders, the
/// picture held as it was showed the stroke as drawn beside the shape until all of it was laid:
/// seconds on a tablet (Discord, v0.0.8). The shape moved about after holds its picture until laid,
/// as before.
#[test]
fn a_stroke_replaced_by_its_shape_shows_as_laid_never_as_drawn() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let size = (256, 256);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let (_screen, view) = window_target(&gpu, size, format);
    let target = || shown_on(&view, format, size, procraft_engine::geom::Affine::IDENTITY, None);
    let (first, second) = wet_dual();
    let mut doc = Document::new(size.0, size.1);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.begin_dual_stroke(doc.current(), first, second);
    canvas.add_second_stamps(&ring(40.0, 20.0, 40));
    canvas.add_stamps(&ring(40.0, 8.0, 40));
    canvas.render(&gpu, &mut doc, Some(target()));
    // the stroke as drawn shows at the ring's left, (88, 128); its middle is bare
    let drawn = |px: &[u8]| pixel(px, size.0, 88, 128) != pixel(px, size.0, 128, 128);
    assert!(drawn(&canvas.read_composite(&gpu).unwrap()), "the stroke never showed");
    // each render records the stamps of one lot alone, and lays no more paint than its least (as
    // a slow GPU does)
    canvas.set_record_most(std::time::Duration::ZERO);
    canvas.set_in_place_rate(Some(1000.0));
    canvas.replace_drawn_with_shape(&ring(80.0, 8.0, 1200), Some(&ring(80.0, 20.0, 1200)));
    let (mut renders, mut shown_drawn) = (0, 0);
    loop {
        canvas.render(&gpu, &mut doc, Some(target()));
        renders += 1;
        shown_drawn += usize::from(drawn(&canvas.read_composite(&gpu).unwrap()));
        if !(canvas.relaying() || canvas.catching_up()) || renders >= 100 {
            break;
        }
    }
    println!("laid in {renders} renders, {shown_drawn} of them showing the stroke as drawn");
    assert!(renders > 3 && renders < 100, "laid in {renders} renders");
    assert!(shown_drawn <= 1, "{shown_drawn} of {renders} renders showed the stroke as drawn");
    let laid = canvas.read_composite(&gpu).unwrap();
    // moved about: the shape as it was shows until the moved one is laid
    canvas.replace_shape_stamps(&ring(60.0, 8.0, 1200), Some(&ring(60.0, 20.0, 1200)));
    canvas.render(&gpu, &mut doc, Some(target()));
    assert!(canvas.relaying(), "the picture let go with the moved shape half laid");
    assert_eq!(canvas.read_composite(&gpu).unwrap(), laid, "the moved shape shown half laid");
}

/// A dual brush's second laid again from scratch twice, the second time before the first's going
/// back to a mark was laid (left to a later render, its stroke's own stamps before it taking that
/// render's share), comes out as laid whole. The second going back was worked out from the marks
/// and stamps as they were before the first was gone back to: it chose a later mark, which the first
/// had let go by then, so it went back to none ("a second's mark at 90 went before it was gone back
/// to") and laid its stamps from that mark over the second as the first left it, ten of them never
/// laid.
#[test]
fn a_seconds_second_relay_queued_behind_the_first_ends_as_laid_whole() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let paint = StrokeStyle::new(StrokeTool::Paint, [0.2, 0.3, 0.7], 1.0);
    let second = procraft_gpu::SecondStroke { style: paint, mode: 0, threshold: -1.0, classic: false };
    let stamp = |k: usize, radius: f32| Stamp {
        time_ms: k as f64 * 4.0,
        distance: k as f32 * 3.0,
        ..Stamp::round(Vec2::new(20.0 + k as f32 * 3.0, 64.0), radius, 0.4)
    };
    // the second's 110 stamps, those from `from` on smaller (an end taper reaching back)
    let tapered =
        |from: usize| -> Vec<Stamp> { (0..110).map(|k| stamp(k, if k < from { 10.0 } else { 7.0 })).collect() };
    let draw = |marks: bool| {
        let mut doc = Document::new(512, 128);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.set_rewinds(marks, None);
        canvas.begin_dual_stroke(doc.current(), paint, second);
        // laid a display frame at a time, ten stamps (40 ms) each: a mark before each
        let whole = tapered(110);
        for chunk in whole.chunks(10) {
            canvas.add_stamps(chunk);
            canvas.add_second_stamps(chunk);
            canvas.render_finished(&gpu, &mut doc);
        }
        // more of its own stamps and its second laid again from the 85th, four stamps a render
        // shown: the going back to the mark at 80 waits behind the stamps for the next
        canvas.set_stamps_at_once(4);
        canvas.add_stamps(&(110..118).map(|k| stamp(k, 10.0)).collect::<Vec<_>>());
        canvas.replace_second_stamps(&tapered(85));
        let (_window, view) = window_target(&gpu, (512, 128), wgpu::TextureFormat::Rgba8Unorm);
        let identity = procraft_engine::geom::Affine::IDENTITY;
        canvas.render(
            &gpu,
            &mut doc,
            Some(shown_on(&view, wgpu::TextureFormat::Rgba8Unorm, (512, 128), identity, None)),
        );
        // and again from the 95th before that is laid
        canvas.replace_second_stamps(&tapered(95));
        canvas.set_stamps_at_once(1 << 20);
        canvas.end_stroke();
        canvas.render_finished(&gpu, &mut doc);
        (canvas.read_layer(&gpu, doc.current()).unwrap(), canvas.second_rewinds())
    };
    let (marked, (made, rewound, _)) = draw(true);
    let (whole, _) = draw(false);
    let differ = marked.chunks(4).zip(whole.chunks(4)).filter(|(a, b)| a != b).count();
    println!("{made} marks, gone back to {rewound} times; {differ} pixels unlike the second laid whole");
    assert_eq!(differ, 0, "{differ} pixels unlike the second laid whole");
    // (both times: once to the mark at 80, then to it again, the later one let go by then)
    assert_eq!(rewound, 2, "went back {rewound} times");
}

/// The tiles a dual brush's second keeps for each mark it makes (see `second_marks.rs`) go in new
/// textures until its first marks are let go: ten a frame here, their clears one submission a
/// frame, not ten. Gone back to a mark as its end changes, the stroke comes out the same to the
/// byte as with each cleared alone, and as its second laid whole: the clears came before the tiles
/// were copied into them.
#[test]
fn a_dual_brush_s_marks_are_cleared_in_one_submission_a_frame() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    if !gpu.textures_start_stale() {
        return eprintln!("skipped: new textures aren't cleared as they are made here");
    }
    let paint = StrokeStyle::new(StrokeTool::Paint, [0.2, 0.3, 0.7], 1.0);
    let second = procraft_gpu::SecondStroke { style: paint, mode: 0, threshold: -1.0, classic: false };
    // one in each of the canvas's ten tiles (256 pixels a side) in turn, a little further along
    // each time, those from the `from`th on smaller (an end taper reaching back)
    let stamps = |from: usize| -> Vec<Stamp> {
        let at = |k: usize| {
            let (column, row, time) = (k % 5, k / 5 % 2, k / 10);
            Vec2::new(100.0 + column as f32 * 256.0 + time as f32 * 4.0, 128.0 + row as f32 * 256.0)
        };
        (0..120)
            .map(|k| Stamp {
                time_ms: k as f64 * 4.0,
                distance: k as f32 * 3.0,
                ..Stamp::round(at(k), if k < from { 10.0 } else { 7.0 }, 0.4)
            })
            .collect()
    };
    // the layer, how many times it went back to a mark, and over the frames that made textures for
    // marks: those frames, those textures, the others made in them, and the submissions clearing
    let draw = |marks: bool, together: bool| {
        let mut doc = Document::new(1280, 512);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.set_rewinds(marks, None);
        canvas.set_clears_together(together);
        canvas.set_stamps_at_once(1 << 20);
        canvas.begin_dual_stroke(doc.current(), paint, second);
        let (mut frames, mut kept, mut others, mut sent) = (0u64, 0u64, 0u64, 0u64);
        // laid ten stamps (40 ms) a frame: a mark before each but the first
        let whole = stamps(120);
        for lot in whole.chunks(10) {
            canvas.add_stamps(lot);
            canvas.add_second_stamps(lot);
            let was = gpu.texture_clears_sent();
            gpu.note_textures(true);
            canvas.render_finished(&gpu, &mut doc);
            let made = gpu.note_textures(false);
            let of_marks = made.iter().filter(|(label, _)| label == "second mark").count() as u64;
            if of_marks > 0 {
                frames += 1;
                kept += of_marks;
                others += made.len() as u64 - of_marks;
                sent += gpu.texture_clears_sent() - was;
            }
        }
        canvas.replace_second_stamps(&stamps(100));
        canvas.end_stroke();
        canvas.render_finished(&gpu, &mut doc);
        let (_, rewound, _) = canvas.second_rewinds();
        (canvas.read_layer(&gpu, doc.current()).unwrap(), rewound, (frames, kept, others, sent))
    };
    let (now, rewound, (frames, kept, others, sent)) = draw(true, true);
    let (apart, _, (_, _, _, alone)) = draw(true, false);
    let (whole, _, _) = draw(false, true);
    let said = format!(
        "{:?}: {sent} submissions clearing the {kept} textures of a dual brush's marks (and {others} others) made in \
         {frames} frames, {alone} each cleared alone",
        gpu.adapter.get_info().backend
    );
    println!("{said}");
    assert!(frames >= 3 && kept >= 5 * frames, "too few to tell: {said}");
    assert!(sent <= frames + others, "{said}");
    assert!(alone >= kept && alone > frames + others, "the bound tells the two apart: {said}");
    assert_eq!(rewound, 1, "went back to a mark {rewound} times");
    assert!(now.chunks(4).filter(|px| px[3] > 0).count() > 1000, "nothing painted");
    let unlike = |other: &[u8]| now.chunks(4).zip(other.chunks(4)).filter(|(a, b)| a != b).count();
    assert_eq!((unlike(&apart), unlike(&whole)), (0, 0), "pixels unlike each cleared alone, and laid whole");
}

/// What [`wet_dual_frames`] measured: each freehand frame's and each shape move's time (ms, its
/// GPU work waited for), and the layer as the stroke left it.
struct WetDualFrames {
    freehand: Vec<f64>,
    moves: Vec<f64>,
    layer: Vec<u8>,
}

/// The middle and the ninth tenth of `ms`.
fn median_and_p90(ms: &[f64]) -> (f64, f64) {
    let mut sorted = ms.to_vec();
    sorted.sort_by(f64::total_cmp);
    let at = |share: f64| sorted.get(((sorted.len() as f64 - 1.0) * share).round() as usize).copied().unwrap_or(0.0);
    (at(0.5), at(0.9))
}

/// A big wet dual brush on a 4096 square canvas, its wet paint kept on the GPU between passes
/// (`resident`) or copied in and out of window buffers for each: a freehand stroke drawn a display
/// frame's stamps at a time (eight at 240 Hz), then the same stroke redrawn as an ellipse moved
/// about 24 times, as a QuickShape drag lays it, each frame drawn and its GPU work waited for.
fn wet_dual_frames(gpu: &Gpu, resident: bool) -> WetDualFrames {
    use std::time::Instant;
    const SIDE: u32 = 4096;
    let mut doc = Document::new(SIDE, SIDE);
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    let layer = doc.current();
    canvas.set_wet_textures(resident);
    canvas.fill_layer(layer, [164, 92, 72]);
    canvas.render_finished(gpu, &mut doc);
    gpu.wait().unwrap();
    let paint = StrokeStyle::new(StrokeTool::Paint, [0.2, 0.4, 0.8], 1.0);
    let wet = StrokeStyle { wet_pull: Some(0.85), wet_from_before: true, dilution: 0.5, load: 0.1, ..paint };
    let second = procraft_gpu::SecondStroke { style: paint, mode: 0, threshold: -1.0, classic: false };
    let stamp = |at: Vec2, radius: f32, k: usize| Stamp {
        time_ms: k as f64 * 1000.0 / 240.0,
        distance: k as f32 * 12.0,
        ..Stamp::round(at, radius, 0.5)
    };
    let timed = |canvas: &mut Canvas, doc: &mut Document| {
        let started = Instant::now();
        canvas.render_finished(gpu, doc);
        gpu.wait().unwrap();
        started.elapsed().as_secs_f64() * 1e3
    };
    // freehand: 480 stamps 120 pixels round along a wave 2000 pixels long (within what the wet
    // paint kept on the GPU may take: a longer stroke goes on in windows)
    canvas.begin_dual_stroke(layer, wet, second);
    let path = |k: usize| {
        let t = k as f32 / 480.0;
        Vec2::new(800.0 + 2000.0 * t, 2048.0 + 500.0 * (t * std::f32::consts::TAU).sin())
    };
    let firsts: Vec<Stamp> = (0..480).map(|k| stamp(path(k), 120.0, k)).collect();
    let seconds: Vec<Stamp> = (0..480).map(|k| stamp(path(k) + Vec2::new(4.0, 6.0), 90.0, k)).collect();
    let mut freehand = Vec::new();
    for (first, second) in firsts.chunks(8).zip(seconds.chunks(8)) {
        canvas.add_second_stamps(second);
        canvas.add_stamps(first);
        freehand.push(timed(&mut canvas, &mut doc));
    }
    assert_eq!(canvas.uses_wet_textures(), resident, "freehand");
    canvas.end_stroke();
    canvas.render_finished(gpu, &mut doc);
    // the same brush made a shape and dragged: 360 stamps round an ellipse, moved 24 times (a
    // bigger one, past what the wet paint kept on the GPU may take, goes on in windows)
    canvas.begin_dual_stroke(layer, wet, second);
    let ellipse = |dx: f32, k: usize, radius: f32| {
        let a = k as f32 / 360.0 * std::f32::consts::TAU;
        stamp(Vec2::new(1800.0 + dx + 700.0 * a.cos(), 2048.0 + 450.0 * a.sin()), radius, k)
    };
    let mut moves = Vec::new();
    for m in 0..=24 {
        let dx = m as f32 * 12.0;
        let first: Vec<Stamp> = (0..360).map(|k| ellipse(dx, k, 120.0)).collect();
        let second: Vec<Stamp> = (0..360).map(|k| ellipse(dx + 4.0, k, 90.0)).collect();
        canvas.replace_shape_stamps(&first, Some(&second));
        let ms = timed(&mut canvas, &mut doc);
        // (the first lays it whole: the moves after are what a drag costs)
        if m > 0 {
            moves.push(ms);
        }
    }
    assert_eq!(canvas.uses_wet_textures(), resident, "dragged");
    canvas.end_stroke();
    canvas.render_finished(gpu, &mut doc);
    let layer = canvas.read_layer(gpu, layer).unwrap();
    WetDualFrames { freehand, moves, layer }
}

/// A big wet dual brush on a 4096 square canvas (a stroke within what the wet paint kept on the GPU
/// may take) costs the GPU less a frame with its wet paint kept
/// on the GPU than copied in and out of window buffers, freehand and as a QuickShape is dragged, and
/// comes out the same bit for bit. Prints each way's frames (median and ninth tenth), and with
/// `WET_BENCH_DUMP` set leaves the layer in the temporary folder to compare with another build.
/// Bounds, each round's medians against the windows' of that round, the middle round of six: the
/// freehand frame no slower, the shape move at most nine tenths of the windows'.
/// `cargo test -p procraft-gpu --release --test canvas wet_dual_brush_frames -- --ignored --nocapture`
#[test]
#[ignore = "a bench: run alone, in release"]
fn wet_dual_brush_frames() {
    let Some(gpu) = gpu() else { return };
    if !gpu.device.features().contains(wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES)
        || gpu.device.limits().max_storage_textures_per_shader_stage < 4
    {
        eprintln!("skipped: no resident wet paint on this GPU");
        return;
    }
    let _check = NoErrors(&gpu);
    // (each way once to warm up its pipelines, then six rounds of each in turn: the PC's GPU is
    // shared, and a run's medians moved by half from one to the next, so each round's resident
    // medians are taken against the windows' of the same round)
    let _ = (wet_dual_frames(&gpu, false), wet_dual_frames(&gpu, true));
    let (mut windows, mut resident) = (wet_dual_frames(&gpu, false), wet_dual_frames(&gpu, true));
    let ratio = |w: &WetDualFrames, r: &WetDualFrames, part: fn(&WetDualFrames) -> &Vec<f64>| {
        median_and_p90(part(r)).0 / median_and_p90(part(w)).0.max(1e-9)
    };
    let mut ratios = vec![(ratio(&windows, &resident, |f| &f.freehand), ratio(&windows, &resident, |f| &f.moves))];
    for _ in 1..6 {
        let (w, r) = (wet_dual_frames(&gpu, false), wet_dual_frames(&gpu, true));
        assert!(w.layer == windows.layer && r.layer == resident.layer, "laid otherwise the next time");
        ratios.push((ratio(&w, &r, |f| &f.freehand), ratio(&w, &r, |f| &f.moves)));
        windows.freehand.extend(w.freehand);
        windows.moves.extend(w.moves);
        resident.freehand.extend(r.freehand);
        resident.moves.extend(r.moves);
    }
    println!("on {:?}", gpu.backend());
    for (name, f) in [("windows", &windows), ("resident", &resident)] {
        let (free, free90) = median_and_p90(&f.freehand);
        let (moved, moved90) = median_and_p90(&f.moves);
        println!(
            "{name}: freehand frame {free:.2} ms (p90 {free90:.2}), {} frames; shape move {moved:.2} ms (p90 {moved90:.2}), {} moves",
            f.freehand.len(),
            f.moves.len()
        );
        if std::env::var_os("WET_BENCH_DUMP").is_some() {
            let path = std::env::temp_dir().join(format!("procraft-wet-bench-{name}.rgba"));
            std::fs::write(&path, &f.layer).unwrap();
            println!("{name}: layer left in {}", path.display());
        }
    }
    let free: Vec<f64> = ratios.iter().map(|r| r.0).collect();
    let moved: Vec<f64> = ratios.iter().map(|r| r.1).collect();
    let (free, moved) = (median_and_p90(&free).0, median_and_p90(&moved).0);
    println!("resident against windows, the middle round: freehand {free:.2}, shape moves {moved:.2} ({ratios:.2?})");
    let differ = windows.layer.iter().zip(&resident.layer).filter(|(a, b)| a != b).count();
    assert_eq!(differ, 0, "resident wet paint came out otherwise than windowed");
    assert!(free <= 1.0, "freehand frames resident took {free:.2} of the windows' time");
    assert!(moved <= 0.9, "shape moves resident took {moved:.2} of the windows' time");
}

/// A long wet stroke's `n` small stamps, zigzagging down a canvas `width` × `height` a little apart,
/// eight a display frame (as a pen drawing quickly lays them).
fn long_wet_stroke(n: usize, width: u32, height: u32) -> Vec<Stamp> {
    let (w, h) = (width as f32 - 20.0, height as f32 - 20.0);
    (0..n)
        .map(|i| {
            let across = (i as f32 / 160.0).fract();
            let x = 10.0 + w * (1.0 - (2.0 * across - 1.0).abs());
            let y = 10.0 + h * i as f32 / n as f32;
            Stamp { time_ms: i as f64 * 2.0, distance: i as f32 * 3.0, ..Stamp::round(Vec2::new(x, y), 4.0, 0.8) }
        })
        .collect()
}

/// Wet paint with wet edges (put together with what it is laid on as it goes).
fn long_wet_style() -> StrokeStyle {
    StrokeStyle {
        wet_pull: Some(0.9),
        wet_edges: 0.5,
        grade: 1.0,
        dilution: 0.4,
        load: 0.3,
        rendering: Rendering::Gradual,
        ..StrokeStyle::new(StrokeTool::Paint, [0.1, 0.3, 0.8], 1.0)
    }
}

/// Stripes of red, yellow and white down a picture `width` × `height`, 24 pixels wide.
fn stripes(width: u32, height: u32) -> Vec<u8> {
    (0..width * height)
        .flat_map(|i| match (i % width / 24) % 3 {
            0 => [230, 60, 40, 255],
            1 => [250, 220, 80, 255],
            _ => [255, 255, 255, 255],
        })
        .collect()
}

/// `stamps` of `style` laid as one stroke on a canvas `width` × `height` over stripes of colour,
/// all in the one render that lays them (frames fallen behind, or work run without a frame), or
/// (`each`) a render for each lot of 40 as they come, the buffers of the render's painting held to
/// `most` bytes each where given: the layer, and the canvas's buffers of uniforms, smudge stamps
/// and wet passes as it left them (see `Canvas::paint_buffers`).
fn wet_laid(
    gpu: &Gpu,
    (width, height): (u32, u32),
    style: StrokeStyle,
    stamps: &[Stamp],
    (most, each): (Option<u64>, bool),
) -> (Vec<u8>, ([u64; 3], u64)) {
    let mut doc = Document::new(width, height);
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    canvas.set_buffer_most(most);
    canvas.upload_layer(gpu, doc.current(), &stripes(width, height)).unwrap();
    canvas.begin_stroke(doc.current(), style);
    for lot in stamps.chunks(40) {
        canvas.add_stamps(lot);
        if each {
            canvas.render(gpu, &mut doc, None);
        }
    }
    canvas.end_stroke();
    canvas.render(gpu, &mut doc, None);
    (canvas.read_layer(gpu, doc.current()).unwrap(), canvas.paint_buffers())
}

/// The canvas flickering as wet brushes painted, on an AMD laptop's Direct3D 12 (discord): a render
/// that laid a long wet stroke at once made its buffer of wet passes for all of the stroke's stamps, a
/// pass of 8 KB each, though each piece of the render's work sent writes its own from the buffer's
/// start. Past 2^18 stamps that came to 4 GB, more than the GPU makes (2 GB): the buffer and every
/// bind group of it were invalid from then on, and each render laying wet paint after it failed
/// whole. Here the same on a GPU held to buffers of 32 MB, where 4097 stamps at once were past
/// it: 5000 of them lay with no GPU error, as on the GPU as it is and as the same stroke laid a lot
/// a render; and neither GPU keeps more than a piece's passes (512 of them, 4 MB), where they kept
/// 8192 (64 MB). (Wet paint needs buffers of 17 MB to carry its plots.)
#[test]
fn a_long_wet_stroke_laid_at_once_keeps_its_passes_to_a_buffer_the_gpu_makes() {
    let Some(full) = gpu() else { return };
    let limits = wgpu::Limits {
        max_buffer_size: 32 << 20,
        max_storage_buffer_binding_size: full.device.limits().max_storage_buffer_binding_size.min(32 << 20),
        ..full.device.limits()
    };
    let Ok(held) = Gpu::headless_limited(limits) else { return };
    assert_eq!(held.device.limits().max_buffer_size, 32 << 20);
    let (_check, _held_check) = (NoErrors(&full), NoErrors(&held));
    let stamps = long_wet_stroke(5000, 512, 256);
    let (on_full, (full_buffers, _)) = wet_laid(&full, (512, 256), long_wet_style(), &stamps, (None, false));
    let (at_once, (held_buffers, made)) = wet_laid(&held, (512, 256), long_wet_style(), &stamps, (None, false));
    let (in_lots, _) = wet_laid(&held, (512, 256), long_wet_style(), &stamps, (None, true));
    eprintln!(
        "uniforms', smudge stamps', wet passes' buffers: {:?} KB, held to 32 MB {:?} KB ({made} more)",
        full_buffers.map(|b| b >> 10),
        held_buffers.map(|b| b >> 10)
    );
    assert_eq!(held.errors(), 0, "GPU errors held to 32 MB buffers");
    for buffers in [full_buffers, held_buffers] {
        assert!(buffers.iter().all(|&b| b <= 32 << 20), "{buffers:?}");
        assert!(buffers[2] <= 4 << 20, "wet passes for more than a piece of the work: {} KB", buffers[2] >> 10);
    }
    // it laid paint, as laid a lot a render and on the GPU as it is
    let under = stripes(512, 256);
    let painted = at_once.as_chunks::<4>().0.iter().zip(under.as_chunks::<4>().0).filter(|(p, u)| p != u).count();
    let differ = |other: &[u8]| at_once.iter().zip(other).filter(|(a, b)| a != b).count();
    let (from_lots, from_full) = (differ(&in_lots), differ(&on_full));
    eprintln!(
        "{painted} of {} pixels painted; channels otherwise: {from_lots} a lot a render, {from_full} unheld",
        512 * 256
    );
    assert!(painted > 20_000, "{painted} pixels painted");
    assert_eq!(from_lots, 0, "laid at once, {from_lots} channels came out otherwise than a lot a render");
    assert_eq!(from_full, 0, "held to 32 MB buffers, {from_full} channels came out otherwise");
}

/// Wet paint whose passes laid together come to more than a buffer of them holds (held here to 8
/// passes a buffer, and the uniforms to 256) lays them a buffer at a time, with no GPU error and
/// the same picture as laid with room for them, its buffers within what they were held to. With
/// wet edges and without.
#[test]
fn wet_paint_past_what_a_buffer_of_its_passes_holds_lays_a_buffer_at_a_time() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let stamps = long_wet_stroke(1200, 384, 192);
    for style in [long_wet_style(), StrokeStyle { wet_edges: 0.0, ..long_wet_style() }] {
        let (roomy, _) = wet_laid(&gpu, (384, 192), style, &stamps, (None, false));
        let (held, (buffers, made)) = wet_laid(&gpu, (384, 192), style, &stamps, (Some(64 << 10), false));
        let differ = roomy.iter().zip(&held).filter(|(a, b)| a != b).count();
        let most = roomy.iter().zip(&held).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
        eprintln!(
            "wet edges {}: {made} buffers of wet passes made past the first, buffers {:?} KB; {differ} channels \
             differ, by {most} at most",
            style.wet_edges,
            buffers.map(|b| b >> 10)
        );
        assert!(made > 10, "the passes never came past a buffer: {made}");
        assert!(buffers.iter().all(|&b| b <= 64 << 10), "{buffers:?}");
        assert_eq!(differ, 0, "laid a buffer at a time, {differ} channels came out otherwise (by {most})");
    }
}

/// A render whose work comes to more uniforms than a buffer holds (held here to 256 slots, a stroke
/// of 400 lots of stamps taking two each) lays as many as fit and leaves the rest to the renders
/// after it, with no GPU error and the same picture as laid in one.
#[test]
fn work_past_what_a_buffer_of_uniforms_holds_waits_for_the_next_render() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let stamps: Vec<Stamp> =
        (0..400).map(|i| dot(Vec2::new(8.0 + i as f32 * 0.6, 32.0 + (i % 7) as f32), 6.0)).collect();
    let lay = |most: Option<u64>| {
        let mut doc = Document::new(256, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.set_buffer_most(most);
        canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 0.5));
        for stamp in &stamps {
            canvas.add_stamps(std::slice::from_ref(stamp));
        }
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        (canvas.read_layer(&gpu, doc.current()).unwrap(), canvas.paint_buffers().0)
    };
    let (roomy, _) = lay(None);
    let (held, buffers) = lay(Some(64 << 10));
    eprintln!("held to 64 KB: buffers {:?} KB", buffers.map(|b| b >> 10));
    assert!(buffers.iter().all(|&b| b <= 64 << 10), "{buffers:?}");
    assert!(roomy.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count() > 3000);
    assert_eq!(roomy, held, "laid over more renders, it came out otherwise");
}

/// A grain one value all over is read as it is, even read sharp: a stand-in's texels, stirred for
/// fine detail, would give it detail it hasn't. A white one multiplied leaves a soft stamp's
/// coverage as it is, a grey one at 200 takes the same share of it everywhere; a grain with
/// detail is still stirred, read sharp.
#[test]
fn a_plain_grain_is_read_as_it_is_even_sharp() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let n = TEXTURE_SIZE;
    // a soft stamp's coverage along its middle row, its grain `grain` (none: no grain) multiplied
    // in, read sharp; and whether it was read sharp
    let laid = |grain: Option<Vec<u8>>| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut brush = Brush::round_pen();
        brush.grain.source = grain.and_then(Source::new);
        let mut s = StrokeStyle {
            grain_mode: procraft_engine::brush::GrainMode::Moving,
            grain_depth: 1.0,
            grain_scale: 40.0,
            grain_blend: 1,
            grain_sharp: true,
            hardness: 0.0,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        canvas.use_sources(&gpu, &mut s, &brush);
        let sharp = s.grain_sharp;
        canvas.begin_stroke(doc.current(), s);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 24.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        ((8..56).map(|x| pixel(&layer, 64, x, 32)[3]).collect::<Vec<u8>>(), sharp)
    };
    let (bare, _) = laid(None);
    assert!(bare.iter().any(|&a| a > 0 && a < 200), "a soft stamp: {bare:?}");
    let (white, sharp) = laid(Some(vec![255; n * n]));
    assert!(!sharp);
    let most = bare.iter().zip(&white).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
    assert!(most <= 1, "{most} apart on white: {bare:?} {white:?}");
    let (grey, _) = laid(Some(vec![200; n * n]));
    for (a, g) in bare.iter().zip(&grey) {
        let want = f32::from(*a) * 200.0 / 255.0;
        assert!((f32::from(*g) - want).abs() <= 1.5, "{g} for {want} on grey: {bare:?} {grey:?}");
    }
    let (_, sharp) = laid(Some((0..n * n).map(|i| if i % 2 == 0 { 255 } else { 128 }).collect()));
    assert!(sharp, "a grain with detail is still read sharp");
}

#[test]
#[ignore = "timing comparison on the same GPU"]
fn painting_and_transform_frame_times() {
    use std::time::Instant;

    let gpu = gpu().unwrap();
    let _check = NoErrors(&gpu);
    let adapter = gpu.adapter.get_info();
    let mut doc = Document::new(4096, 4096);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    let mut draw = |canvas: &mut Canvas| {
        canvas.render_finished(&gpu, &mut doc);
        gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    };
    let report = |name, mut times: Vec<f64>| {
        times.sort_by(f64::total_cmp);
        eprintln!(
            "{name}: p50 {:.3} ms, p95 {:.3} ms ({} frames)",
            times[times.len() / 2],
            times[times.len() * 95 / 100],
            times.len()
        );
    };
    eprintln!("{} ({:?})", adapter.name, adapter.backend);
    canvas.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
    let mut times = Vec::new();
    for frame in 0..112 {
        let stamps: Vec<_> =
            (0..24).map(|n| dot(Vec2::new(120.0 + frame as f32 * 25.0 + n as f32, 800.0), 52.0)).collect();
        let start = Instant::now();
        canvas.add_stamps(&stamps);
        draw(&mut canvas);
        if frame >= 16 {
            times.push(start.elapsed().as_secs_f64() * 1000.0);
        }
    }
    report("painting", times);
    canvas.end_stroke();
    draw(&mut canvas);

    canvas.begin_transform(layer);
    draw(&mut canvas);
    let mut times = Vec::new();
    for frame in 0..112 {
        let start = Instant::now();
        canvas.set_transform([1.0, 0.0, -(frame as f32), 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], Resample::Bilinear);
        draw(&mut canvas);
        if frame >= 16 {
            times.push(start.elapsed().as_secs_f64() * 1000.0);
        }
    }
    canvas.end_transform(true);
    draw(&mut canvas);
    report("transform", times);
}

/// On a GPU seen to be slow, a stroke's stamps go in pieces of no more than it gets through in a
/// short while (a desktop's built-in GPU lost its device to 640 ms pieces of a heavy wet dual
/// brush's work): cut so, paint laid in place (dry and wet), stamps in a stroke's textures and
/// smudges come out bit for bit as sent whole, in many more pieces. (On OpenGL they go as ever.)
#[test]
fn a_slow_gpus_stamps_are_cut_into_short_pieces_and_come_out_alike() {
    let Some(gpu) = gpu() else { return };
    if gpu.is_gl() {
        return;
    }
    let _check = NoErrors(&gpu);
    let stamps = |n: usize| -> Vec<Stamp> {
        (0..n)
            .map(|i| {
                let t = i as f32;
                Stamp {
                    time_ms: i as f64 * 2.0,
                    distance: t * 1.6,
                    ..Stamp::round(Vec2::new(60.0 + t * 1.6, 120.0 + 40.0 * (t * 0.05).sin()), 120.0, 0.5)
                }
            })
            .collect()
    };
    let wet = StrokeStyle {
        wet_pull: Some(0.9),
        dilution: 0.6,
        load: 0.3,
        ..StrokeStyle::new(StrokeTool::Paint, [0.8, 0.3, 0.1], 1.0)
    };
    let in_place = StrokeStyle {
        rendering: Rendering::Gradual,
        laid_in_place: true,
        ..StrokeStyle::new(StrokeTool::Paint, [0.2, 0.4, 0.8], 0.6)
    };
    let styles = [
        ("paint", StrokeStyle::new(StrokeTool::Paint, [0.1, 0.4, 0.9], 0.7)),
        ("paint laid in place", in_place),
        ("smudge", StrokeStyle::new(StrokeTool::Smudge, [0.0; 3], 1.0)),
        ("wet paint", wet),
    ];
    for (name, stroke) in styles {
        // (`rate`: the GPU taken to get through this much work a ms, of each kind)
        let laid = |rate: Option<f64>| {
            let mut doc = Document::new(800, 240);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.5, 0.6, 0.2], 1.0));
            canvas.add_stamps(
                &(0..40).map(|i| Stamp::round(Vec2::new(i as f32 * 20.0, 120.0), 80.0, 1.0)).collect::<Vec<_>>(),
            );
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            canvas.set_in_place_rate(rate);
            canvas.set_dry_paced(true, rate);
            let before = canvas.pieces_sent();
            canvas.begin_stroke(doc.current(), stroke);
            canvas.add_stamps(&stamps(300));
            canvas.render(&gpu, &mut doc, None);
            canvas.replace_stamps(&stamps(420));
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            (canvas.read_layer(&gpu, doc.current()).unwrap(), canvas.pieces_sent() - before)
        };
        let (whole, sent_whole) = laid(None);
        // (a millionth of the work a ms: every piece the least one)
        let (cut, sent_cut) = laid(Some(1.0));
        assert!(sent_cut >= sent_whole + 4, "{name}: {sent_cut} pieces, {sent_whole} sent whole");
        assert!(whole.chunks(4).filter(|p| p[3] > 0).count() > 4000, "{name}: laid");
        assert!(whole == cut, "{name}: laid differently in short pieces");
    }
}

/// What the brush cursor's outline is checked over: a column of 10 target pixels each (sRGB),
/// black to white through the greys measured under the phone's, and a colour.
const UNDER_OUTLINE: [[u8; 3]; 8] =
    [[0, 0, 0], [3, 3, 5], [0x3d; 3], [0x78; 3], [0x80; 3], [0xb8; 3], [255; 3], [40, 120, 200]];

/// A canvas 80 x 20 in columns of [`UNDER_OUTLINE`] shown 1:1 at (0, 10) on a target of `format`
/// 80 x 40, the surround (a dark grey) above and below it, `traced` (the window's own view or
/// not), after the brush cursor's outlines `outlines` (loops and width, target pixels) were set
/// one after another (none: never set). The target's pixels.
fn outlined(gpu: &Gpu, format: wgpu::TextureFormat, traced: bool, outlines: &[(&[Vec<[f32; 2]>], f32)]) -> Vec<u8> {
    let (width, height) = (80, 20);
    let mut doc = Document::new(width, height);
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    let mut layer = Vec::with_capacity((width * height * 4) as usize);
    for _ in 0..height {
        for x in 0..width {
            let [r, g, b] = UNDER_OUTLINE[(x / 10) as usize];
            layer.extend_from_slice(&[r, g, b, 255]);
        }
    }
    canvas.upload_layer(gpu, doc.current(), &layer).unwrap();
    for &(loops, line) in outlines {
        canvas.set_cursor_outline(gpu, loops, line);
    }
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("outlined"),
        size: wgpu::Extent3d { width: 80, height: 40, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let to_screen = procraft_engine::geom::Affine { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 10.0 };
    canvas.render(
        gpu,
        &mut doc,
        Some(Target {
            view: &view,
            format,
            size: (80, 40),
            to_screen,
            surround: [0.2, 0.2, 0.2],
            grid: None,
            selection: None,
            backdrop: None,
            convert: None,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced,
        }),
    );
    read(gpu, &target, 80, 40)
}

/// Across the canvas's middle (rows 19 to 21, as 1 pt is 3 pixels on a 3x phone) and the
/// surround above it (rows 3 to 5), each a straight loop of two points.
fn outline_rows() -> Vec<Vec<[f32; 2]>> {
    vec![vec![[0.0, 20.5], [80.0, 20.5]], vec![[0.0, 4.5], [80.0, 4.5]]]
}

/// Each of the outline's pixels in `on` is `ink` of the same pixel without it (`off`), each channel
/// as stored (0..1 sRGB-encoded) within 2 levels, in the middle of each column of the canvas and
/// over the surround; the rows either side of the line are as they were.
fn check_outline(on: &[u8], off: &[u8], ink: fn(f32) -> f32, format: wgpu::TextureFormat) {
    let mut worst = 0;
    for y in [3, 4, 5, 19, 20, 21] {
        for x in (0..8).map(|c| c * 10 + 5) {
            let (got, under) = (pixel(on, 80, x, y), pixel(off, 80, x, y));
            for k in 0..3 {
                let want = (ink(f32::from(under[k]) / 255.0) * 255.0).round() as u8;
                let miss = got[k].abs_diff(want);
                worst = worst.max(miss);
                assert!(miss <= 2, "{format:?} at ({x}, {y}): {got:?} over {under:?}, channel {k} wants {want}");
            }
        }
    }
    for y in [1, 7, 17, 23] {
        for x in 0..80 {
            assert_eq!(pixel(on, 80, x, y), pixel(off, 80, x, y), "{format:?} at ({x}, {y}): beside the line");
        }
    }
    println!("{format:?}: the outline within {worst} levels of 1 - v² over every grey and the surround");
}

/// The phone's brush cursor: a 1-pt line each of whose pixels is 1 - v² of the value v shown
/// under it, each channel as the screen holds it (sRGB-encoded): white over black (#FEFEFE over
/// #030305), #F0 over #3D, #C6 over #78, #7A over #B8, near-black over white. The same maths on a
/// target that encodes sRGB itself, and over the surround as over the canvas.
#[test]
fn the_brush_cursor_s_outline_is_one_less_the_square_of_what_it_crosses() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let rows = outline_rows();
    for format in [wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureFormat::Rgba8UnormSrgb] {
        let off = outlined(&gpu, format, true, &[]);
        let on = outlined(&gpu, format, true, &[(&rows, 3.0)]);
        check_outline(&on, &off, |v| 1.0 - v * v, format);
        // the measured ones, as read on the phone (±2 levels of what the maths give)
        let at = |column: u32| pixel(&on, 80, column * 10 + 5, 20);
        assert!(at(1).iter().take(3).all(|&c| c >= 0xFC), "{format:?} over #030305: {:?}", at(1));
        assert!(at(3).iter().take(3).all(|&c| c.abs_diff(0xC6) <= 2), "{format:?} over #78: {:?}", at(3));
        assert!(at(5).iter().take(3).all(|&c| c.abs_diff(0x7A) <= 2), "{format:?} over #B8: {:?}", at(5));
        assert!(at(6).iter().take(3).all(|&c| c <= 2), "{format:?} over white: {:?}", at(6));
    }
}

/// The check above tells the screen's values from light's: the same outline held to 1 - L² of
/// the linear light L under it fails over the greys on a target that encodes sRGB itself.
#[test]
#[should_panic(expected = "wants")]
fn the_brush_cursor_s_outline_is_not_worked_out_in_linear_light() {
    let Some(gpu) = gpu() else { panic!("no GPU: wants one") };
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let rows = outline_rows();
    let off = outlined(&gpu, format, true, &[]);
    let on = outlined(&gpu, format, true, &[(&rows, 3.0)]);
    check_outline(
        &on,
        &off,
        |v| {
            let l = if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
            let l = 1.0 - l * l;
            if l <= 0.003_130_8 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 }
        },
        format,
    );
}

/// With no outline set, or one set and taken away again, or one on a target that isn't the
/// window's own view (a second display, a picture read back), the frames are byte for byte as
/// they were before the outline was made.
#[test]
fn without_the_brush_cursor_s_outline_the_frames_are_as_they_were() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let rows = outline_rows();
    for format in [wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureFormat::Rgba8UnormSrgb] {
        let never = outlined(&gpu, format, true, &[]);
        assert_eq!(outlined(&gpu, format, true, &[(&rows, 3.0), (&[], 3.0)]), never, "{format:?}: taken away");
        assert_eq!(outlined(&gpu, format, true, &[(&rows, 0.0)]), never, "{format:?}: no width");
        let bad = vec![vec![[f32::NAN, 1.0], [3.0, 4.0]]];
        assert_eq!(outlined(&gpu, format, true, &[(&bad, 3.0)]), never, "{format:?}: a point not finite");
        assert_eq!(outlined(&gpu, format, false, &[(&rows, 3.0)]), never, "{format:?}: not the window's view");
        assert_ne!(outlined(&gpu, format, true, &[(&rows, 3.0)]), never, "{format:?}: shown");
    }
}

/// A stamp laid behind (a plugin brush engine's dab flag 131072) goes under the paint the layer
/// held before the stroke: over opaque red it leaves the red, over half-clear red it shows half,
/// over nothing it is its own colour; laid after the stroke's own paint it brings that earlier red
/// back over it, as far as it covers. A stroke building up gradually takes it as any stamp: over
/// its own full paint it adds nothing, and a plain stamp after it adds nothing either. Laid
/// "over", by the plain stamp pass (or by the rule pass in fragments, on a GPU without compute
/// passes); gradually, by the rule's pass. Before the GPU knew behind stamps, each was laid as a
/// plain one: blue over the red.
#[test]
fn a_stamp_laid_behind_goes_under_the_paint_before_the_stroke() {
    let backends: Vec<(&str, Gpu)> = [("compute", Gpu::headless()), ("fragments", Gpu::headless_old())]
        .into_iter()
        .filter_map(|(name, gpu)| Some((name, gpu.ok()?)))
        .collect();
    if backends.is_empty() {
        return eprintln!("skipped: no GPU");
    }
    let (width, height) = (48u32, 64u32);
    // columns 16 px wide: opaque red, half-clear red (premultiplied), clear
    let mut layer = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..32 {
            let i = ((y * width + x) * 4) as usize;
            layer[i..i + 4].copy_from_slice(if x < 16 { &[255, 0, 0, 255] } else { &[128, 0, 0, 128] });
        }
    }
    let (red, half, blue) = ([255, 0, 0, 255], [128, 0, 127, 255], [0, 0, 255, 255]);
    let behind = |at: Vec2| Stamp { behind: true, ..dot(at, 6.0) };
    for ((name, gpu), (rendering, rows)) in backends.iter().flat_map(|b| {
        [
            // each row 16 px tall: behind; plain; plain then behind; behind then plain
            (Rendering::BuildUp, [[red, half, blue], [blue; 3], [red, half, blue], [blue; 3]]),
            (Rendering::Gradual, [[red, half, blue], [blue; 3], [blue; 3], [red, half, blue]]),
        ]
        .map(|r| (b, r))
    }) {
        let _check = NoErrors(gpu);
        let mut doc = Document::new(width, height);
        let mut canvas = Canvas::new(gpu, &doc).unwrap();
        canvas.put_layer(doc.current(), layer.clone());
        canvas.render(gpu, &mut doc, None);
        let mut s = StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 1.0], 1.0);
        s.rendering = rendering;
        canvas.begin_stroke(doc.current(), s);
        let mut stamps = Vec::new();
        for col in 0..3 {
            let at = |row: u32| Vec2::new(col as f32 * 16.0 + 8.0, row as f32 * 16.0 + 8.0);
            stamps.extend([behind(at(0)), dot(at(1), 6.0), dot(at(2), 6.0), behind(at(2)), behind(at(3))]);
            stamps.push(dot(at(3), 6.0));
        }
        canvas.add_stamps(&stamps);
        canvas.render(gpu, &mut doc, None);
        canvas.end_stroke();
        canvas.render(gpu, &mut doc, None);
        let px = canvas.read_layer(gpu, doc.current()).unwrap();
        for (row, want) in rows.iter().enumerate() {
            for (col, want) in want.iter().enumerate() {
                let got = pixel(&px, width, col as u32 * 16 + 8, row as u32 * 16 + 8);
                let off = got.iter().zip(want).map(|(g, w)| g.abs_diff(*w)).max().unwrap();
                assert!(off <= 2, "{name} {rendering:?} row {row} column {col}: {got:?}, not {want:?}");
            }
        }
    }
}

/// Which stamps of [`glaze_dual_frames`]' stroke have hues of their own: none (all in the stroke's
/// own colour), each, or those of its later half.
#[derive(Clone, Copy, PartialEq)]
enum Hues {
    Own,
    Each,
    Later,
}

/// The stroke of a big watercolour dual brush built up towards its transfer, as a reporter's set's
/// (#554), frame by frame: its own stamps and its second's for each frame, on a canvas `side` square
/// (sized by it: at 1024 the brush is 250 px across). Eight stamps a step, the steps under a
/// hundredth of its size apart, each thrown a little off the path, through a shape and a moving
/// grain; its second two and a half times its size, a soft round tip, sixteen a step every 2% of its
/// size, thrown further. The pressure rises over the stroke's first sixth, wavers, and falls over
/// its last tenth, the stamps' size, cover and transfer with it. `hues`: which stamps' hues are a
/// little their own, so that a pixel takes each one's colour for itself.
fn glaze_dual_frames(side: u32, hues: Hues) -> Vec<(Vec<Stamp>, Vec<Stamp>)> {
    let u = side as f32 / 1024.0;
    let steps = 292usize;
    let mut seed = 0x9e37_79b9u32;
    let mut rand = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed >> 8) as f32 / 16_777_216.0
    };
    let pressure = |s: f32| {
        if s < 0.16 {
            0.3 + 0.5 * s / 0.16
        } else if s > 0.9 {
            0.8 - 0.4 * (s - 0.9) / 0.1
        } else {
            0.8 + 0.04 * (s * 40.0).sin()
        }
    };
    let mut frames = Vec::new();
    let (mut own, mut second) = (Vec::new(), Vec::new());
    for i in 0..steps {
        let p = pressure(i as f32 / steps as f32);
        let tinted = match hues {
            Hues::Own => false,
            Hues::Each => true,
            Hues::Later => i >= steps / 2,
        };
        let at = Vec2::new(u * (220.0 + 2.0 * i as f32), u * (512.0 + 60.0 * (i as f32 * 0.02).sin()));
        for _ in 0..8 {
            let center = at + Vec2::new(rand() * 2.0 - 1.0, rand() * 2.0 - 1.0) * (u * 22.0);
            let hue = if tinted { 0.1 * (rand() - 0.5) } else { 0.0 };
            own.push(Stamp {
                angle: 0.3 * (i as f32 * 0.05).sin(),
                transfer: 0.07 + 0.93 * p,
                grain_offset: center * 0.7,
                time_ms: i as f64,
                distance: 2.0 * u * i as f32,
                tint: Tint { hue, ..Tint::NONE },
                ..Stamp::round(center, u * 125.0 * (0.5 + 0.5 * p), 0.2 + 0.6 * p)
            });
        }
        if i.is_multiple_of(6) {
            for _ in 0..16 {
                let center = at + Vec2::new(rand() * 2.0 - 1.0, rand() * 2.0 - 1.0) * (u * 90.0);
                let hue = if tinted { 0.1 * (rand() - 0.5) } else { 0.0 };
                second.push(Stamp {
                    time_ms: i as f64,
                    distance: 2.0 * u * i as f32,
                    tint: Tint { hue, ..Tint::NONE },
                    ..Stamp::round(center, u * 311.0, 0.6)
                });
            }
        }
        if i % 8 == 7 || i + 1 == steps {
            frames.push((std::mem::take(&mut own), std::mem::take(&mut second)));
        }
    }
    frames
}

/// [`glaze_dual_frames`]' stroke drawn frame by frame on a canvas `side` square, its second cutting
/// it by dual mode `mode`, the GPU waited for after each frame; `near`: passing over the stamps
/// that can't change a pixel (as it does), else laying every stamp on every pixel under it (as it
/// did). The layer it leaves, and how long the stroke took from its first stamp to its end laid.
fn glaze_dual_laid(gpu: &Gpu, side: u32, mode: u32, near: bool, hues: Hues) -> (Vec<u8>, f64) {
    let (layer, ms, _) = glaze_dual_laid_as(gpu, side, mode, (near, true), hues);
    (layer, ms)
}

/// [`glaze_dual_laid`], each stamp listed only on the tiles it can paint (`tight`, as they are) or
/// on every tile of the square about it (as they were); and besides, how many stamps the stroke's
/// pixels went through.
fn glaze_dual_laid_as(gpu: &Gpu, side: u32, mode: u32, (near, tight): (bool, bool), hues: Hues) -> (Vec<u8>, f64, u64) {
    use procraft_gpu::SecondStroke;
    let mut doc = Document::new(side, side);
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    canvas.set_passes_near(near);
    canvas.set_lists_tight(tight);
    // (as they were, its second was laid wherever it reaches too: see `second_waits.rs`)
    canvas.set_second_waits(tight);
    let colour = [0.9, 0.2, 0.1];
    let first = StrokeStyle {
        rendering: Rendering::Capped,
        shape: Some(0),
        grain: Some(0),
        grain_mode: procraft_engine::brush::GrainMode::Moving,
        grain_depth: 0.45,
        grain_scale: 40.0,
        ..StrokeStyle::new(StrokeTool::Paint, colour, 1.0)
    };
    let second =
        StrokeStyle { rendering: Rendering::Capped, hardness: 0.3, ..StrokeStyle::new(StrokeTool::Paint, colour, 1.0) };
    canvas.render(gpu, &mut doc, None);
    gpu.flush();
    let started = std::time::Instant::now();
    canvas.begin_dual_stroke(
        doc.current(),
        first,
        SecondStroke { style: second, mode, threshold: -1.0, classic: false },
    );
    for (own, seconds) in glaze_dual_frames(side, hues) {
        canvas.add_second_stamps(&seconds);
        canvas.add_stamps(&own);
        canvas.render(gpu, &mut doc, None);
        gpu.flush();
    }
    canvas.end_stroke();
    for _ in 0..400 {
        canvas.render(gpu, &mut doc, None);
        gpu.flush();
        if !canvas.lays_over_frames() {
            break;
        }
    }
    let ms = started.elapsed().as_secs_f64() * 1e3;
    (canvas.read_layer(gpu, doc.current()).unwrap(), ms, canvas.rule_listed())
}

/// The second's stamps of [`glaze_dual_frames`]' stroke drawn as a stroke of their own, built up
/// towards their transfer (full, each stamp's: a pixel under enough of them is as good as full, and
/// goes on taking each later stamp's colour for its cover of the pixel's); `near` and what it gives
/// as in [`glaze_dual_laid`].
fn glaze_laid_alone(gpu: &Gpu, side: u32, near: bool, hues: Hues) -> (Vec<u8>, f64) {
    let mut doc = Document::new(side, side);
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    canvas.set_passes_near(near);
    let style = StrokeStyle {
        rendering: Rendering::Capped,
        hardness: 0.3,
        ..StrokeStyle::new(StrokeTool::Paint, [0.9, 0.2, 0.1], 1.0)
    };
    canvas.render(gpu, &mut doc, None);
    gpu.flush();
    let started = std::time::Instant::now();
    canvas.begin_stroke(doc.current(), style);
    for (_, stamps) in glaze_dual_frames(side, hues) {
        canvas.add_stamps(&stamps);
        canvas.render(gpu, &mut doc, None);
        gpu.flush();
    }
    canvas.end_stroke();
    for _ in 0..400 {
        canvas.render(gpu, &mut doc, None);
        gpu.flush();
        if !canvas.lays_over_frames() {
            break;
        }
    }
    let ms = started.elapsed().as_secs_f64() * 1e3;
    (canvas.read_layer(gpu, doc.current()).unwrap(), ms)
}

/// How far two layers are apart: the pixels painted in either, those of them apart at all, those
/// apart by more than a step of 8 bits in any channel, and the most any channel is apart.
fn layers_apart(a: &[u8], b: &[u8]) -> (usize, usize, usize, u8) {
    let by = |x: &[u8], y: &[u8]| x.iter().zip(y).map(|(p, q)| p.abs_diff(*q)).max().unwrap_or(0);
    let pairs = || a.chunks(4).zip(b.chunks(4));
    let painted = pairs().filter(|(x, y)| x[3] > 0 || y[3] > 0).count();
    let apart = pairs().filter(|(x, y)| x != y).count();
    let beyond = pairs().filter(|(x, y)| by(x, y) > 1).count();
    (painted, apart, beyond, by(a, b))
}

/// A stroke built up towards its transfer passes over the stamps that can't change a pixel, and
/// comes out as with every stamp laid (#554). A stamp whose transfer the pixel has reached changes
/// nothing there: passed over unread, the stroke is the same bit for bit (shown with stamps each
/// tinted its own way, where no more is passed over: a dual brush's, and a stroke of full transfer
/// alone, whose pixels once full go on taking each stamp's colour). Where the stamps are all in the
/// stroke's own colour, those that could raise a pixel by no more than a 262144th are passed over
/// too: the stroke (a reporter's watercolour dual brush's, see [`glaze_dual_frames`]) then comes
/// out within a step of 8 bits of every stamp laid where its second cuts it by Multiply and where
/// it is laid alone, and by Linear Height (the reporter's, which makes up to a hundred times as
/// much of a difference where its second is thin) all but a few pixels in a thousand do, none
/// further than the half floats it is kept in already tell apart through that mode. Printed: how
/// far apart each comes out.
#[test]
fn a_glaze_passing_over_the_stamps_a_pixel_is_past_comes_out_as_with_every_stamp_laid() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let side = 256;
    for (name, mode) in [("Multiply", 1u32), ("Linear Height", 28)] {
        let (every, _) = glaze_dual_laid(&gpu, side, mode, false, Hues::Own);
        let (passed, _) = glaze_dual_laid(&gpu, side, mode, true, Hues::Own);
        let (painted, apart, beyond, most) = layers_apart(&every, &passed);
        println!(
            "{name}, one colour: {painted} pixels painted; passing over, {apart} apart from every stamp laid, \
             {beyond} by more than a step of 8 bits, {most} at most"
        );
        assert!(painted > 4000, "{name}: {painted} pixels painted");
        if mode == 1 {
            assert!(most <= 1, "{name}: {most} steps apart from every stamp laid");
        } else {
            assert!(
                beyond * 200 <= painted && most <= 24,
                "{name}: {beyond} of {painted} pixels apart, by {most} at most"
            );
        }
        let (every, _) = glaze_dual_laid(&gpu, side, mode, false, Hues::Each);
        let (passed, _) = glaze_dual_laid(&gpu, side, mode, true, Hues::Each);
        let (painted, apart, _, most) = layers_apart(&every, &passed);
        println!(
            "{name}, each stamp tinted: {painted} pixels painted; passing over, {apart} apart (by {most} at most)"
        );
        assert!(painted > 4000, "{name}, tinted: {painted} pixels painted");
        assert_eq!(apart, 0, "{name}, tinted: only stamps that change nothing are passed over");
    }
    // alone, at full transfer
    let (every, _) = glaze_laid_alone(&gpu, side, false, Hues::Own);
    let (passed, _) = glaze_laid_alone(&gpu, side, true, Hues::Own);
    let own = passed.clone();
    let (painted, apart, _, most) = layers_apart(&every, &passed);
    println!("alone, one colour: {painted} pixels painted; passing over, {apart} apart (by {most} at most)");
    assert!(painted > 4000 && most <= 1, "alone: {painted} pixels painted, {most} steps apart from every stamp laid");
    let (every, _) = glaze_laid_alone(&gpu, side, false, Hues::Each);
    let (passed, _) = glaze_laid_alone(&gpu, side, true, Hues::Each);
    let (painted, apart, _, most) = layers_apart(&every, &passed);
    println!("alone, each stamp tinted: {painted} pixels painted; passing over, {apart} apart (by {most} at most)");
    assert!(painted > 4000, "alone, tinted: {painted} pixels painted");
    // (a stroke alone isn't carried from lot to lot in full floats as a dual brush's parts are, and
    // has come out a level apart in a few pixels from one run to the next, laid the same way)
    assert!(
        most <= 1 && apart * 500 <= painted,
        "alone, tinted: only stamps that change nothing are passed over ({apart} pixels apart, by {most} at most)"
    );
    // its later half tinted: over pixels the first half left full, in the stroke's own colour, a
    // tinted stamp is still read (the pixel takes its colour for its cover of it)
    let (every, _) = glaze_laid_alone(&gpu, side, false, Hues::Later);
    let (passed, _) = glaze_laid_alone(&gpu, side, true, Hues::Later);
    let (_, apart, _, most) = layers_apart(&every, &passed);
    let (_, recoloured, _, by) = layers_apart(&own, &passed);
    println!(
        "alone, its later half tinted: passing over, {apart} apart (by {most} at most); {recoloured} pixels \
         otherwise than all in one colour (by {by} at most)"
    );
    assert!(by > 8, "the tinted half changed no pixel's colour: by {by} at most");
    assert!(most <= 1, "alone, its later half tinted: {most} steps apart from every stamp laid");
}

/// A stroke of stamps of every kind laid by its rule in `style` on a canvas 256 px square, six
/// frames of forty: turned every way, round and squashed, from under a pixel to 180 across, each
/// with its own cover and transfer; each listed only on the tiles it can paint (`tight`, as they
/// are) or on every tile of the square about it (as they were). The layer it leaves, and how many
/// stamps its pixels went through.
fn stamps_of_every_kind_laid(gpu: &Gpu, style: StrokeStyle, tight: bool) -> (Vec<u8>, u64) {
    let mut doc = Document::new(256, 256);
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    canvas.set_lists_tight(tight);
    canvas.render(gpu, &mut doc, None);
    let mut seed = 0x2545_f491u32;
    let mut rand = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed >> 8) as f32 / 16_777_216.0
    };
    canvas.begin_stroke(doc.current(), style);
    for frame in 0..6usize {
        let stamps: Vec<Stamp> = (0..40usize)
            .map(|k| {
                let i = frame * 40 + k;
                let center = Vec2::new(20.0 + 216.0 * rand(), 20.0 + 216.0 * rand());
                let radius = [0.3, 1.2, 4.0, 11.0, 37.0, 90.0][i % 6] * (0.8 + 0.4 * rand());
                Stamp {
                    angle: 6.3 * rand(),
                    roundness: [1.0, 1.0, 0.35, 0.8][i % 4],
                    transfer: 0.3 + 0.7 * rand(),
                    grain_offset: center * 0.7,
                    ..Stamp::round(center, radius, 0.1 + 0.5 * rand())
                }
            })
            .collect();
        canvas.add_stamps(&stamps);
        canvas.render(gpu, &mut doc, None);
    }
    canvas.end_stroke();
    for _ in 0..400 {
        canvas.render(gpu, &mut doc, None);
        gpu.flush();
        if !canvas.lays_over_frames() {
            break;
        }
    }
    (canvas.read_layer(gpu, doc.current()).unwrap(), canvas.rule_listed())
}

/// A stamp laid by its stroke's rule is listed only on the tiles it can paint, and the stroke comes
/// out as with every stamp listed on every tile of the square about it (#554). That square, big
/// enough for a stamp turned any way, is twice the stamp's quad, and a round tip covers nothing
/// past its rim, which leaves a fifth of its quad out again: three in five of the stamps a pixel of
/// a big watercolour brush went through weren't over it at all, each read as far as its place,
/// size and turn. Shown with stamps turned, squashed, tiny and big (see
/// [`stamps_of_every_kind_laid`]): the soft and the hard round tip, the round tip unfiltered, the
/// round tip with a moving grain, and a shape with one, built up towards their transfer and
/// gradually; and with a reporter's watercolour dual brush (see [`glaze_dual_frames`]), whose
/// parts are carried in full floats and come out the same bit for bit. Printed: how many stamps
/// the pixels went through each way.
#[test]
fn stamps_listed_only_on_the_tiles_they_can_paint_lay_the_same_stroke() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let paint = |rendering| StrokeStyle { rendering, ..StrokeStyle::new(StrokeTool::Paint, [0.9, 0.2, 0.1], 1.0) };
    let moving = procraft_engine::brush::GrainMode::Moving;
    for (name, style, most) in [
        ("the soft round tip", StrokeStyle { hardness: 0.2, ..paint(Rendering::Capped) }, 0.92),
        ("the hard round tip, gradual", StrokeStyle { hardness: 0.95, ..paint(Rendering::Gradual) }, 0.92),
        ("the round tip unfiltered", StrokeStyle { shape_sharp: true, ..paint(Rendering::Capped) }, 0.92),
        (
            "the round tip with a moving grain",
            StrokeStyle { grain: Some(0), grain_mode: moving, grain_depth: 0.6, ..paint(Rendering::Gradual) },
            0.995,
        ),
        (
            "a shape with a moving grain",
            StrokeStyle {
                shape: Some(0),
                grain: Some(0),
                grain_mode: moving,
                grain_depth: 0.6,
                ..paint(Rendering::Capped)
            },
            0.92,
        ),
    ] {
        let (loose, loose_listed) = stamps_of_every_kind_laid(&gpu, style, false);
        let (tight, tight_listed) = stamps_of_every_kind_laid(&gpu, style, true);
        let (painted, apart, _, by) = layers_apart(&loose, &tight);
        println!(
            "{name}: {painted} pixels painted, {apart} apart (by {by} at most); its pixels went through \
             {tight_listed} stamps, {loose_listed} listed on the squares about them ({:.2})",
            tight_listed as f64 / loose_listed.max(1) as f64
        );
        assert!(painted > 20_000, "{name}: {painted} pixels painted");
        // (a stroke alone isn't carried in full floats: two runs laid the same way have come a
        // level apart in a few pixels)
        assert!(by <= 1 && apart * 500 <= painted, "{name}: {apart} of {painted} pixels apart, by {by} at most");
        // (counted where the rule's passes are compute passes)
        assert!(
            loose_listed == 0 || (tight_listed as f64) < loose_listed as f64 * most,
            "{name}: its pixels went through {tight_listed} stamps, {loose_listed} before"
        );
    }
    // the reporter's kind of dual brush, through both dual modes: the same bit for bit
    for (name, mode) in [("Multiply", 1u32), ("Linear Height", 28)] {
        for near in [false, true] {
            let (loose, _, loose_listed) = glaze_dual_laid_as(&gpu, 256, mode, (near, false), Hues::Each);
            let (tight, _, tight_listed) = glaze_dual_laid_as(&gpu, 256, mode, (near, true), Hues::Each);
            let (painted, apart, _, by) = layers_apart(&loose, &tight);
            println!(
                "the dual brush, {name}, passing over {near}: {painted} pixels painted, {apart} apart (by {by} at \
                 most); {tight_listed} stamps gone through, {loose_listed} before"
            );
            assert!(painted > 4000, "{name}: {painted} pixels painted");
            assert_eq!(apart, 0, "{name}: the stamps left off a tile's list lay nothing on it");
            assert!(
                loose_listed == 0 || tight_listed * 4 < loose_listed * 3,
                "{name}: {tight_listed} stamps, {loose_listed} before"
            );
        }
    }
}

/// A big watercolour dual brush built up towards its transfer keeps its pixels from most of the
/// stamps it lays (#554: a reporter's set of 128 such brushes lagged more the bigger they were
/// set, all but the one with no second). Such a brush lays a thousand stamps over each pixel
/// (eight a step, a step every hundredth of its size) and its second, two and a half times its
/// size, as many again, whatever its size: the work for each pixel of the pen's way grows with
/// the brush. Counted on its stroke (see [`glaze_dual_frames`]), of the stamps a pixel went
/// through three in five weren't over it (listed on every tile of the square about them: see
/// [`stamps_listed_only_on_the_tiles_they_can_paint_lay_the_same_stroke`]), and of those over it
/// over half could no longer change it, its paint at their transfer already (see
/// [`a_glaze_passing_over_the_stamps_a_pixel_is_past_comes_out_as_with_every_stamp_laid`]): each
/// was read whole all the same, its shape, its grain and the selection. Now a pixel goes through
/// under 0.6 of the stamps it did (0.51 on this stroke) and reads under a quarter as many whole.
/// Timed on the system's software GPU, whose time goes into shading each pixel as a tablet's does
/// (this machine's own gets through the stamps in a small part of what a frame takes it, and is
/// held to no bound), the GPU waited for after each frame, the quickest of three strokes each way
/// taken in turns: the stroke takes less than it did (0.63 to 0.75 of it measured, what is left
/// mostly what each pixel of a part costs before its first stamp; with another job on the machine
/// it has come to 0.94, so the time is held to no tighter bound, and the stamps a pixel goes
/// through are counted exactly), and passing over the stamps a pixel is past shows on one GPU or
/// the other: under 0.85 of reading them all there (0.71 to 0.88), or under 0.9 on this machine's
/// own (0.70 to 0.80). Printed: the times on each GPU.
#[test]
fn a_big_glaze_dual_brush_keeps_its_pixels_from_most_of_its_stamps() {
    // each way's quickest stroke of three on `gpu`, taken in turns: as it was (every stamp read, on
    // every tile of the square about it), every stamp read on its own tiles only, and as it is; and
    // the stamps the pixels went through as it was and as it is
    let timed = |gpu: &Gpu, side: u32| {
        // (the carry's check and the pipelines made first, on a stroke of its own)
        gpu.check_carry();
        glaze_dual_laid(gpu, 128, 28, true, Hues::Own);
        let ways = [(false, false), (false, true), (true, true)];
        let mut ms = [f64::MAX; 3];
        let mut listed = [0u64; 3];
        let mut layers = [Vec::new(), Vec::new(), Vec::new()];
        for _ in 0..3 {
            for (k, way) in ways.iter().enumerate() {
                let (layer, took, went) = glaze_dual_laid_as(gpu, side, 28, *way, Hues::Own);
                (ms[k], listed[k]) = (ms[k].min(took), went);
                layers[k] = layer;
            }
        }
        let (painted, apart, beyond, most) = layers_apart(&layers[0], &layers[2]);
        let info = gpu.adapter.get_info();
        println!(
            "{} ({:?}), {side} px canvas: as it was {:.0} ms, each stamp on its own tiles only {:.0} ms, and \
             passing over {:.0} ms ({:.2} of what it was); its pixels went through {} stamps, {} before ({:.2}); \
             {painted} pixels painted, {apart} apart, {beyond} by more than a step of 8 bits, {most} at most",
            info.name,
            info.backend,
            ms[0],
            ms[1],
            ms[2],
            ms[2] / ms[0].max(1e-3),
            listed[2],
            listed[0],
            listed[2] as f64 / listed[0].max(1) as f64
        );
        assert!(painted > (side * side / 16) as usize, "{painted} pixels painted");
        assert!(beyond * 200 <= painted && most <= 24, "{beyond} of {painted} pixels apart, by {most} at most");
        assert!(
            listed[0] == 0 || listed[2] * 10 < listed[0] * 6,
            "its pixels went through {} stamps, {} before",
            listed[2],
            listed[0]
        );
        ms
    };
    let own = gpu().map(|gpu| {
        let _check = NoErrors(&gpu);
        timed(&gpu, 1024)
    });
    let Ok(gpu) = Gpu::headless_software() else { return eprintln!("skipped: no software GPU") };
    let _check = NoErrors(&gpu);
    let [was, tiles, now] = timed(&gpu, 512);
    assert!(now < was, "the stroke took {now:.0} ms, {was:.0} ms as it was");
    // (on one GPU or the other: two ways that read the same stamps have come 11% apart on the
    // software GPU with another job on the machine)
    let shows = now < tiles * 0.85 || own.is_some_and(|[_, tiles, now]| now < tiles * 0.9);
    assert!(shows, "passing over the stamps a pixel is past took {now:.0} ms, reading them all {tiles:.0} ms");
}

/// What [`glaze_frame_cut`] counted of the frame after a light one, and the layer its stroke left.
struct FrameCut {
    /// The submissions the frame's render sent, and the stamps' work it laid.
    sent: u64,
    laid: u64,
    /// The pixels the rule's passes went through in it, and the bytes of what they wrote copied
    /// into the stroke's textures.
    passed: u64,
    copied: u64,
    /// From the render's beginning to the GPU done with it, ms.
    ms: f64,
    layer: Vec<u8>,
}

/// A reporter's watercolour dual brush (see [`glaze_dual_frames`]) set `across` px wide on their
/// canvas, 2000 × 3000, shown in a window (#554): its stroke's first stamps laid by a light
/// render, then a frame with the rest of the stroke waiting, each input frame's stamps queued as
/// they came (the second's, then its own), the GPU last seen at 6k of work a millisecond (the light
/// render's work over the wait for the next) and as having kept up with `kept` of work a render,
/// as their log had it. `proven`: a piece holds its share of what the GPU kept up with (as it
/// does), else what that rate alone says (as it did); `about`: the rule's passes given only the
/// tiles their stamps are listed on (as they are), else the squares about them (as they were).
/// `whole`: the rest of the stroke laid after and its layer read, else the stroke left there (no
/// layer).
fn glaze_frame_cut(gpu: &Gpu, across: f32, kept: u64, (proven, about, whole): (bool, bool, bool)) -> FrameCut {
    use procraft_engine::geom::Affine;
    use procraft_gpu::SecondStroke;
    let mut doc = Document::new(2000, 3000);
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    canvas.set_pieces_proven(proven);
    canvas.set_lists_about(about);
    // (by the work alone: no render stops for how long its recording took)
    canvas.set_record_most(std::time::Duration::from_secs(3600));
    let colour = [0.9, 0.2, 0.1];
    let first = StrokeStyle {
        rendering: Rendering::Capped,
        shape: Some(0),
        grain: Some(0),
        grain_mode: procraft_engine::brush::GrainMode::Moving,
        grain_depth: 0.45,
        grain_scale: 40.0,
        ..StrokeStyle::new(StrokeTool::Paint, colour, 1.0)
    };
    let second =
        StrokeStyle { rendering: Rendering::Capped, hardness: 0.3, ..StrokeStyle::new(StrokeTool::Paint, colour, 1.0) };
    let window = screen(gpu, (500, 750));
    let view = window.create_view(&Default::default());
    let show = |canvas: &mut Canvas, doc: &mut Document| {
        canvas.render(
            gpu,
            doc,
            Some(Target {
                view: &view,
                format: wgpu::TextureFormat::Rgba8Unorm,
                size: (500, 750),
                to_screen: Affine { a: 0.25, b: 0.0, c: 0.0, d: 0.25, e: 0.0, f: 0.0 },
                surround: [0.2, 0.2, 0.2],
                grid: None,
                selection: None,
                backdrop: None,
                convert: None,
                lut: None,
                crisp_from: f32::INFINITY,
                look: None,
                traced: false,
            }),
        );
    };
    show(&mut canvas, &mut doc);
    gpu.flush();
    canvas.begin_dual_stroke(
        doc.current(),
        first,
        SecondStroke { style: second, mode: 28, threshold: -1.0, classic: false },
    );
    let mut frames = glaze_dual_frames((1024.0 * across / 250.0).round() as u32, Hues::Own).into_iter();
    let queue = |canvas: &mut Canvas, (own, seconds): (Vec<Stamp>, Vec<Stamp>)| {
        canvas.add_second_stamps(&seconds);
        canvas.add_stamps(&own);
    };
    queue(&mut canvas, frames.next().unwrap());
    show(&mut canvas, &mut doc);
    gpu.flush();
    canvas.hold_dry_seen(Some((6000.0, kept)));
    for frame in frames {
        queue(&mut canvas, frame);
    }
    let before = canvas.rule_passed();
    let started = std::time::Instant::now();
    show(&mut canvas, &mut doc);
    let note = canvas.last_render();
    gpu.flush();
    let ms = started.elapsed().as_secs_f64() * 1e3;
    let after = canvas.rule_passed();
    let mut layer = Vec::new();
    if whole {
        canvas.end_stroke();
        for _ in 0..4000 {
            show(&mut canvas, &mut doc);
            gpu.flush();
            if !canvas.lays_over_frames() && !canvas.catching_up() {
                break;
            }
        }
        layer = canvas.read_layer(gpu, doc.current()).unwrap();
    }
    FrameCut { sent: note.sent, laid: note.dry, passed: after.0 - before.0, copied: after.1 - before.1, ms, layer }
}

/// The frames [`glaze_frame_cut`] is asked for: the reporter's brush at 55 px, a frame of 26.7M of
/// work as their log had one (in 38 submissions, the GPU seen at 6k a millisecond), and at 587 px
/// (its second 1462 px across), a frame of 96M.
const GLAZE_FRAMES: [(f32, u64); 2] = [(55.0, 26_700_000), (587.0, 96 << 20)];

/// The frame after a light one goes to the GPU in a few pieces, each pass over no more than its
/// stamps' tiles, and the stroke comes out the same (#554: a reporter's set of watercolour dual
/// brushes lagged, more the bigger they were set, on a canvas 2000 × 3000). A render lays what the
/// GPU was seen to keep up with whatever the last sighting's rate says, but cut it by that rate:
/// after a render that laid little (the stroke's first stamps, the pen slow for a moment), seen
/// done only as the next began, the rate read a fortieth of what the GPU got through, and the
/// frame's work went a million at a time, a submission each: 38 for 26.7M of a 55 px brush's (the
/// reporter's log), and every stamp of a big brush's on its own, each a pass over the whole square
/// about it, turned any way, and a copy of that into the stroke: for a 1462 px second 4.1 million
/// pixels gone through and 98 MB copied a stamp. Counted here on such frames (see
/// [`glaze_frame_cut`]), exactly: the submissions, the pixels the rule's passes went through and
/// the bytes copied after them, as they were and as they are; and the stroke's layer, the same
/// byte for byte either way.
#[test]
fn the_frame_after_a_light_one_goes_in_a_few_pieces_over_no_more_than_its_stamps_tiles() {
    use procraft_gpu::RuleOut;
    let Some(gpu) = gpu() else { return };
    // (through a buffer copied into the stroke, whose bytes are counted; and where the GPU lays a
    // part in place, so as well: nothing copied, the same pixels gone through, the same stroke)
    let in_place = (gpu.rule_out() == RuleOut::InPlace).then(self::gpu).flatten();
    if in_place.is_some() {
        gpu.emulate_rule_out(Some(RuleOut::Buffer));
    }
    if gpu.is_gl() || !gpu.check_carry() {
        return eprintln!("skipped: its parts aren't carried here");
    }
    let _check = NoErrors(&gpu);
    for (across, kept) in GLAZE_FRAMES {
        let was = glaze_frame_cut(&gpu, across, kept, (false, false, true));
        let pieces = glaze_frame_cut(&gpu, across, kept, (true, false, true));
        let now = glaze_frame_cut(&gpu, across, kept, (true, true, true));
        let m = |n: u64| n as f64 / 1e6;
        println!(
            "{across} px on 2000 x 3000, a frame of {:.1}M of work: {} submissions, {:.2}M pixels gone through, \
             {:.1} MB copied as it was; {} submissions, {:.2}M pixels, {:.1} MB in pieces of what the GPU kept up \
             with ({:.1}M laid); {} submissions, {:.2}M pixels, {:.1} MB now ({:.1}M laid)",
            m(was.laid),
            was.sent,
            m(was.passed),
            m(was.copied),
            pieces.sent,
            m(pieces.passed),
            m(pieces.copied),
            m(pieces.laid),
            now.sent,
            m(now.passed),
            m(now.copied),
            m(now.laid)
        );
        assert!(was.laid * 2 > kept && now.laid * 2 > kept, "laid {} and {} of {kept}", was.laid, now.laid);
        assert!(was.sent >= 20, "{across} px: {} submissions as it was", was.sent);
        assert!(now.sent <= 8 && pieces.sent <= 8, "{across} px: {} submissions ({})", now.sent, pieces.sent);
        // (for as much work or more: the pixels gone through and the bytes copied for each unit of it)
        let each = |f: &FrameCut| (f.passed as f64 / f.laid.max(1) as f64, f.copied as f64 / f.laid.max(1) as f64);
        let (was_each, pieces_each, now_each) = (each(&was), each(&pieces), each(&now));
        assert!(
            now_each.0 < pieces_each.0 * 0.95 && now_each.1 < pieces_each.1 * 0.95,
            "{across} px: {now_each:?} pixels and bytes a unit of work, {pieces_each:?} over the squares"
        );
        // a big brush's stamps each went alone: now several a pass
        let fewer = if across > 500.0 { 0.25 } else { 0.9 };
        assert!(
            now_each.0 < was_each.0 * fewer && now_each.1 < was_each.1 * fewer,
            "{across} px: {now_each:?} pixels and bytes a unit of work, {was_each:?} as it was"
        );
        let (painted, apart, _, most) = layers_apart(&was.layer, &now.layer);
        assert!(painted > 4000, "{across} px: {painted} pixels painted");
        assert!(apart == 0, "{across} px: {apart} of {painted} pixels apart, by {most} at most");
        assert!(was.layer == pieces.layer, "{across} px: cut into other pieces, the stroke came out otherwise");
        if let Some(gpu) = &in_place {
            let here = glaze_frame_cut(gpu, across, kept, (true, true, true));
            let (_, apart, _, most) = layers_apart(&now.layer, &here.layer);
            println!(
                "{across} px, laid in place: {} submissions, {:.2}M pixels, {:.1} MB copied; {apart} pixels apart",
                here.sent,
                m(here.passed),
                m(here.copied)
            );
            assert_eq!((here.sent, here.passed, here.copied), (now.sent, now.passed, 0), "{across} px in place");
            assert!(most <= 1 && apart * 1000 <= painted, "{across} px in place: {apart} apart, by {most} at most");
        }
    }
}

/// The frame after a light one takes the GPU less time than it did (#554; see
/// [`the_frame_after_a_light_one_goes_in_a_few_pieces_over_no_more_than_its_stamps_tiles`], which
/// counts what it no longer does). Timed on the system's software GPU, whose time goes into each
/// pixel gone through and each byte copied as a tablet's does, and on this machine's own: the
/// quickest of three frames each way, taken in turns, from the render's beginning to the GPU done
/// with it. Printed: each, as it was and as it is.
#[test]
fn the_frame_after_a_light_one_takes_the_gpu_less_time_than_it_did() {
    let timed = |gpu: &Gpu| {
        gpu.check_carry();
        let mut all = Vec::new();
        for (across, kept) in GLAZE_FRAMES {
            let mut ms = [f64::MAX; 2];
            for _ in 0..3 {
                for (k, way) in [(false, false, false), (true, true, false)].into_iter().enumerate() {
                    ms[k] = ms[k].min(glaze_frame_cut(gpu, across, kept, way).ms);
                }
            }
            let info = gpu.adapter.get_info();
            println!(
                "{} ({:?}), {across} px on 2000 x 3000: the frame took {:.1} ms as it was, {:.1} ms now ({:.2} of it)",
                info.name,
                info.backend,
                ms[0],
                ms[1],
                ms[1] / ms[0].max(1e-3)
            );
            all.push(ms);
        }
        all
    };
    let own = gpu().filter(|gpu| !gpu.is_gl() && gpu.check_carry()).map(|gpu| {
        let _check = NoErrors(&gpu);
        timed(&gpu)
    });
    let Ok(gpu) = Gpu::headless_software() else { return eprintln!("skipped: no software GPU") };
    if !gpu.check_carry() {
        return eprintln!("skipped: the software GPU's parts aren't carried");
    }
    let _check = NoErrors(&gpu);
    let software = timed(&gpu);
    let _ = own;
    for ((across, _), [was, now]) in GLAZE_FRAMES.into_iter().zip(software) {
        // (a small brush's stamps are most of its frame's time either way: no slower, by more than
        // another job on the machine makes of it; a big brush's each went alone, the square about
        // it gone through and copied for each)
        let most = if across > 500.0 { 0.9 } else { 1.1 };
        assert!(now < was * most, "{across} px: the frame took {now:.1} ms, {was:.1} ms as it was");
    }
}

/// A reporter's watercolour dual brush's stroke (see [`glaze_dual_frames`]) set `across` px wide
/// on a canvas 2000 × 3000, shown in a window frame by frame, each frame laying all that came, or
/// (`held`) no more than a GPU taken to get through 40k of work a millisecond is given a frame (the
/// least share, a third of what a frame of this stroke brings), the rest held back for the frames
/// after and laid in those (by no clock either way). `within`: its second shown again only where
/// the stroke's own stamps reach (as it is), else wherever the second's do (as it was). `faint`: its
/// second's stamps a twentieth as strong, so that it builds up over hundreds of them and goes on
/// changing where the stroke lies long after the stroke's own stamps there were laid (at full
/// strength it soon reaches its transfer there, and its stamps after change nothing). What the
/// canvas showed after every ninth frame and as the stroke ended, the pixels of the picture made
/// again over its frames, and the most work a frame held back.
fn glaze_shown_by_frames(
    gpu: &Gpu,
    across: f32,
    (within, held, faint): (bool, bool, bool),
) -> (Vec<Vec<u8>>, u64, u64) {
    use procraft_engine::geom::Affine;
    use procraft_gpu::SecondStroke;
    let mut doc = Document::new(2000, 3000);
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    canvas.set_second_within_first(within);
    canvas.set_dry_paced(held, held.then_some(40_000.0));
    canvas.set_record_most(std::time::Duration::from_secs(3600));
    let colour = [0.9, 0.2, 0.1];
    let first = StrokeStyle {
        rendering: Rendering::Capped,
        shape: Some(0),
        grain: Some(0),
        grain_mode: procraft_engine::brush::GrainMode::Moving,
        grain_depth: 0.45,
        grain_scale: 40.0,
        ..StrokeStyle::new(StrokeTool::Paint, colour, 1.0)
    };
    let second =
        StrokeStyle { rendering: Rendering::Capped, hardness: 0.3, ..StrokeStyle::new(StrokeTool::Paint, colour, 1.0) };
    let window = screen(gpu, (500, 750));
    let view = window.create_view(&Default::default());
    let show = |canvas: &mut Canvas, doc: &mut Document| {
        canvas.render(
            gpu,
            doc,
            Some(Target {
                view: &view,
                format: wgpu::TextureFormat::Rgba8Unorm,
                size: (500, 750),
                to_screen: Affine { a: 0.25, b: 0.0, c: 0.0, d: 0.25, e: 0.0, f: 0.0 },
                surround: [0.2, 0.2, 0.2],
                grid: None,
                selection: None,
                backdrop: None,
                convert: None,
                lut: None,
                crisp_from: f32::INFINITY,
                look: None,
                traced: false,
            }),
        );
    };
    show(&mut canvas, &mut doc);
    gpu.flush();
    let before = canvas.composited_pixels();
    canvas.begin_dual_stroke(
        doc.current(),
        first,
        SecondStroke { style: second, mode: 28, threshold: -1.0, classic: false },
    );
    let mut shown = Vec::new();
    let mut held_most = 0;
    let frames = glaze_dual_frames((1024.0 * across / 250.0).round() as u32, Hues::Own);
    for (i, (own, mut seconds)) in frames.into_iter().enumerate() {
        if faint {
            seconds.iter_mut().for_each(|s| s.alpha *= 0.05);
        }
        canvas.add_second_stamps(&seconds);
        canvas.add_stamps(&own);
        show(&mut canvas, &mut doc);
        gpu.flush();
        held_most = held_most.max(canvas.paced_held().1);
        if i % 9 == 4 {
            shown.push(canvas.read_composite(gpu).unwrap());
        }
    }
    let made = canvas.composited_pixels() - before;
    canvas.end_stroke();
    for _ in 0..400 {
        show(&mut canvas, &mut doc);
        gpu.flush();
        if !canvas.lays_over_frames() && !canvas.catching_up() {
            break;
        }
    }
    shown.push(canvas.read_composite(gpu).unwrap());
    (shown, made, held_most)
}

/// A dual brush's second that cuts its stroke is shown again only where the stroke's own stamps
/// reach, and the canvas shows the same at every frame (#554). The second of a reporter's
/// watercolour brushes is two and a half times the brush's size and its stamps are thrown about:
/// each frame made the picture again over the squares about them, most of it where the stroke
/// had laid nothing and so showed nothing. Counted on the stroke of such a brush 587 px across
/// (its second 1462 px) on a canvas 2000 × 3000: the pixels of the picture made again over the
/// stroke's frames, and what the canvas showed after every ninth frame and at the stroke's end,
/// the same byte for byte either way; and so too with the stroke's stamps held back and laid in
/// the frames after those that brought them, as a GPU that can't keep up has them (each is then
/// shown where it is laid, not where it was queued), and with a faint second, which goes on
/// changing where the stroke lies long after its own stamps there were laid (held back or not).
#[test]
fn a_second_that_cuts_its_stroke_is_shown_again_only_where_the_stroke_reaches() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    gpu.check_carry();
    for (held, faint) in [(false, false), (true, false), (false, true), (true, true)] {
        let (was, was_made, _) = glaze_shown_by_frames(&gpu, 587.0, (false, held, faint));
        let (now, now_made, held_most) = glaze_shown_by_frames(&gpu, 587.0, (true, held, faint));
        println!(
            "a 587 px brush's stroke on 2000 x 3000{}{}: {:.1}M pixels of the picture made again over its frames, \
             {:.1}M wherever its second reached ({:.2} of it); {:.1}M of work held back by a frame at most",
            if held { ", its stamps held back" } else { "" },
            if faint { ", its second faint" } else { "" },
            now_made as f64 / 1e6,
            was_made as f64 / 1e6,
            now_made as f64 / was_made.max(1) as f64,
            held_most as f64 / 1e6
        );
        // (held back: the frames after those that brought them laid some of the stroke's stamps)
        assert_eq!(held, held_most > 0, "{:.1}M of work held back by a frame at most", held_most as f64 / 1e6);
        assert_eq!(was.len(), now.len());
        assert!(was.len() >= 4, "{} looks at the canvas", was.len());
        let mut painted_looks = 0;
        for (k, (a, b)) in was.iter().zip(&now).enumerate() {
            let painted = a.chunks(4).filter(|p| p[..3] != a[..3]).count();
            // (held back, the first looks can come before any of the stroke's own stamps is laid:
            // its second's come first, and cut nothing; a faint second shows the stroke faintly)
            assert!(
                painted > 20_000 || ((held || faint) && k + 1 < was.len()),
                "held {held} faint {faint}, look {k}: {painted} pixels painted"
            );
            painted_looks += usize::from(painted > 20_000);
            let apart = a.chunks(4).zip(b.chunks(4)).filter(|(x, y)| x != y).count();
            assert!(apart == 0, "held {held} faint {faint}, look {k}: {apart} pixels of the canvas shown otherwise");
        }
        assert!(painted_looks >= 3, "held {held} faint {faint}: {painted_looks} looks with the stroke painted");
        // (held back, the stroke's own stamps reach further than they are laid: less is left out)
        let most = if held { 10 } else { 7 };
        assert!(
            now_made * 10 < was_made * most,
            "held {held} faint {faint}: {now_made} pixels made again, {was_made} wherever the second reached"
        );
    }
}

/// A canvas `size` shown on a screen a quarter of it across (as a tablet shows a big canvas
/// fitted), waited for: what [`passes_of`] shows each frame with.
fn shown_quarter(gpu: &Gpu, canvas: &mut Canvas, doc: &mut Document, screen: &wgpu::TextureView, size: (u32, u32)) {
    rendered_quarter(gpu, canvas, doc, screen, size);
    gpu.flush();
}

/// [`shown_quarter`], not waited for.
fn rendered_quarter(gpu: &Gpu, canvas: &mut Canvas, doc: &mut Document, screen: &wgpu::TextureView, size: (u32, u32)) {
    use procraft_engine::geom::Affine;
    canvas.render(
        gpu,
        doc,
        Some(Target {
            view: screen,
            format: wgpu::TextureFormat::Rgba8Unorm,
            size: (size.0 / 4, size.1 / 4),
            to_screen: Affine { a: 0.25, b: 0.0, c: 0.0, d: 0.25, e: 0.0, f: 0.0 },
            surround: [0.2, 0.2, 0.2],
            grid: None,
            selection: None,
            backdrop: None,
            convert: None,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
}

/// The GPU's time at each kind of work of a stroke drawn frame by frame on a canvas `size`, each
/// frame shown and waited for (see `Canvas::take_pass_times`): `frames` each a frame's stamps and
/// its second's, begun as `begin` begins the stroke. None where the device doesn't time its passes.
fn passes_of(
    gpu: &Gpu,
    size: (u32, u32),
    begin: impl FnOnce(&mut Canvas, &Document),
    frames: Vec<(Vec<Stamp>, Vec<Stamp>)>,
) -> Option<procraft_gpu::PassTimesSaid> {
    let mut doc = Document::new(size.0, size.1);
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    // (each frame's stamps laid in that frame, whatever the GPU was seen to keep up with)
    canvas.set_record_most(std::time::Duration::from_secs(3600));
    let window = screen(gpu, (size.0 / 4, size.1 / 4));
    let view = window.create_view(&Default::default());
    shown_quarter(gpu, &mut canvas, &mut doc, &view, size);
    canvas.take_pass_times()?;
    begin(&mut canvas, &doc);
    for (own, seconds) in frames {
        if !seconds.is_empty() {
            canvas.add_second_stamps(&seconds);
        }
        canvas.add_stamps(&own);
        shown_quarter(gpu, &mut canvas, &mut doc, &view, size);
    }
    // (the times of the last frames read back)
    for _ in 0..3 {
        gpu.flush();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let passes = canvas.take_pass_times();
    canvas.end_stroke();
    for _ in 0..4000 {
        shown_quarter(gpu, &mut canvas, &mut doc, &view, size);
        if !canvas.lays_over_frames() && !canvas.catching_up() {
            break;
        }
    }
    passes
}

/// [`passes_of`] the reporter's watercolour dual brush (#554, see [`glaze_dual_frames`]) `across` px
/// on a canvas 2000 × 3000, its second cutting it by Linear Height, a frame every eight steps.
fn passes_of_glaze(gpu: &Gpu, across: f32) -> Option<procraft_gpu::PassTimesSaid> {
    use procraft_gpu::SecondStroke;
    let colour = [0.9, 0.2, 0.1];
    let first = StrokeStyle {
        rendering: Rendering::Capped,
        shape: Some(0),
        grain: Some(0),
        grain_mode: procraft_engine::brush::GrainMode::Moving,
        grain_depth: 0.45,
        grain_scale: 40.0,
        ..StrokeStyle::new(StrokeTool::Paint, colour, 1.0)
    };
    let second =
        StrokeStyle { rendering: Rendering::Capped, hardness: 0.3, ..StrokeStyle::new(StrokeTool::Paint, colour, 1.0) };
    let frames = glaze_dual_frames((1024.0 * across / 250.0).round() as u32, Hues::Own);
    let begin = |canvas: &mut Canvas, doc: &Document| {
        canvas.begin_dual_stroke(
            doc.current(),
            first,
            SecondStroke { style: second, mode: 28, threshold: -1.0, classic: false },
        )
    };
    passes_of(gpu, (2000, 3000), begin, frames)
}

/// [`passes_of`] a plain brush of a shape and a moving grain `across` px on a canvas 1080 × 2340 (as
/// a phone reporter's imported chalk brush, 12-18): a stamp every 2% of its size, turned any way,
/// along a wavering line, a frame every nine.
fn passes_of_chalk(gpu: &Gpu, across: f32) -> Option<procraft_gpu::PassTimesSaid> {
    let style = StrokeStyle {
        rendering: Rendering::BuildUp,
        shape: Some(0),
        grain: Some(0),
        grain_mode: procraft_engine::brush::GrainMode::Moving,
        grain_depth: 0.6,
        grain_scale: 30.0,
        ..StrokeStyle::new(StrokeTool::Paint, [0.1, 0.1, 0.12], 1.0)
    };
    let mut seed = 0x2545_f491u32;
    let mut rand = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed >> 8) as f32 / 16_777_216.0
    };
    let step = (0.02 * across).max(0.5);
    let steps = (800.0 / step) as usize;
    let mut frames = Vec::new();
    let mut own = Vec::new();
    for i in 0..steps {
        let x = 140.0 + step * i as f32;
        let at = Vec2::new(x, 1170.0 + 120.0 * (x * 0.01).sin());
        own.push(Stamp {
            angle: rand() * std::f32::consts::TAU,
            grain_offset: at * 0.7,
            time_ms: i as f64,
            distance: step * i as f32,
            ..Stamp::round(at, across * 0.5 * (0.9 + 0.1 * rand()), 0.5 + 0.3 * rand())
        });
        if i % 9 == 8 || i + 1 == steps {
            frames.push((std::mem::take(&mut own), Vec::new()));
        }
    }
    passes_of(gpu, (1080, 2340), |canvas, doc| canvas.begin_stroke(doc.current(), style), frames)
}

/// Bench: where the GPU's time at a big brush's frames goes, pass by pass (#554), on this machine's
/// GPU (`WGPU_BACKEND=gl` for its OpenGL) and its software GPU: the rule's passes as they were (each
/// stamp worked out for every pixel, the part written into a buffer and copied into the stroke),
/// laying the part in place where the GPU can, and besides working a stroke of shapes' stamps out
/// once for a tile's pixels (as they do); the reporter's watercolour dual brush at 55, 236 and 587
/// px on 2000 × 3000, and a plain chalk-like brush at 111 px on 1080 × 2340. Printed: each pass's
/// time a frame.
#[test]
#[ignore]
fn each_pass_of_a_big_brush_s_frames_timed() {
    type Make = fn() -> Option<Gpu>;
    let makers: [(&str, Make); 2] =
        [("this GPU", || Gpu::headless().ok()), ("the software GPU", || Gpu::headless_software().ok())];
    for (name, make) in makers {
        for (how, each_pixel, buffer) in [
            ("as they were: each stamp worked out for every pixel, through a buffer", true, true),
            ("each stamp worked out for every pixel, laid in place", true, false),
            ("a stroke of shapes' stamps worked out once for a tile, laid in place (as they are)", false, false),
        ] {
            let Some(gpu) = make() else {
                println!("{name}: none");
                break;
            };
            let out = gpu.rule_out();
            if buffer && out == procraft_gpu::RuleOut::InPlace {
                gpu.emulate_rule_out(Some(procraft_gpu::RuleOut::Buffer));
            }
            if !buffer && out != procraft_gpu::RuleOut::InPlace {
                println!("{name}: not laid in place here ({out:?})");
                continue;
            }
            gpu.lay_rule_pixel_by_pixel(each_pixel);
            gpu.check_carry();
            let info = gpu.adapter.get_info();
            println!("{name}: {} on {:?}, {how}", info.name, info.backend);
            let sizes: &[f32] = if name == "this GPU" { &[55.0, 236.0, 587.0] } else { &[55.0, 236.0] };
            for &across in sizes {
                match passes_of_glaze(&gpu, across) {
                    Some(p) => println!("  watercolour dual {across} px: {}", p.said()),
                    None => println!("  watercolour dual {across} px: passes not timed here"),
                }
            }
            if !each_pixel && !buffer {
                match passes_of_chalk(&gpu, 111.0) {
                    Some(p) => println!("  chalk-like 111 px: {}", p.said()),
                    None => println!("  chalk-like 111 px: passes not timed here"),
                }
            }
        }
    }
}

/// Where the GPU reads and writes half floats and full floats in storage textures, the rule's
/// passes lay a part in place (only the pixels that change written, nothing copied) as laying it
/// into a buffer copied into the stroke did (#554): the reporter's watercolour dual brush (see
/// [`glaze_dual_frames`]), its parts carried from lot to lot, its stamps in the stroke's own colour
/// and each tinted its own way, its second cutting it by Multiply and by Linear Height, and its
/// second's stamps alone. The same on an RTX 5060; on a Legion's Adreno 750 the second alone came
/// out 10 pixels of 56,111 a level apart, the same each time (its storage textures keep half floats
/// below their normal range that its textures read as 0, so a stroke goes on from a hair otherwise
/// there): none further, nor more than one in a thousand. Printed: the pixels painted and apart.
#[test]
fn the_rule_passes_lay_a_part_in_place_as_through_a_buffer() {
    let Some(now) = gpu() else { return };
    if now.rule_out() != procraft_gpu::RuleOut::InPlace {
        return eprintln!("skipped: not laid in place here ({:?})", now.rule_out());
    }
    let Some(was) = gpu() else { return };
    was.emulate_rule_out(Some(procraft_gpu::RuleOut::Buffer));
    for g in [&was, &now] {
        g.settle_carry(true);
    }
    let mut found = Vec::new();
    for hues in [Hues::Own, Hues::Each] {
        let name = if hues == Hues::Own { "own colour" } else { "tinted" };
        for mode in [1u32, 28] {
            let (a, _, went_a) = glaze_dual_laid_as(&was, 256, mode, (true, true), hues);
            let (b, _, went_b) = glaze_dual_laid_as(&now, 256, mode, (true, true), hues);
            assert!(
                went_a > 0 && went_b > 0,
                "{name}, mode {mode}: the rule's passes went through {went_a} and {went_b}"
            );
            let (painted, apart, beyond, most) = layers_apart(&a, &b);
            println!(
                "{name}, mode {mode}: {painted} pixels painted, {apart} apart, {beyond} by more than a level, {most} at most"
            );
            assert!(painted > 10_000, "{name}, mode {mode}: {painted} painted");
            found.push((format!("{name}, mode {mode}"), painted, apart, most));
        }
        let (a, _) = glaze_laid_alone(&was, 256, true, hues);
        let (b, _) = glaze_laid_alone(&now, 256, true, hues);
        let (painted, apart, _, most) = layers_apart(&a, &b);
        println!("{name}, its second alone: {painted} pixels painted, {apart} apart, {most} at most");
        found.push((format!("{name}, its second alone"), painted, apart, most));
    }
    for (what, painted, apart, most) in found {
        assert!(most <= 1 && apart * 1000 <= painted, "{what}: {apart} of {painted} pixels apart, by {most} at most");
    }
}

/// A stroke laid by its rule in parts along it (a long slanting line, or copies of a stroke far apart
/// as a symmetry makes them) comes out as laid in the rectangle about it all: nothing is laid twice
/// where its parts meet. A part is worked through a tile of 16 pixels at a time from its own corner,
/// and its last tiles may reach past its edge; laid in place, what they came to there was written
/// into the part beside it, which then laid the same stamps on it again: a held line 29 to 36
/// pixels apart by up to 42 levels, a soft glaze a row of up to 15 pixels right across it, at every
/// 256th row of the canvas. Both rules, round tips and shapes, painting and erasing, laid at once, a
/// frame at a time and again from its start, against a part written into a buffer too. Printed: the
/// pixels of each painted and apart.
#[test]
fn a_stroke_laid_by_its_rule_in_parts_is_laid_once_where_they_meet() {
    const SIDE: u32 = 1024;
    let Some(now) = gpu() else { return };
    let Some(buffered) = gpu() else { return };
    if !now.is_gl() {
        buffered.emulate_rule_out(Some(procraft_gpu::RuleOut::Buffer));
    }
    let _check = (NoErrors(&now), NoErrors(&buffered));
    // (its stamps reach from some way into a tile of the canvas, so that the first part along it, up to
    // the 256th row, isn't a whole number of tiles)
    let line = |radius: f32| -> Vec<Stamp> {
        (0..420)
            .map(|i| {
                let t = i as f32 / 419.0;
                let at = Vec2::new(61.3 + 900.0 * t, 14.0 + radius * 1.5 + 920.0 * t + 25.0 * (t * 9.0).sin());
                Stamp { transfer: 0.7, angle: t * 5.0, time_ms: f64::from(i), ..Stamp::round(at, radius, 0.12) }
            })
            .collect()
    };
    // (a short stroke down past a 256th row, and its copies as a symmetry guide lays them, each stamp's
    // beside it: one mirrored across the canvas, or one in each quarter of it)
    let mirrored = |radius: f32, quarters: bool| -> Vec<Stamp> {
        let far = |v: f32| SIDE as f32 - v;
        (0..120)
            .flat_map(|i| {
                let (x, y) = (130.0 + i as f32 * 0.3, 197.0 + i as f32 * 1.1);
                let at = [(x, y), (far(x), y), (x, far(y)), (far(x), far(y))];
                at.into_iter().take(if quarters { 4 } else { 2 }).map(move |(x, y)| Stamp {
                    transfer: 0.7,
                    time_ms: f64::from(i),
                    ..Stamp::round(Vec2::new(x, y), radius, 0.12)
                })
            })
            .collect()
    };
    let round = |rendering| StrokeStyle {
        rendering,
        hardness: 0.4,
        ..StrokeStyle::new(StrokeTool::Paint, [0.1, 0.3, 0.7], 1.0)
    };
    let shape = StrokeStyle { shape: Some(0), ..round(Rendering::Capped) };
    let erase = StrokeStyle {
        rendering: Rendering::Gradual,
        hardness: 0.4,
        ..StrokeStyle::new(StrokeTool::Erase, [0.0; 3], 1.0)
    };
    // (how many of its stamps a frame lays, and whether it is laid again from scratch at its end)
    let strokes: [(&str, StrokeStyle, Vec<Stamp>, usize, bool); 10] = [
        ("a slanting line, gradual", round(Rendering::Gradual), line(24.0), usize::MAX, false),
        ("a slanting line, towards its transfer", round(Rendering::Capped), line(24.0), usize::MAX, false),
        ("a slanting line of shapes", shape, line(24.0), usize::MAX, false),
        ("a slanting line erased", erase, line(24.0), usize::MAX, false),
        // (a fast one: two thirds of it in its first frame, the rest, too short to be cut, in its next)
        ("a slanting line, two frames", round(Rendering::Gradual), line(9.0), 280, false),
        ("a slanting line laid again", round(Rendering::Gradual), line(24.0), usize::MAX, true),
        ("mirrored", round(Rendering::Gradual), mirrored(30.0, false), 40, false),
        ("mirrored, towards its transfer", round(Rendering::Capped), mirrored(30.0, false), 40, false),
        ("in quarters", round(Rendering::Gradual), mirrored(30.0, true), 80, false),
        ("in quarters, of shapes", shape, mirrored(30.0, true), 80, false),
    ];
    let laid = |gpu: &Gpu, style: StrokeStyle, stamps: &[Stamp], each: usize, again: bool, parted: bool| {
        let mut doc = Document::new(SIDE, SIDE);
        let mut canvas = Canvas::new(gpu, &doc).unwrap();
        if style.tool == StrokeTool::Erase {
            canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.9, 0.8, 0.5], 1.0));
            canvas.add_stamps(&[Stamp::round(Vec2::new(512.0, 512.0), 900.0, 1.0)]);
            canvas.end_stroke();
        }
        canvas.render(gpu, &mut doc, None);
        canvas.set_parted_composite(parted);
        let before = canvas.rule_passed().0;
        canvas.begin_stroke(doc.current(), style);
        for lot in stamps.chunks(each.min(stamps.len())) {
            canvas.add_stamps(lot);
            canvas.render(gpu, &mut doc, None);
        }
        if again {
            let moved: Vec<Stamp> =
                stamps.iter().map(|s| Stamp { center: s.center + Vec2::new(7.0, 3.0), ..*s }).collect();
            canvas.replace_stamps(&moved);
            canvas.render(gpu, &mut doc, None);
        }
        let shown = canvas.read_composite(gpu).unwrap();
        let passed = canvas.rule_passed().0 - before;
        canvas.end_stroke();
        canvas.render(gpu, &mut doc, None);
        (canvas.read_layer(gpu, doc.current()).unwrap(), shown, passed)
    };
    let mut wrong = Vec::new();
    for (name, style, stamps, each, again) in &strokes {
        let (whole, whole_shown, all) = laid(&now, *style, stamps, *each, *again, false);
        let (parts, parts_shown, few) = laid(&now, *style, stamps, *each, *again, true);
        let (through, _, _) = laid(&buffered, *style, stamps, *each, *again, true);
        let (painted, apart, _, most) = layers_apart(&whole, &parts);
        let (_, shown, _, _) = layers_apart(&whole_shown, &parts_shown);
        let (_, other, beyond, _) = layers_apart(&through, &parts);
        // the rows they differ in, as a canvas's 256 each go
        let rows: std::collections::BTreeSet<u32> = (0..SIDE * SIDE)
            .filter(|&i| pixel(&whole, SIDE, i % SIDE, i / SIDE) != pixel(&parts, SIDE, i % SIDE, i / SIDE))
            .map(|i| (i / SIDE) % 256)
            .collect();
        println!(
            "{name}: {painted} pixels painted, {apart} apart from laid whole, by {most} at most ({shown} shown apart; \
             in rows {:?} to {:?} of each 256), {other} from through a buffer ({beyond} by more than a level); the \
             passes went through {few} pixels, {all} whole",
            rows.first(),
            rows.last()
        );
        assert!(few * 4 < all * 3, "{name}: laid whole either way");
        if apart > 0 || shown > 0 || beyond > 0 {
            wrong.push(format!("{name}: {apart} pixels apart by up to {most}, {beyond} from through a buffer"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("; "));
}

/// The rule's passes working each stamp out once for all of a tile's pixels, a batch of stamps at a
/// time (see `rule_laid_batched` in stamp_rule_compute.wgsl), lay a stroke as working it out again
/// for every pixel did (#554): the reporter's watercolour dual brush (see [`glaze_dual_frames`]),
/// its stamps in the stroke's own colour (where pixels pass whole batches over) and each tinted its
/// own way, its second cutting it by Multiply and by Linear Height, and its second's stamps alone.
/// Printed: the pixels painted and those apart.
#[test]
fn the_rule_passes_lay_a_tile_s_stamps_together_as_each_pixel_did() {
    let Some(was) = gpu() else { return };
    let Some(now) = gpu() else { return };
    was.lay_rule_pixel_by_pixel(true);
    for g in [&was, &now] {
        g.settle_carry(true);
    }
    for hues in [Hues::Own, Hues::Each] {
        let name = if hues == Hues::Own { "own colour" } else { "tinted" };
        for mode in [1u32, 28] {
            let (a, _, went_a) = glaze_dual_laid_as(&was, 256, mode, (true, true), hues);
            let (b, _, went_b) = glaze_dual_laid_as(&now, 256, mode, (true, true), hues);
            // (laid by the rule's compute passes, both)
            assert!(
                went_a > 0 && went_b > 0,
                "{name}, mode {mode}: the rule's passes went through {went_a} and {went_b}"
            );
            let (painted, apart, beyond, most) = layers_apart(&a, &b);
            println!(
                "{name}, mode {mode}: {painted} pixels painted, {apart} apart, {beyond} by more than a level, {most} at most"
            );
            assert!(painted > 10_000, "{name}, mode {mode}: {painted} painted");
            assert_eq!((apart, most), (0, 0), "{name}, mode {mode}: {apart} pixels apart, by {most} at most");
        }
        let (a, _) = glaze_laid_alone(&was, 256, true, hues);
        let (b, _) = glaze_laid_alone(&now, 256, true, hues);
        let (painted, apart, _, most) = layers_apart(&a, &b);
        println!("{name}, its second alone: {painted} pixels painted, {apart} apart, {most} at most");
        assert_eq!((apart, most), (0, 0), "{name}, its second alone: {apart} pixels apart, by {most} at most");
    }
}

/// A heavy frame before the GPU has been seen at a stroke's stamps (its first, after the pen came
/// down lightly) goes to it in pieces of what a render lays of them at least however slow the GPU
/// seems (see `DRY_LEAST`), not of a sixteenth of the most a piece holds (#554: on a Legion, a big
/// watercolour dual brush's first heavy frame went in 14 submissions, each a pass over its stamps'
/// tiles). Printed: the frame's work and its submissions.
#[test]
fn a_heavy_frame_before_the_gpu_is_seen_goes_in_few_pieces() {
    use procraft_gpu::SecondStroke;
    let Some(gpu) = gpu() else { return };
    let mut doc = Document::new(2000, 3000);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // (each frame's stamps laid in that frame, whatever its recording took)
    canvas.set_record_most(std::time::Duration::from_secs(3600));
    let window = screen(&gpu, (500, 750));
    let view = window.create_view(&Default::default());
    shown_quarter(&gpu, &mut canvas, &mut doc, &view, (2000, 3000));
    let colour = [0.9, 0.2, 0.1];
    let first = StrokeStyle {
        rendering: Rendering::Capped,
        shape: Some(0),
        grain: Some(0),
        grain_mode: procraft_engine::brush::GrainMode::Moving,
        grain_depth: 0.45,
        grain_scale: 40.0,
        ..StrokeStyle::new(StrokeTool::Paint, colour, 1.0)
    };
    let second =
        StrokeStyle { rendering: Rendering::Capped, hardness: 0.3, ..StrokeStyle::new(StrokeTool::Paint, colour, 1.0) };
    canvas.begin_dual_stroke(
        doc.current(),
        first,
        SecondStroke { style: second, mode: 28, threshold: -1.0, classic: false },
    );
    // a 587 px brush's frames, queued as a pen moving fast lays them before the first is shown
    for (own, seconds) in glaze_dual_frames((1024.0 * 587.0 / 250.0_f32).round() as u32, Hues::Own).into_iter().take(6)
    {
        canvas.add_second_stamps(&seconds);
        canvas.add_stamps(&own);
    }
    shown_quarter(&gpu, &mut canvas, &mut doc, &view, (2000, 3000));
    let note = canvas.last_render();
    println!("the first heavy frame: {:.1}M of work in {} submissions", note.dry as f64 / 1e6, note.sent);
    assert!(note.dry > 48 << 20, "{} of work", note.dry);
    assert!(
        note.sent <= note.dry / (12 << 20) + 3,
        "{:.1}M of work in {} submissions",
        note.dry as f64 / 1e6,
        note.sent
    );
    canvas.end_stroke();
}

/// How a dual brush's strokes are laid in [`dual_strokes_shown`].
#[derive(Clone, Copy)]
struct SecondWay {
    /// Its second waits for its stroke (as it does), else is laid everywhere (as it was).
    waits: bool,
    /// Pixels past all of their tile's stamps pass them over at once (as they do), else each (as
    /// they did).
    tiles: bool,
    fault: procraft_gpu::WaitsFault,
    /// The work a lot of a part laid whole holds.
    lot: u64,
    /// The most stamps a second keeps (none: as many as it does).
    kept: Option<usize>,
    /// The stamps laid only as fast as a GPU getting through so much of their work a millisecond.
    paced: Option<f64>,
}

impl SecondWay {
    const EVERYWHERE: SecondWay = SecondWay {
        waits: false,
        tiles: false,
        fault: procraft_gpu::WaitsFault::None,
        lot: 1 << 16,
        kept: None,
        paced: None,
    };
    const WAITS: SecondWay = SecondWay { waits: true, tiles: true, ..SecondWay::EVERYWHERE };
}

/// What [`dual_strokes_shown`] saw: each look's name, and the bytes (a picture's) or the floats (of
/// the stroke's textures) it saw.
type DualLooks = Vec<(String, Vec<u8>, Vec<Vec<f32>>)>;

/// A dual brush's strokes of every kind on a canvas 330 × 270 (its edges within tiles), in `first`
/// cut by `second`, frame by frame: one crossing its own path again and again, the pen pressed
/// harder and lighter (the stamps' size, cover and transfer with it), each stamp's hue and transfer
/// a little its own, its tip laid ahead of it every frame (its last stamps held back by both parts
/// for a while), the pen then resting; undone and redone; a stroke begun again over it, snapped to a
/// ring, the ring dragged about, then ended; and one within a selection. Looked at all along: the
/// canvas as shown at three zoom levels, the composite, and the stroke's textures' floats (those of
/// its second only where the stroke has paint: elsewhere nothing reads them), the layer after each.
/// The brush's second reaches three times as far as it does, its stamps thrown about.
fn dual_strokes_shown(
    gpu: &Gpu,
    way: SecondWay,
    first: StrokeStyle,
    second: procraft_gpu::SecondStroke,
) -> (DualLooks, procraft_gpu::SecondWaited) {
    use procraft_engine::geom::Affine;
    let size = (330u32, 270u32);
    let mut doc = Document::new(size.0, size.1);
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    canvas.set_second_waits(way.waits);
    canvas.set_passes_tiles(way.tiles);
    canvas.emulate_waits_fault(way.fault);
    canvas.set_work_at_once(way.lot);
    canvas.set_record_most(std::time::Duration::from_secs(3600));
    canvas.set_dry_paced(way.paced.is_some(), way.paced);
    if let Some(kept) = way.kept {
        canvas.set_second_kept_most(kept);
    }
    let window = screen(gpu, (165, 135));
    let view = window.create_view(&Default::default());
    let show = |canvas: &mut Canvas, doc: &mut Document, zoom: f32| {
        canvas.render(
            gpu,
            doc,
            Some(Target {
                view: &view,
                format: wgpu::TextureFormat::Rgba8Unorm,
                size: (165, 135),
                to_screen: Affine { a: zoom, b: 0.0, c: 0.0, d: zoom, e: 20.0 * (0.5 - zoom), f: 15.0 * (0.5 - zoom) },
                surround: [0.2, 0.2, 0.2],
                grid: None,
                selection: None,
                backdrop: None,
                convert: None,
                lut: None,
                crisp_from: f32::INFINITY,
                look: None,
                traced: false,
            }),
        );
    };
    let mut looks: DualLooks = Vec::new();
    let mut seed = 0x9e37_79b9u32;
    let mut rand = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed >> 8) as f32 / 16_777_216.0
    };
    // the stamps of step `i` of a way round and across the canvas
    let at = |i: usize| {
        let t = i as f32 * 0.045;
        Vec2::new(165.0 + 125.0 * t.sin(), 135.0 + 88.0 * (2.0 * t + 0.4).sin())
    };
    let mut step = |i: usize, centre: Vec2, spread: f32| {
        let p = 0.65 + 0.35 * (i as f32 * 0.11).sin();
        let mut stamp = |radius: f32, spread: f32| {
            let centre = centre + Vec2::new(rand() * 2.0 - 1.0, rand() * 2.0 - 1.0) * spread;
            Stamp {
                transfer: 0.35 + 0.65 * rand() * p,
                grain_offset: centre * 0.7,
                angle: 0.3 * (i as f32 * 0.05).sin(),
                time_ms: i as f64 * 4.0,
                distance: 5.0 * i as f32,
                tint: Tint { hue: 0.1 * (rand() - 0.5), ..Tint::NONE },
                ..Stamp::round(centre, radius * (0.5 + 0.5 * p), 0.15 + 0.6 * p * rand())
            }
        };
        let own: Vec<Stamp> = (0..4).map(|_| stamp(13.0, 3.0 * spread)).collect();
        let seconds: Vec<Stamp> =
            (0..if i.is_multiple_of(3) { 7 } else { 0 }).map(|_| stamp(38.0, 12.0 * spread)).collect();
        (own, seconds)
    };
    let mut look = |canvas: &mut Canvas, doc: &mut Document, name: String| {
        for zoom in [0.4, 1.0, 2.3] {
            show(canvas, doc, zoom);
            looks.push((format!("{name}, shown at {zoom}"), read(gpu, &window, 165, 135), Vec::new()));
        }
        looks.push((format!("{name}, the composite"), canvas.read_composite(gpu).unwrap(), Vec::new()));
        let mut floats = canvas.stroke_floats(gpu).unwrap();
        // (its second read only where the stroke has paint)
        if let [own, second] = floats.as_mut_slice() {
            for (own, second) in own.chunks(4).zip(second.chunks_mut(4)) {
                if own[3] <= 0.0 {
                    second.fill(0.0);
                }
            }
        }
        looks.push((format!("{name}, the stroke's floats"), Vec::new(), floats));
    };
    show(&mut canvas, &mut doc, 1.0);
    // (paint on the layer before, thinner and thinner down it, for what an eraser or a stroke that
    // keeps its alpha takes)
    let painted = |i: u32| {
        let a = 255 - (i / size.0 * 200 / size.1) as u8;
        [a / 4, a / 2, a, a].map(|v| if i % size.0 > 60 { v } else { 0 })
    };
    canvas.write_layer(doc.current(), (0..size.0 * size.1).flat_map(painted).collect());
    // a stroke crossing itself, its tip ahead of it, and the pen resting
    canvas.begin_dual_stroke(doc.current(), first, second);
    let (mut held_own, mut held_second): (Vec<Stamp>, Vec<Stamp>) = Default::default();
    for frame in 0..44usize {
        let resting = (30..33).contains(&frame);
        // (a while with each part's last stamps held back, and laid a few frames later)
        let holding = (8..22).contains(&frame);
        let (mut own, mut seconds) = (Vec::new(), Vec::new());
        if !resting {
            for k in 0..4 {
                let i = frame * 4 + k;
                let (a, b) = step(i, at(i), 1.0);
                own.extend(a);
                seconds.extend(b);
            }
        }
        held_own.extend(own);
        held_second.extend(seconds);
        let keep = |n: usize| if holding { n.min(40) } else { 0 };
        let second_rest = held_second.split_off(held_second.len() - keep(held_second.len()));
        let own_rest = held_own.split_off(held_own.len() - keep(held_own.len()));
        canvas.add_second_stamps(&std::mem::replace(&mut held_second, second_rest));
        canvas.add_stamps(&std::mem::replace(&mut held_own, own_rest));
        // the tip: what is held, then two steps on
        let (mut tip, mut second_tip) = (held_own.clone(), held_second.clone());
        for k in 0..if resting { 0 } else { 2 } {
            let i = frame * 4 + 4 + k;
            let (a, b) = step(i, at(i), 0.5);
            tip.extend(a);
            second_tip.extend(b);
        }
        if frame % 11 != 10 {
            canvas.set_dual_tip_held(&tip, held_own.len(), &second_tip, held_second.len());
        }
        if frame % 5 == 4 || resting {
            look(&mut canvas, &mut doc, format!("frame {frame}"));
        } else {
            show(&mut canvas, &mut doc, 1.0);
        }
    }
    canvas.add_second_stamps(&held_second);
    canvas.add_stamps(&held_own);
    canvas.end_stroke();
    for _ in 0..4000 {
        show(&mut canvas, &mut doc, 1.0);
        if !canvas.lays_over_frames() && !canvas.catching_up() {
            break;
        }
    }
    let mut kept = |canvas: &mut Canvas, doc: &mut Document, name: &str| {
        canvas.render(gpu, doc, None);
        look(canvas, doc, name.to_owned());
    };
    kept(&mut canvas, &mut doc, "the stroke ended");
    canvas.undo();
    canvas.render(gpu, &mut doc, None);
    canvas.redo();
    kept(&mut canvas, &mut doc, "undone and redone");
    // drawn, snapped to a ring and dragged about
    canvas.begin_dual_stroke(doc.current(), first, second);
    for frame in 0..6usize {
        for k in 0..6 {
            let i = frame * 6 + k;
            let (a, b) = step(i, Vec2::new(40.0 + 6.0 * i as f32, 60.0 + 3.0 * i as f32), 1.0);
            canvas.add_second_stamps(&b);
            canvas.add_stamps(&a);
        }
        show(&mut canvas, &mut doc, 1.0);
    }
    for (n, centre) in
        [Vec2::new(120.0, 120.0), Vec2::new(150.0, 140.0), Vec2::new(210.0, 130.0)].into_iter().enumerate()
    {
        let (mut own, mut seconds) = (Vec::new(), Vec::new());
        for i in 0..90usize {
            let (sin, cos) = (i as f32 * 0.07).sin_cos();
            let (a, b) = step(i, centre + Vec2::new(cos, sin) * 62.0, 0.4);
            own.extend(a);
            seconds.extend(b);
        }
        match n {
            0 => canvas.replace_drawn_with_shape(&own, Some(&seconds)),
            _ => canvas.replace_shape_stamps(&own, Some(&seconds)),
        }
        for _ in 0..400 {
            show(&mut canvas, &mut doc, 1.0);
            if !canvas.catching_up() && !canvas.relaying() {
                break;
            }
        }
        look(&mut canvas, &mut doc, format!("the ring at {centre:?}"));
    }
    // (its second alone laid again over the stroke as it is)
    let seconds: Vec<Stamp> = (0..120usize).flat_map(|i| step(i, at(i), 2.0).1).collect();
    canvas.replace_second_stamps(&seconds);
    look(&mut canvas, &mut doc, "its second laid again".to_owned());
    canvas.end_stroke();
    let mut kept = |canvas: &mut Canvas, doc: &mut Document, name: &str| {
        canvas.render(gpu, doc, None);
        look(canvas, doc, name.to_owned());
    };
    kept(&mut canvas, &mut doc, "the ring kept");
    // within a selection, over the same paint
    let selection: Vec<u8> = (0..size.0 * size.1)
        .map(|i| {
            let (x, y) = ((i % size.0) as f32, (i / size.0) as f32);
            ((90.0 - (x - 170.0).hypot(y - 130.0)) * 12.0).clamp(0.0, 255.0) as u8
        })
        .collect();
    canvas.set_selection(gpu, Some(&selection));
    canvas.begin_dual_stroke(doc.current(), first, second);
    for i in 0..70usize {
        let (a, b) = step(i, at(i * 2), 1.0);
        canvas.add_second_stamps(&b);
        canvas.add_stamps(&a);
        if i % 5 == 4 {
            show(&mut canvas, &mut doc, 1.0);
        }
    }
    canvas.end_stroke();
    kept(&mut canvas, &mut doc, "within a selection");
    let waited = canvas.second_waited();
    (looks, waited)
}

/// Where two ways of [`dual_strokes_shown`] part first: the looks that differ, how many of their
/// bytes or floats do, and by how much at most.
fn looks_apart(a: &DualLooks, b: &DualLooks) -> Vec<(String, usize, f32)> {
    assert_eq!(a.len(), b.len());
    let mut apart = Vec::new();
    for ((name, x, fx), (_, y, fy)) in a.iter().zip(b) {
        assert_eq!((x.len(), fx.len()), (y.len(), fy.len()), "{name}");
        let bytes = x.iter().zip(y).filter(|(p, q)| p != q);
        let (mut n, mut most) = bytes.fold((0, 0.0f32), |(n, m), (p, q)| (n + 1, m.max(f32::from(p.abs_diff(*q)))));
        for (p, q) in fx.iter().flatten().zip(fy.iter().flatten()) {
            if p.to_bits() != q.to_bits() {
                (n, most) = (n + 1, most.max((p - q).abs()));
            }
        }
        if n > 0 {
            apart.push((name.clone(), n, most));
        }
    }
    apart
}

/// The dual brushes [`dual_strokes_shown`] is asked for: a soft round brush, its second two dual
/// modes, then other kinds of both.
fn dual_brushes() -> Vec<(&'static str, StrokeStyle, procraft_gpu::SecondStroke)> {
    use procraft_gpu::SecondStroke;
    let paint = |rendering| StrokeStyle { rendering, ..StrokeStyle::new(StrokeTool::Paint, [0.8, 0.25, 0.1], 0.9) };
    let shaped = StrokeStyle {
        shape: Some(0),
        grain: Some(0),
        grain_mode: procraft_engine::brush::GrainMode::Moving,
        grain_depth: 0.45,
        grain_scale: 40.0,
        ..paint(Rendering::Capped)
    };
    let second = |style: StrokeStyle, mode, threshold| SecondStroke { style, mode, threshold, classic: false };
    let soft = StrokeStyle { hardness: 0.3, opacity: 1.0, ..paint(Rendering::Capped) };
    vec![
        ("glazes, Multiply", StrokeStyle { hardness: 0.5, ..paint(Rendering::Capped) }, second(soft, 1, -1.0)),
        ("a shape and grain, Linear Height", shaped, second(soft, 28, -1.0)),
        ("its second cut at a threshold", shaped, second(soft, 28, 0.4)),
        (
            "its second of shapes, gradual, its stroke wet edged",
            StrokeStyle { wet_edges: 0.7, ..paint(Rendering::Gradual) },
            second(StrokeStyle { shape: Some(0), ..paint(Rendering::Gradual) }, 5, -1.0),
        ),
        (
            "its stroke kept strongest, burnt at the edges",
            StrokeStyle { burnt_edges: 0.8, ..paint(Rendering::Strongest) },
            second(soft, 27, -1.0),
        ),
        (
            "its stroke's alpha locked",
            StrokeStyle { preserve_alpha: true, ..paint(Rendering::BuildUp) },
            second(soft, 3, -1.0),
        ),
        ("erasing", StrokeStyle { tool: StrokeTool::Erase, ..paint(Rendering::Capped) }, second(soft, 6, -1.0)),
        (
            "cut as its paint mixes into the layer",
            StrokeStyle { mixes: true, alpha_threshold: 0.3, ..paint(Rendering::Capped) },
            second(soft, 1, 0.2),
        ),
    ]
}

/// A dual brush's second laid only where its stroke has been, each tile caught up on what it missed
/// as the stroke comes to it, leaves what laying it everywhere does, bit for bit (#554): strokes of
/// every kind (see [`dual_strokes_shown`]) with each kind of dual brush (see [`dual_brushes`]), and
/// the strokes of the first two through each dual mode but Normal. Looked at as they are drawn
/// and after: the canvas at three zoom levels, the composite, and the floats of the stroke's
/// textures where the stroke has paint. Where a device carries no parts (see `carry_check.rs`)
/// none waits, and there is nothing to compare.
#[test]
fn a_second_laid_only_where_its_stroke_has_been_lays_the_same_stroke() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    if !gpu.check_carry() {
        return eprintln!("skipped: no parts carried here");
    }
    for (name, first, second) in dual_brushes() {
        let (was, _) = dual_strokes_shown(&gpu, SecondWay::EVERYWHERE, first, second);
        let (now, waited) = dual_strokes_shown(&gpu, SecondWay::WAITS, first, second);
        let apart = looks_apart(&was, &now);
        println!(
            "{name}: {} looks, {} apart; {} tiles caught up, {:.2} of the second's work laid, {} KB of its stamps kept",
            was.len(),
            apart.len(),
            waited.tiles,
            (waited.laid + waited.caught_up) as f64 / waited.everywhere.max(1) as f64,
            waited.bytes_most >> 10
        );
        assert!(apart.is_empty(), "{name}: {:?}", &apart[..apart.len().min(6)]);
        assert!(waited.tiles > 300, "{name}: {waited:?}");
    }
    let brushes = dual_brushes();
    for mode in 1..=28u32 {
        let (_, first, second) = brushes[mode as usize % 2];
        let second = procraft_gpu::SecondStroke { mode, ..second };
        let (was, _) = dual_strokes_shown(&gpu, SecondWay::EVERYWHERE, first, second);
        let (now, waited) = dual_strokes_shown(&gpu, SecondWay::WAITS, first, second);
        let apart = looks_apart(&was, &now);
        assert!(apart.is_empty(), "dual mode {mode}: {:?}", &apart[..apart.len().min(6)]);
        assert!(waited.tiles > 300, "dual mode {mode}: {waited:?}");
    }
    // the modes that show the second where the stroke isn't: none waits
    for (mode, classic) in [(0, false), (0, true), (1, true)] {
        let (_, first, second) = brushes[0];
        let second = procraft_gpu::SecondStroke { mode, classic, ..second };
        let (was, _) = dual_strokes_shown(&gpu, SecondWay::EVERYWHERE, first, second);
        let (now, waited) = dual_strokes_shown(&gpu, SecondWay::WAITS, first, second);
        assert_eq!((looks_apart(&was, &now).len(), waited.tiles), (0, 0), "mode {mode}, classic {classic}");
    }
}

/// [`a_second_laid_only_where_its_stroke_has_been_lays_the_same_stroke`] would find a tile its stroke
/// comes to left without what it missed, given the lots it missed in another order, or given them
/// without their ends between them: each leaves another stroke.
#[test]
fn a_second_caught_up_wrong_is_seen() {
    use procraft_gpu::WaitsFault;
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    if !gpu.check_carry() {
        return eprintln!("skipped: no parts carried here");
    }
    let (_, first, second) = dual_brushes()[1];
    let (was, _) = dual_strokes_shown(&gpu, SecondWay::EVERYWHERE, first, second);
    for fault in [WaitsFault::NotCaughtUp, WaitsFault::LotsSwapped, WaitsFault::LotsJoined] {
        let (now, _) = dual_strokes_shown(&gpu, SecondWay { fault, ..SecondWay::WAITS }, first, second);
        let apart = looks_apart(&was, &now);
        let floats: usize = apart.iter().filter(|a| a.0.contains("floats")).map(|a| a.1).sum();
        let shown: usize = apart.iter().filter(|a| !a.0.contains("floats")).map(|a| a.1).sum();
        println!("{fault:?}: {} looks of {} apart, {floats} floats and {shown} bytes shown", apart.len(), was.len());
        assert!(floats > 100, "{fault:?}: {floats} floats apart");
        assert!(fault == WaitsFault::LotsJoined || shown > 100, "{fault:?}: {shown} bytes shown apart");
    }
}

/// A second that waits keeps no more of its stamps than it may, and leaves the same stroke: past the
/// most, its oldest are laid where the stroke hasn't been, as many as come in, and let go (#554).
/// And paced by a GPU that can't keep up, the stroke comes out the same once it is all laid.
#[test]
fn a_waiting_second_keeps_only_so_many_stamps_and_lays_the_same_stroke() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    if !gpu.check_carry() {
        return eprintln!("skipped: no parts carried here");
    }
    let (_, first, second) = dual_brushes()[1];
    let (was, _) = dual_strokes_shown(&gpu, SecondWay::EVERYWHERE, first, second);
    let (_, free) = dual_strokes_shown(&gpu, SecondWay::WAITS, first, second);
    let (now, held) = dual_strokes_shown(&gpu, SecondWay { kept: Some(60), ..SecondWay::WAITS }, first, second);
    let apart = looks_apart(&was, &now);
    println!(
        "{} KB of stamps kept, at most 60 waiting: {} KB; {} looks apart",
        free.bytes_most >> 10,
        held.bytes_most >> 10,
        apart.len()
    );
    assert!(apart.is_empty(), "{:?}", &apart[..apart.len().min(6)]);
    // (only what is laid whole is the same: looks in the middle of work held back are not)
    let ended =
        |looks: DualLooks| -> DualLooks { looks.into_iter().filter(|(name, ..)| !name.starts_with("frame")).collect() };
    let paced = SecondWay { paced: Some(2000.0), ..SecondWay::WAITS };
    let (slow, _) = dual_strokes_shown(&gpu, paced, first, second);
    let apart = looks_apart(&ended(was), &ended(slow));
    assert!(apart.is_empty(), "paced: {:?}", &apart[..apart.len().min(6)]);
}

/// A second that can't go on waiting for its stroke is laid wherever it reaches in pieces, as any other
/// work (#554): a stroke drawn in a corner, its second's thousands of big stamps thrown over the whole
/// canvas and waiting there, as the device runs short of memory (its parts no longer carried from lot
/// to lot). Sent all at once, they were one submission of a hundred pieces' work, seconds of a slow
/// GPU's time, which loses its device. No submission now holds more than two pieces of it, and the
/// picture is the same as with the second laid everywhere all along. Printed: the most in one.
#[test]
fn a_second_that_can_wait_no_more_is_laid_in_pieces() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    if !gpu.check_carry() {
        return eprintln!("skipped: no parts carried here");
    }
    const PIECE: u64 = 4 << 20;
    let (first, second) = glaze_dual_styles();
    let drawn = |waits: bool| {
        let mut doc = Document::new(1024, 1024);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.set_second_waits(waits);
        canvas.set_work_at_once(PIECE);
        canvas.render(&gpu, &mut doc, None);
        canvas.begin_dual_stroke(doc.current(), first, second);
        let mut seed = 0x9e37_79b9u32;
        let mut rand = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed >> 8) as f32 / 16_777_216.0
        };
        let mut frame = |canvas: &mut Canvas, doc: &mut Document, i: usize| {
            let at = Vec2::new(90.0 + i as f32 * 2.0, 100.0);
            let seconds: Vec<Stamp> = (0..40)
                .map(|_| Stamp {
                    transfer: 0.6,
                    ..Stamp::round(Vec2::new(rand() * 1024.0, rand() * 1024.0), 200.0, 0.02)
                })
                .collect();
            let own: Vec<Stamp> = (0..4).map(|_| Stamp { transfer: 0.8, ..Stamp::round(at, 60.0, 0.3) }).collect();
            canvas.add_second_stamps(&seconds);
            canvas.add_stamps(&own);
            canvas.render(&gpu, doc, None);
        };
        for i in 0..50 {
            frame(&mut canvas, &mut doc, i);
        }
        let waited = canvas.second_waited();
        let _ = canvas.take_rule_listed_at_once();
        // the GPU refuses memory: the layers are given less, as on a phone of 4 GB
        canvas.set_resident_budget(1 << 30);
        let before = canvas.rule_listed();
        frame(&mut canvas, &mut doc, 50);
        let (most, laid) = (canvas.take_rule_listed_at_once(), canvas.rule_listed() - before);
        canvas.render_finished(&gpu, &mut doc);
        let shown = canvas.read_composite(&gpu).unwrap();
        canvas.end_stroke();
        canvas.render_finished(&gpu, &mut doc);
        (waited, most, laid, shown, canvas.read_layer(&gpu, doc.current()).unwrap())
    };
    let (was, _, _, was_shown, was_layer) = drawn(false);
    let (waited, most, laid, shown, layer) = drawn(true);
    println!(
        "{:.0}M of its work waiting as memory ran short: the next render's passes went through {:.0}M stamps' \
         pixels, {:.1}M at most in one submission, its pieces of {:.0}M work",
        (waited.everywhere - waited.laid) as f64 / 1e6,
        laid as f64 / 1e6,
        most as f64 / 1e6,
        PIECE as f64 / 1e6
    );
    assert_eq!(was.caught_up, 0);
    assert!(laid > 20 * PIECE, "{laid}: too little waited to tell");
    assert!(most < 2 * PIECE, "{most} in one submission");
    assert_eq!(apart_by(&shown, &was_shown).into_iter().max(), Some(0), "shown apart");
    assert_eq!(apart_by(&layer, &was_layer).into_iter().max(), Some(0), "the layer apart");
}

/// The reporter's watercolour dual brush's two parts' styles (#554), its second cutting it by Linear
/// Height (see [`glaze_dual_frames`]).
fn glaze_dual_styles() -> (StrokeStyle, procraft_gpu::SecondStroke) {
    let colour = [0.9, 0.2, 0.1];
    let first = StrokeStyle {
        rendering: Rendering::Capped,
        shape: Some(0),
        grain: Some(0),
        grain_mode: procraft_engine::brush::GrainMode::Moving,
        grain_depth: 0.45,
        grain_scale: 40.0,
        ..StrokeStyle::new(StrokeTool::Paint, colour, 1.0)
    };
    let style =
        StrokeStyle { rendering: Rendering::Capped, hardness: 0.3, ..StrokeStyle::new(StrokeTool::Paint, colour, 1.0) };
    (first, procraft_gpu::SecondStroke { style, mode: 28, threshold: -1.0, classic: false })
}

/// What [`glaze_second_counted`] counted of a stroke.
struct SecondCounted {
    /// The work of its stamps laid (see the canvas's `stamp_work`), and the most by one frame.
    work: u64,
    frame_most: u64,
    /// The stamps its pixels went through, and the pixels its rule passes went through.
    listed: u64,
    passed: u64,
    /// The compute dispatches of it all, and the frames.
    dispatches: u64,
    frames: u64,
    /// The processor's time at recording and sending them, ms.
    cpu_ms: f64,
    waited: procraft_gpu::SecondWaited,
    /// The times at its passes on the GPU, where the device tells them.
    times: Option<procraft_gpu::PassTimesSaid>,
    layer: Vec<u8>,
}

/// The reporter's watercolour dual brush (#554, see [`glaze_dual_frames`]) `across` px drawn on a
/// canvas 2000 × 3000, `together` of its frames' stamps in each frame shown, the GPU waited for
/// after each, its second laid only where its stroke has been (`waits`, as it is) or everywhere (as
/// it was); and its pixels past all of their tile's stamps passing them over at once (`tiles`, so
/// too) or not; `told`: the canvas told how far across the second is, as the app tells it (a small
/// one then doesn't wait).
fn glaze_second_counted(
    gpu: &Gpu,
    across: f32,
    together: usize,
    (waits, tiles, told): (bool, bool, bool),
) -> SecondCounted {
    let size = (2000, 3000);
    let mut doc = Document::new(size.0, size.1);
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    canvas.set_second_waits(waits);
    canvas.set_passes_tiles(tiles);
    canvas.set_record_most(std::time::Duration::from_secs(3600));
    // (each frame's stamps laid in that frame, whatever the GPU was seen to keep up with)
    canvas.set_dry_paced(false, None);
    let window = screen(gpu, (size.0 / 4, size.1 / 4));
    let view = window.create_view(&Default::default());
    shown_quarter(gpu, &mut canvas, &mut doc, &view, size);
    let _ = canvas.take_pass_times();
    let (first, second) = glaze_dual_styles();
    canvas.begin_dual_stroke(doc.current(), first, second);
    if told {
        canvas.second_across(across * 2.49);
    }
    let frames = glaze_dual_frames((1024.0 * across / 250.0).round() as u32, Hues::Own);
    let (listed, passed, mut frame_most) = (canvas.rule_listed(), canvas.rule_passed().0, 0);
    let (dispatches, mut cpu_ms) = (canvas.compute_dispatches(), 0.0);
    for lot in frames.chunks(together) {
        for (own, seconds) in lot {
            canvas.add_second_stamps(seconds);
            canvas.add_stamps(own);
        }
        let before = canvas.work_laid().1;
        let started = std::time::Instant::now();
        rendered_quarter(gpu, &mut canvas, &mut doc, &view, size);
        cpu_ms += started.elapsed().as_secs_f64() * 1e3;
        gpu.flush();
        frame_most = frame_most.max(canvas.work_laid().1 - before);
    }
    for _ in 0..3 {
        gpu.flush();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let times = canvas.take_pass_times();
    canvas.end_stroke();
    canvas.render(gpu, &mut doc, None);
    gpu.flush();
    SecondCounted {
        work: canvas.work_laid().1,
        frame_most,
        listed: canvas.rule_listed() - listed,
        passed: canvas.rule_passed().0 - passed,
        dispatches: canvas.compute_dispatches() - dispatches,
        frames: frames.chunks(together).len() as u64,
        cpu_ms,
        waited: canvas.second_waited(),
        times,
        layer: canvas.read_layer(gpu, doc.current()).unwrap(),
    }
}

/// A big watercolour dual brush's second laid only where its stroke has been is far less work (#554):
/// the reporter's brush at 57, 225 and 587 px on 2000 × 3000 (see [`glaze_second_counted`]), eight
/// steps a frame and three times that, as a tablet behind with it takes them. Laid everywhere, the
/// second was most of the stroke's work, most of that where the stroke never came. Counted: the
/// stroke's work, the stamps its pixels went through and the pixels its passes went through. The
/// stroke is the same, bit for bit. Printed besides: the GPU's time at its passes, a pen sample (5
/// px of the pen's way, as the Legion's pen gave them at 240 a second).
#[test]
fn a_big_dual_brush_s_second_is_far_less_work_laid_only_where_its_stroke_has_been() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    if !gpu.check_carry() {
        return eprintln!("skipped: no parts carried here");
    }
    for across in [57.0f32, 225.0, 587.0] {
        for together in [1usize, 3] {
            let was = glaze_second_counted(&gpu, across, together, (false, false, false));
            let only_waits = glaze_second_counted(&gpu, across, together, (true, false, false));
            let only_tiles = glaze_second_counted(&gpu, across, together, (false, true, false));
            let now = glaze_second_counted(&gpu, across, together, (true, true, false));
            let samples = 584.0 * (f64::from(across) / 250.0) / 5.0;
            let a_sample = |c: &SecondCounted| {
                c.times.as_ref().map_or_else(String::new, |t| {
                    let rule = t.of(procraft_gpu::Pass::Rule) / samples;
                    let second = t.of(procraft_gpu::Pass::RuleSecond) / samples;
                    format!(
                        ", {:.3} ms a sample on the GPU (its own stamps {rule:.3}, its second's {second:.3})",
                        t.total() / samples
                    )
                })
            };
            let of = |now: u64, was: u64| now as f64 / was.max(1) as f64;
            println!(
                "{across} px, {together} of its frames at once: {:.2} of the work, {:.2} of the stamps its pixels went \
                 through, {:.2} of the pixels its passes did; its second's work {:.2} ({:.2} caught up), at most {:.1}M \
                 before a lot of its own stamps, {} KB of its stamps kept; a frame at most {:.1}M of work, {:.1}M before; {:.1} dispatches a frame, \
                 {:.1} before; {:.2} ms a frame on the processor, {:.2} before\n   \
                 was{}\n   its second waiting{}\n   tiles passed over{}\n   now{}",
                of(now.work, was.work),
                of(now.listed, was.listed),
                of(now.passed, was.passed),
                of(now.waited.laid + now.waited.caught_up, now.waited.everywhere),
                of(now.waited.caught_up, now.waited.everywhere),
                now.waited.caught_up_most as f64 / 1e6,
                now.waited.bytes_most >> 10,
                now.frame_most as f64 / 1e6,
                was.frame_most as f64 / 1e6,
                now.dispatches as f64 / now.frames as f64,
                was.dispatches as f64 / was.frames as f64,
                now.cpu_ms / now.frames as f64,
                was.cpu_ms / was.frames as f64,
                a_sample(&was),
                a_sample(&only_waits),
                a_sample(&only_tiles),
                a_sample(&now)
            );
            // (a sum of the layer, to tell one build's from another's by)
            let sum = |h: u64, b: &u8| (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3);
            println!("   LAYER {across} px, {together}: {:016x}", now.layer.iter().fold(0xcbf2_9ce4_8422_2325, sum));
            assert!(was.layer == now.layer, "{across} px: {:?} apart", layers_apart(&was.layer, &now.layer));
            assert!(now.work * 100 < was.work * 80, "{across} px: {} of work, {} before", now.work, was.work);
            assert!(now.listed * 100 < was.listed * 80, "{across} px: {} stamps, {} before", now.listed, was.listed);
        }
    }
}

/// A stroke that comes to where its second was laid long before is caught up there without a frame of
/// more work than a frame may hold (#554): the reporter's brush at 587 px (see
/// [`glaze_dual_frames`]), its way gone over, then gone over again from its start nine tenths of its
/// size aside, all at once where its second had been laid over the whole first way and it hadn't
/// been. On a GPU taken to get through four million of its work a millisecond (a Legion's at it),
/// each frame laying what came, the frames no more than 150 ms of it. Nothing is left waiting longer
/// than with the second laid everywhere, and the stroke is the same. Printed: the work of the most
/// caught up before one lot of the stroke's stamps, the most by a frame, how many frames came to
/// leave work to the next, and the longest of them by this machine's GPU.
#[test]
fn a_stroke_coming_to_where_its_second_was_long_before_is_caught_up_within_a_frame_s_share() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    if !gpu.check_carry() {
        return eprintln!("skipped: no parts carried here");
    }
    let size = (2000, 3000);
    let across = 587.0f32;
    let rate = 4.0e6;
    let drawn = |waits: bool| {
        let mut doc = Document::new(size.0, size.1);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.set_second_waits(waits);
        canvas.set_record_most(std::time::Duration::from_secs(3600));
        canvas.set_dry_paced(true, Some(rate));
        let window = screen(&gpu, (size.0 / 4, size.1 / 4));
        let view = window.create_view(&Default::default());
        shown_quarter(&gpu, &mut canvas, &mut doc, &view, size);
        let (first, second) = glaze_dual_styles();
        canvas.begin_dual_stroke(doc.current(), first, second);
        let way = glaze_dual_frames((1024.0 * across / 250.0).round() as u32, Hues::Own);
        let aside = |stamps: &[Stamp]| -> Vec<Stamp> {
            let by = Vec2::new(0.0, across * 0.9);
            stamps.iter().map(|s| Stamp { center: s.center + by, ..*s }).collect()
        };
        let again: Vec<_> = way.iter().map(|(own, seconds)| (aside(own), aside(seconds))).collect();
        let (mut left, mut longest) = (0usize, 0.0f64);
        let mut shown = |canvas: &mut Canvas, doc: &mut Document| {
            let started = std::time::Instant::now();
            shown_quarter(&gpu, canvas, doc, &view, size);
            longest = longest.max(started.elapsed().as_secs_f64() * 1e3);
            left += usize::from(canvas.catching_up());
        };
        for (own, seconds) in way.iter().chain(&again) {
            canvas.add_second_stamps(seconds);
            canvas.add_stamps(own);
            shown(&mut canvas, &mut doc);
        }
        canvas.end_stroke();
        for _ in 0..400 {
            shown(&mut canvas, &mut doc);
            if !canvas.lays_over_frames() && !canvas.catching_up() {
                break;
            }
        }
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (layer, canvas.dry_laid_most().0, canvas.second_waited(), left, longest)
    };
    let (was, was_most, _, was_left, was_longest) = drawn(false);
    let (now, now_most, waited, left, longest) = drawn(true);
    println!(
        "coming aside: {:.1}M of work caught up before one lot of its stamps; a frame at most {:.1}M of work ({:.1}M \
         laid everywhere), {left} frames leaving work to the next ({was_left}), the longest {longest:.1} ms here \
         ({was_longest:.1}); {} KB of stamps kept",
        waited.caught_up_most as f64 / 1e6,
        now_most as f64 / 1e6,
        was_most as f64 / 1e6,
        waited.bytes_most >> 10
    );
    assert!(was == now, "{:?} apart", layers_apart(&was, &now));
    assert!(waited.caught_up_most > 100 << 20, "{waited:?}");
    // (a frame's share, and what one stamp or one row of tiles is past it)
    assert!(now_most as f64 <= rate * 150.0 * 1.05, "{now_most} of work by a frame");
    assert!(left <= was_left + 3, "{left} frames left work to the next, {was_left} before");
}

/// A second too small to be worth waiting with is laid everywhere, as it comes (see
/// `Canvas::second_across`), and takes the GPU no longer than laid everywhere; a big one waits, and
/// takes it less. The reporter's brush (see [`glaze_second_counted`]) at sizes about the least that
/// waits, the canvas told how far across its second is. One that doesn't wait is laid stamp for stamp
/// as laid everywhere, the same work counted (its time, a fifth of a millisecond, says no more: the
/// GPU's other work moves it as much); one of 560 px and up, three of the brush's frames at once,
/// takes under nine tenths of it:
/// the quickest of three strokes each, against the stroke's own stamps', the same work each way (a
/// GPU given less to do slows its clock down). In between, where it begins to pay goes by the GPU.
/// Printed: the second's time a frame each way, waiting whatever its size too.
#[test]
fn a_small_second_doesnt_wait_and_takes_no_longer_and_a_big_one_takes_less() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    if !gpu.check_carry() {
        return eprintln!("skipped: no parts carried here");
    }
    let (mut waited, mut wrong) = (Vec::new(), Vec::new());
    for across in [30.0f32, 57.0, 80.0, 103.0, 130.0, 160.0, 225.0, 587.0] {
        for together in [1usize, 3] {
            let ways = [(false, true, false), (true, true, false), (true, true, true)];
            // its second's and its own stamps' ms a frame, where the second took the least of its own
            let mut best = [[f64::MAX, 1.0]; 3];
            let mut counted = [(0, 0); 3];
            for _ in 0..3 {
                for (k, way) in ways.iter().enumerate() {
                    let c = glaze_second_counted(&gpu, across, together, *way);
                    counted[k] = (c.waited.tiles, c.work);
                    let Some(t) = &c.times else { continue };
                    let of = |pass| t.of(pass) / c.frames as f64;
                    let now = [of(procraft_gpu::Pass::RuleSecond), of(procraft_gpu::Pass::Rule).max(1e-6)];
                    if now[0] / now[1] < best[k][0] / best[k][1] {
                        best[k] = now;
                    }
                }
            }
            let [everywhere, waiting, told] = best;
            println!(
                "SIZES {across} px (its second {:.0}), {together} of its frames at once: its second {:.3} ms a frame \
                 laid everywhere, {:.3} waiting, {:.3} as told (waited: {}); its own stamps {:.3}, {:.3}, {:.3}; \
                 waiting {:.2} of laid everywhere against its own",
                across * 2.49,
                everywhere[0],
                waiting[0],
                told[0],
                counted[2].0 > 0,
                everywhere[1],
                waiting[1],
                told[1],
                (waiting[0] / waiting[1]) / (everywhere[0] / everywhere[1])
            );
            assert!(counted[0].0 == 0 && counted[1].0 > 0, "{across} px: {counted:?}");
            let waits = counted[2].0 > 0;
            waited.push((across, waits));
            if !waits {
                assert_eq!(counted[2], counted[0], "{across} px: laid everywhere, as it comes");
            }
            if everywhere[0] == f64::MAX {
                continue;
            }
            // (as it would take at the clock laying it everywhere ran at)
            let told_ms = told[0] / told[1] * everywhere[1];
            let most = everywhere[0] * 0.9;
            if waits && across >= 225.0 && together == 3 && told_ms > most {
                wrong.push(format!("{across} px, {together} at once: {told_ms:.3} ms a frame, {most:.3} at most"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
    assert!(!waited[0].1 && waited.last().unwrap().1, "the smallest doesn't wait, the biggest does: {waited:?}");
}
