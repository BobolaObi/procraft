//! Smaller copies of the composite, for showing the canvas zoomed out where taps are dear.
//!
//! Zoomed out, the display takes the average of the canvas pixels under each target pixel: 4 taps
//! to 2 canvas pixels a target pixel, 9 to 3 and 16 further out (see `canvas_at` in display.wgsl).
//! On a tablet's OpenGL ES that doubled a frame's cost: 5.3 ms a 2560 by 1600 frame at 39% on a
//! Legion Tab's, against 2.8 ms at one tap, the frosted glass behind panels paying it again (#592).
//! So on OpenGL ES, and on a weak GPU whatever draws on it (a Galaxy A30s's Mali-G71 on Vulkan,
//! #595), and on every tablet's and phone's since (a zoom takes those taps all over the screen each
//! frame of it, on a strong GPU too: an Adreno 735's tablet zoomed less smoothly and ran hotter
//! than with the one tap it took before #545), the canvas is shown from copies of the composite 2,
//! 4, 8... times smaller each way, each of their pixels the average of the composite's under it
//! (`fs_reduce`), and a target pixel spans 2 of the copy's pixels at most: 4 taps however far out
//! (`copies_at`). That costs some sharpness where it spans barely more than one of them (from 50%
//! to 40%, 25% to 20%: a hairline of 234 levels up to 44 off, some of a drawing's softer than
//! others), so a strong tablet's GPU, which needs the taps less, reads finer copies: 1.5 to 3 of a
//! copy's pixels, 9 taps past 2, as the composite itself shows to 33% and a hairline within 20
//! levels of it past that. The frosted glass, blurred after, reads the 4 taps' copies on any of
//! them. A copy is made as the display first wants it and made again as it wants it, only where the
//! composite changed since. Before the copies first show the canvas, they are tried as its display
//! is (see `display_check.rs`): where they come out wrong, it shows from the composite itself.

use std::collections::HashMap;

use procraft_engine::geom::{IRect, apart};

use super::{
    Average, Canvas, DisplayUniform, LAYER_FORMAT, PARTS_MOST, Pipelines, UniformData, draw_within, render_pass,
    sampled_pipeline, texture,
};
use crate::Gpu;

/// From how much before the next copy shows alone one is blended into it, a target pixel spanning
/// that many of the copy's pixels fewer than [`Copies::most_spanned`] (`COPIES_BLEND` in
/// display.wgsl): the taps of both over that sliver of zoom, so that nothing jumps.
pub(super) const COPIES_BLEND: f32 = 0.05;

/// The most copies kept: the last 1024 times smaller each way.
const COPIES_MOST: u8 = 10;

/// The pixels of a copy a part more of it made again is worth (see [`apart`]): one draw in a pass
/// already open.
const COPY_SPARE: u64 = 256;

/// The copies of a canvas's composite (see the module's note).
pub(super) struct Copies {
    /// Whether the canvas is shown from them zoomed out (see [`Copies::wanted`]).
    pub(super) on: bool,
    /// Whether finer ones are read, a target pixel spanning up to 3 of a copy's pixels, not 2 (see
    /// the module's note).
    pub(super) fine: bool,
    /// Whether they have been tried (see [`Canvas::check_display`]).
    pub(super) tried: bool,
    /// Those made, by level from 1 (2 to the level times smaller each way).
    made: Vec<Option<Smaller>>,
    /// The display's bind groups reading them, by the level read first (0 the composite itself)
    /// and whether the next is blended in.
    binds: HashMap<(u8, bool), wgpu::BindGroup>,
    /// The copies' pixels made so far.
    pub(super) made_pixels: u64,
    /// What the display read the last time it showed the canvas (for tests to see).
    last: Option<(u8, bool)>,
    /// A test has the next one find no room (see [`Canvas::emulate_no_room_for_copies`]).
    no_room: bool,
}

/// A copy, and where the composite changed since it was made (canvas pixels).
struct Smaller {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    /// Kept apart, not as the rectangle about them all: a fill growing by a thin wedge changes the
    /// composite in rectangles all along it (#644).
    stale: Vec<IRect>,
}

impl Copies {
    /// Whether a canvas on a GPU is shown from copies: on OpenGL ES (`gl`), where a target pixel's
    /// taps are dear (a Galaxy Tab S9 FE's Mali-G68 among them, #592); on a `weak` GPU (see
    /// [`Gpu::is_weak`]) whatever draws on it: 16 taps over a phone's 720 by 1560 are some 12 ms of
    /// a Mali-G71 MP2's whole texture rate, each frame of every stroke (#595); and on any
    /// `hand_held` device's: a frame of a zoom reads 9 to 16 taps a pixel of a screen of 3200 by 2136
    /// without them, up to 144 times a second. A computer's strong GPU reads the composite itself.
    pub(super) const fn wanted(gl: bool, weak: bool, hand_held: bool) -> bool {
        gl || weak || hand_held
    }

    /// Whether finer copies are read (see the module's note): but where a tap is dear.
    pub(super) const fn finer(gl: bool, weak: bool) -> bool {
        !gl && !weak
    }

    /// The most of a copy's pixels a target pixel spans before the next copy shows.
    const fn most_spanned(fine: bool) -> f32 {
        if fine { 3.0 } else { 2.0 }
    }

    pub(super) fn new(on: bool, fine: bool) -> Copies {
        Copies {
            on,
            fine,
            tried: false,
            made: Vec::new(),
            binds: HashMap::new(),
            made_pixels: 0,
            last: None,
            no_room: false,
        }
    }

    /// Lets go of the copies made, each made again as it is next read.
    pub(super) fn let_go(&mut self) {
        self.binds.clear();
        self.made.clear();
    }

    /// The composite changed in `rect`: each copy made is made again there when next read.
    pub(super) fn changed(&mut self, rect: IRect) {
        for copy in self.made.iter_mut().flatten() {
            if copy.stale.iter().any(|r| r.intersect(rect) == rect) {
                continue;
            }
            copy.stale.push(rect);
            // (one not read for long)
            if copy.stale.len() > 2 * PARTS_MOST {
                copy.stale = apart(copy.stale.drain(..), 0, PARTS_MOST);
            }
        }
    }

    /// The copies' textures.
    pub(super) fn textures(&self) -> impl Iterator<Item = &wgpu::Texture> {
        self.made.iter().flatten().map(|c| &c.texture)
    }

    /// The display showed the canvas reading `reading` (none: the composite alone).
    pub(super) fn read(&mut self, reading: Option<(u8, bool)>) {
        self.last = reading;
    }

    /// The display's bind group for `reading` (see [`Canvas::copies_ready`]).
    pub(super) fn bind(&self, reading: (u8, bool)) -> Option<&wgpu::BindGroup> {
        self.binds.get(&reading)
    }

    fn view(&self, level: u8) -> Option<&wgpu::TextureView> {
        let index = usize::from(level).checked_sub(1)?;
        self.made.get(index)?.as_ref().map(|c| &c.view)
    }
}

/// The size of copy `level` of a composite `size` pixels: 2 to the `level` times smaller each way,
/// a pixel that covers part of the composite's side taken in whole.
pub(super) fn copy_size(size: (u32, u32), level: u8) -> (u32, u32) {
    let n = 1u32.checked_shl(u32::from(level)).unwrap_or(u32::MAX);
    (size.0.div_ceil(n).max(1), size.1.div_ceil(n).max(1))
}

/// How far across and down copy `level` of a composite `size` pixels the canvas reaches (its
/// 0..1; 1 for the composite itself): a copy's last pixel may reach past the composite's side.
fn copy_reach(size: (u32, u32), level: u8) -> [f32; 2] {
    let (w, h) = copy_size(size, level);
    let n = f64::from(1u32.checked_shl(u32::from(level)).unwrap_or(u32::MAX));
    [(f64::from(size.0) / n / f64::from(w)) as f32, (f64::from(size.1) / n / f64::from(h)) as f32]
}

/// The most copies a composite `size` pixels keeps: down to the one whose longer side is 4
/// pixels, [`COPIES_MOST`] at most.
fn copies_most(size: (u32, u32)) -> u8 {
    let side = size.0.max(size.1);
    let mut level = 0u8;
    while level < COPIES_MOST && side >> (level + 1) >= 4 {
        level += 1;
    }
    level
}

impl DisplayUniform {
    /// Where the canvas is shown through this from copies of a composite `size` pixels, the first
    /// `most` of them kept: the copy read first (1 half the composite's size each way, 2 a
    /// quarter...; 0 the composite itself) and whether the next is blended in, as `copies_at` in
    /// display.wgsl takes them. None where the composite alone shows it: a target pixel spanning
    /// less of its pixels than where the first copy is blended in, or a quad drawn exactly. At 2 of a
    /// copy's pixels (50%, 25%...; at 3 of `fine` ones, 33%, 17%...) the next shows alone, where the
    /// blend ends (4 taps, not 8).
    pub(super) fn copy(&self, size: (u32, u32), most: u8, fine: bool) -> Option<(u8, bool)> {
        let span = self.span(size);
        let end = Copies::most_spanned(fine);
        // (a span that is no number too)
        if self.edge[2] <= 0.5 || most == 0 || span.is_nan() || span <= end - COPIES_BLEND {
            return None;
        }
        // the copy a target pixel spans fewer than that of the pixels of, as far as they go (a hair
        // short of it too: a zoom of 50% worked out as a little under it)
        let (mut level, mut s) = (0u8, span);
        while s > end - 1e-4 && level < most {
            s *= 0.5;
            level += 1;
        }
        Some((level, s > end - COPIES_BLEND && level < most))
    }

    /// The canvas pixels a target pixel spans, the more of across and down, a canvas of `size`.
    fn span(&self, size: (u32, u32)) -> f32 {
        (self.edge[0] * size.0 as f32).max(self.edge[1] * size.1 as f32)
    }

    /// The average the display takes from the copies `reading` (see [`DisplayUniform::copy`]) of a
    /// composite `size` pixels: 3 by 3 taps where a target pixel spans more than 2 of the pixels of
    /// the one read first and finer copies are read, else 2 by 2.
    pub(super) fn copies_average(&self, size: (u32, u32), (level, blend): (u8, bool), fine: bool) -> Average {
        let s = self.span(size) / 1u32.checked_shl(u32::from(level)).unwrap_or(u32::MAX) as f32;
        Average::Copies { blend, wide: fine && s > 2.0 }
    }

    /// With the reach of the copies `reading` takes (see [`DisplayUniform::copy`]) of a composite
    /// `size` pixels (see `copies_at` in display.wgsl).
    pub(super) fn reading(mut self, size: (u32, u32), (level, blend): (u8, bool)) -> DisplayUniform {
        let [x, y] = copy_reach(size, level);
        let [nx, ny] = copy_reach(size, if blend { level.saturating_add(1) } else { level });
        self.copies = [x, y, nx, ny];
        self
    }
}

impl Canvas {
    /// Shows the canvas zoomed out from copies of its composite (see the module's note) or not,
    /// whatever its GPU, 2 of a copy's pixels a target pixel at most, as on OpenGL ES: for tests and
    /// benches. Copies made go with `false`.
    #[doc(hidden)]
    pub fn show_from_copies(&mut self, on: bool) {
        if !on {
            self.copies = Copies::new(false, false);
        }
        self.copies.on = on;
        self.copies.fine = false;
    }

    /// Shows the canvas zoomed out from finer copies, as on a strong tablet's GPU, whatever its GPU:
    /// for tests and benches.
    #[doc(hidden)]
    pub fn show_from_fine_copies(&mut self) {
        self.copies.on = true;
        self.copies.fine = true;
    }

    /// Has the GPU find no room for the next copy of the composite made: for tests.
    #[doc(hidden)]
    pub fn emulate_no_room_for_copies(&mut self) {
        self.copies.no_room = true;
    }

    /// Whether the canvas is shown zoomed out from copies of its composite (see
    /// [`Canvas::show_from_copies`]).
    pub fn shows_from_copies(&self) -> bool {
        self.copies.on
    }

    /// The copies' pixels made so far (each made again where the composite changed, as read).
    #[doc(hidden)]
    pub fn copied_pixels(&self) -> u64 {
        self.copies.made_pixels
    }

    /// What the display read the last time it showed the canvas: the copy read first (0 the
    /// composite itself) and whether it blended in the next; none from the composite alone. For
    /// tests.
    #[doc(hidden)]
    pub fn last_copies_read(&self) -> Option<(u8, bool)> {
        self.copies.last
    }

    /// What the display reads through `uniform` from copies (see [`DisplayUniform::copy`]); none
    /// where they are off, or what it shows is the traced picture (`traced`), not the composite. `fine`:
    /// from finer copies (the canvas itself where they are [`Copies::fine`]; never the glass).
    pub(super) fn copy_for(&self, uniform: &DisplayUniform, traced: bool, fine: bool) -> Option<(u8, bool)> {
        if !self.copies.on || traced {
            return None;
        }
        uniform.copy((self.width, self.height), copies_most((self.width, self.height)), fine)
    }

    /// The copies `reading` takes made (and made again where the composite changed), in
    /// `encoder` before what reads them; and the display's bind group for them. False where they
    /// couldn't be (the composite shows then).
    pub(super) fn copies_ready(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        uniforms: &mut UniformData,
        reading: (u8, bool),
    ) -> bool {
        let (level, blend) = reading;
        let next = if blend { level.saturating_add(1) } else { level };
        for l in level.max(1)..=next {
            if !self.copy_made(gpu, encoder, uniforms, l) {
                return false;
            }
        }
        if !self.copies.binds.contains_key(&reading) {
            let first = if level == 0 { Some(&self.composite_view) } else { self.copies.view(level) };
            let (Some(first), Some(second)) = (first, self.copies.view(next)) else { return false };
            let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("copies of the composite"),
                layout: &self.pipelines.copies_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(first) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(second) },
                ],
            });
            self.copies.binds.insert(reading, bind);
        }
        true
    }

    /// Copy `level` made, or made again where the composite changed since. False, and no more
    /// copies, where the GPU has no room for it.
    fn copy_made(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        uniforms: &mut UniformData,
        level: u8,
    ) -> bool {
        let Some(index) = usize::from(level).checked_sub(1) else { return false };
        let size = (self.width, self.height);
        let (w, h) = copy_size(size, level);
        if self.copies.made.len() <= index {
            self.copies.made.resize_with(index + 1, || None);
        }
        let full = self.full();
        if self.copies.made.get(index).is_none_or(Option::is_none) {
            let memory = gpu.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
            let invalid = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
            let texture = texture(gpu, "composite copy", w, h, LAYER_FORMAT);
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let refused = pollster::block_on(invalid.pop()).or(pollster::block_on(memory.pop()));
            if refused.is_some() || self.copies.no_room {
                let why = refused.map_or_else(String::new, |e| format!(": {e}"));
                log::warn!("the canvas is shown zoomed out from its composite, no room for copies of it{why}");
                // (those made stay for what this frame has drawn from them already)
                self.copies.on = false;
                return false;
            }
            if let Some(slot) = self.copies.made.get_mut(index) {
                *slot = Some(Smaller { texture, view, stale: vec![full] });
            }
        }
        let Some(copy) = self.copies.made.get_mut(index).and_then(Option::as_mut) else { return false };
        // the copy's pixels the changes reach: each covers n by n of the composite's
        let n = 1i32 << level;
        let up = |v: i32| v.saturating_add(n - 1).div_euclid(n);
        let reached = copy.stale.drain(..).map(|r| r.intersect(full)).filter(|r| !r.is_empty()).map(|r| {
            IRect::new(r.x0.div_euclid(n), r.y0.div_euclid(n), up(r.x1), up(r.y1)).intersect(IRect::from_size(w, h))
        });
        let rects = apart(reached, COPY_SPARE, PARTS_MOST);
        if rects.is_empty() {
            return true;
        }
        let pipeline = reduce_pipeline(&mut self.screen.reduce, gpu, &self.pipelines);
        let offset = uniforms.push(&reduce_uniform(level));
        let mut pass = render_pass(encoder, "composite copy", &copy.view, wgpu::LoadOp::Load);
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &self.display_bind, &[]);
        pass.set_bind_group(1, &self.uniform_bind, &[offset]);
        draw_within(&mut pass, &rects);
        self.copies.made_pixels += rects.iter().map(|r| r.area()).sum::<u64>();
        true
    }
}

/// What a pass making copy `level` is told (see `fs_reduce` in display.wgsl).
pub(super) fn reduce_uniform(level: u8) -> DisplayUniform {
    let n = 1u32.checked_shl(u32::from(level)).unwrap_or(u32::MAX) as f32;
    DisplayUniform::new([n, n * 0.5, 0.0, 0.0], [0.0; 4], None, false)
}

/// The pipeline a copy is made with, made into `kept` the first time.
pub(super) fn reduce_pipeline<'a>(
    kept: &'a mut Option<wgpu::RenderPipeline>,
    gpu: &Gpu,
    pipelines: &Pipelines,
) -> &'a wgpu::RenderPipeline {
    kept.get_or_insert_with(|| {
        sampled_pipeline(
            &gpu.device,
            pipelines.cache.as_ref(),
            &pipelines.display_pipeline_layout,
            &pipelines.display_module,
            "composite copy",
            "vs_thumb",
            "fs_reduce",
            LAYER_FORMAT,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::super::Affine;
    use super::*;

    /// The canvas is shown from copies on OpenGL ES, on a weak GPU on any backend (#595), and on
    /// every tablet and phone; a computer's strong GPU shows it from the composite itself.
    #[test]
    fn opengl_weak_and_hand_held_gpus_show_the_canvas_from_copies() {
        assert!(Copies::wanted(true, false, false) && Copies::wanted(true, true, true), "OpenGL ES");
        assert!(Copies::wanted(false, true, false), "a weak GPU on Vulkan");
        assert!(Copies::wanted(false, false, true), "a tablet's fast GPU on Vulkan");
        assert!(!Copies::wanted(false, false, false), "a computer's fast GPU on Vulkan");
        // and finer ones only where a tap isn't dear
        assert!(Copies::finer(false, false) && !Copies::finer(true, false) && !Copies::finer(false, true));
    }

    /// The uniform showing a canvas `size` pixels onto a target `target` pixels, `span` canvas
    /// pixels to a target pixel, upright.
    fn shown_at(size: (u32, u32), span: f32) -> DisplayUniform {
        let target = (1000.0f32, 1000.0f32);
        // the canvas's 0..1 onto clip space, `size / span` target pixels across and down
        let (w, h) = (size.0 as f32 / span, size.1 as f32 / span);
        let m = Affine { a: 2.0 * w / target.0, b: 0.0, c: 0.0, d: -2.0 * h / target.1, e: -0.5, f: 0.5 };
        DisplayUniform::new([m.a, m.b, m.c, m.d], [m.e, m.f, 0.0, 0.0], None, false).smoothed(&m, target)
    }

    /// The taps a target pixel takes `span` canvas pixels across, a canvas `size` pixels shown from
    /// copies (`copies`, and whether finer ones) or from the composite alone.
    fn taps(size: (u32, u32), span: f32, copies: Option<bool>) -> u32 {
        let uniform = shown_at(size, span);
        let (most, fine) = (if copies.is_some() { copies_most(size) } else { 0 }, copies == Some(true));
        match uniform.copy(size, most, fine) {
            Some(reading) => uniform.copies_average(size, reading, fine).taps(),
            None => uniform.average(size).taps(),
        }
    }

    /// From copies, a target pixel takes 4 taps however far out, 8 only where a copy blends into
    /// the next (from 1.95 to 2 of its pixels a target pixel: a 40th of each halving of the zoom);
    /// from the composite alone 9 at 2.56 canvas pixels (39%), 16 from 3. Printed: both, by zoom.
    #[test]
    fn from_copies_a_target_pixel_takes_4_taps_however_far_out() {
        let size = (4096, 4096);
        let (mut blended, mut all) = (0, 0);
        let (mut ours_past, mut alone_past, mut past) = (0, 0, 0);
        for step in 0..=600 {
            // from 1 to 64 canvas pixels a target pixel, in even steps of the zoom
            let span = 2f32.powf(step as f32 / 100.0);
            let (ours, alone) = (taps(size, span, Some(false)), taps(size, span, None));
            if step % 25 == 0 {
                println!("{:.1}%: {ours} taps from copies, {alone} from the composite alone", 100.0 / span);
            }
            assert!(ours <= 8, "{span}: {ours} taps");
            all += 1;
            if span > 2.0 {
                (ours_past, alone_past, past) = (ours_past + ours, alone_past + alone, past + 1);
            }
            if ours > 4 {
                blended += 1;
                let s = span / 2f32.powf((span / 2.0).log2().ceil().max(0.0));
                assert!(s > 2.0 - COPIES_BLEND - 1e-3, "{span}: blended where a copy's pixel spans {s}");
            }
        }
        let mean = |taps: u32| f64::from(taps) / f64::from(past);
        println!(
            "{blended} of {all} zooms blend two copies; past 50%, {:.2} taps a target pixel from copies, {:.2} from \
             the composite alone",
            mean(ours_past),
            mean(alone_past)
        );
        assert!(blended * 20 <= all, "{blended} of {all} zooms take 8 taps");
        assert!(mean(ours_past) <= 4.3, "{:.2} taps from copies", mean(ours_past));
        assert!(mean(alone_past) >= 2.0 * mean(ours_past), "{:.2} {:.2}", mean(alone_past), mean(ours_past));
        assert_eq!(taps(size, 2.56, None), 9);
        assert_eq!(taps(size, 2.56, Some(false)), 4);
    }

    /// From finer copies a target pixel takes the composite's own taps to 3 canvas pixels (4, and 9
    /// past 2), then 4 while it spans 2 of a copy's pixels or fewer and 9 to 3, 13 only in the slivers
    /// where a copy blends into the next: 7.5 in the mean past 33%, where the composite takes 16.
    #[test]
    fn from_finer_copies_a_target_pixel_takes_half_the_taps_past_a_third() {
        let size = (4096, 4096);
        let (mut past, mut ours_past) = (0u32, 0u32);
        for step in 0..=600 {
            let span = 2f32.powf(step as f32 / 100.0);
            let (ours, alone) = (taps(size, span, Some(true)), taps(size, span, None));
            if span <= 2.94 {
                assert_eq!(ours, alone, "{span}");
            }
            assert!(ours <= 13, "{span}: {ours} taps");
            // (whole halvings of the zoom, so that no part of one counts more)
            if (3.0..48.0).contains(&span) {
                (past, ours_past) = (past + 1, ours_past + ours);
                assert!(alone >= 16);
            }
        }
        let mean = f64::from(ours_past) / f64::from(past);
        println!("past 33%, {mean:.2} taps a target pixel from finer copies, 16 from the composite alone");
        assert!(mean <= 7.5, "{mean:.2}");
        for (span, wanted) in [(3.0, 4), (3.5, 4), (4.0, 4), (4.5, 9), (5.8, 9), (5.97, 13), (6.0, 4)] {
            assert_eq!(taps(size, span, Some(true)), wanted, "{span}");
        }
    }

    /// The copy read is the one a target pixel spans more than 1 and at most 2 pixels of, blended
    /// into the next from 1.95; the composite itself up to 1.95, blended into the first copy from
    /// there; the last copy kept however far out past it.
    #[test]
    fn the_copy_read_is_the_one_a_target_pixel_spans_two_pixels_of_at_most() {
        let size = (4096, 3000);
        let most = copies_most(size);
        assert_eq!(most, 10);
        let read = |span: f32| shown_at(size, span).copy(size, most, false);
        assert_eq!(read(1.5), None);
        assert_eq!(read(1.949), None);
        assert_eq!(read(1.96), Some((0, true)));
        assert_eq!(read(1.99), Some((0, true)));
        // (where the blend ends, the next alone)
        assert_eq!(read(2.0), Some((1, false)));
        assert_eq!(read(4.0), Some((2, false)));
        assert_eq!(read(2.01), Some((1, false)));
        assert_eq!(read(2.56), Some((1, false)));
        assert_eq!(read(3.95), Some((1, true)));
        assert_eq!(read(4.5), Some((2, false)));
        assert_eq!(read(30.0), Some((4, false)));
        assert_eq!(read(f32::NAN), None);
        // as far out as the copies go: the last
        assert_eq!(read(1e6), Some((most, false)));
        // finer ones to 3 of a copy's pixels
        let read = |span: f32| shown_at(size, span).copy(size, most, true);
        for (span, wanted) in [
            (2.0, None),
            (2.94, None),
            (2.96, Some((0, true))),
            (3.0, Some((1, false))),
            (5.89, Some((1, false))),
            (5.95, Some((1, true))),
            (6.0, Some((2, false))),
            (1e6, Some((most, false))),
        ] {
            assert_eq!(read(span), wanted, "{span}");
        }
        // a small canvas keeps few
        assert_eq!(copies_most((16, 9)), 2);
        assert_eq!(copies_most((3, 3)), 0);
        assert_eq!(shown_at((3, 3), 3.0).copy((3, 3), 0, false), None);
    }

    /// A copy's size takes in each pixel the composite's side cuts, and the canvas reaches across
    /// it as far as its own pixels go.
    #[test]
    fn a_copy_takes_in_the_composite_to_its_sides() {
        assert_eq!(copy_size((4096, 3000), 1), (2048, 1500));
        assert_eq!(copy_size((4095, 3001), 1), (2048, 1501));
        assert_eq!(copy_size((5, 5), 3), (1, 1));
        assert_eq!(copy_reach((4096, 3000), 1), [1.0, 1.0]);
        assert_eq!(copy_reach((4096, 3000), 0), [1.0, 1.0]);
        let [x, y] = copy_reach((4095, 3001), 1);
        assert!((x - 2047.5 / 2048.0).abs() < 1e-6 && (y - 1500.5 / 1501.0).abs() < 1e-6, "{x} {y}");
    }
}
