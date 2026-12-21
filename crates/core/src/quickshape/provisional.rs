//! A heavy shape's stroke (wet paint, paint laid in place, a second) shown while it is moved about:
//! laid whole each frame, wet mixing and second and all, on a canvas a k-th of the canvas's size, k
//! about as many canvas pixels as a screen pixel shows, over its layer as it was, and shown in the
//! layer from there (see `procraft_gpu`'s `provisional.rs`); the canvas's own stroke let go of
//! meanwhile. Laid again at each move at the canvas's resolution, such a shape trailed its handle
//! (a big wet ellipse by seventy pixels on a tablet, a move shown every 30 ms); at a k-th of the
//! pixels every frame shows the latest move. Once it stops moving it shows so until the stroke made
//! for where it stopped is to be had; then the layer is put back as it was and that laid at the
//! canvas's resolution once, as it always was, the picture held until it is laid. Kept, or redrawn
//! for another reason, it is laid so at once.
//!
//! The smaller canvas and the textures the canvas shows its stroke by are made once and kept for
//! the next shape's drag (see [`ShapeAside`]), and made ahead, as a heavy shape snaps, by the render
//! thread with the canvas let go once the frame showing it is shown (see [`Shared::ready_aside`]).
//! Made as each drag began, by the frame showing its first move, they held a phone's frame (a
//! Galaxy A36's, a screen-sized canvas, k one) 70 to 130 ms: their memory comes from the system,
//! which clears every page of it first, so the shape stood still as the finger set off with it.

use std::time::Instant;

use procraft_engine::brush::Brush;
use procraft_engine::document::{Document, LayerId};
use procraft_engine::geom::IRect;
use procraft_engine::stroke::Stamp;
use procraft_gpu::{Canvas, Gpu, ProvisionalRoom, SecondStroke, StrokeStyle};

use super::{Made, ShapePlots};
use crate::{Shared, State};

/// The most canvas pixels a pixel of the smaller canvas covers each way.
const MOST_K: u32 = 8;

/// The most bytes a smaller canvas and the textures it is shown by may take to be made ahead of a
/// drag or kept for the next (a phone's screen-sized canvas's at k one take about 140 MB); bigger
/// ones are made as the drag begins and let go as it ends, as before. No more than a quarter of what the
/// layers may take on the GPU, where that is set.
const ASIDE_MOST: u64 = 256 << 20;

/// The smaller canvas a moving shape's stroke is laid on (see the module).
pub(super) struct ShapeProvisional {
    aside: Box<ShapeAside>,
    /// The stroke as laid there (its images its own), and whether it is begun there.
    style: StrokeStyle,
    second: Option<SecondStroke>,
    begun: bool,
    /// The canvas's stroke as it was begun, to begin again: its layer, style, second and width.
    main: (LayerId, StrokeStyle, Option<SecondStroke>, Option<f32>),
}

/// A smaller canvas for a shape's stroke to be laid on while it moves (see the module): made for a
/// canvas of one size at one k, kept from one shape's drag to the next, and made ahead of a heavy
/// shape's drag with the textures the canvas shows its stroke by.
pub(crate) struct ShapeAside {
    canvas: Canvas,
    doc: Document,
    layer: LayerId,
    /// The k it is for, and the canvas's size.
    k: u32,
    of: (u32, u32),
    /// The stroke laid on it last was let go of: that is laid (taken off) before it is used again,
    /// by the render thread.
    let_go: bool,
}

/// What a smaller canvas made ahead is warmed with: the shape's stroke as last laid (its style, its
/// second's, their brushes and stamps), laid on it once and taken off, so that what a stroke of the
/// brush works in there (wet paint's textures and the marks to go back to, 54 MB on the phone's
/// canvas) is made then and kept for the drag's first frame to take (see
/// `Canvas::keep_stroke_textures`).
struct Warm {
    style: StrokeStyle,
    second: Option<SecondStroke>,
    brush: Option<Brush>,
    second_brush: Option<Brush>,
    first: Vec<Stamp>,
    second_stamps: Option<Vec<Stamp>>,
}

impl ShapeAside {
    /// A smaller canvas for a canvas `of` pixels at `k`, its layer made, (`dual`) the texture a
    /// second is laid in, and warmed with `warm` (see [`Warm`]); told in the log, with how long it
    /// took and why (`ahead`).
    fn make(gpu: &Gpu, of: (u32, u32), k: u32, dual: bool, ahead: bool, warm: Option<&Warm>) -> Option<ShapeAside> {
        let began = Instant::now();
        let k = k.max(1);
        let mut doc = Document::new(of.0.div_ceil(k), of.1.div_ceil(k));
        let mut canvas = Canvas::new(gpu, &doc).ok()?;
        // (its composite isn't the canvas's: its line read as the canvas composited again)
        canvas.quiet_composite_note();
        // (its strokes follow one another: what one works in, the next takes)
        canvas.keep_stroke_textures();
        // (its layer made)
        canvas.render(gpu, &mut doc, None);
        let layer = doc.current();
        canvas.draw_scaled([0.0, 0.0], 1.0 / k as f32);
        if dual {
            canvas.ready_second(gpu);
        }
        if let Some(warm) = warm {
            warm_up(&mut canvas, &mut doc, layer, gpu, k, warm);
        }
        log::info!(
            "a heavy shape's drag: a canvas {}×{} (a {k}th of the canvas's size) to lay its stroke on made in {} ms, \
             holding {} MB on the GPU; {}",
            doc.width(),
            doc.height(),
            began.elapsed().as_millis(),
            canvas.texture_bytes() >> 20,
            if ahead { "ahead, as it snapped, kept for the next" } else { "as the drag began" }
        );
        Some(ShapeAside { canvas, doc, layer, k, of, let_go: false })
    }

    /// The most one for a canvas `of` pixels at `k` takes on the GPU, the textures the canvas shows
    /// its stroke by with it: its layer, composite, stroke and (`dual`) second textures and its brush
    /// images, what a stroke on it works in (wet paint's textures, four of its size or 64 MB at most,
    /// and 48 MB of marks at most), and the canvas's layer as it was.
    fn bytes(of: (u32, u32), k: u32, dual: bool) -> u64 {
        let k = k.max(1);
        let small = (of.0.div_ceil(k), of.1.div_ceil(k));
        let pixels = u64::from(small.0) * u64::from(small.1);
        // (a layer and the composite in 8 bits a channel, the stroke and a second in half floats)
        let made = pixels * (4 + 4 + 8 + if dual { 8 } else { 0 }) + (12 << 20);
        let worked_in = (pixels * 16).min(64 << 20) + (48 << 20);
        made + worked_in + ProvisionalRoom::bytes(of, small)
    }
}

/// The `k` a moving shape's stroke is shown at on a canvas `of` pixels (`dual`: with a second):
/// the one `wanted`, or the first coarser one (to [`MOST_K`]) whose smaller canvas leaves the system
/// its memory (`short` of the bytes it takes, see [`ShapeAside::bytes`]: whether that would leave it
/// short), or the one `kept` (one made for the canvas, which takes nothing more); none if none does.
fn k_within(wanted: u32, of: (u32, u32), dual: bool, kept: Option<u32>, short: impl Fn(u64) -> bool) -> Option<u32> {
    let wanted = wanted.max(1);
    let kept = kept.filter(|&k| k >= wanted);
    (wanted..=kept.unwrap_or(MOST_K.max(wanted))).find(|&k| Some(k) == kept || !short(ShapeAside::bytes(of, k, dual)))
}

/// What a canvas aside is wanted for, ahead of a heavy shape's drag (see [`State::aside_wanted`]).
struct AsideWanted {
    gpu: Gpu,
    of: (u32, u32),
    /// The k it is made at, and the k the zoom wants (see [`State::shape_k`]).
    k: u32,
    wanted: u32,
    dual: bool,
    /// Whether the smaller canvas is wanted (warmed with this), and the textures the canvas shows
    /// it by.
    aside: Option<Option<Warm>>,
    room: bool,
}

/// Lays `warm` on `canvas` (made for a canvas `k` times its size, its layer `layer`) and takes it
/// off again (see [`Warm`]).
fn warm_up(canvas: &mut Canvas, doc: &mut Document, layer: LayerId, gpu: &Gpu, k: u32, warm: &Warm) {
    let mut style = StrokeStyle { full_grain: None, full_shape: None, ..warm.style };
    if let Some(brush) = warm.brush.as_ref() {
        canvas.use_sources(gpu, &mut style, brush);
    }
    let second = warm.second.map(|mut s| {
        s.style.full_grain = None;
        s.style.full_shape = None;
        if let Some(brush) = warm.second_brush.as_ref() {
            canvas.use_sources(gpu, &mut s.style, brush);
        }
        s
    });
    match second {
        Some(second) => canvas.begin_dual_stroke(layer, style, second),
        None => canvas.begin_stroke(layer, style),
    }
    let k = k.max(1) as usize;
    let first = thinned(&warm.first, k);
    let second_stamps = warm.second_stamps.as_deref().filter(|_| second.is_some()).map(|s| thinned(s, k));
    canvas.replace_shape_stamps(&first, second_stamps.as_deref());
    canvas.lay_held();
    canvas.render(gpu, doc, None);
    canvas.cancel_stroke();
    canvas.render(gpu, doc, None);
}

impl State {
    /// How many canvas pixels a pixel of the smaller canvas covers each way: about as many as a
    /// screen pixel shows (none fewer than one, nor more than [`MOST_K`]).
    fn provisional_k(&self) -> u32 {
        let fit = procraft_engine::view::View::fit((self.doc.width(), self.doc.height()), self.window_size).zoom();
        let zoom = self.view.map_or(fit, |v| v.zoom());
        if zoom > 0.0 && zoom.is_finite() { ((1.0 / zoom).round() as u32).clamp(1, MOST_K) } else { 1 }
    }

    /// The k the open shape's stroke (`dual`: with a second) is shown at as it moves: the one its
    /// zoom wants ([`State::provisional_k`]), or a coarser one where the memory free has no room for
    /// a smaller canvas that fine, or none where it has none for the coarsest (see [`k_within`]).
    /// Zoomed in to a canvas pixel a screen pixel, it is a second canvas the canvas's size, which a
    /// tablet short of memory failed to make, its frames and undo with it (#556).
    fn shape_k(&self, dual: bool) -> Option<u32> {
        let of = (self.doc.width(), self.doc.height());
        let kept = self.shape_aside.as_ref().filter(|a| a.of == of).map(|a| a.k);
        k_within(self.provisional_k(), of, dual, kept, crate::device::short_of_memory)
    }

    /// Whether the open shape's stroke is one shown from a smaller canvas as it moves (see
    /// [`State::provisional_wanted`]), moving or not.
    fn shape_heavy(&self) -> bool {
        let Some(edit) = self.shape.as_ref() else { return false };
        let Some(stroke) = edit.stroke.as_ref() else { return false };
        let engine = self.stroke.as_ref().is_none_or(|b| b.is_outside());
        !edit.provisional_refused
            && !engine
            && self.recording.is_none()
            && stroke.style.store == 0
            // (laid in place: shown from the small canvas's layer, which holds no other stroke
            // until it is kept; a dual brush's dry stroke, in its stroke texture there, showed
            // nothing all through the drag)
            && stroke.style.in_place()
    }

    /// Whether the shape's stroke is shown from a smaller canvas now: while it is moved about, of a
    /// brush whose stroke is heavy to lay again and is laid in place (wet paint, paint laid in place
    /// with or without a second), not a brush engine's (it draws its own), nor a plugin layer's,
    /// nor one laid into a layer's store.
    fn provisional_wanted(&self) -> bool {
        self.shape.as_ref().is_some_and(|edit| edit.moving()) && self.shape_heavy()
    }

    /// The most a smaller canvas and the textures it is shown by may take to be made ahead or kept
    /// (see [`ASIDE_MOST`]).
    fn aside_most(&self) -> u64 {
        let budget = self.canvas.as_ref().map_or(0, |c| c.resident_budget());
        if budget > 0 { ASIDE_MOST.min(budget / 4) } else { ASIDE_MOST }
    }

    /// What is to be made ahead of the open shape's drag, if anything: a heavy shape (see
    /// [`State::shape_heavy`]) not yet shown from a smaller canvas, without one kept for the
    /// canvas's size and k, or the textures the canvas would show it by, and small enough to keep.
    fn aside_wanted(&self) -> Option<AsideWanted> {
        if !self.shape_heavy() || self.shape.as_ref().is_some_and(|e| e.provisional.is_some()) {
            return None;
        }
        let canvas = self.canvas.as_ref()?;
        let dual = self.shape.as_ref().and_then(|e| e.stroke.as_ref()).is_some_and(|s| s.second.is_some());
        let (of, wanted) = ((self.doc.width(), self.doc.height()), self.provisional_k());
        let k = self.shape_k(dual)?;
        let small = (of.0.div_ceil(k), of.1.div_ceil(k));
        let aside = !self.shape_aside.as_ref().is_some_and(|a| a.k == k && a.of == of);
        let room = !canvas.has_provisional_room(small);
        if !(aside || room) || ShapeAside::bytes(of, k, dual) > self.aside_most() {
            return None;
        }
        let gpu = self.gpu.clone().filter(|gpu| !gpu.is_lost())?;
        let aside = aside.then(|| self.aside_warm());
        Some(AsideWanted { gpu, of, k, wanted, dual, aside, room })
    }

    /// The open shape's stroke as last laid, to warm a smaller canvas made ahead with (see [`Warm`]).
    fn aside_warm(&self) -> Option<Warm> {
        let edit = self.shape.as_ref()?;
        let (stroke, plots) = (edit.stroke.as_ref()?, edit.plots.as_ref()?);
        Some(Warm {
            style: stroke.style,
            second: stroke.second.as_ref().map(|s| s.stroke),
            brush: self.stroke.as_ref().map(|b| b.brush().clone()),
            second_brush: self.second.as_ref().map(|b| b.brush().clone()),
            first: plots.primary.clone(),
            second_stamps: plots.secondary.clone(),
        })
    }

    /// Keeps `aside` for the next shape's drag, if it is small enough (see [`ASIDE_MOST`]).
    fn keep_aside(&mut self, aside: Box<ShapeAside>) {
        let dual = self.shape.as_ref().and_then(|e| e.stroke.as_ref()).is_some_and(|s| s.second.is_some());
        if ShapeAside::bytes(aside.of, aside.k, dual) <= self.aside_most() {
            self.shape_aside = Some(aside);
        }
    }

    /// This frame's part in showing the shape's stroke from a smaller canvas: begun as it starts
    /// moving, once there is a stroke to lay there (the stroke laid here shown till then), laid there
    /// for where it is now, and once it stops, shown so until the stroke made for where it stopped is
    /// laid here in its place. No frame shows neither: each showed only the handles for a tenth of a
    /// second or more on a tablet, as it began moving and as it stopped. True if the frame shows it
    /// so (or the stroke laid here as it was), false to lay it as itself.
    pub(super) fn provisional_frame(&mut self) -> bool {
        let shown = self.shape.as_ref().is_some_and(|e| e.provisional.is_some());
        if !self.provisional_wanted() {
            return shown && self.finish_provisional_shape();
        }
        let Some((first, second)) = self.provisional_stamps() else {
            // (nothing to lay there yet: what shows stays)
            return true;
        };
        if !shown && !self.begin_provisional_shape() {
            // (laid as itself, where it is now)
            if let Some(edit) = self.shape.as_mut() {
                edit.stale = true;
            }
            return false;
        }
        self.lay_provisional(first, second);
        true
    }

    /// The shape's stamps for where it is now, if they are to be had this frame (and are new): a
    /// stroke made for it elsewhere, or the stamps made before moved along (spaced afresh elsewhere
    /// once the move stretches them far: shown stretched till then, every frame its latest move).
    fn provisional_stamps(&mut self) -> Option<(Vec<Stamp>, Option<Vec<Stamp>>)> {
        let mut stamps = None;
        let waited = self.shape.as_ref().and_then(|e| e.replot.as_ref()).map(|r| r.made.try_recv());
        match waited {
            Some(Ok(made)) => {
                // (made for a move since gone past: its stamps moved along to the latest)
                let latest = self.shape.as_ref().is_some_and(|e| e.moves == made.moves);
                let made = self.adopt_made(made);
                if let Some(edit) = self.shape.as_mut() {
                    edit.replot = None;
                    edit.stale |= !latest;
                }
                stamps = latest.then_some(made);
            }
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                if let Some(edit) = self.shape.as_mut() {
                    (edit.replot, edit.stale) = (None, true);
                }
            }
            Some(Err(std::sync::mpsc::TryRecvError::Empty)) | None => {}
        }
        if self.shape.as_ref().is_some_and(|e| e.stale) {
            let near = self.moved_shape_stamps();
            let moved = near.clone().or_else(|| self.moved_shape_stamps_by(f32::INFINITY));
            if near.is_none() && self.shape.as_ref().is_some_and(|e| e.replot.is_none()) {
                if let Some(made) = self.make_shape_elsewhere() {
                    stamps = Some(self.adopt_made(made));
                }
                self.needs_frame = true;
            }
            if let Some(moved) = moved {
                let replot = self.shape.as_mut().and_then(|e| e.replot.take());
                stamps = Some(moved);
                if let Some(edit) = self.shape.as_mut() {
                    edit.stale = false;
                    // (a stroke still being made for it spaces it afresh once made)
                    edit.replot = replot;
                    edit.laid_moves = edit.moves;
                    edit.moved_plots = true;
                }
            } else {
                self.needs_frame = true;
            }
        }
        stamps
    }

    /// The shape stopped moving while shown from a smaller canvas: shown so until the stroke made for
    /// where it stopped is to be had, then that laid here in its place (the picture held as it was
    /// until it is laid, as a stroke laid again is). True: the frame is done with the shape.
    fn finish_provisional_shape(&mut self) -> bool {
        let waited = self.shape.as_ref().and_then(|e| e.replot.as_ref()).map(|r| r.made.try_recv());
        let made = match waited {
            Some(Ok(made)) if self.shape.as_ref().is_some_and(|e| e.moves == made.moves) => Some(made),
            Some(Err(std::sync::mpsc::TryRecvError::Empty)) => {
                self.needs_frame = true;
                return true;
            }
            // (none being made, or made for a move gone past: made afresh)
            _ => {
                if let Some(edit) = self.shape.as_mut() {
                    edit.replot = None;
                }
                self.make_shape_elsewhere()
            }
        };
        let Some(made) = made else {
            self.needs_frame = true;
            return true;
        };
        self.end_provisional_shape();
        if let Some(edit) = self.shape.as_mut() {
            (edit.stale, edit.replot) = (false, None);
        }
        self.lay_made(made);
        true
    }

    /// The shape's stroke can't be shown from a smaller canvas: it is laid as itself while it moves.
    fn refuse_provisional(&mut self) {
        log::warn!("a moving shape's stroke couldn't be shown from a smaller canvas");
        if let Some(edit) = self.shape.as_mut() {
            edit.provisional_refused = true;
        }
    }

    /// Takes the stroke `made` for the shape as its own without laying it: kept to move along, its
    /// builders the stroke's. Its stamps.
    fn adopt_made(&mut self, made: Made) -> (Vec<Stamp>, Option<Vec<Stamp>>) {
        let Made { first: (builder, stamps), second, moves, shape, scale } = made;
        let (second, second_stamps) = match second {
            Some((builder, stamps)) => (Some(builder), Some(stamps)),
            None => (None, None),
        };
        if let Some(edit) = self.shape.as_mut() {
            edit.laid_moves = moves;
            edit.moved_plots = false;
            edit.plots = Some(ShapePlots { shape, scale, primary: stamps.clone(), secondary: second_stamps.clone() });
        }
        self.stroke = Some(Box::new(builder));
        self.second = second.map(Box::new);
        (stamps, second_stamps)
    }

    /// Begins showing the shape's stroke from a smaller canvas, if it isn't yet: the canvas kept or
    /// made ahead for it taken (made here if there is none), the stroke's images taken there, the
    /// canvas's own stroke let go of. False if it can't be.
    fn begin_provisional_shape(&mut self) -> bool {
        if self.shape.as_ref().is_some_and(|e| e.provisional.is_some()) {
            return true;
        }
        let Some(gpu) = self.gpu.clone() else { return false };
        let Some(stroke) = self.shape.as_ref().and_then(|e| e.stroke.as_ref()) else { return false };
        let (layer, style, second) = (stroke.layer, stroke.style, stroke.second.as_ref().map(|s| s.stroke));
        let (of, wanted) = ((self.doc.width(), self.doc.height()), self.provisional_k());
        let Some(k) = self.shape_k(second.is_some()) else {
            log::warn!(
                "the memory free has no room for a moving shape's smaller canvas ({} MB at the coarsest)",
                ShapeAside::bytes(of, MOST_K.max(wanted), second.is_some()) >> 20
            );
            self.refuse_provisional();
            return false;
        };
        if k != wanted {
            log::info!(
                "a moving shape's stroke shown at a {k}th of the canvas, not a {wanted}th: the memory free has no room for \
                 that ({} MB)",
                ShapeAside::bytes(of, wanted, second.is_some()) >> 20
            );
        }
        let mut aside = match self.shape_aside.take() {
            Some(aside) if aside.k == k && aside.of == of => aside,
            _ => match ShapeAside::make(&gpu, of, k, second.is_some(), false, None) {
                Some(aside) => Box::new(aside),
                None => {
                    self.refuse_provisional();
                    return false;
                }
            },
        };
        // (the stroke laid there last taken off it first)
        if std::mem::take(&mut aside.let_go) {
            let ShapeAside { canvas, doc, .. } = &mut *aside;
            canvas.render(&gpu, doc, None);
        }
        // the stroke's shapes and grains as the smaller canvas holds them (a brush file's own at
        // their own size aren't there: its built-in ones)
        let mut small_style = StrokeStyle { full_grain: None, full_shape: None, ..style };
        if let Some(builder) = self.stroke.as_ref() {
            aside.canvas.use_sources(&gpu, &mut small_style, builder.brush());
        }
        let small_second = second.map(|mut s| {
            s.style.full_grain = None;
            s.style.full_shape = None;
            if let Some(builder) = self.second.as_ref() {
                aside.canvas.use_sources(&gpu, &mut s.style, builder.brush());
            }
            s
        });
        let Some(main) = self.canvas.as_mut() else { return false };
        let across = main.told_brush_across();
        main.set_prediction(&[]);
        main.set_tip(&[]);
        main.cancel_stroke();
        let small_layer = aside.layer;
        if !main.begin_provisional(&gpu, layer, (&mut aside.canvas, small_layer), k) {
            begin_again(main, (layer, style, second, across));
            self.refuse_provisional();
            return false;
        }
        if let Some(across) = across {
            aside.canvas.brush_across(across / k as f32);
        }
        if let Some(edit) = self.shape.as_mut() {
            edit.provisional = Some(Box::new(ShapeProvisional {
                aside,
                style: small_style,
                second: small_second,
                begun: false,
                main: (layer, style, second, across),
            }));
        }
        true
    }

    /// Lays the shape's stroke, its stamps `first` and its second's `second`, whole on the smaller
    /// canvas and shows it from there.
    fn lay_provisional(&mut self, first: Vec<Stamp>, second: Option<Vec<Stamp>>) {
        let Some(gpu) = self.gpu.clone() else { return };
        // with a symmetry guide on, its copies too, as the stroke had them and as it is kept
        let guide = self.doc.stroke_guide();
        let first = crate::guide::mirrored(&guide, &first).into_owned();
        let second = second.map(|second| crate::guide::mirrored(&guide, &second).into_owned());
        let Some(mut p) = self.shape.as_mut().and_then(|e| e.provisional.take()) else { return };
        let ShapeAside { canvas, doc, layer, .. } = &mut *p.aside;
        if !p.begun {
            match p.second {
                Some(s) => canvas.begin_dual_stroke(*layer, p.style, s),
                None => canvas.begin_stroke(*layer, p.style),
            }
            p.begun = true;
        }
        // a k-th of the stamps, each as strong as the k it stands for: laid k times smaller, they
        // stand as close in its pixels as the stroke's in the canvas's (all of them, a whole
        // shape's thousands, took a tablet as long as laying it again whole here)
        let k = self.doc.width().div_ceil(doc.width()).max(1) as usize;
        let (thin_first, thin_second) = (thinned(&first, k), second.as_deref().map(|s| thinned(s, k)));
        canvas.replace_shape_stamps(&thin_first, thin_second.as_deref());
        canvas.lay_held();
        canvas.render(&gpu, doc, None);
        // what it may have changed, a pixel past its stamps' reach, and the smaller canvas's pixel
        let reach = |s: &Stamp| {
            let r = s.radius * s.roundness.max(1.0) * std::f32::consts::SQRT_2 + 2.0;
            IRect::around(s.center, r)
        };
        let k = k as i32;
        let r = first.iter().chain(second.iter().flatten()).fold(IRect::EMPTY, |r, s| r.union(reach(s)));
        let r = if r.is_empty() { r } else { IRect::new(r.x0 - k, r.y0 - k, r.x1 + k, r.y1 + k) };
        if let Some(main) = self.canvas.as_mut() {
            main.show_provisional((&*canvas, *layer), r);
        }
        if let Some(edit) = self.shape.as_mut() {
            edit.provisional = Some(p);
        }
    }

    /// Ends showing the shape's stroke from a smaller canvas, if it is: the layer put back as it was
    /// and the canvas's stroke begun again, its stroke to be laid in it; the smaller canvas kept for
    /// the next shape's drag, its stroke let go of (taken off it as it is next used). Whether it was
    /// shown.
    pub(super) fn end_provisional_shape(&mut self) -> bool {
        let Some(p) = self.shape.as_mut().and_then(|e| e.provisional.take()) else { return false };
        if let Some(main) = self.canvas.as_mut() {
            main.end_provisional();
            begin_again(main, p.main);
        }
        let mut aside = p.aside;
        if p.begun {
            aside.canvas.cancel_stroke();
            aside.let_go = true;
        }
        self.keep_aside(aside);
        self.needs_frame = true;
        true
    }
}

impl Shared {
    /// Makes ahead what a heavy shape's drag will be shown by, the canvas let go (see the module): a
    /// smaller canvas and the textures the canvas shows its stroke by, wanted once a heavy shape
    /// has snapped or is open to be edited and none is kept for the canvas's size and k. The render
    /// thread does it once the frame showing the shape is shown, before the next: the finger that
    /// drew it barely moves before its drag begins. True if anything was made.
    pub(crate) fn ready_aside(&self) -> bool {
        let Some(wanted) = self.lock().aside_wanted() else { return false };
        let AsideWanted { gpu, of, k, wanted, dual, aside, room } = wanted;
        let small = (of.0.div_ceil(k.max(1)), of.1.div_ceil(k.max(1)));
        let made = aside.as_ref().and_then(|warm| ShapeAside::make(&gpu, of, k, dual, true, warm.as_ref()));
        let room = room.then(|| ProvisionalRoom::new(&gpu, of, small));
        let mut guard = self.lock();
        let st = &mut *guard;
        // (one that couldn't be made isn't tried again after each frame: the drag shows the shape
        // laid as itself)
        if aside.is_some() && made.is_none() {
            st.refuse_provisional();
        }
        // (still for the canvas as it is now: else let go of, the canvas let go first)
        let fits = (st.doc.width(), st.doc.height()) == of && st.provisional_k() == wanted;
        let mut spare: (Option<ShapeAside>, Option<ProvisionalRoom>) = (None, None);
        match (fits, st.canvas.as_mut()) {
            (true, Some(canvas)) => {
                if let Some(room) = room {
                    canvas.give_provisional_room(room);
                }
                match made {
                    Some(made) if st.shape_aside.is_none() => st.shape_aside = Some(Box::new(made)),
                    made => spare.0 = made,
                }
            }
            _ => spare = (made, room),
        }
        drop(guard);
        drop(spare);
        true
    }
}

#[cfg(test)]
impl State {
    /// The moving shape's smaller canvas, if it is shown from one: how many canvas pixels a pixel
    /// of it covers each way, and its size.
    pub(crate) fn provisional_shown(&self) -> Option<(u32, (u32, u32))> {
        let p = self.shape.as_ref()?.provisional.as_ref()?;
        Some((p.aside.k, (p.aside.doc.width(), p.aside.doc.height())))
    }

    /// See [`State::provisional_k`].
    pub(crate) fn provisional_k_wanted(&self) -> u32 {
        self.provisional_k()
    }

    /// What a smaller canvas for a heavy shape with a second on a `width` × `height` canvas at `k`
    /// is reckoned to take (see [`ShapeAside::bytes`]).
    pub(crate) fn provisional_bytes_reckoned(width: u32, height: u32, k: u32) -> u64 {
        ShapeAside::bytes((width, height), k, true)
    }
}

/// Every `k`th of `stamps` (and the last), each as strong as the `k` laid over each other it stands for.
fn thinned(stamps: &[Stamp], k: usize) -> Vec<Stamp> {
    if k <= 1 {
        return stamps.to_vec();
    }
    let last = stamps.len().saturating_sub(1);
    stamps
        .iter()
        .enumerate()
        .filter(|&(i, _)| i % k == 0 || i == last)
        .map(|(_, s)| Stamp { alpha: 1.0 - (1.0 - s.alpha.clamp(0.0, 1.0)).powi(k as i32), ..*s })
        .collect()
}

/// `main`'s stroke begun again as it was begun: on its layer, in its style, with its second, as wide.
fn begin_again(
    main: &mut Canvas,
    (layer, style, second, across): (LayerId, StrokeStyle, Option<SecondStroke>, Option<f32>),
) {
    match second {
        Some(second) => main.begin_dual_stroke(layer, style, second),
        None => main.begin_stroke(layer, style),
    }
    if let Some(across) = across {
        main.brush_across(across);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #556: zoomed in to a canvas pixel a screen pixel or more, a moving shape's smaller canvas is
    /// a second canvas the canvas's size: 4096 square, 508 MB with its layer as it was and what a
    /// wet stroke works in there. Where the memory free (past what is left to the system) has no
    /// room for it, it is shown from a coarser one that fits (or the one kept for the canvas, which
    /// takes nothing more), and laid as itself where none does, never made to fail. Must fail with
    /// the canvas made at the k wanted whatever the memory free.
    #[test]
    fn a_moving_shape_s_smaller_canvas_keeps_to_the_memory_free() {
        let mb = |bytes: u64| bytes >> 20;
        // as the tablet's memory check has it: no room for `free` MB less what is left to the system
        let room = |free_mb: u64| move |bytes: u64| crate::device::LEFT_FREE + bytes > free_mb << 20;
        let big = (4096, 4096);
        let tablet = (2048, 2732);
        assert_eq!(mb(ShapeAside::bytes(big, 1, false)), 508);
        assert_eq!(mb(ShapeAside::bytes(big, 2, false)), 268);
        assert_eq!(mb(ShapeAside::bytes(tablet, 1, true)), 294);
        // plenty free: as wanted
        assert_eq!(k_within(1, big, false, None, room(8 << 10)), Some(1));
        assert_eq!(k_within(3, big, false, None, room(8 << 10)), Some(3));
        // 900 MB free (388 MB past what is left): a 4096 canvas shown at half, a tablet's whole
        assert_eq!(k_within(1, big, false, None, room(900)), Some(2));
        assert_eq!(k_within(1, tablet, true, None, room(900)), Some(1));
        // 700 MB free: a quarter, a half
        assert_eq!(k_within(1, big, false, None, room(700)), Some(4));
        assert_eq!(k_within(1, tablet, true, None, room(700)), Some(2));
        // one kept for the canvas takes nothing more: it, unless a finer one fits too
        assert_eq!(k_within(1, big, false, Some(3), room(700)), Some(3));
        assert_eq!(k_within(1, big, false, Some(2), room(560)), Some(2));
        assert_eq!(k_within(2, big, false, Some(1), room(8 << 10)), Some(2), "never finer than wanted");
        // never finer than wanted, and none where even the coarsest has no room
        assert_eq!(k_within(4, tablet, true, None, room(8 << 10)), Some(4));
        assert_eq!(k_within(1, big, false, None, room(560)), None, "not even the coarsest");
        assert_eq!(k_within(MOST_K, big, false, None, room(600)), None);
    }
}
