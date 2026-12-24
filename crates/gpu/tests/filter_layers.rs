//! Filter layers (interface 17) on a real GPU (skipped where the machine has none): a layer with
//! no paint of its own showing what is below it through a plugin's filter.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

use procraft_engine::document::{BlendMode, Document, LayerFilter, LayerId};
use procraft_gpu::{
    Canvas, FilterReach, FilterTable, Gpu, LayerFilterProgram, read_layer_filter, read_layer_table_filter,
};

const GREY: &str = "fn pixel(colour: vec4<f32>, at: vec2<f32>) -> vec4<f32> {
    let y = dot(colour.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    return vec4<f32>(vec3<f32>(y), colour.a);
}";

/// The mean of the square `radius` about each pixel, alpha weighted.
const BOX: &str = "fn pixel(colour: vec4<f32>, at: vec2<f32>) -> vec4<f32> {
    let r = i32(v.radius);
    var sum = vec4<f32>(0.0);
    var n = 0.0;
    for (var y = -r; y <= r; y++) {
        for (var x = -r; x <= r; x++) {
            let c = layer_at(at + vec2<f32>(f32(x), f32(y)));
            sum += vec4<f32>(c.rgb * c.a, c.a);
            n += 1.0;
        }
    }
    let m = sum / n;
    return vec4<f32>(select(vec3<f32>(0.0), m.rgb / max(m.a, 1e-6), m.a > 0.0), m.a);
}";

/// Each pixel the colour mirrored across the canvas: it reads anywhere.
const MIRROR: &str = "fn pixel(colour: vec4<f32>, at: vec2<f32>) -> vec4<f32> {
    return layer_at(vec2<f32>(canvas_size().x - at.x, at.y));
}";

/// The errors logged so far (a validation error's own words among them), for a failed test to say.
struct Heard;
static HEARD: Mutex<Vec<String>> = Mutex::new(Vec::new());

impl log::Log for Heard {
    fn enabled(&self, of: &log::Metadata<'_>) -> bool {
        of.level() == log::Level::Error
    }
    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            HEARD.lock().unwrap().push(record.args().to_string());
        }
    }
    fn flush(&self) {}
}

/// No validation errors on `gpu` so far.
#[track_caller]
fn assert_drew(gpu: &Gpu) {
    assert_eq!(gpu.errors(), 0, "GPU validation errors: {}", HEARD.lock().unwrap().join("\n"));
}

fn gpu() -> Option<Gpu> {
    if log::set_logger(&Heard).is_ok() {
        log::set_max_level(log::LevelFilter::Error);
    }
    match Gpu::headless() {
        Ok(g) => Some(g),
        Err(e) => {
            eprintln!("skipped: {e}");
            None
        }
    }
}

fn made(gpu: &Gpu, text: &str, values: &[(&str, f32)], reach: FilterReach) -> LayerFilterProgram {
    let keys: Vec<String> = values.iter().map(|(k, _)| (*k).to_owned()).collect();
    let program = gpu.make_filter(read_layer_filter(text, &keys).unwrap()).unwrap();
    LayerFilterProgram {
        program,
        values: values.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect(),
        reach,
        table: None,
    }
}

/// Red through row 1 of its curves, green through row 0 of a gradient's colours.
const CURVES: &str = "fn pixel(colour: vec4<f32>, at: vec2<f32>) -> vec4<f32> {
    return vec4<f32>(table(1, colour.r).r, colour.g, colour.b, colour.a);
}";
const GRADIENT: &str = "fn pixel(colour: vec4<f32>, at: vec2<f32>) -> vec4<f32> {
    return vec4<f32>(table(0, colour.r).rgb, colour.a);
}";

fn filters(gpu: &Gpu) -> HashMap<String, LayerFilterProgram> {
    let mut all = HashMap::new();
    all.insert("t.grey".to_owned(), made(gpu, GREY, &[], FilterReach::Within(0.0)));
    let by_radius = FilterReach::ByValue { value: 0, times: 1.0, plus: 0.0 };
    all.insert("t.box".to_owned(), made(gpu, BOX, &[("radius", 2.0)], by_radius));
    all.insert("t.mirror".to_owned(), made(gpu, MIRROR, &[], FilterReach::Whole));
    let tabled = |text: &str, table: FilterTable, key: &str| {
        let program = gpu.make_filter(read_layer_table_filter(text, &[]).unwrap()).unwrap();
        LayerFilterProgram {
            program,
            values: Vec::new(),
            reach: FilterReach::Within(0.0),
            table: Some((key.to_owned(), table)),
        }
    };
    all.insert("t.curves".to_owned(), tabled(CURVES, FilterTable::Curves { channels: 5 }, "curves"));
    all.insert("t.gradient".to_owned(), tabled(GRADIENT, FilterTable::Gradient, "gradient"));
    all
}

/// [`filters`], once the pipelines of a canvas are made: made with the first filter, on Direct3D 12
/// by the compiler Windows has, they alone took more than the 15 s a filter may.
fn filters_after_a_canvas(gpu: &Gpu) -> HashMap<String, LayerFilterProgram> {
    drop(Canvas::new(gpu, &Document::new(8, 8)).unwrap());
    filters(gpu)
}

fn at(px: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * width + x) * 4) as usize;
    [px[i], px[i + 1], px[i + 2], px[i + 3]]
}

fn near(a: [u8; 4], b: [u8; 4], by: u8) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= by)
}

/// A canvas `size` square whose bottom layer is `colour` all over, with a filter layer running
/// `filter` above it: the canvas, the artwork, the bottom layer and the filter layer.
fn over(gpu: &Gpu, size: u32, colour: [u8; 3], filter: &str) -> (Canvas, Document, LayerId, LayerId) {
    let mut doc = Document::new(size, size);
    let base = doc.current();
    let f = doc.add_filter_layer(LayerFilter::new(filter, []), "Filter");
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    canvas.set_layer_filters(filters(gpu));
    canvas.put_layer(base, [colour[0], colour[1], colour[2], 255].repeat((size * size) as usize));
    canvas.render(gpu, &mut doc, None);
    (canvas, doc, base, f)
}

#[test]
fn a_filter_layer_shows_what_is_below_it_through_its_filter_as_its_settings_say() {
    let Some(gpu) = gpu() else { return };
    let (mut canvas, mut doc, base, f) = over(&gpu, 16, [255, 0, 0], "t.grey");
    let shown = |canvas: &mut Canvas, doc: &mut Document| {
        canvas.render(&gpu, doc, None);
        at(&canvas.read_composite(&gpu).unwrap(), 16, 8, 8)
    };
    // pure red in its luminance (Rec. 709): 0.2126 of white
    let grey = shown(&mut canvas, &mut doc);
    assert!(near(grey, [54, 54, 54, 255], 1), "{grey:?}");
    // at half its opacity, half way
    doc.set_opacity(f, 0.5);
    canvas.invalidate();
    let half = shown(&mut canvas, &mut doc);
    assert!(near(half, [155, 27, 27, 255], 1), "{half:?}");
    // hidden, nothing
    doc.set_opacity(f, 1.0);
    doc.set_visible(f, false);
    canvas.invalidate();
    assert_eq!(shown(&mut canvas, &mut doc), [255, 0, 0, 255]);
    // by Multiply: the red times its grey
    doc.set_visible(f, true);
    doc.set_blend(f, BlendMode::Multiply);
    canvas.invalidate();
    let multiplied = shown(&mut canvas, &mut doc);
    assert!(near(multiplied, [54, 0, 0, 255], 1), "{multiplied:?}");
    doc.set_blend(f, BlendMode::Normal);
    // through its mask: black on the left half, so only the right half greys
    let mask = doc.add_mask(f).unwrap();
    canvas.render(&gpu, &mut doc, None);
    let half_black: Vec<u8> = (0..16 * 16).flat_map(|i| if i % 16 < 8 { [0, 0, 0, 255] } else { [255; 4] }).collect();
    canvas.put_layer(mask, half_black);
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_composite(&gpu).unwrap();
    assert_eq!(at(&px, 16, 3, 8), [255, 0, 0, 255]);
    assert!(near(at(&px, 16, 12, 8), [54, 54, 54, 255], 1));
    // with its filter not given (its plugin off): nothing, its settings kept
    canvas.set_layer_filters(HashMap::new());
    assert_eq!(shown(&mut canvas, &mut doc), [255, 0, 0, 255]);
    assert!(doc.layer(f).unwrap().filter.is_some());
    let _ = base;
}

#[test]
fn a_filter_layer_s_editor_sets_what_its_filter_reads_as_its_table() {
    let Some(gpu) = gpu() else { return };
    let (mut canvas, mut doc, _base, f) = over(&gpu, 16, [200, 100, 50], "t.curves");
    let shown = |canvas: &mut Canvas, doc: &mut Document| {
        canvas.render(&gpu, doc, None);
        at(&canvas.read_composite(&gpu).unwrap(), 16, 8, 8)
    };
    // no curves kept: straight, nothing changes
    assert!(near(shown(&mut canvas, &mut doc), [200, 100, 50, 255], 1));
    // red turned over
    assert!(doc.set_filter_table(f, "curves.1", &[0.0, 1.0, 1.0, 0.0]));
    assert!(near(shown(&mut canvas, &mut doc), [55, 100, 50, 255], 1));
    // a gradient from blue to yellow, by red: 200 of 255 along
    let mut g = doc.layer(f).unwrap().filter.clone().unwrap();
    g.filter = "t.gradient".to_owned();
    assert!(g.set_table("gradient", &[0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 0.0]));
    assert!(doc.put_filter(f, g));
    assert!(near(shown(&mut canvas, &mut doc), [200, 200, 55, 255], 1));
}

#[test]
fn clipped_to_a_layer_a_filter_layer_changes_only_that_layer() {
    let Some(gpu) = gpu() else { return };
    const S: u32 = 16;
    let mut doc = Document::new(S, S);
    let blue = doc.current();
    let red = doc.add_layer();
    let f = doc.add_filter_layer(LayerFilter::new("t.grey", []), "Filter");
    assert!(doc.can_clip(f));
    doc.set_clipped(f, true);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.set_layer_filters(filters(&gpu));
    canvas.put_layer(blue, [0, 0, 255, 255].repeat((S * S) as usize));
    // red on the right half alone
    let right: Vec<u8> = (0..S * S).flat_map(|i| if i % S >= S / 2 { [255, 0, 0, 255] } else { [0; 4] }).collect();
    canvas.put_layer(red, right);
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_composite(&gpu).unwrap();
    assert_eq!(at(&px, S, 3, 8), [0, 0, 255, 255], "the blue below isn't clipped to");
    assert!(near(at(&px, S, 12, 8), [54, 54, 54, 255], 1), "{:?}", at(&px, S, 12, 8));
    // a layer is never clipped onto it while it isn't clipped itself (it has no paint to show it)
    doc.set_clipped(f, false);
    let above = doc.add_layer();
    assert!(!doc.can_clip(above));
    // nothing merges into it; it merges down into the layer below
    assert_eq!(doc.merge_target(above), None);
    assert_eq!(doc.merge_target(f), Some(red));
}

#[test]
fn merged_down_a_filter_layer_s_filter_goes_into_the_layer_below_alone() {
    let Some(gpu) = gpu() else { return };
    const S: u32 = 16;
    let mut doc = Document::new(S, S);
    let blue = doc.current();
    let red = doc.add_layer();
    let f = doc.add_filter_layer(LayerFilter::new("t.grey", []), "Filter");
    doc.set_opacity(f, 0.5);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.set_layer_filters(filters(&gpu));
    canvas.put_layer(blue, [0, 0, 255, 255].repeat((S * S) as usize));
    // red on the right half, nothing on the left
    let right: Vec<u8> = (0..S * S).flat_map(|i| if i % S >= S / 2 { [255, 0, 0, 255] } else { [0; 4] }).collect();
    canvas.put_layer(red, right);
    canvas.render(&gpu, &mut doc, None);
    let before = doc.clone();
    assert!(doc.finish_merge_down(f));
    canvas.merge_down(f, red, before, None);
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_layer(&gpu, red).unwrap();
    // half way to its grey where it was red; still nothing where it was nothing
    assert!(near(at(&px, S, 12, 8), [155, 27, 27, 255], 1), "{:?}", at(&px, S, 12, 8));
    assert_eq!(at(&px, S, 3, 8)[3], 0);
    assert!(doc.layer(f).is_none());
    // the blue below untouched
    assert_eq!(at(&canvas.read_composite(&gpu).unwrap(), S, 3, 8), [0, 0, 255, 255]);
    // undone, as it was
    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(at(&canvas.read_layer(&gpu, red).unwrap(), S, 12, 8), [255, 0, 0, 255]);
}

/// The composite after a change within a small square, drawn around it only, against the whole
/// composite drawn again: the same, and changed out to as far as the filter reaches.
fn drawn_around_as_whole(filter: &str, reaches_far: bool) {
    let Some(gpu) = gpu() else { return };
    const S: u32 = 64;
    let mut doc = Document::new(S, S);
    let base = doc.current();
    let _f = doc.add_filter_layer(LayerFilter::new(filter, []), "Filter");
    doc.set_current(base);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.set_cache_composites(true);
    canvas.set_layer_filters(filters(&gpu));
    let checks: Vec<u8> = (0..S * S)
        .flat_map(|i| if (i % S / 4 + i / S / 4).is_multiple_of(2) { [20, 120, 220, 255] } else { [240, 200, 10, 255] })
        .collect();
    canvas.put_layer(base, checks);
    canvas.render(&gpu, &mut doc, None);
    let before = canvas.read_composite(&gpu).unwrap();
    // a small black square about (30, 30)
    canvas.put_layer_region(base, 28, 28, 4, 4, [0, 0, 0, 255].repeat(16));
    canvas.render(&gpu, &mut doc, None);
    let around = canvas.read_composite(&gpu).unwrap();
    canvas.invalidate();
    canvas.render(&gpu, &mut doc, None);
    let whole = canvas.read_composite(&gpu).unwrap();
    let differs: Vec<(u32, u32)> = (0..S * S)
        .filter(|i| at(&around, S, i % S, i / S) != at(&whole, S, i % S, i / S))
        .map(|i| (i % S, i / S))
        .collect();
    assert!(differs.is_empty(), "{} pixels differ, the first at {:?}", differs.len(), differs.first());
    // changed beyond the square, as far as the filter carries it
    let (x, y) = if reaches_far { (S - 30, 30) } else { (33, 30) };
    assert_ne!(at(&before, S, x, y), at(&whole, S, x, y));
}

#[test]
fn a_change_drawn_around_shows_as_the_whole_canvas_drawn_again_through_a_filter_that_reaches() {
    drawn_around_as_whole("t.box", false);
}

#[test]
fn a_change_drawn_around_shows_as_the_whole_canvas_drawn_again_through_a_filter_that_reads_anywhere() {
    drawn_around_as_whole("t.mirror", true);
}

#[test]
fn a_filter_layer_s_reach_follows_its_value() {
    let Some(gpu) = gpu() else { return };
    // radius 2 as the filter starts it; 5 as the layer keeps it
    let (mut canvas, mut doc, _base, f) = over(&gpu, 16, [10, 20, 30], "t.box");
    let mut far = doc.layer(f).unwrap().filter.clone().unwrap();
    assert!(far.set("radius", 5.0));
    assert!(doc.put_filter(f, far));
    canvas.invalidate();
    canvas.render(&gpu, &mut doc, None);
    // a flat colour blurred is the colour
    assert!(near(at(&canvas.read_composite(&gpu).unwrap(), 16, 8, 8), [10, 20, 30, 255], 1));
}

#[test]
fn a_filter_layers_filter_is_tried_before_it_is_used() {
    let Some(gpu) = gpu() else { return };
    let (canvas, ..) = over(&gpu, 16, [10, 20, 30], "t.grey");
    let grey = made(&gpu, GREY, &[], FilterReach::Within(0.0));
    assert!(matches!(canvas.try_layer_filter(&gpu, &grey.program), procraft_gpu::FilterRun::Drew(_)));
    // one that never ends runs out of its budget on the pixels tried
    let endless = "fn pixel(colour: vec4<f32>, at: vec2<f32>) -> vec4<f32> {
        var c = colour;
        loop { c = c * 0.999; }
        return c;
    }";
    let endless = made(&gpu, endless, &[], FilterReach::Within(0.0));
    assert_eq!(canvas.try_layer_filter(&gpu, &endless.program), procraft_gpu::FilterRun::Spent);
}

/// How long the canvas takes drawn whole with three filter layers over a painted layer, and a
/// brush's square of it: run with `--ignored --nocapture`.
#[test]
#[ignore]
fn filter_layers_cost() {
    let Some(gpu) = gpu() else { return };
    const S: u32 = 2048;
    let mut doc = Document::new(S, S);
    let base = doc.current();
    for name in ["t.grey", "t.box", "t.grey"] {
        doc.add_filter_layer(LayerFilter::new(name, []), "Filter");
    }
    doc.set_current(base);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.set_cache_composites(true);
    canvas.set_layer_filters(filters(&gpu));
    canvas.put_layer(base, [90, 140, 200, 255].repeat((S * S) as usize));
    canvas.render(&gpu, &mut doc, None);
    let _ = gpu.wait();
    let started = Instant::now();
    for _ in 0..5 {
        canvas.invalidate();
        canvas.render(&gpu, &mut doc, None);
        let _ = gpu.wait();
    }
    let whole = started.elapsed() / 5;
    let started = Instant::now();
    for i in 0..30u32 {
        canvas.put_layer_region(base, 100 + i * 10, 100, 64, 64, [0, 0, 0, 255].repeat(64 * 64));
        canvas.render(&gpu, &mut doc, None);
        let _ = gpu.wait();
    }
    let square = started.elapsed() / 30;
    println!("filter layers: whole {whole:?}, a 64 square {square:?}");
    assert!(whole.as_millis() < 400, "{whole:?}");
    assert!(square.as_millis() < 40, "{square:?}");
}

/// #644: a fill growing on a large canvas had the composite made again in the rectangle about all
/// its changed parts, most of the canvas for a thin wedge across it; now in the parts alone, all of
/// them in the same passes. It shows the same, byte for byte, at every frame and once laid: the
/// composite, and the canvas zoomed out from its smaller copies, through layers of every kind
/// (multiplied, a group, a mask, one clipped to the layer drawn on, plain ones above), composited
/// from every layer or around cached pictures, with no filter layer, one that reads each pixel alone,
/// one that reads around it and one that reads anywhere. The parts are a wedge's and its mirror
/// image's, which cross. Printed: the pixels composited and copied, whole and in parts. Bounds: none
/// apart; under half the pixels, but where a filter reads around.
#[test]
fn a_growing_fill_composited_in_its_parts_shows_as_in_the_rectangle_about_them() {
    use procraft_engine::geom::{IRect, Vec2};
    use procraft_engine::view::View;
    use procraft_gpu::{StrokeStyle, StrokeTool, Target, read_texture, wgpu};
    const SIDE: u32 = 640;
    const WINDOW: u32 = 160;
    let Some(gpu) = gpu() else { return };
    // a picture see-through here and there (premultiplied)
    let picture = |seed: u32, colour: [u32; 3]| -> Vec<u8> {
        let pixels = (0..SIDE * SIDE).flat_map(|i| {
            let (x, y) = (i % SIDE, i / SIDE);
            let a = (x * (seed + 2) / 3 + y * seed + (x * y) / 97) % 256;
            let [r, g, b] = colour.map(|c| (c * a / 255) as u8);
            [r, g, b, a as u8]
        });
        pixels.collect()
    };
    // where the region changed at frame `k`: a slanting wedge 32 rows a rectangle, and its mirror image
    let wedge = |k: i32| -> Vec<(IRect, Vec<u8>)> {
        let covered = |r: IRect| {
            let pixels = (0..r.area() as u32).map(|i| if i % 11 == 0 { (i * 7 % 256) as u8 } else { 255 });
            (r, pixels.collect::<Vec<u8>>())
        };
        let bands = (1..19).map(move |b| IRect::new(20 + (28 - k) * b, 32 * b, 60 + (29 - k) * b, 32 * b + 32));
        let mirrored = |r: IRect| IRect::new(SIDE as i32 - r.x1, r.y0, SIDE as i32 - r.x0, r.y1);
        bands.flat_map(|r| [r, mirrored(r)]).map(covered).collect()
    };
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let window = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("window"),
        size: wgpu::Extent3d { width: WINDOW, height: WINDOW, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let window_view = window.create_view(&Default::default());
    let to_screen = View::fit((SIDE, SIDE), (WINDOW, WINDOW)).to_screen();
    // each frame's composite and window, the layer once laid; the pixels composited and copied
    let ready = filters_after_a_canvas(&gpu);
    let drawn = |filter: Option<&str>, cached: bool, parted: bool| -> (Vec<Vec<u8>>, u64, u64) {
        let mut doc = Document::new(SIDE, SIDE);
        let base = doc.current();
        let multiplied = doc.add_layer();
        doc.set_blend(multiplied, BlendMode::Multiply);
        let green = doc.add_layer();
        let screened = doc.add_layer();
        doc.set_blend(screened, BlendMode::Screen);
        doc.set_current(green);
        doc.toggle_pick(screened);
        let group = doc.group_chosen().unwrap();
        doc.set_opacity(group, 0.7);
        doc.set_current(group);
        let on = doc.add_layer();
        let mask = doc.add_mask(on).unwrap();
        let clipped = doc.add_layer();
        doc.set_blend(clipped, BlendMode::Overlay);
        doc.set_clipped(clipped, true);
        if let Some(filter) = filter {
            doc.add_filter_layer(LayerFilter::new(filter, []), "Filter");
        }
        let plain = doc.add_layer();
        doc.set_opacity(plain, 0.6);
        let top = doc.add_layer();
        doc.set_current(on);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.set_layer_filters(ready.clone());
        canvas.set_cache_composites(cached);
        canvas.show_from_copies(true);
        canvas.set_parted_composite(parted);
        let pictures = [(base, 1, [250, 240, 200]), (multiplied, 2, [90, 160, 250]), (green, 3, [40, 200, 60])];
        let more = [(screened, 4, [200, 40, 160]), (on, 5, [240, 230, 40]), (mask, 6, [255, 255, 255])];
        let above = [(clipped, 7, [30, 120, 220]), (plain, 8, [255, 140, 0]), (top, 9, [20, 20, 20])];
        for (id, seed, colour) in pictures.into_iter().chain(more).chain(above) {
            canvas.put_layer(id, picture(seed, colour));
        }
        let mut frame = |canvas: &mut Canvas| {
            // (caches are remade a little each render)
            for _ in 0..200 {
                let target = Target {
                    view: &window_view,
                    format,
                    size: (WINDOW, WINDOW),
                    to_screen,
                    surround: [0.15; 3],
                    grid: None,
                    selection: None,
                    backdrop: None,
                    convert: None,
                    lut: None,
                    crisp_from: f32::INFINITY,
                    look: None,
                    traced: false,
                };
                canvas.render(&gpu, &mut doc, Some(target));
                if !canvas.wants_render() {
                    break;
                }
            }
            assert_drew(&gpu);
            [canvas.read_composite(&gpu).unwrap(), read_texture(&gpu, &window, WINDOW, WINDOW).unwrap()]
        };
        let mut shown: Vec<Vec<u8>> = frame(&mut canvas).into();
        assert!(canvas.composites_cached() == cached || filter.is_some(), "composited around caches: {cached}");
        let before = (canvas.composited_pixels(), canvas.copied_pixels());
        canvas.begin_stroke(on, StrokeStyle::new(StrokeTool::Paint, [0.8, 0.2, 0.4], 0.8).as_fill());
        let first = IRect::new(300, 300, 340, 340);
        canvas.fill_stroke(first, vec![200; first.area() as usize]);
        for k in 0..5 {
            canvas.fill_stroke_parts(wedge(k));
            shown.extend(frame(&mut canvas));
        }
        let after = (canvas.composited_pixels(), canvas.copied_pixels());
        canvas.end_stroke();
        shown.extend(frame(&mut canvas));
        shown.push(canvas.read_layer(&gpu, on).unwrap());
        assert!(canvas.last_copies_read().is_some(), "shown from the smaller copies");
        // (the strokes' own places: the crossing's middle is painted)
        assert!(to_screen.apply(Vec2::new(320.0, 320.0)).is_finite());
        (shown, after.0 - before.0, after.1 - before.1)
    };
    let mut wrong = Vec::new();
    for filter in [None, Some("t.grey"), Some("t.box"), Some("t.mirror")] {
        for cached in [false, true] {
            let what = format!("{} filter, caches {cached}", filter.unwrap_or("no"));
            let (whole, all, all_copied) = drawn(filter, cached, false);
            let (parts, few, few_copied) = drawn(filter, cached, true);
            let apart: Vec<usize> = whole
                .iter()
                .zip(&parts)
                .map(|(a, b)| a.chunks(4).zip(b.chunks(4)).filter(|(a, b)| a != b).count())
                .collect();
            println!(
                "{what}: {all} pixels composited whole, {few} in parts; {all_copied} copied, {few_copied} in parts; \
                 pixels apart in each picture {apart:?}"
            );
            if whole.len() != parts.len() || apart.iter().any(|&n| n > 0) {
                wrong.push(format!("{what}: {apart:?} pixels apart"));
            }
            let reads_around = matches!(filter, Some("t.box" | "t.mirror"));
            if !reads_around && (few * 2 > all || few_copied * 2 > all_copied) {
                wrong.push(format!("{what}: {few} of {all} pixels composited, {few_copied} of {all_copied} copied"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("; "));
}

/// A frame that composites an artwork of many layers twice, what changed whole and what changed in
/// parts (a fill's first region and its growth), has room for all its uniforms: 30 clipping groups
/// of two layers, a third of them clipped to by a filter layer too, with a filter that reads around
/// over them all. Sized for one a layer, the GPU refused the whole frame, the fill's paint with it.
/// Printed: the layers. Bounds: no validation error, and the picture the same as composited whole.
#[test]
fn a_fill_growing_over_many_layers_is_drawn_whole() {
    use procraft_engine::geom::IRect;
    use procraft_gpu::{StrokeStyle, StrokeTool};
    const SIDE: u32 = 256;
    let Some(gpu) = gpu() else { return };
    let ready = filters_after_a_canvas(&gpu);
    let drawn = |parted: bool| -> Vec<Vec<u8>> {
        let mut doc = Document::new(SIDE, SIDE);
        let mut on = doc.current();
        let mut made = vec![on];
        for i in 0..30 {
            let base = doc.add_layer();
            let clipped = doc.add_layer();
            doc.set_blend(clipped, BlendMode::Multiply);
            doc.set_clipped(clipped, true);
            if i % 3 == 0 {
                let grey = doc.add_filter_layer(LayerFilter::new("t.grey", []), "Filter");
                doc.set_clipped(grey, true);
            }
            made.extend([base, clipped]);
            if i == 15 {
                on = base;
            }
        }
        doc.add_filter_layer(LayerFilter::new("t.box", []), "Filter");
        doc.set_current(on);
        println!("{} layers", doc.layers().len());
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.set_layer_filters(ready.clone());
        canvas.set_cache_composites(false);
        canvas.set_parted_composite(parted);
        for (k, id) in made.iter().enumerate() {
            let (k, across) = (k as u32, SIDE / 8);
            let pixel = |i: u32| {
                let here = (i % SIDE / across + i / SIDE / across * 3 + k).is_multiple_of(7);
                if here { [(k * 40 % 200) as u8, (k * 25 % 200) as u8, 90, 200] } else { [0; 4] }
            };
            canvas.put_layer(*id, (0..SIDE * SIDE).flat_map(pixel).collect());
            // (a few a render: all of them in one had it make room for more than a frame's composites)
            if k % 8 == 7 {
                canvas.render(&gpu, &mut doc, None);
            }
        }
        let mut shown = Vec::new();
        let mut frame = |canvas: &mut Canvas| {
            canvas.render(&gpu, &mut doc, None);
            assert_drew(&gpu);
            shown.push(canvas.read_composite(&gpu).unwrap());
        };
        frame(&mut canvas);
        canvas.begin_stroke(on, StrokeStyle::new(StrokeTool::Paint, [0.8, 0.2, 0.4], 0.8).as_fill());
        let first = IRect::new(100, 100, 140, 140);
        canvas.fill_stroke(first, vec![200; first.area() as usize]);
        for k in 0..3 {
            let part = |r: IRect| (r, vec![255; r.area() as usize]);
            canvas.fill_stroke_parts(
                (0..8).map(|b| part(IRect::new(8 + 24 * b, 32 * b, 40 + 24 * b + 8 * k, 32 * b + 32))).collect(),
            );
            frame(&mut canvas);
        }
        canvas.end_stroke();
        frame(&mut canvas);
        shown
    };
    let (whole, parts) = (drawn(false), drawn(true));
    assert!(whole.windows(2).take(3).all(|two| two[0] != two[1]), "the fill shows as it grows");
    assert!(whole == parts, "in parts as whole");
}
