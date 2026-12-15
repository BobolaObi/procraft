//! Whether a GPU's fragment passes lay a stroke by its rule as the plain pass lays it (see
//! `fragments.rs`): checked once on each device whose canvases go without compute passes yet draw
//! into half floats, before the first stroke that would be laid so; where they don't, those strokes
//! go through the plain pass.
//!
//! A moto g56's PowerVR B-Series BXM-8-256 on OpenGL ES goes without compute passes, its smudge
//! windows having come out wrong (see `window_check.rs`). Every stroke was then laid by its rule in
//! fragment passes, and its strokes and the brush library's sample strokes came out empty, while
//! the same brush laid by the plain pass had painted on that GPU a few days before. So where
//! strokes are in half floats, one that builds up "over" or keeps the strongest is laid by the
//! plain pass, as wherever there are compute passes: the fragment passes would lay it no otherwise.
//! A stroke building up gradually or towards its transfer needs its rule, and the fragment passes
//! laying it are checked first with one the plain pass lays alike: a small stroke built up "over"
//! from nothing, laid both ways, read back and compared. Where they come apart (or the check
//! can't be made), those strokes are laid by the plain pass as on a GPU that can't run their rule
//! at all, each stamp drawn over as its prediction is: near what the rule lays, where the rule's
//! passes would lay nothing. Strokes kept in 8 bits (an old GPU's: see `Gpu::headless_old`) build
//! up in the half floats the fragment passes keep beside them, and always go through them.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Instant;

use procraft_engine::brush::{GrainMode, Rendering};
use procraft_engine::document::Document;
use procraft_engine::geom::Vec2;
use procraft_engine::stroke::Stamp;

use super::carry_check::read_floats;
use super::{Canvas, StrokeStyle, StrokeTool};
use crate::{Gpu, GpuError};

/// How a test makes the fragment passes laying a rule go wrong on a device (see
/// [`Gpu::emulate_rule_fault`]).
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleFault {
    /// As this GPU lays them.
    None,
    /// They lay nothing, as the moto g56's PowerVR left its strokes.
    Blank,
    /// The check can't be made (as a GPU that fails a readback, or loses its device, can't).
    CheckFails,
}

impl RuleFault {
    fn from_u8(v: u8) -> RuleFault {
        match v {
            1 => RuleFault::Blank,
            2 => RuleFault::CheckFails,
            _ => RuleFault::None,
        }
    }

    fn as_u8(self) -> u8 {
        match self {
            RuleFault::None => 0,
            RuleFault::Blank => 1,
            RuleFault::CheckFails => 2,
        }
    }
}

/// A device's check (see the module's note), shared with its clones.
#[derive(Default)]
pub(crate) struct RuleCheck {
    /// Whether strokes are laid by their rule in fragment passes on the device: the check's
    /// finding, once made.
    lays: OnceLock<bool>,
    /// A test's fault (see [`RuleFault`]).
    fault: AtomicU8,
}

impl Gpu {
    /// Whether this device's fragment passes lay strokes by their rule (see the module's note):
    /// checked the first time it is asked, once a run.
    pub(crate) fn lays_rule_in_fragments(&self) -> bool {
        *self.rule_check.lays.get_or_init(|| rule_checked(self))
    }

    /// [`Gpu::lays_rule_in_fragments`], checking now if it hasn't been. For tests.
    #[doc(hidden)]
    pub fn check_rule_in_fragments(&self) -> bool {
        self.lays_rule_in_fragments()
    }

    /// What the check found on this device, if it has been made. For tests.
    #[doc(hidden)]
    pub fn rule_in_fragments_checked(&self) -> Option<bool> {
        self.rule_check.lays.get().copied()
    }

    /// Makes the fragment passes laying a rule go wrong on this device as `fault` says. For tests
    /// on GPUs that lay them right.
    #[doc(hidden)]
    pub fn emulate_rule_fault(&self, fault: RuleFault) {
        self.rule_check.fault.store(fault.as_u8(), Ordering::Relaxed);
    }

    /// The fault a test has made (see [`Gpu::emulate_rule_fault`]).
    pub(crate) fn rule_fault(&self) -> RuleFault {
        RuleFault::from_u8(self.rule_check.fault.load(Ordering::Relaxed))
    }
}

/// The check's canvas, a side.
const SIDE: u32 = 64;
/// The check's stroke's stamps.
const STAMPS: usize = 40;
/// How far apart a channel of the two may come and still be the same: three levels of 8 bits (the
/// plain pass blends each stamp in the GPU's blender, rounded to half floats, the fragment passes
/// a pixel's stamps in their shader).
const SAME_WITHIN: f32 = 3.0 / 255.0;
/// How many texels may come further apart than that and the two still lay alike: one in a hundred
/// (fragment passes that lay nothing leave most of the stroke's apart).
const MOST_APART: usize = (SIDE * SIDE / 100) as usize;
/// The least of the check's stroke's paint (its texels' alpha added up) the plain pass may lay
/// for the check to go by it: less, and the plain pass is laying nothing either.
const LEAST_PAINT: f32 = 50.0;

/// Whether this GPU's fragment passes lay a rule as the plain pass does, said in the log with what
/// it took.
fn rule_checked(gpu: &Gpu) -> bool {
    let started = Instant::now();
    let checked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| apart(gpu)));
    let ms = started.elapsed().as_secs_f64() * 1e3;
    let off = "strokes building up gradually or towards their transfer laid by the plain pass";
    match checked {
        Ok(Ok(Apart { texels, most, plain, rule })) if texels <= MOST_APART => {
            log::info!(
                "strokes laid by their rule in fragment passes come out as by the plain pass on this GPU: gradual \
                 and capped strokes laid so (paint {rule:.1} against {plain:.1}, {texels} texels apart, by {most:.4} \
                 at most; checked in {ms:.1} ms)"
            );
            true
        }
        Ok(Ok(Apart { texels, most, plain, rule })) => {
            log::warn!(
                "strokes laid by their rule in fragment passes come out wrong on this GPU: {off} ({texels} of {} \
                 texels apart, by {most:.3} at most; paint {rule:.1} against {plain:.1}; checked in {ms:.1} ms)",
                SIDE * SIDE
            );
            false
        }
        Ok(Err(e)) => {
            log::warn!(
                "the fragment passes laying a rule couldn't be checked on this GPU ({e}): {off} (in {ms:.1} ms)"
            );
            false
        }
        Err(panic) => {
            log::warn!(
                "the fragment passes laying a rule couldn't be checked on this GPU (it panicked: {}): {off} (in \
                 {ms:.1} ms)",
                crate::panic_message(panic.as_ref())
            );
            false
        }
    }
}

/// What the check found: how many texels the two ways lay apart and by how much at most, and the
/// paint each laid (its texels' alpha added up).
struct Apart {
    texels: usize,
    most: f32,
    plain: f32,
    rule: f32,
}

/// The check's stroke laid both ways (see [`laid`]), compared.
fn apart(gpu: &Gpu) -> Result<Apart, GpuError> {
    if gpu.rule_fault() == RuleFault::CheckFails {
        return Err(GpuError::Failed("a test's check failing".to_owned()));
    }
    let (plain, rule) = (laid(gpu, false)?, laid(gpu, true)?);
    if plain.len() != rule.len() {
        return Err(GpuError::Failed("the check's two strokes read back unlike".to_owned()));
    }
    let paint = |floats: &[f32]| floats.as_chunks::<4>().0.iter().map(|t| t[3]).sum::<f32>();
    let found = Apart { texels: 0, most: 0.0, plain: paint(&plain), rule: paint(&rule) };
    if found.plain.is_nan() || found.plain < LEAST_PAINT {
        return Err(GpuError::Failed(format!("the plain pass laid {:.1} of the check's paint", found.plain)));
    }
    Ok(plain.as_chunks::<4>().0.iter().zip(rule.as_chunks::<4>().0).fold(found, |mut found, (a, b)| {
        let off = a.iter().zip(b).fold(0.0f32, |m, (x, y)| {
            let d = (x - y).abs();
            // (a NaN on either side is as far apart as can be)
            if d.is_nan() { f32::INFINITY } else { m.max(d) }
        });
        if off > SAME_WITHIN {
            found.texels += 1;
        }
        found.most = found.most.max(off);
        found
    }))
}

/// The check's stroke laid in one frame on a canvas of its own, by its rule in fragment passes
/// (`in_fragments`) or by the plain pass: its half floats, as floats. One stroke building up
/// "over", which the two lay alike, through a shape and a moving grain.
fn laid(gpu: &Gpu, in_fragments: bool) -> Result<Vec<f32>, GpuError> {
    let mut doc = Document::new(SIDE, SIDE);
    // (without the brushes' images: a shape and grain read the stand-ins, all full)
    let mut canvas = Canvas::make(gpu, &doc, None, false)?;
    canvas.fill_rest(gpu, &doc);
    canvas.checking_rule = Some(in_fragments);
    let style = StrokeStyle {
        rendering: Rendering::BuildUp,
        shape: Some(0),
        grain: Some(0),
        grain_mode: GrainMode::Moving,
        grain_depth: 0.8,
        grain_scale: 20.0,
        hardness: 0.6,
        ..StrokeStyle::new(StrokeTool::Paint, [0.7, 0.25, 0.1], 0.9)
    };
    canvas.begin_stroke(doc.current(), style);
    if canvas.lays_in_fragments(style.rendering) != in_fragments {
        return Err(GpuError::Failed("the check's stroke isn't laid as asked".to_owned()));
    }
    canvas.add_stamps(&stamps());
    canvas.render(gpu, &mut doc, None);
    read_floats(gpu, &canvas.stroke)
}

/// The check's stroke's stamps, of all sizes, turns, squashes and strengths along a wave across
/// the canvas, overlapping.
fn stamps() -> Vec<Stamp> {
    (0..STAMPS)
        .map(|i| {
            let t = i as f32;
            let x = 8.0 + 1.2 * t;
            let y = 32.0 + (t * 0.23).sin() * 14.0;
            Stamp {
                angle: t * 0.37,
                roundness: 0.4 + 0.6 * (t * 0.11).sin().abs(),
                grain_offset: Vec2::new(t * 1.7, t * 0.9),
                time_ms: f64::from(t) * 4.0,
                ..Stamp::round(Vec2::new(x, y), 3.0 + 6.0 * (t * 0.13).sin().abs(), 0.2 + 0.7 * (t * 0.061).cos().abs())
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WindowFault;

    /// A device sent without compute passes by its smudge windows, with its fragment passes laying
    /// as `fault` says: its first canvas made (which makes its pipelines so).
    fn without_compute(fault: RuleFault) -> Option<Gpu> {
        let gpu = Gpu::headless().ok()?;
        if !(gpu.computes() && gpu.draws_half_floats()) {
            eprintln!("skipped: no full GPU");
            return None;
        }
        gpu.emulate_window_fault(WindowFault::ComputeIdle);
        gpu.emulate_rule_fault(fault);
        drop(Canvas::new(&gpu, &Document::new(8, 8)).ok()?);
        Some(gpu)
    }

    /// The check's stroke comes out alike both ways where the fragment passes lay as this GPU lays
    /// them (and paints well past the least the check goes by), so the check lets them lay
    /// gradual and capped strokes.
    #[test]
    fn the_check_s_stroke_is_laid_alike_both_ways_and_the_fragment_passes_keep_the_rules() {
        let Some(gpu) = without_compute(RuleFault::None) else { return };
        let found = apart(&gpu).unwrap();
        println!(
            "paint by the plain pass {:.1}, by the rule in fragment passes {:.1}; {} texels apart (by {:.5} at most)",
            found.plain, found.rule, found.texels, found.most
        );
        assert!(found.texels <= MOST_APART, "{} texels apart, by {} at most", found.texels, found.most);
        assert!(found.plain > LEAST_PAINT * 4.0, "{}", found.plain);
        assert!(gpu.check_rule_in_fragments());
        assert_eq!(gpu.errors(), 0);
    }

    /// Fragment passes that lay nothing (the moto g56's PowerVR) are found out, and so is a check
    /// that can't be made: either way the rules' strokes go through the plain pass.
    #[test]
    fn fragment_passes_laying_nothing_or_unchecked_leave_the_rules_to_the_plain_pass() {
        let Some(blank) = without_compute(RuleFault::Blank) else { return };
        let found = apart(&blank).unwrap();
        assert!(found.texels > MOST_APART * 5, "{} texels apart", found.texels);
        assert!(found.rule < 1.0 && found.plain > LEAST_PAINT, "{} against {}", found.rule, found.plain);
        assert!(!blank.check_rule_in_fragments());
        let Some(unchecked) = without_compute(RuleFault::CheckFails) else { return };
        assert!(apart(&unchecked).is_err());
        assert!(!unchecked.check_rule_in_fragments());
        for gpu in [&blank, &unchecked] {
            assert_eq!(gpu.errors(), 0);
        }
    }

    /// Faults read back as they were made.
    #[test]
    fn faults_go_and_come_back_as_numbers() {
        for fault in [RuleFault::None, RuleFault::Blank, RuleFault::CheckFails] {
            assert_eq!(RuleFault::from_u8(fault.as_u8()), fault);
        }
        assert_eq!(RuleFault::from_u8(9), RuleFault::None);
    }
}
