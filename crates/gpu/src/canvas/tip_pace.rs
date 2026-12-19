//! How a stroke's own tip is laid while the GPU is behind (see [`Canvas::set_tip`]).
//!
//! The tip is the end of the stroke as it would be were the pen to lift now: what its smoothing
//! hasn't settled and its end taper still reaches (smoothed by 82%, the last 110 ms of a pen's stroke
//! and 180 of a finger's, with a taper twice that), laid anew every frame and taken off again. On a GPU that keeps up it costs nothing that shows. On one
//! that doesn't, it is most of the work: a phone's Adreno 710 laying a 229 px chalk brush took 0.4 ms
//! over a millisecond of its stroke, so 60 ms a frame over the tip alone, and showed 8 frames a
//! second, seconds behind the pen. There it is laid thinner: one stamp in so many, each as strong as
//! those it stands for laid over one another, no further apart than [`TIP_GAP`] of their size. The
//! line shows up to the pen; what it settles to, and the stroke itself, are laid whole as ever.

use procraft_engine::brush::Rendering;

use super::{Canvas, IRect, Op, Paced, StampInstance, TIP_WORK_LEAST, by_rule, stamps_work};

/// How far apart the stamps of a tip laid thinner may stand, of their size across.
const TIP_GAP: f64 = 0.13;

/// One stamp in how many a tip is laid at the thinnest, however close its stamps stand.
const TIP_EVERY_MOST: usize = 64;

/// How many renders in a row a tip must have had room for more of its stamps before it is laid with
/// twice as many: about half a second, so that it doesn't go back and forth from frame to frame.
const TIP_STAYS: u32 = 30;

/// A tip the GPU gets through in this while (ms, at the rate it was last seen at) isn't laid
/// thinner, whatever the frame took: it isn't what holds the stroke back.
const TIP_FREE_MS: f64 = 6.0;

/// How long after its last stamps came, the pen resting, a tip laid thinner is laid whole.
const TIP_RESTS: std::time::Duration = std::time::Duration::from_millis(100);

/// The work a render gives a stroke's own tip: all it has until the GPU falls behind, then half of
/// what the last was laid with, a little more each render the GPU keeps up with, up to three
/// quarters of what it last fell behind with (itself a little more each render), as the other tips'
/// is (see [`super::TIP_WORK_FIRST`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TipRoom {
    work: u64,
    ceiling: u64,
    /// One in how many of its stamps the tip is laid with, and the renders in a row it had room for
    /// more.
    every: usize,
    roomy: u32,
}

impl Default for TipRoom {
    fn default() -> TipRoom {
        TipRoom { work: u64::MAX, ceiling: u64::MAX, every: 1, roomy: 0 }
    }
}

impl TipRoom {
    /// The GPU had done the render before as this one began.
    pub(super) fn kept_up(&mut self) {
        self.ceiling = self.ceiling.saturating_add(self.ceiling / 500);
        if self.work < u64::MAX {
            let most = (self.ceiling / 4).saturating_mul(3);
            self.work = self.work.saturating_add(self.work / 16).min(most).max(TIP_WORK_LEAST);
        }
    }

    /// The GPU hadn't: the render before laid a tip of `laid` work.
    pub(super) fn fell_behind(&mut self, laid: u64) {
        self.ceiling = self.work.min(laid).max(TIP_WORK_LEAST);
        self.work = (self.ceiling / 2).max(TIP_WORK_LEAST);
    }

    /// Another stroke of the same brush begins: its tips find anew how much the GPU keeps up with.
    pub(super) fn begin(&mut self) {
        self.ceiling = u64::MAX;
    }

    /// One in how many of its stamps a tip that has room for one in `wanted` is laid with: fewer at
    /// once where it needs to be, more only once it had the room for a while ([`TIP_STAYS`]).
    /// (Always a power of two: laid thinner or fuller, the stamps of the thinner are among the
    /// fuller's, so the tip changes by stamps left out, not by others in their place.)
    fn settle(&mut self, wanted: usize) -> usize {
        if wanted >= self.every {
            (self.every, self.roomy) = (wanted, 0);
        } else {
            self.roomy += 1;
            if self.roomy >= TIP_STAYS {
                (self.every, self.roomy) = ((self.every / 2).max(1), 0);
            }
        }
        self.every
    }
}

/// One in how many of a tip's stamps (`instances`, along the stroke as `paced` has them) are laid to
/// keep their work within `room`, a power of two, and the most it may be: as far as leaves them
/// [`TIP_GAP`] of their size apart, whatever the room, and (built up gradually) as far as theirs add
/// up, or [`GRADUAL_EVERY`]. All of them where they don't go along a path (a tap's).
fn tip_every(
    instances: &[StampInstance],
    paced: &[Paced],
    full: IRect,
    (rendering, room): (Rendering, u64),
) -> (usize, usize) {
    let own = || paced.iter().filter(|p| p.copy == 0);
    let (from, to) = own().fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), p| (a.min(p.distance), b.max(p.distance)));
    let along = f64::from(to - from);
    if !along.is_finite() || along <= 0.0 {
        return (1, 1);
    }
    let across = instances.iter().map(|s| f64::from(s.radius) * 2.0).sum::<f64>() / instances.len().max(1) as f64;
    let a_pixel = own().count() as f64 / along;
    let most = ((TIP_GAP * across * a_pixel) as usize).clamp(1, TIP_EVERY_MOST);
    let most = if rendering == Rendering::Gradual {
        let alpha = instances.iter().map(|s| f64::from(s.alpha)).sum::<f64>() / instances.len().max(1) as f64;
        most.min(((1.0 / alpha.max(1e-3)) as usize).max(GRADUAL_EVERY))
    } else {
        most
    };
    let most = if most.is_power_of_two() { most } else { most.next_power_of_two() / 2 };
    let work = stamps_work(instances, full, false);
    let wanted = usize::try_from(work.div_ceil(room.max(1))).unwrap_or(usize::MAX).clamp(1, most);
    (wanted.next_power_of_two().min(most), most)
}

/// Whether the `at`th stamp of a stroke is the one laid of its group of `every` (a power of two), one
/// by one along the stroke: each group's by chance, the same one whenever it is asked, and one of
/// those laid with half as many to a group. (Evenly apart, they showed as rows of dots through a
/// grain.)
fn stands(at: usize, every: usize) -> bool {
    let levels = every.max(1).ilog2();
    let mut pick = at >> levels;
    for level in (0..levels).rev() {
        // (a bit of the place's and the level's hash)
        let mut h = (pick as u64 ^ (u64::from(level) << 48)).wrapping_add(0x9E37_79B9_7F4A_7C15);
        h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        pick = 2 * pick + usize::from((h >> 31) & 1 == 1);
    }
    pick == at
}

/// Which of a tip's stamps are laid, one in each `every` (a power of two) of each of a symmetry's
/// copies (see [`stands`]) and the last of each, with how many each stands for: the same ones from
/// frame to frame as the stroke goes on (`before`: the stamps it laid for good, all its copies').
fn thinned(paced: &[Paced], before: usize, every: usize) -> Vec<(usize, usize)> {
    let copies = paced.iter().map(|p| p.copy + 1).max().unwrap_or(1);
    let before = before / copies;
    let mut given = vec![0usize; copies];
    for p in paced {
        if let Some(n) = given.get_mut(p.copy) {
            *n += 1;
        }
    }
    let (mut come, mut since) = (vec![0usize; copies], vec![0usize; copies]);
    let mut kept = Vec::with_capacity(paced.len() / every.max(1) + copies);
    for (i, p) in paced.iter().enumerate() {
        let (Some(come), Some(since), Some(&given)) = (come.get_mut(p.copy), since.get_mut(p.copy), given.get(p.copy))
        else {
            continue;
        };
        *since += 1;
        if stands(before + *come, every) || *come + 1 == given {
            kept.push((i, std::mem::take(since)));
        }
        *come += 1;
    }
    kept
}

/// One stamp in how many a tip built up gradually by its rule is laid with, whatever its strength: its
/// stamps add up (see [`standing_for`]) as far as full, which a strong one is at once.
const GRADUAL_EVERY: usize = 4;

/// How strong a stamp of `alpha` standing for `stamps` like it is laid, one laid by its stroke's rule,
/// whose passes take a stamp's strength whole (the plain pass works it out for each pixel, see
/// `stamp_paint_within` in stamp.wgsl). Built up gradually, a stamp adds to a pixel by its cover of
/// the square of what is left: one over what is left grows by the cover, stamp by stamp, so theirs
/// add up, wherever on the shape. Towards its transfer, as strong as they come to laid over one
/// another where the shape covers a pixel by half, as it does along its soft edge (under its middle
/// the paint comes to its full either way): matched where it covers a pixel whole, the edge came out
/// fainter than it is, the line narrower where its thinner end began.
fn standing_for(rendering: Rendering, alpha: f32, stamps: usize) -> f32 {
    const HALF: f32 = 0.5;
    if stamps <= 1 {
        return alpha;
    }
    if rendering == Rendering::Gradual {
        return (alpha * stamps as f32).min(1.0);
    }
    let left = (1.0 - HALF * alpha.clamp(0.0, 1.0)).powi(i32::try_from(stamps).unwrap_or(i32::MAX));
    ((1.0 - left) / HALF).min(1.0)
}

impl Canvas {
    /// Whether a stroke's own tip is laid thinner while the GPU is behind, and what is left of one
    /// taken off again left out, as it is unless a test compares it with a tip laid whole each frame.
    #[doc(hidden)]
    pub fn set_own_tips_paced(&mut self, on: bool) {
        self.own_tips_paced = on;
    }

    /// One in how many of its stamps the open stroke's own tip was last laid with (1: all of them).
    pub fn tip_thinned(&self) -> usize {
        self.tip_every
    }

    /// When the open stroke's own tip, showing laid thinner, is to be laid whole if the pen has gone no
    /// further by then (the next render that shows the canvas does): whoever draws the frames draws one
    /// then. Left thinner, the line's end kept the look of it until the pen lifted.
    pub fn tip_rests_at(&self) -> Option<std::time::Instant> {
        let thinner = self.tip.is_some() && self.tip_every > 1 && self.shows_own_tip();
        self.tip_given.filter(|_| thinner).map(|at| at + TIP_RESTS)
    }

    /// Lays the tip whole where the pen has rested (see [`Canvas::tip_rests_at`]).
    pub(super) fn lay_rested_tip(&mut self) {
        if self.ops.is_empty() && self.tip_rests_at().is_some_and(|at| std::time::Instant::now() >= at) {
            let stamps = std::mem::take(&mut self.tip_shown);
            self.set_tip(&stamps);
            self.tip_whole = true;
        }
    }

    /// Whether the open stroke's tip is its own (see [`Canvas::set_tip`]): not a dual brush's nor one
    /// laid in place, which are laid as far as their work goes (see [`Canvas::tips_within`]).
    pub(super) fn shows_own_tip(&self) -> bool {
        self.active.is_some_and(|a| a.second.is_none() && !a.style.in_place())
    }

    /// The render before is known to have been done, or not, as this one begins (see
    /// [`Canvas::keep_tips_to_the_gpu`]): the room the stroke's own tip has from it.
    pub(super) fn own_tip_kept_to_the_gpu(&mut self, kept_up: bool) {
        let laid = std::mem::take(&mut self.tip_laid);
        let free = self.dry_rate_set.or(self.dry_rate).map_or(0.0, |rate| rate * TIP_FREE_MS);
        if kept_up {
            self.tip_room.kept_up();
        } else if laid > 0 && laid as f64 > free {
            self.tip_room.fell_behind(laid);
        }
    }

    /// `ops` with the stroke's own tip among them laid thinner where its room doesn't cover it.
    pub(super) fn own_tip_within(&mut self, mut ops: Vec<Op>) -> Vec<Op> {
        let own = self.shows_own_tip();
        let Some(at) = ops.iter().rposition(|op| matches!(op, Op::SaveTip(_))).filter(|_| own) else { return ops };
        let full = self.full();
        let whole = std::mem::take(&mut self.tip_whole);
        let (mut every, mut laid) = (1, 0u64);
        for op in ops.iter_mut().skip(at) {
            let Op::Stamps { tip: true, second: false, instances, wet, picks, times, style, .. } = op else { continue };
            let (wanted, most) = tip_every(instances, times, full, (style.rendering, self.tip_room.work));
            every = if whole { 1 } else { self.tip_room.settle(wanted).min(most) };
            if every > 1 {
                let kept = thinned(times, self.laid_count, every);
                let builds_up = style.rendering != Rendering::Strongest;
                let by_its_rule = by_rule(style.rendering).is_some();
                *instances = kept
                    .iter()
                    .filter_map(|&(i, stamps)| {
                        let s = instances.get(i)?;
                        let [press, bleed, transfer, _] = s.more;
                        Some(match (builds_up, by_its_rule) {
                            (false, _) => *s,
                            (true, true) => {
                                StampInstance { alpha: standing_for(style.rendering, s.alpha, stamps), ..*s }
                            }
                            (true, false) => StampInstance { more: [press, bleed, transfer, stamps as f32], ..*s },
                        })
                    })
                    .collect();
                *wet = kept.iter().filter_map(|&(i, _)| wet.get(i).copied()).collect();
                *picks = kept.iter().filter_map(|&(i, _)| picks.get(i).copied()).collect();
                *times = kept.iter().filter_map(|&(i, _)| times.get(i).copied()).collect();
                // (not the tip given: it doesn't stay, the next is laid anew)
                self.tip_cut = true;
            }
            laid = laid.saturating_add(stamps_work(instances, full, false));
        }
        (self.tip_every, self.tip_laid) = (every, laid);
        ops
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn along(n: usize, step: f32, copies: usize) -> Vec<Paced> {
        (0..n * copies)
            .map(|i| Paced { time_ms: i as f64, distance: (i / copies) as f32 * step, copy: i % copies })
            .collect()
    }

    /// The stamps kept of a tip are one in each so many of each of a symmetry's copies, the same from
    /// frame to frame as the stroke goes on, the last of each copy always; they stand for all; and
    /// those of a thinner tip are among those of a fuller one.
    #[test]
    fn a_thinner_tip_keeps_the_same_stamps_from_frame_to_frame_and_each_copy_s_last() {
        for (copies, every) in [(1usize, 8usize), (2, 8), (4, 4), (1, 64), (1, 1)] {
            let n = 40 * every;
            let places = |before: usize, every: usize| -> Vec<(usize, usize)> {
                let paced = along(n, 2.0, copies);
                let kept = thinned(&paced, before * copies, every);
                assert_eq!(kept.iter().map(|k| k.1).sum::<usize>(), n * copies, "each stamp is stood for once");
                assert!(kept.iter().all(|k| k.1 < 2 * every), "stamps too far apart");
                for copy in 0..copies {
                    assert!(kept.iter().any(|&(i, _)| i == (n - 1) * copies + copy), "copy {copy}'s last is left out");
                }
                kept.iter().map(|&(i, _)| (before + i / copies, i % copies)).collect()
            };
            // (the last of the first, laid as the pen's end, isn't one of those kept on)
            let both = |p: &&(usize, usize)| p.0 >= 107 && p.0 < 100 + n - 1;
            let (first, next) = (places(100, every), places(107, every));
            let (a, b): (Vec<_>, Vec<_>) = (first.iter().filter(both).collect(), next.iter().filter(both).collect());
            assert_eq!(a, b, "{copies} copies: other stamps as the stroke went on");
            let (least, most) = (copies * ((n - 7) / every - 2), copies * (n / every + 1));
            assert!((least..=most).contains(&a.len()), "{} kept of each {}", a.len(), n * copies);
            let fuller = places(100, (every / 2).max(1));
            assert!(first.iter().all(|p| fuller.contains(p)), "one in {every}: others than one in half as many");
        }
    }

    /// One stamp as strong as several: towards a transfer where its shape covers a pixel by half, built
    /// up gradually wherever on the shape, as near as the rule's steps; never past full, and one that
    /// stands for itself alone as it is.
    #[test]
    fn a_stamp_standing_for_several_is_as_strong_as_they_are() {
        for (alpha, n) in [(0.1f32, 4usize), (0.02, 40), (0.05, 8), (0.0, 7)] {
            let over = (0..n).fold(0.0f32, |a, _| a + 0.5 * alpha * (1.0 - a));
            let one = standing_for(Rendering::Capped, alpha, n);
            assert!((0.5 * one - over).abs() < 1e-5, "{alpha} x {n}");
        }
        for (alpha, n, shape) in [(0.05f32, 8usize, 1.0f32), (0.05, 8, 0.2), (0.2, 4, 0.5), (0.02, 8, 0.7)] {
            // (a pixel ten such groups of stamps go over)
            let laid =
                |cover: f32, stamps: usize| (0..stamps).fold(0.0f32, |a, _| a + cover * shape * (1.0 - a) * (1.0 - a));
            let (all, fewer) = (laid(alpha, 10 * n), laid(standing_for(Rendering::Gradual, alpha, n), 10));
            assert!((all - fewer).abs() < 0.03, "{alpha} x {n} under {shape}: {all} against {fewer}");
        }
        for rendering in [Rendering::Capped, Rendering::Gradual] {
            let of = |alpha, n| standing_for(rendering, alpha, n);
            assert_eq!((of(0.4, 1), of(1.0, 1), of(1.0, 3)), (0.4, 1.0, 1.0));
        }
    }

    /// The room halves as the GPU falls behind, from what was laid, and grows back no further than
    /// three quarters of what it fell behind with for a while; a GPU that keeps up never has any.
    #[test]
    fn a_tip_s_room_is_all_of_it_until_the_gpu_falls_behind() {
        let mut room = TipRoom::default();
        (0..10_000).for_each(|_| room.kept_up());
        assert_eq!(room, TipRoom::default(), "a GPU that keeps up lays all of the tip");
        room.fell_behind(40 << 20);
        assert_eq!(room.work, 20 << 20, "half of what it was behind with");
        (0..60).for_each(|_| room.kept_up());
        assert!(room.work > 28 << 20 && room.work < 36 << 20, "{}", room.work);
        (0..40).for_each(|_| room.fell_behind(room.work));
        assert_eq!(room.work, TIP_WORK_LEAST);
    }

    /// A tip is laid thinner at once, and fuller only after half a second of frames with the room for
    /// it, by twice the stamps: a GPU at the edge of keeping up doesn't have it go back and forth.
    #[test]
    fn a_tip_laid_thinner_stays_so_for_a_while() {
        let mut room = TipRoom::default();
        assert_eq!((room.settle(1), room.settle(8)), (1, 8));
        // (room for one in four and one in eight by turns, frame by frame)
        assert!((0..400).all(|k| room.settle(if k % 2 == 0 { 4 } else { 8 }) == 8), "back and forth");
        let stay = TIP_STAYS as usize;
        let laid: Vec<usize> = (0..4 * stay).map(|_| room.settle(1)).collect();
        assert_eq!(laid.windows(2).filter(|w| w[0] != w[1]).count(), 3, "{laid:?}");
        assert_eq!((laid[stay - 2], laid[stay - 1], laid[4 * stay - 1]), (8, 4, 1));
    }
}
