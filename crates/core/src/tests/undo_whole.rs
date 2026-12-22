//! The undo history kept with an artwork offers a step only if it gives back all it changed. A
//! step's document is written without what the artwork keeps in files of its own (a plugin's
//! layer's items, paint kept off the canvas): one undone as it was read back left the layer without
//! its items, and the save after it wrote that. Each test first saves as every version before did
//! (with what holds such steps back turned off), opens that as it is opened now, and then shows the
//! fault with the same turned off.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use procraft_engine::document::LayerId;
use procraft_engine::view::View;
use procraft_gpu::Gpu;

use super::{VECTOR_KIND, layer_rgba, stroke_across, vector_items, vector_session};
use crate::project::history_file::tests_only::{OFF, Off, undo_files};
use crate::{CanvasSession, Plugins, TransformHandle};

/// `s` shown in a window as large as its canvas, `side` square.
fn show(s: &CanvasSession, gpu: &Gpu, side: u32) {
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

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// A copy of the artwork in `from`, beside it.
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
    let to = from.with_file_name(name);
    walk(from, &to);
    to
}

/// `s` saved into `folder` with `off` turned off.
fn saved_without(s: &CanvasSession, folder: &Path, off: Off) {
    OFF.set(Some(off));
    let saved = s.save(text(folder));
    OFF.set(None);
    saved.unwrap();
}

/// How many steps `s` undoes, all there are.
fn undo_all(s: &CanvasSession) -> usize {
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

    // a save keeps no more than that
    stroke_across(&s, 40.0, 10.0, 110.0);
    s.save(text(&folder)).unwrap();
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

    // a save keeps none of them
    s.save(text(&folder)).unwrap();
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
