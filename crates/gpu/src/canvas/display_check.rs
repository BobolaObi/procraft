//! A check, before a canvas is first shown on a target, that its display draws there at all.
//!
//! A moto g56's PowerVR B-Series BXM-8-256 on Vulkan showed nothing of the canvas, build after
//! build, the surround and its grid alone on the screen, while everything laid and read back (the
//! layers, the composite, the thumbnails, the Reference window) was right. Taking the display's
//! derivatives and its unused colour table away didn't bring it back. So the display is tried
//! once, with the very pipeline the screen draws the canvas with, on a stand-in canvas of one
//! colour drawn onto a small picture of the target's format, and read back. Where nothing of it
//! shows on Vulkan, the app goes to OpenGL ES, as where Vulkan couldn't make the canvas at all
//! (the core's `device::lost`); and either way the log says what the check found.
//!
//! Where the canvas is shown from copies of its composite (see `copies.rs`), they are tried the same
//! way, a copy made of the stand-in as theirs are: where that comes out wrong, the canvas is shown
//! from its composite, checked then as any.

use std::time::Instant;

use super::copies::{reduce_pipeline, reduce_uniform};
use super::{
    Affine, Average, Canvas, DisplayUniform, LAYER_FORMAT, Pipelines, display_pipeline, read_texture, render_pass,
    sampled_bind, texture, uniforms,
};
use crate::{Gpu, GpuError};

/// What the check of a canvas's display found (see [`Canvas::display_check`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayCheck {
    /// The stand-in canvas showed in its own colour.
    Shows,
    /// Nothing of it showed: the picture stayed the colour it was cleared to.
    Blank,
    /// Something else showed there (that colour, RGBA).
    Other([u8; 4]),
    /// The picture couldn't be read back (as the log says).
    Unread,
}

/// The stand-in canvas's colour (straight RGBA, opaque): far from the colour the picture is
/// cleared to ([`CLEARED`]) in every channel but alpha.
pub(super) const STAND_IN: [u8; 4] = [64, 200, 128, 255];

/// The colour the picture is cleared to before the canvas is drawn on it, as the surround is.
pub(super) const CLEARED: [u8; 4] = [0, 0, 0, 255];

/// The side of the picture, in pixels; the canvas covers its middle half each way.
pub(super) const SIDE: u32 = 32;

/// How far a channel read back may be from the stand-in's and still count as it.
const NEAR: u8 = 8;

/// The side of the stand-in canvas, in pixels, whose display onto the picture's middle half
/// ([`SIDE`] / 2 pixels) takes `average`: a target pixel then spans its side over 16 canvas
/// pixels (see [`DisplayUniform::average`]).
fn stand_in_side(average: Average) -> u32 {
    let span = match average {
        Average::One => 0.25,
        Average::Exact(2) => 1.5,
        Average::Exact(3) => 2.5,
        Average::Exact(_) => 3.5,
        Average::Blend => 4.05,
        Average::Grid => 6.0,
        // (one colour shows as it from copies however far out: both read the stand-in)
        Average::Copies { .. } => 2.5,
    };
    ((span * (SIDE / 2) as f32).round() as u32).max(1)
}

/// The map of the stand-in canvas's 0..1 onto the picture's middle half, in clip space.
fn stand_in_map() -> Affine {
    Affine { a: 1.0, b: 0.0, c: 0.0, d: -1.0, e: -0.5, f: 0.5 }
}

/// What the pixel `rgba` read back from a picture of `format` (its channels in its own order) says
/// of the stand-in drawn on it.
pub(super) fn found(format: wgpu::TextureFormat, pixel: [u8; 4]) -> DisplayCheck {
    let rgba = match format {
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => {
            [pixel[2], pixel[1], pixel[0], pixel[3]]
        }
        _ => pixel,
    };
    let near = |a: [u8; 4], b: [u8; 4], by: u8| a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= by);
    if near(rgba, STAND_IN, NEAR) {
        DisplayCheck::Shows
    } else if near(rgba, CLEARED, 2) {
        DisplayCheck::Blank
    } else {
        DisplayCheck::Other(rgba)
    }
}

impl Canvas {
    /// What the check of this canvas's display found (see [`Canvas::check_display`]): none before
    /// it is first shown on a target.
    pub fn display_check(&self) -> Option<DisplayCheck> {
        self.display_check
    }

    /// Whether this canvas's display was found to draw nothing (see [`Canvas::check_display`]).
    pub fn display_blank(&self) -> bool {
        self.display_check == Some(DisplayCheck::Blank)
    }

    /// Makes the check of this canvas's display (see [`Canvas::check_display`]) draw nothing, as
    /// the moto g56's PowerVR did, or draw again (`false`): for tests. The next check finds it.
    #[doc(hidden)]
    pub fn emulate_blank_display(&mut self, on: bool) {
        self.blank_display = on;
        self.display_check = None;
        self.copies.tried = false;
    }

    /// Makes the check find the copies of the composite drawing nothing (see `copies.rs`), or
    /// right again (`false`): for tests.
    #[doc(hidden)]
    pub fn emulate_blank_copies(&mut self, on: bool) {
        self.blank_copies = on;
        self.display_check = None;
        self.copies.tried = false;
    }

    /// Checks, once a canvas and before it is first shown on `target`, that its display draws
    /// there (see the module's note): the pipeline the first frame takes (the target's format, its
    /// colour table if it has one, the average for its zoom) draws a stand-in canvas onto a small
    /// picture, which is read back. What it found is said in the log and kept
    /// ([`Canvas::display_check`]).
    ///
    /// Shown from copies (see `copies.rs`), they are tried so before they first are, whenever that
    /// is; wrong, the canvas goes to its composite for good, checked in turn if it hasn't been.
    pub(super) fn check_display(&mut self, gpu: &Gpu, target: &super::Target<'_>) {
        let (_, shown) = super::shown_uniform((self.width, self.height), target);
        let traced = self.trace.is_some() && target.traced;
        if let Some(reading) = self.copy_for(&shown, traced, self.copies.fine)
            && !std::mem::replace(&mut self.copies.tried, true)
        {
            let average = shown.copies_average((self.width, self.height), reading, self.copies.fine);
            match self.checked(gpu, target, average) {
                check @ (DisplayCheck::Shows | DisplayCheck::Unread) => {
                    self.display_check.get_or_insert(check);
                }
                DisplayCheck::Blank | DisplayCheck::Other(_) => {
                    log::warn!("the canvas is shown zoomed out from its composite, not from copies of it");
                    self.show_from_copies(false);
                }
            }
        }
        if self.display_check.is_none() {
            let average = shown.average((self.width, self.height));
            self.display_check = Some(self.checked(gpu, target, average));
        }
        self.check_kept_view(gpu, target, shown.average((self.width, self.height)));
    }

    /// The check of [`Canvas::check_display`] through the pipeline `average` takes, what it found
    /// said in the log.
    fn checked(&mut self, gpu: &Gpu, target: &super::Target<'_>, average: Average) -> DisplayCheck {
        let started = Instant::now();
        let table = target.lut.is_some();
        let check = match self.display_draws(gpu, target.format, table, average) {
            Ok(check) => check,
            Err(e) => {
                log::warn!("the canvas's display couldn't be checked: {e}");
                DisplayCheck::Unread
            }
        };
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        let what = format!(
            "{:?} on {:?}, {}, {average:?}; checked in {ms:.1} ms",
            target.format,
            gpu.backend(),
            if table { "through a colour table" } else { "no colour table" }
        );
        match check {
            DisplayCheck::Shows => log::info!("the canvas's display draws here ({what})"),
            DisplayCheck::Blank => log::warn!(
                "the canvas's display drew nothing here: a stand-in canvas left the picture as it was cleared ({what})"
            ),
            DisplayCheck::Other(c) => {
                log::warn!("the canvas's display drew a stand-in canvas {STAND_IN:?} as {c:?} here ({what})");
            }
            DisplayCheck::Unread => {}
        }
        check
    }

    /// The stand-in canvas drawn through the pipeline the screen draws the canvas with onto a
    /// [`SIDE`]-pixel picture of `format` (through the colour table that changes nothing, where
    /// `table`), and what its middle pixel says.
    fn display_draws(
        &mut self,
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        table: bool,
        average: Average,
    ) -> Result<DisplayCheck, GpuError> {
        let device = &gpu.device;
        let side = stand_in_side(average);
        let stand_in = texture(gpu, "display check canvas", side, side, LAYER_FORMAT);
        let size = wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 };
        let rgba: Vec<u8> = STAND_IN.repeat(side as usize * side as usize);
        gpu.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &stand_in,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(side * 4), rows_per_image: Some(side) },
            size,
        );
        let view = stand_in.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("display check"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let Pipelines { sampled_layout, uniform_layout, copies_layout, .. } = &*self.pipelines;
        let bind = match average {
            // (from copies: one of the stand-in, made as theirs are, read as both)
            Average::Copies { .. } => {
                let copy = texture(gpu, "display check copy", side.div_ceil(2), side.div_ceil(2), LAYER_FORMAT)
                    .create_view(&wgpu::TextureViewDescriptor::default());
                let (reduced, reduced_bind) = uniforms(device, uniform_layout, 1);
                gpu.queue.write_buffer(&reduced, 0, bytemuck::bytes_of(&reduce_uniform(1)));
                let read = sampled_bind(device, sampled_layout, &view, &sampler);
                let reduce = reduce_pipeline(&mut self.screen.reduce, gpu, &self.pipelines);
                let mut encoder =
                    device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("display check") });
                {
                    let clear = wgpu::LoadOp::Clear(wgpu::Color::BLACK);
                    let mut pass = render_pass(&mut encoder, "display check copy", &copy, clear);
                    if !self.blank_copies {
                        pass.set_pipeline(reduce);
                        pass.set_bind_group(0, &read, &[]);
                        pass.set_bind_group(1, &reduced_bind, &[0]);
                        pass.draw(0..3, 0..1);
                    }
                }
                gpu.queue.submit([encoder.finish()]);
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("display check copies"),
                    layout: copies_layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&copy) },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&copy) },
                    ],
                })
            }
            _ => sampled_bind(device, sampled_layout, &view, &sampler),
        };
        let (buffer, uniform_bind) = uniforms(device, uniform_layout, 1);
        let m = stand_in_map();
        let srgb = if format.is_srgb() { 1.0 } else { 0.0 };
        let uniform = DisplayUniform::new([m.a, m.b, m.c, m.d], [m.e, m.f, srgb, 0.0], None, table)
            .smoothed(&m, (SIDE as f32, SIDE as f32));
        gpu.queue.write_buffer(&buffer, 0, bytemuck::bytes_of(&uniform));
        let picture = texture(gpu, "display check", SIDE, SIDE, format);
        let picture_view = picture.create_view(&wgpu::TextureViewDescriptor::default());
        let pipeline = display_pipeline(&mut self.screen.display, device, &self.pipelines, (format, table), average);
        let mut encoder =
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("display check") });
        {
            let [r, g, b, a] = CLEARED.map(|c| f64::from(c) / 255.0);
            let mut pass = render_pass(
                &mut encoder,
                "display check",
                &picture_view,
                wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }),
            );
            if !self.blank_display {
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &bind, &[]);
                pass.set_bind_group(1, &uniform_bind, &[0]);
                if table {
                    pass.set_bind_group(2, &self.identity_lut, &[]);
                }
                pass.draw(0..6, 0..1);
            }
        }
        gpu.queue.submit([encoder.finish()]);
        let pixels = read_texture(gpu, &picture, SIDE, SIDE)?;
        let at = ((SIDE / 2) * SIDE + SIDE / 2) as usize * 4;
        let pixel = pixels.get(at..at + 4).and_then(|p| <[u8; 4]>::try_from(p).ok());
        Ok(pixel.map_or(DisplayCheck::Unread, |p| found(format, p)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The stand-in canvas's side gives each average its own pipeline: the check tries the one the
    /// screen's first frame takes.
    #[test]
    fn each_average_has_a_stand_in_that_takes_it() {
        for average in Average::ALL {
            let side = stand_in_side(average);
            let m = stand_in_map();
            let uniform = DisplayUniform::new([m.a, m.b, m.c, m.d], [m.e, m.f, 0.0, 0.0], None, false)
                .smoothed(&m, (SIDE as f32, SIDE as f32));
            assert_eq!(uniform.average((side, side)), average, "a stand-in {side} pixels on a side");
        }
    }

    /// The pixel read back says what showed, whatever order the picture keeps its channels in.
    #[test]
    fn a_pixel_read_back_says_what_showed() {
        use wgpu::TextureFormat::{Bgra8Unorm, Rgba8Unorm};
        assert_eq!(found(Rgba8Unorm, STAND_IN), DisplayCheck::Shows);
        assert_eq!(found(Rgba8Unorm, [66, 195, 130, 255]), DisplayCheck::Shows);
        assert_eq!(found(Bgra8Unorm, [128, 200, 64, 255]), DisplayCheck::Shows);
        assert_eq!(found(Bgra8Unorm, STAND_IN), DisplayCheck::Other([128, 200, 64, 255]));
        assert_eq!(found(Rgba8Unorm, CLEARED), DisplayCheck::Blank);
        assert_eq!(found(Bgra8Unorm, [1, 0, 1, 255]), DisplayCheck::Blank);
        assert_eq!(found(Rgba8Unorm, [255, 255, 255, 255]), DisplayCheck::Other([255; 4]));
    }
}
