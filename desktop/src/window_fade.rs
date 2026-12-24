//! The windows a plugin shows or hides coming and going as the app's own do: fading in where they are,
//! and out as they last were, though what drew them is gone by then.

use egui::emath::TSTransform;
use egui::epaint::{ClippedShape, shape_transform::adjust_colors};
use egui::layers::ShapeIdx;
use egui::{Context, LayerId};
use std::time::{Duration, Instant};

/// How long one takes, as the reference window does.
pub const FADE: Duration = Duration::from_millis(280);

/// A frost's numbers in what a frame hands the canvas: its edges, its corner and how much of it shows.
const FROST: usize = 6;

/// A window as it was last drawn.
struct Kept {
    layer: LayerId,
    /// How its layer shows (for one drawn at another size).
    shown: TSTransform,
    shapes: Vec<ClippedShape>,
    frost: Vec<f32>,
    /// Since when it fades in, or out.
    came: Option<Instant>,
    left: Option<Instant>,
    drawn: bool,
}

/// The windows followed, each by its layer.
#[derive(Default)]
pub struct WindowFades {
    windows: Vec<Kept>,
    generation: Option<u64>,
}

/// How much shows of what fades since `since`: 0 to 1, eased.
fn along(since: Instant, now: Instant) -> f32 {
    let t = now.saturating_duration_since(since).as_secs_f32() / FADE.as_secs_f32();
    crate::transform::ease_in_out(t.min(1.0))
}

fn faded(frost: &[f32], alpha: f32) -> impl Iterator<Item = f32> + '_ {
    frost.iter().enumerate().map(move |(i, v)| if i % FROST == FROST - 1 { v * alpha } else { *v })
}

impl WindowFades {
    /// Whether the plugins changed since this was last asked: a window that comes or goes with that fades,
    /// one torn off or closed does it at once.
    pub fn switched(&mut self, generation: u64) -> bool {
        let was = self.generation.replace(generation);
        was.is_some_and(|was| was != generation)
    }

    /// The window on `layer` was just drawn, its frost `backdrops` from `from` on: kept, and fading in if it
    /// is new and `smoothly`.
    pub fn drew(
        &mut self,
        ctx: &Context,
        layer: LayerId,
        backdrops: &mut Vec<f32>,
        from: usize,
        smoothly: bool,
        now: Instant,
    ) {
        let shapes: Vec<ClippedShape> =
            ctx.graphics(|g| g.get(layer).map(|list| list.all_entries().cloned().collect()).unwrap_or_default());
        let frost = backdrops.get(from..).unwrap_or_default().to_vec();
        let shown = ctx.layer_transform_to_global(layer).unwrap_or(TSTransform::IDENTITY);
        let before = self.windows.iter().position(|w| w.layer == layer).map(|at| self.windows.swap_remove(at));
        let came = match &before {
            // (one on its way out that comes back is there at once: it was still showing)
            Some(w) if w.left.is_some() => None,
            Some(w) => w.came,
            None => smoothly.then_some(now),
        };
        let came = came.filter(|since| now.saturating_duration_since(*since) < FADE);
        if let Some(since) = came {
            let alpha = along(since, now);
            ctx.graphics_mut(|g| {
                let list = g.entry(layer);
                for i in 0..list.next_idx().0 {
                    list.mutate_shape(ShapeIdx(i), |s| {
                        adjust_colors(&mut s.shape, move |c| *c = c.gamma_multiply(alpha))
                    });
                }
            });
            backdrops.truncate(from);
            backdrops.extend(faded(&frost, alpha));
            ctx.request_repaint();
        }
        self.windows.push(Kept { layer, shown, shapes, frost, came, left: None, drawn: true });
    }

    /// Every window of the frame is drawn: those that went `smoothly` are drawn as they last were,
    /// fading out, on a layer nothing else drew on.
    pub fn end(&mut self, ctx: &Context, backdrops: &mut Vec<f32>, smoothly: bool, now: Instant) {
        self.windows.retain_mut(|w| {
            if std::mem::take(&mut w.drawn) {
                return true;
            }
            if w.left.is_none() && smoothly {
                w.left = Some(now);
            }
            let taken = ctx.graphics(|g| g.get(w.layer).is_some_and(|list| !list.is_empty()));
            let Some(since) = w.left.filter(|since| !taken && now.saturating_duration_since(*since) < FADE) else {
                return false;
            };
            let alpha = 1.0 - along(since, now);
            ctx.set_transform_layer(w.layer, w.shown);
            ctx.graphics_mut(|g| {
                let list = g.entry(w.layer);
                for s in &w.shapes {
                    let mut shape = s.shape.clone();
                    adjust_colors(&mut shape, move |c| *c = c.gamma_multiply(alpha));
                    list.add(s.clip_rect, shape);
                }
            });
            backdrops.extend(faded(&w.frost, alpha));
            ctx.request_repaint();
            true
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, Id, Order, Rect, Shape, pos2};

    fn layer() -> LayerId {
        LayerId::new(Order::Middle, Id::unique("a plugin's window"))
    }

    /// A frame with the window drawn (`shows`) or not: how opaque what is on its layer is, if anything is, and
    /// its frost.
    fn frame(
        ctx: &Context,
        fades: &mut WindowFades,
        shows: bool,
        generation: u64,
        now: Instant,
    ) -> (Option<u8>, Vec<f32>) {
        let mut seen = None;
        let mut frost = Vec::new();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let (ctx, mut backdrops) = (ui.ctx().clone(), vec![9.0; 6]);
            let smoothly = fades.switched(generation);
            if shows {
                let at = Rect::from_min_max(pos2(10.0, 10.0), pos2(60.0, 60.0));
                ctx.layer_painter(layer()).add(Shape::rect_filled(at, 0.0, Color32::WHITE));
                backdrops.extend([10.0, 10.0, 60.0, 60.0, 0.0, 1.0]);
                fades.drew(&ctx, layer(), &mut backdrops, 6, smoothly, now);
            }
            fades.end(&ctx, &mut backdrops, smoothly, now);
            assert_eq!(backdrops.get(..6), Some([9.0; 6].as_slice()), "the others' frost is left as it is");
            frost = backdrops.split_off(6);
            seen = ctx.graphics(|g| {
                g.get(layer()).and_then(|l| {
                    l.all_entries().find_map(|s| if let Shape::Rect(r) = &s.shape { Some(r.fill.a()) } else { None })
                })
            });
        });
        output.textures_delta.clear();
        (seen, frost)
    }

    #[test]
    fn a_window_a_plugin_shows_or_hides_fades_where_it_is() {
        let (ctx, mut fades, start) = (Context::default(), WindowFades::default(), Instant::now());
        let at = |ms: u64| start + Duration::from_millis(ms);
        assert_eq!(frame(&ctx, &mut fades, false, 1, at(0)), (None, Vec::new()));
        // the plugin turned on: from nothing, more each frame, then all of it
        let first = frame(&ctx, &mut fades, true, 2, at(10)).0.unwrap();
        let (half, frost) = frame(&ctx, &mut fades, true, 2, at(150));
        let half = half.unwrap();
        assert!(first < 20 && half > 60 && half < 200, "{first} {half}");
        assert!(frost[5] > 0.2 && frost[5] < 0.8 && frost[2] == 60.0, "{frost:?}");
        assert_eq!(frame(&ctx, &mut fades, true, 2, at(400)).0, Some(255));
        // turned off: what drew it is gone, and it goes as it was
        assert!(frame(&ctx, &mut fades, false, 3, at(410)).0.unwrap() > 235);
        let gone = frame(&ctx, &mut fades, false, 3, at(550)).0.unwrap();
        assert!(gone > 60 && gone < 200, "{gone}");
        assert_eq!(frame(&ctx, &mut fades, false, 3, at(800)), (None, Vec::new()));
    }

    #[test]
    fn a_window_torn_off_or_closed_is_there_or_gone_at_once() {
        let (ctx, mut fades, now) = (Context::default(), WindowFades::default(), Instant::now());
        frame(&ctx, &mut fades, false, 1, now);
        assert_eq!(frame(&ctx, &mut fades, true, 1, now).0, Some(255));
        assert_eq!(frame(&ctx, &mut fades, false, 1, now), (None, Vec::new()));
    }
}
