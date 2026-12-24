//! The `colour` control: a colour of a plugin's picked on the app's own colour wheel, standing for the
//! three sliders of it that hold the colour (so what they were set to stays, under the keys it was
//! kept by), and where the wheel opens beside its swatch, one rule for every app.

use std::collections::HashSet;

use super::{PluginControl, PluginSlider};
use crate::{ColourModel, colour_model_rgb};

/// A colour someone picks on the app's colour wheel (interface 25). It keeps no value of its own: it
/// stands for three of the plugin's sliders, which hold the colour, and which its card then leaves
/// out. Each as it is now, to show and to keep.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PluginColour {
    pub key: String,
    pub label: String,
    /// 0 to 360 degrees.
    pub hue: PluginSlider,
    /// 0 to 1, or a range within it, as the brightness is.
    pub saturation: PluginSlider,
    pub brightness: PluginSlider,
}

impl PluginColour {
    pub(crate) fn sliders(&self) -> [&PluginSlider; 3] {
        [&self.hue, &self.saturation, &self.brightness]
    }

    /// The colour `key` standing for the sliders of `controls` kept under `parts` (hue, saturation
    /// and brightness), if each is there once, in degrees and in shares.
    pub(crate) fn of(
        key: String,
        label: String,
        parts: [String; 3],
        controls: &[PluginControl],
    ) -> Option<PluginColour> {
        let slider = |key: &str, most: f32| {
            controls.iter().find_map(|c| match c {
                PluginControl::Slider { control }
                    if control.key == key && control.least >= 0.0 && control.most <= most =>
                {
                    Some(control.clone())
                }
                _ => None,
            })
        };
        let [hue, saturation, brightness] = parts;
        if hue == saturation || hue == brightness || saturation == brightness {
            return None;
        }
        let whole_circle = |s: &PluginSlider| s.least == 0.0 && s.most == 360.0;
        Some(PluginColour {
            key,
            label,
            hue: slider(&hue, 360.0).filter(whole_circle)?,
            saturation: slider(&saturation, 1.0)?,
            brightness: slider(&brightness, 1.0)?,
        })
    }
}

/// `controls` with each colour's sliders as they are now.
pub(super) fn colours_as_set(controls: &[PluginControl]) -> Vec<PluginControl> {
    let mut set = controls.to_vec();
    for control in &mut set {
        let PluginControl::Colour { control } = control else { continue };
        let control = &mut **control;
        for part in [&mut control.hue, &mut control.saturation, &mut control.brightness] {
            let now = controls.iter().find_map(|c| match c {
                PluginControl::Slider { control } if control.key == part.key => Some(control),
                _ => None,
            });
            if let Some(now) = now {
                part.clone_from(now);
            }
        }
    }
    set
}

/// The keys of the sliders the colours among `controls` stand for: a card leaves them out.
pub(super) fn stood_for(controls: &[PluginControl]) -> HashSet<String> {
    let colours = controls.iter().filter_map(|c| match c {
        PluginControl::Colour { control } => Some(control),
        _ => None,
    });
    colours.flat_map(|c| c.sliders().map(|s| s.key.clone())).collect()
}

/// `controls` as a card shows them: each colour as it is now, in place of its sliders.
pub(super) fn card_rows(controls: &[PluginControl]) -> Vec<PluginControl> {
    let stood = stood_for(controls);
    let mut rows = colours_as_set(controls);
    rows.retain(|c| !stood.contains(c.key()));
    rows
}

/// `colour` as it is now, 0xRRGGBB, for its swatch.
#[uniffi::export]
pub fn plugin_colour_rgb(colour: PluginColour) -> u32 {
    colour_model_rgb(ColourModel::Hsb, colour.hue.value / 360.0, colour.saturation.value, colour.brightness.value)
}

/// The nearest `colour` can be to a `hue`, `saturation` and `brightness` (0 to 1 each, as the
/// pickers have them): in that order, for a picker to show where it stands.
#[uniffi::export]
pub fn plugin_colour_within(colour: PluginColour, hue: f32, saturation: f32, brightness: f32) -> Vec<f32> {
    let kept = |v: f32, s: &PluginSlider| if v.is_finite() { v.max(s.least).min(s.most) } else { s.value };
    let hue = if hue.is_finite() { hue.clamp(0.0, 1.0) } else { colour.hue.value / 360.0 };
    vec![hue, kept(saturation, &colour.saturation), kept(brightness, &colour.brightness)]
}

/// Which side of its swatch a colour wheel opens on, its arrow pointing back at the swatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ColourWheelSide {
    Above,
    Below,
    /// Over the swatch, no arrow: the window has room on neither side.
    Over,
}

/// Where a colour wheel opens (window points): its left edge, its arrow's tip from there, its side,
/// and its top where it goes over the swatch.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct ColourWheelPlace {
    pub left: f32,
    pub tip: f32,
    pub side: ColourWheelSide,
    pub top: f32,
}

/// How near the window's edges a colour wheel comes, and its arrow to its own corners.
const WHEEL_MARGIN: f32 = 8.0;
const WHEEL_TIP: f32 = 26.0;

/// Where a colour wheel `width` wide and at most `height` tall opens for the swatch whose middle is at
/// `x` and which reaches from `top` to `bottom`, in a window `window_width` by `window_height`: above
/// it where there is room, else under it, else over it, kept in the window.
#[uniffi::export]
pub fn colour_wheel_place(
    x: f32,
    top: f32,
    bottom: f32,
    width: f32,
    height: f32,
    window_width: f32,
    window_height: f32,
) -> ColourWheelPlace {
    // (no less than the margin in a window too small for it)
    let within = |v: f32, most: f32| v.min(most).max(WHEEL_MARGIN);
    let left = within(x - width / 2.0, window_width - WHEEL_MARGIN - width);
    let side = if top - height >= WHEEL_MARGIN {
        ColourWheelSide::Above
    } else if bottom + height <= window_height - WHEEL_MARGIN {
        ColourWheelSide::Below
    } else {
        ColourWheelSide::Over
    };
    ColourWheelPlace {
        left,
        tip: (x - left).min(width - WHEEL_TIP).max(WHEEL_TIP),
        side,
        top: within((top + bottom - height) / 2.0, window_height - WHEEL_MARGIN - height),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slider(key: &str, least: f32, most: f32, step: f32, value: f32) -> PluginSlider {
        PluginSlider {
            key: key.to_owned(),
            label: key.to_owned(),
            least,
            most,
            step,
            value,
            starts: value,
            shown_times: 1.0,
            unit: String::new(),
            at_least: None,
            names: Vec::new(),
            live: true,
            lifts: false,
            resets_to: None,
        }
    }

    fn colour() -> PluginColour {
        PluginColour {
            key: "c".to_owned(),
            label: "Colour".to_owned(),
            hue: slider("h", 0.0, 360.0, 1.0, 120.0),
            saturation: slider("s", 0.0, 1.0, 0.01, 1.0),
            brightness: slider("b", 0.4, 1.0, 0.01, 0.5),
        }
    }

    #[test]
    fn a_colour_shows_as_its_sliders_have_it_and_goes_no_further_than_they_do() {
        assert_eq!(plugin_colour_rgb(colour()), 0x00_8000);
        assert_eq!(plugin_colour_within(colour(), 0.25, 0.3, 0.1), [0.25, 0.3, 0.4]);
        assert_eq!(plugin_colour_within(colour(), 2.0, -1.0, 9.0), [1.0, 0.0, 1.0]);
        // what isn't a number leaves it where it is
        assert_eq!(plugin_colour_within(colour(), f32::NAN, f32::NAN, f32::NAN), [120.0 / 360.0, 1.0, 0.5]);
    }

    #[test]
    fn a_colour_stands_for_three_sliders_of_the_right_ranges() {
        let list = |s: PluginSlider| {
            let c = colour();
            [c.hue, c.brightness, s].map(|control| PluginControl::Slider { control })
        };
        let of = |s: PluginSlider, keys: [&str; 3]| {
            PluginColour::of("c".to_owned(), "Colour".to_owned(), keys.map(str::to_owned), &list(s))
        };
        let good = || slider("s", 0.0, 1.0, 0.01, 1.0);
        assert_eq!(of(good(), ["h", "s", "b"]), Some(colour()));
        assert_eq!(of(slider("s", 0.0, 100.0, 1.0, 1.0), ["h", "s", "b"]), None, "a saturation in percent");
        assert_eq!(of(good(), ["s", "h", "b"]), None, "a hue that isn't degrees");
        assert_eq!(of(good(), ["h", "b", "b"]), None, "one slider twice");
        assert_eq!(of(good(), ["h", "s", "none"]), None);
    }

    #[test]
    fn a_wheel_opens_above_its_swatch_or_under_it_or_over_it_and_stays_in_the_window() {
        let at = |x, y: f32, w, h| colour_wheel_place(x, y - 14.0, y + 14.0, 260.0, 396.0, w, h);
        let wide = at(350.0, 700.0, 1200.0, 800.0);
        assert_eq!((wide.side, wide.left, wide.tip), (ColourWheelSide::Above, 220.0, 130.0));
        assert_eq!(at(350.0, 200.0, 1200.0, 800.0).side, ColourWheelSide::Below);
        // the smallest window the desktop opens: over the row, in the window
        let small = at(350.0, 240.0, 640.0, 480.0);
        assert_eq!((small.side, small.top), (ColourWheelSide::Over, 42.0));
        // against an edge the arrow still points at the swatch, but never out of a corner
        let edge = at(1150.0, 700.0, 1200.0, 800.0);
        assert_eq!((edge.left, edge.tip), (932.0, 218.0));
        assert_eq!(at(1195.0, 700.0, 1200.0, 800.0).tip, 234.0);
        for w in [200.0, 280.0, 400.0, 900.0] {
            for h in [200.0, 420.0, 700.0] {
                for x in [0.0, w / 2.0, w] {
                    for y in [20.0, h / 2.0, h - 20.0] {
                        let place = at(x, y, w, h);
                        assert!(place.left >= 8.0 && (place.left + 260.0 <= w - 8.0 || w < 276.0), "{w} {x}");
                        assert!(place.top >= 8.0 && (place.top + 396.0 <= h - 8.0 || h < 412.0), "{h} {y}");
                        assert!((26.0..=234.0).contains(&place.tip), "{w} {x}");
                    }
                }
            }
        }
    }
}
