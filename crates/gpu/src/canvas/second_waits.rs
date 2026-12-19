//! A dual brush's second laid only where its stroke has painted (#554). A second cutting its stroke
//! shows nothing where the stroke laid nothing, and reaches much further than the stroke does: a
//! reporter's watercolour brushes' is two and a half times the brush's size and thrown about, six
//! times its area, and laying it there took a tablet most of what a frame had. Laid only within each
//! frame's own stamps' reach it would come out short (over half of what a pixel takes of it comes
//! before the pen gets there), so it waits instead: the second's stamps are kept, and a tile of the
//! canvas the stroke comes to first is caught up, every stamp it missed laid on it in order, before
//! the stroke shows there. From then on it takes the second's stamps as they come. A tile the stroke
//! never comes to never takes any.
//!
//! The stroke comes out bit for bit as with the second laid everywhere: a part laid by its rule is
//! carried in full floats and rounded to half floats where a lot ends (see [`super::Carried`]), and
//! a tile caught up goes through the same lots, cut at the same stamps, as if each had been laid as
//! it came. So only a second so carried waits, and only one that cuts its stroke (any dual mode but
//! Normal, which shows the second where the stroke isn't): not paint laid in place, nor an
//! adjustment's mask's, nor where parts aren't carried (little memory, OpenGL without compute
//! passes), where how the work falls into frames shows in its rounding.
//!
//! What a tile is caught up with counts as work of the frame that does it, and is paced as a
//! stroke's other work is: a stroke crossing where its second was laid long before is caught up a
//! few tiles at a time if it must, and lays its own stamps there only after.

use procraft_engine::geom::IRect;

use super::{
    Canvas, LotLaid, Only, Op, RULE_TILE, RuleLaid, StampInstance, StrokeStyle, TightReach, TipReach, UniformData,
    by_rule, copy_at, extent, quad_reach, stamp_buffer, stamp_work,
};
use crate::Gpu;

/// The most of a second's stamps kept for the tiles they wait for, and not yet laid everywhere (112
/// bytes each: 7.3 MB). Past it the oldest lots are laid on every tile still waiting, as many as
/// come in, as a second that doesn't wait is: a very long stroke pays for its second as it did. A
/// second laid 16 stamps a step of a fiftieth of its size comes to it after 80 times its size.
const KEPT_MOST: usize = 1 << 16;
/// How far across a second is at its widest, the least that waits (canvas pixels; see
/// [`Canvas::second_across`]): where waiting begins to pay for what it costs. A Legion's Adreno 750,
/// a frame at a time, spent 1.40 times as long on a waiting second 199 px across as on one laid
/// everywhere, 1.01 times at 256 px, 0.72 at 324 and 0.40 at 560.
const WAITS_FROM: f32 = 256.0;
/// Stamps laid everywhere are let go once there are so many, so the rest isn't moved down for each.
const LET_GO_AT: usize = 1 << 13;
/// How many stamps share a box about them, to pass over those that reach nowhere near.
const BLOCK: usize = 32;
/// The stamps the buffer the rule's passes read waiting stamps from is made for.
const UPLOADED_LEAST: u64 = 1024;

/// A set of the canvas's tiles, [`RULE_TILE`] pixels a side: a bit each, in rows.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Tiles {
    across: u32,
    down: u32,
    row: usize,
    bits: Vec<u64>,
}

impl Tiles {
    /// None of the tiles of a canvas `width` × `height`.
    pub(super) fn none(width: u32, height: u32) -> Tiles {
        let (across, down) = (width.div_ceil(RULE_TILE), height.div_ceil(RULE_TILE));
        let row = across.div_ceil(64) as usize;
        Tiles { across, down, row, bits: vec![0; row * down as usize] }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.bits.iter().all(|&b| b == 0)
    }

    fn clear(&mut self) {
        self.bits.fill(0);
    }

    /// How many it holds.
    pub(super) fn count(&self) -> u64 {
        self.bits.iter().map(|b| u64::from(b.count_ones())).sum()
    }

    fn row_at(&self, y: u32) -> &[u64] {
        let from = y as usize * self.row;
        self.bits.get(from..from + self.row).unwrap_or_default()
    }

    /// The bits of a row's `word`th word for the tiles `x0` to `x1` across.
    fn bits_of(word: usize, x0: u32, x1: u32) -> u64 {
        let first = word as u32 * 64;
        let (from, to) = (x0.max(first), x1.min(first + 63));
        if from > to {
            return 0;
        }
        (u64::MAX << (from - first)) & (u64::MAX >> (63 - (to - first)))
    }

    /// Adds the tiles `x0` to `x1` across of row `y`.
    fn add_row(&mut self, y: u32, x0: u32, x1: u32) {
        let from = y as usize * self.row;
        for (word, bits) in self.bits.get_mut(from..from + self.row).unwrap_or_default().iter_mut().enumerate() {
            *bits |= Tiles::bits_of(word, x0, x1);
        }
    }

    /// Adds `other`'s.
    fn add(&mut self, other: &Tiles) {
        for (bits, more) in self.bits.iter_mut().zip(&other.bits) {
            *bits |= more;
        }
    }

    /// Takes `other`'s out.
    fn take_out(&mut self, other: &Tiles) {
        for (bits, gone) in self.bits.iter_mut().zip(&other.bits) {
            *bits &= !gone;
        }
    }

    /// Every tile it doesn't hold.
    fn rest(&self) -> Tiles {
        let mut rest = Tiles { bits: vec![0; self.bits.len()], ..*self };
        if self.across > 0 {
            for y in 0..self.down {
                rest.add_row(y, 0, self.across - 1);
            }
        }
        rest.take_out(self);
        rest
    }

    pub(super) fn holds(&self, x: u32, y: u32) -> bool {
        self.row_at(y).get(x as usize / 64).is_some_and(|bits| (bits >> (x % 64)) & 1 == 1)
    }

    /// How many of the tiles `x0` to `x1` across of row `y` it holds.
    pub(super) fn count_in(&self, y: u32, x0: u32, x1: u32) -> u32 {
        let words = self.row_at(y).iter().enumerate();
        words.map(|(word, bits)| (bits & Tiles::bits_of(word, x0, x1)).count_ones()).sum()
    }

    /// Whether it holds any of the tiles `x0` to `x1` across of row `y`.
    pub(super) fn any_in(&self, y: u32, x0: u32, x1: u32) -> bool {
        self.row_at(y).iter().enumerate().any(|(word, bits)| bits & Tiles::bits_of(word, x0, x1) != 0)
    }

    /// The runs of tiles it holds among `x0` to `x1` across of row `y`: the first and last of each.
    pub(super) fn runs(&self, y: u32, x0: u32, x1: u32) -> impl Iterator<Item = (u32, u32)> + '_ {
        // the first tile from `x` on that it holds (or doesn't)
        fn next(words: &[u64], mut x: u32, x1: u32, held: bool) -> Option<u32> {
            while x <= x1 {
                let word = words.get(x as usize / 64).copied().unwrap_or(0);
                let left = if held { word } else { !word } >> (x % 64);
                if left != 0 {
                    return Some(x + left.trailing_zeros()).filter(|&at| at <= x1);
                }
                x = (x / 64 + 1) * 64;
            }
            None
        }
        let words = self.row_at(y);
        let mut x = x0;
        std::iter::from_fn(move || {
            let from = next(words, x, x1, true)?;
            let to = next(words, from, x1, false).map_or(x1, |past| past - 1);
            x = to + 1;
            Some((from, to))
        })
    }

    /// The pixels about them, on a canvas `full`.
    pub(super) fn about(&self, full: IRect) -> IRect {
        let side = RULE_TILE as i32;
        let last = self.across.max(1) - 1;
        let rows = (0..self.down).filter_map(|y| {
            let words = self.row_at(y);
            let first = words.iter().position(|&bits| bits != 0)?;
            let end = words.iter().rposition(|&bits| bits != 0)?;
            let x0 = first as u32 * 64 + words.get(first)?.trailing_zeros();
            let x1 = (end as u32 * 64 + 63 - words.get(end)?.leading_zeros()).min(last);
            Some(IRect {
                x0: x0 as i32 * side,
                y0: y as i32 * side,
                x1: (x1 as i32 + 1) * side,
                y1: (y as i32 + 1) * side,
            })
        });
        rows.fold(IRect::EMPTY, IRect::union).intersect(full)
    }

    /// Them as rectangles of pixels on a canvas `full`: each row's runs, joined to the same run of
    /// the row above.
    fn rects(&self, full: IRect) -> Vec<IRect> {
        let side = RULE_TILE as i32;
        let mut rects: Vec<IRect> = Vec::new();
        // those the row above ends
        let mut above: Vec<usize> = Vec::new();
        for y in 0..self.down {
            let mut row = Vec::new();
            for (x0, x1) in self.runs(y, 0, self.across.max(1) - 1) {
                let (x0, x1) = (x0 as i32 * side, (x1 as i32 + 1) * side);
                let same = |k: &&usize| rects.get(**k).is_some_and(|r| r.x0 == x0 && r.x1 == x1);
                let k = above.iter().find(same).copied().unwrap_or(rects.len());
                match rects.get_mut(k) {
                    Some(r) => r.y1 += side,
                    None => rects.push(IRect { x0, y0: y as i32 * side, x1, y1: (y as i32 + 1) * side }),
                }
                row.push(k);
            }
            above = row;
        }
        rects.into_iter().map(|r| r.intersect(full)).collect()
    }

    /// Adds the tiles `rect` is over.
    pub(super) fn add_rect(&mut self, rect: IRect) {
        let full = IRect::new(0, 0, (self.across * RULE_TILE) as i32, (self.down * RULE_TILE) as i32);
        let rect = rect.intersect(full);
        if rect.is_empty() {
            return;
        }
        let tile = |v: i32| v.max(0) as u32 / RULE_TILE;
        for y in tile(rect.y0)..=tile(rect.y1 - 1) {
            self.add_row(y, tile(rect.x0), tile(rect.x1 - 1));
        }
    }

    /// The tiles of rows of the canvas stamp `s` can paint (as the rule's lists take them: see
    /// [`TightReach::span`]), every `step`th row from its first: each row's first and last.
    fn spans(&self, s: &StampInstance, reach: TipReach, step: u32) -> impl Iterator<Item = (u32, u32, u32)> + use<> {
        let whole = IRect::new(0, 0, (self.across * RULE_TILE) as i32, (self.down * RULE_TILE) as i32);
        let finite = s.radius.is_finite() && s.center.iter().all(|v| v.is_finite());
        let b = if finite { quad_reach(s).intersect(whole) } else { IRect::EMPTY };
        let tile = |v: i32| v.max(0) as u32 / RULE_TILE;
        let rows = if b.is_empty() { 0..0 } else { tile(b.y0)..tile(b.y1 - 1) + 1 };
        let (x0, x1) = (tile(b.x0), tile((b.x1 - 1).max(0)));
        let tight = TightReach::of(s, reach);
        rows.step_by(step.max(1) as usize).filter_map(move |y| {
            let [a, b] = tight.span(whole, y, x0, x1);
            (a <= b).then_some((y, a, b))
        })
    }

    /// The tiles `stamps` can paint that `but` doesn't hold.
    fn under(&self, stamps: &[StampInstance], reach: TipReach, but: &Tiles) -> Tiles {
        let mut under = Tiles { bits: vec![0; self.bits.len()], ..*self };
        for s in stamps {
            let finite = s.radius.is_finite() && s.center.iter().all(|v| v.is_finite());
            let whole = IRect::new(0, 0, (self.across * RULE_TILE) as i32, (self.down * RULE_TILE) as i32);
            let b = if finite { quad_reach(s).intersect(whole) } else { IRect::EMPTY };
            if b.is_empty() {
                continue;
            }
            let tile = |v: i32| v.max(0) as u32 / RULE_TILE;
            let (x0, x1) = (tile(b.x0), tile(b.x1 - 1));
            let tight = TightReach::of(s, reach);
            for y in tile(b.y0)..=tile(b.y1 - 1) {
                // (most of a stroke's stamps lie over tiles it has come to already)
                let held = |word: usize| {
                    let at = y as usize * self.row + word;
                    but.bits.get(at).copied().unwrap_or(0) | under.bits.get(at).copied().unwrap_or(0)
                };
                let all = (x0 as usize / 64..=x1 as usize / 64).all(|word| {
                    let wanted = Tiles::bits_of(word, x0, x1);
                    held(word) & wanted == wanted
                });
                if all {
                    continue;
                }
                let [a, b] = tight.span(whole, y, x0, x1);
                if a <= b {
                    under.add_row(y, a, b);
                }
            }
        }
        under.take_out(but);
        under
    }
}

/// The work (see [`stamp_work`]) of a tile of stamp `s`: what all of it counts for, over the tiles it
/// is over (its shape's area, a tile's side round it), so that a stamp laid on all its tiles counts
/// for about what it does laid everywhere.
fn tile_work(s: &StampInstance, reach: TipReach) -> f64 {
    let whole = IRect::new(i32::MIN / 4, i32::MIN / 4, i32::MAX / 4, i32::MAX / 4);
    let (at, side) = (TightReach::of(s, reach), f64::from(RULE_TILE));
    let (hx, hy) = (f64::from(at.half[0]), f64::from(at.half[1]));
    let (c, sn) = (f64::from(at.cos.abs()), f64::from(at.sin.abs()));
    let (area, across) = match at.rim {
        Some(rim) => {
            let rim = f64::from(rim);
            (std::f64::consts::PI * rim * rim, 4.0 * rim)
        }
        None => (4.0 * hx * hy, 2.0 * (c * hx + sn * hy) + 2.0 * (sn * hx + c * hy)),
    };
    let tiles = (area + side * across) / (side * side) + 1.0;
    let work = stamp_work(s, whole, false) as f64 / tiles;
    if work.is_finite() { work } else { 0.0 }
}

/// What was laid over the second and will be taken off again (its tip, or the stamps it holds back:
/// see [`Canvas::set_dual_tip_held`]): a tile caught up meanwhile is put right in what was put aside
/// under it, and takes these too.
struct Over {
    /// The stamps held back, else the tip.
    held: bool,
    /// Where what was there was put aside.
    rect: IRect,
    /// The stamps laid over it, a pass each.
    laid: Vec<Vec<StampInstance>>,
}

/// What the open stroke's second waits with (see the module).
pub(super) struct Waits {
    /// Its style and layer, from its first stamps on.
    of: Option<(StrokeStyle, procraft_engine::document::LayerId)>,
    /// Its stamps since it was cleared, in order, as laid; those before `gone` are laid everywhere.
    kept: Vec<StampInstance>,
    gone: usize,
    /// About each [`BLOCK`] of them, where they reach.
    boxes: Vec<IRect>,
    /// Where its lots begin among them (see [`super::Carried::lots`]); the first from its start.
    lots: Vec<usize>,
    /// How many of them are laid on the tiles in `reached`: the stroke has come to those.
    laid: usize,
    reached: Tiles,
    /// The tiles it came to since: only what is laid everywhere is laid on them yet.
    new: Tiles,
    over: Vec<Over>,
}

impl Waits {
    fn new(width: u32, height: u32) -> Waits {
        Waits {
            of: None,
            kept: Vec::new(),
            gone: 0,
            boxes: Vec::new(),
            lots: Vec::new(),
            laid: 0,
            reached: Tiles::none(width, height),
            new: Tiles::none(width, height),
            over: Vec::new(),
        }
    }

    /// The bytes its stamps take.
    fn bytes(&self) -> u64 {
        ((self.kept.capacity() + self.over.iter().flat_map(|o| &o.laid).map(Vec::capacity).sum::<usize>())
            * size_of::<StampInstance>()) as u64
    }

    /// The second is cleared, to be laid from scratch: on every tile its stroke has come to, or
    /// (`afresh`: its stroke is laid from scratch too) on those it comes to from here.
    fn clear(&mut self, afresh: bool) {
        (self.gone, self.laid) = (0, 0);
        self.kept.clear();
        self.boxes.clear();
        self.lots.clear();
        self.over.clear();
        if afresh {
            self.new.clear();
        } else {
            self.new.add(&self.reached);
        }
        self.reached.clear();
    }

    /// `stamps` come after those kept, with a lot beginning at each of `lots` among them.
    fn keep(&mut self, stamps: &[StampInstance], lots: impl Iterator<Item = usize>) {
        let from = self.kept.len();
        self.lots.extend(lots.map(|at| from + at));
        for s in stamps {
            let reach = quad_reach(s);
            match self.boxes.last_mut().filter(|_| !self.kept.len().is_multiple_of(BLOCK)) {
                Some(about) => *about = about.union(reach),
                None => self.boxes.push(reach),
            }
            self.kept.push(*s);
        }
    }

    /// The stamps of `range` that reach `rect`, put after those in `out`.
    fn near(&self, range: std::ops::Range<usize>, rect: IRect, out: &mut Vec<StampInstance>) {
        let mut at = range.start;
        while at < range.end && !rect.is_empty() {
            let block = at / BLOCK;
            let end = ((block + 1) * BLOCK).min(range.end);
            if self.boxes.get(block).is_some_and(|about| !about.intersect(rect).is_empty()) {
                let stamps = self.kept.get(at..end).unwrap_or_default();
                out.extend(stamps.iter().filter(|s| !quad_reach(s).intersect(rect).is_empty()));
            }
            at = end;
        }
    }

    /// The `i`th lot's stamps' places.
    fn lot(&self, i: usize) -> Option<std::ops::Range<usize>> {
        let from = *self.lots.get(i)?;
        Some(from..self.lots.get(i + 1).copied().unwrap_or(self.kept.len()))
    }

    /// The lot the last stamp laid is of.
    fn lot_laid(&self) -> usize {
        self.lots.partition_point(|&from| from < self.laid.max(1)).saturating_sub(1)
    }

    /// The stamps laid everywhere are let go, once there are many.
    fn let_go(&mut self) {
        let blocks = self.gone / BLOCK;
        let n = blocks * BLOCK;
        if n < LET_GO_AT {
            return;
        }
        self.kept.drain(..n);
        self.boxes.drain(..blocks.min(self.boxes.len()));
        (self.gone, self.laid) = (self.gone - n, self.laid.saturating_sub(n));
        // (the lots laid everywhere among them with them: none is begun again)
        let lots = self.lots.partition_point(|&from| from < n);
        self.lots.drain(..lots);
        self.lots.iter_mut().for_each(|from| *from -= n);
        if lots > 0 && self.lots.first().is_none_or(|&from| from > 0) {
            self.lots.insert(0, 0);
        }
    }
}

/// What the work a render takes will do to the open stroke's second as it is laid, gone through
/// before it is (see [`Canvas::plan_second`]).
pub(super) struct SecondPlan {
    /// Its second waits.
    on: bool,
    /// Its style, once it has one.
    style: Option<StrokeStyle>,
    /// The tiles the stroke will have come to.
    reached: Tiles,
    /// The stamps kept still count (its second isn't laid from scratch before this).
    kept: bool,
    /// Its stamps taken since.
    more: Vec<StampInstance>,
    /// The most work a catching up is taken as at once.
    most: u64,
}

/// What a dual brush's seconds have waited with, and caught up, so far: for tests and benches.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SecondWaited {
    /// The tiles caught up as their stroke came to them, and the work (as a stroke's stamps count)
    /// that was: all told, and the most before one lot of the stroke's own stamps in a render.
    pub tiles: u64,
    pub caught_up: u64,
    pub caught_up_most: u64,
    /// The work of the second's stamps laid as they came, and what laying them everywhere counts.
    pub laid: u64,
    pub everywhere: u64,
    /// The most bytes its stamps took.
    pub bytes_most: u64,
}

impl Canvas {
    /// Whether a dual brush's second waits for its stroke (see `second_waits.rs`), else is laid
    /// everywhere it reaches as it was: for tests and benches comparing the two.
    #[doc(hidden)]
    pub fn set_second_waits(&mut self, on: bool) {
        self.seconds_wait = on;
    }

    /// What dual brushes' seconds have waited with so far: for tests and benches.
    #[doc(hidden)]
    pub fn second_waited(&self) -> SecondWaited {
        self.second_waited
    }

    /// Makes seconds' catching up wrong as `fault` says: for tests that see it is found out.
    #[doc(hidden)]
    pub fn emulate_waits_fault(&mut self, fault: WaitsFault) {
        self.waits_fault = fault;
    }

    /// Whether the open stroke's second, begun with it, is to wait for it: one that cuts its stroke,
    /// carried from lot to lot as its stroke is built up (see [`Canvas::carries`]).
    pub(super) fn second_to_wait(&self) -> bool {
        let cuts = |a: &super::ActiveStroke| {
            !a.pencil && a.second.is_some_and(|d| d.mode != 0 && !d.classic && !d.style.in_place())
        };
        self.seconds_wait && self.active.as_ref().is_some_and(cuts) && self.carries(true)
    }

    /// The least a second that waits is across at its widest (canvas pixels): for tests.
    #[doc(hidden)]
    pub fn second_waits_from() -> f32 {
        WAITS_FROM
    }

    /// The open stroke's second is `diameter` canvas pixels across at its widest: told as it begins. A
    /// small one ([`WAITS_FROM`]) doesn't wait. A tile caught up takes hundreds of stamps in a pass,
    /// each after the last, which takes a GPU some half a millisecond a frame however few the tiles
    /// (a Legion's Adreno 750), and a small second, laid everywhere, costs it less than that.
    pub fn second_across(&mut self, diameter: f32) {
        let small = diameter.is_finite() && diameter < WAITS_FROM;
        if small
            && self.active.is_some_and(|a| a.second.is_some())
            && let Some(Op::ClearSecond(_, waits)) =
                self.ops.iter_mut().rev().find(|op| matches!(op, Op::ClearSecond(..)))
        {
            *waits = false;
        }
    }

    /// The open stroke's second is cleared as it begins, to wait for its stroke or not.
    pub(super) fn second_begins(&mut self, waits: bool) {
        self.second_waits = waits.then(|| Box::new(Waits::new(self.width, self.height)));
        self.second_share = 1.0;
    }

    /// A render has laid its work, what seconds had waited with before it `before`: how much of their
    /// stamps' work comes to be laid, for what is taken to wait in the queue.
    pub(super) fn second_shared(&mut self, before: SecondWaited) {
        let now = self.second_waited;
        let came = now.everywhere - before.everywhere;
        if came > 0 {
            let laid = (now.laid - before.laid) + (now.caught_up - before.caught_up);
            let share = (laid as f64 / came as f64).clamp(0.05, 1.0);
            self.second_share = 0.5 * (self.second_share + share);
        }
    }

    /// Whether the open stroke's second can go on waiting through `op`: its stamps carried from lot
    /// to lot, all in one style, and its stroke's neither laid in place nor onto an adjustment's
    /// mask.
    fn waits_through(op: &Op, style: Option<&StrokeStyle>) -> bool {
        match op {
            Op::Stamps { second: true, tip: false, carry, pencil, style: own, .. } => {
                *carry && !pencil && by_rule(own.rendering).is_some() && style.is_none_or(|s| s == own)
            }
            Op::Stamps { second: true, pencil, style: own, .. } => !pencil && by_rule(own.rendering).is_some(),
            Op::Stamps { style, pencil, .. } => !pencil && !style.in_place(),
            _ => true,
        }
    }

    /// What this render's work will do to the open stroke's second, from what it holds now (see
    /// [`Canvas::plan_second`]); a catching up is cut where it comes to more than `most`.
    pub(super) fn second_plan(&self, most: u64) -> SecondPlan {
        let none = || Tiles::none(self.width, self.height);
        let (on, style, reached) = match self.second_waits.as_deref() {
            Some(waits) => {
                let mut reached = waits.reached.clone();
                reached.add(&waits.new);
                (true, waits.of.map(|(style, _)| style), reached)
            }
            None => (false, None, none()),
        };
        SecondPlan { on, style, reached, kept: true, more: Vec::new(), most: most.max(1) }
    }

    /// `op`, the next of the work a render takes, put after `out` with what its second's waiting
    /// makes of it: before stamps that come to tiles their stroke hadn't, those tiles' catching up
    /// (in several where that is more work than one may be), and with each its work, so that the
    /// render is paced by what it lays. `rest`: the work queued after it.
    pub(super) fn plan_second(
        &self,
        plan: &mut SecondPlan,
        mut op: Op,
        rest: &[Op],
        out: &mut std::collections::VecDeque<Op>,
    ) {
        match &op {
            Op::ClearSecond(_, waits) => {
                (plan.on, plan.style, plan.kept) = (*waits, None, false);
                plan.reached = Tiles::none(self.width, self.height);
                plan.more.clear();
            }
            Op::Commit(_) | Op::Cancel | Op::DropSecond => plan.on = false,
            _ => {}
        }
        if plan.on && !Canvas::waits_through(&op, plan.style.as_ref()) {
            // it goes on as one that never waited (its parts no longer carried, say, the GPU short of
            // memory meanwhile): laid first on every tile it waits for, as much at a time as any
            // other catching up. At once, a long stroke's thousands of stamps over a whole canvas
            // came to one submission, seconds of a slow GPU's time
            let rest = plan.reached.rest();
            self.plan_reached(plan, rest, out);
            plan.on = false;
        }
        if !plan.on {
            return out.push_back(op);
        }
        let full = self.full();
        match &mut op {
            Op::Stamps { second: true, instances, style, clear, tip, work, .. } => {
                plan.style.get_or_insert(*style);
                if *clear {
                    // (laid from scratch with its stroke, as a shape's every move is: where the
                    // stroke was is nothing to it)
                    let same_stroke = |op: &&Op| !matches!(op, Op::Commit(_) | Op::Cancel | Op::ClearSecond(..));
                    let afresh = rest.iter().take_while(same_stroke).any(|op| {
                        matches!(op, Op::Stamps { second: false, clear: true, tip: false, pencil: false, .. })
                    });
                    if afresh {
                        plan.reached.clear();
                        out.push_back(Op::SecondAfresh);
                    }
                    plan.kept = false;
                    plan.more.clear();
                }
                let reach = TipReach::of(style);
                *work = Some(instances.iter().map(|s| laid_on(&plan.reached, s, reach)).sum::<f64>() as u64);
                if !*tip {
                    plan.more.extend_from_slice(instances);
                }
            }
            Op::Stamps { instances, style, .. } => {
                let new = plan.reached.under(instances, TipReach::of(style), &plan.reached);
                self.plan_reached(plan, new, out);
            }
            Op::Region { rect, .. } => {
                let mut new = Tiles::none(self.width, self.height);
                new.add_rect(rect.intersect(full));
                self.plan_reached(plan, new, out);
            }
            Op::RegionParts { parts, .. } => {
                let mut new = Tiles::none(self.width, self.height);
                parts.iter().for_each(|(rect, _)| new.add_rect(rect.intersect(full)));
                self.plan_reached(plan, new, out);
            }
            _ => {}
        }
        out.push_back(op);
    }

    /// The stroke comes to the tiles of `new` that it hadn't: their catching up put after `out`, in
    /// rows of them (or parts of rows) of no more work than one may be.
    fn plan_reached(&self, plan: &mut SecondPlan, mut new: Tiles, out: &mut std::collections::VecDeque<Op>) {
        new.take_out(&plan.reached);
        if new.is_empty() {
            return;
        }
        plan.reached.add(&new);
        let waits = self.second_waits.as_deref().filter(|_| plan.kept);
        let about = new.about(self.full());
        let mut missed = Vec::new();
        if let Some(waits) = waits {
            waits.near(waits.gone..waits.kept.len(), about, &mut missed);
        }
        missed.extend(plan.more.iter().filter(|s| !quad_reach(s).intersect(about).is_empty()));
        // the work of each row, looked at every few rows of a big set, by every few of many stamps
        let rows = (about.height() / RULE_TILE).max(1);
        let step = (rows / 8).max(1);
        let every = (missed.len() / 48).max(1);
        let mut work = vec![0.0f64; new.down as usize];
        if let Some(style) = plan.style {
            let reach = TipReach::of(&style);
            for s in missed.iter().step_by(every) {
                let each = tile_work(s, reach) * every as f64;
                let first = about.y0.max(0) as u32 / RULE_TILE;
                let tight = TightReach::of(s, reach);
                let whole = IRect::new(0, 0, (new.across * RULE_TILE) as i32, (new.down * RULE_TILE) as i32);
                for y in (first..new.down.min(first + rows + 1)).step_by(step as usize) {
                    if new.count_in(y, 0, new.across - 1) == 0 {
                        continue;
                    }
                    let [x0, x1] = tight.span(whole, y, 0, new.across - 1);
                    if x0 <= x1
                        && let Some(row) = work.get_mut(y as usize)
                    {
                        *row += f64::from(new.count_in(y, x0, x1)) * each;
                    }
                }
            }
            // (the rows between as the last looked at, each by its own tiles)
            let (mut of, mut tiles) = (0.0f64, 0u32);
            for y in first_row(about)..new.down.min(first_row(about) + rows + 1) {
                let own = new.count_in(y, 0, new.across - 1);
                if (y - first_row(about)).is_multiple_of(step) {
                    (of, tiles) = (work.get(y as usize).copied().unwrap_or(0.0), own);
                } else if let Some(row) = work.get_mut(y as usize) {
                    *row = if tiles > 0 { of * f64::from(own) / f64::from(tiles) } else { 0.0 };
                }
            }
        }
        let none = || Tiles { bits: vec![0; new.bits.len()], ..new };
        let most = plan.most as f64;
        let (mut part, mut sum) = (none(), 0.0f64);
        for y in 0..new.down {
            let row = work.get(y as usize).copied().unwrap_or(0.0);
            let own = new.count_in(y, 0, new.across - 1);
            // (a row that is more than one may be by itself, so many of its tiles at a time)
            let pieces = (row / most).ceil().clamp(1.0, f64::from(own.max(1)));
            let (each, tiles) = (row / pieces, own.div_ceil(pieces as u32).max(1));
            let mut left = 0;
            for (mut x0, x1) in new.runs(y, 0, new.across - 1) {
                while x0 <= x1 {
                    if left == 0 {
                        if sum > 0.0 && sum + each > most {
                            let tiles = std::mem::replace(&mut part, none());
                            out.push_back(Op::ReachSecond { tiles, work: sum as u64 });
                            sum = 0.0;
                        }
                        (left, sum) = (tiles, sum + each);
                    }
                    let to = x1.min(x0 + left - 1);
                    part.add_row(y, x0, to);
                    left -= to - x0 + 1;
                    x0 = to + 1;
                }
            }
        }
        out.push_back(Op::ReachSecond { tiles: part, work: sum as u64 });
    }

    /// The open stroke comes to `tiles`: caught up before anything reads its second.
    pub(super) fn second_reached(&mut self, tiles: &Tiles, work: u64) {
        let Some(waits) = self.second_waits.as_deref_mut() else { return };
        self.second_waited.tiles += tiles.count();
        self.second_waited.caught_up += work;
        self.second_reaching += work;
        self.second_waited.caught_up_most = self.second_waited.caught_up_most.max(self.second_reaching);
        waits.new.add(tiles);
        waits.new.take_out(&waits.reached);
    }

    /// The open stroke's second's `instances` (in `style` on `layer`) come, for good: laid where its
    /// stroke has been as its second is next wanted, and kept for where it may yet come. With
    /// `clear`, its stamps before are gone (see [`Waits::clear`]).
    pub(super) fn second_waits_with(
        &mut self,
        gpu: &Gpu,
        instances: &[StampInstance],
        (style, layer): (StrokeStyle, procraft_engine::document::LayerId),
        clear: Option<bool>,
        (most, most_stamps): (u64, u64),
    ) {
        let full = self.full();
        self.carry_made(gpu, 1);
        let Some(waits) = self.second_waits.as_deref_mut() else { return };
        let Some(carried) = self.carried.get_mut(1) else { return };
        if let Some(afresh) = clear {
            carried.forget();
            waits.clear(afresh);
        }
        waits.of = Some((style, layer));
        let first = waits.kept.is_empty();
        let runs = carried.lots(instances, full, most, most_stamps);
        let begun = runs.iter().filter(|(run, begins)| *begins || (first && run.start == 0)).map(|(run, _)| run.start);
        waits.keep(instances, begun);
        self.second_waited.bytes_most = self.second_waited.bytes_most.max(waits.bytes());
        let everywhere = instances.iter().map(|s| stamp_work(s, full, false)).sum::<u64>();
        self.second_waited.everywhere += everywhere;
    }

    /// The second can't go on waiting: it is laid wherever it reaches (what there was of that laid
    /// already, piece by piece, where a render planned it: see [`Canvas::plan_second`]), and goes on
    /// as one that never waited.
    pub(super) fn second_waits_no_more(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        uniforms: &mut UniformData,
    ) {
        if let Some(waits) = self.second_waits.as_deref_mut() {
            if !waits.kept.is_empty() {
                waits.new.add(&waits.reached.rest());
            }
            self.settle_second(gpu, encoder, uniforms);
        }
        self.second_waits = None;
    }

    /// Whether `op` is one the open stroke's second can't wait through (see
    /// [`Canvas::waits_through`]).
    pub(super) fn ends_waiting(&self, op: &Op) -> bool {
        let Some(waits) = self.second_waits.as_deref() else { return false };
        !Canvas::waits_through(op, waits.of.as_ref().map(|(style, _)| style))
            || (self.carry_refused && matches!(op, Op::Stamps { second: true, .. }))
    }

    /// The tiles the open stroke has been to, its second laid there, while it waits for the rest:
    /// where its tip is laid.
    pub(super) fn second_laid_on(&self) -> Option<Tiles> {
        self.second_waits.as_deref().map(|waits| waits.reached.clone())
    }

    /// What its second has under `rect` was put aside: its tip, or (`held`) the stamps it holds back,
    /// are laid over it next.
    pub(super) fn second_put_aside(&mut self, held: bool, rect: IRect) {
        if let Some(waits) = self.second_waits.as_deref_mut() {
            waits.over.push(Over { held, rect, laid: Vec::new() });
        }
    }

    /// `stamps` were laid over what was last put aside.
    pub(super) fn second_laid_over(&mut self, stamps: Vec<StampInstance>) {
        if let Some(over) = self.second_waits.as_deref_mut().and_then(|w| w.over.last_mut()) {
            over.laid.push(stamps);
        }
    }

    /// What was put aside of the second came back (its tip gone, or with `held` the stamps it held).
    pub(super) fn second_put_back(&mut self, held: bool) {
        if let Some(waits) = self.second_waits.as_deref_mut() {
            waits.over.retain(|over| over.held != held);
        }
    }

    /// Lays what the open stroke's second has waited with where its stroke has been: on the tiles
    /// laid before, the stamps that came since; on those it came to since, all of them, lot by lot.
    /// Before anything reads the second, and before work recorded is sent as a piece.
    pub(super) fn settle_second(&mut self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder, uniforms: &mut UniformData) {
        let Some(mut waits) = self.second_waits.take() else { return };
        if waits.laid < waits.kept.len() || !waits.new.is_empty() {
            self.lay_waiting(gpu, encoder, uniforms, &mut waits);
        }
        self.second_waits = Some(waits);
    }

    fn lay_waiting(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        uniforms: &mut UniformData,
        waits: &mut Waits,
    ) {
        let full = self.full();
        let fault = self.waits_fault;
        let mut all = waits.reached.clone();
        all.add(&waits.new);
        let Some((style, layer)) = waits.of else {
            // (none of its stamps has come yet: nothing to catch up with)
            waits.reached = all;
            waits.new.clear();
            return;
        };
        let Some(rule) = by_rule(style.rendering) else { return };
        let offset = uniforms.push(&self.stamp_uniform(&style));
        let own_grain = self.full_grain_bind(&gpu.device, &style);
        let brush = own_grain.unwrap_or_else(|| self.brush_bind.clone());
        let before = self.before_view(gpu, layer, false);
        let (texture, target) = self.second_stroke.get(gpu);
        let (texture, target) = (texture.clone(), target.clone());
        let reach = TipReach::of(&style);
        self.rule_kind = crate::pass_times::Pass::RuleSecond;
        self.rule_out_made(gpu);
        let (new_about, all_about) = (waits.new.about(full), all.about(full));
        let was = waits.lot_laid();
        let nothing_new = waits.new.is_empty();
        // the stamps it lays, lot by lot: those laid before on the tiles it came to since, then those
        // that came since on all it has come to
        let (mut run, mut lots, mut early) = (Vec::new(), Vec::new(), 0);
        let mut order: Vec<usize> = (if nothing_new { was } else { 0 }..waits.lots.len()).collect();
        if fault == WaitsFault::LotsSwapped && !nothing_new {
            order.get_mut(..was).unwrap_or_default().reverse();
        }
        for i in order {
            let Some(lot) = waits.lot(i) else { continue };
            let Some(carried) = self.carried.get_mut(1) else { return };
            if i > was {
                carried.begin_lot();
            }
            let (from, now) = (run.len(), (i >= was).then_some(carried.lot));
            let late = waits.laid.clamp(lot.start, lot.end);
            if fault != WaitsFault::NotCaughtUp {
                waits.near(lot.start.max(waits.gone)..late, new_about, &mut run);
                early += run.len() - from;
            }
            waits.near(late..lot.end, all_about, &mut run);
            let joined = fault == WaitsFault::LotsJoined && now.is_none() && !lots.is_empty();
            if run.len() > from && !joined {
                lots.push(LotLaid { from, lot: now });
            }
        }
        let onto = (&texture, &target, &before);
        if let Some((buffer, first)) = self.second_upload(gpu, &run) {
            let only = Some(Only { early, new: &waits.new, all: &all });
            let laid = RuleLaid { rule, reach, carry: Some(1), lots: &lots, only };
            self.lay_by_rule(gpu, encoder, (offset, &brush), (&buffer, &run, first), onto, laid);
        }
        waits.laid = waits.kept.len();
        // what is laid over the second for now: put right under it, and laid, on the new tiles
        for over in waits.over.iter().filter(|_| !nothing_new) {
            let backup = if over.held {
                self.held_backups.get(1).and_then(Option::as_ref)
            } else {
                self.second_tip_backup.as_ref()
            };
            if let Some(backup) = backup {
                for r in waits.new.rects(full) {
                    let r = r.intersect(over.rect);
                    if !r.is_empty() {
                        gpu.copy_texture_to_texture(
                            encoder,
                            copy_at(&texture, r.x0, r.y0),
                            copy_at(backup, r.x0 - over.rect.x0, r.y0 - over.rect.y0),
                            extent(r.width(), r.height()),
                        );
                    }
                }
            }
            // (each pass of them rounded as it ended: a lot each)
            run.clear();
            lots.clear();
            for stamps in &over.laid {
                let from = run.len();
                run.extend(stamps.iter().filter(|s| !quad_reach(s).intersect(new_about).is_empty()));
                if run.len() > from {
                    lots.push(LotLaid { from, lot: None });
                }
            }
            if let Some((buffer, first)) = self.second_upload(gpu, &run) {
                let only = Some(Only { early: 0, new: &waits.new, all: &waits.new });
                let laid = RuleLaid { rule, reach, carry: None, lots: &lots, only };
                self.lay_by_rule(gpu, encoder, (offset, &brush), (&buffer, &run, first), onto, laid);
            }
        }
        waits.reached = all;
        waits.new.clear();
        // past the most kept, the oldest lots are laid where the stroke hasn't been, and let go
        if waits.kept.len() - waits.gone <= self.second_kept_most {
            return;
        }
        let waiting = waits.reached.rest();
        let about = waiting.about(full);
        run.clear();
        lots.clear();
        while waits.kept.len() - waits.gone > self.second_kept_most {
            let oldest = waits.lots.partition_point(|&from| from <= waits.gone).saturating_sub(1);
            let Some(lot) = waits.lot(oldest).filter(|_| oldest < waits.lot_laid()) else { break };
            let from = run.len();
            waits.near(lot.clone(), about, &mut run);
            if run.len() > from {
                lots.push(LotLaid { from, lot: None });
            }
            waits.gone = lot.end;
        }
        if let Some((buffer, first)) = self.second_upload(gpu, &run) {
            let only = Some(Only { early: 0, new: &waiting, all: &waiting });
            let laid = RuleLaid { rule, reach, carry: Some(1), lots: &lots, only };
            self.lay_by_rule(gpu, encoder, (offset, &brush), (&buffer, &run, first), onto, laid);
        }
        waits.let_go();
    }

    /// `stamps` given to the GPU for a pass recorded next: the buffer they are in, and the first's
    /// place there; none for none. (Each pass's after the last's until what is recorded is sent, then from the
    /// buffer's start again: the queue writes them all ahead of that work.)
    fn second_upload(&mut self, gpu: &Gpu, stamps: &[StampInstance]) -> Option<(wgpu::Buffer, u32)> {
        let n = stamps.len() as u64;
        if n == 0 {
            return None;
        }
        let size = size_of::<StampInstance>() as u64;
        let held = self.second_stamps.as_ref().map_or(0, |b| b.size() / size);
        if self.second_stamps_next + n > held {
            let most = Canvas::stamps_in_a_buffer(&gpu.device);
            let want = (held * 2).max(n.next_power_of_two()).max(UPLOADED_LEAST).min(most).max(n);
            let buffer = self.made_or_told(&gpu.device, |device| stamp_buffer(device, want))?;
            self.second_stamps = Some(buffer);
            self.second_stamps_next = 0;
        }
        let buffer = self.second_stamps.clone()?;
        let first = self.second_stamps_next;
        gpu.queue.write_buffer(&buffer, first * size, bytemuck::cast_slice(stamps));
        self.second_stamps_next += n;
        Some((buffer, u32::try_from(first).unwrap_or(0)))
    }

    /// The most of a second's stamps kept for the tiles they wait for (see [`KEPT_MOST`]): for tests.
    #[doc(hidden)]
    pub fn set_second_kept_most(&mut self, stamps: usize) {
        self.second_kept_most = stamps.max(1);
    }

    /// See [`KEPT_MOST`].
    pub(super) const SECOND_KEPT_MOST: usize = KEPT_MOST;
}

/// The row of tiles `about` begins in.
fn first_row(about: IRect) -> u32 {
    about.y0.max(0) as u32 / RULE_TILE
}

/// The work of stamp `s` laid only on `tiles`, looked at every few of a big stamp's rows.
fn laid_on(tiles: &Tiles, s: &StampInstance, reach: TipReach) -> f64 {
    let step = (quad_reach(s).height() / RULE_TILE / 8).max(1);
    let (mut held, mut of) = (0u64, 0u64);
    for (y, x0, x1) in tiles.spans(s, reach, step) {
        held += u64::from(tiles.count_in(y, x0, x1));
        of += u64::from(x1 - x0 + 1);
    }
    let full = IRect::new(0, 0, (tiles.across * RULE_TILE) as i32, (tiles.down * RULE_TILE) as i32);
    if of == 0 { 0.0 } else { stamp_work(s, full, false) as f64 * held as f64 / of as f64 }
}

/// A fault a test puts in seconds' catching up (see [`Canvas::emulate_waits_fault`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WaitsFault {
    #[default]
    None,
    /// A tile its stroke comes to takes the second's stamps from then on only.
    NotCaughtUp,
    /// Two lots a tile missed are laid the one for the other.
    LotsSwapped,
    /// The lots a tile missed aren't ended between them.
    LotsJoined,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stamp(x: f32, y: f32, radius: f32) -> StampInstance {
        StampInstance { center: [x, y], radius, roundness: 1.0, ..bytemuck::Zeroable::zeroed() }
    }

    /// Tiles kept as bits in rows are those of a plain list of them: added by runs, by rectangles
    /// and by stamps (those the rule's lists take), counted, told one by one and as runs, and as
    /// rectangles that cover each once; on a canvas wider than a word of them, its edges within
    /// tiles.
    #[test]
    fn a_set_of_tiles_is_the_tiles_put_in_it() {
        let (width, height) = (130 * 16 - 5, 9 * 16 - 7);
        let full = IRect::new(0, 0, width as i32, height as i32);
        let mut tiles = Tiles::none(width, height);
        let mut plain = vec![false; 130 * 9];
        assert!(tiles.is_empty() && tiles.about(full).is_empty() && tiles.rects(full).is_empty());
        for (y, x0, x1) in [(0, 0, 0), (1, 60, 70), (2, 60, 70), (3, 63, 64), (4, 0, 129), (7, 127, 129), (8, 5, 9)] {
            tiles.add_row(y, x0, x1);
            (x0..=x1).for_each(|x| plain[(y * 130 + x) as usize] = true);
        }
        tiles.add_rect(IRect::new(33, 17, 49, 33));
        for (x, y) in [(2, 1), (3, 1), (2, 2), (3, 2)] {
            plain[y * 130 + x] = true;
        }
        let same = |tiles: &Tiles, plain: &[bool]| {
            for y in 0..9u32 {
                let row: Vec<u32> = (0..130).filter(|x| plain[(y * 130 + x) as usize]).collect();
                assert_eq!((0..130).filter(|&x| tiles.holds(x, y)).collect::<Vec<_>>(), row);
                let runs: Vec<u32> = tiles.runs(y, 0, 129).flat_map(|(a, b)| a..=b).collect();
                assert_eq!(runs, row);
                for (x0, x1) in [(0, 129), (61, 66), (64, 64), (3, 127)] {
                    let within: Vec<u32> = row.iter().copied().filter(|x| (x0..=x1).contains(x)).collect();
                    assert_eq!(tiles.count_in(y, x0, x1) as usize, within.len());
                    assert_eq!(tiles.runs(y, x0, x1).flat_map(|(a, b)| a..=b).collect::<Vec<_>>(), within);
                }
            }
            assert_eq!(tiles.count() as usize, plain.iter().filter(|p| **p).count());
            let mut covered = vec![0u32; 130 * 9];
            for r in tiles.rects(full) {
                assert_eq!(r.intersect(full), r);
                for y in r.y0 / 16..(r.y1 + 15) / 16 {
                    (r.x0 / 16..(r.x1 + 15) / 16).for_each(|x| covered[(y * 130 + x) as usize] += 1);
                }
            }
            assert!(covered.iter().zip(plain).all(|(n, p)| *n == u32::from(*p)));
            assert_eq!(tiles.about(full), tiles.rects(full).into_iter().fold(IRect::EMPTY, IRect::union));
        };
        same(&tiles, &plain);
        let rest = tiles.rest();
        same(&rest, &plain.iter().map(|p| !p).collect::<Vec<_>>());
        // what stamps come to that it doesn't hold: the tiles the rule's lists give them
        let reach = TipReach { picture: true, disc: true, shaped: false };
        let stamps = [stamp(300.0, 60.0, 41.0), stamp(1990.0, 120.0, 70.0), stamp(f32::NAN, 3.0, 5.0)];
        let under = tiles.under(&stamps, reach, &tiles);
        for y in 0..9u32 {
            for x in 0..130u32 {
                let over = stamps.iter().take(2).any(|s| TightReach::of(s, reach).over(x as i32 * 16, y as i32 * 16));
                assert_eq!(under.holds(x, y), over && !tiles.holds(x, y), "tile {x}, {y}");
            }
        }
        // a stamp laid on all it reaches counts for all its work, on none of it for none
        let all = Tiles::none(width, height).rest();
        let s = stamps[0];
        assert_eq!(laid_on(&all, &s, reach) as u64, stamp_work(&s, full, false));
        assert_eq!(laid_on(&Tiles::none(width, height), &s, reach), 0.0);
        let tiles_of = all.spans(&s, reach, 1).map(|(_, a, b)| u64::from(b - a + 1)).sum::<u64>();
        let by_tile = tile_work(&s, reach) * tiles_of as f64 / stamp_work(&s, full, false) as f64;
        assert!((by_tile - 1.0).abs() < 0.15, "{by_tile}");
    }

    /// The stamps a second keeps: its lots where they began, those near a rectangle found past the
    /// blocks that reach nowhere near, and the oldest let go a block at a time, each lot left with
    /// its own.
    #[test]
    fn a_second_s_kept_stamps_keep_their_lots_as_the_oldest_go() {
        let mut waits = Waits::new(4000, 64);
        let lot = 1000;
        for n in 0..20 {
            let stamps: Vec<_> = (0..lot).map(|i| stamp((n * lot + i) as f32 * 0.19, 30.0, 4.0)).collect();
            waits.keep(&stamps, std::iter::once(0));
        }
        waits.laid = waits.kept.len();
        let at = |waits: &Waits, i: usize| {
            let lot = waits.lot(i).unwrap();
            (waits.kept[lot.start].center[0], lot.len())
        };
        assert_eq!((waits.lots.len(), waits.lot_laid()), (20, 19));
        assert_eq!(at(&waits, 7), (7000.0 * 0.19, 1000));
        let mut near = Vec::new();
        waits.near(2000..15000, IRect::new(1900, 0, 1910, 64), &mut near);
        let reached = |s: &StampInstance| !quad_reach(s).intersect(IRect::new(1900, 0, 1910, 64)).is_empty();
        assert_eq!(near.len(), waits.kept[2000..15000].iter().filter(|s| reached(s)).count());
        assert!(near.len() > 60 && near.iter().all(reached));
        // (nine lots laid everywhere: 9000 stamps, 8992 of them in whole blocks)
        waits.gone = 9000;
        waits.let_go();
        assert_eq!((waits.gone, waits.laid, waits.kept.len()), (8, 11008, 11008));
        assert_eq!((waits.lots.len(), waits.lot_laid()), (12, 11));
        assert_eq!(at(&waits, 1), (9000.0 * 0.19, 1000));
        assert_eq!(at(&waits, 11), (19000.0 * 0.19, 1000));
        assert_eq!(waits.boxes.len(), waits.kept.len().div_ceil(BLOCK));
    }
}
