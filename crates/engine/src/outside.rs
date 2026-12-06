use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use crate::geom::IRect;

pub const SIDE: i32 = 128;
pub const BYTES: usize = SIDE as usize * SIDE as usize * 4;
pub const MOST_TILES: usize = 8192;
pub type At = (i32, i32);

pub fn rect((x, y): At) -> IRect {
    IRect::new(x, y, x + SIDE, y + SIDE)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tile {
    bounds: IRect,
    packed: Arc<[u8]>,
}

impl Tile {
    pub fn new(at: At, mut rgba: Vec<u8>, canvas: IRect) -> Option<Self> {
        if rgba.len() != BYTES {
            return None;
        }
        let (x, y) = at;
        let mut bounds = IRect::EMPTY;
        let on_canvas = rect(at).intersect(canvas);
        for (i, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            if pixel[3] == 0 {
                continue;
            }
            let px = x + (i % SIDE as usize) as i32;
            let py = y + (i / SIDE as usize) as i32;
            if px >= on_canvas.x0 && px < on_canvas.x1 && py >= on_canvas.y0 && py < on_canvas.y1 {
                *pixel = [0; 4];
            } else {
                bounds = bounds.union(IRect::new(px, py, px + 1, py + 1));
            }
        }
        (!bounds.is_empty()).then(|| Self { bounds, packed: crate::applz4::encode(&rgba).into() })
    }

    pub fn bounds(&self) -> IRect {
        self.bounds
    }

    pub fn pixels(&self) -> Option<Vec<u8>> {
        crate::applz4::decode(&self.packed, BYTES).filter(|bytes| bytes.len() == BYTES)
    }
}

pub type Tiles = BTreeMap<At, Tile>;

#[derive(Debug)]
pub struct Paint {
    tiles: OnceLock<Result<Tiles, String>>,
    hash: OnceLock<u64>,
    bytes: AtomicU64,
}

impl PartialEq for Paint {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
            || matches!((self.tiles.get(), other.tiles.get()), (Some(Ok(a)), Some(Ok(b))) if a == b)
    }
}

impl Paint {
    pub fn pending(tiles: usize) -> Self {
        Self { tiles: OnceLock::new(), hash: OnceLock::new(), bytes: AtomicU64::new((tiles * BYTES) as u64) }
    }

    pub fn finish(&self, tiles: Result<Tiles, String>) {
        self.bytes.store(tiles.as_ref().map_or(0, packed_bytes), Ordering::Relaxed);
        let _ = self.tiles.set(tiles);
    }

    pub fn bytes(&self) -> u64 {
        self.bytes.load(Ordering::Relaxed)
    }

    pub fn tiles(&self) -> Result<&Tiles, &str> {
        self.tiles.wait().as_ref().map_err(String::as_str)
    }

    pub fn bounds(&self) -> IRect {
        self.tiles()
            .ok()
            .into_iter()
            .flat_map(|t| t.values())
            .map(Tile::bounds)
            .reduce(IRect::union)
            .unwrap_or(IRect::EMPTY)
    }

    pub fn hash(&self, hash_bytes: impl FnOnce(&[u8]) -> u64) -> Result<Option<u64>, &str> {
        let tiles = self.tiles()?;
        Ok((!tiles.is_empty()).then(|| *self.hash.get_or_init(|| hash_bytes(&encode(tiles)))))
    }

    pub fn encode(&self) -> Result<Vec<u8>, &str> {
        self.tiles().map(encode)
    }

    pub fn decode(mut data: &[u8], canvas: IRect, hash: u64) -> Option<Self> {
        data = data.strip_prefix(b"PCO1")?;
        let mut tiles = BTreeMap::new();
        while !data.is_empty() {
            let (x, rest) = data.split_first_chunk::<4>()?;
            let (y, rest) = rest.split_first_chunk::<4>()?;
            let (bounds, rest) = rest.split_first_chunk::<4>()?;
            let (len, rest) = rest.split_first_chunk::<4>()?;
            let (x, y) = (i32::from_le_bytes(*x), i32::from_le_bytes(*y));
            if x % SIDE != 0
                || y % SIDE != 0
                || x > i32::MAX - SIDE
                || y > i32::MAX - SIDE
                || tiles.len() >= MOST_TILES
                || bounds.iter().any(|&v| i32::from(v) > SIDE)
            {
                return None;
            }
            let [left, top, right, bottom] = bounds.map(i32::from);
            let bounds = IRect::new(x + left, y + top, x + right, y + bottom);
            if bounds.is_empty() || bounds.intersect(canvas) == bounds {
                return None;
            }
            let (packed, rest) = rest.split_at_checked(u32::from_le_bytes(*len) as usize)?;
            if packed.is_empty() || packed.len() > BYTES + BYTES / 255 + 32 {
                return None;
            }
            if tiles.insert((x, y), Tile { bounds, packed: packed.into() }).is_some() {
                return None;
            }
            data = rest;
        }
        Some(Self {
            bytes: AtomicU64::new(packed_bytes(&tiles)),
            tiles: OnceLock::from(Ok(tiles)),
            hash: OnceLock::from(hash),
        })
    }
}

fn packed_bytes(tiles: &Tiles) -> u64 {
    tiles.values().map(|t| t.packed.len() as u64).sum()
}

fn encode(tiles: &Tiles) -> Vec<u8> {
    let len = 4 + tiles.values().map(|t| 16 + t.packed.len()).sum::<usize>();
    let mut data = Vec::with_capacity(len);
    data.extend_from_slice(b"PCO1");
    for (&(x, y), tile) in tiles {
        data.extend(x.to_le_bytes());
        data.extend(y.to_le_bytes());
        let b = tile.bounds;
        data.extend([(b.x0 - x) as u8, (b.y0 - y) as u8, (b.x1 - x) as u8, (b.y1 - y) as u8]);
        data.extend((tile.packed.len() as u32).to_le_bytes());
        data.extend_from_slice(&tile.packed);
    }
    data
}
