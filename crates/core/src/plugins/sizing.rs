//! The interface's size, or one part's, as a slider on a plugin's card is dragged: a number of the
//! interface's own that follows the finger smoothly, while the plugin that sizes it is told once, as
//! the slider is let go. What size each place on the slider gives is asked of the plugin as the drag
//! begins, so nothing here knows which plugin it is.

use std::sync::{Arc, Mutex};

use super::{InterfacePart, PluginControl, PluginSlider, Plugins};

/// How many places along a slider its sizes are asked at; between two, it is that far between them.
const PLACES: usize = 101;
/// How fast the size shown catches up with the finger (1/s): 95 % of the way in 130 ms, and never past it.
const PACE: f32 = 36.0;
/// The longest a frame counts as (s): after a slow one the size goes on from where it was seen.
const LONGEST_FRAME: f32 = 1.0 / 30.0;
/// As near to where it is going as counts as there: a quarter of a pixel in a thousand.
const NEAR: f32 = 0.000_25;

const PARTS: [InterfacePart; 5] = [
    InterfacePart::Floating,
    InterfacePart::Menus,
    InterfacePart::SideBar,
    InterfacePart::TopBar,
    InterfacePart::Panels,
];

/// A drag of a slider that sizes the interface: see [`Plugins::size_drag`].
#[derive(uniffi::Object)]
pub struct SizeDrag {
    part: Option<InterfacePart>,
    slider: PluginSlider,
    sizes: Vec<f32>,
    going: Mutex<Going>,
}

/// The size shown, how fast it is changing (1/s), and where it is going.
struct Going {
    shown: f32,
    speed: f32,
    goal: f32,
}

impl Going {
    /// `seconds` on: a spring drawn to the goal, damped so it just doesn't pass it.
    fn go(&mut self, seconds: f32) {
        let dt = if seconds.is_finite() { seconds.clamp(0.0, LONGEST_FRAME) } else { 0.0 };
        let off = self.shown - self.goal;
        let pull = (self.speed + PACE * off) * dt;
        let fade = (-PACE * dt).exp();
        let now = (off + pull) * fade;
        self.speed = (self.speed - PACE * pull) * fade;
        self.shown = self.goal + now;
        // the goal turned back under it, or as good as there
        if now * off < 0.0 || (now.abs() < NEAR && self.speed.abs() < NEAR * PACE) {
            self.shown = self.goal;
            self.speed = 0.0;
        }
    }
}

#[uniffi::export]
impl SizeDrag {
    /// The part of the interface it sizes; none for the whole.
    pub fn part(&self) -> Option<InterfacePart> {
        self.part
    }

    /// The slider is at `value` now: where the size is going.
    pub fn aim(&self, value: f32) {
        let goal = self.size_at(value);
        self.going().goal = goal;
    }

    /// The size to show `seconds` after the last asked for.
    pub fn shown(&self, seconds: f32) -> f32 {
        let mut going = self.going();
        going.go(seconds);
        going.shown
    }

    /// Whether the size shown is where the slider has it.
    pub fn there(&self) -> bool {
        let going = self.going();
        going.shown == going.goal
    }

    /// Where the slider is `along` (0..1) its way: on no step, only to a tenth of a percent. It ends
    /// where the window has room for no more, rather than at a size it doesn't give.
    pub fn value_at(&self, along: f32) -> f32 {
        let along = along.clamp(0.0, 1.0).min(gives_until(&self.sizes));
        self.slider.finely(self.slider.least + along * (self.slider.most - self.slider.least))
    }
}

impl SizeDrag {
    fn going(&self) -> std::sync::MutexGuard<'_, Going> {
        self.going.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn size_at(&self, value: f32) -> f32 {
        size_among(&self.sizes, super::plugin_slider_along(self.slider.clone(), value))
    }
}

/// The size `along` (0..1) `sizes`, evenly spaced; 1 with none.
fn size_among(sizes: &[f32], along: f32) -> f32 {
    let place = along.clamp(0.0, 1.0) * sizes.len().saturating_sub(1) as f32;
    let before = place.floor() as usize;
    let here = sizes.get(before).copied().unwrap_or(1.0);
    let next = sizes.get(before + 1).copied().unwrap_or(here);
    here + (next - here) * (place - before as f32)
}

/// How far along (0..1) `sizes`, evenly spaced, is the first of the biggest.
fn gives_until(sizes: &[f32]) -> f32 {
    let most = sizes.iter().copied().fold(0.0, f32::max);
    let first = sizes.iter().position(|size| *size >= most).unwrap_or(0);
    if sizes.len() > 1 { first as f32 / (sizes.len() - 1) as f32 } else { 1.0 }
}

impl PluginSlider {
    /// `value` kept to the range, a tenth of a step fine; on a step, exactly what that is, and between
    /// two the number it reads as (0.873, at 87.3 %).
    fn finely(&self, value: f32) -> f32 {
        let (least, most) = (f64::from(self.least), f64::from(self.most));
        let fine = f64::from(self.step) / 10.0;
        let kept = f64::from(value).max(least).min(most);
        let on = self.stepped(value);
        if fine <= 0.0 || (kept - f64::from(on)).abs() < fine / 2.0 {
            return on;
        }
        let at = least + ((kept - least) / fine).round() * fine;
        ((at * 1e6).round() / 1e6).min(most) as f32
    }

    /// A value kept from before: on a step, or finer where a size was let go between two
    /// ([`Plugins::set_size`]): a live slider of whole percents.
    pub(super) fn as_kept(&self, value: f32) -> f32 {
        let percents =
            self.live && self.names.is_empty() && self.unit == "%" && (self.step * self.shown_times - 1.0).abs() < 1e-3;
        if percents { self.finely(value) } else { self.stepped(value) }
    }
}

#[uniffi::export]
impl Plugins {
    /// A drag of `slider` about to begin, if it sizes the interface or a part of it in a window
    /// `width` × `height` points at 1: what the size shown goes by until the slider is let go
    /// ([`Self::set_size`]). None if it moves something else, or nothing.
    pub fn size_drag(&self, slider: PluginSlider, width: f32, height: f32) -> Option<Arc<SizeDrag>> {
        let (id, at, value) = {
            let list = self.listed();
            list.files.iter().find_map(|plugin| {
                let at = plugin.controls.iter().position(|c| c.key() == slider.key)?;
                let PluginControl::Slider { control } = plugin.controls.get(at)? else { return None };
                Some((plugin.id.clone(), at, control.value))
            })?
        };
        let hooks = self.hooks();
        if self.v2_setting_host(&slider.key).is_some() || !hooks.sizes_interface() {
            return None;
        }
        // each size the slider gives, asked with the slider there; the plugin has it back as it was after
        let asked = |value: f32, part: Option<InterfacePart>| {
            hooks.control(&id, at, value);
            match part {
                None => hooks.interface_scale(width, height),
                Some(part) => hooks.interface_part_scale(part as i32),
            }
        };
        let differs = |part| (asked(slider.least, part) - asked(slider.most, part)).abs() > NEAR;
        let moved = std::iter::once(None).chain(PARTS.map(Some)).find(|part| differs(*part));
        let sizes: Vec<f32> = match moved {
            Some(part) => (0..PLACES)
                .map(|i| asked(slider.least + (slider.most - slider.least) * i as f32 / (PLACES - 1) as f32, part))
                .collect(),
            None => Vec::new(),
        };
        hooks.control(&id, at, value);
        let part = moved?;
        if sizes.iter().any(|size| !size.is_finite() || *size <= 0.0) {
            return None;
        }
        let shown = size_among(&sizes, super::plugin_slider_along(slider.clone(), value));
        Some(Arc::new(SizeDrag { part, slider, sizes, going: Mutex::new(Going { shown, speed: 0.0, goal: shown }) }))
    }

    /// Sets the slider kept under `key` to `value`, a size let go at, to a tenth of a step; what it
    /// is now, or none if there is no such slider.
    pub fn set_size(&self, key: String, value: f32) -> Option<f32> {
        self.change(&key, |control| match control {
            PluginControl::Slider { control } if value.is_finite() => {
                control.value = control.finely(value);
                Some(control.value)
            }
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slider() -> PluginSlider {
        PluginSlider {
            key: "size".to_owned(),
            label: "Size".to_owned(),
            least: 0.75,
            most: 1.25,
            step: 0.01,
            value: 1.0,
            starts: 1.0,
            shown_times: 100.0,
            unit: "%".to_owned(),
            at_least: None,
            names: Vec::new(),
            live: true,
            lifts: false,
            resets_to: None,
        }
    }

    /// A drag of [`slider`] from `from`, the size its value.
    fn drag(from: f32) -> SizeDrag {
        let s = slider();
        let sizes = (0..PLACES).map(|i| s.least + (s.most - s.least) * i as f32 / 100.0).collect();
        SizeDrag { part: None, slider: s, sizes, going: Mutex::new(Going { shown: from, speed: 0.0, goal: from }) }
    }

    /// The sizes shown at `hz` frames a second, the slider at `value(seconds)`, for `frames`.
    fn shown(drag: &SizeDrag, hz: f32, frames: usize, value: impl Fn(f32) -> f32) -> Vec<f32> {
        (1..=frames)
            .map(|i| {
                drag.aim(value(i as f32 / hz));
                drag.shown(1.0 / hz)
            })
            .collect()
    }

    fn largest_step(from: f32, sizes: &[f32]) -> f32 {
        sizes.iter().fold((0.0f32, from), |(most, last), &s| (most.max((s - last).abs()), s)).0
    }

    #[test]
    fn a_drag_from_least_to_most_moves_the_size_a_little_each_frame() {
        for hz in [60.0, 120.0, 144.0] {
            // the whole way in 300 ms, the slider's events coming 48 times a second, in whole percents
            let d = drag(0.75);
            let finger = |t: f32| ((0.75 + 0.5 * (t * 48.0).floor() / 48.0 / 0.3).min(1.25) * 100.0).round() / 100.0;
            let went = shown(&d, hz, hz as usize, finger);
            let most = largest_step(0.75, &went);
            println!("least to most in 300 ms at {hz} Hz: at most {:.2} % a frame", most * 100.0);
            assert!(went.windows(2).all(|w| w[1] >= w[0]), "only ever bigger");
            assert_eq!(went.last(), Some(&1.25), "and there");
            // however it is taken, no frame moves it more than the spring's own pace allows
            assert!(most <= 0.5 * PACE / std::f32::consts::E / hz * 1.05, "{hz}: {most}");
        }
        // a finger going the whole way in a second, seen in every frame: under 1 % each
        let d = drag(0.75);
        let went = shown(&d, 144.0, 200, |t| (0.75 + 0.5 * t).min(1.25));
        assert!(largest_step(0.75, &went) < 0.005, "{}", largest_step(0.75, &went));
    }

    #[test]
    fn a_tap_glides_there_without_passing_it() {
        for (from, to) in [(0.75, 1.25), (1.25, 0.75), (1.0, 1.01)] {
            let d = drag(from);
            let went = shown(&d, 144.0, 60, |_| to);
            assert!(went.iter().all(|s| (s - from) * (to - from) >= 0.0 && (to - s) * (to - from) >= 0.0), "{went:?}");
            // most of the way in 100 to 150 ms, there within 400
            let near = went.iter().position(|s| (to - s).abs() <= 0.05 * (to - from).abs()).unwrap() as f32 / 144.0;
            assert!((0.1..0.15).contains(&near), "{near}");
            assert!(d.there() && went.last() == Some(&to));
        }
    }

    #[test]
    fn a_finger_turning_back_or_a_slow_frame_makes_no_leap() {
        let d = drag(1.0);
        let went = shown(&d, 144.0, 200, |t| if t < 0.1 { 1.25 } else { 0.8 });
        assert!(largest_step(1.0, &went) < 0.05, "{}", largest_step(1.0, &went));
        assert!(went.iter().all(|s| (0.8..=1.25).contains(s)));
        assert!(d.there());
        // a frame of a quarter of a second counts as a thirtieth
        let (slow, quick) = (drag(1.0), drag(1.0));
        slow.aim(1.2);
        quick.aim(1.2);
        assert_eq!(slow.shown(0.25), quick.shown(LONGEST_FRAME));
        assert!(slow.shown(f32::NAN).is_finite());
    }

    #[test]
    fn the_slider_ends_where_the_window_has_room_for_no_more() {
        let mut d = drag(1.0);
        assert_eq!(d.value_at(1.0), 1.25);
        for size in &mut d.sizes {
            *size = size.min(1.1);
        }
        assert!((d.value_at(1.0) - 1.1).abs() < 0.006, "{}", d.value_at(1.0));
        assert_eq!(d.value_at(0.5), 1.0);
    }

    #[test]
    fn a_size_lands_on_a_tenth_of_a_percent_and_reads_whole() {
        let d = drag(1.0);
        assert_eq!(d.value_at(0.2468), 0.873);
        assert_eq!(d.value_at(-1.0), 0.75);
        assert_eq!(d.value_at(7.0), 1.25);
        assert_eq!(super::super::plugin_slider_shown(slider(), 0.873), "87%");
        assert_eq!(slider().as_kept(0.873), 0.873);
        // a value on a step is kept as that is, to the bit
        for of in [slider(), PluginSlider { least: 0.0, most: 1.0, ..slider() }] {
            for i in 0..=100 {
                let on = of.stepped(i as f32 / 100.0);
                assert_eq!(of.as_kept(on), on);
            }
        }
        // only a live one of whole percents: any other lands on its steps
        let counted = PluginSlider { unit: String::new(), ..slider() };
        assert_eq!(counted.as_kept(0.873), counted.stepped(0.873));
        let settled = PluginSlider { live: false, ..slider() };
        assert_eq!(settled.as_kept(0.873), settled.stepped(0.873));
    }
}
