//! The pictures laid over the canvas and round it, on a real GPU: where they show through the view,
//! what shows of them, and that they cost a frame nothing but themselves (skipped where the machine
//! has no GPU).
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::sync::Arc;
use std::time::Instant;

use procraft_engine::document::Document;
use procraft_engine::geom::{Affine, Vec2};
use procraft_engine::stroke::Stamp;
use procraft_gpu::{
    BoardMark, BoardQuad, BoardShown, BoardTexture, Canvas, GREY_LOOK, Gpu, StrokeStyle, StrokeTool, Target,
    read_texture, wgpu,
};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const GREY: [u8; 4] = [51, 51, 51, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];
const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

/// The GPU's errors on the test's own output: what a count of them alone doesn't say.
struct Heard;

impl log::Log for Heard {
    fn enabled(&self, about: &log::Metadata<'_>) -> bool {
        about.level() == log::Level::Error
    }
    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            eprintln!("{}", record.args());
        }
    }
    fn flush(&self) {}
}

/// A canvas 100 x 100 shown on a window 300 x 200, its top left at (100, 50) until told otherwise.
struct Shown {
    gpu: Gpu,
    doc: Document,
    canvas: Canvas,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    to_screen: Affine,
    crisp_from: f32,
    look: Option<procraft_gpu::ViewLook>,
}

const SIZE: (u32, u32) = (300, 200);

impl Shown {
    fn new() -> Option<Shown> {
        if log::set_logger(&Heard).is_ok() {
            log::set_max_level(log::LevelFilter::Error);
        }
        let gpu = match Gpu::headless() {
            Ok(g) => g,
            Err(e) => {
                eprintln!("skipped: {e}");
                return None;
            }
        };
        let doc = Document::new(100, 100);
        let canvas = Canvas::new(&gpu, &doc).unwrap();
        let texture = gpu.texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: SIZE.0, height: SIZE.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let to_screen = Affine::translate(Vec2::new(100.0, 50.0));
        Some(Shown { gpu, doc, canvas, texture, view, to_screen, crisp_from: f32::INFINITY, look: None })
    }

    fn frame(&mut self) {
        let target = Target {
            view: &self.view,
            format: FORMAT,
            size: SIZE,
            to_screen: self.to_screen,
            surround: [0.2, 0.2, 0.2],
            grid: None,
            selection: None,
            backdrop: None,
            convert: None,
            lut: None,
            crisp_from: self.crisp_from,
            look: self.look,
            traced: true,
        };
        self.canvas.render(&self.gpu, &mut self.doc, Some(target));
    }

    /// The window as it shows now.
    fn window(&mut self) -> Vec<u8> {
        self.frame();
        assert_eq!(self.gpu.errors(), 0, "GPU validation errors");
        read_texture(&self.gpu, &self.texture, SIZE.0, SIZE.1).unwrap()
    }

    fn put(&mut self, quads: Vec<BoardQuad>) {
        let shown = BoardShown::new(&self.gpu, quads);
        self.canvas.set_board(shown, None);
    }

    fn picture(&self, width: u32, height: u32, at: impl Fn(u32, u32) -> [u8; 4]) -> Arc<BoardTexture> {
        let rgba = (0..height).flat_map(|y| (0..width).map(move |x| (x, y))).flat_map(|(x, y)| at(x, y)).collect();
        Arc::new(BoardTexture::new(&self.gpu, width, height, rgba).unwrap())
    }
}

fn quad(texture: &Arc<BoardTexture>, place: Affine) -> BoardQuad {
    let (w, h) = texture.size();
    BoardQuad {
        texture: Arc::clone(texture),
        size: [w as f32, h as f32],
        place,
        crop: [0.0, 0.0, 1.0, 1.0],
        opacity: 1.0,
        saturation: 1.0,
    }
}

fn at(px: &[u8], x: u32, y: u32) -> [u8; 4] {
    let i = ((y * SIZE.0 + x) * 4) as usize;
    px[i..i + 4].try_into().unwrap()
}

fn near(a: [u8; 4], b: [u8; 4], by: u8) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= by)
}

/// Left half red, right half blue, its top quarter white.
fn flag(x: u32, y: u32, w: u32, h: u32) -> [u8; 4] {
    if y < h / 4 {
        WHITE
    } else if x < w / 2 {
        RED
    } else {
        BLUE
    }
}

#[test]
fn a_picture_lies_where_it_is_placed_whatever_the_view_outside_the_canvas_too() {
    let Some(mut s) = Shown::new() else { return };
    let flag = s.picture(40, 40, |x, y| flag(x, y, 40, 40));
    // half over the canvas's left edge
    s.put(vec![quad(&flag, Affine::translate(Vec2::new(-20.0, 30.0)))]);
    let px = s.window();
    assert_eq!(at(&px, 85, 110), RED, "round the canvas");
    assert_eq!(at(&px, 115, 110), BLUE, "over it");
    assert_eq!(at(&px, 85, 82), WHITE, "its top");
    assert_eq!((at(&px, 78, 100), at(&px, 130, 130)), (GREY, WHITE), "what is round it");
    // moved and zoomed to twice as big
    s.to_screen = Affine::scale(2.0).then(Affine::translate(Vec2::new(120.0, -20.0)));
    let px = s.window();
    // its left half now from 80 to 120, its right half to 160; from 40 down to 120
    assert_eq!((at(&px, 90, 100), at(&px, 150, 100), at(&px, 90, 50)), (RED, BLUE, WHITE));
    assert_eq!(at(&px, 70, 100), GREY);
    // turned a quarter clockwise about the window's middle: its left is up
    let middle = Vec2::new(150.0, 100.0);
    s.to_screen = Affine::translate(Vec2::new(100.0, 50.0))
        .then(Affine::translate(Vec2::ZERO - middle))
        .then(Affine::rotate(std::f32::consts::FRAC_PI_2))
        .then(Affine::translate(middle));
    let px = s.window();
    // the canvas's (-10, 60) and (10, 60)
    for (canvas, want) in [((-10.0, 60.0), RED), ((10.0, 60.0), BLUE), ((10.0, 32.0), WHITE), ((-30.0, 60.0), GREY)] {
        let p = s.to_screen.apply(Vec2::new(canvas.0, canvas.1));
        assert_eq!(at(&px, p.x as u32, p.y as u32), want, "{canvas:?}");
    }
}

#[test]
fn a_crop_an_opacity_and_a_saturation_show_and_the_order_is_kept() {
    let Some(mut s) = Shown::new() else { return };
    let flag = s.picture(40, 40, |x, y| flag(x, y, 40, 40));
    let place = Affine::translate(Vec2::new(10.0, 10.0));
    // cropped to its right half: where the left was, the canvas
    s.put(vec![BoardQuad { crop: [0.5, 0.0, 0.5, 1.0], ..quad(&flag, place) }]);
    let px = s.window();
    assert_eq!((at(&px, 120, 85), at(&px, 140, 85)), (WHITE, BLUE));
    // half seen, over the canvas's white and over the grey round it
    s.put(vec![BoardQuad { opacity: 0.5, ..quad(&flag, Affine::translate(Vec2::new(-20.0, 10.0))) }]);
    let px = s.window();
    assert!(near(at(&px, 110, 85), [128, 128, 255, 255], 2), "{:?}", at(&px, 110, 85));
    assert!(near(at(&px, 90, 85), [153, 26, 26, 255], 2), "{:?}", at(&px, 90, 85));
    // its greys alone: no colour left, red darker than white
    s.put(vec![BoardQuad { saturation: 0.0, ..quad(&flag, place) }]);
    let px = s.window();
    let [r, g, b, _] = at(&px, 120, 85);
    assert!(r == g && g == b && (80..100).contains(&r), "{r} {g} {b}");
    assert_eq!(at(&px, 120, 62), WHITE);
    // two in their order, then the other way about
    let green = s.picture(40, 40, |_, _| [0, 255, 0, 255]);
    let (under, over) = (quad(&flag, place), quad(&green, place));
    s.put(vec![under.clone(), over.clone()]);
    assert_eq!(at(&s.window(), 120, 85), [0, 255, 0, 255]);
    s.put(vec![over, under]);
    assert_eq!(at(&s.window(), 120, 85), RED);
    // through a look (the canvas's greys), it goes grey as the canvas does
    s.look = Some(GREY_LOOK);
    let [r, g, b, _] = at(&s.window(), 120, 85);
    assert!(r.abs_diff(g) <= 1 && g.abs_diff(b) <= 1 && r < 160, "{r} {g} {b}");
}

#[test]
fn enlarged_it_shows_its_pixels_as_squares_and_made_smaller_it_is_smoothed() {
    let Some(mut s) = Shown::new() else { return };
    let checks = |x: u32, y: u32| if (x + y).is_multiple_of(2) { [0, 0, 0, 255] } else { WHITE };
    let few = s.picture(4, 4, checks);
    let big = Affine::scale(10.0).then(Affine::translate(Vec2::new(10.0, 10.0)));
    s.put(vec![quad(&few, big)]);
    s.crisp_from = 3.0;
    let px = s.window();
    // 10 target pixels to each of its own, each one colour right up to the next
    let row: Vec<u8> = (111..149).map(|x| at(&px, x, 65)[0]).collect();
    assert!(row.iter().all(|v| *v == 0 || *v == 255), "{row:?}");
    assert_eq!((at(&px, 119, 65)[0], at(&px, 120, 65)[0]), (0, 255));
    // smoothed where the canvas is
    s.crisp_from = f32::INFINITY;
    let px = s.window();
    assert!((111..149).any(|x| (60..200).contains(&at(&px, x, 65)[0])));
    // a fine check shown eight times smaller: an even grey, no pattern
    let many = s.picture(320, 320, checks);
    s.put(vec![quad(&many, Affine::scale(0.125).then(Affine::translate(Vec2::new(10.0, 10.0))))]);
    let px = s.window();
    for x in 113..147 {
        let v = at(&px, x, 85)[0];
        assert!((118..138).contains(&v), "{x}: {v}");
    }
}

#[test]
fn its_edges_are_smoothed_and_what_is_see_through_shows_what_is_under_it() {
    let Some(mut s) = Shown::new() else { return };
    let red = s.picture(40, 40, |_, _| RED);
    // turned an eighth: its edge crosses pixels, some part covered
    let turned = Affine::rotate(0.4).then(Affine::translate(Vec2::new(50.0, 20.0)));
    s.put(vec![quad(&red, turned)]);
    let px = s.window();
    let part = px.as_chunks::<4>().0.iter().filter(|p| p[0] == 255 && (20..235).contains(&p[1])).count();
    assert!(part > 60, "{part} pixels part covered");
    // clear on the left
    let clear = s.picture(40, 40, |x, _| if x < 20 { [0; 4] } else { RED });
    s.put(vec![quad(&clear, Affine::translate(Vec2::new(-20.0, 10.0)))]);
    let px = s.window();
    assert_eq!((at(&px, 90, 80), at(&px, 110, 80)), (GREY, RED));
}

fn stroke(canvas: &mut Canvas, doc: &Document, x: f32, y: f32) {
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.0, 0.6, 0.0], 1.0));
    canvas.add_stamps(&[Stamp::round(Vec2::new(x, y), 8.0, 1.0)]);
}

#[test]
fn drawing_under_a_picture_paints_the_canvas_and_the_picture_is_in_nothing_read_from_it() {
    let Some(mut s) = Shown::new() else { return };
    let red = s.picture(40, 40, |_, _| RED);
    s.put(vec![quad(&red, Affine::translate(Vec2::new(30.0, 30.0)))]);
    let _ = s.window();
    stroke(&mut s.canvas, &s.doc, 50.0, 50.0);
    s.canvas.end_stroke();
    let px = s.window();
    assert_eq!(at(&px, 150, 100), RED, "the picture over the stroke");
    let composite = s.canvas.read_composite(&s.gpu).unwrap();
    let i = (50 * 100 + 50) * 4;
    assert!(near(composite[i..i + 4].try_into().unwrap(), [0, 153, 0, 255], 2), "the stroke");
    assert!(composite.as_chunks::<4>().0.iter().all(|p| p[0] != 255 || p[1] == 255), "nothing red");
    let small = s.canvas.start_composite_thumbnail_without(&s.gpu, &mut s.doc, 50, &[]).pixels().unwrap();
    assert!(small.rgba.as_chunks::<4>().0.iter().all(|p| p[0] < 200 || p[1] > 200), "nor in a thumbnail");
    // taken away, the stroke shows
    s.put(Vec::new());
    assert!(near(at(&s.window(), 150, 100), [0, 153, 0, 255], 2));
}

#[test]
fn the_box_and_nodes_are_drawn_over_them_and_moving_them_sends_only_them() {
    let Some(mut s) = Shown::new() else { return };
    let accent = [0.0, 0.5, 1.0, 1.0];
    let mark = |from: [f32; 2], to: [f32; 2], half: f32, rim: f32| BoardMark {
        from,
        to,
        half,
        rim,
        colour: accent,
        rim_colour: [1.0, 1.0, 1.0, 1.0],
    };
    // (with no picture too: a box round nothing yet is no reason to draw nothing)
    s.canvas.set_board_marks(
        &s.gpu,
        &[mark([20.0, 20.0], [80.0, 20.0], 2.0, 0.0), mark([50.0, 60.0], [50.0, 60.0], 8.0, 2.0)],
    );
    let px = s.window();
    assert!(near(at(&px, 50, 20), [0, 128, 255, 255], 1), "the line: {:?}", at(&px, 50, 20));
    assert_eq!(at(&px, 50, 25), GREY, "beside it");
    assert!(near(at(&px, 50, 60), [0, 128, 255, 255], 1), "the node: {:?}", at(&px, 50, 60));
    assert_eq!(at(&px, 50, 53), WHITE, "its rim");
    assert_eq!(at(&px, 50, 49), GREY);
    s.canvas.set_board_marks(&s.gpu, &[]);
    assert_eq!(at(&s.window(), 50, 20), GREY);
}

/// `n` pictures round the canvas.
fn round(s: &Shown, n: usize, side: u32) -> Vec<BoardQuad> {
    let each = s.picture(side, side, |x, y| [(x % 256) as u8, (y % 256) as u8, 90, 255]);
    (0..n)
        .map(|i| {
            let place = Affine::scale(40.0 / side as f32)
                .then(Affine::translate(Vec2::new(-90.0 + (i % 7) as f32 * 42.0, -45.0 + (i / 7) as f32 * 60.0)));
            quad(&each, place)
        })
        .collect()
}

#[test]
fn a_stroke_s_frame_with_twenty_pictures_sends_the_gpu_no_more_than_without() {
    let Some(mut s) = Shown::new() else { return };
    let sent = |s: &mut Shown| {
        stroke(&mut s.canvas, &s.doc, 20.0, 20.0);
        s.frame();
        s.frame();
        let before = (procraft_gpu::work_sent_here(), s.canvas.composites());
        for i in 0..10 {
            s.canvas.add_stamps(&[Stamp::round(Vec2::new(20.0 + i as f32, 20.0), 8.0, 1.0)]);
            s.frame();
        }
        let after = (procraft_gpu::work_sent_here(), s.canvas.composites());
        s.canvas.end_stroke();
        s.frame();
        (after.0 - before.0, after.1 - before.1)
    };
    let without = sent(&mut s);
    let quads = round(&s, 20, 256);
    s.put(quads);
    let with = sent(&mut s);
    println!("work sent in ten frames of a stroke, and composites: {without:?} without, {with:?} with 20 pictures");
    assert_eq!(without, with);
    assert_eq!(s.gpu.errors(), 0, "GPU validation errors");
}

/// What a stroke's frame takes with no pictures and with 20, on a window as big as a tablet's: the
/// GPU waited for after each, the middle of many. Run alone, in release:
/// `cargo test --release -p procraft-gpu --test board frame_time -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn frame_time_with_no_pictures_and_with_twenty() {
    let Ok(gpu) = Gpu::headless() else { return };
    let size = (2560, 1600);
    let mut doc = Document::new(2048, 2048);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let texture = gpu.texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let to_screen = Affine::scale(0.5).then(Affine::translate(Vec2::new(768.0, 288.0)));
    let rgba = |side: u32| (0..side * side).flat_map(|i| [(i % 251) as u8, (i / 999) as u8, 90, 255]).collect();
    let picture = Arc::new(BoardTexture::new(&gpu, 1024, 1024, rgba(1024)).unwrap());
    let quads: Vec<BoardQuad> = (0..20)
        .map(|i| {
            // a ring of them round the canvas, each 500 canvas pixels across, the window full of them
            let (x, y) = ((i % 7) as f32 * 720.0 - 1500.0, (i / 7) as f32 * 1050.0 - 550.0);
            quad(&picture, Affine::scale(0.65).then(Affine::translate(Vec2::new(x, y))))
        })
        .collect();
    let shown = BoardShown::new(&gpu, quads);
    let mut median = |shown: Option<Arc<BoardShown>>| {
        canvas.set_board(shown, None);
        let mut times = Vec::new();
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.0, 0.6, 0.0], 1.0));
        for i in 0..200 {
            let p = Vec2::new(400.0 + i as f32 * 4.0, 900.0);
            canvas.add_stamps(&[Stamp::round(p, 40.0, 0.5)]);
            let started = Instant::now();
            let target = Target {
                view: &view,
                format: FORMAT,
                size,
                to_screen,
                surround: [0.2; 3],
                grid: None,
                selection: None,
                backdrop: None,
                convert: None,
                lut: None,
                crisp_from: 2.0,
                look: None,
                traced: true,
            };
            canvas.render(&gpu, &mut doc, Some(target));
            gpu.wait().unwrap();
            times.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        canvas.end_stroke();
        times.sort_by(f64::total_cmp);
        times[times.len() / 2]
    };
    let _ = median(None);
    let (none, twenty, again) = (median(None), median(shown.clone()), median(None));
    println!(
        "a stroke's frame at 2560 x 1600: {none:.2} ms (again {again:.2}) without, {twenty:.2} ms with 20 pictures"
    );
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
    let without = none.max(again);
    assert!(twenty < without * 1.5 + 2.0, "{twenty} ms, {without} without");
}
