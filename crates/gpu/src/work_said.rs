//! What a canvas's renders were counted to lay for a stroke, for its line in the log: the stamps
//! drawn and the pixels of their quads, the pixels paint laid in place and smudges were worked out
//! over and their dispatches, the pixels through the rule, composited and drawn to the screen, the
//! passes and submissions, how long the processor took recording and sending them, and how long
//! after a frame's work was sent the GPU was seen done with it.
//!
//! All of it is counted as the work is recorded or looked at anyway: nothing is read back, nothing
//! allocated, and it needs no timestamps of the GPU's, so a device that writes none (OpenGL ES)
//! tells as much. With the passes' own times where there are any (see `pass_times.rs`), a log says
//! what a frame is made of on its GPU: the lightest frame's while is the frame's own, and the rest
//! goes with the pixels counted.

use std::cell::Cell;
use std::time::Instant;

/// What was counted since last taken: see the module's notes and [`crate::Canvas::take_stroke_work`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WorkSaid {
    /// The renders that showed the canvas, the submissions sent and the render passes begun.
    pub frames: u64,
    pub submissions: u64,
    pub passes: u64,
    /// The stamps drawn in the stamp pass (a stroke's tips among them) and the pixels of their
    /// quads on the canvas.
    pub stamps: u64,
    pub stamp_pixels: u64,
    /// The pixels paint laid in place and smudges were dispatched over, and the dispatches (those
    /// of stamps laid by their rule among them).
    pub in_place_pixels: u64,
    pub dispatches: u64,
    /// The pixels the rule's passes went through and the stamps listed over them (see the
    /// canvas's `rule_passed`), the pixels composited, and the pixels of the windows drawn.
    pub rule_pixels: u64,
    pub rule_listed: u64,
    pub composited: u64,
    pub screen_pixels: u64,
    /// The processor's time recording the renders and sending them, microseconds.
    pub recorded_us: u64,
    pub sent_us: u64,
    /// The frames whose work the GPU was seen done with, and how long after each was sent that
    /// was: all told, the least and the most, microseconds. Seen at the next look at the GPU, so no
    /// sooner than it was done.
    pub seen: u64,
    pub seen_us: u64,
    pub seen_least_us: u64,
    pub seen_most_us: u64,
}

impl WorkSaid {
    /// The line the log says it in (a frame, where frames were shown).
    pub fn said(&self) -> String {
        let per = self.frames.max(1) as f64;
        let each = if self.frames > 0 { "a frame" } else { "in all" };
        let px = |v: u64| match v as f64 / per {
            p if p >= 1e5 => format!("{:.1}M", p / 1e6),
            p if p >= 1e3 => format!("{:.0}k", p / 1e3),
            p => format!("{p:.0}"),
        };
        let n = |v: u64| match v as f64 / per {
            p if p >= 10.0 => format!("{p:.0}"),
            p => format!("{p:.1}"),
        };
        let ms = |us: f64| if us >= 10_000.0 { format!("{:.0}", us / 1e3) } else { format!("{:.1}", us / 1e3) };
        let mut line = format!("counted {each}: {} stamps over {} px", n(self.stamps), px(self.stamp_pixels));
        if self.in_place_pixels > 0 || self.dispatches > 0 {
            line.push_str(&format!(
                ", {} px laid in place in {} dispatches",
                px(self.in_place_pixels),
                n(self.dispatches)
            ));
        }
        if self.rule_pixels > 0 {
            line.push_str(&format!(
                ", {} px through the rule with {} listed",
                px(self.rule_pixels),
                px(self.rule_listed)
            ));
        }
        line.push_str(&format!(
            ", {} px composited, {} px of the screen, {} passes in {} submissions; recorded in {} ms, sent in {}",
            px(self.composited),
            px(self.screen_pixels),
            n(self.passes),
            n(self.submissions),
            ms(self.recorded_us as f64 / per),
            ms(self.sent_us as f64 / per)
        ));
        if self.seen > 0 {
            line.push_str(&format!(
                "; the GPU seen done {} ms after a frame was sent ({} at the least, {} at most, {} of {} frames)",
                ms(self.seen_us as f64 / self.seen as f64),
                ms(self.seen_least_us as f64),
                ms(self.seen_most_us as f64),
                self.seen,
                self.frames
            ));
        }
        line
    }
}

thread_local! {
    /// The render passes begun on this thread (see [`pass_begun`]).
    // (already const: clippy 1.99 asks for it again when built for Android)
    #[allow(clippy::missing_const_for_thread_local)]
    static PASSES: Cell<u64> = const { Cell::new(0) };
}

/// A render pass was begun on this thread: counted for the render that records it (see
/// [`passes_begun`]).
pub(crate) fn pass_begun() {
    PASSES.with(|n| n.set(n.get().wrapping_add(1)));
}

/// The render passes begun on this thread so far.
pub(crate) fn passes_begun() -> u64 {
    PASSES.with(Cell::get)
}

/// The frames whose work is watched at once for when the GPU is seen done with them: one being
/// drawn while the GPU is at the last, and room to spare.
const WATCHED: usize = 4;

/// A canvas's count (see the module's notes): what was counted since last taken, what its
/// running totals stood at then, and the frames sent whose end hasn't been seen yet.
#[derive(Debug, Default)]
pub(crate) struct Counting {
    pub(crate) said: WorkSaid,
    /// The canvas's dispatches, pixels through the rule, stamps listed and pixels composited as
    /// last taken.
    since: [u64; 4],
    watched: [Option<(crate::Sent, Instant)>; WATCHED],
}

impl Counting {
    /// A frame's work was sent at `at` (`sent`): watched until the GPU is seen done with it. With
    /// no room left, the oldest goes unseen.
    pub(crate) fn frame_sent(&mut self, sent: crate::Sent, at: Instant) {
        let free = self.watched.iter().position(Option::is_none);
        let oldest = || {
            let ages = self.watched.iter().enumerate();
            ages.min_by_key(|(_, w)| w.as_ref().map(|(_, at)| *at)).map_or(0, |(i, _)| i)
        };
        let at_slot = free.unwrap_or_else(oldest);
        if let Some(slot) = self.watched.get_mut(at_slot) {
            *slot = Some((sent, at));
        }
    }

    /// Takes in the watched frames the GPU has been seen done with (looked at by whoever polls the
    /// device: nothing is polled here).
    pub(crate) fn look(&mut self) {
        for slot in &mut self.watched {
            let Some((sent, at)) = slot.as_ref() else { continue };
            let Some(done) = sent.seen_done() else { continue };
            let us = done.saturating_duration_since(*at).as_micros().min(u128::from(u64::MAX)) as u64;
            let said = &mut self.said;
            said.seen_least_us = if said.seen == 0 { us } else { said.seen_least_us.min(us) };
            said.seen_most_us = said.seen_most_us.max(us);
            said.seen_us = said.seen_us.saturating_add(us);
            said.seen += 1;
            *slot = None;
        }
    }

    /// What was counted since last taken, the canvas's running totals now at `totals` (its
    /// dispatches, pixels through the rule, stamps listed and pixels composited); counted anew
    /// from here.
    pub(crate) fn take(&mut self, totals: [u64; 4]) -> WorkSaid {
        self.look();
        let mut said = std::mem::take(&mut self.said);
        let [dispatches, rule_pixels, rule_listed, composited] = std::array::from_fn(|i| {
            totals.get(i).copied().unwrap_or(0).saturating_sub(self.since.get(i).copied().unwrap_or(0))
        });
        (said.dispatches, said.rule_pixels, said.rule_listed, said.composited) =
            (dispatches, rule_pixels, rule_listed, composited);
        self.since = totals;
        said
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The line says each count a frame, the kinds of work that weren't done left out, and the
    /// GPU's while as it was seen; with no frame shown, in all.
    #[test]
    fn the_line_says_each_count_a_frame() {
        let said = WorkSaid {
            frames: 10,
            submissions: 20,
            passes: 45,
            stamps: 1280,
            stamp_pixels: 27_000_000,
            composited: 2_600_000,
            screen_pixels: 25_272_000,
            recorded_us: 19_000,
            sent_us: 3_000,
            seen: 9,
            seen_us: 720_000,
            seen_least_us: 6_200,
            seen_most_us: 131_000,
            ..WorkSaid::default()
        };
        assert_eq!(
            said.said(),
            "counted a frame: 128 stamps over 2.7M px, 0.3M px composited, 2.5M px of the screen, 4.5 passes in 2.0 \
             submissions; recorded in 1.9 ms, sent in 0.3; the GPU seen done 80 ms after a frame was sent (6.2 at the \
             least, 131 at most, 9 of 10 frames)"
        );
        let wet =
            WorkSaid { in_place_pixels: 640_000, dispatches: 180, rule_pixels: 30_000, rule_listed: 2_000_000, ..said };
        assert!(
            wet.said().contains(", 64k px laid in place in 18 dispatches, 3k px through the rule with 0.2M listed,")
        );
        assert_eq!(
            WorkSaid::default().said(),
            "counted in all: 0.0 stamps over 0 px, 0 px composited, 0 px of the screen, 0.0 passes in 0.0 submissions; \
             recorded in 0.0 ms, sent in 0.0"
        );
    }

    /// A count taken gives what came since the last, and begins anew.
    #[test]
    fn a_count_taken_begins_anew() {
        let mut counting = Counting::default();
        counting.said.stamps = 7;
        let first = counting.take([10, 200, 3000, 40_000]);
        assert_eq!((first.stamps, first.dispatches, first.rule_pixels, first.composited), (7, 10, 200, 40_000));
        let second = counting.take([14, 200, 3500, 40_000]);
        assert_eq!((second.stamps, second.dispatches, second.rule_listed, second.composited), (0, 4, 500, 0));
    }
}
