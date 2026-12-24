//! A stroke's lag, told in a line of the log once it is all laid, so that a log someone shares says
//! how far the paint trailed the pen, stroke by stroke: the brush and its size; from each sample's
//! arrival to the frame that painted it shown (median, 95th percentile and the most); how much of
//! the stroke was still to be laid as the pen lifted, and how long laying it took from there; where
//! the GPU was behind and its end was shown with only some of its stamps until it settled (see the
//! canvas's `tip_thinned`), one in how many at the fewest; the
//! frames drawn until the lift (how many, the median and the slowest, each from taking its input to
//! its being shown); the most samples waiting at once for a frame to take them, and the samples a
//! frame painted; and the time the stroke's stamps took to make on the processor, against the time
//! its frames waited for the GPU; and where a frame's time went: how long it held the canvas (what it
//! laid recorded and sent), how long handing it to the screen took and how long it had waited for the
//! screen's image before, the median and the most of each (a tablet's frames of a plain pen took 35
//! ms each, and nothing said which of these it was: #632). Then the two ends the app doesn't see itself: from each input event
//! (the pen's or the finger's, as the system timed it) to the app's taking it, and from each
//! frame's being handed over to its showing on the screen, with the whole way from the pen to the
//! screen; where the platform can't tell either, the line says so.
//!
//! Only counts are kept as the input comes, under a lock of the session's own held for a few
//! additions (nothing is logged for a sample: see the test of its cost). A sample's arrival is when
//! the platform handed it to the session, kept with it while it waits for the canvas. A frame takes
//! the samples the stroke took in before it took its input (under the canvas's lock), and is shown
//! once presented (on the tablets) or drawn (where the caller presents). On a GPU that can't keep up
//! with the pen it lays only a share of their stamps, the rest left to the frames after it, so a
//! sample is painted by the frame that leaves none queued of the stamps the stroke had been given
//! as it was taken (what a brush's smoothing or its end's taper holds back shows in the stroke's tip
//! meanwhile, and isn't counted). It counted as painted by the frame that took it, and the line was
//! told at the lift: a tablet's log said 92 ms where the paint came 700 ms behind the pen and went
//! on for a second after it had lifted (#554). Percentiles are nearest-rank over a stroke's first
//! [`KEPT_MOST`] delays and frames; counts and maxima go on past that.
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

/// A stroke's frames that waited this long each (ms, on average) for the window's image say so in
/// its line: the window had none free for them to draw into, so each waited for the screen to let
/// go of one, its samples with it, and no frame's own time shows that (an iPad's layer of two
/// images gave one every second refresh: #633).
const IMAGE_WAIT_SAID: f32 = 1.0;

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

/// What a stroke's line tells, and whether it lagged (see [`LAGGED_MS`]).
pub(crate) struct Ended {
    pub(crate) line: String,
    pub(crate) lagged: bool,
}

/// How far a stroke is laid as a frame leaves it (see `procraft_gpu::Canvas::stroke_left`): the
/// stamps it has been given, its own and a dual brush's second's, those of them still queued, and
/// whether the picture is held as it was meanwhile, showing none of it (the stroke laid again).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Laid {
    pub(crate) given: [usize; 2],
    pub(crate) queued: [usize; 2],
    pub(crate) held: bool,
}

impl Laid {
    /// Whether the first `stamps` of its parts are laid and show (or all it was given are: laid from
    /// scratch since, it may have been given fewer).
    fn shows(&self, stamps: [usize; 2]) -> bool {
        let laid = self.given.iter().zip(&self.queued).map(|(given, queued)| given.saturating_sub(*queued));
        !self.held && (self.queued == [0; 2] || laid.zip(stamps).all(|(laid, wanted)| laid >= wanted))
    }
}

/// A stroke as its pen lifted: which it is (see `procraft_gpu::Canvas::strokes_ended`; none where
/// nothing of it was left to lay), the stamps it had been given once ended, its own and its
/// second's, how many were still queued as the lift came, of those given by then, and whether its
/// end laid it again from its start (as a tapering end does).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Lifted {
    pub(crate) number: Option<u64>,
    pub(crate) given: [usize; 2],
    pub(crate) queued: (usize, usize),
    pub(crate) again: bool,
}

/// A sample whose paint isn't laid yet: when it arrived, how long before that its event came (ms;
/// not a number where it isn't known), and the stamps its stroke had been given by the first frame
/// that took it: once those are laid, so is its paint.
struct Waiting {
    at: Instant,
    ago: f32,
    stamps: Option<[usize; 2]>,
}

/// The lag of a stroke, being drawn or lifted and still being laid.
#[derive(Default)]
struct Stroke {
    /// What it paints with, as [`crate::log_notes::BrushNote`] says it.
    brush: String,
    began: Option<Instant>,
    samples: u64,
    /// Its samples not painted yet, oldest first; of them, how many the stroke has taken in, and
    /// how many the frame being drawn (or one before it) took.
    waiting: VecDeque<Waiting>,
    taken: usize,
    gathered: usize,
    /// When the frame being drawn took its input, if one is being drawn; and how far the stroke is
    /// laid as it leaves it (none: all of it, and in its layer).
    frame_began: Option<Instant>,
    laid: Option<Laid>,
    delays: Times,
    frames: Times,
    painted: u64,
    waiting_most: usize,
    stamps: Duration,
    gpu: Duration,
    /// How long its frames waited for the window's image before they took their input, in all and
    /// each.
    image: Duration,
    images: Times,
    /// How long each of its frames held the canvas, and how long handing each to the screen took
    /// (where the core hands them over: the desktop's window does so itself).
    held: Times,
    handing: Times,
    /// One in how many of its stamps its end was shown with at the fewest, the GPU behind (0, 1: all).
    thinned: usize,
    /// From each input event to the app's taking it, while the stroke was laid (and since the touch
    /// beginning it landed).
    to_app: Times,
    /// From each frame's being handed over to its showing on the screen; from each sample's event
    /// to the screen showing its paint; whether any frame's showing was only estimated.
    to_screen: Times,
    pen_to_screen: Times,
    estimated: bool,
    /// When its lift came, where that waits for a frame to take it (see [`StrokeLag::lifting`]).
    lifting: Option<Instant>,
    /// When the pen lifted and how far the stroke was laid as it ended, and the frames since.
    lifted: Option<(Instant, Lifted)>,
    frames_since: u64,
}

/// The lag of the stroke being drawn, and of those lifted and still being laid (see the module's
/// doc). Nothing is counted between strokes, but the delays of the input events since the last touch
/// landed, which begin the next stroke's.
#[derive(Default)]
pub(crate) struct StrokeLag {
    stroke: Option<Stroke>,
    lifted: VecDeque<Stroke>,
    before: Times,
}

/// The most lifted strokes watched until they are laid: past it the oldest is told as it stands.
const LIFTED_MOST: usize = 8;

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
        let to_app = std::mem::take(&mut self.before);
        self.stroke = Some(Stroke { brush, began: Some(at), to_app, ..Stroke::default() });
        let n = times.len();
        self.arrived(times, at, at_ms);
        self.taken(n);
    }

    /// No stroke is watched (one that began draws nothing of its own).
    pub(crate) fn off(&mut self) {
        (self.stroke, self.before) = (None, Times::default());
    }

    /// Input events timed `times` (on the event clock) reached the app at `now_ms` (on it too):
    /// their delays count for the stroke being laid, or (none being laid) the one the touch that
    /// landed last may begin; `landed`: a touch landed with them, which forgets those before.
    pub(crate) fn received(&mut self, now_ms: f64, times: impl Iterator<Item = f64>, landed: bool) {
        let times = times.filter_map(|t| event_late(now_ms, t));
        if let Some(stroke) = self.stroke.as_mut() {
            for late in times {
                stroke.to_app.add(late);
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
        let Some(stroke) = self.stroke.as_mut() else { return };
        stroke.samples = stroke.samples.saturating_add(times.len() as u64);
        let room = WAITING_MOST.saturating_sub(stroke.waiting.len());
        stroke.waiting.extend(times.take(room).map(|t| {
            let ago = at_ms.and_then(|now| event_late(now, t)).unwrap_or(f32::NAN);
            Waiting { at, ago, stamps: None }
        }));
    }

    /// The stroke took in its next `n` samples.
    pub(crate) fn taken(&mut self, n: usize) {
        if let Some(stroke) = self.stroke.as_mut() {
            stroke.taken = stroke.taken.saturating_add(n).min(stroke.waiting.len());
        }
    }

    /// `n` samples waited for the canvas, taken together.
    pub(crate) fn queued(&mut self, n: usize) {
        if let Some(stroke) = self.stroke.as_mut() {
            stroke.waiting_most = stroke.waiting_most.max(n);
        }
    }

    /// Making stamps took `took` on the processor.
    pub(crate) fn stamped(&mut self, took: Duration) {
        if let Some(stroke) = self.stroke.as_mut() {
            stroke.stamps = stroke.stamps.saturating_add(took);
        }
    }

    /// The frame about to take its input waited `waited` for the window's image (see
    /// [`IMAGE_WAIT_SAID`]): counted for the open stroke.
    pub(crate) fn image_waited(&mut self, waited: Duration) {
        if let Some(stroke) = self.stroke.as_mut() {
            stroke.image = stroke.image.saturating_add(waited);
            stroke.images.add(ms_of(waited));
        }
    }

    /// The frame being drawn held the canvas for `held`, and handing it to the screen took `handing`
    /// (none: whoever called for it does that): told before it is [`StrokeLag::shown`], and counted
    /// for the open stroke if the frame is one of its.
    pub(crate) fn frame_took(&mut self, held: Duration, handing: Option<Duration>) {
        if let Some(stroke) = self.stroke.as_mut().filter(|s| s.frame_began.is_some()) {
            stroke.held.add(ms_of(held));
            if let Some(handing) = handing {
                stroke.handing.add(ms_of(handing));
            }
        }
    }

    /// A frame took its input at `now`: it has the samples the stroke has taken in.
    pub(crate) fn gathered(&mut self, now: Instant) {
        for stroke in self.stroke.iter_mut().chain(&mut self.lifted) {
            stroke.gathered = stroke.taken;
            stroke.frame_began = Some(now);
        }
    }

    /// The frame is drawn on `canvas`: how far it leaves each stroke laid.
    pub(crate) fn drawn(&mut self, canvas: Option<&procraft_gpu::Canvas>) {
        self.drawn_as(|lifted| {
            let canvas = canvas?;
            let left = canvas.stroke_left(lifted)?;
            // (a lifted one's given as it was then: see `Stroke::drawn`)
            Some(Laid { given: canvas.stroke_given(), queued: left.queued, held: left.held })
        });
        if let (Some(stroke), Some(canvas)) = (self.stroke.as_mut(), canvas) {
            stroke.thinned = stroke.thinned.max(canvas.tip_thinned());
        }
    }

    /// [`StrokeLag::drawn`], as `laid` tells it of the open stroke (none) or of a lifted one by its
    /// number: none where nothing is left of it to lay.
    fn drawn_as(&mut self, laid: impl Fn(Option<u64>) -> Option<Laid>) {
        if let Some(stroke) = self.stroke.as_mut() {
            stroke.drawn(laid(None));
        }
        for stroke in &mut self.lifted {
            let number = stroke.lifted.and_then(|(_, lifted)| lifted.number);
            stroke.drawn(number.and_then(|n| laid(Some(n))));
        }
    }

    /// The frame was handed over (or drawn) at `now`, having waited `gpu` for the GPU; it shows on
    /// the screen `on_screen`, where that is known. The lines of the lifted strokes it finished.
    pub(crate) fn shown(&mut self, now: Instant, gpu: Duration, on_screen: Option<OnScreen>) -> Vec<Ended> {
        if let Some(stroke) = self.stroke.as_mut() {
            stroke.shown(now, gpu, on_screen);
        }
        let mut told = Vec::new();
        self.lifted.retain_mut(|stroke| {
            // (a frame begun before it lifted tells nothing of it)
            let finished = stroke.shown(now, gpu, on_screen) && stroke.laid.is_none();
            if finished {
                told.push(stroke.told(now, true));
            }
            !finished
        });
        told
    }

    /// The stroke's lift came at `now`, and waits for the next frame to take it as its input does: on
    /// a GPU that can't keep up, a tenth of a second and more.
    pub(crate) fn lifting(&mut self, now: Instant) {
        if let Some(stroke) = self.stroke.as_mut() {
            stroke.lifting = Some(now);
        }
    }

    /// The stroke ended at `now` (or its lift came before: see [`StrokeLag::lifting`]), as `lifted` has it: its line comes with the frame
    /// that finishes laying it (see [`StrokeLag::shown`]). The line of the oldest lifted one, told as
    /// it stands where too many wait.
    pub(crate) fn lifted(&mut self, now: Instant, lifted: Lifted) -> Option<Ended> {
        let mut stroke = self.stroke.take()?;
        self.before = Times::default();
        stroke.lifted = Some((stroke.lifting.unwrap_or(now), lifted));
        stroke.taken = stroke.waiting.len();
        stroke.frame_began = None;
        self.lifted.push_back(stroke);
        (self.lifted.len() > LIFTED_MOST).then(|| self.lifted.pop_front()).flatten().map(|s| s.told(now, false))
    }
}

impl Stroke {
    /// The frame being drawn leaves it laid as `laid` (none: all of it).
    fn drawn(&mut self, laid: Option<Laid>) {
        if self.frame_began.is_none() {
            return;
        }
        // (lifted, it is given no more: another stroke may be open since)
        let given = self.lifted.map(|(_, lifted)| lifted.given);
        self.laid = laid.map(|laid| Laid { given: given.unwrap_or(laid.given), ..laid });
        let stamps = given.or(laid.map(|laid| laid.given)).unwrap_or_default();
        for sample in self.waiting.iter_mut().take(self.gathered).rev() {
            if sample.stamps.is_some() {
                break;
            }
            sample.stamps = Some(stamps);
        }
    }

    /// The frame being drawn, if it was watched, was handed over at `now` (see [`StrokeLag::shown`]):
    /// the samples whose paint it laid count to there. Whether it was watched.
    fn shown(&mut self, now: Instant, gpu: Duration, on_screen: Option<OnScreen>) -> bool {
        let Some(began) = self.frame_began.take() else { return false };
        while self.gathered > 0 {
            let painted = |s: &Waiting| s.stamps.is_some_and(|stamps| self.laid.is_none_or(|laid| laid.shows(stamps)));
            let Some(sample) = self.waiting.front().filter(|s| painted(s)) else { break };
            let (at, ago) = (sample.at, sample.ago);
            self.waiting.pop_front();
            (self.gathered, self.taken) = (self.gathered - 1, self.taken.saturating_sub(1));
            self.delays.add(ms_of(now.saturating_duration_since(at)));
            self.painted = self.painted.saturating_add(1);
            if let Some(screen) = on_screen
                && ago.is_finite()
            {
                self.pen_to_screen.add(ms_of(screen.at.saturating_duration_since(at)) + ago);
            }
        }
        if self.lifted.is_none() {
            self.frames.add(ms_of(now.saturating_duration_since(began)));
            self.gpu = self.gpu.saturating_add(gpu);
        } else {
            self.frames_since = self.frames_since.saturating_add(1);
        }
        if let Some(screen) = on_screen {
            self.to_screen.add(ms_of(screen.at.saturating_duration_since(now)));
            self.estimated |= !screen.told;
        }
        true
    }

    /// Its line as of `now`, all of it laid then (`all`) or not.
    fn told(&self, now: Instant, all: bool) -> Ended {
        Ended { line: self.said(now, all), lagged: self.whole_p95() > LAGGED_MS }
    }

    /// The 95th percentile of the whole way from the pen to the screen, or as much of it as is
    /// known: from the event to the app and on to the frame that painted it, else from the app on.
    fn whole_p95(&self) -> f32 {
        if self.pen_to_screen.count > 0 {
            return self.pen_to_screen.median_and_p95().1;
        }
        let to_app = if self.to_app.count > 0 { self.to_app.median_and_p95().1 } else { 0.0 };
        to_app + self.delays.median_and_p95().1
    }

    fn said(&self, now: Instant, all: bool) -> String {
        let lift = self.lifted.map_or(now, |(at, _)| at);
        let took = self.began.map_or(0.0, |b| lift.saturating_duration_since(b).as_secs_f32());
        let mut line = format!("stroke with {}: {} samples in {took:.2} s", self.brush, self.samples);
        if self.delays.count == 0 {
            line.push_str("; pen to paint: no sample painted");
        } else {
            line.push_str(&format!("; pen to paint {}", self.delays.said()));
        }
        line.push_str(&self.lift_said(now, all));
        let frames = self.frames.count;
        if frames == 0 {
            line.push_str(&format!(
                "; no frame drawn before the lift; at most {} samples waiting at once; stamps made in {} ms on the \
                 processor, {} ms waiting for the GPU",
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
                ms(self.painted as f32 / frames.saturating_add(self.frames_since) as f32),
                each(self.stamps),
                each(self.gpu)
            ));
            // (and for the window's image, where they did: the samples waited with them)
            if ms_of(self.image) / frames as f32 >= IMAGE_WAIT_SAID {
                line.push_str(&format!(", {} ms for the window's image", each(self.image)));
            }
            line.push_str(&self.parts_said());
        }
        if self.thinned > 1 {
            line.push_str(&format!(
                "; its end shown with 1 in {} of its stamps at the fewest, the GPU behind",
                self.thinned
            ));
        }
        line.push_str(&self.ends_said());
        line
    }

    /// What the line says of where its frames' time went (see [`StrokeLag::frame_took`]): under the
    /// canvas's lock, handing them to the screen, and before them waiting for the screen's image.
    fn parts_said(&self) -> String {
        if self.held.count == 0 {
            return String::new();
        }
        let part = |times: &Times| format!("{} ms median, {} ms at most", ms(times.median_and_p95().0), ms(times.most));
        let mut said = format!("; a frame held the canvas {}", part(&self.held));
        if self.handing.count > 0 {
            said.push_str(&format!(", was handed to the screen in {}", part(&self.handing)));
        } else {
            said.push_str(", handing it to the screen not timed here");
        }
        if self.images.count > 0 {
            said.push_str(&format!(", and had waited for the screen's image {}", part(&self.images)));
        }
        said
    }

    /// What the line says of the stroke from its lift on: how much of it was still to be laid then,
    /// and how long laying it took from there. What a GPU that can't keep up with the pen has left is
    /// the lag people see, the paint coming on after the pen has gone.
    fn lift_said(&self, now: Instant, all: bool) -> String {
        let Some((at, lifted)) = self.lifted else { return String::new() };
        let since = ms(ms_of(now.saturating_duration_since(at)));
        let (queued, given) = lifted.queued;
        let mut left = match (queued * 100).checked_div(given.max(queued)) {
            None | Some(0) if queued == 0 => String::new(),
            None | Some(0) => "lifted with under 1% of its stamps still to be laid, ".to_owned(),
            Some(share) => format!("lifted with {share}% of its stamps still to be laid, "),
        };
        if lifted.again {
            left.push_str("laid again from its start as it ended, ");
        }
        let (frames, s) = (self.frames_since, if self.frames_since == 1 { "" } else { "s" });
        if all {
            format!("; {left}all laid {since} ms after the lift, in {frames} frame{s}")
        } else {
            format!("; {left}not all laid {since} ms after the lift, as this is told")
        }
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
/// GPU's work a frame took, and the line of the stroke says only how long the frames waited. With
/// it, on any device, what the stroke's renders were counted to lay and how long after a frame was
/// sent the GPU was seen done with it (see `procraft_gpu::Canvas::take_stroke_work`): a GPU that
/// times no passes (OpenGL ES) still tells what its frames were made of, and one that does, how
/// many pixels each of its milliseconds went through.
pub(crate) fn tell_passes(passes: Option<&procraft_gpu::PassTimesSaid>, work: &procraft_gpu::WorkSaid) {
    let line = passes_line(passes, work);
    log::info!(target: "strokes", "{line}");
    #[cfg(test)]
    TOLD_PASSES.with(|told| *told.borrow_mut() = Some(line));
}

/// The line [`tell_passes`] logs.
fn passes_line(passes: Option<&procraft_gpu::PassTimesSaid>, work: &procraft_gpu::WorkSaid) -> String {
    match passes {
        Some(passes) => format!("that stroke's work on the GPU: {}; {}", passes.said(), work.said()),
        None => format!(
            "that stroke's work on the GPU: its passes aren't timed here ({} frames shown); {}",
            work.frames,
            work.said()
        ),
    }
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
    /// The line of a stroke's work on the GPU last told on this thread (see [`tell_passes`]).
    pub(crate) static TOLD_PASSES: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(t0: Instant, ms: u64) -> Instant {
        t0 + Duration::from_millis(ms)
    }

    /// What the line says where neither end is known (the desktop, or a test's own samples).
    const NO_ENDS: &str = "; event to app: no event times here; on screen: no refresh times here";

    /// A stroke whose frames each waited for the window's image says so after its wait for the GPU:
    /// the wait is outside every frame's own time (an iPad's frames, drawn in 4 ms each, came 34
    /// ms apart: #633). Frames that waited next to nothing say nothing of it.
    #[test]
    fn frames_that_waited_for_the_windows_image_say_so() {
        let line = |waited: Duration| {
            let t0 = Instant::now();
            let mut lag = StrokeLag::default();
            lag.began("\"Ink\" (paint) 12 px".to_owned(), untimed(1), t0, None);
            for i in 0..4u64 {
                lag.arrived(untimed(8), after(t0, i * 33), None);
                lag.queued(8);
                lag.taken(8);
                // (the frame's own time, 4 ms, begins once it has its image)
                lag.image_waited(waited);
                frame(&mut lag, after(t0, i * 33 + 29), after(t0, i * 33 + 33), None);
            }
            assert!(lag.lifted(after(t0, 140), Lifted::default()).is_none());
            lag.gathered(after(t0, 141));
            lag.drawn_as(|_| None);
            lag.shown(after(t0, 145), Duration::ZERO, None).pop().unwrap().line
        };
        let waited = line(Duration::from_millis(29));
        assert!(
            waited.contains("; 4 frames, 4.0 ms median, 4.0 ms slowest;")
                && waited.contains("frames waiting 0.0 ms for the GPU, 29 ms for the window's image; event to app"),
            "{waited}"
        );
        let free = line(Duration::from_micros(300));
        assert!(free.contains("frames waiting 0.0 ms for the GPU; event to app"), "{free}");
    }

    /// The line says where a frame's time went, the median and the most of each part: holding the
    /// canvas, being handed to the screen, and waiting for the screen's image before (a weak
    /// tablet's frames of 35 ms, which nothing told apart: #632). A frame drawn before the stroke
    /// began or after it lifted counts in none; where the caller hands frames over, it says so.
    #[test]
    fn a_stroke_s_line_says_where_its_frames_time_went() {
        let ms = Duration::from_millis;
        let line = |handed_here: bool| {
            let t0 = Instant::now();
            let mut lag = StrokeLag::default();
            lag.frame_took(ms(900), Some(ms(900)));
            lag.began("\"Ink\" (paint) 12 px".to_owned(), untimed(1), t0, None);
            // (one that took its input before the stroke began)
            lag.frame_took(ms(800), Some(ms(800)));
            for (i, (held, handing)) in [(4, 30), (5, 29), (22, 31), (4, 90)].into_iter().enumerate() {
                let began = after(t0, i as u64 * 120);
                if handed_here {
                    lag.image_waited(ms(if i == 3 { 12 } else { 0 }));
                }
                lag.gathered(began);
                lag.drawn_as(|_| Some(Laid::default()));
                lag.frame_took(ms(held), handed_here.then_some(ms(handing)));
                assert!(lag.shown(began + ms(held + handing), Duration::ZERO, None).is_empty());
            }
            assert!(lag.lifted(after(t0, 500), Lifted::default()).is_none());
            lag.gathered(after(t0, 501));
            lag.drawn_as(|_| None);
            lag.frame_took(ms(700), Some(ms(700)));
            lag.shown(after(t0, 505), Duration::ZERO, None).pop().unwrap().line
        };
        let tablet = line(true);
        assert!(
            tablet.contains(
                "; 4 frames, 34 ms median, 94 ms slowest; at most 0 samples waiting at once, 0.2 a frame; stamps made \
                 in 0.0 ms a frame on the processor, frames waiting 0.0 ms for the GPU, 3.0 ms for the window's image; \
                 a frame held the canvas 4.0 ms median, 22 ms at most, was handed to the screen in 30 ms median, 90 ms \
                 at most, and had waited for the screen's image 0.0 ms median, 12 ms at most; event to app"
            ),
            "{tablet}"
        );
        let desktop = line(false);
        assert!(
            desktop.contains(
                "frames waiting 0.0 ms for the GPU; a frame held the canvas 4.0 ms median, 22 ms at most, handing it to \
                 the screen not timed here; event to app"
            ),
            "{desktop}"
        );
    }

    /// `n` samples' times, none on the event clock.
    fn untimed(n: usize) -> std::iter::RepeatN<f64> {
        std::iter::repeat_n(0.0, n)
    }

    /// A frame that took its input at `began` and leaves nothing of the open stroke queued, handed
    /// over at `handed`, on the screen `screen`.
    fn frame(lag: &mut StrokeLag, began: Instant, handed: Instant, screen: Option<OnScreen>) {
        lag.gathered(began);
        lag.drawn_as(|_| Some(Laid::default()));
        assert!(lag.shown(handed, Duration::ZERO, screen).is_empty(), "no line before a lift");
    }

    /// The open stroke lifted at `at`, all laid by a frame then: its line.
    fn lift(lag: &mut StrokeLag, at: Instant) -> Option<Ended> {
        assert!(lag.lifted(at, Lifted::default()).is_none(), "its line comes with its last frame");
        lag.gathered(at);
        lag.drawn_as(|_| None);
        lag.shown(at, Duration::ZERO, None).pop()
    }

    /// A scripted stroke of three frames and its lift's: each sample's delay runs from its arrival to
    /// the frame that painted it, samples arriving while a frame is drawn wait for the next, the
    /// lift's are painted by the frame after it, with which the line comes, and nothing is counted
    /// before the stroke or after it.
    #[test]
    fn a_stroke_s_lag_is_told_from_its_samples_and_frames() {
        let t0 = Instant::now();
        let mut lag = StrokeLag::default();
        // a frame before the stroke counts nothing
        frame(&mut lag, t0, after(t0, 1), None);
        lag.arrived(untimed(3), t0, None);
        assert!(lift(&mut lag, t0).is_none());
        lag.began(r#""6B Pencil" (paint) 24 px"#.to_owned(), untimed(1), t0, None);
        lag.arrived(untimed(2), after(t0, 2), None);
        lag.queued(2);
        lag.taken(2);
        lag.stamped(Duration::from_millis(3));
        // frame 1 takes the 3 samples at 4 ms; 4 more arrive while it is drawn
        lag.gathered(after(t0, 4));
        lag.drawn_as(|_| Some(Laid::default()));
        lag.arrived(untimed(4), after(t0, 6), None);
        assert!(lag.shown(after(t0, 10), Duration::from_millis(2), None).is_empty());
        lag.queued(4);
        lag.taken(4);
        lag.stamped(Duration::from_millis(3));
        // frame 2 at 12 ms shows them by 20 ms
        frame(&mut lag, after(t0, 12), after(t0, 20), None);
        // frame 3 has nothing new
        lag.gathered(after(t0, 21));
        lag.drawn_as(|_| Some(Laid::default()));
        assert!(lag.shown(after(t0, 24), Duration::from_millis(1), None).is_empty());
        // the lift's 3 samples, taken in as the stroke ends: the frame after it paints them
        lag.arrived(untimed(3), after(t0, 25), None);
        assert!(lag.lifted(after(t0, 30), Lifted::default()).is_none());
        lag.gathered(after(t0, 31));
        lag.drawn_as(|_| None);
        let ended = lag.shown(after(t0, 36), Duration::ZERO, None).pop().unwrap();
        assert_eq!(
            ended.line,
            format!(
                "stroke with \"6B Pencil\" (paint) 24 px: 10 samples in 0.03 s; pen to paint 11 ms median, 14 ms p95, \
                 14 ms at most; all laid 6.0 ms after the lift, in 1 frame; 3 frames, 6.0 ms median, 8.0 ms slowest; \
                 at most 4 samples waiting at once, 2.5 a frame; stamps made in 2.0 ms a frame on the processor, \
                 frames waiting 1.0 ms for the GPU{NO_ENDS}"
            )
        );
        assert!(!ended.lagged);
        // forgotten: the next frame and the next end say nothing
        frame(&mut lag, after(t0, 37), after(t0, 38), None);
        assert!(lift(&mut lag, after(t0, 39)).is_none());
    }

    /// A stroke left queued as the pen lifts, its GPU far behind, is told so (#554): its samples count
    /// as painted by the frames that laid their stamps, after the lift too, and the line comes only
    /// once all of it is laid, with the share that waited at the lift and how long that took; a
    /// stroke begun meanwhile tells its own. (Both samples of the first frame counted as painted by
    /// it, at 110 ms, and the line was told at the lift, of nothing left.)
    #[test]
    fn a_stroke_left_queued_at_the_lift_is_told_so() {
        let t0 = Instant::now();
        let mut lag = StrokeLag::default();
        lag.began("\"Wash\" (paint) 587 px".to_owned(), untimed(1), t0, None);
        // frame 1, at 10 ms: 2 samples' stamps given (20 own, 40 of its second), 10 and 40 laid
        lag.arrived(untimed(1), after(t0, 5), None);
        lag.taken(1);
        lag.gathered(after(t0, 10));
        lag.drawn_as(|_| Some(Laid { given: [20, 40], queued: [10, 0], held: false }));
        assert!(lag.shown(after(t0, 110), Duration::ZERO, None).is_empty());
        // frame 2, at 120 ms: a third sample's as well (30 and 60 given); the first two's are laid
        lag.arrived(untimed(1), after(t0, 100), None);
        lag.taken(1);
        lag.gathered(after(t0, 120));
        lag.drawn_as(|_| Some(Laid { given: [30, 60], queued: [10, 20], held: false }));
        assert!(lag.shown(after(t0, 220), Duration::ZERO, None).is_empty());
        // the pen lifts at 230 ms with a fourth: 38 of 100 given to lay as it comes, its end giving
        // three more
        lag.arrived(untimed(1), after(t0, 230), None);
        // (taken by the frame that begins at 250)
        let lifted = Lifted { number: Some(7), given: [35, 68], queued: (38, 100), again: false };
        lag.lifting(after(t0, 230));
        assert!(lag.lifted(after(t0, 238), lifted).is_none(), "nothing told at the lift");
        // another stroke begins, given nothing yet
        lag.began("\"Ink\" (paint) 5.0 px".to_owned(), untimed(1), after(t0, 240), None);
        let left = |left: [usize; 2], held: bool| {
            move |lifted: Option<u64>| match lifted {
                Some(7) => Some(Laid { given: [1, 0], queued: left, held }),
                Some(_) => None,
                None => Some(Laid { given: [1, 0], queued: [1, 0], held: false }),
            }
        };
        // the picture held: all but 6 laid, none of it showing
        lag.gathered(after(t0, 250));
        lag.drawn_as(left([0, 6], true));
        assert!(lag.shown(after(t0, 300), Duration::ZERO, None).is_empty());
        // the third sample's laid and showing, at 400 ms; some of the fourth's left
        lag.gathered(after(t0, 310));
        lag.drawn_as(left([0, 6], false));
        assert!(lag.shown(after(t0, 400), Duration::ZERO, None).is_empty());
        // and all of it, 300 ms after the lift; the other stroke's still not
        lag.gathered(after(t0, 410));
        lag.drawn_as(|lifted| lifted.is_none().then_some(Laid { given: [1, 0], queued: [1, 0], held: false }));
        let mut ended = lag.shown(after(t0, 530), Duration::ZERO, None);
        assert_eq!(ended.len(), 1);
        let ended = ended.pop().unwrap();
        assert_eq!(
            ended.line,
            format!(
                "stroke with \"Wash\" (paint) 587 px: 4 samples in 0.23 s; pen to paint 220 ms median, 300 ms p95, 300 \
                 ms at most; lifted with 38% of its stamps still to be laid, all laid 300 ms after the lift, in 3 \
                 frames; 2 frames, 100 ms median, 100 ms slowest; at most 0 samples waiting at once, 0.8 a frame; \
                 stamps made in 0.0 ms a frame on the processor, frames waiting 0.0 ms for the GPU{NO_ENDS}"
            )
        );
        assert!(ended.lagged, "300 ms behind the pen");
        // the other stroke's own line, its sample painted by the frame after its lift
        let lifted = Lifted { number: Some(8), given: [1, 0], queued: (1, 1), again: true };
        assert!(lag.lifted(after(t0, 540), lifted).is_none());
        lag.gathered(after(t0, 550));
        lag.drawn_as(|_| None);
        let line = lag.shown(after(t0, 560), Duration::ZERO, None).pop().unwrap().line;
        assert!(line.contains("pen to paint 320 ms median"), "{line}");
        let said = "; lifted with 100% of its stamps still to be laid, laid again from its start as it ended, all laid \
                    20 ms after the lift, in 1 frame; ";
        assert!(line.contains(said), "{line}");
        // more lifted than are watched: the oldest told as it stands
        for n in 0..=LIFTED_MOST as u64 {
            lag.began("\"Ink\" (paint) 5.0 px".to_owned(), untimed(1), after(t0, 600), None);
            let told = lag.lifted(after(t0, 600 + n), Lifted { number: Some(9 + n), ..lifted });
            assert_eq!(told.is_some(), n == LIFTED_MOST as u64, "lifted {n}");
            if let Some(told) = told {
                assert!(told.line.contains("not all laid 8.0 ms after the lift, as this is told"), "{}", told.line);
            }
        }
    }

    /// A stroke no frame showed until its lift says so, with the totals.
    #[test]
    fn a_stroke_no_frame_showed_says_so() {
        let t0 = Instant::now();
        let mut lag = StrokeLag::default();
        lag.began("\"Ink\" (erase) 5.0 px".to_owned(), untimed(2), t0, None);
        lag.queued(7);
        lag.stamped(Duration::from_micros(1500));
        assert!(lag.lifted(after(t0, 500), Lifted::default()).is_none());
        lag.gathered(after(t0, 501));
        lag.drawn_as(|_| None);
        assert_eq!(
            lag.shown(after(t0, 510), Duration::ZERO, None).pop().unwrap().line,
            format!(
                "stroke with \"Ink\" (erase) 5.0 px: 2 samples in 0.50 s; pen to paint 510 ms median, 510 ms p95, 510 \
                 ms at most; all laid 10 ms after the lift, in 1 frame; no frame drawn before the lift; at most 7 \
                 samples waiting at once; stamps made in 1.5 ms on the processor, 0.0 ms waiting for the GPU{NO_ENDS}"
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
        let ended = lift(&mut lag, after(t0, 40)).unwrap();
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
        let line = lift(&mut lag, after(t0, 1)).unwrap().line;
        assert!(line.contains("; event to app 10 ms median, 10 ms p95, 10 ms at most;"), "{line}");
        // none believed: not known
        lag.received(10.0, [f64::NAN, 50.0, 10.0 - 70_000.0].into_iter(), true);
        lag.began("\"Pen\" (paint) 12 px".to_owned(), untimed(1), t0, None);
        let line = lift(&mut lag, after(t0, 1)).unwrap().line;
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
        // handed over at 5 ms, on the screen at 21: 16 ms after, 21 + 3 from the event
        frame(&mut lag, after(t0, 1), after(t0, 5), screen(21, false));
        // two more at 10 ms, their events 2 and 6 ms before; one with no event time
        lag.arrived([1011.0, 1007.0].into_iter(), after(t0, 10), Some(1013.0));
        lag.arrived(untimed(1), after(t0, 11), None);
        lag.taken(3);
        // handed over at 15, shown at 29 (14 after): 19 + 2 and 19 + 6 from their events
        frame(&mut lag, after(t0, 12), after(t0, 15), screen(29, false));
        let ended = lift(&mut lag, after(t0, 30)).unwrap();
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
        frame(&mut lag, after(t0, 1), after(t0, 2), screen(10, true));
        let line = lift(&mut lag, after(t0, 11)).unwrap().line;
        assert!(
            line.ends_with(
                "; on screen 8.0 ms after handed over (median, as told); pen to screen 11 ms median, 11 ms p95, 11 \
                 ms at most"
            ),
            "{line}"
        );
        // on the screen, but no event times: the whole way isn't known
        lag.began("\"Pen\" (paint) 12 px".to_owned(), untimed(1), t0, None);
        frame(&mut lag, after(t0, 1), after(t0, 2), screen(10, false));
        let line = lift(&mut lag, after(t0, 11)).unwrap().line;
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
            let screen = screen.map(|ms| OnScreen { at: after(t0, ms), told: false });
            frame(&mut lag, t0, after(t0, handed), screen);
            lift(&mut lag, after(t0, 200)).unwrap().lagged
        };
        assert!(!stroke(10, Some(60), 5.0));
        assert!(stroke(10, Some(100), 5.0), "100 ms to the screen and 5 before the app");
        assert!(!stroke(90, None, 5.0));
        assert!(stroke(90, None, 20.0), "20 ms to the app and 90 to the frame");
    }

    /// A pen stroke whose samples wait for the frames, as on the tablets, says its lag with the frame
    /// after its lift: its brush, its frames, the most samples a frame took at once and the samples a frame showed,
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
        assert!(TOLD.with(|told| told.borrow().is_none()), "told before it was all laid");
        draw();
        let took = t0.elapsed();
        let line = TOLD.with(|told| told.borrow_mut().take()).unwrap();
        println!("{line}");
        assert!(line.starts_with("stroke with \""), "{line}");
        assert!(line.contains(" px"), "{line}");
        assert!(line.contains(": 26 samples in "), "{line}");
        assert!(line.contains("; 3 frames, "), "{line}");
        assert!(line.contains("all laid ") && line.contains(" ms after the lift, in 1 frame; "), "{line}");
        assert!(line.contains("; at most 8 samples waiting at once, 6.5 a frame; "), "{line}");
        // (drawn here for the caller to present, as the desktop's window does)
        assert!(line.contains("; a frame held the canvas "), "{line}");
        assert!(line.contains(" ms at most, handing it to the screen not timed here; event to app"), "{line}");
        let most: f32 = line
            .split("ms p95, ")
            .nth(1)
            .and_then(|rest| rest.split(" ms at most").next())
            .and_then(|ms| ms.parse().ok())
            .unwrap();
        assert!(most <= took.as_secs_f32() * 1000.0 + 0.1, "{most} ms of {took:?}");
    }

    /// A heavy brush's stroke on a GPU that can't keep up with it, through the session: nothing is
    /// told at the lift, nor by the frames that leave some of it; the line comes with the one that
    /// lays the last of it, with the share of its stamps the canvas had queued at the lift and the
    /// frames since, its samples painted as late as that (#554). Printed: the line.
    #[test]
    fn a_heavy_stroke_s_line_tells_what_was_left_at_the_lift() {
        use crate::tests::sample;
        let Some(s) = crate::tests::session(1024, 1024) else { return };
        let view = crate::tests::window_view(&s, 256);
        let draw = || {
            let format = procraft_gpu::wgpu::TextureFormat::Rgba8Unorm;
            s.draw(&view, format, (256, 256), procraft_engine::profile::Profile::Srgb, Instant::now());
        };
        // a dual brush 320 px across, laying 32 stamps every three pixels
        let found = {
            let mut st = s.shared.lock();
            let found = st.library.iter().enumerate().find_map(|(i, entry)| {
                let at = entry.brushes.iter().position(|b| b.name == "Ironwood")?;
                Some((i, at))
            });
            let (set, index) = found.expect("Ironwood");
            let b = &mut st.library[set].brushes[index];
            (b.spacing, b.shape.count) = (0.01, 32);
            (b.min_size, b.max_size) = (320.0, 320.0);
            (set as u32, index as u32)
        };
        assert!(s.select_brush(found.0, found.1));
        s.shared.set_frames_take_pen(true);
        draw();
        // (a share of a heavy frame's work each frame, whatever this GPU gets through)
        s.shared.lock().canvas.as_mut().unwrap().set_dry_paced(true, Some(1.0));
        TOLD.with(|told| told.borrow_mut().take());
        let at = |i: u32| sample(30.0 + i as f32 * 3.0, 40.0 + i as f32 * 2.5, f64::from(i) * 4.0);
        s.stroke_begin(crate::PointerKind::Stylus, vec![at(0)]);
        for i in 1..=60 {
            s.stroke_add(vec![at(i)]);
            if i % 20 == 0 {
                draw();
            }
        }
        let (queued, given): (usize, usize) = {
            let st = s.shared.lock();
            let c = st.canvas.as_ref().unwrap();
            let left = c.stroke_left(None).expect("a stroke open");
            (left.queued.iter().sum(), c.stroke_given().iter().sum())
        };
        s.stroke_end(vec![at(61)]);
        let lifted = Instant::now();
        let mut frames = 0;
        let line = loop {
            assert!(frames < 2000, "never all laid");
            let left = s.shared.lock().canvas.as_ref().is_some_and(|c| c.lays_over_frames());
            let told = TOLD.with(|told| told.borrow_mut().take());
            assert_eq!(told.is_some(), !left, "told {frames} frames after the lift, work left: {left}");
            if let Some(line) = told {
                break line;
            }
            draw();
            frames += 1;
        };
        let took = lifted.elapsed().as_secs_f32() * 1000.0;
        println!("{queued} of {given} stamps queued at the lift, {frames} frames and {took:.0} ms after it: {line}");
        assert!(queued * 5 > given && frames > 2, "this stroke wasn't left queued");
        let share = queued * 100 / given;
        assert!(line.contains(&format!("; lifted with {share}% of its stamps still to be laid, ")), "{share}%: {line}");
        let said = "all laid ";
        let after: f32 = line
            .split(said)
            .nth(1)
            .and_then(|rest| rest.split(&format!(" ms after the lift, in {frames} frames; ")).next())
            .and_then(|ms| ms.parse().ok())
            .unwrap_or_else(|| panic!("{said}: {line}"));
        assert!(after <= took + 1.0, "{after} ms, not {took:.0}");
        let most = line.split("ms p95, ").nth(1).and_then(|rest| rest.split(" ms at most").next());
        let most: f32 = most.and_then(|ms| ms.parse().ok()).unwrap();
        assert!(most + 1.0 >= after, "its last samples painted {most} ms after they came, all laid {after} after them");
    }

    /// Through the touches, as the tablets hand their input over: the line of a pen's stroke says
    /// the delays of its events (as their times and the event clock say) to the app.
    #[test]
    fn a_pen_stroke_through_the_touches_tells_its_events_way_to_the_app() {
        let Some(s) = crate::tests::session(256, 256) else { return };
        let view = crate::tests::window_view(&s, 256);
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
        let format = procraft_gpu::wgpu::TextureFormat::Rgba8Unorm;
        // (its end may take more frames than one to lay, on a GPU busy with other tests)
        let line = (0..500).find_map(|_| {
            s.draw(&view, format, (256, 256), procraft_engine::profile::Profile::Srgb, Instant::now());
            let told = TOLD.with(|told| told.borrow_mut().take());
            if told.is_none() {
                std::thread::sleep(Duration::from_millis(4));
            }
            told
        });
        let line = line.expect("the stroke's line");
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
            // (frames enough to show them all; the lift's drawn on this thread, whose line it reads)
            std::thread::sleep(Duration::from_millis(40));
            drop(running);
            let view = crate::tests::window_view(&s, 256);
            TEST_CLOCK.with(|c| c.set(Some(5103.0)));
            s.touch_up(1, pen(120.0, 5100.0));
            TEST_CLOCK.with(|c| c.set(None));
            let format = procraft_gpu::wgpu::TextureFormat::Rgba8Unorm;
            s.draw(&view, format, (256, 256), procraft_engine::profile::Profile::Srgb, Instant::now());
            let line = TOLD.with(|told| told.borrow_mut().take()).unwrap();
            println!("{line}");
            assert!(line.contains("; event to app 3.0 ms median, 3.0 ms p95, 3.0 ms at most;"), "{line}");
            // (the frame loop's own frames: each part of their time told)
            for part in ["; a frame held the canvas ", ", was handed to the screen in ", "the screen's image "] {
                assert!(line.contains(part), "{part}: {line}");
            }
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
                    l.drawn_as(|_| Some(Laid { given: [i * 8, i * 16], queued: [i % 3, 0], held: false }));
                    drop(l);
                    let now = Instant::now();
                    let screen = OnScreen { at: now + Duration::from_millis(12), told: false };
                    lag.lock().shown(now, Duration::ZERO, Some(screen));
                }
            }
            let each = began.elapsed().as_secs_f64() * 1e6 / SAMPLES as f64;
            fastest = fastest.min(each);
            assert!(lift(&mut lag.lock(), Instant::now()).is_some());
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
            let screen = OnScreen { at: t0 + Duration::from_micros(8000 + i as u64 % 977), told: false };
            frame(&mut l, t0, t0 + Duration::from_micros(i as u64 % 977), Some(screen));
        }
        let working = Instant::now();
        let line = lift(&mut l, Instant::now()).unwrap().line;
        let took = working.elapsed();
        println!("the line of a {KEPT_MOST}-sample stroke worked out in {took:?}");
        assert!(took < Duration::from_millis(100), "{took:?}");
        assert!(line.contains(&format!("{KEPT_MOST} frames")), "{line}");
        assert!(line.contains("; pen to screen "), "{line}");
    }

    /// A stroke's work on the GPU is told with what its renders were counted to lay, on any
    /// device, timed or not: the stamps drawn and their pixels, the screen's pixels, the passes and
    /// submissions a frame, and how long after a frame was sent the GPU was seen done with it; a
    /// smudge's with the pixels it was laid in place over. And the line where the passes aren't
    /// timed says so, with the count all the same.
    #[test]
    fn a_stroke_s_work_is_told_as_counted_on_any_gpu() {
        use crate::tests::sample;
        let Some(s) = crate::tests::session(256, 256) else { return };
        let view = crate::tests::window_view(&s, 256);
        let draw = || {
            let format = procraft_gpu::wgpu::TextureFormat::Rgba8Unorm;
            s.draw(&view, format, (256, 256), procraft_engine::profile::Profile::Srgb, Instant::now());
        };
        let stroke = |tool: crate::ToolKind| {
            s.set_tool(tool);
            draw();
            TOLD_PASSES.with(|told| told.borrow_mut().take());
            s.stroke_begin(crate::PointerKind::Stylus, vec![sample(30.0, 30.0, 0.0)]);
            for i in 1..=24 {
                s.stroke_add(vec![sample(30.0 + i as f32 * 6.0, 60.0 + i as f32, f64::from(i) * 4.0)]);
                if i % 4 == 0 {
                    draw();
                    // (so the GPU is seen done with each frame by the next)
                    let gpu = s.shared.lock().gpu.clone().unwrap();
                    gpu.wait().unwrap();
                }
            }
            s.stroke_end(vec![sample(180.0, 86.0, 100.0)]);
            for _ in 0..200 {
                draw();
                if let Some(line) = TOLD_PASSES.with(|told| told.borrow_mut().take()) {
                    return line;
                }
            }
            panic!("the stroke's work was never told");
        };
        // a number of the line, after `before` up to the next space
        let number = |line: &str, before: &str| -> f64 {
            let at = line.find(before).unwrap_or_else(|| panic!("no {before:?} in {line}")) + before.len();
            let word = line[at..].split(' ').next().unwrap();
            let scale = if word.ends_with('M') {
                1e6
            } else if word.ends_with('k') {
                1e3
            } else {
                1.0
            };
            word.trim_end_matches(['M', 'k']).parse::<f64>().unwrap_or_else(|_| panic!("{word:?} in {line}")) * scale
        };
        let painted = stroke(crate::ToolKind::Paint);
        println!("{painted}");
        assert!(painted.starts_with("that stroke's work on the GPU: "), "{painted}");
        assert!(number(&painted, "counted a frame: ") > 0.0, "no stamps counted: {painted}");
        assert!(number(&painted, " stamps over ") > 0.0, "no stamp pixels counted: {painted}");
        // (the window's 256 by 256 each frame)
        assert!((number(&painted, " px composited, ") - 65_536.0).abs() <= 1000.0, "{painted}");
        assert!(number(&painted, " px of the screen, ") >= 1.0, "no passes counted: {painted}");
        assert!(number(&painted, " passes in ") >= 1.0, "no submissions counted: {painted}");
        assert!(painted.contains("; recorded in ") && painted.contains(" ms, sent in "), "{painted}");
        assert!(painted.contains("; the GPU seen done "), "no frame was seen done: {painted}");
        let smudged = stroke(crate::ToolKind::Smudge);
        println!("{smudged}");
        assert!(number(&smudged, " px, ") > 0.0 && smudged.contains(" px laid in place in "), "{smudged}");
        // where the passes aren't timed, the line says so and counts all the same
        let work = procraft_gpu::WorkSaid { frames: 3, stamps: 30, stamp_pixels: 3000, ..Default::default() };
        let untimed = passes_line(None, &work);
        assert!(
            untimed.starts_with(
                "that stroke's work on the GPU: its passes aren't timed here (3 frames shown); counted a frame: 10 \
                 stamps over 1k px, "
            ),
            "{untimed}"
        );
        let timed = passes_line(Some(&procraft_gpu::PassTimesSaid::default()), &work);
        assert!(timed.contains("nothing timed; counted a frame: 10 stamps over 1k px, "), "{timed}");
    }
}
