//! What an artwork's undo history is made of as it is kept with it, and how its pixels are packed:
//! quickly in memory ([`Pixels::pack`]), small for the storage ([`Small`]).

use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::document::{Document, LayerId};

/// Packed pixels, by their first byte: an [`crate::applz4`] stream (it begins `bv4`), a region kept
/// small ([`SMALL`], see [`Small`]), or bytes deflated ([`BYTES`]). Shared while an artwork saves and
/// when it is opened.
#[derive(Clone)]
pub struct Pixels(pub Arc<Vec<u8>>);

/// The first byte of a region packed by [`Small::pack`], and of bytes packed by [`Pixels::bytes`].
const SMALL: u8 = 1;
const BYTES: u8 = 2;

/// How hard bytes are deflated.
const LEVEL: u8 = 1;

/// A region's pixels unpacked: its rows (premultiplied RGBA8, without padding), and the rectangles
/// (`x, y, width, height` in it) to take from the layer as it is instead, clear in the rows.
pub struct Unpacked {
    pub rows: Vec<u8>,
    pub as_it_is: Vec<[u32; 4]>,
}

impl Pixels {
    pub fn pack(bytes: &[u8]) -> Self {
        Self(Arc::new(crate::applz4::encode(bytes)))
    }

    /// `bytes` (a selection's coverage, say) deflated.
    pub fn bytes(bytes: &[u8]) -> Self {
        let mut out = vec![BYTES];
        out.extend(miniz_oxide::deflate::compress_to_vec(bytes, LEVEL));
        Self(Arc::new(out))
    }

    /// Whether they are a region `width` × `height`'s.
    pub fn fits(&self, width: u32, height: u32) -> bool {
        match Head::read(&self.0) {
            Some((head, _)) => (head.width, head.height) == (width, height),
            None => {
                let len = width as usize * height as usize * 4;
                crate::applz4::decoded_size(&self.0, len) == Some(len)
            }
        }
    }

    /// Whether they are a region packed by [`Small::pack`].
    pub fn is_small(&self) -> bool {
        self.0.first() == Some(&SMALL)
    }

    /// Whether they are kept only where they differ from what the layer has as they are put back.
    pub fn leans(&self) -> bool {
        Head::read(&self.0).is_some_and(|(head, _)| head.leans)
    }

    /// The `len` bytes packed; none if they are damaged, not as many, or lean on the layer.
    pub fn unpack(&self, len: usize) -> Option<Vec<u8>> {
        match self.0.split_first()? {
            (&SMALL, _) => {
                let (head, _) = Head::read(&self.0)?;
                // (a damaged one may say it is huge: nothing is made for it)
                let says = u64::from(head.width).checked_mul(u64::from(head.height))?.checked_mul(4)?;
                if says != len as u64 {
                    return None;
                }
                self.region(head.width, head.height).filter(|r| r.as_it_is.is_empty()).map(|r| r.rows)
            }
            (&BYTES, packed) => miniz_oxide::inflate::decompress_to_vec_with_limit(packed, len).ok(),
            _ => crate::applz4::decode(&self.0, len),
        }
        .filter(|bytes| bytes.len() == len)
    }

    /// The region `width` × `height` packed; none if it is damaged or another size.
    pub fn region(&self, width: u32, height: u32) -> Option<Unpacked> {
        let Some((head, packed)) = Head::read(&self.0) else {
            let rows = self.unpack(width as usize * height as usize * 4)?;
            return Some(Unpacked { rows, as_it_is: Vec::new() });
        };
        if (head.width, head.height) != (width, height) {
            return None;
        }
        let row = width as usize * 4;
        let len = row.checked_mul(height as usize)?;
        let tile = head.tile as usize;
        let columns = (width as usize).div_ceil(tile);
        let tiles = columns.checked_mul((height as usize).div_ceil(tile))?;
        let data = miniz_oxide::inflate::decompress_to_vec_with_limit(packed, tiles.checked_add(len)?).ok()?;
        let (classes, mut stored) = data.split_at_checked(tiles)?;
        let mut rows = vec![0; len];
        for [x, y, w, h] in rects(classes, STORED, columns, head.tile, (width, height)) {
            let (from, wide) = (x as usize * 4, w as usize * 4);
            let mut above: Vec<u8> = Vec::new();
            for y in y..y + h {
                let (line, rest) = stored.split_at_checked(wide)?;
                stored = rest;
                let start = y as usize * row + from;
                let out = rows.get_mut(start..start + wide)?;
                out.copy_from_slice(line);
                head.filter.undo(out, &above);
                above.clear();
                above.extend_from_slice(out);
            }
        }
        let as_it_is = rects(classes, AS_IT_IS, columns, head.tile, (width, height));
        // (all it holds used, and what it says of leaning on the layer as it is)
        (stored.is_empty() && head.leans != as_it_is.is_empty()).then_some(Unpacked { rows, as_it_is })
    }
}

/// What a packed region begins with ([`Head::BYTES`] of it, its size little-endian).
#[derive(Clone, Copy)]
struct Head {
    tile: u32,
    filter: Filter,
    leans: bool,
    width: u32,
    height: u32,
}

impl Head {
    const BYTES: usize = 12;

    fn write(self) -> [u8; Self::BYTES] {
        let [w0, w1, w2, w3] = self.width.to_le_bytes();
        let [h0, h1, h2, h3] = self.height.to_le_bytes();
        [SMALL, self.tile as u8, self.filter as u8, u8::from(self.leans), w0, w1, w2, w3, h0, h1, h2, h3]
    }

    /// Read, with what follows it; none for anything else packed, or one that doesn't hold up.
    fn read(bytes: &[u8]) -> Option<(Head, &[u8])> {
        let (&[kind, tile, filter, leans, w0, w1, w2, w3, h0, h1, h2, h3], rest) = bytes.split_first_chunk()?;
        let filter = [Filter::None, Filter::Left, Filter::Above].into_iter().find(|f| *f as u8 == filter)?;
        let (width, height) = (u32::from_le_bytes([w0, w1, w2, w3]), u32::from_le_bytes([h0, h1, h2, h3]));
        let holds_up = kind == SMALL && TILES.contains(&u32::from(tile)) && leans <= 1 && width > 0 && height > 0;
        holds_up.then_some((Head { tile: u32::from(tile), filter, leans: leans == 1, width, height }, rest))
    }
}

/// How rows are written so that they pack smaller: as they are, or each byte less the one of the
/// pixel before it or above it (the first row's: before it).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Filter {
    None = 0,
    Left = 1,
    Above = 2,
}

impl Filter {
    /// `line` filtered, appended to `out`; `above`, the row before it as it is (empty before the
    /// first).
    fn apply(self, line: &[u8], above: &[u8], out: &mut Vec<u8>) {
        match self {
            Filter::None => out.extend_from_slice(line),
            Filter::Above if above.len() == line.len() => {
                out.extend(line.iter().zip(above).map(|(v, a)| v.wrapping_sub(*a)));
            }
            Filter::Left | Filter::Above => {
                let (first, rest) = line.split_at(line.len().min(4));
                out.extend_from_slice(first);
                out.extend(rest.iter().zip(line).map(|(v, b)| v.wrapping_sub(*b)));
            }
        }
    }

    /// A filtered `line` as it was, in place.
    fn undo(self, line: &mut [u8], above: &[u8]) {
        match self {
            Filter::None => {}
            Filter::Above if above.len() == line.len() => {
                for (v, a) in line.iter_mut().zip(above) {
                    *v = v.wrapping_add(*a);
                }
            }
            Filter::Left | Filter::Above => {
                let mut before = [0u8; 4];
                for pixel in line.as_chunks_mut::<4>().0 {
                    for (v, b) in pixel.iter_mut().zip(before) {
                        *v = v.wrapping_add(b);
                    }
                    before = *pixel;
                }
            }
        }
    }
}

/// The sides of the tiles a region is sorted in: the smallest of them that leaves few enough
/// rectangles to take from the layer ([`RECTS_MOST`], each a copy on the GPU as the step is undone).
const TILES: [u32; 4] = [8, 16, 32, 64];
const RECTS_MOST: usize = 512;

/// What a tile is: kept, clear, or as the layer has it when the pixels are put back.
const STORED: u8 = 0;
const CLEAR: u8 = 1;
const AS_IT_IS: u8 = 2;

/// A layer's rows as they will be when a region's pixels are put back, from the region's top left
/// corner, each `stride` bytes after the one before.
#[derive(Clone, Copy)]
pub struct Rows<'a> {
    pub data: &'a [u8],
    pub stride: usize,
}

/// A region's pixels sorted for the storage, to be packed on any thread ([`Small::pack`]): in tiles,
/// those that are clear and those that are as the layer has them when the pixels are put back only
/// noted, the rest kept. A pencil's line across a sketch changes little of the rectangle it is in,
/// and what it doesn't change needn't be kept with each step.
pub struct Small {
    head: Head,
    classes: Vec<u8>,
    kept: Vec<[u32; 4]>,
    /// The rows of each rectangle kept, one rectangle after another.
    stored: Vec<u8>,
}

impl Small {
    /// `pixels` (premultiplied RGBA8, rows `width` pixels long), leaning on what the layer has when
    /// they are put back where that is known (`now`). None for pixels that aren't whole rows.
    pub fn of(pixels: &[u8], width: u32, now: Option<Rows<'_>>) -> Option<Small> {
        let row = width as usize * 4;
        let rows = pixels.len().checked_div(row)?;
        if rows == 0 || rows * row != pixels.len() {
            return None;
        }
        let size = (width, u32::try_from(rows).ok()?);
        let mut tile = TILES[0];
        let mut columns = width.div_ceil(tile) as usize;
        let mut flags = flags_of(pixels, row, columns, tile as usize, now);
        let classes = loop {
            // (a tile both: clear, which leans on nothing)
            let classes: Vec<u8> = flags
                .iter()
                .map(|f| match f {
                    f if f & CLEAR != 0 => CLEAR,
                    f if f & AS_IT_IS != 0 => AS_IT_IS,
                    _ => STORED,
                })
                .collect();
            let last = TILES.last() == Some(&tile);
            if last || rects(&classes, AS_IT_IS, columns, tile, size).len() <= RECTS_MOST {
                break classes;
            }
            (flags, columns) = twice_the_tile(&flags, columns);
            tile *= 2;
        };
        let kept = rects(&classes, STORED, columns, tile, size);
        let mut stored = Vec::with_capacity(kept.iter().map(|[_, _, w, h]| *w as usize * *h as usize * 4).sum());
        for &[x, y, w, h] in &kept {
            for y in y..y + h {
                let start = y as usize * row + x as usize * 4;
                stored.extend_from_slice(pixels.get(start..start + w as usize * 4)?);
            }
        }
        let leans = classes.contains(&AS_IT_IS);
        Some(Small {
            head: Head { tile, filter: Filter::None, leans, width: size.0, height: size.1 },
            classes,
            kept,
            stored,
        })
    }

    /// What it keeps before it is packed, bytes.
    pub fn bytes(&self) -> usize {
        self.stored.len()
    }

    /// Packed.
    pub fn pack(&self) -> Pixels {
        let mut head = self.head;
        head.filter = self.best_filter();
        let mut data = Vec::with_capacity(self.classes.len() + self.stored.len());
        data.extend_from_slice(&self.classes);
        self.filtered(head.filter, usize::MAX, &mut data);
        let mut out = head.write().to_vec();
        out.extend(miniz_oxide::deflate::compress_to_vec(&data, LEVEL));
        Pixels(Arc::new(out))
    }

    /// The rows kept, filtered, appended to `out` until that is `most` bytes or more.
    fn filtered(&self, filter: Filter, most: usize, out: &mut Vec<u8>) {
        let mut rest = self.stored.as_slice();
        for &[_, _, w, h] in &self.kept {
            let Some((rows, after)) = rest.split_at_checked(w as usize * h as usize * 4) else { return };
            rest = after;
            let mut above: &[u8] = &[];
            for line in rows.chunks_exact(w as usize * 4) {
                if out.len() >= most {
                    return;
                }
                filter.apply(line, above, out);
                above = line;
            }
        }
    }

    /// The filter a sample of the rows kept packs smallest with.
    fn best_filter(&self) -> Filter {
        const SAMPLE: usize = 64 << 10;
        let packed = |filter: Filter| {
            let mut sample = Vec::with_capacity(SAMPLE.min(self.stored.len()) + (self.head.width as usize * 4));
            self.filtered(filter, SAMPLE, &mut sample);
            miniz_oxide::deflate::compress_to_vec(&sample, LEVEL).len()
        };
        [Filter::None, Filter::Left, Filter::Above].into_iter().min_by_key(|f| packed(*f)).unwrap_or(Filter::None)
    }
}

/// For each of the tiles, `columns` a row, of `pixels` (rows `row` bytes long): whether it is clear
/// ([`CLEAR`]) and whether it is as `now` has it ([`AS_IT_IS`]).
fn flags_of(pixels: &[u8], row: usize, columns: usize, tile: usize, now: Option<Rows<'_>>) -> Vec<u8> {
    let rows = pixels.len() / row.max(1);
    let mut flags = vec![CLEAR | AS_IT_IS; columns * rows.div_ceil(tile)];
    for (y, line) in pixels.chunks_exact(row).enumerate() {
        let start = y / tile * columns;
        let Some(flags) = flags.get_mut(start..start + columns) else { break };
        for (f, part) in flags.iter_mut().zip(line.chunks(tile * 4)) {
            if *f & CLEAR != 0 && part.iter().fold(0, |all, v| all | v) != 0 {
                *f &= !CLEAR;
            }
        }
        match now.and_then(|n| n.data.get(y * n.stride..)?.get(..row)) {
            Some(there) => {
                for ((f, part), there) in flags.iter_mut().zip(line.chunks(tile * 4)).zip(there.chunks(tile * 4)) {
                    if *f & AS_IT_IS != 0 && part != there {
                        *f &= !AS_IT_IS;
                    }
                }
            }
            None => flags.iter_mut().for_each(|f| *f &= !AS_IT_IS),
        }
    }
    flags
}

/// `flags`, `columns` a row, of tiles twice as wide and high: what all four of a tile's are; and how
/// many of them a row.
fn twice_the_tile(flags: &[u8], columns: usize) -> (Vec<u8>, usize) {
    let wide = columns.div_ceil(2);
    let rows = flags.len() / columns.max(1);
    let mut out = vec![CLEAR | AS_IT_IS; wide * rows.div_ceil(2)];
    for (r, line) in flags.chunks(columns.max(1)).enumerate() {
        for (f, pair) in out.iter_mut().skip(r / 2 * wide).zip(line.chunks(2)) {
            pair.iter().for_each(|p| *f &= p);
        }
    }
    (out, wide)
}

/// Where the tiles of `class` are in a region `width` × `height`, as rectangles in pixels, top to
/// bottom: each a run of them in a row, with the rows under it that have the same run.
fn rects(classes: &[u8], class: u8, columns: usize, tile: u32, (width, height): (u32, u32)) -> Vec<[u32; 4]> {
    let mut out: Vec<[u32; 4]> = Vec::new();
    // those the row above ends, by their places in `out`
    let mut above = 0..0;
    for (r, line) in classes.chunks(columns.max(1)).enumerate() {
        let y = r as u32 * tile;
        let high = tile.min(height.saturating_sub(y));
        let mut here: Vec<[u32; 4]> = Vec::new();
        let mut x = 0;
        for run in line.chunk_by(|a, b| a == b) {
            let wide = (run.len() as u32 * tile).min(width.saturating_sub(x));
            if run.first() == Some(&class) {
                here.push([x, y, wide, high]);
            }
            x += wide;
        }
        // the row's runs the same as those above it: those go on down
        let same = |a: &[u32; 4], b: &[u32; 4]| (a[0], a[2]) == (b[0], b[2]);
        let goes_on = out
            .get(above.clone())
            .is_some_and(|above| above.len() == here.len() && above.iter().zip(&here).all(|(a, b)| same(a, b)));
        if goes_on {
            out.get_mut(above.clone()).into_iter().flatten().for_each(|r| r[3] += high);
        } else {
            above = out.len()..out.len() + here.len();
            out.extend(here);
        }
    }
    out
}

/// As `history.json` had them (see `project/history_file.rs` in the core).
impl Serialize for Pixels {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        (crate::zip::crc32(&self.0), crate::base64::encode(&self.0)).serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Pixels {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let (checksum, text) = <(u32, std::borrow::Cow<'_, str>)>::deserialize(deserializer)?;
        crate::base64::decode(&text)
            .filter(|bytes| crate::zip::crc32(bytes) == checksum)
            .map(|bytes| Self(Arc::new(bytes)))
            .ok_or_else(|| serde::de::Error::custom("invalid history pixels"))
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Region<P = Pixels> {
    pub layer: LayerId,
    pub rect: [i32; 4],
    pub pixels: P,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Store {
    pub kind: u32,
    pub planes: Vec<LayerId>,
}

#[derive(Clone, Deserialize, Serialize)]
pub enum Selection<P = Pixels> {
    Clear,
    Mask(P),
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Step<P = Pixels> {
    pub made: u64,
    pub name: Option<String>,
    pub doc: Option<Box<Document>>,
    pub pixels: Vec<Region<P>>,
    pub selection: Option<Selection<P>>,
    pub flip: Option<(Vec<LayerId>, bool)>,
    pub stores: Vec<(LayerId, Option<Store>)>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct History<P = Pixels> {
    pub steps_made: u64,
    pub undo: Vec<Step<P>>,
    pub redo: Vec<Step<P>>,
    pub selection: Option<P>,
    pub layers: Vec<(LayerId, P)>,
    pub stores: Vec<(LayerId, Store)>,
    pub next_plane: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A layer `w` × `h` with soft dots and grain on it, the rest clear; the same each time.
    fn painted(w: usize, h: usize, dots: usize) -> Vec<u8> {
        let mut px = vec![0u8; w * h * 4];
        let mut dice = 7u32;
        let mut roll = |most: usize| {
            dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (dice >> 8) as usize % most.max(1)
        };
        for k in 0..dots {
            let (cx, cy, r) = (roll(w), roll(h), 3 + roll(w / 8 + 1));
            for y in cy.saturating_sub(r)..(cy + r).min(h) {
                for x in cx.saturating_sub(r)..(cx + r).min(w) {
                    let d = x.abs_diff(cx).pow(2) + y.abs_diff(cy).pow(2);
                    if d < r * r {
                        let a = (255 - d * 255 / (r * r)).min(255) as u8;
                        let i = (y * w + x) * 4;
                        px[i..i + 4].copy_from_slice(&[a / 2, a / (1 + k as u8 % 4), roll(8) as u8 % a.max(1), a]);
                    }
                }
            }
        }
        px
    }

    /// What `small` packs to as a layer that has `now` there puts it back.
    fn put_back(small: &Small, now: &[u8], w: usize, h: usize) -> Vec<u8> {
        let region = small.pack().region(w as u32, h as u32).unwrap();
        let mut out = region.rows;
        for [x, y, rw, rh] in region.as_it_is {
            for y in y as usize..(y + rh) as usize {
                let at = (y * w + x as usize) * 4..(y * w + (x + rw) as usize) * 4;
                assert!(out[at.clone()].iter().all(|v| *v == 0), "clear where the layer is taken");
                out[at.clone()].copy_from_slice(&now[at]);
            }
        }
        out
    }

    #[test]
    fn a_region_packed_small_comes_back_exactly_alone_and_leaning_on_the_layer() {
        for (w, h, dots) in [(1, 1, 1), (7, 5, 2), (64, 64, 0), (97, 41, 5), (300, 211, 30), (1111, 90, 60)] {
            let before = painted(w, h, dots);
            let alone = Small::of(&before, w as u32, None).unwrap();
            let packed = alone.pack();
            assert!(!packed.leans() && packed.fits(w as u32, h as u32) && !packed.fits(w as u32 + 1, h as u32));
            assert!(packed.unpack(before.len()).unwrap() == before, "{w}x{h} alone");
            assert!(packed.unpack(before.len() - 4).is_none());
            // the layer painted on since: a line across it
            let mut now = before.clone();
            for x in 0..w {
                let i = ((x * h / w) * w + x) * 4;
                now[i..i + 4].copy_from_slice(&[9, 8, 7, 255]);
            }
            let leaning = Small::of(&before, w as u32, Some(Rows { data: &now, stride: w * 4 })).unwrap();
            assert!(put_back(&leaning, &now, w, h) == before, "{w}x{h} leaning");
            assert!(leaning.bytes() <= alone.bytes());
            let packed = leaning.pack();
            if packed.leans() {
                assert!(packed.unpack(before.len()).is_none(), "nothing to lean on");
            }
        }
    }

    #[test]
    fn what_the_layer_has_already_is_not_kept() {
        let (w, h) = (800, 600);
        let before = painted(w, h, 120);
        let mut now = before.clone();
        for x in 0..w {
            let i = ((x / 2 + 40) * w + x) * 4;
            now[i..i + 4].copy_from_slice(&[0, 0, 0, 255]);
        }
        let alone = Small::of(&before, w as u32, None).unwrap().pack();
        let leaning = Small::of(&before, w as u32, Some(Rows { data: &now, stride: w * 4 })).unwrap().pack();
        println!(
            "a line across a painted region: {} bytes as main packs it, {} small, {} leaning on the layer",
            Pixels::pack(&before).0.len(),
            alone.0.len(),
            leaning.0.len()
        );
        assert!(leaning.leans() && leaning.0.len() * 8 < alone.0.len());
        // nothing changed, nothing kept; a clear region, next to nothing
        let same = Small::of(&before, w as u32, Some(Rows { data: &before, stride: w * 4 })).unwrap();
        assert_eq!(same.bytes(), 0);
        assert!(same.pack().0.len() < 2000, "{}", same.pack().0.len());
        let clear = Small::of(&vec![0; w * h * 4], w as u32, None).unwrap();
        assert!(clear.bytes() == 0 && !clear.pack().leans());
    }

    /// However scattered what changed is, the rectangles the GPU copies as the step is undone are few.
    #[test]
    fn the_rectangles_to_take_from_the_layer_are_few() {
        let (w, h) = (1600, 1200);
        let before = vec![200u8; w * h * 4];
        let mut now = before.clone();
        for y in (0..h).step_by(24) {
            for x in (0..w).step_by(24) {
                now[(y * w + x) * 4] = 0;
            }
        }
        let small = Small::of(&before, w as u32, Some(Rows { data: &now, stride: w * 4 })).unwrap();
        let region = small.pack().region(w as u32, h as u32).unwrap();
        assert!(region.as_it_is.len() <= RECTS_MOST, "{}", region.as_it_is.len());
        assert!(put_back(&small, &now, w, h) == before);
    }

    #[test]
    fn packed_pixels_that_are_damaged_are_none_and_never_wrong_in_size() {
        let (w, h) = (120, 77);
        let before = painted(w, h, 20);
        let good = Small::of(&before, w as u32, None).unwrap().pack();
        for cut in [0, 1, 5, 11, 12, 13, 40, good.0.len() - 1] {
            let cut = Pixels(Arc::new(good.0[..cut].to_vec()));
            assert!(cut.region(w as u32, h as u32).is_none() && cut.unpack(before.len()).is_none());
        }
        for at in 0..good.0.len().min(400) {
            let mut bytes = good.0.to_vec();
            bytes[at] ^= 0x55;
            let damaged = Pixels(Arc::new(bytes));
            if let Some(region) = damaged.region(w as u32, h as u32) {
                assert_eq!(region.rows.len(), before.len());
                let within = |[x, y, rw, rh]: &[u32; 4]| x + rw <= w as u32 && y + rh <= h as u32;
                assert!(region.as_it_is.iter().all(within));
            }
        }
        // a region said to be huge takes no room before it is checked against the one asked for
        let mut huge = good.0.to_vec();
        huge[4..12].fill(0xFF);
        assert!(!Pixels(Arc::new(huge.clone())).fits(w as u32, h as u32));
        assert!(Pixels(Arc::new(huge)).unpack(before.len()).is_none());
        let coverage: Vec<u8> = (0..5000).map(|i| if i % 700 < 300 { 255 } else { 0 }).collect();
        let packed = Pixels::bytes(&coverage);
        assert_eq!(packed.unpack(coverage.len()).as_deref(), Some(coverage.as_slice()));
        assert!(packed.unpack(coverage.len() - 1).is_none() && packed.unpack(coverage.len() + 1).is_none());
    }
}
