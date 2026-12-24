//! Slider look: the side bar's size and opacity sliders as see-through, frosted glass, the canvas
//! behind them blurred and showing through as much as its Opacity says. Off, they're as the app
//! has them. In a colour of their own too, if one likes.
//!
//! It answers the `slider_look` hook.

use crate::{
    CONTROLS, FROSTED, SLIDER_BRIGHTNESS as BRIGHTNESS, SLIDER_COLOURED as COLOURED, SLIDER_HUE as HUE,
    SLIDER_LOOK as FEATURE, SLIDER_OPACITY as OPACITY, SLIDER_SATURATION as SATURATION, rgb,
};

/// What the slider look's hook asks: the tracks' opacity, whether what is behind is frosted, and
/// their colour.
const ASKED_OPACITY: i32 = 0;
const ASKED_FROSTED: i32 = 1;
const ASKED_COLOUR: i32 = 2;

/// The tracks' look, `what` of it (0 to 1; their colour as 0xRRGGBB); below 0 for what it doesn't know, or with its switch
/// off, left as it is.
#[unsafe(no_mangle)]
pub extern "C" fn procraft_slider_look(what: i32) -> f32 {
    if !CONTROLS.on(FEATURE) {
        return -1.0;
    }
    match what {
        ASKED_OPACITY => {
            let v = CONTROLS.get(OPACITY);
            if v.is_nan() { -1.0 } else { v.clamp(0.0, 1.0) }
        }
        ASKED_FROSTED => {
            if CONTROLS.on(FROSTED) {
                1.0
            } else {
                0.0
            }
        }
        // (every colour is a whole number a float holds)
        ASKED_COLOUR if CONTROLS.on(COLOURED) => {
            rgb(CONTROLS.get(HUE), CONTROLS.get(SATURATION), CONTROLS.get(BRIGHTNESS)) as f32
        }
        _ => -1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::procraft_control;

    #[test]
    fn the_tracks_show_through_as_its_controls_say_and_what_it_doesn_t_know_is_left() {
        let _turn = crate::fresh(FEATURE);
        // as it starts: a third opaque, frosted
        assert_eq!(procraft_slider_look(ASKED_OPACITY), 0.35);
        assert_eq!(procraft_slider_look(ASKED_FROSTED), 1.0);
        // (their colour the app's own until its switch is on)
        for what in [ASKED_COLOUR, 3, -1, 99] {
            assert!(procraft_slider_look(what) < 0.0, "{what}");
        }
        procraft_control(OPACITY as i32, 2.0);
        assert_eq!(procraft_slider_look(ASKED_OPACITY), 1.0, "kept to its range");
        procraft_control(OPACITY as i32, 0.1);
        procraft_control(FROSTED as i32, 0.0);
        assert_eq!((procraft_slider_look(ASKED_OPACITY), procraft_slider_look(ASKED_FROSTED)), (0.1, 0.0));
    }

    #[test]
    fn the_tracks_take_a_colour_of_their_own_while_its_switch_is_on() {
        let _turn = crate::fresh(FEATURE);
        for (at, value) in [(HUE, 0.0), (SATURATION, 1.0), (BRIGHTNESS, 1.0)] {
            procraft_control(at as i32, value);
        }
        assert_eq!(procraft_slider_look(ASKED_COLOUR), -1.0);
        procraft_control(COLOURED as i32, 1.0);
        assert_eq!(procraft_slider_look(ASKED_COLOUR), 0xFF0000 as f32);
        procraft_control(SATURATION as i32, 0.0);
        assert_eq!(procraft_slider_look(ASKED_COLOUR), 0xFFFFFF as f32);
        assert_eq!(procraft_slider_look(ASKED_OPACITY), 0.35, "as opaque as it was");
        procraft_control(FEATURE as i32, 0.0);
        assert_eq!(procraft_slider_look(ASKED_COLOUR), -1.0);
    }

    #[test]
    fn with_its_switch_off_the_sliders_are_the_app_s_own() {
        let _turn = crate::fresh(FEATURE);
        assert_eq!((procraft_slider_look(ASKED_OPACITY), procraft_slider_look(ASKED_FROSTED)), (0.35, 1.0));
        procraft_control(FEATURE as i32, 0.0);
        for what in [ASKED_OPACITY, ASKED_FROSTED] {
            assert!(procraft_slider_look(what) < 0.0, "{what}");
        }
        procraft_control(FEATURE as i32, 1.0);
        assert_eq!((procraft_slider_look(ASKED_OPACITY), procraft_slider_look(ASKED_FROSTED)), (0.35, 1.0));
    }
}
