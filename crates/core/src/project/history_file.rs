//! The undo history an artwork keeps on this device, in its folder's [`FOLDER`]:
//!
//! - a file for each step (`<save>-<n>.step`) and for each layer only the history holds (deleted,
//!   merged away, or of the canvas on the other side of a crop: `.layer`), written once, under a name
//!   never used again, and never changed after;
//! - an index (`<save>.index`), which says which of them make up the history, in order, and the
//!   hashes of the layers' pixels it goes with. The artwork's own file names its save's index.
//!
//! So a save writes what is new since the last one and an index, whatever the history holds, and one
//! cut short at any point leaves the artwork's last file naming the last index and its files, all as
//! they were. What nothing names any more goes once the artwork's new file is in place. The version
//! of the artwork kept beside it (`previous.rs`) names an index of its own here, its files not
//! copied, for as long as they fit too.
//!
//! The pixels are packed small (see [`Small`]): mostly what a step changed, not the rectangle it
//! changed it in. The steps nearest to now within [`MOST`] bytes are kept.
//!
//! Versions up to 0.0.9 kept the whole history in one file ([`OLD_FILE`]), written again by every
//! save: it is still read, and goes with the first save.
//!
//! A step's document is written without what the artwork keeps in files of its own (a plugin's
//! layer's data, paint kept off the canvas), so a step that would have to give those back is neither
//! kept nor opened, nor any beyond it ([`whole_steps`]): undone as read, it left the layer without
//! its items, and the next save wrote that.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use procraft_engine::canvas_history::{self as kept, Pixels, Rows, Small};
use procraft_engine::document::{Document, LayerId};
use procraft_gpu::{
    Canvas, Gpu, GpuError, HistoryKept, HistoryNow, HistoryPiece, PendingPiece, PiecePixels, PieceReads, StepNow,
    fresh_history_key,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::{MobileError, State};

use super::{cut_short, file_error};

/// The history's folder in the artwork's.
pub(crate) const FOLDER: &str = "history";
/// Where versions up to 0.0.9 kept it.
pub(crate) const OLD_FILE: &str = "history.json";
/// The most an artwork's history takes on the storage, bytes: the steps nearest to now win, whole
/// ones only.
pub(crate) const MOST: u64 = 48 << 20;
/// The room left on the device below which no history is written: what is left is the art's.
const ROOM_LEFT: u64 = 256 << 20;
/// How long no history is written after a save found the storage full.
const FULL_WAIT: Duration = if cfg!(test) { Duration::from_millis(100) } else { Duration::from_secs(60) };
/// What the history takes at least for it to go when a save of the art finds the storage full.
const WORTH_LETTING_GO: u64 = 1 << 20;
/// Raw pixels read ahead are held as they are up to this many bytes, the rest packed quickly; and
/// about as many of those sorted to be packed small are held at once.
const RAW_HELD: usize = 64 << 20;
/// How many times smaller than in memory a piece not packed yet is taken to be.
const GUESSED_SMALLER: u64 = 8;

const VERSION: u32 = 2;
const OLD_VERSION: u32 = 1;

/// [`MOST`], or what a test has in its place.
fn most() -> u64 {
    #[cfg(test)]
    if let Some(most) = tests_only::MOST_HERE.get() {
        return most;
    }
    MOST
}

/// The index: which files make up the history (by their names in [`FOLDER`]).
#[derive(Serialize, Deserialize)]
struct Index {
    version: u32,
    /// The document's layers with the hashes of their pixels as saved with it: a save interrupted
    /// while replacing layer files can leave a different picture beside the old artwork file.
    hashes: Vec<(LayerId, u64)>,
    canvas: Side,
    crop: Option<CropSide>,
}

/// A canvas's part of the index. The last step of each stack is the next applied.
#[derive(Serialize, Deserialize)]
struct Side {
    steps_made: u64,
    next_plane: u64,
    undo: Vec<String>,
    redo: Vec<String>,
    selection: Option<String>,
    layers: Vec<(LayerId, String)>,
    stores: Vec<(LayerId, kept::Store)>,
}

#[derive(Serialize, Deserialize)]
struct CropSide {
    document: Box<Document>,
    canvas: Side,
    redo_after: Option<u64>,
}

impl Index {
    /// The files it names.
    fn files(&self) -> impl Iterator<Item = &String> {
        let sides = std::iter::once(&self.canvas).chain(self.crop.as_ref().map(|c| &c.canvas));
        sides
            .flat_map(|s| s.undo.iter().chain(&s.redo).chain(&s.selection).chain(s.layers.iter().map(|(_, name)| name)))
    }
}

/// What each file begins with; the byte after it is its kind's.
const MAGIC: &[u8; 7] = b"PCHIST2";
const INDEX: u8 = b'i';
const STEP: u8 = b's';
const LAYER: u8 = b'l';
const COVERAGE: u8 = b'c';

/// A file of the history: [`MAGIC`], its kind, what it says of itself (JSON, deflated, after its
/// length packed and as it is), its `parts` one after another, and the CRC-32 of all that.
fn encode(kind: u8, says: &impl Serialize, parts: &[&[u8]]) -> Result<Vec<u8>, String> {
    let json = serde_json::to_vec(says).map_err(|e| e.to_string())?;
    let packed = miniz_oxide::deflate::compress_to_vec(&json, 6);
    let length = |n: usize| u32::try_from(n).map(u32::to_le_bytes).map_err(|e| e.to_string());
    let mut out = Vec::with_capacity(24 + packed.len() + parts.iter().map(|p| p.len()).sum::<usize>());
    out.extend_from_slice(MAGIC);
    out.push(kind);
    out.extend_from_slice(&length(packed.len())?);
    out.extend_from_slice(&length(json.len())?);
    out.extend_from_slice(&packed);
    parts.iter().for_each(|p| out.extend_from_slice(p));
    let sum = procraft_engine::zip::crc32(&out);
    out.extend_from_slice(&sum.to_le_bytes());
    Ok(out)
}

/// What the file `bytes` of `kind` says of itself, and its parts; none if it is damaged or another's.
fn decode<T: DeserializeOwned>(kind: u8, bytes: &[u8]) -> Option<(T, &[u8])> {
    let (all, sum) = bytes.split_last_chunk::<4>()?;
    let rest = all.strip_prefix(MAGIC.as_slice())?.strip_prefix(&[kind])?;
    if procraft_engine::zip::crc32(all) != u32::from_le_bytes(*sum) {
        return None;
    }
    let (packed, rest) = rest.split_first_chunk::<4>()?;
    let (json, rest) = rest.split_first_chunk::<4>()?;
    let (packed, parts) = rest.split_at_checked(u32::from_le_bytes(*packed) as usize)?;
    let json = miniz_oxide::inflate::decompress_to_vec_with_limit(packed, u32::from_le_bytes(*json) as usize).ok()?;
    Some((serde_json::from_slice(&json).ok()?, parts))
}

fn step_file(step: &kept::Step) -> Result<Vec<u8>, String> {
    let mut parts: Vec<&[u8]> = step.pixels.iter().map(|r| r.pixels.0.as_slice()).collect();
    let says = kept::Step::<usize> {
        made: step.made,
        name: step.name.clone(),
        doc: step.doc.clone(),
        pixels: step
            .pixels
            .iter()
            .map(|r| kept::Region { layer: r.layer, rect: r.rect, pixels: r.pixels.0.len() })
            .collect(),
        selection: step.selection.as_ref().map(|s| match s {
            kept::Selection::Mask(mask) => kept::Selection::Mask(mask.0.len()),
            kept::Selection::Clear => kept::Selection::Clear,
        }),
        flip: step.flip.clone(),
        stores: step.stores.clone(),
    };
    if let Some(kept::Selection::Mask(mask)) = &step.selection {
        parts.push(&mask.0);
    }
    encode(STEP, &says, &parts)
}

fn step_of(bytes: &[u8]) -> Option<kept::Step> {
    let (says, mut parts) = decode::<kept::Step<usize>>(STEP, bytes)?;
    let mut part = |len: usize| {
        let (part, rest) = parts.split_at_checked(len)?;
        parts = rest;
        Some(Pixels(Arc::new(part.to_vec())))
    };
    let kept::Step { made, name, doc, pixels, selection, flip, stores } = says;
    let pixels = pixels
        .into_iter()
        .map(|r| Some(kept::Region { layer: r.layer, rect: r.rect, pixels: part(r.pixels)? }))
        .collect::<Option<_>>()?;
    let selection = match selection {
        Some(kept::Selection::Mask(len)) => Some(kept::Selection::Mask(part(len)?)),
        Some(kept::Selection::Clear) => Some(kept::Selection::Clear),
        None => None,
    };
    Some(kept::Step { made, name, doc, pixels, selection, flip, stores })
}

/// A file of packed pixels alone: a layer's, or a selection's coverage.
fn pixels_file(kind: u8, pixels: &Pixels) -> Result<Vec<u8>, String> {
    encode(kind, &(), &[&pixels.0])
}

fn pixels_of(kind: u8, bytes: &[u8]) -> Option<Pixels> {
    decode::<()>(kind, bytes).map(|(_, part)| Pixels(Arc::new(part.to_vec())))
}

fn index_name(save: &str) -> String {
    format!("{save}.index")
}

/// The history as an artwork was opened with it, until its canvas has it.
#[derive(Clone)]
pub(crate) struct ProjectHistory {
    canvas: HistoryKept,
    crop: Option<CropHistory>,
    hashes: Vec<(LayerId, u64)>,
}

/// The canvas on the other side of a crop, as it was opened, until it is gone back to.
#[derive(Clone)]
pub(crate) struct CropHistory {
    document: Box<Document>,
    canvas: HistoryKept,
    pub(crate) redo_after: Option<u64>,
}

impl ProjectHistory {
    pub(super) fn steps_made(&self) -> u64 {
        self.canvas.steps_made
    }

    /// Every document it keeps, the crop's other side's with them.
    pub(crate) fn documents(&self) -> impl Iterator<Item = &Document> {
        documents_of(&self.canvas).chain(self.crop.iter().flat_map(CropHistory::documents))
    }

    /// Only the steps that give back all they changed ([`whole_steps`]), `doc` being the artwork's
    /// document as it opens: every version before this one kept the others too. The canvas across a
    /// crop goes with a step on this side of it, and where its own document isn't whole.
    pub(super) fn keep_whole(&mut self, doc: &Document) {
        fn cut(kept: &mut HistoryKept, doc: &Document) -> Steps {
            let all = Steps { undo: kept.undo.len(), redo: kept.redo.len() };
            let whole = whole_of(&kept.now(doc), doc, kept.step_documents());
            kept.keep_nearest(whole.undo, whole.redo);
            Steps { undo: all.undo - kept.undo.len(), redo: all.redo - kept.redo.len() }
        }
        let gone = cut(&mut self.canvas, doc);
        let reached = |c: &CropHistory| if c.redo_after.is_none() { gone.undo == 0 } else { gone.redo == 0 };
        let across = self.crop.as_ref().map(|c| reached(c) && kept_whole(&c.document));
        if across == Some(false) {
            self.crop = None;
        }
        let beyond = self.crop.as_mut().map(|c| cut(&mut c.canvas, &c.document)).unwrap_or_default();
        if gone != Steps::default() || beyond != Steps::default() || across == Some(false) {
            log::info!(
                "undo history: {} undo and {} redo steps not opened (they can't give back all they changed){}",
                gone.undo + beyond.undo,
                gone.redo + beyond.redo,
                if across == Some(false) { ", nor the canvas across the crop" } else { "" }
            );
        }
    }
}

/// The steps a canvas has from an opened artwork's history, by their numbers: what one of them puts
/// back was read from its file (see [`State::keep_layer_data`]).
pub(crate) struct RestoredSteps {
    canvas: u64,
    undo: HashSet<u64>,
    redo: HashSet<u64>,
}

impl CropHistory {
    /// Every document it keeps.
    pub(crate) fn documents(&self) -> impl Iterator<Item = &Document> {
        std::iter::once(&*self.document).chain(documents_of(&self.canvas))
    }
}

fn documents_of(history: &HistoryKept) -> impl Iterator<Item = &Document> {
    history.undo.iter().chain(&history.redo).filter_map(|(_, step)| step.doc.as_deref())
}

/// A piece of the history as a save left it on the storage.
#[derive(Clone)]
struct OnDisk {
    /// Its file's name; none for one left out, too much with those nearer.
    file: Option<String>,
    bytes: u64,
}

/// What of the history the saves into an artwork's folder have written there.
#[derive(Clone, Default)]
pub(crate) struct HistoryFiles {
    /// The pieces, by their keys.
    pieces: HashMap<u64, OnDisk>,
    /// The selections' coverage (the canvas's, and that of the one across a crop), by their hashes.
    selections: HashMap<u64, OnDisk>,
    /// The files the version kept of the artwork names, once looked up.
    previous: Option<Vec<String>>,
    /// When a history last found the storage full.
    full: Option<Instant>,
}

impl HistoryFiles {
    /// A piece's size on the storage; a guess from its size in memory for one not packed yet.
    fn size(&self, key: u64, raw: u64) -> u64 {
        self.pieces.get(&key).map_or(raw / GUESSED_SMALLER, |p| p.bytes)
    }

    fn file(&self, key: u64) -> Option<&String> {
        self.pieces.get(&key)?.file.as_ref()
    }

    /// The artwork's kept version is another than it was: what it names is looked up again.
    pub(super) fn previous_changed(&mut self) {
        self.previous = None;
    }

    /// Its last try found the storage full: none is written for a while.
    pub(super) fn found_full(&mut self) {
        self.full = Some(Instant::now());
    }
}

/// The undo history saved in `dir` with the artwork file naming `save`, and the files it is in. None
/// if its index is missing, damaged or of a later version, which leaves one line in the log: the
/// artwork opens without it. A step whose file is missing or damaged goes, with those beyond it.
pub(super) fn read(dir: &Path, save: &str) -> Option<(ProjectHistory, HistoryFiles)> {
    let at = dir.join(FOLDER);
    let index = fs::read(at.join(index_name(save)))
        .ok()
        .and_then(|bytes| decode::<Index>(INDEX, &bytes).map(|(index, _)| index))
        .filter(|index| index.version == VERSION);
    let Some(index) = index else {
        log::warn!("opening without undo history: its index is missing or damaged");
        return None;
    };
    // (their names are our own: none reaches out of the folder)
    let names: Vec<&String> = index.files().filter(|name| !name.contains(['/', '\\', ':'])).collect();
    let read = procraft_engine::par::side_by_side(&names, |name| fs::read(at.join(name.as_str())).ok());
    let files: HashMap<&String, Vec<u8>> =
        names.iter().zip(read).filter_map(|(name, bytes)| Some((*name, bytes??))).collect();
    let mut on_disk = HistoryFiles::default();
    let (canvas, _) = side_of(&index.canvas, &files, &mut on_disk)?;
    let undo_whole = canvas.undo.len() == index.canvas.undo.len();
    let redo_whole = canvas.redo.len() == index.canvas.redo.len();
    // (the canvas across a crop comes after every step on this side of it, and is nothing without
    // its layers, which no other file has)
    let crop = index.crop.as_ref().filter(|c| if c.redo_after.is_none() { undo_whole } else { redo_whole });
    let crop = crop.and_then(|c| {
        let (canvas, lost) = side_of(&c.canvas, &files, &mut on_disk)?;
        let whole = !c.document.pixel_layer_ids().any(|id| lost.contains(&id));
        whole.then(|| CropHistory { document: c.document.clone(), canvas, redo_after: c.redo_after })
    });
    log::info!(
        "opened with {} undo and {} redo steps kept, {} KB",
        canvas.undo.len(),
        canvas.redo.len(),
        files.values().map(Vec::len).sum::<usize>() >> 10
    );
    Some((ProjectHistory { canvas, crop, hashes: index.hashes.clone() }, on_disk))
}

/// A canvas's part of an index read from its `files`, noted in `on_disk`, with the layers that
/// couldn't be (the steps that need them left out).
fn side_of(
    side: &Side,
    files: &HashMap<&String, Vec<u8>>,
    on_disk: &mut HistoryFiles,
) -> Option<(HistoryKept, Vec<LayerId>)> {
    let mut note = |name: &String, bytes: &[u8]| {
        let key = fresh_history_key();
        on_disk.pieces.insert(key, OnDisk { file: Some(name.clone()), bytes: bytes.len() as u64 });
        key
    };
    let mut steps = |names: &[String]| {
        let mut read: Vec<(u64, kept::Step)> = Vec::with_capacity(names.len());
        for name in names.iter().rev() {
            let Some(bytes) = files.get(name) else { break };
            let Some(step) = step_of(bytes) else { break };
            read.push((note(name, bytes), step));
        }
        if read.len() < names.len() {
            log::warn!("{} undo history steps couldn't be read", names.len() - read.len());
        }
        read.reverse();
        read
    };
    let (undo, redo) = (steps(&side.undo), steps(&side.redo));
    let mut lost = Vec::new();
    let mut layers = Vec::with_capacity(side.layers.len());
    for (id, name) in &side.layers {
        match files.get(name).and_then(|bytes| Some((pixels_of(LAYER, bytes)?, bytes))) {
            Some((pixels, bytes)) => layers.push((*id, note(name, bytes), pixels)),
            None => lost.push(*id),
        }
    }
    let selection = match &side.selection {
        Some(name) => Some(files.get(name).and_then(|bytes| pixels_of(COVERAGE, bytes))?),
        None => None,
    };
    let (steps_made, next_plane, stores) = (side.steps_made, side.next_plane, side.stores.clone());
    let mut history = HistoryKept { steps_made, next_plane, undo, redo, selection, layers, stores };
    if !lost.is_empty() {
        let gone = history.without(&lost);
        log::warn!("{} of the undo history's layers couldn't be read: {gone} steps left out", lost.len());
    }
    Some((history, lost))
}

/// [`OLD_FILE`] as versions up to 0.0.9 wrote it.
#[derive(Deserialize)]
struct OldFile {
    save: String,
    history: OldHistory,
}

#[derive(Deserialize)]
struct OldHistory {
    version: u32,
    canvas: kept::History,
    crop: Option<OldCrop>,
    layers: Vec<(LayerId, u64)>,
}

#[derive(Deserialize)]
struct OldCrop {
    document: Box<Document>,
    canvas: kept::History,
    redo_after: Option<u64>,
}

/// The undo history a version up to 0.0.9 saved in `dir` with the artwork file naming `save`; none if
/// it is missing, damaged or from another save, which leaves one line in the log.
pub(super) fn read_old(dir: &Path, save: &str) -> Option<ProjectHistory> {
    let read = || -> Result<OldHistory, String> {
        let bytes = fs::read(dir.join(OLD_FILE)).map_err(|e| e.to_string())?;
        let file: OldFile = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if file.save != save {
            return Err("it is from another save".to_owned());
        }
        if file.history.version != OLD_VERSION {
            return Err(format!("version {}", file.history.version));
        }
        Ok(file.history)
    };
    let old = read().inspect_err(|e| log::warn!("opening without undo history: {e}")).ok()?;
    let keyed = |steps: Vec<kept::Step>| steps.into_iter().map(|s| (fresh_history_key(), s)).collect();
    let side = |h: kept::History| HistoryKept {
        steps_made: h.steps_made,
        next_plane: h.next_plane,
        undo: keyed(h.undo),
        redo: keyed(h.redo),
        selection: h.selection,
        layers: h.layers.into_iter().map(|(id, pixels)| (id, fresh_history_key(), pixels)).collect(),
        stores: h.stores,
    };
    let crop = old.crop.map(|c| {
        let OldCrop { document, canvas, redo_after } = c;
        CropHistory { document, canvas: side(canvas), redo_after }
    });
    Some(ProjectHistory { canvas: side(old.canvas), crop, hashes: old.layers })
}

/// The whole history as it is now, its pixels left out.
struct Now {
    size: (u32, u32),
    canvas: HistoryNow,
    crop: Option<CropNow>,
    /// How many of the canvas's steps may be kept at the most ([`whole_steps`]).
    whole: Steps,
}

/// The canvas across a crop.
struct CropNow {
    document: Box<Document>,
    canvas: HistoryNow,
    redo_after: Option<u64>,
    /// How many of its steps may be kept at the most; none where it can't be kept itself (its
    /// document isn't whole as written: [`kept_whole`]).
    whole: Option<Steps>,
}

impl CropNow {
    fn size(&self) -> (u32, u32) {
        (self.document.width(), self.document.height())
    }
}

fn layer_bytes((width, height): (u32, u32)) -> u64 {
    u64::from(width) * u64::from(height) * 4
}

/// How many steps of a canvas's stacks are kept, those nearest to now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Steps {
    undo: usize,
    redo: usize,
}

/// Every step there is.
#[cfg(test)]
const EVERY: Steps = Steps { undo: usize::MAX, redo: usize::MAX };

/// Whether `doc` is all there as a step's file or the index keeps it: a plugin's layer's data and
/// paint kept off the canvas are in files of the artwork's own, which hold what the artwork has now.
fn kept_whole(doc: &Document) -> bool {
    #[cfg(test)]
    if tests_only::is_off(tests_only::Off::OnlyWholeSteps) || tests_only::is_off(tests_only::Off::NothingHeld) {
        return true;
    }
    !doc.layers().iter().any(|l| l.plugin.is_some() || l.outside.is_some())
}

/// How many of a stack's steps give back all they changed once they are read back from their files,
/// counted from the nearest to now: `steps` in that order, each the document it puts back (none: it
/// changes pixels only) and the layers whose pixels it changes; `doc` the document they are applied
/// to. A step that puts a document back gives back all of it only if that is whole as written
/// ([`kept_whole`]), and takes the paint the layers keep off the canvas now with it; one that
/// changes a plugin's layer's pixels leaves the layer's items as they are, to be drawn again later.
/// None beyond such a step is counted: it is undone only once those nearer are.
fn whole_steps<'a>(mut doc: &'a Document, steps: impl Iterator<Item = (Option<&'a Document>, &'a [LayerId])>) -> usize {
    #[cfg(test)]
    if tests_only::is_off(tests_only::Off::OnlyWholeSteps) || tests_only::is_off(tests_only::Off::NothingHeld) {
        return usize::MAX;
    }
    let mut whole = 0;
    for (before, changes) in steps {
        let gives_back = match before {
            Some(before) => kept_whole(before) && doc.layers().iter().all(|l| l.outside.is_none()),
            None => !changes.iter().any(|id| doc.layer(*id).is_some_and(|l| l.plugin.is_some())),
        };
        if !gives_back {
            break;
        }
        doc = before.unwrap_or(doc);
        whole += 1;
    }
    whole
}

/// [`whole_steps`] of both stacks of `now`, a history of `doc`'s canvas whose steps put `documents`
/// back (see `Canvas::step_documents`).
fn whole_of(now: &HistoryNow, doc: &Document, [undo, redo]: [Vec<Option<&Document>>; 2]) -> Steps {
    fn of<'a>(doc: &'a Document, stack: &'a [StepNow], documents: Vec<Option<&'a Document>>) -> usize {
        whole_steps(doc, documents.into_iter().rev().zip(stack.iter().rev().map(|s| s.changes.as_slice())))
    }
    Steps { undo: of(doc, &now.undo, undo), redo: of(doc, &now.redo, redo) }
}

/// What of the history is kept: of the canvas's, and of the one across the crop if that is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Chosen {
    canvas: Steps,
    crop: Option<Steps>,
}

/// The `kept` steps of `stack` nearest to now, the nearest first.
fn nearest(stack: &[StepNow], kept: usize) -> impl DoubleEndedIterator<Item = &StepNow> {
    stack.iter().rev().take(kept)
}

/// Pieces counted into what the history may take, each once, its bytes as `size` has them from its
/// key and what it is raw.
struct Room<F> {
    most: u64,
    taken: u64,
    counted: HashSet<u64>,
    size: F,
}

impl<F: Fn(u64, u64) -> u64> Room<F> {
    /// Whether all of `pieces` (each its key and what it is raw) fit: counted if so, none if not.
    fn takes(&mut self, pieces: impl Iterator<Item = (u64, u64)>) -> bool {
        let new: Vec<(u64, u64)> = pieces.filter(|(key, _)| !self.counted.contains(key)).collect();
        let taken = new.iter().fold(self.taken, |sum, &(key, raw)| sum.saturating_add((self.size)(key, raw)));
        let fits = taken <= self.most;
        if fits {
            self.taken = taken;
            self.counted.extend(new.iter().map(|(key, _)| *key));
        }
        fits
    }

    fn takes_step(&mut self, step: Option<&StepNow>, layer: u64) -> bool {
        step.is_some_and(|s| self.takes(pieces_of(s, layer)))
    }

    /// How many of `now`'s steps fit, the nearest first in either direction, `whole` of them at the
    /// most; a layer `layer` bytes.
    fn steps(&mut self, now: &HistoryNow, layer: u64, whole: Steps) -> Steps {
        let mut kept = Steps::default();
        let (mut undo, mut redo) = (true, true);
        while undo || redo {
            undo = undo && kept.undo < whole.undo && self.takes_step(now.undo.iter().rev().nth(kept.undo), layer);
            kept.undo += usize::from(undo);
            redo = redo && kept.redo < whole.redo && self.takes_step(now.redo.iter().rev().nth(kept.redo), layer);
            kept.redo += usize::from(redo);
        }
        kept
    }
}

/// A step's pieces, itself and the layers it needs, each with what it is raw.
fn pieces_of(step: &StepNow, layer: u64) -> impl Iterator<Item = (u64, u64)> + '_ {
    std::iter::once((step.key, step.raw)).chain(step.needs.iter().map(move |(_, key)| (*key, layer)))
}

impl Now {
    fn is_empty(&self) -> bool {
        self.canvas.undo.is_empty() && self.canvas.redo.is_empty() && self.crop.is_none()
    }

    /// The steps nearest to now that come to `most` bytes or less, whole, as [`Room`] counts them;
    /// the canvas across a crop only where every step on this side of it is kept.
    fn choose(&self, most: u64, size: impl Fn(u64, u64) -> u64) -> Chosen {
        let mut room = Room { most, taken: 0, counted: HashSet::new(), size };
        let canvas = room.steps(&self.canvas, layer_bytes(self.size), self.whole);
        let crop = self.crop.as_ref().filter(|c| match c.redo_after {
            None => canvas.undo == self.canvas.undo.len(),
            Some(_) => canvas.redo == self.canvas.redo.len(),
        });
        let crop = crop.and_then(|c| {
            let (layer, whole) = (layer_bytes(c.size()), c.whole?);
            let layers = room.takes(c.canvas.layers.iter().map(|(_, key)| (*key, layer)));
            layers.then(|| room.steps(&c.canvas, layer, whole))
        });
        Chosen { canvas, crop }
    }

    /// The pieces of what is `chosen`, each once, the nearest steps' first, with what each is raw.
    fn pieces(&self, chosen: Chosen) -> Vec<(u64, u64)> {
        let mut out = Vec::new();
        let mut side = |now: &HistoryNow, steps: Steps, size| {
            let layer = layer_bytes(size);
            out.extend(now.layers.iter().map(|(_, key)| (*key, layer)));
            for step in nearest(&now.undo, steps.undo).chain(nearest(&now.redo, steps.redo)) {
                out.extend(pieces_of(step, layer));
            }
        };
        side(&self.canvas, chosen.canvas, self.size);
        if let (Some(crop), Some(steps)) = (&self.crop, chosen.crop) {
            side(&crop.canvas, steps, crop.size());
        }
        let mut seen = HashSet::new();
        out.retain(|(key, _)| seen.insert(*key));
        out
    }

    /// Every piece there is, kept or not.
    fn all(&self) -> HashSet<u64> {
        let of = |now: &HistoryNow| Steps { undo: now.undo.len(), redo: now.redo.len() };
        let all = Chosen { canvas: of(&self.canvas), crop: self.crop.as_ref().map(|c| of(&c.canvas)) };
        self.pieces(all).into_iter().map(|(key, _)| key).collect()
    }
}

/// A piece being read for a save.
pub(super) enum Started {
    Reading(PendingPiece),
    Here(HistoryPiece),
}

impl Started {
    fn finish(self) -> Result<HistoryPiece, MobileError> {
        match self {
            Started::Reading(pending) => pending.finish().map_err(reading_failed),
            Started::Here(piece) => Ok(piece),
        }
    }
}

fn reading_failed(e: GpuError) -> MobileError {
    file_error(crate::message!("reading undo history"), e)
}

fn writing_failed(e: impl std::fmt::Display) -> MobileError {
    file_error(crate::message!("writing undo history"), e)
}

/// What a save knows of the history before its snapshot: the files there are, and the pieces it read
/// ahead of it (see [`super::LayersAhead`]), each by a key no other piece has, so one read stays
/// right whatever is painted meanwhile.
#[derive(Default)]
pub(super) struct HistoryAhead {
    files: HistoryFiles,
    pieces: HashMap<u64, HistoryPiece>,
    /// This save keeps no history: the storage is nearly full.
    none: bool,
}

impl HistoryAhead {
    /// For a save into `dir`, where the saves before it left `files`.
    pub(super) fn new(dir: &Path, files: &HistoryFiles) -> HistoryAhead {
        let none = files.full.is_some_and(|at| at.elapsed() < FULL_WAIT)
            || crate::storage::free_at(dir).is_some_and(|free| free < ROOM_LEFT);
        let mut files = files.clone();
        #[cfg(test)]
        if tests_only::is_off(tests_only::Off::OnlyNew) {
            files = HistoryFiles::default();
        }
        // (those taken away since are written again)
        let there = files_in(&dir.join(FOLDER));
        let here = |p: &OnDisk| p.file.as_ref().is_none_or(|name| there.contains_key(name));
        files.pieces.retain(|_, p| here(p));
        files.selections.retain(|_, p| here(p));
        HistoryAhead { files, pieces: HashMap::new(), none }
    }

    /// The pieces of `now` this save has to read, the nearest first, with what each is raw.
    fn unread(&self, now: &Now) -> Vec<(u64, u64)> {
        let mut pieces = now.pieces(now.choose(most(), |key, raw| self.files.size(key, raw)));
        pieces.retain(|(key, _)| self.files.file(*key).is_none() && !self.pieces.contains_key(key));
        pieces
    }

    /// The pieces `started` waited for, the canvas let go meanwhile.
    pub(super) fn take(&mut self, started: Vec<(u64, Started)>) -> Result<(), MobileError> {
        let mut held: usize = self.pieces.values_mut().map(HistoryPiece::bytes).sum();
        for (key, reading) in started {
            let mut piece = reading.finish()?;
            if held + piece.bytes() > RAW_HELD {
                piece.pack();
            }
            held += piece.bytes();
            self.pieces.insert(key, piece);
        }
        Ok(())
    }
}

/// The files in the folder `at`, with their sizes.
fn files_in(at: &Path) -> HashMap<String, u64> {
    let Ok(entries) = fs::read_dir(at) else { return HashMap::new() };
    entries
        .flatten()
        .filter_map(|e| Some((e.file_name().to_string_lossy().into_owned(), e.metadata().ok()?.len())))
        .collect()
}

/// The history as a save's snapshot has it.
pub(super) enum Captured {
    /// There is none to keep.
    Nothing,
    /// None goes with what is saved, something being under way (its files stay for the next save).
    Busy,
    Kept(Box<Capture>),
}

pub(super) struct Capture {
    now: Now,
    files: HistoryFiles,
    pieces: HashMap<u64, Started>,
    /// The selections' coverage: the canvas's, and that of the one across a crop.
    selections: [Option<PiecePixels>; 2],
    /// Of an artwork opened whose canvas isn't made yet: the hashes its history was opened with.
    hashes: Vec<(LayerId, u64)>,
}

/// What has the history's pieces: the canvas and the one across a crop, or an opened artwork's
/// history where they aren't made yet.
struct Sources<'a> {
    canvases: Vec<&'a Canvas>,
    opened: Vec<&'a HistoryKept>,
}

impl Sources<'_> {
    fn start(&self, gpu: Option<&Gpu>, key: u64, reads: &mut PieceReads) -> Result<Started, MobileError> {
        for canvas in &self.canvases {
            if let Some(gpu) = gpu
                && let Some(pending) = canvas.start_piece(gpu, key, reads).map_err(reading_failed)?
            {
                return Ok(Started::Reading(pending));
            }
        }
        let piece = self.opened.iter().find_map(|h| h.piece(key));
        piece.map(Started::Here).ok_or_else(|| reading_failed(GpuError::Readback("a piece of it is gone".into())))
    }

    /// The selections' coverage: the canvas's, and that of the one across a crop.
    fn selections(&self) -> [Option<PiecePixels>; 2] {
        let mut all = self
            .canvases
            .iter()
            .map(|c| c.selection().map(|bytes| PiecePixels::Raw(bytes.to_vec())))
            .chain(self.opened.iter().map(|h| h.selection.clone().map(PiecePixels::Packed)));
        [all.next().flatten(), all.next().flatten()]
    }
}

impl State {
    /// The history as it is now; none of a model, nor while one thing isn't part of it yet.
    fn history_now(&mut self) -> Option<Now> {
        let size = (self.doc.width(), self.doc.height());
        let across = |c: &CropHistory| {
            let canvas = c.canvas.now(&c.document);
            let whole = kept_whole(&c.document).then(|| whole_of(&canvas, &c.document, c.canvas.step_documents()));
            CropNow { document: c.document.clone(), canvas, redo_after: c.redo_after, whole }
        };
        if self.canvas.is_none() || self.gpu.is_none() {
            let none = HistoryKept::default();
            let opened = self.opened_history.as_deref();
            let kept = opened.map_or(&none, |h| &h.canvas);
            let canvas = kept.now(&self.doc);
            let whole = whole_of(&canvas, &self.doc, kept.step_documents());
            let crop = opened.and_then(|h| h.crop.as_ref()).map(across);
            return Some(Now { size, canvas, crop, whole });
        }
        if self.scene.is_some() {
            return None;
        }
        let canvas = self.canvas.as_deref_mut()?;
        let steps_made = canvas.steps_made();
        let now = canvas.history_now(&self.doc, false);
        let whole = whole_of(&now, &self.doc, canvas.step_documents());
        let made = |canvas: &mut Canvas, doc: &Document, redo_after: Option<u64>| {
            let now = canvas.history_now(doc, true);
            let whole = kept_whole(doc).then(|| whole_of(&now, doc, canvas.step_documents()));
            CropNow { document: Box::new(doc.clone()), canvas: now, redo_after, whole }
        };
        let crop = if let Some((canvas, doc)) = &mut self.crop_undo {
            Some(made(canvas, doc, None))
        } else if let Some((canvas, doc, after)) = self.crop_redo.as_mut().filter(|(.., after)| steps_made == *after) {
            Some(made(canvas, doc, Some(*after)))
        } else {
            let opened = self.opened_crop.as_ref();
            opened.filter(|c| c.redo_after.is_none_or(|after| steps_made == after)).map(across)
        };
        Some(Now { size, canvas: now, crop, whole })
    }

    /// What has the pieces [`State::history_now`] tells of.
    fn history_sources(&self) -> Sources<'_> {
        let Some(canvas) = self.canvas.as_deref().filter(|_| self.gpu.is_some()) else {
            let opened = self.opened_history.iter();
            let opened = opened.flat_map(|h| std::iter::once(&h.canvas).chain(h.crop.as_ref().map(|c| &c.canvas)));
            return Sources { canvases: Vec::new(), opened: opened.collect() };
        };
        let undo = self.crop_undo.as_ref().map(|(c, _)| &**c);
        let across = undo.or(self.crop_redo.as_ref().map(|(c, ..)| &**c));
        Sources {
            canvases: std::iter::once(canvas).chain(across).collect(),
            opened: self.opened_crop.iter().map(|c| &c.canvas).collect(),
        }
    }

    /// Starts reading, the canvas held, the next pieces a save needs ahead of its snapshot, about
    /// `most` bytes of them, to be waited for once it is let go; none once there are none to read, or
    /// while something long is under way (a save then keeps no history).
    pub(super) fn start_history_ahead(
        &mut self,
        ahead: &HistoryAhead,
        most: u64,
    ) -> Result<Vec<(u64, Started)>, MobileError> {
        let mut started = Vec::new();
        if ahead.none || !self.settled() {
            return Ok(started);
        }
        let Some(now) = self.history_now() else { return Ok(started) };
        let sources = self.history_sources();
        let mut reads = PieceReads::default();
        let mut bytes = 0;
        for (key, raw) in ahead.unread(&now) {
            bytes += raw;
            if !started.is_empty() && bytes > most {
                break;
            }
            started.push((key, sources.start(self.gpu.as_ref(), key, &mut reads)?));
        }
        Ok(started)
    }

    /// How much of the history a snapshot would still have to read, bytes: none where that is one
    /// piece (or a canvas painted on and on would never be found with nothing to read).
    pub(super) fn history_unread(&mut self, ahead: &HistoryAhead) -> u64 {
        if ahead.none || !self.idle() {
            return 0;
        }
        let Some(now) = self.history_now() else { return 0 };
        let unread = ahead.unread(&now);
        if unread.len() > 1 { unread.iter().map(|(_, raw)| raw).sum() } else { 0 }
    }

    /// The history for the save whose snapshot this is taken in: what it read `ahead`, and the rest
    /// started back.
    pub(super) fn capture_history(&mut self, ahead: &mut HistoryAhead) -> Result<Captured, MobileError> {
        if ahead.none {
            return Ok(Captured::Nothing);
        }
        if self.canvas.is_some() && self.gpu.is_some() && !self.idle() {
            return Ok(Captured::Busy);
        }
        let Some(now) = self.history_now() else { return Ok(Captured::Nothing) };
        if now.is_empty() {
            return Ok(Captured::Nothing);
        }
        let sources = self.history_sources();
        let mut reads = PieceReads::default();
        let mut pieces = HashMap::new();
        for (key, _) in ahead.unread(&now) {
            pieces.insert(key, sources.start(self.gpu.as_ref(), key, &mut reads)?);
        }
        #[cfg(test)]
        super::tests_took::note_history_started(pieces.len());
        pieces.extend(ahead.pieces.drain().map(|(key, piece)| (key, Started::Here(piece))));
        let selections = sources.selections();
        let hashes = self.opened_history.as_ref().map(|h| h.hashes.clone()).unwrap_or_default();
        let files = std::mem::take(&mut ahead.files);
        Ok(Captured::Kept(Box::new(Capture { now, files, pieces, selections, hashes })))
    }

    pub(crate) fn restore_opened_history(&mut self, hashes: &HashMap<LayerId, u64>) -> bool {
        let Some(history) = self.opened_history.take() else { return false };
        if history.hashes.iter().any(|(id, hash)| hashes.get(id) != Some(hash)) {
            log::warn!("undo history does not match the saved layers");
            return false;
        }
        let size = (self.doc.width(), self.doc.height());
        let (Some(canvas), Some(gpu)) = (self.canvas.as_deref_mut(), self.gpu.as_ref()) else { return false };
        let ProjectHistory { canvas: mut history, crop, .. } = Arc::unwrap_or_clone(history);
        let (undo, redo) = (history.undo.len(), history.redo.len());
        planes_from_stores(&mut history, &self.doc, &self.pending_stores, hashes, size);
        let crop = crop.filter(|c| match c.redo_after {
            None => history.undo.len() == undo,
            Some(_) => history.redo.len() == redo,
        });
        let numbers = |steps: &[(u64, kept::Step)]| steps.iter().map(|(_, s)| s.made).collect();
        let restored =
            RestoredSteps { canvas: canvas.id(), undo: numbers(&history.undo), redo: numbers(&history.redo) };
        if let Err(e) = canvas.restore_history(gpu, history) {
            log::warn!("opening undo history: {e}");
            return false;
        }
        self.restored_steps = Some(Box::new(restored));
        self.opened_crop = crop;
        self.pending_stores.clear();
        self.sync_selection();
        true
    }

    /// The plugins' layers' data as it is, each with its layer and kind, to hold against a step read
    /// back from its file ([`State::keep_layer_data`]): none unless the canvas has such steps, or
    /// `always`.
    pub(crate) fn layer_data_held(&self, always: bool) -> Vec<(LayerId, String, Arc<Vec<u8>>)> {
        #[cfg(test)]
        if tests_only::is_off(tests_only::Off::NothingHeld) {
            return Vec::new();
        }
        if !always && self.restored_steps.is_none() {
            return Vec::new();
        }
        let held = |l: &procraft_engine::document::Layer| {
            let plugin = l.plugin.as_ref()?;
            Some((l.id, plugin.kind.clone(), plugin.data.clone()?))
        };
        self.doc.layers().iter().filter_map(held).collect()
    }

    /// Undo or redo moved the canvas from `before` (the steps undo and redo would take then), the
    /// plugins' layers' data `held` as it was before: where the step was one read back from the
    /// artwork's history, a layer it left without data keeps what it had. Such a step's document
    /// comes back without the data (its file leaves it out), which is why none is opened
    /// ([`ProjectHistory::keep_whole`]); were one, it empties no layer of its items, and the next
    /// save writes no empty file over them.
    pub(crate) fn keep_layer_data(
        &mut self,
        before: (Option<u64>, Option<u64>),
        held: Vec<(LayerId, String, Arc<Vec<u8>>)>,
    ) {
        let Some(canvas) = self.canvas.as_deref() else { return };
        let Some((step, undone)) = crate::scene3d::stepped(before, canvas) else { return };
        let read_back = self.restored_steps.as_ref().is_some_and(|r| {
            r.canvas == canvas.id() && if undone { r.undo.contains(&step) } else { r.redo.contains(&step) }
        });
        if !read_back {
            return;
        }
        for (id, kind, data) in held {
            let bare = |p: &procraft_engine::document::PluginLayer| p.kind == kind && p.data.is_none();
            if self.doc.layer(id).and_then(|l| l.plugin.as_ref()).is_some_and(bare) {
                log::error!("layer {}'s plugin data kept: step {step} was read back without it", id.0);
                self.doc.set_plugin_data(id, Some(data));
            }
        }
    }

    /// The other side of a crop stays compressed until it is needed.
    pub(crate) fn load_opened_crop(&mut self, undo: bool) -> bool {
        let Some(saved) = self.opened_crop.as_ref().filter(|c| c.redo_after.is_none() == undo) else {
            return true;
        };
        let Some(gpu) = self.gpu.as_ref() else { return false };
        let mut doc = (*saved.document).clone().repaired();
        // (its plugins' layers come back without their data, which is why one with any is never
        // opened: [`ProjectHistory::keep_whole`]. Were one, the layers still there keep what they have)
        for (id, kind, data) in self.layer_data_held(true) {
            let bare = |p: &procraft_engine::document::PluginLayer| p.kind == kind && p.data.is_none();
            if doc.layer(id).and_then(|l| l.plugin.as_ref()).is_some_and(bare) {
                log::error!("layer {}'s plugin data kept across a crop read back without it", id.0);
                doc.set_plugin_data(id, Some(data));
            }
        }
        let made = Canvas::unfilled(gpu, &doc).and_then(|mut canvas| {
            if let Some(current) = &self.canvas {
                canvas.set_resident_budget(current.resident_budget());
            }
            canvas.restore_history(gpu, saved.canvas.clone())?;
            canvas.fill_rest(gpu, &doc);
            Ok(Box::new(canvas))
        });
        match made {
            Ok(canvas) => {
                if let Some(after) = saved.redo_after {
                    self.crop_redo = Some((canvas, doc, after));
                } else {
                    self.crop_undo = Some((canvas, doc));
                }
                self.opened_crop = None;
                true
            }
            Err(e) => {
                log::warn!("opening crop history: {e}");
                false
            }
        }
    }
}

/// The planes of the stores `doc`'s layers keep, which the history names but the layers' own files
/// have (`files`, see `layer_store.rs`), given to it. Where a store doesn't hold up its layer's paint
/// has dried, and the steps that went into it go.
fn planes_from_stores(
    history: &mut HistoryKept,
    doc: &Document,
    files: &[(LayerId, Vec<u8>)],
    hashes: &HashMap<LayerId, u64>,
    size: (u32, u32),
) {
    let here: HashSet<LayerId> = history.layers.iter().map(|(id, ..)| *id).collect();
    let mut dried = Vec::new();
    let mut lost = Vec::new();
    for (id, store) in &history.stores {
        if doc.layer(*id).is_none() || store.planes.iter().all(|plane| here.contains(plane)) {
            continue;
        }
        let file = files.iter().find(|(layer, _)| layer == id);
        let opened = file
            .and_then(|(_, bytes)| crate::layer_store::decode(bytes, size))
            .filter(|o| hashes.get(id) == Some(&o.layer_hash))
            .filter(|o| o.kind == store.kind && o.planes.len() == store.planes.len());
        match opened {
            Some(o) => {
                let planes = store.planes.iter().zip(&o.planes);
                history.layers.extend(planes.map(|(id, pixels)| (*id, fresh_history_key(), Pixels::pack(pixels))));
            }
            None => {
                dried.push(*id);
                lost.extend(store.planes.iter().copied());
            }
        }
    }
    if !lost.is_empty() {
        let gone = history.without(&lost);
        log::warn!("{} layers' stores don't hold up: {gone} undo steps left out", dried.len());
        history.stores.retain(|(id, _)| !dried.contains(id));
    }
}

/// What a history's files are written from besides itself.
pub(super) struct Beside<'a> {
    pub(super) doc: &'a Document,
    /// The hashes of the document's layers' pixels as this save has them.
    pub(super) hashes: Vec<(LayerId, u64)>,
    /// The pixels of a layer (or of a plane of its store) as this save has them; none where they
    /// aren't at hand.
    pub(super) layer: &'a dyn Fn(LayerId) -> Option<Cow<'a, [u8]>>,
}

/// A history's files written by a save: put to use once the artwork's file that names its index is in
/// place ([`settle`]), or taken back ([`Written::take_back`]).
pub(super) struct Written {
    files: HistoryFiles,
    index: String,
    new: Vec<PathBuf>,
}

impl Written {
    /// The save didn't come to be: what was written for it goes.
    pub(super) fn take_back(self) {
        for path in self.new {
            let _ = crate::storage::remove(&path);
        }
    }

    /// Writes a file of `kind` into the history's folder `at`, named by `save`.
    fn put(&mut self, at: &Path, save: &str, kind: &str, bytes: &[u8]) -> Result<OnDisk, MobileError> {
        let name = format!("{save}-{}.{kind}", self.new.len() + 1);
        self.write(at.join(&name), bytes)?;
        Ok(OnDisk { file: Some(name), bytes: bytes.len() as u64 })
    }

    fn write(&mut self, path: PathBuf, bytes: &[u8]) -> Result<(), MobileError> {
        self.new.push(path.clone());
        crate::storage::write(path, bytes).map_err(writing_failed)?;
        cut_short::step();
        Ok(())
    }
}

impl Capture {
    /// The hashes of the layers' pixels of an artwork opened and not shown yet.
    pub(super) fn hashes(&self) -> HashMap<LayerId, u64> {
        self.hashes.iter().copied().collect()
    }

    /// The planes of the stores the document's layers keep, each with its layer and its place there.
    pub(super) fn planes(&self) -> HashMap<LayerId, (LayerId, usize)> {
        let stores = self.now.canvas.stores.iter();
        stores.flat_map(|(id, s)| s.planes.iter().enumerate().map(|(n, plane)| (*plane, (*id, n)))).collect()
    }

    /// Writes what is new of the history into `dir`, and an index of all of it for the save `save`;
    /// nothing is left of it there if it can't all be. No file a save before wrote is touched.
    pub(super) fn write(self, dir: &Path, save: &str, beside: &Beside<'_>) -> Result<Written, MobileError> {
        let Capture { now, files, pieces, selections, .. } = self;
        let at = dir.join(FOLDER);
        fs::create_dir_all(&at).map_err(|e| writing_failed(crate::storage::noted(e)))?;
        let mut pieces = pieces
            .into_iter()
            .map(|(key, started)| Ok((key, started.finish()?)))
            .collect::<Result<HashMap<u64, HistoryPiece>, MobileError>>()?;
        let made = made_files(&now, &mut pieces, beside)?;
        // which are kept, now that each one's size is known (those not packed are past what fits)
        let chosen = now.choose(most(), |key, _| match (made.get(&key), files.pieces.get(&key)) {
            (Some((_, bytes)), _) => bytes.len() as u64,
            (None, Some(OnDisk { file: Some(_), bytes })) => *bytes,
            _ => u64::MAX,
        });
        let mut written = Written { files, index: index_name(save), new: Vec::new() };
        match written.write_all(&at, save, &now, chosen, made, selections, beside) {
            Ok(()) => Ok(written),
            Err(e) => {
                written.take_back();
                Err(e)
            }
        }
    }
}

impl Written {
    fn write_all(
        &mut self,
        at: &Path,
        save: &str,
        now: &Now,
        chosen: Chosen,
        made: HashMap<u64, (&'static str, Vec<u8>)>,
        selections: [Option<PiecePixels>; 2],
        beside: &Beside<'_>,
    ) -> Result<(), MobileError> {
        let wanted: HashSet<u64> = now.pieces(chosen).into_iter().map(|(key, _)| key).collect();
        for (key, (kind, bytes)) in made {
            // (one left out is known by its size, so it isn't read and packed again by each save)
            let kept = if wanted.contains(&key) {
                self.put(at, save, kind, &bytes)?
            } else {
                OnDisk { file: None, bytes: bytes.len() as u64 }
            };
            self.files.pieces.insert(key, kept);
        }
        let all = now.all();
        self.files.pieces.retain(|key, p| {
            if !wanted.contains(key) {
                p.file = None;
            }
            all.contains(key)
        });
        let sizes = [Some(now.size), now.crop.as_ref().map(CropNow::size)];
        let mut coverage: HashMap<u64, OnDisk> = HashMap::new();
        let mut names = [None, None];
        for ((name, selection), size) in names.iter_mut().zip(selections).zip(sizes) {
            let (Some(selection), Some((w, h))) = (selection, size) else { continue };
            let damaged = || writing_failed("a selection of it is damaged");
            let raw = selection.raw(w as usize * h as usize).ok_or_else(damaged)?;
            let hash = super::pixels_hash(&raw);
            let there = match self.files.selections.get(&hash).or_else(|| coverage.get(&hash)) {
                Some(there) => there.clone(),
                None => {
                    let bytes = pixels_file(COVERAGE, &Pixels::bytes(&raw)).map_err(writing_failed)?;
                    self.put(at, save, "selection", &bytes)?
                }
            };
            *name = there.file.clone();
            coverage.insert(hash, there);
        }
        self.files.selections = coverage;
        let [selection, across] = names;
        let canvas = self.side(&now.canvas, chosen.canvas, selection)?;
        let crop = match (&now.crop, chosen.crop) {
            (Some(crop), Some(kept)) => Some(CropSide {
                document: crop.document.clone(),
                canvas: self.side(&crop.canvas, kept, across)?,
                redo_after: crop.redo_after,
            }),
            _ => None,
        };
        let index = Index { version: VERSION, hashes: beside.hashes.clone(), canvas, crop };
        let bytes = encode(INDEX, &index, &[]).map_err(writing_failed)?;
        self.write(at.join(&self.index), &bytes)
    }

    /// A canvas's part of the index, its pieces written.
    fn side(&self, now: &HistoryNow, kept: Steps, selection: Option<String>) -> Result<Side, MobileError> {
        let file = |key: u64| {
            let name = self.files.file(key).cloned();
            name.ok_or_else(|| writing_failed("a piece of it wasn't written"))
        };
        let names = |stack: &[StepNow], kept: usize| -> Result<Vec<String>, MobileError> {
            nearest(stack, kept).rev().map(|s| file(s.key)).collect()
        };
        let needed = nearest(&now.undo, kept.undo).chain(nearest(&now.redo, kept.redo)).flat_map(|s| &s.needs);
        let mut layers: Vec<(LayerId, u64)> = now.layers.iter().chain(needed).copied().collect();
        layers.sort_unstable();
        layers.dedup();
        Ok(Side {
            steps_made: now.steps_made,
            next_plane: now.next_plane,
            undo: names(&now.undo, kept.undo)?,
            redo: names(&now.redo, kept.redo)?,
            selection,
            layers: layers.into_iter().map(|(id, key)| Ok((id, file(key)?))).collect::<Result<_, MobileError>>()?,
            stores: now.stores.clone(),
        })
    }
}

/// The new pieces of `now` packed, each as its file's kind and bytes, by its key.
fn made_files(
    now: &Now,
    pieces: &mut HashMap<u64, HistoryPiece>,
    beside: &Beside<'_>,
) -> Result<HashMap<u64, (&'static str, Vec<u8>)>, MobileError> {
    let drawn = |doc: &Document, id: LayerId| doc.layer(id).is_some_and(|l| l.drawn_from_data());
    let mut made = Made::default();
    made.side(&now.canvas, now.size, pieces, &|id| (beside.layer)(id), &|id| drawn(beside.doc, id))?;
    if let Some(crop) = &now.crop {
        made.side(&crop.canvas, crop.size(), pieces, &|_| None, &|id| drawn(&crop.document, id))?;
    }
    Ok(made.files)
}

/// The pieces a save packs: those made into files, and the steps whose pixels are sorted and wait to
/// be packed, side by side, with what those hold.
#[derive(Default)]
struct Made {
    files: HashMap<u64, (&'static str, Vec<u8>)>,
    bytes: u64,
    waiting: Vec<(u64, kept::Step<Sorted>)>,
    held: usize,
}

/// A region's pixels on their way to the storage.
enum Sorted {
    Packed(Pixels),
    Small(Small),
}

impl Made {
    fn add(&mut self, key: u64, kind: &'static str, file: Result<Vec<u8>, String>) -> Result<(), MobileError> {
        let bytes = file.map_err(writing_failed)?;
        self.bytes += bytes.len() as u64;
        self.files.insert(key, (kind, bytes));
        Ok(())
    }

    /// What waits packed and made into files.
    fn flush(&mut self) -> Result<(), MobileError> {
        self.held = 0;
        let waiting = std::mem::take(&mut self.waiting);
        let small: Vec<&Small> = waiting
            .iter()
            .flat_map(|(_, step)| &step.pixels)
            .filter_map(|r| match &r.pixels {
                Sorted::Small(small) => Some(small),
                Sorted::Packed(_) => None,
            })
            .collect();
        let each = small.iter().map(|s| s.bytes()).max().unwrap_or(0) * 2;
        let mut packed = procraft_engine::par::side_by_side_within(&small, each, |s| s.pack()).into_iter();
        for (key, step) in waiting {
            let kept::Step { made, name, doc, pixels, selection, flip, stores } = step;
            let mut done = |p: Sorted| match p {
                Sorted::Packed(p) => Ok(p),
                Sorted::Small(_) => packed.next().flatten().ok_or_else(|| writing_failed("packing it stopped")),
            };
            let pixels = pixels
                .into_iter()
                .map(|r| Ok(kept::Region { layer: r.layer, rect: r.rect, pixels: done(r.pixels)? }))
                .collect::<Result<_, MobileError>>()?;
            let selection = match selection {
                Some(kept::Selection::Mask(mask)) => Some(kept::Selection::Mask(done(mask)?)),
                Some(kept::Selection::Clear) => Some(kept::Selection::Clear),
                None => None,
            };
            let step = kept::Step { made, name, doc, pixels, selection, flip, stores };
            self.add(key, "step", step_file(&step))?;
        }
        Ok(())
    }

    /// Packs what of `now`'s history is new (`pieces`), the nearest steps first, until it is past
    /// what is kept: each step's pixels against what their layer has as they are put back, followed
    /// back from what it has now (`layer`) as far as that is known; never for a layer `drawn` from
    /// other data, which may be drawn again as the artwork opens.
    fn side<'a>(
        &mut self,
        now: &HistoryNow,
        size: (u32, u32),
        pieces: &mut HashMap<u64, HistoryPiece>,
        layer: &dyn Fn(LayerId) -> Option<Cow<'a, [u8]>>,
        drawn: &dyn Fn(LayerId) -> bool,
    ) -> Result<(), MobileError> {
        let mut whole: HashMap<LayerId, Vec<u8>> = HashMap::new();
        let needed = now.undo.iter().chain(&now.redo).flat_map(|s| &s.needs);
        for (id, key) in now.layers.iter().chain(needed) {
            let Some(HistoryPiece::Layer(pixels)) = pieces.remove(key) else { continue };
            let packed = match pixels {
                PiecePixels::Packed(p) if p.is_small() => p,
                pixels => {
                    let raw = pixels.raw(layer_bytes(size) as usize).ok_or_else(damaged)?;
                    let packed = Small::of(&raw, size.0, None).ok_or_else(damaged)?.pack();
                    whole.insert(*id, raw);
                    packed
                }
            };
            self.add(*key, "layer", pixels_file(LAYER, &packed))?;
        }
        let now_there = |id: LayerId| {
            let whole = || whole.get(&id).map(|p| Cow::Borrowed(p.as_slice()));
            if drawn(id) { None } else { layer(id).or_else(whole) }
        };
        for stack in [&now.undo, &now.redo] {
            let mut there = Followed { layers: HashMap::new(), start: Some(&now_there), stride: size.0 as usize * 4 };
            for (n, at) in stack.iter().enumerate().rev() {
                let Some(HistoryPiece::Step(step)) = pieces.remove(&at.key) else {
                    // (written before, or not read: what the layers have past it isn't known here)
                    there = Followed { layers: HashMap::new(), start: None, stride: there.stride };
                    continue;
                };
                if self.bytes > most() {
                    break;
                }
                // the layers the steps packed after this one change: followed on past this one
                let further = stack.get(..n).unwrap_or_default().iter().rev();
                let further = further.take_while(|s| pieces.contains_key(&s.key)).flat_map(|s| &s.changes);
                let further: HashSet<LayerId> = further.copied().collect();
                let step = there.sorted(*step, size, &further)?;
                self.held += step.pixels.iter().map(|r| r.pixels.held()).sum::<usize>();
                self.waiting.push((at.key, step));
                if self.held > RAW_HELD {
                    self.flush()?;
                }
            }
            self.flush()?;
        }
        Ok(())
    }
}

impl Sorted {
    fn held(&self) -> usize {
        match self {
            Sorted::Packed(p) => p.0.len(),
            Sorted::Small(small) => small.bytes(),
        }
    }
}

fn damaged() -> MobileError {
    writing_failed("a step's pixels are damaged")
}

/// The layers as they are when the step looked at is undone (or redone), followed back from what they
/// have now as each step nearer is: so a step's pixels are kept only where they differ.
struct Followed<'a> {
    /// Each layer asked for, whole; none where it isn't known.
    layers: HashMap<LayerId, Option<Cow<'a, [u8]>>>,
    /// What a layer not asked for yet has, as long as no step nearer than this one was passed over.
    start: Option<&'a dyn Fn(LayerId) -> Option<Cow<'a, [u8]>>>,
    /// A layer's row's bytes.
    stride: usize,
}

impl Followed<'_> {
    /// `step`'s pixels sorted against what their layers have, and its layers followed past it, those
    /// `further` steps change.
    fn sorted(
        &mut self,
        step: kept::Step<PiecePixels>,
        (width, height): (u32, u32),
        further: &HashSet<LayerId>,
    ) -> Result<kept::Step<Sorted>, MobileError> {
        let kept::Step { made, name, doc, pixels, selection, flip, stores } = step;
        let mut sorted: Vec<kept::Region<Sorted>> = Vec::with_capacity(pixels.len());
        for region in pixels {
            let [x0, y0, x1, y1] = region.rect;
            let side = |from: i32, to: i32| u32::try_from(to.checked_sub(from)?).ok().filter(|n| *n > 0);
            let (Ok(x), Ok(y), Some(w), Some(h)) =
                (usize::try_from(x0), usize::try_from(y0), side(x0, x1), side(y0, y1))
            else {
                return Err(damaged());
            };
            let first = y * self.stride + x * 4;
            // (over one of its own put back before it, what it finds isn't what the layer had)
            let apart = !sorted.iter().any(|r| r.layer == region.layer && overlap(r.rect, region.rect));
            let start = self.start;
            let there = self.layers.entry(region.layer).or_insert_with(|| start.and_then(|s| s(region.layer)));
            let follow = further.contains(&region.layer);
            let packed = match region.pixels {
                // as an opened artwork had it
                PiecePixels::Packed(p) if p.is_small() => {
                    if follow && let Some(there) = there {
                        let mut back = p.region(w, h).ok_or_else(damaged)?;
                        for [x, y, w, h] in std::mem::take(&mut back.as_it_is) {
                            for y in y as usize..(y + h) as usize {
                                let (x, wide) = (x as usize * 4, w as usize * 4);
                                let from = first + y * self.stride + x;
                                let to = y * (x1 - x0) as usize * 4 + x;
                                if let (Some(from), Some(to)) =
                                    (there.get(from..from + wide), back.rows.get_mut(to..to + wide))
                                {
                                    to.copy_from_slice(from);
                                }
                            }
                        }
                        put_rows(there.to_mut(), first, self.stride, &back.rows, w as usize * 4);
                    }
                    Sorted::Packed(p)
                }
                pixels => {
                    let raw = pixels.raw(w as usize * h as usize * 4).ok_or_else(damaged)?;
                    #[cfg(test)]
                    let apart = apart && !tests_only::is_off(tests_only::Off::OnlyWhatDiffers);
                    let now = there.as_ref().filter(|_| apart).and_then(|t| t.get(first..));
                    let small = Small::of(&raw, w, now.map(|data| Rows { data, stride: self.stride }));
                    if follow && let Some(there) = there {
                        put_rows(there.to_mut(), first, self.stride, &raw, w as usize * 4);
                    }
                    Sorted::Small(small.ok_or_else(damaged)?)
                }
            };
            sorted.push(kept::Region { layer: region.layer, rect: region.rect, pixels: packed });
        }
        // (flipped besides: not followed past it)
        for id in flip.iter().flat_map(|(ids, _)| ids) {
            self.layers.insert(*id, None);
        }
        let selection = match selection {
            Some(kept::Selection::Mask(mask)) => {
                let raw = mask.raw(width as usize * height as usize).ok_or_else(damaged)?;
                Some(kept::Selection::Mask(Sorted::Packed(Pixels::bytes(&raw))))
            }
            Some(kept::Selection::Clear) => Some(kept::Selection::Clear),
            None => None,
        };
        Ok(kept::Step { made, name, doc, pixels: sorted, selection, flip, stores })
    }
}

fn overlap(a: [i32; 4], b: [i32; 4]) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// `rows`, each `wide` bytes long, put into `layer` from `first` on, its rows `stride` bytes apart.
fn put_rows(layer: &mut [u8], first: usize, stride: usize, rows: &[u8], wide: usize) {
    for (y, row) in rows.chunks_exact(wide.max(1)).enumerate() {
        let from = first + y * stride;
        if let Some(to) = layer.get_mut(from..from + wide) {
            to.copy_from_slice(row);
        }
    }
}

/// The files the index of `save` in the history's folder `at` names, its own with them; none if it
/// can't be read.
fn named_by(at: &Path, save: &str) -> Vec<String> {
    let name = index_name(save);
    let Ok(bytes) = fs::read(at.join(&name)) else { return Vec::new() };
    let Some((index, _)) = decode::<Index>(INDEX, &bytes) else { return Vec::new() };
    index.files().cloned().chain([name]).collect()
}

/// What a save that is in place in `dir` did with the history.
pub(super) enum Placed {
    /// Its artwork file names the one written with it.
    Written(Written),
    /// None: something was under way, and what there is stays for the next save.
    Busy,
    None,
}

/// A save's new artwork file is in place in `dir`: the history's files nothing names any more go, and
/// those only the artwork's kept version names where they don't fit in [`MOST`] with the history's.
pub(super) fn settle(dir: &Path, files: &mut HistoryFiles, placed: Placed) {
    let at = dir.join(FOLDER);
    let mut named: HashSet<String> = HashSet::new();
    match placed {
        Placed::Written(written) => {
            named.insert(written.index);
            *files = HistoryFiles { previous: files.previous.take(), full: None, ..written.files };
        }
        Placed::Busy => {}
        Placed::None => {
            files.pieces.clear();
            files.selections.clear();
        }
    }
    // the artwork's file names an index now, or no history
    let _ = fs::remove_file(dir.join(OLD_FILE));
    let there = files_in(&at);
    if there.is_empty() {
        let _ = fs::remove_dir(&at);
        return;
    }
    named.extend(files.pieces.values().chain(files.selections.values()).filter_map(|p| p.file.clone()));
    let size = |name: &String| there.get(name).copied().unwrap_or(0);
    let own: u64 = named.iter().map(size).sum();
    let previous = files.previous.get_or_insert_with(|| {
        let save = super::history_named_in(&dir.join(crate::previous::FOLDER));
        save.map_or_else(Vec::new, |save| named_by(&at, &save))
    });
    let theirs: u64 = previous.iter().filter(|name| !named.contains(*name)).map(size).sum();
    if own + theirs > most() {
        previous.clear();
    }
    named.extend(previous.iter().cloned());
    for name in there.keys().filter(|name| !named.contains(*name)) {
        let _ = fs::remove_file(at.join(name));
    }
}

/// A save of the art into `dir` found the storage full: the history kept there goes, if that makes
/// room worth it (the artwork opens without it until a save has room for one again). True if it did.
pub(super) fn let_go(dir: &Path, files: &mut HistoryFiles) -> bool {
    let at = dir.join(FOLDER);
    let old = dir.join(OLD_FILE);
    let bytes = files_in(&at).values().sum::<u64>() + fs::metadata(&old).map_or(0, |m| m.len());
    if bytes < WORTH_LETTING_GO {
        return false;
    }
    let gone = fs::remove_dir_all(&at).is_ok() | fs::remove_file(&old).is_ok();
    *files = HistoryFiles { full: Some(Instant::now()), ..Default::default() };
    if gone {
        log::warn!("the storage is full: the artwork's undo history let go ({} KB)", bytes >> 10);
    }
    gone
}

/// What the tests turn off, each to show that it matters, and look at.
#[cfg(test)]
pub(crate) mod tests_only {
    use std::cell::Cell;
    use std::path::{Path, PathBuf};

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub(crate) enum Off {
        /// A save writes only the pieces no save before it did.
        OnlyNew,
        /// A step's pixels are kept only where they differ from what their layer has.
        OnlyWhatDiffers,
        /// Only the steps that give back all they changed are kept, and opened.
        OnlyWholeSteps,
        /// That, and a layer's plugin data held against a step read back without it.
        NothingHeld,
    }

    thread_local! {
        /// This thread's saves keep so much of a history at the most.
        pub(crate) static MOST_HERE: Cell<Option<u64>> = const { Cell::new(None) };
        pub(crate) static OFF: Cell<Option<Off>> = const { Cell::new(None) };
    }

    pub(super) fn is_off(what: Off) -> bool {
        OFF.get() == Some(what)
    }

    /// The files of the histories the artwork in `dir` and its kept version name.
    pub(crate) fn named(dir: &Path) -> Vec<PathBuf> {
        let at = dir.join(super::FOLDER);
        let saves = [dir.to_path_buf(), dir.join(crate::previous::FOLDER)].map(|d| super::super::history_named_in(&d));
        let names = saves.into_iter().flatten().flat_map(|save| super::named_by(&at, &save));
        names.map(|n| at.join(n)).collect()
    }

    /// The files of the steps to undo, the oldest first.
    pub(crate) fn undo_files(dir: &Path) -> Vec<PathBuf> {
        let at = dir.join(super::FOLDER);
        let Some(save) = super::super::history_named_in(dir) else { return Vec::new() };
        let bytes = std::fs::read(at.join(super::index_name(&save))).unwrap();
        let (index, _) = super::decode::<super::Index>(super::INDEX, &bytes).unwrap();
        index.canvas.undo.iter().map(|n| at.join(n)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(key: u64, raw: u64, needs: &[(u64, u64)]) -> StepNow {
        let needs = needs.iter().map(|&(id, key)| (LayerId(id), key)).collect();
        StepNow { key, raw, changes: vec![LayerId(1)], needs }
    }

    fn history(undo: Vec<StepNow>, redo: Vec<StepNow>, layers: &[(u64, u64)]) -> HistoryNow {
        let layers = layers.iter().map(|&(id, key)| (LayerId(id), key)).collect();
        HistoryNow { steps_made: 9, next_plane: 0, undo, redo, layers, stores: Vec::new() }
    }

    /// The steps nearest to now win, whole ones with the layers they need, in both directions alike;
    /// nothing beyond one that doesn't fit, nor across a crop unless all on this side of it is kept.
    #[test]
    fn the_steps_nearest_to_now_are_kept_whole_within_the_bound() {
        let raw = |_: u64, raw: u64| raw;
        // a layer 10 x 10: 400 bytes
        let undo = vec![step(1, 100, &[]), step(2, 100, &[(7, 70)]), step(3, 100, &[]), step(4, 100, &[(7, 70)])];
        let now = Now { size: (10, 10), canvas: history(undo, vec![step(5, 100, &[])], &[]), crop: None, whole: EVERY };
        let kept = |most| now.choose(most, raw).canvas;
        assert_eq!(kept(10_000), Steps { undo: 4, redo: 1 });
        // (the layer step 4 needs is counted once, for step 2 as well)
        assert_eq!(kept(900), Steps { undo: 4, redo: 1 });
        assert_eq!(kept(899), Steps { undo: 3, redo: 1 });
        assert_eq!(kept(600), Steps { undo: 1, redo: 1 });
        // step 4 without its layer is none, and none beyond it
        assert_eq!(kept(499), Steps { undo: 0, redo: 1 });
        assert_eq!(kept(0), Steps::default());
        let keys = |chosen| now.pieces(chosen).into_iter().map(|(key, _)| key).collect::<Vec<_>>();
        assert_eq!(keys(now.choose(600, raw)), [4, 70, 5]);
        assert_eq!(keys(now.choose(10_000, raw)), [4, 70, 3, 2, 1, 5]);
        // no more than give back all they changed, whatever fits
        let fewer = Now { size: now.size, canvas: now.canvas.clone(), crop: None, whole: Steps { undo: 2, redo: 0 } };
        assert_eq!(fewer.choose(10_000, raw).canvas, Steps { undo: 2, redo: 0 });
        let kept: Vec<u64> = fewer.pieces(fewer.choose(10_000, raw)).into_iter().map(|(key, _)| key).collect();
        assert_eq!(kept, [4, 70, 3]);

        let across = history(vec![step(21, 100, &[])], Vec::new(), &[(1, 30), (2, 31)]);
        let mut document = Document::new(10, 10);
        document.add_layer();
        let crop = |redo_after| CropNow {
            document: Box::new(document.clone()),
            canvas: across.clone(),
            redo_after,
            whole: Some(EVERY),
        };
        let undo = vec![step(1, 100, &[]), step(2, 100, &[])];
        let canvas = history(undo, vec![step(5, 100, &[])], &[]);
        let mut now = Now { size: (10, 10), canvas, crop: Some(crop(None)), whole: EVERY };
        assert_eq!(now.choose(1200, raw).crop, Some(Steps { undo: 1, redo: 0 }));
        assert_eq!(now.choose(1199, raw).crop, Some(Steps::default()), "its layers, and no step of it");
        assert_eq!(now.choose(1099, raw).crop, None, "nothing without its layers");
        assert_eq!(now.choose(250, raw), Chosen { canvas: Steps { undo: 1, redo: 1 }, crop: None });
        // across a crop undone, past every step to redo
        now.crop = Some(crop(Some(9)));
        assert!(now.choose(1200, raw).crop.is_some());
        // not across a crop whose canvas can't be kept whole, nor past a step that can't be
        now.crop = Some(CropNow { whole: None, ..crop(Some(9)) });
        assert_eq!(now.choose(1200, raw).crop, None);
        now.crop = Some(CropNow { whole: Some(Steps::default()), ..crop(None) });
        assert_eq!(now.choose(1200, raw).crop, Some(Steps::default()));
        now.whole = Steps { undo: 1, redo: 1 };
        assert_eq!(now.choose(1200, raw), Chosen { canvas: Steps { undo: 1, redo: 1 }, crop: None });
    }

    #[test]
    fn a_file_cut_short_damaged_or_of_another_kind_is_none() {
        let pixels = Pixels::bytes(&[3; 500]);
        let step = kept::Step {
            made: 4,
            name: Some("Stroke".to_owned()),
            doc: Some(Box::new(Document::new(20, 10))),
            pixels: vec![kept::Region { layer: LayerId(1), rect: [1, 2, 11, 7], pixels: pixels.clone() }],
            selection: Some(kept::Selection::Mask(Pixels::bytes(&[255; 200]))),
            flip: None,
            stores: vec![(LayerId(1), Some(kept::Store { kind: 1, planes: vec![LayerId(5), LayerId(6)] }))],
        };
        let file = step_file(&step).unwrap();
        let back = step_of(&file).unwrap();
        assert_eq!((back.made, back.name.as_deref(), back.doc.as_deref()), (4, Some("Stroke"), step.doc.as_deref()));
        assert_eq!(back.pixels[0].rect, [1, 2, 11, 7]);
        assert_eq!(back.pixels[0].pixels.0, pixels.0);
        assert!(matches!(&back.selection, Some(kept::Selection::Mask(m)) if m.unpack(200) == Some(vec![255; 200])));
        assert_eq!(back.stores.len(), 1);
        for cut in 0..file.len() {
            assert!(step_of(&file[..cut]).is_none(), "cut at {cut}");
        }
        for at in 0..file.len() {
            let mut wrong = file.clone();
            wrong[at] ^= 0x10;
            assert!(step_of(&wrong).is_none(), "changed at {at}");
        }
        assert!(pixels_of(LAYER, &file).is_none());
        assert!(pixels_of(COVERAGE, &pixels_file(LAYER, &pixels).unwrap()).is_none());
        assert!(step_of(&vec![0; file.len()]).is_none());
    }
}
