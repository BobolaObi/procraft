//! Pop-up palette: a ring of the colours and brushes painted with last that opens where the pen is,
//! as a pen's button set to it in Prefs, Pen buttons is pressed (or in the window's middle, from
//! its card). The colour in use and the history after it make the inner ring, the Recent set's
//! brushes (the pinned first) the outer, each shown by its sample stroke; the ones in use are
//! ringed. A colour or a brush tapped is taken, and the ring closes unless its switch says
//! otherwise; a tap off it closes it. It's a plugin, not part of the app: `tools/pack_plugin.py`
//! makes a `.procraft-plugin` file of it.
//!
//! A version 2 plugin (`docs/plugins/v2.md`), its card its manifest's: its action comes as a command,
//! and a tap on its ring as a panel's touch.

use procraft_plugin::serde_json::{Map, Value, json};
use procraft_plugin::{Plugin, Result, brush, call, ui};

/// Its card's controls by key: how many colours and brushes the ring shows, and whether it closes
/// once one is picked.
const COLOURS: &str = "colours";
const BRUSHES: &str = "brushes";
const CLOSE: &str = "close";

/// As many of each as the manifest starts with, and the most a ring shows of each.
const STARTS: usize = 8;
const MOST_COLOURS: usize = 10;
const MOST_BRUSHES: usize = 12;

/// Its panel, and the action that shows it (a pen's button, or its card's row).
const PANEL: &str = "ring";
const OPEN: &str = "open";

/// A brush by its key, as `brush.get` and `brushes.recent` give it and a panel's row of brushes and
/// `brushes.choose` take it.
type Brush = i64;

/// What the ring shows: its colours (0xRRGGBB) and its brushes, either empty when it has no row of
/// them.
#[derive(Clone, Debug, Default, PartialEq)]
struct Ring {
    colours: Vec<u32>,
    brushes: Vec<Brush>,
}

/// How many slider `key` of the card's `values` asks for, up to `most`.
fn wanted(values: &Map<String, Value>, key: &str, most: usize) -> usize {
    let n = values.get(key).and_then(Value::as_f64).unwrap_or(STARTS as f64);
    if n.is_finite() && n > 0.0 { (n.round() as usize).min(most) } else { 0 }
}

/// The ring: the colour `current` first, then the `recent` ones (newest first) as far as `colours`
/// go, each once; the `recent_brushes` as far as `brushes` go, the brush `in_use` alone when there
/// are none. With neither asked for, the colour in use alone, so there is a ring to close.
fn ring(
    current: u32,
    recent: impl Iterator<Item = u32>,
    colours: usize,
    recent_brushes: impl Iterator<Item = Brush>,
    brushes: usize,
    in_use: Option<Brush>,
) -> Ring {
    let mut shown = Ring::default();
    if colours > 0 {
        shown.colours.push(current & 0xFF_FFFF);
        for rgb in recent {
            if shown.colours.len() >= colours {
                break;
            }
            if !shown.colours.contains(&rgb) {
                shown.colours.push(rgb);
            }
        }
    }
    if brushes > 0 {
        shown.brushes = recent_brushes.take(brushes).collect();
        if shown.brushes.is_empty() {
            shown.brushes.extend(in_use);
        }
    }
    if shown.colours.is_empty() && shown.brushes.is_empty() {
        shown.colours.push(current & 0xFF_FFFF);
    }
    shown
}

/// What `ui.show_panel` is asked for `ring`: the colour `current` and the brush `in_use` ringed where
/// they are.
fn panel(ring: &Ring, current: u32, in_use: Option<Brush>) -> Value {
    let mut rows = Vec::new();
    if !ring.colours.is_empty() {
        let chosen = ring.colours.iter().position(|&c| c == current & 0xFF_FFFF);
        rows.push(json!({ "type": "colours", "key": COLOURS, "label": "Recent colours",
            "colours": ring.colours, "chosen": chosen }));
    }
    if !ring.brushes.is_empty() {
        let chosen = in_use.and_then(|b| ring.brushes.iter().position(|&r| r == b));
        rows.push(json!({ "type": "brushes", "key": BRUSHES, "label": "Recent brushes",
            "brushes": ring.brushes, "chosen": chosen }));
    }
    json!({ "id": PANEL, "title": "Pop-up palette", "rows": rows, "ring": true })
}

/// The colour history, the latest first; none from an app before `colour.recent`.
fn recent_colours() -> Vec<u32> {
    let reply = call("colour.recent", &Value::Null).unwrap_or_default();
    let colours = reply.get("colours").and_then(Value::as_array);
    colours.into_iter().flatten().filter_map(|c| u32::try_from(c.as_u64()?).ok()).collect()
}

/// The Recent set's brushes, the pinned first; none from an app before `brushes.recent`.
fn recent_brushes() -> Vec<Brush> {
    let reply = call("brushes.recent", &Value::Null).unwrap_or_default();
    let brushes = reply.get("brushes").and_then(Value::as_array);
    brushes.into_iter().flatten().filter_map(|b| b.get("brush")?.as_i64()).collect()
}

/// The brush in use.
fn brush_in_use() -> Option<Brush> {
    call("brush.get", &Value::Null).ok()?.get("brush")?.as_i64().filter(|&brush| brush != 0)
}

#[derive(Default)]
struct PopUpPalette {
    /// The ring shown last, which a tap on it picks from.
    shown: Ring,
}

impl PopUpPalette {
    fn open(&mut self) -> Result<()> {
        let values = ui::setting_values()?;
        let (current, in_use) = (brush::colour()?, brush_in_use());
        self.shown = ring(
            current,
            recent_colours().into_iter(),
            wanted(&values, COLOURS, MOST_COLOURS),
            recent_brushes().into_iter(),
            wanted(&values, BRUSHES, MOST_BRUSHES),
            in_use,
        );
        call("ui.show_panel", &panel(&self.shown, current, in_use)).map(|_| ())
    }

    /// The colour or brush at `at` of row `key` taken; false if there is none there.
    fn take(&self, key: &str, at: usize) -> bool {
        // (one gone from the library since the ring opened takes nothing, and closes it all the same)
        match key {
            COLOURS => self.shown.colours.get(at).map(|&rgb| brush::set_colour(rgb)).is_some(),
            BRUSHES => {
                let brush = self.shown.brushes.get(at);
                brush.map(|&brush| call("brushes.choose", &json!({ "brush": brush }))).is_some()
            }
            _ => false,
        }
    }
}

impl Plugin for PopUpPalette {
    fn command(&mut self, name: &str, _args: Value) {
        if name == OPEN {
            let _ = self.open();
        }
    }

    fn panel(&mut self, panel: &str, key: Option<&str>, value: f64) {
        let Some(key) = key.filter(|_| panel == PANEL && value >= 0.0) else { return };
        if !self.take(key, value as usize) {
            return;
        }
        // left open, the app has ringed the one tapped already
        let closes = ui::setting_values().map_or(true, |v| v.get(CLOSE).and_then(Value::as_bool).unwrap_or(true));
        if closes {
            let _ = ui::close_panel();
        }
    }
}

procraft_plugin::export!(PopUpPalette);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_starts_with_the_colour_in_use_then_the_history_each_once() {
        let brushes = [1 << 32, (1 << 32) | 1, 2 << 32];
        let recent = [0x445566, 0x112233, 0x778899, 0x445566];
        let shown = ring(0x112233, recent.into_iter(), 3, brushes.into_iter(), 2, None);
        assert_eq!(shown.colours, [0x112233, 0x445566, 0x778899]);
        assert_eq!(shown.brushes, brushes[..2]);
        // as many as asked, and as there are
        let few = ring(0x000001, [0x000002].into_iter(), 8, core::iter::empty(), 8, Some(9));
        assert_eq!(few.colours, [1, 2]);
        assert_eq!(few.brushes, [9], "the brush in use when nothing is recent");
        // none of one: no row of it; none of either: the colour in use alone
        let no_colours = ring(5, [6].into_iter(), 0, brushes.into_iter(), 1, None);
        assert_eq!((no_colours.colours.len(), no_colours.brushes.len()), (0, 1));
        let nothing = ring(5, [6].into_iter(), 0, brushes.into_iter(), 0, None);
        assert_eq!(nothing, Ring { colours: vec![5], brushes: Vec::new() });
    }

    #[test]
    fn its_panel_is_a_ring_of_colours_then_brushes_the_ones_in_use_chosen() {
        let shown = Ring { colours: vec![0xFF0000, 0x00FF00], brushes: vec![1 << 32, 7] };
        let json = panel(&shown, 0x00FF00, Some(7));
        assert_eq!(
            json,
            json!({ "id": "ring", "title": "Pop-up palette", "ring": true, "rows": [
                { "type": "colours", "key": "colours", "label": "Recent colours",
                    "colours": [0xFF0000, 0x00FF00], "chosen": 1 },
                { "type": "brushes", "key": "brushes", "label": "Recent brushes",
                    "brushes": [4_294_967_296_i64, 7], "chosen": 1 },
            ] })
        );
        // brushes alone, none in use there
        let brushes = Ring { colours: Vec::new(), brushes: vec![7] };
        let json = panel(&brushes, 0, None);
        assert_eq!(json["rows"].as_array().map(Vec::len), Some(1));
        assert_eq!((&json["rows"][0]["type"], &json["rows"][0]["chosen"]), (&json!("brushes"), &Value::Null));
    }

    #[test]
    fn its_sliders_ask_for_as_many_as_they_say_up_to_the_most() {
        let values = |colours: f64, brushes: f64| {
            json!({ "colours": colours, "brushes": brushes }).as_object().cloned().unwrap_or_default()
        };
        let asked = |values: &Map<String, Value>| {
            (wanted(values, COLOURS, MOST_COLOURS), wanted(values, BRUSHES, MOST_BRUSHES))
        };
        assert_eq!(asked(&Map::new()), (8, 8), "as the manifest starts them");
        assert_eq!(asked(&values(3.0, 5.0)), (3, 5));
        assert_eq!(asked(&values(40.0, -3.0)), (MOST_COLOURS, 0));
    }

    #[test]
    fn a_tap_takes_what_is_there_and_nothing_past_the_end() {
        let palette = PopUpPalette { shown: Ring { colours: vec![1, 2], brushes: vec![7] } };
        assert!(palette.take(COLOURS, 1) && palette.take(BRUSHES, 0));
        assert!(!palette.take(COLOURS, 2) && !palette.take(BRUSHES, 1) && !palette.take("other", 0));
    }
}
