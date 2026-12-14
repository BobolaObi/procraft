//! Reading ibisPaint brushes. The app shares a brush as a picture of a QR code whose bytes are
//! `IPBZ`, the version of the app that wrote it (a big-endian u32: 140100 for 14.1.0) and the
//! brush's settings packed with DEFLATE (no zlib header). Unpacked, they are one chunk: a u32 kind,
//! the body's length, the body, and the body's length and the eight bytes before it again, negated.
//! The body is big-endian numbers in a fixed order ([`IbisBrush`]); a text is a u16 byte count and
//! Java's modified UTF-8 (a character past the first 65536 as its two halves), followed by a u16 0
//! when it isn't empty. The pictures a brush uses (its pattern, its texture) are not in it: only
//! the MD5 of their pixels, one white pixel's for none. Later versions of the app add to the end,
//! which is read as far as it goes.
//!
//! What each number is was pinned down by exporting brushes with one setting changed at a time and
//! reading which number moved.

use crate::geom::Vec2;

/// A brush as an ibisPaint QR code has it.
#[derive(Clone, Debug, PartialEq)]
pub struct IbisBrush {
    /// The version of the app that wrote it: major × 10000 + minor × 100 + patch.
    pub app_version: u32,
    /// Its brush type (see [`IbisKind`]).
    pub kind: IbisKind,
    /// Its own number: 10000 and up for a brush of the user's, below for one of the app's.
    pub id: u32,
    /// The app's brush it was made from.
    pub base: u32,
    /// Its name; empty while it keeps its base brush's name (which isn't in the code).
    pub name: String,
    /// Its thickness (the stamp's diameter), and the least and most its slider goes to, canvas px.
    pub thickness: f32,
    pub min_thickness: f32,
    pub max_thickness: f32,
    /// Its opacity (the slider's), 0 to 1.
    pub opacity: f32,
    /// Its thickness at a stroke's start and end, as a share of its thickness (0 to 2: 1 as it
    /// is, 0 down to nothing).
    pub start_thickness: f32,
    pub end_thickness: f32,
    /// Its opacity at a stroke's start and end, as a share of its opacity (0.01 to 2).
    pub start_opacity: f32,
    pub end_opacity: f32,
    /// The pattern's angle, degrees.
    pub angle: f32,
    /// The space between stamps, as a share of the thickness.
    pub spacing: f32,
    /// Each stamp's opacity, as a share of the brush's (its pattern opacity, 0 to 1).
    pub pattern_opacity: f32,
    /// Its on/off settings, a bit each, in two words.
    pub switches: u32,
    pub switches_b: u32,
    /// How far pen pressure sets its thickness and its opacity (-2 to 2).
    pub pressure_thickness: f32,
    pub pressure_opacity: f32,
    /// How far speed sets its thickness (below 0 thinner when faster), its opacity and its blur
    /// (-2 to 2).
    pub speed_thickness: f32,
    pub speed_opacity: f32,
    pub speed_blur: f32,
    /// How far pen pressure blurs it (-2 to 2).
    pub pressure_blur: f32,
    /// Each stamp's jitter: its position, thickness, opacity, spacing and angle (0 to 1 each).
    pub jitter: [f32; 5],
    /// Each stamp's colour jitter: hue and saturation (0 to 1) and brightness (-1 to 1).
    pub colour_jitter: [f32; 3],
    /// How blurred it is at a stroke's start, in its middle and at its end (0 to 1), how far its
    /// blur shape blurs, and how much that jitters (0 to 1 each).
    pub blur: [f32; 3],
    pub blur_degree: f32,
    pub jitter_blur: f32,
    /// Scattered particles: their size (a share of the thickness), how many, and how far they lean
    /// in or out (-1 to 1).
    pub particles: [f32; 3],
    /// The water type's colour mix, wetness and dragging (0 to 1).
    pub water: [f32; 3],
    /// Its blend mode, by the app's number (0 normal).
    pub blend: u16,
    /// A colour it keeps (red, green, blue, alpha): the double type's second colour.
    pub colour: [u8; 4],
    /// The double type's shadow: its size (a share of the thickness, or pixels when absolute), its
    /// angle (degrees) and its distance.
    pub shadow: [f32; 3],
    /// Its stamp's aspect (-1 to 1) and dot (0 to 1).
    pub aspect: f32,
    pub dot: f32,
    /// The MD5 of its pattern's pixels; none for the base brush's own.
    pub pattern: Option<[u8; 16]>,
    /// The MD5 of its texture's pixels (likely); none for no texture.
    pub texture: Option<[u8; 16]>,
    /// The MD5 of a third picture's pixels (its blur shape?); none for none.
    pub third_picture: Option<[u8; 16]>,
    /// The texture's scale (1 the picture's own size) and angle (degrees).
    pub texture_scale: f32,
    pub texture_angle: f32,
    /// The texture's opacity, how far it moves with the stroke (0 to 1 each) and its lower limit
    /// (0 to 0.5).
    pub texture_opacity: f32,
    pub texture_moving: f32,
    pub texture_lower_limit: f32,
    /// Curves newer versions keep (from 14.0, two: likely pressure's on the thickness and on the
    /// opacity), each from (0, 0) to (1, 1) as they leave them.
    pub curves: Vec<Vec<Vec2>>,
    /// From 14.1: how long its start and its end take (1 = 100 %), and its forced fade's start and
    /// end lengths; 1, 1, 0.4 and 0.4 in older codes.
    pub durations: [f32; 2],
    pub fade_lengths: [f32; 2],
    /// From 14.1: its stabilizer's strengths: after the stroke, real time (constant and fast
    /// strokes, kept as whole numbers) and the older way's.
    pub stabilizer: [f32; 4],
}

/// An ibisPaint brush type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IbisKind {
    /// Paints in one colour.
    Mono,
    /// Mixes with the colour under it.
    Water,
    /// Paints a body and an outline or shadow of a second colour.
    Double,
    /// Paints its pattern's own colours.
    Colour,
    /// A number the shared brushes don't have.
    Other(u16),
}

/// What a code starts with.
const MAGIC: &[u8; 4] = b"IPBZ";
/// The kind of the chunk a brush is.
const BRUSH_CHUNK: u32 = 0x0100_0202;
/// The most a code unpacks to (one holds under 3 KB; its brush is under 1 KB).
const MOST_UNPACKED: usize = 64 << 10;
/// The MD5 of one white pixel (`ff ff ff ff`): a picture of none.
const NO_PICTURE: [u8; 16] =
    [0xa5, 0x4f, 0x00, 0x41, 0xa9, 0xe1, 0x5b, 0x05, 0x0f, 0x25, 0xc4, 0x63, 0xf1, 0xdb, 0x74, 0x49];
/// The most points a curve may have.
const MOST_POINTS: u32 = 256;

/// The brush in a QR code's bytes; none if they aren't an ibisPaint brush.
pub fn read_code(bytes: &[u8]) -> Option<IbisBrush> {
    let rest = bytes.strip_prefix(MAGIC)?;
    let (version, packed) = rest.split_first_chunk::<4>()?;
    let unpacked = miniz_oxide::inflate::decompress_to_vec_with_limit(packed, MOST_UNPACKED).ok()?;
    let mut chunk = Reader(&unpacked);
    if chunk.u32()? != BRUSH_CHUNK {
        return None;
    }
    let length = chunk.u32()?;
    let body = chunk.bytes(length as usize)?;
    // the chunk's length again, negated, closes it
    if i64::from(chunk.i32()?) != -(i64::from(length) + 8) {
        return None;
    }
    brush(u32::from_be_bytes(*version), body)
}

/// The most pixels a picture is read at whole: a larger one is read at half size (as often as it
/// takes).
const MOST_PIXELS: usize = 4 << 20;
/// A picture of up to this many pixels is read at twice its size as well.
const MOST_DOUBLED: usize = 5 << 18;
/// A picture whose shorter side is at least this is read at half its size as well.
const LEAST_HALVED: usize = 600;
/// The most times a look reads a picture again, the codes it has read covered over.
const MOST_LOOKS: usize = 16;
/// The most pixels corner marks are looked for at, and codes cut out of (a larger picture is
/// halved until it is no larger).
const MOST_SCANNED: usize = 16 << 20;
/// The most codes read on their own, cut out of the picture, and the most pixels cut out for them
/// (for each of dark codes and light ones).
const MOST_ALONE: usize = 48;
const MOST_CUT: usize = 8 << 20;
/// The most threes of corner marks weighed as codes (the smallest), and tried as codes (those whose
/// timing marks show most; each read where its marks say its modules are).
const MOST_WEIGHED: usize = 8192;
const MOST_THREES: usize = 256;
/// How much of a code's timing marks must show for three corner marks to be cut out and read as a
/// code ([`timing`]), and to be counted as a code that couldn't be read.
const LEAST_TIMING_TRIED: f32 = 0.6;
const LEAST_TIMING_SEEN: f32 = 0.8;
/// The most corner marks a picture's codes are put together from (the most often seen kept).
const MOST_MARKS: usize = 96;
/// The most places a corner mark is found at before they are put together.
const MOST_SEEN: usize = 8192;

/// What a picture's codes read as: each code's bytes, by rows from the top, and how many codes it
/// shows (their three corner marks seen) that couldn't be read.
struct Reading {
    codes: Vec<Vec<u8>>,
    unread: usize,
}

/// A code found: its middle and height, the box round it (left, top, right, bottom; picture
/// pixels), and its bytes.
struct Found {
    x: f32,
    y: f32,
    side: f32,
    bounds: [f32; 4],
    bytes: Vec<u8>,
}

/// What a picture's QR codes come to: the brushes among them, by rows from the top, a code shown
/// twice once; how many codes were read that aren't brushes' (a link, a colour palette, any other
/// text), and how many codes it shows that couldn't be read (their three corner marks seen, or a
/// brush's code whose settings don't hold together).
#[derive(Debug, Default)]
pub struct PictureCodes {
    pub brushes: Vec<IbisBrush>,
    pub others: usize,
    pub unread: usize,
}

/// The brushes in a picture's QR codes, by rows from the top, a code shown twice once: `grey` is its
/// pixels' lightness, a row at a time from the top (0 black, 255 white). Codes dark on light and
/// light on dark are read alike; codes that aren't ibisPaint brushes are passed over.
pub fn read_picture(width: usize, height: usize, grey: &[u8]) -> Vec<IbisBrush> {
    read_picture_codes(width, height, grey).brushes
}

/// The brushes in a picture's QR codes as [`read_picture`] reads them, with how many of its codes
/// aren't brushes and how many couldn't be read at all.
pub fn read_picture_codes(width: usize, height: usize, grey: &[u8]) -> PictureCodes {
    let reading = read_codes(width, height, grey);
    let mut out = PictureCodes { unread: reading.unread, ..PictureCodes::default() };
    for bytes in &reading.codes {
        match read_code(bytes) {
            Some(brush) => out.brushes.push(brush),
            // a brush's code whose settings don't read is one that couldn't be read
            None if bytes.starts_with(MAGIC) => out.unread += 1,
            None => out.others += 1,
        }
    }
    out
}

/// The QR codes in a picture (see [`read_picture`]), each code's bytes, and how many more it shows
/// that couldn't be read.
fn read_codes(width: usize, height: usize, grey: &[u8]) -> Reading {
    let Some(grey) = width.checked_mul(height).filter(|&n| n > 0).and_then(|n| grey.get(..n)) else {
        return Reading { codes: Vec::new(), unread: 0 };
    };
    // the picture as corner marks are looked for in it, and codes are cut out of
    let (mut sw, mut sh, mut scanned) = (width, height, std::borrow::Cow::Borrowed(grey));
    let mut scan_unit = 1.0;
    while sw.saturating_mul(sh) > MOST_SCANNED {
        let (hw, hh, half) = halved(sw, sh, &scanned);
        (sw, sh, scanned) = (hw, hh, std::borrow::Cow::Owned(half));
        scan_unit *= 2.0;
    }
    // and as it is read whole
    let (mut w, mut h, mut pixels) = (sw, sh, scanned.to_vec());
    let mut unit = scan_unit;
    while w.saturating_mul(h) > MOST_PIXELS {
        (w, h, pixels) = halved(w, h, &pixels);
        unit *= 2.0;
    }
    let mut found: Vec<Found> = Vec::new();
    for light_on_dark in [false, true] {
        let seen: Vec<u8> = if light_on_dark { pixels.iter().map(|v| 255 - v).collect() } else { pixels.clone() };
        join(&mut found, look(w, h, seen.clone()), unit, (0.0, 0.0));
        if w * h <= MOST_DOUBLED {
            let (dw, dh, doubled) = doubled(w, h, &seen);
            join(&mut found, look(dw, dh, doubled), unit / 2.0, (0.0, 0.0));
        }
        if w.min(h) >= LEAST_HALVED {
            let (hw, hh, halved) = halved(w, h, &seen);
            join(&mut found, look(hw, hh, halved), unit * 2.0, (0.0, 0.0));
        }
    }
    drop(pixels);
    let mut unread = 0;
    for light_on_dark in [false, true] {
        unread += alone(&mut found, sw, sh, &scanned, light_on_dark, scan_unit);
    }
    // in rows: a code is in the row of the one above it while its middle is lower by less than half
    // the larger of the two
    found.sort_by(|a, b| a.y.total_cmp(&b.y));
    let mut rows: Vec<Vec<Found>> = Vec::new();
    for code in found {
        match rows.last_mut() {
            Some(row) if row.first().is_some_and(|f| code.y - f.y < f.side.max(code.side) / 2.0) => row.push(code),
            _ => rows.push(vec![code]),
        }
    }
    let codes = rows
        .into_iter()
        .flat_map(|mut row| {
            row.sort_by(|a, b| a.x.total_cmp(&b.x));
            row.into_iter().map(|f| f.bytes)
        })
        .collect();
    Reading { codes, unread }
}

/// Adds to `found` the codes a look read that it doesn't hold, read at `unit` picture pixels a
/// pixel, `offset` (its pixels) from the picture's corner.
fn join(found: &mut Vec<Found>, read: Vec<Found>, unit: f32, offset: (f32, f32)) {
    for c in read {
        if !found.iter().any(|f| f.bytes == c.bytes) {
            let [left, top, right, bottom] = c.bounds;
            found.push(Found {
                x: (c.x + offset.0) * unit,
                y: (c.y + offset.1) * unit,
                side: c.side * unit,
                bounds: [
                    (left + offset.0) * unit,
                    (top + offset.1) * unit,
                    (right + offset.0) * unit,
                    (bottom + offset.1) * unit,
                ],
                bytes: c.bytes,
            });
        }
    }
}

/// Every code one look at a picture reads, read again with the codes read covered over (the reader
/// groups the corner marks of codes close together wrongly at times) until a reading adds none.
/// The reader is another's: what it might stop on, in a picture made to stop it, reads as none.
fn look(w: usize, h: usize, mut grey: Vec<u8>) -> Vec<Found> {
    let mut found = Vec::new();
    if w == 0 || h == 0 {
        return found;
    }
    for _ in 0..MOST_LOOKS {
        let seen = &grey;
        let read = std::panic::catch_unwind(|| {
            let mut prepared =
                rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, y| seen.get(y * w + x).copied().unwrap_or(255));
            let mut read: Vec<(Found, [usize; 4])> = Vec::new();
            for grid in prepared.detect_grids() {
                let mut bytes = Vec::new();
                if grid.decode_to(&mut bytes).is_err() {
                    continue;
                }
                let xs = grid.bounds.map(|p| p.x.max(0) as f32);
                let ys = grid.bounds.map(|p| p.y.max(0) as f32);
                let (left, right) =
                    (xs.iter().copied().fold(f32::MAX, f32::min), xs.iter().copied().fold(0.0, f32::max));
                let (top, bottom) =
                    (ys.iter().copied().fold(f32::MAX, f32::min), ys.iter().copied().fold(0.0, f32::max));
                // a little past its corners
                let pad = (right - left).max(bottom - top) / 16.0;
                let cover = [left - pad, top - pad, right + pad, bottom + pad].map(|v| v.max(0.0) as usize);
                let middle = (xs.iter().sum::<f32>() / 4.0, ys.iter().sum::<f32>() / 4.0);
                let bounds = [left - pad, top - pad, right + pad, bottom + pad];
                read.push((Found { x: middle.0, y: middle.1, side: bottom - top, bounds, bytes }, cover));
            }
            read
        });
        let Ok(read) = read else { break };
        if read.is_empty() {
            break;
        }
        for (code, [left, top, right, bottom]) in read {
            for y in top..=bottom.min(h - 1) {
                if let Some(row) = grey.get_mut(y * w + left.min(w)..y * w + right.min(w - 1) + 1) {
                    row.fill(255);
                }
            }
            found.push(code);
        }
    }
    found
}

/// A code's corner mark seen in a picture: its middle, how many pixels a module of it is across,
/// and on how many rows it was seen.
#[derive(Clone, Copy, Debug)]
struct Mark {
    x: f32,
    y: f32,
    module: f32,
    seen: u32,
}

/// Three corner marks that may be one code's: the corner one and the other two (indices into the
/// marks), the code's four corners' marks (the fourth where it would be), a module's size, and
/// how far the two are from the corner one (pixels, added).
struct Three {
    marks: [usize; 3],
    corners: [(f32, f32); 4],
    module: f32,
    size: f32,
}

/// Reads on its own each code of a picture (`light_on_dark`: light codes on a darker ground) whose
/// corner marks no code in `found` covers, cut out of the picture (`w` × `h`, at `unit` picture
/// pixels a pixel) with room round it; adds what it reads to `found`. How many such codes are left
/// that read as nothing.
fn alone(found: &mut Vec<Found>, w: usize, h: usize, grey: &[u8], light_on_dark: bool, unit: f32) -> usize {
    let inked = ink(w, h, grey, light_on_dark);
    let mut marks = marks(w, h, &inked);
    let covered = |m: &Mark, found: &[Found]| {
        found.iter().any(|f| {
            let [left, top, right, bottom] = f.bounds;
            let (x, y) = (m.x * unit, m.y * unit);
            (left..=right).contains(&x) && (top..=bottom).contains(&y)
        })
    };
    marks.retain(|m| !covered(m, found.as_slice()));
    if marks.len() < 3 {
        return 0;
    }
    // the threes whose timing marks show most first: those of a code, not three marks of codes
    // beside each other lying as one code's would
    let mut threes = threes(&marks);
    threes.truncate(MOST_WEIGHED);
    let mut threes: Vec<(f32, Three)> = threes
        .into_iter()
        .map(|t| (timing(&t, w, h, grey, light_on_dark), t))
        .filter(|(shown, _)| *shown >= LEAST_TIMING_TRIED)
        .collect();
    threes.sort_by(|a, b| b.0.total_cmp(&a.0));
    threes.truncate(MOST_THREES);
    let mut left = vec![true; marks.len()];
    let (mut tries, mut cut) = (0, 0);
    for (_, three) in &threes {
        if tries >= MOST_ALONE {
            break;
        }
        if !three.marks.iter().all(|&i| left.get(i).copied().unwrap_or(false)) {
            continue;
        }
        // read where its marks say its modules are, at each size they may mean; else cut out and
        // read as a picture of its own
        let read = match sampled(three, w, h, grey, &inked, light_on_dark) {
            Some(code) => vec![(code, 1.0, (0.0, 0.0))],
            None => {
                let area = cut_of(three, w, h).map_or(0, |[x0, y0, x1, y1]| (x1 - x0) * (y1 - y0));
                if cut + area > MOST_CUT {
                    continue;
                }
                (tries, cut) = (tries + 1, cut + area);
                read_cut(three, w, h, grey, light_on_dark)
            }
        };
        if read.is_empty() {
            continue;
        }
        let before = found.len();
        for (code, cut_unit, offset) in read {
            join(found, vec![code], unit * cut_unit, offset);
        }
        // the marks the codes read cover are a code's
        let now: Vec<bool> = marks.iter().map(|m| covered(m, found.get(before..).unwrap_or_default())).collect();
        for (l, c) in left.iter_mut().zip(now) {
            *l &= !c;
        }
        // (a code read again, as it was already, still covers its marks)
        for i in three.marks {
            if let Some(l) = left.get_mut(i) {
                *l = false;
            }
        }
    }
    // what is left: codes seen whose marks no code read covers and whose timing marks and format
    // words show, each mark counted once
    let mut counted = 0;
    for (shown, three) in &threes {
        if *shown >= LEAST_TIMING_SEEN
            && three.marks.iter().all(|&i| left.get(i).copied().unwrap_or(false))
            && format_shows(three, w, h, grey, &inked, light_on_dark)
        {
            counted += 1;
            for i in three.marks {
                if let Some(l) = left.get_mut(i) {
                    *l = false;
                }
            }
        }
    }
    counted
}

/// A code's modules as sampled from a picture: dark or not, a row at a time.
struct Sampled {
    size: usize,
    dark: Vec<bool>,
}

impl rqrr::BitGrid for Sampled {
    fn size(&self) -> usize {
        self.size
    }

    fn bit(&self, y: usize, x: usize) -> bool {
        self.dark.get(y * self.size + x).copied().unwrap_or(false)
    }
}

/// Where a code's modules are in a picture, by its corner marks: the corner one's middle, the one
/// across from it and the one down from it (as the code reads, unmirrored), for a code `n` modules
/// a side. Its marks' middles are 3.5 modules in from its edges.
#[derive(Clone, Copy)]
struct Frame {
    corner: (f32, f32),
    across: (f32, f32),
    down: (f32, f32),
    n: usize,
}

impl Frame {
    /// The picture's place of (`u`, `v`), in modules from the code's top left corner.
    fn at(&self, u: f32, v: f32) -> (f32, f32) {
        let span = (self.n - 7) as f32;
        let (s, t) = ((u - 3.5) / span, (v - 3.5) / span);
        let (a, b, c) = (self.corner, self.across, self.down);
        (a.0 + s * (b.0 - a.0) + t * (c.0 - a.0), a.1 + s * (b.1 - a.1) + t * (c.1 - a.1))
    }
}

/// The frames the code `three` marks out may have: one for each size of code its marks' distance
/// may mean, the likeliest first (the reader alone counts a code's size along its timing marks, and
/// miscounts it at times in a picture made smaller or larger).
fn frames(three: &Three) -> Vec<Frame> {
    let [a, b, c, _] = three.corners;
    let turn = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    let (across, down) = if turn > 0.0 { (b, c) } else { (c, b) };
    // a mark's runs are counted along the picture's rows and columns: across a code turned from
    // them they are as much longer as it is turned (by up to the square root of two, at 45°)
    let (dx, dy) = (across.0 - a.0, across.1 - a.1);
    let slant = if dx == 0.0 && dy == 0.0 { 1.0 } else { dx.abs().max(dy.abs()) / dx.hypot(dy) };
    let module = three.module * slant;
    let modules = (dx.hypot(dy) + (down.0 - a.0).hypot(down.1 - a.1)) / 2.0 / module;
    let version = ((modules + 7.0 - 17.0) / 4.0).round() as i32;
    [0, -1, 1, -2, 2]
        .map(|d| version + d)
        .into_iter()
        .filter(|v| (1..=40).contains(v))
        .map(|v| Frame { corner: a, across, down, n: 17 + 4 * v as usize })
        .collect()
}

/// How much the timing marks of a code in `frame` show (the share of their modules darker or
/// lighter than the two beside them, as the marks alternate), for the frame of `three` that shows
/// them most: a code's are clear, three corner marks chancing to lie as a code's have none.
fn timing(three: &Three, w: usize, h: usize, grey: &[u8], light_on_dark: bool) -> f32 {
    let mut best: f32 = 0.0;
    for frame in frames(three) {
        let n = frame.n;
        let (mut agree, mut all) = (0, 0);
        for along in [true, false] {
            // the timing marks' modules, and the separators' before and after them
            let line: Vec<f32> = (7..n.saturating_sub(7))
                .map(|k| {
                    let (u, v) = if along { (k as f32 + 0.5, 6.5) } else { (6.5, k as f32 + 0.5) };
                    let (x, y) = frame.at(u, v);
                    shade_at(grey, w, h, x, y, light_on_dark)
                })
                .collect();
            for (k, trio) in (8..).zip(line.windows(3)) {
                let [before, here, after] = trio else { continue };
                let darker = *here < (before + after) / 2.0;
                agree += usize::from(darker == (k % 2 == 0));
                all += 1;
            }
        }
        if all > 0 {
            best = best.max(agree as f32 / all as f32);
        }
    }
    best
}

/// The modules of a code in `frame` (in a picture `w` × `h`; `ink` as [`ink`] takes it), dark or
/// not, a row at a time, two ways: as the picture's mean in each (at five places in it) is against
/// the code's own dark and light, and as most of those places are ink.
fn modules(frame: &Frame, w: usize, h: usize, grey: &[u8], ink: &[bool], light_on_dark: bool) -> [Vec<bool>; 2] {
    let n = frame.n;
    let inked = |x: f32, y: f32| {
        x >= 0.0
            && y >= 0.0
            && (x as usize) < w
            && (y as usize) < h
            && ink.get(y as usize * w + x as usize) == Some(&true)
    };
    let (mut means, mut most) = (Vec::with_capacity(n * n), Vec::with_capacity(n * n));
    for y in 0..n {
        for x in 0..n {
            let places = [(0.5, 0.5), (0.3, 0.3), (0.7, 0.3), (0.3, 0.7), (0.7, 0.7)]
                .map(|(du, dv)| frame.at(x as f32 + du, y as f32 + dv));
            means.push(places.iter().map(|&(px, py)| shade_at(grey, w, h, px, py, light_on_dark)).sum::<f32>() / 5.0);
            most.push(places.iter().filter(|&&(px, py)| inked(px, py)).count() >= 3);
        }
    }
    let cut = otsu(&means);
    [means.iter().map(|&m| m < cut).collect(), most]
}

/// The code `three` marks out in a picture, read where its marks say each of its modules is (see
/// [`modules`]), for each frame it may have ([`frames`]). The code, if one reads.
fn sampled(three: &Three, w: usize, h: usize, grey: &[u8], ink: &[bool], light_on_dark: bool) -> Option<Found> {
    for frame in frames(three) {
        let n = frame.n;
        for dark in modules(&frame, w, h, grey, ink, light_on_dark) {
            let mut bytes = Vec::new();
            if rqrr::Grid::new(Sampled { size: n, dark }).decode_to(&mut bytes).is_ok() {
                let size = n as f32;
                let corners = [frame.at(0.0, 0.0), frame.at(size, 0.0), frame.at(size, size), frame.at(0.0, size)];
                let xs = corners.map(|c| c.0);
                let ys = corners.map(|c| c.1);
                let (x0, x1) =
                    (xs.iter().copied().fold(f32::MAX, f32::min), xs.iter().copied().fold(f32::MIN, f32::max));
                let (y0, y1) =
                    (ys.iter().copied().fold(f32::MAX, f32::min), ys.iter().copied().fold(f32::MIN, f32::max));
                let pad = (x1 - x0).max(y1 - y0) / 16.0;
                let (x, y) = frame.at(size / 2.0, size / 2.0);
                let bounds = [x0 - pad, y0 - pad, x1 + pad, y1 + pad];
                return Some(Found { x, y, side: y1 - y0, bounds, bytes });
            }
        }
    }
    None
}

/// Whether the code `three` marks out shows a code's format words (the 15 bits by its corner marks
/// that say how it is laid out, written twice): one a word a code may have, the other within three
/// bits of it, for some frame it may have. Three marks of a pattern lying as a code's would, its
/// timing marks and all, have none.
fn format_shows(three: &Three, w: usize, h: usize, grey: &[u8], ink: &[bool], light_on_dark: bool) -> bool {
    // the 32 words, each 5 bits and 10 of its BCH check, masked as codes write them
    let words: Vec<u32> = (0..32_u32)
        .map(|d| {
            let mut r = d << 10;
            for bit in (10..15).rev() {
                if r & (1 << bit) != 0 {
                    r ^= 0x537 << (bit - 10);
                }
            }
            ((d << 10) | r) ^ 0x5412
        })
        .collect();
    for frame in frames(three) {
        let n = frame.n;
        for dark in modules(&frame, w, h, grey, ink, light_on_dark) {
            let at = |x: usize, y: usize| u32::from(dark.get(y * n + x).copied().unwrap_or(false));
            // by the corner mark: across its row 8, then up its column 8 (the timing marks passed over)
            let mut first = 0;
            for (x, y) in (0..6).map(|x| (x, 8)).chain([(7, 8), (8, 8), (8, 7)]).chain((0..6).rev().map(|y| (8, y))) {
                first = (first << 1) | at(x, y);
            }
            // by the other two: up column 8 from the bottom, then along row 8 to the right edge
            let mut second = 0;
            for (x, y) in (n - 7..n).rev().map(|y| (8, y)).chain((n - 8..n).map(|x| (x, 8))) {
                second = (second << 1) | at(x, y);
            }
            let off = |a: u32, b: u32| (a ^ b).count_ones();
            if words
                .iter()
                .any(|&v| (off(first, v) == 0 && off(second, v) <= 3) || (off(second, v) == 0 && off(first, v) <= 3))
            {
                return true;
            }
        }
    }
    false
}

/// A picture's grey at (`x`, `y`) between its four nearest pixels (`light_on_dark`: the other way
/// round); light outside it.
fn shade_at(grey: &[u8], w: usize, h: usize, x: f32, y: f32, light_on_dark: bool) -> f32 {
    let (fx, fy) = (x - 0.5, y - 0.5);
    if !(fx > -1.0 && fy > -1.0 && fx < w as f32 && fy < h as f32) {
        return 255.0;
    }
    let (x0, y0) = (fx.floor().max(0.0) as usize, fy.floor().max(0.0) as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (tx, ty) = ((fx - x0 as f32).clamp(0.0, 1.0), (fy - y0 as f32).clamp(0.0, 1.0));
    let px = |x: usize, y: usize| {
        let v = f32::from(grey.get(y * w + x).copied().unwrap_or(255));
        if light_on_dark { 255.0 - v } else { v }
    };
    let top = px(x0, y0) * (1.0 - tx) + px(x1, y0) * tx;
    let bottom = px(x0, y1) * (1.0 - tx) + px(x1, y1) * tx;
    top * (1.0 - ty) + bottom * ty
}

/// Where values (0 to 255) part best into dark ones and light ones (Otsu's way: the most variance
/// between the two).
fn otsu(values: &[f32]) -> f32 {
    let mut counts = [0_u32; 256];
    for &v in values {
        if let Some(c) = counts.get_mut(v.clamp(0.0, 255.0) as usize) {
            *c += 1;
        }
    }
    let total = values.len() as f64;
    let sum: f64 = counts.iter().enumerate().map(|(i, &c)| i as f64 * f64::from(c)).sum();
    let (mut below, mut below_sum, mut best, mut cut) = (0.0, 0.0, -1.0, 128.0);
    for (i, &c) in counts.iter().enumerate() {
        below += f64::from(c);
        below_sum += i as f64 * f64::from(c);
        let above = total - below;
        if below == 0.0 || above == 0.0 {
            continue;
        }
        let between = below * above * (below_sum / below - (sum - below_sum) / above).powi(2);
        if between > best {
            (best, cut) = (between, i as f64 + 1.0);
        }
    }
    cut as f32
}

/// The codes read in the part of a picture `three` marks out, with room round it: each with the
/// picture pixels a pixel of its reading is (in the picture's pixels) and where the part starts.
fn read_cut(three: &Three, w: usize, h: usize, grey: &[u8], light_on_dark: bool) -> Vec<(Found, f32, (f32, f32))> {
    let Some([x0, y0, x1, y1]) = cut_of(three, w, h) else { return Vec::new() };
    let (cw, ch) = (x1 - x0, y1 - y0);
    let mut cut = Vec::with_capacity(cw * ch);
    for y in y0..y1 {
        let row = grey.get(y * w + x0..y * w + x1).unwrap_or_default();
        cut.extend(row.iter().map(|&v| if light_on_dark { 255 - v } else { v }));
    }
    let offset = (x0 as f32, y0 as f32);
    let mut read: Vec<(Found, f32, (f32, f32))> =
        look(cw, ch, cut.clone()).into_iter().map(|f| (f, 1.0, offset)).collect();
    if read.is_empty() && three.module < 3.0 && cw * ch <= MOST_DOUBLED {
        let (dw, dh, doubled) = doubled(cw, ch, &cut);
        let half = (offset.0 * 2.0, offset.1 * 2.0);
        read = look(dw, dh, doubled).into_iter().map(|f| (f, 0.5, half)).collect();
    }
    if read.is_empty() && three.module >= 6.0 {
        let (hw, hh, halved) = halved(cw, ch, &cut);
        let half = (offset.0 / 2.0, offset.1 / 2.0);
        read = look(hw, hh, halved).into_iter().map(|f| (f, 2.0, half)).collect();
    }
    read
}

/// The part of a picture (`w` × `h`) `three` marks out, with room round it: left, top, right and
/// bottom; none if it is too small to hold a code.
fn cut_of(three: &Three, w: usize, h: usize) -> Option<[usize; 4]> {
    // a corner mark's middle is 3.5 modules in from its code's edge; then a little room
    let room = 5.5 * three.module;
    let xs = three.corners.map(|c| c.0);
    let ys = three.corners.map(|c| c.1);
    let lowest = |v: [f32; 4]| v.iter().copied().fold(f32::MAX, f32::min);
    let highest = |v: [f32; 4]| v.iter().copied().fold(f32::MIN, f32::max);
    let x0 = (lowest(xs) - room).max(0.0) as usize;
    let y0 = (lowest(ys) - room).max(0.0) as usize;
    let x1 = ((highest(xs) + room).ceil().max(0.0) as usize).min(w);
    let y1 = ((highest(ys) + room).ceil().max(0.0) as usize).min(h);
    (x1 >= x0 + 16 && y1 >= y0 + 16).then_some([x0, y0, x1, y1])
}

/// Which pixels of a picture are ink (`light_on_dark`: the light ones), as the reader takes them:
/// those darker than 95 % of the mean of the pixels about them along their row.
fn ink(w: usize, h: usize, grey: &[u8], light_on_dark: bool) -> Vec<bool> {
    let span = (w / 8).max(1) as u64;
    let shade = |v: u8| u64::from(if light_on_dark { 255 - v } else { v });
    let mut out = vec![false; w * h];
    let mut sums = vec![0_u64; w];
    for (row, inked) in grey.chunks_exact(w).zip(out.chunks_exact_mut(w)).take(h) {
        let mut mean = row.first().map_or(0, |&v| shade(v) * span);
        for (s, &v) in sums.iter_mut().zip(row) {
            mean = mean * (span - 1) / span + shade(v);
            *s = mean;
        }
        let mut mean = row.last().map_or(0, |&v| shade(v) * span);
        for (s, &v) in sums.iter_mut().zip(row).rev() {
            mean = mean * (span - 1) / span + shade(v);
            *s += mean;
        }
        for ((i, s), &v) in inked.iter_mut().zip(&sums).zip(row) {
            *i = shade(v) * 200 * span < *s * 95;
        }
    }
    out
}

/// Whether five runs (ink, not, ink, not, ink) are as a corner mark's are across its middle:
/// 1 : 1 : 3 : 1 : 1.
fn mark_like(runs: [usize; 5]) -> bool {
    let total: usize = runs.iter().sum();
    if total < 7 {
        return false;
    }
    let module = total as f32 / 7.0;
    let give = module / 2.0 + 0.25;
    runs.iter().enumerate().all(|(i, &n)| {
        let (want, give) = if i == 2 { (3.0 * module, 3.0 * give) } else { (module, give) };
        (n as f32 - want).abs() < give
    })
}

/// The five runs through `at` along a line (`ink(i)`: whether its pixel `i` is ink; none past its
/// ends), ink at `at`, if they are a corner mark's: the middle of its middle run, and their length.
/// No run is followed past `most` pixels.
fn across(ink: impl Fn(usize) -> Option<bool>, at: usize, most: usize) -> Option<(f32, f32)> {
    if ink(at) != Some(true) {
        return None;
    }
    // how many pixels after `from` (back or on) are `want`, up to `most`, and the last of them
    let run = |from: usize, back: bool, want: bool| {
        let (mut n, mut i) = (0, from);
        while n < most {
            let next = if back { i.checked_sub(1) } else { i.checked_add(1) };
            match next {
                Some(j) if ink(j) == Some(want) => (n, i) = (n + 1, j),
                _ => break,
            }
        }
        (n, i)
    };
    let (back, start) = run(at, true, true);
    let (gap_before, i) = run(start, true, false);
    let (ring_before, _) = run(i, true, true);
    let (on, end) = run(at, false, true);
    let (gap_after, i) = run(end, false, false);
    let (ring_after, _) = run(i, false, true);
    let runs = [ring_before, gap_before, back + 1 + on, gap_after, ring_after];
    mark_like(runs).then(|| ((start + end) as f32 / 2.0 + 0.5, runs.iter().sum::<usize>() as f32))
}

/// The corner marks seen in a picture's ink (`w` × `h`): each where it is seen across in its row,
/// then down through its middle, then across again; put together where they are seen on at least
/// two rows, and as many as a module of it is pixels across.
fn marks(w: usize, h: usize, ink: &[bool]) -> Vec<Mark> {
    let at = |x: usize, y: usize| if x < w && y < h { ink.get(y * w + x).copied() } else { None };
    let mut seen: Vec<Mark> = Vec::new();
    let mut runs: Vec<(bool, usize, usize)> = Vec::new();
    for (y, row) in ink.chunks_exact(w).enumerate().take(h) {
        runs.clear();
        for (x, &v) in row.iter().enumerate() {
            match runs.last_mut() {
                Some(r) if r.0 == v => r.2 += 1,
                _ => runs.push((v, x, 1)),
            }
        }
        for five in runs.windows(5) {
            let [a, b, c, d, e] = five else { continue };
            if !a.0 || !mark_like([a.2, b.2, c.2, d.2, e.2]) {
                continue;
            }
            let total = (a.2 + b.2 + c.2 + d.2 + e.2) as f32;
            let most = (2.0 * total) as usize;
            let x = c.1 + c.2 / 2;
            let Some((my, down)) = across(|i| at(x, i), y, most) else { continue };
            if !(0.5..=2.0).contains(&(down / total)) {
                continue;
            }
            let Some((mx, again)) = across(|i| at(i, my as usize), x, most) else { continue };
            let mark = Mark { x: mx, y: my, module: (again + down) / 14.0, seen: 1 };
            let near = seen.iter().position(|s| {
                let ratio = s.module / mark.module;
                (s.x - mark.x).abs() < 2.0 * s.module.max(mark.module)
                    && (s.y - mark.y).abs() < 2.0 * s.module.max(mark.module)
                    && (0.6..=1.67).contains(&ratio)
            });
            match near {
                Some(k) => {
                    if let Some(s) = seen.get_mut(k) {
                        let n = s.seen as f32;
                        s.x = (s.x * n + mark.x) / (n + 1.0);
                        s.y = (s.y * n + mark.y) / (n + 1.0);
                        s.module = (s.module * n + mark.module) / (n + 1.0);
                        s.seen += 1;
                    }
                }
                None if seen.len() < MOST_SEEN => seen.push(mark),
                None => {}
            }
        }
    }
    // a mark's middle is three modules high: one seen on fewer rows than a module is wide is chance
    seen.retain(|m| m.seen >= 2.max(m.module as u32));
    seen.sort_by_key(|m| std::cmp::Reverse(m.seen));
    seen.truncate(MOST_MARKS);
    seen
}

/// The threes of corner marks that may each be one code's: of much the same size, the two others
/// as far from the corner one and square to each other from it, between 10 and 180 modules off;
/// the smallest first.
fn threes(marks: &[Mark]) -> Vec<Three> {
    let mut out = Vec::new();
    for (i, a) in marks.iter().enumerate() {
        for (j, b) in marks.iter().enumerate() {
            if j == i {
                continue;
            }
            for (k, c) in marks.iter().enumerate().skip(j + 1) {
                if k == i {
                    continue;
                }
                let sizes = [a.module, b.module, c.module];
                let (small, big) =
                    (sizes.iter().copied().fold(f32::MAX, f32::min), sizes.iter().copied().fold(0.0, f32::max));
                if small <= 0.0 || big / small > 1.6 {
                    continue;
                }
                let module = (a.module + b.module + c.module) / 3.0;
                let (ab, ac) = ((b.x - a.x, b.y - a.y), (c.x - a.x, c.y - a.y));
                let (lb, lc) = (ab.0.hypot(ab.1), ac.0.hypot(ac.1));
                if lb < 10.0 * module || lc < 10.0 * module || lb > 180.0 * module || lc > 180.0 * module {
                    continue;
                }
                if !(0.7..=1.43).contains(&(lb / lc)) || ((ab.0 * ac.0 + ab.1 * ac.1) / (lb * lc)).abs() > 0.3 {
                    continue;
                }
                let d = (b.x + c.x - a.x, b.y + c.y - a.y);
                let corners = [(a.x, a.y), (b.x, b.y), (c.x, c.y), d];
                out.push(Three { marks: [i, j, k], corners, module, size: lb + lc });
            }
        }
    }
    out.sort_by(|a, b| a.size.total_cmp(&b.size));
    out
}

/// A picture at twice its size, each pixel between the four nearest of its own.
fn doubled(w: usize, h: usize, grey: &[u8]) -> (usize, usize, Vec<u8>) {
    let at = |x: usize, y: usize| u32::from(grey.get(y.min(h - 1) * w + x.min(w - 1)).copied().unwrap_or(255));
    let mut out = Vec::with_capacity(4 * w * h);
    for y in 0..2 * h {
        let (y0, y1) = if y % 2 == 0 { (y / 2, (y / 2).saturating_sub(1)) } else { (y / 2, y / 2 + 1) };
        for x in 0..2 * w {
            let (x0, x1) = if x % 2 == 0 { (x / 2, (x / 2).saturating_sub(1)) } else { (x / 2, x / 2 + 1) };
            let sum = 9 * at(x0, y0) + 3 * at(x1, y0) + 3 * at(x0, y1) + at(x1, y1);
            out.push(((sum + 8) / 16) as u8);
        }
    }
    (2 * w, 2 * h, out)
}

/// A picture at half its size, each pixel the mean of the four it covers.
fn halved(w: usize, h: usize, grey: &[u8]) -> (usize, usize, Vec<u8>) {
    let (hw, hh) = ((w / 2).max(1), (h / 2).max(1));
    let at = |x: usize, y: usize| u32::from(grey.get(y.min(h - 1) * w + x.min(w - 1)).copied().unwrap_or(255));
    let mut out = Vec::with_capacity(hw * hh);
    for y in 0..hh {
        for x in 0..hw {
            let sum = at(2 * x, 2 * y) + at(2 * x + 1, 2 * y) + at(2 * x, 2 * y + 1) + at(2 * x + 1, 2 * y + 1);
            out.push(((sum + 2) / 4) as u8);
        }
    }
    (hw, hh, out)
}

/// A brush's body, as the app at `app_version` wrote it.
fn brush(app_version: u32, body: &[u8]) -> Option<IbisBrush> {
    let mut r = Reader(body);
    // a 2 in every one shared
    r.u16()?;
    let kind = match r.u16()? {
        0 => IbisKind::Mono,
        1 => IbisKind::Water,
        2 => IbisKind::Double,
        3 => IbisKind::Colour,
        n => IbisKind::Other(n),
    };
    let id = r.u32()?;
    let base = r.u32()?;
    let [
        thickness,
        max_thickness,
        start_thickness,
        end_thickness,
        start_opacity,
        end_opacity,
        angle,
        spacing,
        pattern_opacity,
    ] = r.f32s::<9>()?;
    let switches = r.u32()?;
    // 24 numbers: pressure, jitter, the opacity, colour jitter, water, speed, texture, the least
    // thickness
    let n = r.f32s::<24>()?;
    let at = |i: usize| n.get(i).copied().unwrap_or(0.0);
    let pattern = r.digest()?;
    let texture = r.digest()?;
    let name = r.text()?;
    let blend = r.u16()?;
    let colour = r.u32()?.to_be_bytes();
    let [shadow_size, particle_size, particle_count, particle_lean] = r.f32s::<4>()?;
    let blur = r.f32s::<3>()?;
    let third_picture = r.digest()?;
    // seven numbers and a word of switches more; 16 bytes from 13.0; then the curves, from 14.0
    let [blur_degree, jitter_blur, shadow_angle, shadow_distance, aspect, dot, texture_lower_limit] = r.f32s::<7>()?;
    let switches_b = r.u32()?;
    let _ = r.bytes(16);
    let mut curves = Vec::new();
    for _ in 0..2 {
        match r.curve() {
            Some(c) => curves.push(c),
            None => break,
        }
    }
    // then a word, and 14.1's eight numbers: the durations, the stabilizer's strengths (the real
    // time ones whole numbers) and the forced fade's lengths
    let late = (curves.len() == 2).then(|| r.u32().and_then(|_| r.array::<32>())).flatten();
    let word = |i: usize| late.and_then(|l| l.get(4 * i..)?.first_chunk::<4>().copied()).map(u32::from_be_bytes);
    let number = |i: usize, missing: f32| word(i).map(f32::from_bits).filter(|v| v.is_finite()).unwrap_or(missing);
    let whole = |i: usize| word(i).map_or(0.0, |n| n as f32);
    Some(IbisBrush {
        app_version,
        kind,
        id,
        base,
        name,
        thickness,
        min_thickness: at(23),
        max_thickness,
        opacity: at(6),
        start_thickness,
        end_thickness,
        start_opacity,
        end_opacity,
        angle,
        spacing,
        pattern_opacity,
        switches,
        switches_b,
        pressure_thickness: at(0),
        pressure_opacity: at(1),
        speed_thickness: at(15),
        speed_opacity: at(16),
        speed_blur: at(17),
        pressure_blur: at(18),
        jitter: [at(7), at(4), at(3), at(8), at(2)],
        colour_jitter: [at(9), at(10), at(11)],
        blur,
        blur_degree,
        jitter_blur,
        particles: [particle_size, particle_count, particle_lean],
        water: [at(12), at(13), at(14)],
        blend,
        colour,
        shadow: [shadow_size, shadow_angle, shadow_distance],
        aspect,
        dot,
        pattern,
        texture,
        third_picture,
        texture_scale: at(19),
        texture_angle: at(20),
        texture_opacity: at(21),
        texture_moving: at(22),
        texture_lower_limit,
        curves,
        durations: [number(0, 1.0), number(1, 1.0)],
        fade_lengths: [number(5, 0.4), number(6, 0.4)],
        stabilizer: [number(2, 0.0), whole(3), whole(4), number(7, 0.0)],
    })
}

/// Big-endian numbers read off the front of a body.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head)
    }

    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }

    fn u16(&mut self) -> Option<u16> {
        self.array().map(u16::from_be_bytes)
    }

    fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_be_bytes)
    }

    fn i32(&mut self) -> Option<i32> {
        self.array().map(i32::from_be_bytes)
    }

    /// `N` numbers, each finite (any other as 0).
    fn f32s<const N: usize>(&mut self) -> Option<[f32; N]> {
        let mut out = [0.0; N];
        for v in &mut out {
            let f = f32::from_be_bytes(self.array()?);
            *v = if f.is_finite() { f } else { 0.0 };
        }
        Some(out)
    }

    /// An MD5 of a picture's pixels: none for one white pixel's.
    fn digest(&mut self) -> Option<Option<[u8; 16]>> {
        if self.u32()? != 16 {
            return None;
        }
        let d = self.array::<16>()?;
        Some((d != NO_PICTURE).then_some(d))
    }

    /// A text: a u16 byte count and modified UTF-8, a u16 0 after it when it isn't empty.
    fn text(&mut self) -> Option<String> {
        let n = self.u16()?;
        let bytes = self.bytes(usize::from(n))?.to_vec();
        if n > 0 && self.u16()? != 0 {
            return None;
        }
        Some(modified_utf8(&bytes))
    }

    /// A curve: a u32 count of points, each x then y (y running down from 1), turned the right
    /// way up. None where there isn't one.
    fn curve(&mut self) -> Option<Vec<Vec2>> {
        let n = self.u32()?;
        if n == 0 || n > MOST_POINTS {
            return None;
        }
        let mut points = Vec::with_capacity(n as usize);
        for _ in 0..n {
            let [x, y] = self.f32s::<2>()?;
            points.push(Vec2::new(x.clamp(0.0, 1.0), (1.0 - y).clamp(0.0, 1.0)));
        }
        Some(points)
    }
}

/// Java's modified UTF-8 as a string: UTF-8 but for a character past the first 65536, written as
/// its two UTF-16 halves of three bytes each. Anything else that isn't UTF-8 comes as U+FFFD.
fn modified_utf8(bytes: &[u8]) -> String {
    let mut units: Vec<u16> = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    while let Some((&b, tail)) = rest.split_first() {
        let (unit, used) = match b {
            0x00..=0x7f => (u16::from(b), 1),
            0xc0..=0xdf => match tail.first() {
                Some(&c) if c & 0xc0 == 0x80 => ((u16::from(b & 0x1f) << 6) | u16::from(c & 0x3f), 2),
                _ => (0xfffd, 1),
            },
            0xe0..=0xef => match (tail.first(), tail.get(1)) {
                (Some(&c), Some(&d)) if c & 0xc0 == 0x80 && d & 0xc0 == 0x80 => {
                    ((u16::from(b & 0x0f) << 12) | (u16::from(c & 0x3f) << 6) | u16::from(d & 0x3f), 3)
                }
                _ => (0xfffd, 1),
            },
            // four bytes: plain UTF-8 past the first 65536, as some writers give it
            0xf0..=0xf7 => {
                match std::str::from_utf8(rest.get(..4).unwrap_or_default()).ok().and_then(|s| s.chars().next()) {
                    Some(c) => {
                        let mut pair = [0u16; 2];
                        units.extend_from_slice(c.encode_utf16(&mut pair));
                        rest = rest.get(4..).unwrap_or_default();
                        continue;
                    }
                    None => (0xfffd, 1),
                }
            }
            _ => (0xfffd, 1),
        };
        units.push(unit);
        rest = rest.get(used..).unwrap_or_default();
    }
    String::from_utf16_lossy(&units)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Codes users shared, as their bytes (base64), each with the app version that wrote it.
    /// "Cloud", 8.0.0: a mono brush, its stamps jittered.
    const CLOUD: &str = "SVBCWgABOIBjZGBiYmBglGYAkgwM6pJAdoTjAwYGlyoGBrtwLls7i8A39g0MDCDsnMrAYHudyxbEXqEgMJUBCuwlZ84C0XY7At+A+Q0Qtt2ZM2cZkABMHTYA0oOFL6CyYNuiwOLXU2XuJR0+XSS2AyS21J/BceXDaFZ+1SPJH2+XeDKwOufkl6aA1P8HAnsgbetz5qzDAqw2YWpHA3tLD/Uj8////3cXAA==";
    /// "XD Line", 10.1.0: its pattern the base brush's own.
    const XD_LINE: &str = "SVBCWgABhwRjZGBiYmBglGUAkgwM2tJAgsXhAAOD4wIGBvsGVAwCNsrXuUDsFQoCogw4AEwtKQBdjwOEL7DUn8Fx5cNoVn7VI8kfb5d4YhVjj3BR8MnMSwXp+A8E9kDa1ufMWYcFWO3CZihe8P//v9sA";
    /// "Scattered Flowers" and two emoji past the first 65536, 13.1.9: scattered far.
    const FLOWERS: &str = "SVBCWgAB/D1jZGBiYmBgdGEAkgwM6slA4pJjtLGxswkDg30DKnbawsBgyyq3A8ReoSAky4ADgOQdplQ9xCWPSw8WvsCGF5ZmmUdvX2n5EuIw8VOVG0hsqT+D48qH0az8qkeSP94u8WSQC05OLClJLUpNUXDLyS9PLSpWeLtg39tdK94u2PN2zx6QQf+BwB5I2/qcOeuwAKsTMM1FA/v5YzSRuCgutjdI8vv//98WAA==";
    /// "Sketch Pencil", 14.0.2: tapered, half opaque, its curves straight.
    const SKETCH_PENCIL: &str = "SVBCWgACIuJjZGBiYmBgjGcAkgwM6kJA4qijWlqa0wcGBrsdgW9AovYNDAw2yte5QGxbnzNn7YH0CgUhWRANk0cG6HxiALoeu5kzZwEpgQ0vLM0yj96+0vIlxGHipyo3kNhSfwbHlQ+jWflVjyR/vF3iycAbnJ1akpyhEJCal5yZA9L+Hwjsoc51WIDVRkxj0MB+/xhN24fu6yA8JhQH2hsk+YEEYU5Hcj42MaB7/s0EAA==";
    /// "Sliced Lineart", 14.1.0: a texture and a third picture, a curve of three points.
    const SLICED_LINEART: &str = "SVBCWgACI0RjZGBiYmBg7GAAkgwMGlxA9mqHyJmzXC4wMNhZBL4BidooX+cCYWdRIHvxdS57BQaGFwoCovYNDAz2ga9bGdAASNwWqB5dHB+wF+eyBdEOQGzbH6NpN3PmLCBTQD9z94fAJdq36iu6posU7rUDia0vfuz/daG256l92VUb6rfnMPAF52Qmp6Yo+GTmpSYWlYDM+Q8E9iCzfM6cdVgAscMO6Ca7D4uvw8y+d2pp+fafnmvm/F+uIfuRo8qOP0bTHqge5qZ9iyF+sGsAkUBmYE0mTM6OTeUukGKC+de+Ae4VZpiY3e3vWXYnvNcgyaGr5QRibrszZ86CMMTd/woA";
    /// A brush keeping its base brush's name, 14.0.0.
    const UNNAMED: &str = "SVBCWgACIuBjZGBiYmBgDGAAkgwM6oJAQsdxAQOD0wcGBvsGCLZRvs4Fwk5bGBjsfM6ctZecOWuFAgNILVyNPQMCgPikAnQ9UL7AUxNfPwaxxK9n197YFt2kHQQSW+rP4LjyYTQrv+qR5I+3SzxBCv8DAcgNtkD3OSzAagVWfbgBEwrPLrPiKkwQ5mdkhWhiQPf8WwEA";
    /// A double brush named in Cyrillic ("Tears"), 11.2.0: the app's own brush 313 sent on.
    const TEARS: &str = "SVBCWgABrnhjZGBiYmBgVGBgYgDRliDs8ICBwfEDA4P9di5bEHZgYGAAYRCwC6l6aN/AwLBCQUAWRIMAjIYBdD42sN/qoYe9OJctLj12M2fOAlICSx8qSe5Vr7c7kP5L09R+30+wmD+D48qH0az8qkeSP94u8WTgurDwwu6LEy9sv9gN0vv///9su1a5HbY+Z846LMBqPaYZaMBuStVDZP7///9uAAA=";
    /// "manga lineart (pen pressure)", 14.1.0: its thickness by pen pressure, thinner when fast.
    const MANGA_LINEART: &str = "SVBCWgACI0RjZGBiYmBgnMgAJBkY1EVBpMNmY2PHBQxw4ADFzpYMDDbK17nsGxgYXigIyILkQGx0gE0MHeznOXMWnx4HCCXwwfYL70wJx3BB2XnXthf8XAgSW+rP4LjyYTQrv+qR5I+3SzwZ5HMT89ITFXIy81ITi0oUNApS8xQKilKLi0uLUjUfzVkBMuk/ENgDaVufM2cdFjBgA5gGo3tMcuYsBI8JRc4uSmYNTBDkGSQPYRPD4IPNOHPmLAhD3PsvHQA=";
    /// "Eaves leaves", 13.1.9: a water brush.
    const EAVES: &str = "SVBCWgAB/D1jZGBiYmBgtGRgYmBkYFAPZWBgOOpowMDg9IGBwZ59nQgY+5w5C8JOixgYbCVnzrJvYGBYoSAkZ88AASA+MgDx7R8w4AV2i69z2WW3yiPrQTcDCASOsgpNWvxVbfmKaPbjq77zbQaJLfVncFz5MJqVX/VI8sfbJZ4Mwq6JZanFCjmpYOrtgj1v9+wH6f4PBCBH2gId77AAqzswDUMD+56lpdkXLL4O5aI40+6j2sv////tBwA=";
    /// "Coarse Pencil", 12.1.1: a texture turned a whole turn.
    const COARSE_PENCIL: &str = "SVBCWgAB1SVjZGBiYmBgVGYAkgwMGsZAdr2DsbGx89IGBhhwgGIQsFG+zmVftyNoBYOAqD1UiT1CKVY+LmDnc+YsXI9twRLnLUB666F+sNzMmbOAlIB+wLor57O1jqk3Cv4XSOvyBokd8bgf/FNg+sb18hkrylgNPRh4nfMTi4pTFQJS85Izc0Da/wPBfiBtC7TCYQFW2wWW+jM4rnwYzcqveiT54+0ST1zOtFl8nQti5r+rAA==";

    fn code(base64: &str) -> Vec<u8> {
        crate::base64::decode(base64).unwrap()
    }

    fn read(base64: &str) -> IbisBrush {
        read_code(&code(base64)).unwrap()
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn every_shared_code_is_read() {
        for c in [
            CLOUD,
            XD_LINE,
            FLOWERS,
            SKETCH_PENCIL,
            SLICED_LINEART,
            UNNAMED,
            TEARS,
            MANGA_LINEART,
            EAVES,
            COARSE_PENCIL,
        ] {
            let b = read(c);
            assert!(b.thickness > 0.0 && b.thickness <= b.max_thickness, "{}", b.name);
            assert!(b.min_thickness <= b.thickness, "{}", b.name);
            assert!((0.0..=1.0).contains(&b.opacity), "{}", b.name);
            assert!(b.spacing > 0.0, "{}", b.name);
        }
    }

    #[test]
    fn the_settings_are_read_where_the_app_keeps_them() {
        let b = read(CLOUD);
        assert_eq!(b.app_version, 80000);
        assert_eq!(b.kind, IbisKind::Mono);
        assert_eq!((b.id, b.base), (10009, 344));
        assert_eq!(b.name, "Cloud");
        assert!(near(b.thickness, 28.0) && near(b.max_thickness, 1000.0) && near(b.min_thickness, 1.0));
        assert!(near(b.start_thickness, 0.21) && near(b.end_thickness, 0.18));
        assert!(near(b.start_opacity, 1.0) && near(b.end_opacity, 1.0));
        assert!(near(b.angle, 229.0) && near(b.spacing, 0.105) && near(b.opacity, 1.0));
        for (j, want) in b.jitter.iter().zip([0.36, 0.36, 0.0, 0.4, 0.6]) {
            assert!(near(*j, want), "{:?}", b.jitter);
        }
        assert_eq!(b.switches, 0xa820_1095);
        assert_eq!(b.blend, 0);
        assert_eq!(b.colour, [255; 4]);
        assert!(b.pattern.is_some() && b.texture.is_none() && b.third_picture.is_none());
        assert!(b.curves.is_empty());

        let b = read(SKETCH_PENCIL);
        assert_eq!(b.app_version, 140002);
        assert_eq!(b.name, "Sketch Pencil");
        assert!(near(b.thickness, 10.4) && near(b.min_thickness, 0.3) && near(b.opacity, 1.0));
        assert!(near(b.pattern_opacity, 0.5));
        assert!(near(b.start_thickness, 0.36) && near(b.end_thickness, 0.0) && near(b.end_opacity, 0.01));
        assert!(near(b.pressure_thickness, 0.5) && near(b.pressure_opacity, 0.0));
    }

    #[test]
    fn a_name_past_the_first_65536_characters_and_in_other_scripts_reads_whole() {
        assert_eq!(read(FLOWERS).name, "Scattered Flowers \u{1faa8}\u{1f33c}");
        assert_eq!(read(TEARS).name, "Слёзы");
        assert_eq!(read(MANGA_LINEART).name, "manga lineart (pen pressure)\u{2728}");
        assert_eq!(read(EAVES).name, "Eaves leaves \u{1f33f}");
    }

    #[test]
    fn a_brush_keeping_its_base_brushs_name_has_none() {
        let b = read(UNNAMED);
        assert_eq!(b.name, "");
        assert_eq!((b.id, b.base), (10001, 44));
        assert!(near(b.thickness, 20.0) && near(b.start_opacity, 0.01) && near(b.opacity, 1.0));
        assert!(near(b.pattern_opacity, 0.6) && near(b.pressure_opacity, 1.0));
    }

    #[test]
    fn the_brush_types_are_told_apart() {
        assert_eq!(read(EAVES).kind, IbisKind::Water);
        let tears = read(TEARS);
        assert_eq!(tears.kind, IbisKind::Double);
        // the app's own brush, sent on: its number its base's
        assert_eq!((tears.id, tears.base), (313, 313));
        assert_eq!(tears.colour, [0xff, 0xff, 0xff, 0x6b]);
        assert!(near(tears.start_thickness, 1.43) && near(tears.start_opacity, 2.0));
    }

    #[test]
    fn pressure_speed_and_scatter_come_where_the_app_keeps_them() {
        let manga = read(MANGA_LINEART);
        assert!(near(manga.pressure_thickness, 0.0) && near(manga.pressure_opacity, 1.0));
        assert!(near(manga.speed_thickness, -0.55));
        let flowers = read(FLOWERS);
        assert!(near(flowers.jitter[0], 4.64));
        assert!(near(flowers.angle, 90.0) && near(flowers.spacing, 0.0325));
    }

    #[test]
    fn pictures_come_as_their_digests_only() {
        let b = read(XD_LINE);
        assert!(b.pattern.is_none() && b.texture.is_none());
        let b = read(COARSE_PENCIL);
        assert_eq!(
            b.texture,
            Some([0xc4, 0x48, 0xdf, 0x53, 0xf9, 0x10, 0x97, 0xb1, 0xaf, 0x1f, 0x68, 0xa8, 0x76, 0x05, 0x31, 0x48])
        );
        assert!(near(b.texture_scale, 0.74) && near(b.texture_angle, 360.0));
        let b = read(SLICED_LINEART);
        assert!(b.pattern.is_some() && b.texture.is_some() && b.third_picture.is_some());
        // blurred at its ends and in its middle (a blur shape the third picture)
        assert!(near(b.blur[0], 0.16) && near(b.blur[1], 0.47) && near(b.blur[2], 0.3));
        assert_eq!(b.colour_jitter, [0.0; 3]);
    }

    /// The unpacked data of a code as version 14.1.0 writes one, built from what exports with one
    /// control changed at a time showed: `fixed` sets numbers of the fixed part by their offset in
    /// the unpacked data (the rest as a fresh copy of a brush has them), `tail` the seven numbers
    /// after the name and colour (the shadow's size; the particles' size, density and deviation;
    /// the blur at the start, in the middle and at the end).
    fn known(kind: u16, fixed: &[(usize, f32)], tail: [f32; 7]) -> Vec<u8> {
        let mut d = vec![0_u8; 0xc4];
        let put = |d: &mut Vec<u8>, at: usize, b: &[u8]| d[at..at + b.len()].copy_from_slice(b);
        put(&mut d, 0x08, &2_u16.to_be_bytes());
        put(&mut d, 0x0a, &kind.to_be_bytes());
        put(&mut d, 0x0c, &10000_u32.to_be_bytes());
        put(&mut d, 0x10, &1_u32.to_be_bytes());
        let fresh =
            [(0x14, 3.0), (0x18, 30.0), (0x24, 1.0), (0x28, 1.0), (0x30, 0.1), (0x34, 1.0), (0x3c, 1.0), (0x54, 1.0)];
        for &(at, v) in fresh.iter().chain(&[(0x88, 1.0), (0x98, 0.3)]).chain(fixed) {
            put(&mut d, at, &f32::to_be_bytes(v));
        }
        put(&mut d, 0x38, &0xa820_021d_u32.to_be_bytes());
        let none = [&16_u32.to_be_bytes()[..], &NO_PICTURE].concat();
        put(&mut d, 0x9c, &none);
        put(&mut d, 0xb0, &none);
        let f32s = |v: &[f32]| v.iter().flat_map(|f| f.to_be_bytes()).collect::<Vec<u8>>();
        // no name of its own, blend 0, white
        d.extend_from_slice(&[0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff]);
        d.extend(f32s(&tail));
        d.extend_from_slice(&none);
        d.extend(f32s(&[0.0; 7]));
        d.extend_from_slice(&0x200_u32.to_be_bytes());
        d.extend(f32s(&[0.0, 0.0, 0.0, 0.689]));
        for _ in 0..2 {
            d.extend_from_slice(&2_u32.to_be_bytes());
            d.extend(f32s(&[0.0, 1.0, 1.0, 0.0]));
        }
        d.extend_from_slice(&[0; 4]);
        d.extend(f32s(&[1.0, 1.0, 0.0, 0.0, 0.0, 0.4, 0.4, 0.0]));
        let length = d.len() as i32 - 8;
        put(&mut d, 0, &BRUSH_CHUNK.to_be_bytes());
        put(&mut d, 4, &length.to_be_bytes());
        d.extend_from_slice(&(-(length + 8)).to_be_bytes());
        d
    }

    /// `known`'s data as a code.
    fn packed(data: &[u8]) -> Vec<u8> {
        [&MAGIC[..], &140100_u32.to_be_bytes(), &miniz_oxide::deflate::compress_to_vec(data, 6)].concat()
    }

    /// A fresh copy's numbers after its name.
    const FRESH_TAIL: [f32; 7] = [0.5, 0.05, 5.0, 0.0, 0.0, 0.0, 0.0];

    #[test]
    fn a_code_of_known_settings_reads_each_as_the_app_set_it() {
        // every control moved, as in the last export of the series: a double brush 5 px thick
        let data = known(
            2,
            &[
                (0x14, 5.0),
                (0x18, 1035.0),
                (0x1c, 1.98),
                (0x20, 1.98),
                (0x24, 1.98),
                (0x28, 1.98),
                (0x34, 0.41),
                (0x3c, -1.53),
                (0x40, 0.8),
                (0x44, 0.6),
                (0x48, 0.41),
                (0x4c, 0.31),
                (0x54, 0.5),
                (0x58, 0.27),
                (0x5c, 0.76),
                (0x60, 0.7),
                (0x64, 0.41),
                (0x68, 0.59),
                (0x6c, 0.31),
                (0x70, 0.5),
                (0x74, 0.7),
                (0x78, -1.15),
                (0x7c, 1.18),
                (0x80, 1.57),
                (0x84, 1.42),
                (0x88, 0.22),
                (0x8c, 216.7),
                (0x90, 0.82),
                (0x94, 0.7),
                (0x98, 5.0),
            ],
            [58.0, 15.4, 51.0, 0.59, 0.31, 0.5, 0.7],
        );
        // read off a picture of its QR code, as the app shares it
        let (w, h, pixels) = picture_of(&[&[&packed(&data)]], 4.0, 4.0, 255, 0);
        let read = read_picture(w, h, &pixels);
        assert_eq!(read.len(), 1);
        let b = &read[0];
        let all =
            |got: &[f32], want: &[f32]| got.len() == want.len() && got.iter().zip(want).all(|(g, w)| near(*g, *w));
        assert_eq!((b.app_version, b.kind, b.id, b.base), (140100, IbisKind::Double, 10000, 1));
        assert!(all(&[b.thickness, b.max_thickness, b.min_thickness], &[5.0, 1035.0, 5.0]));
        assert!(all(&[b.start_thickness, b.end_thickness, b.start_opacity, b.end_opacity], &[1.98; 4]));
        // the slider's opacity and the pattern's
        assert!(near(b.opacity, 0.5) && near(b.pattern_opacity, 0.41), "{} {}", b.opacity, b.pattern_opacity);
        assert!(near(b.pressure_thickness, -1.53) && near(b.pressure_opacity, 0.8));
        // position, thickness, opacity, spacing, angle
        assert!(all(&b.jitter, &[0.27, 0.31, 0.41, 0.76, 0.6]), "{:?}", b.jitter);
        assert!(all(&b.colour_jitter, &[0.7, 0.41, 0.59]), "{:?}", b.colour_jitter);
        assert!(all(&b.blur, &[0.31, 0.5, 0.7]), "{:?}", b.blur);
        assert!(all(&b.water, &[0.31, 0.5, 0.7]));
        assert!(all(&[b.speed_thickness, b.speed_opacity, b.speed_blur], &[-1.15, 1.18, 1.57]));
        assert!(near(b.texture_scale, 0.22) && near(b.texture_angle, 216.7));
        assert!(all(&b.particles, &[15.4, 51.0, 0.59]));
        assert_eq!(b.switches, 0xa820_021d);
        assert_eq!(b.curves, vec![vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0)]; 2]);
    }

    #[test]
    fn each_control_moves_only_its_own_setting() {
        let fresh = read_code(&packed(&known(0, &[], FRESH_TAIL))).unwrap();
        assert!(near(fresh.opacity, 1.0) && near(fresh.pressure_thickness, 1.0) && near(fresh.pressure_opacity, 0.0));
        type Field = fn(&mut IbisBrush) -> &mut f32;
        let fixed: [(usize, Field); 24] = [
            (0x34, |b| &mut b.pattern_opacity),
            (0x3c, |b| &mut b.pressure_thickness),
            (0x40, |b| &mut b.pressure_opacity),
            (0x44, |b| &mut b.jitter[4]),
            (0x48, |b| &mut b.jitter[2]),
            (0x4c, |b| &mut b.jitter[1]),
            (0x54, |b| &mut b.opacity),
            (0x58, |b| &mut b.jitter[0]),
            (0x5c, |b| &mut b.jitter[3]),
            (0x60, |b| &mut b.colour_jitter[0]),
            (0x64, |b| &mut b.colour_jitter[1]),
            (0x68, |b| &mut b.colour_jitter[2]),
            (0x6c, |b| &mut b.water[0]),
            (0x70, |b| &mut b.water[1]),
            (0x74, |b| &mut b.water[2]),
            (0x78, |b| &mut b.speed_thickness),
            (0x7c, |b| &mut b.speed_opacity),
            (0x80, |b| &mut b.speed_blur),
            (0x84, |b| &mut b.pressure_blur),
            (0x88, |b| &mut b.texture_scale),
            (0x8c, |b| &mut b.texture_angle),
            (0x90, |b| &mut b.texture_opacity),
            (0x94, |b| &mut b.texture_moving),
            (0x98, |b| &mut b.min_thickness),
        ];
        let check = |mut moved: IbisBrush, field: Field, what: &str| {
            assert!(near(*field(&mut moved), 0.123), "{what}: {moved:?}");
            *field(&mut moved) = *field(&mut fresh.clone());
            assert_eq!(moved, fresh, "{what} moved another setting");
        };
        for (at, field) in fixed {
            check(read_code(&packed(&known(0, &[(at, 0.123)], FRESH_TAIL))).unwrap(), field, &format!("{at:#x}"));
        }
        let blur: [Field; 3] = [|b| &mut b.blur[0], |b| &mut b.blur[1], |b| &mut b.blur[2]];
        for (k, field) in blur.into_iter().enumerate() {
            let mut tail = FRESH_TAIL;
            tail[4 + k] = 0.123;
            check(read_code(&packed(&known(0, &[], tail))).unwrap(), field, &format!("blur {k}"));
        }
    }

    #[test]
    fn the_numbers_after_the_third_picture_and_version_14_1_s_are_read_where_the_app_keeps_them() {
        let fresh = read_code(&packed(&known(0, &[], FRESH_TAIL))).unwrap();
        assert_eq!((fresh.durations, fresh.fade_lengths, fresh.stabilizer), ([1.0; 2], [0.4; 2], [0.0; 4]));
        assert_eq!((fresh.switches_b, fresh.shadow), (0x200, [0.5, 0.0, 0.0]));
        // after the name (none): blend, colour, the shadow's size, particles and blur, the third
        // picture, then seven numbers and the second word of switches; the curves; a word; 14.1's
        let mut d = known(0, &[], FRESH_TAIL);
        let seven = 0xc6 + 54;
        for (k, v) in [0.7_f32, 0.89, 216.7, 31.0, 0.39, 0.82, 0.25].into_iter().enumerate() {
            d[seven + 4 * k..seven + 4 * k + 4].copy_from_slice(&v.to_be_bytes());
        }
        d[seven + 28..seven + 32].copy_from_slice(&0x0004_8201_u32.to_be_bytes());
        let late = d.len() - 4 - 32;
        let words: [u32; 8] = [
            3.01_f32.to_bits(),
            3.98_f32.to_bits(),
            5.0_f32.to_bits(),
            41,
            60,
            0.6_f32.to_bits(),
            0.8_f32.to_bits(),
            6.0_f32.to_bits(),
        ];
        for (k, w) in words.into_iter().enumerate() {
            d[late + 4 * k..late + 4 * k + 4].copy_from_slice(&w.to_be_bytes());
        }
        let b = read_code(&packed(&d)).unwrap();
        assert!(near(b.blur_degree, 0.7) && near(b.jitter_blur, 0.89), "{b:?}");
        assert!(near(b.shadow[1], 216.7) && near(b.shadow[2], 31.0));
        assert!(near(b.aspect, 0.39) && near(b.dot, 0.82) && near(b.texture_lower_limit, 0.25));
        assert_eq!(b.switches_b, 0x0004_8201);
        assert_eq!(b.durations, [3.01, 3.98]);
        assert_eq!(b.fade_lengths, [0.6, 0.8]);
        // the real-time strengths are whole numbers (41, not a number 41 bits make)
        assert_eq!(b.stabilizer, [5.0, 41.0, 60.0, 6.0]);
    }

    /// An export's settings, a field at a time, for telling exports apart.
    fn fields(b: &IbisBrush) -> Vec<(&'static str, String)> {
        let f = |v: &dyn std::fmt::Debug| format!("{v:?}");
        vec![
            ("kind", f(&b.kind)),
            ("thickness", f(&b.thickness)),
            ("min_thickness", f(&b.min_thickness)),
            ("max_thickness", f(&b.max_thickness)),
            ("opacity", f(&b.opacity)),
            ("start_thickness", f(&b.start_thickness)),
            ("end_thickness", f(&b.end_thickness)),
            ("start_opacity", f(&b.start_opacity)),
            ("end_opacity", f(&b.end_opacity)),
            ("angle", f(&b.angle)),
            ("spacing", f(&b.spacing)),
            ("pattern_opacity", f(&b.pattern_opacity)),
            ("switches", f(&b.switches)),
            ("switches_b", f(&b.switches_b)),
            ("pressure_thickness", f(&b.pressure_thickness)),
            ("pressure_opacity", f(&b.pressure_opacity)),
            ("speed_thickness", f(&b.speed_thickness)),
            ("speed_opacity", f(&b.speed_opacity)),
            ("speed_blur", f(&b.speed_blur)),
            ("pressure_blur", f(&b.pressure_blur)),
            ("jitter", f(&b.jitter)),
            ("colour_jitter", f(&b.colour_jitter)),
            ("blur", f(&b.blur)),
            ("blur_degree", f(&b.blur_degree)),
            ("jitter_blur", f(&b.jitter_blur)),
            ("particles", f(&b.particles)),
            ("water", f(&b.water)),
            ("blend", f(&b.blend)),
            ("colour", f(&b.colour)),
            ("shadow", f(&b.shadow)),
            ("aspect", f(&b.aspect)),
            ("dot", f(&b.dot)),
            ("pictures", f(&(b.pattern, b.texture, b.third_picture))),
            ("texture_scale", f(&b.texture_scale)),
            ("texture_angle", f(&b.texture_angle)),
            ("texture_opacity", f(&b.texture_opacity)),
            ("texture_moving", f(&b.texture_moving)),
            ("texture_lower_limit", f(&b.texture_lower_limit)),
            ("curves", f(&b.curves)),
            ("durations", f(&b.durations)),
            ("fade_lengths", f(&b.fade_lengths)),
            ("stabilizer", f(&b.stabilizer)),
        ]
    }

    /// With `IBIS_KNOWN=<folder>`, exports kept outside the repository (`log.txt` naming each in the
    /// order they were made, `bin/<name>.bin` its code's bytes), made with one control changed at a
    /// time: what changed from each to the next is printed, and must be the fields
    /// `ibis_known_changes.txt` says (the control its name says, and what the app changed with it).
    #[test]
    fn known_exports_move_the_fields_their_controls_are_read_into() {
        let Some(dir) = std::env::var_os("IBIS_KNOWN").map(std::path::PathBuf::from) else { return };
        // in the series' order (a control set again keeps its tag)
        let mut want = include_str!("ibis_known_changes.txt")
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .map(|l| {
                let mut words = l.split_whitespace();
                let tag = words.next().unwrap();
                (tag, words.filter(|w| *w != "-").collect::<Vec<&str>>())
            });
        let log = std::fs::read_to_string(dir.join("log.txt")).unwrap();
        let (mut last, mut read, mut wrong) = (None::<IbisBrush>, 0, Vec::new());
        for line in log.lines() {
            let tag = line.split_whitespace().next().unwrap_or_default();
            let Ok(bytes) = std::fs::read(dir.join("bin").join(format!("{tag}.bin"))) else { continue };
            let b = read_code(&bytes).unwrap_or_else(|| panic!("{tag} doesn't read"));
            read += 1;
            if let Some(prev) = &last {
                let (was, now) = (fields(prev), fields(&b));
                let moved: Vec<(&str, String)> = was
                    .iter()
                    .zip(&now)
                    .filter(|(x, y)| x.1 != y.1)
                    .map(|(x, y)| (x.0, format!("{} {}->{}", x.0, x.1, y.1)))
                    .collect();
                let said: Vec<&str> = moved.iter().map(|m| m.1.as_str()).collect();
                println!("known {tag}: {}", if said.is_empty() { "-".to_owned() } else { said.join(", ") });
                let mut names: Vec<&str> = moved.iter().map(|m| m.0).collect();
                names.sort_unstable();
                let wanted = want.next();
                if wanted.as_ref().is_none_or(|(t, w)| *t != tag || *w != names) {
                    wrong.push(format!("{tag}: {names:?}, not {wanted:?}"));
                }
            }
            last = Some(b);
        }
        println!("known: {read} exports read");
        assert!(read >= 100, "{read}");
        assert!(wrong.is_empty(), "exports moving other fields than their controls': {wrong:#?}");
    }

    #[test]
    fn newer_versions_curves_are_read_the_right_way_up() {
        let b = read(SKETCH_PENCIL);
        assert_eq!(b.curves.len(), 2);
        for c in &b.curves {
            assert_eq!(c, &vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0)]);
        }
        let b = read(SLICED_LINEART);
        assert_eq!(b.curves.len(), 2);
        let bent = b.curves.get(1).unwrap();
        assert_eq!(bent.len(), 3);
        let mid = bent.get(1).unwrap();
        assert!(near(mid.x, 0.429_622) && near(mid.y, 1.0 - 0.391_202));
    }

    #[test]
    fn anything_else_reads_as_none() {
        let good = code(CLOUD);
        assert!(read_code(b"").is_none());
        assert!(read_code(b"https://example.com/brush").is_none());
        // another start, a body cut short, a length that doesn't close the chunk
        let mut other = good.clone();
        other[0] = b'X';
        assert!(read_code(&other).is_none());
        assert!(read_code(&good[..good.len() - 20]).is_none());
        let body = miniz_oxide::inflate::decompress_to_vec(&good[8..]).unwrap();
        let mut wrong = body.clone();
        let n = wrong.len();
        wrong[n - 1] ^= 1;
        let repacked = [&good[..8], &miniz_oxide::deflate::compress_to_vec(&wrong, 6)[..]].concat();
        assert!(read_code(&repacked).is_none());
        // and the same body packed again reads as before
        let same = [&good[..8], &miniz_oxide::deflate::compress_to_vec(&body, 6)[..]].concat();
        assert_eq!(read_code(&same), read_code(&good));
        // every cut of it reads as none or a brush, never stopping
        for n in 0..body.len() {
            let cut = [&good[..8], &miniz_oxide::deflate::compress_to_vec(&body[..n], 6)[..]].concat();
            let _ = read_code(&cut);
        }
    }

    /// A picture of `rows` of codes in `ink` on a `ground`, `module` pixels a module (any size: each
    /// pixel as much ink as it covers), `gap` modules between the codes and round them: its width,
    /// height and grey pixels.
    fn picture_of(rows: &[&[&[u8]]], module: f32, gap: f32, ground: u8, ink: u8) -> (usize, usize, Vec<u8>) {
        let drawn: Vec<Vec<qrcode::QrCode>> = rows
            .iter()
            .map(|r| {
                r.iter().map(|c| qrcode::QrCode::with_error_correction_level(c, qrcode::EcLevel::M).unwrap()).collect()
            })
            .collect();
        let most = drawn.iter().flatten().map(|q| q.width()).max().unwrap() as f32;
        let cell = (most + gap) * module;
        let across = drawn.iter().map(Vec::len).max().unwrap() as f32;
        let (w, h) = (
            (across * cell + gap * module).ceil() as usize,
            (drawn.len() as f32 * cell + gap * module).ceil() as usize,
        );
        let mut pixels = vec![ground; w * h];
        for (r, row) in drawn.iter().enumerate() {
            for (k, q) in row.iter().enumerate() {
                let (left, top) = (gap * module + k as f32 * cell, gap * module + r as f32 * cell);
                let n = q.width();
                let span = n as f32 * module;
                for y in top.floor() as usize..(top + span).ceil() as usize {
                    for x in left.floor() as usize..(left + span).ceil() as usize {
                        // 4 × 4 places in the pixel
                        let dark = (0..16)
                            .filter(|s| {
                                let mx = (x as f32 + ((s % 4) as f32 + 0.5) / 4.0 - left) / module;
                                let my = (y as f32 + ((s / 4) as f32 + 0.5) / 4.0 - top) / module;
                                mx >= 0.0
                                    && my >= 0.0
                                    && (mx as usize) < n
                                    && (my as usize) < n
                                    && q[(mx as usize, my as usize)] == qrcode::Color::Dark
                            })
                            .count() as u32;
                        pixels[y * w + x] = ((u32::from(ground) * (16 - dark) + u32::from(ink) * dark) / 16) as u8;
                    }
                }
            }
        }
        (w, h, pixels)
    }

    fn names_in(w: usize, h: usize, pixels: &[u8]) -> Vec<String> {
        read_picture(w, h, pixels).into_iter().map(|b| b.name).collect()
    }

    #[test]
    fn a_pictures_codes_are_read_by_rows_and_once() {
        let (cloud, eaves, sliced) = (code(CLOUD), code(EAVES), code(SLICED_LINEART));
        let (w, h, pixels) = picture_of(&[&[&cloud, &eaves], &[&sliced, &cloud]], 4.0, 4.0, 236, 20);
        assert_eq!(names_in(w, h, &pixels), ["Cloud", "Eaves leaves \u{1f33f}", "Sliced Lineart"]);
    }

    #[test]
    fn a_code_that_isnt_a_brush_is_passed_over() {
        let (w, h, pixels) = picture_of(&[&[b"https://example.com/", &code(XD_LINE)]], 4.0, 4.0, 255, 20);
        assert_eq!(names_in(w, h, &pixels), ["XD Line"]);
        // and a picture with none, or of no size, has none
        assert!(read_picture(64, 64, &[255; 64 * 64]).is_empty());
        assert!(read_picture(0, 0, &[]).is_empty());
        assert!(read_picture(10, 10, &[0; 50]).is_empty());
    }

    #[test]
    fn light_codes_on_a_darker_ground_are_read() {
        // as the app shares them over a picture: light modules, the ground the picture's
        let (w, h, pixels) = picture_of(&[&[&code(TEARS), &code(MANGA_LINEART)]], 4.0, 4.0, 150, 245);
        assert_eq!(names_in(w, h, &pixels), ["Слёзы", "manga lineart (pen pressure)\u{2728}"]);
    }

    #[test]
    fn codes_of_a_few_pixels_a_module_are_read() {
        // a picture made smaller to share it: under three pixels a module, its edges grey
        let (w, h, pixels) = picture_of(&[&[&code(SKETCH_PENCIL), &code(FLOWERS)]], 2.6, 4.0, 255, 0);
        assert_eq!(names_in(w, h, &pixels), ["Sketch Pencil", "Scattered Flowers \u{1faa8}\u{1f33c}"]);
    }

    #[test]
    fn many_codes_close_together_are_all_read() {
        // two rows of three, two modules apart (the reader alone groups such codes' corner marks
        // wrongly)
        let codes = [CLOUD, XD_LINE, FLOWERS, SKETCH_PENCIL, SLICED_LINEART, UNNAMED].map(code);
        let [a, b, c, d, e, f] = &codes;
        let (w, h, pixels) = picture_of(&[&[a, b, c], &[d, e, f]], 3.0, 2.0, 255, 0);
        assert_eq!(
            names_in(w, h, &pixels),
            ["Cloud", "XD Line", "Scattered Flowers \u{1faa8}\u{1f33c}", "Sketch Pencil", "Sliced Lineart", ""]
        );
    }

    /// Codes in a picture made smaller or larger to post it (from under two pixels a module to
    /// almost four, their edges grey), six to a picture in rows as packs are shared, are each read:
    /// a code's size counted from its corner marks, where the reader alone miscounts it along its
    /// timing marks (#572).
    #[test]
    fn codes_scaled_to_any_size_are_read() {
        let codes = [CLOUD, XD_LINE, FLOWERS, SKETCH_PENCIL, SLICED_LINEART, UNNAMED].map(code);
        let [a, b, c, d, e, f] = &codes;
        let names = ["Cloud", "XD Line", "Scattered Flowers \u{1faa8}\u{1f33c}", "Sketch Pencil", "Sliced Lineart", ""];
        let mut missed = Vec::new();
        for module in [1.7, 1.83, 2.6, 2.8, 3.04, 3.37, 3.7] {
            let (w, h, pixels) = picture_of(&[&[a, b, c], &[d, e, f]], module, 24.0, 255, 0);
            let read = names_in(w, h, &pixels);
            println!("{module} px a module: {} of 6", read.len());
            if read != names {
                missed.push(format!("{module}: {read:?}"));
            }
        }
        assert!(missed.is_empty(), "{missed:?}");
    }

    /// A code's middle blacked out in a picture of `w` pixels a row: rows `top` to `top + high`,
    /// pixels `left` to `left + wide` (its corner marks kept, it can't be read).
    fn blot(pixels: &mut [u8], w: usize, (left, top): (usize, usize), (wide, high): (usize, usize)) {
        for y in top..top + high {
            pixels[y * w + left..y * w + left + wide].fill(0);
        }
    }

    /// A picture's codes that don't come in as brushes are told apart (#572): a code of something
    /// else read is counted as such, and a code whose corner marks show but that can't be read as
    /// one that couldn't be read; the brushes beside them come in.
    #[test]
    fn codes_that_arent_brushes_and_codes_that_cant_be_read_are_counted() {
        let (xd, sketch) = (code(XD_LINE), code(SKETCH_PENCIL));
        let module = 4.0;
        let (w, h, mut pixels) = picture_of(&[&[b"https://example.com/", &xd, &sketch]], module, 4.0, 255, 0);
        // the third code's middle: 14 modules high, right across it
        let n = qrcode::QrCode::with_error_correction_level(&sketch, qrcode::EcLevel::M).unwrap().width();
        let most = [&b"https://example.com/"[..], xd.as_slice(), sketch.as_slice()]
            .iter()
            .map(|c| qrcode::QrCode::with_error_correction_level(c, qrcode::EcLevel::M).unwrap().width())
            .max()
            .unwrap();
        let left = (4.0 * module + 2.0 * (most as f32 + 4.0) * module) as usize;
        let top = (4.0 * module) as usize + (n / 2 - 7) * module as usize;
        let whole = read_picture_codes(w, h, &pixels);
        assert_eq!((whole.brushes.len(), whole.others, whole.unread), (2, 1, 0));
        blot(&mut pixels, w, (left, top), (n * module as usize, 14 * module as usize));
        let read = read_picture_codes(w, h, &pixels);
        let names: Vec<&str> = read.brushes.iter().map(|b| b.name.as_str()).collect();
        assert_eq!((names, read.others, read.unread), (vec!["XD Line"], 1, 1));
        // a picture of nothing has nothing to count
        let none = read_picture_codes(64, 64, &[255; 64 * 64]);
        assert_eq!((none.brushes.len(), none.others, none.unread), (0, 0, 0));
    }

    #[test]
    fn a_large_picture_is_read_smaller() {
        // a code of 6 pixels a module in a picture past the most read whole: read at half size
        let (w, h, small) = picture_of(&[&[&code(TEARS)]], 6.0, 4.0, 250, 20);
        let (big_w, big_h) = (2200, 2000);
        assert!(big_w * big_h > MOST_PIXELS);
        let mut big = vec![250; big_w * big_h];
        for y in 0..h {
            for x in 0..w {
                big[(700 + y) * big_w + 1200 + x] = small[y * w + x];
            }
        }
        assert_eq!(names_in(big_w, big_h, &big), ["Слёзы"]);
    }
}
