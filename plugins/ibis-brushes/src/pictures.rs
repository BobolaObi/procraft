//! The pictures the plugin carries: our own drawings (`tools/brush_pictures`) standing for the
//! pictures a brush's code can name that the app it comes from has built in. A code names its
//! pattern, texture and blur shape only by a digest; one of these drawn for that digest, the brush
//! draws with it rather than a plain round tip. Any other digest (a picture the brush's maker drew)
//! stays as before: a plain round tip, no texture, until the person attaches it in the studio. One
//! white pixel needs none: as a pattern it is a square ([`crate::format::Ibis::square`]).

use crate::brush::{Mask, decode, fitted, mask_of};
use crate::grain::{Recipe, SIDE, draw};

/// What a picture is used as, so a digest is found only in the slot that names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    /// A tip in one tone (its coverage).
    Tip,
    /// A tip in its own colours, red standing for the brush's colour (a mask takes its alpha).
    ColourTip,
    Texture,
    Blur,
}

/// One picture: the digest a code names it by, what it is used as, and its PNG.
pub struct Built {
    pub digest: [u8; 16],
    pub used: Use,
    pub png: Vec<u8>,
}

/// The asset the pictures carried come in: `tools/brush_pictures/run.py` packs it from
/// `pictures/map.tsv` and the PNGs it names, so they stay out of the module (the app caps that).
pub const ASSET: &str = "pictures.bin";

/// Every picture carried, read from the plugin's assets the first time one is wanted; none if they
/// can't be read or don't hold up, and a brush then draws with a plain round tip, as it does for a
/// picture we haven't drawn.
pub fn built() -> &'static [Built] {
    static BUILT: std::sync::OnceLock<Vec<Built>> = std::sync::OnceLock::new();
    BUILT.get_or_init(|| {
        let read = read_asset().and_then(|bytes| unpack(&bytes));
        if read.is_none() {
            procraft_plugin::log(
                procraft_plugin::LogLevel::Warning,
                "its pictures couldn't be read: round tips instead", // i18n: literal
            );
        }
        read.unwrap_or_default()
    })
}

/// The pictures' asset: through the app, from the package (even behind the brush engine door).
#[cfg(target_arch = "wasm32")]
fn read_asset() -> Option<Vec<u8>> {
    procraft_plugin::files::asset(ASSET).ok()
}

/// The pictures' asset: from the plugin's folder (its tests).
#[cfg(not(target_arch = "wasm32"))]
fn read_asset() -> Option<Vec<u8>> {
    std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets").join(ASSET)).ok()
}

/// The pictures packed in `bytes`: `PICS`, their count (a u32, little-endian), a row each (a
/// digest's 16 bytes, its use, its PNG's length as a u32), then the PNGs in that order and nothing
/// after; none if any of it doesn't hold up.
pub fn unpack(bytes: &[u8]) -> Option<Vec<Built>> {
    let (count, mut rest) = bytes.strip_prefix(b"PICS")?.split_first_chunk::<4>()?;
    let count = u32::from_le_bytes(*count) as usize;
    let mut rows = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        let (row, after) = rest.split_first_chunk::<21>()?;
        rest = after;
        let used = match row[16] {
            0 => Use::Tip,
            1 => Use::ColourTip,
            2 => Use::Texture,
            3 => Use::Blur,
            _ => return None,
        };
        let len = u32::from_le_bytes([row[17], row[18], row[19], row[20]]) as usize;
        rows.push((*row.first_chunk::<16>()?, used, len));
    }
    let mut out = Vec::with_capacity(rows.len());
    for (digest, used, len) in rows {
        let (png, after) = rest.split_at_checked(len)?;
        rest = after;
        out.push(Built { digest, used, png: png.to_vec() });
    }
    rest.is_empty().then_some(out)
}

/// One picture the plugin draws when it loads: the digest a code names it by, what it is used as,
/// and the numbers it is drawn from (`src/grain.rs`).
pub struct Grown {
    pub digest: [u8; 16],
    pub used: Use,
    pub recipe: Recipe,
}

/// Every picture drawn from numbers, from `pictures/recipes.tsv` (see `build.rs`).
pub static GROWN: &[Grown] = include!(concat!(env!("OUT_DIR"), "/recipes.rs"));

/// The digest and use of every picture in the asset, from `pictures/map.tsv` (see `build.rs`).
static IN_ASSET: &[([u8; 16], Use)] = include!(concat!(env!("OUT_DIR"), "/carried.rs"));

/// Whether the plugin has a picture for `digest` in slot `slot`, told without reading the asset.
pub fn carried(digest: &[u8; 16], slot: usize) -> bool {
    IN_ASSET.iter().any(|(d, used)| d == digest && fits(*used, slot)) || grown(digest, slot).is_some()
}

/// Whether a picture used as `used` goes in slot `slot` (0 pattern, 1 texture, 2 blur shape).
fn fits(used: Use, slot: usize) -> bool {
    match slot {
        0 => matches!(used, Use::Tip | Use::ColourTip),
        1 => used == Use::Texture,
        _ => used == Use::Blur,
    }
}

/// The picture carried for `digest` named in slot `slot` (0 pattern, 1 texture, 2 blur shape).
pub fn find(digest: &[u8; 16], slot: usize) -> Option<&'static Built> {
    built().iter().find(|b| &b.digest == digest && fits(b.used, slot))
}

/// The recipe drawn for `digest` named in slot `slot`.
pub fn grown(digest: &[u8; 16], slot: usize) -> Option<&'static Grown> {
    GROWN.iter().find(|g| &g.digest == digest && fits(g.used, slot))
}

/// Our picture for `digest` in slot `slot` as a mask (its coverage), as an attached picture is
/// kept: the one carried, else the one drawn from its numbers; none if the plugin has none.
pub fn mask(digest: &[u8; 16], slot: usize) -> Option<Mask> {
    if let Some(built) = find(digest, slot) {
        let (w, h, rgba) = decode(&built.png)?;
        return Some(fitted(&mask_of(w, h, &rgba)));
    }
    let g = grown(digest, slot)?;
    Some(Mask::plain(SIDE as u32, SIDE as u32, draw(&g.recipe)))
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;
    use crate::brush::{PATTERN_TIP, SOFT_TIPS, attached, brushes_in, data_of, digest, load};
    use crate::engine::{Begin, Sample, Stroke};
    use crate::format::tests::{FRESH_A, FRESH_B, chunk, naming};
    use crate::format::{Ibis, Kind, NO_PICTURE};
    use crate::rec::fields;

    fn hex(d: [u8; 16]) -> String {
        d.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// A PNG of `rgba`, `w` × `h`, with or without its alpha.
    fn png_of(w: u32, h: u32, rgba: &[u8], alpha: bool) -> Vec<u8> {
        let mut out = Vec::new();
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(if alpha { png::ColorType::Rgba } else { png::ColorType::Rgb });
        let px: Vec<u8> = if alpha {
            rgba.to_vec()
        } else {
            rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect()
        };
        e.write_header().unwrap().write_image_data(&px).unwrap();
        out
    }

    /// The digest a code names a picture by is the MD5 of its pixels as the app holds them: one
    /// tone, each pixel white with its coverage as alpha (its alpha when any pixel is clear, else
    /// 255 less its red, not its lightness); in its own colours, premultiplied and rounded.
    #[test]
    fn a_pictures_digest_is_its_pixels_as_the_app_holds_them() {
        // one black pixel, no clear parts: full coverage, white, the app's "no picture"
        let dot = attached(&png_of(1, 1, &[0, 0, 0, 255], false), false).unwrap();
        assert_eq!(hex(dot.digest.unwrap()), "a54f0041a9e15b050f25c463f1db7449");
        // with clear parts, its alpha whatever its colour
        let clear = attached(&png_of(2, 1, &[0, 0, 0, 0, 10, 20, 30, 200], true), false).unwrap();
        assert_eq!(clear.digest, Some(md5::compute([255, 255, 255, 0, 255, 255, 255, 200]).0));
        // no clear parts and coloured: 255 less its red (lightness would make 255 - 150 = 105)
        let red = attached(&png_of(1, 1, &[100, 200, 0, 255], false), false).unwrap();
        assert_eq!(red.digest, Some(md5::compute([255, 255, 255, 155]).0));
        assert_eq!(red.pixels, [155], "its coverage too, as the app takes it");
        // a Color pattern: premultiplied, rounded (200 × 128 / 255 = 100.4, 100 → 50.2, 50 → 25.1)
        let colour = attached(&png_of(1, 1, &[200, 100, 50, 128], true), true).unwrap();
        assert_eq!(colour.digest, Some(md5::compute([100, 50, 25, 128]).0));
        assert_eq!(digest(&[255, 255, 255, 255], true), md5::compute([255; 4]).0);
    }

    /// The asset holds every picture `pictures/map.tsv` names, in its order, each with its use and
    /// the very bytes of its PNG there: packed again whenever a picture is drawn again.
    #[test]
    fn the_asset_is_the_pictures_the_map_names() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("pictures");
        let map = std::fs::read_to_string(dir.join("map.tsv")).unwrap();
        let rows: Vec<Vec<&str>> = map
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
            .map(|l| l.split('\t').collect())
            .collect();
        let packed = "packed by `python -I tools/brush_pictures/run.py`";
        assert_eq!(built().len(), rows.len(), "one picture a row of map.tsv: {packed}");
        assert!(built().iter().map(|b| (b.digest, b.used)).eq(IN_ASSET.iter().copied()), "{packed}");
        for (b, row) in built().iter().zip(&rows) {
            assert_eq!(hex(b.digest), row[0], "{}: {packed}", row[1]);
            let used = match row[2] {
                "pattern-mono" => Use::Tip,
                "pattern-colour" => Use::ColourTip,
                "texture" => Use::Texture,
                _ => Use::Blur,
            };
            assert_eq!(b.used, used, "{}: {packed}", row[1]);
            assert!(b.png == std::fs::read(dir.join(row[1])).unwrap(), "{}: {packed}", row[1]);
        }
    }

    /// An asset that doesn't hold up is read as none at all (and its brushes draw with round tips),
    /// never in part.
    #[test]
    fn an_asset_that_doesn_t_hold_up_is_none() {
        let row = |used: u8, len: u32| [&[7; 16][..], &[used], &len.to_le_bytes()].concat();
        let asset = |count: u32, rows: &[Vec<u8>], pngs: &[u8]| {
            [&b"PICS"[..], &count.to_le_bytes(), &rows.concat(), pngs].concat()
        };
        let good = unpack(&asset(1, &[row(2, 3)], b"png")).unwrap();
        assert_eq!(
            (good.len(), good[0].digest, good[0].used, good[0].png.as_slice()),
            (1, [7; 16], Use::Texture, &b"png"[..])
        );
        assert_eq!(unpack(&asset(0, &[], b"")).map(|p| p.len()), Some(0));
        assert!(unpack(&asset(1, &[row(2, 3)], b"pn")).is_none(), "a PNG cut short");
        assert!(unpack(&asset(1, &[row(2, 3)], b"png!")).is_none(), "bytes after the last");
        assert!(unpack(&asset(2, &[row(2, 3)], b"png")).is_none(), "a row missing");
        assert!(unpack(&asset(1, &[row(4, 3)], b"png")).is_none(), "a use there isn't");
        assert!(unpack(&[&b"PICT"[..], &asset(1, &[row(2, 3)], b"png")[4..]].concat()).is_none(), "not ours");
        assert!(unpack(b"").is_none() && unpack(b"PICS\x01").is_none());
        // a digest nothing is carried or drawn for has no picture: its brush keeps its round tip
        assert!(mask(&[7; 16], 0).is_none() && find(&[7; 16], 1).is_none());
    }

    /// Every picture carried is a PNG its brush can use, under a digest of its own; the tiles,
    /// drawn exactly, come out with the very digest their codes name (so the digest rule and the
    /// drawings agree), and all of them together stay within the pack's size.
    #[test]
    fn the_pictures_carried_decode_and_the_tiles_match_their_digests() {
        let mut seen = std::collections::HashSet::new();
        let (mut bytes, mut tiles) = (0, 0);
        for b in built() {
            assert!(seen.insert(b.digest), "one picture a digest: {}", hex(b.digest));
            let (w, h, rgba) = decode(&b.png).unwrap_or_else(|| panic!("{} decodes", hex(b.digest)));
            assert!(w > 0 && h > 0 && w <= 256 && h <= 256, "{}: {w} × {h}", hex(b.digest));
            bytes += b.png.len();
            if b.used == Use::Texture && w <= 8 {
                tiles += 1;
                assert_eq!(hex(digest(&rgba, false)), hex(b.digest), "a tile drawn exactly");
            }
            let slot = match b.used {
                Use::Tip | Use::ColourTip => 0,
                Use::Texture => 1,
                Use::Blur => 2,
            };
            assert!(mask(&b.digest, slot).is_some(), "{} as a mask", hex(b.digest));
        }
        println!("{} pictures carried, {bytes} bytes, {tiles} tiles exact", built().len());
        assert_eq!(tiles, 59, "every tiny tile is drawn");
        assert!(bytes <= 5 << 20, "about 5 MB at most for every picture carried: {bytes} bytes");
    }

    /// Every picture drawn from numbers comes out as the drawing tool drew it (its mean coverage
    /// and the means of 4 × 4 blocks, kept beside its numbers, agree to a fiftieth of a level), the
    /// same bytes each time; and every grain, chalk, scatter and blot picture the brushes can name
    /// is either carried or drawn.
    #[test]
    fn the_pictures_drawn_from_numbers_match_the_tools_and_every_group_is_whole() {
        let kept = include_str!("../pictures/recipes.tsv");
        let rows: Vec<Vec<&str>> =
            kept.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).map(|l| l.split('\t').collect()).collect();
        assert_eq!(rows.len(), GROWN.len());
        let started = std::time::Instant::now();
        for (row, g) in rows.iter().zip(GROWN) {
            assert_eq!(row[0], hex(g.digest), "in the order kept");
            let px = draw(&g.recipe);
            let slot = if g.used == Use::Texture { 1 } else { 0 };
            assert!(find(&g.digest, slot).is_none(), "{}: carried and drawn", row[1]);
            assert_eq!(mask(&g.digest, slot).unwrap().pixels, px, "{}: the same bytes each time", row[1]);
            let want: Vec<f64> = row[5].split(' ').map(|v| v.parse().unwrap()).collect();
            let mut got = vec![px.iter().map(|&v| f64::from(v)).sum::<f64>() / px.len() as f64];
            for (by, bx) in (0..16).map(|b| (b / 4, b % 4)) {
                let q = SIDE / 4;
                let sum: f64 = (0..q)
                    .flat_map(|y| (0..q).map(move |x| (by * q + y) * SIDE + bx * q + x))
                    .map(|i| f64::from(px[i]))
                    .sum();
                got.push(sum / (q * q) as f64);
            }
            for (k, (w, g)) in want.iter().zip(&got).enumerate() {
                assert!((w - g).abs() < 0.02, "{}: check {k} drawn {g:.3}, the tool drew {w:.3}", row[1]);
            }
        }
        println!("{} pictures drawn from numbers in {:?}", GROWN.len(), started.elapsed());
        let map = include_str!("../pictures/map.tsv");
        let groups =
            map.lines().chain(kept.lines()).filter(|l| !l.starts_with('#')).filter_map(|l| l.split('\t').nth(3));
        let count = |g: &str| groups.clone().filter(|&x| x == g).count();
        assert_eq!((count("paper"), count("chalk"), count("scatter"), count("blot")), (25, 11, 14, 9));
    }

    /// A shared brush ("rough night (outline)") names a built-in pastel-stick pattern and a paper
    /// texture. Loaded to draw, it takes our drawings of both: its look carries the pattern tip and
    /// the texture, and its dabs stamp that tip with the texture on, not a plain round tip.
    #[test]
    fn the_rough_night_brush_draws_with_our_pastel_tip_and_paper() {
        let found = brushes_in(include_bytes!("fixtures/rough-night-outline.png"));
        let ibis = &found[0];
        let named = ibis.pictures();
        assert_eq!(named[0].map(hex).as_deref(), Some("f636061b2a2be31038c7922979bc6743"));
        assert_eq!(named[1].map(hex).as_deref(), Some("a5377aec73132113781652878d440abb"));
        let b = load(&data_of(ibis, &[None, None, None])).unwrap().with_built_in();
        let (tip, paper) = (b.pictures[0].as_ref().expect("a pattern"), b.pictures[1].as_ref().expect("a texture"));
        assert_eq!((tip.width, tip.height, paper.width, paper.height), (256, 256, 256, 256));
        assert_eq!(*tip, mask(&named[0].unwrap(), 0).unwrap(), "our pastel stick");
        assert_eq!(*paper, mask(&named[1].unwrap(), 1).unwrap(), "our paper");
        let look: Vec<u16> = fields(&b.look()).map(|(i, _)| i).collect();
        assert_eq!(look.iter().filter(|&&i| i == 1).count(), SOFT_TIPS as usize + 1, "the round tips and the pattern");
        assert!(look.contains(&5), "its texture");
        let b = Rc::new(b);
        let points: Vec<(f32, f32)> = (0..=20).map(|k| (40.0 + k as f32 * 10.0, 100.0)).collect();
        let mut stroke =
            Stroke::new(Rc::clone(&b), Begin { colour: [0.0; 3], diameter: 40.0, seed: 7, ..Begin::default() });
        let samples: Vec<Sample> = (points.iter().enumerate())
            .map(|(k, &(x, y))| Sample { x, y, pressure: 1.0, ms: k as f64 * 1000.0 / 60.0 })
            .collect();
        stroke.add(&samples);
        stroke.finish();
        let dabs = std::mem::take(&mut stroke.out);
        assert!(!dabs.is_empty());
        assert!(dabs.iter().all(|d| d.tip == PATTERN_TIP && d.texture > 0.0), "every dab our tip, textured");
    }

    /// A digest the plugin carries no picture for (one the brush's maker drew), or one carried
    /// but named in another slot, keeps today's brush: plain round tips, no texture.
    #[test]
    fn a_digest_without_a_picture_keeps_the_round_tip() {
        let paper = [0xa5, 0x37, 0x7a, 0xec, 0x73, 0x13, 0x21, 0x13, 0x78, 0x16, 0x52, 0x87, 0x8d, 0x44, 0x0a, 0xbb];
        assert!(find(&paper, 1).is_some() && find(&paper, 0).is_none(), "a texture is no pattern");
        // the rough-night brush naming its maker's own pictures instead
        let mut ibis = brushes_in(include_bytes!("fixtures/rough-night-outline.png")).remove(0);
        ibis.data[0xa0..0xb0].copy_from_slice(&[0x5a; 16]);
        ibis.data[0xb4..0xc4].copy_from_slice(&[0xa5; 16]);
        assert_eq!(ibis.pictures()[..2], [Some([0x5a; 16]), Some([0xa5; 16])]);
        let b = load(&data_of(&ibis, &[None, None, None])).unwrap().with_built_in();
        assert_eq!(b.pictures, [None, None, None]);
        let look: Vec<u16> = fields(&b.look()).map(|(i, _)| i).collect();
        assert_eq!(look.iter().filter(|&&i| i == 1).count(), SOFT_TIPS as usize, "the round tips alone");
        assert!(!look.contains(&5), "no texture");
        // and a brush whose pattern is one white pixel names none to look for
        let plain = Ibis::read(140100, naming(chunk(0, "", &[], FRESH_A, FRESH_B), NO_PICTURE)).unwrap();
        assert_eq!(plain.kind(), Kind::Mono);
        assert_eq!(load(&data_of(&plain, &[None, None, None])).unwrap().with_built_in().pictures, [None, None, None]);
    }
}

#[cfg(test)]
mod colour_tests;
#[cfg(test)]
mod stamp_tests;
