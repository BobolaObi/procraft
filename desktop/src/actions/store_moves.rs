//! How the plugin store's window, its pages and its pictures come and go: as the app's own do, turned
//! back on their way from where they are.

use egui::{Pos2, Rect, Vec2};

use crate::look::{cubic_bezier, spring};
use crate::transform::ease_in_out;

/// A frame's time, seconds; `still`: everything is where it ends at once (the tests that look at that).
#[derive(Clone, Copy, Default)]
pub(super) struct Clock {
    pub now: f64,
    pub still: bool,
}

/// How something comes, or goes: for how long, seconds, and along what curve.
type Pace = (f32, fn(f32) -> f32);

/// A full-screen page sliding up, and back down.
pub(super) const SHEET_UP: Pace = (0.5, |t| spring(0.5, 1.0, 0.0, t));
pub(super) const SHEET_DOWN: Pace = (0.3, ease_in_out);
/// A page pushed in, and going back.
pub(super) const PAGE: Pace = (super::PAGE_SLIDE_S, |t| cubic_bezier(0.25, 0.1, 0.25, 1.0, t));
/// A picture growing from its page, and back into its place, as an artwork opens and closes.
pub(super) const PICTURE_OPEN: Pace = (0.4, ease_in_out);
pub(super) const PICTURE_CLOSE: Pace = (0.5, ease_in_out);

/// How far something that comes and goes is: 0 gone, 1 there. Turned back on its way, it goes on from where it is.
#[derive(Clone, Copy, Default)]
pub(super) struct Along {
    on: bool,
    from: f32,
    since: f64,
    at: f32,
}

impl Along {
    /// How far it is at `clock`, on its way to being there (`on`) at the first pace or gone at the second.
    pub fn toward(&mut self, on: bool, clock: Clock, (comes, goes): (Pace, Pace)) -> f32 {
        if on != self.on {
            *self = Self { on, from: self.at, since: clock.now, at: self.at };
        }
        let end = if on { 1.0 } else { 0.0 };
        let (seconds, curve) = if on { comes } else { goes };
        let t = (clock.now - self.since) as f32 / seconds;
        self.at = if clock.still || t >= 1.0 { end } else { self.from + (end - self.from) * curve(t.max(0.0)) };
        self.at
    }

    pub fn at(&self) -> f32 {
        self.at
    }

    /// On its way still.
    pub fn moving(&self) -> bool {
        self.at != if self.on { 1.0 } else { 0.0 }
    }
}

/// How much of a fade in that began at `since` shows, and of what it takes the place of: that goes first.
pub(super) fn crossfade(since: f64, clock: Clock) -> (f32, f32) {
    if clock.still {
        return (1.0, 0.0);
    }
    let t = (clock.now - since) as f32;
    let part = |seconds: f32| ease_in_out((t / seconds).clamp(0.0, 1.0));
    (part(super::TAB_IN_S), 1.0 - part(super::TAB_OUT_S))
}

/// How far `p` is from `a` to `b`, 0 to 1.
fn part(p: f32, a: f32, b: f32) -> f32 {
    ((p - a) / (b - a)).clamp(0.0, 1.0)
}

/// How opaque a card of the list is with the page `p` of the way in, in the list `beside` it or in the one over
/// the whole window: what `both` show gives way to the other as they go together, what only one shows fades.
pub(super) fn card_shows(p: f32, beside: bool, both: bool) -> f32 {
    match (beside, both) {
        (true, true) => part(p, 0.0, 0.35),
        (true, false) => part(p, 0.4, 0.9),
        (false, true) => 1.0 - part(p, 0.15, 0.5),
        (false, false) => 1.0 - part(p, 0.0, 0.35),
    }
}

/// How far from its place `here` a card is drawn, `left` (1 to 0) of the way to it from `there`, if both are in sight.
pub(super) fn card_shift(here: Rect, there: Option<Rect>, left: f32) -> Vec2 {
    there.map_or(Vec2::ZERO, |there| (there.min - here.min) * left)
}

pub(super) fn between(a: Pos2, b: Pos2, t: f32) -> Pos2 {
    a + (b - a) * t
}

pub(super) fn rect_between(a: Rect, b: Rect, t: f32) -> Rect {
    Rect::from_min_max(between(a.min, b.min, t), between(a.max, b.max, t))
}

#[cfg(test)]
mod tests {
    use egui::{pos2, vec2};

    use super::*;

    const PACES: (Pace, Pace) = (SHEET_UP, SHEET_DOWN);

    fn at(now: f64) -> Clock {
        Clock { now, still: false }
    }

    #[test]
    fn it_comes_and_goes_and_turns_back_from_where_it_is() {
        let mut window = Along::default();
        assert_eq!(window.toward(false, at(5.0), PACES), 0.0);
        assert!(!window.moving());
        assert_eq!(window.toward(true, at(10.0), PACES), 0.0);
        assert!(window.moving());
        let half = window.toward(true, at(10.1), PACES);
        assert!(half > 0.1 && half < 0.95, "{half}");
        // closed on its way: no jump, and gone in the time it takes to go
        assert_eq!(window.toward(false, at(10.1), PACES), half);
        let later = window.toward(false, at(10.2), PACES);
        assert!(later < half && later > 0.0, "{later}");
        // opened again before it was gone
        assert_eq!(window.toward(true, at(10.2), PACES), later);
        assert_eq!(window.toward(true, at(10.7), PACES), 1.0);
        assert!(!window.moving());
        // the tests that look at where it ends
        assert_eq!(window.toward(false, Clock { now: 10.7, still: true }, PACES), 0.0);
    }

    #[test]
    fn a_card_in_both_lists_is_seen_all_the_way_and_ends_whole_in_one() {
        for both in [true, false] {
            assert_eq!((card_shows(0.0, false, both), card_shows(0.0, true, both)), (1.0, 0.0));
            assert_eq!((card_shows(1.0, false, both), card_shows(1.0, true, both)), (0.0, 1.0));
        }
        for i in 0..=20 {
            let p = i as f32 / 20.0;
            assert!(card_shows(p, false, true).max(card_shows(p, true, true)) > 0.4, "{p}");
        }
        // it goes from the one place to the other, straight
        let (wide, beside) = (
            Rect::from_min_size(pos2(500.0, 200.0), vec2(300.0, 150.0)),
            Rect::from_min_size(pos2(100.0, 600.0), vec2(320.0, 140.0)),
        );
        for p in [0.0, 0.25, 0.5, 1.0] {
            let from = wide.min + card_shift(wide, Some(beside), p);
            let to = beside.min + card_shift(beside, Some(wide), 1.0 - p);
            assert!((from - to).length() < 1e-3, "{p}: {from:?} {to:?}");
        }
        assert_eq!(card_shift(wide, None, 0.5), Vec2::ZERO);
    }
}
