//! The interface on its way to a size a plugin's switch or choice gives it: all of it and each of its
//! parts, as smoothly as the bars hide and show, rather than there from one frame to the next.

use std::time::{Duration, Instant};

/// How long it takes, as the bars do to hide and show.
const GLIDE: Duration = Duration::from_millis(300);

/// How big all of the interface shows, and each part of it next to the rest (in
/// [`procraft_core::InterfacePart`]'s order).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sizes {
    pub all: f32,
    pub parts: [f32; 5],
}

impl Sizes {
    fn between(self, to: Self, t: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        let mut parts = to.parts;
        for (part, from) in parts.iter_mut().zip(self.parts) {
            *part = mix(from, *part);
        }
        Self { all: mix(self.all, to.all), parts }
    }
}

/// Where the interface's sizes are, between what they were and what the plugins say.
#[derive(Default)]
pub struct InterfaceGlide {
    /// As big as it showed last, and what it is going to (or is at).
    shown: Option<Sizes>,
    to: Option<Sizes>,
    /// Where it left from, and when, while it is on its way.
    left: Option<(Sizes, Instant)>,
    /// The window it was in, in the system's points.
    window: (f32, f32),
}

impl InterfaceGlide {
    /// A slider that sizes it is held, and has it: what is next said is there at once.
    pub fn hold(&mut self) {
        *self = Self { window: self.window, ..Self::default() };
    }

    /// The plugins say `said` for `window`: how big it shows `now`, and whether it is on its way (its
    /// last step too). At once in a window just changed, and if `at_once`; one that turns round goes
    /// on from where it is.
    pub fn step(&mut self, said: Sizes, window: (f32, f32), at_once: bool, now: Instant) -> (Sizes, bool) {
        let from = self.shown.filter(|_| self.window == window && !at_once);
        self.window = window;
        if at_once {
            self.left = None;
        }
        if self.to != Some(said) {
            self.left = from.filter(|from| *from != said).map(|from| (from, now));
            self.to = Some(said);
        }
        let Some((from, since)) = self.left else {
            self.shown = Some(said);
            return (said, false);
        };
        let t = (now.saturating_duration_since(since).as_secs_f32() / GLIDE.as_secs_f32()).min(1.0);
        let shown = if t < 1.0 { from.between(said, crate::transform::ease_in_out(t)) } else { said };
        if t >= 1.0 {
            self.left = None;
        }
        self.shown = Some(shown);
        (shown, true)
    }

    /// How big each part shows, while it is on its way.
    pub fn parts(&self) -> Option<[f32; 5]> {
        self.left.and(self.shown).map(|s| s.parts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: (f32, f32) = (1200.0, 800.0);

    fn sizes(all: f32, bar: f32) -> Sizes {
        Sizes { all, parts: [1.0, 1.0, 1.0, bar, 1.0] }
    }

    /// A switch that sizes the interface takes it there over some frames, each between the two sizes and
    /// further on than the last, and it ends exactly there.
    #[test]
    fn a_new_size_is_reached_on_the_way_and_exactly() {
        let (mut glide, start) = (InterfaceGlide::default(), Instant::now());
        let at = |ms: u64| start + Duration::from_millis(ms);
        assert_eq!(glide.step(sizes(1.0, 1.0), WINDOW, false, at(0)), (sizes(1.0, 1.0), false), "there as it opens");
        let mut last = 1.0;
        assert_eq!(glide.step(sizes(1.4, 0.8), WINDOW, false, at(10)).0, sizes(1.0, 1.0), "it leaves from where it is");
        for ms in [60, 160, 260] {
            let (shown, moving) = glide.step(sizes(1.4, 0.8), WINDOW, false, at(ms));
            assert!(moving && shown.all > last && shown.all < 1.4, "{ms} ms: {shown:?}");
            assert!(shown.parts[3] < 1.0 && shown.parts[3] > 0.8, "{ms} ms: {shown:?}");
            assert_eq!(glide.parts(), Some(shown.parts));
            last = shown.all;
        }
        assert_eq!(glide.step(sizes(1.4, 0.8), WINDOW, false, at(400)), (sizes(1.4, 0.8), true));
        assert_eq!(glide.step(sizes(1.4, 0.8), WINDOW, false, at(420)), (sizes(1.4, 0.8), false));
        assert_eq!(glide.parts(), None);
    }

    /// Switched back on its way, it goes on from where it is.
    #[test]
    fn one_switched_back_goes_on_from_where_it_is() {
        let (mut glide, start) = (InterfaceGlide::default(), Instant::now());
        let at = |ms: u64| start + Duration::from_millis(ms);
        glide.step(sizes(1.0, 1.0), WINDOW, false, at(0));
        glide.step(sizes(1.4, 1.0), WINDOW, false, at(0));
        let (half, _) = glide.step(sizes(1.4, 1.0), WINDOW, false, at(150));
        assert_eq!(glide.step(sizes(1.0, 1.0), WINDOW, false, at(150)).0, half);
        let (next, _) = glide.step(sizes(1.0, 1.0), WINDOW, false, at(200));
        assert!(next.all < half.all && next.all > 1.0, "{next:?}");
        assert_eq!(glide.step(sizes(1.0, 1.0), WINDOW, false, at(450)).0, sizes(1.0, 1.0));
    }

    /// Nothing is animated in a window just changed, nor after a slider that sizes it, nor when asked not to.
    #[test]
    fn a_new_window_and_a_slider_let_go_size_it_at_once() {
        let (mut glide, now) = (InterfaceGlide::default(), Instant::now());
        glide.step(sizes(1.0, 1.0), WINDOW, false, now);
        assert_eq!(glide.step(sizes(0.8, 1.0), (640.0, 480.0), false, now), (sizes(0.8, 1.0), false));
        assert_eq!(glide.step(sizes(1.2, 1.0), (640.0, 480.0), true, now), (sizes(1.2, 1.0), false));
        glide.hold();
        assert_eq!(glide.step(sizes(1.4, 1.0), (640.0, 480.0), false, now), (sizes(1.4, 1.0), false));
    }
}
