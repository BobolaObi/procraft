//! What an undo step gives back that its document and pixels, as its file has them, leave out: the
//! data of the plugins' layers (a vector layer's items) and the paint layers keep off the canvas.
//!
//! A step's file names them ([`Lists`]). A layer's data is kept as what differs from the data in
//! effect just nearer to now (what the step nearer gives back; the artwork's own at the nearest):
//! runs of that, and the bytes that are new ([`DataKept`]). A step is undone only once those nearer
//! are, so the data it leans on is there whenever it is wanted, and its file never changes. Paint
//! off the canvas is named by its hash: the artwork's own file has it, or one of the history's.
//!
//! Read back, a step's data stays as its file has it ([`Waiting`]) until undo or redo reaches the
//! step: opening looks only at whether it can be put together ([`resolve`]: one that can't goes, with
//! those beyond it), so an artwork with much of it opens without each step's data whole in memory.
//! As the step is reached its data is put together from what the layers have then, which is what
//! was in effect when it was written, and checked against its hash before any of it is given back
//! ([`Waiting::built`]).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use procraft_engine::document::{Document, LayerId};
use procraft_engine::geom::IRect;
use procraft_engine::outside::Paint;
use procraft_gpu::{HistoryKept, HistoryNow, StepNow};
use serde::{Deserialize, Serialize};

use super::super::pixels_hash;
use super::Steps;
use crate::plugin_layers::Pieces;

/// The most a layer's data put together from a step's file comes to, bytes: what a layer may hold.
const DATA_MOST: usize = crate::plugin_layers::MOST_DATA;

/// What a step gives back, as its file names it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Lists {
    /// Of a step with a document, every plugin's layer of it; of one that changes pixels only, each
    /// layer whose data it changes.
    pub(super) data: Vec<(LayerId, DataKept)>,
    /// The paint the step's document's layers keep off the canvas, by its hash.
    pub(super) outside: Vec<(LayerId, u64)>,
    /// Of a step that changes pixels only, the layers it gives back as a transform turned them, their
    /// items not laid again yet (see `laid_beside.rs`): laid so once it is taken.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) rough: Vec<LayerId>,
}

/// A layer's data as a step gives it back.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) enum DataKept {
    /// The layer has none.
    None,
    /// As the data in effect nearer to now, whose [`pixels_hash`] this is.
    Same(u64),
    /// Its runs one after another, `hash` its [`pixels_hash`] whole.
    Built { hash: u64, from: Vec<Run> },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(super) enum Run {
    /// So many bytes of the data in effect nearer to now, from a place in it.
    Same(u64, u64),
    /// So many of the step's file's own, which follow its pixels in the order they are used.
    Here(u64),
}

/// A step's lists with the bytes of its own they build data from.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Read {
    pub(super) lists: Lists,
    pub(super) here: Vec<u8>,
}

/// A layer's data in a session: whole, cut in pieces, or both.
#[derive(Clone)]
pub(crate) struct Data {
    whole: Option<Arc<Vec<u8>>>,
    cut: Option<Pieces>,
    /// Its [`pixels_hash`], once asked for.
    hash: Option<u64>,
}

impl Data {
    pub(crate) fn whole(data: Arc<Vec<u8>>) -> Data {
        Data { whole: Some(data), cut: None, hash: None }
    }

    pub(crate) fn cut(pieces: Pieces) -> Data {
        Data { whole: None, cut: Some(pieces), hash: None }
    }

    /// Whether both are known to be the same bytes without looking at them.
    fn same(&self, other: &Data) -> bool {
        let whole = matches!((&self.whole, &other.whole), (Some(a), Some(b)) if Arc::ptr_eq(a, b));
        whole || matches!((&self.cut, &other.cut), (Some(a), Some(b)) if a.shares_all(b))
    }

    /// In pieces, cut once, those `like` has shared with it.
    fn pieces(&mut self, like: Option<&Pieces>) -> &Pieces {
        let whole = &self.whole;
        self.cut.get_or_insert_with(|| Pieces::cut(whole.as_deref().map_or(&[][..], Vec::as_slice), like))
    }

    fn hash(&mut self) -> u64 {
        if let Some(hash) = self.hash {
            return hash;
        }
        let hash = pixels_hash(&self.bytes());
        self.hash = Some(hash);
        hash
    }

    pub(super) fn bytes(&self) -> Arc<Vec<u8>> {
        match (&self.whole, &self.cut) {
            (Some(whole), _) => Arc::clone(whole),
            (None, cut) => Arc::new(cut.as_ref().map(Pieces::whole).unwrap_or_default()),
        }
    }
}

/// Where the pieces of a layer's data start in it, by their hashes.
type Starts<'a> = HashMap<u64, Vec<(u64, &'a Arc<[u8]>)>>;

/// `data` as a step's file keeps it against the data `in_effect` nearer to now (none: not known),
/// the bytes of its own added to `here`.
fn kept(data: Option<&mut Data>, in_effect: Option<&mut Option<Data>>, here: &mut Vec<u8>) -> DataKept {
    let Some(data) = data else { return DataKept::None };
    let mut in_effect = in_effect.and_then(Option::as_mut);
    if let Some(there) = in_effect.as_deref_mut().filter(|there| there.same(data)) {
        data.hash = Some(there.hash());
        return DataKept::Same(there.hash());
    }
    let base = in_effect.map(|there| there.pieces(None).clone());
    // where each piece in effect starts, by its hash
    let mut starts: Starts<'_> = HashMap::new();
    let mut length = 0u64;
    for (hash, piece) in base.iter().flat_map(Pieces::pieces) {
        starts.entry(*hash).or_default().push((length, piece));
        length += piece.len() as u64;
    }
    let (mut from, mut own): (Vec<Run>, Vec<u8>) = (Vec::new(), Vec::new());
    for (hash, piece) in data.pieces(base.as_ref()).pieces() {
        let same = |(_, there): &&(u64, &Arc<[u8]>)| Arc::ptr_eq(there, piece) || there[..] == piece[..];
        let found = starts.get(hash).and_then(|at| at.iter().find(same)).map(|(start, _)| *start);
        let len = piece.len() as u64;
        match (found, from.last_mut()) {
            (Some(start), Some(Run::Same(first, so_far))) if *first + *so_far == start => *so_far += len,
            (Some(start), _) => from.push(Run::Same(start, len)),
            (None, Some(Run::Here(so_far))) => {
                *so_far += len;
                own.extend_from_slice(piece);
            }
            (None, _) => {
                from.push(Run::Here(len));
                own.extend_from_slice(piece);
            }
        }
    }
    if base.is_some() && from == [Run::Same(0, length)] {
        return DataKept::Same(data.hash());
    }
    here.extend_from_slice(&own);
    DataKept::Built { hash: data.hash(), from }
}

/// The data `kept` names, put together from the data `in_effect` nearer to now (none: not known)
/// and the bytes at the front of `here`, which it takes; none if it doesn't hold up.
fn rebuilt(
    kept: &DataKept,
    in_effect: Option<&Option<Arc<Vec<u8>>>>,
    here: &mut &[u8],
) -> Option<Option<Arc<Vec<u8>>>> {
    let (hash, from) = match kept {
        DataKept::None => return Some(None),
        // (the one link with nothing built to check: checked as it is)
        DataKept::Same(hash) => {
            let there = in_effect?.as_ref()?;
            return (pixels_hash(there) == *hash).then(|| Some(Arc::clone(there)));
        }
        DataKept::Built { hash, from } => (hash, from),
    };
    let base = in_effect.and_then(Option::as_deref).map_or(&[][..], Vec::as_slice);
    let mut out = Vec::new();
    for run in from {
        let part = match *run {
            Run::Same(start, len) => base.get(usize::try_from(start).ok()?..)?.get(..usize::try_from(len).ok()?)?,
            Run::Here(len) => {
                let (part, rest) = here.split_at_checked(usize::try_from(len).ok()?)?;
                *here = rest;
                part
            }
        };
        if out.len() + part.len() > DATA_MOST {
            return None;
        }
        out.extend_from_slice(part);
    }
    #[cfg(test)]
    super::tests_only::BUILT.set(super::tests_only::BUILT.get() + out.len() as u64);
    (pixels_hash(&out) == *hash).then(|| Some(Arc::new(out)))
}

/// How long the data `kept` names is (none: the layer has none), put together from data so long
/// `in_effect` nearer to now (none: not known), with so many bytes of the step's own taken off
/// `here`; none where it can't be. What [`rebuilt`] looks at, the hash apart, with none of it built.
fn length(kept: &DataKept, in_effect: Option<&Option<u64>>, here: &mut u64) -> Option<Option<u64>> {
    let from = match kept {
        DataKept::None => return Some(None),
        DataKept::Same(_) => return Some(Some(in_effect.copied()??)),
        DataKept::Built { from, .. } => from,
    };
    let base = in_effect.copied().flatten().unwrap_or(0);
    let mut all = 0u64;
    for run in from {
        let len = match *run {
            Run::Same(start, len) => start.checked_add(len).is_some_and(|end| end <= base).then_some(len)?,
            Run::Here(len) => {
                *here = here.checked_sub(len)?;
                len
            }
        };
        all = all.checked_add(len).filter(|all| *all <= DATA_MOST as u64)?;
    }
    Some(Some(all))
}

/// Layers' data as a step gives it back, each by its layer (none: the layer has none).
pub(crate) type Given = Vec<(LayerId, Option<Arc<Vec<u8>>>)>;

/// What a step read back gives of its layers' data, as its file has it, until undo (or redo)
/// reaches the step.
pub(crate) struct Waiting {
    /// The step's number on its canvas.
    pub(crate) made: u64,
    /// One of the steps to undo; else of those to redo.
    pub(crate) undo: bool,
    /// The step puts a document back, whose plugins' layers the data is for; else it changes
    /// pixels, and the layers' data with them.
    pub(crate) document: bool,
    /// The layers it gives back only turned (see [`Lists`]).
    pub(crate) rough: Vec<LayerId>,
    data: Vec<(LayerId, DataKept)>,
    here: Vec<u8>,
}

impl Waiting {
    /// Each layer's data as the step gives it back, put together from what the layers have now
    /// (`in_effect`; none for one that isn't a plugin's layer now) and checked against its hash;
    /// none if any of it doesn't hold up.
    pub(crate) fn built(&self, in_effect: impl Fn(LayerId) -> Option<Option<Arc<Vec<u8>>>>) -> Option<Given> {
        #[cfg(test)]
        if super::tests_only::is_off(super::tests_only::Off::BuiltHolds) {
            return None;
        }
        let mut here = self.here.as_slice();
        let built = |(id, kept): &(LayerId, DataKept)| Some((*id, rebuilt(kept, in_effect(*id).as_ref(), &mut here)?));
        self.data.iter().map(built).collect()
    }

    /// The bytes it holds.
    #[cfg(test)]
    pub(crate) fn bytes(&self) -> usize {
        self.here.len()
    }
}

/// The steps of a canvas that wait so, by their numbers and whether they are steps to undo.
pub(super) type WaitingBy = HashMap<(u64, bool), Arc<Waiting>>;

/// What a step gives back, in a session.
#[derive(Clone, Default)]
pub(super) struct Gives {
    pub(super) data: Vec<(LayerId, Option<Data>)>,
    pub(super) outside: Vec<(LayerId, Arc<Paint>)>,
    /// The layers it gives back only turned (see [`Lists`]).
    rough: Vec<LayerId>,
    /// Its layers' data as the step's file had it, in place of `data`: of a step read back that
    /// undo hasn't reached.
    pub(super) kept: Option<Arc<Waiting>>,
}

impl Gives {
    /// What `doc` holds that it is written without.
    fn of_document(doc: &Document) -> Gives {
        let layers = doc.layers().iter();
        Gives {
            data: layers
                .clone()
                .filter_map(|l| Some((l.id, l.plugin.as_ref()?.data.clone().map(Data::whole))))
                .collect(),
            outside: layers.filter_map(|l| Some((l.id, Arc::clone(l.outside.as_ref()?)))).collect(),
            rough: Vec::new(),
            kept: None,
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.data.is_empty() && self.outside.is_empty() && self.kept.is_none()
    }
}

/// What a canvas's steps give back, each by its key, and what its document holds now (`top`).
/// Not `listed`: the steps are written as before they named any of it.
#[derive(Default)]
pub(super) struct SideGives {
    pub(super) listed: bool,
    pub(super) top: Gives,
    pub(super) steps: HashMap<u64, Gives>,
}

/// The changes to layers' data a canvas's steps make, by their numbers: each layer's data before
/// the step and after it, and whether its pixels were only turned then (see [`Lists`]).
pub(super) type Changed = HashMap<u64, Vec<(LayerId, [Option<Data>; 2], (bool, bool))>>;

/// What the steps of `now`, a history of `doc`'s canvas, give back, and how many of each stack
/// give back all they change, counted from the nearest to now: `documents` and `numbers` as the
/// canvas tells them for its steps. A step with a document has it all there; one that changes a
/// plugin's layer's pixels only where the change to the layer's data is known (`changed`). One
/// read back that undo hasn't reached (`waiting`) gives what its file had.
pub(super) fn of<'a>(
    doc: &'a Document,
    now: &HistoryNow,
    documents: [Vec<Option<&'a Document>>; 2],
    numbers: [Vec<u64>; 2],
    changed: &Changed,
    waiting: &WaitingBy,
) -> (SideGives, Steps) {
    #[cfg(test)]
    {
        use super::tests_only::{Off, is_off};
        if is_off(Off::OnlyWholeSteps) || is_off(Off::NothingHeld) {
            return (SideGives::default(), Steps { undo: usize::MAX, redo: usize::MAX });
        }
        if is_off(Off::StepLists) {
            return (SideGives::default(), super::whole_of(now, doc, documents));
        }
    }
    let mut gives = SideGives { listed: true, top: Gives::of_document(doc), steps: HashMap::new() };
    let [undo_documents, redo_documents] = documents;
    let [undo_numbers, redo_numbers] = numbers;
    let mut count = |stack: &[StepNow], documents: Vec<Option<&'a Document>>, numbers: Vec<u64>, undo: bool| {
        let (mut in_effect, mut whole) = (doc, 0);
        for ((step, before), made) in stack.iter().zip(documents).zip(numbers).rev() {
            let kept = waiting.get(&(made, undo)).cloned();
            let given = match before {
                Some(before) => {
                    in_effect = before;
                    // (its document has no data yet where the step waits for it)
                    let held = Gives::of_document(before);
                    let data = if kept.is_some() { Vec::new() } else { held.data };
                    Gives { data, kept, ..held }
                }
                None if kept.is_some() => Gives { kept, ..Gives::default() },
                None => {
                    let changes = changed.get(&made).map_or(&[][..], Vec::as_slice);
                    let side = |(id, [before, after], _): &(LayerId, [Option<Data>; 2], (bool, bool))| {
                        (*id, if undo { before.clone() } else { after.clone() })
                    };
                    let data: Vec<(LayerId, Option<Data>)> = changes.iter().map(side).collect();
                    let turned = changes.iter().filter(|(.., rough)| if undo { rough.0 } else { rough.1 });
                    let rough = turned.map(|(id, ..)| *id).collect();
                    let plugin = |id: &&LayerId| in_effect.layer(**id).is_some_and(|l| l.plugin.is_some());
                    if step.changes.iter().filter(plugin).any(|id| !data.iter().any(|(layer, _)| layer == id)) {
                        break;
                    }
                    Gives { data, rough, ..Gives::default() }
                }
            };
            gives.steps.insert(step.key, given);
            whole += 1;
        }
        whole
    };
    let undo = count(&now.undo, undo_documents, undo_numbers, true);
    let redo = count(&now.redo, redo_documents, redo_numbers, false);
    (gives, Steps { undo, redo })
}

/// The plugins' layers' data in effect as a stack's steps are passed, the nearest to now first.
pub(super) struct InEffect(HashMap<LayerId, Option<Data>>);

impl InEffect {
    pub(super) fn at_top(gives: &SideGives) -> InEffect {
        InEffect(gives.top.data.iter().cloned().collect())
    }

    /// Past a step that gives `given` back, which is in effect from here on; to `write` it, the
    /// lists its file names it by.
    pub(super) fn pass(&mut self, given: &Gives, write: bool) -> Option<Read> {
        if let Some(kept) = &given.kept {
            // as its file had it: it leans on what the steps nearer give back, which is what they
            // gave when it was written (a step is undone only once those nearer are, and those
            // made since come after it). What it gives itself isn't known here
            for (id, _) in &kept.data {
                self.0.remove(id);
            }
            let lists = Lists { data: kept.data.clone(), outside: Vec::new(), rough: kept.rough.clone() };
            return write.then(|| Read { lists, here: kept.here.clone() });
        }
        let mut read = Read::default();
        read.lists.rough.clone_from(&given.rough);
        for (id, data) in &given.data {
            let mut data = data.clone();
            if write {
                read.lists.data.push((*id, kept(data.as_mut(), self.0.get_mut(id), &mut read.here)));
            }
            self.0.insert(*id, data);
        }
        write.then_some(read)
    }
}

/// What an opened history's files hold by its hash (`bytes`), and the paint a document has.
pub(super) struct Held<'a> {
    bytes: &'a HashMap<u64, Vec<u8>>,
    paint: HashMap<u64, Option<Arc<Paint>>>,
    bounds: IRect,
}

impl<'a> Held<'a> {
    pub(super) fn new(bytes: &'a HashMap<u64, Vec<u8>>, doc: &Document) -> Held<'a> {
        let own = doc.layers().iter().filter_map(|l| {
            let paint = l.outside.as_ref()?;
            Some((paint.hash(pixels_hash).ok()??, Some(Arc::clone(paint))))
        });
        Held { bytes, paint: own.collect(), bounds: IRect::from_size(doc.width(), doc.height()) }
    }

    pub(super) fn paint(&mut self, hash: u64) -> Option<Arc<Paint>> {
        let (bytes, bounds) = (self.bytes, self.bounds);
        let read = || Paint::decode(bytes.get(&hash)?, bounds, hash).map(Arc::new);
        self.paint.entry(hash).or_insert_with(read).clone()
    }

    pub(super) fn data(&self, hash: u64) -> Option<Arc<Vec<u8>>> {
        self.bytes.get(&hash).map(|bytes| Arc::new(bytes.clone()))
    }
}

/// What [`resolve`] found of a canvas's history.
#[derive(Default)]
pub(super) struct Resolved {
    /// The steps that hold up, the nearest to now.
    pub(super) kept: Steps,
    /// Those of them that wait for their layers' data.
    pub(super) waiting: Vec<Arc<Waiting>>,
    /// The keys of those written before steps named what they give back.
    pub(super) unlisted: HashSet<u64>,
}

/// The steps of `history`, read back for `doc`'s canvas, given what their files leave out, from
/// the lists they were `read` with and what is `held`: each stack from the nearest to now, as far
/// as it holds up. A layer's data is only looked at for whether it can be put together (each run
/// within what it is taken from): it waits as the file has it ([`Waiting`]). A step written before
/// there were lists is kept only if it leaves nothing out ([`super::whole_steps`]).
pub(super) fn resolve(
    history: &mut HistoryKept,
    doc: &Document,
    read: &mut HashMap<u64, Read>,
    held: &mut Held<'_>,
) -> Resolved {
    let now = history.now(doc);
    let plugins_of =
        |doc: &Document| doc.layers().iter().filter(|l| l.plugin.is_some()).map(|l| l.id).collect::<HashSet<_>>();
    // (how long each layer's data in effect is)
    let length_of = |l: &procraft_engine::document::Layer| {
        Some((l.id, l.plugin.as_ref()?.data.as_ref().map(|data| data.len() as u64)))
    };
    let top: HashMap<LayerId, Option<u64>> = doc.layers().iter().filter_map(length_of).collect();
    let mut out = Resolved::default();
    for undo in [true, false] {
        let (stack, told) = if undo { (&mut history.undo, &now.undo) } else { (&mut history.redo, &now.redo) };
        let mut in_effect = top.clone();
        let mut plugins = plugins_of(doc);
        let mut outside = doc.layers().iter().any(|l| l.outside.is_some());
        let mut whole = 0;
        for ((key, step), told) in stack.iter_mut().zip(told).rev() {
            let Some(read) = read.remove(key) else {
                let gives_back = match &step.doc {
                    Some(before) => super::kept_whole(before) && (!outside || super::rule_off()),
                    None => !told.changes.iter().any(|id| plugins.contains(id)) || super::rule_off(),
                };
                if !gives_back {
                    break;
                }
                if let Some(before) = &step.doc {
                    plugins = plugins_of(before);
                    outside = before.layers().iter().any(|l| l.outside.is_some());
                }
                out.unlisted.insert(*key);
                whole += 1;
                continue;
            };
            let mut here = read.here.len() as u64;
            let mut given = Vec::with_capacity(read.lists.data.len());
            for (id, kept) in &read.lists.data {
                let Some(length) = length(kept, in_effect.get(id), &mut here) else { break };
                given.push((*id, length));
            }
            if given.len() < read.lists.data.len() {
                break;
            }
            let named = |id: &LayerId| given.iter().any(|(layer, _)| layer == id);
            let document = step.doc.is_some();
            match &mut step.doc {
                Some(before) => {
                    let ids = plugins_of(before);
                    let paint: Option<Vec<_>> =
                        read.lists.outside.iter().map(|(id, hash)| Some((*id, held.paint(*hash)?))).collect();
                    let Some(paint) = paint.filter(|_| ids.iter().all(named)) else { break };
                    outside = !paint.is_empty();
                    for (id, paint) in paint {
                        before.set_outside(id, Some(paint));
                    }
                    plugins = ids;
                }
                None => {
                    // (a layer's data a step changes is known on both sides of it)
                    let known = given.iter().all(|(id, _)| in_effect.contains_key(id));
                    let changed = told.changes.iter().filter(|id| plugins.contains(*id)).all(named);
                    if !(known && changed) {
                        break;
                    }
                }
            }
            // (a document as it was read has no data in its plugins' layers: nothing to give those)
            let Read { lists, here } = read;
            if lists.data.iter().any(|(_, kept)| !document || *kept != DataKept::None) {
                out.waiting.push(Arc::new(Waiting {
                    made: step.made,
                    undo,
                    document,
                    rough: lists.rough,
                    data: lists.data,
                    here,
                }));
            }
            in_effect.extend(given);
            whole += 1;
        }
        if undo {
            out.kept.undo = whole;
        } else {
            out.kept.redo = whole;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bytes that look like nothing in particular, the same each time.
    fn noise(len: usize, seed: u64) -> Vec<u8> {
        let mut z = seed;
        let next = |_| {
            z = z.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (z >> 33) as u8
        };
        (0..len).map(next).collect()
    }

    /// A layer's data is kept as what differs from the data in effect, and put together again from
    /// both: a few KB for a change in 200 KB, nothing for none, all of it where nothing is in
    /// effect; and what is cut short, built on other data or changed doesn't hold up.
    #[test]
    fn a_layers_data_is_kept_as_what_differs_and_put_together_again() {
        let base = noise(200_000, 1);
        let mut changed = base.clone();
        changed.splice(120_000..120_010, noise(700, 2));
        changed.extend(noise(900, 3));
        let whole = |bytes: &Vec<u8>| Some(Data::whole(Arc::new(bytes.clone())));
        let mut here = Vec::new();
        let kept_changed = kept(whole(&changed).as_mut(), Some(&mut whole(&base)), &mut here);
        assert!(matches!(&kept_changed, DataKept::Built { from, .. } if from.len() <= 5), "{kept_changed:?}");
        assert!(here.len() < 40_000, "{} bytes of its own", here.len());
        let there = Some(Arc::new(base.clone()));
        let back = rebuilt(&kept_changed, Some(&there), &mut here.as_slice()).unwrap().unwrap();
        assert!(*back == changed);
        // cut short, on other data, or changed
        assert!(rebuilt(&kept_changed, Some(&there), &mut &here[..here.len() - 1]).is_none());
        assert!(rebuilt(&kept_changed, Some(&Some(Arc::new(noise(200_000, 9)))), &mut here.as_slice()).is_none());
        assert!(rebuilt(&kept_changed, None, &mut here.as_slice()).is_none());
        let mut wrong = here.clone();
        wrong[10] ^= 1;
        assert!(rebuilt(&kept_changed, Some(&there), &mut wrong.as_slice()).is_none());
        // the same: nothing of its own
        let mut none = Vec::new();
        let same = kept(whole(&base).as_mut(), Some(&mut whole(&base)), &mut none);
        assert_eq!(same, DataKept::Same(pixels_hash(&base)));
        assert!(none.is_empty());
        assert!(rebuilt(&same, Some(&there), &mut &[][..]).unwrap().unwrap() == there.clone().unwrap());
        assert!(rebuilt(&same, None, &mut &[][..]).is_none());
        // read against other data than was in effect as it was written, or none: it doesn't hold up
        assert!(rebuilt(&same, Some(&Some(Arc::new(changed.clone()))), &mut &[][..]).is_none());
        assert!(rebuilt(&same, Some(&None), &mut &[][..]).is_none());
        assert_eq!(length(&same, Some(&Some(7)), &mut 0), Some(Some(7)));
        assert_eq!(length(&same, Some(&None), &mut 0), None);
        // nothing in effect: all of it
        let mut all = Vec::new();
        let alone = kept(whole(&changed).as_mut(), None, &mut all);
        assert_eq!(all.len(), changed.len());
        assert!(*rebuilt(&alone, None, &mut all.as_slice()).unwrap().unwrap() == changed);
        assert_eq!(kept(None, Some(&mut whole(&base)), &mut all), DataKept::None);
    }
}
