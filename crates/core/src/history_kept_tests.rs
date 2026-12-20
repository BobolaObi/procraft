//! The undo history kept with an artwork (see `project/history_file.rs`): small, each save writing
//! only what is new of it, and every step back as it was after the artwork is opened again, whatever
//! was done, however a save ended and whatever version saved it.

use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::PoisonError;

use procraft_gpu::Gpu;
use serde_json::Value;

use crate::history_size_tests::{
    AIRBRUSH, Cost, Dice, INK, LINE, PAINT, PENCIL, autosave, folder, gpu, held, laid, new_canvas, opened, pick,
    sketch_stroke, stroke, text, told,
};
use crate::project::history_file::{FOLDER, OLD_FILE, tests_only};
use crate::project::{cut_short, pixels_hash};
use crate::storage::{FullDisk, simulated};
use crate::{CanvasSession, ToolKind};

/// What an artwork shows: its size, its layers (each its name, whether it shows and a hash of its
/// pixels) and its selection.
fn look(s: &CanvasSession) -> Value {
    let mut guard = s.shared.lock();
    let st = &mut *guard;
    let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
    canvas.render(gpu, &mut st.doc, None);
    let selection = canvas.selection().map(pixels_hash).map(|h| format!("{h:016x}"));
    let layers: Vec<_> = st
        .doc
        .layers()
        .iter()
        .map(|l| {
            let pixels = canvas.read_layer(gpu, l.id).map(|p| format!("{:016x}", pixels_hash(&p)));
            serde_json::json!([l.id.0, l.name, l.visible, pixels.unwrap_or_default()])
        })
        .collect();
    serde_json::json!({ "size": [st.doc.width(), st.doc.height()], "layers": layers, "selection": selection })
}

/// The artwork as it is, then after each step undone, and then after each redone.
fn trail(s: &CanvasSession) -> Vec<Value> {
    let mut out = vec![look(s)];
    while let Some(name) = s.undo() {
        out.push(serde_json::json!(["undone", name, look(s)]));
    }
    while let Some(name) = s.redo() {
        out.push(serde_json::json!(["redone", name, look(s)]));
    }
    out
}

/// How many steps a [`trail`] undoes.
fn undone(trail: &[Value]) -> usize {
    trail.iter().filter(|t| t[0] == "undone").count()
}

/// What a [`look`] shows of the art: the selection is the history's, and goes with it.
fn art(look: &Value) -> Value {
    let mut look = look.clone();
    look["selection"] = Value::Null;
    look
}

fn same_trail(got: &[Value], want: &[Value], what: &str) {
    for (n, (got, want)) in got.iter().zip(want).enumerate() {
        assert_eq!(got, want, "{what}: look {n}");
    }
    assert_eq!(got.len(), want.len(), "{what}: how many steps");
}

/// The folder `from` copied, every file of it, to a folder of its own.
fn copied(from: &Path, name: &str) -> PathBuf {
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
    let to = folder(name);
    walk(from, &to);
    to
}

/// The files in an artwork's history folder, those of `kind` (an extension) if there is one.
fn history_files(dir: &Path, kind: &str) -> BTreeSet<PathBuf> {
    let files = std::fs::read_dir(dir.join(FOLDER)).into_iter().flatten().flatten().map(|e| e.path());
    files.filter(|p| kind.is_empty() || p.extension().is_some_and(|e| e == kind)).collect()
}

/// Only what the artwork and its kept version name is in the history's folder.
fn tidy(dir: &Path, what: &str) {
    let named: BTreeSet<PathBuf> = tests_only::named(dir).into_iter().collect();
    assert_eq!(history_files(dir, ""), named, "{what}: the files in the history's folder");
    assert!(!dir.join(OLD_FILE).exists(), "{what}");
}

fn current(s: &CanvasSession) -> u64 {
    s.shared.lock().doc.current().0
}

/// One of the things people do to a canvas, by the dice.
fn something(s: &CanvasSession, dice: &mut Dice) {
    let size = {
        let st = s.shared.lock();
        [st.window_size.0 as f32, st.window_size.1 as f32]
    };
    let place = |dice: &mut Dice| [size[0] * dice.within(0.1, 0.9), size[1] * dice.within(0.1, 0.9)];
    let draw = |dice: &mut Dice| {
        let (from, length, angle) = (place(dice), dice.within(20.0, 170.0), dice.within(0.0, 6.2));
        let (bend, press) = (dice.within(-2.0, 2.0), dice.within(0.4, 1.0));
        stroke(s, from, length, angle, bend, press);
    };
    s.set_color(dice.roll(), dice.roll(), dice.roll());
    let layers = s.layers().len();
    match dice.within(0.0, 32.0) as u32 {
        0..=3 => {
            pick(s, PENCIL, 7.0);
            draw(dice);
        }
        4..=6 => {
            pick(s, INK, 5.0);
            draw(dice);
        }
        7..=9 => {
            pick(s, AIRBRUSH, 90.0);
            draw(dice);
        }
        10 | 11 => {
            pick(s, PAINT, 30.0);
            draw(dice);
        }
        12 | 13 => {
            s.set_tool(if dice.roll() < 0.5 { ToolKind::Erase } else { ToolKind::Smudge });
            s.set_brush_size(0.2);
            draw(dice);
            s.set_tool(ToolKind::Paint);
        }
        14 | 15 if layers < 5 => {
            s.add_layer();
        }
        16 if layers < 5 => {
            s.duplicate_layer(current(s));
        }
        17 if layers > 1 => {
            s.delete_layer(current(s));
        }
        18 if layers > 1 => {
            s.merge_down(current(s));
        }
        19 => s.flip_canvas(dice.roll() < 0.5),
        20 => {
            s.fill_layer(current(s));
        }
        21 => s.clear_layer(),
        22 => {
            s.invert_layer(current(s));
        }
        23 if s.adjust_begin() => {
            s.adjust_swipe(crate::adjust::SwipeAdjustment::GaussianBlur, dice.within(0.05, 0.3));
            s.adjust_end(true);
        }
        24 if s.transform_begin().is_some() => {
            let [x, y] = place(dice);
            s.transform_grab(crate::transform::TransformHandle::Move, x, y);
            s.transform_drag(x + dice.within(-40.0, 40.0), y + dice.within(-40.0, 40.0));
            s.transform_release();
            s.transform_end(true);
        }
        25 => {
            let ([x0, y0], [x1, y1]) = (place(dice), place(dice));
            s.select_shape(dice.roll() < 0.5, x0, y0, x1, y1, crate::selection::SelectionJoin::Add);
        }
        26 => s.select_none(),
        27 => {
            let (id, shown) = s.layers().first().map(|l| (l.id, l.visible)).unwrap();
            s.set_layer_visible(id, !shown);
        }
        28 | 29 => {
            for _ in 0..dice.within(1.0, 7.0) as u32 {
                s.undo();
            }
        }
        30 => {
            s.redo();
        }
        31 if dice.roll() < 0.4 => {
            let (w, h) = {
                let st = s.shared.lock();
                (st.doc.width() as f32, st.doc.height() as f32)
            };
            assert!(s.crop_canvas(5.0, 8.0, w - 16.0, h - 14.0, 0.0, false, 0, 0));
        }
        _ => {}
    }
    laid(s);
}

/// A canvas with its layers' textures held to a tablet's budget, its history's older steps kept
/// packed off the GPU.
fn like_a_tablet(s: &CanvasSession) {
    let mut guard = s.shared.lock();
    let st = &mut *guard;
    let per = u64::from(st.doc.width()) * u64::from(st.doc.height()) * 4;
    let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
    canvas.set_resident_budget(per * 2);
    canvas.keep_recent_history(Some(0));
    canvas.pack_history_now(gpu);
    canvas.render(gpu, &mut st.doc, None);
}

/// Whatever is done to a canvas (strokes of every kind, layers made, merged and taken away, flips,
/// fills, adjustments, transforms, selections, crops, steps undone and redone), saved now and then
/// meanwhile: opened again, each step undone and redone shows what it did before it was saved, on a
/// computer's budget and a tablet's, going on from the artwork as it was or as it was opened.
#[test]
fn every_step_comes_back_as_it_was_whatever_was_done() {
    let Some(gpu) = gpu() else { return };
    let mut all_steps = 0;
    for seed in [5, 24, 71, 104] {
        let tablet = seed % 2 == 0;
        let dir = folder(&format!("whatever-{seed}"));
        let mut s = new_canvas(&gpu, 300, 220);
        let mut dice = Dice(seed);
        let (mut steps, mut opens) = (0, 0);
        for n in 0..75 {
            something(&s, &mut dice);
            if tablet {
                like_a_tablet(&s);
            }
            if n % 3 == 2 {
                assert!(s.save_if_idle(text(&dir)).unwrap());
                tidy(&dir, &format!("seed {seed}, after {n}"));
            }
            if n % 15 == 14 {
                let o = opened(&dir, &gpu);
                if tablet {
                    like_a_tablet(&o);
                }
                let (got, want) = (trail(&o), trail(&s));
                same_trail(&got, &want, &format!("seed {seed}, after {n}"));
                steps = undone(&got);
                opens += 1;
                // (all of it undone and redone since: saved so, and gone on from either)
                assert!(s.save_if_idle(text(&dir)).unwrap());
                if opens % 2 == 1 {
                    drop(o);
                    s = opened(&dir, &gpu);
                }
            }
        }
        let (all, history) = held(&dir);
        println!("seed {seed}: {steps} steps back in the end, {history} bytes of history in {all}");
        all_steps += steps;
        assert_eq!(gpu.errors(), 0, "GPU validation errors");
        drop(s);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    assert!(all_steps >= 100, "{all_steps} steps");
}

/// A sketch on a large tablet's canvas, saved as it goes on as the autosave does: its history takes
/// little, and a save after one stroke writes next to nothing of it (all of it was written again by
/// each, and a sketch took 24.81 MB: Discord, 12-19), with one piece of it at most read while the
/// canvas is held. Each bound is broken with what keeps it turned off.
#[test]
fn a_sketch_s_history_takes_little_and_a_save_writes_only_what_is_new() {
    /// The history of 100 steps, and what of it a save after a stroke writes: bytes.
    const HISTORY_MOST: u64 = 256 << 10;
    const SAVE_MOST: u64 = 32 << 10;
    const HELD_MOST: std::time::Duration = std::time::Duration::from_millis(50);
    let Some(gpu) = gpu() else { return };
    let dir = folder("small");
    let s = new_canvas(&gpu, 2732, 2048);
    let mut dice = Dice(7);
    // (a sketch of some strokes already: what a step's rectangle holds is mostly others' lines)
    for k in 0..280 {
        sketch_stroke(&s, k, &mut dice);
        if k % 20 == 19 {
            autosave(&s, &dir);
        }
    }
    told("a sketch of 280 strokes", &dir);
    let history = held(&dir).1;
    let mut one = Cost::default();
    let mut read = 0;
    for k in 280..288 {
        sketch_stroke(&s, k, &mut dice);
        one.add(autosave(&s, &dir));
        read = read.max(crate::project::tests_took::history_started());
    }
    one.told("a stroke more");
    assert!(history <= HISTORY_MOST, "the history takes {history} bytes");
    assert!(one.history <= u64::from(one.saves) * SAVE_MOST, "{} bytes in {} saves", one.history, one.saves);
    assert!(read <= 1, "{read} pieces of the history read while the canvas was held");
    assert!(one.history_held_most <= HELD_MOST, "the canvas held {:?} for the history", one.history_held_most);

    // each save writing all of it, and each step whole: past the bounds
    for (off, most) in [(tests_only::Off::OnlyNew, SAVE_MOST), (tests_only::Off::OnlyWhatDiffers, HISTORY_MOST)] {
        tests_only::OFF.set(Some(off));
        let whole = folder("small-without");
        sketch_stroke(&s, 288, &mut dice);
        autosave(&s, &whole);
        sketch_stroke(&s, 289, &mut dice);
        let save = autosave(&s, &whole).history;
        let history = held(&whole).1;
        tests_only::OFF.set(None);
        println!("without {off:?}: {history} bytes of history, {save} written by a save after one stroke");
        let without = if off == tests_only::Off::OnlyNew { save } else { history };
        assert!(without > most, "{off:?} makes no difference: {without} bytes");
        std::fs::remove_dir_all(&whole).unwrap();
    }

    // and it all comes back
    assert!(s.save_if_idle(text(&dir)).unwrap());
    let o = opened(&dir, &gpu);
    let (got, want) = (trail(&o), trail(&s));
    same_trail(&got, &want, "the sketch");
    assert_eq!(undone(&got), 100);
    drop((s, o));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A small artwork with a few steps of several kinds (11 to undo, the last a layer deleted, and one to
/// redo), saved into `dir`.
fn small_artwork(gpu: &Gpu, dir: &Path) {
    let s = new_canvas(gpu, 260, 180);
    let mut dice = Dice(9);
    pick(&s, INK, 8.0);
    let mut draw = || {
        s.set_color(dice.roll(), dice.roll(), dice.roll());
        stroke(&s, [dice.within(20.0, 200.0), dice.within(20.0, 150.0)], 120.0, dice.within(0.0, 6.0), 1.0, 1.0);
    };
    let first = current(&s);
    (0..5).for_each(|_| draw());
    s.add_layer();
    (0..4).for_each(|_| draw());
    assert!(s.delete_layer(first));
    draw();
    assert!(s.undo().is_some());
    laid(&s);
    assert!(s.save_if_idle(text(dir)).unwrap());
}

/// What is done to it once it is opened again, before it is saved: 12 steps to undo then.
fn go_on(s: &CanvasSession) {
    pick(s, LINE, 9.0);
    s.set_color(0.9, 0.2, 0.1);
    assert!(s.undo().is_some());
    stroke(s, [60.0, 60.0], 130.0, 0.4, 0.8, 1.0);
    stroke(s, [160.0, 120.0], 90.0, 2.4, -0.8, 1.0);
}

/// A save ended (the app stopped) after each of its steps in turn, the file it was at cut short too:
/// the artwork opens as it was before or as it was saved, with the history that goes with it or
/// none, never another; and the next save leaves only its own files there.
#[test]
fn a_save_cut_short_anywhere_leaves_the_old_history_or_the_new() {
    let Some(gpu) = gpu() else { return };
    let base = folder("cut-base");
    small_artwork(&gpu, &base);
    let old = trail(&opened(&base, &gpu));
    let whole = copied(&base, "cut-whole");
    let s = opened(&whole, &gpu);
    go_on(&s);
    s.save(text(&whole)).unwrap();
    drop(s);
    let new = trail(&opened(&whole, &gpu));
    assert_eq!((undone(&old), undone(&new)), (11, 12));
    let (mut as_old, mut as_new, mut without) = (0, 0, 0);
    for step in 0.. {
        let dir = copied(&base, "cut");
        let before = history_files(&dir, "");
        let s = opened(&dir, &gpu);
        go_on(&s);
        cut_short::after(Some(step));
        let ended = catch_unwind(AssertUnwindSafe(|| s.save(text(&dir)))).is_err();
        cut_short::after(None);
        drop(s);
        if !ended {
            same_trail(&trail(&opened(&dir, &gpu)), &new, "not ended");
            println!("{step} steps: {as_old} left it as it was, {as_new} as saved, {without} without its history");
            break;
        }
        // the file it was writing as it ended, cut short
        let named = tests_only::named(&dir);
        let written = |p: &PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).unwrap();
        let after = history_files(&dir, "");
        if let Some(last) = after.difference(&before).filter(|p| !named.contains(p)).max_by_key(|p| written(p)) {
            let bytes = std::fs::read(last).unwrap();
            std::fs::write(last, &bytes[..bytes.len() / 2]).unwrap();
        }
        let o = opened(&dir, &gpu);
        let got = trail(&o);
        if got == old {
            as_old += 1;
        } else if got == new {
            as_new += 1;
        } else {
            // (ended while its layers' files were put in place: the history goes with neither)
            assert_eq!(got.len(), 1, "ended after step {step}: steps of neither save");
            without += 1;
        }
        stroke(&o, [100.0, 90.0], 60.0, 1.0, 0.0, 1.0);
        o.save(text(&dir)).unwrap();
        tidy(&dir, &format!("ended after step {step}, saved again"));
    }
    assert!(as_old >= 5 && without <= 8, "{as_old} as it was, {without} without");
    for dir in [base, whole, folder("cut")] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// The storage full at any byte of a save: a save that works has the art as painted, with its history
/// or (there being no room for that) none; one that fails leaves the last save and its history. And
/// on a device nearly full, as the system tells, no history is written at all until there is room.
#[test]
fn a_full_storage_keeps_the_history_from_being_saved_never_the_art() {
    let _one = simulated::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    simulated::fresh();
    let Some(gpu) = gpu() else { return };
    let base = folder("full-base");
    small_artwork(&gpu, &base);
    let old = trail(&opened(&base, &gpu));
    let save_with = |room: u64| {
        let dir = copied(&base, "full");
        let s = opened(&dir, &gpu);
        go_on(&s);
        let disk = FullDisk::at(&dir, room);
        let saved = s.save(text(&dir)).is_ok();
        let painted = look(&s);
        let taken = disk.taken();
        drop((disk, s));
        simulated::fresh();
        (dir, saved, painted, taken)
    };
    let (dir, saved, painted, all) = save_with(u64::MAX);
    assert!(saved);
    let new = trail(&opened(&dir, &gpu));
    assert_eq!(new[0], painted);
    let (mut failed, mut without, mut with) = (0, 0, 0);
    // room for more and more of the art, then for less and less of the history, and (a save's names
    // pack to a few bytes more or less) a little more than that save took
    let rooms = (0..20).map(|n| all * n / 20).chain((0..=32).map(|k| all.saturating_sub(k * 64))).chain([all + 1024]);
    for room in rooms {
        let (dir, saved, painted, _) = save_with(room);
        let got = trail(&opened(&dir, &gpu));
        if !saved {
            same_trail(&got, &old, &format!("{room} bytes of room, not saved"));
            failed += 1;
        } else if got.len() == 1 {
            assert_eq!(got[0], art(&painted), "{room} bytes of room, saved without its history");
            // (but the version kept as it was opened has its own there)
            tidy(&dir, "saved without its history");
            without += 1;
        } else {
            same_trail(&got, &new, &format!("{room} bytes of room, saved"));
            with += 1;
        }
    }
    println!("a save of {all} bytes with less room: {failed} not saved, {without} without its history, {with} with it");
    assert!(failed >= 1 && without >= 1 && with >= 1);

    // nearly full, told by the system
    let dir = folder("full");
    small_artwork(&gpu, &dir);
    let disk = FullDisk::at(&dir, 100 << 20);
    disk.say(true);
    let s = opened(&dir, &gpu);
    go_on(&s);
    s.save(text(&dir)).unwrap();
    assert!(tests_only::undo_files(&dir).is_empty() && disk.refused() == 0);
    assert_eq!(trail(&opened(&dir, &gpu)).len(), 1);
    disk.make_room(1 << 30);
    stroke(&s, [100.0, 90.0], 60.0, 1.0, 0.0, 1.0);
    s.save(text(&dir)).unwrap();
    let (got, want) = (trail(&opened(&dir, &gpu)), trail(&s));
    same_trail(&got, &want, "room again");
    drop((disk, s));

    // no room for the art: a history worth it goes, and the save is tried once more
    let dir = copied(&base, "full");
    std::fs::write(dir.join(FOLDER).join("old.step"), vec![0; 2 << 20]).unwrap();
    let s = opened(&dir, &gpu);
    go_on(&s);
    let disk = FullDisk::at(&dir, 0);
    assert!(s.save(text(&dir)).is_err());
    assert!(disk.refused() >= 2, "tried again");
    assert!(!dir.join(FOLDER).exists());
    assert_eq!(trail(&opened(&dir, &gpu)), [art(&old[0])], "the last save's art, with no history");
    drop((disk, s));
    simulated::fresh();
    for dir in [base, dir] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Files of the history gone or damaged: the steps nearer than the first of them come back as they
/// were, nothing beyond; with its index gone there is none, and the art opens.
#[test]
fn a_damaged_step_takes_only_those_beyond_it() {
    let Some(gpu) = gpu() else { return };
    let base = folder("damaged-base");
    small_artwork(&gpu, &base);
    let want = trail(&opened(&base, &gpu));
    let count = tests_only::undo_files(&base).len();
    assert_eq!(count, undone(&want));
    for (n, damage) in [(0, "gone"), (3, "zeroed"), (count - 1, "cut"), (count / 2, "a bit")] {
        let dir = copied(&base, "damaged");
        let file = tests_only::undo_files(&dir)[n].clone();
        let mut bytes = std::fs::read(&file).unwrap();
        match damage {
            "gone" => std::fs::remove_file(&file).unwrap(),
            "zeroed" => std::fs::write(&file, vec![0; bytes.len()]).unwrap(),
            "cut" => std::fs::write(&file, &bytes[..bytes.len() - 9]).unwrap(),
            _ => {
                let at = bytes.len() / 2;
                bytes[at] ^= 1;
                std::fs::write(&file, &bytes).unwrap();
            }
        }
        let got = trail(&opened(&dir, &gpu));
        let left = undone(&got);
        assert_eq!(left, count - 1 - n, "step {n} {damage}");
        assert_eq!(got[..=left], want[..=left], "step {n} {damage}");
    }
    // the index, and the deleted layer's pixels, which every step up to its deleting needs
    for kind in ["index", "layer"] {
        let dir = copied(&base, "damaged");
        let files = history_files(&dir, kind);
        assert_eq!(files.len(), 1, "{kind}");
        files.iter().for_each(|p| std::fs::remove_file(p).unwrap());
        let got = trail(&opened(&dir, &gpu));
        assert_eq!((&got[0], undone(&got)), (&want[0], 0), "{kind}");
    }
    for dir in [base, folder("damaged")] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// An artwork saved by version 0.0.9 (`testdata/history-0.0.9`, its history whole in one file) opens
/// with every step it had, and is saved the new way: the old file gone, the steps the same, in less.
/// That version opening what this one saved finds no history it knows of, and what it leaves behind
/// goes with the next save here.
#[test]
fn an_earlier_version_s_history_opens_and_is_kept_the_new_way_from_then_on() {
    let Some(gpu) = gpu() else { return };
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata").join("history-0.0.9");
    let want: Vec<Value> = serde_json::from_slice(&std::fs::read(from.join("trail.json")).unwrap()).unwrap();
    assert!(undone(&want) >= 10, "{}", undone(&want));
    let dir = copied(&from, "earlier");
    let before = std::fs::metadata(dir.join(OLD_FILE)).unwrap().len();
    let s = opened(&dir, &gpu);
    same_trail(&trail(&s), &want, "opened");
    drop(s);
    // saved as it is, before its canvas is made and after
    for shown in [false, true] {
        let dir = copied(&from, "earlier");
        let s = CanvasSession::open(text(&dir)).unwrap();
        if shown {
            crate::history_size_tests::show(&s, &gpu);
        }
        s.save(text(&dir)).unwrap();
        drop(s);
        tidy(&dir, "saved the new way");
        let history = held(&dir).1;
        println!("{before} bytes as 0.0.9 kept it, {history} now (shown: {shown})");
        assert!(history < before);
        let s = opened(&dir, &gpu);
        same_trail(&trail(&s), &want, &format!("saved the new way (shown: {shown}) and opened"));
        drop(s);

        // as an earlier version leaves it once it has saved: its file names no history it knows of
        let doc = dir.join("artwork.json");
        let mut json: Value = serde_json::from_slice(&std::fs::read(&doc).unwrap()).unwrap();
        assert!(json.get("history").is_none(), "nothing an earlier version would take for its own");
        assert!(json.as_object_mut().unwrap().remove("undo_history").is_some());
        std::fs::write(&doc, serde_json::to_vec(&json).unwrap()).unwrap();
        let s = opened(&dir, &gpu);
        assert_eq!(trail(&s), [art(&want[0])]);
        stroke(&s, [100.0, 90.0], 60.0, 1.0, 0.0, 1.0);
        s.save(text(&dir)).unwrap();
        drop(s);
        tidy(&dir, "after an earlier version");
        assert_eq!(undone(&trail(&opened(&dir, &gpu))), 1);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A history past what is kept: it stays within the bound, the newest steps in it as they were; what
/// was left out comes back into it as the artwork is undone towards it.
#[test]
fn the_newest_steps_are_kept_within_the_bound() {
    const STEPS: usize = 40;
    let Some(gpu) = gpu() else { return };
    let dir = folder("bound");
    let s = new_canvas(&gpu, 700, 500);
    pick(&s, AIRBRUSH, 150.0);
    let mut dice = Dice(31);
    let mut bound = u64::MAX;
    let mut most = 0;
    for k in 0..STEPS {
        s.set_color(dice.roll(), dice.roll(), dice.roll());
        stroke(&s, [dice.within(50.0, 650.0), dice.within(50.0, 450.0)], 300.0, dice.within(0.0, 6.0), 1.0, 1.0);
        assert!(s.save_if_idle(text(&dir)).unwrap());
        let history = held(&dir).1;
        if k == STEPS / 2 - 1 {
            // half of them all kept: no more room than for half of those from here on
            bound = history / 2;
            tests_only::MOST_HERE.set(Some(bound));
        } else if k >= STEPS / 2 {
            most = most.max(history);
            // (the index besides the steps: a little more)
            assert!(history <= bound + (8 << 10), "{history} bytes, within {bound}");
        }
    }
    let (got, want) = (trail(&opened(&dir, &gpu)), trail(&s));
    let kept = undone(&got);
    println!("{kept} of {} steps kept in {most} bytes, within {bound}", undone(&want));
    assert!((3..STEPS * 3 / 4).contains(&kept) && most > bound / 2, "{kept} steps, {most} bytes");
    assert_eq!(got[..=kept], want[..=kept], "the newest, as they were");
    // undone past what was kept: those there are kept now, in both directions
    for _ in 0..kept + 5 {
        assert!(s.undo().is_some());
    }
    laid(&s);
    for _ in 0..2 {
        assert!(s.save_if_idle(text(&dir)).unwrap());
    }
    let o = opened(&dir, &gpu);
    assert_eq!(look(&o), look(&s));
    let (mut back, mut on) = (0, 0);
    while let Some(name) = o.undo() {
        assert_eq!(Some(name), s.undo());
        assert_eq!(look(&o), look(&s), "{back} steps back");
        back += 1;
    }
    for _ in 0..back {
        assert_eq!(o.redo(), s.redo());
    }
    while let Some(name) = o.redo() {
        assert_eq!(Some(name), s.redo());
        assert_eq!(look(&o), look(&s), "{on} steps on");
        on += 1;
    }
    println!("undone past them: {back} steps back and {on} on again kept");
    assert!(back >= 1 && on >= 1);
    tests_only::MOST_HERE.set(None);
    drop((s, o));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The version of an artwork kept as it is opened shares its history's files, none copied (each
/// artwork opened again held its history twice over), and restored it has every step it had; once
/// there is no room for both within the bound, the artwork's own stays.
#[test]
fn the_version_kept_before_shares_the_history() {
    let Some(gpu) = gpu() else { return };
    let root = folder("shared");
    let store = crate::gallery::ArtworkStore::open(text(&root));
    let dir = PathBuf::from(store.new_folder(None));
    small_artwork(&gpu, &dir);
    let old = trail(&opened(&dir, &gpu));
    let before = held(&dir).1;
    let s = opened(&dir, &gpu);
    go_on(&s);
    s.save(text(&dir)).unwrap();
    let kept = dir.join(crate::previous::FOLDER);
    assert!(kept.join("artwork.json").is_file() && !kept.join(FOLDER).exists() && !kept.join(OLD_FILE).exists());
    let after = held(&dir).1;
    println!("{before} bytes of history, {after} with the kept version's");
    assert!(after < before * 2, "{before} then {after}");
    // more steps, saves, and its own still there
    for k in 0..4 {
        stroke(&s, [60.0 + k as f32 * 30.0, 90.0], 70.0, 1.0, 0.0, 1.0);
        s.save(text(&dir)).unwrap();
    }
    tidy(&dir, "both");
    let new = trail(&s);
    drop(s);
    assert!(store.restore_previous_version(text(&dir)));
    same_trail(&trail(&opened(&dir, &gpu)), &old, "restored");
    assert!(store.restore_previous_version(text(&dir)));
    same_trail(&trail(&opened(&dir, &gpu)), &new, "the restore undone");

    // no room for both: the artwork's own, and the kept version opens without
    let s = opened(&dir, &gpu);
    pick(&s, INK, 12.0);
    tests_only::MOST_HERE.set(Some(held(&dir).1));
    for k in 0..8 {
        stroke(&s, [20.0, 30.0 + k as f32 * 12.0], 120.0, 0.0, 0.0, 1.0);
        s.save(text(&dir)).unwrap();
    }
    tests_only::MOST_HERE.set(None);
    tidy(&dir, "no room for both");
    drop(s);
    assert!(undone(&trail(&opened(&dir, &gpu))) >= 1);
    assert!(store.restore_previous_version(text(&dir)));
    assert_eq!(undone(&trail(&opened(&dir, &gpu))), 0);
    std::fs::remove_dir_all(&root).unwrap();
}

/// What a layer keeps for wet brushes between strokes (its store), dried by a step, comes back with it
/// after the artwork is opened again; and one the layer has still is kept once, with the layer.
#[test]
fn a_store_a_step_dried_comes_back_with_it() {
    use procraft_engine::document::LayerId;
    let Some(gpu) = gpu() else { return };
    let dir = folder("store");
    let s = new_canvas(&gpu, 64, 48);
    let layer = LayerId(current(&s));
    let planes: Vec<Vec<u8>> = (1..3u8).map(|k| (0..64 * 48 * 4).map(|i| (i % 241) as u8 / k).collect()).collect();
    let store_of = |s: &CanvasSession| {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        canvas.render(gpu, &mut st.doc, None);
        let planes = canvas.store(layer)?.planes.clone();
        Some(planes.iter().map(|p| canvas.read_layer(gpu, *p).unwrap()).collect::<Vec<_>>())
    };
    pick(&s, INK, 9.0);
    stroke(&s, [10.0, 20.0], 40.0, 0.2, 0.0, 1.0);
    {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        assert!(canvas.put_store(gpu, layer, procraft_gpu::STORE_LIT, &planes));
        canvas.mark_changed([layer]);
    }
    assert!(s.save_if_idle(text(&dir)).unwrap());
    assert!(history_files(&dir, "layer").is_empty(), "kept with the layer");
    let o = opened(&dir, &gpu);
    assert!(store_of(&o).as_ref() == Some(&planes), "opened");
    drop(o);
    s.clear_layer();
    assert!(store_of(&s).is_none());
    assert!(s.save_if_idle(text(&dir)).unwrap());
    assert_eq!(history_files(&dir, "layer").len(), 2, "its planes, which no other file has now");
    let o = opened(&dir, &gpu);
    assert!(store_of(&o).is_none());
    assert!(o.undo().is_some());
    assert!(store_of(&o).as_ref() == Some(&planes), "undone");
    assert!(o.undo().is_some());
    drop((s, o));
    std::fs::remove_dir_all(&dir).unwrap();
}
