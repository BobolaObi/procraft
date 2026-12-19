//! Whether a GPU lays strokes by their rule right the ways its rule passes lay them faster (#554):
//! a part laid into the stroke in place, read and written as a storage texture (see
//! [`crate::RuleOut::InPlace`]), and a shape's stamps worked out once for a tile's pixels, shared
//! among them (see `rule_laid_batched` in stamp_rule_compute.wgsl). Checked once on each device as
//! its canvases' pipelines are made; where a small stroke comes out otherwise than it must, the
//! passes are made again as they were, each part written into a buffer (OpenGL's into textures)
//! and copied in, each pixel working every stamp out for itself.
//!
//! The carried pass is checked against the plain one (see `carry_check.rs`), but both go these
//! ways: on a GPU whose driver wrote nothing in place, say, both would lay nothing, alike, and
//! every such stroke be lost. So the stroke is checked against what it is known to come to: the
//! paint each of its parts adds up to, and the colour of it. Two GPUs had laid strokes that way
//! when this was written, an RTX 5060 and a Legion's Adreno 750; drivers have got simpler passes
//! wrong (an Adreno's compiler the rule itself, a PowerVR's smudge windows).

use std::sync::{Arc, OnceLock};
use std::time::Instant;

use super::Pipelines;
use super::carry_check::{half, laid_in};
use crate::{Gpu, GpuError};

/// What the check's stroke's two parts come to (see `carry_check::laid_in`): all their texels'
/// alphas added up, and their colours (the stroke's built up gradually, its second's towards its
/// transfer). An RTX 5060 lays them so the old ways and these, on Vulkan, OpenGL and Direct3D 12
/// alike. They go by the check's own images too (see `carry_check::check_image`).
const KNOWN: [(f32, [f32; 3]); 2] = [(714.8, [0.7, 0.25, 0.1]), (1447.0, [0.1, 0.3, 0.8])];

/// How far from it a part may come, as a share: an Adreno that laid a part by the wrong rule came
/// to 2.5% less.
const WITHIN: f32 = 0.01;

/// Whether `pipelines`, just made for `gpu`, lay the check's stroke as it must come out; said in
/// the log with what it took.
pub(crate) fn rule_ways_right(gpu: &Gpu, pipelines: &Arc<Pipelines>) -> bool {
    let started = Instant::now();
    let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| parts(gpu, pipelines)));
    let ms = started.elapsed().as_secs_f64() * 1e3;
    let said = |parts: &[(f32, [f32; 3])]| {
        let each: Vec<String> =
            parts.iter().map(|(paint, [r, g, b])| format!("{paint:.1} of ({r:.3}, {g:.3}, {b:.3})")).collect();
        each.join(" and ")
    };
    match found {
        Ok(Ok(parts)) if as_known(&parts) => {
            log::info!("strokes laid by their rule come out right in place here (checked in {ms:.1} ms)");
            true
        }
        Ok(Ok(parts)) => {
            log::warn!(
                "strokes laid by their rule come out wrong in place on this GPU: laid as before ({} of paint, {} \
                 known; checked in {ms:.1} ms)",
                said(&parts),
                said(&KNOWN)
            );
            false
        }
        Ok(Err(e)) => {
            log::warn!("strokes laid in place couldn't be checked on this GPU ({e}): laid as before (in {ms:.1} ms)");
            false
        }
        Err(panic) => {
            log::warn!(
                "strokes laid in place couldn't be checked on this GPU (it panicked: {}): laid as before (in \
                 {ms:.1} ms)",
                crate::panic_message(panic.as_ref())
            );
            false
        }
    }
}

/// Whether each of `parts` is what it is known to come to (a part that isn't numbers isn't).
fn as_known(parts: &[(f32, [f32; 3])]) -> bool {
    let near = |v: f32, known: f32, within: f32| (v - known).abs() <= within;
    parts.len() == KNOWN.len()
        && parts.iter().zip(&KNOWN).all(|((paint, colour), (known, known_colour))| {
            near(*paint, *known, known * WITHIN) && colour.iter().zip(known_colour).all(|(c, k)| near(*c, *k, WITHIN))
        })
}

/// What the parts of the check's stroke come to through `pipelines`: laid by the plain pass over
/// two renders, so that the second goes on from what the first wrote in place.
fn parts(gpu: &Gpu, pipelines: &Arc<Pipelines>) -> Result<Vec<(f32, [f32; 3])>, GpuError> {
    // (the same device, its pipelines these: its own are still being made)
    let probe = Gpu { canvas_pipelines: Arc::new(OnceLock::from(Arc::clone(pipelines))), ..gpu.clone() };
    let halves = laid_in(&probe, false, 2)?;
    let parts = halves.chunks((halves.len() / 2).max(1));
    Ok(parts
        .map(|part| {
            let sums = part.as_chunks::<8>().0.iter().fold([0.0f32; 4], |mut sums, texel| {
                for (sum, channel) in sums.iter_mut().zip(texel.as_chunks::<2>().0) {
                    *sum += half(*channel);
                }
                sums
            });
            let [r, g, b, a] = sums;
            (a, [r, g, b].map(|c| c / a))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CarryFault, RuleOut};

    /// The check's stroke comes to what it is known to, laid as before and the new ways, on this
    /// GPU (its OpenGL with `WGPU_BACKEND=gl`) and on the system's software GPU: printed. One that
    /// writes nothing in place is found out, and lays through a buffer, each stamp pixel by pixel.
    #[test]
    fn the_ways_a_rule_is_laid_faster_are_checked_against_what_a_stroke_must_come_to() {
        let mut all = Vec::new();
        for (name, make) in
            [("this GPU", Gpu::headless as fn() -> Result<Gpu, GpuError>), ("the software GPU", Gpu::headless_software)]
        {
            for before in [true, false] {
                let Ok(gpu) = make() else { continue };
                if before {
                    gpu.lay_rule_pixel_by_pixel(true);
                    if !gpu.is_gl() {
                        gpu.emulate_rule_out(Some(RuleOut::Buffer));
                    }
                }
                let (out, batched) = (gpu.rule_out(), gpu.lays_rule_batched());
                let pipelines = gpu.canvas_pipelines();
                let mut took = [0.0; 3];
                let mut found = Vec::new();
                for ms in &mut took {
                    let started = Instant::now();
                    found = parts(&gpu, &pipelines).unwrap();
                    *ms = started.elapsed().as_secs_f64() * 1e3;
                }
                println!("{name}, {out:?}, batched {batched}: {found:.4?} (in {took:.1?} ms)");
                all.push((format!("{name}, {out:?}, batched {batched}"), found));
                assert_eq!((gpu.rule_out(), gpu.lays_rule_batched()), (out, batched), "{name}: it stays so");
            }
        }
        for (what, found) in all {
            assert!(as_known(&found), "{what}: {found:?} against {KNOWN:?}");
        }
        let Ok(gpu) = Gpu::headless() else { return };
        if gpu.rule_out() != RuleOut::InPlace {
            return;
        }
        gpu.emulate_carry_fault(CarryFault::InPlaceBlank);
        let _ = gpu.canvas_pipelines();
        assert_eq!((gpu.rule_out(), gpu.lays_rule_batched()), (RuleOut::Buffer, false), "laid as before");
        assert!(as_known(&parts(&gpu, &gpu.canvas_pipelines()).unwrap()), "and right");
    }

    /// Whether `pipelines` have the passes working a shape's stamps out once for a tile's pixels.
    fn batched(pipelines: &Pipelines) -> bool {
        let of = |c: &super::super::ComputePipelines| {
            c.stamp_rule_batched.is_some() && c.stamp_rule_carried_batched.is_some()
        };
        pipelines.compute.as_ref().is_some_and(of)
    }

    /// Every pass laying stamps by their stroke's rule is made on Direct3D 12 with no error, as the
    /// device offers them and written through a buffer, and lays the check's stroke right (#554).
    /// Windows' own compiler, FXC (the one a copy of the app without DXC beside it has), refused
    /// those working a shape's stamps out once for a tile, waiting in a branch on what the tile's
    /// pixels share: eight GPU errors as the canvases' pipelines were made, at which the app left
    /// Direct3D 12 for the next backend (see [`Gpu::for_canvases`]). Printed: what was made, or that
    /// the PC has no Direct3D 12.
    #[test]
    fn every_pass_laying_a_rule_is_made_on_direct3d_12() {
        for out in [None, Some(RuleOut::Buffer)] {
            let gpu = match Gpu::headless_on(wgpu::Backends::DX12) {
                Ok(gpu) => gpu,
                Err(e) => return println!("skipped: no Direct3D 12 here ({e})"),
            };
            gpu.emulate_rule_out(out);
            let wanted = gpu.rule_out();
            gpu.prepare_canvases();
            let pipelines = gpu.canvas_pipelines();
            let (made, errors) = (pipelines.compute.as_ref().map(|c| c.rule_out), gpu.errors());
            let info = gpu.adapter.get_info();
            println!(
                "{} on {:?}: {wanted:?} wanted, {made:?} made, batched {}, {errors} GPU errors",
                info.name,
                info.backend,
                batched(&pipelines)
            );
            assert_eq!(info.backend, wgpu::Backend::Dx12);
            assert_eq!((errors, gpu.is_lost()), (0, false), "its pipelines made without an error");
            assert_eq!((made, gpu.rule_out()), (Some(wanted), wanted), "where the passes write a part");
            assert!(batched(&pipelines) && gpu.lays_rule_batched(), "its passes by the batch made and kept");
            assert!(as_known(&parts(&gpu, &pipelines).unwrap()), "and right");
            assert_eq!(gpu.errors(), 0, "its stroke laid without an error");
        }
    }

    /// A GPU whose compiler refuses the passes working a shape's stamps out once for a tile goes
    /// without them and nothing else, with no error told of the device (one would have the app leave
    /// its backend: see [`Gpu::for_canvases`]): a part is laid where it was, and right.
    #[test]
    fn passes_by_the_batch_that_cant_be_made_are_gone_without() {
        let Ok(gpu) = Gpu::headless() else { return };
        for out in [gpu.rule_out(), RuleOut::Buffer] {
            let Ok(gpu) = Gpu::headless() else { return };
            if !gpu.is_gl() {
                gpu.emulate_rule_out(Some(out));
            }
            gpu.emulate_carry_fault(CarryFault::BatchesRefused);
            let wanted = gpu.rule_out();
            gpu.prepare_canvases();
            let pipelines = gpu.canvas_pipelines();
            assert_eq!(gpu.errors(), 0, "{wanted:?}: no error told of the device");
            assert!(!batched(&pipelines), "{wanted:?}: none by the batch");
            assert_eq!(pipelines.compute.as_ref().map(|c| c.rule_out), Some(wanted), "a part laid where it was");
            assert!(as_known(&parts(&gpu, &pipelines).unwrap()), "{wanted:?}: and right");
            assert_eq!(gpu.errors(), 0, "{wanted:?}: its stroke laid without an error");
        }
    }

    #[test]
    fn a_part_blank_or_a_little_off_or_of_another_colour_is_not_as_known() {
        let off = |paint: f32, red: f32| {
            let mut parts = KNOWN.to_vec();
            parts[1].0 *= paint;
            parts[1].1[0] += red;
            as_known(&parts)
        };
        assert!(off(1.0, 0.0) && off(1.005, 0.005));
        // (blank: no paint, its colour not a number)
        assert!(!off(0.0, f32::NAN) && !off(0.975, 0.0) && !off(1.0, 0.02) && !as_known(&KNOWN[..1]));
    }
}
