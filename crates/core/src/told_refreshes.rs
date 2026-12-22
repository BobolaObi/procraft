//! The screen's refreshes as the app tells them, where the system tells them to the app alone: the
//! iPad's display link (`CADisplayLink`), which calls on the app's thread at each refresh with
//! when the next comes. The render thread's frames are timed to them (see [`crate::pacing`]): one
//! frame a refresh, begun just in time to be handed over before it, so the pen's newest samples
//! are in it and none waits behind another for the screen.
//!
//! The link runs only while frames are wanted: each telling answers whether to go on, false once
//! no frame has been wanted for [`KEEP_TELLING`], and the app pauses the link until a touch (or
//! the Pencil's hover) starts it again. Paused, nothing is told and the frames go untimed, as they
//! come: a wait for refreshes that aren't coming would only hold them up.
// (the iPad's window asks: see `render.rs`)
#![cfg_attr(not(any(target_os = "ios", test)), allow(dead_code))]

use std::time::{Duration, Instant};

use crate::pacing::Timeline;

/// How long after a frame was last wanted the refreshes are still asked for: a pause between
/// strokes keeps them told, an idle canvas lets the link rest (as Android's, see `window.rs`).
pub(crate) const KEEP_TELLING: Duration = Duration::from_secs(2);

/// A refresh told further than this from now (either way) isn't believed: the clocks disagree.
const BELIEVED_WITHIN: Duration = Duration::from_millis(500);

/// The refreshes as last told, and until when they are wanted.
#[derive(Debug, Default)]
pub(crate) struct ToldRefreshes {
    inner: parking_lot::Mutex<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    timeline: Option<Timeline>,
    /// Frames were wanted lately: told until then.
    wanted_until: Option<Instant>,
    /// The app goes on telling them (its last telling was answered so).
    telling: bool,
}

impl ToldRefreshes {
    /// A refresh was told at `now`: the next comes at `next`, `period` after the one before it.
    /// Whether the app is to go on telling them.
    pub(crate) fn told(&self, next: Instant, period: Duration, now: Instant) -> bool {
        let mut inner = self.inner.lock();
        inner.timeline = Some(Timeline { latch: next, period, told: now });
        inner.telling = inner.wanted_until.is_some_and(|until| now < until);
        inner.telling
    }

    /// [`ToldRefreshes::told`] from the app's clock: the refresh that called came at `at_ms` and
    /// the next comes at `next_ms`, on the clock that reads `now_ms` at `now` (none: it can't be
    /// read here, and nothing is told). Times past belief tell nothing either.
    pub(crate) fn told_on_clock(&self, at_ms: f64, next_ms: f64, now_ms: Option<f64>, now: Instant) -> bool {
        match now_ms.and_then(|now_ms| on_clock(at_ms, next_ms, now_ms, now)) {
            Some((next, period)) => self.told(next, period, now),
            None => self.wanted(now),
        }
    }

    /// The refreshes as last told, while the app goes on telling them (else none: see the module's
    /// notes). `drawing`: a frame is wanted at `now`, so they are wanted for a while yet.
    pub(crate) fn timeline(&self, drawing: bool, now: Instant) -> Option<Timeline> {
        let mut inner = self.inner.lock();
        if drawing {
            inner.wanted_until = Some(now + KEEP_TELLING);
        }
        inner.timeline.filter(|_| inner.telling)
    }

    /// Whether the refreshes are wanted at `now`.
    fn wanted(&self, now: Instant) -> bool {
        self.inner.lock().wanted_until.is_some_and(|until| now < until)
    }
}

/// When the refresh told as `next_ms` comes, and the time between refreshes, from the clock that
/// reads `now_ms` at `now`; none if they can't be believed.
fn on_clock(at_ms: f64, next_ms: f64, now_ms: f64, now: Instant) -> Option<(Instant, Duration)> {
    let period = next_ms - at_ms;
    let ahead = next_ms - now_ms;
    let within = BELIEVED_WITHIN.as_secs_f64() * 1000.0;
    if !(period.is_finite() && ahead.is_finite() && period > 0.0 && period <= within && ahead.abs() <= within) {
        return None;
    }
    let next = if ahead >= 0.0 {
        now.checked_add(Duration::from_secs_f64(ahead / 1000.0))?
    } else {
        now.checked_sub(Duration::from_secs_f64(-ahead / 1000.0))?
    };
    Some((next, Duration::from_secs_f64(period / 1000.0)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pacing::Pacer;

    fn ms(v: f64) -> Duration {
        Duration::from_secs_f64(v / 1000.0)
    }

    /// The display link's times, on its own clock, become the next refresh and the time between
    /// two on the core's: a 60 Hz iPad's link calling 2 ms after its refresh. Times that can't be
    /// (none, backwards, seconds away) tell nothing.
    #[test]
    fn the_links_times_are_read_on_the_cores_clock() {
        let now = Instant::now() + Duration::from_secs(5);
        let (next, period) = on_clock(1000.0, 1000.0 + 1000.0 / 60.0, 1002.0, now).unwrap();
        assert!(next.duration_since(now).abs_diff(ms(1000.0 / 60.0 - 2.0)) < ms(0.001));
        assert!(period.abs_diff(ms(1000.0 / 60.0)) < ms(0.001));
        // a callback that came late, after the refresh it told
        let (next, _) = on_clock(1000.0, 1016.0, 1020.0, now).unwrap();
        assert!(now.duration_since(next).abs_diff(ms(4.0)) < ms(0.001));
        for (at, next, clock) in [
            (1000.0, 1000.0, 1002.0),
            (1016.0, 1000.0, 1002.0),
            (1000.0, 1016.0, 9000.0),
            (1000.0, 4000.0, 1002.0),
            (f64::NAN, 1016.0, 1002.0),
            (1000.0, f64::INFINITY, 1002.0),
        ] {
            assert!(on_clock(at, next, clock, now).is_none(), "{at} {next} {clock}");
        }
        let told = ToldRefreshes::default();
        assert!(told.timeline(true, now).is_none());
        // (no clock to read them on: nothing told, but still wanted)
        assert!(told.told_on_clock(1000.0, 1016.0, None, now));
        assert!(told.timeline(false, now).is_none());
        assert!(told.told_on_clock(1000.0, 1016.0, Some(1002.0), now));
        assert_eq!(told.timeline(false, now).map(|t| t.latch), Some(now + ms(14.0)));
    }

    /// The link is told to go on while frames are wanted and for two seconds after the last, then
    /// to stop; stopped, no timeline is given (frames aren't held for refreshes that don't come)
    /// until it tells again.
    #[test]
    fn the_link_rests_once_no_frame_is_wanted_and_frames_go_untimed_meanwhile() {
        let t0 = Instant::now() + Duration::from_secs(5);
        let period = ms(1000.0 / 60.0);
        let told = ToldRefreshes::default();
        // never wanted: the first telling is the last
        assert!(!told.told(t0 + period, period, t0));
        assert!(told.timeline(false, t0).is_none());
        // a frame wanted: told on, and its timeline given, fresh
        assert!(told.timeline(true, t0).is_none(), "not until it tells again");
        assert!(told.told(t0 + period, period, t0 + ms(1.0)));
        let timeline = told.timeline(true, t0 + ms(2.0)).unwrap();
        assert_eq!((timeline.latch, timeline.period), (t0 + period, period));
        assert!(timeline.fresh(t0 + ms(2.0)));
        // wanted last at 2 ms: still told at 2 s, not after
        assert!(told.told(t0 + ms(2000.0), period, t0 + ms(1990.0)));
        assert!(told.timeline(false, t0 + ms(1991.0)).is_some());
        assert!(!told.told(t0 + ms(2020.0), period, t0 + ms(2003.0)));
        assert!(told.timeline(false, t0 + ms(2004.0)).is_none(), "the link rests");
        // a touch starts it again: wanted, then told
        assert!(told.timeline(true, t0 + ms(3000.0)).is_none());
        assert!(told.told(t0 + ms(3016.0), period, t0 + ms(3001.0)));
        assert!(told.timeline(true, t0 + ms(3002.0)).is_some());
    }

    /// Timed to a 60 Hz link, a frame that takes 4 ms is begun 5.5 ms before each refresh, one a
    /// refresh: the pen's samples of the 11 ms before are in it, where a frame begun as the
    /// refresh passed left them a refresh older.
    #[test]
    fn frames_timed_to_the_link_begin_just_before_each_refresh() {
        let t0 = Instant::now() + Duration::from_secs(5);
        let period = ms(1000.0 / 60.0);
        let told = ToldRefreshes::default();
        let _ = told.timeline(true, t0);
        assert!(told.told(t0 + period, period, t0));
        let mut pacer = Pacer::default();
        let mut now = t0;
        for i in 1..=4u32 {
            let timeline = told.timeline(true, now).unwrap();
            let plan = pacer.plan(&timeline, now);
            assert_eq!(plan.latch, t0 + period * i, "one frame a refresh");
            assert_eq!(plan.begin, plan.latch - ms(5.5));
            pacer.sent(&timeline, plan, plan.begin, plan.begin + ms(4.0));
            // (the link tells the next as each refresh passes)
            now = plan.latch + ms(0.5);
            assert!(told.told(plan.latch + period, period, now));
        }
    }
}
