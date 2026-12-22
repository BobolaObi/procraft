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
pub(crate) fn saved_artwork(name: &str, w: u32, h: u32, n: usize, strokes: usize, gpu: &Gpu) -> PathBuf {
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
    let s = opened_bare(dir);
    s.shared.lock().gpu = Some(gpu.clone());
    s
}

/// [`opened`] with no device yet (its canvas to be begun ahead of its window, see `canvas_ahead.rs`).
fn opened_bare(dir: &Path) -> std::sync::Arc<CanvasSession> {
    let s = CanvasSession::open(dir.to_string_lossy().into_owned()).unwrap();
    let mut st = s.shared.lock();
    let (w, h) = (st.doc.width(), st.doc.height());
    st.window_size = (1600, 2560);
    st.view = Some(View::fit((w, h), (1600, 2560)));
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
/// read, brushes, canvas made (`ahead`: begun as it is read, and waited for after the brushes, as
/// the window waits for it), first frame (ms), and the frames drawn till one showed.
fn open_once(dir: &Path, brushes: &Path, gpu: &Gpu, ahead: bool) -> [f64; 5] {
    let t = Instant::now();
    let s = if ahead { opened_bare(dir) } else { opened(dir, gpu) };
    if ahead {
        crate::Shared::begin_canvas(&s.shared, Some(gpu.clone()));
    }
    let read = ms(t);
    let t = Instant::now();
    s.open_brushes(brushes.to_string_lossy().into_owned());
    let brushed = ms(t);
    let t = Instant::now();
    if ahead {
        s.shared.canvas_for_window().unwrap();
    } else {
        s.shared.make_canvas();
    }
    let made = ms(t);
    // (made ahead, on a thread of its own: its count is that thread's)
    if !ahead {
        println!("  layers read at once: {}", crate::MOST_READ_AT_ONCE.get());
    }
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
        for round in 0..4 {
            // (the canvas begun ahead of its window in the later rounds)
            let ahead = round >= 2;
            let [read, brushed, canvas, first, frames] = open_once(&dir, &brushes, &gpu, ahead);
            println!(
                "{name} (made in {made:.0} ms; layers {layers} KB, history {history} KB) round {round}{}: read {read:.0} ms, \
                 brushes {brushed:.0} ms, canvas {} {canvas:.0} ms, first frame {first:.0} ms ({frames} frames); \
                 total {:.0} ms",
                if ahead { " (begun ahead)" } else { "" },
                if ahead { "waited for" } else { "made" },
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

/// #564: a layer that goes up with a compressed copy (the layers taking half the textures' budget
/// or more) takes where it is painted from its copy, which found it as it was made: the layer is
/// not looked through again for it, as it was. The copy's rectangle is the one the layer's own
/// look gives (any alpha), on layers painted in a band, a dot, all over and nowhere; timed per
/// 3000 × 4000 layer painted as artwork layers are.
#[test]
fn a_layer_going_up_with_its_copy_is_looked_through_for_where_it_is_painted_once() {
    let (w, h) = (300u32, 200u32);
    let mut dot = vec![0u8; (w * h * 4) as usize];
    dot[((77 * w + 123) * 4 + 3) as usize] = 1;
    for (name, px) in [
        ("a band", painted_layer(w, h, 1, 3)),
        ("a dot of the least alpha", dot),
        ("all over", vec![200u8; (w * h * 4) as usize]),
        ("nowhere", vec![0u8; (w * h * 4) as usize]),
    ] {
        let copy = procraft_gpu::ReadyToPark::of(&px, w, h);
        assert_eq!(copy.painted(), crate::layer_ops::painted_rect(&px, w), "{name}");
    }
    // timed on a big layer: what taking it from the copy spares
    let (bw, bh) = (3000, 4000);
    let big = painted_layer(bw, bh, 3, 20);
    let best = |f: &dyn Fn()| {
        (0..3)
            .map(|_| {
                let t = Instant::now();
                f();
                ms(t)
            })
            .fold(f64::INFINITY, f64::min)
    };
    let looked = best(&|| {
        std::hint::black_box(crate::layer_ops::painted_rect(&big, bw));
    });
    let copied = best(&|| drop(std::hint::black_box(procraft_gpu::ReadyToPark::of(&big, bw, bh))));
    println!("a {bw}x{bh} layer: its compressed copy {copied:.0} ms; looking it through again {looked:.0} ms, spared");
    // opened with copies, every layer up: none is looked through apart from its copy
    let Ok(gpu) = Gpu::headless() else { return };
    let (aw, ah, n) = (512u32, 512u32, 4usize);
    let per = u64::from(aw) * u64::from(ah) * 4;
    let dir = saved_artwork("painted-once", aw, ah, n, 0, &gpu);
    // all of them fit, and take the layers' whole budget (the canvas's own textures beside it):
    // their copies are made
    crate::layers::TEST_RESIDENT_BUDGET.set(Some((n as u64 + crate::layers::CANVAS_LAYERS) * per));
    let s = opened(&dir, &gpu);
    s.shared.make_canvas();
    let looked_for = crate::PAINTED_LOOKED_FOR.get();
    // and with no budget (none copied): each is, as before
    crate::layers::TEST_RESIDENT_BUDGET.set(Some(0));
    let again = opened(&dir, &gpu);
    again.shared.make_canvas();
    let uncopied = crate::PAINTED_LOOKED_FOR.get();
    crate::layers::TEST_RESIDENT_BUDGET.set(None);
    let made = |s: &CanvasSession| s.shared.lock().canvas.as_ref().map(|c| c.parked_layers());
    let (parked, parked_again) = (made(&s), made(&again));
    let same = (0..n).all(|i| {
        let id = s.layers().get(i).map(|l| LayerId(l.id)).unwrap();
        s.shared.lock().layer_pixels(id) == again.shared.lock().layer_pixels(id)
    });
    drop((s, again));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!((parked, parked_again), (Some(0), Some(0)), "every layer up");
    assert_eq!((looked_for, uncopied), (0, n), "layers looked through for where they are painted, apart from copies");
    assert!(same, "the same layers either way");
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

/// Every file under `dir` made `days` old.
fn age_files(dir: &Path, days: u64) {
    let when = std::time::SystemTime::now() - std::time::Duration::from_secs(days * 24 * 3600);
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            age_files(&path, days);
        } else if let Ok(f) = std::fs::File::options().write(true).open(&path) {
            let _ = f.set_modified(when);
        }
    }
}

/// A brushes' folder as an app that has had `count` brushes of its own brought in (`side` square
/// shapes and grains, each its own) keeps it, its files a week and more old.
pub(crate) fn brushes_brought_in(name: &str, count: usize, side: usize) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("procraft-open-brushes-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let s = CanvasSession::new(64, 64);
    assert!(!s.open_brushes(dir.to_string_lossy().into_owned()));
    let file = crate::many_brushes_tests::set_of_own_brushes(&s, count, side);
    s.import_brushes(file).expect("the set brought in");
    assert!(s.keep_brushes(dir.to_string_lossy().into_owned()));
    drop(s);
    age_files(&dir, 8);
    dir
}

/// What an artwork's opening costs the app beside its canvas, with a library of a few hundred
/// brushes brought in (their files a week old) and a time-lapse of thousands of frames: the
/// brushes opened (as each opening opens them), the library's lists the canvas's screen reads
/// first, and the time-lapse's count.
/// `cargo test -p procraft-core --lib --release opening_costs_beside_the_canvas -- --ignored --nocapture`
#[test]
#[ignore]
fn opening_costs_beside_the_canvas() {
    let count = std::env::var("OPEN_BRUSHES").ok().and_then(|v| v.parse().ok()).unwrap_or(300);
    let brushes = brushes_brought_in("beside", count, 256);
    for round in 0..3 {
        let s = CanvasSession::new(64, 64);
        let t = Instant::now();
        assert!(s.open_brushes(brushes.to_string_lossy().into_owned()));
        let opened = ms(t);
        let t = Instant::now();
        let sets = s.brush_library().len();
        let library = ms(t);
        let t = Instant::now();
        let libraries = s.brush_libraries().len();
        let listed = ms(t);
        println!(
            "{count} brushes brought in, round {round}: brushes opened {opened:.0} ms; the library's sets ({sets}) \
             {library:.1} ms, the libraries ({libraries}) {listed:.1} ms"
        );
    }
    let _ = std::fs::remove_dir_all(&brushes);
    // a time-lapse of thousands of frames
    let artwork = std::env::temp_dir().join(format!("procraft-open-lapse-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&artwork);
    std::fs::create_dir_all(artwork.join("timelapse")).unwrap();
    for i in 0..3000 {
        std::fs::write(artwork.join("timelapse").join(format!("frame-{i:06}.jpg")), [0u8; 64]).unwrap();
    }
    for round in 0..3 {
        let t = Instant::now();
        let lapse = crate::timelapse::TimeLapse::new(artwork.to_string_lossy().into_owned());
        let made = ms(t);
        let t = Instant::now();
        let recording = lapse.recording();
        println!(
            "a time-lapse of {} frames, round {round}: counted in {made:.1} ms, recording ({recording}) {:.2} ms",
            lapse.count(),
            ms(t)
        );
    }
    let _ = std::fs::remove_dir_all(&artwork);
}

/// #564: each artwork's opening opens the brushes, which looks through their pictures' and grains'
/// folders for files nothing names any more; it reads the libraries' files whole for that only
/// when it could find one: the first time in a run, then only once a library changed or an old
/// file came that they didn't name (taken out as before). With brushes brought in, their files a
/// week old, every opening read them all. Must fail with the libraries read at every opening.
/// The openings' times are printed.
#[test]
fn opening_the_brushes_again_reads_the_libraries_only_once_they_changed() {
    use crate::brush_pictures::LIBRARIES_READ;
    let brushes = brushes_brought_in("again", 60, 64);
    let path = brushes.to_string_lossy().into_owned();
    let open = || {
        let s = CanvasSession::new(64, 64);
        let before = LIBRARIES_READ.get();
        let t = Instant::now();
        assert!(s.open_brushes(path.clone()));
        (LIBRARIES_READ.get() - before, ms(t))
    };
    let (first, first_ms) = open();
    assert!(first >= 1, "the first opening looks through them");
    let (again, again_ms) = open();
    assert_eq!(again, 0, "nothing changed: not read again");
    // an old picture nothing names: looked for, and taken out
    let pictures = brushes.join(crate::brush_pictures::FOLDER);
    let stray = pictures.join("0000000000000001.picture");
    std::fs::write(&stray, [1]).unwrap();
    age_files(&pictures, 30);
    let (strayed, _) = open();
    assert!(strayed >= 1 && !stray.exists(), "an old file they didn't name taken out");
    assert_eq!(open().0, 0);
    // the library kept again, changed (keeping it marks its pictures kept lately: made old again)
    let s = CanvasSession::new(64, 64);
    assert!(s.open_brushes(path.clone()));
    s.new_brush_set();
    assert!(s.keep_brushes(path.clone()));
    drop(s);
    age_files(&pictures, 30);
    assert!(open().0 >= 1, "a library changed: read again");
    println!("the brushes opened in {first_ms:.0} ms, then {again_ms:.0} ms");
    let _ = std::fs::remove_dir_all(&brushes);
}

/// #564: an artwork opens before its undo history is read: that is read on a thread of its own,
/// beside the rest of its opening and its canvas being made, no longer before them (15 MB of it
/// took 150 to 270 ms). Whatever wants it waits for it: the count of edits counts its steps (a
/// save with nothing changed counts no change), a save before the canvas is made keeps it and the
/// files it is in (none written again), and the canvas has it. Must fail with the history read as
/// the artwork opens (read once it is open). The history's size and the times are printed.
#[test]
fn an_artwork_opens_before_its_undo_history_is_read() {
    let Ok(gpu) = Gpu::headless() else { return };
    let dir = saved_artwork("history-aside", 2048, 2048, 2, 40, &gpu);
    let path = dir.to_string_lossy().into_owned();
    let history_files = std::fs::read_dir(dir.join(crate::project::history_file::FOLDER)).unwrap();
    let history_kb = history_files.flatten().filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum::<u64>() >> 10;
    let text = std::fs::read_to_string(dir.join("artwork.json")).unwrap();
    let file: serde_json::Value = serde_json::from_str(&text).unwrap();
    let save = file["undo_history"].as_str().expect("saved with its history").to_owned();
    let steps_saved = crate::project::history_file::tests_only::undo_files(&dir);
    assert!(!steps_saved.is_empty());
    // the history read alone, as the opening read it
    let t = Instant::now();
    let steps = crate::project::history_file::read(&dir, &save).expect("read").0.steps_made();
    let parse = ms(t);
    assert!(steps > 0, "{steps}");
    let changes = crate::project::changes_in(&dir);
    // (its read held back till the opening came back: it can be as quick, 9 MB in 12 ms here)
    let (go, held) = std::sync::mpsc::channel();
    crate::project::history_file::READ_HELD.with(|h| *h.borrow_mut() = Some(held));
    let t = Instant::now();
    let s = CanvasSession::open(path.clone()).unwrap();
    let opened = ms(t);
    let reading = s.shared.lock().history_reading.clone().expect("its history being read");
    let read_then = reading.is_read();
    let _ = go.send(());
    println!(
        "a history of {history_kb} KB ({steps} steps) read alone in {parse:.0} ms; the artwork opened in {opened:.0} ms"
    );
    assert!(!read_then, "open came back before its history was read");
    // the edits count its steps, waiting for it
    assert!(s.edits() >= steps);
    // saved before its canvas is made, nothing changed: no change counted, and its history kept
    s.save(path.clone()).unwrap();
    assert_eq!(crate::project::changes_in(&dir), changes, "nothing changed: no change counted");
    let steps_now = crate::project::history_file::tests_only::undo_files(&dir);
    assert_eq!(steps_now, steps_saved, "the files its steps are in kept, none written again");
    drop(s);
    let s = CanvasSession::open(path).unwrap();
    s.shared.lock().gpu = Some(gpu.clone());
    s.shared.make_canvas();
    assert!(s.shared.lock().canvas.is_some());
    assert!(s.info().can_undo, "its history on the canvas");
    assert!(s.shared.lock().history_reading.is_none(), "taken by the canvas");
    s.release_canvas();
    let _ = std::fs::remove_dir_all(&dir);
}

/// #564: an artwork opened only to be read (to export or share it, or for a preview) never reads
/// its undo history: no thread reads it and its canvas holds none of it, and what it exports is
/// what the artwork opened whole exports. It can't be saved, which would leave its history out:
/// the save fails, its folder as it was, and the history is there for the next opening. Opened
/// whole for an export, as before, its history was read and put on the canvas for nothing: the
/// times to make each ready to export are printed, with the history's size.
#[test]
fn an_artwork_opened_only_to_be_read_never_reads_its_undo_history() {
    let Ok(gpu) = Gpu::headless() else { return };
    let dir = saved_artwork("to-read", 2048, 2048, 2, 40, &gpu);
    let path = dir.to_string_lossy().into_owned();
    let history_at = dir.join(crate::project::history_file::FOLDER);
    let history_files = std::fs::read_dir(&history_at).unwrap();
    let history_kb = history_files.flatten().filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum::<u64>() >> 10;
    // (its files, and its history's)
    let folder = || {
        let mut files: Vec<(PathBuf, Vec<u8>)> = [&dir, &history_at]
            .into_iter()
            .flat_map(|at| std::fs::read_dir(at).unwrap().flatten())
            .filter(|e| e.path().is_file())
            .map(|e| (e.path(), std::fs::read(e.path()).unwrap()))
            .collect();
        files.sort();
        files
    };
    let before = folder();
    // made ready to export: opened whole, as before, then only to be read
    let ready = |s: &CanvasSession| {
        s.shared.lock().gpu = Some(gpu.clone());
        assert!(s.prepare_offscreen());
    };
    let t = Instant::now();
    let whole = CanvasSession::open(path.clone()).unwrap();
    ready(&whole);
    let whole_ms = ms(t);
    let t = Instant::now();
    let to_read = CanvasSession::open_to_read(path.clone()).unwrap();
    let reading = to_read.shared.lock().history_reading.is_some();
    ready(&to_read);
    let to_read_ms = ms(t);
    println!(
        "a history of {history_kb} KB: made ready to export in {whole_ms:.0} ms opened whole, \
         {to_read_ms:.0} ms opened only to be read"
    );
    assert!(!reading, "its history never read");
    assert!(whole.info().can_undo && !to_read.info().can_undo, "its canvas holds none of its history");
    // the same picture exported
    let png = |s: &CanvasSession, name: &str| {
        let out = std::env::temp_dir().join(format!("procraft-to-read-{name}-{}.png", std::process::id()));
        s.export_png(out.to_string_lossy().into_owned()).unwrap();
        let bytes = std::fs::read(&out).unwrap();
        let _ = std::fs::remove_file(&out);
        bytes
    };
    assert!(png(&whole, "whole") == png(&to_read, "to-read"), "the same picture exported");
    // never saved, its folder as it was
    let saved = to_read.save(path.clone());
    drop((whole, to_read));
    assert!(saved.is_err(), "a save of an artwork opened only to be read fails");
    assert!(folder() == before, "its folder as it was");
    // and opened whole again, its history is there
    let again = CanvasSession::open(path).unwrap();
    again.shared.lock().gpu = Some(gpu.clone());
    again.shared.make_canvas();
    assert!(again.info().can_undo, "its history kept");
    again.release_canvas();
    let _ = std::fs::remove_dir_all(&dir);
}
