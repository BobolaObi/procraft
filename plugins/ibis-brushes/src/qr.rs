//! The QR codes in a picture, read by rows from the top, each once. Codes dark on light and light
//! on dark are read alike; a picture made small to share it is read at twice its size too, a large
//! or noisy one at half its size too.
//!
//! Then each code the picture shows that none of those readings took in is read on its own: its
//! three corner marks are found by a scan of our own (marks no code read covers), and the code is
//! cut out of the picture with a little room round it. The reader groups the corner marks of codes
//! close together wrongly at times (two codes' marks as one code's, the codes then read as none),
//! and a code small in a large picture is read at more of the picture's own size there. Codes whose
//! marks are seen but that still read as nothing are counted, so the import can say so.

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
pub struct Reading {
    pub codes: Vec<Vec<u8>>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub unread: usize,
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

/// The bytes of each QR code in a picture of `width` × `height` grey pixels (0 black, 255 white,
/// rows from the top), by rows from the top, each from the left, a code shown twice once.
pub fn codes(width: usize, height: usize, grey: &[u8]) -> Vec<Vec<u8>> {
    read(width, height, grey).codes
}

/// The QR codes in a picture (see [`codes`]), and how many more it shows that couldn't be read.
pub fn read(width: usize, height: usize, grey: &[u8]) -> Reading {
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
fn look(w: usize, h: usize, mut grey: Vec<u8>) -> Vec<Found> {
    let mut found = Vec::new();
    if w == 0 || h == 0 {
        return found;
    }
    for _ in 0..MOST_LOOKS {
        let mut prepared =
            rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, y| grey.get(y * w + x).copied().unwrap_or(255));
        let mut read: Vec<(Found, [usize; 4])> = Vec::new();
        for grid in prepared.detect_grids() {
            let mut bytes = Vec::new();
            if grid.decode_to(&mut bytes).is_err() {
                continue;
            }
            let xs = grid.bounds.map(|p| p.x.max(0) as f32);
            let ys = grid.bounds.map(|p| p.y.max(0) as f32);
            let (left, right) = (xs.iter().copied().fold(f32::MAX, f32::min), xs.iter().copied().fold(0.0, f32::max));
            let (top, bottom) = (ys.iter().copied().fold(f32::MAX, f32::min), ys.iter().copied().fold(0.0, f32::max));
            let pad = (right - left).max(bottom - top) / 16.0;
            let cover = [left - pad, top - pad, right + pad, bottom + pad].map(|v| v.max(0.0) as usize);
            let middle = (xs.iter().sum::<f32>() / 4.0, ys.iter().sum::<f32>() / 4.0);
            let bounds = [left - pad, top - pad, right + pad, bottom + pad];
            read.push((Found { x: middle.0, y: middle.1, side: bottom - top, bounds, bytes }, cover));
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brush::tests::{code_of, picture_of};
    use crate::format::tests::{FRESH_A, FRESH_B, chunk};

    /// The width of a code drawn of `bytes`, in modules.
    fn modules(bytes: &[u8]) -> usize {
        qrcode::QrCode::with_error_correction_level(bytes, qrcode::EcLevel::M).unwrap().width()
    }

    /// A picture `w` × `h` at `scale` times its size, each pixel the mean of what it covers.
    fn scaled(w: usize, h: usize, px: &[u8], scale: f32) -> (usize, usize, Vec<u8>) {
        let (sw, sh) = ((w as f32 * scale) as usize, (h as f32 * scale) as usize);
        let mut out = vec![0; sw * sh];
        for y in 0..sh {
            for x in 0..sw {
                let (mut sum, mut n) = (0.0, 0.0);
                for sy in 0..4 {
                    for sx in 0..4 {
                        let ox = ((x as f32 + (sx as f32 + 0.5) / 4.0) / scale) as usize;
                        let oy = ((y as f32 + (sy as f32 + 0.5) / 4.0) / scale) as usize;
                        sum += f32::from(px[oy.min(h - 1) * w + ox.min(w - 1)]);
                        n += 1.0;
                    }
                }
                out[y * sw + x] = (sum / n).round() as u8;
            }
        }
        (sw, sh, out)
    }

    /// Codes in a picture made smaller or larger to post it (from under two pixels a module to
    /// almost four, their edges grey), several to a picture, are each read: a code's size counted
    /// from its corner marks, where the reader alone miscounts it along its timing marks (#572).
    #[test]
    fn codes_scaled_to_any_size_are_read() {
        let made: Vec<Vec<u8>> = ["Pen A", "Pen B", "Pen C"]
            .iter()
            .enumerate()
            .map(|(k, name)| code_of(&chunk(k as u16 % 2, name, &[], FRESH_A, FRESH_B)))
            .collect();
        let shown: Vec<&[u8]> = made.iter().map(Vec::as_slice).collect();
        let (w, h, px) = picture_of(&shown, 1);
        let mut missed = Vec::new();
        for scale in [1.7, 1.83, 2.6, 2.8, 3.37, 3.7] {
            let (sw, sh, big) = scaled(w, h, &px, scale);
            let read = codes(sw, sh, &big);
            println!("{scale} px a module: {} of 3", read.len());
            if read != made {
                missed.push(format!("{scale}: {} of 3", read.len()));
            }
        }
        assert!(missed.is_empty(), "{missed:?}");
    }

    /// A picture `w` × `h` turned `degrees` about its middle into one `side` a side, its corners
    /// white, each pixel the picture's at its place (between the four nearest).
    fn turned(w: usize, h: usize, px: &[u8], degrees: f32, side: usize) -> Vec<u8> {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let mut out = vec![255; side * side];
        for y in 0..side {
            for x in 0..side {
                let (dx, dy) = (x as f32 + 0.5 - side as f32 / 2.0, y as f32 + 0.5 - side as f32 / 2.0);
                let (sx, sy) = (cos * dx + sin * dy + w as f32 / 2.0, -sin * dx + cos * dy + h as f32 / 2.0);
                out[y * side + x] = shade_at(px, w, h, sx, sy, false).round() as u8;
            }
        }
        out
    }

    /// A code turned from the picture's rows is sized right by its corner marks, at any turn: their
    /// runs, longer across it than its modules (by up to the square root of two at 45°), counted
    /// as such (#572).
    #[test]
    fn a_turned_code_is_sized_right_by_its_corner_marks() {
        let code = code_of(&chunk(0, "Pen A", &[], FRESH_A, FRESH_B));
        let n = modules(&code);
        let (w, h, px) = picture_of(&[&code], 4);
        let side = (w.max(h) as f32 * 1.5) as usize;
        let mut wrong = Vec::new();
        for degrees in [0.0, 15.0, 30.0, 45.0, 60.0, 90.0, 135.0, 200.0] {
            let picture = turned(w, h, &px, degrees, side);
            let ink = ink(side, side, &picture, false);
            let marks = marks(side, side, &ink);
            let best = threes(&marks)
                .into_iter()
                .map(|t| (timing(&t, side, side, &picture, false), t))
                .max_by(|a, b| a.0.total_cmp(&b.0));
            let sized = best.and_then(|(_, t)| frames(&t).first().map(|f| f.n));
            println!("{degrees}°: {} marks, sized {sized:?} of {n}", marks.len());
            if sized != Some(n) {
                wrong.push(format!("{degrees}°: {sized:?}"));
            }
        }
        assert!(wrong.is_empty(), "{n} modules a side: {wrong:?}");
    }

    /// A code whose corner marks show but that can't be read (its middle blacked out, a band 14
    /// modules high right across it) is counted, beside the code read (#572); a picture of nothing
    /// counts none.
    #[test]
    fn a_code_seen_that_cant_be_read_is_counted() {
        let (a, b) =
            (code_of(&chunk(0, "Pen A", &[], FRESH_A, FRESH_B)), code_of(&chunk(1, "Pen B", &[], FRESH_A, FRESH_B)));
        let module = 4;
        let (w, h, mut px) = picture_of(&[&a, &b], module);
        let whole = read(w, h, &px);
        assert_eq!((whole.codes.len(), whole.unread), (2, 0));
        let (cell, n) = (modules(&a).max(modules(&b)) + 4, modules(&b));
        let (left, top) = ((4 + cell) * module, (4 + n / 2 - 7) * module);
        for y in top..top + 14 * module {
            px[y * w + left..y * w + left + n * module].fill(0);
        }
        let read = read(w, h, &px);
        assert_eq!((read.codes, read.unread), (vec![a], 1));
        assert_eq!(super::read(64, 64, &[255; 64 * 64]).unread, 0);
    }
}
