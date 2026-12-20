//! What a canvas's renders are counted to lay, for a stroke's line in the log (see
//! `work_said.rs`): each count taken where the work is recorded anyway.

use std::sync::atomic::Ordering;
use std::time::Instant;

use super::{Canvas, StampInstance, StrokeStyle, instance_reach};
use crate::work_said::Counting;

/// The share of its picture's square a round tip's disc is across, and how far a stamp's quad
/// reaches past its shape (blend.wgsl's `ROUND_SHARE` and `ROUND_QUAD_REACH`).
const ROUND_SHARE: f64 = 0.797;
const ROUND_QUAD_REACH: f64 = std::f64::consts::FRAC_1_SQRT_2;

impl Counting {
    /// A render showed the canvas in a window `size` pixels.
    pub(super) fn frame_shown(&mut self, size: (u32, u32)) {
        self.said.frames = self.said.frames.saturating_add(1);
        self.said.screen_pixels = self.said.screen_pixels.saturating_add(u64::from(size.0) * u64::from(size.1));
    }

    /// A render begun at `started` was sent from `sending` until now, `passes` render passes begun
    /// in it.
    pub(super) fn render_sent(&mut self, started: Instant, sending: Instant, passes: u64) {
        let us = |from: Instant, to: Instant| {
            to.saturating_duration_since(from).as_micros().min(u128::from(u64::MAX)) as u64
        };
        self.said.recorded_us = self.said.recorded_us.saturating_add(us(started, sending));
        self.said.sent_us = self.said.sent_us.saturating_add(us(sending, Instant::now()));
        self.said.submissions = self.said.submissions.saturating_add(1);
        self.said.passes = self.said.passes.saturating_add(passes);
    }
}

/// The pixels of a stamp's quad as the stamp pass draws it (see `vs_stamp` in stamp.wgsl): its
/// sides and what they reach past them each way, a pixel for a shape (or a round tip read sharp),
/// its picture's square for a round tip.
fn quad_pixels(s: &StampInstance, round: bool) -> f64 {
    let r = f64::from(s.radius).max(if round { 0.25 } else { 0.01 });
    let half = [r, (r * f64::from(s.roundness)).max(1e-3)];
    let apron = |half: f64| if round { (half * (1.0 / ROUND_SHARE - 1.0) + ROUND_QUAD_REACH).max(1.0) } else { 1.0 };
    half.iter().map(|h| 2.0 * (h + apron(*h))).product()
}

impl Canvas {
    /// A stamp pass drew `stamps` in `style`: they and the pixels of their quads on the canvas
    /// (each quad's by the share of its reach there) are counted.
    pub(super) fn count_stamps(&mut self, stamps: &[StampInstance], style: &StrokeStyle) {
        let full = self.full();
        let round = style.shape.is_none() && !style.shape_sharp;
        let mut pixels = 0.0f64;
        for s in stamps {
            let reach = instance_reach(s);
            let whole = f64::from(reach.width()) * f64::from(reach.height());
            let on = reach.intersect(full);
            if whole > 0.0 {
                pixels += quad_pixels(s, round) * f64::from(on.width()) * f64::from(on.height()) / whole;
            }
        }
        let said = &mut self.counting.said;
        said.stamps = said.stamps.saturating_add(stamps.len() as u64);
        said.stamp_pixels = said.stamp_pixels.saturating_add(pixels as u64);
    }

    /// What the renders were counted to lay since this was last asked (see [`crate::WorkSaid`]),
    /// on any device: for a stroke's line in the log, beside its passes' times where the GPU
    /// writes them (see [`Canvas::take_pass_times`]).
    pub fn take_stroke_work(&mut self) -> crate::WorkSaid {
        let totals = [self.dispatched.load(Ordering::Relaxed), self.rule_passed, self.rule_listed, self.composited];
        self.counting.take(totals)
    }
}
