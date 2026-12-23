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
//! layer's data, paint kept off the canvas), so each step's file names what of those the step gives
//! back (`gives.rs`), and holds what of a layer's data no step nearer has. A step written before
//! that is opened only if it leaves nothing out ([`whole_steps`]): undone as read, it left the layer
//! without its items, and the next save wrote that. An index whose steps name any of it is of
//! [`VERSION`], which the versions before don't open: they would undo such steps without it.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use procraft_engine::canvas_history::{self as kept, Pixels, Rows, Small};
use procraft_engine::document::{Document, LayerId};
use procraft_engine::outside::Paint;
use procraft_gpu::{
    Canvas, Gpu, GpuError, HistoryKept, HistoryNow, HistoryPiece, PendingPiece, PiecePixels, PieceReads, StepNow,
    fresh_history_key,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::{MobileError, State};

use super::{cut_short, file_error};

mod gives;
pub(crate) use gives::Waiting;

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
/// The most a step's file holds of layers' data, and a file of a layer's data whole, bytes unpacked:
/// what a few layers may hold.
const HERE_MOST: usize = 4 * crate::plugin_layers::MOST_DATA;
/// The most a file says of itself, bytes of JSON: a document and names, far below it.
const SAYS_MOST: usize = 64 << 20;
/// The most steps an index names: a canvas keeps far fewer.
const STEPS_MOST: usize = 1024;

/// An index some of whose steps give back what their documents and pixels leave out.
const VERSION: u32 = 3;
/// One with no such step, as every version since 0.0.9 opens it.
const PLAIN_VERSION: u32 = 2;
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
    /// And the plugins' layers with the hashes of their data.
    #[serde(default)]
    data: Vec<(LayerId, u64)>,
    canvas: Side,
    crop: Option<CropSide>,
    /// The files that hold what steps give back whole (paint kept off the canvas, the data of a
    /// layer of the canvas across a crop), each by the hash of what it holds.
    #[serde(default)]
    held: Vec<(u64, String)>,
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
    /// What the document is written without; none in an index written before that was named.
    #[serde(default)]
    gives: Option<CropLists>,
}

/// What the document of the canvas across a crop holds that it is written without, by the hashes
/// of the files that hold it ([`Index::held`]): each plugin's layer's data (none: it has none), and
/// the paint kept off the canvas.
#[derive(Clone, Default, Serialize, Deserialize)]
struct CropLists {
    data: Vec<(LayerId, Option<u64>)>,
    outside: Vec<(LayerId, u64)>,
}

impl Index {
    /// The files it names.
    fn files(&self) -> impl Iterator<Item = &String> {
        let sides = std::iter::once(&self.canvas).chain(self.crop.as_ref().map(|c| &c.canvas));
        sides
            .flat_map(|s| s.undo.iter().chain(&s.redo).chain(&s.selection).chain(s.layers.iter().map(|(_, name)| name)))
            .chain(self.held.iter().map(|(_, name)| name))
    }
}

/// What each file begins with; the byte after it is its kind's.
const MAGIC: &[u8; 7] = b"PCHIST2";
const INDEX: u8 = b'i';
const STEP: u8 = b's';
const LAYER: u8 = b'l';
const COVERAGE: u8 = b'c';
const PAINT: u8 = b'o';
const DATA: u8 = b'd';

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
    let json = Some(u32::from_le_bytes(*json) as usize).filter(|json| *json <= SAYS_MOST)?;
    let json = miniz_oxide::inflate::decompress_to_vec_with_limit(packed, json).ok()?;
    Some((serde_json::from_slice(&json).ok()?, parts))
}

/// What a step's file says of itself: the step as `kept::Step` is written, field for field (the
/// files written before have just those), its pixels and mask as the lengths of the file's parts,
/// and what the step gives back besides (none in a file written before steps named that), whose
/// bytes are the file's last part.
#[derive(Serialize, Deserialize)]
struct StepSays {
    made: u64,
    name: Option<String>,
    doc: Option<Box<Document>>,
    pixels: Vec<kept::Region<usize>>,
    selection: Option<kept::Selection<usize>>,
    flip: Option<(Vec<LayerId>, bool)>,
    stores: Vec<(LayerId, Option<kept::Store>)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    gives: Option<gives::Lists>,
    /// How long the bytes those are built from are: the file's last part is them deflated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    here: Option<u64>,
}

/// `bytes` deflated, for a file's part that isn't pixels (a layer's data).
fn deflated(bytes: &[u8]) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec(bytes, 6)
}

/// What [`deflated`] made `packed` from, `length` bytes; none if it isn't that.
fn inflated(packed: &[u8], length: u64) -> Option<Vec<u8>> {
    let length = usize::try_from(length).ok().filter(|length| *length <= HERE_MOST)?;
    let bytes = miniz_oxide::inflate::decompress_to_vec_with_limit(packed, length).ok()?;
    (bytes.len() == length).then_some(bytes)
}

fn step_file(step: &kept::Step, gives: Option<&gives::Read>) -> Result<Vec<u8>, String> {
    let mut parts: Vec<&[u8]> = step.pixels.iter().map(|r| r.pixels.0.as_slice()).collect();
    let says = StepSays {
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
        gives: gives.map(|g| g.lists.clone()),
        here: gives.map(|g| g.here.len() as u64),
    };
    if let Some(kept::Selection::Mask(mask)) = &step.selection {
        parts.push(&mask.0);
    }
    let here = gives.map(|g| deflated(&g.here));
    if let Some(here) = &here {
        parts.push(here);
    }
    encode(STEP, &says, &parts)
}

fn step_of(bytes: &[u8]) -> Option<(kept::Step, Option<gives::Read>)> {
    let (says, mut parts) = decode::<StepSays>(STEP, bytes)?;
    let mut part = |len: usize| {
        let (part, rest) = parts.split_at_checked(len)?;
        parts = rest;
        Some(Pixels(Arc::new(part.to_vec())))
    };
    let StepSays { made, name, doc, pixels, selection, flip, stores, gives, here } = says;
    let pixels = pixels
        .into_iter()
        .map(|r| Some(kept::Region { layer: r.layer, rect: r.rect, pixels: part(r.pixels)? }))
        .collect::<Option<_>>()?;
    let selection = match selection {
        Some(kept::Selection::Mask(len)) => Some(kept::Selection::Mask(part(len)?)),
        Some(kept::Selection::Clear) => Some(kept::Selection::Clear),
        None => None,
    };
    let gives = match gives {
        Some(lists) => Some(gives::Read { lists, here: inflated(parts, here?)? }),
        None => None,
    };
    Some((kept::Step { made, name, doc, pixels, selection, flip, stores }, gives))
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
    /// The plugins' layers' data it goes with, by its hashes.
    data: Vec<(LayerId, u64)>,
    /// As read, until [`ProjectHistory::keep_whole`]: what the steps' files name of what they give
    /// back, by the steps' keys, and what its files hold by its hash.
    read: HashMap<u64, gives::Read>,
    held: HashMap<u64, Vec<u8>>,
    /// Those of its canvas's steps that wait for their layers' data (see `gives.rs`).
    waiting: Vec<Arc<Waiting>>,
    /// The keys of its canvas's steps written before steps named what they give back.
    unlisted: HashSet<u64>,
}

/// The canvas on the other side of a crop, as it was opened, until it is gone back to.
#[derive(Clone)]
pub(crate) struct CropHistory {
    document: Box<Document>,
    canvas: HistoryKept,
    pub(crate) redo_after: Option<u64>,
    /// What its document is written without, as the index named it (none: one written before).
    gives: Option<CropLists>,
    waiting: Vec<Arc<Waiting>>,
}

impl ProjectHistory {
    pub(crate) fn steps_made(&self) -> u64 {
        self.canvas.steps_made
    }

    /// Every document it keeps, the crop's other side's with them.
    pub(crate) fn documents(&self) -> impl Iterator<Item = &Document> {
        documents_of(&self.canvas).chain(self.crop.iter().flat_map(CropHistory::documents))
    }

    /// Its steps given what their files leave out (see `gives.rs`), `doc` being the artwork's
    /// document as it opens, with its plugins' layers' data and the paint kept off the canvas: only
    /// those that hold up are kept, each stack from the nearest to now. A layer's data is not put
    /// together here: that waits until undo reaches its step ([`State::ready_step`]). The canvas
    /// across a crop goes with a step on this side of it, and where its own document can't be made
    /// whole.
    pub(super) fn keep_whole(&mut self, doc: &Document) {
        let (mut read, held) = (std::mem::take(&mut self.read), std::mem::take(&mut self.held));
        let hash = |id: &LayerId| {
            let plugin = doc.layer(*id)?.plugin.as_ref()?;
            Some(super::pixels_hash(plugin.data.as_deref().map_or(&[][..], Vec::as_slice)))
        };
        if self.data.iter().any(|(id, saved)| hash(id).is_some_and(|now| now != *saved)) {
            log::warn!("undo history does not match the saved layers' data");
            self.canvas.keep_nearest(0, 0);
            self.crop = None;
            return;
        }
        fn cut(
            kept: &mut HistoryKept,
            doc: &Document,
            read: &mut HashMap<u64, gives::Read>,
            held: &HashMap<u64, Vec<u8>>,
        ) -> (Steps, gives::Resolved) {
            let all = Steps { undo: kept.undo.len(), redo: kept.redo.len() };
            let found = gives::resolve(kept, doc, read, &mut gives::Held::new(held, doc));
            kept.keep_nearest(found.kept.undo, found.kept.redo);
            (Steps { undo: all.undo - kept.undo.len(), redo: all.redo - kept.redo.len() }, found)
        }
        let (gone, found) = cut(&mut self.canvas, doc, &mut read, &held);
        (self.waiting, self.unlisted) = (found.waiting, found.unlisted);
        let reached = |c: &CropHistory| if c.redo_after.is_none() { gone.undo == 0 } else { gone.redo == 0 };
        let across = self.crop.as_mut().map(|c| reached(c) && c.whole_document(&held));
        if across == Some(false) {
            self.crop = None;
        }
        let beyond = self.crop.as_mut().map(|c| {
            let (gone, found) = cut(&mut c.canvas, &c.document, &mut read, &held);
            c.waiting = found.waiting;
            gone
        });
        let beyond = beyond.unwrap_or_default();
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
    /// Its document given what the index leaves out of it, from what the history's files hold;
    /// false where that isn't all there. One written before that was named is whole only if it
    /// leaves nothing out ([`kept_whole`]).
    fn whole_document(&mut self, held: &HashMap<u64, Vec<u8>>) -> bool {
        let Some(lists) = &self.gives else { return kept_whole(&self.document) };
        let mut held = gives::Held::new(held, &self.document);
        let mut plugins = self.document.layers().iter().filter(|l| l.plugin.is_some());
        if !plugins.all(|l| lists.data.iter().any(|(layer, _)| *layer == l.id)) {
            return false;
        }
        let data = |(id, hash): &(LayerId, Option<u64>)| match hash {
            Some(hash) => Some((*id, Some(held.data(*hash)?))),
            None => Some((*id, None)),
        };
        let Some(data) = lists.data.iter().map(data).collect::<Option<Vec<_>>>() else { return false };
        let paint = lists.outside.iter().map(|(id, hash)| Some((*id, held.paint(*hash)?)));
        let Some(paint) = paint.collect::<Option<Vec<_>>>() else { return false };
        for (id, data) in data {
            self.document.set_plugin_data(id, data);
        }
        for (id, paint) in paint {
            self.document.set_outside(id, Some(paint));
        }
        true
    }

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
    /// What steps give back whole ([`Index::held`]), by its hashes.
    held: HashMap<u64, OnDisk>,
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
pub(crate) fn read(dir: &Path, save: &str) -> Option<(ProjectHistory, HistoryFiles)> {
    let at = dir.join(FOLDER);
    let index = fs::read(at.join(index_name(save)))
        .ok()
        .and_then(|bytes| decode::<Index>(INDEX, &bytes).map(|(index, _)| index))
        .filter(|index| index.version == VERSION || index.version == PLAIN_VERSION);
    let Some(index) = index else {
        log::warn!("opening without undo history: its index is missing or damaged");
        return None;
    };
    // a save names each step's file once, and no more than a canvas keeps
    let sides = || std::iter::once(&index.canvas).chain(index.crop.as_ref().map(|c| &c.canvas));
    let steps = || sides().flat_map(|side| side.undo.iter().chain(&side.redo));
    let mut once = HashSet::new();
    if steps().count() > STEPS_MOST || !steps().all(|name| once.insert(name)) {
        log::warn!("opening without undo history: its index names a step twice, or too many");
        return None;
    }
    // (their names are our own: none reaches out of the folder)
    let names: Vec<&String> = index.files().filter(|name| !name.contains(['/', '\\', ':'])).collect();
    let read = procraft_engine::par::side_by_side(&names, |name| fs::read(at.join(name.as_str())).ok());
    let files: HashMap<&String, Vec<u8>> =
        names.iter().zip(read).filter_map(|(name, bytes)| Some((*name, bytes??))).collect();
    let mut on_disk = HistoryFiles::default();
    let mut lists = HashMap::new();
    let (canvas, _) = side_of(&index.canvas, &files, &mut on_disk, &mut lists)?;
    let undo_whole = canvas.undo.len() == index.canvas.undo.len();
    let redo_whole = canvas.redo.len() == index.canvas.redo.len();
    // (the canvas across a crop comes after every step on this side of it, and is nothing without
    // its layers, which no other file has)
    let crop = index.crop.as_ref().filter(|c| if c.redo_after.is_none() { undo_whole } else { redo_whole });
    let crop = crop.and_then(|c| {
        let (canvas, lost) = side_of(&c.canvas, &files, &mut on_disk, &mut lists)?;
        let whole = !c.document.pixel_layer_ids().any(|id| lost.contains(&id));
        let (document, redo_after, gives) = (c.document.clone(), c.redo_after, c.gives.clone());
        whole.then(|| CropHistory { document, canvas, redo_after, gives, waiting: Vec::new() })
    });
    // what steps give back whole, each file only if it holds what its hash says
    let mut held = HashMap::new();
    for (hash, name) in &index.held {
        let Some(bytes) = files.get(name) else { continue };
        let paint = || decode::<()>(PAINT, bytes).map(|(_, part)| part.to_vec());
        let data = || decode::<u64>(DATA, bytes).and_then(|(length, part)| inflated(part, length));
        if let Some(part) = paint().or_else(data).filter(|part| super::pixels_hash(part) == *hash) {
            held.insert(*hash, part);
            on_disk.held.insert(*hash, OnDisk { file: Some(name.clone()), bytes: bytes.len() as u64 });
        }
    }
    log::info!(
        "opened with {} undo and {} redo steps kept, {} KB",
        canvas.undo.len(),
        canvas.redo.len(),
        files.values().map(Vec::len).sum::<usize>() >> 10
    );
    let (hashes, data) = (index.hashes.clone(), index.data.clone());
    let (waiting, unlisted) = (Vec::new(), HashSet::new());
    Some((ProjectHistory { canvas, crop, hashes, data, read: lists, held, waiting, unlisted }, on_disk))
}

/// A canvas's part of an index read from its `files`, noted in `on_disk`, with the layers that
/// couldn't be (the steps that need them left out).
fn side_of(
    side: &Side,
    files: &HashMap<&String, Vec<u8>>,
    on_disk: &mut HistoryFiles,
    lists: &mut HashMap<u64, gives::Read>,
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
            let Some((step, gives)) = step_of(bytes) else { break };
            let key = note(name, bytes);
            lists.extend(gives.map(|gives| (key, gives)));
            read.push((key, step));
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
        Some(name) => {
            let read = files.get(name).and_then(|bytes| pixels_of(COVERAGE, bytes));
            if read.is_none() {
                log::warn!("opening without undo history: its selection's file is missing or damaged");
            }
            Some(read?)
        }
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
        CropHistory { document, canvas: side(canvas), redo_after, gives: None, waiting: Vec::new() }
    });
    Some(ProjectHistory {
        canvas: side(old.canvas),
        crop,
        hashes: old.layers,
        data: Vec::new(),
        read: HashMap::new(),
        held: HashMap::new(),
        waiting: Vec::new(),
        unlisted: HashSet::new(),
    })
}

/// The undo history saved in `dir` with the artwork file naming `save` (`old`: as a version up to
/// 0.0.9 saved it, see [`read_old`]), and the files it is in (none of an earlier version's, which
/// the first save writes anew).
fn read_either(dir: &Path, save: &str, old: bool) -> (Option<ProjectHistory>, Option<HistoryFiles>) {
    if old {
        return (read_old(dir, save), None);
    }
    read(dir, save).map_or((None, None), |(history, files)| (Some(history), Some(files)))
}

#[cfg(test)]
std::thread_local! {
    /// A test's hold on the next undo history read begun on this thread: it waits for a word on
    /// this (5 s at most) before it reads.
    pub(crate) static READ_HELD: std::cell::RefCell<Option<std::sync::mpsc::Receiver<()>>> =
        const { std::cell::RefCell::new(None) };
}

/// The undo history of an artwork being opened, read on a thread of its own: 15 MB of it took 150
/// to 270 ms to read, which the artwork's opening (and so the making of its canvas, and the
/// reading of the brushes) waited for before anything else (#564). Whatever wants it (its canvas
/// made, a save before then, the session's count of edits) waits for it, never under a lock the
/// reading takes: it takes none but its own. Only the steps that give back all they changed are in
/// it, however late it comes ([`HistoryBegun`]).
pub(crate) struct HistoryReading {
    read: std::sync::Mutex<Option<HistoryRead>>,
    done: std::sync::Condvar,
}

/// What [`HistoryReading`] read.
struct HistoryRead {
    /// The history (none if it can't be, as [`read`] says), until taken.
    history: Option<Arc<ProjectHistory>>,
    /// The steps it made.
    steps: u64,
    /// The files it is in, until taken.
    files: Option<HistoryFiles>,
}

/// A [`HistoryReading`] begun, that nothing can wait for or have before it is told the artwork's
/// document as it opens ([`HistoryBegun::whole_for`]): which steps give back all they changed is
/// known only with that ([`ProjectHistory::keep_whole`]).
pub(super) struct HistoryBegun {
    reading: Arc<HistoryReading>,
    /// Where the thread reading it waits for the document (dropped, it ends: nothing wants it).
    document: std::sync::mpsc::Sender<Document>,
    /// What to read, where no thread could be had for it.
    unread: Option<(PathBuf, String, bool)>,
}

impl HistoryBegun {
    /// The reading, of the steps that give back all they changed: `doc` is the artwork's document
    /// as it opens, with its plugins' layers' data and the paint kept off the canvas.
    pub(super) fn whole_for(self, doc: &Document) -> Arc<HistoryReading> {
        match self.unread {
            Some((dir, save, old)) => self.reading.put_whole(read_either(&dir, &save, old), doc),
            // (its thread waits for this once it has read it, and ends only after)
            None => {
                let _ = self.document.send(doc.clone());
            }
        }
        self.reading
    }
}

impl HistoryReading {
    /// Begins reading the undo history saved in `dir` with the artwork file naming `save` (`old`:
    /// as a version up to 0.0.9 saved it).
    pub(super) fn begin(dir: &Path, save: String, old: bool) -> HistoryBegun {
        let reading = Arc::new(HistoryReading { read: std::sync::Mutex::new(None), done: std::sync::Condvar::new() });
        let (document, opened) = std::sync::mpsc::channel::<Document>();
        let (on, at, named) = (Arc::clone(&reading), dir.to_path_buf(), save.clone());
        // (what a test has turned off is its thread's own)
        #[cfg(test)]
        let (off, held) = (tests_only::OFF.get(), READ_HELD.with(|h| h.borrow_mut().take()));
        let spawned = std::thread::Builder::new().name("procraft-history-read".to_owned()).spawn(move || {
            #[cfg(test)]
            tests_only::OFF.set(off);
            #[cfg(test)]
            if let Some(held) = held {
                let _ = held.recv_timeout(std::time::Duration::from_secs(5));
            }
            // (a panic reading it is a history that can't be read: the artwork opens without it)
            let read = std::panic::catch_unwind(|| read_either(&at, &named, old)).unwrap_or((None, None));
            if let Ok(doc) = opened.recv() {
                on.put_whole(read, &doc);
            }
        });
        HistoryBegun { reading, document, unread: spawned.is_err().then(|| (dir.to_path_buf(), save, old)) }
    }

    /// What was read put here, only the steps of it that give back all they changed (`doc`: see
    /// [`HistoryBegun::whole_for`]); none of them if that can't be told.
    fn put_whole(&self, (history, files): (Option<ProjectHistory>, Option<HistoryFiles>), doc: &Document) {
        let whole = std::panic::AssertUnwindSafe(|| {
            history.map(|mut history| {
                history.keep_whole(doc);
                history
            })
        });
        self.put((std::panic::catch_unwind(whole).unwrap_or(None), files));
    }

    fn put(&self, (history, files): (Option<ProjectHistory>, Option<HistoryFiles>)) {
        let steps = history.as_ref().map_or(0, ProjectHistory::steps_made);
        *self.lock() = Some(HistoryRead { history: history.map(Arc::new), steps, files });
        self.done.notify_all();
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<HistoryRead>> {
        self.read.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Waits until it is read; then `f` of it.
    fn when_read<T>(&self, f: impl FnOnce(&mut HistoryRead) -> T) -> T {
        let mut read = self.lock();
        loop {
            if let Some(read) = read.as_mut() {
                return f(read);
            }
            read = self.done.wait(read).unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }

    /// The history, once read (none if it couldn't be, or was taken).
    pub(crate) fn history(&self) -> Option<Arc<ProjectHistory>> {
        self.when_read(|read| read.history.clone())
    }

    /// The history, once read, taken (none after).
    pub(crate) fn take(&self) -> Option<Arc<ProjectHistory>> {
        self.when_read(|read| read.history.take())
    }

    /// The steps the history made, once read (none: 0).
    pub(crate) fn steps(&self) -> u64 {
        self.when_read(|read| read.steps)
    }

    /// The files the history is in, once read, taken (none after, and none of an earlier version's).
    pub(super) fn take_files(&self) -> Option<HistoryFiles> {
        self.when_read(|read| read.files.take())
    }

    /// Whether it is read.
    #[cfg(test)]
    pub(crate) fn is_read(&self) -> bool {
        self.lock().is_some()
    }
}

/// The whole history as it is now, its pixels left out.
struct Now {
    size: (u32, u32),
    canvas: HistoryNow,
    crop: Option<CropNow>,
    /// How many of the canvas's steps may be kept at the most: those that give back all they
    /// change ([`gives::of`]).
    whole: Steps,
    /// What its steps give back that their documents and pixels are written without.
    gives: gives::SideGives,
    extra: Extra,
    /// The paint off the canvas of that, named as the save writes ([`Now::name_paint`]).
    named: Named,
}

/// What steps give back whole in files of the history's own, as pieces counted into what it may
/// take, each with its bytes: of each step by its key, and of the document across a crop; `keys`
/// tells them from the others.
#[derive(Default)]
struct Extra {
    steps: HashMap<u64, Vec<(u64, u64)>>,
    crop: Vec<(u64, u64)>,
    keys: HashSet<u64>,
}

/// The paint kept off the canvas the steps give back, by its hashes: each step's by its key, the
/// document's own, that of the document across a crop, and the paint itself.
#[derive(Default)]
struct Named {
    steps: HashMap<u64, Vec<(LayerId, u64)>>,
    top: Vec<(LayerId, u64)>,
    crop_top: Vec<(LayerId, u64)>,
    paint: HashMap<u64, Arc<Paint>>,
}

/// The canvas across a crop.
struct CropNow {
    document: Box<Document>,
    canvas: HistoryNow,
    redo_after: Option<u64>,
    /// How many of its steps may be kept at the most; none where it can't be kept itself (paint its
    /// document keeps off the canvas can't be read).
    whole: Option<Steps>,
    gives: gives::SideGives,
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

/// Whether a test has what holds back the steps written before they named what they give back
/// turned off.
fn rule_off() -> bool {
    #[cfg(test)]
    if tests_only::is_off(tests_only::Off::OnlyWholeSteps) || tests_only::is_off(tests_only::Off::NothingHeld) {
        return true;
    }
    false
}

/// Whether `doc` is all there as a step's file or the index kept it before they named what it is
/// written without: a plugin's layer's data and paint kept off the canvas are in files of the
/// artwork's own, which hold what the artwork has now.
fn kept_whole(doc: &Document) -> bool {
    rule_off() || !doc.layers().iter().any(|l| l.plugin.is_some() || l.outside.is_some())
}

/// How many of a stack's steps give back all they changed once they are read back from their files,
/// counted from the nearest to now: `steps` in that order, each the document it puts back (none: it
/// changes pixels only) and the layers whose pixels it changes; `doc` the document they are applied
/// to. A step that puts a document back gives back all of it only if that is whole as written
/// ([`kept_whole`]), and takes the paint the layers keep off the canvas now with it; one that
/// changes a plugin's layer's pixels leaves the layer's items as they are, to be drawn again later.
/// None beyond such a step is counted: it is undone only once those nearer are. The rule for steps
/// written before they named what they give back, as `gives::resolve` applies it to those read.
#[cfg(test)]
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
#[cfg(test)]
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
struct Room<'a, F> {
    most: u64,
    taken: u64,
    counted: HashSet<u64>,
    size: F,
    /// What steps take besides their own files and the layers they need, by their keys.
    extra: &'a HashMap<u64, Vec<(u64, u64)>>,
}

impl<F: Fn(u64, u64) -> u64> Room<'_, F> {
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
        let extra = self.extra;
        step.is_some_and(|s| self.takes(pieces_of(s, layer).chain(extra.get(&s.key).into_iter().flatten().copied())))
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
    /// The history of a canvas `size`, with the one across a crop: `whole` and `gives` as
    /// [`gives::of`] tells them of `canvas`.
    fn new(size: (u32, u32), canvas: HistoryNow, crop: Option<CropNow>, whole: Steps, gives: gives::SideGives) -> Now {
        let mut extra = Extra::default();
        let mut seen: Vec<(*const Paint, u64)> = Vec::new();
        let mut piece = |paint: &Arc<Paint>| {
            let at = Arc::as_ptr(paint);
            let known = seen.iter().find(|(known, _)| *known == at).map(|(_, key)| *key);
            let key = known.unwrap_or_else(|| {
                seen.push((at, fresh_history_key()));
                seen.last().map_or(0, |(_, key)| *key)
            });
            (key, paint.bytes())
        };
        // (the artwork's own files hold what its document has)
        let own: Vec<*const Paint> = gives.top.outside.iter().map(|(_, paint)| Arc::as_ptr(paint)).collect();
        let none = Vec::new();
        let sides = [Some((&gives, &own)), crop.as_ref().map(|c| (&c.gives, &none))];
        for (side, own) in sides.into_iter().flatten() {
            for (step, given) in &side.steps {
                let theirs = given.outside.iter().filter(|(_, paint)| !own.contains(&Arc::as_ptr(paint)));
                let pieces: Vec<(u64, u64)> = theirs.map(|(_, paint)| piece(paint)).collect();
                if !pieces.is_empty() {
                    extra.steps.insert(*step, pieces);
                }
            }
        }
        if let Some(crop) = &crop {
            let data = crop.gives.top.data.iter().filter_map(|(_, data)| data.as_ref());
            extra.crop = data.map(|data| (fresh_history_key(), data.bytes().len() as u64)).collect();
            extra.crop.extend(crop.gives.top.outside.iter().map(|(_, paint)| piece(paint)));
        }
        extra.keys = extra.steps.values().flatten().chain(&extra.crop).map(|(key, _)| *key).collect();
        Now { size, canvas, crop, whole, gives, extra, named: Named::default() }
    }

    /// Names by its hash the paint kept off the canvas the steps give back, read back from the GPU
    /// by now or waited for: a step whose paint can't be read isn't kept, nor those beyond it, nor
    /// the canvas across a crop whose document's can't be.
    fn name_paint(&mut self) {
        fn hashes(given: &gives::Gives, paint: &mut HashMap<u64, Arc<Paint>>) -> Option<Vec<(LayerId, u64)>> {
            let mut out = Vec::new();
            for (id, kept) in &given.outside {
                match kept.hash(super::pixels_hash) {
                    Ok(Some(hash)) => {
                        paint.insert(hash, Arc::clone(kept));
                        out.push((*id, hash));
                    }
                    Ok(None) => {}
                    Err(_) => return None,
                }
            }
            Some(out)
        }
        fn side(now: &HistoryNow, gives: &gives::SideGives, whole: &mut Steps, named: &mut Named) {
            for (stack, whole) in [(&now.undo, &mut whole.undo), (&now.redo, &mut whole.redo)] {
                for (n, step) in stack.iter().rev().enumerate().take(*whole) {
                    let Some(given) = gives.steps.get(&step.key) else { continue };
                    match hashes(given, &mut named.paint) {
                        Some(of) if of.is_empty() => {}
                        Some(of) => {
                            named.steps.insert(step.key, of);
                        }
                        None => {
                            *whole = n;
                            break;
                        }
                    }
                }
            }
        }
        let mut named = Named::default();
        side(&self.canvas, &self.gives, &mut self.whole, &mut named);
        named.top = hashes(&self.gives.top, &mut HashMap::new()).unwrap_or_default();
        if let Some(crop) = &mut self.crop {
            match hashes(&crop.gives.top, &mut named.paint) {
                Some(top) => {
                    named.crop_top = top;
                    if let Some(whole) = &mut crop.whole {
                        side(&crop.canvas, &crop.gives, whole, &mut named);
                    }
                }
                None => crop.whole = None,
            }
        }
        self.named = named;
    }

    fn is_empty(&self) -> bool {
        self.canvas.undo.is_empty() && self.canvas.redo.is_empty() && self.crop.is_none()
    }

    /// The steps nearest to now that come to `most` bytes or less, whole, as [`Room`] counts them;
    /// the canvas across a crop only where every step on this side of it is kept.
    fn choose(&self, most: u64, size: impl Fn(u64, u64) -> u64) -> Chosen {
        let size = |key: u64, raw: u64| if self.extra.keys.contains(&key) { raw } else { size(key, raw) };
        let mut room = Room { most, taken: 0, counted: HashSet::new(), size, extra: &self.extra.steps };
        let canvas = room.steps(&self.canvas, layer_bytes(self.size), self.whole);
        let crop = self.crop.as_ref().filter(|c| match c.redo_after {
            None => canvas.undo == self.canvas.undo.len(),
            Some(_) => canvas.redo == self.canvas.redo.len(),
        });
        let crop = crop.and_then(|c| {
            let (layer, whole) = (layer_bytes(c.size()), c.whole?);
            let own = c.canvas.layers.iter().map(|(_, key)| (*key, layer));
            let layers = room.takes(own.chain(self.extra.crop.iter().copied()));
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
        files.held.retain(|_, p| here(p));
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
        let by = |waiting: &[Arc<Waiting>]| -> gives::WaitingBy {
            waiting.iter().map(|w| ((w.made, w.undo), Arc::clone(w))).collect()
        };
        let unchanged = gives::Changed::new();
        let across = |c: &CropHistory| {
            let canvas = c.canvas.now(&c.document);
            let (documents, numbers) = (c.canvas.step_documents(), c.canvas.step_numbers());
            let (gives, whole) = gives::of(&c.document, &canvas, documents, numbers, &unchanged, &by(&c.waiting));
            CropNow { document: c.document.clone(), canvas, redo_after: c.redo_after, whole: Some(whole), gives }
        };
        if self.canvas.is_none() || self.gpu.is_none() {
            self.opened_history_read();
            let none = HistoryKept::default();
            let opened = self.opened_history.as_deref();
            let kept = opened.map_or(&none, |h| &h.canvas);
            let canvas = kept.now(&self.doc);
            let waiting = by(opened.map_or(&[][..], |h| &h.waiting));
            let (documents, numbers) = (kept.step_documents(), kept.step_numbers());
            let (gives, whole) = gives::of(&self.doc, &canvas, documents, numbers, &unchanged, &waiting);
            let crop = opened.and_then(|h| h.crop.as_ref()).map(across);
            return Some(Now::new(size, canvas, crop, whole, gives));
        }
        if self.scene.is_some() {
            return None;
        }
        // the changes to plugins' layers' data a canvas's steps make
        let layer_steps = &self.layer_steps;
        let changed_on = |canvas: &Canvas| {
            let mut changed = gives::Changed::new();
            for (on, made, layer, [before, after], rough) in
                layer_steps.iter().map(crate::plugin_layers::LayerStep::change)
            {
                if on == canvas.id() {
                    let data = |pieces: Option<&crate::plugin_layers::Pieces>| pieces.cloned().map(gives::Data::cut);
                    changed.entry(made).or_default().push((layer, [data(before), data(after)], rough));
                }
            }
            changed
        };
        // and those of its steps read back that wait for theirs as their files have it
        let steps_waiting = &self.steps_waiting;
        let waiting_on = |canvas: &Canvas| -> gives::WaitingBy {
            let on = steps_waiting.iter().filter(|(on, _)| *on == canvas.id());
            on.map(|(_, w)| ((w.made, w.undo), Arc::clone(w))).collect()
        };
        let canvas = self.canvas.as_deref_mut()?;
        let steps_made = canvas.steps_made();
        let now = canvas.history_now(&self.doc, false);
        let (changed, waiting) = (changed_on(canvas), waiting_on(canvas));
        let (gives, whole) =
            gives::of(&self.doc, &now, canvas.step_documents(), canvas.step_numbers(), &changed, &waiting);
        let made = |canvas: &mut Canvas, doc: &Document, redo_after: Option<u64>| {
            let now = canvas.history_now(doc, true);
            let (changed, waiting) = (changed_on(canvas), waiting_on(canvas));
            let (gives, whole) =
                gives::of(doc, &now, canvas.step_documents(), canvas.step_numbers(), &changed, &waiting);
            CropNow { document: Box::new(doc.clone()), canvas: now, redo_after, whole: Some(whole), gives }
        };
        let crop = if let Some((canvas, doc)) = &mut self.crop_undo {
            Some(made(canvas, doc, None))
        } else if let Some((canvas, doc, after)) = self.crop_redo.as_mut().filter(|(.., after)| steps_made == *after) {
            Some(made(canvas, doc, Some(*after)))
        } else {
            let opened = self.opened_crop.as_deref();
            opened.filter(|c| c.redo_after.is_none_or(|after| steps_made == after)).map(across)
        };
        Some(Now::new(size, now, crop, whole, gives))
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

    /// The undo history opened with the artwork waited for, if it is still being read, and kept
    /// as one read with it is (the canvas not made yet, a save wants it).
    fn opened_history_read(&mut self) {
        if let Some(reading) = self.history_reading.take() {
            self.opened_history = reading.take();
        }
    }

    /// The undo history opened with the artwork, waited for while it is being read; none once it
    /// is put on the canvas.
    pub(crate) fn opened_history(&self) -> Option<Arc<ProjectHistory>> {
        match &self.history_reading {
            Some(reading) => reading.history(),
            None => self.opened_history.clone(),
        }
    }

    /// The steps [`State::opened_history`] made (waited for while it is being read).
    pub(crate) fn opened_history_steps(&self) -> u64 {
        match &self.history_reading {
            Some(reading) => reading.steps(),
            None => self.opened_history.as_deref().map_or(0, ProjectHistory::steps_made),
        }
    }

    pub(crate) fn restore_opened_history(&mut self, hashes: &HashMap<LayerId, u64>) -> bool {
        let opened = match self.history_reading.take() {
            Some(reading) => reading.take(),
            None => self.opened_history.take(),
        };
        let Some(history) = opened else { return false };
        if history.hashes.iter().any(|(id, hash)| hashes.get(id) != Some(hash)) {
            log::warn!("undo history does not match the saved layers");
            return false;
        }
        let size = (self.doc.width(), self.doc.height());
        let (Some(canvas), Some(gpu)) = (self.canvas.as_deref_mut(), self.gpu.as_ref()) else { return false };
        // (the board's pictures it names: the board was told the artwork's as it opened, this not waited for)
        let pictures: Vec<u64> = history.documents().flat_map(|d| d.board.iter().map(|p| p.file)).collect();
        let ProjectHistory { canvas: mut history, crop, waiting, unlisted, .. } = Arc::unwrap_or_clone(history);
        let (undo, redo) = (history.undo.len(), history.redo.len());
        planes_from_stores(&mut history, &self.doc, &self.pending_stores, hashes, size);
        let crop = crop.filter(|c| match c.redo_after {
            None => history.undo.len() == undo,
            Some(_) => history.redo.len() == redo,
        });
        // (those written before steps named what they give back: see [`State::keep_layer_data`])
        let numbers = |steps: &[(u64, kept::Step)]| -> HashSet<u64> {
            steps.iter().filter(|(key, _)| unlisted.contains(key)).map(|(_, s)| s.made).collect()
        };
        let id = canvas.id();
        let restored = RestoredSteps { canvas: id, undo: numbers(&history.undo), redo: numbers(&history.redo) };
        if let Err(e) = canvas.restore_history(gpu, history) {
            log::warn!("opening undo history: {e}");
            return false;
        }
        canvas.hold_steps(waiting.iter().map(|w| (w.made, w.undo)));
        self.restored_steps = Some(Box::new(restored)).filter(|r| !r.undo.is_empty() || !r.redo.is_empty());
        self.take_waiting_steps(id, waiting);
        self.board.history_opened(pictures);
        self.opened_crop = crop.map(Box::new);
        self.pending_stores.clear();
        self.sync_selection();
        true
    }

    /// Undo (`undo`), or redo, is about to take the canvas's next step. One read back from the
    /// artwork's history that waits for its layers' data is given it first: put together from what
    /// the layers have now and what the step's file held, and checked against its hash. False where
    /// that doesn't hold up: nothing is changed, the step is not to be taken, and it goes with
    /// those beyond it (all there is to undo, or to redo, and the canvas across a crop that way),
    /// which lean on it.
    pub(crate) fn ready_step(&mut self, undo: bool) -> bool {
        let id = self.canvas.as_deref().map(Canvas::id);
        if !self.steps_waiting.iter().any(|(on, w)| Some(*on) == id && w.undo == undo) {
            return true;
        }
        // (queued work becomes steps first, so the next step is the one taken)
        self.flush();
        let Some(canvas) = self.canvas.as_deref_mut() else { return true };
        let (id, next) = (canvas.id(), if undo { canvas.undo_step() } else { canvas.redo_step() });
        let waits = |(on, w): &(u64, Arc<Waiting>)| *on == id && w.undo == undo && Some(w.made) == next;
        let Some(found) = self.steps_waiting.iter().position(waits) else { return true };
        let (_, step) = self.steps_waiting.swap_remove(found);
        let doc = &self.doc;
        let there = |layer: LayerId| Some(doc.layer(layer)?.plugin.as_ref()?.data.clone());
        // (a step that changes pixels changes the data of layers that are there)
        let built = step.built(there).filter(|built| step.document || built.iter().all(|(l, _)| there(*l).is_some()));
        let Some(built) = built else {
            log::error!(
                "undo history: step {} read back doesn't hold up against the layers' data: nothing is {}, and the \
                 steps from it on are let go",
                step.made,
                if undo { "undone" } else { "redone" }
            );
            if undo {
                canvas.forget_undo();
                self.crop_undo = None;
            } else {
                canvas.forget_redo();
                self.crop_redo = None;
            }
            if self.opened_crop.as_ref().is_some_and(|c| c.redo_after.is_none() == undo) {
                self.opened_crop = None;
            }
            self.forget_layer_steps();
            return false;
        };
        if step.document {
            canvas.give_step(undo, &built);
            return true;
        }
        canvas.give_step(undo, &[]);
        for (layer, data) in built {
            let now = self.doc.layer(layer).and_then(|l| l.plugin.as_ref()).and_then(|p| p.data.clone());
            let (before, after) = if undo { (data, now) } else { (now, data) };
            // (the side the canvas has now is told as the step is taken)
            let rough = step.rough.contains(&layer);
            self.note_kept_layer_step(id, step.made, layer, before, after, (undo && rough, !undo && rough));
        }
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
        let held = if saved.gives.is_none() { self.layer_data_held(true) } else { Vec::new() };
        for (id, kind, data) in held {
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
            canvas.hold_steps(saved.waiting.iter().map(|w| (w.made, w.undo)));
            canvas.fill_rest(gpu, &doc);
            Ok(Box::new(canvas))
        });
        match made {
            Ok(canvas) => {
                let (id, waiting) = (canvas.id(), saved.waiting.clone());
                if let Some(after) = saved.redo_after {
                    self.crop_redo = Some((canvas, doc, after));
                } else {
                    self.crop_undo = Some((canvas, doc));
                }
                self.opened_crop = None;
                self.take_waiting_steps(id, waiting);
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
        let Capture { mut now, files, pieces, selections, .. } = self;
        let at = dir.join(FOLDER);
        fs::create_dir_all(&at).map_err(|e| writing_failed(crate::storage::noted(e)))?;
        let mut pieces = pieces
            .into_iter()
            .map(|(key, started)| Ok((key, started.finish()?)))
            .collect::<Result<HashMap<u64, HistoryPiece>, MobileError>>()?;
        now.name_paint();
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
        // what the steps kept give back whole that no file of the artwork's own holds, each once by
        // its hash: paint kept off the canvas, and the data of the layers of the document across a crop
        let named = &now.named;
        let keys = |side: &HistoryNow, kept: Steps| -> Vec<u64> {
            nearest(&side.undo, kept.undo).chain(nearest(&side.redo, kept.redo)).map(|s| s.key).collect()
        };
        let gives_any = |side: &gives::SideGives, keys: &[u64]| {
            keys.iter().any(|key| side.steps.get(key).is_some_and(|given| !given.is_empty()))
        };
        let paint_of = |keys: &[u64]| -> Vec<u64> {
            keys.iter().filter_map(|key| named.steps.get(key)).flatten().map(|(_, hash)| *hash).collect()
        };
        let own: HashSet<u64> = named.top.iter().map(|(_, hash)| *hash).collect();
        let kept = keys(&now.canvas, chosen.canvas);
        let mut carries = gives_any(&now.gives, &kept);
        let mut wanted: Vec<(u64, Whole<'_>)> = Vec::new();
        let paint = |hash: u64| Some((hash, Whole::Paint(named.paint.get(&hash)?)));
        wanted.extend(paint_of(&kept).into_iter().filter(|hash| !own.contains(hash)).filter_map(paint));
        let mut crop_gives = None;
        if let (Some(crop), Some(kept)) = (&now.crop, chosen.crop)
            && crop.gives.listed
        {
            let kept = keys(&crop.canvas, kept);
            let mut lists = CropLists { data: Vec::new(), outside: named.crop_top.clone() };
            for (id, data) in &crop.gives.top.data {
                let data = data.as_ref().map(gives::Data::bytes);
                lists.data.push((*id, data.as_ref().map(|data| super::pixels_hash(data))));
                wanted.extend(data.map(|data| (super::pixels_hash(&data), Whole::Data(data))));
            }
            let theirs = lists.outside.iter().map(|(_, hash)| *hash).chain(paint_of(&kept));
            wanted.extend(theirs.filter_map(paint));
            carries |= !lists.data.is_empty() || !lists.outside.is_empty() || gives_any(&crop.gives, &kept);
            crop_gives = Some(lists);
        }
        let mut held: HashMap<u64, OnDisk> = HashMap::new();
        for (hash, what) in wanted {
            if held.contains_key(&hash) {
                continue;
            }
            let there = match self.files.held.get(&hash) {
                Some(there) => there.clone(),
                None => {
                    let bytes = match what {
                        Whole::Paint(paint) => encode(PAINT, &(), &[&paint.encode().map_err(writing_failed)?]),
                        Whole::Data(data) => encode(DATA, &(data.len() as u64), &[&deflated(&data)]),
                    };
                    self.put(at, save, "kept", &bytes.map_err(writing_failed)?)?
                }
            };
            held.insert(hash, there);
        }
        let mut held_names: Vec<(u64, String)> =
            held.iter().filter_map(|(hash, there)| Some((*hash, there.file.clone()?))).collect();
        held_names.sort_unstable();
        self.files.held = held;
        let [selection, across] = names;
        let canvas = self.side(&now.canvas, chosen.canvas, selection)?;
        let crop = match (&now.crop, chosen.crop) {
            (Some(crop), Some(kept)) => Some(CropSide {
                document: crop.document.clone(),
                canvas: self.side(&crop.canvas, kept, across)?,
                redo_after: crop.redo_after,
                gives: crop_gives,
            }),
            _ => None,
        };
        // (the versions before open an index of theirs: only where no step kept needs what they
        // don't read)
        let version = if carries { VERSION } else { PLAIN_VERSION };
        let plugins = beside.doc.layers().iter().filter_map(|l| Some((l.id, l.plugin.as_ref()?)));
        let data = plugins
            .filter(|_| now.gives.listed)
            .map(|(id, plugin)| (id, super::pixels_hash(plugin.data.as_deref().map_or(&[][..], Vec::as_slice))));
        let index =
            Index { version, hashes: beside.hashes.clone(), data: data.collect(), canvas, crop, held: held_names };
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
    let paint = &now.named.steps;
    let told = Told { gives: &now.gives, paint };
    made.side(&now.canvas, now.size, pieces, &|id| (beside.layer)(id), &|id| drawn(beside.doc, id), &told)?;
    if let Some(crop) = &now.crop {
        let told = Told { gives: &crop.gives, paint };
        made.side(&crop.canvas, crop.size(), pieces, &|_| None, &|id| drawn(&crop.document, id), &told)?;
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
    /// What the steps that wait give back, as their files name it.
    lists: HashMap<u64, gives::Read>,
}

/// What a step gives back whole, to go in a file of the history's own.
enum Whole<'a> {
    Paint(&'a Arc<Paint>),
    Data(Arc<Vec<u8>>),
}

/// What a canvas's steps give back, and the paint kept off the canvas of that by its hashes.
struct Told<'a> {
    gives: &'a gives::SideGives,
    paint: &'a HashMap<u64, Vec<(LayerId, u64)>>,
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
            let gives = self.lists.remove(&key);
            self.add(key, "step", step_file(&step, gives.as_ref()))?;
        }
        Ok(())
    }

    /// Packs what of `now`'s history is new (`pieces`), the nearest steps first, until it is past
    /// what is kept: each step's pixels against what their layer has as they are put back, followed
    /// back from what it has now (`layer`) as far as that is known; never for a layer `drawn` from
    /// other data, which may be drawn again as the artwork opens. And what each gives back besides
    /// (`told`), a layer's data against what is in effect once the steps nearer are undone.
    fn side<'a>(
        &mut self,
        now: &HistoryNow,
        size: (u32, u32),
        pieces: &mut HashMap<u64, HistoryPiece>,
        layer: &dyn Fn(LayerId) -> Option<Cow<'a, [u8]>>,
        drawn: &dyn Fn(LayerId) -> bool,
        told: &Told<'_>,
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
            let mut in_effect = gives::InEffect::at_top(told.gives);
            for (n, at) in stack.iter().enumerate().rev() {
                let given = told.gives.steps.get(&at.key);
                let Some(HistoryPiece::Step(step)) = pieces.remove(&at.key) else {
                    // (written before, or not read: what the layers have past it isn't known here)
                    there = Followed { layers: HashMap::new(), start: None, stride: there.stride };
                    if let Some(given) = given {
                        in_effect.pass(given, false);
                    }
                    continue;
                };
                if self.bytes > most() {
                    break;
                }
                if let Some(mut read) = given.and_then(|given| in_effect.pass(given, told.gives.listed)) {
                    read.lists.outside = told.paint.get(&at.key).cloned().unwrap_or_default();
                    self.lists.insert(at.key, read);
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
    Written(Box<Written>),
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
            let written = *written;
            named.insert(written.index);
            *files = HistoryFiles { previous: files.previous.take(), full: None, ..written.files };
        }
        Placed::Busy => {}
        Placed::None => {
            files.pieces.clear();
            files.selections.clear();
            files.held.clear();
        }
    }
    // the artwork's file names an index now, or no history
    let _ = fs::remove_file(dir.join(OLD_FILE));
    let there = files_in(&at);
    if there.is_empty() {
        let _ = fs::remove_dir(&at);
        return;
    }
    let kept = files.pieces.values().chain(files.selections.values()).chain(files.held.values());
    named.extend(kept.filter_map(|p| p.file.clone()));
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
        /// A step's file names what the step gives back besides its document and pixels: off, a
        /// save keeps only the steps that leave nothing out, as the version before this did.
        StepLists,
        /// That, and of the steps written so only those that leave nothing out are kept, and opened
        /// (as every version before that one).
        OnlyWholeSteps,
        /// That, and a layer's plugin data held against a step read back without it.
        NothingHeld,
        /// A step read back holds up as undo reaches it: off, none does.
        BuiltHolds,
    }

    thread_local! {
        /// This thread's saves keep so much of a history at the most.
        pub(crate) static MOST_HERE: Cell<Option<u64>> = const { Cell::new(None) };
        pub(crate) static OFF: Cell<Option<Off>> = const { Cell::new(None) };
        /// The bytes of layers' data this thread has put together from steps' files.
        pub(crate) static BUILT: Cell<u64> = const { Cell::new(0) };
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

    /// A history with nothing in it.
    fn none() -> Now {
        Now::new((0, 0), history(Vec::new(), Vec::new(), &[]), None, Steps::default(), gives::SideGives::default())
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
        let now = Now {
            size: (10, 10),
            canvas: history(undo, vec![step(5, 100, &[])], &[]),
            crop: None,
            whole: EVERY,
            ..none()
        };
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
        let fewer =
            Now { size: now.size, canvas: now.canvas.clone(), crop: None, whole: Steps { undo: 2, redo: 0 }, ..none() };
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
            gives: gives::SideGives::default(),
        };
        let undo = vec![step(1, 100, &[]), step(2, 100, &[])];
        let canvas = history(undo, vec![step(5, 100, &[])], &[]);
        let mut now = Now { size: (10, 10), canvas, crop: Some(crop(None)), whole: EVERY, ..none() };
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
        let file = step_file(&step, None).unwrap();
        let (back, gives) = step_of(&file).unwrap();
        assert!(gives.is_none());
        // with what it gives back besides, which the versions before read past
        let lists = gives::Lists {
            data: vec![(LayerId(2), gives::DataKept::Built { hash: 7, from: vec![gives::Run::Here(3)] })],
            outside: vec![(LayerId(1), 9)],
            rough: vec![LayerId(2)],
        };
        let gives = gives::Read { lists, here: vec![1, 2, 3] };
        let with = step_file(&step, Some(&gives)).unwrap();
        let (back_with, read) = step_of(&with).unwrap();
        assert!(read.as_ref() == Some(&gives) && back_with.made == 4);
        // the bytes a layer's data is built from are kept deflated
        let zeros = gives::Read { lists: gives::Lists::default(), here: vec![0; 100_000] };
        let small = step_file(&step, Some(&zeros)).unwrap();
        assert!(small.len() < file.len() + 2000, "{} B for 100 000 zeros", small.len());
        assert!(step_of(&small).unwrap().1.unwrap() == zeros);
        assert!(back_with.pixels[0].pixels.0 == pixels.0);
        assert_eq!(decode::<kept::Step<usize>>(STEP, &with).unwrap().0.made, 4, "as the versions before read it");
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

    /// Bytes that look like nothing in particular, the same each time.
    fn noise(len: usize, seed: u64) -> Vec<u8> {
        let mut z = seed;
        let next = |_| {
            z = z.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (z >> 33) as u8
        };
        (0..len).map(next).collect()
    }

    /// A layer of a plugin's with 15 MB of data and a hundred steps to undo, each a stroke less of
    /// it, as a save leaves them: opening puts none of the steps' data together and holds only
    /// what their files hold (the version before put every step's together and held them all, here
    /// 100 times about half the data, and cut each again with the session held), every step is
    /// offered, and each is put together as undo reaches it from what the layer has then, checked:
    /// against other data it doesn't hold up. Prints what opening takes, and what putting them all
    /// together takes.
    #[test]
    fn a_large_layers_steps_open_without_their_data_put_together() {
        let dir = std::env::temp_dir().join(format!("procraft-history-large-{}", std::process::id()));
        let at = dir.join(FOLDER);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&at).unwrap();
        let (steps, stroke) = (100usize, 100_000usize);
        let top = noise(15 << 20, 5);
        let hash = crate::project::pixels_hash;
        let mut doc = Document::new(64, 64);
        let id = doc.add_plugin_layer("x.vector".to_owned(), "Vector");
        doc.set_plugin_data(id, Some(Arc::new(top.clone())));
        // the nth step undone leaves the layer n strokes shorter
        let length = |n: usize| top.len() - n * stroke;
        let mut names = Vec::new();
        for n in 1..=steps {
            let step = kept::Step {
                made: (steps - n + 1) as u64,
                name: None,
                doc: None,
                pixels: vec![kept::Region { layer: id, rect: [0, 0, 1, 1], pixels: Pixels::bytes(&[0; 4]) }],
                selection: None,
                flip: None,
                stores: Vec::new(),
            };
            let from = vec![gives::Run::Same(0, length(n) as u64)];
            let data = vec![(id, gives::DataKept::Built { hash: hash(&top[..length(n)]), from })];
            let gives = gives::Read { lists: gives::Lists { data, ..Default::default() }, here: Vec::new() };
            let name = format!("s-{n}.step");
            fs::write(at.join(&name), step_file(&step, Some(&gives)).unwrap()).unwrap();
            names.push(name);
        }
        names.reverse();
        let canvas = Side {
            steps_made: steps as u64,
            next_plane: 0,
            undo: names,
            redo: Vec::new(),
            selection: None,
            layers: Vec::new(),
            stores: Vec::new(),
        };
        let data = vec![(id, hash(&top))];
        let index = Index { version: VERSION, hashes: Vec::new(), data, canvas, crop: None, held: Vec::new() };
        fs::write(at.join(index_name("s")), encode(INDEX, &index, &[]).unwrap()).unwrap();

        tests_only::BUILT.set(0);
        let began = Instant::now();
        let (mut history, _) = read(&dir, "s").unwrap();
        history.keep_whole(&doc);
        let opened = began.elapsed();
        assert_eq!(history.canvas.undo.len(), steps, "every step is opened");
        assert_eq!(history.waiting.len(), steps, "each waits for its layer's data");
        assert_eq!(tests_only::BUILT.get(), 0, "none of the steps' data is put together as the artwork opens");
        let held: usize = history.waiting.iter().map(|w| w.bytes()).sum();
        assert!(held <= 1 << 20, "the steps hold {held} B of the layer's data");
        // as undo reaches each, the nearest first: from what the layer has then
        let began = Instant::now();
        let mut there = Arc::new(top.clone());
        let mut all = 0;
        for (n, step) in history.waiting.iter().enumerate() {
            let built = step.built(|_| Some(Some(Arc::clone(&there)))).unwrap();
            let data = built[0].1.clone().unwrap();
            assert!(data[..] == top[..length(n + 1)], "step {n}");
            all += data.len();
            there = data;
        }
        let each = began.elapsed() / steps as u32;
        eprintln!(
            "large layer: {} MB of data, {steps} steps: opened in {opened:?}, 0 B of the steps' data put together, \
             {held} B held; before, all put together and held at once: {} MB; a step put together as undo \
             reaches it: {each:?}",
            top.len() >> 20,
            all >> 20
        );
        assert_eq!(tests_only::BUILT.get(), all as u64);
        assert!(all > steps * top.len() / 2);
        // against other data than it was written for, or none: it doesn't hold up
        let other = Arc::new(noise(top.len(), 6));
        assert!(history.waiting[0].built(|_| Some(Some(Arc::clone(&other)))).is_none());
        assert!(history.waiting[0].built(|_| Some(None)).is_none());
        assert!(history.waiting[0].built(|_| None).is_none());
        // an index that names a step's file twice is no save's: the artwork opens without history
        let twice = Side {
            steps_made: 2,
            next_plane: 0,
            undo: vec!["s-1.step".to_owned(); 2],
            redo: Vec::new(),
            selection: None,
            layers: Vec::new(),
            stores: Vec::new(),
        };
        let index = Index {
            version: VERSION,
            hashes: Vec::new(),
            data: Vec::new(),
            canvas: twice,
            crop: None,
            held: Vec::new(),
        };
        fs::write(at.join(index_name("t")), encode(INDEX, &index, &[]).unwrap()).unwrap();
        assert!(read(&dir, "t").is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
