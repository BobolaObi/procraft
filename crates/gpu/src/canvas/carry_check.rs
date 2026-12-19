//! Whether a GPU lays a dual brush's carried part as the plain rule pass lays it (see
//! [`super::Carried`]): checked once on each device, before the first stroke that would carry a
//! part, and the carry left off where they differ.
//!
//! Laid in one lot from nothing, a carried part starts where the plain pass starts and adds the
//! same stamps up the same way: only the full floats it keeps besides are new. Yet on the Adreno
//! 750 (Vulkan and OpenGL ES alike) the two came apart while the passes read their rule from the
//! part's list inside the loop over its stamps (see `rule_laid` in stamp_rule.wgsl): its compiler
//! got the rule wrong there, in each pass its own way, the carried part going towards its transfer
//! laid as the strongest. The check's stroke came out 3281 of 8192 texels apart, and a dual brush
//! whose mode goes by its second's strength drew next to nothing carried, a preview 562 pixels
//! where the plain pass drew 2759. With a pass made for each rule, the rule a constant in it, both
//! lay as other GPUs do and the check passes. It stays for a GPU that finds another way to lay the
//! two apart: one whose check finds them apart (or that can't be checked) lays such strokes by the
//! plain pass, as before there was a carry: laid whole again as they end.
//!
//! The app makes the check ahead, off the threads that draw and take input (see
//! [`Gpu::check_carry_ahead`]); a stroke begun before its answer is there isn't carried, and keeps to
//! that to its end. Its canvases read a shape and a grain of their own, not the brushes': a canvas
//! makes those images, a thousand pixels square with all their levels, as it first lays stamps, and
//! that for both of the check's was nearly all it took (a second on an RTX 5060's OpenGL, in the first
//! dual stroke of every run).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{Duration, Instant};

use procraft_engine::brush::{GrainMode, Rendering};
use procraft_engine::document::Document;
use procraft_engine::geom::Vec2;
use procraft_engine::stroke::Stamp;

use super::{Canvas, SecondStroke, StrokeStyle, StrokeTool};
use crate::{Gpu, GpuError};

/// How a test makes the carried rule pass go wrong on a device (see [`Gpu::emulate_carry_fault`]).
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CarryFault {
    /// As this GPU lays it.
    None,
    /// Its half floats come out a quarter of the paint laid, as a compiler that gets them wrong
    /// left them (the Adreno's drew next to nothing of a dual brush cut by its second, before each
    /// rule had a pass of its own).
    Miscompiled,
    /// The check can't be made (as a GPU that fails a readback, or loses its device, can't).
    CheckFails,
    /// The passes laying a part in place (see [`crate::RuleOut::InPlace`]) lay nothing, as a GPU
    /// whose storage textures keep nothing written to them would leave it.
    InPlaceBlank,
    /// The passes working a shape's stamps out once for a tile's pixels can't be made, as a compiler
    /// that refuses them leaves it.
    BatchesRefused,
    /// The check takes [`CHECK_SLOW`], as one on a slow or busy GPU might.
    CheckSlow,
}

/// See [`CarryFault::CheckSlow`].
const CHECK_SLOW: Duration = Duration::from_secs(3);

impl CarryFault {
    fn from_u8(v: u8) -> CarryFault {
        match v {
            1 => CarryFault::Miscompiled,
            2 => CarryFault::CheckFails,
            3 => CarryFault::InPlaceBlank,
            4 => CarryFault::BatchesRefused,
            5 => CarryFault::CheckSlow,
            _ => CarryFault::None,
        }
    }

    fn as_u8(self) -> u8 {
        match self {
            CarryFault::None => 0,
            CarryFault::Miscompiled => 1,
            CarryFault::CheckFails => 2,
            CarryFault::InPlaceBlank => 3,
            CarryFault::BatchesRefused => 4,
            CarryFault::CheckSlow => 5,
        }
    }
}

/// A device's check (see the module's note), shared with its clones.
#[derive(Default)]
pub(crate) struct CarryCheck {
    /// Whether parts are carried on the device: the check's finding, once made.
    carries: OnceLock<bool>,
    /// It is made ahead (see [`Gpu::check_carry_ahead`]): until it is done, nothing waits for it.
    ahead: AtomicBool,
    /// A test's fault (see [`CarryFault`]).
    fault: AtomicU8,
}

impl Gpu {
    /// Whether a dual brush's part laid by its rule is carried from lot to lot on this device, as a
    /// stroke that would begins (see the module's note): as the check found; not while it is being
    /// made ahead (see [`Gpu::check_carry_ahead`]); and where it never was begun, checked here.
    pub(crate) fn carries_rule(&self) -> bool {
        match self.carry.carries.get() {
            Some(carries) => *carries,
            None if self.carry.ahead.load(Ordering::Relaxed) => false,
            None => self.check_carry(),
        }
    }

    /// Makes the check (see the module's note) on this thread if it hasn't been made, once a run on
    /// each device: ahead of the strokes it is for, which go on without waiting for it. For a thread
    /// that neither draws nor takes input.
    pub fn check_carry_ahead(&self) {
        self.carry.ahead.store(true, Ordering::Relaxed);
        self.check_carry();
    }

    /// Whether a dual brush's part is carried on this device, checked now if it hasn't been (waited
    /// for, where another thread is at it).
    #[doc(hidden)]
    pub fn check_carry(&self) -> bool {
        *self.carry.carries.get_or_init(|| carry_checked(self))
    }

    /// What the check found on this device, if it has been made. For tests.
    #[doc(hidden)]
    pub fn carry_checked(&self) -> Option<bool> {
        self.carry.carries.get().copied()
    }

    /// Takes the check as come to `carries` without making it, unless it has been made: for a
    /// test laying the carried pass as it is (or the plain pass) on any GPU.
    #[doc(hidden)]
    pub fn settle_carry(&self, carries: bool) {
        let _ = self.carry.carries.set(carries);
    }

    /// Makes the carried rule pass go wrong on this device as `fault` says: its canvases'
    /// pipelines made from now on (the first canvas makes them) lay it so. For tests on GPUs
    /// that lay it right.
    #[doc(hidden)]
    pub fn emulate_carry_fault(&self, fault: CarryFault) {
        self.carry.fault.store(fault.as_u8(), Ordering::Relaxed);
    }

    /// The fault a test has made (see [`Gpu::emulate_carry_fault`]).
    pub(crate) fn carry_fault(&self) -> CarryFault {
        CarryFault::from_u8(self.carry.fault.load(Ordering::Relaxed))
    }
}

/// The rule shader's source as a test's fault has it (see [`CarryFault::Miscompiled`]): the carried
/// pass's half floats a quarter of the paint it laid and keeps.
pub(super) fn miscompiled(source: &str) -> String {
    source.replacen("    let halved = halves(paint);\n", "    let halved = halves(paint * 0.25);\n", 1)
}

/// The rule shader's source with nothing written in place (see [`CarryFault::InPlaceBlank`]).
pub(super) fn blank_in_place(source: &str) -> String {
    source
        .replace("                textureStore(rule_stroke, px, laid.halved);\n", "")
        .replace("            textureStore(rule_stroke, px, paint);\n", "")
}

/// The check's canvas, a side.
const SIDE: u32 = 64;
/// The check's stroke's stamps, each part.
const STAMPS: usize = 48;
/// The work a lot of the carried parts holds (a dozen of the stamps: see [`super::stamp_work`]).
const LOT_WORK: u64 = 20 << 10;
/// How far apart a channel of the two may come (as a level of 8 bits) and still be the same: the
/// two passes are compiled apart, and a compiler may fuse a sum otherwise in each.
const SAME_WITHIN: f32 = 1.0 / 255.0;

/// Whether this GPU lays a carried part as the plain pass does, said in the log with what it took.
fn carry_checked(gpu: &Gpu) -> bool {
    let started = Instant::now();
    if gpu.carry_fault() == CarryFault::CheckSlow {
        std::thread::sleep(CHECK_SLOW);
    }
    let checked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| apart(gpu)));
    let ms = started.elapsed().as_secs_f64() * 1e3;
    match checked {
        Ok(Ok((0, most))) => {
            log::info!(
                "the carried rule pass matches on this GPU: carry on (by {most:.5} at most; checked in {ms:.1} ms)"
            );
            true
        }
        Ok(Ok((texels, most))) => {
            log::warn!(
                "the carried rule pass differs on this GPU: carry off ({texels} of {} texels apart, by {most:.3} at \
                 most; checked in {ms:.1} ms)",
                2 * SIDE * SIDE
            );
            false
        }
        Ok(Err(e)) => {
            log::warn!("the carried rule pass couldn't be checked on this GPU ({e}): carry off (in {ms:.1} ms)");
            false
        }
        Err(panic) => {
            log::warn!(
                "the carried rule pass couldn't be checked on this GPU (it panicked: {}): carry off (in {ms:.1} ms)",
                crate::panic_message(panic.as_ref())
            );
            false
        }
    }
}

/// How many texels of the check's stroke's two parts the carried pass lays apart from the plain
/// pass, and by how much at most (see [`SAME_WITHIN`]): one small dual stroke, both parts built up
/// by their rules (one gradually, through a shape and grain; one towards its transfer, round),
/// laid at once from nothing.
fn apart(gpu: &Gpu) -> Result<(usize, f32), GpuError> {
    if gpu.carry_fault() == CarryFault::CheckFails {
        return Err(GpuError::Failed("a test's check failing".to_owned()));
    }
    let (carried, plain) = (laid(gpu, true)?, laid(gpu, false)?);
    if carried.len() != plain.len() {
        return Err(GpuError::Failed("the check's two strokes read back unlike".to_owned()));
    }
    let (mut texels, mut most) = (0, 0.0f32);
    for (a, b) in carried.as_chunks::<8>().0.iter().zip(plain.as_chunks::<8>().0) {
        let channels = a.as_chunks::<2>().0.iter().zip(b.as_chunks::<2>().0);
        let off = channels.fold(0.0f32, |m, (x, y)| {
            let d = (half(*x) - half(*y)).abs();
            // (a NaN on either side is as far apart as can be)
            if d.is_nan() { f32::INFINITY } else { m.max(d) }
        });
        if off > SAME_WITHIN {
            texels += 1;
        }
        most = most.max(off);
    }
    Ok((texels, most))
}

/// The check's stroke laid in one frame on a canvas of its own, carried or by the plain pass: its
/// two parts' half floats, the stroke's and then its second's.
fn laid(gpu: &Gpu, carried: bool) -> Result<Vec<u8>, GpuError> {
    laid_in(gpu, carried, 1)
}

/// [`laid`], its stamps shared among `renders` of them, one after another.
pub(super) fn laid_in(gpu: &Gpu, carried: bool, renders: usize) -> Result<Vec<u8>, GpuError> {
    let mut doc = Document::new(SIDE, SIDE);
    let mut canvas = Canvas::make(gpu, &doc, None, false)?;
    canvas.fill_rest(gpu, &doc);
    canvas.read_check_images(gpu);
    canvas.checking_carry = true;
    canvas.carry_refused = !carried;
    // (carried, in several lots a pass, as a big brush's frame is: each rounds its paint as it ends,
    // well within what the two may be apart)
    canvas.lot_work = Some(LOT_WORK);
    // (its second read wherever it reaches, not only where its stroke shows)
    canvas.set_second_waits(false);
    let first = StrokeStyle {
        rendering: Rendering::Gradual,
        shape: Some(0),
        grain: Some(0),
        grain_mode: GrainMode::Moving,
        grain_depth: 0.8,
        grain_scale: 20.0,
        ..StrokeStyle::new(StrokeTool::Paint, [0.7, 0.25, 0.1], 1.0)
    };
    let second = StrokeStyle {
        rendering: Rendering::Capped,
        hardness: 0.6,
        ..StrokeStyle::new(StrokeTool::Paint, [0.1, 0.3, 0.8], 1.0)
    };
    canvas.begin_dual_stroke(
        doc.current(),
        first,
        SecondStroke { style: second, mode: 1, threshold: -1.0, classic: false },
    );
    if canvas.carries(false) != carried || canvas.carries(true) != carried {
        return Err(GpuError::Failed("the check's stroke isn't laid as asked".to_owned()));
    }
    let each = STAMPS.div_ceil(renders.max(1));
    for (seconds, own) in stamps(true).chunks(each).zip(stamps(false).chunks(each)) {
        canvas.add_second_stamps(seconds);
        canvas.add_stamps(own);
        canvas.render(gpu, &mut doc, None);
    }
    let mut out = read_halves(gpu, &canvas.stroke)?;
    let Some(second) = canvas.second_stroke.made() else {
        return Err(GpuError::Failed("the check's stroke drew no second".to_owned()));
    };
    out.extend(read_halves(gpu, second)?);
    Ok(out)
}

impl Canvas {
    /// The canvas reads a shape and a grain of the check's own ([`check_image`]) in place of the
    /// brushes', which it then doesn't make.
    fn read_check_images(&mut self, gpu: &Gpu) {
        self.shapes = check_image(gpu, "check shape", |x, y| {
            // a disc fading to its rim, one side of it fainter
            let (dx, dy) = (x * 2 - IMAGE_SIDE + 1, y * 2 - IMAGE_SIDE + 1);
            let left = (IMAGE_SIDE * IMAGE_SIDE - dx * dx - dy * dy).max(0);
            left * 255 / (IMAGE_SIDE * IMAGE_SIDE) * (IMAGE_SIDE + x) / (2 * IMAGE_SIDE)
        });
        self.grains = check_image(gpu, "check grain", |x, y| {
            // slanting ridges, four of them across, as it tiles
            let at = (x * 4 + y * 8).rem_euclid(IMAGE_SIDE);
            60 + at.min(IMAGE_SIDE - at) * 6
        });
        self.brush_images = true;
        self.bind_brush_images(&gpu.device);
    }
}

/// The side of the check's images (pixels).
const IMAGE_SIDE: i32 = 64;

/// An image of the check's own, a byte a pixel as `at` has it: a few KB in place of the brushes'
/// images.
fn check_image(gpu: &Gpu, label: &str, at: impl Fn(i32, i32) -> i32) -> wgpu::Texture {
    let layers = gpu.array_layers_least();
    let side = IMAGE_SIDE.unsigned_abs();
    let one = (0..IMAGE_SIDE).flat_map(|y| (0..IMAGE_SIDE).map(move |x| (x, y)));
    let one: Vec<u8> = one.map(|(x, y)| at(x, y).clamp(0, 255) as u8).collect();
    gpu.texture_with_data(
        &wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: layers },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        },
        &one.repeat(layers as usize),
    )
}

/// The check's stroke's stamps, of all sizes, turns, squashes, strengths and transfers along a
/// wave across the canvas (its second's a half step on and a little apart).
fn stamps(second: bool) -> Vec<Stamp> {
    (0..STAMPS)
        .map(|i| {
            let t = i as f32 + if second { 0.5 } else { 0.0 };
            let x = 8.0 + t;
            let y = 32.0 + (t * 0.21).sin() * 14.0 + if second { (t * 0.31).cos() * 4.0 } else { 0.0 };
            let radius = 3.0 + 7.0 * (t * 0.13).sin().abs() + if second { 2.0 } else { 0.0 };
            Stamp {
                angle: t * 0.37,
                roundness: 0.4 + 0.6 * (t * 0.11).sin().abs(),
                transfer: 0.3 + 0.7 * (t * 0.07).cos().abs(),
                grain_offset: Vec2::new(t * 1.7, t * 0.9),
                time_ms: f64::from(t) * 4.0,
                ..Stamp::round(Vec2::new(x, y), radius, 0.15 + 0.8 * (t * 0.061).cos().abs())
            }
        })
        .collect()
}

/// A texture of half floats, four a texel, read back whole: its bytes, rows without padding.
fn read_halves(gpu: &Gpu, texture: &wgpu::Texture) -> Result<Vec<u8>, GpuError> {
    let (width, height) = (texture.width(), texture.height());
    let row = width * 8;
    let padded = row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let size = u64::from(padded) * u64::from(height);
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("carry check"),
        size,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let invalid = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("carry check") });
    gpu.copy_texture_to_buffer(
        &mut encoder,
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        texture.size(),
    );
    gpu.queue.submit([encoder.finish()]);
    if let Some(e) = pollster::block_on(invalid.pop()) {
        return Err(GpuError::Readback(e.to_string()));
    }
    let (tx, rx) = std::sync::mpsc::channel();
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    crate::poll(&gpu.device, wgpu::PollType::wait_indefinitely())?;
    match rx.try_recv() {
        Ok(Ok(())) => {}
        Ok(Err(e)) => return Err(GpuError::Readback(e.to_string())),
        Err(e) => return Err(GpuError::Readback(e.to_string())),
    }
    let out = {
        let mapped = buffer.slice(..).get_mapped_range().map_err(|e| GpuError::Readback(e.to_string()))?;
        mapped.chunks(padded as usize).flat_map(|r| r.get(..row as usize).unwrap_or_default().to_vec()).collect()
    };
    buffer.unmap();
    Ok(out)
}

/// A texture of half floats, four a texel, read back whole as floats (see [`read_halves`]).
pub(super) fn read_floats(gpu: &Gpu, texture: &wgpu::Texture) -> Result<Vec<f32>, GpuError> {
    Ok(read_halves(gpu, texture)?.as_chunks::<2>().0.iter().map(|b| half(*b)).collect())
}

/// The half float in `bytes` (little-endian), as a float.
pub(super) fn half(bytes: [u8; 2]) -> f32 {
    let bits = u16::from_le_bytes(bytes);
    let sign = if bits & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exponent = i32::from((bits >> 10) & 0x1f);
    let fraction = f32::from(bits & 0x3ff);
    sign * match exponent {
        0 => fraction * (-24f32).exp2(),
        31 if fraction == 0.0 => f32::INFINITY,
        31 => f32::NAN,
        _ => (1.0 + fraction / 1024.0) * ((exponent - 15) as f32).exp2(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The check's stroke comes out alike through both rule passes on this GPU, so the check
    /// passes and the carry stays on; and its round part, which reads no brush image, as an RTX
    /// 5060 lays it (1447.0 of paint since the round tip's edge is read as a picture's, 1471.1
    /// with its one-pixel rim on Vulkan, Direct3D 12 and OpenGL alike). The Adreno 750, reading
    /// each stamp's rule inside the passes' loop, laid that part (with the one-pixel rim) 1410.4
    /// by the plain pass and 1242.5 carried, 3281 of 8192 texels apart, and the check turned the
    /// carry off.
    #[test]
    fn the_check_s_stroke_is_laid_alike_by_both_passes_and_the_carry_stays_on() {
        let Ok(gpu) = Gpu::headless() else { return };
        // each part's paint: its texels' alpha added up
        let paint = |halves: &[u8]| -> Vec<f32> {
            let parts = halves.chunks(halves.len() / 2);
            parts.map(|part| part.as_chunks::<8>().0.iter().map(|t| half([t[6], t[7]])).sum()).collect()
        };
        let (plain, carried) = (paint(&laid(&gpu, false).unwrap()), paint(&laid(&gpu, true).unwrap()));
        let (texels, most) = apart(&gpu).unwrap();
        let made = super::super::brush_images_made_here();
        let started = Instant::now();
        let carries = gpu.check_carry();
        assert_eq!(super::super::brush_images_made_here(), made, "the check made the brushes' images");
        println!(
            "paint by the plain pass {plain:.1?}, carried {carried:.1?}; {texels} texels apart (by {most:.5} at most); \
             the check: carry {carries}, in {:.1} ms",
            started.elapsed().as_secs_f64() * 1e3
        );
        assert_eq!(texels, 0, "the passes lay the check's stroke apart");
        assert!((plain[1] / 1447.0 - 1.0).abs() < 0.01, "the round part: {} against 1447.0", plain[1]);
        assert!(carries, "the check turned the carry off");
    }

    /// No stroke waits for the check (#554): with it made ahead on a thread of its own, and taking three
    /// seconds, a dual stroke begun meanwhile begins and takes its stamps at once (a fifth of a
    /// second's bound, for a busy PC: waiting for it, it took the three seconds), isn't carried, and
    /// isn't once the answer is there either, to its end; the next stroke is. The two come out as
    /// each way lays them. Printed: what each stroke's beginning took.
    #[test]
    fn no_stroke_waits_for_the_check_nor_changes_its_way_as_the_answer_comes() {
        let Ok(gpu) = Gpu::headless() else { return };
        let _ = gpu.canvas_pipelines();
        gpu.emulate_carry_fault(CarryFault::CheckSlow);
        let mut doc = Document::new(SIDE, SIDE);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.render(&gpu, &mut doc, None);
        let style = StrokeStyle {
            rendering: Rendering::Capped,
            hardness: 0.6,
            ..StrokeStyle::new(StrokeTool::Paint, [0.1, 0.3, 0.8], 1.0)
        };
        let second = SecondStroke { style, mode: 1, threshold: -1.0, classic: false };
        let begin = |canvas: &mut Canvas, doc: &Document| {
            let started = Instant::now();
            canvas.begin_dual_stroke(doc.current(), style, second);
            canvas.add_second_stamps(&stamps(true)[..12]);
            canvas.add_stamps(&stamps(false)[..12]);
            (canvas.carries(false), canvas.carries(true), started.elapsed())
        };
        let checking = std::thread::spawn({
            let gpu = gpu.clone();
            move || gpu.check_carry_ahead()
        });
        while !gpu.carry.ahead.load(Ordering::Relaxed) {
            std::thread::yield_now();
        }
        let (own, seconds, first) = begin(&mut canvas, &doc);
        assert_eq!(gpu.carry_checked(), None, "the check was done before the stroke began");
        assert_eq!((own, seconds), (false, false), "carried with no answer");
        assert!(first < Duration::from_millis(200), "the stroke's beginning took {first:?}");
        canvas.render(&gpu, &mut doc, None);
        checking.join().unwrap();
        let found = gpu.carry_checked();
        assert!(found.is_some());
        // (the answer there, the stroke goes on as it began)
        assert_eq!((canvas.carries(false), canvas.carries(true)), (false, false), "changed within a stroke");
        canvas.add_second_stamps(&stamps(true)[12..]);
        canvas.add_stamps(&stamps(false)[12..]);
        assert!(canvas.ops.iter().all(|op| !matches!(op, super::super::Op::Stamps { carry: true, .. })));
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let carries = found == Some(true);
        let (own, seconds, next) = begin(&mut canvas, &doc);
        assert_eq!((own, seconds), (carries, carries), "the next stroke goes as the check found");
        canvas.cancel_stroke();
        canvas.render(&gpu, &mut doc, None);
        println!(
            "a stroke's beginning with the check at it {first:.1?}, after it {next:.1?}; carried after: {carries}"
        );
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn half_floats_read_as_their_values() {
        let h = |bits: u16| half(bits.to_le_bytes());
        assert_eq!(h(0x3c00), 1.0);
        assert_eq!(h(0xc000), -2.0);
        assert_eq!(h(0x3800), 0.5);
        assert_eq!(h(0x0001), (-24f32).exp2());
        assert_eq!(h(0x7c00), f32::INFINITY);
        assert!(h(0x7e00).is_nan());
        assert_eq!(h(0x0000), 0.0);
    }
}
