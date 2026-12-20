//! What opening an artwork costs, step by step, as the app opens it (#564): its files read, the
//! brushes opened, its canvas made (the layers decoded and put on the GPU) and its first frame.

use std::path::{Path, PathBuf};
use std::time::Instant;

use procraft_engine::document::{Document, LayerId};
use procraft_engine::view::View;
use procraft_gpu::Gpu;

use crate::CanvasSession;
use crate::tests::sample;

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

/// A cheap hash of a pixel's place, for the grain painted layers have.
fn grain(x: usize, y: usize, k: usize) -> u8 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ (k as u32) << 7;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    (h >> 24) as u8
}

/// Layer `k` of `n` painted as artwork layers are: a band of the canvas a third of its height,
/// colours shading across it with a little grain, its edges soft; the rest clear. Premultiplied.
fn painted_layer(w: u32, h: u32, k: usize, n: usize) -> Vec<u8> {
    let (w, h) = (w as usize, h as usize);
    let mut px = vec![0u8; w * h * 4];
    let band = h / 3;
    let top = (h - band) * k / n.max(1);
    for y in top..top + band {
        let edge = (y - top).min(top + band - 1 - y).min(64) as f32 / 64.0;
        for x in 0..w {
            let side = x.min(w - 1 - x).min(64) as f32 / 64.0;
            let a = (edge.min(side) * 255.0) as u32;
            let g = u32::from(grain(x, y, k)) / 16;
            let c = |v: usize| (((v % 256) as u32 + g).min(255) * a / 255) as u8;
            let i = (y * w + x) * 4;
            px[i] = c(x / 12 + k * 40);
            px[i + 1] = c(y / 16);
            px[i + 2] = c(k * 30 + (x + y) / 24);
            px[i + 3] = a as u8;
        }
    }
    px
}

/// An artwork of `n` layers `w` × `h` painted as [`painted_layer`] paints them, saved into a folder
/// of its own as the gallery keeps it; with `strokes`, that many strokes painted across it after
/// it opened and saved again (its undo history kept with it).
fn saved_artwork(name: &str, w: u32, h: u32, n: usize, strokes: usize, gpu: &Gpu) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("procraft-open-cost-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut doc = Document::new(w, h);
    let mut ids = vec![doc.current()];
    for _ in 1..n {
        ids.push(doc.add_layer());
    }
    let layers: Vec<(LayerId, Vec<u8>)> =
        ids.iter().enumerate().map(|(k, id)| (*id, painted_layer(w, h, k, n))).collect();
    let s = CanvasSession::with_document(doc, "Opening".to_owned(), layers);
    s.save(dir.to_string_lossy().into_owned()).unwrap();
    drop(s);
    if strokes > 0 {
        let s = opened(&dir, gpu);
        s.shared.make_canvas();
        s.set_brush_size(1.0);
        for i in 0..strokes {
            let y = (i as f32 + 0.5) * h as f32 / strokes as f32;
            s.stroke_begin(crate::PointerKind::Finger, vec![sample(10.0, y, 0.0)]);
            s.stroke_add(
                (1..40).map(|j| sample(10.0 + j as f32 * (w as f32 - 20.0) / 39.0, y, j as f64 * 8.0)).collect(),
            );
            s.stroke_end(vec![]);
        }
        s.save(dir.to_string_lossy().into_owned()).unwrap();
    }
    dir
}

/// `dir`'s artwork opened as the gallery opens it, shown whole in a window of `window` on `gpu`,
/// its canvas not made yet.
fn opened(dir: &Path, gpu: &Gpu) -> std::sync::Arc<CanvasSession> {
    let s = CanvasSession::open(dir.to_string_lossy().into_owned()).unwrap();
    let mut st = s.shared.lock();
    let (w, h) = (st.doc.width(), st.doc.height());
    st.window_size = (1600, 2560);
    st.view = Some(View::fit((w, h), (1600, 2560)));
    st.gpu = Some(gpu.clone());
    drop(st);
    s
}

/// A window's picture, `w` × `h`, for frames to be drawn into.
fn window(gpu: &Gpu, w: u32, h: u32) -> procraft_gpu::wgpu::TextureView {
    use procraft_gpu::wgpu;
    gpu.device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("window"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

/// The times opening `dir` takes, as the app opens it on `gpu` with the brushes in `brushes`:
/// read, brushes, canvas made, first frame (ms), and the frames drawn till one showed.
fn open_once(dir: &Path, brushes: &Path, gpu: &Gpu) -> [f64; 5] {
    let t = Instant::now();
    let s = opened(dir, gpu);
    let read = ms(t);
    let t = Instant::now();
    s.open_brushes(brushes.to_string_lossy().into_owned());
    let brushed = ms(t);
    let t = Instant::now();
    s.shared.make_canvas();
    let made = ms(t);
    println!("  layers read at once: {}", crate::MOST_READ_AT_ONCE.get());
    let view = window(gpu, 1600, 2560);
    let t = Instant::now();
    let mut frames = 0;
    while s.frames_drawn() == 0 && frames < 500 {
        s.draw(
            &view,
            procraft_gpu::wgpu::TextureFormat::Rgba8Unorm,
            (1600, 2560),
            procraft_engine::profile::Profile::Srgb,
            Instant::now(),
        );
        gpu.flush();
        frames += 1;
    }
    let first = ms(t);
    s.release_canvas();
    [read, brushed, made, first, f64::from(frames)]
}

/// `cargo test -p procraft-core --lib --release opening_an_artwork_costs -- --ignored --nocapture`
#[test]
#[ignore]
fn opening_an_artwork_costs() {
    let Ok(gpu) = Gpu::headless() else { return };
    let brushes = std::env::temp_dir().join(format!("procraft-open-cost-brushes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&brushes);
    // the device's pipelines made first, as the app makes them before any artwork opens
    {
        let warm = CanvasSession::new(64, 64);
        warm.shared.lock().gpu = Some(gpu.clone());
        warm.shared.make_canvas();
        warm.open_brushes(brushes.to_string_lossy().into_owned());
    }
    // a tablet's: its layers' budget (a quarter of its memory), and what its system has free
    let mb = |key: &str| std::env::var(key).ok().and_then(|v| v.parse::<u64>().ok()).map(|v| v << 20);
    crate::layers::TEST_RESIDENT_BUDGET.set(Some(mb("OPEN_BUDGET_MB").unwrap_or(0)));
    crate::device::MEMORY_FREE.set(mb("OPEN_FREE_MB"));
    for (name, w, h, n, strokes) in [
        ("2048x2732x10", 2048, 2732, 10, 0),
        ("2048x2732x10+40", 2048, 2732, 10, 40),
        ("3000x4000x20", 3000, 4000, 20, 0),
        ("3000x4000x20+40", 3000, 4000, 20, 40),
    ] {
        if std::env::var("OPEN_CASE").is_ok_and(|only| !name.contains(&only)) {
            continue;
        }
        let t = Instant::now();
        let dir = saved_artwork(name, w, h, n, strokes, &gpu);
        let made = ms(t);
        let size = |p: &Path| std::fs::metadata(p).map_or(0, |m| m.len()) >> 10;
        let history = std::fs::read_dir(dir.join(crate::project::history_file::FOLDER));
        let history: u64 = history.into_iter().flatten().flatten().map(|e| size(&e.path())).sum();
        let layers: u64 = std::fs::read_dir(dir.join("layers")).unwrap().flatten().map(|e| size(&e.path())).sum();
        for round in 0..2 {
            let [read, brushed, canvas, first, frames] = open_once(&dir, &brushes, &gpu);
            println!(
                "{name} (made in {made:.0} ms; layers {layers} KB, history {history} KB) round {round}: read {read:.0} ms, \
                 brushes {brushed:.0} ms, canvas made {canvas:.0} ms, first frame {first:.0} ms ({frames} frames); \
                 total {:.0} ms",
                read + brushed + canvas + first
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    crate::layers::TEST_RESIDENT_BUDGET.set(None);
    crate::device::MEMORY_FREE.set(None);
    let _ = std::fs::remove_dir_all(&brushes);
}

/// One 3000 × 4000 layer's opening, step by step, as the readers' threads take it: its file decoded,
/// hashed, its painted rectangle found, its compressed copy made; and its history's text read.
/// `cargo test -p procraft-core --lib --release a_layer_s_opening_costs -- --ignored --nocapture`
#[test]
#[ignore]
fn a_layer_s_opening_costs() {
    let (w, h) = (3000, 4000);
    let px = painted_layer(w, h, 3, 20);
    let png = crate::project::png_of(w, h, &px).unwrap();
    let best = |f: &dyn Fn()| {
        (0..3)
            .map(|_| {
                let t = Instant::now();
                f();
                ms(t)
            })
            .fold(f64::INFINITY, f64::min)
    };
    let decode = best(&|| drop(crate::project::layer_png(&png, w, h).unwrap()));
    let hash = best(&|| {
        std::hint::black_box(crate::project::pixels_hash(&px));
    });
    let painted = best(&|| {
        std::hint::black_box(crate::layer_ops::painted_rect(&px, w));
    });
    let copy = best(&|| drop(procraft_gpu::ReadyToPark::of(&px, w, h)));
    println!(
        "a {w}x{h} layer ({} KB as a file): decoded {decode:.0} ms, hashed {hash:.0} ms, painted rectangle {painted:.0} ms, \
         compressed copy {copy:.0} ms",
        png.len() >> 10
    );
    let bytes: Vec<u8> = (0..16usize << 20).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
    let text = procraft_engine::base64::encode(&bytes);
    let crc = best(&|| {
        std::hint::black_box(procraft_engine::zip::crc32(&bytes));
    });
    let unbase = best(&|| drop(procraft_engine::base64::decode(&text)));
    println!("16 MB of history: its checksum {crc:.0} ms, its text decoded {unbase:.0} ms");
}

/// #564: a big artwork opened on a tablet's budget is read two layers at a time (one read while the
/// one before goes up), or more where the system has the memory free beside the canvas; one at a
/// time only where it hasn't. One at a time, as an eighth of the budget held, each layer's
/// reading, checking and packing waited on the one before it going up, on one thread.
#[test]
fn a_big_artwork_on_a_tablet_s_budget_is_read_two_layers_at_a_time_or_more() {
    use crate::device::{LEFT_FREE, MEMORY_FREE};
    use crate::layers::CANVAS_LAYERS;
    let (w, h) = (3000, 4000);
    let per = u64::from(w) * u64::from(h) * 4;
    // a 4 GB tablet's quarter, less what the canvas holds beside its layers
    let budget = (1u64 << 30) - CANVAS_LAYERS * per;
    let at_once = |free: Option<u64>| {
        MEMORY_FREE.set(free);
        let n = crate::layers_at_once(budget, w, h);
        MEMORY_FREE.set(None);
        n
    };
    assert_eq!(budget / 8 / per, 1, "an eighth of the budget holds one");
    assert_eq!(at_once(None), 2, "the system saying nothing of its memory");
    let full = LEFT_FREE + budget + CANVAS_LAYERS * per;
    assert_eq!(at_once(Some(full)), 1, "no room beside the canvas");
    assert_eq!(at_once(Some(full + 2 * per)), 2, "room for two beside it");
    assert_eq!(at_once(Some(full + 8 * per)), 5, "room for eight beside it");
    assert_eq!(at_once(Some(4 << 30)), 6, "plenty");
    assert_eq!(crate::layers_at_once(0, w, h), 6, "no budget");
    // a computer's budget for a small artwork: as before
    assert_eq!(crate::layers_at_once(4 << 30, 1024, 1024), 6);
}

/// The same as an artwork's canvas is made: on a budget whose eighth holds one of its layers,
/// two are read at once (the system saying nothing of its memory, as a computer's doesn't).
#[test]
fn an_artwork_s_layers_are_read_two_at_once_on_a_tight_budget() {
    let Ok(gpu) = Gpu::headless() else { return };
    let (w, h, n) = (2048, 2732, 6);
    let per = u64::from(w) * u64::from(h) * 4;
    let dir = saved_artwork("two-at-once", w, h, n, 0, &gpu);
    // an eighth of the layers' budget holds one layer and a half
    crate::layers::TEST_RESIDENT_BUDGET.set(Some(12 * per + crate::layers::CANVAS_LAYERS * per));
    let s = opened(&dir, &gpu);
    s.shared.make_canvas();
    let most = crate::MOST_READ_AT_ONCE.get();
    crate::layers::TEST_RESIDENT_BUDGET.set(None);
    let layers = s.shared.lock().canvas.as_ref().map(|c| c.parked_layers());
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(layers.is_some(), "no canvas");
    assert_eq!(most, 2, "layers read at once");
}
