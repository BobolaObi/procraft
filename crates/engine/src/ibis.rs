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
//! What each number is was worked out from brushes users shared, the names and defaults from the
//! app's own manual; where the samples leave room for doubt the field says so.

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
    /// Its opacity, 0 to 1.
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
    /// Each stamp's opacity, as a share of the brush's (its pattern opacity; likely).
    pub pattern_opacity: f32,
    /// Its on/off settings, a bit each; which bit is which the shared brushes don't tell.
    pub switches: u32,
    /// How far pen pressure sets its thickness and its opacity (-2 to 2; likely: brushes named
    /// for pen pressure have the thickness's, copies of the app's dip pen the opacity's).
    pub pressure_thickness: f32,
    pub pressure_opacity: f32,
    /// How far speed sets its thickness (below 0 thinner when faster; a guess: most brushes
    /// made for line art have it below 0), its opacity and its blur.
    pub speed_thickness: f32,
    pub speed_opacity: f32,
    pub speed_blur: f32,
    /// Each stamp's jitter: its position (in thicknesses), thickness, opacity, spacing and angle.
    /// The position's is likely (brushes named "scattered" and "star" have most); the rest guesses.
    pub jitter: [f32; 5],
    /// Each stamp's colour jitter: hue, saturation, brightness (a guess).
    pub colour_jitter: [f32; 3],
    /// Scattered particles: their size (a share of the thickness), how many, and how far they lean
    /// in or out (-1 to 1).
    pub particles: [f32; 3],
    /// The water type's colour mix, wetness and dragging (a guess).
    pub water: [f32; 3],
    /// Its blend mode, by the app's number (0 normal).
    pub blend: u16,
    /// A colour it keeps (red, green, blue, alpha): the double type's second colour.
    pub colour: [u8; 4],
    /// The MD5 of its pattern's pixels; none for the base brush's own.
    pub pattern: Option<[u8; 16]>,
    /// The MD5 of its texture's pixels (likely); none for no texture.
    pub texture: Option<[u8; 16]>,
    /// The MD5 of a third picture's pixels (its blur shape?); none for none.
    pub third_picture: Option<[u8; 16]>,
    /// The texture's scale (1 the picture's own size) and angle (degrees).
    pub texture_scale: f32,
    pub texture_angle: f32,
    /// Curves newer versions keep (from 14.0, two: likely pressure's on the thickness and on the
    /// opacity), each from (0, 0) to (1, 1) as they leave them.
    pub curves: Vec<Vec<Vec2>>,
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

/// The most pixels a picture is read at: a larger one is read at half size (as often as it takes;
/// a code shared in a picture that large is large in it).
const MOST_PIXELS: usize = 4 << 20;
/// A picture of up to this many pixels is read at twice its size as well: a code of a few pixels a
/// module (in a picture made smaller to share it) is found there.
const MOST_DOUBLED: usize = 5 << 18;
/// A picture whose shorter side is at least this is read at half its size as well: a code seen
/// through noise (a photo, a picture sent on and on) may be read where it is smoothed.
const LEAST_HALVED: usize = 600;
/// The most times a look reads a picture again, the codes it has read covered over.
const MOST_LOOKS: usize = 16;

/// The brushes in a picture's QR codes, by rows from the top, a code shown twice once: `grey` is its
/// pixels' lightness, a row at a time from the top (0 black, 255 white). Codes dark on light and
/// light on dark are read alike; codes that aren't ibisPaint brushes are passed over.
pub fn read_picture(width: usize, height: usize, grey: &[u8]) -> Vec<IbisBrush> {
    if width == 0 || height == 0 || width.checked_mul(height).is_none_or(|n| grey.len() < n) {
        return Vec::new();
    }
    let (mut w, mut h, mut pixels) = (width, height, grey.get(..width * height).unwrap_or_default().to_vec());
    // picture pixels to each read
    let mut unit = 1.0;
    while w.saturating_mul(h) > MOST_PIXELS {
        (w, h, pixels) = halved(w, h, &pixels);
        unit *= 2.0;
    }
    let mut found: Vec<Found> = Vec::new();
    for light_on_dark in [false, true] {
        let seen = if light_on_dark { pixels.iter().map(|v| 255 - v).collect() } else { pixels.clone() };
        join(&mut found, look(w, h, seen.clone()), unit);
        if w * h <= MOST_DOUBLED {
            let (dw, dh, doubled) = doubled(w, h, &seen);
            join(&mut found, look(dw, dh, doubled), unit / 2.0);
        }
        if w.min(h) >= LEAST_HALVED {
            let (hw, hh, halved) = halved(w, h, &seen);
            join(&mut found, look(hw, hh, halved), unit * 2.0);
        }
    }
    // in rows from the top, each from the left: a code is in the row of the one above it while its
    // middle is lower by less than half the larger of the two
    found.sort_by(|a, b| a.y.total_cmp(&b.y));
    let mut rows: Vec<Vec<Found>> = Vec::new();
    for code in found {
        match rows.last_mut() {
            Some(row) if row.first().is_some_and(|f| code.y - f.y < f.side.max(code.side) / 2.0) => row.push(code),
            _ => rows.push(vec![code]),
        }
    }
    rows.into_iter()
        .flat_map(|mut row| {
            row.sort_by(|a, b| a.x.total_cmp(&b.x));
            row
        })
        .filter_map(|c| read_code(&c.bytes))
        .collect()
}

/// A QR code found in a picture: its middle and its height (picture pixels), and its bytes.
struct Found {
    x: f32,
    y: f32,
    side: f32,
    bytes: Vec<u8>,
}

/// Adds to `found` the codes one look read that it doesn't hold, read at `unit` picture pixels a
/// pixel.
fn join(found: &mut Vec<Found>, read: Vec<Found>, unit: f32) {
    for c in read {
        if !found.iter().any(|f| f.bytes == c.bytes) {
            found.push(Found { x: c.x * unit, y: c.y * unit, side: c.side * unit, bytes: c.bytes });
        }
    }
}

/// Every QR code a look at a picture of `w` × `h` grey pixels reads (codes dark on light). The
/// reader groups the corner marks of codes close together wrongly at times, so the picture is read
/// again with the codes read covered over (then their marks are gone), until a reading adds none.
/// The reader is another's: what it might stop on, in a picture made to stop it, reads as none.
fn look(w: usize, h: usize, mut grey: Vec<u8>) -> Vec<Found> {
    let mut found = Vec::new();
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
                read.push((Found { x: middle.0, y: middle.1, side: bottom - top, bytes }, cover));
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

/// A picture at twice its size, each pixel between the four nearest of its own.
fn doubled(w: usize, h: usize, grey: &[u8]) -> (usize, usize, Vec<u8>) {
    let at = |x: usize, y: usize| u32::from(grey.get(y.min(h - 1) * w + x.min(w - 1)).copied().unwrap_or(255));
    let mut out = Vec::with_capacity(4 * w * h);
    for y in 0..2 * h {
        // each pixel a quarter of the way from its own towards the next, up or down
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
    let [thickness, max_thickness, start_thickness, end_thickness, start_opacity, end_opacity, angle, spacing, opacity] =
        r.f32s::<9>()?;
    let switches = r.u32()?;
    // 24 numbers: pressure, jitter, water, speed, texture, the least thickness
    let n = r.f32s::<24>()?;
    let at = |i: usize| n.get(i).copied().unwrap_or(0.0);
    let pattern = r.digest()?;
    let texture = r.digest()?;
    let name = r.text()?;
    let blend = r.u16()?;
    let colour = r.u32()?.to_be_bytes();
    let [_, particle_size, particle_count, particle_lean] = r.f32s::<4>()?;
    let colour_jitter = r.f32s::<3>()?;
    let third_picture = r.digest()?;
    // seven numbers and a word of switches more; 16 bytes from 13.0; then the curves, from 14.0
    r.f32s::<8>()?;
    let _ = r.bytes(16);
    let mut curves = Vec::new();
    for _ in 0..2 {
        match r.curve() {
            Some(c) => curves.push(c),
            None => break,
        }
    }
    Some(IbisBrush {
        app_version,
        kind,
        id,
        base,
        name,
        thickness,
        min_thickness: at(23),
        max_thickness,
        opacity,
        start_thickness,
        end_thickness,
        start_opacity,
        end_opacity,
        angle,
        spacing,
        pattern_opacity: at(6),
        switches,
        pressure_thickness: at(1),
        pressure_opacity: at(0),
        speed_thickness: at(15),
        speed_opacity: at(16),
        speed_blur: at(17),
        jitter: [at(7), at(8), at(9), at(10), at(11)],
        colour_jitter,
        particles: [particle_size, particle_count, particle_lean],
        water: [at(12), at(13), at(14)],
        blend,
        colour,
        pattern,
        texture,
        third_picture,
        texture_scale: at(19),
        texture_angle: at(20),
        curves,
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
        assert!(near(b.jitter[0], 0.36) && near(b.jitter[1], 0.4));
        assert_eq!(b.switches, 0xa820_1095);
        assert_eq!(b.blend, 0);
        assert_eq!(b.colour, [255; 4]);
        assert!(b.pattern.is_some() && b.texture.is_none() && b.third_picture.is_none());
        assert!(b.curves.is_empty());

        let b = read(SKETCH_PENCIL);
        assert_eq!(b.app_version, 140002);
        assert_eq!(b.name, "Sketch Pencil");
        assert!(near(b.thickness, 10.4) && near(b.min_thickness, 0.3) && near(b.opacity, 0.5));
        assert!(near(b.start_thickness, 0.36) && near(b.end_thickness, 0.0) && near(b.end_opacity, 0.01));
        assert!(near(b.pressure_opacity, 0.5));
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
        assert!(near(b.thickness, 20.0) && near(b.start_opacity, 0.01) && near(b.opacity, 0.6));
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
    fn pressure_speed_and_scatter_come_where_the_brushes_named_for_them_have_them() {
        let manga = read(MANGA_LINEART);
        assert!(near(manga.pressure_thickness, 1.0) && near(manga.pressure_opacity, 0.0));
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
