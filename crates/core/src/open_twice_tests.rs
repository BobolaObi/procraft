//! What an artwork takes on the GPU as it is opened for its picture, or to be painted on (#617,
//! Discord's "closes by itself"): a tablet of 6 GB closed the app in front four times in as many
//! minutes as it opened artworks. Its log had two canvases of one artwork made for exports at once,
//! and each brought back 26 layers of 53 MB, its groups' all together, under a budget of one.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Barrier};
use std::time::Duration;

use procraft_engine::document::{Document, LayerId};
use procraft_gpu::Gpu;

use crate::CanvasSession;
use crate::canvas_turns::{self, For, Turns};
use crate::folders::{MakesPackages, SharePackages};
use crate::layers::{CANVAS_LAYERS, TEST_RESIDENT_BUDGET};

const MB: f64 = (1u64 << 20) as f64;

/// Layer `k`'s pixels, premultiplied: a soft band of its own colour over its neighbours'.
fn layer_pixels(w: u32, h: u32, k: usize, n: usize) -> Vec<u8> {
    let mut px = vec![0u8; w as usize * h as usize * 4];
    let band = h as usize / n;
    for (i, p) in px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i % w as usize, i / w as usize);
        if (k * band..(k + 4) * band).contains(&y) {
            let a = 100 + (x / 8 % 9) as u32 * 17;
            *p = [(k * 37 % 256) as u32, (200 - k * 5) as u32, 90, 255].map(|c| (c * a / 255) as u8);
        }
    }
    px
}

/// An artwork of `n` layers `w` × `h`, all but the lowest and the top one in two groups, saved into a
/// folder of its own.
fn saved_artwork(name: &str, w: u32, h: u32, n: usize) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("procraft-twice-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut doc = Document::new(w, h);
    let mut ids = vec![doc.current()];
    ids.extend((1..n).map(|_| doc.add_layer()));
    for half in [1..n / 2, n / 2..n - 1] {
        let ids = &ids[half];
        doc.clear_picks();
        doc.set_current(ids[0]);
        ids[1..].iter().for_each(|id| assert!(doc.toggle_pick(*id)));
        doc.group_chosen().unwrap();
    }
    doc.clear_picks();
    doc.set_current(ids[n / 2 + 1]);
    let layers: Vec<(LayerId, Vec<u8>)> =
        ids.iter().enumerate().map(|(k, id)| (*id, layer_pixels(w, h, k, n))).collect();
    CanvasSession::with_document(doc, "Twice".to_owned(), layers).save(dir.to_string_lossy().into_owned()).unwrap();
    dir
}

fn opened(dir: &Path, gpu: &Gpu) -> Arc<CanvasSession> {
    let s = CanvasSession::open(dir.to_string_lossy().into_owned()).unwrap();
    s.shared.lock().gpu = Some(gpu.clone());
    s
}

/// The most the GPU's allocator has held since this began, looked at every half a millisecond (0 where
/// the backend doesn't say).
struct Most {
    gpu: Gpu,
    most: Arc<AtomicU64>,
    before: u64,
    ends: Arc<AtomicBool>,
    looks: Option<std::thread::JoinHandle<()>>,
}

fn allocated(gpu: &Gpu) -> u64 {
    gpu.device.generate_allocator_report().map_or(0, |r| r.total_allocated_bytes)
}

impl Most {
    fn since_now(gpu: &Gpu) -> Most {
        gpu.flush();
        let (most, ends) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
        let (seen, over, device) = (Arc::clone(&most), Arc::clone(&ends), gpu.clone());
        let looks = std::thread::spawn(move || {
            while !over.load(Ordering::Acquire) {
                seen.fetch_max(allocated(&device), Ordering::AcqRel);
                std::thread::sleep(Duration::from_micros(500));
            }
        });
        Most { gpu: gpu.clone(), most, before: allocated(gpu), ends, looks: Some(looks) }
    }

    /// What it came to past what was there before, MB.
    fn ends(mut self) -> f64 {
        self.ends.store(true, Ordering::Release);
        self.looks.take().unwrap().join().unwrap();
        let most = self.most.load(Ordering::Acquire).max(allocated(&self.gpu));
        most.saturating_sub(self.before) as f64 / MB
    }
}

/// The artwork's picture for a preview 400 pixels across, its canvas in `turns`, the device's budget
/// `budget` bytes; `after` told once its third layer is up.
fn preview(
    dir: &Path,
    gpu: &Gpu,
    turns: Option<Arc<Turns>>,
    budget: u64,
    mut after: impl FnMut() + 'static,
) -> Option<Vec<u8>> {
    canvas_turns::use_on_this_thread(turns);
    TEST_RESIDENT_BUDGET.with(|b| b.set(Some(budget)));
    crate::AFTER_LAYER_PUT.with(|a| {
        *a.borrow_mut() = Some(Box::new(move |i: usize, _: &procraft_gpu::Canvas| {
            if i == 2 {
                after();
            }
        }));
    });
    let s = opened(dir, gpu);
    let made = s.preview_png(400);
    s.release_canvas();
    crate::AFTER_LAYER_PUT.with(|a| *a.borrow_mut() = None);
    TEST_RESIDENT_BUDGET.with(|b| b.set(None));
    canvas_turns::use_on_this_thread(None);
    made
}

/// Preview asks for an artwork's picture again while the first is being made (its window changed, the
/// next page swiped to): the first is left off and its canvas gone before the second's is made, so the
/// GPU holds no more than for one; the picture is as ever. With no turns, as it was, both were whole on
/// the GPU at once. Printed: the most the GPU's allocator held, each way.
#[test]
fn a_preview_asked_for_again_is_on_the_gpu_once() {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    let (w, h, n) = (1200u32, 1600u32, 12usize);
    let dir = saved_artwork("preview", w, h, n);
    let budget = (n as u64 + CANVAS_LAYERS) * u64::from(w) * u64::from(h) * 4;
    // (the canvases' pipelines and the brushes' pictures made first)
    let one = preview(&dir, &gpu, None, budget, || ()).unwrap();
    let alone = Most::since_now(&gpu);
    assert!(preview(&dir, &gpu, None, budget, || ()).unwrap() == one);
    let alone = alone.ends();
    // as it was: the second goes on beside the first (each waits, its third layer up, for the other's)
    let both = Arc::new(Barrier::new(2));
    let most = Most::since_now(&gpu);
    let made: Vec<Option<Vec<u8>>> = std::thread::scope(|scope| {
        let runs: Vec<_> = (0..2)
            .map(|_| {
                let (both, dir, gpu) = (Arc::clone(&both), &dir, &gpu);
                scope.spawn(move || {
                    preview(dir, gpu, None, budget, move || {
                        both.wait();
                    })
                })
            })
            .collect();
        runs.into_iter().map(|r| r.join().unwrap()).collect()
    });
    let was = most.ends();
    assert!(made.iter().all(|m| m.as_ref() == Some(&one)));
    // in turns: the second asked for once the first has its third layer up
    let turns = Arc::new(Turns::default());
    let most = Most::since_now(&gpu);
    let (first, second) = std::thread::scope(|scope| {
        let (asks, asked) = std::sync::mpsc::channel();
        let (at, off) = (Arc::clone(&turns), Arc::new(AtomicBool::new(false)));
        let (dir, gpu) = (&dir, &gpu);
        let first = scope.spawn(move || {
            let (later, heard) = (Arc::clone(&at), Arc::clone(&off));
            preview(dir, gpu, Some(at), budget, move || {
                asks.send(()).unwrap();
                // (until the second has asked: its turn asked for calls this one off)
                while later.asked() < 2 && !heard.load(Ordering::Acquire) {
                    std::thread::yield_now();
                }
            })
        });
        let at = Arc::clone(&turns);
        let second = scope.spawn(move || {
            asked.recv().unwrap();
            preview(dir, gpu, Some(at), budget, || ())
        });
        (first.join().unwrap(), second.join().unwrap())
    });
    let now = most.ends();
    println!(
        "a preview of {n} layers {w}×{h} ({:.0} MB each): {alone:.0} MB on the GPU at the most; asked for twice: \
         {was:.0} MB before, {now:.0} MB in turns",
        f64::from(w * h * 4) / MB
    );
    assert!(first.is_none(), "the first left off");
    assert!(second.as_ref() == Some(&one), "the same picture");
    if alone > 0.0 {
        assert!(now < alone * 1.15, "{now} MB for two, {alone} for one");
        assert!(was > alone * 1.5, "{was} MB at once as it was, {alone} for one: nothing shown");
    }
    assert_eq!(gpu.errors(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// An artwork left while it still opens, and the next one opened at once (one tapped by mistake, or one
/// after another looked into): the first's canvas is made no further and gone before the second's is
/// made, so the GPU holds no more than for one. As it was, the first was made whole, beside the second.
#[test]
fn an_artwork_left_as_it_opens_makes_way_for_the_next() {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    let (w, h, n) = (1200u32, 1600u32, 12usize);
    let dir = saved_artwork("left", w, h, n);
    // (room for one layer, as on the log's tablet: the rest is the canvas's own)
    let budget = u64::from(w) * u64::from(h) * 4;
    // made to be painted on, on this thread, `third` told once its third layer is up
    let open = |s: &CanvasSession, turns: Option<Arc<Turns>>, goes_on: bool, mut third: Box<dyn FnMut()>| {
        canvas_turns::use_on_this_thread(turns);
        canvas_turns::LEFT_GOES_ON.with(|g| g.set(goes_on));
        TEST_RESIDENT_BUDGET.with(|b| b.set(Some(budget)));
        crate::AFTER_LAYER_PUT.with(|a| {
            *a.borrow_mut() = Some(Box::new(move |i: usize, _: &procraft_gpu::Canvas| {
                if i == 2 {
                    third();
                }
            }));
        });
        s.shared.make_canvas();
        crate::AFTER_LAYER_PUT.with(|a| *a.borrow_mut() = None);
        TEST_RESIDENT_BUDGET.with(|b| b.set(None));
        canvas_turns::LEFT_GOES_ON.with(|g| g.set(false));
        canvas_turns::use_on_this_thread(None);
    };
    let picture = |s: &CanvasSession| {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        let (canvas, gpu) = (st.canvas.as_mut()?, st.gpu.as_ref()?);
        canvas.render_finished(gpu, &mut st.doc);
        canvas.read_composite(gpu).ok()
    };
    let alone = || {
        let s = opened(&dir, &gpu);
        let most = Most::since_now(&gpu);
        open(&s, None, false, Box::new(|| ()));
        let most = most.ends();
        let shown = picture(&s).unwrap();
        s.release_canvas();
        (shown, most)
    };
    // (the pipelines made first)
    let (one, _) = alone();
    let (again, single) = alone();
    assert!(again == one);
    let twice = |now: bool| {
        let turns = now.then(|| Arc::new(Turns::default()));
        let (first, second) = (opened(&dir, &gpu), opened(&dir, &gpu));
        let both = Arc::new(Barrier::new(2));
        let (asks, asked) = std::sync::mpsc::channel();
        let most = Most::since_now(&gpu);
        // as it was: each waits, its third layer up, for the other's, and what both hold is looked at
        let meet = |both: &Arc<Barrier>| {
            let (both, seen, gpu) = (Arc::clone(both), Arc::clone(&most.most), gpu.clone());
            move || {
                both.wait();
                seen.fetch_max(allocated(&gpu), Ordering::AcqRel);
                both.wait();
            }
        };
        std::thread::scope(|scope| {
            let (at, meets, left) = (turns.clone(), meet(&both), &first);
            let open = &open;
            let opens = scope.spawn(move || {
                let waits = at.clone();
                let third = Box::new(move || {
                    asks.send(()).unwrap();
                    match &waits {
                        // (until the next one opens, which waits for this one)
                        Some(turns) => {
                            while turns.openings() < 2 {
                                std::thread::yield_now();
                            }
                        }
                        None => meets(),
                    }
                });
                open(left, at, !now, third);
            });
            asked.recv().unwrap();
            // (what leaving it does, as its canvas is still being made)
            first.release_canvas();
            let third: Box<dyn FnMut()> = if now { Box::new(|| ()) } else { Box::new(meet(&both)) };
            open(&second, turns.clone(), !now, third);
            opens.join().unwrap();
        });
        let most = most.ends();
        assert!(first.shared.lock().canvas.is_none(), "the one left isn't shown");
        let shown = picture(&second);
        second.release_canvas();
        assert!(shown.as_ref() == Some(&one), "the same picture");
        assert!(turns.is_none_or(|t| t.openings() == 0));
        most
    };
    let was = twice(false);
    let now = twice(true);
    println!(
        "an artwork of {n} layers {w}×{h} ({:.0} MB each) opened: {single:.0} MB on the GPU at the most; one left as \
         it opens and the next opened: {was:.0} MB before, {now:.0} MB now",
        f64::from(w * h * 4) / MB
    );
    if single > 0.0 {
        assert!(now < single * 1.15, "{now} MB for two, {single} for one");
        assert!(was > single * 1.5, "{was} MB at once as it was, {single} for one: nothing shown");
    }
    assert_eq!(gpu.errors(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a canvas held at the most as it was made and first composited: its textures, those of its layers
/// at their most, bytes; and that many layers.
fn held_at_most(c: &procraft_gpu::Canvas) -> (u64, usize) {
    let (w, h) = c.size();
    let per = u64::from(w) * u64::from(h) * 4;
    let most = c.most_layers_held();
    (c.texture_bytes() + (most - c.layer_texture_count()) as u64 * per, most)
}

/// An artwork's canvas made and composited on `gpu`: `shown`, to be painted on, else for its picture; as
/// it was before (`was`: a group's layers at once, and a picture's canvas no other than one shown). The
/// picture, what it held at the most and once done (MB), and the most layers.
fn made(dir: &Path, gpu: &Gpu, shown: bool, was: bool) -> (Vec<u8>, f64, f64, usize, Duration) {
    let s = opened(dir, gpu);
    let began = std::time::Instant::now();
    if shown {
        s.show_in(1600, 1200);
        s.shared.make_canvas();
    } else if was {
        s.shared.lock().ensure_canvas();
    } else {
        assert!(s.prepare_offscreen());
    }
    let mut guard = s.shared.lock();
    let st = &mut *guard;
    let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
    canvas.whole_groups(was);
    canvas.render_finished(gpu, &mut st.doc);
    // (and the layers past the budget parked, as the frames after do)
    for _ in 0..1000 {
        if !canvas.wants_render() {
            break;
        }
        canvas.render(gpu, &mut st.doc, None);
    }
    let took = began.elapsed();
    let (most, layers) = held_at_most(canvas);
    let after = canvas.texture_bytes();
    (canvas.read_composite(gpu).unwrap(), most as f64 / MB, after as f64 / MB, layers, took)
}

/// The artwork of the log in small (28 layers, all but two in two groups, room for one on the GPU),
/// opened for its picture and to be painted on: what it takes at its highest is near what it needs once
/// open, where each group's layers were all on the GPU at once; the picture is the same (a step of 255
/// where layers above the current one are cached). `scale`: 1, the log's own size.
fn opens_within_its_means(scale: u32) {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    let (w, h, n) = (3240 / scale, 4320 / scale, 28usize);
    let dir = saved_artwork(&format!("means-{scale}"), w, h, n);
    let per = u64::from(w) * u64::from(h) * 4;
    // (13% of a tablet's budget: past the canvas's own textures, one layer's)
    TEST_RESIDENT_BUDGET.with(|b| b.set(Some(per)));
    let per = per as f64 / MB;
    for shown in [false, true] {
        let (before, was_most, was_after, was_layers, was_took) = made(&dir, &gpu, shown, true);
        let (now, most, after, layers, took) = made(&dir, &gpu, shown, false);
        let apart = before.iter().zip(&now).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
        println!(
            "{n} layers {w}×{h} ({per:.1} MB each), {}: at the most {was_most:.0} MB with {was_layers} layers before, \
             {most:.0} MB with {layers} now; once open {was_after:.0} and {after:.0} MB; made in {} and {} ms; \
             at most {apart} of 255 apart",
            if shown { "to be painted on" } else { "for its picture" },
            was_took.as_millis(),
            took.as_millis()
        );
        assert!(apart <= 2, "{apart}");
        assert!(was_layers >= 13, "a group's layers at once, as it was: {was_layers}");
        assert!(layers <= 4, "{layers} layers at once");
        assert!(most <= after + 4.0 * per, "{most} MB at the most, {after} once open");
        assert!(most * 1.5 < was_most, "{most} MB at the most, {was_most} before");
    }
    TEST_RESIDENT_BUDGET.with(|b| b.set(None));
    assert_eq!(gpu.errors(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_artwork_in_groups_opens_within_its_means() {
    opens_within_its_means(6);
}

/// [`an_artwork_in_groups_opens_within_its_means`] at the log's own size:
/// `cargo test -p procraft-core --lib the_log_s_artwork_opens -- --ignored --nocapture`
#[test]
#[ignore = "2 GB of the GPU's memory"]
fn the_log_s_artwork_opens_within_its_means() {
    opens_within_its_means(1);
}

/// An artwork's exports read the same from the canvas made for its picture as from one that is shown:
/// its picture within a step, each layer bit for bit.
#[test]
fn an_export_is_the_same_from_a_canvas_made_for_its_picture() {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    let (w, h, n) = (300u32, 400u32, 10usize);
    let dir = saved_artwork("export", w, h, n);
    TEST_RESIDENT_BUDGET.with(|b| b.set(Some((2 + CANVAS_LAYERS) * u64::from(w) * u64::from(h) * 4)));
    let export = |picture: bool| {
        let s = opened(&dir, &gpu);
        if picture {
            assert!(s.prepare_offscreen());
        } else {
            s.shared.lock().ensure_canvas();
        }
        let path = dir.join(format!("export-{picture}.png"));
        s.export_png(path.to_string_lossy().into_owned()).unwrap();
        let png = image::open(&path).unwrap().to_rgba8().into_raw();
        let mut st = s.shared.lock();
        let ids: Vec<LayerId> = st.doc.pixel_layer_ids().collect();
        let st = &mut *st;
        let (c, gpu) = (st.canvas.as_ref().unwrap(), st.gpu.as_ref().unwrap());
        let layers: Vec<Vec<u8>> = ids.iter().map(|id| c.read_layer(gpu, *id).unwrap()).collect();
        (png, layers, c.most_layers_held())
    };
    let (shown, shown_layers, _) = export(false);
    let (picture, layers, held) = export(true);
    TEST_RESIDENT_BUDGET.with(|b| b.set(None));
    assert!(layers == shown_layers, "each layer as it is");
    let apart = shown.iter().zip(&picture).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
    println!("a PNG of {n} layers from a canvas of {held} layers at once: at most {apart} of 255 apart");
    assert!(shown.len() == picture.len() && apart <= 2, "{apart}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A plugin's folder's package being made as an artwork opens to be painted on is left off, nothing
/// written, and its canvas gone before the artwork's is made; it is made another time.
#[test]
fn a_folder_s_package_makes_way_for_an_artwork_opening() {
    if Gpu::headless().is_err() {
        return eprintln!("skipped: no GPU");
    }
    let dir = saved_artwork("package", 400, 300, 8);
    let to = dir.join("package.procraft");
    let turns = Arc::new(Turns::default());
    canvas_turns::use_on_this_thread(Some(Arc::clone(&turns)));
    let opens = Arc::new(std::sync::Mutex::new(None));
    let (at, thread) = (Arc::clone(&turns), Arc::clone(&opens));
    crate::AFTER_LAYER_PUT.with(|a| {
        *a.borrow_mut() = Some(Box::new(move |i: usize, _: &procraft_gpu::Canvas| {
            if i == 2 {
                let opening = Arc::clone(&at);
                *thread.lock().unwrap() = Some(std::thread::spawn(move || {
                    let (opening_now, made_way) = opening.opening(&Arc::default());
                    let free = opening.held() == 0;
                    drop(opening_now);
                    (made_way, free)
                }));
                while at.openings() == 0 {
                    std::thread::yield_now();
                }
            }
        }));
    });
    let made = SharePackages.make(None, &dir, &to);
    crate::AFTER_LAYER_PUT.with(|a| *a.borrow_mut() = None);
    assert_eq!(made, Ok(false), "for another time");
    assert!(!to.exists(), "nothing written");
    let opened = opens.lock().unwrap().take().unwrap().join().unwrap();
    assert_eq!(opened, (true, true), "called off, and gone before the artwork's canvas");
    // not while another canvas that isn't shown is there either
    let held = turns.take(For::Export, &Arc::default(), &|| false).unwrap();
    assert_eq!(SharePackages.make(None, &dir, &to), Ok(false));
    drop(held);
    assert_eq!(SharePackages.make(None, &dir, &to), Ok(true), "made another time");
    assert!(to.exists() && turns.held() == 0);
    canvas_turns::use_on_this_thread(None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A Cancel as an export's artwork is still being opened stops it at the next layer.
#[test]
fn a_cancel_stops_an_export_s_opening() {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    let dir = saved_artwork("cancel", 400, 300, 8);
    let s = opened(&dir, &gpu);
    s.reset_export_progress();
    let (cancels, up) = (Arc::clone(&s), Arc::new(AtomicU64::new(0)));
    let seen = Arc::clone(&up);
    crate::AFTER_LAYER_PUT.with(|a| {
        *a.borrow_mut() = Some(Box::new(move |i: usize, _: &procraft_gpu::Canvas| {
            seen.store(i as u64, Ordering::Release);
            if i == 2 {
                cancels.cancel_export();
            }
        }));
    });
    assert!(!s.prepare_offscreen());
    crate::AFTER_LAYER_PUT.with(|a| *a.borrow_mut() = None);
    assert_eq!(up.load(Ordering::Acquire), 2, "no layer after");
    // the artwork as it was: exported when asked again
    s.reset_export_progress();
    assert!(s.prepare_offscreen());
    s.export_png(dir.join("again.png").to_string_lossy().into_owned()).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}
