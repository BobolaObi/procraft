//! The brush studio: the brush the current tool uses, edited control by control while the studio
//! is open (strokes and previews use it as it is), kept or put back when it closes.

use std::sync::Arc;

use procraft_engine::brush::{
    Brush, FULL_GRAIN_MOST, FullGrain, GrainFile, MaterialSource, ResetPoint, ShapeFile, Source, StockImage,
};
use procraft_engine::brushfile::Texture;
use procraft_engine::curve::Curve;
use procraft_engine::geom::{Affine, Vec2};
use procraft_engine::studio::{MAX_GRAIN_SCALE, SliderCurve};
use procraft_engine::textures;
use procraft_gpu::{SphereLook, SpherePreview, wgpu};

use crate::stock_images;
use crate::studio_desk::Bench;
use crate::{CanvasSession, PenSample, PointerKind, State, ToolKind};

/// The curve through `points` (x, y pairs on the unit square) at `count` (2 to 1024) evenly
/// spaced x from 0 to 1: the curve as strokes apply it, for drawing.
/// Laid upright (the pad over the settings), a studio window wider than this (points) lists its
/// pages by icon and name on a card 320 across, as laid side by side; narrower, by icon alone in a
/// rail 81 across (a small tablet held upright).
const PAGES_NAMED_PAST: f32 = 800.0;

/// Whether the studio laid upright in a window `width` points across lists its pages by name on a
/// card rather than by icon in a rail (see [`PAGES_NAMED_PAST`]).
#[uniffi::export]
pub fn studio_pages_named(width: f32) -> bool {
    width > PAGES_NAMED_PAST
}

#[uniffi::export]
pub fn curve_samples(points: Vec<f32>, count: u32) -> Vec<f32> {
    let pts: Vec<Vec2> = points.as_chunks::<2>().0.iter().map(|&[x, y]| Vec2::new(x, y)).collect();
    let curve = Curve::new(&pts);
    let n = count.clamp(2, 1024);
    (0..n).map(|i| curve.eval(i as f32 / (n - 1) as f32)).collect()
}

/// A shipped shape or grain image: its name and its pixels (`TEXTURE_SIZE` square greyscale,
/// white = paint).
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SourceImage {
    pub name: String,
    pub pixels: Vec<u8>,
}

/// The shipped shape images (or, `grain`, grain images after a blank one), in order: the source
/// library.
#[uniffi::export]
pub fn source_library(grain: bool) -> Vec<SourceImage> {
    let images = if grain { textures::grains() } else { textures::shapes() };
    // the grains start with a blank one: plain white, no texture
    let blank = grain.then(|| SourceImage {
        name: "Blank".to_owned(),
        pixels: vec![255; textures::TEXTURE_SIZE * textures::TEXTURE_SIZE],
    });
    blank
        .into_iter()
        .chain(images.into_iter().map(|i| SourceImage { name: i.name.to_owned(), pixels: i.pixels }))
        .collect()
}

/// Names in the studio's Shape or Grain tab, in picker order.
#[uniffi::export]
pub fn studio_source_library(grain: bool) -> Vec<String> {
    stock_images::library(grain).iter().map(stock_images::LibraryImage::display_name).collect()
}

/// A picker image, at thumbnail size or at the size used by the source editor.
#[uniffi::export]
pub fn studio_library_image(grain: bool, index: u32, full_size: bool) -> Vec<u8> {
    let Some(entry) = stock_images::library(grain).get(index as usize) else { return Vec::new() };
    let Some(source) = stock_images::source(textures::stock_key(&entry.stock.name), entry.stock.inverted) else {
        return Vec::new();
    };
    if full_size && let Some(pixels) = source.pixels.sharper(source.pixels.most_side()) {
        return pixels;
    }
    source.pixels.to_vec()
}

/// `pixels` (a square greyscale image, of any size) made to repeat without seams: the grain
/// editor's Auto repeat, the image `scale` times across (1 to 4), turned `rotation_degrees`,
/// faded at its edges over `overlap` of the way in (0..1) as sharply as `hardness` (0..1), into
/// its shifted copy, turned round with `mirror`, fine detail apart with `pyramid`.
#[uniffi::export]
pub fn repeatable_source(
    pixels: Vec<u8>,
    scale: f32,
    rotation_degrees: f32,
    overlap: f32,
    hardness: f32,
    mirror: bool,
    pyramid: bool,
) -> Vec<u8> {
    let repeat =
        textures::Repeat { scale, rotation: rotation_degrees.to_radians(), overlap, hardness, mirror, pyramid };
    textures::repeatable(&pixels, repeat)
}

/// A square source image at `source_size`, however big it is: what a brush always holds of it,
/// and quick enough to make repeat as a slider moves. Anything else comes back as it was.
#[uniffi::export]
pub fn small_source(pixels: Vec<u8>) -> Vec<u8> {
    let n = pixels.len().isqrt();
    if n <= textures::TEXTURE_SIZE || n * n != pixels.len() {
        return pixels;
    }
    crate::brush_files::gray_square((n, n, 1), &pixels, false, textures::TEXTURE_SIZE)
}

/// A picture (`width` by `height`, RGBA) as a source image: its lightness over black (what
/// shows through it counting as black), fitted into a square, centred. The square is as big as
/// a brush file's image of that size would be, and `source_size` at the least. Empty if the
/// pixels aren't that size.
#[uniffi::export]
pub fn source_from_picture(rgba: Vec<u8>, width: u32, height: u32) -> Vec<u8> {
    if width == 0 || height == 0 || rgba.len() as u64 != u64::from(width) * u64::from(height) * 4 {
        return Vec::new();
    }
    let n = crate::brush_files::image_side(width.max(height) as usize) as u32;
    let lightness: Vec<u8> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&[r, g, b, a]| {
            let v = (u32::from(r) * 54 + u32::from(g) * 183 + u32::from(b) * 19) >> 8;
            (v * u32::from(a) / 255) as u8
        })
        .collect();
    let Some(picture) = image::GrayImage::from_raw(width, height, lightness) else { return Vec::new() };
    let scale = (n as f32 / width as f32).min(n as f32 / height as f32);
    let fit = |side: u32| ((side as f32 * scale).round() as u32).clamp(1, n);
    let (w, h) = (fit(width), fit(height));
    let fitted = image::imageops::resize(&picture, w, h, image::imageops::FilterType::Triangle);
    let (left, top) = ((n - w) / 2, (n - h) / 2);
    let mut out = vec![0; (n * n) as usize];
    for (x, y, p) in fitted.enumerate_pixels() {
        if let Some(o) = out.get_mut(((top + y) * n + left + x) as usize) {
            *o = p.0[0];
        }
    }
    out
}

/// What was cut or copied in the app (premultiplied, as a copy is) as a source image: only where it
/// is painted, cut to that, its lightness over black, fitted into a square as
/// [`source_from_picture`] fits a picture. Empty if nothing is painted.
#[uniffi::export]
pub fn source_from_copy(image: crate::layers::ThumbnailImage) -> Vec<u8> {
    let (w, h) = (image.width as usize, image.height as usize);
    if w == 0 || h == 0 || image.rgba.len() != w * h * 4 {
        return Vec::new();
    }
    // where it is painted
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for (y, row) in image.rgba.chunks(w * 4).enumerate() {
        for (x, px) in row.as_chunks::<4>().0.iter().enumerate() {
            if px[3] > 0 {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
            }
        }
    }
    if x1 <= x0 || y1 <= y0 {
        return Vec::new();
    }
    // premultiplied, its colour is already what shows over black: taken as solid
    let mut cut = Vec::with_capacity((x1 - x0) * (y1 - y0) * 4);
    for row in image.rgba.chunks(w * 4).skip(y0).take(y1 - y0) {
        for px in row.as_chunks::<4>().0.iter().skip(x0).take(x1 - x0) {
            cut.extend_from_slice(&[px[0], px[1], px[2], 255]);
        }
    }
    source_from_picture(cut, (x1 - x0) as u32, (y1 - y0) as u32)
}

/// The settings Randomise asks a plugin about, in the order the plugin interface lists them: each
/// control's key (as [`procraft_engine::studio`] has them), its least and most, and whether it
/// holds whole numbers (a choice or a switch).
pub(crate) const RANDOMISED: &[(&str, f32, f32, bool)] = &[
    ("spacing", 0.0, 1.0, false),
    ("streamline", 0.0, 1.0, false),
    ("streamline_pressure", 0.0, 1.0, false),
    ("pen_taper_start", 0.0, 1.0, false),
    ("pen_taper_end", 0.0, 1.0, false),
    ("pen_taper_size", 0.0, 1.0, false),
    ("pen_taper_opacity", 0.0, 1.0, false),
    ("touch_taper_start", 0.0, 1.0, false),
    ("touch_taper_end", 0.0, 1.0, false),
    ("touch_taper_size", 0.0, 1.0, false),
    ("touch_taper_opacity", 0.0, 1.0, false),
    ("input_style", 0.0, 2.0, true),
    ("shape_rotation", -1.0, 1.0, false),
    ("scatter", 0.0, 1.0, false),
    ("count", 0.0, 1.0, false),
    ("randomized", 0.0, 1.0, true),
    ("roundness", 0.0, 1.0, false),
    ("shape_angle", 0.0, 1.0, false),
    ("grain_behavior", 0.0, 1.0, true),
    ("grain_scale", 0.0, 1.0, false),
    ("grain_depth", 0.0, 1.0, false),
    ("rendering_mode", 0.0, 5.0, true),
    ("flow", 0.0, 1.0, false),
    ("jitter_size", 0.0, 1.0, false),
    ("jitter_opacity", 0.0, 1.0, false),
    ("pressure_size", -1.0, 1.0, false),
    ("pressure_opacity", -1.0, 1.0, false),
    ("tilt_angle", 0.0, 1.0, false),
    ("tilt_opacity", 0.0, 1.0, false),
    ("tilt_size", 0.0, 1.0, false),
    ("max_size", 0.0, 1.0, false),
    ("min_size", 0.0, 1.0, false),
    ("max_opacity", 0.0, 1.0, false),
    ("min_opacity", 0.0, 1.0, false),
    ("smudge_pull", 0.0, 1.0, false),
    ("wet_pull", 0.0, 1.0, false),
];

/// Which of a brush's images the studio's editors change: its shape, its grain, or what it paints a
/// model's metalness or roughness through (tiled as the grain is, from the same library).
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SourceKind {
    Shape,
    Grain,
    Metallic,
    Roughness,
}

impl SourceKind {
    /// Whether it draws from the grain images (all but the shape).
    fn grain_like(self) -> bool {
        self != SourceKind::Shape
    }
}

/// What a studio slider's keypad offers besides typing its value: its own pressure curve
/// (`pressure`), its own tilt (`tilt`) with the control of the switch that turns it on (empty: the
/// slider is the tilt's own amount, always on) and of the angle it starts from.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SliderExtrasInfo {
    pub pressure: bool,
    pub tilt: bool,
    pub tilt_switch: String,
    pub tilt_angle: String,
}

/// The keypad extras of the slider for studio control `key`.
#[uniffi::export]
pub fn slider_extras(key: String) -> SliderExtrasInfo {
    let e = procraft_engine::studio::slider_extras(&key);
    SliderExtrasInfo {
        pressure: e.curve.is_some(),
        tilt: e.tilt.is_some(),
        tilt_switch: e.tilt.and_then(|t| t.switch).unwrap_or("").to_owned(),
        tilt_angle: e.tilt.map_or("", |t| t.angle).to_owned(),
    }
}

/// The edge of a shape or grain image, pixels.
#[uniffi::export]
pub fn source_size() -> u32 {
    textures::TEXTURE_SIZE as u32
}

/// One brush's changes from how it ships, as earlier versions kept them: where it is in the
/// library, its name, the controls that differ and, if it differs, its pressure curve.
#[derive(serde::Serialize, serde::Deserialize)]
struct BrushChange {
    set: usize,
    index: usize,
    name: String,
    settings: std::collections::BTreeMap<String, f32>,
    #[serde(default)]
    curve: Vec<[f32; 2]>,
}

impl State {
    /// Where the brush open in the studio is: its set and its place there.
    pub(crate) fn studio_at(&self) -> Option<(usize, usize)> {
        self.studio.as_ref().map(|(at, _)| *at)
    }

    /// The brush open in the studio, to read or set (see `studio_desk.rs`).
    pub(crate) fn bench(&mut self) -> Option<Bench<'_>> {
        let (set, index) = self.studio_at()?;
        let whole = self.library.get_mut(set)?.brushes.get_mut(index)?;
        Some(Bench { whole, second: &mut self.studio_second })
    }

    /// The brush open in the studio, whichever of a dual brush's parts shows.
    fn studio_whole(&mut self) -> Option<&mut Brush> {
        let ((set, index), _) = self.studio.as_ref()?;
        let (set, index) = (*set, *index);
        self.library.get_mut(set)?.brushes.get_mut(index)
    }

    /// The brush being edited: a dual brush's first or second, as shown.
    fn studio_brush(&mut self) -> Option<&mut Brush> {
        let second = self.studio_second;
        let brush = self.studio_whole()?;
        if second { brush.secondary.as_deref_mut() } else { Some(brush) }
    }

    /// A dual brush's first (without its second) or `second` alone, as it is now.
    pub(crate) fn studio_part(&mut self, second: bool) -> Option<Brush> {
        let brush = self.studio_whole()?;
        if second {
            brush.secondary.as_deref().cloned()
        } else {
            Some(Brush { secondary: None, thumbnail: None, ..brush.clone() })
        }
    }

    /// The studio's brush named `name` (see [`CanvasSession::set_studio_name`]): its name now.
    fn name_studio_brush(&mut self, name: String) -> String {
        let Some(&(at, ref before)) = self.studio.as_ref() else { return String::new() };
        let (opened_name, opened_stock_name) = (before.name.clone(), before.stock_name);
        if self.brush_display_name(at).as_deref() == Some(name.as_str()) {
            return name;
        }
        let Some(brush) = self.studio_whole() else { return String::new() };
        if name.is_empty() {
            brush.name = opened_name;
            brush.stock_name = opened_stock_name;
        } else {
            brush.name = name;
            brush.stock_name = Some(false);
        }
        self.brush_display_name(at).unwrap_or_default()
    }

    /// The brush being edited, about to change: its preview is drawn afresh from now on.
    fn studio_change(&mut self) -> Option<&mut Brush> {
        // a dual brush's shows both parts
        self.studio_whole()?.thumbnail = None;
        let brush = self.studio_brush()?;
        brush.thumbnail = None;
        Some(brush)
    }
}

#[uniffi::export]
impl CanvasSession {
    /// Opens the studio on the brush the current tool uses (a studio already open is kept);
    /// returns the brush's name.
    pub fn studio_begin(&self) -> String {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.finish_stroke();
        let at = st.brush_ref(st.tool);
        if st.studio.is_none() {
            // the first time in the studio sets the brush aside, to go back to
            if let Some(brush) = st.library.get_mut(at.0).and_then(|s| s.brushes.get_mut(at.1))
                && brush.reset_point.is_none()
            {
                brush.reset_point = Some(ResetPoint::of(brush, now()));
            }
            st.studio = Some((at, st.brush(st.tool).clone()));
            st.studio_second = false;
        }
        self.shared.desk_seen(st);
        st.brush_display_name(at).unwrap_or_else(|| crate::i18n::stock_brush_name(&st.brush(st.tool).name, false))
    }

    /// Names the brush open in the studio (a dual brush's whole, not a part), as a set is named;
    /// Cancel puts the old name back with the rest. Returns its name now: for a name of nothing
    /// but spaces, which no brush has, the one it had when the studio opened.
    pub fn set_studio_name(&self, name: String) -> String {
        let name: String = name.trim().chars().take(256).collect();
        let Some(mut st) = self.shared.studio_lock() else {
            let later = name.clone();
            let set = Box::new(move |st: &mut State| {
                st.name_studio_brush(later);
            });
            return self.shared.studio_name_later(&name, set).unwrap_or_default();
        };
        let shown = st.name_studio_brush(name);
        self.shared.desk_seen(&mut st);
        shown
    }

    /// Whether the brush open in the studio is a dual brush.
    pub fn studio_is_dual(&self) -> bool {
        self.shared.studio_read(|b| b.whole.secondary.is_some()).unwrap_or(false)
    }

    /// Whether a dual brush's second is the part shown, its pages and controls.
    pub fn studio_shows_second(&self) -> bool {
        self.shared.studio_read(|b| *b.second).unwrap_or(false)
    }

    /// Shows a dual brush's first or `second` in the studio (a plain brush keeps its one part).
    pub fn studio_show_second(&self, second: bool) {
        self.shared.studio_edit(move |b| *b.second = second && b.whole.secondary.is_some());
    }

    /// How a dual brush's two strokes combine: a mode of `combine_blend_modes`.
    pub fn studio_combine_mode(&self) -> u32 {
        self.shared.studio_read(|b| b.whole.setting("dual_blend").round().max(0.0) as u32).unwrap_or(0)
    }

    pub fn set_studio_combine_mode(&self, mode: u32) {
        self.shared.studio_edit(move |b| {
            b.whole.thumbnail = None;
            b.whole.set_setting("dual_blend", mode as f32);
        });
    }

    /// Who made the brush being edited, and when its reset point was made.
    pub fn studio_about(&self) -> StudioAbout {
        let about = self.shared.studio_read(|b| {
            let brush = b.part()?;
            let author = brush.author.as_ref();
            Some(StudioAbout {
                author: author.map_or_else(String::new, |a| a.name.clone()),
                picture: author.and_then(|a| a.picture.as_deref()).map(<[u8]>::to_vec),
                signature: author.and_then(|a| a.signature.as_deref()).map(<[u8]>::to_vec),
                reset_made: brush.reset_point.as_ref().map(|r| r.made),
            })
        });
        let none = || StudioAbout { author: String::new(), picture: None, signature: None, reset_made: None };
        about.flatten().unwrap_or_else(none)
    }

    /// Sets the brush being edited aside as it is now, for resetting it to go back to.
    pub fn studio_new_reset_point(&self) {
        let made = now();
        self.shared.studio_edit(move |b| {
            if let Some(brush) = b.part() {
                brush.reset_point = Some(ResetPoint::of(brush, made));
            }
        });
    }

    /// The values the controls `keys` show (see `procraft_engine::studio`).
    pub fn studio_settings(&self, keys: Vec<String>) -> Vec<f32> {
        let values = self.shared.studio_read(|b| {
            let brush = b.part()?;
            Some(keys.iter().map(|k| brush.setting(k)).collect())
        });
        values.flatten().unwrap_or_else(|| vec![0.0; keys.len()])
    }

    /// Moves the control `key` to `value`.
    pub fn set_studio_setting(&self, key: String, value: f32) {
        self.shared.studio_edit(move |b| {
            if let Some(brush) = b.change() {
                brush.set_setting(&key, value);
                // spacing set by hand is spaced the current way, as a new brush is
                if key == "spacing" {
                    brush.set_setting("spacing_version", 1.0);
                }
            }
        });
    }

    /// The image the brush's `kind` of source uses now: its own, else the shipped one
    /// (`source_size` square greyscale, white = paint); empty for the round tip, no grain, or a
    /// material's amount all over.
    pub fn studio_source(&self, kind: SourceKind) -> Vec<u8> {
        let used = self.shared.studio_read(|b| {
            let brush = b.part()?;
            Some(match kind {
                SourceKind::Shape => (brush.shape.source.clone(), brush.shape.image),
                SourceKind::Grain => (brush.grain.source.clone(), brush.grain.image),
                SourceKind::Metallic => (brush.metallic.source.clone(), brush.metallic.image),
                SourceKind::Roughness => (brush.roughness.source.clone(), brush.roughness.image),
            })
        });
        let Some((own, shipped)) = used.flatten() else { return Vec::new() };
        if let Some(source) = own {
            return source.pixels.to_vec();
        }
        let images = if kind.grain_like() { textures::grains() } else { textures::shapes() };
        shipped.and_then(|i| images.into_iter().nth(i as usize)).map_or_else(Vec::new, |i| i.pixels)
    }

    /// [`Self::studio_source`] at all the size it has, whatever square that is: a shape or grain
    /// from a brush file or the user's own picture, to show and to edit.
    pub fn studio_source_picture(&self, kind: SourceKind) -> Vec<u8> {
        let full = self.shared.studio_read(|b| {
            b.part().and_then(|b| match kind {
                SourceKind::Shape => b.shape_file_now().map(|f| f.full.clone()),
                SourceKind::Grain => b.grain_file_now().and_then(|f| f.full.clone()),
                SourceKind::Metallic | SourceKind::Roughness => None,
            })
        });
        // (its pixels held with it, or in a file of their own)
        let own = full.flatten().and_then(|f| match &f.pixels {
            Some(pixels) => Some(std::sync::Arc::clone(pixels)),
            None => self.shared.full_grain(&f),
        });
        own.map_or_else(|| self.studio_source(kind), |pixels| pixels.to_vec())
    }

    /// The brush's `kind` of source becomes an image of the user's own (a greyscale square, white =
    /// paint): `source_size`, or a power of two more up to the most kept, of which a shape or grain
    /// keeps all, as a brush file's does. False if the pixels are no such square, or are what it
    /// uses now (a brush left as it was keeps what its file gave it).
    pub fn set_studio_source(&self, kind: SourceKind, pixels: Vec<u8>) -> bool {
        let n = pixels.len().isqrt();
        let fits = n * n == pixels.len() && n.is_power_of_two();
        if !fits || !(textures::TEXTURE_SIZE..=FULL_GRAIN_MOST).contains(&n) {
            return false;
        }
        if pixels == self.studio_source_picture(kind) {
            return false;
        }
        let Some(source) = Source::new(small_source(pixels.clone())) else { return false };
        let id = source.id;
        let mut full = (n > textures::TEXTURE_SIZE).then(|| FullGrain::new(n as u32, pixels)).flatten();
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if let Some(full) = &mut full {
            st.grain_store.keep(full);
        }
        let Some(brush) = st.studio_change() else { return false };
        // an image of the user's own: no longer the stock one its file named
        let (own, _, stock) = sources(brush, kind);
        *own = Some(source);
        *stock = None;
        if let Some(full) = full {
            match kind {
                SourceKind::Shape => brush.shape_file = Some(ShapeFile { source: id, full }),
                SourceKind::Grain => brush.grain_file = Some(GrainFile { source: id, width: 0, full: Some(full) }),
                SourceKind::Metallic | SourceKind::Roughness => {}
            }
        }
        self.shared.desk_seen(st);
        true
    }

    /// The brush's `kind` of source becomes shipped image `index` of the source library (the
    /// grains for all but the shape).
    pub fn set_studio_shipped_source(&self, kind: SourceKind, index: u32) -> bool {
        let count = if kind.grain_like() { textures::grains().len() } else { textures::shapes().len() };
        if index as usize >= count {
            return false;
        }
        let mut st = self.shared.lock();
        let Some(brush) = st.studio_change() else { return false };
        let (own, shipped, stock) = sources(brush, kind);
        *own = None;
        *shipped = Some(index);
        *stock = None;
        self.shared.desk_seen(&mut st);
        true
    }

    /// Picks one of the bundled images by its place in the studio's Source Library.
    pub fn set_studio_library_source(&self, kind: SourceKind, index: u32) -> bool {
        let Some(entry) = stock_images::library(kind.grain_like()).get(index as usize) else { return false };
        let stock = &entry.stock;
        let texture = Texture::Stock { name: stock.name.clone(), inverted: stock.inverted };
        let (image, source, hardness) = match kind {
            SourceKind::Shape => crate::brush_files::shape_for(&texture),
            SourceKind::Grain => {
                let (image, source) = crate::brush_files::grain_for(&texture, None);
                (image, source, None)
            }
            SourceKind::Metallic | SourceKind::Roughness => {
                let (image, source) = crate::brush_files::material_for(&texture);
                (image, source, None)
            }
        };
        let mut st = self.shared.lock();
        let Some(brush) = st.studio_brush() else { return false };
        let (own, shipped, _) = sources(brush, kind);
        if *own == source && *shipped == image {
            return false;
        }
        let Some(brush) = st.studio_change() else { return false };
        if kind == SourceKind::Shape {
            brush.shape_file = None;
            if let Some(hardness) = hardness {
                brush.hardness = hardness;
            }
        }
        if kind == SourceKind::Grain {
            brush.grain_file = source.as_ref().and_then(|source| {
                let width = stock_images::width_of(source)?;
                Some(GrainFile { source: source.id, width, full: None })
            });
        }
        let (own, shipped, named) = sources(brush, kind);
        *own = source;
        *shipped = image;
        *named = Some(stock.clone());
        self.shared.desk_seen(&mut st);
        true
    }

    /// Studio control `key`'s own pressure curve, as x, y pairs (0..1); empty while it has none
    /// (or for a slider that can't have one).
    pub fn studio_slider_curve(&self, key: String) -> Vec<f32> {
        let points = self.shared.studio_read(|b| {
            let brush = b.part()?;
            let curve = match procraft_engine::studio::slider_extras(&key).curve {
                Some(SliderCurve::Own(kind)) => brush.pressure_curves.get(kind),
                // the size's and opacity's own responses: on unless straight
                Some(SliderCurve::Size) => Some(&brush.size_curve).filter(|c| **c != Curve::linear()),
                Some(SliderCurve::Opacity) => Some(&brush.opacity_curve).filter(|c| **c != Curve::linear()),
                None => None,
            };
            curve.map(|c| c.points().iter().flat_map(|p| [p.x, p.y]).collect())
        });
        points.flatten().unwrap_or_default()
    }

    /// Gives studio control `key` its own pressure curve through `points` (x, y pairs, 0..1), or
    /// takes it away (`points` empty).
    pub fn set_studio_slider_curve(&self, key: String, points: Vec<f32>) {
        let curve = (points.len() >= 4).then(|| {
            let pts: Vec<Vec2> = points.as_chunks::<2>().0.iter().map(|&[x, y]| Vec2::new(x, y)).collect();
            Curve::new(&pts)
        });
        self.shared.studio_edit(move |b| {
            let Some(brush) = b.change() else { return };
            let curve = curve.clone();
            match procraft_engine::studio::slider_extras(&key).curve {
                Some(SliderCurve::Own(kind)) => brush.pressure_curves.set(kind, curve),
                Some(SliderCurve::Size) => brush.size_curve = curve.unwrap_or_else(Curve::linear),
                Some(SliderCurve::Opacity) => brush.opacity_curve = curve.unwrap_or_else(Curve::linear),
                None => {}
            }
        });
    }

    /// The pressure curve's points, as x, y pairs (0..1).
    pub fn studio_curve(&self) -> Vec<f32> {
        let points = self
            .shared
            .studio_read(|b| Some(b.part()?.pressure_curve.points().iter().flat_map(|p| [p.x, p.y]).collect()));
        points.flatten().unwrap_or_default()
    }

    /// The pressure curve through `points` (x, y pairs, 0..1).
    pub fn set_studio_curve(&self, points: Vec<f32>) {
        let pts: Vec<Vec2> = points.as_chunks::<2>().0.iter().map(|&[x, y]| Vec2::new(x, y)).collect();
        if pts.len() < 2 {
            return;
        }
        let curve = Curve::new(&pts);
        self.shared.studio_edit(move |b| {
            if let Some(brush) = b.change() {
                brush.pressure_curve = curve.clone();
            }
        });
    }

    /// The app's own smoothing and pressure for every stroke, each 0..1, whether motion filtering
    /// keeps the stroke's end on the pen, and its pressure curve (x, y pairs, 0..1; fewer than two
    /// points keep it straight).
    pub fn set_input_settings(
        &self,
        stabilization: f32,
        motion_filtering: f32,
        motion_expression: f32,
        pressure_smoothing: f32,
        tip_attached: bool,
        curve: Vec<f32>,
    ) {
        let unit = |v: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
        let pts: Vec<Vec2> = curve.as_chunks::<2>().0.iter().map(|&[x, y]| Vec2::new(unit(x), unit(y))).collect();
        self.shared.set_soon(move |st| {
            st.input = procraft_engine::stroke::InputSettings {
                stabilization: unit(stabilization),
                motion_filtering: unit(motion_filtering),
                motion_expression: unit(motion_expression),
                pressure_smoothing: unit(pressure_smoothing),
                pressure_curve: if pts.len() >= 2 { Curve::new(&pts) } else { Curve::linear() },
                speed_distance: st.input.speed_distance,
                tip_attached,
                tilt_known: st.input.tilt_known,
                pressure_scale: st.input.pressure_scale,
            };
        });
    }

    /// How far the pressure of the pen drawing the strokes to come reaches (see
    /// [`crate::pen_pressure_scale`]): on an iPad, its Pencil's most force, so an ordinary press
    /// is full and a harder one presses past it; 1 where a pen's pressure is its share of full.
    pub fn set_pen_pressure_scale(&self, scale: f32) {
        let scale = if scale.is_finite() { scale.clamp(1.0, 16.0) } else { 1.0 };
        self.shared.set_soon(move |st| st.input.pressure_scale = scale);
    }

    /// Whether the pen drawing the strokes to come says how it leans (as each platform's input
    /// tells it). One that doesn't draws as a finger does: no lean at all, the tilt switches of
    /// its brushes out of the way.
    ///
    /// Told as each pen touch comes down, before it: in its place among the touches' input, never
    /// waiting on the canvas (see `touch/mail.rs`).
    pub fn set_pen_tilt_known(&self, known: bool) {
        self.tell_touches(true, move |s| s.shared.lock().input.tilt_known = known);
    }

    /// How far input must move for the speed dynamics to count it as fast, as a part of the usual
    /// distance (0.25 to 1).
    pub fn set_speed_distance(&self, part: f32) {
        let part = if part.is_finite() { part.clamp(0.25, 1.0) } else { 1.0 };
        self.shared.set_soon(move |st| st.input.speed_distance = part);
    }

    /// The studio's brush set at random, each setting where a plugin says (Randomise); false if
    /// none says anything.
    pub fn studio_randomise(&self) -> bool {
        let hooks = self.shared.lock().hooks.clone();
        let Some(hooks) = hooks.filter(|hooks| hooks.randomises_brushes()) else { return false };
        // one seed for the press, so the plugin can set the settings apart from each other
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos() ^ (d.as_secs() as u32)) as i32;
        let settings: Vec<(&str, f32)> = RANDOMISED
            .iter()
            .enumerate()
            .filter_map(|(i, &(key, least, most, whole))| {
                let share = hooks.randomise(i32::try_from(i).ok()?, seed)?;
                let value = least + share * (most - least);
                Some((key, if whole { value.round() } else { value }))
            })
            .collect();
        if settings.is_empty() {
            return false;
        }
        let mut st = self.shared.lock();
        let Some(brush) = st.studio_change() else { return false };
        brush.set_settings(settings);
        self.shared.desk_seen(&mut st);
        true
    }

    /// The brush back to how it started: as it ships, or as a new brush is (its name kept).
    pub fn studio_reset(&self) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let Some(((set, index), _)) = st.studio.as_ref() else { return };
        let (set, index) = (*set, *index);
        let origin = st.library.get(set).and_then(|s| s.origin(index));
        let start = st.origin_brush(origin);
        if let Some(brush) = st.studio_brush() {
            let name = std::mem::take(&mut brush.name);
            let stock_name = brush.stock_name;
            let reset = brush.reset_point.take();
            // back to its reset point, else to how it started
            let back = reset.as_ref().map_or(start, |r| (*r.brush).clone());
            *brush = Brush { name, stock_name, reset_point: reset, ..back };
        }
        self.shared.desk_seen(st);
    }

    /// Paints with the brush `other` has open in its studio (else its current tool's brush), as
    /// big as its preview size and in `color` (sRGB 0..1): for a drawing pad.
    pub fn paint_like(&self, other: std::sync::Arc<CanvasSession>, r: f32, g: f32, b: f32) {
        let Some(brush) = pad_brush(&other) else { return };
        let mut st = self.shared.lock();
        st.finish_stroke();
        st.paint_with(brush, [r, g, b]);
    }

    /// Starts keeping this canvas's strokes, to draw them again as the brush changes (the brush
    /// studio's drawing pad).
    pub fn keep_strokes(&self) {
        let mut st = self.shared.lock();
        if st.pad_strokes.is_none() {
            st.pad_strokes = Some(Vec::new());
        }
    }

    /// Draws the kept strokes again on a cleared layer, with the brush as it is now.
    pub fn replay_strokes(&self) {
        self.pad_pictures_ahead();
        let mut guard = self.shared.lock();
        let told = self.replay_strokes_held(&mut guard);
        drop(guard);
        if told {
            self.tell_plugins(crate::plugin_run::Hook::StrokeKept);
        }
    }

    /// Clears the layer the pad's strokes are drawn on again (see [`CanvasSession::replay_strokes`]),
    /// behind what is queued: nothing laid or read back here. (The Clear of the layers' menu lays
    /// all that is queued under the canvas's lock and reads back what is painted, for an undo step
    /// the pad has no use for: on a weak GPU a pad drawn again as a slider moved held its lock for
    /// seconds so, and a touch on the pad waited behind it.)
    fn wipe_pad(&self) {
        let mut guard = self.shared.lock();
        self.wipe_pad_held(&mut guard);
    }

    /// This canvas (the brush studio's pad) paints like `studio`'s brush being edited, in colour
    /// (`r`, `g`, `b`), and its kept strokes are drawn again that way, on a thread of its own and
    /// on a second picture ([`PadTwin`]) that takes the place of the one the pad shows once they
    /// are all laid: the pad shows its strokes as they were until then, never half drawn again,
    /// and a stroke drawn on it meanwhile is laid at once, nothing queued before it. (Drawn again
    /// in place, the pad showed empty, then its strokes as far as the frames had laid them, at
    /// every step of a slider, and a stroke begun then waited behind them all: #530.) Asked again
    /// meanwhile, the redraw under way is finished and shown while the asks keep coming (the pad
    /// follows a slider being dragged) and given up once the newest has waited [`PAD_REST`]; the
    /// newest ask is done next, and those between are skipped. A pen or finger on the pad is
    /// waited for: its stroke goes on as it began, and is drawn again with the rest once it lifts
    /// (the brush changed as it drew ended it, and the rest of it drew nothing: #470).
    pub fn sync_pad(self: std::sync::Arc<Self>, studio: std::sync::Arc<CanvasSession>, r: f32, g: f32, b: f32) {
        let mut twin = {
            let mut sync = self.shared.pad_sync.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            sync.next = Some((studio, [r, g, b]));
            sync.asked = Some(std::time::Instant::now());
            sync.asks += 1;
            if sync.running {
                return;
            }
            sync.running = true;
            sync.twin.take().and_then(KeptTwin::into_twin)
        };
        let pad = std::sync::Arc::clone(&self);
        let redraws = move || {
            // a redraw that panics (OpenGL's one context not had within its limit, say) is not the
            // pad's last: its thread gone with the pad still "being drawn again", no ask started
            // another, and no change of the brush showed on the pad again (#562)
            let mut failed = false;
            loop {
                let mut ask = None;
                let unguarded = pad.shared.pad_sync.lock().unwrap_or_else(std::sync::PoisonError::into_inner).unguarded;
                let run = if unguarded {
                    Ok(pad.redraw_next(&mut twin, &mut ask))
                } else {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pad.redraw_next(&mut twin, &mut ask)))
                };
                let panic = match run {
                    Ok(true) => {
                        failed = false;
                        continue;
                    }
                    Ok(false) => break,
                    Err(panic) => panic,
                };
                log::error!("the drawing pad's redraw stopped: {}", procraft_gpu::panic_message(panic.as_ref()));
                // its second picture is as the panic left it: let go (that too asks the GPU), and
                // made anew by the next redraw
                let left = twin.take();
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || drop(left)));
                let mut sync = pad.shared.pad_sync.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                // the same once more, unless a newer ask waits; one that panics twice running is
                // left for the next change of the brush
                if !failed && sync.next.is_none() {
                    sync.next = ask;
                }
                failed = true;
                if sync.next.is_none() {
                    sync.running = false;
                    break;
                }
            }
        };
        // (no thread to be had: left for the next change of the brush)
        if std::thread::Builder::new().name("procraft-pad".to_owned()).spawn(redraws).is_err() {
            self.shared.pad_sync.lock().unwrap_or_else(std::sync::PoisonError::into_inner).running = false;
        }
    }

    /// Whether a newer ask to draw the pad again waits, and has for [`PAD_REST`].
    fn newer_ask_rested(&self) -> bool {
        let sync = self.shared.pad_sync.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        sync.next.is_some() && sync.asked.is_some_and(|at| at.elapsed() >= PAD_REST)
    }

    /// Whether the pad is still being drawn again (see [`CanvasSession::sync_pad`]).
    pub fn pad_syncing(&self) -> bool {
        self.shared.pad_sync.lock().unwrap_or_else(std::sync::PoisonError::into_inner).running
    }

    /// Forgets the kept strokes (the pad cleared).
    pub fn forget_strokes(&self) {
        let mut st = self.shared.lock();
        if let Some(kept) = st.pad_strokes.as_mut() {
            kept.clear();
        }
        st.pad_sample = false;
        st.pad_epoch += 1;
    }

    /// Draws the pad's sample scribble across it (wrapped round the sphere when it is one), kept
    /// like a stroke until one's own replaces it. Never over strokes of one's own: asked for late
    /// (the pad's first frame slow to come, or its window given again), it wiped them, and cut a
    /// stroke being drawn (#515).
    pub fn draw_sample_scribble(&self) {
        {
            let mut st = self.shared.lock();
            if !st.pad_sample && st.pad_strokes.as_ref().is_some_and(|kept| !kept.is_empty()) {
                return;
            }
            st.pad_strokes = Some(vec![(crate::PointerKind::Stylus, sample_scribble(&st))]);
            st.pad_sample = true;
            st.pad_epoch += 1;
        }
        self.replay_strokes();
    }

    /// Draws the pad as a sphere showing the brush's materials (`shown`), starting from its own
    /// sample scribble each time; or flat again, with its strokes as they were.
    pub fn show_sphere(&self, shown: bool) {
        {
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            if shown == st.sphere.is_some() {
                return;
            }
            st.finish_stroke();
            st.pad_epoch += 1;
            if shown {
                let flat = st.pad_strokes.as_mut().map(std::mem::take).unwrap_or_default();
                st.sphere = Some(SpherePad { flat, flat_sample: st.pad_sample, preview: None, sources: [None, None] });
            } else if let Some(sphere) = st.sphere.take() {
                if let Some(kept) = st.pad_strokes.as_mut() {
                    *kept = sphere.flat;
                }
                st.pad_sample = sphere.flat_sample;
            }
            // the sphere shows what is painted over its own colour, the flat pad over the pad's
            st.doc.background_visible = !shown;
            if let Some(canvas) = st.canvas.as_mut() {
                canvas.invalidate();
            }
        }
        let flat_empty = !shown && self.shared.lock().pad_strokes.as_ref().is_none_or(Vec::is_empty);
        if shown || flat_empty {
            self.draw_sample_scribble();
        } else {
            self.replay_strokes();
        }
    }

    /// A stroke of one's own starts on the pad: its sample scribble goes, if it is still there.
    pub fn begin_own_stroke(&self) {
        let sample = std::mem::replace(&mut self.shared.lock().pad_sample, false);
        if sample {
            self.forget_strokes();
            // (on the app's thread, as the pen lands: the Clear of the layers' menu waited there for
            // the frames to lay the scribble, then read back what was painted)
            self.wipe_pad();
        }
    }

    /// Applies brush changes kept by earlier versions (to the library as it ships); anything it
    /// cannot read is skipped.
    pub fn apply_brush_changes(&self, json: String) {
        let Ok(changes) = serde_json::from_str::<Vec<BrushChange>>(&json) else { return };
        let mut st = self.shared.lock();
        for c in changes {
            let Some(brush) = st.library.get_mut(c.set).and_then(|s| s.brushes.get_mut(c.index)) else { continue };
            if !c.name.is_empty() && c.name != brush.name {
                brush.name = c.name;
                brush.stock_name = Some(false);
            }
            brush.set_settings(c.settings.iter().map(|(k, v)| (k.as_str(), *v)));
            if c.curve.len() >= 2 {
                let pts: Vec<Vec2> = c.curve.iter().map(|&[x, y]| Vec2::new(x, y)).collect();
                brush.pressure_curve = Curve::new(&pts);
            }
        }
    }

    /// Closes the studio: `keep` keeps the edits, otherwise the brush goes back to how it opened.
    pub fn studio_end(&self, keep: bool) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.studio_second = false;
        let closed = st.studio.take();
        self.shared.desk_seen(st);
        let Some(((set, index), before)) = closed else { return };
        let Some(brush) = st.library.get_mut(set).and_then(|s| s.brushes.get_mut(index)) else { return };
        if keep {
            keep_studio_thumbnail(brush, before);
        } else {
            // a reset point made meanwhile stays
            let reset = brush.reset_point.take();
            *brush = Brush { reset_point: reset, ..before };
        }
    }
}

impl CanvasSession {
    /// The newest ask to draw the pad again done (see [`CanvasSession::sync_pad`]), `ask` set to it
    /// once taken; false with none waiting: the redraws are over, and `twin` kept for the next.
    fn redraw_next(
        &self,
        twin: &mut Option<PadTwin>,
        ask: &mut Option<(std::sync::Arc<CanvasSession>, [f32; 3])>,
    ) -> bool {
        let pad = self;
        let (waits, in_place, paced, a_frame, gap) = {
            let sync = pad.shared.pad_sync.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            // (laid unpaced, as it was, a share a frame as then: back to back, the GPU's queue
            // would only grow)
            (sync.waits, sync.in_place, !sync.unpaced, sync.a_share_a_frame || sync.unpaced, sync.gap)
        };
        // drawn again in place last, the frames lay what they still lay of that first, the
        // pad let go meanwhile: with the frames held they couldn't, and the pad's clearing
        // waited a quarter of a second for them, then laid all of it at once under the
        // pad's lock (seconds of a weak GPU's, a touch on the pad waiting behind them)
        if waits {
            pad.shared.await_frames_laid_while_drawn();
        }
        let (studio, colour, asked) = {
            let mut sync = pad.shared.pad_sync.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let asked = sync.asks;
            match sync.next.take() {
                Some((studio, colour)) => (studio, colour, asked),
                None => {
                    sync.running = false;
                    sync.twin = twin.take().map(KeptTwin::new);
                    return false;
                }
            }
        };
        *ask = Some((std::sync::Arc::clone(&studio), colour));
        let Some(brush) = pad_brush(&studio) else { return true };
        // its pictures drawn before the pad is held, as a stroke's are
        let size = pad_slider_size(&brush);
        crate::big_pictures::read_ahead(&crate::big_pictures::reached_at(&brush, size));
        crate::brushes::draw_these(&crate::brushes::pictures_to_draw(&brush));
        let redrawn = if in_place {
            Redrawn::InPlace
        } else {
            let apart = match gap {
                _ if a_frame => Apart::AFrame,
                Some(gap) => Apart::By(gap),
                None => Apart::AsItsGpuNeeds,
            };
            pad.draw_again_beside(twin, &brush, colour, paced, apart)
        };
        let told = match redrawn {
            Redrawn::Shown(told) => told,
            Redrawn::GivenUp | Redrawn::Changed => false,
            Redrawn::InPlace => pad.draw_again_in_place(brush, colour),
        };
        {
            let mut sync = pad.shared.pad_sync.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            sync.waits = redrawn == Redrawn::InPlace;
            if matches!(redrawn, Redrawn::Shown(_) | Redrawn::InPlace) {
                sync.shown = Some((asked, std::time::Instant::now()));
            }
            // the pad changed under the redraw: the same again, unless a newer ask waits
            if redrawn == Redrawn::Changed && sync.next.is_none() {
                sync.next = Some((studio, colour));
            }
        }
        if told {
            pad.tell_plugins(crate::plugin_run::Hook::StrokeKept);
        }
        true
    }

    /// The pad's strokes drawn again with `brush` in `colour` on its second picture (`twin`, made
    /// if it has none that fits), which the pad shows in place of its own once they are all laid
    /// (see [`CanvasSession::sync_pad`]). The pad is held only to queue one stroke at a time,
    /// once no pen or finger is on it, and let go while that is laid: a stroke drawn on the pad
    /// meanwhile is kept after those there were, and laid on the second picture in its turn.
    ///
    /// The second picture is `paced` ([`procraft_gpu::Canvas::pace`]), as a brush's sample stroke
    /// is: its work goes to the GPU in short pieces, each waited for on this thread, so the
    /// window's frames (the slider's knob and value among them) never queue behind more than two
    /// of them. Laid as a frame lays a stroke, a share of up to 150 ms of the GPU's time went at
    /// once, and on a tablet's GPU the whole screen stood still that long, again and again, as a
    /// slider was dragged with strokes on the pad.
    ///
    /// Its shares are laid one after another, not one a frame: each is waited for by its end, so a
    /// frame between them laid nothing, and the GPU stood idle most of the redraw. The rate the
    /// canvas took from them counted that wait too, so they were cut smaller still: the pad took
    /// seconds to show a step of a slider, and a drag showed on it only when it was over (#562).
    /// On OpenGL too, where they were still laid a share a frame: there a wait for the GPU kept every
    /// other thread from it, so the canvas now waits for its pieces by looks that leave it free
    /// (see [`procraft_gpu::poll_by_looks`]), and the frame between two shares only stood in for
    /// that (`apart`: otherwise for tests, see [`Apart`]).
    fn draw_again_beside(
        &self,
        twin: &mut Option<PadTwin>,
        brush: &Brush,
        colour: [f32; 3],
        paced: bool,
        apart: Apart,
    ) -> Redrawn {
        // the pad paints with the brush from here on, and its second picture starts empty
        // (a second picture made anew is a whole canvas, a third of a second of OpenGL's on a PC:
        // made with the pad let go, its frames and the app's reads of it not waiting behind that)
        // (the pad held once where its second picture fits: each hold waits for the pen and the frames)
        let mut guard = self.held_once_lifted();
        let Some((gpu, unfit)) = guard.twin_ready(twin) else { return Redrawn::InPlace };
        if let Some((doc, epoch)) = unfit {
            drop(guard);
            // (the old one let go before the new one is made)
            *twin = None;
            *twin = PadTwin::made(&gpu, doc, epoch);
            if twin.is_none() {
                return Redrawn::InPlace;
            }
            guard = self.held_once_lifted();
            let Some((_, unfit)) = guard.twin_ready(twin) else { return Redrawn::InPlace };
            if let Some((doc, epoch)) = unfit {
                match twin.as_mut() {
                    // (one just made for the pad as it is that is not its canvas's size: used all
                    // the same, as it was)
                    Some(twin) if twin.epoch == epoch => twin.doc = doc,
                    // the pad changed as its second picture was made: drawn again from the start
                    _ => return Redrawn::Changed,
                }
            }
        }
        let (epoch, gpu, every) = {
            let st = &mut *guard;
            // (a share a frame as it was: its waits held the GPU, on OpenGL too)
            let holding = apart == Apart::AFrame;
            if let Some(twin) = twin.as_mut() {
                twin.canvas.pace(paced);
                twin.canvas.pace_holding_the_gpu(holding);
            }
            st.finish_stroke();
            st.paint_with(brush.clone(), colour);
            if let Some(twin) = twin.as_mut() {
                st.on_twin(&self.shared, twin, |st| {
                    let current = st.doc.current();
                    if let Some(canvas) = st.canvas.as_mut() {
                        canvas.clear_layer(current);
                    }
                });
            }
            let every = match apart {
                Apart::AFrame => Some(st.frame_spacing.unwrap_or(PAD_SHARE_EVERY)),
                Apart::By(gap) => Some(gap),
                Apart::AsItsGpuNeeds => None,
            };
            (st.pad_epoch, gpu, every)
        };
        drop(guard);
        let Some(twin) = twin.as_mut() else { return Redrawn::InPlace };
        let (mut fed, mut told) = (0, false);
        loop {
            if !self.lay_twin(twin, &gpu, every) {
                return Redrawn::GivenUp;
            }
            let mut guard = self.held_once_lifted();
            let st = &mut *guard;
            if st.pad_epoch != epoch || st.sphere.is_some() || st.canvas.is_none() {
                return Redrawn::Changed;
            }
            let Some((pointer, input)) = st.pad_strokes.as_ref().and_then(|kept| kept.get(fed)).cloned() else {
                // all of them laid: the second picture is the pad's own from here on, and the one
                // it showed its second
                st.finish_stroke();
                st.settle();
                st.swap_twin(twin);
                // the pad's own frames lay strokes drawn on it as ever, without waiting
                if let Some(canvas) = st.canvas.as_mut() {
                    canvas.pace(false);
                }
                // (a table to the screen's colours was made by the canvas that showed)
                st.display_lut = None;
                self.shared.frame(st);
                return Redrawn::Shown(told);
            };
            if self.newer_ask_rested() {
                return Redrawn::GivenUp;
            }
            fed += 1;
            if !input.is_empty() {
                told |= st.on_twin(&self.shared, twin, |st| {
                    self.stroke_begin_held(st, pointer, input);
                    self.panic_if_asked();
                    self.stroke_end_held(st, Vec::new())
                });
            }
        }
    }

    /// Panics where a test asked for it ([`PadSync::panics`]): a stroke of the redraw begun on the
    /// pad's second picture, that one in the place of the pad's own.
    #[allow(clippy::panic)] // (only ever asked by a test)
    fn panic_if_asked(&self) {
        let mut sync = self.shared.pad_sync.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if sync.panics > 0 {
            sync.panics -= 1;
            drop(sync);
            panic!("a redraw of the pad panicking, as a test asked");
        }
    }

    /// Lays what is queued on the pad's second picture, a share after another (a share `every`
    /// while, as the frames lay the pad's own, where given), the pad let go; none of it while a pen
    /// or finger draws on the pad (its stroke's work comes first on the GPU). False if a newer ask
    /// has waited [`PAD_REST`] with some of it still to lay: the redraw is given up for that one.
    fn lay_twin(&self, twin: &mut PadTwin, gpu: &procraft_gpu::Gpu, every: Option<std::time::Duration>) -> bool {
        let began = std::time::Instant::now();
        loop {
            let drawing = self.shared.stroke_open.load(std::sync::atomic::Ordering::Acquire);
            if drawing && began.elapsed() < TOUCH_WAIT_MOST {
                std::thread::sleep(std::time::Duration::from_millis(4));
                continue;
            }
            let more = twin.lay_share(gpu);
            self.shared.pad_sync.lock().unwrap_or_else(std::sync::PoisonError::into_inner).shares += 1;
            if !more {
                return true;
            }
            if self.newer_ask_rested() {
                return false;
            }
            // (the GPU still at work it was given, with nothing left to give it: looked at again soon)
            let wait = every.or_else(|| (!twin.canvas.lays_over_frames()).then_some(PAD_BUSY_LOOK));
            if let Some(wait) = wait {
                std::thread::sleep(wait);
                let mut sync = self.shared.pad_sync.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                sync.slept += wait;
                sync.frames_slept += u64::from(every.is_some());
            }
        }
    }

    /// The pad's strokes drawn again with `brush` in `colour` in place, the frames laying them
    /// after (the pad as a sphere, whose frames lay all there is at once, and a pad without a
    /// canvas yet); whether plugins are to be told a stroke was kept.
    fn draw_again_in_place(&self, brush: Brush, colour: [f32; 3]) -> bool {
        self.shared.await_frames_laid_while_drawn();
        let mut guard = self.held_once_lifted();
        let st = &mut *guard;
        st.finish_stroke();
        st.paint_with(brush, colour);
        self.replay_strokes_held(st)
    }
}

fn keep_studio_thumbnail(brush: &mut Brush, before: Brush) {
    if before.thumbnail.is_some() {
        let same = crate::drawn_previews::look_key(brush) == crate::drawn_previews::look_key(&before);
        if same {
            brush.thumbnail = before.thumbnail;
        } else if brush.thumbnail == before.thumbnail {
            brush.thumbnail = None;
        }
    }
    if let (Some(second), Some(was)) = (brush.secondary.as_deref_mut(), before.secondary) {
        keep_studio_thumbnail(second, *was);
    }
}

impl CanvasSession {
    /// The pictures of the pad's brushes still to be drawn, drawn before the pad is held: its
    /// paint brush's, and its eraser's if a stroke of a pen's eraser end is kept.
    fn pad_pictures_ahead(&self) {
        let eraser = self
            .shared
            .lock()
            .pad_strokes
            .as_ref()
            .is_some_and(|kept| kept.iter().any(|(pointer, _)| *pointer == PointerKind::StylusEraser));
        self.brush_pictures_ahead(PointerKind::Stylus);
        if eraser {
            self.brush_pictures_ahead(PointerKind::StylusEraser);
        }
    }

    /// Draws the kept strokes again on a cleared layer (see [`CanvasSession::replay_strokes`]),
    /// the pad held all the while, so a touch on it comes before or after them all, never between
    /// two of them (where it ended the one being drawn again, and the rest of its input went into
    /// the next: #470); whether plugins are to be told a stroke was kept. A redraw on the pad's
    /// second picture begun before no longer stands.
    fn replay_strokes_held(&self, st: &mut State) -> bool {
        let Some(kept) = st.pad_strokes.as_mut() else { return false };
        let strokes = std::mem::take(kept);
        st.pad_epoch += 1;
        self.wipe_pad_held(st);
        // drawn as they were, they are kept again as they go
        let mut told = false;
        for (pointer, input) in strokes {
            if input.is_empty() {
                continue;
            }
            self.stroke_begin_held(st, pointer, input);
            told |= self.stroke_end_held(st, Vec::new());
        }
        told
    }

    /// The brush studio's pad (a canvas keeping its strokes) made as big as its window, which is
    /// `st`'s size now (the tablet turned, the studio laid out side by side or stacked, the window
    /// split): a canvas of that size takes the old one's place, and the pad's strokes are drawn
    /// again on it, its sample scribble across it anew. (It kept the first window's size, and a
    /// stroke past that laid no ink: the pad seemed to stop answering, #515.) Whether plugins are
    /// to be told a stroke was kept; nothing done for another canvas, or a pad that size already.
    pub(crate) fn pad_follows_window(&self, st: &mut State) -> bool {
        if st.pad_strokes.is_none() {
            return false;
        }
        let most = procraft_engine::document::canvas_edge_most();
        let (w, h) = (st.window_size.0.min(most), st.window_size.1.min(most));
        if (st.doc.width(), st.doc.height()) == (w, h) {
            return false;
        }
        st.finish_stroke();
        st.settle();
        st.pad_epoch += 1;
        st.doc = st.doc.resized(w, h);
        // the old canvas let go before the new one is made (two at once may not fit a small GPU)
        st.canvas = None;
        st.shape_aside = None;
        st.ensure_canvas();
        st.view = Some(st.fitted_view());
        st.reconfigure = true;
        st.revision += 1;
        if st.canvas.is_none() {
            // (no device yet: the canvas is made with the first frame, and drawn on as the pad is)
            self.shared.frame(st);
            return false;
        }
        if st.pad_sample {
            st.pad_strokes = Some(vec![(PointerKind::Stylus, sample_scribble(st))]);
        }
        self.replay_strokes_held(st)
    }

    fn wipe_pad_held(&self, st: &mut State) {
        st.finish_stroke();
        st.settle();
        let current = st.doc.current();
        if let Some(canvas) = st.canvas.as_mut() {
            canvas.clear_layer(current);
        }
        self.shared.frame(st);
    }

    /// The pad held, once no pen or finger is on it (see `State::pad_touching`): it is let go
    /// between looks; held whatever after [`TOUCH_WAIT_MOST`] (a lift never told).
    #[track_caller]
    fn held_once_lifted(&self) -> parking_lot::MutexGuard<'_, State> {
        let until = std::time::Instant::now() + TOUCH_WAIT_MOST;
        loop {
            let guard = self.shared.lock();
            if !guard.pad_touching || std::time::Instant::now() >= until {
                return guard;
            }
            drop(guard);
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
    }
}

/// How long the newest ask to draw the pad again has waited when the redraw under way is given up
/// for it (see [`CanvasSession::sync_pad`]): a slider being dragged asks at every frame, and the
/// pad shows each redraw it finishes meanwhile; once it rests, only the brush as it is counts.
const PAD_REST: std::time::Duration = std::time::Duration::from_millis(50);

/// How often the pad's second picture was laid a share of what is queued on it, a share a frame
/// (see [`CanvasSession::draw_again_beside`]), for a pad never told how often its screen shows one.
const PAD_SHARE_EVERY: std::time::Duration = std::time::Duration::from_millis(8);

/// How soon the pad's second picture is looked at again while its GPU is still at work it was
/// given and nothing is left to give it.
const PAD_BUSY_LOOK: std::time::Duration = std::time::Duration::from_millis(1);

/// The size (each way) of what the pad's second picture is drawn to as it is laid, which nobody
/// sees (see [`PadTwin::lay_share`]).
const PAD_UNSEEN_SIDE: u32 = 16;

/// How far apart the shares of the pad's second picture are laid (see
/// [`CanvasSession::draw_again_beside`]).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Apart {
    /// One after another.
    AsItsGpuNeeds,
    /// A share a frame, as it was: for tests comparing the two.
    AFrame,
    /// This far apart whatever the GPU: for tests.
    By(std::time::Duration),
}

/// How a redraw of the pad on its second picture ended (see [`CanvasSession::draw_again_beside`]).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Redrawn {
    /// The pad shows it; whether plugins are to be told a stroke was kept.
    Shown(bool),
    /// Given up for a newer ask.
    GivenUp,
    /// The pad's strokes were replaced or cleared, or the pad made a sphere or another size,
    /// meanwhile: it is to be drawn again from the start.
    Changed,
    /// It has no second picture to be drawn on: it is drawn again in place.
    InPlace,
}

/// The brush studio's pad's second picture: a canvas the size of the pad's own, on which its kept
/// strokes are drawn again as the brush changes while the pad shows them as they were, and which
/// the pad then shows in place of its own, that one its second from there on (see
/// [`CanvasSession::sync_pad`]).
pub(crate) struct PadTwin {
    /// The pad's document as it was when the redraw began, for the renders that lay it.
    doc: procraft_engine::document::Document,
    pub(crate) canvas: Box<procraft_gpu::Canvas>,
    /// What those renders draw to.
    unseen: wgpu::Texture,
    /// The pad's [`State::pad_epoch`] when it was made: one made before the pad's strokes were
    /// last replaced (or its canvas was) isn't used again.
    epoch: u64,
}

impl PadTwin {
    /// A second picture for a pad whose document is `doc`, at its [`State::pad_epoch`] `epoch`; none
    /// where its canvas can't be made.
    fn made(gpu: &procraft_gpu::Gpu, doc: procraft_engine::document::Document, epoch: u64) -> Option<PadTwin> {
        let (canvas, _, _) = crate::canvas_of_opened(gpu, &doc, &[], crate::Making::SHOWN, |_| None, |_, _| {}).ok()?;
        let unseen = gpu.texture(&wgpu::TextureDescriptor {
            label: Some("pad unseen"),
            size: wgpu::Extent3d { width: PAD_UNSEEN_SIDE, height: PAD_UNSEEN_SIDE, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        Some(PadTwin { doc, canvas, unseen, epoch })
    }

    /// Lays a share of what is queued on it, as a frame of the pad's lays one of the pad's own (a
    /// render that draws the canvas does; one that draws nothing lays all there is at once, and
    /// seconds of a weak GPU's work with it, the pad's frames waiting behind that); whether more
    /// is left.
    fn lay_share(&mut self, gpu: &procraft_gpu::Gpu) -> bool {
        let view = self.unseen.create_view(&wgpu::TextureViewDescriptor::default());
        let size = (PAD_UNSEEN_SIDE, PAD_UNSEEN_SIDE);
        let to_screen = procraft_engine::view::View::fit((self.doc.width(), self.doc.height()), size).to_screen();
        self.canvas.render(
            gpu,
            &mut self.doc,
            Some(procraft_gpu::Target {
                view: &view,
                format: wgpu::TextureFormat::Rgba8Unorm,
                size,
                to_screen,
                surround: [0.0; 3],
                grid: None,
                selection: None,
                backdrop: None,
                convert: None,
                lut: None,
                crisp_from: f32::INFINITY,
                look: None,
                traced: false,
            }),
        );
        self.canvas.lays_over_frames() || self.canvas.busy()
    }
}

/// The pad's second picture as [`PadSync`] keeps it between redraws, its type hidden: every crate
/// that sends the session to another thread proves all it holds may go there, and through the
/// second picture's GPU objects that proof went deeper than such a crate allows (rustc's
/// recursion limit, E0275).
pub(crate) struct KeptTwin(Box<dyn std::any::Any + Send>);

impl KeptTwin {
    fn new(twin: PadTwin) -> KeptTwin {
        KeptTwin(Box::new(twin))
    }

    fn into_twin(self) -> Option<PadTwin> {
        self.0.downcast::<PadTwin>().ok().map(|twin| *twin)
    }

    /// The second picture, for tests.
    #[cfg(test)]
    pub(crate) fn twin_mut(&mut self) -> Option<&mut PadTwin> {
        self.0.downcast_mut::<PadTwin>()
    }
}

impl State {
    /// The GPU the pad's second picture is on, `twin` given the pad's document as it is now where
    /// it is one for the pad as it is; where it isn't, with what one is made from (the pad's
    /// document and [`State::pad_epoch`], see [`PadTwin::made`]: a whole canvas, which the pad is
    /// not held for, see [`CanvasSession::draw_again_beside`]). None for a canvas that isn't the
    /// pad, a pad without a canvas yet, and the pad as a sphere (whose frames lay all there is at
    /// once).
    #[allow(clippy::type_complexity)]
    fn twin_ready(
        &mut self,
        twin: &mut Option<PadTwin>,
    ) -> Option<(procraft_gpu::Gpu, Option<(procraft_engine::document::Document, u64)>)> {
        let gpu = self.gpu.clone()?;
        let size = self.canvas.as_ref()?.size();
        if self.pad_strokes.is_none() || self.sphere.is_some() || self.lost_device() {
            return None;
        }
        let doc = self.doc.clone();
        match twin.as_mut().filter(|twin| twin.epoch == self.pad_epoch && twin.canvas.size() == size) {
            Some(twin) => {
                twin.doc = doc;
                Some((gpu, None))
            }
            None => Some((gpu, Some((doc, self.pad_epoch)))),
        }
    }

    /// The pad's canvas and its second picture's change places.
    fn swap_twin(&mut self, twin: &mut PadTwin) {
        if let Some(canvas) = self.canvas.as_mut() {
            std::mem::swap(canvas, &mut twin.canvas);
        }
    }

    /// `work` done with the pad's second picture in the place of its canvas (a stroke queued on
    /// it as one is on the pad's own), nothing open on either before or after, and the pad's kept
    /// strokes left as they are.
    ///
    /// So too where `work` panics (the GPU's wrapper may): left there, the pad showed its second
    /// picture half drawn and had forgotten its strokes, and a stroke begun in `work` and never
    /// ended kept every redraw after it waiting for a pen to lift (`shared`: the pad's, which
    /// says a stroke is open).
    fn on_twin<R>(&mut self, shared: &crate::Shared, twin: &mut PadTwin, work: impl FnOnce(&mut State) -> R) -> R {
        self.finish_stroke();
        self.settle();
        self.swap_twin(twin);
        let kept = self.pad_strokes.replace(Vec::new());
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let done = work(self);
            self.finish_stroke();
            self.settle();
            done
        }));
        if done.is_err() {
            // (what it left open ends on the second picture, not on the pad's own)
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.finish_stroke();
                self.settle();
            }));
            self.pad_touching = false;
            shared.stroke_open.store(false, std::sync::atomic::Ordering::Release);
        }
        self.pad_strokes = kept;
        self.swap_twin(twin);
        match done {
            Ok(done) => done,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    }
}

/// The pad's sample scribble across it as it is now, wrapped round the sphere when it is one.
fn sample_scribble(st: &State) -> Vec<PenSample> {
    let (w, h) = (st.doc.width() as f32, st.doc.height() as f32);
    let scale = st.display_scale;
    if st.sphere.is_some() { sphere_scribble(w, h, scale) } else { pad_scribble(w, h, scale) }
}

/// How long the pad's redraw waits for a pen or finger on it to lift, at most.
const TOUCH_WAIT_MOST: std::time::Duration = std::time::Duration::from_secs(30);

/// The brush `other` has open in its studio, else its current tool's brush.
fn pad_brush(other: &CanvasSession) -> Option<Brush> {
    let st = other.shared.lock();
    let (set, index) = st.studio.as_ref().map_or_else(|| st.brush_ref(st.tool), |(at, _)| *at);
    st.library.get(set).and_then(|s| s.brushes.get(index)).cloned()
}

/// The size slider's place for the size a pad draws `brush` at.
fn pad_slider_size(brush: &Brush) -> f32 {
    procraft_engine::preview::pad_size_share(brush).powf(1.0 / procraft_engine::brush::SIZE_CURVE)
}

impl State {
    /// The pad paints with `brush`, as big as its preview size, in `color` (sRGB 0..1).
    fn paint_with(&mut self, brush: Brush, color: [f32; 3]) {
        self.tool = crate::ToolKind::Paint;
        let size = pad_slider_size(&brush);
        let (set, index) = self.paint_brush;
        if let Some(slot) = self.library.get_mut(set).and_then(|s| s.brushes.get_mut(index)) {
            *slot = brush;
        }
        let sliders = self.sliders_mut();
        sliders.size = size;
        sliders.opacity = 1.0;
        self.color = color.map(|v| if v.is_finite() { v.clamp(0.0, 1.0) } else { 1.0 });
    }
}

/// Where `brush` keeps its `kind` of source: its own image, the shipped one, and the stock one its
/// file named.
fn sources(brush: &mut Brush, kind: SourceKind) -> (&mut Option<Source>, &mut Option<u32>, &mut Option<StockImage>) {
    let stock = &mut brush.stock;
    match kind {
        SourceKind::Shape => (&mut brush.shape.source, &mut brush.shape.image, &mut stock.shape),
        SourceKind::Grain => (&mut brush.grain.source, &mut brush.grain.image, &mut stock.grain),
        SourceKind::Metallic => material(&mut brush.metallic, &mut stock.metallic),
        SourceKind::Roughness => material(&mut brush.roughness, &mut stock.roughness),
    }
}

fn material<'a>(
    m: &'a mut MaterialSource,
    stock: &'a mut Option<StockImage>,
) -> (&'a mut Option<Source>, &'a mut Option<u32>, &'a mut Option<StockImage>) {
    (&mut m.source, &mut m.image, stock)
}

/// The drawing pad while it is a sphere: the flat pad's strokes set aside (and whether they were
/// its sample scribble), the preview once drawn, and the brush's material sources as last given
/// to it (a key for each and its pixels).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) struct SpherePad {
    flat: Vec<(PointerKind, Vec<PenSample>)>,
    flat_sample: bool,
    preview: Option<SpherePreview>,
    sources: [Option<(u64, Arc<Vec<u8>>)>; 2],
}

/// What tells a material source's image from another's: its own image's, else the shipped one's.
pub(crate) fn source_key(m: &MaterialSource) -> Option<u64> {
    m.source.as_ref().map(|s| s.id).or_else(|| m.image.map(|i| (1 << 63) | u64::from(i)))
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
impl State {
    /// Draws the pad as a sphere into `target` (`size`): [`SPHERE_RADIUS_PT`] round, in its
    /// middle, showing the canvas painted with the pad's brush, its metalness and roughness.
    pub(crate) fn render_sphere(
        &mut self,
        target: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        size: (u32, u32),
        convert: Option<[[f32; 3]; 3]>,
    ) {
        let (metallic, roughness, tiles, materials) = {
            let b = self.brush(ToolKind::Paint);
            let tile = |key: &str| (b.setting(key) * MAX_GRAIN_SCALE).max(4.0);
            (
                b.setting("metallic_amount"),
                b.setting("roughness_amount"),
                [tile("metallic_scale"), tile("roughness_scale")],
                [b.metallic.clone(), b.roughness.clone()],
            )
        };
        let to_canvas = self.view.and_then(|v| v.to_screen().inverse()).unwrap_or(Affine::IDENTITY);
        let behind = self.doc.background;
        let (Some(gpu), Some(canvas), Some(sphere)) = (self.gpu.as_ref(), self.canvas.as_mut(), self.sphere.as_mut())
        else {
            return;
        };
        canvas.render(gpu, &mut self.doc, None);
        for (slot, m) in sphere.sources.iter_mut().zip(&materials) {
            let key = source_key(m);
            if slot.as_ref().map(|(k, _)| *k) != key {
                *slot = key.zip(crate::brush_files::material_pixels(m)).map(|(k, p)| (k, Arc::new(p)));
            }
        }
        let [metallic_source, roughness_source] =
            sphere.sources.each_ref().map(|s| s.as_ref().map(|(k, p)| (*k, p.as_slice())));
        let look = SphereLook {
            metallic,
            roughness,
            metallic_source,
            roughness_source,
            metallic_tile: tiles[0],
            roughness_tile: tiles[1],
            behind,
            convert,
        };
        let (w, h) = (size.0 as f32, size.1 as f32);
        let Affine { a, b, c, d, e, f } = to_canvas;
        let radius = SPHERE_RADIUS_PT * self.display_scale;
        let preview = sphere.preview.get_or_insert_with(|| SpherePreview::new(gpu, format));
        preview.render(gpu, target, [w / 2.0, h / 2.0], radius, canvas, [a, b, c, d, e, f], &look);
    }
}

/// The studio's About page: who made the brush ("" for ProCraft's own) with their picture and
/// signature (PNG) if it has them, and when its reset point was made (seconds since 1970).
#[derive(uniffi::Record)]
pub struct StudioAbout {
    pub author: String,
    pub picture: Option<Vec<u8>>,
    pub signature: Option<Vec<u8>>,
    pub reset_made: Option<i64>,
}

/// Now, in seconds since 1970.
fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// The drawing pad's sample scribble, in points from the pad's middle: a light lead-in up to the
/// top, then a steep zigzag down the pad whose swings shrink as it goes, ending in a small hook to
/// the right. The path runs smoothly through these points. It is the same size whatever the pad's
/// (so it runs off a portrait pad's top and fits a landscape one).
const SCRIBBLE: [(f32, f32); 41] = [
    (-147.0, -7.5),
    (-104.0, -66.5),
    (-44.0, -140.5),
    (15.5, -206.0),
    (88.5, -264.0),
    (112.0, -269.5),
    (116.0, -259.0),
    (97.0, -220.0),
    (55.5, -162.5),
    (-16.0, -61.5),
    (-57.0, 5.0),
    (-91.0, 83.5),
    (-81.0, 82.0),
    (-67.0, 66.5),
    (-10.0, -7.0),
    (42.5, -67.0),
    (113.0, -124.0),
    (133.5, -129.5),
    (136.0, -120.5),
    (97.0, -56.0),
    (78.5, -28.5),
    (38.0, 33.5),
    (-7.5, 110.0),
    (-36.0, 180.5),
    (-27.0, 180.0),
    (-6.5, 158.0),
    (30.5, 111.0),
    (68.0, 65.5),
    (117.5, 27.0),
    (125.0, 31.5),
    (86.0, 109.5),
    (70.0, 135.5),
    (27.0, 216.5),
    (77.5, 164.5),
    (113.5, 128.5),
    (130.0, 121.5),
    (133.5, 132.0),
    (117.0, 179.0),
    (100.0, 239.0),
    (109.0, 255.0),
    (130.5, 264.5),
];

/// How hard the sample scribble is pressed along its length (the share of the way, the pressure):
/// the pen's own pressure doubled (a preview's pressure is the pen's times 2.04, past any pressure
/// curve), so lightly through the lead-in, about 0.8 on the strokes back up, nearly full on those
/// down to the left, lighter through the sharpest turn, letting go over the end.
const SCRIBBLE_PRESSURE: [(f32, f32); 41] = [
    (0.0, 0.093),
    (0.025, 0.115),
    (0.05, 0.122),
    (0.075, 0.15),
    (0.1, 0.202),
    (0.125, 0.28),
    (0.15, 0.373),
    (0.175, 0.365),
    (0.2, 0.504),
    (0.225, 0.637),
    (0.25, 0.735),
    (0.275, 0.827),
    (0.3, 0.889),
    (0.325, 0.904),
    (0.35, 0.875),
    (0.375, 0.776),
    (0.4, 0.785),
    (0.425, 0.797),
    (0.45, 0.798),
    (0.475, 0.792),
    (0.5, 0.691),
    (0.525, 0.688),
    (0.55, 0.822),
    (0.575, 0.913),
    (0.6, 0.969),
    (0.625, 0.99),
    (0.65, 0.943),
    (0.675, 0.789),
    (0.7, 0.789),
    (0.725, 0.841),
    (0.75, 0.883),
    (0.775, 0.798),
    (0.8, 0.802),
    (0.825, 0.808),
    (0.85, 0.836),
    (0.875, 0.656),
    (0.9, 0.601),
    (0.925, 0.568),
    (0.95, 0.587),
    (0.975, 0.414),
    (1.0, 0.0),
];

/// How far through its time the sample scribble is along its length (the share of the way, the
/// share of the time): quick through the middle, slower into its first turns and out of its last,
/// over [`SCRIBBLE_SECONDS`].
const SCRIBBLE_PACE: [(f32, f32); 21] = [
    (0.0, 0.0),
    (0.05, 0.0845),
    (0.1, 0.1242),
    (0.15, 0.1636),
    (0.2, 0.2329),
    (0.25, 0.2603),
    (0.3, 0.2834),
    (0.35, 0.3212),
    (0.4, 0.3899),
    (0.45, 0.4197),
    (0.5, 0.4606),
    (0.55, 0.5162),
    (0.6, 0.5415),
    (0.65, 0.572),
    (0.7, 0.6403),
    (0.75, 0.6728),
    (0.8, 0.7349),
    (0.85, 0.7673),
    (0.9, 0.8363),
    (0.95, 0.907),
    (1.0, 1.0),
];

/// How long the sample scribble takes to draw.
const SCRIBBLE_SECONDS: f64 = 1.013;

/// `table`'s value `t` of the way along the sample scribble, in a straight line between its points.
fn along(table: &[(f32, f32)], t: f32) -> f32 {
    let mut before = (0.0, 0.0);
    for &(at, p) in table {
        if t <= at {
            let (b, q) = before;
            return if at > b { q + (p - q) * (t - b) / (at - b) } else { p };
        }
        before = (at, p);
    }
    before.1
}

/// The sample scribble's pressure `t` of the way along it.
fn scribble_pressure(t: f32) -> f32 {
    along(&SCRIBBLE_PRESSURE, t)
}

/// The drawing pad's sample scribble on a pad `w` x `h` (canvas pixels, the pad's window, `scale`
/// pixels a point): a smooth path through [`SCRIBBLE`] drawn at [`SCRIBBLE_PACE`], pressed as
/// [`SCRIBBLE_PRESSURE`] says.
fn pad_scribble(w: f32, h: f32, scale: f32) -> Vec<crate::PenSample> {
    const STEPS: usize = 1200;
    let turns: Vec<Vec2> = SCRIBBLE.iter().map(|&(x, y)| Vec2::new(w / 2.0 + x * scale, h / 2.0 + y * scale)).collect();
    let path = evenly(&through(&turns, 24), STEPS);
    path.iter()
        .enumerate()
        .map(|(i, p)| {
            let t = i as f32 / STEPS as f32;
            crate::PenSample {
                x: p.x,
                y: p.y,
                pressure: scribble_pressure(t),
                tilt: 0.0,
                orientation: 0.0,
                time_ms: f64::from(along(&SCRIBBLE_PACE, t)) * SCRIBBLE_SECONDS * 1000.0,
                roll: 0.0,
            }
        })
        .collect()
}

/// The sphere's radius on the pad, points, whatever the pad's size (so it runs a little past a
/// landscape pad's sides).
const SPHERE_RADIUS_PT: f32 = 240.25;

/// How the sample scribble wraps round the sphere: each of its points (see [`SCRIBBLE`]) this many
/// radians of longitude and latitude, the scribble's middle turned this far right and up from the
/// sphere's front (as measured, drawn on the sphere's surface).
const SPHERE_LONGITUDE: f32 = 0.003_538_5;
const SPHERE_LATITUDE: f32 = 0.001_788_6;
const SPHERE_TURN: f32 = 0.089_121;
const SPHERE_TILT: f32 = -0.014_435;

/// The sample scribble wrapped round the sphere on a pad `w` x `h` (canvas pixels, `scale` a
/// point): the sphere in its middle, seen straight on.
fn sphere_scribble(w: f32, h: f32, scale: f32) -> Vec<crate::PenSample> {
    let radius = SPHERE_RADIUS_PT * scale;
    pad_scribble(0.0, 0.0, 1.0)
        .into_iter()
        .map(|s| {
            let lon = s.x * SPHERE_LONGITUDE + SPHERE_TURN;
            let lat = s.y * SPHERE_LATITUDE + SPHERE_TILT;
            crate::PenSample { x: w / 2.0 + radius * lat.cos() * lon.sin(), y: h / 2.0 + radius * lat.sin(), ..s }
        })
        .collect()
}

/// A smooth path through `points` (centripetal Catmull-Rom, so no loops or overshoots at sharp
/// turns), `per` points to each span.
fn through(points: &[Vec2], per: usize) -> Vec<Vec2> {
    let (Some(&first), Some(&last)) = (points.first(), points.last()) else { return Vec::new() };
    // the ends carried on straight, to lead in and out
    let lead = |end: Vec2, next: Option<&Vec2>| next.map_or(end, |&n| end + (end - n));
    let mut all = vec![lead(first, points.get(1))];
    all.extend_from_slice(points);
    all.push(lead(last, points.len().checked_sub(2).and_then(|i| points.get(i))));
    let mut out = vec![first];
    for w in all.windows(4) {
        let &[p0, p1, p2, p3] = w else { continue };
        // knots spaced by the root of each span's length
        let knot = |a: Vec2, b: Vec2| a.distance(b).sqrt().max(1e-3);
        let (t1, t2, t3) = (knot(p0, p1), knot(p0, p1) + knot(p1, p2), knot(p0, p1) + knot(p1, p2) + knot(p2, p3));
        for k in 1..=per {
            let t = t1 + (t2 - t1) * k as f32 / per as f32;
            let a1 = p0.lerp(p1, t / t1);
            let a2 = p1.lerp(p2, (t - t1) / (t2 - t1));
            let a3 = p2.lerp(p3, (t - t2) / (t3 - t2));
            let b1 = a1.lerp(a2, t / t2);
            let b2 = a2.lerp(a3, (t - t1) / (t3 - t1));
            out.push(b1.lerp(b2, (t - t1) / (t2 - t1)));
        }
    }
    out
}

/// `steps` + 1 points evenly spaced along `path`.
fn evenly(path: &[Vec2], steps: usize) -> Vec<Vec2> {
    let mut lengths = vec![0.0f32];
    for w in path.windows(2) {
        let &[a, b] = w else { continue };
        let so_far = lengths.last().copied().unwrap_or(0.0);
        lengths.push(so_far + a.distance(b));
    }
    let total = lengths.last().copied().unwrap_or(0.0);
    let mut at = 0;
    (0..=steps)
        .filter_map(|i| {
            let want = total * i as f32 / steps.max(1) as f32;
            while at + 2 < lengths.len() && lengths.get(at + 1).is_some_and(|&l| l < want) {
                at += 1;
            }
            let (&a, &b) = (path.get(at)?, path.get(at + 1).or(path.get(at))?);
            let (la, lb) = (lengths.get(at).copied()?, lengths.get(at + 1).copied().unwrap_or(total));
            Some(a.lerp(b, if lb > la { (want - la) / (lb - la) } else { 0.0 }))
        })
        .collect()
}

/// The brush studio's pad's next redraw: whether one is under way, and the newest ask (the canvas
/// whose studio brush it paints like, and the colour).
#[derive(Default)]
pub(crate) struct PadSync {
    pub(crate) running: bool,
    pub(crate) next: Option<(std::sync::Arc<CanvasSession>, [f32; 3])>,
    /// When the newest ask came.
    pub(crate) asked: Option<std::time::Instant>,
    /// The pad's second picture, between redraws.
    pub(crate) twin: Option<KeptTwin>,
    /// The last redraw was in place: the pad's frames may still be laying it.
    pub(crate) waits: bool,
    /// The pad is drawn again in place even where it could be on its second picture, as it was
    /// before it had one: for tests comparing the two.
    pub(crate) in_place: bool,
    /// The pad's second picture is laid as a frame lays a stroke, unpaced, as it was: for tests
    /// comparing the two (see [`CanvasSession::draw_again_beside`]).
    pub(crate) unpaced: bool,
    /// The pad's second picture is laid a share a frame, as it was: for tests comparing the two
    /// (see [`CanvasSession::draw_again_beside`]).
    pub(crate) a_share_a_frame: bool,
    /// Its shares are laid this far apart, whatever the GPU: for tests.
    pub(crate) gap: Option<std::time::Duration>,
    /// How many times the pad has been asked to draw again, and the ask the picture it shows was
    /// drawn for, and when it came to show it: for tests timing how soon a change shows.
    pub(crate) asks: u64,
    pub(crate) shown: Option<(u64, std::time::Instant)>,
    /// The renders that laid the pad's second picture, and how long its thread slept between
    /// them: for tests telling where a redraw's time goes.
    pub(crate) shares: u64,
    pub(crate) slept: std::time::Duration,
    /// How many of those sleeps were a frame's (or a gap set for tests) between two shares, not a
    /// look at a GPU still busy: for tests holding that a redraw lays its shares back to back.
    pub(crate) frames_slept: u64,
    /// The next this many redraws panic, a stroke of theirs begun on the pad's second picture
    /// (see [`CanvasSession::panic_if_asked`]): for tests.
    pub(crate) panics: u32,
    /// A panic in a redraw ends its thread, as it did: for tests holding that it no longer does.
    pub(crate) unguarded: bool,
}

#[cfg(test)]
mod naming {
    use crate::CanvasSession;

    fn name(s: &CanvasSession, set: usize, index: usize) -> String {
        s.brush_library().get(set).and_then(|x| x.brushes.get(index)).map(|b| b.name.clone()).unwrap_or_default()
    }

    #[test]
    fn the_studio_names_a_brush_kept_by_done_and_put_back_by_cancel() {
        let s = CanvasSession::new(64, 64);
        assert!(s.select_brush(1, 2));
        let was = name(&s, 1, 2);

        // nothing open: nothing named
        assert_eq!(s.set_studio_name("Mine".to_owned()), "");
        assert_eq!(name(&s, 1, 2), was);

        // cancelled, the old name comes back
        assert_eq!(s.studio_begin(), was);
        assert_eq!(s.set_studio_name("  Mine  ".to_owned()), "Mine");
        s.studio_end(false);
        assert_eq!(name(&s, 1, 2), was);

        // typed away to nothing, it is the name it opened with; a long name is cut where a set's is
        s.studio_begin();
        assert_eq!(s.set_studio_name("M".to_owned()), "M");
        assert_eq!(s.set_studio_name("   ".to_owned()), was);
        assert_eq!(s.set_studio_name("x".repeat(300)).chars().count(), 256);
        assert_eq!(s.set_studio_name("Mine".to_owned()), "Mine");
        s.studio_end(true);
        assert_eq!(name(&s, 1, 2), "Mine");
        assert_eq!(s.current_brush().name, "Mine");

        // a brush that ships keeps the name kept for it, and resetting it leaves the name
        let t = CanvasSession::new(64, 64);
        assert!(t.load_brush_library(s.saved_brush_library()));
        assert_eq!(name(&t, 1, 2), "Mine");
        assert!(t.select_brush(1, 2));
        t.studio_begin();
        t.studio_reset();
        t.studio_end(true);
        assert_eq!(name(&t, 1, 2), "Mine");
    }

    #[test]
    fn a_dual_brush_is_named_whole_whichever_part_shows() {
        let s = CanvasSession::new(64, 64);
        // in the set of ours from before, whose brushes are no dual brushes
        let l = s.brush_library().len() as u32 - 1;
        // (its brushes the user's own: ones the app comes with don't combine)
        s.shared.lock().library[l as usize].slots.iter_mut().for_each(|slot| slot.origin = None);
        assert!(s.select_brush(l, 0) && s.combine_brushes(l, 0, 1));
        s.studio_begin();
        s.studio_show_second(true);
        assert_eq!(s.set_studio_name("Pair".to_owned()), "Pair");
        s.studio_end(true);
        assert_eq!(name(&s, l as usize, 0), "Pair");
    }
}

#[cfg(test)]
mod pages_tests {
    /// The tester's tablet held upright, wider than a small one: the pages are listed by name on
    /// the card (they were icons in a narrow rail, the dual brush's previews cut off); a small
    /// tablet upright (744 across) keeps the rail, as measured.
    #[test]
    fn a_wide_upright_studio_lists_its_pages_by_name() {
        for wide in [810.0, 820.0, 834.0, 1024.0] {
            assert!(super::studio_pages_named(wide), "{wide}");
        }
        for narrow in [744.0, 768.0, 800.0] {
            assert!(!super::studio_pages_named(narrow), "{narrow}");
        }
    }
}
