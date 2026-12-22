//! The pictures laid in the artwork's own space, over the art and anywhere around it, for a plugin
//! to lay and a person to arrange (version 2's `pictures.*`, `docs/plugins/v2.md`; the calls are in
//! `plugin_board.rs`, the touches in `board/arrange.rs`). Where each lies is in the document
//! ([`procraft_engine::board`]), so undo, a crop and a flip of the canvas carry it; its pixels are a
//! file beside the layers, named by what is in it and written once; the GPU draws them over the
//! canvas (`board.rs` there). They are no part of the artwork's picture: no export, thumbnail,
//! time-lapse or pixel read has them.
//!
//! They show only while a plugin holds them shown (`pictures.shown`, see `app_values.rs`): with it
//! off they are kept as they are. A picture is held at most [`MOST_SIDE`] a side, and the GPU's
//! copies of all of them within a budget of their own ([`board_budget`]): past it the biggest are
//! held half as big each way, again and again. They are read and decoded one at a time on a thread of
//! their own, the frames taking each as it comes.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use procraft_engine::board::{self, BoardPicture};
use procraft_engine::document::Document;
use procraft_engine::geom::{Affine, Vec2};
use procraft_engine::profile::Profile;
use procraft_gpu::{BoardQuad, BoardShown, BoardTexture, Gpu, board_texture_bytes};

use crate::{CanvasSession, State};

mod arrange;
#[cfg(test)]
mod tests;

pub(crate) use arrange::{Arranged, Arranging};

/// The most pixels a picture is kept with on its longer side: as many as a tablet's window is wide.
pub(crate) const MOST_SIDE: u32 = 2048;

/// The most bytes a picture decodes to: a small file can claim gigabytes.
const MOST_DECODED: u64 = 1 << 30;

/// The most bytes a picture's file is kept as it came with; a bigger one is written anew.
const MOST_AS_IT_CAME: usize = 8 << 20;

/// The JPEG quality a photo made smaller is kept at.
const PHOTO_QUALITY: u8 = 92;

/// What the GPU's copies of the pictures may take where nothing says what the device has, bytes
/// (a desktop), and the least anywhere.
const BUDGET: u64 = 256 << 20;
const BUDGET_LEAST: u64 = 48 << 20;

/// The least a picture's longer side is held at, however many there are.
const LEAST_HELD: u32 = 128;

/// Changes of the same kind to the same pictures this soon after each other are one undo step (a
/// slider dragged).
const RUN_GAP: Duration = Duration::from_millis(1500);

/// A run of pictures added: what is set of them in the same message of their plugin's (where they go,
/// once it knows how big they are) is part of adding them.
const ADDED: &str = "added";

/// How often a frame looks whether the next picture is ready, while some are being read.
const READY_LOOK: Duration = Duration::from_millis(30);

/// What the GPU's copies of the pictures may take, where the layers' may take `resident` bytes (0:
/// nothing says): an eighth of it, so 128 MB on a phone of 4 GB.
pub(crate) fn board_budget(resident: u64) -> u64 {
    if resident == 0 { BUDGET } else { (resident / 8).clamp(BUDGET_LEAST, BUDGET) }
}

/// How many times each of pictures `sizes` big is halved for all of them to fit `budget`: the one
/// that takes most each time, none below [`LEAST_HELD`].
pub(crate) fn halvings(sizes: &[(u32, u32)], budget: u64) -> Vec<u32> {
    let held = |(w, h): (u32, u32), n: u32| ((w >> n).max(1), (h >> n).max(1));
    let bytes = |size, n| {
        let (w, h) = held(size, n);
        board_texture_bytes(w, h)
    };
    let mut all: Vec<(u32, u64)> = sizes.iter().map(|&size| (0, bytes(size, 0))).collect();
    while all.iter().map(|(_, b)| b).sum::<u64>() > budget {
        let halves = |&(i, &(n, _)): &(usize, &(u32, u64))| {
            sizes.get(i).is_some_and(|&size| {
                let (w, h) = held(size, n + 1);
                w.max(h) >= LEAST_HELD
            })
        };
        let most = all.iter().enumerate().filter(halves).max_by_key(|(_, (_, b))| *b).map(|(i, _)| i);
        let Some((i, size)) = most.and_then(|i| Some((i, *sizes.get(i)?))) else { break };
        if let Some((n, b)) = all.get_mut(i) {
            *n += 1;
            *b = bytes(size, *n);
        }
    }
    all.into_iter().map(|(n, _)| n).collect()
}

/// A picture's file as the session holds it: its bytes until a save has written it, then where it
/// is.
#[derive(Clone, Debug)]
pub(crate) enum Held {
    Bytes(Arc<Vec<u8>>),
    File(PathBuf),
}

impl Held {
    pub(crate) fn read(&self) -> std::io::Result<Arc<Vec<u8>>> {
        match self {
            Held::Bytes(bytes) => Ok(Arc::clone(bytes)),
            Held::File(path) => std::fs::read(path).map(Arc::new),
        }
    }
}

/// What the pictures' files end in: each a PNG, a JPEG or a WebP.
pub(crate) const PICTURE: &str = "picture";

/// Picture file `file`'s place in the artwork's folder `dir`.
pub(crate) fn picture_path(dir: &Path, file: u64) -> PathBuf {
    dir.join("layers").join(format!("{file:016x}.{PICTURE}"))
}

/// A picture decoded: its size, straight sRGB RGBA rows from the top, and its size as it came where
/// it was bigger than asked for.
pub(crate) struct Decoded {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) rgba: Vec<u8>,
    pub(crate) came: (u32, u32),
    /// Whether the file holds just this: no bigger, not turned, and its colours sRGB's.
    pub(crate) as_it_is: bool,
}

/// `bytes` (a PNG, JPEG, WebP, GIF or BMP) decoded as it shows: turned as it says, its colours made
/// sRGB, its longer side at most `most` pixels. None if it isn't a picture, or one too big to
/// decode here.
pub(crate) fn decoded(bytes: &[u8], most: u32) -> Option<Decoded> {
    use image::ImageDecoder as _;
    use image::metadata::Orientation;
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let format = reader.format()?;
    reader.no_limits();
    let mut decoder = reader.into_decoder().ok()?;
    let (w, h) = decoder.dimensions();
    let pixels = u64::from(w) * u64::from(h);
    if pixels == 0 || pixels * 4 > MOST_DECODED || crate::device::short_of_memory(pixels * 4) {
        return None;
    }
    let turn = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let icc = decoder.icc_profile().ok().flatten();
    let mut picture = image::DynamicImage::from_decoder(decoder).ok()?;
    let long = w.max(h);
    let smaller = long > most;
    if smaller {
        let side = |v: u32| ((f64::from(v) * f64::from(most) / f64::from(long)).round() as u32).clamp(1, most);
        picture = picture.thumbnail_exact(side(w), side(h));
    }
    picture.apply_orientation(turn);
    let on_its_side = matches!(
        turn,
        Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH
    );
    let came = if on_its_side { (h, w) } else { (w, h) };
    let (width, height) = (picture.width(), picture.height());
    let coloured = picture.color().has_color();
    let mut rgba = picture.into_rgba8().into_raw();
    let table = icc.filter(|_| coloured).and_then(|icc| to_srgb(&icc));
    if let Some(table) = &table {
        table.apply_rgba(&mut rgba, false);
    }
    let kept = matches!(format, image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::WebP);
    let as_it_is = kept && !smaller && turn == Orientation::NoTransforms && table.is_none();
    Some(Decoded { width, height, rgba, came, as_it_is })
}

/// The table taking colours in profile `icc` to sRGB's; none for one that isn't an RGB profile, or
/// whose colours are sRGB's already.
fn to_srgb(icc: &[u8]) -> Option<procraft_engine::cms::Lut> {
    use procraft_engine::cms;
    let from = cms::IccProfile::parse(icc).filter(|p| p.space == cms::Space::Rgb)?;
    let to = cms::builtin(Profile::Srgb);
    let same = [[0.9, 0.1, 0.1], [0.1, 0.9, 0.1], [0.1, 0.1, 0.9], [0.5, 0.5, 0.5], [0.2, 0.6, 0.8]]
        .iter()
        .all(|c| from.convert(c, &to).iter().zip(c).all(|(a, b)| (a - b).abs() < 1.5 / 255.0));
    (!same).then(|| cms::Lut::build(&from, &to, None, 33))
}

/// `rgba` (straight) as the file a picture is kept in: a photo with nothing see-through a JPEG,
/// anything else a PNG.
fn encoded(width: u32, height: u32, rgba: &[u8], photo: bool) -> Option<Vec<u8>> {
    let pixels = rgba.as_chunks::<4>().0;
    if photo && pixels.iter().all(|p| p[3] == 255) {
        let rgb: Vec<u8> = pixels.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
        return Some(procraft_engine::jpeg::encode(&rgb, width, height, PHOTO_QUALITY));
    }
    crate::project::png_of(width, height, rgba).ok()
}

/// A picture ready to be kept with an artwork: its file, named by what is in it, and its size as it
/// came.
#[derive(Clone, Debug)]
pub(crate) struct Kept {
    pub(crate) file: u64,
    pub(crate) bytes: Arc<Vec<u8>>,
    pub(crate) size: [f32; 2],
}

/// The picture in `bytes` as an artwork keeps it: as it came where it is small enough, else made
/// anew no more than [`MOST_SIDE`] a side. None if it can't be read as one.
pub(crate) fn kept(bytes: Vec<u8>) -> Option<Kept> {
    let made = decoded(&bytes, MOST_SIDE)?;
    let size = [made.came.0 as f32, made.came.1 as f32];
    let bytes = if made.as_it_is && bytes.len() <= MOST_AS_IT_CAME {
        bytes
    } else {
        encoded(made.width, made.height, &made.rgba, true)?
    };
    Some(Kept { file: crate::project::pixels_hash(&bytes), bytes: Arc::new(bytes), size })
}

/// The picture in the file `from`, if its longer side is over `most_side` pixels, written to `to` made
/// that big (a JPEG, or a PNG where it is see-through): its size as it was. None for one no bigger, or
/// that isn't a picture read here: the file is as good as it is.
pub fn picture_made_smaller(from: &Path, to: &Path, most_side: u32) -> Option<(u32, u32)> {
    let size = image::ImageReader::open(from).ok()?.with_guessed_format().ok()?.into_dimensions().ok()?;
    if size.0.max(size.1) <= most_side {
        return None;
    }
    let made = decoded(&std::fs::read(from).ok()?, most_side)?;
    let bytes = encoded(made.width, made.height, &made.rgba, true)?;
    crate::storage::write(to, bytes).ok()?;
    Some(made.came)
}

/// Pixels of the canvas's own (`rgba` straight, in `doc`'s colours) as an artwork keeps a picture.
fn kept_pixels(doc: &Document, width: u32, height: u32, mut rgba: Vec<u8>) -> Option<Kept> {
    match crate::colour::display_table(doc, Profile::Srgb) {
        Some(table) => table.apply_rgba(&mut rgba, false),
        None => doc.profile.convert_pixels(&mut rgba, Profile::Srgb),
    }
    let (w, h, rgba) = crate::surround::within(width, height, rgba, MOST_SIDE)?;
    let bytes = encoded(w, h, &rgba, false)?;
    let size = [width as f32, height as f32];
    Some(Kept { file: crate::project::pixels_hash(&bytes), bytes: Arc::new(bytes), size })
}

/// A picture read and sent to the GPU: which file, how many times halved, its size as its file
/// holds it, and it (none: it can't be).
struct Ready {
    file: u64,
    halved: u32,
    side: (u32, u32),
    texture: Option<BoardTexture>,
}

/// Picture file `file` read, decoded, halved `halved` times and sent to the GPU.
fn made_ready(gpu: &Gpu, file: u64, halved: u32, held: &Held) -> Ready {
    let bytes = held.read().map_err(|e| log::warn!("an artwork's picture {file:016x}: {e}")).ok();
    let Some(picture) = bytes.and_then(|bytes| decoded(&bytes, MOST_SIDE)) else {
        log::warn!("an artwork's picture {file:016x} can't be shown");
        return Ready { file, halved, side: (1, 1), texture: None };
    };
    let side = (picture.width, picture.height);
    let most = (side.0.max(side.1) >> halved).max(1);
    let texture = crate::surround::within(side.0, side.1, picture.rgba, most).and_then(|(width, height, rgba)| {
        let image = crate::clipboard::premultiplied(crate::ThumbnailImage { width, height, rgba });
        BoardTexture::new(gpu, width, height, image.rgba)
    });
    Ready { file, halved, side, texture }
}

/// What a change was of: what it set, and of which pictures.
type RunOf = (&'static str, Vec<u64>);

/// Changes one after another that are one undo step: what they are, the history as the last left it
/// and when that was.
struct Run {
    of: RunOf,
    at: (usize, usize, u64),
    when: Instant,
}

/// The pictures' side of a session (see the module's note).
#[derive(Default)]
pub(crate) struct Board {
    files: HashMap<u64, Held>,
    /// The folder the artwork was opened from: a file only its undo history names, read after it
    /// opened, is there.
    opened_from: Option<std::path::PathBuf>,
    /// The GPU's copy of each file's picture, and how many times it is halved.
    textures: HashMap<u64, (Arc<BoardTexture>, u32)>,
    /// Each file's picture's size, once it has been read.
    sides: HashMap<u64, (u32, u32)>,
    /// Files that can't be read, or whose pictures the GPU doesn't take: not tried again.
    bad: HashSet<u64>,
    reading: Option<mpsc::Receiver<Ready>>,
    /// What the GPU draws now, and what it was made of: the pictures, how many textures had come,
    /// and the one whose crop is being set (shown faintly whole).
    shown: Option<Arc<BoardShown>>,
    shown_of: Option<(Vec<BoardPicture>, u64, Option<u64>)>,
    textures_made: u64,
    /// A plugin holds them shown; and the eyedropper reading them where they lie.
    pub(crate) on: bool,
    pub(crate) picks: bool,
    pub(crate) arranging: Option<Arranging>,
    /// The pictures picked, to be changed together.
    pub(crate) picked: Vec<u64>,
    run: Option<Run>,
}

impl std::fmt::Debug for Board {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // i18n: literal
        f.debug_struct("Board").field("files", &self.files.len()).field("picked", &self.picked).finish_non_exhaustive()
    }
}

impl Board {
    /// The files an artwork opened from `dir` names.
    pub(crate) fn opened(&mut self, dir: &Path, files: impl IntoIterator<Item = u64>) {
        for file in files {
            self.files.insert(file, Held::File(picture_path(dir, file)));
        }
        self.opened_from = Some(dir.to_path_buf());
    }

    /// The files the undo history opened with the artwork names (read after it opened, see
    /// [`Board::opened`]): held from its folder, those not held already.
    pub(crate) fn history_opened(&mut self, files: impl IntoIterator<Item = u64>) {
        let Some(dir) = self.opened_from.clone() else { return };
        for file in files {
            self.files.entry(file).or_insert_with(|| Held::File(picture_path(&dir, file)));
        }
    }

    fn keep(&mut self, file: u64, bytes: Arc<Vec<u8>>) {
        self.bad.remove(&file);
        // (a file already written is as good)
        let there = match self.files.get(&file) {
            Some(Held::Bytes(_)) => true,
            Some(Held::File(path)) => path.is_file(),
            None => false,
        };
        if !there {
            self.files.insert(file, Held::Bytes(bytes));
        }
    }

    /// The files of `wanted`, for a save to write; any other is let go.
    pub(crate) fn for_save(&mut self, wanted: &BTreeSet<u64>) -> Vec<(u64, Held)> {
        self.files.retain(|file, _| wanted.contains(file));
        // (one only the undo history opened with the artwork names: that is read after the artwork
        // opens, the files it names held from its folder once a save wants them)
        if let Some(dir) = self.opened_from.as_deref() {
            for &file in wanted {
                let path = picture_path(dir, file);
                if !self.files.contains_key(&file) && path.is_file() {
                    self.files.insert(file, Held::File(path));
                }
            }
        }
        self.files.iter().map(|(file, held)| (*file, held.clone())).collect()
    }

    /// The files `written` are in `dir` now: their bytes needn't be held.
    pub(crate) fn saved(&mut self, dir: &Path, written: &[u64]) {
        for file in written {
            if let Some(held) = self.files.get_mut(file) {
                *held = Held::File(picture_path(dir, *file));
            }
        }
    }

    /// What the GPU holds of them goes (the canvas let go, or nothing to show).
    pub(crate) fn let_go_textures(&mut self) {
        self.textures.clear();
        self.reading = None;
        self.shown = None;
        self.shown_of = None;
    }

    /// The artwork opened again in place takes over what the plugins hold of `old`'s.
    pub(crate) fn take_over(&mut self, old: &mut Board) {
        (self.on, self.picks) = (old.on, old.picks);
        self.arranging = old.arranging.take().map(Arranging::let_go);
        self.picked = std::mem::take(&mut old.picked);
    }

    /// And, never saved, its files.
    pub(crate) fn take_files(&mut self, old: &mut Board) {
        self.files = std::mem::take(&mut old.files);
    }

    /// The GPU's copies made what `board` needs of them within `budget`: those it doesn't name go,
    /// one that came is taken, and the next are read on a thread of their own. Whether any is
    /// still to come.
    fn tend(&mut self, gpu: &Gpu, board: &[BoardPicture], budget: u64) -> bool {
        let (mut wanted, mut sizes): (Vec<u64>, Vec<(u32, u32)>) = (Vec::new(), Vec::new());
        for p in board {
            if wanted.contains(&p.file) || self.bad.contains(&p.file) || !self.files.contains_key(&p.file) {
                continue;
            }
            // (until it is read, as big as one so big is kept)
            let [w, h] = p.size;
            let k = (MOST_SIDE as f32 / w.max(h)).min(1.0);
            let guess = (((w * k) as u32).max(1), ((h * k) as u32).max(1));
            wanted.push(p.file);
            sizes.push(self.sides.get(&p.file).copied().unwrap_or(guess));
        }
        let halved = halvings(&sizes, budget);
        let before = self.textures.len();
        self.textures.retain(|file, _| wanted.contains(file));
        let mut changed = self.textures.len() != before;
        match self.reading.as_ref().map(mpsc::Receiver::try_recv) {
            Some(Ok(ready)) => {
                self.sides.insert(ready.file, ready.side);
                match ready.texture {
                    Some(texture) if wanted.contains(&ready.file) => {
                        self.textures.insert(ready.file, (Arc::new(texture), ready.halved));
                        changed = true;
                    }
                    Some(_) => {}
                    None => {
                        self.bad.insert(ready.file);
                    }
                }
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => self.reading = None,
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
        self.textures_made += u64::from(changed);
        if self.reading.is_some() {
            return true;
        }
        let due: Vec<(u64, u32, Held)> = wanted
            .iter()
            .zip(&halved)
            .filter(|(file, n)| self.textures.get(file).is_none_or(|(_, have)| have != *n) && !self.bad.contains(file))
            .filter_map(|(file, n)| Some((*file, *n, self.files.get(file)?.clone())))
            .collect();
        if due.is_empty() {
            return false;
        }
        let (send, receive) = mpsc::sync_channel(0);
        let gpu = gpu.clone();
        let work = move || {
            for (file, halved, held) in due {
                // (each waits for a frame to take it: never two pictures' pixels at once)
                if send.send(made_ready(&gpu, file, halved, &held)).is_err() {
                    return;
                }
            }
        };
        // i18n: literal
        match std::thread::Builder::new().name("board pictures".into()).spawn(work) {
            Ok(_) => self.reading = Some(receive),
            Err(e) => log::warn!("reading the artwork's pictures: {e}"),
        }
        self.reading.is_some()
    }

    /// What the GPU draws of `board`, made again only as it changed.
    fn shown_now(&mut self, gpu: &Gpu, board: &[BoardPicture]) -> Option<Arc<BoardShown>> {
        let cropping = match (&self.arranging, self.picked.as_slice()) {
            (Some(a), [one]) if a.crop => Some(*one),
            _ => None,
        };
        let same = self
            .shown_of
            .as_ref()
            .is_some_and(|(was, made, crop)| was == board && *made == self.textures_made && *crop == cropping);
        if !same {
            let mut quads = Vec::with_capacity(board.len() + 1);
            for p in board.iter().filter(|p| p.opacity > 0.0) {
                let Some((texture, _)) = self.textures.get(&p.file) else { continue };
                let quad = BoardQuad {
                    texture: Arc::clone(texture),
                    size: p.size,
                    place: p.map(),
                    crop: p.crop,
                    opacity: p.opacity,
                    saturation: p.saturation,
                };
                // the one being cropped shows whole under itself, faintly
                if cropping == Some(p.id) && p.crop != board::UNCROPPED {
                    quads.push(BoardQuad { crop: board::UNCROPPED, opacity: p.opacity * 0.25, ..quad.clone() });
                }
                quads.push(quad);
            }
            self.shown = BoardShown::new(gpu, quads);
            self.shown_of = Some((board.to_vec(), self.textures_made, cropping));
        }
        self.shown.clone()
    }

    /// What the GPU's copies take now, bytes.
    #[cfg(test)]
    pub(crate) fn texture_bytes(&self) -> u64 {
        self.textures.values().map(|(t, _)| t.bytes()).sum()
    }
}

impl State {
    /// Whether the pictures show: a plugin holds them shown, on a flat canvas of the app's own.
    pub(crate) fn board_shows(&self) -> bool {
        self.board.on && !self.scene_shown() && self.sphere.is_none() && !self.doc.board.is_empty()
    }

    /// Every picture file the document or any step of the undo history names.
    pub(crate) fn board_files(&self) -> BTreeSet<u64> {
        let mut files: BTreeSet<u64> = self.doc.board.iter().map(|p| p.file).collect();
        let mut add = |doc: &Document| files.extend(doc.board.iter().map(|p| p.file));
        let crops = self.crop_undo.iter().map(|(c, d)| (c, d)).chain(self.crop_redo.iter().map(|(c, d, _)| (c, d)));
        for (canvas, doc) in crops {
            add(doc);
            canvas.history_documents().for_each(&mut add);
        }
        if let Some(canvas) = self.canvas.as_deref() {
            canvas.history_documents().for_each(&mut add);
        }
        // (the one opened with the artwork waited for while it is still being read)
        if let Some(history) = self.opened_history() {
            history.documents().for_each(&mut add);
        }
        if let Some(crop) = self.opened_crop.as_ref() {
            crop.documents().for_each(&mut add);
        }
        files
    }

    /// The pictures put on the canvas for the frame about to be drawn in a window showing `screen`'s
    /// colours, with what they are arranged by. Whether some are still being read.
    pub(crate) fn show_board(&mut self, screen: Profile) -> bool {
        let shows = self.board_shows();
        let marks = if shows && self.arranges() { self.board_marks() } else { Vec::new() };
        let State { board, canvas, gpu, doc, .. } = self;
        let (Some(canvas), Some(gpu)) = (canvas.as_mut(), gpu.as_ref()) else { return false };
        if !shows {
            // (held by nothing, they take nothing)
            if !board.textures.is_empty() || board.reading.is_some() {
                board.let_go_textures();
            }
            canvas.set_board(None, None);
            canvas.set_board_marks(gpu, &[]);
            return false;
        }
        let waits = board.tend(gpu, &doc.board, board_budget(canvas.resident_budget()));
        let shown = board.shown_now(gpu, &doc.board);
        canvas.set_board(shown, crate::frame::colours_to(Profile::Srgb, screen));
        canvas.set_board_marks(gpu, &marks);
        waits
    }

    /// The pictures as the eyedropper sees them: in the canvas's own colours, without the marks.
    /// Whether it is to read window point (`x`, `y`) from them: told to, and one shows there.
    pub(crate) fn show_board_to_pick(&mut self, x: f32, y: f32) -> bool {
        let shows = self.board_shows();
        let on_one = shows
            && self.board.picks
            && self
                .view
                .and_then(|v| v.screen_to_canvas(Vec2::new(x, y)))
                .is_some_and(|p| board::top_at(&self.doc.board, p).is_some());
        let State { board, canvas, gpu, doc, .. } = self;
        let (Some(canvas), Some(gpu)) = (canvas.as_mut(), gpu.as_ref()) else { return false };
        let shown = if shows { board.shown_now(gpu, &doc.board) } else { None };
        let on_one = on_one && shown.is_some();
        canvas.set_board(shown, crate::frame::colours_to(Profile::Srgb, doc.profile));
        canvas.set_board_marks(gpu, &[]);
        on_one
    }

    /// The next frame comes soon, to take the next picture being read.
    pub(crate) fn board_frame_due(&mut self) {
        let due = Instant::now() + READY_LOOK;
        self.frame_due = Some(self.frame_due.map_or(due, |at| at.min(due)));
    }

    /// The document's pictures changed since `before`, as `name` (an undo step): one step with the
    /// change before it where both are part of one `run` (or this is done to pictures just
    /// [`ADDED`]), nothing was done between, and it was just now.
    fn record_board(&mut self, name: &str, run: Option<RunOf>, before: Document) {
        self.revision += 1;
        let Some(canvas) = self.canvas.as_mut() else { return };
        let now = Instant::now();
        let last = self.board.run.take().filter(|last| last.at == canvas.history_at() && now - last.when < RUN_GAP);
        let joined = match (last, &run) {
            (Some(last), Some((what, ids))) if last.of.0 == ADDED && *what == ADDED => {
                Some((ADDED, [last.of.1, ids.clone()].concat()))
            }
            (Some(last), Some((what, ids))) if last.of.0 == ADDED && *what != ADDED => {
                ids.iter().all(|id| last.of.1.contains(id)).then_some(last.of)
            }
            (Some(last), Some(of)) if last.of == *of && of.0 != MORE => Some(last.of),
            _ => None,
        };
        if joined.is_none() {
            canvas.name_next_step(name);
            canvas.record_board(before);
        }
        self.board.run = joined.or(run).map(|of| Run { of, at: canvas.history_at(), when: now });
    }

    /// The plugin is done with its message: what it added is added, and what is set next a change of
    /// its own.
    pub(crate) fn board_message_done(&mut self) {
        self.board.run.take_if(|run| run.of.0 == ADDED);
    }

    /// Where a picture `size` big goes when it isn't told: a canvas pixel to each of its own, its
    /// middle in the middle of what the window shows, upright there.
    fn middle_place(&self, size: [f32; 2]) -> Affine {
        let (w, h) = self.window_size;
        let window = Vec2::new(w as f32 / 2.0, h as f32 / 2.0);
        let canvas = Vec2::new(self.doc.width() as f32 / 2.0, self.doc.height() as f32 / 2.0);
        let at = self.view.filter(|_| w > 0 && h > 0).and_then(|v| v.screen_to_canvas(window)).unwrap_or(canvas);
        let turns = self.view.map_or(0, |v| v.quarter_turns());
        Affine::translate(Vec2::new(-size[0] / 2.0, -size[1] / 2.0))
            .then(Affine::rotate(-(turns as f32) * std::f32::consts::FRAC_PI_2))
            .then(Affine::translate(at))
    }
}

/// What a change sets that is a step of its own (see [`Setting::sets`]).
const MORE: &str = "more";

/// What to set of pictures; what isn't given stays.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Setting {
    pub(crate) place: Option<Affine>,
    /// A map each is moved by besides, canvas pixels.
    pub(crate) by: Option<Affine>,
    pub(crate) opacity: Option<f32>,
    pub(crate) saturation: Option<f32>,
    pub(crate) crop: Option<[f32; 4]>,
    pub(crate) keep_shape: Option<bool>,
}

impl Setting {
    /// What it sets: a slider's one value, changes of which one after another are one step, or more.
    fn sets(&self) -> &'static str {
        let others = self.place.is_some() || self.by.is_some() || self.crop.is_some() || self.keep_shape.is_some();
        match (self.opacity, self.saturation) {
            (Some(_), None) if !others => "opacity",
            (None, Some(_)) if !others => "saturation",
            _ => MORE,
        }
    }

    fn on(&self, p: &mut BoardPicture) {
        let placed = self.place.unwrap_or_else(|| p.map());
        let placed = self.by.map_or(placed, |m| placed.then(m));
        if board::places(placed) {
            p.place = board::place_of(placed);
        }
        let share = |v: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { 1.0 };
        p.opacity = self.opacity.map_or(p.opacity, share);
        p.saturation = self.saturation.map_or(p.saturation, share);
        p.crop = self.crop.map_or(p.crop, board::kept_crop);
        p.keep_shape = self.keep_shape.unwrap_or(p.keep_shape);
    }
}

/// Where in the order pictures go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Order {
    Front,
    Forward,
    Backward,
    Back,
}

/// Why a picture couldn't be added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NotAdded {
    /// The artwork has as many as it may.
    Full,
    /// No flat canvas of the app's own to lay it on.
    Nowhere,
}

impl CanvasSession {
    /// `f` making a change to the pictures, an undo step called `name` (see [`State::record_board`]).
    fn change_board<T>(&self, name: &str, run: Option<RunOf>, f: impl FnOnce(&mut State) -> T) -> T {
        self.change_board_as(name, |_| run, f)
    }

    /// [`CanvasSession::change_board`], the run it is part of known once it is made.
    fn change_board_as<T>(
        &self,
        name: &str,
        run: impl FnOnce(&T) -> Option<RunOf>,
        f: impl FnOnce(&mut State) -> T,
    ) -> T {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.finish_stroke();
        st.settle();
        // a drag under way is let go as it was: what changes them changes them as they were
        st.let_go_of_drag();
        let before = st.doc.clone();
        let out = f(st);
        if st.doc.board != before.board {
            st.record_board(name, run(&out), before);
        }
        self.shared.frame(st);
        out
    }

    /// The artwork's pictures, bottom first, and those picked.
    pub(crate) fn board_pictures(&self) -> (Vec<BoardPicture>, Vec<u64>) {
        let st = self.shared.lock();
        (st.doc.board.clone(), st.board.picked.clone())
    }

    /// `kept` added on top as `set` says, and picked alone (with `also`: besides those picked):
    /// where it isn't told where, a canvas pixel to a pixel of it `size` big, its middle in the
    /// middle of what the window shows, upright there.
    pub(crate) fn board_add(
        &self,
        kept: Kept,
        size: Option<[f32; 2]>,
        set: &Setting,
        also: bool,
    ) -> Result<u64, NotAdded> {
        let size = size.unwrap_or(kept.size);
        let run = |id: &Result<u64, NotAdded>| id.ok().map(|id| (ADDED, vec![id]));
        self.change_board_as(crate::message!("add picture"), run, |st| {
            if !st.lays_pictures() {
                return Err(NotAdded::Nowhere);
            }
            if st.doc.board.len() >= board::MOST_PICTURES {
                return Err(NotAdded::Full);
            }
            let place = set.place.unwrap_or_else(|| st.middle_place(size));
            let id = st.doc.take_id();
            let mut picture = BoardPicture::new(id, kept.file, size, place);
            Setting { place: None, ..set.clone() }.on(&mut picture);
            let Some(picture) = picture.repaired() else { return Err(NotAdded::Nowhere) };
            st.board.keep(kept.file, kept.bytes);
            st.doc.board.push(picture);
            if !also {
                st.board.picked.clear();
            }
            st.board.picked.push(id);
            Ok(id)
        })
    }

    /// `set` on the pictures `ids`: how many there were of them.
    pub(crate) fn board_set(&self, ids: &[u64], set: &Setting) -> usize {
        let moved = set.place.is_some() || set.by.is_some();
        let name = if moved { crate::message!("move pictures") } else { crate::message!("change pictures") };
        self.change_board(name, Some((set.sets(), ids.to_vec())), |st| {
            let mut found = 0;
            for p in st.doc.board.iter_mut().filter(|p| ids.contains(&p.id)) {
                set.on(p);
                found += 1;
            }
            found
        })
    }

    /// The pictures `ids` moved in the order, keeping theirs among themselves.
    pub(crate) fn board_order(&self, ids: &[u64], to: Order) -> usize {
        self.change_board(crate::message!("change pictures"), None, |st| {
            let picked = |p: &BoardPicture| ids.contains(&p.id);
            let pictures = &mut st.doc.board;
            let found = pictures.iter().filter(|p| picked(p)).count();
            let is = |pictures: &[BoardPicture], i: usize| pictures.get(i).is_some_and(picked);
            match to {
                Order::Front => pictures.sort_by_key(picked),
                Order::Back => pictures.sort_by_key(|p| !picked(p)),
                Order::Forward => {
                    for i in (1..pictures.len()).rev() {
                        if is(pictures, i - 1) && !is(pictures, i) {
                            pictures.swap(i - 1, i);
                        }
                    }
                }
                Order::Backward => {
                    for i in 1..pictures.len() {
                        if is(pictures, i) && !is(pictures, i - 1) {
                            pictures.swap(i - 1, i);
                        }
                    }
                }
            }
            found
        })
    }

    /// The pictures `ids` taken away: how many there were of them.
    pub(crate) fn board_remove(&self, ids: &[u64]) -> usize {
        self.change_board(crate::message!("delete pictures"), None, |st| {
            let before = st.doc.board.len();
            st.doc.board.retain(|p| !ids.contains(&p.id));
            before - st.doc.board.len()
        })
    }

    /// Those of `ids` there are, picked.
    pub(crate) fn board_pick(&self, ids: &[u64]) -> Vec<u64> {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.board.picked = st.doc.board.iter().map(|p| p.id).filter(|id| ids.contains(id)).collect();
        let picked = st.board.picked.clone();
        self.shared.frame(st);
        picked
    }

    /// Picture `id` as a PNG, whole.
    pub(crate) fn board_png(&self, id: u64) -> Option<Vec<u8>> {
        let held = {
            let st = self.shared.lock();
            let file = st.doc.board.iter().find(|p| p.id == id)?.file;
            st.board.files.get(&file).cloned()?
        };
        let bytes = held.read().ok()?;
        // (one kept as a PNG is handed over as it is)
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Some(Arc::unwrap_or_clone(bytes));
        }
        let picture = decoded(&bytes, MOST_SIDE)?;
        encoded(picture.width, picture.height, &picture.rgba, false)
    }

    /// Moves and zooms the canvas, keeping its turn, so that all of `rect` (left, top, width and
    /// height, canvas pixels, reaching outside the canvas or not) shows in the window, settling into
    /// place as [`CanvasSession::settle_to_fit`] does.
    pub(crate) fn settle_to_show(&self, rect: [f32; 4]) {
        let mut st = self.shared.lock();
        let Some(from) = st.view.filter(|_| st.window_size.0 > 0 && st.window_size.1 > 0) else { return };
        let [left, top, right, bottom] = st.kept_clear();
        let [x, y, w, h] = rect;
        // how wide and tall it lies on the turned screen
        let (sin, cos) = (from.rotation().sin().abs(), from.rotation().cos().abs());
        let (across, down) = (w * cos + h * sin, w * sin + h * cos);
        let room = |whole: u32, off: f32| (whole as f32 - off).max(1.0);
        let (rw, rh) = (room(st.window_size.0, left + right), room(st.window_size.1, top + bottom));
        let zoom = 0.94 * (rw / across.max(1.0)).min(rh / down.max(1.0));
        let middle = Vec2::new(x + w / 2.0, y + h / 2.0);
        let Some(to) = procraft_engine::view::View::centred(middle, zoom, from.rotation(), st.window_size) else {
            return;
        };
        // (in the middle of what the interface leaves clear, not of the window)
        let by = Vec2::new((left - right) / 2.0, (top - bottom) / 2.0);
        let to = procraft_engine::view::View::from_affine(to.to_screen().then(Affine::translate(by)));
        st.view_motion = Some(crate::ViewMotion { from, to, start: Instant::now(), curve: crate::ViewCurve::Settle });
        self.shared.frame(&mut st);
    }

    /// What is painted of layer `id` as a picture to lay; none if nothing is.
    pub(crate) fn board_of_layer(&self, id: u64) -> Option<Kept> {
        let layer = procraft_engine::document::LayerId(id);
        let (doc, rect, part) = {
            let mut guard = self.shared.lock_finished();
            let st = &mut *guard;
            st.doc.pixel_layer_ids().find(|l| *l == layer)?;
            let rect = st.painted_box(layer).filter(|r| !r.is_empty())?;
            let part = st.start_layer_part(layer, rect)?;
            (st.doc.clone(), rect, part)
        };
        let rgba = crate::project::straight_alpha(&part.pixels().ok()?);
        kept_pixels(&doc, rect.width(), rect.height(), rgba)
    }

    /// The canvas as it shows as a picture to lay.
    pub(crate) fn board_of_canvas(&self) -> Option<Kept> {
        let canvas = self.copy_canvas()?;
        let doc = self.shared.lock().doc.clone();
        kept_pixels(&doc, canvas.width, canvas.height, crate::project::straight_alpha(&canvas.rgba))
    }
}
