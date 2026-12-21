//! Whether a GPU's fragment passes lay paint in place at all (wet paint, and dry paint laid in place:
//! see `fragments.rs`): checked once on each device whose canvases go without compute passes,
//! ahead of the strokes it is for (see [`Gpu::check_in_place_ahead`]).
//!
//! A moto g56's PowerVR B-Series BXM-8-256 on OpenGL ES goes without compute passes, its smudge
//! windows having come out wrong (see `window_check.rs`), and its fragment passes lay nothing by a
//! stroke's rule (see `rule_check.rs`). Wet paint and dry paint laid in place (Uniform Blending)
//! go through fragment passes too there, in windows of textures (see
//! `Canvas::lay_window_in_fragments`), and came out empty as well: every pencil, paint and
//! gouache brush drew nothing on that phone while the pens drew, its log naming every stroke laid.
//! So a small stroke of each kind is laid in them on a canvas of its own, its layer read back, and
//! the paint laid weighed against the same stamps laid dry by the plain pass. Where either kind
//! lays next to nothing (or the check can't be made), wet paint and paint laid in place are laid
//! dry by the plain pass on that device (see [`Canvas::laid_here`]): without the wet mix, and built
//! up as the plain pass builds paint up rather than each pixel taking only the room it has left,
//! but painting. A stroke begun while the check is being made ahead is laid so too.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::Instant;

use procraft_engine::document::Document;
use procraft_engine::geom::Vec2;
use procraft_engine::stroke::Stamp;

use super::{Canvas, StrokeStyle, StrokeTool};
use crate::{Gpu, GpuError};

/// How a test makes the fragment passes laying paint in place go wrong on a device (see
/// [`Gpu::emulate_place_fault`]).
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceFault {
    /// As this GPU lays them.
    None,
    /// They lay nothing, as the moto g56's PowerVR left its pencils' and wet brushes' strokes.
    Blank,
    /// The check can't be made (as a GPU that fails a readback, or loses its device, can't).
    CheckFails,
}

impl PlaceFault {
    fn from_u8(v: u8) -> PlaceFault {
        match v {
            1 => PlaceFault::Blank,
            2 => PlaceFault::CheckFails,
            _ => PlaceFault::None,
        }
    }

    fn as_u8(self) -> u8 {
        match self {
            PlaceFault::None => 0,
            PlaceFault::Blank => 1,
            PlaceFault::CheckFails => 2,
        }
    }
}

/// A device's check (see the module's note), shared with its clones.
#[derive(Default)]
pub(crate) struct PlaceCheck {
    /// Whether paint is laid in place in fragment passes on the device: the check's finding, once
    /// made.
    lays: OnceLock<bool>,
    /// It is made ahead (see [`Gpu::check_in_place_ahead`]): until it is done, nothing waits for it.
    ahead: AtomicBool,
    /// A test's fault (see [`PlaceFault`]).
    fault: AtomicU8,
}

impl Gpu {
    /// Whether this device's fragment passes lay paint in place (see the module's note), as a
    /// stroke that would be laid so begins: as the check found; not while it is being made ahead;
    /// and where it never was begun, checked here.
    pub(crate) fn lays_in_place_in_fragments(&self) -> bool {
        match self.place.lays.get() {
            Some(lays) => *lays,
            None if self.place.ahead.load(Ordering::Relaxed) => false,
            None => self.check_in_place(),
        }
    }

    /// Makes the check (see the module's note) on this thread if it hasn't been made and the
    /// device's canvases go without compute passes, once a run: ahead of the strokes it is for,
    /// which go on without waiting for it. For a thread that neither draws nor takes input, once
    /// the canvases' pipelines are made (before, it does nothing).
    pub fn check_in_place_ahead(&self) {
        if self.canvas_pipelines.get().is_none_or(|p| p.compute.is_some()) {
            return;
        }
        self.place.ahead.store(true, Ordering::Relaxed);
        self.check_in_place();
    }

    /// Whether this device's fragment passes lay paint in place, checked now if it hasn't been
    /// (waited for, where another thread is at it).
    #[doc(hidden)]
    pub fn check_in_place(&self) -> bool {
        *self.place.lays.get_or_init(|| place_checked(self))
    }

    /// What the check found on this device, if it has been made. For tests.
    #[doc(hidden)]
    pub fn in_place_checked(&self) -> Option<bool> {
        self.place.lays.get().copied()
    }

    /// Makes the fragment passes laying paint in place go wrong on this device as `fault` says. For
    /// tests on GPUs that lay it right.
    #[doc(hidden)]
    pub fn emulate_place_fault(&self, fault: PlaceFault) {
        self.place.fault.store(fault.as_u8(), Ordering::Relaxed);
    }

    /// The fault a test has made (see [`Gpu::emulate_place_fault`]).
    pub(crate) fn place_fault(&self) -> PlaceFault {
        PlaceFault::from_u8(self.place.fault.load(Ordering::Relaxed))
    }
}

/// The check's canvas, a side.
const SIDE: u32 = 64;
/// The check's stroke's stamps.
const STAMPS: usize = 32;
/// The least of the check's paint (its layer's alpha added up) the plain pass may lay for the
/// check to go by it: less, and the plain pass is laying nothing either.
const LEAST_PAINT: f32 = 50.0;
/// The least share of the plain pass's paint each kind laid in place is to lay: fragment passes
/// that lay nothing lay none; those that work lay well over half of it.
const LEAST_SHARE: f32 = 0.1;

/// The paint the check's stroke laid each way: dry by the plain pass, dry laid in place, wet.
#[derive(Debug)]
struct Laid {
    plain: f32,
    in_place: f32,
    wet: f32,
}

impl Laid {
    fn lays(&self) -> bool {
        self.in_place >= self.plain * LEAST_SHARE && self.wet >= self.plain * LEAST_SHARE
    }
}

/// Whether this GPU's fragment passes lay paint in place, said in the log with what it took.
fn place_checked(gpu: &Gpu) -> bool {
    let started = Instant::now();
    let checked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| weighed(gpu)));
    let ms = started.elapsed().as_secs_f64() * 1e3;
    let off = "wet paint and paint laid in place laid dry by the plain pass";
    match checked {
        Ok(Ok(laid)) if laid.lays() => {
            log::info!(
                "paint laid in place in fragment passes comes out on this GPU (laid in place {:.1}, wet {:.1}, \
                 against {:.1} by the plain pass; checked in {ms:.1} ms)",
                laid.in_place,
                laid.wet,
                laid.plain
            );
            true
        }
        Ok(Ok(laid)) => {
            log::warn!(
                "paint laid in place in fragment passes comes out empty on this GPU: {off} (laid in place {:.1}, \
                 wet {:.1}, against {:.1} by the plain pass; checked in {ms:.1} ms)",
                laid.in_place,
                laid.wet,
                laid.plain
            );
            false
        }
        Ok(Err(e)) => {
            log::warn!(
                "paint laid in place in fragment passes couldn't be checked on this GPU ({e}): {off} (in {ms:.1} ms)"
            );
            false
        }
        Err(panic) => {
            log::warn!(
                "paint laid in place in fragment passes couldn't be checked on this GPU (it panicked: {}): {off} (in \
                 {ms:.1} ms)",
                crate::panic_message(panic.as_ref())
            );
            false
        }
    }
}

/// The check's stroke laid each way (see [`laid`]), weighed.
fn weighed(gpu: &Gpu) -> Result<Laid, GpuError> {
    if gpu.place_fault() == PlaceFault::CheckFails {
        return Err(GpuError::Failed("a test's check failing".to_owned()));
    }
    let wet = StrokeStyle {
        wet_pull: Some(0.6),
        load: 0.8,
        dilution: 0.2,
        hardness: 0.6,
        ..StrokeStyle::new(StrokeTool::Paint, [0.7, 0.25, 0.1], 1.0)
    };
    let in_place = StrokeStyle { laid_in_place: true, mixes: true, ..wet.dry() };
    let plain = StrokeStyle { laid_in_place: false, ..wet.dry() };
    let found = Laid { plain: laid(gpu, plain)?, in_place: laid(gpu, in_place)?, wet: laid(gpu, wet)? };
    if found.plain.is_nan() || found.plain < LEAST_PAINT {
        return Err(GpuError::Failed(format!("the plain pass laid {:.1} of the check's paint", found.plain)));
    }
    Ok(found)
}

/// The paint (its layer's alpha added up) the check's stroke laid as `style` on a clear canvas of
/// its own, a few stamps a frame.
fn laid(gpu: &Gpu, style: StrokeStyle) -> Result<f32, GpuError> {
    let mut doc = Document::new(SIDE, SIDE);
    // (without the brushes' images: a shape and grain read the stand-ins, all full)
    let mut canvas = Canvas::make(gpu, &doc, None, false)?;
    canvas.fill_rest(gpu, &doc);
    canvas.checking_place = true;
    let id = doc.current();
    canvas.begin_stroke(id, style);
    if canvas.active.is_none_or(|a| a.style.paints_in_place() != style.paints_in_place()) {
        return Err(GpuError::Failed("the check's stroke isn't laid as asked".to_owned()));
    }
    for lot in stamps().chunks(8) {
        canvas.add_stamps(lot);
        canvas.render(gpu, &mut doc, None);
    }
    canvas.end_stroke();
    canvas.render(gpu, &mut doc, None);
    let rgba = canvas.read_layer(gpu, id)?;
    Ok(rgba.as_chunks::<4>().0.iter().map(|p| f32::from(p[3]) / 255.0).sum())
}

/// The check's stroke's stamps, overlapping along a wave across the canvas.
fn stamps() -> Vec<Stamp> {
    (0..STAMPS)
        .map(|i| {
            let t = i as f32;
            Stamp {
                time_ms: f64::from(t) * 8.0,
                distance: 1.6 * t,
                ..Stamp::round(Vec2::new(8.0 + 1.6 * t, 32.0 + (t * 0.2).sin() * 12.0), 9.0, 0.8)
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WindowFault;

    /// A device sent without compute passes by its smudge windows, with its fragment passes laying
    /// paint in place as `fault` says: its first canvas made (which makes its pipelines so).
    fn without_compute(fault: PlaceFault) -> Option<Gpu> {
        let gpu = Gpu::headless().ok()?;
        if !(gpu.computes() && gpu.draws_half_floats()) {
            eprintln!("skipped: no full GPU");
            return None;
        }
        gpu.emulate_window_fault(WindowFault::ComputeIdle);
        gpu.emulate_place_fault(fault);
        drop(Canvas::new(&gpu, &Document::new(8, 8)).ok()?);
        Some(gpu)
    }

    /// Where the fragment passes lay paint in place as this GPU lays them, each kind lays well past
    /// the least share of the plain pass's paint the check goes by, and the check keeps them.
    #[test]
    fn the_check_finds_paint_laid_in_place_in_fragment_passes() {
        let Some(gpu) = without_compute(PlaceFault::None) else { return };
        let found = weighed(&gpu).unwrap();
        println!("{found:?}");
        assert!(found.plain > LEAST_PAINT * 4.0, "{found:?}");
        assert!(found.in_place > found.plain * LEAST_SHARE * 4.0, "{found:?}");
        assert!(found.wet > found.plain * LEAST_SHARE * 2.0, "{found:?}");
        assert!(found.lays());
        assert!(gpu.check_in_place());
        assert_eq!(gpu.errors(), 0);
    }

    /// Fragment passes that lay nothing in place (the moto g56's PowerVR) are found out, and so is a
    /// check that can't be made; a device with compute passes isn't checked ahead.
    #[test]
    fn fragment_passes_laying_nothing_in_place_or_unchecked_are_found_out() {
        let Some(blank) = without_compute(PlaceFault::Blank) else { return };
        let found = weighed(&blank).unwrap();
        assert!(found.in_place < 1.0 && found.wet < 1.0 && found.plain > LEAST_PAINT, "{found:?}");
        assert!(!found.lays());
        blank.check_in_place_ahead();
        assert_eq!(blank.in_place_checked(), Some(false));
        let Some(unchecked) = without_compute(PlaceFault::CheckFails) else { return };
        assert!(weighed(&unchecked).is_err());
        assert!(!unchecked.check_in_place());
        let Ok(full) = Gpu::headless() else { return };
        drop(Canvas::new(&full, &Document::new(8, 8)).unwrap());
        full.check_in_place_ahead();
        assert_eq!(full.in_place_checked(), None, "a GPU with compute passes has no need of the check");
        for gpu in [&blank, &unchecked, &full] {
            assert_eq!(gpu.errors(), 0);
        }
    }

    /// Faults read back as they were made.
    #[test]
    fn faults_go_and_come_back_as_numbers() {
        for fault in [PlaceFault::None, PlaceFault::Blank, PlaceFault::CheckFails] {
            assert_eq!(PlaceFault::from_u8(fault.as_u8()), fault);
        }
        assert_eq!(PlaceFault::from_u8(9), PlaceFault::None);
    }
}
