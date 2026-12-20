//! What the undo history saved with an artwork takes on the storage, and what saving it costs (Discord,
//! 12-19: a 35-minute sketch took 24.81 MB, a finished drawing from before the history was kept 10.96):
//! the folder file by file, the bytes each save writes, the time it takes and how long it holds the
//! canvas, on strokes as people draw them with the stock brushes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use procraft_engine::view::View;
use procraft_gpu::Gpu;

use crate::tests::sample;
use crate::{CanvasSession, PenSample, PointerKind, ToolKind};

/// A large tablet's screen, the size a new canvas takes there by default.
const WIDTH: u32 = 2732;
const HEIGHT: u32 = 2048;

/// The stock brushes are drawn with, by set and name.
pub(crate) const PENCIL: (&str, &str) = ("Sketching", "6B Pencil");
pub(crate) const LINE: (&str, &str) = ("Sketching", "HB Pencil");
pub(crate) const INK: (&str, &str) = ("Inking", "Studio Pen");
pub(crate) const AIRBRUSH: (&str, &str) = ("Airbrushing", "Soft Airbrush");
pub(crate) const PAINT: (&str, &str) = ("Painting", "Round Brush");

pub(crate) fn gpu() -> Option<Gpu> {
    Gpu::headless().inspect_err(|e| eprintln!("skipped: {e}")).ok()
}

pub(crate) fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("procraft-history-size-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

pub(crate) fn text(dir: &Path) -> String {
    dir.to_string_lossy().into_owned()
}

/// `s` shown in a window as large as its canvas on `gpu`, so a sample's place is a canvas pixel.
pub(crate) fn show(s: &CanvasSession, gpu: &Gpu) {
    let mut st = s.shared.lock();
    let size = (st.doc.width(), st.doc.height());
    st.window_size = size;
    st.view = Some(View::fit(size, size));
    st.gpu = Some(gpu.clone());
    drop(st);
    s.shared.make_canvas();
}

pub(crate) fn new_canvas(gpu: &Gpu, width: u32, height: u32) -> Arc<CanvasSession> {
    let s = CanvasSession::new(width, height);
    show(&s, gpu);
    s
}

pub(crate) fn opened(dir: &Path, gpu: &Gpu) -> Arc<CanvasSession> {
    let s = CanvasSession::open(text(dir)).unwrap();
    show(&s, gpu);
    s
}

/// The brush in use is the stock one `named`, `diameter` canvas pixels across.
pub(crate) fn pick(s: &CanvasSession, named: (&str, &str), diameter: f32) {
    let (set, index) = {
        let st = s.shared.lock();
        let (i, l) = st.library.iter().enumerate().find(|(_, l)| l.name == named.0).unwrap();
        (i as u32, l.brushes.iter().position(|b| b.name == named.1).unwrap() as u32)
    };
    assert!(s.select_brush(set, index));
    crate::big_pictures::wait_for_big_pictures(Duration::from_secs(60));
    let b = {
        let mut st = s.shared.lock();
        st.load_brush_pictures();
        st.brush(ToolKind::Paint).clone()
    };
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        if b.diameter(mid) < diameter { lo = mid } else { hi = mid }
    }
    s.set_brush_size(hi);
}

/// What is queued laid on the canvas, as a frame would.
pub(crate) fn laid(s: &CanvasSession) {
    let mut guard = s.shared.lock();
    let st = &mut *guard;
    let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
    canvas.render(gpu, &mut st.doc, None);
}

/// Numbers that look random and are the same each run.
pub(crate) struct Dice(pub(crate) u32);

impl Dice {
    pub(crate) fn roll(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / (1 << 24) as f32
    }

    pub(crate) fn within(&mut self, from: f32, to: f32) -> f32 {
        from + (to - from) * self.roll()
    }
}

/// A stroke from `x, y`, `length` pixels long, setting off at `angle` and turning by `bend` in all,
/// light where it starts and ends.
pub(crate) fn stroke(s: &CanvasSession, [x, y]: [f32; 2], length: f32, angle: f32, bend: f32, press: f32) {
    let n = (length / 9.0).max(4.0) as usize;
    let (mut px, mut py) = (x, y);
    let at = |i: usize, x: f32, y: f32| {
        let t = i as f32 / n as f32;
        PenSample { pressure: press * (0.25 + 0.75 * (t * std::f32::consts::PI).sin()), ..sample(x, y, i as f64 * 4.0) }
    };
    s.stroke_begin(PointerKind::Stylus, vec![at(0, px, py)]);
    let mut points = Vec::with_capacity(n);
    for i in 1..=n {
        let a = angle + bend * i as f32 / n as f32;
        px += a.cos() * length / n as f32;
        py += a.sin() * length / n as f32;
        points.push(at(i, px, py));
    }
    s.stroke_add(points);
    s.stroke_end(vec![]);
    laid(s);
}

/// Stroke `k` of a sketch: short bent lines gathered about a place that moves over the canvas, a
/// pencil's first, finer lines on a layer of their own after a third, now and then shading, a rub
/// with the eraser, or the last line taken back and drawn again.
pub(crate) fn sketch_stroke(s: &CanvasSession, k: usize, dice: &mut Dice) {
    if k == 0 {
        s.set_color(0.35, 0.35, 0.4);
        pick(s, PENCIL, 12.0);
    } else if k == 300 {
        s.add_layer();
        s.set_color(0.05, 0.05, 0.08);
        pick(s, LINE, 7.0);
    } else if k == 700 {
        s.add_layer();
        pick(s, INK, 8.0);
    }
    let t = k as f32 / 60.0;
    let centre = [
        WIDTH as f32 * (0.5 + 0.22 * (t * 1.7).sin()) + dice.within(-260.0, 260.0),
        HEIGHT as f32 * (0.5 + 0.28 * (t * 1.1).cos()) + dice.within(-220.0, 220.0),
    ];
    let shading = k % 23 == 11;
    let erasing = k % 29 == 17;
    if erasing {
        s.set_tool(ToolKind::Erase);
        s.set_brush_size(0.25);
    }
    let length = if shading { 900.0 } else { 70.0 + 520.0 * dice.roll().powi(2) };
    let (angle, bend) = (dice.within(0.0, std::f32::consts::TAU), dice.within(-2.2, 2.2));
    let press = dice.within(0.45, 1.0);
    stroke(s, centre, length, angle, if shading { bend * 4.0 } else { bend }, press);
    if erasing {
        s.set_tool(ToolKind::Paint);
    }
    if k % 13 == 7 {
        assert!(s.undo().is_some());
        stroke(s, centre, length, angle + 0.1, bend, press);
    }
}

/// Stroke `k` of a painting: long soft sweeps over much of the canvas on three layers, broad paint
/// between them.
fn paint_stroke(s: &CanvasSession, k: usize, dice: &mut Dice) {
    if k.is_multiple_of(40) {
        if k > 0 {
            s.add_layer();
        }
        pick(s, AIRBRUSH, 620.0);
    } else if k % 40 == 20 {
        pick(s, PAINT, 190.0);
    }
    s.set_color(dice.roll(), dice.roll(), dice.roll());
    let from = [WIDTH as f32 * dice.within(0.1, 0.9), HEIGHT as f32 * dice.within(0.1, 0.9)];
    let (angle, bend) = (dice.within(0.0, std::f32::consts::TAU), dice.within(-1.5, 1.5));
    stroke(s, from, dice.within(500.0, 1700.0), angle, bend, dice.within(0.5, 1.0));
}

/// Every file under `dir`, by its path there: its size and when it was written.
fn files(dir: &Path) -> HashMap<String, (u64, SystemTime)> {
    fn walk(root: &Path, at: &Path, out: &mut HashMap<String, (u64, SystemTime)>) {
        for entry in std::fs::read_dir(at).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let m = entry.metadata().unwrap();
                let name = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                out.insert(name, (m.len(), m.modified().unwrap()));
            }
        }
    }
    let mut out = HashMap::new();
    walk(dir, dir, &mut out);
    out
}

/// Whether the file at `name` in an artwork's folder is of its undo history.
fn of_history(name: &str) -> bool {
    name.contains("history")
}

/// What a folder holds: all of it, and the history's part.
pub(crate) fn held(dir: &Path) -> (u64, u64) {
    let files = files(dir);
    let sum = |pick: &dyn Fn(&str) -> bool| files.iter().filter(|(n, _)| pick(n)).map(|(_, f)| f.0).sum::<u64>();
    (sum(&|_| true), sum(&of_history))
}

/// What saving came to: the bytes written (all, and the history's), and the times.
#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Cost {
    pub(crate) saves: u32,
    bytes: u64,
    pub(crate) history: u64,
    all: Duration,
    held: Duration,
    held_most: Duration,
    history_held: Duration,
    pub(crate) history_held_most: Duration,
}

impl Cost {
    pub(crate) fn add(&mut self, other: Cost) {
        self.saves += other.saves;
        self.bytes += other.bytes;
        self.history += other.history;
        self.all += other.all;
        self.held += other.held;
        self.held_most = self.held_most.max(other.held_most);
        self.history_held += other.history_held;
        self.history_held_most = self.history_held_most.max(other.history_held_most);
    }

    pub(crate) fn told(&self, what: &str) {
        let n = f64::from(self.saves.max(1));
        let ms = |d: Duration| d.as_secs_f64() * 1e3;
        println!(
            "{what}: {} saves; a save writes {:.1} KB ({:.1} KB of history) in {:.1} ms, holding the canvas {:.2} ms \
             (at most {:.2}), {:.2} ms of it for the history (at most {:.2}); in all {:.1} MB written, {:.1} MB of \
             history",
            self.saves,
            self.bytes as f64 / n / 1024.0,
            self.history as f64 / n / 1024.0,
            ms(self.all) / n,
            ms(self.held) / n,
            ms(self.held_most),
            ms(self.history_held) / n,
            ms(self.history_held_most),
            self.bytes as f64 / 1048576.0,
            self.history as f64 / 1048576.0,
        );
    }
}

/// The artwork autosaved into `dir`, and what that came to.
pub(crate) fn autosave(s: &CanvasSession, dir: &Path) -> Cost {
    let before = files(dir);
    crate::project::tests_took::start();
    assert!(s.save_if_idle(text(dir)).unwrap());
    let (took, history_held) = crate::project::tests_took::took();
    let wrote = files(dir).into_iter().filter(|(name, f)| before.get(name) != Some(f));
    let (mut bytes, mut history) = (0, 0);
    for (name, (size, _)) in wrote {
        bytes += size;
        history += if of_history(&name) { size } else { 0 };
    }
    let held = took.map_or(Duration::ZERO, |t| t.held);
    Cost {
        saves: 1,
        bytes,
        history,
        all: took.map_or(Duration::ZERO, |t| t.all),
        held,
        held_most: held,
        history_held,
        history_held_most: history_held,
    }
}

/// The folder, file by file, the largest first, and the history's share.
pub(crate) fn told(what: &str, dir: &Path) {
    let files = files(dir);
    let (all, history) = held(dir);
    println!(
        "{what}: the folder {:.2} MB in {} files, its history {:.2} MB ({:.0} %)",
        all as f64 / 1048576.0,
        files.len(),
        history as f64 / 1048576.0,
        history as f64 * 100.0 / all.max(1) as f64
    );
    let mut rows: Vec<_> = files.iter().map(|(n, f)| (f.0, n)).collect();
    rows.sort_by(|a, b| b.cmp(a));
    for (size, name) in rows.iter().take(12) {
        println!("  {size:>11}  {name}");
    }
}

/// `cargo test -p procraft-core --lib the_undo_history_s_size -- --ignored --nocapture`
#[test]
#[ignore]
fn the_undo_history_s_size() {
    let Some(gpu) = gpu() else { return };
    let only = std::env::var("HISTORY_CASE").unwrap_or_default();
    if only.is_empty() || only == "sketch" {
        let dir = folder("sketch");
        let s = new_canvas(&gpu, WIDTH, HEIGHT);
        let mut dice = Dice(7);
        let mut session = Cost::default();
        for k in 0..900 {
            sketch_stroke(&s, k, &mut dice);
            if k % 2 == 1 {
                session.add(autosave(&s, &dir));
            }
        }
        session.told("sketch, 900 strokes saved every other one");
        sketch_stroke(&s, 901, &mut dice);
        autosave(&s, &dir).told("sketch, one more stroke");
        told("sketch", &dir);
        drop(s);
        let t = std::time::Instant::now();
        let s = opened(&dir, &gpu);
        println!("sketch opened in {:.0} ms", t.elapsed().as_secs_f64() * 1e3);
        for k in 902..912 {
            sketch_stroke(&s, k, &mut dice);
            autosave(&s, &dir).told("sketch opened again, a stroke more");
        }
        told("sketch opened again and saved", &dir);
        drop(s);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    if only.is_empty() || only == "painting" {
        let dir = folder("painting");
        let s = new_canvas(&gpu, WIDTH, HEIGHT);
        let mut dice = Dice(11);
        let mut session = Cost::default();
        for k in 0..120 {
            paint_stroke(&s, k, &mut dice);
            if k % 5 == 4 {
                session.add(autosave(&s, &dir));
            }
        }
        session.told("painting, 120 strokes saved every fifth");
        paint_stroke(&s, 121, &mut dice);
        autosave(&s, &dir).told("painting, one more stroke");
        told("painting", &dir);
        // whole-layer steps
        let mut whole = Cost::default();
        let mut step = |what: &str| {
            laid(&s);
            let cost = autosave(&s, &dir);
            cost.told(what);
            whole.add(cost);
        };
        assert!(s.adjust_begin());
        s.adjust_swipe(crate::adjust::SwipeAdjustment::GaussianBlur, 0.3);
        s.adjust_end(true);
        step("the layer blurred");
        use crate::transform::TransformHandle;
        assert!(s.transform_begin().is_some());
        s.transform_grab(TransformHandle::Move, 1300.0, 1000.0);
        s.transform_drag(1430.0, 1090.0);
        s.transform_release();
        s.transform_end(true);
        step("the layer moved");
        assert!(s.adjust_begin());
        s.adjust_hsb(0.6, 0.4, 0.55);
        s.adjust_end(true);
        step("the layer's hue turned");
        let current = s.shared.lock().doc.current().0;
        let copy = s.duplicate_layer(current).unwrap();
        step("the layer duplicated");
        assert!(s.merge_down(copy));
        step("merged down");
        let current = s.shared.lock().doc.current().0;
        assert!(s.delete_layer(current));
        step("deleted");
        assert!(s.undo().is_some());
        step("undone");
        whole.told("whole-layer steps");
        told("painting and whole-layer steps", &dir);
        drop(s);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
