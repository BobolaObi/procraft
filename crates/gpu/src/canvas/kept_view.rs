//! The canvas zoomed out, kept as the screen shows it while the view stands still.
//!
//! Zoomed out, a target pixel shows the average of the canvas pixels under it: 4 to 16 taps of the
//! composite, or 4 to 8 of its smaller copies (see `canvas_at` and `copies_at` in display.wgsl),
//! with their weights worked out for each. A frame of a stroke paid that all over the screen though
//! its paint changed a few hundredths of it: on a weak tablet's GPU (a Mali-G57 MC2 at 52%, an
//! Adreno 615 at 24%) that bound a plain pen's frames, not its stamps (#632, #644). So once the
//! view has stood still for a few frames, what the target shows of the canvas (the surround and its
//! grid under it) is kept in a picture of the target's own size and format, and a frame reads it
//! once a pixel, texel for pixel. Only where the canvas changed since is the average taken: straight
//! onto the target, and into the picture only once that has cost about what a pass over the picture
//! does. The picture's texels are what the same passes draw onto the target, so what shows is the
//! same to the byte, on any GPU. While the view moves, or closer than 100% (one tap as it is), the
//! canvas is drawn as it was.

use procraft_engine::geom::{Affine, IRect, Vec2};

use super::display_check::{CLEARED, DisplayCheck, SIDE, STAND_IN, found};
use super::{
    Average, Canvas, DisplayUniform, Pipelines, SurroundGrid, Target, read_texture, render_pass, sampled_bind,
    sampled_pipeline, srgb_to_linear, texture, uniforms,
};
use crate::{Gpu, GpuError};

/// The frames the view has stood still for when the picture is made (the first of them drew the
/// canvas through it anew): not made for a pinch that rests between two frames.
const STILL_FRAMES: u32 = 2;

/// How far past the canvas pixels a change covers it may show, target pixels: the averages' taps
/// reach under 5 (of a copy's pixels, more than half a target pixel each), turned either way.
const REACH: f32 = 8.0;

/// A pass over the picture, loaded and stored whole on a tablet's GPU whatever it draws, is taken
/// for this many taps a pixel of it: what changed is drawn into it once averaging that onto the
/// target frame by frame has cost as much.
const PASS_TAPS: u64 = 2;

/// What the canvas was shown through: the picture is of that, and no other.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Through {
    pub(super) uniform: DisplayUniform,
    pub(super) average: Average,
    pub(super) format: wgpu::TextureFormat,
    pub(super) size: (u32, u32),
    /// The target's colour table, by its own number.
    pub(super) lut: Option<u64>,
    pub(super) surround: [f32; 3],
    pub(super) grid: Option<SurroundGrid>,
}

/// What a frame reads to show the canvas (see [`Canvas::last_shown_cost`]), target pixels.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShownCost {
    /// Read once each, from the kept picture.
    pub kept: u64,
    /// Drawn straight onto the target, `taps` reads each.
    pub direct: u64,
    /// Drawn into the picture, `taps` reads each.
    pub made: u64,
    /// The texture reads the average for the view's zoom takes a pixel.
    pub taps: u32,
}

impl ShownCost {
    /// The texture reads in all.
    pub fn reads(&self) -> u64 {
        self.kept + (self.direct + self.made) * u64::from(self.taps)
    }
}

/// What a frame draws into the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Making {
    Nothing,
    Whole,
    /// Where the canvas changed since (target pixels).
    Part(IRect),
}

/// How a frame shows the canvas from the picture: what it first draws into it, and where it takes
/// the average straight onto the target (target pixels; the rest read from the picture).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Plan {
    pub(super) making: Making,
    pub(super) direct: IRect,
}

/// The kept picture of the canvas as the screen shows it (see the module's note).
pub(super) struct KeptView {
    on: bool,
    /// Whether it has been tried (see [`Canvas::check_kept_view`]), and found drawing nothing for
    /// a test.
    tried: bool,
    blank: bool,
    /// What the last frame showed the canvas through, and for how many frames before it.
    through: Option<Through>,
    still: u32,
    picture: Option<Picture>,
    /// Whether the picture is what shows through `through`.
    made: bool,
    /// Where the composite changed since the picture was last drawn into, and since the last frame
    /// (canvas pixels).
    stale: IRect,
    fresh: IRect,
    /// The taps taken straight onto the target since the picture was last drawn into.
    spent: u64,
    cost: ShownCost,
    said: bool,
    /// Whether the canvas's textures are kept uncompressed here, a Mali's compression losing parts
    /// of a picture redrawn a part at a time (see [`crate::textures_uncompressed`]).
    uncompressed: bool,
}

struct Picture {
    size: (u32, u32),
    format: wgpu::TextureFormat,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    bind: wgpu::BindGroup,
}

/// The pixels of `r`.
fn area(r: IRect) -> u64 {
    if r.is_empty() { 0 } else { u64::from(r.width()) * u64::from(r.height()) }
}

/// Where a change to the canvas pixels `rect` may show on a target of `size` pixels ([`REACH`]
/// past them); the whole target where the map gives no place.
fn shows_in(rect: IRect, to_screen: Affine, size: (u32, u32)) -> IRect {
    let whole = IRect::from_size(size.0, size.1);
    if rect.is_empty() {
        return IRect::EMPTY;
    }
    let (mut least, mut most) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
    for (x, y) in [(rect.x0, rect.y0), (rect.x1, rect.y0), (rect.x0, rect.y1), (rect.x1, rect.y1)] {
        let p = to_screen.apply(Vec2::new(x as f32, y as f32));
        if !(p.x.is_finite() && p.y.is_finite()) {
            return whole;
        }
        least = [least[0].min(p.x), least[1].min(p.y)];
        most = [most[0].max(p.x), most[1].max(p.y)];
    }
    let down = |v: f32| (v - REACH).floor() as i32;
    let up = |v: f32| (v + REACH).ceil() as i32;
    IRect::new(down(least[0]), down(least[1]), up(most[0]), up(most[1])).intersect(whole)
}

/// A target of `size` pixels but for `hole`: above it, below it, left of it and right of it.
pub(super) fn round(hole: IRect, size: (u32, u32)) -> impl Iterator<Item = IRect> {
    let whole = IRect::from_size(size.0, size.1);
    let hole = hole.intersect(whole);
    let parts = if hole.is_empty() {
        [whole, IRect::EMPTY, IRect::EMPTY, IRect::EMPTY]
    } else {
        [
            IRect::new(0, 0, whole.x1, hole.y0),
            IRect::new(0, hole.y1, whole.x1, whole.y1),
            IRect::new(0, hole.y0, hole.x0, hole.y1),
            IRect::new(hole.x1, hole.y0, whole.x1, hole.y1),
        ]
    };
    parts.into_iter().filter(|r| !r.is_empty())
}

impl KeptView {
    pub(super) fn new() -> KeptView {
        KeptView {
            on: true,
            tried: false,
            blank: false,
            through: None,
            still: 0,
            picture: None,
            made: false,
            stale: IRect::EMPTY,
            fresh: IRect::EMPTY,
            spent: 0,
            cost: ShownCost::default(),
            said: false,
            uncompressed: crate::textures_uncompressed(),
        }
    }

    /// The composite changed in `rect`.
    pub(super) fn changed(&mut self, rect: IRect) {
        self.stale = self.stale.union(rect);
        self.fresh = self.fresh.union(rect);
    }

    /// What the picture was made of is no more (the surround's picture is another): the next frame
    /// draws the canvas itself.
    pub(super) fn forget(&mut self) {
        self.through = None;
        self.made = false;
    }

    /// The picture's texture.
    pub(super) fn texture(&self) -> Option<&wgpu::Texture> {
        self.picture.as_ref().map(|p| &p.texture)
    }

    /// The picture to draw into and what reads it.
    pub(super) fn picture(&self) -> Option<(&wgpu::TextureView, &wgpu::BindGroup)> {
        self.picture.as_ref().map(|p| (&p.view, &p.bind))
    }

    /// How a frame showing a canvas of `canvas` pixels by `to_screen` through `through` takes it
    /// from the picture; none where it draws the canvas itself. `ours` false: a target whose
    /// canvas isn't the window's own as it is (a second display's, or traced).
    pub(super) fn plan(&mut self, through: Through, canvas: (u32, u32), to_screen: Affine, ours: bool) -> Option<Plan> {
        let size = through.size;
        let taps = through.average.taps();
        let whole = area(IRect::from_size(size.0, size.1));
        let full = IRect::from_size(canvas.0, canvas.1);
        let quad = shows_in(full, to_screen, size);
        self.cost = ShownCost { kept: 0, direct: area(quad), made: 0, taps };
        if !ours {
            return None;
        }
        let fresh = area(shows_in(std::mem::replace(&mut self.fresh, IRect::EMPTY).intersect(full), to_screen, size));
        if !self.on || through.average == Average::One {
            self.forget();
            self.picture = None;
            return None;
        }
        if self.through != Some(through) {
            (self.through, self.still, self.made) = (Some(through), 0, false);
            return None;
        }
        self.still = self.still.saturating_add(1);
        if !self.made {
            // (not for a canvas changing nearly all over, which each frame would draw anew anyway)
            if self.still < STILL_FRAMES || fresh * 2 > whole {
                return None;
            }
            (self.made, self.stale, self.spent) = (true, IRect::EMPTY, 0);
            self.cost = ShownCost { kept: whole, direct: 0, made: area(quad), taps };
            return Some(Plan { making: Making::Whole, direct: IRect::EMPTY });
        }
        let stale = shows_in(self.stale.intersect(full), to_screen, size);
        self.spent = self.spent.saturating_add(area(stale) * u64::from(taps));
        // (one that can't be kept uncompressed where it must be is drawn whole or not at all)
        let by_part = !self.uncompressed || through.format == wgpu::TextureFormat::Rgba8Unorm;
        let (making, made, pass) = if by_part {
            (Making::Part(stale), area(stale.intersect(quad)), whole * PASS_TAPS)
        } else {
            (Making::Whole, area(quad), whole * PASS_TAPS + area(quad) * u64::from(taps))
        };
        // (what this frame alone changed is likely to change in the next too: not worth a pass)
        if !stale.is_empty() && self.spent >= pass && fresh * 2 <= area(stale) {
            (self.stale, self.spent) = (IRect::EMPTY, 0);
            self.cost = ShownCost { kept: whole, direct: 0, made, taps };
            return Some(Plan { making, direct: IRect::EMPTY });
        }
        self.cost = ShownCost { kept: whole - area(stale), direct: area(stale.intersect(quad)), made: 0, taps };
        Some(Plan { making: Making::Nothing, direct: stale })
    }

    /// The picture's texture made for `plan` where it draws the picture whole and there is none of
    /// its size and format. False, and no more pictures kept, where the GPU has no room for it.
    pub(super) fn picture_ready(&mut self, gpu: &Gpu, pipelines: &Pipelines, sampler: &wgpu::Sampler) -> bool {
        let Some(Through { size, format, .. }) = self.through else { return false };
        if self.picture.as_ref().is_some_and(|p| (p.size, p.format) == (size, format)) {
            return true;
        }
        self.picture = None;
        let memory = gpu.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let invalid = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let texture = texture(gpu, "kept view", size.0, size.1, format);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind = sampled_bind(&gpu.device, &pipelines.sampled_layout, &view, sampler);
        if let Some(why) = pollster::block_on(invalid.pop()).or(pollster::block_on(memory.pop())) {
            log::warn!("the canvas isn't kept as the screen shows it: {why}");
            self.on = false;
            self.forget();
            self.cost = ShownCost { kept: 0, direct: self.cost.made, made: 0, taps: self.cost.taps };
            return false;
        }
        if !std::mem::replace(&mut self.said, true) {
            let (w, h) = size;
            log::info!(
                "the canvas zoomed out is kept as the screen shows it while the view rests: {w}x{h}, {format:?}"
            );
        }
        self.picture = Some(Picture { size, format, texture, view, bind });
        true
    }
}

/// The pipelines that show the kept picture and that lay the surround's colour under a part of it
/// drawn again, for targets of `format`, made into `made` the first time.
pub(super) fn kept_pipelines<'a>(
    made: &'a mut std::collections::HashMap<wgpu::TextureFormat, [wgpu::RenderPipeline; 2]>,
    device: &wgpu::Device,
    pipelines: &Pipelines,
    format: wgpu::TextureFormat,
) -> &'a [wgpu::RenderPipeline; 2] {
    made.entry(format).or_insert_with(|| {
        [("kept view", "fs_kept"), ("kept view's surround", "fs_plain")].map(|(label, fs)| {
            sampled_pipeline(
                device,
                pipelines.cache.as_ref(),
                &pipelines.display_pipeline_layout,
                &pipelines.display_module,
                label,
                "vs_thumb",
                fs,
                format,
            )
        })
    })
}

/// What `fs_plain` is told: `colour`, as the target takes it.
pub(super) fn plain_uniform(colour: [f32; 3]) -> DisplayUniform {
    let mut uniform = DisplayUniform::new([0.0; 4], [0.0; 4], None, false);
    uniform.look = [[colour[0], colour[1], colour[2], 1.0], [0.0; 4], [0.0; 4]];
    uniform
}

impl Canvas {
    /// Keeps the canvas zoomed out as the screen shows it while the view stands still (see
    /// `kept_view.rs`; as it is made), or draws it anew each frame: for tests and benches.
    #[doc(hidden)]
    pub fn keep_shown(&mut self, on: bool) {
        self.kept_view = KeptView { on, ..KeptView::new() };
    }

    /// Whether the canvas may be kept so (not where that was tried and came out wrong).
    #[doc(hidden)]
    pub fn keeps_shown(&self) -> bool {
        self.kept_view.on
    }

    /// Makes the check find the kept picture drawing nothing: for tests.
    #[doc(hidden)]
    pub fn emulate_blank_kept_view(&mut self) {
        self.kept_view = KeptView { blank: true, ..KeptView::new() };
    }

    /// What the last frame read to show the canvas on its target (the copies of the composite made
    /// again for it apart: see [`Canvas::copied_pixels`]). For tests.
    #[doc(hidden)]
    pub fn last_shown_cost(&self) -> ShownCost {
        self.kept_view.cost
    }

    /// Checks, before the canvas is first shown zoomed out on `target`, that a kept picture shows
    /// there, as [`Canvas::check_display`] does for the display itself: a stand-in of one colour,
    /// read back. Where it comes out wrong, the canvas is drawn anew each frame.
    pub(super) fn check_kept_view(&mut self, gpu: &Gpu, target: &Target<'_>, average: Average) {
        let wanted = self.kept_view.on && target.traced && average != Average::One;
        if !wanted || std::mem::replace(&mut self.kept_view.tried, true) {
            return;
        }
        match self.kept_view_draws(gpu, target.format) {
            Ok(DisplayCheck::Shows | DisplayCheck::Unread) => {}
            Ok(wrong) => {
                log::warn!("the canvas isn't kept as the screen shows it: a kept picture came out as {wrong:?}");
                self.kept_view.on = false;
            }
            Err(e) => log::warn!("the kept view couldn't be checked: {e}"),
        }
    }

    fn kept_view_draws(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> Result<DisplayCheck, GpuError> {
        let device = &gpu.device;
        let colour = |c: [u8; 4]| {
            let [r, g, b, a] = c.map(|v| f32::from(v) / 255.0);
            let [r, g, b] = [r, g, b].map(|v| f64::from(if format.is_srgb() { srgb_to_linear(v) } else { v }));
            wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: f64::from(a) })
        };
        let kept = texture(gpu, "kept view check", SIDE, SIDE, format);
        let kept_view = kept.create_view(&wgpu::TextureViewDescriptor::default());
        let bind = sampled_bind(device, &self.pipelines.sampled_layout, &kept_view, &self.sampler);
        let (_, uniform_bind) = uniforms(device, &self.pipelines.uniform_layout, 1);
        let picture = texture(gpu, "kept view check", SIDE, SIDE, format);
        let picture_view = picture.create_view(&wgpu::TextureViewDescriptor::default());
        let [shows, _] = kept_pipelines(&mut self.screen.kept, device, &self.pipelines, format);
        let mut encoder =
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("kept view check") });
        drop(render_pass(&mut encoder, "kept view check", &kept_view, colour(STAND_IN)));
        {
            let mut pass = render_pass(&mut encoder, "kept view check", &picture_view, colour(CLEARED));
            if !self.kept_view.blank {
                pass.set_pipeline(shows);
                pass.set_bind_group(0, &bind, &[]);
                pass.set_bind_group(1, &uniform_bind, &[0]);
                pass.draw(0..3, 0..1);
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

    const SIZE: (u32, u32) = (1600, 2560);
    const CANVAS: (u32, u32) = (3067, 4076);

    /// A canvas of [`CANVAS`] pixels at `zoom` in the middle of a screen of [`SIZE`].
    fn at(zoom: f32) -> Affine {
        let (w, h) = (CANVAS.0 as f32 * zoom, CANVAS.1 as f32 * zoom);
        Affine { a: zoom, b: 0.0, c: 0.0, d: zoom, e: (SIZE.0 as f32 - w) / 2.0, f: (SIZE.1 as f32 - h) / 2.0 }
    }

    fn through(to_screen: Affine, average: Average) -> Through {
        Through {
            uniform: DisplayUniform::new(
                [to_screen.a, to_screen.b, to_screen.c, to_screen.d],
                [to_screen.e, to_screen.f, 0.0, 0.0],
                None,
                false,
            ),
            average,
            format: wgpu::TextureFormat::Rgba8Unorm,
            size: SIZE,
            lut: None,
            surround: [0.2; 3],
            grid: None,
        }
    }

    /// The rounds of a hole and the hole cover each pixel of the target once, wherever it lies.
    #[test]
    fn the_target_is_covered_once_round_a_hole() {
        let size = (7u32, 5u32);
        for hole in [
            IRect::EMPTY,
            IRect::new(2, 1, 4, 3),
            IRect::new(0, 0, 7, 5),
            IRect::new(0, 0, 3, 5),
            IRect::new(-4, 3, 20, 9),
            IRect::new(6, 0, 7, 1),
        ] {
            let mut times = [0u32; 35];
            for r in round(hole, size).chain([hole.intersect(IRect::from_size(7, 5))]) {
                for (y, x) in (r.y0..r.y1).flat_map(|y| (r.x0..r.x1).map(move |x| (y, x))) {
                    times[(y * 7 + x) as usize] += 1;
                }
            }
            assert_eq!(times, [1; 35], "{hole:?}");
        }
    }

    /// The picture is made in the third frame of a still view, whole; a view that moves each frame,
    /// one at 100% and a canvas that changes all over never make it; another view drops it.
    #[test]
    fn the_picture_is_made_once_the_view_rests() {
        let (still, average) = (at(0.52), Average::Exact(2));
        let mut kept = KeptView::new();
        let plan = |kept: &mut KeptView, m: Affine, a: Average| kept.plan(through(m, a), CANVAS, m, true);
        assert_eq!(plan(&mut kept, still, average), None);
        assert_eq!(plan(&mut kept, still, average), None);
        let whole = Plan { making: Making::Whole, direct: IRect::EMPTY };
        assert_eq!(plan(&mut kept, still, average), Some(whole));
        assert_eq!(plan(&mut kept, still, average), Some(Plan { making: Making::Nothing, ..whole }));
        // (another display's frames between take nothing from it)
        assert_eq!(kept.plan(through(at(0.3), average), CANVAS, at(0.3), false), None);
        assert_eq!(plan(&mut kept, still, average), Some(Plan { making: Making::Nothing, ..whole }));
        for step in 0..10 {
            assert_eq!(plan(&mut kept, at(0.52 - step as f32 * 0.01 - 0.01), average), None, "moving");
        }
        for _ in 0..10 {
            assert_eq!(plan(&mut kept, at(1.0), Average::One), None, "at 100%");
        }
        for _ in 0..10 {
            kept.changed(IRect::from_size(CANVAS.0, CANVAS.1));
            assert_eq!(plan(&mut kept, still, average), None, "changing all over");
        }
    }

    /// Frame by frame along a stroke, every target pixel the canvas changed under is drawn from the
    /// canvas or was drawn into the picture since; and the reads a screen pixel over the stroke
    /// (making the picture and drawing into it with them) stay near one: under 1.35 at 4 taps for
    /// a pen 20 px wide, a brush 371 px wide, and one that crosses the canvas aslant. Printed.
    #[test]
    fn a_stroke_s_frames_read_the_screen_about_once() {
        let whole = area(IRect::from_size(SIZE.0, SIZE.1));
        for (zoom, average) in [(0.52, Average::Exact(2)), (0.24, Average::Copies { blend: false, wide: false })] {
            for (wide, by) in [(20, (31, 3)), (371, (25, 9)), (120, (24, 32))] {
                let m = at(zoom);
                let mut kept = KeptView::new();
                for _ in 0..3 {
                    let _ = kept.plan(through(m, average), CANVAS, m, true);
                }
                let (mut reads, mut passes, frames) = (0, 0, 90);
                // (what the picture doesn't hold yet, target pixels: one box is enough here)
                let mut owed = IRect::EMPTY;
                for k in 0..frames {
                    let (x, y) = (200 + k * by.0, 300 + k * by.1);
                    let laid = IRect::new(x, y, x + wide + by.0, y + wide + by.1);
                    kept.changed(laid);
                    owed = owed.union(shows_in(laid, m, SIZE));
                    let plan = kept.plan(through(m, average), CANVAS, m, true).expect("the view rests");
                    match plan.making {
                        Making::Nothing => assert_eq!(plan.direct.intersect(owed), owed, "frame {k}"),
                        Making::Part(r) => {
                            assert_eq!(r.intersect(owed), owed, "frame {k}");
                            owed = IRect::EMPTY;
                            passes += 1;
                        }
                        Making::Whole => panic!("made again"),
                    }
                    reads += kept.cost.reads();
                }
                let a_pixel = reads as f64 / (whole * frames as u64) as f64;
                println!(
                    "{:.0}%, {wide} px, {by:?} a frame: {a_pixel:.3} reads a screen pixel, {passes} of {frames} frames \
                     draw into the picture",
                    zoom * 100.0
                );
                assert!(a_pixel <= 1.35, "{a_pixel:.3} reads a screen pixel");
                assert!(passes * 3 <= frames, "{passes} passes");
            }
        }
    }

    /// Where a Mali's compression loses parts of a picture redrawn a part at a time, a picture of a
    /// format that can't be kept uncompressed is drawn whole again, never in part.
    #[test]
    fn a_picture_whose_parts_could_be_lost_is_drawn_whole() {
        use wgpu::TextureFormat::{Bgra8Unorm, Rgba8Unorm};
        for (uncompressed, format, parts) in
            [(true, Bgra8Unorm, false), (true, Rgba8Unorm, true), (false, Bgra8Unorm, true)]
        {
            let m = at(0.52);
            let mut kept = KeptView { uncompressed, ..KeptView::new() };
            let (mut wholes, mut in_part) = (0, 0);
            for k in 0..400 {
                kept.changed(IRect::new(200, 200 + k * 9, 230, 230 + k * 9));
                let plan = kept.plan(Through { format, ..through(m, Average::Exact(2)) }, CANVAS, m, true);
                match plan.map(|p| p.making) {
                    Some(Making::Whole) => wholes += 1,
                    Some(Making::Part(_)) => in_part += 1,
                    _ => {}
                }
            }
            assert_eq!(in_part > 0, parts, "{format:?}: {in_part} in part, {wholes} whole");
            assert_eq!(wholes > 1, !parts, "{format:?}: {in_part} in part, {wholes} whole");
        }
    }

    /// Where a change shows reaches past it on every side, however the canvas is turned, and a map
    /// that gives no place takes the whole target.
    #[test]
    fn a_change_shows_past_its_sides() {
        let r = shows_in(IRect::new(100, 200, 110, 220), Affine::scale(0.5), (400, 400));
        assert_eq!(r, IRect::new(42, 92, 63, 118));
        assert_eq!(shows_in(IRect::EMPTY, Affine::scale(0.5), (400, 400)), IRect::EMPTY);
        assert_eq!(shows_in(IRect::new(0, 0, 1, 1), Affine::scale(f32::NAN), (9, 9)), IRect::from_size(9, 9));
        let turned = Affine::scale(0.5).then(Affine::rotate(0.7)).then(Affine::translate(Vec2::new(200.0, 200.0)));
        let r = shows_in(IRect::new(-10, -10, 10, 10), turned, (400, 400));
        assert!(r.width() >= 27 && r.height() >= 27 && r.x0 < 190 && r.x1 > 210, "{r:?}");
    }
}
