//! Reference pictures on the canvas and round it, as Krita's Reference Images tool has them: laid in
//! the canvas's own space, moved, scaled, turned and cropped by hand, never part of the artwork. The
//! app holds them, draws them and carries out the arranging (`pictures.*`, see the guide); this is the
//! panel that goes with it, and Krita's sets of them (`.krf`, see [`crate::krf`]).
//!
//! A switch on the plugin's card turns it on, off at first, and only an app that has the pictures
//! is offered it. On, Reference pictures in Actions > Canvas opens the panel, and the touches arrange
//! them until the panel closes.

use procraft_plugin::serde_json::{Value, json};
use procraft_plugin::ui::Setting;
use procraft_plugin::{Error, Result, call, files, ui};

use crate::krf::{self, Entry};
use crate::svg::Matrix;

macro_rules! message {
    ($source:literal) => {
        $source
    };
}

/// The card's switches.
const ON: &str = "references";
const PICKS: &str = "references_pick";
/// The panel's id and the commands'.
pub const PANEL: &str = "references";
const TOGGLE: &str = "references-toggle";
/// The menu rows' ids, each its words, command and place.
const MENU: [(&str, &str, &str, ui::Place); 4] = [
    ("references", message!("Reference pictures"), PANEL, ui::Place::Canvas),
    ("references_card", message!("Reference pictures"), PANEL, ui::Place::Card),
    ("references_pen", message!("Reference pictures"), PANEL, ui::Place::Pen),
    ("references_toggle", message!("Show or hide reference pictures"), TOGGLE, ui::Place::Pen),
];
/// What is kept between runs: whether they are hidden.
const HIDDEN: &str = "references_hidden";
/// Where in the plugin's folder a set is packed and unpacked.
const PACKING: &str = "krf-out";
const UNPACKED: &str = "krf-in";
const SET: &str = "References.krf";
/// The longest side a picture is kept at by the app: bigger ones are handed over made this big.
const MOST_SIDE: u32 = 2048;

fn apply(m: Matrix, [x, y]: [f32; 2]) -> [f32; 2] {
    [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]]
}

/// `linear` (a turn, a mirror) about `[x, y]`.
fn about(linear: [f32; 4], [x, y]: [f32; 2]) -> Matrix {
    let [a, b, c, d] = linear;
    [a, b, c, d, x - a * x - c * y, y - b * x - d * y]
}

/// A picture as the app lists it.
#[derive(Clone, Debug, PartialEq)]
struct Picture {
    id: u64,
    size: [f32; 2],
    matrix: Matrix,
    opacity: f32,
    saturation: f32,
    crop: [f32; 4],
    keep_shape: bool,
}

fn floats<const N: usize>(v: &Value) -> Option<[f32; N]> {
    let list = v.as_array().filter(|l| l.len() == N)?;
    let mut out = [0.0; N];
    for (to, from) in out.iter_mut().zip(list) {
        *to = from.as_f64()? as f32;
    }
    Some(out)
}

impl Picture {
    fn read(v: &Value) -> Option<Picture> {
        let n = |name: &str| v[name].as_f64().map_or(1.0, |n| n as f32);
        Some(Picture {
            id: v["id"].as_u64()?,
            size: floats(&v["size"])?,
            matrix: floats(&v["matrix"])?,
            opacity: n("opacity"),
            saturation: n("saturation"),
            crop: floats(&v["crop"]).unwrap_or([0.0, 0.0, 1.0, 1.0]),
            keep_shape: v["keep_shape"].as_bool().unwrap_or(true),
        })
    }

    /// The corners of what shows of it, canvas pixels.
    fn corners(&self) -> [[f32; 2]; 4] {
        let ([w, h], [x, y, cw, ch]) = (self.size, self.crop);
        [[x, y], [x + cw, y], [x + cw, y + ch], [x, y + ch]].map(|[u, v]| apply(self.matrix, [u * w, v * h]))
    }

    /// Where it goes to be a canvas pixel to each of its own, upright, its middle where it was.
    fn reset(&self) -> Matrix {
        let [x, y] = middle_of(std::slice::from_ref(self)).unwrap_or_default();
        let [left, top, across, down] = self.crop;
        let own = [(left + across / 2.0) * self.size[0], (top + down / 2.0) * self.size[1]];
        [1.0, 0.0, 0.0, 1.0, x - own[0], y - own[1]]
    }
}

/// The box round `pictures`: left, top, right, bottom.
fn bounds(pictures: &[Picture]) -> Option<[f32; 4]> {
    let mut at = pictures.iter().flat_map(Picture::corners);
    let [x, y] = at.next()?;
    Some(at.fold([x, y, x, y], |[l, t, r, b], [x, y]| [l.min(x), t.min(y), r.max(x), b.max(y)]))
}

fn middle_of(pictures: &[Picture]) -> Option<[f32; 2]> {
    bounds(pictures).map(|[l, t, r, b]| [(l + r) / 2.0, (t + b) / 2.0])
}

/// Where pictures `sizes` big added together go beside a canvas `width` by `height`: from its top
/// right corner down, in columns about as tall as it is, a gap between; each its top left corner.
fn beside(sizes: &[[f32; 2]], [width, height]: [f32; 2]) -> Vec<[f32; 2]> {
    let gap = (width.max(height) * 0.03).max(8.0);
    let (mut x, mut y, mut widest) = (width + gap, 0.0, 0.0_f32);
    let mut places = Vec::with_capacity(sizes.len());
    for &[w, h] in sizes {
        if y > 0.0 && y + h > height {
            (x, y, widest) = (x + widest + gap, 0.0, 0.0);
        }
        places.push([x, y]);
        y += h + gap;
        widest = widest.max(w);
    }
    places
}

/// What was asked of a picker, until it answers.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Asked {
    Pictures,
    Clipboard,
    Set,
}

#[derive(Default)]
pub struct References {
    /// The app has the pictures (an older one, or another app, doesn't yet).
    offered: bool,
    on: bool,
    hidden: bool,
    open: bool,
    /// The box's nodes crop; a tap picks several.
    crop: bool,
    several: bool,
    /// The pictures and which are picked, as last read.
    pictures: Vec<Picture>,
    picked: Vec<u64>,
    asked: Vec<(u64, Asked)>,
}

/// `words` with `value` in the place of `{0}`, in the person's language, shown as a notice.
fn notice_of(words: &str, value: &str) {
    let said = call("ui.translate", &json!({ "text": words, "values": [value] }));
    let said = said.ok().and_then(|v| v["text"].as_str().map(str::to_owned));
    let _ = ui::notice(&said.unwrap_or_else(|| words.replace("{0}", value)));
}

/// Says why a picture couldn't be added.
fn tell(e: &Error) {
    let words = match &*e.code {
        "unsupported" => message!("That isn't possible on this device yet."),
        "not_found" => message!("Nothing is painted on this layer."),
        // i18n: literal
        "refused" if e.message.contains("at most") => {
            return notice_of(message!("An artwork has at most {0} pictures."), "64");
        }
        "refused" | "no_document" => message!("Reference pictures need an ordinary canvas."),
        _ => message!("Some of the pictures couldn't be read."),
    };
    let _ = ui::notice(words);
}

/// The view moved and zoomed so that `[left, top, right, bottom]` of the canvas's space shows.
fn show_rect([l, t, r, b]: [f32; 4]) {
    let _ = call("view.show", &json!({ "rect": [l, t, r - l, b - t] }));
}

fn hold(key: &str, on: bool) -> Result<()> {
    if on { procraft_plugin::app::hold(key, true.into()) } else { procraft_plugin::app::release(key) }
}

fn set(args: Value) -> Result<()> {
    call("pictures.set", &args).map(|_| ())
}

/// A row of small buttons, and a switch, for the panel.
fn buttons(key: &str, label: &str, words: &[&str]) -> Value {
    json!({ "type": "buttons", "key": key, "label": label, "buttons": words })
}

fn switch(key: &str, label: &str, on: bool) -> Value {
    json!({ "type": "switch", "key": key, "label": label, "on": on })
}

impl References {
    /// As the plugin starts: its settings on the card, and what they say done. Before the brushes'
    /// door opens (settings given after it would have the app start the brushes' copy again).
    pub fn start(&mut self) -> Result<()> {
        let lacks = |e: &Error| matches!(&*e.code, "unknown_method" | "unsupported");
        self.offered = !call("pictures.list", &Value::Null).is_err_and(|e| lacks(&e));
        if self.offered {
            ui::settings(&[
                Setting::switch(ON, message!("Reference pictures"), false),
                Setting::switch(PICKS, message!("Pick colours from the pictures"), true),
            ])?;
            self.hidden = procraft_plugin::storage::get(HIDDEN)?.and_then(|v| v.as_bool()).unwrap_or(false);
        }
        self.follow()
    }

    /// What the card says done: on, its rows in the menus and the pictures shown.
    pub fn follow(&mut self) -> Result<()> {
        if !self.offered {
            return Ok(());
        }
        let values = ui::setting_values()?;
        let is = |key: &str| values.get(key).and_then(Value::as_bool).unwrap_or(false);
        let was = std::mem::replace(&mut self.on, is(ON));
        if self.on && !was {
            for (name, words) in [(PANEL, MENU[0].1), (TOGGLE, MENU[3].1)] {
                procraft_plugin::commands::register(name, words)?;
            }
            for (id, words, command, place) in MENU {
                ui::menu_item(id, words, command, place)?;
            }
        } else if was && !self.on {
            for (id, ..) in MENU {
                ui::remove_menu_item(id)?;
            }
            self.close(true);
        }
        hold("pictures.shown", self.on && !self.hidden)?;
        hold("eyedropper.pictures", self.on && !self.hidden && is(PICKS))
    }

    /// Command `name` done, if it is one of its own.
    pub fn command(&mut self, name: &str) {
        match name {
            PANEL if self.on => self.open(),
            TOGGLE if self.on => {
                self.show_all(self.hidden);
                self.show();
            }
            _ => {}
        }
    }

    /// The panel opened, the pictures arranged by hand while it is.
    fn open(&mut self) {
        if self.hidden {
            self.show_all(true);
        }
        (self.open, self.crop, self.several) = (true, false, false);
        if let Err(e) = self.arrange() {
            self.open = false;
            return tell(&e);
        }
        self.show();
    }

    fn arrange(&self) -> Result<()> {
        let args = json!({ "on": self.open, "crop": self.crop, "several": self.several });
        call("pictures.arrange", &args).map(|_| ())
    }

    /// The panel closed, by the person or for another (`panel`: it is closed here): the touches paint
    /// again.
    pub fn close(&mut self, panel: bool) {
        if !std::mem::take(&mut self.open) {
            return;
        }
        let _ = self.arrange();
        if panel {
            let _ = ui::close_panel();
        }
    }

    fn show_all(&mut self, on: bool) {
        self.hidden = !on;
        let _ = procraft_plugin::storage::set(HIDDEN, json!(self.hidden));
        let _ = self.follow();
    }

    /// The pictures read again from the app.
    fn read(&mut self) {
        let list = call("pictures.list", &Value::Null).unwrap_or(Value::Null);
        let each = |name: &str| list[name].as_array().cloned().unwrap_or_default();
        self.pictures = each("pictures").iter().filter_map(Picture::read).collect();
        self.picked = each("selected").iter().filter_map(Value::as_u64).collect();
    }

    fn chosen(&self) -> Vec<Picture> {
        self.pictures.iter().filter(|p| self.picked.contains(&p.id)).cloned().collect()
    }

    /// The panel as things are now, if it is open.
    fn show(&mut self) {
        if !self.open {
            return;
        }
        self.read();
        let shown = json!({ "id": PANEL, "title": message!("Reference pictures"), "rows": self.panel() });
        let _ = call("ui.show_panel", &shown);
    }

    fn panel(&self) -> Vec<Value> {
        let percent = |key: &str, label: &str, share: f32| {
            json!({ "type": "slider", "key": key, "label": label, "least": 0, "most": 100, "step": 1,
                "value": (share * 100.0).round(), "unit": "%" })
        };
        let add = [message!("Files"), message!("Photos"), message!("Paste"), message!("Layer"), message!("Visible")];
        let mut rows = vec![buttons("add", message!("Add"), &add)];
        let chosen = self.chosen();
        if let Some(first) = chosen.first() {
            rows.push(percent("opacity", message!("Opacity"), first.opacity));
            rows.push(percent("saturation", message!("Saturation"), first.saturation));
            rows.push(switch("keep", message!("Keep proportions"), chosen.iter().all(|p| p.keep_shape)));
            if chosen.len() == 1 {
                rows.push(switch("crop", message!("Crop with the handles"), self.crop));
            }
            let turns = [
                message!("90° left"),
                message!("90° right"),
                message!("180°"),
                message!("Across"),
                message!("Down"),
                message!("Reset"),
            ];
            rows.push(buttons("turn", message!("Turn and mirror"), &turns));
            let order = [message!("To front"), message!("Raise"), message!("Lower"), message!("To back")];
            rows.push(buttons("order", message!("Order"), &order));
        } else {
            let words = if self.pictures.is_empty() {
                message!("Pictures to draw from, on the canvas and round it. They are never part of the artwork.")
            } else {
                message!(
                    "Tap a picture to select it, drag it to move it. Its corners scale it, the handle above it turns it."
                )
            };
            rows.push(json!({ "type": "text", "text": words }));
        }
        if !self.pictures.is_empty() {
            rows.push(switch("several", message!("Select several"), self.several));
            rows.push(buttons("select", message!("Select"), &[message!("All"), message!("None")]));
            rows.push(buttons("delete", message!("Delete"), &[message!("Selected"), message!("All")]));
            rows.push(switch("shown", message!("Show the pictures"), !self.hidden));
        }
        rows.push(buttons("set", message!("Picture set (.krf)"), &[message!("Load"), message!("Save")]));
        rows
    }

    /// A row of the panel touched.
    pub fn touched(&mut self, key: &str, value: f64) {
        self.read();
        if let Err(e) = self.act(key, value) {
            tell(&e);
        }
        self.show();
    }

    fn act(&mut self, key: &str, value: f64) -> Result<()> {
        let at = value as usize;
        let picked = self.picked.clone();
        let all = || self.pictures.iter().map(|p| p.id).collect::<Vec<u64>>();
        match (key, at) {
            ("add", 0) => return self.pick("files", Asked::Pictures),
            ("add", 1) => return self.pick("photos", Asked::Pictures),
            ("add", 2) => return self.pick("clipboard", Asked::Clipboard),
            ("add", 3) => {
                let Some(layer) = procraft_plugin::layers::current()? else { return Ok(()) };
                call("pictures.add", &json!({ "layer": layer.id }))?;
            }
            ("add", _) => {
                call("pictures.add", &json!({ "canvas": true }))?;
            }
            ("opacity", _) => set(json!({ "ids": picked, "opacity": value / 100.0 }))?,
            ("saturation", _) => set(json!({ "ids": picked, "saturation": value / 100.0 }))?,
            ("keep", on) => set(json!({ "ids": picked, "keep_shape": on > 0 }))?,
            ("crop", on) => {
                self.crop = on > 0;
                self.arrange()?;
            }
            ("several", on) => {
                self.several = on > 0;
                self.arrange()?;
            }
            ("turn", at) => self.turn(at)?,
            ("order", at) => {
                let to = ["front", "forward", "backward", "back"].get(at).copied().unwrap_or("front");
                call("pictures.order", &json!({ "ids": picked, "to": to }))?;
            }
            ("select", at) => {
                call("pictures.select", &json!({ "ids": if at == 0 { all() } else { Vec::new() } }))?;
            }
            ("delete", at) => {
                call("pictures.remove", &json!({ "ids": if at == 0 { picked } else { all() } }))?;
            }
            ("shown", on) => self.show_all(on > 0),
            ("set", 0) => return self.pick("files", Asked::Set),
            ("set", _) => self.save()?,
            _ => {}
        }
        Ok(())
    }

    /// Those picked turned or mirrored about the middle of the box round them, or each set back.
    fn turn(&self, at: usize) -> Result<()> {
        let chosen = self.chosen();
        let Some(middle) = middle_of(&chosen) else { return Ok(()) };
        let linear = match at {
            0 => [0.0, -1.0, 1.0, 0.0],
            1 => [0.0, 1.0, -1.0, 0.0],
            2 => [-1.0, 0.0, 0.0, -1.0],
            3 => [-1.0, 0.0, 0.0, 1.0],
            4 => [1.0, 0.0, 0.0, -1.0],
            _ => return chosen.iter().try_for_each(|p| set(json!({ "id": p.id, "matrix": p.reset() }))),
        };
        set(json!({ "ids": self.picked, "by": about(linear, middle) }))
    }

    fn pick(&mut self, from: &str, asked: Asked) -> Result<()> {
        let args = match asked {
            Asked::Set => json!({ "from": from, "accept": [".krf"] }),
            _ => json!({ "from": from, "accept": ["image/*"], "many": true, "most_side": MOST_SIDE }),
        };
        let request = call("files.pick", &args)?["request"].as_u64().unwrap_or(0);
        self.asked.push((request, asked));
        Ok(())
    }

    /// What a picker answered `request` with.
    pub fn picked(&mut self, request: u64, picked: &[procraft_plugin::Picked]) {
        let Some(at) = self.asked.iter().position(|(r, _)| *r == request) else { return };
        match (self.asked.remove(at).1, picked) {
            (Asked::Clipboard, []) => {
                let _ = ui::notice(message!("There's no picture on the clipboard."));
            }
            (_, []) => {}
            (Asked::Set, [set, ..]) => self.load(&set.path),
            (_, picked) => self.add(picked),
        }
        let _ = files::delete(&format!("picked/{request}"));
        self.show();
    }

    /// The pictures in `picked` added: one in the middle of what shows, several beside the canvas,
    /// the view moved out to them.
    fn add(&mut self, picked: &[procraft_plugin::Picked]) {
        let mut added: Vec<(u64, [f32; 2])> = Vec::new();
        let mut failed = None;
        for file in picked {
            match call("pictures.add", &json!({ "path": file.path, "more": !added.is_empty() })) {
                Ok(v) => added.extend(v["id"].as_u64().zip(floats(&v["size"]))),
                Err(e) => failed = Some(e),
            }
        }
        if let Some(e) = failed {
            tell(&e);
        }
        let Ok(canvas) = procraft_plugin::document::info() else { return };
        if added.len() > 1 {
            let canvas = [canvas.width as f32, canvas.height as f32];
            let sizes: Vec<[f32; 2]> = added.iter().map(|(_, size)| *size).collect();
            let mut shows = [0.0, 0.0, canvas[0], canvas[1]];
            for ((id, [w, h]), [x, y]) in added.iter().zip(beside(&sizes, canvas)) {
                let _ = set(json!({ "id": id, "matrix": [1.0, 0.0, 0.0, 1.0, x, y] }));
                shows = [0.0, 0.0, shows[2].max(x + w), shows[3].max(y + h)];
            }
            show_rect(shows);
        }
    }

    /// The set in the file `path` of its own folder added over those there are.
    fn load(&mut self, path: &str) {
        let _ = files::delete(UNPACKED);
        let list = call("files.unzip", &json!({ "path": path, "to": UNPACKED }))
            .and_then(|_| files::read(&format!("{UNPACKED}/{}", krf::LIST)))
            .ok()
            .and_then(|bytes| krf::read(&String::from_utf8_lossy(&bytes)));
        let Some(set_of) = list else {
            let _ = ui::notice(message!("This isn't a set of reference pictures."));
            return;
        };
        let dpi = procraft_plugin::document::info().map_or(72.0, |d| d.dpi);
        let (mut first, mut links, mut failed) = (true, 0, None);
        for entry in &set_of {
            let Some(file) = &entry.file else {
                links += 1;
                continue;
            };
            let args = json!({ "path": format!("{UNPACKED}/{file}"), "more": !first, "opacity": entry.opacity,
                "saturation": entry.saturation, "crop": entry.crop, "keep_shape": entry.keep_shape });
            match call("pictures.add", &args) {
                Ok(v) => {
                    first = false;
                    if let Some((id, size)) = v["id"].as_u64().zip(floats(&v["size"])) {
                        let _ = set(json!({ "id": id, "matrix": entry.place(size, dpi) }));
                    }
                }
                Err(e) => failed = Some(e),
            }
        }
        let _ = files::delete(UNPACKED);
        match failed {
            // (a file the set names but doesn't hold)
            Some(e) if e.code == "not_found" => {
                let _ = ui::notice(message!("Some of the pictures couldn't be read."));
            }
            Some(e) => tell(&e),
            None if links > 0 => {
                let words = message!("{0} pictures are only links to files and were left out.");
                notice_of(words, &links.to_string());
            }
            None => {}
        }
    }

    /// All the pictures written as a set, for the person to save where they choose.
    fn save(&self) -> Result<()> {
        if self.pictures.is_empty() {
            return Ok(());
        }
        let dpi = procraft_plugin::document::info()?.dpi;
        let _ = files::delete(PACKING);
        let mut entries = Vec::with_capacity(self.pictures.len());
        for (i, p) in self.pictures.iter().enumerate() {
            call("pictures.save", &json!({ "id": p.id, "path": format!("{PACKING}/{}", krf::picture_name(i)) }))?;
            entries.push(Entry {
                opacity: p.opacity,
                saturation: p.saturation,
                crop: p.crop,
                keep_shape: p.keep_shape,
                ..Entry::placed(p.size, p.matrix, dpi)
            });
        }
        files::write(&format!("{PACKING}/mimetype"), krf::MIMETYPE.as_bytes())?;
        files::write(&format!("{PACKING}/{}", krf::LIST), krf::write(&entries).as_bytes())?;
        call("files.zip", &json!({ "from": PACKING, "path": SET }))?;
        let _ = files::delete(PACKING);
        call("files.save", &json!({ "path": SET, "name": SET })).map(|_| ())
    }

    /// A message the SDK has no name for: the app's, of the pictures and of a file saved.
    pub fn other(&mut self, message: &Value) {
        match message["type"].as_str() {
            // the app ended it (a brush chosen)
            Some("pictures") if message["arranging"] == json!(false) => {
                if std::mem::take(&mut self.open) {
                    let _ = ui::close_panel();
                }
            }
            Some("pictures") => {
                if self.crop && message["selected"].as_array().is_none_or(|s| s.len() != 1) {
                    self.crop = false;
                    let _ = self.arrange();
                }
                self.show();
            }
            Some("saved") => {
                let _ = files::delete(SET);
                if message["saved"] == json!(true) {
                    let _ = ui::notice(message!("The set was saved."));
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(id: u64, size: [f32; 2], matrix: Matrix) -> Picture {
        let crop = [0.0, 0.0, 1.0, 1.0];
        Picture { id, size, matrix, opacity: 1.0, saturation: 1.0, crop, keep_shape: true }
    }

    #[test]
    fn pictures_turn_about_the_middle_of_the_box_round_them() {
        let two = [
            picture(1, [10.0, 10.0], [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
            picture(2, [10.0, 10.0], [1.0, 0.0, 0.0, 1.0, 30.0, 10.0]),
        ];
        assert_eq!(bounds(&two), Some([0.0, 0.0, 40.0, 20.0]));
        let middle = middle_of(&two).unwrap();
        let right = about([0.0, 1.0, -1.0, 0.0], middle);
        // the top left corner of them all goes to the top, at the right
        assert_eq!(apply(right, [0.0, 0.0]), [30.0, -10.0]);
        assert_eq!(apply(right, middle), middle);
        // and back again turned left
        assert_eq!(apply(about([0.0, -1.0, 1.0, 0.0], middle), [30.0, -10.0]), [0.0, 0.0]);
        assert_eq!(apply(about([-1.0, 0.0, 0.0, 1.0], middle), [0.0, 5.0]), [40.0, 5.0]);
        assert_eq!(middle_of(&[]), None);
    }

    #[test]
    fn a_picture_set_back_is_its_own_size_upright_where_it_was() {
        let mut p = picture(1, [100.0, 50.0], [0.0, 3.0, -3.0, 0.0, 500.0, 100.0]);
        p.crop = [0.5, 0.0, 0.5, 1.0];
        let was = middle_of(std::slice::from_ref(&p)).unwrap();
        p.matrix = p.reset();
        assert_eq!(p.matrix[..4], [1.0, 0.0, 0.0, 1.0]);
        let now = middle_of(std::slice::from_ref(&p)).unwrap();
        assert!((was[0] - now[0]).abs() < 1e-3 && (was[1] - now[1]).abs() < 1e-3, "{was:?} {now:?}");
    }

    #[test]
    fn several_go_beside_the_canvas_in_columns_never_over_it_or_each_other() {
        let sizes = [[300.0, 400.0], [200.0, 500.0], [100.0, 2000.0], [50.0, 50.0], [600.0, 300.0]];
        let canvas = [1000.0, 1000.0];
        let places = beside(&sizes, canvas);
        let boxes: Vec<[f32; 4]> = places.iter().zip(sizes).map(|([x, y], [w, h])| [*x, *y, x + w, y + h]).collect();
        for (i, a) in boxes.iter().enumerate() {
            assert!(a[0] > canvas[0] && a[1] >= 0.0, "{a:?}");
            for b in &boxes[i + 1..] {
                assert!(a[2] <= b[0] || b[2] <= a[0] || a[3] <= b[1] || b[3] <= a[1], "{a:?} {b:?}");
            }
        }
        // a second column once the first is as tall as the canvas
        assert!(places[0][0] == places[1][0] && places[2][0] > places[1][0]);
    }

    #[test]
    fn the_panel_fits_and_has_what_is_picked_to_change() {
        let mut r = References { open: true, ..References::default() };
        let keys = |r: &References| -> Vec<String> {
            r.panel().iter().filter_map(|v| v["key"].as_str().map(str::to_owned)).collect()
        };
        assert_eq!(keys(&r), ["add", "set"]);
        r.pictures = vec![picture(1, [1.0, 1.0], [1.0, 0.0, 0.0, 1.0, 0.0, 0.0])];
        assert!(!keys(&r).contains(&"opacity".to_owned()) && keys(&r).contains(&"select".to_owned()));
        r.picked = vec![1];
        // (an app takes 16 rows at most)
        assert!(r.panel().len() <= 16, "{}", r.panel().len());
        for key in ["opacity", "saturation", "keep", "crop", "turn", "order", "delete", "shown", "set"] {
            assert!(keys(&r).contains(&key.to_owned()), "{key}");
        }
        // the crop is one picture's
        r.pictures.push(picture(2, [1.0, 1.0], [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]));
        r.picked.push(2);
        assert!(!keys(&r).contains(&"crop".to_owned()));
    }
}
