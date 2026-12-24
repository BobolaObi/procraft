//! The interface's look, as the Android app has it (ui/Theme.kt, ui/Type.kt, ui/Icons.kt): its
//! colours and sizes (points, which are its dp), the Inter type it bundles, and its icons and
//! shapes, drawn at the size they show.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use egui::text::{LayoutJob, TextFormat};
use egui::{Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, TextureHandle, TextureOptions, Ui, pos2, vec2};
use resvg::tiny_skia;

use crate::icons::Icon;

/// The light interface (Prefs) is on: panels and bars go light grey with dark text.
static LIGHT: AtomicBool = AtomicBool::new(false);

pub fn light() -> bool {
    LIGHT.load(Ordering::Relaxed)
}

pub fn set_light(on: bool) {
    LIGHT.store(on, Ordering::Relaxed);
}

/// The accent a plugin gives the interface (0xRRGGBB with the top byte set), or 0: as measured.
static ACCENT_GIVEN: AtomicU32 = AtomicU32::new(0);

/// The interface's blues: the accent, the Done buttons' and the menus' (0xRRGGBB). Each is drawn in
/// a plugin's accent while one gives it.
const BLUES: [u32; 4] = [0x0076FD, 0x0190FF, 0x0A84FF, 0x007AFF];

/// The accent (0xRRGGBB) as a plugin gives it, or none: the interface's own blues.
pub fn set_accent(rgb: Option<u32>) {
    ACCENT_GIVEN.store(rgb.map_or(0, |rgb| 0xFF00_0000 | (rgb & 0xFF_FFFF)), Ordering::Relaxed);
}

/// `v` (0xAARRGGBB), or the accent a plugin gives where `v` is one of the interface's blues (its
/// alpha kept).
fn recoloured(v: u32) -> u32 {
    recolour(v, ACCENT_GIVEN.load(Ordering::Relaxed))
}

/// `v` (0xAARRGGBB) with `given` (as [`ACCENT_GIVEN`] holds it) in place of the interface's blues.
fn recolour(v: u32, given: u32) -> u32 {
    if given != 0 && BLUES.contains(&(v & 0xFF_FFFF)) { (v & 0xFF00_0000) | (given & 0xFF_FFFF) } else { v }
}

/// A colour the interface shows as the first (0xAARRGGBB) while dark, the second while light.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Themed(pub u32, pub u32);

/// A colour as written: the same either way (0xAARRGGBB), or one for each look.
pub trait Shade: Copy {
    /// The colour now, 0xAARRGGBB.
    fn value(self) -> u32;
}

impl Shade for u32 {
    fn value(self) -> u32 {
        self
    }
}

impl Shade for Themed {
    fn value(self) -> u32 {
        if light() { self.1 } else { self.0 }
    }
}

/// The same colour either way.
impl From<u32> for Themed {
    fn from(v: u32) -> Themed {
        Themed(v, v)
    }
}

/// A colour written 0xAARRGGBB, as the Android app writes them (as it is now, for one with a
/// light look).
pub fn argb(v: impl Shade) -> Color32 {
    let [a, r, g, b] = recoloured(v.value()).to_be_bytes();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// A kind's icon and words on a modes track ([`pc::MODES_FILL`]): white on the chosen one's blue,
/// [`pc::MODES_INK`] on the track itself.
pub fn modes_ink(chosen: bool) -> Color32 {
    if chosen { Color32::WHITE } else { argb(pc::MODES_INK) }
}

/// `a` turned `t` (0..1) of the way to `b`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgba_premultiplied(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()), ch(a.a(), b.a()))
}

/// The interface's colours (0xAARRGGBB, dark and light) and sizes (points), named as the Android
/// app's `Pc`.
pub mod pc {
    use super::Themed;

    pub const ACCENT: u32 = 0xFF0076FD;
    /// Text and a menu's words: white, nearly black (black for a menu's) on the light interface.
    pub const TEXT: Themed = Themed(0xFFFFFFFF, 0xFF222222);
    pub const MENU_INK: Themed = Themed(0xFFFFFFFF, 0xFF000000);
    pub const BAR: Themed = Themed(0xE61C1C1C, 0xCFE6E6E6);
    pub const BAR_TEXT: Themed = Themed(0xFFAAAAAA, 0xFF3B3B3B);
    pub const BAR_GLYPH: Themed = Themed(0xFFC7C7C7, 0xFF373737);
    pub const BAR_GLYPH_SELECTED: u32 = 0xFF0076FD;
    pub const ACTION_DISC: Themed = Themed(0xFF141414, 0xFFEDEDED);
    pub const ACTION_GLYPH: Themed = Themed(0xFF969696, 0xFF646464);
    pub const COLOR_RING: Themed = Themed(0xFF969696, 0xFF696969);
    pub const BAR_HEIGHT: f32 = 44.0;
    pub const BAR_MARGIN: f32 = 40.0;
    pub const BAR_BUTTON_WIDTH: f32 = 44.0;
    pub const BAR_BUTTON_HEIGHT: f32 = 38.0;
    pub const GALLERY_WIDTH: f32 = 58.0;
    pub const ACTION_DISC_SIZE: f32 = 32.0;
    pub const COLOR_DOT: f32 = 31.0;

    // the bar and the tracks translucent, each straight over what is behind (#2d2d2d and #676767
    // over white; light 235 and 244); the thumbs opaque (#a6a6a6, white on the light look), each
    // with a soft shadow a point below it
    pub const SIDE_BAR: Themed = Themed(0xE7171717, 0xCFE5E5E5);
    pub const SLIDER_TRACK: Themed = Themed(0xC93E3E3E, 0xBFF0F0F0);
    /// A lighter rim round each track, more of what is behind showing through it (150 over white;
    /// light 249).
    pub const SLIDER_RIM: Themed = Themed(0xB96E6E6E, 0xB9F7F7F7);
    pub const SLIDER_RIM_WIDTH: f32 = 0.8;
    /// A hairline round each track's window in the bar, a little darker than the bar (38 against
    /// the dark bar's 45 over white, about 220 against the light bar's 235).
    pub const SLIDER_EDGE: Themed = Themed(0x28000000, 0x10000000);
    pub const SLIDER_EDGE_WIDTH: f32 = 0.5;
    pub const SLIDER_THUMB: Themed = Themed(0xFFA6A6A6, 0xFFFFFFFF);
    /// A value saved on a slider (a notch): a short bar across the track, mid grey and see-through
    /// on either look, so that it shows on the dark track and the light one (119 over the dark
    /// track's 103 and 162 over the light one's 244, over white).
    pub const NOTCH_MARK: u32 = 0xB3808080;
    /// The modify outline and undo and redo: light, the dark look's grey turned over (105, and
    /// about 204 greyed out over the light bar).
    pub const SIDE_GLYPH: Themed = Themed(0xFF969696, 0xFF696969);
    pub const SIDE_GLYPH_DISABLED: Themed = Themed(0x1AFFFFFF, 0x22000000);
    pub const SIDE_BAR_WIDTH: f32 = 51.0;
    pub const SIDE_BAR_HEIGHT: f32 = 519.0;
    pub const SIDE_BAR_CORNER: f32 = 20.0;
    pub const SLIDER_WIDTH: f32 = 40.0;
    pub const SLIDER_HEIGHT: f32 = 170.0;
    pub const SLIDER_CORNER: f32 = 13.0;
    pub const THUMB_WIDTH: f32 = 32.0;
    pub const THUMB_HEIGHT: f32 = 18.0;
    pub const THUMB_INSET: f32 = 4.0;
    pub const MODIFY_SIZE: f32 = 22.5;
    pub const MODIFY_STROKE: f32 = 2.4;
    pub const MODIFY_CORNER: f32 = 6.0;

    pub const GLASS_MENU_EDGE: Themed = Themed(0x24FFFFFF, 0x14000000);

    /// The band under the top bar a snapped shape or an adjustment shows, translucent over the
    /// canvas, and its words.
    pub const MODE_BAR: Themed = Themed(0xD63B3B3B, 0xD6EEEEEE);
    pub const MODE_TEXT: Themed = Themed(0xFFC5C5C5, 0xFF6A6A6A);
    /// The track of the kinds a snapped shape or an adjustment can be (QuickShape's kinds, Layer /
    /// Pencil) ...
    pub const MODES_FILL: Themed = Themed(0xFF7B7B7B, 0xFFFFFFFF);
    /// ... and the icon and words of the kinds not chosen on it: white on the dark look's grey,
    /// the kinds' dark grey on the light look's white (as the light kinds tracks measure). The
    /// chosen one's are white on the blue.
    pub const MODES_INK: Themed = Themed(0xFFFFFFFF, 0xFF3B3B3B);

    /// The gaps between the tool buttons and between the action buttons for a bar `width` wide:
    /// the room left after both margins picks one of five steps, or where its two ends would run
    /// into each other (a narrow window), the first tighter one that keeps them apart.
    pub fn bar_gaps(width: f32) -> (f32, f32) {
        let room = width - BAR_MARGIN * 2.0;
        let measured = if room < 435.0 {
            (2.0, 4.0)
        } else if room < 530.0 {
            (8.0, 14.0)
        } else if room < 625.0 {
            (26.0, 14.0)
        } else if room < 730.0 {
            (8.0, 14.0)
        } else {
            (26.0, 14.0)
        };
        [measured, (8.0, 14.0)].into_iter().find(|&gaps| bar_needs(gaps) <= width).unwrap_or(TIGHTEST)
    }

    /// The gaps of the narrowest bar.
    pub const TIGHTEST: (f32, f32) = (2.0, 4.0);

    /// The width it takes for the bar's two ends not to meet, its buttons (`tool`, `action`) apart.
    pub fn bar_needs((tool, action): (f32, f32)) -> f32 {
        BAR_MARGIN * 2.0 + GALLERY_WIDTH + (BAR_BUTTON_WIDTH + action) * 4.0 + BAR_BUTTON_WIDTH * 5.0 + tool * 4.0
    }
}

/// How long a button takes to light up, and to go back (seconds).
pub const HIGHLIGHT_ON: f32 = 0.067;
pub const HIGHLIGHT_OFF: f32 = 0.15;

/// How lit `id` is (0..1): it lights up fast and goes back more slowly.
pub fn highlight(ctx: &egui::Context, id: egui::Id, on: bool) -> f32 {
    let time = if on { HIGHLIGHT_ON } else { HIGHLIGHT_OFF };
    ctx.animate_value_with_time(id, if on { 1.0 } else { 0.0 }, time)
}

/// Letter spacing that brings Inter to the measured text widths (em).
const TRACKING: f32 = -0.045;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Regular,
    Medium,
    SemiBold,
    Bold,
}

impl Weight {
    fn name(self) -> &'static str {
        match self {
            Weight::Regular => "Inter-Regular",
            Weight::Medium => "Inter-Medium",
            Weight::SemiBold => "Inter-SemiBold",
            Weight::Bold => "Inter-Bold",
        }
    }

    pub fn font(self, size: f32) -> FontId {
        FontId::new(size, FontFamily::Name(self.name().into()))
    }
}

/// Inter's faces (bundled with the Android app, OFL).
pub static INTER_FACES: [(Weight, &[u8]); 4] = [
    (Weight::Regular, include_bytes!("../../android/app/src/main/assets/fonts/Inter-Regular.ttf")),
    (Weight::Medium, include_bytes!("../../android/app/src/main/assets/fonts/Inter-Medium.ttf")),
    (Weight::SemiBold, include_bytes!("../../android/app/src/main/assets/fonts/Inter-SemiBold.ttf")),
    (Weight::Bold, include_bytes!("../../android/app/src/main/assets/fonts/Inter-Bold.ttf")),
];

/// Inter (bundled with the Android app, OFL) for all text, egui's own fonts behind it for what it
/// lacks, and the system's behind those for other scripts (read on a thread of their own, put in
/// once read).
pub fn install_fonts(ctx: &egui::Context) {
    ctx.set_fonts(fonts(Vec::new()));
    let ctx = ctx.clone();
    let language = procraft_core::app_language();
    std::thread::spawn(move || {
        let system = system_fonts(language);
        if !system.is_empty() {
            ctx.set_fonts(fonts(system));
            ctx.request_repaint();
        }
    });
}

/// Whether the app's language going from `was` to `now` changes which system fonts lead (Chinese,
/// Japanese and Korean have faces of their own for the characters they share): the fonts are
/// installed again for it.
pub fn fonts_follow_language(was: &str, now: &str) -> bool {
    let own_faces = |language: &str| matches!(language, "ja" | "ko" | "zh-Hans" | "zh-Hant");
    was != now && (own_faces(was) || own_faces(now))
}

/// The app's fonts, with `system`'s `(name, font)` after egui's own, each set on Inter's baseline.
fn fonts(system: Vec<(String, egui::FontData)>) -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    let mut fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (name, mut font) in system {
        font.tweak.y_offset_factor = on_inter_s_baseline((*font.font).as_ref(), font.index);
        fonts.font_data.insert(name.clone(), Arc::new(font));
        if let Some(mono) = fonts.families.get_mut(&FontFamily::Monospace) {
            mono.push(name.clone());
        }
        fallback.push(name);
    }
    for &(weight, bytes) in &INTER_FACES {
        let name = weight.name().to_owned();
        fonts.font_data.insert(name.clone(), Arc::new(egui::FontData::from_static(bytes)));
        let mut family = vec![name];
        family.extend(fallback.iter().cloned());
        fonts.families.insert(FontFamily::Name(weight.name().into()), family);
    }
    fonts
        .families
        .insert(FontFamily::Proportional, [Weight::Regular.name().to_owned()].into_iter().chain(fallback).collect());
    fonts
}

/// A face's line metrics as its text is laid out (parts of its size): its ascent, and its height
/// (ascent and descent and the gap between lines): OS/2's typographic ones where it says to use
/// them, else hhea's. Read from `bytes`, face `index` of a collection; none where they can't be.
fn line_metrics(bytes: &[u8], index: u32) -> Option<(f32, f32)> {
    let u16_at = |at: usize| bytes.get(at..at + 2).and_then(|b| b.try_into().ok()).map(u16::from_be_bytes);
    let i16_at = |at: usize| bytes.get(at..at + 2).and_then(|b| b.try_into().ok()).map(i16::from_be_bytes);
    let u32_at = |at: usize| bytes.get(at..at + 4).and_then(|b| b.try_into().ok()).map(u32::from_be_bytes);
    let face = if bytes.starts_with(b"ttcf") {
        if index >= u32_at(8)? {
            return None;
        }
        u32_at(12 + 4 * index as usize)? as usize
    } else {
        0
    };
    let tables = usize::from(u16_at(face + 4)?);
    let table = |tag: &[u8; 4]| {
        (0..tables).find_map(|i| {
            let record = face + 12 + 16 * i;
            (bytes.get(record..record + 4)? == tag).then(|| u32_at(record + 8).map(|at| at as usize)).flatten()
        })
    };
    let units = f32::from(u16_at(table(b"head")? + 18)?.max(1));
    let hhea = table(b"hhea")?;
    let os2 = table(b"OS/2");
    let typo = os2.and_then(|at| u16_at(at + 62)).is_some_and(|selection| selection & 0x80 != 0);
    let (ascent, descent, gap) = match os2.filter(|_| typo) {
        Some(at) => (i16_at(at + 68)?, i16_at(at + 70)?, i16_at(at + 72)?),
        None => (i16_at(hhea + 4)?, i16_at(hhea + 6)?, i16_at(hhea + 8)?),
    };
    let [ascent, descent, gap] = [ascent, descent, gap].map(|v| f32::from(v) / units);
    Some((ascent, ascent - descent + gap))
}

/// How far down (a part of its size) a fallback face's glyphs go to sit on Inter's baseline: text
/// sets a face of other line metrics in the middle of Inter's line, which lifts one with a tall
/// line (Japanese's Yu Gothic, a third of its size) or drops one with a short line.
fn on_inter_s_baseline(bytes: &[u8], index: u32) -> f32 {
    let inter = INTER_FACES.first().and_then(|(_, bytes)| line_metrics(bytes, 0));
    match (inter, line_metrics(bytes, index)) {
        (Some((ascent, height)), Some((face_ascent, face_height))) => {
            ascent - (face_ascent + (height - face_height) / 2.0)
        }
        _ => 0.0,
    }
}

/// A Mac's fonts for the scripts Inter and egui's own lack (as the other systems' below), found by
/// their families through Core Text (where the files are differs from one release to the next):
/// `(name, font)` each, a collection's own face of the family.
#[cfg(target_os = "macos")]
fn system_fonts(language: &str) -> Vec<(String, egui::FontData)> {
    const FAMILIES: &[&str] = &[
        "PingFang SC",
        "Hiragino Sans GB",
        "Apple SD Gothic Neo",
        "Kohinoor Devanagari", // i18n: literal
        "Sama Gurmukhi",       // i18n: literal
        "Tamil Sangam MN",     // i18n: literal
        "Telugu Sangam MN",    // i18n: literal
        "Thonburi",            // i18n: literal
        "Arial Unicode MS",
        "Apple Symbols",
    ];
    let mut read: Vec<(std::path::PathBuf, String)> = Vec::new();
    let preferred = match language {
        "ja" => Some("Hiragino Sans"),       // i18n: literal
        "ko" => Some("Apple SD Gothic Neo"), // i18n: literal
        "zh-Hant" => Some("PingFang TC"),    // i18n: literal
        _ => None,
    };
    preferred
        .into_iter()
        .chain(FAMILIES.iter().copied())
        .filter_map(|family| {
            let (file, face) = core_text::font_file(family)?;
            // two families in one face are read once
            if read.contains(&(file.clone(), face.clone())) {
                return None;
            }
            let bytes = std::fs::read(&file).ok()?;
            let index = font_face_index(&bytes, |name| name == face);
            read.push((file, face));
            let mut font = egui::FontData::from_owned(bytes);
            font.index = index;
            Some((format!("system {family}"), font))
        })
        .collect()
}

/// Which face of the collection in `bytes` has a PostScript name that `is` the one wanted: the first
/// where none has.
#[cfg(any(unix, test))]
fn font_face_index(bytes: &[u8], is: impl Fn(&str) -> bool) -> u32 {
    swash::FontDataRef::new(bytes)
        .and_then(|data| {
            data.fonts().position(|font| {
                let name = font.localized_strings().find_by_id(swash::StringId::PostScript, None);
                name.is_some_and(|name| is(&name.to_string()))
            })
        })
        .and_then(|i| u32::try_from(i).ok())
        .unwrap_or(0)
}

/// Core Text's calls for the fonts' files, unsafe as the system's are.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod core_text {
    use std::path::PathBuf;

    use objc2_core_foundation::{CFString, CFURL};
    use objc2_core_text::{CTFont, kCTFontURLAttribute};

    /// The file of the font family `family` and the PostScript name of its face, if the system
    /// has it (asked for one it lacks, Core Text gives another family).
    pub fn font_file(family: &str) -> Option<(PathBuf, String)> {
        // SAFETY: no matrix (the font as it is); the attribute asked of it is its file's URL
        unsafe {
            let font = CTFont::with_name(&CFString::from_str(family), 12.0, std::ptr::null());
            if font.family_name().to_string() != family {
                return None;
            }
            let url = font.attribute(kCTFontURLAttribute)?.downcast::<CFURL>().ok()?;
            Some((url.to_file_path()?, font.post_script_name().to_string()))
        }
    }
}

/// The system's fonts for the scripts Inter and egui's own lack (Chinese, Japanese, Korean,
/// Arabic, Hebrew, Indic, Thai, ...), those of them it has: names (a brush's from another app,
/// an artwork's typed in any language) shown as written. `(name, font)` each.
#[cfg(not(unix))]
fn system_fonts(language: &str) -> Vec<(String, egui::FontData)> {
    let dir =
        std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into())).join("Fonts");
    let files = [
        "msyh.ttc",
        "malgun.ttf",
        "segoeui.ttf",
        "Nirmala.ttc",
        "LeelawUI.ttf",
        "ebrima.ttf",
        "gadugi.ttf",
        "seguisym.ttf",
    ];
    let preferred: &[&str] = match language {
        "ja" => &["YuGothR.ttc", "msgothic.ttc"],
        "ko" => &["malgun.ttf"],
        "zh-Hant" => &["msjh.ttc"],
        _ => &[],
    };
    preferred
        .iter()
        .copied()
        .chain(files.into_iter().filter(|file| !preferred.contains(file)))
        .filter_map(|file| {
            let bytes = std::fs::read(dir.join(file)).ok()?;
            Some((format!("system {file}"), egui::FontData::from_owned(bytes)))
        })
        .collect()
}

/// As above on Linux, from wherever the system keeps its fonts.
#[cfg(all(unix, not(target_os = "macos")))]
fn system_fonts(language: &str) -> Vec<(String, egui::FontData)> {
    linux_fonts(&procraft_core::linux_font_files(), language)
}

/// Those of `files`, a Linux system's fonts, that are for the scripts Inter and egui's own lack:
/// `(name, font)` each, its face for `language` where it has several.
#[cfg(any(all(unix, not(target_os = "macos")), test))]
fn linux_fonts(files: &[std::path::PathBuf], language: &str) -> Vec<(String, egui::FontData)> {
    const WANTED: [&str; 10] = [
        "NotoSansCJK-Regular.ttc",
        "DroidSansFallbackFull.ttf",
        "NotoSansArabic-Regular.ttf",
        "NotoSansHebrew-Regular.ttf",
        "NotoSansDevanagari-Regular.ttf",
        "NotoSansGurmukhi-Regular.ttf",
        "NotoSansTamil-Regular.ttf",
        "NotoSansTelugu-Regular.ttf",
        "NotoSansThai-Regular.ttf",
        "DejaVuSans.ttf",
    ];
    WANTED
        .iter()
        .filter_map(|&wanted| {
            let bytes = std::fs::read(font_named(files, wanted)?).ok()?;
            let face = match language {
                "ja" => Some("NotoSansCJKjp"),
                "ko" => Some("NotoSansCJKkr"),
                "zh-Hans" => Some("NotoSansCJKsc"),
                "zh-Hant" => Some("NotoSansCJKtc"),
                _ => None,
            }
            .filter(|_| wanted.starts_with("NotoSansCJK"));
            // (a file of every weight names its faces by the lightest)
            let index = face.map_or(0, |face| {
                font_face_index(&bytes, |name| {
                    name.strip_prefix(face).is_some_and(|weight| matches!(weight, "-Regular" | "-Thin"))
                })
            });
            let mut font = egui::FontData::from_owned(bytes);
            font.index = index;
            // a file of every weight starts at its lightest, or at whichever it likes
            if font.variation_axes().iter().any(|axis| axis.tag == "wght") {
                font.tweak.coords.push(b"wght", 400.0);
            }
            Some((format!("system {wanted}"), font))
        })
        .collect()
}

/// The one of `files` that is the font `wanted`, whatever its folder; else the font's file of every
/// weight, as systems name those (`NotoSansThai[wdth,wght].ttf`, `NotoSansThai.ttf`,
/// `NotoSansCJK-VF.ttc`, `NotoSansCJK-VF.otf.ttc`).
#[cfg(any(all(unix, not(target_os = "macos")), test))]
fn font_named<'a>(files: &'a [std::path::PathBuf], wanted: &str) -> Option<&'a std::path::PathBuf> {
    let find = |is: &dyn Fn(&str) -> bool| {
        files.iter().find(|file| file.file_name().and_then(|name| name.to_str()).is_some_and(is))
    };
    find(&|name| name == wanted).or_else(|| {
        let (family, kind) = wanted.split_once("-Regular")?;
        find(&|name| {
            let weights = name.strip_prefix(family).and_then(|rest| rest.strip_suffix(kind));
            weights.is_some_and(|w| matches!(w, "" | "-VF" | "-VF.otf") || (w.starts_with('[') && w.ends_with(']')))
        })
    })
}

/// Text in runs of weights, `size` points, placed by `align` at `at`; returns where it went.
pub fn text_runs(
    painter: &Painter,
    at: Pos2,
    align: Align2,
    runs: &[(&str, Weight)],
    size: f32,
    colour: Color32,
) -> Rect {
    tracked_runs(painter, at, align, runs, size, colour, TRACKING)
}

/// The tracking (em) that brings the face to the measured widths of rows' labels near 15 points,
/// where [`TRACKING`] (set over 18-24 point labels) draws them narrower.
pub const ROW_TRACKING: f32 = -0.024;

/// Text of one weight, its letters `tracking` em apart; see [`text_runs`].
#[allow(clippy::too_many_arguments)]
pub fn text_tracked(
    painter: &Painter,
    at: Pos2,
    align: Align2,
    text: &str,
    size: f32,
    weight: Weight,
    colour: Color32,
    tracking: f32,
) -> Rect {
    tracked_runs(painter, at, align, &[(text, weight)], size, colour, tracking)
}

fn tracked_runs(
    painter: &Painter,
    at: Pos2,
    align: Align2,
    runs: &[(&str, Weight)],
    size: f32,
    colour: Color32,
    tracking: f32,
) -> Rect {
    let galley = layout_job(painter, runs_job(runs, size, colour, tracking));
    let rect = align.anchor_size(at, galley.size());
    draw_layout(painter, rect.min, galley, colour);
    rect
}

/// How small text that doesn't fit its room may be drawn, a part of its size: under it, the words
/// are cut short (or wrapped, where their row can grow).
pub const FIT_LEAST: f32 = 0.8;

/// Text of one weight given `room` points across: as [`text`] draws it where it fits; else smaller
/// in half-point steps, down to [`FIT_LEAST`] of `size`; else, at that, cut short with an
/// ellipsis, the whole of it in a tip while the pointer rests on it. Smaller, it keeps the middle
/// line the whole would have had. Returns where it went.
#[allow(clippy::too_many_arguments)]
pub fn text_in(
    painter: &Painter,
    at: Pos2,
    align: Align2,
    text: &str,
    size: f32,
    weight: Weight,
    colour: Color32,
    room: f32,
) -> Rect {
    let (layout, cut, natural) = fit_layout(painter, &[(text, weight)], size, colour, TRACKING, room);
    // where the whole would have gone across, its middle line kept
    let shown = layout.size();
    let across = align.anchor_size(at, vec2(shown.x, natural.y));
    let rect = Rect::from_min_size(pos2(across.left(), across.center().y - shown.y / 2.0), shown);
    draw_layout(painter, rect.min, layout, colour);
    if cut {
        whole_in_a_tip(painter, rect, text);
    }
    rect
}

/// Text of one weight, its letters `tracking` em apart (0: as the face has them), laid out for
/// `room` points across as [`text_in`] lays it out, for a caller that places it itself; and whether
/// it is cut short (see [`whole_in_a_tip`]).
pub fn fitted(
    painter: &Painter,
    text: &str,
    (size, weight, tracking): (f32, Weight, f32),
    colour: Color32,
    room: f32,
) -> (TextLayout, bool) {
    let (layout, cut, _) = fit_layout(painter, &[(text, weight)], size, colour, tracking, room);
    (layout, cut)
}

/// The size (points) text of `size` is drawn at in `room`, as [`text_in`] draws it: `size` where it
/// fits, else the largest half-point step down to [`FIT_LEAST`] of it where it fits; none where it
/// doesn't fit even then (it is cut short).
#[cfg(test)]
pub fn fitted_size(painter: &Painter, text: &str, size: f32, weight: Weight, room: f32) -> Option<f32> {
    fit_size(painter, &[(text, weight)], size, TRACKING, room)
}

fn runs_job(runs: &[(&str, Weight)], size: f32, colour: Color32, tracking: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    for (text, weight) in runs {
        let format = TextFormat {
            font_id: weight.font(size),
            color: colour,
            extra_letter_spacing: tracking * size,
            ..Default::default()
        };
        job.append(text, 0.0, format);
    }
    job
}

/// Slack for measuring against a room: a width this much over it still fits.
const FIT_SLACK: f32 = 0.01;
/// How much smaller at a time text is tried at to fit its room (points).
const FIT_STEP: f32 = 0.5;

fn fit_size(painter: &Painter, runs: &[(&str, Weight)], size: f32, tracking: f32, room: f32) -> Option<f32> {
    #[cfg(test)]
    FIT_TRIALS.with(|trials| trials.set(trials.get() + 1));
    let width = |s: f32| layout_job(painter, runs_job(runs, s, Color32::WHITE, tracking)).size().x;
    let least = size * FIT_LEAST;
    let mut s = size;
    while s >= least - FIT_SLACK {
        if width(s) <= room + FIT_SLACK {
            return Some(s);
        }
        s -= FIT_STEP;
    }
    None
}

/// `runs` laid out for `room`: whole, smaller, or cut short at [`FIT_LEAST`] (true); and the size
/// the whole has.
fn fit_layout(
    painter: &Painter,
    runs: &[(&str, Weight)],
    size: f32,
    colour: Color32,
    tracking: f32,
    room: f32,
) -> (TextLayout, bool, egui::Vec2) {
    let whole = layout_job(painter, runs_job(runs, size, colour, tracking));
    let natural = whole.size();
    if natural.x <= room + FIT_SLACK {
        return (whole, false, natural);
    }
    // the size it fits at, worked out once for these words in this room (each size tried is a
    // layout, and in other scripts a picture drawn)
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for (text, weight) in runs {
        (text, weight.name()).hash(&mut hasher);
    }
    (size.to_bits(), tracking.to_bits(), room.to_bits(), painter.ctx().pixels_per_point().to_bits()).hash(&mut hasher);
    let key = hasher.finish();
    let id = egui::Id::unique("sizes text fits at");
    type Sizes = HashMap<u64, Option<f32>>;
    let known = painter.ctx().data_mut(|data| data.get_temp_mut_or_default::<Sizes>(id).get(&key).copied());
    let fits = known.unwrap_or_else(|| {
        let fits = fit_size(painter, runs, size, tracking, room);
        painter.ctx().data_mut(|data| {
            let sizes = data.get_temp_mut_or_default::<Sizes>(id);
            if sizes.len() >= 4096 {
                sizes.clear();
            }
            sizes.insert(key, fits);
        });
        fits
    });
    let (layout, cut) = match fits {
        Some(s) => (layout_job(painter, runs_job(runs, s, colour, tracking)), false),
        None => {
            let mut job = runs_job(runs, size * FIT_LEAST, colour, tracking);
            job.wrap = egui::text::TextWrapping {
                max_width: room.max(1.0),
                max_rows: 1,
                break_anywhere: true,
                overflow_character: Some('\u{2026}'),
            };
            (layout_job(painter, job), true)
        }
    };
    #[cfg(test)]
    FITTED.with(|fitted| fitted.borrow_mut().push((runs.iter().map(|(text, _)| *text).collect(), cut)));
    (layout, cut, natural)
}

/// `words`, cut short where they show at `rect`, shown whole in a tip while the pointer rests on
/// them.
pub fn whole_in_a_tip(painter: &Painter, rect: Rect, words: &str) {
    let ctx = painter.ctx();
    let Some(at) = ctx.pointer_hover_pos() else { return };
    // (not where something else lies over them)
    let over = ctx.layer_id_at(at).is_some_and(|layer| layer != painter.layer_id());
    if !rect.contains(at) || !painter.clip_rect().contains(at) || over {
        return;
    }
    let id = egui::Id::unique(("words cut short", words));
    let tip = egui::Tooltip::always_open(ctx.clone(), painter.layer_id(), id, egui::PopupAnchor::Pointer);
    let _ = tip.show(|ui| ui.label(words));
}

#[cfg(test)]
thread_local! {
    /// Tests' record of the text [`text_in`] drew smaller or cut short (true), since it was last
    /// taken.
    static FITTED: std::cell::RefCell<Vec<(String, bool)>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
thread_local! {
    /// Tests' count of the times a text's size for its room was worked out.
    static FIT_TRIALS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Tests: the text drawn smaller or cut short (true) since this was last asked.
#[cfg(test)]
pub fn take_fitted() -> Vec<(String, bool)> {
    FITTED.with(|fitted| std::mem::take(&mut *fitted.borrow_mut()))
}

/// Text of one weight, `size` points, wrapped `width` wide, laid out to be drawn.
pub fn wrapped(painter: &Painter, text: &str, size: f32, weight: Weight, colour: Color32, width: f32) -> TextLayout {
    wrapped_rows(painter, text, size, weight, colour, width, usize::MAX)
}

/// [`wrapped`], in at most `rows` lines, what doesn't fit cut off with an ellipsis.
pub fn wrapped_rows(
    painter: &Painter,
    text: &str,
    size: f32,
    weight: Weight,
    colour: Color32,
    width: f32,
    rows: usize,
) -> TextLayout {
    let mut job = LayoutJob::default();
    let format = TextFormat {
        font_id: weight.font(size),
        color: colour,
        extra_letter_spacing: TRACKING * size,
        ..Default::default()
    };
    job.append(text, 0.0, format);
    job.wrap.max_width = width;
    job.wrap.max_rows = rows;
    layout_job(painter, job)
}

/// Some of a text's words, in a style of their own.
pub struct Span<'a> {
    pub text: &'a str,
    pub weight: Weight,
    pub ink: Color32,
    pub italic: bool,
    pub underline: bool,
    /// In a fixed-width face on this fill: code.
    pub code: Option<Color32>,
}

impl<'a> Span<'a> {
    pub fn new(text: &'a str, weight: Weight, ink: Color32) -> Span<'a> {
        Span { text, weight, ink, italic: false, underline: false, code: None }
    }
}

/// `spans` one after another, wrapped together `width` wide, their lines `line_height` apart.
pub fn wrapped_spans(painter: &Painter, spans: &[Span], size: f32, line_height: f32, width: f32) -> TextLayout {
    let mut job = LayoutJob::default();
    for span in spans {
        let format = TextFormat {
            font_id: if span.code.is_some() { FontId::monospace(size * 0.92) } else { span.weight.font(size) },
            color: span.ink,
            background: span.code.unwrap_or(Color32::TRANSPARENT),
            italics: span.italic,
            underline: if span.underline { egui::Stroke::new(1.0, span.ink) } else { egui::Stroke::NONE },
            extra_letter_spacing: if span.code.is_some() { 0.0 } else { TRACKING * size },
            valign: egui::Align::Center,
            ..Default::default()
        };
        job.append(span.text, 0.0, format);
    }
    job.wrap.max_width = width;
    // laid out in the font's own line height, then set apart: a line under words, and code's fill,
    // go by a line's height, and would be far below them
    match layout_job(painter, job.clone()) {
        TextLayout::Shaped { .. } => {
            job.sections.iter_mut().for_each(|section| section.format.line_height = Some(line_height));
            layout_job(painter, job)
        }
        TextLayout::Galley(galley) => {
            let mut galley = (*galley).clone();
            let scale = galley.pixels_per_point;
            let mut bounds = Rect::NOTHING;
            for (i, row) in galley.rows.iter_mut().enumerate() {
                let y = i as f32 * line_height + (line_height - row.row.size.y) / 2.0;
                row.pos.y = (y * scale).round() / scale;
                bounds = bounds.union(row.row.visuals.mesh_bounds.translate(row.pos.to_vec2()));
            }
            galley.mesh_bounds = bounds;
            galley.rect.max.y = galley.rows.len() as f32 * line_height;
            TextLayout::Galley(Arc::new(galley))
        }
    }
}

/// Text wrapped `width` wide with its lines centred (about x = 0 where it is drawn) and
/// `line_height` apart.
pub fn wrapped_centred(
    painter: &Painter,
    text: &str,
    size: f32,
    weight: Weight,
    colour: Color32,
    width: f32,
    line_height: f32,
) -> TextLayout {
    let mut job = LayoutJob::default();
    let format = TextFormat {
        font_id: weight.font(size),
        color: colour,
        extra_letter_spacing: TRACKING * size,
        line_height: Some(line_height),
        ..Default::default()
    };
    job.append(text, 0.0, format);
    job.wrap.max_width = width;
    job.halign = egui::Align::Center;
    layout_job(painter, job)
}

/// How far across (points) the pointer has gone since the last frame while held on `response`, a
/// slider; `held` keeps which slider is held and where the pointer was.
pub fn dragged_by(held: &mut Option<(egui::Id, f32)>, response: &egui::Response) -> f32 {
    match response.interact_pointer_pos().filter(|_| response.is_pointer_button_down_on()) {
        Some(p) => {
            let moved = match *held {
                Some((id, x)) if id == response.id => p.x - x,
                _ => 0.0,
            };
            *held = Some((response.id, p.x));
            moved
        }
        None => {
            if held.is_some_and(|(id, _)| id == response.id) {
                *held = None;
            }
            0.0
        }
    }
}

/// How wide `text` of one weight is at `size` points, as [`text`] draws it.
pub fn text_width(painter: &Painter, text: &str, size: f32, weight: Weight) -> f32 {
    let mut job = LayoutJob::default();
    let format = TextFormat { font_id: weight.font(size), extra_letter_spacing: TRACKING * size, ..Default::default() };
    job.append(text, 0.0, format);
    layout_job(painter, job).size().x
}

/// Text of one weight; see [`text_runs`].
pub fn text(
    painter: &Painter,
    at: Pos2,
    align: Align2,
    text: &str,
    size: f32,
    weight: Weight,
    colour: Color32,
) -> Rect {
    text_runs(painter, at, align, &[(text, weight)], size, colour)
}

#[derive(Clone)]
pub enum TextLayout {
    Galley(Arc<egui::Galley>),
    Shaped { texture: TextureHandle, size: egui::Vec2, scale: f32, centered: bool },
}

impl TextLayout {
    pub fn size(&self) -> egui::Vec2 {
        match self {
            Self::Galley(galley) => galley.size(),
            Self::Shaped { size, .. } => *size,
        }
    }

    /// Which character is at `at` (from its corner), if one is; none for text drawn by the system's
    /// shaping, which doesn't say.
    pub fn char_at(&self, at: egui::Vec2) -> Option<usize> {
        let Self::Galley(galley) = self else { return None };
        let mut before = 0;
        for row in &galley.rows {
            let inside = at - row.pos.to_vec2();
            if (0.0..row.row.size.y).contains(&inside.y) {
                let over = |g: &egui::epaint::text::Glyph| (0.0..g.advance_width).contains(&(inside.x - g.pos.x));
                return row.row.glyphs.iter().position(over).map(|i| before + i);
            }
            before += row.row.glyphs.len() + usize::from(row.ends_with_newline);
        }
        None
    }
}

pub fn layout(painter: &Painter, text: String, font: FontId, ink: Color32, width: f32) -> TextLayout {
    layout_job(painter, LayoutJob::simple(text, font, ink, width))
}

pub fn layout_no_wrap(painter: &Painter, text: String, font: FontId, ink: Color32) -> TextLayout {
    layout(painter, text, font, ink, f32::INFINITY)
}

pub fn layout_job(painter: &Painter, job: LayoutJob) -> TextLayout {
    // Keep Arabic runs, Indic conjuncts and Thai marks together through font fallback.
    if !job
        .text
        .chars()
        .any(|ch| matches!(ch, '\u{0600}'..='\u{0a7f}' | '\u{0b80}'..='\u{0c7f}' | '\u{0e00}'..='\u{0e7f}' | '\u{fb50}'..='\u{feff}'))
    {
        return TextLayout::Galley(painter.layout_job(job));
    }
    let scale = painter.ctx().pixels_per_point();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    job.hash(&mut hasher);
    scale.to_bits().hash(&mut hasher);
    let id = egui::Id::unique("shaped_interface_text");
    let key = hasher.finish();
    type Cache = HashMap<u64, TextLayout>;
    if let Some(shaped) = painter.ctx().data_mut(|data| data.get_temp_mut_or_default::<Cache>(id).get(&key).cloned()) {
        return shaped;
    }
    crate::text::fonts_ready();
    let runs = job
        .sections
        .iter()
        .map(|section| {
            let format = &section.format;
            let size = format.font_id.size;
            let weight = match &format.font_id.family {
                FontFamily::Name(name) if name.as_ref() == Weight::Medium.name() => 500,
                FontFamily::Name(name) if name.as_ref() == Weight::SemiBold.name() => 600,
                FontFamily::Name(name) if name.as_ref() == Weight::Bold.name() => 700,
                _ => 400,
            };
            procraft_core::InterfaceRun {
                text: &job.text[section.byte_range.start.0..section.byte_range.end.0],
                size,
                line_height: format.line_height.unwrap_or(size * 1.2),
                weight,
                colour: format.color.to_srgba_unmultiplied(),
            }
        })
        .collect::<Vec<_>>();
    let centered = job.halign == egui::Align::Center;
    let width = job.wrap.max_width.is_finite().then_some(job.wrap.max_width);
    let Some(drawn) = procraft_core::draw_interface_text(&runs, scale, width, centered, job.wrap.max_rows) else {
        return TextLayout::Galley(painter.layout_job(job));
    };
    let image = egui::ColorImage::from_rgba_premultiplied(drawn.pixels, &drawn.rgba);
    let texture = painter.ctx().load_texture("shaped_interface_text", image, TextureOptions::LINEAR);
    #[cfg(test)]
    SHAPED_WORDS.with(|words| words.borrow_mut().insert(texture.id(), (job.text.clone(), shaped_ink(&drawn, scale))));
    let shaped = TextLayout::Shaped { texture, size: drawn.size.into(), scale, centered };
    painter.ctx().data_mut(|data| {
        let cache = data.get_temp_mut_or_default::<Cache>(id);
        if cache.len() >= 256 {
            cache.clear();
        }
        cache.insert(key, shaped.clone());
    });
    shaped
}

#[cfg(test)]
thread_local! {
    /// Tests' record of the words each texture of text drawn by the system's shaping holds, and
    /// where their ink is in it (points from its corner).
    static SHAPED_WORDS: std::cell::RefCell<HashMap<egui::TextureId, (String, Rect)>> = Default::default();
}

/// Where the ink of shaped text `drawn` at `scale` pixels a point is in its picture (points from
/// its corner).
#[cfg(test)]
fn shaped_ink(drawn: &procraft_core::InterfaceText, scale: f32) -> Rect {
    let [w, _] = drawn.pixels;
    let mut ink = Rect::NOTHING;
    for (i, px) in drawn.rgba.as_chunks::<4>().0.iter().enumerate() {
        if px[3] > 0 {
            let (x, y) = ((i % w) as f32, (i / w) as f32);
            ink = ink.union(Rect::from_min_max(pos2(x, y), pos2(x + 1.0, y + 1.0)));
        }
    }
    Rect::from_min_max(ink.min / scale, ink.max / scale)
}

/// The words a texture of shaped text holds, and where their ink is in it (points from its corner).
#[cfg(test)]
pub fn shaped_words(texture: egui::TextureId) -> Option<(String, Rect)> {
    SHAPED_WORDS.with(|words| words.borrow().get(&texture).cloned())
}

/// The fonts for the app's language put in at once, the system's with them (tests: what
/// [`install_fonts`] puts in on a thread of its own).
#[cfg(test)]
pub fn install_fonts_now(ctx: &egui::Context) {
    ctx.set_fonts(fonts(system_fonts(procraft_core::app_language())));
}

pub fn draw_layout(painter: &Painter, at: Pos2, words: TextLayout, ink: Color32) {
    draw_layout_rotated(painter, at, words, ink, 0.0);
}

pub fn draw_layout_rotated(painter: &Painter, at: Pos2, words: TextLayout, ink: Color32, angle: f32) {
    match words {
        TextLayout::Galley(galley) => {
            if angle == 0.0 {
                painter.galley(at, galley, ink);
            } else {
                painter.add(egui::epaint::TextShape::new(at, galley, ink).with_angle(angle));
            }
        }
        TextLayout::Shaped { texture, size, scale, centered } => {
            let x = if centered { -size.x / 2.0 } else { 0.0 };
            let pad = 2.0 / scale;
            let min = vec2(x - pad, -pad);
            let rect = Rect::from_min_size(at + min, texture.size_vec2() / scale);
            let mut mesh = egui::Mesh::with_texture(texture.id());
            mesh.add_rect_with_uv(rect, ALL, Color32::WHITE);
            if angle != 0.0 {
                mesh.rotate(egui::emath::Rot2::from_angle(angle), at);
            }
            painter.add(mesh);
        }
    }
}

/// The whole of a texture.
const ALL: Rect = Rect { min: pos2(0.0, 0.0), max: pos2(1.0, 1.0) };

/// Icons and shapes drawn for the screen's density, kept until it changes.
#[derive(Default)]
pub struct Look {
    icons: HashMap<(&'static str, u32), TextureHandle>,
    /// Icons a plugin draws (path data on the icons' grid), by it and their size in pixels.
    path_icons: HashMap<(String, u32), TextureHandle>,
    /// Each drawn shape's texture and what it was drawn from.
    shapes: HashMap<&'static str, (u64, TextureHandle)>,
    /// How many times as big as its points what is drawn on a layer shows, where that isn't 1: a
    /// part of the interface a plugin sizes. Its icons and shapes are drawn for the pixels they
    /// show on.
    zooms: HashMap<egui::LayerId, f32>,
}

impl Look {
    /// What is drawn on `layer` from now on shows `zoom` times as big as its points (1: as they
    /// are).
    pub fn set_zoom(&mut self, layer: egui::LayerId, zoom: f32) {
        if zoom == 1.0 {
            self.zooms.remove(&layer);
        } else {
            self.zooms.insert(layer, zoom);
        }
    }

    /// How many pixels a point of what `ui` draws shows on.
    fn pixels_per_point(&self, ui: &Ui) -> f32 {
        let ppp = ui.ctx().pixels_per_point();
        self.zooms.get(&ui.layer_id()).map_or(ppp, |zoom| ppp * zoom)
    }

    /// `icon` shown `width` points across (its frame scaled to it), centred at `centre`, in `colour`.
    pub fn icon(&mut self, ui: &Ui, icon: &Icon, centre: Pos2, width: f32, colour: Color32) {
        self.icon_on(ui, ui.painter(), icon, centre, width, colour);
    }

    /// [`Look::icon`] drawn with `painter`, within what it clips to.
    pub fn icon_on(&mut self, ui: &Ui, painter: &Painter, icon: &Icon, centre: Pos2, width: f32, colour: Color32) {
        let ppp = self.pixels_per_point(ui);
        let px = (width * ppp).round().max(1.0) as u32;
        let texture = self
            .icons
            .entry((icon.name, px))
            .or_insert_with(|| icon_texture(ui.ctx(), icon.name, raster_icon(icon, px)));
        let height = width * icon.height / icon.width;
        painter.image(texture.id(), Rect::from_center_size(centre, vec2(width, height)), ALL, colour);
    }

    /// A plugin's icon, SVG path data on the interface icons' 24-unit grid (as the core checked and
    /// wrote it), filled even-odd to fill `rect`, in `colour`.
    pub fn path_icon(&mut self, ui: &Ui, d: &str, rect: Rect, colour: Color32) {
        let ppp = self.pixels_per_point(ui);
        let px = (rect.width() * ppp).round().max(1.0) as u32;
        let texture = self.path_icons.entry((d.to_owned(), px)).or_insert_with(|| {
            let icon = Icon { name: "plugin icon", width: 24.0, height: 24.0, parts: &[] };
            let svg = format!(r##"<path d="{d}" fill="#fff" fill-rule="evenodd"/>"##);
            ui.ctx().load_texture("plugin icon", raster_svg(&icon, &svg, px), TextureOptions::LINEAR)
        });
        ui.painter().image(texture.id(), rect, ALL, colour);
    }

    /// `icon` stretched to fill `rect` (drawn as wide as it, then squeezed or stretched to its
    /// height), in `colour`.
    pub fn icon_in(&mut self, ui: &Ui, icon: &Icon, rect: Rect, colour: Color32) {
        let ppp = self.pixels_per_point(ui);
        let px = (rect.width() * ppp).round().max(1.0) as u32;
        let texture = self
            .icons
            .entry((icon.name, px))
            .or_insert_with(|| icon_texture(ui.ctx(), icon.name, raster_icon(icon, px)));
        ui.painter().image(texture.id(), rect, ALL, colour);
    }

    /// A shape drawn by `draw` (into a pixmap of `rect` at the screen's density, scaled so its
    /// units are points from `rect`'s corner), kept as `slot` until `key` changes.
    pub fn shape(
        &mut self,
        ui: &Ui,
        slot: &'static str,
        key: impl Hash,
        rect: Rect,
        draw: impl FnOnce(&mut tiny_skia::Pixmap, tiny_skia::Transform),
    ) {
        let ppp = self.pixels_per_point(ui);
        let (w, h) = ((rect.width() * ppp).ceil().max(1.0) as u32, (rect.height() * ppp).ceil().max(1.0) as u32);
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        // drawn again when the interface turns light or dark
        (key, w, h, light()).hash(&mut hasher);
        let hash = hasher.finish();
        let fresh = self.shapes.get(slot).is_none_or(|(at, _)| *at != hash);
        if fresh && let Some(mut pixmap) = tiny_skia::Pixmap::new(w, h) {
            draw(&mut pixmap, tiny_skia::Transform::from_scale(ppp, ppp));
            let image = egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], pixmap.data());
            match self.shapes.get_mut(slot) {
                Some((at, texture)) => {
                    texture.set(image, TextureOptions::LINEAR);
                    *at = hash;
                }
                None => {
                    let texture = ui.ctx().load_texture(slot, image, TextureOptions::LINEAR);
                    self.shapes.insert(slot, (hash, texture));
                }
            }
        }
        if let Some((_, texture)) = self.shapes.get(slot) {
            let shown = Rect::from_min_size(rect.min, vec2(w as f32, h as f32) / ppp);
            ui.painter().image(texture.id(), shown, ALL, Color32::WHITE);
        }
    }
}

/// `icon` drawn white `px` pixels across.
/// An icon's picture made a texture (tests note where its ink is).
fn icon_texture(ctx: &egui::Context, name: &str, image: egui::ColorImage) -> TextureHandle {
    #[cfg(test)]
    let ink = picture_ink(&image);
    let texture = ctx.load_texture(name, image, TextureOptions::LINEAR);
    #[cfg(test)]
    ICON_INK.with(|icons| icons.borrow_mut().insert(texture.id(), ink));
    texture
}

#[cfg(test)]
thread_local! {
    /// Tests' record of where each icon texture's ink is (parts of its width and height).
    static ICON_INK: std::cell::RefCell<HashMap<egui::TextureId, Rect>> = Default::default();
}

/// Where an icon texture's ink is, in parts of its width and height.
#[cfg(test)]
pub fn icon_ink(texture: egui::TextureId) -> Option<Rect> {
    ICON_INK.with(|icons| icons.borrow().get(&texture).copied())
}

/// Where `icon`'s ink is, in parts of its width and height.
#[cfg(test)]
pub fn ink_of(icon: &Icon) -> Rect {
    picture_ink(&raster_icon(icon, 24 * 8))
}

/// Where a picture's ink is, in parts of its width and height.
#[cfg(test)]
fn picture_ink(image: &egui::ColorImage) -> Rect {
    let [w, h] = image.size;
    let mut ink = Rect::NOTHING;
    for (i, px) in image.pixels.iter().enumerate() {
        if px.a() > 0 {
            let (x, y) = ((i % w.max(1)) as f32, (i / w.max(1)) as f32);
            ink = ink.union(Rect::from_min_max(pos2(x, y), pos2(x + 1.0, y + 1.0)));
        }
    }
    let size = vec2(w.max(1) as f32, h.max(1) as f32);
    Rect::from_min_max((ink.min.to_vec2() / size).to_pos2(), (ink.max.to_vec2() / size).to_pos2())
}

fn raster_icon(icon: &Icon, px: u32) -> egui::ColorImage {
    let mut svg = String::new();
    for part in icon.parts {
        if part.fill {
            let rule = if part.even_odd { "evenodd" } else { "nonzero" };
            svg.push_str(&format!(r##"<path d="{}" fill="#fff" fill-rule="{rule}"/>"##, part.d));
        }
        if part.stroke > 0.0 {
            svg.push_str(&format!(
                r##"<path d="{}" fill="none" stroke="#fff" stroke-width="{}" stroke-linecap="round" stroke-linejoin="round"/>"##,
                part.d, part.stroke
            ));
        }
    }
    raster_svg(icon, &svg, px)
}

/// The SVG elements `parts`, drawn in `icon`'s frame, `px` pixels across.
fn raster_svg(icon: &Icon, parts: &str, px: u32) -> egui::ColorImage {
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {} {}">{parts}</svg>"#,
        icon.width, icon.height
    );
    let ph = ((px as f32) * icon.height / icon.width).round().max(1.0) as u32;
    let drawn = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).ok().and_then(|tree| {
        let mut pixmap = tiny_skia::Pixmap::new(px, ph)?;
        let scale = px as f32 / icon.width;
        resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
        Some(pixmap)
    });
    match drawn {
        Some(p) => egui::ColorImage::from_rgba_premultiplied([px as usize, ph as usize], p.data()),
        None => egui::ColorImage::filled([1, 1], Color32::TRANSPARENT),
    }
}

/// A rounded rectangle's outline: corners `[top left, top right, bottom right, bottom left]`.
pub fn round_rect(pb: &mut tiny_skia::PathBuilder, r: Rect, [tl, tr, br, bl]: [f32; 4]) {
    // the control points' share of a quarter circle's radius
    const K: f32 = 0.552_284_8;
    let (x0, y0, x1, y1) = (r.left(), r.top(), r.right(), r.bottom());
    pb.move_to(x0 + tl, y0);
    pb.line_to(x1 - tr, y0);
    pb.cubic_to(x1 - tr + tr * K, y0, x1, y0 + tr - tr * K, x1, y0 + tr);
    pb.line_to(x1, y1 - br);
    pb.cubic_to(x1, y1 - br + br * K, x1 - br + br * K, y1, x1 - br, y1);
    pb.line_to(x0 + bl, y1);
    pb.cubic_to(x0 + bl - bl * K, y1, x0, y1 - bl + bl * K, x0, y1 - bl);
    pb.line_to(x0, y0 + tl);
    pb.cubic_to(x0, y0 + tl - tl * K, x0 + tl - tl * K, y0, x0 + tl, y0);
    pb.close();
}

/// Fills `path` in `colour`, even-odd.
pub fn fill(pixmap: &mut tiny_skia::Pixmap, path: Option<tiny_skia::Path>, colour: Color32, at: tiny_skia::Transform) {
    let Some(path) = path else { return };
    let mut paint = tiny_skia::Paint::default();
    let [r, g, b, a] = colour.to_srgba_unmultiplied();
    paint.set_color_rgba8(r, g, b, a);
    paint.anti_alias = true;
    pixmap.fill_path(&path, &paint, tiny_skia::FillRule::EvenOdd, at, None);
}

/// A cubic Bézier easing from (0, 0) to (1, 1) through (`x1`, `y1`) and (`x2`, `y2`), as CSS and
/// Compose give them, at `t`.
/// A spring settling over its own time (`seconds`, as damped as `damping`, starting at
/// `velocity`), as the Android app's (ui/Motion.kt, Spring): how far along it is at `fraction`
/// (0..1) of that time, overshooting while it is under-damped.
pub fn spring(seconds: f32, damping: f32, velocity: f32, fraction: f32) -> f32 {
    if fraction >= 1.0 {
        return 1.0;
    }
    let z = f64::from(damping).max(0.01);
    let v = f64::from(velocity);
    // how far from its end it can still be at time `t` at frequency `w`
    let envelope = |w: f64, t: f64| {
        if z < 1.0 {
            let wd = w * (1.0 - z * z).sqrt();
            let c2 = (v - z * w) / wd;
            (1.0 + c2 * c2).sqrt() * (-z * w * t).exp()
        } else if z == 1.0 {
            (1.0 + (v - w).abs() * t) * (-w * t).exp()
        } else {
            let s = (z * z - 1.0).sqrt();
            let (r1, r2) = (-w * (z - s), -w * (z + s));
            let c1 = (v + r2) / (r1 - r2);
            c1.abs() * (r1 * t).exp() + (-1.0 - c1).abs() * (r2 * t).exp()
        }
    };
    // the slowest frequency that is within a thousandth of its end by the time given
    let seconds = f64::from(seconds);
    let (mut lo, mut hi) = (0.01, 2000.0);
    for _ in 0..60 {
        let mid = (lo + hi) / 2.0;
        if envelope(mid, seconds) > 1e-3 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let (w, t) = (hi, f64::from(fraction.max(0.0)) * seconds);
    let off = if z < 1.0 {
        let wd = w * (1.0 - z * z).sqrt();
        (-z * w * t).exp() * (-(wd * t).cos() + (v - z * w) / wd * (wd * t).sin())
    } else if z == 1.0 {
        (-1.0 + (v - w) * t) * (-w * t).exp()
    } else {
        let s = (z * z - 1.0).sqrt();
        let (r1, r2) = (-w * (z - s), -w * (z + s));
        let c1 = (v + r2) / (r1 - r2);
        c1 * (r1 * t).exp() + (-1.0 - c1) * (r2 * t).exp()
    };
    (1.0 + off) as f32
}

pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let curve = |a: f32, b: f32, s: f32| 3.0 * a * s * (1.0 - s).powi(2) + 3.0 * b * s * s * (1.0 - s) + s.powi(3);
    let slope =
        |a: f32, b: f32, s: f32| 3.0 * a * (1.0 - s).powi(2) + 6.0 * (b - a) * s * (1.0 - s) + 3.0 * (1.0 - b) * s * s;
    // where along the curve x is t: Newton's method, then halving if that didn't settle
    let mut s = t;
    for _ in 0..8 {
        let (dx, d) = (curve(x1, x2, s) - t, slope(x1, x2, s));
        if dx.abs() < 1e-5 || d.abs() < 1e-6 {
            break;
        }
        s = (s - dx / d).clamp(0.0, 1.0);
    }
    if (curve(x1, x2, s) - t).abs() >= 1e-4 {
        let (mut lo, mut hi) = (0.0f32, 1.0f32);
        for _ in 0..24 {
            s = (lo + hi) / 2.0;
            if curve(x1, x2, s) < t {
                lo = s;
            } else {
                hi = s;
            }
        }
    }
    curve(y1, y2, s)
}

/// What a press on something that can be held turned out to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Press {
    Tap,
    Hold,
}

/// How long a button is pressed to be held, seconds.
const HOLD_S: f64 = 0.5;

/// A press on `rect`: tapped as it is let go, or held as soon as it has been down long enough (let
/// go then, it is no tap). `id` tells it from the others shown.
pub(crate) fn tap_or_hold(ui: &egui::Ui, rect: egui::Rect, id: egui::Id) -> Option<Press> {
    let response = ui.interact(rect, id, egui::Sense::click());
    let since = id.with("pressed");
    let now = ui.input(|i| i.time);
    // when it went down, and whether the hold has been told
    let (down, held) = ui.data(|d| d.get_temp::<(f64, bool)>(since)).unwrap_or((now, false));
    if response.is_pointer_button_down_on() {
        let holds = !held && now - down >= HOLD_S;
        ui.data_mut(|d| d.insert_temp(since, (down, held || holds)));
        if !held && !holds {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(HOLD_S - (now - down)));
        }
        return holds.then_some(Press::Hold);
    }
    ui.data_mut(|d| d.remove_temp::<(f64, bool)>(since));
    (response.clicked() && !held).then_some(Press::Tap)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{font_named, fonts_follow_language, linux_fonts, pc, recolour, spring};

    /// Lines are as far apart as asked, each no taller than its font: the line under a link is near
    /// its words, not down at the next line's.
    #[test]
    fn a_line_under_words_stays_near_them_however_far_apart_the_lines_are() {
        painted(|painter| {
            let span = super::Span {
                underline: true,
                ..super::Span::new("one two three four", super::Weight::Regular, egui::Color32::RED)
            };
            let laid = super::wrapped_spans(painter, &[span], 15.0, 40.0, 60.0);
            let super::TextLayout::Galley(galley) = &laid else { panic!("plain words") };
            assert!(galley.rows.len() > 1);
            assert_eq!(laid.size().y, galley.rows.len() as f32 * 40.0);
            for pair in galley.rows.windows(2) {
                assert!((pair[1].pos.y - pair[0].pos.y - 40.0).abs() <= 1.0);
            }
            for row in &galley.rows {
                let lowest = row.row.visuals.mesh.vertices.iter().map(|v| v.pos.y).fold(0.0, f32::max);
                assert!(lowest < 24.0, "{lowest}");
            }
        });
    }

    /// A language picked in Advanced settings installs the fonts again only where its characters
    /// want another system font first: to or from Chinese, Japanese or Korean.
    #[test]
    fn the_fonts_follow_a_language_picked_only_between_scripts_of_their_own() {
        assert!(fonts_follow_language("en", "ja"));
        assert!(fonts_follow_language("ko", "en"));
        assert!(fonts_follow_language("zh-Hans", "zh-Hant"));
        assert!(!fonts_follow_language("en", "fr"));
        assert!(!fonts_follow_language("de", "ar"));
        assert!(!fonts_follow_language("ja", "ja"));
    }

    /// Each system's folders for the same fonts, and its names for a font's file of every weight.
    #[test]
    fn a_linux_font_is_known_by_its_name_whatever_folder_it_is_in() {
        let found = |files: &[&str], wanted: &str| {
            let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
            font_named(&files, wanted).map(|file| file.to_string_lossy().into_owned())
        };
        let (cjk, thai) = ("NotoSansCJK-Regular.ttc", "NotoSansThai-Regular.ttf");
        // another font of a like name, then the one wanted: as Debian, Arch, Fedora and NixOS have them
        for (files, wanted) in [
            (
                [
                    "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc",
                    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                ],
                cjk,
            ),
            (
                [
                    "/usr/share/fonts/noto/NotoSansThaiLooped-Regular.ttf",
                    "/usr/share/fonts/noto/NotoSansThai-Regular.ttf",
                ],
                thai,
            ),
            (["/usr/share/fonts/cjk/NotoSansMonoCJK-VF.ttc", "/usr/share/fonts/cjk/NotoSansCJK-VF.ttc"], cjk),
            (
                [
                    "/usr/share/fonts/a/NotoSansThaiLooped[wdth,wght].ttf",
                    "/usr/share/fonts/a/NotoSansThai[wdth,wght].ttf",
                ],
                thai,
            ),
            (["/nix/store/a/NotoSansMonoCJK-VF.otf.ttc", "/nix/store/a/NotoSansCJK-VF.otf.ttc"], cjk),
            (["/nix/store/a/NotoSansThaiLooped.ttf", "/nix/store/a/NotoSansThai.ttf"], thai),
            // the regular weight's own file, where there is one, before that of every weight
            (["/a/NotoSansThai.ttf", "/b/NotoSansThai-Regular.ttf"], thai),
            (["/a/DejaVuSansMono.ttf", "/b/DejaVuSans.ttf"], "DejaVuSans.ttf"),
        ] {
            assert_eq!(found(&files, wanted).as_deref(), Some(files[1]));
        }
        assert_eq!(found(&["/a/NotoSansThai-Bold.ttf", "/a/NotoSansThaiUI.ttf"], thai), None);
    }

    #[test]
    fn the_linux_fonts_there_are_read_in_their_order_and_the_others_left_out() {
        let dir = std::env::temp_dir().join(format!("procraft-linux-fonts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut files: Vec<PathBuf> = Vec::new();
        for name in ["DejaVuSans.ttf", "NotoSansThai[wdth,wght].ttf", "NotoSansCJK-VF.otf.ttc", "Other.ttf"] {
            files.push(dir.join(name));
            std::fs::write(dir.join(name), super::INTER_FACES[0].1).unwrap();
        }
        // gone since the folders were read
        files.push(dir.join("NotoSansTamil-Regular.ttf"));
        let names: Vec<String> = linux_fonts(&files, "ja").into_iter().map(|(name, _)| name).collect();
        assert_eq!(
            names,
            ["system NotoSansCJK-Regular.ttc", "system NotoSansThai-Regular.ttf", "system DejaVuSans.ttf"]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// With NixOS's own font files in the folder PROCRAFT_NIXOS_FONTS (each of every weight): the
    /// interface has the characters Inter lacks, each language its own face of those they share,
    /// all at the regular weight.
    #[test]
    fn nixos_s_fonts_show_the_scripts_inter_lacks() {
        let Some(dir) = std::env::var_os("PROCRAFT_NIXOS_FONTS") else { return };
        let files: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().path()).collect();
        let letters = ['\u{65e5}', '\u{d55c}', '\u{5d0}', '\u{e01}', '\u{905}'];
        let shown = |system: Vec<(String, egui::FontData)>| {
            let ctx = egui::Context::default();
            ctx.set_fonts(super::fonts(system));
            ctx.clone().run_ui(egui::RawInput::default(), |_| {}).textures_delta.clear();
            let font = super::Weight::Regular.font(16.0);
            letters.map(|c| ctx.fonts_mut(|fonts| fonts.has_glyph(&font, c)))
        };
        assert_eq!(shown(Vec::new()), [false; 5]);
        for (language, face) in [("ja", 0), ("ko", 1), ("zh-Hans", 2), ("zh-Hant", 3), ("en", 0)] {
            let system = linux_fonts(&files, language);
            assert_eq!(system[0].0, "system NotoSansCJK-Regular.ttc");
            assert_eq!(system[0].1.index, face, "{language}");
            for (name, font) in &system {
                let of_every_weight = font.variation_axes().iter().any(|axis| axis.tag == "wght");
                let set: Vec<f32> = font.tweak.coords.as_ref().iter().map(|(_, value)| *value).collect();
                assert_eq!(set, if of_every_weight { vec![400.0] } else { vec![] }, "{name}");
            }
            assert_eq!(shown(system), [true; 5], "{language}");
        }
    }

    #[test]
    fn a_plugin_s_accent_takes_the_place_of_the_blues_only() {
        let red = 0xFF00_0000 | 0xFD0000;
        // none given: as measured
        assert_eq!(recolour(pc::ACCENT, 0), pc::ACCENT);
        // the accent, a Done button's blue, a see-through accent; not a grey or a near blue
        assert_eq!(recolour(pc::ACCENT, red), 0xFFFD0000);
        assert_eq!(recolour(0xFF0190FF, red), 0xFFFD0000);
        assert_eq!(recolour(0x800076FD, red), 0x80FD0000);
        assert_eq!(recolour(0xFF262626, red), 0xFF262626);
        assert_eq!(recolour(0xFF0076FE, red), 0xFF0076FE);
    }

    #[test]
    fn the_top_bars_ends_never_meet_and_a_wide_enough_window_keeps_its_measured_step() {
        assert_eq!(pc::bar_gaps(720.0), (8.0, 14.0));
        assert_eq!(pc::bar_gaps(1200.0), (26.0, 14.0));
        // the step for this width has gaps of 26 and 14, which would take 694
        assert_eq!(pc::bar_gaps(650.0), (8.0, 14.0));
        assert_eq!(pc::bar_gaps(610.0), (2.0, 4.0));
        for width in 558..2000 {
            let width = width as f32;
            let (tool, action) = pc::bar_gaps(width);
            let needs = pc::BAR_MARGIN * 2.0
                + pc::GALLERY_WIDTH
                + (pc::BAR_BUTTON_WIDTH + action) * 4.0
                + pc::BAR_BUTTON_WIDTH * 5.0
                + tool * 4.0;
            assert!(needs <= width, "{width}");
        }
    }

    /// The grey (0..255) `top` (0xAARRGGBB, a grey) shows over an `under` grey.
    fn over(top: u32, under: f32) -> f32 {
        let [a, g, ..] = top.to_be_bytes();
        let a = f32::from(a) / 255.0;
        f32::from(g) * a + under * (1.0 - a)
    }

    #[test]
    fn a_saved_value_s_mark_shows_on_the_track_in_either_look() {
        for track in [pc::SLIDER_TRACK.0, pc::SLIDER_TRACK.1] {
            // over the white canvas, the black surround and a mid grey
            for behind in [255.0, 0.0, 128.0] {
                let under = over(track, behind);
                let mark = over(pc::NOTCH_MARK, under);
                assert!((mark - under).abs() >= 15.0, "{track:x} over {behind}: {mark} on {under}");
            }
        }
        // as measured over white: 119 on the dark track's 103, 162 on the light one's 244
        let (dark, light) = (over(pc::SLIDER_TRACK.0, 255.0), over(pc::SLIDER_TRACK.1, 255.0));
        assert!((dark - 103.0).abs() < 2.0 && (over(pc::NOTCH_MARK, dark) - 119.0).abs() < 2.0);
        assert!((light - 244.0).abs() < 2.0 && (over(pc::NOTCH_MARK, light) - 162.0).abs() < 2.0);
    }

    #[test]
    fn the_side_bar_s_tracks_thumbs_and_glyphs_are_as_measured_in_either_look() {
        // over white: the rims 150 and 249, the hairlines round the windows 38 and about 220
        for (light, rim, edge) in [(false, 150.0, 38.0), (true, 249.0, 220.0)] {
            let pick = |c: super::Themed| if light { c.1 } else { c.0 };
            let (bar, track) = (over(pick(pc::SIDE_BAR), 255.0), over(pick(pc::SLIDER_TRACK), 255.0));
            let shown = over(pick(pc::SLIDER_RIM), 255.0);
            assert!((shown - rim).abs() < 2.0 && shown > track + 4.0, "{light}: rim {shown}");
            let shown = over(pick(pc::SLIDER_EDGE), bar);
            assert!((shown - edge).abs() < 3.0 && shown < bar - 5.0, "{light}: edge {shown}");
        }
        // light: a white thumb, and the dark look's glyph grey turned over; greyed out, about 204
        assert_eq!(pc::SLIDER_THUMB.1, 0xFFFFFFFF);
        assert_eq!(pc::SIDE_GLYPH.1 & 0xFF, 0xFF - (pc::SIDE_GLYPH.0 & 0xFF));
        assert!((over(pc::SIDE_GLYPH_DISABLED.1, over(pc::SIDE_BAR.1, 255.0)) - 204.0).abs() < 2.0);
        // light over white, as the reference measures: both bars 235, the track 244, its hairline
        // half a point
        assert!((over(pc::SIDE_BAR.1, 255.0) - 235.0).abs() < 1.5);
        assert!((over(pc::BAR.1, 255.0) - 235.0).abs() < 1.5);
        assert!((over(pc::SLIDER_TRACK.1, 255.0) - 244.0).abs() < 1.5);
        assert_eq!(pc::SLIDER_EDGE_WIDTH, 0.5);
    }

    /// A colour's grey (0..255), as the eye weighs its red, green and blue (0xAARRGGBB, opaque).
    fn grey(c: u32) -> f32 {
        let [_, r, g, b] = c.to_be_bytes();
        0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b)
    }

    #[test]
    fn the_kinds_not_chosen_and_the_band_s_words_show_in_either_look() {
        // QuickShape's kinds and Layer / Pencil: the ones not chosen on the track itself
        for (fill, ink) in [(pc::MODES_FILL.0, pc::MODES_INK.0), (pc::MODES_FILL.1, pc::MODES_INK.1)] {
            assert!((grey(ink) - grey(fill)).abs() >= 100.0, "{ink:x} on {fill:x}");
        }
        // as measured: white on the dark look's #7b7b7b, #3b3b3b on the light look's white (where
        // white, as it was, showed nothing at all); the chosen one white on the blue
        assert_eq!(pc::MODES_INK.0, 0xFFFF_FFFF);
        assert_eq!(pc::MODES_INK.1, 0xFF3B_3B3B);
        assert_eq!(grey(0xFFFF_FFFF), grey(pc::MODES_FILL.1));
        assert_eq!(super::modes_ink(true), egui::Color32::WHITE);
        // the band under the top bar and its words, over white: #c5c5c5 on the dark band (91),
        // #6a6a6a on the light one (241), where the shape's band had #c5c5c5 (197 on 241)
        for (band, words) in [(pc::MODE_BAR.0, pc::MODE_TEXT.0), (pc::MODE_BAR.1, pc::MODE_TEXT.1)] {
            let under = over(band, 255.0);
            assert!((over(words, under) - under).abs() >= 100.0, "{words:x} on {under}");
        }
        assert!((over(pc::MODE_BAR.1, 255.0) - 241.0).abs() < 1.5);
        assert!((over(0xFFC5_C5C5, over(pc::MODE_BAR.1, 255.0)) - over(pc::MODE_BAR.1, 255.0)).abs() < 100.0);
    }

    /// The shapes `draw` paints, in a frame of a context with the app's fonts.
    fn painted(draw: impl Fn(&egui::Painter)) -> Vec<egui::epaint::ClippedShape> {
        let ctx = egui::Context::default();
        super::install_fonts_now(&ctx);
        let mut shapes = Vec::new();
        for _ in 0..2 {
            let mut output = ctx.clone().run_ui(egui::RawInput::default(), |ui| draw(ui.painter()));
            output.textures_delta.clear();
            shapes = output.shapes;
        }
        shapes
    }

    fn galleys(shapes: &[egui::epaint::ClippedShape]) -> Vec<(egui::Pos2, std::sync::Arc<egui::Galley>)> {
        shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((t.pos, t.galley.clone())),
                _ => None,
            })
            .collect()
    }

    /// Text given room it fits in is drawn as [`super::text`] draws it, to the point: the same
    /// shapes in the same place, at any alignment.
    #[test]
    fn text_with_room_to_spare_is_drawn_as_it_always_was() {
        use super::{Weight, text, text_in};
        use egui::{Align2, Color32, pos2};
        let at = pos2(200.0, 100.0);
        for align in [Align2::LEFT_CENTER, Align2::CENTER_TOP, Align2::RIGHT_CENTER, Align2::LEFT_TOP] {
            for (words, size) in [("Canvas", 12.0), ("Gaussian Blur", 17.0), ("Brush Studio", 23.0)] {
                let plain = painted(|p| {
                    text(p, at, align, words, size, Weight::Regular, Color32::WHITE);
                });
                let roomy = painted(|p| {
                    let width = super::text_width(p, words, size, Weight::Regular);
                    text_in(p, at, align, words, size, Weight::Regular, Color32::WHITE, width);
                });
                assert_eq!(plain, roomy, "{words} at {size}, {align:?}");
            }
        }
        assert!(super::take_fitted().is_empty(), "nothing was drawn smaller");
    }

    /// Text a little too wide for its room is drawn smaller to fit, no smaller than four fifths of
    /// its size, its middle where the whole one's would be; too wide even then, it is cut short
    /// with an ellipsis at four fifths, inside its room.
    #[test]
    fn text_too_wide_is_drawn_smaller_then_cut_short_never_past_its_room() {
        use super::{FIT_LEAST, Weight, text_in, text_width};
        use egui::{Align2, Color32, pos2};
        let at = pos2(10.0, 50.0);
        let size = 17.0;
        for (words, short) in [("Gaußscher Weichzeichner", 0.9), ("Gaußscher Weichzeichner", 0.5)] {
            let shapes = painted(|p| {
                let room = text_width(p, words, size, Weight::Regular) * short;
                let drawn = text_in(p, at, Align2::LEFT_CENTER, words, size, Weight::Regular, Color32::WHITE, room);
                println!("{words} in {room:.1}: drawn {:.1} wide, {:.1} tall", drawn.width(), drawn.height());
                assert!(drawn.width() <= room + 0.01, "{} over {room}", drawn.width());
                assert!((drawn.center().y - at.y).abs() < 0.01);
            });
            let (_, galley) = galleys(&shapes).pop().unwrap();
            let shown = galley.job.sections[0].format.font_id.size;
            assert!(shown >= size * FIT_LEAST - 0.001 && shown < size, "{shown}");
            let fitted = super::take_fitted();
            let cut = short < FIT_LEAST;
            assert_eq!(galley.elided, cut);
            assert!(!fitted.is_empty() && fitted.iter().all(|f| *f == (words.to_owned(), cut)), "{fitted:?}");
        }
    }

    /// A font of `units` to the em with hhea's `(ascent, descent, gap)` and OS/2's typographic
    /// ones, `typo` saying to use those: its head, hhea and OS/2 tables, nothing else.
    fn face(units: u16, hhea: [i16; 3], os2: [i16; 3], typo: bool) -> Vec<u8> {
        let mut head = vec![0u8; 54];
        head[18..20].copy_from_slice(&units.to_be_bytes());
        let mut hh = vec![0u8; 36];
        for (i, v) in hhea.iter().enumerate() {
            hh[4 + 2 * i..6 + 2 * i].copy_from_slice(&v.to_be_bytes());
        }
        let mut o = vec![0u8; 96];
        o[62..64].copy_from_slice(&(if typo { 0x80u16 } else { 0 }).to_be_bytes());
        for (i, v) in os2.iter().enumerate() {
            o[68 + 2 * i..70 + 2 * i].copy_from_slice(&v.to_be_bytes());
        }
        let tables: [(&[u8; 4], Vec<u8>); 3] = [(b"OS/2", o), (b"head", head), (b"hhea", hh)];
        let mut out = vec![0, 1, 0, 0];
        out.extend_from_slice(&3u16.to_be_bytes());
        out.extend_from_slice(&[0; 6]);
        let mut at = 12 + 16 * tables.len();
        let mut body = Vec::new();
        for (tag, data) in &tables {
            out.extend_from_slice(*tag);
            out.extend_from_slice(&[0; 4]);
            out.extend_from_slice(&(at as u32).to_be_bytes());
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            at += data.len();
            body.extend_from_slice(data);
        }
        out.extend(body);
        out
    }

    /// A fallback face is moved down by what lifts it off Inter's baseline: none for one of
    /// Inter's line, a third of its size for one of Japanese's Yu Gothic's tall line (hhea 0.88,
    /// -0.22, gap 0.5), its typographic metrics read where it says to use them; nothing for a file
    /// that can't be read.
    #[test]
    fn a_fallback_face_sits_on_inter_s_baseline() {
        use super::{INTER_FACES, line_metrics, on_inter_s_baseline};
        let (ascent, height) = line_metrics(INTER_FACES[0].1, 0).unwrap();
        println!("Inter: ascent {ascent:.4}, height {height:.4}");
        assert!((ascent - 0.96875).abs() < 1e-4 && (height - 1.20996).abs() < 1e-4);
        assert!(on_inter_s_baseline(INTER_FACES[0].1, 0).abs() < 1e-6);
        let tall = face(2048, [1802, -455, 1024], [1802, -246, 1024], false);
        let shift = on_inter_s_baseline(&tall, 0);
        println!("a face of Yu Gothic's line goes down {shift:.4} of its size");
        assert!((shift - 0.2852).abs() < 1e-3, "{shift}");
        // its typographic metrics where it says so: Inter's own, nothing to move
        let typo = face(2048, [3000, -1000, 500], [1984, -494, 0], true);
        assert!(on_inter_s_baseline(&typo, 0).abs() < 1e-3);
        // the second face of a collection
        let mut ttc = b"ttcf".to_vec();
        ttc.extend_from_slice(&[0, 1, 0, 0, 0, 0, 0, 2]);
        let first = 20;
        let second = first + typo.len();
        ttc.extend_from_slice(&(first as u32).to_be_bytes());
        ttc.extend_from_slice(&(second as u32).to_be_bytes());
        // (the tables' places are from the file's start)
        let shifted = |f: &[u8], by: usize| {
            let mut f = f.to_vec();
            for i in 0..3 {
                let at = 12 + 16 * i + 8;
                let place = u32::from_be_bytes(f[at..at + 4].try_into().unwrap()) as usize + by;
                f[at..at + 4].copy_from_slice(&(place as u32).to_be_bytes());
            }
            f
        };
        ttc.extend(shifted(&typo, first));
        ttc.extend(shifted(&tall, second));
        assert!(on_inter_s_baseline(&ttc, 0).abs() < 1e-3);
        assert!((on_inter_s_baseline(&ttc, 1) - 0.2852).abs() < 1e-3);
        // cut short or nothing at all: left where it is
        assert_eq!(on_inter_s_baseline(&tall[..40], 0), 0.0);
        assert_eq!(on_inter_s_baseline(&[], 0), 0.0);
        assert_eq!(on_inter_s_baseline(&ttc, 7), 0.0);
    }

    /// The size text fits its room at is worked out once, not each frame: 60 frames of 20 labels
    /// too wide, in Tamil (whose every size tried is a picture drawn), work out 20 sizes.
    #[test]
    fn the_size_text_fits_at_is_worked_out_once() {
        use super::{FIT_TRIALS, Weight, text_in};
        use egui::{Align2, Color32, pos2};
        let ctx = egui::Context::default();
        super::install_fonts_now(&ctx);
        let words: Vec<String> = (0..20).map(|i| format!("தூரிகையின் மேற்பரப்பு அமைப்பு {i}")).collect();
        FIT_TRIALS.with(|t| t.set(0));
        let started = std::time::Instant::now();
        for _ in 0..60 {
            let mut output = ctx.clone().run_ui(egui::RawInput::default(), |ui| {
                for (i, w) in words.iter().enumerate() {
                    let at = pos2(10.0, 20.0 + 24.0 * i as f32);
                    text_in(ui.painter(), at, Align2::LEFT_CENTER, w, 15.5, Weight::Regular, Color32::WHITE, 120.0);
                }
            });
            output.textures_delta.clear();
        }
        let trials = FIT_TRIALS.with(std::cell::Cell::get);
        println!("60 frames of 20 labels: {trials} sizes worked out in {:?}", started.elapsed());
        assert_eq!(trials, 20);
    }

    /// Words cut short show whole in a tip while the pointer rests on them, and only then.
    #[test]
    fn words_cut_short_show_whole_in_a_tip_under_the_pointer() {
        use super::{Weight, text_in};
        use egui::{Align2, Color32, Event, RawInput, pos2};
        let words = "Gaußscher Weichzeichner";
        let whole_shown = |pointer: egui::Pos2| {
            let ctx = egui::Context::default();
            super::install_fonts_now(&ctx);
            let mut shown = false;
            for _ in 0..4 {
                let raw = RawInput { events: vec![Event::PointerMoved(pointer)], ..RawInput::default() };
                let mut output = ctx.clone().run_ui(raw, |ui| {
                    let at = pos2(10.0, 50.0);
                    text_in(ui.painter(), at, Align2::LEFT_CENTER, words, 17.0, Weight::Regular, Color32::WHITE, 60.0);
                });
                output.textures_delta.clear();
                shown = output.shapes.iter().any(|s| match &s.shape {
                    egui::Shape::Text(t) => t.galley.job.text == words && !t.galley.elided,
                    _ => false,
                });
            }
            shown
        };
        assert!(whole_shown(pos2(30.0, 50.0)), "the whole words in a tip");
        assert!(!whole_shown(pos2(300.0, 300.0)), "no tip away from them");
    }

    #[test]
    fn a_spring_starts_still_overshoots_and_settles() {
        assert!(spring(0.3, 0.75, 0.0, 0.0).abs() < 1e-3);
        assert!((spring(0.3, 0.75, 0.0, 0.999) - 1.0).abs() < 0.01);
        assert_eq!(spring(0.3, 0.75, 0.0, 1.0), 1.0);
        // under-damped, it goes past its end on the way
        assert!((0..100).any(|i| spring(0.3, 0.75, 0.0, i as f32 / 100.0) > 1.0));
        // damped enough, it doesn't
        assert!((0..100).all(|i| spring(0.3, 1.2, 0.0, i as f32 / 100.0) <= 1.0));
    }

    /// A press let go early is a tap; one kept down is held once, told while it is down, and no tap
    /// as it lifts; the next press starts over.
    #[test]
    fn a_press_is_a_tap_or_a_hold() {
        use crate::look::{Press, tap_or_hold};
        use egui::{Event, PointerButton, RawInput, Rect, pos2, vec2};
        let ctx = egui::Context::default();
        let button = Rect::from_min_size(pos2(10.0, 10.0), vec2(40.0, 40.0));
        let mut told = Vec::new();
        for step in 0..160 {
            let press = |pressed| Event::PointerButton {
                pos: button.center(),
                button: PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let events = match step {
                1 => vec![Event::PointerMoved(button.center())],
                10 | 40 | 120 => vec![press(true)],
                20 | 90 | 130 => vec![press(false)],
                _ => Vec::new(),
            };
            let time = Some(f64::from(step) / 60.0);
            let raw = RawInput { screen_rect: Some(Rect::EVERYTHING), time, events, ..RawInput::default() };
            let mut output = ctx.run_ui(raw, |ui| {
                if let Some(p) = tap_or_hold(ui, button, egui::Id::unique("button under test")) {
                    told.push((step, p));
                }
            });
            output.textures_delta.clear();
        }
        assert_eq!(told, [(20, Press::Tap), (70, Press::Hold), (130, Press::Tap)]);
    }
}
