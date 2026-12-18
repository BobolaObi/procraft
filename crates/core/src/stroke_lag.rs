//! A stroke's lag, told in a line of the log as it ends, so that a log someone shares says how
//! far the paint trailed the pen, stroke by stroke: the brush and its size; from each sample's
//! arrival to the frame that showed it shown (median, 95th percentile and the most); the frames
//! drawn meanwhile (how many, the median and the slowest, each from taking its input to its being
//! shown); the most samples waiting at once for a frame to take them, and the samples a frame
//! showed; and the time the stroke's stamps took to make on the processor, against the time its
//! frames waited for the GPU. Then the two ends the app doesn't see itself: from each input event
//! (the pen's or the finger's, as the system timed it) to the app's taking it, and from each
//! frame's being handed over to its showing on the screen, with the whole way from the pen to the
//! screen; where the platform can't tell either, the line says so.
//!
//! Only counts are kept as the input comes, under a lock of the session's own held for a few
//! additions (nothing is logged for a sample: see the test of its cost). A sample's arrival is when
//! the platform handed it to the session, kept with it while it waits for the canvas; a frame
//! shows the samples the stroke took in before it took its input (under the canvas's lock), and
//! is shown once presented (on the tablets) or drawn (where the caller presents). Percentiles are
//! nearest-rank over a stroke's first [`KEPT_MOST`] delays and frames; counts and maxima go on
//! past that. Samples taken in after the stroke's last frame (its lift's) have no frame and are
//! left out.
//!
//! An event's time is the platform's own (Android's `MotionEvent` times, on the uptime clock; the
//! iPad's `UITouch` times, since it started): read against that clock now as the touches take the
//! input (see [`event_clock_ms`]). The desktop times its input as it takes it, so it has no earlier
//! time to tell. A frame shows on the screen at the refresh after the compositor's latch that takes
//! it: where the system tells its refreshes (Android 13 and later), the frame loop works that out
//! from when it was handed over, the GPU's part counted by the latch it was planned for (an
//! estimate, said so); the system's own time of it, where one is told, counts as told.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// The most delays and frame times a stroke keeps for its percentiles (a 240 Hz pen's 4.5
/// minutes).
pub(crate) const KEPT_MOST: usize = 1 << 16;

/// The most arrivals kept waiting for a frame (should frames stop while a stroke goes on).
const WAITING_MOST: usize = 1 << 16;

/// The most event delays kept from before a stroke begins (the touch that begins it lands a few
/// samples before at most; fingers moving about without a stroke count no further).
const BEFORE_MOST: u64 = 256;

/// A stroke whose whole way from the pen to the screen took longer than this at its 95th
/// percentile lagged: the touches' last presses and lifts go in the log after its line (see
/// `touch_ring.rs`).
pub(crate) const LAGGED_MS: f32 = 100.0;

/// An event's delay outside these isn't believed (the platform's times on another clock).
const EVENT_LATE_LEAST: f64 = -2.0;
const EVENT_LATE_MOST: f64 = 60_000.0;

/// Times kept for percentiles: the first [`KEPT_MOST`], with how many and the most of all.
#[derive(Default)]
struct Times {
    kept: Vec<f32>,
    count: u64,
    most: f32,
}

impl Times {
    fn add(&mut self, ms: f32) {
        if self.kept.len() < KEPT_MOST {
            self.kept.push(ms);
        }
        self.count = self.count.saturating_add(1);
        self.most = self.most.max(ms);
    }

    /// The median and the 95th percentile, nearest-rank.
    fn median_and_p95(&self) -> (f32, f32) {
        let mut sorted = self.kept.clone();
        sorted.sort_unstable_by(f32::total_cmp);
        (nearest_rank(&sorted, 0.5), nearest_rank(&sorted, 0.95))
    }

    /// "`median` ms median, `p95` ms p95, `most` ms at most".
    fn said(&self) -> String {
        let (median, p95) = self.median_and_p95();
        format!("{} ms median, {} ms p95, {} ms at most", ms(median), ms(p95), ms(self.most))
    }
}

/// The nearest-rank `p` (0..1) percentile of `sorted`; 0 for none.
pub(crate) fn nearest_rank(sorted: &[f32], p: f32) -> f32 {
    let n = sorted.len();
    if n == 0 {
        return 0.0;
    }
    let rank = ((p * n as f32).ceil() as usize).clamp(1, n);
    sorted.get(rank - 1).copied().unwrap_or(0.0)
}

/// `x` ms for the log: to a tenth under 10, whole from there.
fn ms(x: f32) -> String {
    if x.abs() < 10.0 { format!("{x:.1}") } else { format!("{x:.0}") }
}

fn ms_of(d: Duration) -> f32 {
    d.as_secs_f32() * 1000.0
}

/// How long before `now_ms` an event timed `event_ms` came (both on the event clock), if that is
/// believable (see [`EVENT_LATE_MOST`]); a hair early (the platform's times rounded down) is none.
pub(crate) fn event_late(now_ms: f64, event_ms: f64) -> Option<f32> {
    let late = now_ms - event_ms;
    (late.is_finite() && (EVENT_LATE_LEAST..=EVENT_LATE_MOST).contains(&late)).then(|| late.max(0.0) as f32)
}

#[cfg(test)]
thread_local! {
    /// The event clock as a test sets it on its thread (see [`event_clock_ms`]).
    pub(crate) static TEST_CLOCK: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
}

/// Now on the clock the platform times its input events on (ms), where it can be read: Android's
/// uptime clock (its `MotionEvent`s'), the iPad's time since it started (its `UITouch`es'); none
/// on the desktop, which times its input as it takes it.
pub(crate) fn event_clock_ms() -> Option<f64> {
    #[cfg(test)]
    if let Some(ms) = TEST_CLOCK.with(std::cell::Cell::get) {
        return Some(ms);
    }
    platform_clock_ms()
}

#[cfg(any(target_os = "android", target_os = "ios"))]
fn platform_clock_ms() -> Option<f64> {
    crate::window::event_clock_ms()
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn platform_clock_ms() -> Option<f64> {
    None
}

/// Now, and now on the event clock where it can be read: when samples arrive.
pub(crate) fn now() -> (Instant, Option<f64>) {
    (Instant::now(), event_clock_ms())
}

/// When a frame handed over shows on the screen, and whether the system told it (else it is the
/// frame loop's estimate: see the module's notes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct OnScreen {
    pub(crate) at: Instant,
    pub(crate) told: bool,
}

/// What a stroke's end tells: its line, and whether it lagged (see [`LAGGED_MS`]).
pub(crate) struct Ended {
    pub(crate) line: String,
    pub(crate) lagged: bool,
}

/// The lag of the stroke being drawn (see the module's doc). Nothing is counted between strokes,
/// but the delays of the input events since the last touch landed, which begin the next stroke's.
#[derive(Default)]
pub(crate) struct StrokeLag {
    on: bool,
    /// What it paints with, as [`crate::log_notes::BrushNote`] says it.
    brush: String,
    began: Option<Instant>,
    samples: u64,
    /// When each sample not yet shown arrived, and how long before that its event came (ms; not a
    /// number where it isn't known), oldest first; of them, how many the stroke has taken in, and
    /// how many the frame being drawn shows.
    waiting: VecDeque<(Instant, f32)>,
    taken: usize,
    gathered: usize,
    /// When the frame being drawn took its input, if one is being drawn during the stroke.
    frame_began: Option<Instant>,
    delays: Times,
    frames: Times,
    shown: u64,
    waiting_most: usize,
    stamps: Duration,
    gpu: Duration,
    /// From each input event to the app's taking it, while the stroke was laid (and since the touch
    /// beginning it landed); those since the last touch landed, while no stroke is laid.
    to_app: Times,
    before: Times,
    /// From each frame's being handed over to its showing on the screen; from each sample's event
    /// to the screen showing it; whether any frame's showing was only estimated.
    to_screen: Times,
    pen_to_screen: Times,
    estimated: bool,
}

impl StrokeLag {
    /// A stroke began at `at` (`at_ms` on the event clock, where it is read) with `brush`, its
    /// first samples (timed `times` on the event clock) taken in.
    pub(crate) fn began(
        &mut self,
        brush: String,
        times: impl ExactSizeIterator<Item = f64>,
        at: Instant,
        at_ms: Option<f64>,
    ) {
        let before = std::mem::take(&mut self.before);
        *self = StrokeLag { on: true, brush, began: Some(at), to_app: before, ..StrokeLag::default() };
        let n = times.len();
        self.arrived(times, at, at_ms);
        self.taken(n);
    }

    /// No stroke is watched (one that began draws nothing of its own).
    pub(crate) fn off(&mut self) {
        *self = StrokeLag::default();
    }

    /// Input events timed `times` (on the event clock) reached the app at `now_ms` (on it too):
    /// their delays count for the stroke being laid, or (none being laid) the one the touch that
    /// landed last may begin; `landed`: a touch landed with them, which forgets those before.
    pub(crate) fn received(&mut self, now_ms: f64, times: impl Iterator<Item = f64>, landed: bool) {
        let times = times.filter_map(|t| event_late(now_ms, t));
        if self.on {
            for late in times {
                self.to_app.add(late);
            }
            return;
        }
        if landed {
            self.before = Times::default();
        }
        for late in times {
            if self.before.count >= BEFORE_MOST {
                break;
            }
            self.before.add(late);
        }
    }

    /// Samples for the stroke, timed `times` on the event clock, arrived at `at` (`at_ms` on that
    /// clock, where it is read).
    pub(crate) fn arrived(&mut self, times: impl ExactSizeIterator<Item = f64>, at: Instant, at_ms: Option<f64>) {
        if !self.on {
            return;
        }
        self.samples = self.samples.saturating_add(times.len() as u64);
        let room = WAITING_MOST.saturating_sub(self.waiting.len());
        self.waiting.extend(times.take(room).map(|t| {
            let ago = at_ms.and_then(|now| event_late(now, t)).unwrap_or(f32::NAN);
            (at, ago)
        }));
    }

    /// The stroke took in its next `n` samples.
    pub(crate) fn taken(&mut self, n: usize) {
        if self.on {
            self.taken = self.taken.saturating_add(n).min(self.waiting.len());
        }
    }

    /// `n` samples waited for the canvas, taken together.
    pub(crate) fn queued(&mut self, n: usize) {
        self.waiting_most = self.waiting_most.max(n);
    }

    /// Making stamps took `took` on the processor.
    pub(crate) fn stamped(&mut self, took: Duration) {
        if self.on {
            self.stamps = self.stamps.saturating_add(took);
        }
    }

    /// A frame took its input at `now`: it shows the samples the stroke has taken in.
    pub(crate) fn gathered(&mut self, now: Instant) {
        if self.on {
            self.gathered = self.taken;
            self.frame_began = Some(now);
        }
    }

    /// The frame was handed over (or drawn) at `now`, having waited `gpu` for the GPU; it shows on
    /// the screen `on_screen`, where that is known.
    pub(crate) fn shown(&mut self, now: Instant, gpu: Duration, on_screen: Option<OnScreen>) {
        let Some(began) = self.frame_began.take().filter(|_| self.on) else { return };
        for _ in 0..self.gathered {
            let Some((at, ago)) = self.waiting.pop_front() else { break };
            self.delays.add(ms_of(now.saturating_duration_since(at)));
            self.shown = self.shown.saturating_add(1);
            if let Some(screen) = on_screen
                && ago.is_finite()
            {
                self.pen_to_screen.add(ms_of(screen.at.saturating_duration_since(at)) + ago);
            }
        }
        self.taken = self.taken.saturating_sub(self.gathered);
        self.gathered = 0;
        self.frames.add(ms_of(now.saturating_duration_since(began)));
        self.gpu = self.gpu.saturating_add(gpu);
        if let Some(screen) = on_screen {
            self.to_screen.add(ms_of(screen.at.saturating_duration_since(now)));
            self.estimated |= !screen.told;
        }
    }

    /// The stroke ended at `now`: the line to log, if one was watched; nothing is watched after.
    pub(crate) fn ended(&mut self, now: Instant) -> Option<Ended> {
        if !self.on {
            return None;
        }
        let line = self.said(now);
        let lagged = self.whole_p95() > LAGGED_MS;
        self.off();
        Some(Ended { line, lagged })
    }

    /// The 95th percentile of the whole way from the pen to the screen, or as much of it as is
    /// known: from the event to the app and on to the frame shown, else from the app on.
    fn whole_p95(&self) -> f32 {
        if self.pen_to_screen.count > 0 {
            return self.pen_to_screen.median_and_p95().1;
        }
        let to_app = if self.to_app.count > 0 { self.to_app.median_and_p95().1 } else { 0.0 };
        to_app + self.delays.median_and_p95().1
    }

    fn said(&self, now: Instant) -> String {
        let took = self.began.map_or(0.0, |b| now.saturating_duration_since(b).as_secs_f32());
        let mut line = format!("stroke with {}: {} samples in {took:.2} s", self.brush, self.samples);
        if self.delays.count == 0 {
            line.push_str("; pen to paint: no sample shown while it was laid");
        } else {
            line.push_str(&format!("; pen to paint {}", self.delays.said()));
        }
        let frames = self.frames.count;
        if frames == 0 {
            line.push_str(&format!(
                "; no frame drawn while it was laid; at most {} samples waiting at once; stamps made in {} ms on \
                 the processor, {} ms waiting for the GPU",
                self.waiting_most,
                ms(ms_of(self.stamps)),
                ms(ms_of(self.gpu))
            ));
        } else {
            let (median, _) = self.frames.median_and_p95();
            let each = |d: Duration| ms(ms_of(d) / frames as f32);
            line.push_str(&format!(
                "; {frames} frames, {} ms median, {} ms slowest; at most {} samples waiting at once, {} a frame; \
                 stamps made in {} ms a frame on the processor, frames waiting {} ms for the GPU",
                ms(median),
                ms(self.frames.most),
                self.waiting_most,
                ms(self.shown as f32 / frames as f32),
                each(self.stamps),
                each(self.gpu)
            ));
        }
        line.push_str(&self.ends_said());
        line
    }

    /// What the line says of the ends the app doesn't see itself: the input events' way to it, and
    /// the frames' to the screen, with the whole way from the pen to the screen.
    fn ends_said(&self) -> String {
        let mut said = if self.to_app.count > 0 {
            format!("; event to app {}", self.to_app.said())
        } else {
            "; event to app: no event times here".to_owned()
        };
        if self.to_screen.count == 0 {
            said.push_str("; on screen: no refresh times here");
            return said;
        }
        // (estimated: at the refresh after the compositor's latch that takes the frame)
        let how = if self.estimated { "estimated" } else { "as told" };
        let (median, _) = self.to_screen.median_and_p95();
        said.push_str(&format!("; on screen {} ms after handed over (median, {how})", ms(median)));
        if self.pen_to_screen.count > 0 {
            said.push_str(&format!("; pen to screen {}", self.pen_to_screen.said()));
        } else {
            said.push_str("; pen to screen: no event times");
        }
        said
    }
}

/// Logs where the GPU's time at the stroke just told went, pass by pass, where the device times its
/// passes (see `procraft_gpu::Canvas::take_pass_times`): the stroke's frames came as far apart as the
/// GPU's work a frame took, and the line of the stroke says only how long the frames waited.
pub(crate) fn tell_passes(passes: &procraft_gpu::PassTimesSaid) {
    log::info!(target: "strokes", "that stroke's work on the GPU: {}", passes.said());
}

/// Logs a stroke's line (the tests read the last told on their thread).
pub(crate) fn tell(line: String) {
    log::info!(target: "strokes", "{line}");
    #[cfg(test)]
    TOLD.with(|told| *told.borrow_mut() = Some(line));
}

#[cfg(test)]
thread_local! {
    pub(crate) static TOLD: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(t0: Instant, ms: u64) -> Instant {
        t0 + Duration::from_millis(ms)
    }

    /// What the line says where neither end is known (the desktop, or a test's own samples).
    const NO_ENDS: &str = "; event to app: no event times here; on screen: no refresh times here";

    /// `n` samples' times, none on the event clock.
    fn untimed(n: usize) -> std::iter::RepeatN<f64> {
        std::iter::repeat_n(0.0, n)
    }

    /// A scripted stroke of three frames: each sample's delay runs from its arrival to the frame
    /// that showed it, samples arriving while a frame is drawn wait for the next, the lift's
    /// samples have no frame, and nothing is counted before the stroke or after it.
    #[test]
    fn a_stroke_s_lag_is_told_from_its_samples_and_frames() {
        let t0 = Instant::now();
        let mut lag = StrokeLag::default();
        // a frame before the stroke counts nothing
        lag.gathered(t0);
        lag.shown(after(t0, 1), Duration::ZERO, None);
        lag.arrived(untimed(3), t0, None);
        assert!(lag.ended(t0).is_none());
        lag.began(r#""6B Pencil" (paint) 24 px"#.to_owned(), untimed(1), t0, None);
        lag.arrived(untimed(2), after(t0, 2), None);
        lag.queued(2);
        lag.taken(2);
        lag.stamped(Duration::from_millis(3));
        // frame 1 takes the 3 samples at 4 ms; 4 more arrive while it is drawn
        lag.gathered(after(t0, 4));
        lag.arrived(untimed(4), after(t0, 6), None);
        lag.shown(after(t0, 10), Duration::from_millis(2), None);
        lag.queued(4);
        lag.taken(4);
        lag.stamped(Duration::from_millis(3));
        // frame 2 at 12 ms shows them by 20 ms
        lag.gathered(after(t0, 12));
        lag.shown(after(t0, 20), Duration::ZERO, None);
        // frame 3 has nothing new
        lag.gathered(after(t0, 21));
        lag.shown(after(t0, 24), Duration::from_millis(1), None);
        // the lift's 2 samples, taken in as the stroke ends: no frame shows them
        lag.arrived(untimed(2), after(t0, 25), None);
        lag.taken(2);
        let ended = lag.ended(after(t0, 30)).unwrap();
        assert_eq!(
            ended.line,
            format!(
                "stroke with \"6B Pencil\" (paint) 24 px: 9 samples in 0.03 s; pen to paint 14 ms median, 14 ms p95, \
                 14 ms at most; 3 frames, 6.0 ms median, 8.0 ms slowest; at most 4 samples waiting at once, 2.3 a \
                 frame; stamps made in 2.0 ms a frame on the processor, frames waiting 1.0 ms for the GPU{NO_ENDS}"
            )
        );
        assert!(!ended.lagged);
        // forgotten: the next frame and the next end say nothing
        lag.gathered(after(t0, 31));
        lag.shown(after(t0, 32), Duration::ZERO, None);
        assert!(lag.ended(after(t0, 33)).is_none());
    }

    /// A stroke no frame showed says so, with the totals.
    #[test]
    fn a_stroke_no_frame_showed_says_so() {
        let t0 = Instant::now();
        let mut lag = StrokeLag::default();
        lag.began("\"Ink\" (erase) 5.0 px".to_owned(), untimed(2), t0, None);
        lag.queued(7);
        lag.stamped(Duration::from_micros(1500));
        assert_eq!(
            lag.ended(after(t0, 500)).unwrap().line,
            format!(
                "stroke with \"Ink\" (erase) 5.0 px: 2 samples in 0.50 s; pen to paint: no sample shown while it was \
                 laid; no frame drawn while it was laid; at most 7 samples waiting at once; stamps made in 1.5 ms on \
                 the processor, 0.0 ms waiting for the GPU{NO_ENDS}"
            )
        );
    }

    /// The input events' way to the app: each sample's delay from its event (as the platform timed
    /// it) to the app's taking it, counted from the touch that began the stroke (those of touches
    /// before it forgotten as it lands) to its lift; times on another clock (or none) aren't
    /// believed, and a stroke with none believed says it isn't known.
    #[test]
    fn the_events_way_to_the_app_is_told() {
        let t0 = Instant::now();
        let mut lag = StrokeLag::default();
        // an earlier touch's events, forgotten as the next lands
        lag.received(1000.0, [900.0, 950.0].into_iter(), true);
        lag.received(1100.0, [1099.0].into_iter(), false);
        // the stroke's touch lands 4 ms after its event; it begins with that sample
        lag.received(2004.0, [2000.0].into_iter(), true);
        lag.began("\"Pen\" (paint) 12 px".to_owned(), [2000.0].into_iter(), t0, Some(2004.5));
        // a batch of four, the oldest 10 ms before it came; one on another clock (a day's ms)
        lag.received(2020.0, [2010.0, 2013.0, 2016.0, 2019.0, 86_400_000.0].into_iter(), false);
        // the lift, 2 ms after its event
        lag.received(2032.0, [2030.0].into_iter(), false);
        let ended = lag.ended(after(t0, 40)).unwrap();
        assert!(
            ended
                .line
                .contains("; event to app 4.0 ms median, 10 ms p95, 10 ms at most; on screen: no refresh times here"),
            "{}",
            ended.line
        );
        // not watched any more: what comes counts for the next touch alone
        lag.received(3000.0, [2990.0].into_iter(), false);
        lag.began("\"Pen\" (paint) 12 px".to_owned(), untimed(1), t0, None);
        let line = lag.ended(after(t0, 1)).unwrap().line;
        assert!(line.contains("; event to app 10 ms median, 10 ms p95, 10 ms at most;"), "{line}");
        // none believed: not known
        lag.received(10.0, [f64::NAN, 50.0, 10.0 - 70_000.0].into_iter(), true);
        lag.began("\"Pen\" (paint) 12 px".to_owned(), untimed(1), t0, None);
        let line = lag.ended(after(t0, 1)).unwrap().line;
        assert!(line.contains("; event to app: no event times here;"), "{line}");
    }

    /// The frames' way to the screen: from each frame's being handed over to its showing (the
    /// median), and from each sample's event to the screen showing it (median, p95, most), said
    /// estimated where any was; a sample whose event time isn't known counts in neither but the
    /// frames'. Told by the system, it says so.
    #[test]
    fn the_way_to_the_screen_is_told() {
        let t0 = Instant::now();
        let screen = |ms: u64, told: bool| Some(OnScreen { at: after(t0, ms), told });
        let mut lag = StrokeLag::default();
        // the first sample's event 3 ms before it arrived (at 1003 ms on the event clock)
        lag.began("\"Pen\" (paint) 12 px".to_owned(), [1000.0].into_iter(), t0, Some(1003.0));
        lag.gathered(after(t0, 1));
        // handed over at 5 ms, on the screen at 21: 16 ms after, 21 + 3 from the event
        lag.shown(after(t0, 5), Duration::ZERO, screen(21, false));
        // two more at 10 ms, their events 2 and 6 ms before; one with no event time
        lag.arrived([1011.0, 1007.0].into_iter(), after(t0, 10), Some(1013.0));
        lag.arrived(untimed(1), after(t0, 11), None);
        lag.taken(3);
        lag.gathered(after(t0, 12));
        // handed over at 15, shown at 29 (14 after): 19 + 2 and 19 + 6 from their events
        lag.shown(after(t0, 15), Duration::ZERO, screen(29, false));
        let ended = lag.ended(after(t0, 30)).unwrap();
        assert!(
            ended.line.ends_with(
                "; on screen 14 ms after handed over (median, estimated); pen to screen 24 ms median, 25 ms p95, 25 \
                 ms at most"
            ),
            "{}",
            ended.line
        );
        assert!(!ended.lagged);
        // told by the system
        lag.began("\"Pen\" (paint) 12 px".to_owned(), [1000.0].into_iter(), t0, Some(1001.0));
        lag.gathered(after(t0, 1));
        lag.shown(after(t0, 2), Duration::ZERO, screen(10, true));
        let line = lag.ended(after(t0, 11)).unwrap().line;
        assert!(
            line.ends_with(
                "; on screen 8.0 ms after handed over (median, as told); pen to screen 11 ms median, 11 ms p95, 11 \
                 ms at most"
            ),
            "{line}"
        );
        // on the screen, but no event times: the whole way isn't known
        lag.began("\"Pen\" (paint) 12 px".to_owned(), untimed(1), t0, None);
        lag.gathered(after(t0, 1));
        lag.shown(after(t0, 2), Duration::ZERO, screen(10, false));
        let line = lag.ended(after(t0, 11)).unwrap().line;
        assert!(line.ends_with("; pen to screen: no event times"), "{line}");
    }

    /// A stroke lagged where its whole way from the pen to the screen took more than
    /// [`LAGGED_MS`] at its 95th percentile; where the screen's end isn't known, the event's way to
    /// the app and on to the frame shown count.
    #[test]
    fn a_stroke_lagged_past_a_tenth_of_a_second() {
        let t0 = Instant::now();
        let stroke = |handed: u64, screen: Option<u64>, late: f64| {
            let mut lag = StrokeLag::default();
            lag.received(1000.0 + late, [1000.0].into_iter(), true);
            lag.began("\"Pen\" (paint) 12 px".to_owned(), [1000.0].into_iter(), t0, Some(1000.0 + late));
            lag.gathered(t0);
            lag.shown(after(t0, handed), Duration::ZERO, screen.map(|ms| OnScreen { at: after(t0, ms), told: false }));
            lag.ended(after(t0, 200)).unwrap().lagged
        };
        assert!(!stroke(10, Some(60), 5.0));
        assert!(stroke(10, Some(100), 5.0), "100 ms to the screen and 5 before the app");
        assert!(!stroke(90, None, 5.0));
        assert!(stroke(90, None, 20.0), "20 ms to the app and 90 to the frame");
    }

    /// A pen stroke whose samples wait for the frames, as on the tablets, says its lag as it ends:
    /// its brush, its frames, the most samples a frame took at once and the samples a frame showed,
    /// and a worst delay no longer than the test took.
    #[test]
    fn a_pen_stroke_s_line_tells_its_lag() {
        use crate::tests::sample;
        let Some(s) = crate::tests::session(256, 256) else { return };
        let view = crate::tests::window_view(&s, 256);
        let draw = || {
            let format = procraft_gpu::wgpu::TextureFormat::Rgba8Unorm;
            s.draw(&view, format, (256, 256), procraft_engine::profile::Profile::Srgb, Instant::now());
        };
        s.shared.set_frames_take_pen(true);
        let t0 = Instant::now();
        s.stroke_begin(crate::PointerKind::Stylus, vec![sample(10.0, 10.0, 0.0)]);
        for i in 1..=24 {
            s.stroke_add(vec![sample(10.0 + i as f32 * 4.0, 20.0, f64::from(i))]);
            if i % 8 == 0 {
                draw();
            }
        }
        s.stroke_end(vec![sample(110.0, 20.0, 25.0)]);
        let took = t0.elapsed();
        let line = TOLD.with(|told| told.borrow_mut().take()).unwrap();
        println!("{line}");
        assert!(line.starts_with("stroke with \""), "{line}");
        assert!(line.contains(" px"), "{line}");
        assert!(line.contains(": 26 samples in "), "{line}");
        assert!(line.contains("; 3 frames, "), "{line}");
        assert!(line.contains("; at most 8 samples waiting at once, 8.3 a frame; "), "{line}");
        let most: f32 = line
            .split("ms p95, ")
            .nth(1)
            .and_then(|rest| rest.split(" ms at most").next())
            .and_then(|ms| ms.parse().ok())
            .unwrap();
        assert!(most <= took.as_secs_f32() * 1000.0 + 0.1, "{most} ms of {took:?}");
    }

    /// Through the touches, as the tablets hand their input over: the line of a pen's stroke says
    /// the delays of its events (as their times and the event clock say) to the app.
    #[test]
    fn a_pen_stroke_through_the_touches_tells_its_events_way_to_the_app() {
        let Some(s) = crate::tests::session(256, 256) else { return };
        let pen = |x: f32, ms: f64| {
            vec![crate::PenSample { x, y: 40.0, pressure: 0.7, tilt: 0.0, orientation: 0.0, time_ms: ms, roll: 0.0 }]
        };
        let at = |ms: f64| TEST_CLOCK.with(|c| c.set(Some(ms)));
        TOLD.with(|told| told.borrow_mut().take());
        // each event 3 ms late but the lift's, 9
        at(10_003.0);
        s.touch_down(1, crate::PointerKind::Stylus, pen(20.0, 10_000.0));
        for i in 1..=19 {
            let ms = 10_000.0 + f64::from(i) * 8.0;
            at(ms + 3.0);
            s.touch_move(1, pen(20.0 + i as f32 * 8.0, ms));
        }
        at(10_169.0);
        s.touch_up(1, pen(180.0, 10_160.0));
        TEST_CLOCK.with(|c| c.set(None));
        let line = TOLD.with(|told| told.borrow_mut().take()).unwrap();
        println!("{line}");
        assert!(line.contains("; event to app 3.0 ms median, 3.0 ms p95, 9.0 ms at most;"), "{line}");
    }

    /// Through the render loop, its refreshes told (as Android 13 and later tell them): the line of a
    /// pen's stroke says when its frames showed on the screen (estimated) and the whole way from the
    /// pen to the screen, longer than from the app; without the refreshes, that they aren't told.
    #[test]
    fn a_pen_stroke_s_line_tells_when_its_frames_show_on_the_screen() {
        for refreshes in [true, false] {
            let Some(s) = crate::tests::session(256, 256) else { return };
            let now = Instant::now();
            let timeline = crate::pacing::Timeline { latch: now, period: Duration::from_micros(8333), told: now };
            let running = crate::tests::run_loop_timed(&s, crate::tests::READY, refreshes.then_some(timeline));
            let pen = |x: f32, ms: f64| {
                vec![crate::PenSample {
                    x,
                    y: 40.0,
                    pressure: 0.7,
                    tilt: 0.0,
                    orientation: 0.0,
                    time_ms: ms,
                    roll: 0.0,
                }]
            };
            TOLD.with(|told| told.borrow_mut().take());
            // each event 3 ms before the app takes it
            TEST_CLOCK.with(|c| c.set(Some(5003.0)));
            s.touch_down(1, crate::PointerKind::Stylus, pen(20.0, 5000.0));
            for i in 1..=12 {
                std::thread::sleep(Duration::from_millis(4));
                let ms = 5000.0 + f64::from(i) * 4.0;
                TEST_CLOCK.with(|c| c.set(Some(ms + 3.0)));
                s.touch_move(1, pen(20.0 + i as f32 * 8.0, ms));
            }
            // (frames enough to show them all)
            std::thread::sleep(Duration::from_millis(40));
            TEST_CLOCK.with(|c| c.set(Some(5103.0)));
            s.touch_up(1, pen(120.0, 5100.0));
            TEST_CLOCK.with(|c| c.set(None));
            drop(running);
            let line = TOLD.with(|told| told.borrow_mut().take()).unwrap();
            println!("{line}");
            assert!(line.contains("; event to app 3.0 ms median, 3.0 ms p95, 3.0 ms at most;"), "{line}");
            if !refreshes {
                assert!(line.ends_with("; on screen: no refresh times here"), "{line}");
                continue;
            }
            let after: f32 = line
                .split("; on screen ")
                .nth(1)
                .and_then(|rest| rest.split(" ms after handed over (median, estimated); pen to screen ").next())
                .and_then(|ms| ms.parse().ok())
                .unwrap_or_else(|| panic!("{line}"));
            // (a refresh and 2 ms after the latch taking it, the next or the one after; said to the
            // whole ms)
            assert!((10.0..=27.0).contains(&after), "{after} ms: {line}");
            let median = |key: &str| -> f32 {
                line.split(key).nth(1).and_then(|r| r.split(" ms median").next()).and_then(|m| m.parse().ok()).unwrap()
            };
            // (each sample's: its way to the app, to the frame and on to the screen; said to the ms)
            assert!(median("; pen to screen ") >= median("; pen to paint ") + 3.0 + 10.3 - 1.0, "{line}");
        }
    }

    #[test]
    fn percentiles_are_nearest_rank() {
        let sorted: Vec<f32> = (1..=20).map(|i| i as f32).collect();
        assert_eq!(nearest_rank(&sorted, 0.5), 10.0);
        assert_eq!(nearest_rank(&sorted, 0.95), 19.0);
        assert_eq!(nearest_rank(&sorted[..1], 0.95), 1.0);
        assert_eq!(nearest_rank(&[], 0.5), 0.0);
    }

    /// Watching a stroke costs well under a microsecond a sample, through the lock as the session
    /// takes it: each event's delay to the app counted as it comes (a lock and the event clock read
    /// each event), the sample's arrival with its event time, a clock read either side of each
    /// sample's stamps, and a frame every fourth sample, shown on the screen; the fastest of five
    /// strokes counts (a busy spell slows one, not all). Working out the line of a stroke as long
    /// as is kept takes well under 100 ms.
    #[test]
    fn watching_a_stroke_costs_well_under_a_microsecond_a_sample() {
        const SAMPLES: usize = 40_000;
        let lag = parking_lot::Mutex::new(StrokeLag::default());
        let mut fastest = f64::MAX;
        let t0 = Instant::now();
        let clock = || 1e6 + t0.elapsed().as_secs_f64() * 1e3;
        for _ in 0..5 {
            let began = Instant::now();
            let (at, at_ms) = (Instant::now(), Some(clock()));
            lag.lock().began("\"Pen\" (paint) 12 px".to_owned(), [clock()].into_iter(), at, at_ms);
            for i in 0..SAMPLES {
                let event = clock() - 2.0;
                lag.lock().received(clock(), [event].into_iter(), false);
                let (at, at_ms) = (Instant::now(), Some(clock()));
                lag.lock().arrived([event].into_iter(), at, at_ms);
                let stamping = Instant::now();
                let mut l = lag.lock();
                l.taken(1);
                l.stamped(stamping.elapsed());
                if i % 4 == 0 {
                    l.queued(4);
                    l.gathered(Instant::now());
                    drop(l);
                    let now = Instant::now();
                    let screen = OnScreen { at: now + Duration::from_millis(12), told: false };
                    lag.lock().shown(now, Duration::ZERO, Some(screen));
                }
            }
            let each = began.elapsed().as_secs_f64() * 1e6 / SAMPLES as f64;
            fastest = fastest.min(each);
            let _ = lag.lock().ended(Instant::now());
        }
        println!("watching a stroke: {fastest:.3} µs a sample (the fastest of 5 strokes)");
        assert!(fastest < 1.0, "{fastest:.3} µs a sample");
        // the longest stroke kept, worked out
        let t0 = Instant::now();
        let mut l = StrokeLag::default();
        l.began("\"Pen\" (paint) 12 px".to_owned(), untimed(0), t0, None);
        for i in 0..KEPT_MOST {
            l.received(1000.0, [999.0 - (i % 7) as f64].into_iter(), false);
            l.arrived([999.0].into_iter(), t0, Some(1000.0));
            l.taken(1);
            l.gathered(t0);
            let screen = OnScreen { at: t0 + Duration::from_micros(8000 + i as u64 % 977), told: false };
            l.shown(t0 + Duration::from_micros(i as u64 % 977), Duration::ZERO, Some(screen));
        }
        let working = Instant::now();
        let line = l.ended(Instant::now()).unwrap().line;
        let took = working.elapsed();
        println!("the line of a {KEPT_MOST}-sample stroke worked out in {took:?}");
        assert!(took < Duration::from_millis(100), "{took:?}");
        assert!(line.contains(&format!("{KEPT_MOST} frames")), "{line}");
        assert!(line.contains("; pen to screen "), "{line}");
    }
}
