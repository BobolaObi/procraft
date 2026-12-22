//! The undo history kept with an artwork offers a step only if it gives back all it changed. A
//! step's document is written without what the artwork keeps in files of its own (a plugin's
//! layer's items, paint kept off the canvas): one undone as it was read back left the layer without
//! its items, and the save after it wrote that. So a step's file names what it gives back of those,
//! and every step comes back as it was made (the last tests). The first two save as the versions
//! before did (with what holds such steps back turned off), open that as it is opened now, and then
//! show the fault with the same turned off.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use procraft_engine::document::LayerId;
use procraft_engine::view::View;
use procraft_gpu::Gpu;

use super::{VECTOR_KIND, layer_rgba, stroke_across, vector_items, vector_session};
use crate::project::history_file::tests_only::{OFF, Off, undo_files};
use crate::{CanvasSession, Plugins, TransformHandle};

/// `s` shown in a window as large as its canvas, `side` square.
pub(super) fn show(s: &CanvasSession, gpu: &Gpu, side: u32) {
    let mut st = s.shared.lock();
    st.window_size = (side, side);
    st.view = Some(View::fit((side, side), (side, side)));
    st.gpu = Some(gpu.clone());
    st.ensure_canvas();
}

/// The artwork in `folder` opened and shown, with `plugins` if it uses any.
fn opened(folder: &Path, plugins: Option<&Arc<Plugins>>, gpu: &Gpu, side: u32) -> Arc<CanvasSession> {
    let s = CanvasSession::open(text(folder)).unwrap();
    if let Some(plugins) = plugins {
        s.use_plugins(Arc::clone(plugins));
    }
    show(&s, gpu, side);
    s
}

pub(super) fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// A copy of the artwork in `from`, beside it.
pub(super) fn copied(from: &Path, name: &str) -> PathBuf {
    fn walk(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap().flatten() {
            let to = to.join(entry.file_name());
            if entry.path().is_dir() {
                walk(&entry.path(), &to);
            } else {
                std::fs::copy(entry.path(), to).unwrap();
            }
        }
    }
    let to = from.with_file_name(name);
    walk(from, &to);
    to
}

/// `s` saved into `folder` with `off` turned off.
pub(super) fn saved_without(s: &CanvasSession, folder: &Path, off: Off) {
    OFF.set(Some(off));
    let saved = s.save(text(folder));
    OFF.set(None);
    saved.unwrap();
}

/// How many steps `s` undoes, all there are.
pub(super) fn undo_all(s: &CanvasSession) -> usize {
    std::iter::from_fn(|| s.undo()).count()
}

/// An artwork with strokes on a vector layer, another layer chosen after them (a step whose document
/// holds the vector layer) and a stroke on that: opened again, the stroke is undone and no step
/// beyond it is offered, whichever version wrote the history; the layer keeps its items, and its
/// file after a save. A save keeps no more. With that turned off the items stay too, held against
/// the step read back without them; with that off as well, one Undo of the choice empties the layer
/// of its items and the save writes an empty file over them, as it did.
#[test]
fn a_step_that_cannot_give_a_plugin_layer_its_items_back_is_neither_kept_nor_opened() {
    let Some((s, plugins, dir)) = vector_session(120, "undo-whole") else { return };
    let gpu = s.shared.lock().gpu.clone().unwrap();
    let plain = s.layers().iter().map(|l| l.id).next().unwrap();
    let vector = s.add_plugin_layer(VECTOR_KIND.to_owned());
    s.select_layer(vector);
    stroke_across(&s, 60.0, 10.0, 110.0);
    stroke_across(&s, 80.0, 10.0, 110.0);
    assert!(s.select_layer(plain));
    stroke_across(&s, 30.0, 10.0, 110.0);
    let (pixels, items) = (layer_rgba(&s, vector), vector_items(&s, vector));
    assert_eq!(items.len(), 2);
    let data = |folder: &Path| std::fs::read(folder.join("layers").join(format!("{vector}.layerdata"))).unwrap();
    let open = |folder: &Path| opened(folder, Some(&plugins), &gpu, 120);

    // as every version before wrote it: all the steps
    let folder = Path::new(&dir).join("artwork");
    saved_without(&s, &folder, Off::OnlyWholeSteps);
    let all = undo_files(&folder).len();
    assert!(all >= 5, "{all} steps kept the old way");
    let written = data(&folder);
    assert!(written.starts_with(b"PCVL"));
    let (now, held, bare) = (copied(&folder, "now"), copied(&folder, "held"), copied(&folder, "bare"));

    // opened now: the stroke on the other layer, and nothing beyond the choice
    let o = open(&now);
    assert_eq!(undo_all(&o), 1, "steps offered");
    assert_eq!(vector_items(&o, vector), items);
    assert!(layer_rgba(&o, vector) == pixels);
    o.save(text(&now)).unwrap();
    assert!(data(&now) == written);
    // and gone on from: the layer takes strokes, undone with their items
    drop(o);
    let o = open(&now);
    assert!(o.select_layer(vector));
    stroke_across(&o, 100.0, 10.0, 110.0);
    assert_eq!(vector_items(&o, vector).len(), 3);
    o.undo().unwrap();
    assert_eq!(vector_items(&o, vector), items);
    drop(o);

    // a save by the version before this one kept no more than that
    stroke_across(&s, 40.0, 10.0, 110.0);
    saved_without(&s, &folder, Off::StepLists);
    assert_eq!(undo_files(&folder).len(), 2, "steps kept");
    let o = open(&folder);
    assert_eq!(undo_all(&o), 2);
    assert_eq!(vector_items(&o, vector), items);
    drop(o);

    // such steps opened after all: the choice undone, the layer keeps its items, and its file
    OFF.set(Some(Off::OnlyWholeSteps));
    let o = open(&held);
    assert!(o.undo().is_some() && o.undo().is_some());
    assert_eq!(vector_items(&o, vector), items, "held against the step read back");
    o.save(text(&held)).unwrap();
    assert!(data(&held) == written);
    // (and a stroke on the vector layer undone takes its pixels, not its item)
    assert!(o.undo().is_some());
    assert!(layer_rgba(&o, vector) != pixels);
    assert_eq!(vector_items(&o, vector), items);
    drop(o);

    // nothing held: the fault
    OFF.set(Some(Off::NothingHeld));
    let o = open(&bare);
    assert!(o.undo().is_some() && o.undo().is_some());
    assert!(vector_items(&o, vector).is_empty(), "the fault: the layer's items gone");
    o.save(text(&bare)).unwrap();
    OFF.set(None);
    assert!(data(&bare).is_empty(), "the fault: an empty file over them");
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
    drop(o);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Paint a transform moved off the canvas is kept with its layer (the setting on), and a layer is
/// added after it (a step whose document holds that paint): opened again, no step is offered and the
/// paint is still kept, whichever version wrote the history, and a save keeps none. With that
/// turned off, one Undo drops the paint kept off the canvas, as it did.
#[test]
fn a_step_that_would_drop_paint_kept_off_the_canvas_is_neither_kept_nor_opened() {
    let Ok(gpu) = Gpu::headless().inspect_err(|e| eprintln!("skipped: {e}")) else { return };
    let side = 64;
    let s = CanvasSession::new(side, side);
    show(&s, &gpu, side);
    let layer: LayerId = {
        let mut st = s.shared.lock();
        let id = st.doc.current();
        st.canvas.as_mut().unwrap().put_layer_region(id, 18, 18, 8, 8, [220, 60, 10, 255].repeat(64));
        id
    };
    s.set_keep_off_canvas_paint(true);
    s.transform_begin().unwrap();
    s.transform_grab(TransformHandle::Move, 22.0, 22.0);
    s.transform_drag(63.0, 22.0).unwrap();
    s.transform_release().unwrap();
    s.transform_end(true);
    let kept = |s: &CanvasSession| s.shared.lock().doc.layer(layer).unwrap().outside.is_some();
    assert!(kept(&s), "paint kept off the canvas");
    s.add_layer();
    let dir = std::env::temp_dir().join(format!("procraft-undo-whole-outside-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let folder = dir.join("artwork");

    // as every version before wrote it
    saved_without(&s, &folder, Off::OnlyWholeSteps);
    assert!(undo_files(&folder).len() >= 2);
    let (now, bare) = (copied(&folder, "now"), copied(&folder, "bare"));
    let open = |folder: &Path| {
        let o = opened(folder, None, &gpu, side);
        o.set_keep_off_canvas_paint(true);
        o
    };

    // opened now: no step offered, the paint still kept, and after a save
    let o = open(&now);
    assert_eq!(undo_all(&o), 0, "steps offered");
    assert!(kept(&o));
    o.save(text(&now)).unwrap();
    drop(o);
    assert!(kept(&open(&now)));

    // a save by the version before this one kept none of them
    saved_without(&s, &folder, Off::StepLists);
    assert_eq!(undo_files(&folder).len(), 0, "steps kept");
    assert!(kept(&open(&folder)));

    // turned off: the fault
    OFF.set(Some(Off::OnlyWholeSteps));
    let o = open(&bare);
    assert!(o.undo().is_some());
    OFF.set(None);
    assert!(!kept(&o), "the fault: the paint kept off the canvas dropped");
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
    drop(o);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a session shows: each layer's pixels, a vector layer's items, and the paint it keeps off the
/// canvas (by its hash).
pub(super) type Look = Vec<(u64, Vec<u8>, Option<Vec<crate::plugin_layers::Item>>, Option<u64>)>;

fn look(s: &CanvasSession) -> Look {
    let layers: Vec<(u64, bool, Option<u64>)> = {
        let st = s.shared.lock();
        let paint = |l: &procraft_engine::document::Layer| {
            l.outside.as_ref().and_then(|p| p.hash(crate::project::pixels_hash).ok().flatten())
        };
        st.doc.layers().iter().map(|l| (l.id.0, l.plugin.is_some(), paint(l))).collect()
    };
    let seen = |(id, plugin, paint): (u64, bool, Option<u64>)| {
        (id, layer_rgba(s, id), plugin.then(|| vector_items(s, id)), paint)
    };
    layers.into_iter().map(seen).collect()
}

/// `s` as it is, then after each step undone, all there are, and after each redone.
pub(super) fn trail(s: &CanvasSession) -> Vec<Look> {
    let mut out = vec![look(s)];
    while s.undo().is_some() {
        out.push(look(s));
    }
    while s.redo().is_some() {
        out.push(look(s));
    }
    out
}

/// The bytes of the files in `folder`'s history.
pub(super) fn history_bytes(folder: &Path) -> u64 {
    let files = std::fs::read_dir(folder.join("history")).into_iter().flatten().flatten();
    files.filter_map(|f| Some(f.metadata().ok()?.len())).sum()
}

/// Strokes on a vector layer, another layer chosen and painted, its paint moved off the canvas and
/// kept, a layer added, another stroke on the vector layer, and the vector layer deleted: saved and
/// opened again, every step is offered, and undone and redone each gives back what it did in the
/// session that made it: the pixels, the vector layer's items, the paint kept off the canvas. The
/// same after a save from there, and for one saved with steps to redo. The version before this one
/// kept only the steps past the last that held any of that (shown with the lists turned off); and
/// with what a step gives back cut out of its file, the steps from it on go, never the artwork.
#[test]
fn every_step_comes_back_with_a_vector_layers_items_and_paint_kept_off_the_canvas() {
    let Some((s, plugins, dir)) = vector_session(120, "undo-whole-all") else { return };
    let gpu = s.shared.lock().gpu.clone().unwrap();
    let plain = s.layers().iter().map(|l| l.id).next().unwrap();
    let vector = s.add_plugin_layer(VECTOR_KIND.to_owned());
    s.select_layer(vector);
    for y in [30.0, 50.0, 70.0] {
        stroke_across(&s, y, 10.0, 110.0);
    }
    assert!(s.select_layer(plain));
    stroke_across(&s, 90.0, 10.0, 110.0);
    s.set_keep_off_canvas_paint(true);
    s.transform_begin().unwrap();
    s.transform_grab(TransformHandle::Move, 60.0, 90.0);
    s.transform_drag(100.0, 90.0).unwrap();
    s.transform_release().unwrap();
    s.transform_end(true);
    let paint = |s: &CanvasSession| s.shared.lock().doc.layer(LayerId(plain)).unwrap().outside.is_some();
    assert!(paint(&s), "paint kept off the canvas");
    s.add_layer();
    assert!(s.select_layer(vector));
    stroke_across(&s, 100.0, 10.0, 110.0);
    assert_eq!(vector_items(&s, vector).len(), 4);
    assert!(s.delete_layer(vector));
    let open = |folder: &Path| {
        let o = opened(folder, Some(&plugins), &gpu, 120);
        o.set_keep_off_canvas_paint(true);
        o
    };
    let same = |made: &[Look], back: &[Look], what: &str| {
        assert_eq!(back.len(), made.len(), "steps offered, {what}");
        for (n, (made, back)) in made.iter().zip(back).enumerate() {
            assert!(made == back, "{what}: after {n} steps it differs from the session that made it");
        }
    };

    let folder = Path::new(&dir).join("artwork");
    s.save(text(&folder)).unwrap();
    let kept = undo_files(&folder).len();
    let made = trail(&s);
    assert_eq!(kept * 2 + 1, made.len(), "every step kept");
    assert!(kept >= 10, "{kept} steps");
    assert!(
        made.iter()
            .any(|l| l.iter().any(|(id, _, items, _)| *id == vector && items.as_ref().is_some_and(|i| i.len() == 4)))
    );
    let cut = copied(&folder, "cut");
    let o = open(&folder);
    same(&made, &trail(&o), "opened again");
    // saved from there, with steps undone and to redo, and opened again
    for _ in 0..3 {
        o.undo().unwrap();
    }
    o.save(text(&folder)).unwrap();
    let part = trail(&o);
    drop(o);
    let o = open(&folder);
    same(&part, &trail(&o), "saved with steps to redo and opened again");
    drop(o);

    // the version before this one: only the steps that hold none of it
    let older = Path::new(&dir).join("older");
    saved_without(&s, &older, Off::StepLists);
    assert!(undo_files(&older).len() < 3, "{} steps kept without the lists", undo_files(&older).len());

    // a step's file without the bytes its layer's data is built from (its sum right again): that
    // step and those beyond it go, the artwork and the steps nearer stay
    let steps = undo_files(&cut);
    let at = steps.len() - 2;
    let whole = std::fs::read(&steps[at]).unwrap();
    let mut short = whole[..whole.len() - 4 - 64].to_vec();
    short.extend(procraft_engine::zip::crc32(&short).to_le_bytes());
    std::fs::write(&steps[at], short).unwrap();
    let o = open(&cut);
    assert!(look(&o) == made[0], "the artwork as it was saved");
    let offered = undo_all(&o);
    assert!(offered < kept, "{offered} of {kept} steps offered past a step cut short");
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
    drop(o);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Strokes on a vector layer, another layer chosen (a step whose document holds the vector layer)
/// and painted: opened again, the steps' layer data waits as their files have it, none of it put
/// together as the artwork opens or its canvas is made, and each step gives back what it did as
/// undo reaches it. One that doesn't hold up as undo reaches it is not undone: undo says so, the
/// artwork stays as it was, pixels and items, the steps from it on go, those undone before are
/// redone as they were made, and a save keeps the artwork whole.
#[test]
fn a_step_read_back_waits_until_undo_reaches_it_and_one_that_does_not_hold_up_is_not_undone() {
    use crate::project::history_file::tests_only::BUILT;
    let Some((s, plugins, dir)) = vector_session(120, "undo-whole-late") else { return };
    let gpu = s.shared.lock().gpu.clone().unwrap();
    let plain = s.layers().iter().map(|l| l.id).next().unwrap();
    let vector = s.add_plugin_layer(VECTOR_KIND.to_owned());
    s.select_layer(vector);
    for y in [20.0, 40.0, 60.0, 80.0] {
        stroke_across(&s, y, 10.0, 110.0);
    }
    assert!(s.select_layer(plain));
    stroke_across(&s, 100.0, 10.0, 110.0);
    let folder = Path::new(&dir).join("artwork");
    s.save(text(&folder)).unwrap();
    let made = trail(&s);
    let waiting = |o: &CanvasSession| o.shared.lock().steps_waiting.len();
    BUILT.set(0);
    let o = opened(&folder, Some(&plugins), &gpu, 120);
    // the four strokes, and the choice of the other layer
    let all = waiting(&o);
    assert!(all >= 5, "{all} steps wait for their layers' data");
    assert_eq!(BUILT.get(), 0, "none of it is put together as the artwork opens");
    for (n, made) in made.iter().enumerate().take(4).skip(1) {
        assert!(o.undo().is_some());
        assert!(look(&o) == *made, "after {n} steps undone it differs from the session that made it");
    }
    assert_eq!(vector_items(&o, vector).len(), 3);
    assert_eq!(waiting(&o), all - 2, "the choice and a stroke were given theirs as undo reached them");
    assert!(BUILT.get() > 0);
    // the next one doesn't hold up
    let before = look(&o);
    OFF.set(Some(Off::BuiltHolds));
    let undone = o.undo();
    OFF.set(None);
    assert!(undone.is_none(), "a step that doesn't hold up is not undone");
    assert!(look(&o) == before, "and the artwork is as it was");
    assert_eq!(waiting(&o), 0, "the steps from it on go");
    assert!(o.undo().is_none(), "nothing is left to undo");
    assert!(look(&o) == before);
    for n in (0..3).rev() {
        assert!(o.redo().is_some());
        assert!(look(&o) == made[n], "redone, {n} steps from the top");
    }
    o.save(text(&folder)).unwrap();
    drop(o);
    let o = opened(&folder, Some(&plugins), &gpu, 120);
    assert!(look(&o) == made[0], "saved after that and opened again");
    assert_eq!(vector_items(&o, vector).len(), 4);
    assert_eq!(undo_all(&o), 3, "the steps redone are kept");
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
    drop(o);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A canvas flipped with an empty vector layer on it: the flip changes the layer's pixels and leaves
/// its data alone, which the step is known for, so a save keeps the flip and the steps before it
/// (it kept none from the flip on back), and opened again each gives back what it did.
#[test]
fn a_flip_with_an_empty_vector_layer_keeps_the_steps_before_it() {
    let Some((s, plugins, dir)) = vector_session(120, "undo-whole-flip") else { return };
    let gpu = s.shared.lock().gpu.clone().unwrap();
    stroke_across(&s, 30.0, 10.0, 110.0);
    let vector = s.add_plugin_layer(VECTOR_KIND.to_owned());
    s.flip_canvas(true);
    s.select_layer(vector);
    stroke_across(&s, 60.0, 10.0, 110.0);
    let folder = Path::new(&dir).join("artwork");
    s.save(text(&folder)).unwrap();
    let made = trail(&s);
    assert!(made.len() >= 9, "{} looks of the session", made.len());
    assert_eq!(undo_files(&folder).len() * 2 + 1, made.len(), "every step kept, the flip and those before it");
    let o = opened(&folder, Some(&plugins), &gpu, 120);
    let back = trail(&o);
    assert_eq!(back.len(), made.len(), "steps offered");
    for (n, (made, back)) in made.iter().zip(&back).enumerate() {
        assert!(made == back, "after {n} steps it differs from the session that made it");
    }
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
    drop(o);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A hundred strokes on a vector layer, saved every ten: the history stays small (each step keeps
/// what its stroke changed of the layer's data, not the data again), and it all comes back. And a
/// canvas without such a layer is saved as quickly as before steps named what they give back (the
/// times are printed; the bound is loose).
#[test]
fn a_vector_layers_history_is_small_and_a_plain_canvas_saves_as_quickly() {
    let Some((s, plugins, dir)) = vector_session(240, "undo-whole-size") else { return };
    let gpu = s.shared.lock().gpu.clone().unwrap();
    let vector = s.add_plugin_layer(VECTOR_KIND.to_owned());
    s.select_layer(vector);
    let folder = Path::new(&dir).join("artwork");
    let mut longest = std::time::Duration::ZERO;
    for n in 0..100u32 {
        stroke_across(
            &s,
            10.0 + (n % 50) as f32 * 4.0,
            10.0 + (n / 50) as f32 * 100.0,
            120.0 + (n / 50) as f32 * 100.0,
        );
        if n % 10 == 9 {
            let began = std::time::Instant::now();
            s.save(text(&folder)).unwrap();
            longest = longest.max(began.elapsed());
        }
    }
    let data = std::fs::metadata(folder.join("layers").join(format!("{vector}.layerdata"))).unwrap().len();
    let (history, steps) = (history_bytes(&folder), undo_files(&folder).len());
    eprintln!("vector layer: data {data} B, {steps} steps kept in {history} B, longest save {longest:?}");
    assert!(steps >= 99, "{steps} steps kept");
    assert!(history < data * 12 + (1 << 20), "the history takes {history} B for a layer's data of {data} B");
    let o = opened(&folder, Some(&plugins), &gpu, 240);
    assert_eq!(vector_items(&o, vector).len(), 100);
    assert_eq!(undo_all(&o), steps);
    assert!(vector_items(&o, vector).len() <= 1);
    drop(o);

    // a canvas without such a layer: the hold for the history and the whole save, with the lists
    // and as before them
    let side = 1000;
    let plain = CanvasSession::new(side, side);
    show(&plain, &gpu, side);
    for n in 0..60u32 {
        stroke_across(&plain, 20.0 + n as f32 * 15.0, 50.0, 950.0);
    }
    // (a run's first save is its slow one, whichever it is, and under load so is whichever of a pair
    // goes first: one that isn't counted goes first, the two take turns after it, and the quicker
    // of each is the one compared)
    let before = Some(Off::StepLists);
    let mut took = Vec::new();
    for (name, off) in
        [("not counted, with", None), ("with", None), ("before", before), ("before", before), ("with", None)]
    {
        let to = Path::new(&dir).join(format!("plain-{}", took.len()));
        crate::project::tests_took::start();
        let began = std::time::Instant::now();
        OFF.set(off);
        let saved = plain.save(text(&to));
        OFF.set(None);
        saved.unwrap();
        let (_, held) = crate::project::tests_took::took();
        eprintln!(
            "plain canvas, 60 steps, {name} the lists: save {:?}, held for the history {held:?}, {} B",
            began.elapsed(),
            history_bytes(&to)
        );
        took.push((name, began.elapsed(), history_bytes(&to)));
    }
    let quicker = |which: &str| took.iter().filter(|t| t.0 == which).min_by_key(|t| t.1).copied().unwrap();
    let (with, before) = (quicker("with"), quicker("before"));
    assert!(with.2 <= before.2 + 4096, "the history takes {} B with the lists, {} B before", with.2, before.2);
    assert!(
        with.1 < before.1 * 2 + std::time::Duration::from_millis(100),
        "{:?} with the lists, {:?} before",
        with.1,
        before.1
    );
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
    let _ = std::fs::remove_dir_all(&dir);
}
