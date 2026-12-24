//! A brush engine plugin for the Craft apps (ProCraft and ToonCraft, one file: its manifest's
//! `apps`), behind the `brush_engine` door. It reads brushes another painting app shares as
//! pictures of QR codes (each code the brush's settings, packed), and draws them as that app does:
//! timed ends that thin, fade or swell, pressure and speed, jitter, particles, and its Double and
//! Watercolor brush types. The app hands it each stroke's input and lays the dabs it answers.
//!
//! - Importing and loading: `brush.rs` (the codes read in `qr.rs`, their bytes in `format.rs`).
//! - Drawing: `engine.rs`.
//! - The studio: `studio.rs`; a brush saved as a QR code picture again: `export.rs`.
//!
//! Its pictures (a brush's pattern, texture and blur shape) are named in a code only by a digest
//! of their pixels. The plugin carries its own drawings for the pictures the brushes' app has built
//! in (`pictures.rs`); a person attaches any other in the studio.

mod brush;
mod engine;
mod export;
mod format;
mod grain;
mod pictures;
mod qr;
mod rec;
mod studio;
#[cfg(target_arch = "wasm32")]
mod utilities;

use std::cell::RefCell;
use std::rc::Rc;

use brush::Brush;
use engine::{Begin, Sample, Stroke};
use rec::{f32_of, f32s, fields, u32_of, u64_of};

/// What it holds between calls: what the app hands over and takes back, the brushes it has read by
/// the app's ids for them (the latest last), and the strokes being drawn.
#[derive(Default)]
struct State {
    input: Vec<u8>,
    output: Vec<u8>,
    brushes: Vec<(u64, Rc<Brush>)>,
    strokes: Vec<(i32, Stroke)>,
    next_stroke: i32,
    studio: studio::Studio,
}

/// How many brushes it keeps read, and strokes open at once.
const BRUSHES_KEPT: usize = 24;
const MOST_STROKES: usize = 16;

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

fn input(s: &State, len: i32) -> &[u8] {
    s.input.get(..usize::try_from(len).unwrap_or(0)).unwrap_or_default()
}

/// Where `len` bytes go for the next call.
#[unsafe(no_mangle)]
pub extern "C" fn craft_brush_in(len: i32) -> i32 {
    with(|s| {
        s.input.clear();
        s.input.resize(usize::try_from(len).unwrap_or(0), 0);
        s.input.as_mut_ptr() as i32
    })
}

/// Where the last answer is.
#[unsafe(no_mangle)]
pub extern "C" fn craft_brush_out() -> i32 {
    with(|s| s.output.as_ptr() as i32)
}

/// A file (a record of its name and bytes): the brushes made of it, as a record; its length.
#[unsafe(no_mangle)]
pub extern "C" fn craft_brush_import(_engine: i32, len: i32) -> i32 {
    with(|s| {
        let (mut name, mut bytes) = (String::new(), &[][..]);
        for (id, value) in fields(input(s, len)) {
            match id {
                1 => name = String::from_utf8_lossy(value).into_owned(),
                2 => bytes = value,
                _ => {}
            }
        }
        let made = brush::import(&name, bytes);
        s.output = made;
        s.output.len() as i32
    })
}

/// A brush (a record of the app's id for it, its data, and whether the app holds its look): read,
/// kept, and how it looks (nothing if the app holds that); its length, or -1 if it isn't one.
#[unsafe(no_mangle)]
pub extern "C" fn craft_brush_load(_engine: i32, len: i32) -> i32 {
    with(|s| {
        let (mut id, mut data, mut look_held) = (None, &[][..], false);
        for (field, value) in fields(input(s, len)) {
            match field {
                1 => id = u64_of(value),
                2 => data = value,
                3 => look_held = value.first() == Some(&1),
                _ => {}
            }
        }
        let Some(brush) = brush::load(data).map(brush::Brush::with_built_in) else { return -1 };
        let look = if look_held { Vec::new() } else { brush.look() };
        if let Some(id) = id {
            s.brushes.retain(|(i, _)| *i != id);
            s.brushes.push((id, Rc::new(brush)));
            let over = s.brushes.len().saturating_sub(BRUSHES_KEPT);
            s.brushes.drain(..over);
        }
        s.output = look;
        s.output.len() as i32
    })
}

/// A stroke starts (a record of the brush's id, the colour, the size, a seed, the canvas's size and
/// how large it shows, and the colours under where it starts if its look asked): its number, or -1 if its brush isn't read yet.
#[unsafe(no_mangle)]
pub extern "C" fn craft_brush_begin(len: i32) -> i32 {
    with(|s| {
        let (mut id, mut under) = (None, None);
        let mut begin = Begin::default();
        for (field, value) in fields(input(s, len)) {
            match field {
                1 => id = u64_of(value),
                2 => {
                    let f = f32s(value);
                    if f.len() >= 3 {
                        begin.colour = [f[0], f[1], f[2]].map(|c| if c.is_finite() { c.clamp(0.0, 1.0) } else { 0.0 });
                    }
                }
                4 => begin.diameter = f32_of(value).unwrap_or(1.0).max(0.01),
                8 => begin.seed = u32_of(value).unwrap_or(1),
                12 => {
                    let f = f32s(value);
                    if f.len() >= 2 && f[..2].iter().all(|v| v.is_finite() && *v > 0.0) {
                        begin.canvas = [f[0], f[1]];
                    }
                }
                13 => begin.seen_at = engine::seen_at(f32_of(value)),
                11 => under = engine::Under::read(value),
                _ => {}
            }
        }
        let Some(brush) = id.and_then(|id| s.brushes.iter().find(|(i, _)| *i == id)).map(|(_, b)| Rc::clone(b)) else {
            return -1;
        };
        let number = s.next_stroke;
        s.next_stroke = s.next_stroke.wrapping_add(1).max(0);
        if s.strokes.len() >= MOST_STROKES {
            s.strokes.remove(0);
        }
        let mut stroke = Stroke::new(brush, begin);
        stroke.under = under;
        s.strokes.push((number, stroke));
        number
    })
}

/// Samples of stroke `stroke` (32 bytes each): the dabs they lay, at out; how many.
#[unsafe(no_mangle)]
pub extern "C" fn craft_brush_add(stroke: i32, len: i32) -> i32 {
    with(|s| {
        let samples: Vec<Sample> = input(s, len)
            .as_chunks::<32>()
            .0
            .iter()
            .map(|b| {
                let f = f32s(&b[..24]);
                let ms = f64::from_le_bytes(b[24..32].try_into().unwrap_or([0; 8]));
                Sample { x: f[0], y: f[1], pressure: f[2], ms }
            })
            .collect();
        let State { strokes, output, .. } = s;
        output.clear();
        let Some((_, open)) = strokes.iter_mut().find(|(n, _)| *n == stroke) else { return 0 };
        open.add(&samples);
        let dabs = std::mem::take(&mut open.out);
        for d in &dabs {
            d.write(output);
        }
        dabs.len() as i32
    })
}

/// The colours under the dabs stroke `stroke` asked about (four f32 each, premultiplied, in
/// order), told before its next samples.
#[unsafe(no_mangle)]
pub extern "C" fn craft_brush_under(stroke: i32, len: i32) -> i32 {
    with(|s| {
        let told: Vec<[f32; 4]> = input(s, len)
            .as_chunks::<16>()
            .0
            .iter()
            .map(|b| {
                let f = f32s(b);
                [f[0], f[1], f[2], f[3]].map(|v| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 })
            })
            .collect();
        if let Some((_, open)) = s.strokes.iter_mut().find(|(n, _)| *n == stroke) {
            open.told(&told);
        }
        0
    })
}

/// Stroke `stroke` ends: its last dabs (the end of a stroke waits for the pen to lift).
#[unsafe(no_mangle)]
pub extern "C" fn craft_brush_end(stroke: i32) -> i32 {
    with(|s| {
        let State { strokes, output, .. } = s;
        output.clear();
        let mut laid = 0;
        if let Some((_, open)) = strokes.iter_mut().find(|(n, _)| *n == stroke) {
            open.finish();
            let dabs = std::mem::take(&mut open.out);
            for d in &dabs {
                d.write(output);
            }
            laid = dabs.len() as i32;
        }
        strokes.retain(|(n, _)| *n != stroke);
        laid
    })
}

/// The plugin as it runs (version 2): its brush engine behind the `brush_engine` door, answered by
/// the exports above in the copy of its code there; the studio here, opened by its card's action.
#[derive(Default)]
struct Ibis;

impl procraft_plugin::Plugin for Ibis {
    fn start(&mut self) -> procraft_plugin::Result<()> {
        procraft_plugin::doors::open("brush_engine")
    }

    fn message(&mut self, message: procraft_plugin::Message) {
        match message {
            procraft_plugin::Message::Command { command, .. } if command == "studio" => with(|s| s.studio.open()),
            procraft_plugin::Message::Panel { row, value, .. } => {
                with(|s| s.studio.touched(usize::try_from(row).unwrap_or(usize::MAX), value as f32));
            }
            procraft_plugin::Message::Picked { request, files } => with(|s| s.studio.picked(request, &files)),
            procraft_plugin::Message::FolderPicked { request, folder, label } => {
                with(|s| s.studio.folder_picked(request, folder, &label));
            }
            _ => {}
        }
    }
}

procraft_plugin::export!(Ibis);

#[cfg(test)]
mod tests;

#[cfg(test)]
mod tests_pictures_b;
