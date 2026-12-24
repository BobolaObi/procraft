//! How big the interface shows beside what is measured: a number, which a plugin gives or nothing
//! does (1). The canvas, brushes and gestures don't follow it, only what the interface draws: see
//! [`crate::CanvasSession::set_interface_size`].

use crate::InterfacePart;

/// The least the interface can be used in either way (points): a small phone's 360 at 125%. In less
/// than a panel or a dialog was measured for, it is drawn as big as fits, its lists scroll and the
/// top bar draws together; under this, not even that is in reach.
const LEAST: f32 = 288.0;

/// The most the interface may show at in a window `width` × `height` points at 1: as far as it can
/// be used, so a plugin can't push its own Turn off out of reach. A window with less than that shows
/// as measured.
pub(crate) fn most_for(width: f32, height: f32) -> f32 {
    (width.min(height) / LEAST).max(1.0)
}

/// As big as a slider sizes a part next to the rest: a part that has the room for that has no limit.
const MOST_PART: f32 = 1.5;
/// The top bar's height, the side bar's with its tracks at their shortest and the room under it, the
/// widest panel, what a floating window opens as and most menus are, the gap kept on both sides of
/// those, and the height a panel was measured to need (points).
const BAR: f32 = 44.0;
const SIDE_BAR: f32 = 284.0;
const PANEL_WIDTH: f32 = 440.0;
const WINDOW_WIDTH: f32 = 320.0;
const GAP: f32 = 12.0;
const PANEL_HEIGHT: f32 = 480.0;

/// How big each part of the interface may show next to the rest ([`InterfacePart`]'s order) for all of
/// it to fit a window `width` × `height` of the interface's points, itself shown `size` times as big as
/// measured: the top bar as wide as it is at its tightest (`bar_needs`), the side bar under that and
/// `drop`, the panels, windows and menus as wide as they are. What hasn't the room is drawn smaller
/// than the rest, down to its measured size. `asked` is what the plugins size each at; a part with the
/// room for more than it could ask has no limit ([`f32::MAX`]).
#[uniffi::export]
pub fn interface_parts_fit(width: f32, height: f32, drop: f32, bar_needs: f32, size: f32, asked: Vec<f32>) -> Vec<f32> {
    let least = if size > 1.0 { 1.0 / size } else { 1.0 };
    let asked = |part: InterfacePart| asked.get(part as usize).copied().filter(|a| a.is_finite()).unwrap_or(1.0);
    let fits = |part: InterfacePart, room: f32| {
        if room.is_nan() || room >= MOST_PART.max(asked(part)) { f32::MAX } else { room.max(least) }
    };
    let across = |wide: f32| (width - GAP * 2.0) / wide;
    let top_bar = fits(InterfacePart::TopBar, width / bar_needs);
    let under = height - drop - BAR * asked(InterfacePart::TopBar).min(top_bar);
    // (a window with the height a panel needs has it show as big as asked, its lists scrolling)
    let tall = if height < PANEL_HEIGHT { height / PANEL_HEIGHT } else { f32::MAX };
    vec![
        fits(InterfacePart::Floating, across(WINDOW_WIDTH)),
        fits(InterfacePart::Menus, across(WINDOW_WIDTH)),
        fits(InterfacePart::SideBar, under / SIDE_BAR),
        top_bar,
        fits(InterfacePart::Panels, across(PANEL_WIDTH).min(tall)),
    ]
}

#[cfg(test)]
mod tests {
    use procraft_engine::geom::Affine;
    use procraft_engine::view::View;

    use super::{interface_parts_fit, most_for};
    use crate::{CanvasSession, InterfacePart, PenSample, PointerKind, TransformTouch};

    /// A session shown 1:1 at twice the pixels a point, the interface at `size`, in a transform of
    /// a box from (100, 100) to (500, 500) whose corners move on their own.
    fn transforming(size: f32) -> std::sync::Arc<CanvasSession> {
        use procraft_engine::transform::{Transform, TransformMode};
        let s = CanvasSession::new(1024, 1024);
        s.set_display_scale(2.0);
        s.set_interface_size(size);
        {
            let mut st = s.shared.lock();
            st.view = Some(View::from_affine(Affine::IDENTITY));
            st.transform = Some(Transform::new(100.0, 100.0, 400.0, 400.0, Vec::new()));
            st.transform_mode = TransformMode::Distort;
        }
        s.set_touch_transforming(Some(TransformTouch { advanced_mesh: false }));
        s
    }

    fn at(x: f32, y: f32, ms: f64) -> Vec<PenSample> {
        vec![PenSample { x, y, pressure: 1.0, tilt: 0.0, orientation: 0.0, time_ms: ms, roll: 0.0 }]
    }

    fn corners(s: &CanvasSession) -> Vec<f32> {
        s.shared.lock().transform_box().map(|b| b.corners).unwrap_or_default()
    }

    /// A touch from `from` along x, through `way` pixels each time: a drag counts from where it
    /// was recognised.
    fn drag(s: &CanvasSession, (x, y): (f32, f32), way: &[f32]) {
        s.touch_down(1, PointerKind::Finger, at(x, y, 0.0));
        let mut ms = 0.0;
        let mut to = x;
        for step in way {
            ms += 16.0;
            to += step;
            s.touch_move(1, at(to, y, ms));
        }
        s.touch_up(1, at(to, y, ms + 16.0));
    }

    #[test]
    fn a_node_takes_a_touch_as_far_out_as_the_interface_shows_it() {
        // 85 pixels out from the top left corner: past its reach at 100%, in it at 125%
        let from = (40.0, 40.0);
        let way = [-31.0, -40.0];
        let s = transforming(1.0);
        let before = corners(&s);
        drag(&s, from, &way);
        let moved = corners(&s);
        assert_eq!(moved[2] - before[2], -40.0, "it moved the box, its top right corner too");

        let s = transforming(1.25);
        let before = corners(&s);
        drag(&s, from, &way);
        let moved = corners(&s);
        assert_eq!(moved[0] - before[0], -40.0, "the top left corner went with the touch");
        assert_eq!(moved[2], before[2], "the top right corner stayed");
    }

    #[test]
    fn how_far_a_touch_goes_before_it_drags_stays_as_it_is() {
        // the first step is past 15 points at twice the pixels a point, and short of them at 125% of
        // that: the second counts whole
        let s = transforming(1.25);
        let before = corners(&s);
        drag(&s, (300.0, 300.0), &[34.0, 10.0]);
        assert_eq!(corners(&s)[0] - before[0], 10.0);
    }

    #[test]
    fn a_crop_s_frame_takes_a_touch_as_far_out_as_the_interface_shows_it() {
        let width_after_drag = |size: f32| {
            let s = CanvasSession::new(1000, 1000);
            s.set_display_scale(2.0);
            s.set_interface_size(size);
            s.crop_begin();
            s.shared.lock().view = Some(View::from_affine(Affine::IDENTITY));
            // 62 pixels in from the top left corner: past its reach at 100%, in it at 125%
            s.crop_press(44.0, 44.0);
            s.crop_drag(144.0, 144.0);
            s.crop_release();
            s.crop_shown().unwrap().width
        };
        assert_eq!(width_after_drag(1.0), 1000.0, "it moved the frame whole");
        assert_eq!(width_after_drag(1.25), 900.0, "it took the corner");
    }

    #[test]
    fn a_size_that_is_no_size_is_left_out() {
        let s = CanvasSession::new(8, 8);
        for size in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            s.set_interface_size(size);
            assert_eq!(s.shared.lock().interface_size, 1.0, "{size}");
        }
    }

    #[test]
    fn a_part_with_no_room_for_its_size_is_drawn_as_big_as_fits() {
        const BAR_NEEDS: f32 = 260.0;
        let ones = || vec![1.0; 5];
        let at = |fits: &[f32], part: InterfacePart| fits[part as usize];
        // at 100% nothing is made smaller, on a phone or a tablet either way up
        for (w, h) in [(360.0, 780.0), (780.0, 360.0), (640.0, 1024.0), (1024.0, 640.0), (0.0, 0.0)] {
            assert!(interface_parts_fit(w, h, 0.0, BAR_NEEDS, 1.0, ones()).iter().all(|most| *most >= 1.0), "{w} {h}");
        }
        // a tablet upright at 125%: all of it has the room, the panels for no more than a little over
        let tablet = interface_parts_fit(512.0, 819.0, 0.0, BAR_NEEDS, 1.25, ones());
        assert!(tablet.iter().all(|most| *most > 1.0), "{tablet:?}");
        assert!((at(&tablet, InterfacePart::Panels) - 488.0 / 440.0).abs() < 1e-4);
        // on one whose bar draws no further together than the desktop's, the bar is a little smaller
        let wide_bar = interface_parts_fit(512.0, 384.0, 0.0, 558.0, 1.25, ones());
        assert!((at(&wide_bar, InterfacePart::TopBar) - 512.0 / 558.0).abs() < 1e-4);
        // a phone at 125%: the panels as big as at 100%, and lying down the side bar all but
        let phone = interface_parts_fit(288.0, 624.0, 0.0, BAR_NEEDS, 1.25, ones());
        assert_eq!(at(&phone, InterfacePart::Panels), 0.8);
        let lying = interface_parts_fit(624.0, 288.0, 0.0, BAR_NEEDS, 1.25, ones());
        assert!((at(&lying, InterfacePart::SideBar) - 244.0 / 284.0).abs() < 1e-4);
        assert_eq!(at(&lying, InterfacePart::Panels), 0.8);
        // whatever is asked and the window, no part is wider than that or goes under its measured size
        for (w, h) in [(288.0, 624.0), (512.0, 819.0), (624.0, 288.0), (819.0, 512.0), (1100.0, 800.0)] {
            for (asked, size) in [(0.5, 1.25), (1.5, 1.25), (1.5, 1.0), (2.0, 1.0)] {
                let fits = interface_parts_fit(w, h, 0.0, BAR_NEEDS, size, vec![asked; 5]);
                for (part, wide, gaps) in [
                    (InterfacePart::TopBar, BAR_NEEDS, 0.0),
                    (InterfacePart::Floating, 320.0, 24.0),
                    (InterfacePart::Menus, 320.0, 24.0),
                    (InterfacePart::Panels, 440.0, 24.0),
                ] {
                    let shown = at(&fits, part).min(asked);
                    assert!(
                        shown * wide + gaps <= w + 0.01 || shown * size <= 1.0001,
                        "{w} {asked} {size} {part:?}: {shown}"
                    );
                    assert!(shown * size >= asked.min(1.0) * 0.999, "{w} {asked} {size} {part:?}: {shown}");
                }
            }
        }
    }

    #[test]
    fn the_panels_keep_what_they_need() {
        assert_eq!(most_for(1280.0, 576.0), 2.0);
        // a tablet upright and a phone both ways have the room for 125%
        for (width, height) in [(640.0, 1024.0), (640.0, 480.0), (360.0, 780.0), (780.0, 360.0)] {
            assert!(most_for(width, height) >= 1.25, "{width} {height}");
        }
        assert_eq!(most_for(288.0, 800.0), 1.0);
        // less than they need, or a window not known yet, shows as measured
        assert_eq!(most_for(200.0, 400.0), 1.0);
        assert_eq!(most_for(0.0, 0.0), 1.0);
        assert_eq!(most_for(f32::NAN, f32::NAN), 1.0);
    }
}
