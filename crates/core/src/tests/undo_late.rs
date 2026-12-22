//! The undo history of an artwork being opened comes late, read on a thread of its own (#564): what
//! its steps give back besides their documents (see `undo_whole.rs`) comes with it however late it
//! comes, whatever is done meanwhile: every step is offered and gives back what it did in the session
//! that made it, and of a history the versions before wrote only the steps that can. Each artwork
//! here has a vector layer; its history is held back by the test until a save, an autosave, an
//! export, an undo or the canvas has begun without it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Duration;

use procraft_gpu::Gpu;

use super::undo_whole::{Look, copied, history_bytes, saved_without, show, text, trail, undo_all};
use super::{VECTOR_KIND, layer_rgba, stroke_across, vector_items, vector_session};
use crate::plugin_layers::Item;
use crate::project::history_file::tests_only::{OFF, Off, undo_files};
use crate::project::history_file::{HistoryReading, READ_HELD};
use crate::{CanvasSession, Plugins, Shared};

const SIDE: u32 = 120;

/// Who saved an artwork: this version, or one before steps named what they give back.
#[derive(Clone, Copy, PartialEq, Debug)]
enum By {
    Now,
    Before,
}

/// An artwork with two strokes on its vector layer, then another layer chosen (the step whose
/// document is written without the items) and, `cropped`, the canvas cropped, else a stroke on that
/// layer.
struct Artwork {
    dir: String,
    folder: PathBuf,
    plugins: Arc<Plugins>,
    gpu: Gpu,
    vector: u64,
    items: Vec<Item>,
    pixels: Vec<u8>,
    /// The vector layer's file.
    written: Vec<u8>,
    /// What it showed as saved, after each step undone, and after each redone.
    made: Vec<Look>,
    /// How many steps are to be offered.
    whole: usize,
}

impl Artwork {
    fn saved(name: &str, cropped: bool, by: By) -> Option<Artwork> {
        let (s, plugins, dir) = vector_session(SIDE, name)?;
        let gpu = s.shared.lock().gpu.clone().unwrap();
        let plain = s.layers().iter().map(|l| l.id).next().unwrap();
        let vector = s.add_plugin_layer(VECTOR_KIND.to_owned());
        s.select_layer(vector);
        stroke_across(&s, 60.0, 10.0, 110.0);
        stroke_across(&s, 80.0, 10.0, 110.0);
        assert!(s.select_layer(plain));
        if cropped {
            assert!(s.crop_canvas(0.0, 40.0, 120.0, 60.0, 0.0, false, 0, 0));
        } else {
            stroke_across(&s, 30.0, 10.0, 110.0);
        }
        let (items, pixels) = (vector_items(&s, vector), layer_rgba(&s, vector));
        assert_eq!(items.len(), 2);
        let folder = Path::new(&dir).join("artwork");
        match by {
            By::Now => s.save(text(&folder)).unwrap(),
            By::Before => saved_without(&s, &folder, Off::OnlyWholeSteps),
        }
        let written = data(&folder, vector);
        assert!(written.starts_with(b"PCVL"));
        let made = trail(&s);
        let all = made.len() / 2;
        assert!(all >= 5, "{all} steps made");
        // (of one before's, the stroke on the other layer alone; past a crop none)
        let whole = if by == By::Now { all } else { usize::from(!cropped) };
        Some(Artwork { dir, folder, plugins, gpu, vector, items, pixels, written, made, whole })
    }

    /// The copy of it in `folder` opened, its history held back until told.
    fn opened(&self, folder: &Path) -> (Arc<CanvasSession>, Arc<HistoryReading>, Sender<()>) {
        let (go, held) = std::sync::mpsc::channel();
        READ_HELD.with(|h| *h.borrow_mut() = Some(held));
        let s = CanvasSession::open(text(folder)).unwrap();
        s.use_plugins(Arc::clone(&self.plugins));
        let reading = s.shared.lock().history_reading.clone().expect("its history being read");
        (s, reading, go)
    }

    /// `s` has the vector layer as it was saved.
    fn has_all(&self, s: &CanvasSession, when: &str) {
        assert_eq!(vector_items(s, self.vector), self.items, "{when}: the layer's items");
        assert!(layer_rgba(s, self.vector) == self.pixels, "{when}: the layer's pixels");
    }

    /// `s` offers the steps it is to, no more and no fewer, and each undone and redone shows what it
    /// did in the session that made it.
    fn gives_all_back(&self, s: &CanvasSession, when: &str) {
        let undone = &self.made[..=self.whole];
        let expected: Vec<&Look> = undone.iter().chain(undone[..self.whole].iter().rev()).collect();
        let shown = trail(s);
        assert_eq!(shown.len() / 2, self.whole, "{when}: steps offered");
        assert_eq!(shown.len(), expected.len(), "{when}: steps redone");
        for (n, (shown, made)) in shown.iter().zip(expected).enumerate() {
            assert!(shown == made, "{when}: after {n} steps it differs from the session that made it");
        }
        self.has_all(s, when);
    }

    /// The copy of it in `folder`, saved since, opened once more has it all.
    fn opens_again(&self, folder: &Path, when: &str) {
        // (one saved with no step to keep names no history)
        let s = CanvasSession::open(text(folder)).unwrap();
        s.use_plugins(Arc::clone(&self.plugins));
        assert!(self.whole == 0 || s.shared.lock().history_reading.is_some(), "{when}: its history named");
        show(&s, &self.gpu, SIDE);
        self.has_all(&s, when);
        self.gives_all_back(&s, when);
        s.release_canvas();
    }

    /// `s` saved into `folder` leaves the vector layer's file as it was.
    fn keeps_its_file(&self, s: &CanvasSession, folder: &Path, when: &str) {
        s.save(text(folder)).unwrap();
        assert!(data(folder, self.vector) == self.written, "{when}: the layer's file");
    }
}

fn data(folder: &Path, layer: u64) -> Vec<u8> {
    std::fs::read(folder.join("layers").join(format!("{layer}.layerdata"))).unwrap()
}

/// `act` begun on a thread of its own while the history is held back, and the history let come once
/// it is under way; `waits`: it can't be done without the history.
fn meanwhile<T: Send>(reading: &HistoryReading, go: &Sender<()>, waits: bool, act: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|scope| {
        let acting = scope.spawn(act);
        std::thread::sleep(Duration::from_millis(150));
        assert!(!reading.is_read(), "the history came before the test let it");
        assert!(!waits || !acting.is_finished(), "done without the history");
        go.send(()).unwrap();
        acting.join().unwrap()
    })
}

/// The history comes before there is a canvas, during a save, an autosave, an export or an undo:
/// each has the artwork whole, every step is offered after and gives back what it did, the vector
/// layer's items too, and the layer keeps its file; of one a version before wrote, only the stroke on
/// the other layer. Must fail with the history put as read (`put_whole` without `keep_whole`).
#[test]
fn a_history_that_comes_late_during_a_save_an_export_or_an_undo_gives_all_back() {
    type Act = fn(&CanvasSession, &Path, &Gpu);
    let acts: [(&str, bool, Act); 4] = [
        ("save", true, |s, to, _| s.save(text(to)).unwrap()),
        ("autosave", true, |s, to, _| assert!(s.save_if_idle(text(to)).unwrap())),
        ("export", true, |s, to, gpu| {
            // (one exports what has its canvas)
            show(s, gpu, SIDE);
            s.export_png(text(&to.with_extension("png"))).unwrap();
            s.export_package(text(&to.with_extension("package")), 1, None).unwrap();
        }),
        ("undo", false, |s, _, _| assert!(s.undo().is_none(), "nothing to undo yet")),
    ];
    for by in [By::Now, By::Before] {
        let Some(a) = Artwork::saved(&format!("undo-late-{by:?}"), false, by) else { return };
        assert!(undo_files(&a.folder).len() >= 5, "every step kept");
        for (name, waits, act) in acts {
            let folder = copied(&a.folder, name);
            let (s, reading, go) = a.opened(&folder);
            meanwhile(&reading, &go, waits, || act(&s, &folder, &a.gpu));
            let when = format!("{by:?}, {name}");
            assert!(data(&folder, a.vector) == a.written, "{when}: the layer's file");
            if name.ends_with("save") {
                assert_eq!(undo_files(&folder).len(), a.whole, "{when}: steps kept");
                // (as that save left it)
                a.opens_again(&copied(&folder, &format!("{name}-left")), &when);
            }
            show(&s, &a.gpu, SIDE);
            a.has_all(&s, &when);
            a.gives_all_back(&s, &when);
            a.keeps_its_file(&s, &folder, &when);
            s.release_canvas();
            a.opens_again(&folder, &when);
        }
        if by == By::Before {
            // the fault, the history late: nothing held back, one Undo of the choice empties the layer
            let folder = copied(&a.folder, "bare");
            OFF.set(Some(Off::NothingHeld));
            let (s, _, go) = a.opened(&folder);
            go.send(()).unwrap();
            show(&s, &a.gpu, SIDE);
            assert!(s.undo().is_some() && s.undo().is_some());
            assert!(vector_items(&s, a.vector).is_empty(), "the fault: the layer's items gone");
            s.save(text(&folder)).unwrap();
            OFF.set(None);
            assert!(data(&folder, a.vector).is_empty(), "the fault: an empty file over them");
            s.release_canvas();
        }
        assert_eq!(a.gpu.errors(), 0, "GPU validation errors");
        let _ = std::fs::remove_dir_all(&a.dir);
    }
}

/// The canvas made ahead is ready before the history: it waits for it, a save meanwhile too, and
/// has every step whole. Then all of them undone and redone, and the canvas cropped and that undone,
/// with saves running beside: the layer keeps its items and its file. Must fail with the history put
/// as read, and with the changes to the layer's items its steps make not taken in with it
/// (`take_layer_steps`).
#[test]
fn a_canvas_ready_before_its_history_gets_every_step_whole_with_saves_beside() {
    for by in [By::Now, By::Before] {
        let Some(a) = Artwork::saved(&format!("undo-late-canvas-{by:?}"), false, by) else { return };
        let folder = copied(&a.folder, "ahead");
        let (s, reading, go) = a.opened(&folder);
        Shared::begin_canvas(&s.shared, Some(a.gpu.clone()));
        meanwhile(&reading, &go, true, || {
            s.save(text(&folder)).unwrap();
            s.shared.canvas_for_window().unwrap();
        });
        assert!(s.shared.lock().canvas.is_some());
        assert!(data(&folder, a.vector) == a.written);
        show(&s, &a.gpu, SIDE);
        a.has_all(&s, "opened");
        let beside = |act: &dyn Fn()| {
            std::thread::scope(|scope| {
                let saving = scope.spawn(|| (0..6).for_each(|_| s.save(text(&folder)).unwrap()));
                act();
                saving.join().unwrap();
            });
        };
        beside(&|| (0..3).for_each(|_| a.gives_all_back(&s, "with saves beside")));
        a.keeps_its_file(&s, &folder, "undone and redone");
        a.opens_again(&copied(&folder, "beside"), "undone and redone");
        beside(&|| {
            assert!(s.crop_canvas(0.0, 40.0, 120.0, 60.0, 0.0, false, 0, 0));
            assert!(s.undo().is_some(), "the crop undone");
        });
        a.has_all(&s, "the crop undone");
        a.keeps_its_file(&s, &folder, "the crop undone");
        assert_eq!(undo_all(&s), a.whole, "steps offered past the crop");
        (0..a.whole).for_each(|_| assert!(s.redo().is_some()));
        a.has_all(&s, "all undone and redone");
        a.keeps_its_file(&s, &folder, "all undone and redone");
        assert_eq!(a.gpu.errors(), 0, "GPU validation errors");
        s.release_canvas();
        let _ = std::fs::remove_dir_all(&a.dir);
    }
}

/// An artwork saved cropped, the canvas across the crop with the vector layer: its history late, a
/// save meanwhile, the crop is undone and all before it, each step giving back what it did; one a
/// version before wrote isn't offered. Must fail with the history put as read. With nothing held
/// back of the older one, undoing the crop empties the layer.
#[test]
fn a_crop_in_a_history_that_comes_late_gives_all_back() {
    for by in [By::Now, By::Before] {
        let Some(a) = Artwork::saved(&format!("undo-late-crop-{by:?}"), true, by) else { return };
        let (folder, bare) = (copied(&a.folder, "now"), copied(&a.folder, "bare"));
        let (s, reading, go) = a.opened(&folder);
        meanwhile(&reading, &go, true, || s.save(text(&folder)).unwrap());
        a.opens_again(&copied(&folder, "left"), "as the save left it");
        show(&s, &a.gpu, SIDE);
        a.has_all(&s, "opened");
        a.gives_all_back(&s, "opened");
        a.keeps_its_file(&s, &folder, "undone and redone");
        s.release_canvas();
        a.opens_again(&folder, "opened again");
        if by == By::Before {
            OFF.set(Some(Off::NothingHeld));
            let (s, _, go) = a.opened(&bare);
            go.send(()).unwrap();
            show(&s, &a.gpu, SIDE);
            assert!(s.undo().is_some(), "the crop offered");
            OFF.set(None);
            assert!(vector_items(&s, a.vector).is_empty(), "the fault: the layer's items gone");
            s.release_canvas();
        }
        let _ = std::fs::remove_dir_all(&a.dir);
    }
}

/// The window gone while the artwork opens and its history is late, a save beside: with the canvas
/// made ahead, its thread is through at once; making the canvas itself, it is waited for 0.5 s and
/// ends by itself (see `window_thread.rs`). Nothing is drawn into it after. The next window has the
/// one canvas made, with every step whole. Must fail with [`Shared::canvas_for_window`] waiting on
/// though told to stop.
#[test]
fn a_window_gone_before_its_history_came_is_let_go_and_the_next_one_has_it_all() {
    let Some(a) = Artwork::saved("undo-late-window", false, By::Now) else { return };
    let wait = Duration::from_secs(20);
    for ahead in [true, false] {
        let folder = copied(&a.folder, if ahead { "ahead" } else { "own" });
        let (s, reading, go) = a.opened(&folder);
        if ahead {
            Shared::begin_canvas(&s.shared, Some(a.gpu.clone()));
        } else {
            s.shared.lock().gpu = Some(a.gpu.clone());
        }
        // a window's thread as `render.rs` has it: the canvas, then frames unless the window is gone
        let (said, says) = std::sync::mpsc::channel::<(&str, bool)>();
        let window = |name: &'static str| {
            let said = said.clone();
            s.shared.begin_window_thread(move |shared| {
                shared.canvas_for_window().unwrap();
                let mut st = shared.lock();
                let _ = said.send((name, !st.stop && st.canvas.is_some()));
                while !st.stop {
                    shared.wake.wait(&mut st);
                }
            })
        };
        window("first").unwrap();
        std::thread::scope(|scope| {
            let saving = scope.spawn(|| s.save(text(&folder)).unwrap());
            std::thread::sleep(Duration::from_millis(200));
            let began = std::time::Instant::now();
            s.detach_window();
            let took = began.elapsed();
            println!("ahead {ahead}: the window let go in {} ms, its history not there", took.as_millis());
            assert!(!reading.is_read(), "the history came before the test let it");
            assert!(took < Duration::from_secs(2), "the window's going waited {took:?}");
            if ahead {
                assert_eq!(says.try_recv(), Ok(("first", false)), "through at once, nothing drawn");
            } else {
                assert!(says.try_recv().is_err(), "still at work, left to end by itself");
            }
            window("second").unwrap();
            go.send(()).unwrap();
            saving.join().unwrap();
        });
        if !ahead {
            assert_eq!(says.recv_timeout(wait), Ok(("first", false)), "nothing drawn into the window gone");
        }
        assert_eq!(says.recv_timeout(wait), Ok(("second", true)), "the next window has the canvas");
        assert_eq!(s.shared.lock().canvas_ahead.begun, 1, "one canvas made");
        s.detach_window();
        assert!(!s.shared.lock().stop, "nothing left stopped");
        show(&s, &a.gpu, SIDE);
        a.gives_all_back(&s, "the next window");
        a.keeps_its_file(&s, &folder, "the next window");
        s.release_canvas();
        a.opens_again(&folder, "the next window");
    }
    let _ = std::fs::remove_dir_all(&a.dir);
}

/// An artwork left while it opens, its history late: the interface's thread asks its window to stop
/// and goes on, the canvas is let go off it, and neither the canvas nor the history is taken in as
/// they come after. The folder keeps it all.
#[test]
fn an_artwork_left_before_its_history_came_takes_nothing_in_after() {
    let Some(a) = Artwork::saved("undo-late-left", false, By::Now) else { return };
    let (s, reading, go) = a.opened(&a.folder);
    Shared::begin_canvas(&s.shared, Some(a.gpu.clone()));
    s.shared.begin_window_thread(|shared| shared.canvas_for_window().unwrap()).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    s.stop_window();
    s.release_canvas();
    assert!(!reading.is_read(), "left without waiting for the history");
    go.send(()).unwrap();
    let until = std::time::Instant::now() + Duration::from_secs(20);
    while s.shared.lock().canvas_ahead.making && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(5));
    }
    {
        let st = s.shared.lock();
        assert!(!st.canvas_ahead.making && st.canvas.is_none() && st.opening.is_none(), "nothing taken in");
    }
    assert!(data(&a.folder, a.vector) == a.written);
    a.opens_again(&a.folder, "left as it opened");
    let _ = std::fs::remove_dir_all(&a.dir);
}

/// An artwork with 200 strokes on a vector layer opens as quickly with every step kept, each naming
/// what it gives back, as with the few the version before kept: its opening doesn't wait for them,
/// and its canvas is made about as soon (at most three times as long and 400 ms: the bound is loose, for a busy PC,
/// the times are printed, the least of three rounds).
#[test]
fn a_long_history_on_a_vector_layer_does_not_hold_up_its_artwork_s_opening() {
    let side = 1500;
    let Some((s, plugins, dir)) = vector_session(side, "undo-late-long") else { return };
    let gpu = s.shared.lock().gpu.clone().unwrap();
    let vector = s.add_plugin_layer(VECTOR_KIND.to_owned());
    s.select_layer(vector);
    for n in 0..200u32 {
        stroke_across(&s, 20.0 + n as f32 * 7.0, 50.0, 1450.0);
    }
    let (all, few) = (Path::new(&dir).join("all"), Path::new(&dir).join("few"));
    s.save(text(&all)).unwrap();
    saved_without(&s, &few, Off::StepLists);
    let mut took = Vec::new();
    for folder in [&all, &few] {
        let mut least = [f64::MAX; 3];
        for _ in 0..3 {
            let began = std::time::Instant::now();
            let ms = || began.elapsed().as_secs_f64() * 1000.0;
            let s = CanvasSession::open(text(folder)).unwrap();
            let opened = ms();
            s.use_plugins(Arc::clone(&plugins));
            let reading = s.shared.lock().history_reading.clone().unwrap();
            reading.steps();
            let read = ms();
            show(&s, &gpu, side);
            for (least, this) in least.iter_mut().zip([opened, read, ms()]) {
                *least = least.min(this);
            }
            s.release_canvas();
            drop(s);
            let _ = gpu.wait();
        }
        println!(
            "{} steps kept in {} KB: opened in {:.0} ms, its history there after {:.0} ms, its canvas after {:.0} ms",
            undo_files(folder).len(),
            history_bytes(folder) >> 10,
            least[0],
            least[1],
            least[2]
        );
        took.push(least);
    }
    assert!(undo_files(&all).len() > undo_files(&few).len());
    let (all, few) = (took[0], took[1]);
    assert!(all[2] <= few[2] * 3.0 + 400.0, "its canvas after {:.0} ms, {:.0} ms with few steps", all[2], few[2]);
    let _ = std::fs::remove_dir_all(&dir);
}
