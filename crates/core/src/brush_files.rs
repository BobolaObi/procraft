//! Brush, set and library files as other painting apps share them (`.brush`, `.brushset`,
//! `.brushlibrary`): read into the library (a library file as a library of its own), and written
//! from it. A brush's shape and grain images go with it; an image a file only
//! names (one that came with the app that made it) is stood in for by the nearest of ours.

use procraft_engine::brush::{
    Author, Brush, FULL_GRAIN_MOST, FullGrain, GrainFile, MaterialSource, ShapeFile, Source, StockImage, StockImages,
};
use procraft_engine::brushfile::{self, BrushFile, Pick, Pictures, StandIn, Texture};
use procraft_engine::brushlibrary;
use procraft_engine::curve::Curve;
use procraft_engine::stroke::LEAST_ROUNDNESS;
use procraft_engine::textures::{self, TEXTURE_SIZE, grain, shape};

use crate::brush_library::{LibrarySet, Slot, next_number};
pub use crate::plugin_brushes::BrushFileBytes;
use crate::stand_ins::{blank_grain, drawn_grain, drawn_shape};
use crate::stock_images;
use crate::{CanvasSession, MobileError};

/// The set brushes from single brush files go into.
const IMPORTED: &str = "Imported";

/// The size of the preview a brush file carries: the sample stroke's canvas, whole.
const THUMBNAIL: (u32, u32) = (procraft_engine::preview::CANVAS.0 as u32, procraft_engine::preview::CANVAS.1 as u32);

/// The most a brush file's picture may decode to (8192 × 8192 in colour), bytes.
const MOST_PNG_BYTES: usize = 256 << 20;

/// A Photoshop preset's most size (as brush files keep it) for each pixel of its tip: 3.28% of
/// the scale a pixel, as 35 presets of a real file come in elsewhere (8 px reading 26%, 442 px
/// 1448%).
const ABR_SIZE_PER_PIXEL: f32 = 0.03277;

/// How much closer a Photoshop preset's stamps come than its spacing says, in pixels of its tip.
const ABR_SPACING_LESS_PX: f32 = 0.5;

/// A brush file's pictures, made: the shape, the grain if any and the preview (PNGs).
struct Made {
    shape: Vec<u8>,
    grain: Option<Vec<u8>>,
    metallic: Option<Vec<u8>>,
    roughness: Option<Vec<u8>>,
    thumbnail: Vec<u8>,
    author: Option<std::sync::Arc<[u8]>>,
    signature: Option<std::sync::Arc<[u8]>>,
    /// A dual brush's second's (no preview).
    secondary: Option<Box<Made>>,
}

impl Made {
    fn pictures(&self) -> Pictures<'_> {
        Pictures {
            shape_png: &self.shape,
            grain_png: self.grain.as_deref(),
            metallic_png: self.metallic.as_deref(),
            roughness_png: self.roughness.as_deref(),
            thumbnail_png: &self.thumbnail,
            author_png: self.author.as_deref(),
            signature_png: self.signature.as_deref(),
            secondary: self.secondary.as_ref().map(|m| Box::new(m.pictures())),
        }
    }
}

/// Who made `brush`, as its file is to say ("" for ProCraft's own).
fn author_name(brush: &Brush) -> &str {
    brush.author.as_ref().map_or("", |a| a.name.as_str())
}

impl CanvasSession {
    /// The image of a brush file's grain at its own size, and pixels a side, if it can be had.
    fn full_grain(&self, brush: &Brush) -> Option<(u32, std::sync::Arc<Vec<u8>>)> {
        let full = brush.grain_file_now()?.full.as_ref()?;
        Some((full.side, self.shared.lock().grain_store.pixels(full)?))
    }

    /// The image of a brush file's shape at its own size, as a PNG of that size, else the brush's own.
    fn shape_png(&self, brush: &Brush) -> Vec<u8> {
        let full = brush.shape_file_now().map(|f| &f.full);
        let pixels = full.and_then(|f| Some((f.side, self.shared.lock().grain_store.pixels(f)?)));
        match pixels {
            Some((side, pixels)) => sized_gray_png(side, side, &pixels),
            None => gray_png(&shape_pixels(brush)),
        }
    }

    /// `brush` as a file with the grain image [`Self::brush_pictures`] writes keeps it.
    fn as_written(&self, brush: Brush) -> Brush {
        let side = self.full_grain(&brush).map_or_else(|| written_grain_side(&brush), |(side, _)| side);
        brush.with_grain_image_width(side)
    }

    fn brush_pictures(&self, brush: &Brush, id: u64) -> Made {
        // its pictures still in their files (or still to be drawn) read on twins of their own, let
        // go once written: a library of thousands written out held every brush's after (#415)
        let mut apart = brush.clone();
        crate::brushes::each_source(&mut apart, &mut |source| {
            if !source.pixels.is_drawn()
                && let Some(twin) = source.pixels.twin()
            {
                source.pixels = twin;
            }
        });
        let brush = &apart;
        // the preview it came with, else one drawn
        let thumbnail = brush.thumbnail.as_deref().map(<[u8]>::to_vec).unwrap_or_else(|| {
            self.brush_preview_for_file(id, THUMBNAIL.0, THUMBNAIL.1)
                .map(|t| crate::project::rgba_png(t.width, t.height, &t.rgba))
                .unwrap_or_else(|| crate::project::rgba_png(1, 1, &[0, 0, 0, 0]))
        });
        let author = brush.author.as_ref();
        Made {
            shape: self.shape_png(brush),
            grain: match self.full_grain(brush) {
                Some((side, pixels)) => Some(sized_gray_png(side, side, &pixels)),
                None => grain_pixels(brush).map(|p| {
                    let (side, pixels) = written_grain(brush, p);
                    sized_gray_png(side, side, &pixels)
                }),
            },
            metallic: material_pixels(&brush.metallic).map(|p| gray_png(&p)),
            roughness: material_pixels(&brush.roughness).map(|p| gray_png(&p)),
            thumbnail,
            author: author.and_then(|a| a.picture.clone()),
            signature: author.and_then(|a| a.signature.clone()),
            secondary: brush.secondary.as_ref().map(|second| {
                Box::new(Made {
                    shape: self.shape_png(second),
                    grain: match self.full_grain(second) {
                        Some((side, pixels)) => Some(sized_gray_png(side, side, &pixels)),
                        None => grain_pixels(second).map(|p| gray_png(&p)),
                    },
                    metallic: material_pixels(&second.metallic).map(|p| gray_png(&p)),
                    roughness: material_pixels(&second.roughness).map(|p| gray_png(&p)),
                    thumbnail: Vec::new(),
                    author: None,
                    signature: None,
                    secondary: None,
                })
            }),
        }
    }
}

/// Other apps' brush files, by the endings of their names: Photoshop's, GIMP's brushes, pipes and
/// generated brushes, Krita's presets and bundles, Clip Studio's sub tools.
pub const OTHER_BRUSH_EXTENSIONS: [&str; 8] = ["abr", "gbr", "gih", "vbr", "kpp", "bundle", "sut", "sutg"];

/// Whether `bytes` are a zip holding brushes (a brush's archive, or a set's list), whatever the
/// file is called: a brush or set file sent on as a plain zip.
#[uniffi::export]
pub fn is_brush_zip(bytes: Vec<u8>) -> bool {
    procraft_engine::zip::ZipReader::new(&bytes)
        .is_some_and(|zip| brush_names(zip.names()) || !packed_files(zip.names()).is_empty())
}

/// Whether a zip holding `names` holds brushes (a library's among them).
pub(crate) fn brush_names<'n>(names: impl Iterator<Item = &'n str>) -> bool {
    let names: Vec<&str> = names.collect();
    names.iter().any(|n| *n == "Brush.archive" || *n == "brushset.plist" || n.ends_with("/Brush.archive"))
        || brushlibrary::is_library(names.iter().copied())
}

/// The brush files (ours and other apps', by their endings) in a zip holding `names`, in its order:
/// a pack of them, as packs are handed around. None in an artwork's archive; what a Mac's zip
/// keeps beside each file isn't one.
pub(crate) fn packed_files<'n>(names: impl Iterator<Item = &'n str>) -> Vec<&'n str> {
    let names: Vec<&str> = names.collect();
    if names.contains(&"Document.archive") {
        return Vec::new();
    }
    let is_brushes = |name: &&str| {
        let file = file_in(name);
        let ending = file.rsplit_once('.').map_or("", |(_, ending)| ending);
        !name.starts_with("__MACOSX/")
            && !file.starts_with('.')
            && ["brush", "brushset", brushlibrary::EXTENSION]
                .iter()
                .chain(&OTHER_BRUSH_EXTENSIONS)
                .any(|e| e.eq_ignore_ascii_case(ending))
    };
    names.into_iter().filter(is_brushes).collect()
}

/// The file's own name in `path`, a zip's.
fn file_in(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The most of a file in a pack that is unpacked, bytes: it is held whole while it is read, so a
/// third of what the device can spare (where it can say).
fn most_packed() -> usize {
    let spare = crate::plugin_run::memory_available().map_or(1 << 30, |bytes| bytes / 3);
    usize::try_from(spare).unwrap_or(1 << 30).clamp(64 << 20, 1 << 30)
}

/// The brushes in the brush files in `zip` ([`packed_files`]; the zip at `path`, if it is a file),
/// read one after another, so that no more than one is held: a set file's as its own set, another
/// app's as a set called after its file, and brushes each in a file as a set called after their
/// folder (`stem` with none). A zip in the zip isn't looked into. None if none could be read, or
/// `reading` was stopped.
fn read_pack(
    zip: &procraft_engine::zip::ZipReader<'_>,
    path: Option<&std::path::Path>,
    stem: &str,
    reading: &BrushFileReading,
) -> Option<ReadBrushes> {
    let files = packed_files(zip.names());
    let set = |name: String, brushes| ReadBrushes::Set { name, brushes, file: None, note: None, missed: None };
    let (mut sets, mut unread) = (Vec::new(), Vec::new());
    // the sets of brushes each in a file: where among the sets, their folder and name, the brushes
    let mut loose: Vec<(usize, &str, Vec<Brush>)> = Vec::new();
    for (i, &file) in files.iter().enumerate() {
        reading.part(i, files.len());
        let fits = zip.size(file).is_some_and(|size| size <= most_packed());
        let bytes = if fits { zip.read(file) } else { None };
        let read = bytes.and_then(|bytes| read_packed(bytes, file, path, reading));
        if reading.cancelled() {
            return None;
        }
        match read {
            None => unread.push(file_in(file).to_owned()),
            Some(ReadBrushes::One(brush)) => {
                let folder = file.rsplit_once('/').map_or("", |(folder, _)| folder);
                match loose.iter_mut().find(|(_, f, _)| *f == folder) {
                    Some((_, _, brushes)) => brushes.push(*brush),
                    None => loose.push((sets.len(), folder, vec![*brush])),
                }
            }
            // (its sets beside the others': the library in use stays)
            Some(ReadBrushes::Library { sets: inside, .. }) if files.len() > 1 => {
                sets.extend(
                    inside.into_iter().filter(|s| !s.2.is_empty()).map(|(name, _, brushes)| set(name, brushes)),
                );
            }
            Some(read) => sets.push(read),
        }
    }
    // (all read, the last too where it couldn't be)
    reading.part(files.len(), files.len());
    // (from the last, so that the places before hold)
    for (at, folder, mut brushes) in loose.into_iter().rev() {
        if files.len() == 1
            && let Some(brush) = brushes.pop()
        {
            return Some(ReadBrushes::One(Box::new(brush)));
        }
        let name = if folder.is_empty() { stem } else { file_in(folder) };
        sets.insert(at, set(name.to_owned(), brushes));
    }
    if sets.len() <= 1 && unread.is_empty() {
        return sets.pop();
    }
    (!sets.is_empty()).then_some(ReadBrushes::Several { sets, unread })
}

/// The brushes in `bytes`, the file called `file` in the pack at `path` (if it is a file).
fn read_packed(
    bytes: Vec<u8>,
    file: &str,
    path: Option<&std::path::Path>,
    reading: &BrushFileReading,
) -> Option<ReadBrushes> {
    let name = file_in(file);
    let (stem, ending) = name.rsplit_once('.').unwrap_or((name, ""));
    let stem = stem.trim();
    if !OTHER_BRUSH_EXTENSIONS.iter().any(|o| o.eq_ignore_ascii_case(ending)) {
        let zip = procraft_engine::zip::ZipReader::new(&bytes)?;
        return read_archive(&zip, ending, stem, reading).or_else(|| {
            let brush = reading.made(Some(brushfile::read_zip(&zip)?))?;
            Some(ReadBrushes::One(Box::new(brush)))
        });
    }
    // (one the app reads no brush from still comes, for the brush engines of plugins on)
    let (set_name, brushes, note, missed) = match other_brushes(&bytes, stem.to_owned()) {
        Ok(read) => read,
        Err(_) => (stem.to_owned(), Vec::new(), None, None),
    };
    // (read from the pack again as an engine gets it, not held till then)
    let from = match path {
        Some(path) => BrushFileBytes::Packed { zip: path.to_owned(), file: file.to_owned() },
        None => BrushFileBytes::Memory(bytes.into()),
    };
    Some(ReadBrushes::Set { name: set_name, brushes, file: Some((name.to_owned(), from)), note, missed })
}

/// Brushes read from a file, not yet in the library: reading another app's takes a while, so it
/// can be done off the interface's thread and the brushes added on it after
/// ([`CanvasSession::add_read_brushes`]), quickly.
pub enum ReadBrushes {
    /// A set of their own at the top of the library (a set file's, or another app's brushes),
    /// called `name` ("Imported" if that is blank); another app's with its file (its name, if
    /// known, and where its bytes are), for a plugin's brush engine to make brushes of too; and
    /// what to say of them once they come in with no engine's making them (see [`ibis_note`]); and
    /// what of the file couldn't be read, said however they come in (a picture's QR codes seen but
    /// not read, see [`missed_said`]).
    Set {
        name: String,
        brushes: Vec<Brush>,
        file: Option<(String, BrushFileBytes)>,
        note: Option<String>,
        missed: Option<String>,
    },
    /// One brush, at the top of the "Imported" set.
    One(Box<Brush>),
    /// A file of ours from before (a set, or a brush for the set shown), as its text.
    Text(String),
    /// A library of their own called `name` (numbered if another has it): its sets (name, icon,
    /// brushes) and its tools' brushes (paint, erase, smudge).
    Library { name: String, sets: Vec<(String, u32, Vec<Brush>)>, tools: [(usize, usize); 3] },
    /// A pack's: the sets of the brush files in a zip (each a [`ReadBrushes::Set`]), the first to
    /// come at the top, and the names of those that couldn't be read.
    Several { sets: Vec<ReadBrushes>, unread: Vec<String> },
}

/// A library file's sets in `bytes`, as a library called `name`; none if it isn't one.
fn read_library(bytes: &[u8], name: String) -> Option<ReadBrushes> {
    let zip = procraft_engine::zip::ZipReader::new(bytes)?;
    Some(library_brushes(brushlibrary::read_with(&zip, |f| Some(brush_from(&f)))?, name))
}

/// A library file's sets (their brushes made already) as a library called `name`.
fn library_brushes(file: brushlibrary::LibraryFile<Brush>, name: String) -> ReadBrushes {
    let sets = file
        .sets
        .into_iter()
        .map(|set| {
            // its icon as the stock set it names has it
            let icon = crate::brush_library::shipped_icon(set.icon.as_deref().unwrap_or(&set.name));
            (set.name, icon, set.brushes)
        })
        .collect();
    // the file's tools are paint, smudge and erase
    let [paint, smudge, erase] = file.tools;
    ReadBrushes::Library { name, sets, tools: [paint, erase, smudge].map(|t| t.unwrap_or((0, 0))) }
}

/// Our brush file's or set file's brushes in `bytes`.
fn read_ours(bytes: &[u8]) -> Option<ReadBrushes> {
    if let Some((name, files)) = brushfile::read_set(bytes) {
        return Some(ReadBrushes::Set {
            name,
            brushes: files.iter().map(brush_from).collect(),
            file: None,
            note: None,
            missed: None,
        });
    }
    Some(ReadBrushes::One(Box::new(brush_from(&brushfile::read(bytes)?))))
}

/// Another app's brushes in `bytes` (see [`CanvasSession::import_other_brushes`]), in a set
/// called `name` unless the file names its own, the file called `file_name` if that is known;
/// none if it holds none.
fn read_other(bytes: &[u8], name: String, file_name: &str) -> Option<ReadBrushes> {
    read_other_saying(bytes, name, file_name).ok()
}

/// The same, or why it holds none if that is worth saying (a picture's QR codes that aren't
/// brushes, or couldn't be read).
fn read_other_saying(bytes: &[u8], name: String, file_name: &str) -> Result<ReadBrushes, Option<String>> {
    let (name, brushes, note, missed) = other_brushes(bytes, name)?;
    if brushes.is_empty() {
        return Err(None);
    }
    let file = Some((file_name.to_owned(), BrushFileBytes::Memory(bytes.into())));
    Ok(ReadBrushes::Set { name, brushes, file, note, missed })
}

/// The brushes in a file the user chose, called `file_name` (if known), as
/// [`CanvasSession::import_any_brushes`] takes them, not yet added: another app's when its name
/// says so (see [`OTHER_BRUSH_EXTENSIONS`]); else ours (a brush or set file, or one of ours from
/// before), then another app's told apart by its contents. None if the file holds none.
pub fn read_any_brushes(bytes: &[u8], file_name: Option<String>) -> Option<ReadBrushes> {
    read_any_brushes_saying(bytes, file_name).ok()
}

/// The same, or why the file holds none if that is worth saying (see [`read_other_saying`]).
fn read_any_brushes_saying(bytes: &[u8], file_name: Option<String>) -> Result<ReadBrushes, Option<String>> {
    let name = file_name.unwrap_or_default();
    let stem = name.rsplit_once('.').map_or(name.as_str(), |(stem, _)| stem).trim().to_owned();
    let other = name
        .rsplit_once('.')
        .is_some_and(|(_, ext)| OTHER_BRUSH_EXTENSIONS.iter().any(|o| o.eq_ignore_ascii_case(ext)));
    // a library, by its name or by what the zip holds
    let library = name.rsplit_once('.').is_some_and(|(_, ext)| ext.eq_ignore_ascii_case(brushlibrary::EXTENSION))
        || procraft_engine::zip::ZipReader::new(bytes).is_some_and(|zip| brushlibrary::is_library(zip.names()));
    if library && let Some(read) = read_library(bytes, stem.clone()) {
        return Ok(read);
    }
    if other {
        // (one the app reads no brush from still comes, for the brush engines of plugins on: a
        // bundle of brushes only one of them draws)
        let file = Some((name.clone(), BrushFileBytes::Memory(bytes.into())));
        return Ok(read_other(bytes, stem.clone(), &name).unwrap_or(ReadBrushes::Set {
            name: stem,
            brushes: Vec::new(),
            file,
            note: None,
            missed: None,
        }));
    }
    let ours = read_ours(bytes).or_else(|| {
        let text = std::str::from_utf8(bytes).ok().filter(|t| crate::brush_library::is_brush_text(t))?;
        Some(ReadBrushes::Text(text.to_owned()))
    });
    let ours = ours.or_else(|| {
        let zip = procraft_engine::zip::ZipReader::new(bytes).filter(|zip| !is_bundle(zip))?;
        read_pack(&zip, None, &stem, &BrushFileReading::default())
    });
    match ours {
        Some(read) => Ok(read),
        None => read_other_saying(bytes, if stem.is_empty() { IMPORTED.into() } else { stem }, &name),
    }
}

impl CanvasSession {
    /// Adds brushes read from a file ([`read_any_brushes`]) to the library: a set of their own at
    /// the top, one brush to the top of the "Imported" set (made at the top of the library if
    /// there isn't one), one of ours from before as its file says (a brush into the set of number
    /// `shown`, the first if that is gone). Returns the set they went into, or none if they couldn't
    /// be added.
    pub fn add_read_brushes(&self, read: ReadBrushes, shown: u64) -> Option<u32> {
        match read {
            ReadBrushes::Set { name, mut brushes, file, .. } => {
                // the brush engines of plugins on make brushes of another app's file too
                let hooks = self.shared.lock().hooks.clone();
                if let (Some(hooks), Some((file_name, bytes))) = (hooks, file) {
                    let (following, limits) = (Default::default(), crate::plugin_run::ImportLimits::now());
                    let made =
                        crate::plugin_brushes::make_brushes_following(&hooks, &file_name, &bytes, &following, limits);
                    crate::plugin_brushes::join_made(&mut brushes, made.map(|m| m.made).unwrap_or_default());
                }
                if brushes.is_empty() {
                    return None;
                }
                let mut st = self.shared.lock();
                brushes.iter_mut().for_each(|b| st.grain_store.take(b));
                // (the big pictures of the stock images a set's brushes name are made as each is
                // chosen, not all of them now)
                let name = if name.trim().is_empty() { IMPORTED.to_owned() } else { name.trim().to_owned() };
                let slots = Slot::fresh(brushes.len());
                let (id, icon) = (next_number(), crate::brush_library::IMPORTED_ICON);
                st.library.insert(0, LibrarySet { id, name, stock_name: None, brushes, slots, icon, plugin: None });
                st.move_brush_refs(|(rs, ri)| Some((rs + 1, ri)));
                Some(0)
            }
            ReadBrushes::One(mut brush) => {
                let mut st = self.shared.lock();
                st.grain_store.take(&mut brush);
                crate::big_pictures::make_ahead(crate::big_pictures::reached_by(&brush));
                let at = match st.library.iter().position(|s| s.name == IMPORTED) {
                    Some(at) => at,
                    None => {
                        st.library.insert(
                            0,
                            LibrarySet {
                                id: next_number(),
                                name: IMPORTED.to_owned(),
                                stock_name: Some(false),
                                brushes: Vec::new(),
                                slots: Vec::new(),
                                icon: crate::brush_library::IMPORTED_ICON,
                                plugin: None,
                            },
                        );
                        st.move_brush_refs(|(rs, ri)| Some((rs + 1, ri)));
                        0
                    }
                };
                let entry = st.library.get_mut(at)?;
                entry.brushes.insert(0, *brush);
                entry.slots.insert(0, Slot::new(None));
                st.move_brush_refs(|(rs, ri)| Some(if rs == at { (rs, ri + 1) } else { (rs, ri) }));
                Some(at as u32)
            }
            ReadBrushes::Text(text) => self.import_brush_file(shown, &text),
            ReadBrushes::Library { name, sets, tools } => self.add_brush_library(name, sets, tools),
            ReadBrushes::Several { sets, .. } => {
                // each goes to the top: the last first
                let mut into = None;
                for set in sets.into_iter().rev() {
                    into = self.add_read_brushes(set, shown).or(into);
                }
                into
            }
        }
    }
}

/// The brush engines of plugins on, as a session goes through them: what another app's brush
/// file read off the interface's thread is handed to there too (see [`BrushEngines::make`]), so
/// that adding its brushes takes no time.
#[derive(Clone)]
pub struct BrushEngines(Option<std::sync::Arc<crate::hooks::Hooks>>);

impl BrushEngines {
    /// The brush engines of the plugins on `hooks` (none: no plugin's).
    #[cfg(test)]
    pub(crate) fn of(hooks: Option<std::sync::Arc<crate::hooks::Hooks>>) -> BrushEngines {
        BrushEngines(hooks)
    }

    /// `read` with what the brush engines on make of its file joined to its brushes, the file let
    /// go: a long call, not for the interface's thread.
    pub fn make(&self, read: ReadBrushes) -> ReadBrushes {
        self.make_following(read, &BrushFileReading::default())
    }

    /// The same, `reading` told how much of the file the engine has read and able to stop it (each
    /// engine has an import's limits, see [`crate::plugin_run::ImportLimits`]); once made, it says
    /// what came in, or what went wrong ([`BrushFileReading::notice`]).
    pub fn make_following(&self, read: ReadBrushes, reading: &BrushFileReading) -> ReadBrushes {
        self.make_within(read, reading, crate::plugin_run::ImportLimits::now())
    }

    pub(crate) fn make_within(
        &self,
        read: ReadBrushes,
        reading: &BrushFileReading,
        limits: crate::plugin_run::ImportLimits,
    ) -> ReadBrushes {
        match (read, &self.0) {
            (ReadBrushes::Several { sets, mut unread }, _) => {
                // each as if alone; what they say then said together
                let (mut made, mut title, mut said) = (Vec::new(), None, Vec::<String>::new());
                for set in sets {
                    let file = match &set {
                        ReadBrushes::Set { file: Some((file, _)), .. } => file.clone(),
                        _ => String::new(),
                    };
                    reading.told(None);
                    let set = self.make_within(set, reading, limits);
                    if reading.cancelled() {
                        reading.told(Some((None, crate::tr(IMPORT_CANCELLED).to_owned())));
                        return ReadBrushes::Several { sets: Vec::new(), unread: Vec::new() };
                    }
                    // one neither the app nor an engine made a brush of
                    if matches!(&set, ReadBrushes::Set { brushes, .. } if brushes.is_empty()) {
                        unread.push(file);
                        continue;
                    }
                    title = title.or_else(|| reading.notice_title());
                    said.extend(reading.notice().filter(|n| !said.contains(n)));
                    made.push(set);
                }
                said.extend(unread_said(&unread));
                reading.told((!said.is_empty()).then(|| (title, said.join("\n"))));
                ReadBrushes::Several { sets: made, unread: Vec::new() }
            }
            (ReadBrushes::Set { name, mut brushes, file: Some((file_name, bytes)), note, missed }, Some(hooks)) => {
                reading.told(None);
                reading.engine_starts(&bytes);
                let made = crate::plugin_brushes::make_brushes_following(
                    hooks,
                    &file_name,
                    &bytes,
                    &reading.following(),
                    limits,
                );
                drop(bytes);
                reading.engine_ends();
                if let Some(made) = made {
                    let trouble = made.trouble.clone();
                    crate::plugin_brushes::join_made(&mut brushes, made.made);
                    let built_in = brushes.iter().filter(|b| b.engine.is_none()).count();
                    let cancelled = reading.cancelled()
                        || trouble.as_ref().is_some_and(|(_, t)| *t == crate::plugin_brushes::ImportTrouble::Cancelled);
                    reading.told(Some(if cancelled {
                        (None, crate::tr(IMPORT_CANCELLED).to_owned())
                    } else {
                        let (title, said) = match trouble {
                            Some((label, why)) => trouble_notice(&label, why, made.pack),
                            // (with more to say than passes by: an alert, under the engine's name)
                            None => match made.said {
                                Some((label, words)) => {
                                    let came = brushes_notice(brushes.len(), built_in);
                                    (Some(label), format!("{came}\n\n{words}"))
                                }
                                None => (None, brushes_notice(brushes.len(), built_in)),
                            },
                        };
                        (title, and_missed(Some(said), missed).unwrap_or_default())
                    }));
                } else {
                    // no engine on reads it: what the app's own reading left out, said once
                    let title = note.as_ref().map(|_| crate::tr(IBIS_NOTE_TITLE).to_owned());
                    if let Some(said) = and_missed(note, missed) {
                        reading.told(Some((title, said)));
                    }
                }
                ReadBrushes::Set { name, brushes, file: None, note: None, missed: None }
            }
            (ReadBrushes::Set { name, brushes, file, note, missed }, _) if note.is_some() || missed.is_some() => {
                let title = note.as_ref().map(|_| crate::tr(IBIS_NOTE_TITLE).to_owned());
                if let Some(said) = and_missed(note, missed) {
                    reading.told(Some((title, said)));
                }
                ReadBrushes::Set { name, brushes, file, note: None, missed: None }
            }
            (read, _) => read,
        }
    }
}

/// What an import says (`said`), then what of its file couldn't be read (`missed`), if anything.
fn and_missed(said: Option<String>, missed: Option<String>) -> Option<String> {
    match (said, missed) {
        (Some(said), Some(missed)) => Some(format!("{said} {missed}")),
        (said, missed) => said.or(missed),
    }
}

/// What a pack some of whose files couldn't be read says: their names, the first few of many.
fn unread_said(unread: &[String]) -> Option<String> {
    const NAMED: usize = 3;
    let mut names = unread.iter().take(NAMED).cloned().collect::<Vec<_>>().join(", ");
    if unread.len() > NAMED {
        names.push('\u{2026}');
    }
    (!unread.is_empty()).then(|| crate::trf(crate::message!("{0} couldn't be read"), &[("0", &names)]))
}

/// What an import stopped with Cancel says.
pub const IMPORT_CANCELLED: &str = crate::message!("Import cancelled. No brushes were added.");

/// What a plugin's brush engine having made a file's brushes says: how many came in, and how many
/// of them the app's own reading draws.
fn brushes_notice(all: usize, built_in: usize) -> String {
    match (all, built_in) {
        (1, 0) => crate::tr("1 brush imported.").to_owned(),
        (_, 0) => crate::trf("{0} brushes imported.", &[("0", &all)]),
        (1, _) => crate::trf("1 brush imported, {0} drawn by the built-in reader.", &[("0", &built_in)]),
        _ => crate::trf("{0} brushes imported, {1} drawn by the built-in reader.", &[("0", &all), ("1", &built_in)]),
    }
}

/// What an engine (`label`) that couldn't make a file's brushes says, as a title and what follows:
/// why, that they came in as the app read them, and that it is still on.
fn trouble_notice(label: &str, why: crate::plugin_brushes::ImportTrouble, pack: bool) -> (Option<String>, String) {
    use crate::plugin_brushes::ImportTrouble;
    use crate::{message, trf};
    let (title, happened) = match (why, pack) {
        (ImportTrouble::TooBig, true) => {
            (message!("Pack too big for {0}"), message!("This pack is too big for {0} on this device."))
        }
        (ImportTrouble::TooBig, false) => {
            (message!("File too big for {0}"), message!("This file is too big for {0} on this device."))
        }
        (ImportTrouble::TooSlow, true) => {
            (message!("{0} took too long"), message!("{0} took too long with this pack."))
        }
        (ImportTrouble::TooSlow, false) => {
            (message!("{0} took too long"), message!("{0} took too long with this file."))
        }
        (_, true) => (message!("{0} couldn't read this pack"), message!("{0} couldn't read this pack.")),
        (_, false) => (message!("{0} couldn't read this file"), message!("{0} couldn't read this file.")),
    };
    let happened = trf(happened, &[("0", &label)]);
    let text = trf(
        "{0} Its brushes came in with the built-in reader instead, so they may look a little different. {1} is still on.",
        &[("0", &happened), ("1", &label)],
    );
    (Some(trf(title, &[("0", &label)])), text)
}

impl CanvasSession {
    /// The brush engines its brushes go through now (see [`BrushEngines`]).
    pub fn brush_engines(&self) -> BrushEngines {
        BrushEngines(self.shared.lock().hooks.clone())
    }
}

/// Brushes read from a file for an app's interface (Android's) to add on its own thread once
/// nothing there holds a library place (see [`ReadBrushes`]); the first add takes them.
#[derive(uniffi::Object)]
pub struct BrushesRead(std::sync::Mutex<Option<ReadBrushes>>);

/// The brushes in a file the user chose, called `file_name` (if known), read as
/// [`read_any_brushes`] reads them, not yet added; none if it holds none.
#[uniffi::export]
pub fn read_brushes(bytes: Vec<u8>, file_name: Option<String>) -> Option<std::sync::Arc<BrushesRead>> {
    read_any_brushes(&bytes, file_name).map(|read| std::sync::Arc::new(BrushesRead(std::sync::Mutex::new(Some(read)))))
}

/// How far reading a brush file ([`read_brushes_file`]) has come, and whether it is to stop: the
/// interface shows the one and may ask for the other, from another thread.
#[derive(uniffi::Object, Default)]
pub struct BrushFileReading {
    /// Brushes read so far, of how many there are (none known yet: 0).
    done: std::sync::atomic::AtomicUsize,
    of: std::sync::atomic::AtomicUsize,
    /// Which of a pack's files is being read, of how many (0: not a pack).
    part: std::sync::atomic::AtomicUsize,
    parts: std::sync::atomic::AtomicUsize,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// While a plugin's brush engine makes its brushes of the file: the file's size (0 while none
    /// is at it), and how far into it the engine has read.
    engine_size: std::sync::atomic::AtomicU64,
    engine_read: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// What to say once an engine has had the file (a title, if it is to be asked to be read, and
    /// the text): what came in, or what went wrong.
    notice: std::sync::Mutex<Option<(Option<String>, String)>>,
    /// The brushes' folder each brush read puts its pictures in as it is read, not holding them
    /// (see `brush_pictures::spill`); none: held.
    spill_to: std::sync::Mutex<Option<std::path::PathBuf>>,
    /// The makers' pictures and signatures read so far, by their bytes' hash: every brush of a set
    /// naming the same shares one (each held its own, a set's maker's picture thousands of times).
    makers: std::sync::Mutex<std::collections::HashMap<u64, std::sync::Arc<[u8]>>>,
}

#[uniffi::export]
impl BrushFileReading {
    #[uniffi::constructor]
    pub fn new() -> std::sync::Arc<BrushFileReading> {
        std::sync::Arc::new(BrushFileReading::default())
    }

    /// How far the reading has come, 0..1 (0 while it doesn't know how many brushes there are).
    pub fn progress(&self) -> f32 {
        let of = self.of.load(std::sync::atomic::Ordering::Relaxed);
        let done = self.done.load(std::sync::atomic::Ordering::Relaxed);
        let read = if of == 0 { 0.0 } else { (done as f32 / of as f32).min(1.0) };
        match self.parts.load(std::sync::atomic::Ordering::Relaxed) {
            0 => read,
            parts => ((self.part.load(std::sync::atomic::Ordering::Relaxed) as f32 + read) / parts as f32).min(1.0),
        }
    }

    /// Stops the reading: it reads no more brushes, and what it read is let go.
    pub fn cancel(&self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// While a plugin's brush engine makes its brushes of the file ("Importing brushes"): the
    /// file's size in bytes; 0 while none is at it.
    pub fn engine_size(&self) -> u64 {
        self.engine_size.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// How far into the file the engine has read, 0..1, by the bytes it had the app unpack or decode
    /// (a pack is read through in order, what it doesn't need passed over; it may end short of 1).
    pub fn engine_progress(&self) -> f32 {
        let size = self.engine_size();
        let read = self.engine_read.load(std::sync::atomic::Ordering::Relaxed);
        if size == 0 { 0.0 } else { (read as f64 / size as f64).min(1.0) as f32 }
    }

    /// Once a plugin's brush engine has had the file: what to tell ("120 brushes imported.", or that
    /// the file was too big for it and its brushes came in with the built-in reader); none if no
    /// engine read it.
    pub fn notice(&self) -> Option<String> {
        Some(self.notice.lock().ok()?.as_ref()?.1.clone())
    }

    /// The title of the notice, when it says what went wrong: shown with an OK, as it is too long
    /// to pass by; none for a notice that passes ("120 brushes imported.").
    pub fn notice_title(&self) -> Option<String> {
        self.notice.lock().ok()?.as_ref()?.0.clone()
    }
}

impl BrushFileReading {
    pub fn cancelled(&self) -> bool {
        self.stop.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// What an engine's import is followed by: this reading's Cancel, and how far into the file it
    /// has read.
    pub(crate) fn following(&self) -> crate::plugin_run::Following {
        crate::plugin_run::Following {
            cancel: Some(std::sync::Arc::clone(&self.stop)),
            read: Some(std::sync::Arc::clone(&self.engine_read)),
        }
    }

    /// An engine starts on `file`.
    fn engine_starts(&self, file: &BrushFileBytes) {
        let size = match file {
            BrushFileBytes::Memory(bytes) => bytes.len() as u64,
            BrushFileBytes::Disk(path) => std::fs::metadata(path).map_or(1, |m| m.len().max(1)),
            BrushFileBytes::Packed { zip, file } => procraft_engine::zip::ZipReader::open(zip)
                .and_then(|zip| zip.size(file))
                .map_or(1, |size| (size as u64).max(1)),
        };
        self.engine_read.store(0, std::sync::atomic::Ordering::Relaxed);
        self.engine_size.store(size, std::sync::atomic::Ordering::Relaxed);
    }

    fn engine_ends(&self) {
        self.engine_size.store(0, std::sync::atomic::Ordering::Relaxed);
    }

    fn told(&self, notice: Option<(Option<String>, String)>) {
        if let Ok(mut told) = self.notice.lock() {
            *told = notice;
        }
    }

    /// File `at` of a pack's `parts` is read next (0 of 0: not a pack's).
    fn part(&self, at: usize, parts: usize) {
        self.begin(0);
        self.part.store(at, std::sync::atomic::Ordering::Relaxed);
        self.parts.store(parts, std::sync::atomic::Ordering::Relaxed);
    }

    /// There are `of` brushes to read.
    fn begin(&self, of: usize) {
        self.done.store(0, std::sync::atomic::Ordering::Relaxed);
        self.of.store(of, std::sync::atomic::Ordering::Relaxed);
    }

    /// `file` made a brush, unless the reading was stopped; counted.
    /// `brush`'s maker's picture and signature (and its second's) shared with the brushes read
    /// before it that have the same.
    fn share_makers(&self, brush: &mut Brush) {
        let mut makers = self.makers.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(author) = brush.author.as_mut() {
            for picture in [&mut author.picture, &mut author.signature].into_iter().flatten() {
                let shared = makers.entry(crate::project::pixels_hash(picture)).or_insert_with(|| picture.clone());
                if **shared == **picture {
                    *picture = std::sync::Arc::clone(shared);
                }
            }
        }
        drop(makers);
        if let Some(second) = brush.secondary.as_deref_mut() {
            self.share_makers(second);
        }
    }

    fn made(&self, file: Option<BrushFile>) -> Option<Brush> {
        if self.cancelled() {
            return None;
        }
        // its pictures decoded only once they fit in memory beside the other brushes' read meanwhile
        // (side by side, a set's big pictures decoded all at once closed the app, #548)
        let mut brush = file.map(|f| procraft_engine::par::holding(decoding_bytes(&f), || brush_from(&f)));
        if let Some(brush) = brush.as_mut() {
            self.share_makers(brush);
        }
        let spill_to = self.spill_to.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        if let (Some(brush), Some(dir)) = (brush.as_mut(), spill_to) {
            crate::brush_pictures::spill(
                &dir.join(crate::brush_pictures::FOLDER),
                &crate::grain_store::folder_in(&dir),
                brush,
            );
        }
        self.done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        brush
    }
}

/// How much memory reading one brush of an archive holds beside its pictures decoded, at the
/// least: its files, and what is made of them (its shape and grain at up to 1024 a side). A few
/// are read side by side, as many as fit in the budget for such work; their pictures are decoded
/// only as many at once as fit in it too ([`decoding_bytes`]).
const BRUSH_READ_BYTES: usize = 8 << 20;

/// A library's or a set file's brushes in `zip` (its name's ending `ending`, `stem` without it), a
/// brush at a time, `reading` following; none if it is neither, or the reading was stopped.
fn read_archive(
    zip: &procraft_engine::zip::ZipReader<'_>,
    ending: &str,
    stem: &str,
    reading: &BrushFileReading,
) -> Option<ReadBrushes> {
    if ending.eq_ignore_ascii_case(brushlibrary::EXTENSION) || brushlibrary::is_library(zip.names()) {
        reading.begin(zip.names().filter(|n| n.ends_with(".brush")).count());
        let file = brushlibrary::read_with(zip, |f| reading.made(Some(f)));
        if reading.cancelled() {
            return None;
        }
        if let Some(file) = file {
            return Some(library_brushes(file, stem.to_owned()));
        }
    }
    let (set_name, folders) = brushfile::set_folders(zip)?;
    reading.begin(folders.len());
    // as many side by side as their files fit, by the biggest brush's (their pictures held
    // to the budget as they are decoded)
    let mut sizes: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for f in zip.facts() {
        if let Some((folder, _)) = f.name.split_once('/') {
            let size = sizes.entry(folder).or_default();
            *size = size.saturating_add(f.size);
        }
    }
    let each = sizes.values().max().map_or(0, |&s| s.saturating_mul(2)).max(BRUSH_READ_BYTES);
    let made = procraft_engine::par::side_by_side_within(&folders, each, |folder| {
        reading.made(brushfile::read_folder(zip, folder))
    });
    if reading.cancelled() {
        return None;
    }
    let brushes: Vec<Brush> = made.into_iter().flatten().flatten().collect();
    (!brushes.is_empty()).then_some(ReadBrushes::Set { name: set_name, brushes, file: None, note: None, missed: None })
}

/// Whether `zip` is another app's bundle of brushes, whatever it is called: read as one, not as a
/// pack of the files in it.
fn is_bundle(zip: &procraft_engine::zip::ZipReader<'_>) -> bool {
    zip.names().any(|n| n == "META-INF/manifest.xml")
}

/// The brushes in the file at `path` the user chose, called `file_name` (if known), as
/// [`read_any_brushes`] reads them, not yet added. A brush, set or library file (an archive) is
/// read a brush at a time, each made a brush as it is read and its file's bytes let go, so however
/// big the archive only a few brushes' files are held at once; `reading` follows it and can stop
/// it (it then reads as none). Another kind of file is read whole. None if it holds no brushes.
pub fn read_brushes_from(
    path: &std::path::Path,
    file_name: Option<String>,
    reading: &BrushFileReading,
) -> Option<ReadBrushes> {
    let name = file_name.clone().unwrap_or_default();
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name.as_str(), ""));
    let stem = stem.trim().to_owned();
    let other = OTHER_BRUSH_EXTENSIONS.iter().any(|o| o.eq_ignore_ascii_case(ext));
    // (nothing said of a file read before)
    reading.told(None);
    reading.part(0, 0);
    // each brush's pictures put in their files as it is read, so however many there are only a
    // few are held (thousands of them closed the app on a phone, #415)
    *reading.spill_to.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = crate::brush_pictures::spill_folder();
    if !other && let Some(zip) = procraft_engine::zip::ZipReader::open(path) {
        if let Some(read) = read_archive(&zip, ext, &stem, reading) {
            return Some(read);
        }
        if reading.cancelled() {
            return None;
        }
        if let Some(file) = brushfile::read_zip(&zip) {
            return Some(ReadBrushes::One(Box::new(brush_from(&file))));
        }
        // a pack: the brush files in a zip
        if !is_bundle(&zip)
            && let Some(read) = read_pack(&zip, Some(path), &stem, reading)
        {
            return Some(read);
        }
    }
    if reading.cancelled() {
        return None;
    }
    // another app's, or one of ours from before (its text): read whole; what a plugin's brush
    // engine makes of it is read from the file again as it is handed over, so it isn't held twice
    let bytes = std::fs::read(path).ok()?;
    let read = match read_any_brushes_saying(&bytes, file_name) {
        Ok(read) => read,
        Err(why) => {
            // a picture none of whose codes could be read as a brush (or that shows none) says so,
            // and why when it can tell
            if is_picture(&bytes) {
                reading.told(Some((None, why.unwrap_or_else(|| crate::tr(NO_QR_CODES).to_owned()))));
            } else if is_unread_picture(&bytes) {
                reading.told(Some((None, crate::tr(UNREAD_PICTURE).to_owned())));
            }
            return None;
        }
    };
    drop(bytes);
    Some(match read {
        ReadBrushes::Set { name, brushes, file: Some((file_name, _)), note, missed } => ReadBrushes::Set {
            name,
            brushes,
            file: Some((file_name, BrushFileBytes::Disk(path.to_owned()))),
            note,
            missed,
        },
        read => read,
    })
}

/// The brushes in the file at `path` the user chose, called `file_name` (if known), as
/// [`read_brushes_from`] reads them (a brush, set or library file a brush at a time, never held
/// whole), not yet added; `reading`, if given, follows it and can stop it. None if it holds none
/// (or it was stopped).
#[uniffi::export]
pub fn read_brushes_file(
    path: String,
    file_name: Option<String>,
    reading: Option<std::sync::Arc<BrushFileReading>>,
) -> Option<std::sync::Arc<BrushesRead>> {
    let reading = reading.unwrap_or_default();
    read_brushes_from(std::path::Path::new(&path), file_name, &reading)
        .map(|read| std::sync::Arc::new(BrushesRead(std::sync::Mutex::new(Some(read)))))
}

#[uniffi::export]
impl CanvasSession {
    /// The brush engines of plugins on make brushes of `read`'s file too (another app's), joined to
    /// its brushes, so that adding them is quick: a long call, not for the main thread. `reading`,
    /// if given, follows it and can stop it, and says what came of it (see
    /// [`BrushEngines::make_following`]).
    pub fn make_engine_brushes(
        &self,
        read: std::sync::Arc<BrushesRead>,
        reading: Option<std::sync::Arc<BrushFileReading>>,
    ) {
        let engines = self.brush_engines();
        let reading = reading.unwrap_or_default();
        let mut held = read.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(brushes) = held.take() {
            *held = Some(engines.make_following(brushes, &reading));
        }
    }
}

#[uniffi::export]
impl BrushesRead {
    /// Whether they are a library of their own: added, it is brought into use, which reads and
    /// writes its files (best off the interface's thread). False once added.
    pub fn is_library(&self) -> bool {
        let read = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        matches!(*read, Some(ReadBrushes::Library { .. }))
    }
}

#[uniffi::export]
impl CanvasSession {
    /// Adds brushes read meanwhile ([`read_brushes`]) to the library, as
    /// [`CanvasSession::add_read_brushes`] does (one of ours from before into the set of number
    /// `shown`).
    /// Returns the set they went into; none if they were added already or couldn't be.
    pub fn add_brushes_read(&self, read: std::sync::Arc<BrushesRead>, shown: u64) -> Option<u32> {
        let brushes = read.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()?;
        self.add_read_brushes(brushes, shown)
    }

    /// Adds the brushes in `bytes`: a brush file's (to the top of the "Imported" set, made at the
    /// top of the library if there isn't one) or a set file's (a set of their own at the top).
    /// Returns the set they went into, or none if the file is neither.
    pub fn import_brushes(&self, bytes: Vec<u8>) -> Option<u32> {
        self.add_read_brushes(read_ours(&bytes)?, 0)
    }

    /// Adds the brushes in another app's file (`bytes`): a Photoshop brush file's sampled tips, a
    /// GIMP brush or pipe, a Krita preset or bundle, or a Clip Studio sub tool. They go in a set of their own named `name`
    /// (a bundle's own name first; else "Imported") at the top of the library, each with the
    /// file's shape and spacing. Returns the set, or none if the file holds none.
    pub fn import_other_brushes(&self, bytes: Vec<u8>, name: String) -> Option<u32> {
        self.add_read_brushes(read_other(&bytes, name, "")?, 0)
    }

    /// Adds the brushes in a file the user chose, called `file_name` (if known), into the library
    /// (see [`read_any_brushes`]; one of ours from before put in the set of number `shown`). Returns
    /// the set they went into, or none if the file holds none.
    pub fn import_any_brushes(&self, bytes: Vec<u8>, file_name: Option<String>, shown: u64) -> Option<u32> {
        self.add_read_brushes(read_any_brushes(&bytes, file_name)?, shown)
    }

    /// A set as a set file (put together in memory: see [`CanvasSession::write_brush_set_file_by_id`]).
    pub fn brush_set_as_file_by_id(&self, set: u64) -> Option<Vec<u8>> {
        let (name, brushes) = self.set_name_and_brushes(set)?;
        self.write_set_into(Vec::new(), &brushes, &name, now_seed(), &BrushFileWriting::default()).ok()
    }

    /// A set written as a set file at `path` a brush at a time: each brush's pictures are made,
    /// written and let go before the next's, so however big the set, only one brush's are held.
    /// `writing` follows it and can stop it; stopped or failed (one of its brushes deleted
    /// meanwhile), nothing is left at `path`.
    pub fn write_brush_set_file_by_id(
        &self,
        set: u64,
        path: String,
        writing: Option<std::sync::Arc<BrushFileWriting>>,
    ) -> Result<(), MobileError> {
        let (name, brushes) = self.set_name_and_brushes(set).ok_or_else(|| file_error(crate::tr("no such set")))?;
        let writing = writing.unwrap_or_default();
        write_file(&path, |out| self.write_set_into(out, &brushes, &name, now_seed(), &writing))
    }

    /// The library in use as a library file: its sets and their brushes in order, each tool's
    /// brush; none if it has no brushes (put together in memory: see
    /// [`CanvasSession::write_brush_library_file`]).
    pub fn brush_library_as_file(&self) -> Option<Vec<u8>> {
        self.write_library_into(Vec::new(), &BrushFileWriting::default())?.ok()
    }

    /// The library in use written as a library file at `path` a brush at a time, as
    /// [`CanvasSession::write_brush_set_file_by_id`] writes a set; fails if it has no brushes.
    pub fn write_brush_library_file(
        &self,
        path: String,
        writing: Option<std::sync::Arc<BrushFileWriting>>,
    ) -> Result<(), MobileError> {
        let writing = writing.unwrap_or_default();
        write_file(&path, |out| {
            self.write_library_into(out, &writing).unwrap_or_else(|| Err(std::io::Error::other("no brushes")))
        })
    }
}

/// How far writing a brush set or library file has come, and whether it is to stop: the interface
/// shows the one and may ask for the other, from another thread.
#[derive(uniffi::Object, Default)]
pub struct BrushFileWriting {
    /// Brushes written so far, of how many there are (none known yet: 0).
    done: std::sync::atomic::AtomicUsize,
    of: std::sync::atomic::AtomicUsize,
    stop: std::sync::atomic::AtomicBool,
}

#[uniffi::export]
impl BrushFileWriting {
    #[uniffi::constructor]
    pub fn new() -> std::sync::Arc<BrushFileWriting> {
        std::sync::Arc::new(BrushFileWriting::default())
    }

    /// How far the writing has come, 0..1.
    pub fn progress(&self) -> f32 {
        let of = self.of.load(std::sync::atomic::Ordering::Relaxed);
        let done = self.done.load(std::sync::atomic::Ordering::Relaxed);
        if of == 0 { 0.0 } else { (done as f32 / of as f32).min(1.0) }
    }

    /// Stops the writing before the next brush: the file isn't made.
    pub fn cancel(&self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

impl BrushFileWriting {
    fn cancelled(&self) -> bool {
        self.stop.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// There are `of` brushes to write.
    fn begin(&self, of: usize) {
        self.done.store(0, std::sync::atomic::Ordering::Relaxed);
        self.of.store(of, std::sync::atomic::Ordering::Relaxed);
    }

    fn wrote_one(&self) {
        self.done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Why a file being written stopped part way: it was asked to.
fn stopped() -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::Interrupted, "stopped")
}

/// A number from the clock, to name a file's folders by.
fn now_seed() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64)
}

fn file_error(why: impl std::fmt::Display) -> MobileError {
    crate::project::file_error(crate::message!("writing the brush file"), why)
}

/// The file at `path` written whole through a buffer by `write`, or not at all (what was begun is
/// removed).
pub(crate) fn write_file(
    path: &str,
    write: impl FnOnce(std::io::BufWriter<std::fs::File>) -> std::io::Result<std::io::BufWriter<std::fs::File>>,
) -> Result<(), MobileError> {
    crate::project::write_atomically(std::path::Path::new(path), |p| {
        let file = std::fs::File::create(p).map_err(file_error)?;
        let out = write(std::io::BufWriter::with_capacity(1 << 16, file)).map_err(file_error)?;
        out.into_inner().map_err(|e| file_error(e.error()))?;
        Ok(())
    })
}

impl CanvasSession {
    /// The name of the set of number `set`, and its brushes' numbers.
    pub(crate) fn set_name_and_brushes(&self, set: u64) -> Option<(String, Vec<u64>)> {
        let st = self.shared.lock();
        let entry = st.library.get(st.set_place(set)?)?;
        Some((entry.name.clone(), entry.brush_ids()))
    }

    /// The brush of number `id` as a brush file, written into `out`; none if it is gone.
    pub(crate) fn write_brush_into<W: std::io::Write>(&self, out: W, id: u64) -> Option<std::io::Result<W>> {
        let brush = self.brush_with_sliders(id)?;
        let made = self.brush_pictures(&brush, id);
        let brush = self.as_written(brush);
        Some(brushfile::write_to(out, &brush, author_name(&brush), &made.pictures()))
    }

    /// Brushes `range` of set `set` as a set file called `name`, their folders named from `seed`.
    #[cfg(test)]
    pub(crate) fn brushes_as_set_file(
        &self,
        set: u32,
        range: std::ops::Range<usize>,
        name: &str,
        seed: u64,
    ) -> Option<Vec<u8>> {
        let brushes = self.shared.lock().library.get(set as usize)?.brush_ids().get(range)?.to_vec();
        self.write_set_into(Vec::new(), &brushes, name, seed, &BrushFileWriting::default()).ok()
    }

    /// The brushes of numbers `brushes` as a set file called `name` written into `out` a brush at a
    /// time (see [`CanvasSession::write_brush_set_file_by_id`]): by their numbers, so that whatever
    /// joins, moves or goes meanwhile, each is the one the set had as this began.
    pub(crate) fn write_set_into<W: std::io::Write>(
        &self,
        out: W,
        brushes: &[u64],
        name: &str,
        seed: u64,
        writing: &BrushFileWriting,
    ) -> std::io::Result<W> {
        writing.begin(brushes.len());
        let mut file = brushfile::SetWriter::begin(out, name, brushes.len(), |i| folder_id(seed, i));
        for &id in brushes {
            if writing.cancelled() {
                file.fail(stopped());
                break;
            }
            // each brush's settings taken as it is written, its pictures made, written and let go
            let Some(brush) = self.brush_with_sliders(id) else {
                file.fail(std::io::ErrorKind::NotFound.into());
                break;
            };
            let made = self.brush_pictures(&brush, id);
            let brush = self.as_written(brush);
            file.add(&brush, author_name(&brush), &made.pictures());
            writing.wrote_one();
        }
        file.finish()
    }

    /// The library in use as a library file written into `out` a brush at a time (see
    /// [`CanvasSession::write_brush_library_file`]); none if it has no brushes.
    fn write_library_into<W: std::io::Write>(&self, out: W, writing: &BrushFileWriting) -> Option<std::io::Result<W>> {
        // the sets as they are now (each brush is taken as it is written)
        let (sets, tools) = {
            let st = self.shared.lock();
            let sets: Vec<(String, u32, Vec<u64>)> =
                st.library.iter().map(|set| (set.name.clone(), set.icon, set.brush_ids())).collect();
            let tools = [crate::ToolKind::Paint, crate::ToolKind::Smudge, crate::ToolKind::Erase]
                .map(|tool| Some(st.brush_ref(tool)));
            (sets, tools)
        };
        if sets.iter().all(|(_, _, brushes)| brushes.is_empty()) {
            return None;
        }
        writing.begin(sets.iter().map(|(_, _, brushes)| brushes.len()).sum());
        let heads: Vec<(&str, Option<&str>)> = sets
            .iter()
            .map(|(name, icon, _)| (name.as_str(), crate::brush_library::shipped_icon_name(*icon)))
            .collect();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        let seed = now.as_nanos() as u64;
        let id = |i| folder_id(seed, i).replace('-', "").to_lowercase();
        let mut file = brushlibrary::LibraryWriter::begin(out, &heads, tools, id, now.as_secs());
        'sets: for (s, (_, _, brushes)) in sets.iter().enumerate() {
            for &id in brushes {
                if writing.cancelled() {
                    file.fail(stopped());
                    break 'sets;
                }
                // each brush's settings taken as it is written, its pictures made, written and let go
                let Some(brush) = self.brush_with_sliders(id) else {
                    file.fail(std::io::ErrorKind::NotFound.into());
                    break 'sets;
                };
                let made = self.brush_pictures(&brush, id);
                file.add(s, &brush, author_name(&brush), &made.pictures());
                writing.wrote_one();
            }
        }
        Some(file.finish())
    }

    /// The brush of number `id` as the library has it now, with its sliders where they stand.
    fn brush_with_sliders(&self, id: u64) -> Option<Brush> {
        let st = self.shared.lock();
        let (set, index) = st.brush_place(id)?;
        Some(st.with_sliders(st.library.get(set)?.brushes.get(index)?, set, index))
    }
}

/// A folder name like the files' own (a UUID's form), from `seed` and the brush's place.
fn folder_id(seed: u64, i: usize) -> String {
    let mix = |k: u64| {
        let mut h = seed ^ (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ k.wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
        h ^= h >> 31;
        h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h ^ (h >> 29)
    };
    let (a, b) = (mix(1), mix(2));
    format!(
        "{:08X}-{:04X}-4{:03X}-{:04X}-{:012X}",
        a >> 32,
        (a >> 16) & 0xFFFF,
        a & 0xFFF,
        0x8000 | ((b >> 48) & 0x3FFF),
        b & 0xFFFF_FFFF_FFFF
    )
}

/// A brush from a brush file: the studio's controls on a fresh brush, its images found or stood in
/// for.
/// A Photoshop tip fitted into a shape's square, centred on black: each pixel the average of the
/// tip's pixels it covers, or (drawn up) between the four nearest, so a small tip made large is
/// smooth, as other apps draw it, not in blocks.
fn fitted(t: &procraft_engine::abr::AbrTip) -> Vec<u8> {
    fitted_at(t, TEXTURE_SIZE)
}

/// `t` fitted into a square `n` pixels a side, as [`fitted`] fits it.
pub(crate) fn fitted_at(t: &procraft_engine::abr::AbrTip, n: usize) -> Vec<u8> {
    let (w, h) = (t.width as usize, t.height as usize);
    let mut out = vec![0u8; n * n];
    if w == 0 || h == 0 {
        return out;
    }
    let scale = n as f32 / w.max(h) as f32;
    let (tw, th) =
        (((w as f32 * scale).round() as usize).clamp(1, n), ((h as f32 * scale).round() as usize).clamp(1, n));
    let (ox, oy) = ((n - tw) / 2, (n - th) / 2);
    if scale > 1.0 {
        // drawn up: each pixel between the tip's four nearest (its edge carried on past it)
        let get = |x: usize, y: usize| f32::from(t.pixels.get(y.min(h - 1) * w + x.min(w - 1)).copied().unwrap_or(0));
        let place = |i: usize| {
            let u = ((i as f32 + 0.5) / scale - 0.5).max(0.0);
            (u.floor() as usize, u.fract())
        };
        for y in 0..th {
            let (y0, fy) = place(y);
            for x in 0..tw {
                let (x0, fx) = place(x);
                let top = get(x0, y0) * (1.0 - fx) + get(x0 + 1, y0) * fx;
                let bottom = get(x0, y0 + 1) * (1.0 - fx) + get(x0 + 1, y0 + 1) * fx;
                if let Some(v) = out.get_mut((oy + y) * n + ox + x) {
                    *v = (top * (1.0 - fy) + bottom * fy).round() as u8;
                }
            }
        }
        return out;
    }
    let span = |i: usize, most: usize| {
        let from = ((i as f32 / scale) as usize).min(most - 1);
        (from, (((i + 1) as f32 / scale).ceil() as usize).clamp(from + 1, most))
    };
    for y in 0..th {
        let (y0, y1) = span(y, h);
        for x in 0..tw {
            let (x0, x1) = span(x, w);
            let mut sum = 0u32;
            for sy in y0..y1 {
                let row = t.pixels.get(sy * w + x0..sy * w + x1).unwrap_or_default();
                sum += row.iter().map(|&v| u32::from(v)).sum::<u32>();
            }
            let count = ((y1 - y0) * (x1 - x0)).max(1) as u32;
            if let Some(v) = out.get_mut((oy + y) * n + ox + x) {
                *v = (sum / count) as u8;
            }
        }
    }
    out
}

/// The brushes in another app's file, with the set's name (a bundle's own, else `name`), what to say
/// of them once they come in with no engine's making them and what of the file couldn't be read
/// (see [`ReadBrushes::Set`]); or why it holds none, if that is worth saying (a picture's QR codes,
/// see [`ibis_brushes`]).
#[allow(clippy::type_complexity)]
fn other_brushes(
    bytes: &[u8],
    name: String,
) -> Result<(String, Vec<Brush>, Option<String>, Option<String>), Option<String>> {
    use procraft_engine::krita;
    // each made a brush side by side (a big tip takes a while), in their order
    fn each<T: Sync>(items: &[T], f: impl Fn(&T) -> Brush + Sync) -> Vec<Brush> {
        procraft_engine::par::side_by_side(items, f).into_iter().flatten().collect()
    }
    if let Some(brushes) = procraft_engine::abr::read_brushes(bytes) {
        return Ok((name, each(&brushes, abr_brush), None, None));
    }
    if let Some(tips) = procraft_engine::gbr::read(bytes) {
        return Ok((name, each(&tips, tip_brush), None, None));
    }
    if let Some(g) = procraft_engine::gbr::read_generated(bytes) {
        return Ok((name, vec![generated_brush(&g)], None, None));
    }
    if let Some((title, presets)) = krita::read_bundle(bytes) {
        let name = if title.trim().is_empty() { name } else { title };
        // each preset's pictures decoded only once they fit in memory beside the others' (#548)
        let made = |k: &krita::KritaBrush| procraft_engine::par::holding(krita_decoding_bytes(k), || krita_brush(k));
        return Ok((name, each(&presets, made), None, None));
    }
    if let Some(brushes) = procraft_engine::csp::read(bytes) {
        return Ok((name, each(&brushes, csp_brush), None, None));
    }
    // a preset alone has only the pictures it holds itself (newer ones do): one it only names (one
    // that came with Krita) comes round
    if let Some(preset) = krita::read_preset(bytes, &|_| None) {
        return Ok((name, vec![krita_brush(&preset)], None, None));
    }
    // a picture of ibisPaint brushes' QR codes
    let (brushes, note, missed) = ibis_brushes(bytes)?;
    Ok((name, brushes, note, missed))
}

/// What a picture none of whose QR codes could be read as a brush says.
pub const NO_QR_CODES: &str = crate::message!("No brush QR codes could be read in this picture.");

/// Whether `bytes` are a picture the app reads codes in (a PNG, a JPEG, a WebP, a GIF or a BMP),
/// by how they start.
fn is_picture(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.starts_with(&[0xff, 0xd8, 0xff]) || web_picture(bytes).is_some()
}

/// Whether `bytes` are a picture of a kind the app reads no codes in (HEIC or AVIF, as phones take
/// photos; TIFF), by how they start.
fn is_unread_picture(bytes: &[u8]) -> bool {
    let brand = bytes.get(8..12).unwrap_or_default();
    (bytes.get(4..8) == Some(b"ftyp")
        && [b"heic", b"heix", b"hevc", b"heim", b"heis", b"mif1", b"msf1", b"avif", b"avis"]
            .iter()
            .any(|b| brand == *b))
        || bytes.starts_with(b"II*\x00")
        || bytes.starts_with(b"MM\x00*")
}

/// What a picture of a kind the app reads no codes in says.
pub const UNREAD_PICTURE: &str = crate::message!(
    "QR codes can't be read in pictures of this kind. Save it as a PNG or JPEG picture and import that."
);

/// What an ibisPaint brush without a name of its own is called (in the app, its base brush's name,
/// which isn't in its code).
const IBIS_UNNAMED: &str = crate::message!("Untitled Brush");

/// The brushes in a picture of ibisPaint brushes' QR codes (see [`procraft_engine::ibis`]), in the
/// order the codes are read, what to say of what they use that our engine leaves out (see
/// [`ibis_note`]) and of codes it shows that couldn't be read (see [`missed_said`]). If it shows no
/// brush: why, in plain words (see [`no_brushes_said`]); nothing to say if it is no picture.
#[allow(clippy::type_complexity)]
fn ibis_brushes(bytes: &[u8]) -> Result<(Vec<Brush>, Option<String>, Option<String>), Option<String>> {
    let Some((w, h, channels, pixels)) = decode_shared_picture(bytes) else { return Err(None) };
    let grey: Vec<u8> = pixels.chunks_exact(channels.max(1)).map(lightness_on_white).collect();
    drop(pixels);
    let read = procraft_engine::ibis::read_picture_codes(w, h, &grey);
    if read.brushes.is_empty() {
        return Err(Some(no_brushes_said(read.others, read.unread)));
    }
    Ok((read.brushes.iter().map(ibis_brush).collect(), ibis_note(&read.brushes), missed_said(read.unread)))
}

/// What a picture that shows no brush QR code says: that its codes couldn't be read (`unread` of
/// them, their corner marks seen), that they aren't brushes' (`others` read: a link, a colour
/// palette or any other text), or that none could be read.
fn no_brushes_said(others: usize, unread: usize) -> String {
    match (unread, others) {
        (1, _) => crate::tr("This picture shows a QR code that couldn't be read. Try a sharper, larger picture of it.")
            .to_owned(),
        (2.., _) => crate::trf(
            "This picture shows {0} QR codes that couldn't be read. Try a sharper, larger picture of them.",
            &[("0", &unread)],
        ),
        (0, 1) => crate::tr("The QR code in this picture isn't a brush QR code.").to_owned(),
        (0, 2..) => crate::tr("The QR codes in this picture aren't brush QR codes.").to_owned(),
        (0, 0) => crate::tr(NO_QR_CODES).to_owned(),
    }
}

/// What a picture whose brushes came in says of the `unread` more QR codes it shows (their corner
/// marks seen) that couldn't be read; none if there are none.
fn missed_said(unread: usize) -> Option<String> {
    match unread {
        0 => None,
        1 => Some(
            crate::tr("1 more QR code in this picture couldn't be read. Try a sharper, larger picture of it.")
                .to_owned(),
        ),
        _ => Some(crate::trf(
            "{0} more QR codes in this picture couldn't be read. Try a sharper, larger picture of them.",
            &[("0", &unread)],
        )),
    }
}

/// What of an ibisPaint brush our engine doesn't draw, as its plugin does, in plain words: its type
/// (Watercolor, Double, a pattern in its own colours), ends timed or swelling, blur (by speed
/// too), particles, a blend mode and the pictures it names.
fn ibis_left_out(i: &procraft_engine::ibis::IbisBrush) -> Vec<&'static str> {
    use procraft_engine::ibis::IbisKind;
    let ends = [i.start_thickness, i.end_thickness, i.start_opacity, i.end_opacity];
    let blurs = [i.blur[0], i.blur[1], i.blur[2], i.blur_degree, i.jitter_blur, i.speed_blur, i.pressure_blur];
    [
        (i.kind == IbisKind::Water, crate::tr("Watercolor")),
        (i.kind == IbisKind::Double, crate::tr("Double brush")),
        (matches!(i.kind, IbisKind::Colour | IbisKind::Other(_)), crate::tr("color patterns")),
        (ends.iter().any(|e| (e - 1.0).abs() > IBIS_LEAST_END), crate::tr("timed taper")),
        (blurs.iter().any(|b| *b != 0.0), crate::tr("blur")),
        (i.switches & IBIS_SCATTER != 0, crate::tr("particles")),
        (i.blend != 0, crate::tr("blend modes")),
        (i.pattern.is_some() || i.texture.is_some() || i.third_picture.is_some(), crate::tr("pictures")),
    ]
    .into_iter()
    .filter_map(|(uses, what)| uses.then_some(what))
    .collect()
}

/// An ibisPaint brush's switch: its particles scattered.
const IBIS_SCATTER: u32 = 1 << 16;

/// The title [`ibis_note`] is said under.
const IBIS_NOTE_TITLE: &str = crate::message!("Drawn by the built-in reader");

/// What a picture's ibisPaint brushes come in as with no engine of theirs on, said once for them
/// all, with how to draw them as made: what they use that our engine leaves out (see
/// [`ibis_left_out`]); using none of it, that the built-in reader drew them on its own round tip
/// (their base brush's own tip isn't in their code). Said with [`IBIS_NOTE_TITLE`], as an alert:
/// passing by under the top bar, or not said at all for brushes using none of it, a brush came in
/// as a hard round one and nothing said why (Discord).
fn ibis_note(brushes: &[procraft_engine::ibis::IbisBrush]) -> Option<String> {
    let each: Vec<Vec<&str>> = brushes.iter().map(ibis_left_out).collect();
    let using = each.iter().filter(|l| !l.is_empty()).count();
    let mut all: Vec<&str> = Vec::new();
    for what in each.iter().flatten() {
        if !all.contains(what) {
            all.push(what);
        }
    }
    let features = all.join(", ");
    let note = match (using, brushes.len()) {
        (_, 0) => return None,
        (0, 1) => crate::tr("The built-in reader drew this brush on a round tip of its own.").to_owned(),
        (0, _) => crate::tr("The built-in reader drew these brushes on a round tip of its own.").to_owned(),
        (1, 1) => {
            crate::trf("The built-in reader only approximates these settings in this brush: {0}.", &[("0", &features)])
        }
        (n, all) if n == all => crate::trf(
            "The built-in reader only approximates these settings in these brushes: {0}.",
            &[("0", &features)],
        ),
        (1, all) => crate::trf(
            "The built-in reader only approximates these settings in 1 of these {0} brushes: {1}.",
            &[("0", &all), ("1", &features)],
        ),
        (n, all) => crate::trf(
            "The built-in reader only approximates these settings in {0} of these {1} brushes: {2}.",
            &[("0", &n), ("1", &all), ("2", &features)],
        ),
    };
    Some(format!(
        "{note} {}",
        crate::tr("Turn on ibisPaint brushes in Actions › Plugins to use their original settings.")
    ))
}

/// A pixel's lightness (0 black, 255 white) from its samples (grey or red, green and blue, with or
/// without alpha), shown on white as a picture's clear parts are.
fn lightness_on_white(px: &[u8]) -> u8 {
    let (v, a) = match *px {
        [v] => (u32::from(v), 255),
        [v, a] => (u32::from(v), u32::from(a)),
        [r, g, b] => ((299 * u32::from(r) + 587 * u32::from(g) + 114 * u32::from(b) + 500) / 1000, 255),
        [r, g, b, a, ..] => ((299 * u32::from(r) + 587 * u32::from(g) + 114 * u32::from(b) + 500) / 1000, u32::from(a)),
        [] => (255, 255),
    };
    ((v * a + 255 * (255 - a) + 127) / 255) as u8
}

/// A brush of a shared brush's QR code (see [`procraft_engine::ibis`]), on our round tip: its pattern and its texture are only named
/// in the code (by a digest of their pixels), so neither comes. Its thickness and opacity are where
/// its size and opacity sliders start, its least and most thickness the size's ends, its pattern's
/// opacity our flow; its spacing, the pressure on its thickness and opacity (with their curves,
/// from 14.0), its ends thinning and fading (over our pen's own lengths), its jitter and its
/// colour's jitter (brightness above 0 lighter, below darker) come as ours. Speed thins and fades it as in its app (see
/// [`IBIS_SPEED`]), and its dabs thin on below its size slider's least (see [`IBIS_LEAST_DAB`]). A stroke thicker or more opaque at an end than in its
/// middle is as its middle there. Its blur in a stroke's middle softens our tip as far (its blur
/// at the ends, its blur shape and what moves its blur are left out). A Watercolor brush's colour mix,
/// wetness and dragging are wet paint's that keeps its body (see `wet_body`). Left out: its angle
/// (our tip is round), a double brush's second colour (it paints as a plain one), a blend mode other
/// than normal, its particles and its on/off switches.
fn ibis_brush(i: &procraft_engine::ibis::IbisBrush) -> Brush {
    use procraft_engine::brush::{SIZE_CURVE, Taper};
    use procraft_engine::geom::Vec2;
    let name = if i.name.trim().is_empty() { crate::tr(IBIS_UNNAMED).to_owned() } else { i.name.trim().to_owned() };
    let mut b = Brush { name, ..Brush::round_pen() };
    // blurred, the tip is as soft (fully blurred, soft to its middle): a soft brush came in hard
    b.hardness *= 1.0 - i.blur[1].clamp(0.0, 1.0);
    // (the spacing first: it sets how big it may be)
    b.spacing = Brush::spacing_within_reach(i.spacing);
    b.max_size = i.max_thickness.max(i.thickness).clamp(0.5, b.most_size() * b.size_unit());
    b.min_size = i.min_thickness.min(IBIS_LEAST_DAB).clamp(0.0, b.max_size);
    let (least, most) = (b.min_size, b.biggest());
    let size = if most > least {
        ((i.thickness - least) / (most - least)).clamp(0.0, 1.0).powf(1.0 / SIZE_CURVE)
    } else {
        1.0
    };
    (b.min_opacity, b.max_opacity) = (0.0, 1.0);
    b.sliders[0] = Some([size, i.opacity.clamp(0.0, 1.0)]);
    b.flow = i.pattern_opacity.clamp(0.0, 1.0);
    // pressure, through its curves where they are switched on (the thickness's first, then the
    // opacity's), an amount past full worked into the curve: nothing is left from there down. The
    // opacity's amount is always worked in, before what scales our opacity as it is eased is unwound
    let curve = |which: usize, on: u32| {
        let straight = [Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0)];
        let own = i.curves.get(which).filter(|_| i.switches_b & on != 0);
        Curve::new(own.map_or(straight.as_slice(), Vec::as_slice))
    };
    b.pressure_size = i.pressure_thickness.clamp(-1.0, 1.0);
    b.size_curve = curve(0, IBIS_THICKNESS_CURVE);
    if i.pressure_thickness > 1.0 {
        b.size_curve = ibis_pressed(&b.size_curve, i.pressure_thickness);
    }
    b.pressure_opacity = i.pressure_opacity.clamp(-1.0, 1.0);
    if b.pressure_opacity != 0.0 {
        b.opacity_curve = eased_root(&curve(1, IBIS_OPACITY_CURVE));
    }
    if i.pressure_opacity > 0.0 {
        b.pressure_opacity = 1.0;
        b.opacity_curve = eased_root(&ibis_pressed(&curve(1, IBIS_OPACITY_CURVE), i.pressure_opacity));
    }
    // its ends, as far as the end that goes furthest
    let taken = |share: f32| (1.0 - share).clamp(0.0, 1.0);
    let (thins, fades) =
        ([taken(i.start_thickness), taken(i.end_thickness)], [taken(i.start_opacity), taken(i.end_opacity)]);
    let ends = [thins[0].max(fades[0]) > IBIS_LEAST_END, thins[1].max(fades[1]) > IBIS_LEAST_END];
    for taper in [&mut b.pen_taper, &mut b.touch_taper] {
        *taper = Taper {
            start: if ends[0] { taper.start } else { 0.0 },
            end: if ends[1] { taper.end } else { 0.0 },
            size: thins[0].max(thins[1]),
            opacity: fades[0].max(fades[1]),
        };
    }
    // speed, as its app counts it (the code's below 0: thinner or fainter when faster; above 0:
    // when slower, fuller when faster)
    let sped = |k: f32| if k.is_finite() { -k.clamp(-2.0, 2.0) } else { 0.0 };
    let (thins, fades) = (sped(i.speed_thickness), sped(i.speed_opacity));
    if thins != 0.0 || fades != 0.0 {
        b.set_setting("speed_size", thins);
        b.set_setting("speed_opacity", fades);
        b.set_setting("speed_straight", 1.0);
        b.set_setting("speed_from", IBIS_SPEED[0]);
        b.set_setting("speed_full", IBIS_SPEED[1]);
    }
    let [place, thickness, opacity, spacing, _] = i.jitter;
    if place > 0.0 {
        let control = jitter_control(&b, place);
        b.set_setting("jitter_lateral", control);
        b.set_setting("jitter_linear", control);
    }
    for (key, amount) in [("jitter_size", thickness), ("jitter_opacity", opacity), ("spacing_jitter", spacing)] {
        if amount > 0.0 {
            b.set_setting(key, amount);
        }
    }
    // a Watercolor brush mixes in what lies under it (#627: a blending brush painted its colour
    // plainly): each stamp lays its own colour as far as its colour mix leaves, the rest what it
    // carries, which it keeps from stamp to stamp as far as its dragging says; its wetness thins it
    let [mix, wetness, drag] = i.water.map(|v| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 });
    if i.kind == procraft_engine::ibis::IbisKind::Water && (mix > 0.0 || wetness > 0.0) {
        // (our fresh paint is what the dilution leaves to the 2.4, our pull the control to the 1/8;
        // some dilution is what makes a brush wet)
        b.set_setting("wet_dilution", (1.0 - (1.0 - mix).powf(1.0 / 2.4)).max(1e-3));
        b.set_setting("wet_pull", drag.powi(8));
        b.set_setting("wet_body", 1.0);
        b.set_setting("wet_thins", wetness);
        b.set_setting("rendering_mode", 5.0);
    }
    let [hue, saturation, brightness] = i.colour_jitter;
    for (key, amount) in [
        ("stamp_hue", hue),
        ("stamp_saturation", saturation),
        ("stamp_lightness", brightness),
        ("stamp_darkness", -brightness),
    ] {
        if amount > 0.0 {
            b.set_setting(key, amount);
        }
    }
    b
}

/// The switches of an ibisPaint brush's second word that turn its pressure curves on: its
/// thickness's and its opacity's.
const IBIS_THICKNESS_CURVE: u32 = 1 << 10;
const IBIS_OPACITY_CURVE: u32 = 1 << 11;

/// What pressure leaves of an ibisPaint brush's thickness or opacity at an amount `k` (0 to 2),
/// through its `curve`: 1 - k (1 - curve), nothing where that is less.
fn ibis_pressed(curve: &Curve, k: f32) -> Curve {
    use procraft_engine::geom::Vec2;
    let k = k.clamp(0.0, 2.0);
    let places = (0..=16).map(|i| i as f32 / 16.0).chain(curve.points().iter().map(|p| p.x));
    Curve::new(&places.map(|x| Vec2::new(x, (1.0 - k * (1.0 - curve.eval(x))).max(0.0))).collect::<Vec<_>>())
}

/// The least an ibisPaint brush's end thins or fades by that tapers it.
const IBIS_LEAST_END: f32 = 0.005;

/// Where an ibisPaint brush's speed starts to tell and where it tells fully: the hand's speed on
/// the screen, points a second, counted evenly between them (the engine's straight rule). Our own
/// brushes' speed starts at three times that and rises as a square root, so a brush read onto it
/// drew a quick stroke nearly as a slow one.
const IBIS_SPEED: [f32; 2] = [500.0, 2500.0];

/// The thinnest pressure and speed make an ibisPaint brush's dabs, canvas pixels: the thinnest its
/// app's size slider goes for any brush. The brush's own least (where its slider starts, often the
/// size it comes at) is no floor to them: a brush drawn at it thinned and tapered not at all.
const IBIS_LEAST_DAB: f32 = 0.3;

/// A brush of a Clip Studio sub tool: its tip (an image, else round with its edge and roundness),
/// spacing, angle and how it turns, size, opacity and flow, and its texture.
fn csp_brush(c: &procraft_engine::csp::CspBrush) -> Brush {
    use std::f32::consts::{FRAC_PI_2, TAU};
    // the first of its pictures that lays any ink
    let tip = c.tip_pngs.iter().find_map(|png| csp_ink(png));
    // sprayed: a stamp as wide as the area the particles fall in (or a particle, if larger), the
    // particle in its middle, as many to a place as fall there, each thrown about the area
    let spray = c.spray.as_ref().zip(c.size).map(|(s, area)| (s, area, area.max(s.particle)));
    let tip = match spray {
        Some((s, _, stamp)) => Some(spray_tip(
            tip.as_ref(),
            c.hardness.unwrap_or(1.0),
            (c.roundness.unwrap_or(1.0), c.flattened_vertically),
            c.angle,
            s.particle / stamp,
        )),
        None => tip,
    };
    let picture = tip.as_ref().map(|t| (t.width as f32, t.height as f32));
    let mut b = match tip {
        Some(t) => tip_brush(&procraft_engine::abr::AbrTip { name: c.name.clone(), ..t }),
        None => Brush { name: c.name.clone(), ..Brush::round_pen() },
    };
    if let Some(h) = c.hardness {
        b.hardness = h.clamp(0.0, 1.0);
    }
    if let Some(r) = c.roundness {
        b.shape.roundness = r.clamp(LEAST_ROUNDNESS, 1.0);
    }
    if let Some(spacing) = c.spacing {
        b.spacing = Brush::spacing_within_reach(spacing);
    }
    // turning with the stroke (as a ribbon does), its angle is from the stroke's way, its 0
    // pointing the tip's top along it: a quarter turn back of ours, whose 0 lays its width along
    let follows = c.follows || c.ribbon;
    b.shape.follow = if follows { 1.0 } else { 0.0 };
    // a round tip flattened side to side is ours (flattened top to bottom) a quarter turned
    let side_to_side = picture.is_none() && !c.flattened_vertically && c.roundness.is_some_and(|r| r < 1.0);
    let turn = if side_to_side { FRAC_PI_2 } else { 0.0 } - if follows { FRAC_PI_2 } else { 0.0 };
    b.shape.rotation = (c.angle + turn).rem_euclid(TAU);
    // all of it at random is any way: half a turn either way
    b.shape.scatter = c.random_turn.clamp(0.0, 1.0);
    // a ribbon's pictures one after the other along the stroke: as far apart as each is long that
    // way (a stamp's size is its picture's longer side)
    if let (true, Some((w, h))) = (c.ribbon, picture) {
        let (cos, sin) = (b.shape.rotation.cos().abs(), b.shape.rotation.sin().abs());
        b.spacing = Brush::spacing_within_reach((cos * w + sin * h) / w.max(h).max(1.0));
    }
    if let Some(opacity) = c.opacity {
        b.max_opacity = opacity.clamp(0.0, 1.0);
        b.min_opacity = b.min_opacity.min(b.max_opacity);
    }
    if let Some(flow) = c.flow {
        b.set_setting("flow", flow);
    }
    // its most size from its pixels (as a sampled tip's is), the least 1%
    if let Some(px) = c.size {
        brushfile::set_sizes(&mut b, px * ABR_SIZE_PER_PIXEL, Some(0.01));
    }
    if let Some((s, area, stamp)) = spray {
        csp_spray(&mut b, s, area, stamp, c.spacing);
    }
    csp_pen(&mut b, &c.pen);
    if let Some(t) = &c.taper {
        csp_taper(&mut b, t);
    }
    if let Some(t) = &c.texture {
        csp_paper(&mut b, t);
    }
    // the texture's density by pressure, now that it has its grain
    if let (Some(d), true) = (&c.pen.texture_density, b.grain.source.is_some()) {
        use procraft_engine::brush::PressureCurve;
        // the depth scaled by the curve, from what it leaves at none up to all of it
        let curve = d.pressure.as_ref().map(|p| csp_curve(&p.points, p.least));
        b.pressure_curves.set(PressureCurve::GrainDepth, curve);
        b.set_setting("grain_depth_jitter", d.random.map_or(0.0, |least| 1.0 - least));
    }
    b
}

/// Gives `b` a Clip Studio spray: its stamp `stamp` pixels across holding one particle in its middle
/// (see [`spray_tip`]), as many to a place as the density says (up to our 16), each thrown at
/// random as far as the `area` the particles fall in reaches (nearer the middle the more they
/// gather), turned as the particles are. The sub tool's spacing goes by the area; none (the app's
/// own), ours.
fn csp_spray(b: &mut Brush, s: &procraft_engine::csp::CspSpray, area: f32, stamp: f32, spacing: Option<f32>) {
    use std::f32::consts::{FRAC_PI_2, TAU};
    // the particle carries the tip's roundness: the area is round
    b.shape.roundness = 1.0;
    b.shape.follow = if s.follows { 1.0 } else { 0.0 };
    b.shape.rotation = (s.angle - if s.follows { FRAC_PI_2 } else { 0.0 }).rem_euclid(TAU);
    b.shape.scatter = s.random_turn.clamp(0.0, 1.0);
    b.shape.count = s.density.clamp(1, 16);
    // fewer with less pressure (down to the share it leaves), and at random
    if let Some(d) = &s.density_by {
        use procraft_engine::brush::PressureCurve;
        b.pressure_curves.set(PressureCurve::Count, d.pressure.as_ref().map(|p| csp_curve(&p.points, p.least)));
        b.set_setting("count_jitter", d.random.map_or(0.0, |least| 1.0 - least.clamp(0.0, 1.0)));
    }
    // (sprayed, a ribbon's spacing has nothing to go by: left to us, as a tip is)
    let spacing = spacing.map_or(Brush::round_pen().spacing, |s| s * area / stamp.max(1e-3));
    b.spacing = Brush::spacing_within_reach(spacing);
    // (the spacing first: it sets how big it may be)
    brushfile::set_sizes(b, stamp * ABR_SIZE_PER_PIXEL, Some(0.01));
    let gathered = 1.0 - 0.5 * s.bias.max(0.0);
    let control = jitter_control(b, 0.5 * area / stamp.max(1e-3) * gathered);
    b.set_setting("jitter_lateral", control);
    b.set_setting("jitter_linear", control);
}

/// A sprayed tip's picture: one particle of `share` of its width in its middle, the tip's picture
/// (or, round, a disc of the tip's hardness) made that small, flattened by its roundness (top to
/// bottom if `flattened.1`, else side to side) and turned by its `angle`. Each pixel is the mean
/// of 16 places in it, so a particle a few pixels across keeps its ink.
fn spray_tip(
    particle: Option<&procraft_engine::abr::AbrTip>,
    hardness: f32,
    flattened: (f32, bool),
    angle: f32,
    share: f32,
) -> procraft_engine::abr::AbrTip {
    const PLACES: usize = 4;
    let n = TEXTURE_SIZE;
    let side = (n as f32 * share.clamp(0.0, 1.0)).max(1.0);
    let middle = n as f32 / 2.0;
    let roundness = flattened.0.clamp(0.01, 1.0);
    let (wide, tall) = if flattened.1 { (1.0, roundness) } else { (roundness, 1.0) };
    let fitted = particle.map(fitted);
    // the particle at (x, y), each -0.5 to 0.5 across it: the picture between its pixels, or the disc
    let soft = (0.5 * (1.0 - hardness.clamp(0.0, 1.0))).max(0.75 / side);
    let at = |x: f32, y: f32| -> f32 {
        if x.abs() > 0.5 || y.abs() > 0.5 {
            return 0.0;
        }
        match &fitted {
            Some(pixels) => {
                let (u, v) = ((x + 0.5) * n as f32 - 0.5, (y + 0.5) * n as f32 - 0.5);
                let (x0, y0) = (u.floor(), v.floor());
                let (fx, fy) = (u - x0, v - y0);
                let get = |i: f32, j: f32| {
                    if i < 0.0 || j < 0.0 || i >= n as f32 || j >= n as f32 {
                        0.0
                    } else {
                        f32::from(pixels.get(j as usize * n + i as usize).copied().unwrap_or(0)) / 255.0
                    }
                };
                let top = get(x0, y0) * (1.0 - fx) + get(x0 + 1.0, y0) * fx;
                let bottom = get(x0, y0 + 1.0) * (1.0 - fx) + get(x0 + 1.0, y0 + 1.0) * fx;
                top * (1.0 - fy) + bottom * fy
            }
            None => ((0.5 - x.hypot(y)) / soft + 0.5).clamp(0.0, 1.0),
        }
    };
    let (cos, sin) = (angle.cos(), angle.sin());
    let pixels = (0..n * n)
        .map(|i| {
            let (px, py) = ((i % n) as f32 - middle, (i / n) as f32 - middle);
            // nothing past the particle's reach
            if px.hypot(py) > side * 0.75 + 2.0 {
                return 0;
            }
            let mut sum = 0.0;
            for k in 0..PLACES * PLACES {
                let (dx, dy) =
                    (((k % PLACES) as f32 + 0.5) / PLACES as f32, ((k / PLACES) as f32 + 0.5) / PLACES as f32);
                let (x, y) = (px + dx, py + dy);
                // back through the turn, then the flattening, into the particle's own square
                let (lx, ly) = (x * cos + y * sin, -x * sin + y * cos);
                sum += at(lx / (side * wide), ly / (side * tall));
            }
            (sum / (PLACES * PLACES) as f32 * 255.0).round() as u8
        })
        .collect();
    procraft_engine::abr::AbrTip { name: String::new(), spacing: None, width: n as u32, height: n as u32, pixels }
}

/// Our jitter's control that throws a stamp of `b` at most `amount` of its diameters away: our
/// jitter throws a stamp up to its control to the power 2.2 times the scale, of half its diagonal
/// (for a round stamp a little over 0.7 of its diameter).
fn jitter_control(b: &Brush, amount: f32) -> f32 {
    use procraft_engine::stroke::JITTER_FILE_SCALE;
    let reach = 0.5 * (1.0 + b.shape.roundness * b.shape.roundness).sqrt();
    (amount / reach / JITTER_FILE_SCALE).powf(1.0 / 2.2).clamp(0.0, 1.0)
}

/// A Clip Studio source's curve as ours: `least` and up to all of it, as the curve goes. Its points
/// are joined without swinging past them ([`csp_curve_at`]); ours bends as a natural spline, which
/// through a few points spaced unevenly can swing far past them (a flow curve rising steeply at
/// its very end fell below nothing in its middle), so where it would stray from the file's it is
/// given the file's at [`CSP_CURVE_PLACES`] places as well as at its own points.
fn csp_curve(points: &[(f32, f32)], least: f32) -> Curve {
    use procraft_engine::geom::Vec2;
    let least = least.clamp(0.0, 1.0);
    let scaled = |y: f32| least + (1.0 - least) * y;
    let own = Curve::new(&points.iter().map(|&(x, y)| Vec2::new(x, scaled(y))).collect::<Vec<_>>());
    let across = |n: usize| (0..n).map(move |i| i as f32 / (n - 1) as f32);
    let strays = across(65).any(|x| (own.eval(x) - scaled(csp_curve_at(points, x))).abs() > CSP_CURVE_STRAY);
    if !strays {
        return own;
    }
    let places = across(CSP_CURVE_PLACES).chain(points.iter().map(|p| p.0));
    Curve::new(&places.map(|x| Vec2::new(x, scaled(csp_curve_at(points, x)))).collect::<Vec<_>>())
}

/// How far ours may stray from a Clip Studio curve before it is given the file's at more places.
const CSP_CURVE_STRAY: f32 = 0.02;
/// The places a Clip Studio curve is given at where ours would stray from it, evenly across.
const CSP_CURVE_PLACES: usize = 17;

/// A Clip Studio curve at `x`: a monotone cubic through its points (rising or falling only as
/// they do, and level where they turn), held level beyond the first and the last.
fn csp_curve_at(points: &[(f32, f32)], x: f32) -> f32 {
    let (Some(&(x0, y0)), Some(&(xn, yn))) = (points.first(), points.last()) else { return x };
    if x <= x0 {
        return y0;
    }
    if x >= xn {
        return yn;
    }
    // each span's width and slope, then the slope at each point: the spans' own at the ends, none
    // where they turn, else their mean weighted by width (harmonic, so it never overshoots)
    let spans: Vec<(f32, f32)> =
        points.windows(2).filter_map(|w| w.first().zip(w.get(1))).map(|(a, b)| (b.0 - a.0, b.1 - a.1)).collect();
    let slope = |(w, rise): (f32, f32)| rise / w.max(1e-6);
    let at_point = |k: usize| -> f32 {
        let before = k.checked_sub(1).and_then(|j| spans.get(j)).copied();
        match (before, spans.get(k).copied()) {
            (Some(a), Some(b)) => {
                let (sa, sb) = (slope(a), slope(b));
                if sa * sb <= 0.0 {
                    return 0.0;
                }
                let (wa, wb) = (2.0 * b.0 + a.0, b.0 + 2.0 * a.0);
                (wa + wb) / (wa / sa + wb / sb)
            }
            (Some(s), None) | (None, Some(s)) => slope(s),
            (None, None) => 0.0,
        }
    };
    let Some(k) = points.windows(2).position(|w| w.get(1).is_some_and(|b| x <= b.0)) else { return yn };
    let (Some(&(xa, ya)), Some(&(xb, yb))) = (points.get(k), points.get(k + 1)) else { return yn };
    let h = (xb - xa).max(1e-6);
    let t = (x - xa) / h;
    let (t2, t3) = (t * t, t * t * t);
    let y = (2.0 * t3 - 3.0 * t2 + 1.0) * ya
        + (t3 - 2.0 * t2 + t) * h * at_point(k)
        + (-2.0 * t3 + 3.0 * t2) * yb
        + (t3 - t2) * h * at_point(k + 1);
    // held to the span's own rise, whatever the slopes
    y.clamp(ya.min(yb), ya.max(yb))
}

/// Gives `b` what of a Clip Studio sub tool follows the pen. Pressure takes a setting down to what
/// it leaves at none, along its curve (ours, for the size, opacity, flow and roundness); a setting
/// the file has but no pressure drives doesn't follow it. Chance takes it down as far, as jitter.
/// Speed takes the size, and how much ink each stamp lays, down as far as it does there at the
/// paces a hand draws at ([`by_pace`], [`csp_pace`]); of the other settings it is left out. Of
/// tilt, only fading the opacity and flattening the tip as the pen leans are ours (as far as tilt
/// takes them, its curve left out); tilt growing or shrinking the size is not. What scales our
/// opacity before it is eased (by the power [`procraft_engine::brush::FLOW_POWER`]) is unwound by
/// that power, so a stamp lays what the file says.
fn csp_pen(b: &mut Brush, pen: &procraft_engine::csp::CspPen) {
    use procraft_engine::brush::{FLOW_POWER, PressureCurve};
    let taken = |least: Option<f32>| least.map_or(0.0, |l| 1.0 - l.clamp(0.0, 1.0));
    let unwound = |least: Option<f32>| least.map(|l| l.clamp(0.0, 1.0).powf(1.0 / FLOW_POWER));
    // how far pressure takes a setting down, and its curve
    fn pressed(d: &procraft_engine::csp::CspDynamics) -> Option<(f32, &procraft_engine::csp::CspCurve)> {
        d.pressure.as_ref().map(|p| (1.0 - p.least.clamp(0.0, 1.0), p))
    }
    if let Some(d) = &pen.size {
        match pressed(d) {
            Some((amount, p)) => {
                b.pressure_size = amount;
                b.size_curve = csp_curve(&p.points, 0.0);
            }
            None => b.pressure_size = 0.0,
        }
        b.set_setting("jitter_size", taken(d.random));
        if let Some(s) = &d.speed {
            let (most, amount) = by_pace(|pace| csp_pace(s, pace));
            b.set_setting("speed_size", amount);
            (b.min_size, b.max_size) = (b.min_size * most, b.max_size * most);
        }
    }
    // (so does the speed, of both at once)
    let speeds = [&pen.opacity, &pen.flow].map(|d| d.as_ref().and_then(|d| d.speed.as_ref()));
    if speeds.iter().any(Option::is_some) {
        fade_by_pace(b, |pace| speeds.iter().flatten().map(|s| csp_pace(s, pace)).product());
    }
    // the opacity and the flow both lay how much ink: chance by the more of the two
    let mut chance = 0.0f32;
    if let Some(d) = &pen.opacity {
        match &d.pressure {
            // all of the opacity follows the curve, from what it leaves at none up, unwound
            Some(p) => {
                b.pressure_opacity = if p.least < 1.0 { 1.0 } else { 0.0 };
                b.opacity_curve = eased_root(&csp_curve(&p.points, p.least));
            }
            None => b.pressure_opacity = 0.0,
        }
        b.set_setting("tilt_opacity", taken(unwound(d.tilt.as_ref().map(|t| t.least))));
        chance = chance.max(taken(d.random));
    }
    if let Some(d) = &pen.flow {
        let (amount, curve) = pressed(d).map_or((0.0, None), |(amount, p)| (amount, Some(csp_curve(&p.points, 0.0))));
        b.set_setting("pressure_flow", amount);
        b.pressure_curves.set(PressureCurve::Flow, curve);
        chance = chance.max(taken(d.random));
    }
    if pen.opacity.is_some() || pen.flow.is_some() {
        b.set_setting("jitter_opacity", chance);
    }
    if let Some(d) = &pen.thickness {
        let (amount, curve) = pressed(d).map_or((0.0, None), |(amount, p)| (amount, Some(csp_curve(&p.points, 0.0))));
        b.set_setting("pressure_roundness", amount);
        b.pressure_curves.set(PressureCurve::Roundness, curve);
        b.set_setting("tilt_roundness", taken(d.tilt.as_ref().map(|t| t.least)));
        b.set_setting("roundness_jitter_y", taken(d.random));
    }
}

/// The share of a setting a Clip Studio velocity leaves at a pace, screen points a second. Measured
/// (constant strokes from 50 to 9600 pixels a second, within 0.02): full at 9150 pixels a second,
/// rising all but straight.
fn csp_pace(speed: &procraft_engine::csp::CspCurve, pace: f32) -> f32 {
    let quick = (pace.max(0.0) / 9150.0).powf(0.934).min(1.0);
    let least = speed.least.clamp(0.0, 1.0);
    least + (1.0 - least) * csp_curve_at(&speed.points, quick)
}

/// Our speed control nearest what another app leaves of a setting at each pace of the hand (`left`,
/// 0 to 1, at screen points a second): the share of the setting ours has at its most (all of it,
/// where a hand held still has all), and the amount, above 0 where quicker strokes leave less.
///
/// Ours is none up to 1500 points a second and full at 7500, rising as the square root
/// (`stroke.rs`), where others rise about straight from none: the amount is the one nearest theirs
/// over those paces (least squares), not their own at their fastest, which few strokes reach. A
/// setting that rises has, as far as ours stands still, the mean of theirs there.
fn by_pace(left: impl Fn(f32) -> f32) -> (f32, f32) {
    const STEP: f32 = 500.0;
    let ours = |pace: f32| ((pace - 1500.0) / 6000.0).clamp(0.0, 1.0).sqrt();
    let mean = (0..=3).map(|k| left(k as f32 * STEP)).sum::<f32>() / 4.0;
    let still = left(0.0).max(mean).clamp(0.0, 1.0);
    let (along, square) = (4..=15).map(|k| k as f32 * STEP).fold((0.0, 0.0), |(along, square), pace| {
        (along + ours(pace) * (left(pace) - still), square + ours(pace) * ours(pace))
    });
    let quick = (still + along / square).clamp(0.0, 1.0);
    let most = still.max(quick);
    if most <= 0.0 {
        return (1.0, 0.0);
    }
    (most, if quick < still { 1.0 - quick / still } else { still / quick - 1.0 })
}

/// Gives `b` what of its ink another app leaves at each pace of the hand (`left`, as [`by_pace`]
/// has it): ours scales a stamp's opacity before it is eased, so by its root.
fn fade_by_pace(b: &mut Brush, left: impl Fn(f32) -> f32) {
    use procraft_engine::brush::FLOW_POWER;
    let (most, amount) = by_pace(|pace| left(pace).clamp(0.0, 1.0).powf(1.0 / FLOW_POWER));
    b.set_setting("speed_opacity", amount);
    b.flow *= most.powf(FLOW_POWER);
}

/// Gives `b` a Clip Studio sub tool's start and end, for a pen and a finger alike: as long as its
/// own (as classic tapers, over canvas pixels; one kept as a share of the stroke taken of a stroke
/// as long as a full taper), thinning and fading as far as it says.
fn csp_taper(b: &mut Brush, t: &procraft_engine::csp::CspTaper) {
    let span = procraft_engine::brush::CLASSIC_TAPER_SPAN;
    let length = |l: Option<f32>| l.map_or(0.0, |l| if t.of_stroke { l } else { l / span });
    b.set_setting("classic_taper", 1.0);
    for tool in ["pen", "touch"] {
        for (part, value) in
            [("start", length(t.start)), ("end", length(t.end)), ("size", t.size), ("opacity", t.opacity)]
        {
            b.set_setting(&format!("{tool}_taper_{part}"), value);
        }
    }
}

/// A Clip Studio texture's picture of no more than this many pixels a side is a pattern of pixels
/// (a dither's), its grain read sharp.
const CSP_PIXEL_PATTERN: u32 = 64;

/// Gives `b` a Clip Studio texture as its grain, fixed to the canvas as paper is: the ink its
/// picture lays (which the grain lets through; reversed, where it lays none), tiled at the size of
/// the picture itself times its scale, as strongly as its density says (its differences made
/// stronger: from half of it on, fully), combined with the stroke by the nearest of its modes.
fn csp_paper(b: &mut Brush, t: &procraft_engine::csp::CspTexture) {
    use procraft_engine::csp::TextureMode as M;
    use procraft_engine::document::BlendMode;
    let Some(ink) = t.pngs.iter().find_map(|png| csp_ink(png)) else { return };
    // its thumbnail may be smaller than the picture
    let own = t.width.filter(|w| *w > 0).map_or(1.0, |w| w as f32 / ink.width.max(1) as f32);
    let depth = t.density.unwrap_or(1.0) * if t.emphasized { 2.0 } else { 1.0 };
    let size = (ink.width as usize, ink.height as usize);
    paper(b, size, &ink.pixels, t.reverse, depth.min(1.0), t.scale.unwrap_or(1.0) * own);
    if b.grain.source.is_none() {
        return;
    }
    let mode = match t.mode {
        M::Subtract => BlendMode::Subtract.id(),
        M::Compare => BlendMode::Darken.id(),
        M::Overlay => BlendMode::Overlay.id(),
        M::ColorDodge => BlendMode::ColorDodge.id(),
        M::HardMix => BlendMode::HardMix.id(),
        M::Height => procraft_engine::brush::GRAIN_HEIGHT,
        M::Normal | M::Multiply | M::Other => BlendMode::Multiply.id(),
    };
    // a lighter picture lays less ink, which the grain is (reversed, more)
    let lighter = if t.reverse { 1.0 } else { -1.0 };
    for (key, value) in [
        ("grain_behavior", 1.0),
        ("grain_blend", mode as f32),
        ("grain_brightness", lighter * t.brightness),
        ("grain_contrast", t.contrast),
        // a share of a half turn either way
        ("grain_turn", (t.rotation / std::f32::consts::PI + 1.0).rem_euclid(2.0) - 1.0),
    ] {
        b.set_setting(key, value);
    }
    if ink.width.max(ink.height) <= CSP_PIXEL_PATTERN {
        b.set_setting("grain_filtering", 0.0);
    }
}

/// A Clip Studio material's picture (PNG) as the ink it lays, a tip of it: its dark parts as far
/// as they are opaque (a material is dark on clear, or a picture on white); a picture with next to
/// no dark in it (light on clear) by how opaque it is. None if it lays none, or isn't a picture.
fn csp_ink(png: &[u8]) -> Option<procraft_engine::abr::AbrTip> {
    let (w, h, channels, buf) = decode_picture(png)?;
    let (dark, cover): (Vec<u8>, Vec<u8>) = buf
        .chunks_exact(channels.max(1))
        .take(w * h)
        .map(|px| {
            let get = |k: usize| u32::from(px.get(k).copied().unwrap_or(0));
            let (grey, alpha) = match channels {
                1 => (get(0), 255),
                2 => (get(0), get(1)),
                3 => ((get(0) * 299 + get(1) * 587 + get(2) * 114) / 1000, 255),
                _ => ((get(0) * 299 + get(1) * 587 + get(2) * 114) / 1000, get(3)),
            };
            (((255 - grey.min(255)) * alpha / 255) as u8, alpha.min(255) as u8)
        })
        .unzip();
    let sum = |v: &[u8]| v.iter().map(|&x| u64::from(x)).sum::<u64>();
    // the dark under one fiftieth of what the coverage lays: light on clear
    let pixels = if sum(&dark) * 50 < sum(&cover) { cover } else { dark };
    (pixels.len() == w * h && pixels.iter().any(|&v| v > 0)).then(|| procraft_engine::abr::AbrTip {
        name: String::new(),
        spacing: None,
        width: w as u32,
        height: h as u32,
        pixels,
    })
}

/// Gives `b` another app's texture as its grain, paper the stroke paints through: its grey
/// `pixels`, `w` x `h`, dark letting paint through if `inverted`, showing `depth` strongly, tiled
/// at the picture's own size times `scale`. Nothing if it lets paint through nowhere (or isn't
/// `w` x `h`, or is bigger than a picture read may be).
fn paper(b: &mut Brush, (w, h): (usize, usize), pixels: &[u8], inverted: bool, depth: f32, scale: f32) {
    // (taken as they are: written out as a PNG, a big picture was read back whole twice, #548)
    if w == 0 || h == 0 || w.checked_mul(h) != Some(pixels.len()) || pixels.len() > MOST_PNG_BYTES {
        return;
    }
    let source = Source::new(gray_square((w, h, 1), pixels, inverted, TEXTURE_SIZE));
    if let Some(source) = source.filter(|s| s.pixels.iter().any(|&v| v > 0)) {
        b.grain.image = None;
        b.grain.source = Some(source);
        b.grain.depth = depth.clamp(0.0, 1.0);
        b.set_setting("grain_scale", w as f32 * scale / procraft_engine::studio::MAX_GRAIN_SCALE);
    }
}

/// A brush of a Photoshop preset: its tip as [`abr_shape`] makes it, untapered and without
/// StreamLine, glazed uniformly at its tool's flow and opacity; its size from its tip's pixels;
/// its shape dynamics, scattering, texture (as its grain), transfer and colour dynamics, and its
/// dual brush (as a dual brush's second).
fn abr_brush(a: &procraft_engine::abr::AbrBrush) -> Brush {
    use procraft_engine::abr::{ANGLE_BY_DIRECTION, BY_PRESSURE};
    let mut b = abr_shape(a);
    let d = a.dynamics;
    if d.tip && d.angle_control == ANGLE_BY_DIRECTION {
        b.shape.follow = 1.0;
    }
    let flow = d.tool_flow.unwrap_or(1.0);
    // as a preset comes in elsewhere: no taper, no StreamLine, glazed uniformly at its tool's flow
    for (key, value) in [
        ("pen_taper_size", 0.0),
        ("pen_taper_opacity", 0.0),
        ("touch_taper_size", 0.0),
        ("touch_taper_opacity", 0.0),
        ("streamline", 0.0),
        ("rendering_mode", 1.0),
        ("flow", flow),
    ] {
        b.set_setting(key, value);
    }
    if let Some(opacity) = d.tool_opacity {
        b.max_opacity = opacity;
        b.min_opacity = b.min_opacity.min(opacity);
    }
    if let Some(mode) = a.blend.as_deref().and_then(tool_blend) {
        b.set_setting("blend_mode", mode as f32);
    }
    if let Some(t) = &a.texture {
        abr_paper(&mut b, t);
    }
    // (its noise has the grain only where its texture hasn't it)
    if a.noise && b.grain.source.is_none() {
        abr_noise(&mut b);
    }
    // its most size from its tip's pixels, the least 1%
    if let Some(px) = abr_pixels(a) {
        procraft_engine::brushfile::set_sizes(&mut b, px * ABR_SIZE_PER_PIXEL, Some(0.01));
    }
    // the shape dynamics: pressure or tilt (controls 2, 3) on the size, half of what it lets go
    // of; tilt to the full; its size jitter
    let sized = d.tip && matches!(d.size_control, 2 | 3);
    b.set_setting("pressure_size", if sized { (1.0 - d.min_diameter) / 2.0 } else { 0.0 });
    b.set_setting("tilt_size", if d.tip && d.size_control == 3 { 1.0 } else { 0.0 });
    b.set_setting("jitter_size", if d.tip { d.size_jitter } else { 0.0 });
    if d.tip {
        // each stamp turned at random as far as its angle jitter (a share of a whole turn, as ours
        // is of half a turn either way), flattened at random or by pressure down to its least
        // roundness, and mirrored at random
        b.shape.scatter = d.angle_jitter.clamp(0.0, 1.0);
        let flattened = d.roundness_jitter.min(1.0 - d.min_roundness).max(0.0);
        if flattened > 0.0 {
            b.set_setting("roundness_jitter_y", flattened);
        }
        if d.roundness_control == BY_PRESSURE {
            b.set_setting("pressure_roundness", 1.0 - d.min_roundness);
        }
        for (key, on) in [("flip_x", d.flip_x), ("flip_y", d.flip_y)] {
            if on {
                b.set_setting(key, 1.0);
            }
        }
    }
    // the paint dynamics, pressure's (control 2): the opacity down to its least, the flow from the
    // tool's down to its least; the jitter of either as the opacity's. The stylus page's opacity
    // is kept as "pressure_flow", its flow as "pressure_opacity".
    let pressed = |control: i32| d.paint && control == BY_PRESSURE;
    b.set_setting("pressure_flow", if pressed(d.opacity_control) { 1.0 - d.opacity_min } else { 0.0 });
    b.set_setting("pressure_opacity", if pressed(d.flow_control) { flow * (1.0 - d.flow_min) } else { 0.0 });
    b.set_setting("jitter_opacity", if d.paint { d.flow_jitter.max(d.opacity_jitter) } else { 0.0 });
    if let Some(s) = &a.scatter {
        abr_scatter(&mut b, s, s.amount / 2.0, 1);
    }
    // its colour changed at random, each stamp or each stroke: the brightness either way
    if let Some(c) = &a.color {
        let keys = if c.per_tip {
            ["stamp_hue", "stamp_saturation", "stamp_lightness", "stamp_darkness", "stamp_secondary"]
        } else {
            ["stroke_hue", "stroke_saturation", "stroke_lightness", "stroke_darkness", "stroke_secondary"]
        };
        let half = c.brightness / 2.0;
        for (key, amount) in keys.into_iter().zip([c.hue, c.saturation, half, half, c.background]) {
            if amount > 0.0 {
                b.set_setting(key, amount);
            }
        }
    }
    if let Some(dual) = &a.dual {
        abr_dual(&mut b, a, dual);
    }
    b
}

/// A brush of a Photoshop preset's tip (or a dual brush's): its sampled tip, mirrored as it says,
/// or round with its hardness; its roundness, spacing and angle.
fn abr_shape(a: &procraft_engine::abr::AbrBrush) -> Brush {
    let mut b = match &a.tip {
        Some(t) if a.flipped.0 || a.flipped.1 => tip_brush(&mirrored(t, a.flipped)),
        Some(t) => tip_brush(t),
        None => {
            let mut b = Brush { name: a.name.clone(), ..Brush::round_pen() };
            if let Some(h) = a.hardness {
                b.hardness = h;
            }
            b
        }
    };
    // no thinner than the app's least (its stamps are drawn no thinner), so that it is the
    // same read back from our own file
    if let Some(r) = a.roundness {
        b.shape.roundness = r.clamp(LEAST_ROUNDNESS, 1.0);
    }
    if let Some(spacing) = a.spacing {
        // half a pixel less, as a share of the tip's diameter: a small tip's stamps come closer,
        // and a spacing of under half a pixel is none
        let less = a.diameter.filter(|d| *d > 0.0).map_or(0.0, |d| ABR_SPACING_LESS_PX / d);
        b.spacing = Brush::spacing_within_reach((spacing - less).max(0.0));
    }
    // Photoshop turns the other way (its 129 degrees are -129 here)
    b.shape.rotation = -a.angle;
    b
}

/// A Photoshop tip mirrored side to side (`flipped.0`) and top to bottom (`flipped.1`).
fn mirrored(t: &procraft_engine::abr::AbrTip, (across, down): (bool, bool)) -> procraft_engine::abr::AbrTip {
    let (w, h) = (t.width as usize, t.height as usize);
    let pixels = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let (x, y) = (if across { w - 1 - x } else { x }, if down { h - 1 - y } else { y });
            t.pixels.get(y * w + x).copied().unwrap_or(0)
        })
        .collect();
    procraft_engine::abr::AbrTip { pixels, ..t.clone() }
}

/// A Photoshop preset's size in its own pixels: a computed tip's diameter, a sampled one's no
/// taller than its picture.
fn abr_pixels(a: &procraft_engine::abr::AbrBrush) -> Option<f32> {
    match (&a.tip, a.diameter) {
        (None, d) => d,
        (Some(t), d) => Some(d.map_or(t.height as f32, |d| d.min(t.height as f32))),
    }
}

/// Gives `b` a Photoshop preset's scattering: each stamp thrown across the stroke (and along it,
/// on both axes) as far as `reach` of its diameters either way (a preset's own tip half its
/// amount), as far as the pressure lets it if the pressure controls it; as many stamps a step as
/// its count (times `per_step`), fewer at random by its count jitter, and fewer with less pressure
/// if the pressure controls the count.
fn abr_scatter(b: &mut Brush, s: &procraft_engine::abr::AbrScatter, reach: f32, per_step: u32) {
    use procraft_engine::abr::BY_PRESSURE;
    use procraft_engine::brush::PressureCurve;
    use procraft_engine::geom::Vec2;
    let rising = || Some(Curve::new(&[Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0)]));
    let control = jitter_control(b, reach);
    for (on, key, by) in [
        (true, "jitter_lateral", PressureCurve::LateralJitter),
        (s.both_axes, "jitter_linear", PressureCurve::LinearJitter),
    ] {
        if on && control > 0.0 {
            b.set_setting(key, control);
            if s.control == BY_PRESSURE {
                b.pressure_curves.set(by, rising());
            }
        }
    }
    b.shape.count = s.count.saturating_mul(per_step).clamp(1, procraft_engine::studio::MAX_COUNT);
    if b.shape.count > 1 {
        if s.count_jitter > 0.0 {
            b.set_setting("count_jitter", s.count_jitter);
        }
        if s.count_control == BY_PRESSURE {
            b.pressure_curves.set(PressureCurve::Count, rising());
        }
    }
}

/// Gives `b` a Photoshop preset's texture as its grain, fixed to the canvas: the pattern (light
/// letting paint through, dark if it is inverted) tiled at its own size times its scale, made
/// lighter (before it is inverted) and of more contrast as it says, combined with each stamp as
/// it is laid if the preset textures each tip, else with the stroke as a whole, by the nearest of
/// the modes to the preset's. Textured stamp by stamp, the heights come in as our heights, as deep
/// as their depth raises a stamp (see [`KritaHeight`]: Photoshop's own are the forms that one
/// names after it), and the depth varies from its least by the pressure (or the pen's lean) as the
/// preset says, and at random by its depth jitter. Over the stroke as a whole the depth is how
/// much of the texture shows (none at 0%, the pattern's dark taking all the paint at 100%), so a
/// height is multiplied: as a height a shallow one would leave no paint at all.
fn abr_paper(b: &mut Brush, t: &procraft_engine::abr::AbrTexture) {
    use procraft_engine::abr::{BY_PRESSURE, BY_TILT};
    use procraft_engine::brush::PressureCurve;
    use procraft_engine::document::BlendMode;
    use procraft_engine::geom::Vec2;
    let depth = t.depth.unwrap_or(1.0);
    paper(b, (t.width as usize, t.height as usize), &t.pixels, t.invert, depth, t.scale.unwrap_or(1.0));
    if b.grain.source.is_none() {
        return;
    }
    let heights = matches!(t.blend.as_deref(), Some("Hght" | "linearHeight"));
    let height = match t.blend.as_deref() {
        Some("Hght") if t.each_tip => Some(KritaHeight::PhotoshopHeight { linear: false }),
        Some("linearHeight") if t.each_tip => Some(KritaHeight::PhotoshopHeight { linear: true }),
        _ => None,
    };
    let mode = match height {
        Some(h) => h.mode(),
        None if heights => BlendMode::Multiply.id(),
        None => t.blend.as_deref().and_then(texture_blend).unwrap_or(BlendMode::Multiply.id()),
    };
    let deep = |strength: f32| match height {
        Some(h) => (h.raise(strength) / 12.0).clamp(0.0, 1.0),
        None => strength.clamp(0.0, 1.0),
    };
    b.grain.depth = deep(depth);
    // the pattern is made lighter before it is inverted: ours is lightened after, so an inverted
    // one is darkened as far
    let lighter = (t.brightness as f32 / 255.0).clamp(-1.0, 1.0) * if t.invert { -1.0 } else { 1.0 };
    for (key, value) in [
        ("grain_behavior", 1.0),
        ("grain_blend", mode as f32),
        ("grain_brightness", lighter),
        ("grain_contrast", (t.contrast as f32 / 100.0).clamp(-1.0, 1.0)),
    ] {
        b.set_setting(key, value);
    }
    if !t.each_tip {
        return;
    }
    b.set_setting("grain_each_stamp", 1.0);
    let least = deep(t.min_depth.unwrap_or(0.0).min(depth));
    match t.depth_control {
        BY_PRESSURE => {
            b.set_setting("grain_depth_min", least);
            b.pressure_curves
                .set(PressureCurve::GrainDepth, Some(Curve::new(&[Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0)])));
        }
        BY_TILT => {
            b.set_setting("grain_depth_min", least);
            b.set_setting("grain_depth_tilt", 1.0);
        }
        _ => {}
    }
    if t.depth_jitter > 0.0 {
        b.set_setting("grain_depth_jitter", t.depth_jitter);
    }
}

/// Gives `b` a Photoshop preset's noise, which speckles a tip's soft parts: a grain of white noise
/// fixed to the canvas, a pixel a texel, going on each stamp as a height raising a stamp twice
/// over, so a stamp's full parts stay whole and a half covered pixel is covered or not at random.
fn abr_noise(b: &mut Brush) {
    use procraft_engine::brush::GRAIN_HEIGHT;
    let mut seed = 0x2545_F491_4F6C_DD1D_u64;
    let pixels = (0..TEXTURE_SIZE * TEXTURE_SIZE)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 56) as u8
        })
        .collect();
    b.grain.image = None;
    b.grain.source = Source::new(pixels);
    b.grain.depth = 2.0 / 12.0;
    for (key, value) in [
        ("grain_behavior", 1.0),
        ("grain_each_stamp", 1.0),
        ("grain_blend", GRAIN_HEIGHT as f32),
        ("grain_scale", TEXTURE_SIZE as f32 / procraft_engine::studio::MAX_GRAIN_SCALE),
        ("grain_filtering", 0.0),
    ] {
        b.set_setting(key, value);
    }
}

/// Gives `b` a Photoshop preset's dual brush as its second: the second tip's own shape, spacing
/// and random mirroring (its "Flip") at its size for each of the first's, its stroke combined with
/// the first's by the nearest of the dual modes to the preset's. Its scatter goes by the first
/// tip's size: a dual brush's tip a fraction of the first's (grit across a dry brush, say) is
/// thrown across all of the first's stroke. Thrown farther than our jitter throws a stamp of its
/// own size, it is sprayed (see [`abr_spray`]).
fn abr_dual(b: &mut Brush, a: &procraft_engine::abr::AbrBrush, dual: &procraft_engine::abr::AbrBrush) {
    let main_px = abr_pixels(a).filter(|p| *p > 0.0).unwrap_or(1.0);
    let dual_px = abr_pixels(dual).filter(|p| *p > 0.0).unwrap_or(main_px);
    // how far its stamps are thrown either way, pixels; sprayed, no farther than a stamp (of a
    // picture) as big as a brush may be holds (the first's most size is its own pixels)
    let thrown = dual.scatter.map_or(0.0, |s| s.amount / 2.0 * main_px);
    let most = procraft_engine::studio::MOST_SIZE * procraft_engine::brushfile::PIXELS_PER_SIZE;
    let widest = main_px * most / b.max_size.max(1e-3);
    let sprayed = (2.0 * thrown + dual_px).min(widest);
    let plain = procraft_engine::abr::AbrBrush { scatter: None, ..dual.clone() };
    let (mut second, stamp_px, per_step, thrown) = if (sprayed - dual_px) / 2.0 <= ABR_SPRAYED_FROM * dual_px {
        (abr_brush(&plain), dual_px, 1, thrown)
    } else {
        let (second, per_step) = abr_spray(&plain, dual_px, sprayed);
        (second, sprayed, per_step, (sprayed - dual_px) / 2.0)
    };
    if let Some(s) = &dual.scatter {
        abr_scatter(&mut second, s, thrown / stamp_px, per_step);
    }
    if dual.dynamics.flip_x {
        second.set_setting("flip_x", 1.0);
    }
    let ratio = stamp_px / main_px;
    second.max_size = (b.max_size * ratio).clamp(0.5, (second.most_size() * second.size_unit()).max(0.5));
    second.min_size = (b.min_size * ratio).min(second.max_size);
    b.secondary = Some(Box::new(second));
    let mode = a.dual_mode.as_deref().and_then(texture_blend).unwrap_or_else(|| {
        log::warn!("Photoshop preset \"{}\": dual brush mode {:?} combines as multiply", a.name, a.dual_mode);
        procraft_engine::document::BlendMode::Multiply.id()
    });
    b.set_setting("dual_blend", mode as f32);
}

/// How far (in its own diameters) a dual brush's tip may be thrown before it is sprayed: our
/// jitter throws a stamp a little over two.
const ABR_SPRAYED_FROM: f32 = 2.0;

/// A Photoshop dual brush's tip, `dual_px` pixels across, as a spray `stamp_px` across: a stamp as
/// wide as the reach the tip is thrown across holding it in its middle (see [`spray_tip`]), laying
/// as many of the tip along the stroke as its own spacing does. A stamp so large keeps a roomy
/// spacing (see [`procraft_engine::studio::ROOMY_SPACING`]): where the tip's own steps are closer,
/// more of it are laid at each step. With how many stamps a step lays for each one the tip does.
fn abr_spray(dual: &procraft_engine::abr::AbrBrush, dual_px: f32, stamp_px: f32) -> (Brush, u32) {
    use procraft_engine::abr::{AbrBrush, AbrTip};
    let particle = dual.tip.as_ref().map(|t| mirrored(t, dual.flipped));
    let tip = spray_tip(particle.as_ref(), dual.hardness.unwrap_or(1.0), (1.0, false), 0.0, dual_px / stamp_px);
    let sprayed = AbrBrush {
        tip: Some(AbrTip { name: dual.name.clone(), ..tip }),
        flipped: (false, false),
        hardness: None,
        spacing: None,
        diameter: Some(stamp_px),
        ..dual.clone()
    };
    let mut b = abr_brush(&sprayed);
    // the tip's own steps (half a pixel less, as its spacing comes in), and the stamp's
    let step = (dual.spacing.unwrap_or(ABR_DEFAULT_SPACING) * dual_px - ABR_SPACING_LESS_PX).max(0.1);
    let spacing = (step / stamp_px).max(procraft_engine::studio::ROOMY_SPACING);
    b.spacing = Brush::spacing_within_reach(spacing);
    let per_step = (b.spacing * stamp_px / step).round().clamp(1.0, procraft_engine::studio::MAX_COUNT as f32);
    (b, per_step as u32)
}

/// The spacing a Photoshop tip has that doesn't say (its own default), a share of its diameter.
const ABR_DEFAULT_SPACING: f32 = 0.25;

/// The grain blend mode of a Photoshop texture's or dual brush's mode (its four-letter name), if
/// we have it.
fn texture_blend(name: &str) -> Option<u32> {
    use procraft_engine::document::BlendMode;
    Some(match name {
        "Mltp" => BlendMode::Multiply.id(),
        "Sbtr" => BlendMode::Subtract.id(),
        "Drkn" => BlendMode::Darken.id(),
        "Ovrl" => BlendMode::Overlay.id(),
        "CDdg" => BlendMode::ColorDodge.id(),
        "CBrn" => BlendMode::ColorBurn.id(),
        "linearBurn" => BlendMode::LinearBurn.id(),
        "hardMix" => BlendMode::HardMix.id(),
        "Hght" => procraft_engine::brush::GRAIN_HEIGHT,
        "linearHeight" => procraft_engine::brush::GRAIN_LINEAR_HEIGHT,
        _ => return None,
    })
}

/// The blend mode of a Photoshop tool's mode (its four-letter name), for those we have but Normal.
fn tool_blend(name: &str) -> Option<u32> {
    use procraft_engine::document::BlendMode;
    Some(match name {
        "Mltp" => BlendMode::Multiply.id(),
        "Drkn" => BlendMode::Darken.id(),
        "Lghn" => BlendMode::Lighten.id(),
        "Scrn" => BlendMode::Screen.id(),
        "Ovrl" => BlendMode::Overlay.id(),
        "CBrn" => BlendMode::ColorBurn.id(),
        "CDdg" => BlendMode::ColorDodge.id(),
        _ => return None,
    })
}

/// A brush of a GIMP generated brush: round with its hardness and how round it is, or its square
/// or diamond drawn; its spacing and angle.
fn generated_brush(g: &procraft_engine::gbr::Generated) -> Brush {
    let mut b = match procraft_engine::gbr::generated_tip(g) {
        Some(tip) => tip_brush(&tip),
        None => {
            let mut b = Brush { name: g.name.clone(), ..Brush::round_pen() };
            // ours paints half halfway between its hardness and its edge: where GIMP's does
            b.hardness = (2.0 * procraft_engine::gbr::generated_half(g.hardness) - 1.0).clamp(0.0, 1.0);
            b.shape.roundness = (1.0 / g.aspect).clamp(LEAST_ROUNDNESS, 1.0);
            b
        }
    };
    b.spacing = Brush::spacing_within_reach(g.spacing);
    b.shape.rotation = g.angle;
    b
}

/// A tip larger than a `Source` holds, fitted into a square as [`fitted`] fits it, as large as the
/// tip goes (a power of two no larger than its longer side, up to [`FULL_GRAIN_MOST`]): drawn large,
/// a stamp then shows the tip's own detail rather than the small square's blown up. None for a
/// tip no larger than a `Source`.
fn full_tip(t: &procraft_engine::abr::AbrTip) -> Option<FullGrain> {
    let longest = t.width.max(t.height) as usize;
    let side = (1usize << longest.max(1).ilog2()).min(FULL_GRAIN_MOST);
    (side > TEXTURE_SIZE).then(|| FullGrain::new(side as u32, fitted_at(t, side))).flatten()
}

/// `b`'s shape as the sampled tip `t`: the small square, and the tip at its own size beside it.
fn give_tip(b: &mut Brush, t: &procraft_engine::abr::AbrTip) {
    b.shape.image = None;
    b.shape.source = Source::new(fitted(t));
    b.shape_file = b.shape.source.as_ref().zip(full_tip(t)).map(|(source, full)| ShapeFile { source: source.id, full });
}

/// A brush of a sampled tip: its shape, with its spacing.
fn tip_brush(t: &procraft_engine::abr::AbrTip) -> Brush {
    let mut b = Brush { name: t.name.clone(), ..Brush::round_pen() };
    give_tip(&mut b, t);
    if let Some(spacing) = t.spacing {
        b.spacing = Brush::spacing_within_reach(spacing);
    }
    b
}

/// A brush of a Krita preset: its tip (round, or an image), spacing, angle, and what pressure
/// changes.
fn krita_brush(k: &procraft_engine::krita::KritaBrush) -> Brush {
    use procraft_engine::krita::KritaTip;
    let tip = match &k.tip {
        KritaTip::Round { .. } => None,
        KritaTip::Image(t) => Some(t.clone()),
        KritaTip::Png(png) => png_tip(png, false),
    };
    let mut b = Brush { name: k.name.clone(), ..Brush::round_pen() };
    if let Some(t) = &tip {
        give_tip(&mut b, t);
    }
    if let KritaTip::Round { hardness, roundness } = k.tip {
        b.hardness = hardness.clamp(0.0, 1.0);
        b.shape.roundness = roundness.clamp(LEAST_ROUNDNESS, 1.0);
    }
    if let Some(spacing) = k.spacing {
        b.spacing = Brush::spacing_within_reach(spacing);
    }
    // Krita turns its tips counter-clockwise on the canvas, ours clockwise
    b.shape.rotation = (-k.angle).rem_euclid(std::f32::consts::TAU);
    if k.follows {
        b.shape.follow = 1.0;
    }
    if k.turns_at_random {
        // a half turn either way: any angle
        b.shape.scatter = 1.0;
    }
    b.shape.scatter = b.shape.scatter.max(k.rotation_random);
    if k.rotation_per_stroke {
        b.shape.randomise = true;
    }
    if k.follows_tilt {
        b.shape.follow_azimuth = true;
    }
    for (key, on) in [("flip_x", k.mirror.0), ("flip_y", k.mirror.1)] {
        if on {
            b.set_setting(key, 1.0);
        }
    }
    if let Some(s) = &k.scatter {
        krita_scatter(&mut b, s);
    }
    // its colour changed at random each stamp, or each stroke
    for (keys, amounts) in [
        (["stamp_hue", "stamp_saturation", "stamp_lightness", "stamp_darkness"], k.color_random),
        (["stroke_hue", "stroke_saturation", "stroke_lightness", "stroke_darkness"], k.color_per_stroke),
    ] {
        for (key, amount) in keys.into_iter().zip(amounts) {
            if amount > 0.0 {
                b.set_setting(key, amount);
            }
        }
    }
    // flattened at random, or by the pressure
    if k.ratio_random > 0.0 {
        b.set_setting("roundness_jitter_y", k.ratio_random);
    }
    // the secondary colour (Krita's background) where pressure leaves its colour out
    if let Some(points) = &k.mix_pressure {
        let left: Vec<procraft_engine::geom::Vec2> =
            points.iter().map(|p| procraft_engine::geom::Vec2::new(p.x, 1.0 - p.y.clamp(0.0, 1.0))).collect();
        b.set_setting("pressure_secondary", 1.0);
        b.pressure_curves.set(procraft_engine::brush::PressureCurve::Secondary, Some(Curve::new(&left)));
    }
    if let Some(points) = &k.ratio_pressure {
        b.set_setting("pressure_roundness", 1.0);
        b.pressure_curves.set(procraft_engine::brush::PressureCurve::Roundness, Some(Curve::new(points)));
    }
    // the size from nothing up to all of it along its pressure curve, if pressure drives it
    match &k.size_pressure {
        Some(points) => {
            b.pressure_size = 1.0;
            b.size_curve = Curve::new(points);
            // (our round pen's least held it at a pixel or more)
            b.min_size = 0.0;
        }
        None => b.pressure_size = 0.0,
    }
    // Krita multiplies a texture into each stamp at its strength (unless its texturing is soft):
    // that strength, as far as the pressure takes it, is less paint laid, the texture as strong
    let (flow, flow_pressure) = match &k.texture {
        Some(t) if t.mode == 0 && !t.soft => {
            (k.flow * t.strength, multiplied(k.flow_pressure.as_deref(), t.strength_pressure.as_deref()))
        }
        _ => (k.flow, k.flow_pressure.clone()),
    };
    krita_paint(&mut b, k.opacity, flow, k.opacity_pressure.as_deref(), flow_pressure.as_deref(), k.wash);
    krita_speed(&mut b, &k.speed);
    if let Some(t) = &k.texture {
        krita_paper(&mut b, t, k.speckled, &k.name);
    }
    // a masking brush is a dual brush's second: its size a share of this one's, its coverage
    // combined with this one's by the nearest of the modes
    if let Some(m) = &k.masking {
        let mut second = krita_brush(&m.brush);
        // (one the pressure thins goes down to nothing, whatever this one does)
        second.min_size = (b.min_size * m.size).min(second.min_size);
        second.max_size = (b.max_size * m.size).min(second.most_size() * second.size_unit());
        masking_paint(&mut second, m);
        b.secondary = Some(Box::new(second));
        let mode = masking_mode(&m.op).unwrap_or_else(|| {
            log::warn!("Krita preset \"{}\": masking op {} combines as multiply", k.name, m.op);
            procraft_engine::document::BlendMode::Multiply.id()
        });
        b.set_setting("dual_blend", mode as f32);
    }
    if !k.missing.is_empty() {
        log::warn!("Krita preset \"{}\": {} not in its file, or not readable", k.name, k.missing.join(", "));
    }
    b
}

/// Gives `b` a Krita preset's texture as its grain: the mask Krita makes of its picture (light
/// keeping the paint where it multiplies), combined with each stamp by the nearest of the modes
/// to Krita's. Multiplied its own way (not soft), the grain is whole and the strength is in the
/// paint laid ([`krita_brush`]). The modes that take paint away as a height (subtract, linear
/// burn, the heights, hard mix softer) come in as our heights (see [`KritaHeight`]): the grain the
/// picture their mode takes away by, as deep as their strength raises a stamp (by the pressure, if
/// it follows it). Soft, the strength is how deep the mask goes. Each stamp is textured as it is
/// laid, as Krita's are, unless its tip is `speckled` and the strength holds still.
fn krita_paper(b: &mut Brush, t: &procraft_engine::krita::KritaTexture, speckled: bool, name: &str) {
    use procraft_engine::brush::PressureCurve;
    use procraft_engine::geom::Vec2;
    use procraft_engine::krita::KritaPicture;
    let mask = |grey: f32, alpha: f32| (t.mask_value(grey / 255.0, alpha / 255.0) * 255.0).round() as u8;
    let picture = match &t.picture {
        KritaPicture::Encoded(png) => decode_picture(png).map(|(w, h, channels, buf)| {
            let pixels = buf
                .chunks_exact(channels.max(1))
                .take(w * h)
                .map(|px| {
                    let get = |k: usize| f32::from(px.get(k).copied().unwrap_or(0));
                    // Krita's grey: its own weights of red, green and blue, in 32nds
                    let grey = || ((11.0 * get(0) + 16.0 * get(1) + 5.0 * get(2)) / 32.0).floor();
                    match channels {
                        1 => mask(get(0), 255.0),
                        2 => mask(get(0), get(1)),
                        3 => mask(grey(), 255.0),
                        _ => mask(grey(), get(3)),
                    }
                })
                .collect::<Vec<u8>>();
            (w as u32, h as u32, pixels)
        }),
        KritaPicture::Grey(g) => {
            Some((g.width, g.height, g.pixels.iter().map(|&v| mask(f32::from(v), 255.0)).collect()))
        }
    };
    let Some((w, h, mut pixels)) = picture else { return };
    let height = (!t.soft).then(|| KritaHeight::of(t.mode)).flatten();
    if let Some(height) = height {
        for v in &mut pixels {
            *v = (height.grain(f32::from(*v) / 255.0) * 255.0).round() as u8;
        }
    }
    paper(b, (w as usize, h as usize), &pixels, false, t.strength, t.scale);
    if b.grain.source.is_none() {
        return;
    }
    // Krita textures each stamp before it is laid (a stamp of little flow is textured, then
    // builds up), so ours goes on stamp by stamp too; but a speckled tip's holes, drawn once,
    // blur in a small stamp and would take its texture away with them, so (as long as the
    // strength holds still) its texture goes over the stroke as a whole
    let pressed = t.strength_pressure.as_deref().map(Curve::new);
    if pressed.is_some() || !speckled {
        b.set_setting("grain_each_stamp", 1.0);
    }
    if let Some(height) = height {
        b.set_setting("grain_blend", height.mode() as f32);
        let depth = |strength: f32| (height.raise(strength) / 12.0).clamp(0.0, 1.0);
        match &pressed {
            // the strength by the pressure: as deep as the most it goes to, and its share of that
            // at each pressure
            Some(curve) => {
                let places = || (0..=32).map(|i| i as f32 / 32.0);
                let depths: Vec<(f32, f32)> = places().map(|x| (x, depth(t.strength * curve.eval(x)))).collect();
                let most = depths.iter().map(|(_, d)| *d).fold(0.0, f32::max).max(1e-4);
                let points: Vec<Vec2> = depths.iter().map(|&(x, d)| Vec2::new(x, d / most)).collect();
                b.grain.depth = most;
                b.pressure_curves.set(PressureCurve::GrainDepth, Some(Curve::new(&points)));
            }
            None => b.grain.depth = depth(t.strength),
        }
        return;
    }
    let mode = t.op().and_then(masking_mode).unwrap_or_else(|| {
        log::warn!("Krita preset \"{name}\": texturing mode {} combines as multiply", t.mode);
        procraft_engine::document::BlendMode::Multiply.id()
    });
    b.set_setting("grain_blend", mode as f32);
    match (t.mode, t.soft) {
        (0, false) => b.grain.depth = 1.0,
        (0 | 1, true) => b.pressure_curves.set(PressureCurve::GrainDepth, pressed),
        _ => {}
    }
}

/// A Krita texturing mode (not soft) that takes paint away as a height does, as one of our two
/// heights, which take a stamp's coverage raised by twelve times the depth, less the grain. At a
/// full stamp Krita's mode lays its raise at the strength less the grain it takes from the mask:
///
/// - subtract: the stamp less the mask and less what the strength falls short of 1;
/// - linear burn: the mask and the stamp times the strength, less 1 (the grain the mask's
///   inverse: the same at every coverage);
/// - height (and linear height, which multiplies as well): the stamp over what the strength
///   (times 0.99) falls short of 1, less that and less the mask;
/// - their Photoshop forms: the stamp times ten times the strength, less the mask;
/// - hard mix softer: three times the stamp times the strength, less twice the mask's inverse.
///   That takes more away than a grain holds: ours lays half of it (the mask's inverse less the
///   stamp times one and a half times the strength), so it lays nothing just where Krita's does
///   and as much more for more strength, and its stamps build up to as much.
///
/// So the depth at a strength is the raise over 12. Where the strength takes off what it falls
/// short of (subtract, height), that is taken off a full stamp: a stamp's soft edge keeps a little
/// more than Krita's at a weak strength.
#[derive(Clone, Copy, Debug, PartialEq)]
enum KritaHeight {
    Subtract,
    LinearBurn,
    Height { linear: bool },
    PhotoshopHeight { linear: bool },
    HardMixSofter,
}

impl KritaHeight {
    /// The height Krita's mode `mode` comes in as; none for a mode that doesn't take paint away as
    /// a height.
    fn of(mode: u32) -> Option<KritaHeight> {
        Some(match mode {
            1 => KritaHeight::Subtract,
            9 => KritaHeight::LinearBurn,
            11 => KritaHeight::HardMixSofter,
            12 | 13 => KritaHeight::Height { linear: mode == 13 },
            14 | 15 => KritaHeight::PhotoshopHeight { linear: mode == 15 },
            _ => return None,
        })
    }

    /// Our grain mode it is drawn by.
    fn mode(self) -> u32 {
        use procraft_engine::brush::{GRAIN_HEIGHT, GRAIN_LINEAR_HEIGHT};
        match self {
            KritaHeight::Height { linear: true } | KritaHeight::PhotoshopHeight { linear: true } => GRAIN_LINEAR_HEIGHT,
            _ => GRAIN_HEIGHT,
        }
    }

    /// The grain a mask value `m` (0 to 1) becomes.
    fn grain(self, m: f32) -> f32 {
        match self {
            KritaHeight::LinearBurn | KritaHeight::HardMixSofter => 1.0 - m,
            _ => m,
        }
    }

    /// How far a full stamp is raised at a strength (0 to 1).
    fn raise(self, strength: f32) -> f32 {
        let s = strength.clamp(0.0, 1.0);
        match self {
            KritaHeight::Subtract | KritaHeight::LinearBurn => s,
            KritaHeight::Height { .. } => {
                let short = 1.0 - 0.99 * s;
                1.0 / short - short
            }
            KritaHeight::PhotoshopHeight { .. } => 10.0 * s,
            KritaHeight::HardMixSofter => 1.5 * s,
        }
    }
}

/// Two pressure curves (points 0..1 from the left) multiplied across, at 17 places; either alone
/// as it is; none for neither.
fn multiplied(
    a: Option<&[procraft_engine::geom::Vec2]>,
    b: Option<&[procraft_engine::geom::Vec2]>,
) -> Option<Vec<procraft_engine::geom::Vec2>> {
    use procraft_engine::geom::Vec2;
    match (a, b) {
        (None, None) => None,
        (Some(one), None) | (None, Some(one)) => Some(one.to_vec()),
        (Some(a), Some(b)) => {
            let (a, b) = (Curve::new(a), Curve::new(b));
            Some((0..=16).map(|i| i as f32 / 16.0).map(|x| Vec2::new(x, a.eval(x) * b.eval(x))).collect())
        }
    }
}

/// The curve that, eased as a stamp's opacity is (to the power
/// [`procraft_engine::brush::FLOW_POWER`]), lays what `curve` says: its root, taken across it (at 17
/// places and at its own points, so a straight one bends as it should, and between them wherever it
/// would still lay something else: a root rises steeply from nothing, so at 17 places alone a pen
/// touching lightly laid a quarter of what it should).
fn eased_root(curve: &Curve) -> Curve {
    use procraft_engine::brush::FLOW_POWER;
    use procraft_engine::geom::Vec2;
    let mut places: Vec<f32> =
        (0..=16).map(|i| i as f32 / 16.0).chain(curve.points().iter().map(|p| p.x.clamp(0.0, 1.0))).collect();
    let lays = |x: f32| curve.eval(x).max(0.0);
    let through = |places: &[f32]| {
        Curve::new(&places.iter().map(|&x| Vec2::new(x, lays(x).powf(1.0 / FLOW_POWER))).collect::<Vec<_>>())
    };
    let mut root = through(&places);
    for _ in 0..5 {
        places.sort_by(f32::total_cmp);
        let missed: Vec<f32> = places
            .windows(2)
            .filter_map(|w| Some((*w.first()?, *w.get(1)?)))
            .map(|(a, b)| (a, b, 0.5 * (a + b)))
            .filter(|&(a, b, x)| b - a > 2e-3 && (root.eval(x).powf(FLOW_POWER) - lays(x)).abs() > 2e-3)
            .map(|(_, _, x)| x)
            .collect();
        if missed.is_empty() {
            break;
        }
        places.extend(missed);
        root = through(&places);
    }
    root
}

/// Gives `b` a Krita preset's scatter as jitter along the stroke and across it: as far at most
/// (its amount of diameters, up to as far as our jitter reaches) and as the pressure lets it.
fn krita_scatter(b: &mut Brush, s: &procraft_engine::krita::KritaScatter) {
    use procraft_engine::brush::PressureCurve;
    let control = jitter_control(b, s.amount);
    let curve = s.pressure.as_deref().map(Curve::new);
    for (on, key, by) in [
        (s.along, "jitter_linear", PressureCurve::LinearJitter),
        (s.across, "jitter_lateral", PressureCurve::LateralJitter),
    ] {
        if on {
            b.set_setting(key, control);
            b.pressure_curves.set(by, curve.clone());
        }
    }
}

/// Gives `b` how a Krita preset's size, opacity and flow follow the hand's speed, by their speed
/// sensors' curves. The preset's own size isn't kept, so the size chosen is its widest.
fn krita_speed(b: &mut Brush, s: &procraft_engine::krita::KritaSpeed) {
    let at = |curve: &Curve, pace: f32| curve.eval(pace / procraft_engine::krita::SPEED_FULL).clamp(0.0, 1.0);
    if let Some(points) = &s.size {
        let curve = Curve::new(points);
        b.set_setting("speed_size", by_pace(|pace| at(&curve, pace)).1);
    }
    let inks: Vec<Curve> = [&s.opacity, &s.flow].into_iter().flatten().map(|p| Curve::new(p)).collect();
    if !inks.is_empty() {
        fade_by_pace(b, |pace| inks.iter().map(|c| at(c, pace)).product());
    }
}

/// Gives a masking brush's second how much it lays, as Krita's wash mode (the only one it masks
/// in) has it (see [`krita_paint`]).
fn masking_paint(second: &mut Brush, m: &procraft_engine::krita::KritaMasking) {
    krita_paint(second, m.opacity, m.flow, m.opacity_pressure.as_deref(), m.flow_pressure.as_deref(), true);
}

/// Gives `b` how much a Krita brush lays, its `opacity` and `flow` each scaled by its pressure
/// curve, if it has one. In wash mode each stamp lays the flow, towards the most the stroke may
/// reach, which is the opacity; built up, each stamp lays the opacity times the flow.
fn krita_paint(
    b: &mut Brush,
    opacity: f32,
    flow: f32,
    opacity_pressure: Option<&[procraft_engine::geom::Vec2]>,
    flow_pressure: Option<&[procraft_engine::geom::Vec2]>,
    wash: bool,
) {
    use procraft_engine::brush::PressureCurve;
    use procraft_engine::geom::Vec2;
    b.max_opacity = 1.0;
    let rooted = |points: &[Vec2]| eased_root(&Curve::new(points));
    b.pressure_opacity = 0.0;
    if !wash {
        b.flow = opacity * flow;
        // both curves at once, multiplied across
        if let Some(points) = multiplied(opacity_pressure, flow_pressure) {
            b.pressure_opacity = 1.0;
            b.opacity_curve = rooted(&points);
        }
        return;
    }
    b.flow = flow;
    if let Some(points) = flow_pressure {
        b.pressure_opacity = 1.0;
        b.opacity_curve = rooted(points);
    }
    // the stroke builds up towards what its transfer lets through: the opacity, by the pressure
    let most = match opacity_pressure {
        Some(points) => points.iter().map(|p| Vec2::new(p.x, p.y * opacity)).collect(),
        None => vec![Vec2::new(0.0, opacity), Vec2::new(1.0, opacity)],
    };
    if opacity_pressure.is_some() || opacity < 1.0 {
        b.set_setting("pressure_flow", 1.0);
        b.pressure_curves.set(PressureCurve::Flow, Some(Curve::new(&most)));
    }
    b.set_setting("rendering_mode", 1.0);
}

/// The dual mode nearest a Krita masking brush's composite op (by Krita's name for it), if there
/// is one. Each takes the main brush's coverage as the backdrop and the mask's as the source, as
/// the dual modes do; Add and Vivid Light aren't ones the studio lists, but they draw.
fn masking_mode(op: &str) -> Option<u32> {
    use procraft_engine::document::BlendMode as B;
    Some(match op {
        "normal" | "over" => B::Normal.id(),
        "multiply" => B::Multiply.id(),
        "darken" => B::Darken.id(),
        "burn" => B::ColorBurn.id(),
        "linear_burn" => B::LinearBurn.id(),
        "lighten" => B::Lighten.id(),
        "screen" => B::Screen.id(),
        "dodge" => B::ColorDodge.id(),
        "linear_dodge" => B::Add.id(),
        "overlay" => B::Overlay.id(),
        "hard_mix_photoshop" => B::HardMix.id(),
        // the softer one is the inverse subtract (Linear Burn's rule) with its two terms scaled up;
        // Krita's own hard mix burns under a half and dodges over it, as Vivid Light does
        "inverse_subtract" | "hard_mix_softer_photoshop" => B::LinearBurn.id(),
        "hard_mix" => B::VividLight.id(),
        "difference" => B::Difference.id(),
        "subtract" => B::Subtract.id(),
        "divide" => B::Divide.id(),
        "height_photoshop" => procraft_engine::brush::GRAIN_HEIGHT,
        "linear_height_photoshop" => procraft_engine::brush::GRAIN_LINEAR_HEIGHT,
        _ => return None,
    })
}

/// A PNG tip as a grey one: its opaque pixels paint, the light ones if `white`, else the dark.
fn png_tip(png: &[u8], white: bool) -> Option<procraft_engine::abr::AbrTip> {
    let (w, h, channels, buf) = decode_picture(png)?;
    let pixels: Vec<u8> = buf
        .chunks_exact(channels.max(1))
        .take(w * h)
        .map(|px| {
            let get = |k: usize| u32::from(px.get(k).copied().unwrap_or(0));
            let (grey, alpha) = match channels {
                1 => (get(0), 255),
                2 => (get(0), get(1)),
                3 => ((get(0) * 299 + get(1) * 587 + get(2) * 114) / 1000, 255),
                _ => ((get(0) * 299 + get(1) * 587 + get(2) * 114) / 1000, get(3)),
            };
            let ink = if white { grey.min(255) } else { 255 - grey.min(255) };
            (ink * alpha / 255) as u8
        })
        .collect();
    (pixels.len() == w * h).then(|| procraft_engine::abr::AbrTip {
        name: String::new(),
        spacing: None,
        width: w as u32,
        height: h as u32,
        pixels,
    })
}

pub(crate) fn brush_from(file: &BrushFile) -> Brush {
    // only the curves the file has (a control without one doesn't follow the pressure)
    let mut b = Brush { name: file.name.clone(), pressure_curves: Default::default(), ..Brush::round_pen() };
    let (image, source, hardness) = shape_for(&file.shape);
    b.shape.image = image;
    b.shape_file = shape_file_for(&file.shape, source.as_ref());
    b.shape.source = source;
    if let Some(h) = hardness {
        b.hardness = h;
    }
    for (key, value) in &file.settings {
        b.set_setting(key, *value);
    }
    // (a file from before a control was kept is read with the value such a brush had then, so
    // every control is set here, none left as our own pen has it)
    brushfile::set_sizes(&mut b, file.max_size, file.min_size);
    b.shape.rotation = file.shape_angle;
    for (points, curve) in [(&file.size_curve, &mut b.size_curve), (&file.opacity_curve, &mut b.opacity_curve)] {
        if let Some(points) = points {
            *curve = Curve::new(points);
        }
    }
    if let Some(points) = &file.pressure_curve {
        b.pressure_curve = Curve::new(points);
    }
    for (kind, points) in &file.pressure_curves {
        b.pressure_curves.set(*kind, Some(Curve::new(points)));
    }
    b.notches = file.notches.clone();
    b.sliders = file.sliders;
    b.pressures = file.pressures;
    // (a second's grain goes on stamp by stamp, by the grain's own tile, but from the file's
    // image at its own size, as the first's does)
    b.secondary = file.secondary.as_deref().map(|second| Box::new(brush_from(second)));
    let (image, source) = grain_for(&file.grain, file.thumbnail.as_deref());
    b.grain.image = image;
    b.grain_file = grain_file_for(&file.grain, source.as_ref());
    b.grain.source = source;
    for (texture, material) in [(&file.metallic, &mut b.metallic), (&file.roughness, &mut b.roughness)] {
        let (image, source) = material_for(texture);
        *material = MaterialSource { image, source };
    }
    // the stock images it names, to name again when it is written out
    let stock = |t: &Texture| match t {
        Texture::Stock { name, inverted } => Some(StockImage { name: name.clone(), inverted: *inverted }),
        _ => None,
    };
    b.stock = StockImages {
        shape: stock(&file.shape),
        grain: stock(&file.grain),
        metallic: stock(&file.metallic),
        roughness: stock(&file.roughness),
    };
    // its own preview, if it can be shown
    b.thumbnail = file.thumbnail.as_deref().filter(|t| own_thumbnail_pixels(t).is_some()).map(Into::into);
    // drawn by a plugin's brush engine, if one was
    b.engine = file.engine.as_ref().map(|(engine, data)| procraft_engine::brush::OutsideBrush {
        engine: engine.clone(),
        data: data.as_slice().into(),
    });
    // who made it, if the file says
    let png = |bytes: &Option<Vec<u8>>| bytes.as_deref().filter(|p| decode_png(p).is_some()).map(Into::into);
    let (picture, signature) = (png(&file.author_picture), png(&file.signature));
    let name = file.author.trim();
    if !name.is_empty() || picture.is_some() || signature.is_some() {
        b.author = Some(Author { name: name.chars().take(256).collect(), picture, signature });
    }
    b
}

/// A preview image (PNG) as premultiplied RGBA8, with its width and height; none if it can't be
/// read.
/// A brush's own preview's pixels (see [`thumbnail_pixels`]), none for the clear 1 × 1 stand-in a
/// set file holds where no stroke could be drawn for it as it was written (a plugin's set, written
/// with no GPU): shown as supplied, each such brush was blank in the library (Discord, 12-04).
pub(crate) fn own_thumbnail_pixels(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    thumbnail_pixels(bytes).filter(|(w, h, rgba)| !(*w == 1 && *h == 1 && rgba.get(3) == Some(&0)))
}

pub(crate) fn thumbnail_pixels(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let (w, h, channels, buf) = decode_picture(bytes)?;
    let mut rgba = Vec::with_capacity(w * h * 4);
    for px in buf.chunks_exact(channels.max(1)).take(w * h) {
        let get = |k: usize| px.get(k).copied().unwrap_or(0);
        let (rgb, alpha) = match channels {
            1 => ([get(0); 3], 255),
            2 => ([get(0); 3], get(1)),
            3 => ([get(0), get(1), get(2)], 255),
            _ => ([get(0), get(1), get(2)], get(3)),
        };
        let times = |v: u8| ((u16::from(v) * u16::from(alpha) + 127) / 255) as u8;
        rgba.extend([times(rgb[0]), times(rgb[1]), times(rgb[2]), alpha]);
    }
    (rgba.len() == w * h * 4).then_some((w as u32, h as u32, rgba))
}

/// An image's pixels at 8 bits a sample: width, height, samples a pixel and the samples. A brush
/// file's images are PNG or JPEG, whatever they are named.
pub(crate) fn decode_picture(bytes: &[u8]) -> Option<(usize, usize, usize, Vec<u8>)> {
    decode_png(bytes).or_else(|| decode_jpeg(bytes))
}

/// A picture QR codes are read in: a PNG or a JPEG (see [`decode_picture`]), or one as pictures
/// saved from the web or sent on often are (see [`decode_web_picture`]).
pub(crate) fn decode_shared_picture(bytes: &[u8]) -> Option<(usize, usize, usize, Vec<u8>)> {
    decode_picture(bytes).or_else(|| decode_web_picture(bytes))
}

/// A WebP, a GIF (its first frame) or a BMP: its pixels as [`decode_picture`] gives them, four
/// samples a pixel.
fn decode_web_picture(bytes: &[u8]) -> Option<(usize, usize, usize, Vec<u8>)> {
    let format = web_picture(bytes)?;
    let reader = || image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
    // a small file can claim a picture of gigabytes
    let (w, h) = reader().into_dimensions().ok()?;
    let (w, h) = (w as usize, h as usize);
    if w == 0 || h == 0 || w.checked_mul(h)?.checked_mul(4)? > MOST_PNG_BYTES {
        return None;
    }
    Some((w, h, 4, reader().decode().ok()?.into_rgba8().into_raw()))
}

/// Whether `bytes` are a WebP, a GIF or a BMP, by how they start: which.
fn web_picture(bytes: &[u8]) -> Option<image::ImageFormat> {
    if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some(image::ImageFormat::WebP)
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(image::ImageFormat::Gif)
    } else if bytes.starts_with(b"BM") && bytes.len() > 26 {
        Some(image::ImageFormat::Bmp)
    } else {
        None
    }
}

fn decode_jpeg(bytes: &[u8]) -> Option<(usize, usize, usize, Vec<u8>)> {
    let reader = || image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Jpeg);
    // a small file can claim a picture of gigabytes
    let (w, h) = reader().into_dimensions().ok()?;
    let (w, h) = (w as usize, h as usize);
    if w == 0 || h == 0 || w.checked_mul(h)?.checked_mul(3)? > MOST_PNG_BYTES {
        return None;
    }
    Some((w, h, 3, reader().decode().ok()?.into_rgb8().into_raw()))
}

/// A PNG's pixels, as [`decode_picture`] gives them.
fn decode_png(bytes: &[u8]) -> Option<(usize, usize, usize, Vec<u8>)> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    // a small file can claim a picture of gigabytes
    let mut buf = vec![0; reader.output_buffer_size().filter(|n| *n <= MOST_PNG_BYTES)?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    (w > 0 && h > 0).then_some((w, h, info.color_type.samples(), buf))
}

/// A picture's width and height and the most samples a pixel it decodes to (see
/// [`decode_picture`]), from its header: a grey PNG grey with alpha, another PNG or a JPEG in
/// colour with alpha (as any of them may be made). None if it's neither.
fn picture_size(bytes: &[u8]) -> Option<(usize, usize, usize)> {
    let word = |at: usize| bytes.get(at..at + 4).and_then(|b| b.try_into().ok()).map(u32::from_be_bytes);
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.get(12..16) == Some(b"IHDR") {
        let samples = if matches!(bytes.get(25), Some(0 | 4)) { 2 } else { 4 };
        return Some((word(16)? as usize, word(20)? as usize, samples));
    }
    let format = web_picture(bytes).unwrap_or(image::ImageFormat::Jpeg);
    let reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
    let (w, h) = reader.into_dimensions().ok()?;
    Some((w as usize, h as usize, 4))
}

/// About the memory a picture takes decoded, with `beside` bytes a pixel more made of it while it
/// is held (0 for one that isn't a picture).
fn decoded_bytes(bytes: &[u8], beside: usize) -> usize {
    picture_size(bytes).map_or(0, |(w, h, samples)| w.saturating_mul(h).saturating_mul(samples + beside))
}

/// About the most memory making a brush of `file` ([`brush_from`]) holds at once, by its pictures'
/// headers: the biggest of them decoded (they are decoded one at a time), its preview with its
/// colours beside it.
fn decoding_bytes(file: &BrushFile) -> usize {
    let texture = |t: &Texture| match t {
        Texture::Image { bytes, .. } => decoded_bytes(bytes, 0),
        _ => 0,
    };
    let preview = file.thumbnail.as_deref().map_or(0, |p| decoded_bytes(p, 4));
    let makers = [&file.author_picture, &file.signature].into_iter().flatten().map(|p| decoded_bytes(p, 0));
    [texture(&file.shape), texture(&file.grain), texture(&file.metallic), texture(&file.roughness), preview]
        .into_iter()
        .chain(makers)
        .chain(file.secondary.as_deref().map(decoding_bytes))
        .max()
        .unwrap_or(0)
}

/// About the most memory making a brush of Krita preset `k` ([`krita_brush`]) holds at once, by
/// its pictures' headers: its tip decoded, its grey kept beside it; its texture's picture decoded,
/// its mask beside it; and its masking brush's.
fn krita_decoding_bytes(k: &procraft_engine::krita::KritaBrush) -> usize {
    use procraft_engine::krita::{KritaPicture, KritaTip};
    let tip = match &k.tip {
        KritaTip::Round { .. } => 0,
        KritaTip::Image(t) => t.pixels.len(),
        KritaTip::Png(png) => decoded_bytes(png, 1),
    };
    let texture = k.texture.as_ref().map_or(0, |t| match &t.picture {
        KritaPicture::Encoded(picture) => decoded_bytes(picture, 1),
        KritaPicture::Grey(g) => g.pixels.len(),
    });
    let masking = k.masking.as_ref().map_or(0, |m| krita_decoding_bytes(&m.brush));
    tip.saturating_add(texture).saturating_add(masking)
}

/// The shape for a file's: its image, or our nearest, or the round tip at a hardness.
pub(crate) fn shape_for(t: &Texture) -> (Option<u32>, Option<Source>, Option<f32>) {
    match t {
        Texture::None => (None, None, None),
        Texture::Image { bytes, inverted } => match gray_texture(bytes, *inverted) {
            Some(s) => (None, Some(s), None),
            None => {
                log::warn!("a brush file's shape can't be read: drawing with a stand-in");
                (Some(shape::GRAINY_DISC), None, None)
            }
        },
        Texture::Stock { name, inverted } => stock_shape_for(&shape_stand_in(name, *inverted)),
        Texture::Drawn(s) => stock_shape_for(s),
    }
}

fn stock_shape_for(s: &StandIn) -> (Option<u32>, Option<Source>, Option<f32>) {
    if let Some(source) = stock_images::source(s.key, s.inverted) {
        let hardness = if let Pick::Round(h) = s.pick { Some(h) } else { None };
        (None, Some(source), hardness)
    } else {
        drawn_shape(s)
    }
}

/// Our stand-in for the stock shape a brush file names `name`, chosen by what its name says: a tip
/// printed in dots (where it was measured) as ours dotted on the same lattice.
pub(crate) fn shape_stand_in(name: &str, inverted: bool) -> StandIn {
    let key = textures::stock_key(name);
    let measured = textures::stock_shape_rows_of(key, inverted).is_some()
        && textures::stock_shape_cols_of(key, inverted).is_some()
        && textures::stock_shape_tones_of(key, inverted).is_some();
    let pick = match halftone_lattice(name) {
        Some(lattice) if measured => Pick::Halftone(lattice),
        _ => stock_stand_in(name),
    };
    StandIn { pick, key, inverted }
}

/// The lattice a stock tip printed in dots has its dots on, as [`textures::halftone_shape`] takes it
/// (each set of rows as its cycles across and down the image), as measured; none for any other.
fn halftone_lattice(name: &str) -> Option<[(f32, f32); 2]> {
    let n = name.to_lowercase();
    // its dots about 47 to the side, on rows turned 17 degrees and their crossing ones 109
    n.contains("phoenix_secondary_shape").then_some([(-45.30, -13.85), (14.75, -42.60)])
}

/// Our stand-in for the stock shape `name`: our nearest shape, or the round tip at a hardness, or
/// a small soft dot, or (blank) the whole square.
fn stock_stand_in(name: &str) -> Pick {
    let n = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| names(&n, w));
    // the round tip's words as whole words of the name ("shard" is no hard tip, nor "penguin" a pen;
    // a pen's glow is soft)
    let words: Vec<&str> = n.split(|c: char| !c.is_alphanumeric()).collect();
    let says = |these: &[&str]| these.iter().any(|w| words.contains(w));
    if has(&["blank"]) {
        Pick::Blank
    } else if has(&["dots"]) {
        // dots scattered over the stamp, whatever outline they fill
        Pick::Ours(Some(stock_shape(&n)))
    } else if has(&["oval"]) {
        // a flat oval, not the round tip (as wide as its tones say, where they were measured)
        Pick::Ours(Some(shape::SLIM_OVAL))
    } else if says(&["point"]) {
        // a small soft dot in the middle of the square, not a square of grain
        Pick::Point
    } else if has(&["medium-hard", "medium hard", "mediumhard"]) {
        Pick::Round(0.75)
    } else if says(&["hard", "pen", "solid", "round"]) && !has(&["soft", "ink", "rect", "glow"]) {
        Pick::Round(0.95)
    } else if has(&["medium"]) {
        Pick::Round(0.5)
    } else if has(&["ultra-soft", "ultra soft", "ultrasoft"]) {
        Pick::Ours(Some(shape::ULTRA_SOFT_ROUND))
    } else if has(&["soft", "air", "blur", "glow"]) {
        Pick::Ours(Some(shape::SOFT_ROUND))
    } else {
        Pick::Ours(Some(stock_shape(&n)))
    }
}

/// Whether the name `n` (lower case) says `word`: a word as the start of one of the name's words, or
/// (five letters or more) as the end of one, so that "blotch" says blot and "wildgrass" grass but
/// "fairy" doesn't say air nor "minke" ink; a phrase anywhere in it.
fn names(n: &str, word: &str) -> bool {
    if !word.chars().all(|c| c.is_ascii_alphabetic()) {
        return n.contains(word);
    }
    n.split(|c: char| !c.is_alphanumeric()).any(|t| t.starts_with(word) || (word.len() >= 5 && t.ends_with(word)))
}

/// Our shape nearest a stock shape's name.
fn stock_shape(n: &str) -> u32 {
    // a tip named for a brush of its own ("Name_Shape", "Name_Secondary_Shape": a bird, a plant, a
    // place) says nothing of what it is: the grainy square, taking its measured outline
    let base = n.rsplit('/').next().unwrap_or(n);
    let stem = base.rsplit_once('.').map_or(base, |(s, _)| s);
    if stem.ends_with("_shape") && stem.chars().all(|c| c.is_ascii_lowercase() || c == '_') {
        return shape::STOCK_GRAINY_SQUARE;
    }
    let table: &[(&[&str], u32)] = &[
        // drawn things of their own
        (&["scribble"], shape::SCRIBBLE),
        // pictures drawn to as they are: splashes of water, a fine line across, hairs
        (&["water-flicks"], shape::FLICKS),
        (&["preset-spike"], shape::SPINDLE),
        (&["artery-stubble"], shape::STUBBLE),
        (&["lightning", "bolt"], shape::BOLT),
        // a daisy's long narrow petals; any other flower's rounder ones
        (&["artery-flower"], shape::DAISY),
        (&["flower", "petal", "blossom"], shape::FLOWER),
        (&["diamond", "crystal"], shape::DIAMOND),
        (&["reticle"], shape::RING),
        (&["spike"], shape::STOCK_LINE),
        (&["tendril", "tentacle"], shape::STOCK_HOOK),
        (&["pebble", "rocks", "limestone"], shape::STONE),
        (&["square-dots", "square dots", "squaredots"], shape::STOCK_SQUARE_DOTS),
        (&["dots"], shape::STOCK_DOTS),
        (&["brick"], shape::BLOCK),
        (&["spray", "mist", "aero", "speckle"], shape::SPRAY),
        // a blob with paint running down from it
        (&["drip"], shape::DRIP),
        (&["splat", "flick", "spatter"], shape::SPLATTER),
        (&["bristle", "fan", "hair", "fur"], shape::BRISTLES),
        // a flat brush's whole stroke, its bristles' streaks in it
        (&["flat-brush", "flat brush", "flatbrush"], shape::STOCK_FLAT_STROKE),
        (&["flat", "chisel", "square brush"], shape::FLAT),
        (&["dry", "streak", "scrape"], shape::DRY),
        (&["chalk", "pastel", "crayon", "charcoal", "conte", "graphite", "pencil"], shape::STOCK_PASTEL),
        (&["stamp", "dash", "impress"], shape::STOCK_DAB),
        (&["dab", "paint", "acrylic", "oil", "gouache", "chunk", "rough"], shape::STOCK_CHUNK),
        // a dried drop, its edge darker; a thick smear; a dab full of holes
        (&["bleed"], shape::STOCK_BLEED),
        (&["mess"], shape::STOCK_MESS),
        (&["sponge"], shape::SPONGE),
        (&["blot", "blob", "water", "wash", "stain", "ink"], shape::STOCK_BLOT),
        (&["leaf", "foliage", "tree"], shape::LEAF),
        (&["grass", "reed"], shape::GRASS),
        (&["cloud", "fog", "smoke"], shape::CLOUD),
        // one curved calligraphic stroke
        (&["wind", "hook"], shape::STOCK_HOOK),
        (&["wisp"], shape::WISP),
        (&["star", "sparkle", "glint", "flare", "twinkle"], shape::SPARKLE),
        (&["ring", "bokeh", "circle", "bubble"], shape::RING),
        (&["square", "pixel", "block", "box", "rect"], shape::SQUARE),
        (&["hatch", "line", "stripe"], shape::HATCH),
        (&["noise", "grain", "grit", "sand", "texture"], shape::STOCK_GRAINY_DISC),
    ];
    // one we have no word for: grain filling the square, taking its outline from how its ink lies
    table.iter().find(|(words, _)| words.iter().any(|w| names(n, w))).map_or(shape::STOCK_GRAINY_SQUARE, |(_, s)| *s)
}

/// What a brush's own preview (PNG) says of a stock grain we don't have.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PreviewLook {
    /// The stroke drawn faintly: its pixels on average under [`FAINT_PREVIEW`] of the way to
    /// full, as a stroke worn through by a dark grain is.
    Faint,
    /// The stroke's middle even, its pixels on average within [`EVEN_PREVIEW`] of its fullest
    /// (the preview not wholly opaque): the grain about white.
    Even,
    Plain,
}

fn preview_look(png: &[u8]) -> Option<PreviewLook> {
    let (w, h, rgba) = thumbnail_pixels(png)?;
    let (w, h) = (w as usize, h as usize);
    let (pixels, _) = rgba.as_chunks::<4>();
    let alpha: Vec<f32> = pixels.iter().map(|&[_, _, _, a]| f32::from(a) / 255.0).collect();
    let inked: Vec<f32> = alpha.iter().copied().filter(|&a| a > 13.0 / 255.0).collect();
    if inked.len() < 100 {
        return None;
    }
    let mean = inked.iter().sum::<f32>() / inked.len() as f32;
    if mean < FAINT_PREVIEW {
        return Some(PreviewLook::Faint);
    }
    if mean >= OPAQUE_PREVIEW {
        return Some(PreviewLook::Plain);
    }
    // the stroke's middle: pixels with ink at every pixel up to 3 steps away
    let inked_at = |x: isize, y: isize| {
        x >= 0
            && y >= 0
            && (x as usize) < w
            && (y as usize) < h
            && alpha.get(y as usize * w + x as usize).is_some_and(|&a| a > 0.05)
    };
    let mut middle = Vec::new();
    for y in 0..h as isize {
        for x in 0..w as isize {
            let all = (-3..=3isize).all(|dy| {
                let reach = 3 - dy.abs();
                (-reach..=reach).all(|dx| inked_at(x + dx, y + dy))
            });
            if all && let Some(&a) = alpha.get(y as usize * w + x as usize) {
                middle.push(a);
            }
        }
    }
    if middle.len() < 200 {
        return Some(PreviewLook::Plain);
    }
    middle.sort_by(f32::total_cmp);
    let fullest = middle.get(middle.len() * 95 / 100).copied().unwrap_or(1.0).max(1e-3);
    let even = middle.iter().sum::<f32>() / middle.len() as f32 / fullest >= EVEN_PREVIEW;
    Some(if even { PreviewLook::Even } else { PreviewLook::Plain })
}

/// The share of full under which a preview's stroke is faint (see [`preview_look`]): measured,
/// a brush on a dark speckled grain draws its preview at 0.26 on average, those on lighter grains
/// at 0.40 and up (soft brushes with no grain at all at 0.65).
const FAINT_PREVIEW: f32 = 0.35;

/// How even a preview's middle is, its mean over its 95th percentile, at and above which the
/// grain is taken as about white: the stock brushes' previews this even are mostly on grains of
/// 0.84-0.91 (ink and cloud textures), those less even on 0.06-0.84.
const EVEN_PREVIEW: f32 = 0.95;

/// The share of full at and above which a preview is wholly opaque (drawn as a flat stamp), which
/// says nothing of its grain.
const OPAQUE_PREVIEW: f32 = 0.99;

/// The grain for a file's: its image, or our nearest. A file with no grain to show (none named or
/// carried, or a picture that can't be read) has the blank grain, white all over, as it does when
/// it names it: its grain blend mode still combines it with the shape (a white grain dodged paints
/// in full), so it is never left out. A stock grain whose name says nothing we know stands in as a
/// dark speckle if the brush's own preview (`preview`, a PNG) draws faintly, as the blank grain if
/// its middle draws evenly, else as a light mottle, as most stock grains are.
pub(crate) fn grain_for(t: &Texture, preview: Option<&[u8]>) -> (Option<u32>, Option<Source>) {
    match t {
        Texture::None => blank_grain(false),
        Texture::Image { bytes, inverted } => match gray_texture(bytes, *inverted) {
            Some(s) => (None, Some(s)),
            None => {
                log::warn!("a brush file's grain can't be read: drawing with a blank one");
                blank_grain(*inverted)
            }
        },
        Texture::Stock { name, inverted } => {
            let s = grain_stand_in(name, *inverted, preview);
            let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
            if !name.to_ascii_lowercase().contains("blank")
                && let Some(source) = stock_images::source(s.key, s.inverted)
            {
                return (None, Some(source));
            }
            drawn_grain(&s)
        }
        Texture::Drawn(s) => {
            if s.pick != Pick::Blank
                && let Some(source) = stock_images::source(s.key, s.inverted)
            {
                (None, Some(source))
            } else {
                drawn_grain(s)
            }
        }
    }
}

/// Our stand-in for the stock grain a brush file names `name`, chosen by what its name says (the
/// blank grain for a blank one); one whose name says nothing we know by the brush's own preview
/// (`preview`, a PNG): a dark speckle if it draws faintly, the blank grain if its middle draws
/// evenly, else a light mottle.
pub(crate) fn grain_stand_in(name: &str, inverted: bool, preview: Option<&[u8]>) -> StandIn {
    let n = name.to_lowercase();
    let unknown = || match preview.and_then(preview_look) {
        Some(PreviewLook::Faint) => Pick::Ours(Some(grain::SPECKLED)),
        // about white
        Some(PreviewLook::Even) => Pick::Blank,
        _ => Pick::Ours(Some(grain::MOTTLED)),
    };
    let pick =
        if n.contains("blank") { Pick::Blank } else { named_grain(&n).map_or_else(unknown, |g| Pick::Ours(Some(g))) };
    StandIn { pick, key: textures::stock_key(name), inverted }
}

/// The source a file's metalness or roughness is painted through: its image, or our nearest grain
/// to a stock image it names, or none (the amount all over) for one it can't show or names in
/// words we don't know.
pub(crate) fn material_for(t: &Texture) -> (Option<u32>, Option<Source>) {
    if let Some(source) = stock_images::material(t) {
        return (None, Some(source));
    }
    match t {
        Texture::None => (None, None),
        Texture::Image { bytes, inverted } => (None, gray_texture(bytes, *inverted)),
        Texture::Stock { name, .. } => (material_stand_in(name), None),
        Texture::Drawn(s) => (if let Pick::Ours(image) = s.pick { image } else { None }, None),
    }
}

/// Our grain standing in for the stock image a brush file paints its metalness or roughness
/// through, if its name says what it is (none for a blank one).
pub(crate) fn material_stand_in(name: &str) -> Option<u32> {
    let n = name.to_lowercase();
    if n.contains("blank") { None } else { named_grain(&n) }
}

/// Our grain nearest to a stock image named `n` (lower case), if its name says what it is.
fn named_grain(n: &str) -> Option<u32> {
    let table: &[(&[&str], u32)] = &[
        // patterns named for the brushes that draw them (one of them has "stone" in its name):
        // ours drawn to the same proportions
        (&["homestead_grain"], grain::GRAPH_PAPER),
        (&["ironstone_grain"], grain::DOT_GRID),
        (&["snow_daisy_grain"], grain::DOTTED_STAR),
        (&["brush-preset-diagonal"], grain::DIAGONAL_STRIPES),
        (&["tessellated"], grain::LABYRINTH),
        (&["brush-preset-grid"], grain::FINE_GRID),
        (&["dof-dots-light"], grain::SOFT_DOTS),
        (&["recycled"], grain::RECYCLED),
        (&["brush-preset-cubes"], grain::CUBES),
        (&["brush-preset-floral"], grain::SCROLLS),
        (&["leopard"], grain::SPOTS),
        // a round tip read as a grain: a disc a tile
        (&["brush-preset-hard"], grain::DISC),
        // a canvas painted over with oil, its weave hidden: smooth streaks and blotches, stood in
        // as the noise of the stock image's own octaves
        (&["oil-canvas"], grain::WASH),
        // a canvas painted on: rough, its weave showing through patches of paint
        (&["canvas"], grain::ROUGH_CANVAS),
        (&["weave", "burlap", "cloth", "fabric"], grain::WEAVE),
        (&["linen"], grain::LINEN),
        (&["denim", "twill"], grain::TWILL),
        (&["wood"], grain::WOOD),
        // a wall's rough, pitted face (no joints between bricks, which would cut a stroke into
        // pieces along them)
        (&["concrete", "stone", "rock", "wall", "asphalt", "brick"], grain::CONCRETE),
        (&["halftone", "dot"], grain::HALFTONE),
        (&["hatch"], grain::HATCHING),
        (&["crumple", "crease", "fold"], grain::CRUMPLED),
        (&["stipple"], grain::STIPPLE),
        // water lit from above: light refracted into a web of bright lines on the dark
        (&["refract", "caustic"], grain::CAUSTICS),
        // a sea's face: long bright ripples running across, as our wood's rings do (not its foam)
        (&["artery-ocean", "ripple"], grain::WOOD),
        (&["wash", "water", "wet"], grain::WASH),
        // ink dried in patches, most of it bare
        (&["dry"], grain::DRY_PATCHES),
        // light, flecked with fine spray
        (&["spray"], grain::SPRAYED),
        (&["marble"], grain::MARBLE),
        (&["cell", "organic"], grain::CELLS),
        (&["scale"], grain::SCALES),
        (&["hex", "honeycomb"], grain::HEXAGONS),
        (&["leather", "skin"], grain::LEATHER),
        // bark chips heaped every way, of every size (not a trunk's furrows): stood in as the
        // noise of the stock image's own octaves
        (&["brush-preset-bark"], grain::WASH),
        (&["bark"], grain::BARK),
        (&["rust"], grain::RUST),
        (&["scratch"], grain::SCRATCHES),
        // a sheet of paper: a worn, light one, or crumpled
        (&["dirty-paper", "dirty paper", "worn-paper", "worn paper"], grain::WORN),
        // cardboard as it is pressed in (turned over, its ridges dark): as fine and as dark as
        // the sheet
        (&["paper", "cardboard"], grain::SHEET),
        (&["grunge", "dirt", "dust", "dirty"], grain::GRUNGE),
        (&["fibre", "fiber", "hair", "straw"], grain::FIBRE),
        (&["sand", "grit"], grain::SAND),
        (&["noise", "static"], grain::FINE_NOISE),
        (&["charcoal", "willow", "chalk", "pastel", "rough", "coarse", "corse"], grain::CHARCOAL),
    ];
    table.iter().find(|(words, _)| words.iter().any(|w| n.contains(w))).map(|(_, g)| *g)
}

/// An image (PNG) as a shape or grain: grey (its alpha taken in), [`TEXTURE_SIZE`] square, white
/// for paint; none if it can't be read.
fn gray_texture(bytes: &[u8], inverted: bool) -> Option<Source> {
    let (w, h, channels, buf) = decode_picture(bytes)?;
    Source::new(gray_square((w, h, channels), &buf, inverted, TEXTURE_SIZE))
}

/// What the image of a brush file's grain gives it beyond `source`: its width, and the image at up
/// to [`FULL_GRAIN_MOST`] a side if it has more than `source` holds.
fn grain_file_for(t: &Texture, source: Option<&Source>) -> Option<GrainFile> {
    let source = source?;
    if let Some(width) = stock_images::width_of(source) {
        return Some(GrainFile { source: source.id, width, full: None });
    }
    let Texture::Image { bytes, inverted } = t else { return None };
    let (w, h, channels, buf) = decode_picture(bytes)?;
    Some(GrainFile { source: source.id, width: w as u32, full: full_image((w, h, channels), &buf, *inverted) })
}

/// What the image of a brush file's shape gives it beyond `source`, if it has more than that holds.
fn shape_file_for(t: &Texture, source: Option<&Source>) -> Option<ShapeFile> {
    let (Texture::Image { bytes, inverted }, Some(source)) = (t, source) else { return None };
    let (w, h, channels, buf) = decode_picture(bytes)?;
    Some(ShapeFile { source: source.id, full: full_image((w, h, channels), &buf, *inverted)? })
}

/// The side of the square an image `longest` pixels across is kept in: as much of it as is kept of
/// any, and never less than a `Source` holds.
pub(crate) fn image_side(longest: usize) -> usize {
    longest.next_power_of_two().clamp(TEXTURE_SIZE, FULL_GRAIN_MOST)
}

/// A decoded image (as [`gray_square`] takes it) at up to [`FULL_GRAIN_MOST`] a side, if it has more
/// than a `Source` holds.
fn full_image(size: (usize, usize, usize), buf: &[u8], inverted: bool) -> Option<FullGrain> {
    let longest = size.0.max(size.1);
    (longest > TEXTURE_SIZE)
        .then(|| image_side(longest))
        .and_then(|side| FullGrain::new(side as u32, gray_square(size, buf, inverted, side)))
}

/// A decoded image (`buf`, `w` x `h`, of `channels`) as grey, `n` square, white for paint.
pub(crate) fn gray_square((w, h, channels): (usize, usize, usize), buf: &[u8], inverted: bool, n: usize) -> Vec<u8> {
    let value = |x: usize, y: usize| -> f32 {
        let at = (y * w + x) * channels;
        let px = buf.get(at..at + channels).unwrap_or(&[]);
        let get = |k: usize| f32::from(px.get(k).copied().unwrap_or(0));
        let (lum, alpha) = match channels {
            1 => (get(0), 255.0),
            2 => (get(0), get(1)),
            3 => (0.299 * get(0) + 0.587 * get(1) + 0.114 * get(2), 255.0),
            _ => (0.299 * get(0) + 0.587 * get(1) + 0.114 * get(2), get(3)),
        };
        lum * alpha / 255.0
    };
    // a smaller image is blown up smoothly, between its pixels' centres
    let between = |fx: f32, fy: f32| -> f32 {
        let (fx, fy) = (fx.clamp(0.0, (w - 1) as f32), fy.clamp(0.0, (h - 1) as f32));
        let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
        let (u, v) = (fx - x0 as f32, fy - y0 as f32);
        let top = value(x0, y0) * (1.0 - u) + value(x1, y0) * u;
        let bottom = value(x0, y1) * (1.0 - u) + value(x1, y1) * u;
        top * (1.0 - v) + bottom * v
    };
    let mut pixels = Vec::with_capacity(n * n);
    for ty in 0..n {
        let (y0, y1) = (ty * h / n, ((ty + 1) * h / n).max(ty * h / n + 1).min(h));
        for tx in 0..n {
            let v = if w < n || h < n {
                let at = |t: usize, size: usize| (t as f32 + 0.5) * size as f32 / n as f32 - 0.5;
                between(at(tx, w), at(ty, h))
            } else {
                // each texture pixel the average of the image's pixels it covers
                let (x0, x1) = (tx * w / n, ((tx + 1) * w / n).max(tx * w / n + 1).min(w));
                let mut sum = 0.0;
                for y in y0..y1 {
                    for x in x0..x1 {
                        sum += value(x, y);
                    }
                }
                sum / ((y1 - y0) * (x1 - x0)).max(1) as f32
            };
            let v = if inverted { 255.0 - v } else { v };
            pixels.push(v.round().clamp(0.0, 255.0) as u8);
        }
    }
    pixels
}

/// The brush's shape as an image: its own, one of ours, or its round tip drawn.
fn shape_pixels(b: &Brush) -> Vec<u8> {
    if let Some(s) = &b.shape.source {
        return s.pixels.to_vec();
    }
    if let Some(img) = b.shape.image.and_then(textures::shape_image) {
        return img.pixels;
    }
    // the round tip as a stock tip is drawn, across the share of the image that the sizes in files
    // go by (the file keeps the stamp's square, of which our round tip covers that share), its
    // edge as soft as the brush's hardness says
    let n = TEXTURE_SIZE;
    let soft = (1.0 - b.hardness.clamp(0.0, 1.0)).max(0.02);
    let across = brushfile::ROUND_TIP_SHARE;
    (0..n * n)
        .map(|i| {
            let (x, y) = ((i % n) as f32 + 0.5, (i / n) as f32 + 0.5);
            let r = ((x / n as f32 - 0.5).powi(2) + (y / n as f32 - 0.5).powi(2)).sqrt() * 2.0 / across;
            let v = ((1.0 - r) / soft).clamp(0.0, 1.0);
            (v * v * (3.0 - 2.0 * v) * 255.0).round() as u8
        })
        .collect()
}

/// The brush's grain as an image, if it has one.
pub(crate) fn grain_pixels(b: &Brush) -> Option<Vec<u8>> {
    if let Some(s) = &b.grain.source {
        return Some(s.pixels.to_vec());
    }
    b.grain.image.and_then(textures::grain_image).map(|g| g.pixels)
}

/// The most scale a brush file's grain has: its slider's end, the tile 16 times the picture's width
/// (over root two, fixed to the canvas).
const MOST_FILE_GRAIN_SCALE: f32 = 16.0;

/// The side a grain picture of ours ([`TEXTURE_SIZE`] a side) is written at for `brush`: doubled
/// (up to [`FULL_GRAIN_MOST`]) while a grain fixed to the canvas tiles so widely that the most
/// scale a file has couldn't keep its tile at the picture's width (a stock grain's stand-in tiles
/// as widely as the stock picture it stands in for: Quicksilver's 4039 px tile came back 2896 px).
fn written_grain_side(brush: &Brush) -> u32 {
    let mut side = TEXTURE_SIZE;
    if brush.grain.mode == procraft_engine::brush::GrainMode::Texturized && brush.grain_file_now().is_some() {
        let tile = brush.grain_tile();
        while side < FULL_GRAIN_MOST && tile * std::f32::consts::SQRT_2 / side as f32 > MOST_FILE_GRAIN_SCALE {
            side *= 2;
        }
    }
    side as u32
}

/// A grain picture of ours, `pixels` ([`TEXTURE_SIZE`] a side, tiling), as a file is to have it
/// for `brush` (see [`written_grain_side`]): drawn bigger, read between its pixels as a tiled grain
/// is. Its side and pixels.
fn written_grain(brush: &Brush, pixels: Vec<u8>) -> (u32, Vec<u8>) {
    let n = TEXTURE_SIZE;
    let side = written_grain_side(brush) as usize;
    if side <= n || pixels.len() != n * n {
        return (n as u32, pixels);
    }
    let k = (side / n) as f32;
    let at = |x: isize, y: isize| {
        let (x, y) = (x.rem_euclid(n as isize) as usize, y.rem_euclid(n as isize) as usize);
        f32::from(pixels.get(y * n + x).copied().unwrap_or(0))
    };
    let bigger = (0..side * side)
        .map(|i| {
            let (x, y) = (((i % side) as f32 + 0.5) / k - 0.5, ((i / side) as f32 + 0.5) / k - 0.5);
            let (x0, y0) = (x.floor(), y.floor());
            let (tx, ty) = (x - x0, y - y0);
            let (x0, y0) = (x0 as isize, y0 as isize);
            let top = at(x0, y0) * (1.0 - tx) + at(x0 + 1, y0) * tx;
            let bottom = at(x0, y0 + 1) * (1.0 - tx) + at(x0 + 1, y0 + 1) * tx;
            (top * (1.0 - ty) + bottom * ty).round().clamp(0.0, 255.0) as u8
        })
        .collect();
    (side as u32, bigger)
}

/// A metalness or roughness source as an image, if it has one.
pub(crate) fn material_pixels(m: &MaterialSource) -> Option<Vec<u8>> {
    if let Some(s) = &m.source {
        return Some(s.pixels.to_vec());
    }
    m.image.and_then(textures::grain_image).map(|g| g.pixels)
}

/// A square grey PNG of `pixels`.
fn gray_png(pixels: &[u8]) -> Vec<u8> {
    let n = TEXTURE_SIZE as u32;
    sized_gray_png(n, n, pixels)
}

/// A grey PNG of `pixels`, `width` x `height`.
pub(crate) fn sized_gray_png(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    if let Ok(mut writer) = encoder.write_header() {
        let _ = writer.write_image_data(pixels);
        let _ = writer.finish();
    }
    out
}

#[cfg(test)]
#[path = "light_press_tests.rs"]
mod light_press_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use procraft_engine::brush::GrainMode;

    #[test]
    fn a_stock_tip_of_one_curved_stroke_stands_in_as_our_hook() {
        // swept along a stroke it paints a broad band, as such a tip does; a wisp stays a wisp
        assert_eq!(stock_shape("wind.png"), shape::STOCK_HOOK);
        assert_eq!(stock_shape("soft wisp.png"), shape::WISP);
        assert_eq!(textures::shapes()[shape::STOCK_HOOK as usize].name, "Hook");
    }

    #[test]
    fn stock_pattern_grains_take_ours_drawn_to_their_proportions() {
        assert_eq!(named_grain("library/homestead_grain.png"), Some(grain::GRAPH_PAPER));
        assert_eq!(named_grain("brush-preset-grid.png"), Some(grain::FINE_GRID));
        assert_eq!(named_grain("dof-dots-light.png"), Some(grain::SOFT_DOTS));
        assert_eq!(named_grain("library/ironstone_grain.png"), Some(grain::DOT_GRID));
        assert_eq!(named_grain("library/snow_daisy_grain.png"), Some(grain::DOTTED_STAR));
        assert_eq!(named_grain("brush-preset-diagonal.png"), Some(grain::DIAGONAL_STRIPES));
        assert_eq!(named_grain("tessellated.png"), Some(grain::LABYRINTH));
        assert_eq!(named_grain("stone_wall.png"), Some(grain::CONCRETE));
        assert_eq!(named_grain("brush-preset-cubes.png"), Some(grain::CUBES));
        assert_eq!(named_grain("leopard-print.png"), Some(grain::SPOTS));
        assert_eq!(named_grain("brush-preset-hard.png"), Some(grain::DISC));
        assert_eq!(named_grain("brush-preset-floral.png"), Some(grain::SCROLLS));
    }

    #[test]
    fn stock_water_grains_stand_in_as_water_not_a_speckle() {
        // light refracted through water (the stock Water brush's grain, and the water brushes
        // people make from it): our caustics, a web of bright lines on the dark. Its name said
        // nothing we knew, so it stood in as the dark speckle a faint preview takes
        let stand_in = |name| drawn_grain(&grain_stand_in(name, false, None));
        let (image, source) = stand_in("Brush-Artery-Refract.png");
        assert_eq!(image, Some(grain::CAUSTICS));
        assert!(source.is_some());
        assert_eq!(named_grain("pool-caustics.png"), Some(grain::CAUSTICS));
        // the sea's ripples running across (the stock Oceans brush's): our wood's rings, not a speckle
        assert_eq!(stand_in("Brush-Artery-Ocean.jpg").0, Some(grain::WOOD));
        assert_eq!(named_grain("ripples.png"), Some(grain::WOOD));
        // its foam is no ripple: it goes by its preview as before
        assert_ne!(named_grain("ocean-foam.jpg"), Some(grain::WOOD));
        // the stock library's own brushes drawn with it stand in the same
        let picks = |name: &str| -> Vec<Pick> {
            let key = textures::stock_key(name);
            crate::stock_brushes::SETS
                .iter()
                .flat_map(|set| set.brushes.iter())
                .flat_map(|b| std::iter::once(b).chain(b.second))
                .filter_map(|b| b.grain.filter(|g| g.key == key).map(|g| g.pick))
                .collect()
        };
        assert_eq!(picks("Brush-Artery-Refract.png"), [Pick::Ours(Some(grain::CAUSTICS))]);
        assert_eq!(picks("Brush-Artery-Ocean.jpg"), [Pick::Ours(Some(grain::WOOD))]);
    }

    #[test]
    fn an_oil_painted_canvas_stands_in_as_its_own_noise_not_a_weave() {
        // painted over, its weave doesn't show: its own octaves of noise, measured, not our canvas
        let stand_in = |name| drawn_grain(&grain_stand_in(name, false, None));
        let (image, source) = stand_in("Oil-Canvas.jpg");
        assert_eq!(image, Some(grain::WASH));
        assert!(textures::stock_grain_octaves("Oil-Canvas.jpg").is_some() && source.is_some());
        // one whose weave shows keeps it
        assert_eq!(stand_in("Raw-Canvas.jpg").0, Some(grain::ROUGH_CANVAS));
        // a daisy's long narrow petals, not our rounder flower's
        assert_eq!(drawn_shape(&shape_stand_in("Brush-Artery-Flower.jpg", false)).0, Some(shape::DAISY));
    }

    #[test]
    fn a_stock_tip_only_older_brushes_name_stands_in_as_faint_as_it_is() {
        // no brush the other app comes with names this tip (older brushes and people's own still
        // do): unmeasured, it stood in as our bright chunk, so a dual brush's second drawn with it
        // built up solid and passed its first through uncut
        let tip = Texture::Stock { name: "Gouache-Drop-3.jpg".to_owned(), inverted: false };
        let (_, source, _) = shape_for(&tip);
        let pixels = source.expect("retoned to its measured tones").pixels;
        let mean = pixels.iter().map(|&v| f32::from(v)).sum::<f32>() / pixels.len() as f32 / 255.0;
        assert!(mean < 0.1, "{mean}");
        // and a dual brush's second's own tip and grain are measured as its first's are
        assert!(textures::stock_shape_tones("nightjar_secondary_shape.png", false).is_some());
        assert!(textures::stock_grain_tones("lumita_secondary_grain.png").is_some());
    }

    #[test]
    fn stock_flicks_a_spike_and_stubble_stand_in_as_drawn_to_them() {
        // splashes, one fine line, short hairs: our drawings of them, taking the pictures' tones
        // but not the marks put on a shape of ours standing in for one we know less of
        for (name, want) in [
            ("Brush-Artery-Water-Flicks.jpg", shape::FLICKS),
            ("Brush-Preset-Spike.png", shape::SPINDLE),
            ("Brush-Artery-Stubble.jpg", shape::STUBBLE),
        ] {
            let (image, source, _) = drawn_shape(&shape_stand_in(name, false));
            assert_eq!(image, Some(want), "{name}");
            assert!(textures::drawn_to_stock(want) && source.is_some(), "{name}");
        }
        // (any other of ours still takes the marks)
        assert!(!textures::drawn_to_stock(shape::SPLATTER) && !textures::drawn_to_stock(shape::STOCK_LINE));
        // the splashes are about a twentieth of the tile, as the picture's
        let flicks = textures::shapes().into_iter().nth(shape::FLICKS as usize).expect("drawn").pixels;
        let cover = flicks.iter().filter(|&&v| v > 127).count() as f32 / flicks.len() as f32;
        assert!((0.04..0.07).contains(&cover), "{cover}");
    }

    #[test]
    fn a_pens_glow_stands_in_as_a_glow_not_a_hard_tip() {
        // a glow round a pen's fine line, a fifteenth of it lit: taken for a hard pen tip, its
        // stroke came out solid all across
        let tip = Texture::Stock { name: "Brush-Artery-Pen-Glow.jpg".to_owned(), inverted: false };
        let (_, source, hardness) = shape_for(&tip);
        assert_eq!(hardness, None);
        let pixels = source.expect("retoned to its measured tones").pixels;
        let mean = pixels.iter().map(|&v| f32::from(v)).sum::<f32>() / pixels.len() as f32 / 255.0;
        assert!(mean < 0.15, "{mean}");
    }

    #[test]
    fn a_stock_tip_stands_in_as_wide_as_it_inks() {
        // a dab inked across 85% of its square and down 70% (ours, a chunk, had 68% and 66%): its
        // stroke came out a fifth too narrow
        let tip = Texture::Stock { name: "Acrylic-Dab-3.jpg".to_owned(), inverted: false };
        let (_, source, _) = shape_for(&tip);
        let pixels = source.expect("retoned").pixels;
        let n = TEXTURE_SIZE;
        let span = |across: bool| {
            let inked =
                |i: usize| (0..n).filter(|&j| pixels[if across { j * n + i } else { i * n + j }] > 13).count() > n / 50;
            let first = (0..n).find(|&i| inked(i)).unwrap_or(0);
            let last = (0..n).rev().find(|&i| inked(i)).unwrap_or(0);
            (last - first) as f32 / n as f32
        };
        assert!(span(true) > 0.74, "{}", span(true));
        assert!((0.62..0.76).contains(&span(false)), "{}", span(false));
    }

    #[test]
    fn a_stock_tip_printed_in_dots_stands_in_as_dots_on_its_lattice() {
        let tip = Texture::Stock { name: "Phoenix_Secondary_Shape.png".to_owned(), inverted: true };
        let (image, source, _) = shape_for(&tip);
        assert_eq!(image, Some(shape::STOCK_DOTS));
        let pixels = source.expect("dots drawn").pixels;
        let n = TEXTURE_SIZE;
        let a: Vec<f32> = pixels.iter().map(|&v| f32::from(v) / 255.0).collect();
        // as much ink as the stock tip inverted holds (about a sixth), most of it on its right
        let mean = a.iter().sum::<f32>() / a.len() as f32;
        assert!((0.1..0.25).contains(&mean), "{mean}");
        let half = |right: bool| {
            (0..n * n).filter(|k| (k % n >= n / 2) == right).map(|k| a[k]).sum::<f32>() / (n * n / 2) as f32
        };
        assert!(half(true) > 2.0 * half(false), "{} {}", half(true), half(false));
        // the dots repeat along the lattice's rows: shifted by one step of it, the inky middle of the
        // tip matches itself far better than shifted half a step
        let [(ax, ay), (bx, by)] = halftone_lattice("phoenix_secondary_shape.png").unwrap();
        let det = ax * by - ay * bx;
        // one step of the lattice, a row of the first set across, along a row of the second
        let step = (by / det * n as f32, -bx / det * n as f32);
        let differ = |k: f32| {
            let (dx, dy) = ((step.0 * k).round() as i32, (step.1 * k).round() as i32);
            let mut sum = 0.0;
            for y in 96..160i32 {
                for x in 150..214i32 {
                    let at = |x: i32, y: i32| a[(y as usize) * n + x as usize];
                    sum += (at(x, y) - at(x + dx, y + dy)).abs();
                }
            }
            sum
        };
        assert!(differ(1.0) < 0.5 * differ(0.5), "{} {}", differ(1.0), differ(0.5));
    }

    #[test]
    fn a_stock_tip_named_for_a_brush_of_its_own_takes_its_outline_whatever_its_name_says() {
        // a bird's or a place's name says nothing of the tip ("ringtail" isn't a ring, nor
        // "starling" a star); a plain word does
        assert_eq!(stock_shape("ringtail_shape.png"), shape::STOCK_GRAINY_SQUARE);
        assert_eq!(stock_shape("folder/starling_secondary_shape.png"), shape::STOCK_GRAINY_SQUARE);
        assert_eq!(stock_shape("brush-preset-scribble.jpg"), shape::SCRIBBLE);
        assert_eq!(stock_shape("brush-preset-spike.png"), shape::SPINDLE);
        assert_eq!(stock_shape("brush-artery-spike-2.png"), shape::STOCK_LINE);
        assert_eq!(stock_shape("brush-artery-drip-2.jpg"), shape::DRIP);
        assert_eq!(stock_shape("brush-artery-cloud-shape.jpg"), shape::CLOUD);
        assert_eq!(textures::shapes()[shape::STOCK_LINE as usize].name, "Line");
    }

    #[test]
    fn a_small_tip_is_drawn_up_smoothly_and_a_large_one_down_by_its_average() {
        use procraft_engine::abr::AbrTip;
        // two pixels side by side, black and white: drawn up, grey between them, not two blocks
        let small = AbrTip { name: String::new(), spacing: None, width: 2, height: 2, pixels: vec![0, 255, 0, 255] };
        let n = TEXTURE_SIZE;
        let up = fitted(&small);
        let row: Vec<u8> = up[n / 2 * n..n / 2 * n + n].to_vec();
        assert_eq!((row[0], row[n - 1]), (0, 255));
        assert!(row.windows(2).all(|p| p[0] <= p[1]), "rising from black to white");
        let between = row.iter().filter(|&&v| v > 10 && v < 245).count();
        assert!(between > n / 4, "{between} pixels between");
        // a tip twice the square's size, in 2x2 checks: each pixel the average of the four it covers
        let big = AbrTip {
            name: String::new(),
            spacing: None,
            width: 2 * n as u32,
            height: 2 * n as u32,
            pixels: (0..4 * n * n)
                .map(|i| if (i % (2 * n) + i / (2 * n)).is_multiple_of(2) { 255 } else { 0 })
                .collect(),
        };
        assert!(fitted(&big).iter().all(|&v| v == 127));
    }

    #[test]
    fn a_krita_texture_is_its_mask_combined_by_its_mode() {
        use procraft_engine::document::BlendMode;
        use procraft_engine::krita::{KritaBrush, KritaPicture, KritaTexture, KritaTip};
        // black dots on clear, which Krita takes as white about them
        let dots: Vec<u8> = (0..16 * 16).flat_map(|i| [0, 0, 0, if i % 4 == 0 { 255 } else { 0 }]).collect();
        let texture = KritaTexture {
            picture: KritaPicture::Encoded(crate::project::rgba_png(16, 16, &dots)),
            scale: 1.0,
            strength: 1.0,
            strength_pressure: None,
            soft: false,
            invert: false,
            mode: 1,
            brightness: 0.0,
            contrast: 1.0,
            neutral: 0.5,
            cutoff: (0, 0.0, 1.0),
        };
        let brush = |texture: KritaTexture| {
            krita_brush(&KritaBrush {
                name: "Paper".into(),
                tip: KritaTip::Round { hardness: 1.0, roundness: 1.0 },
                spacing: None,
                angle: 0.0,
                follows: false,
                turns_at_random: false,
                speckled: false,
                rotation_random: 0.0,
                rotation_per_stroke: false,
                follows_tilt: false,
                mirror: (false, false),
                scatter: None,
                color_random: [0.0; 4],
                color_per_stroke: [0.0; 4],
                ratio_random: 0.0,
                ratio_pressure: None,
                mix_pressure: None,
                size_pressure: None,
                opacity_pressure: None,
                flow_pressure: None,
                opacity: 1.0,
                flow: 1.0,
                wash: true,
                texture: Some(texture),
                speed: Default::default(),
                missing: Vec::new(),
                masking: None,
            })
        };
        let b = brush(texture.clone());
        let source = b.grain.source.as_ref().unwrap();
        let (dark, light) =
            (source.pixels.iter().filter(|&&v| v == 0).count(), source.pixels.iter().filter(|&&v| v == 255).count());
        assert!(dark > 0 && light > 3 * dark, "{dark} {light}");
        // subtracted, as it says (as a height, by the strength); multiplied otherwise, and where a
        // mode has no near one of ours
        assert_eq!(b.setting("grain_blend"), procraft_engine::brush::GRAIN_HEIGHT as f32);
        assert_eq!(
            brush(KritaTexture { mode: 0, ..texture.clone() }).setting("grain_blend"),
            BlendMode::Multiply.id() as f32
        );
        assert_eq!(
            brush(KritaTexture { mode: 2, ..texture.clone() }).setting("grain_blend"),
            BlendMode::Multiply.id() as f32
        );
        // each stamp textured as it is laid, as deep as its strength raises it
        let still = brush(KritaTexture { strength: 0.8, ..texture.clone() });
        assert!(still.grain_each_stamp() && (still.grain.depth - 0.8 / 12.0).abs() < 1e-6);
        let multiplied = brush(KritaTexture { mode: 0, ..texture.clone() });
        assert!(multiplied.grain_each_stamp() && multiplied.grain.depth == 1.0);
    }

    #[test]
    fn a_krita_texture_s_strength_follows_the_pressure_as_krita_takes_it() {
        use procraft_engine::brush::{GRAIN_HEIGHT, PressureCurve};
        use procraft_engine::document::BlendMode;
        use procraft_engine::geom::Vec2;
        use procraft_engine::krita::{KritaBrush, KritaPicture, KritaTexture, KritaTip};
        let near = |a: f32, b: f32| (a - b).abs() < 2e-3;
        let dots: Vec<u8> = (0..16 * 16).flat_map(|i| [0, 0, 0, if i % 4 == 0 { 255 } else { 0 }]).collect();
        let pressed = vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0)];
        let texture = KritaTexture {
            picture: KritaPicture::Encoded(crate::project::rgba_png(16, 16, &dots)),
            scale: 1.0,
            strength: 0.9,
            strength_pressure: Some(pressed.clone()),
            soft: false,
            invert: false,
            mode: 1,
            brightness: 0.0,
            contrast: 1.0,
            neutral: 0.5,
            cutoff: (0, 0.0, 1.0),
        };
        let brush = |texture: KritaTexture| {
            krita_brush(&KritaBrush {
                name: "Pencil".into(),
                tip: KritaTip::Round { hardness: 1.0, roundness: 1.0 },
                spacing: None,
                angle: 0.0,
                follows: false,
                turns_at_random: false,
                speckled: false,
                rotation_random: 0.0,
                rotation_per_stroke: false,
                follows_tilt: false,
                mirror: (false, false),
                scatter: None,
                color_random: [0.0; 4],
                color_per_stroke: [0.0; 4],
                ratio_random: 0.0,
                ratio_pressure: None,
                mix_pressure: None,
                size_pressure: None,
                opacity_pressure: None,
                flow_pressure: None,
                opacity: 1.0,
                flow: 0.5,
                wash: false,
                texture: Some(texture),
                speed: Default::default(),
                missing: Vec::new(),
                masking: None,
            })
        };
        // subtracted (Krita's own way): stamp by stamp, a height a twelfth as deep as the strength
        // at the pressure
        let b = brush(texture.clone());
        assert!(b.grain_each_stamp());
        assert_eq!(b.setting("grain_blend"), GRAIN_HEIGHT as f32);
        let depth_at =
            |b: &Brush, p: f32| b.grain.depth * b.pressure_curves.get(PressureCurve::GrainDepth).unwrap().eval(p);
        assert!(near(depth_at(&b, 0.5), 0.9 * 0.5 / 12.0) && near(depth_at(&b, 1.0), 0.9 / 12.0));
        // multiplied: the grain whole, the strength less paint laid
        let multiplied = brush(KritaTexture { mode: 0, ..texture.clone() });
        assert!(multiplied.grain_each_stamp() && near(multiplied.grain.depth, 1.0));
        assert_eq!(multiplied.setting("grain_blend"), BlendMode::Multiply.id() as f32);
        let plain = brush(KritaTexture { mode: 0, strength: 1.0, strength_pressure: None, ..texture.clone() });
        assert!(near(multiplied.flow.powf(0.4), (plain.flow.powf(0.4) * 0.9).min(1.0)) || multiplied.flow < plain.flow);
        assert!(multiplied.pressure_opacity > 0.0 && plain.pressure_opacity == 0.0);
        // soft: as deep as the strength, stamp by stamp by the pressure, in its own mode
        let soft = brush(KritaTexture { soft: true, ..texture.clone() });
        assert!(soft.grain_each_stamp() && near(soft.grain.depth, 0.9));
        assert_eq!(soft.setting("grain_blend"), BlendMode::Subtract.id() as f32);
        // a strength that doesn't follow the pressure: as deep as it raises a stamp, always
        let still = brush(KritaTexture { strength_pressure: None, ..texture });
        assert!(still.grain_each_stamp() && near(still.grain.depth, 0.9 / 12.0));
        assert!(still.pressure_curves.get(PressureCurve::GrainDepth).is_none());
        assert_eq!(still.setting("grain_blend"), GRAIN_HEIGHT as f32);
    }

    #[test]
    fn a_krita_texture_that_takes_paint_away_comes_in_as_a_height() {
        use procraft_engine::brush::{GRAIN_HEIGHT, GRAIN_LINEAR_HEIGHT, PressureCurve};
        use procraft_engine::geom::Vec2;
        use procraft_engine::krita::{KritaBrush, KritaPicture, KritaTexture, KritaTip};
        let near = |a: f32, b: f32| (a - b).abs() < 2e-3;
        // at a full stamp ours lays twelve times its depth less its grain; Krita's own mode, at a
        // strength and a mask value, what each says
        let ours =
            |h: KritaHeight, s: f32, m: f32| ((h.raise(s) / 12.0).clamp(0.0, 1.0) * 12.0 - h.grain(m)).clamp(0.0, 1.0);
        type Laid = fn(f32, f32) -> f32;
        let krita: [(u32, Laid); 4] = [
            (1, |s, m| 1.0 - m - (1.0 - s)),
            (9, |s, m| m + s - 1.0),
            (12, |s, m| {
                let short = 1.0 - 0.99 * s;
                1.0 / short - m - short
            }),
            (14, |s, m| 10.0 * s - m),
        ];
        let (strengths, masks) = ([0.1, 0.5, 0.7, 0.9, 1.0], [0.0, 0.3, 0.7, 1.0]);
        for (mode, laid) in krita {
            let h = KritaHeight::of(mode).unwrap();
            assert_eq!(h.mode(), GRAIN_HEIGHT);
            for s in strengths {
                for m in masks {
                    assert!(near(ours(h, s, m), laid(s, m).clamp(0.0, 1.0)), "mode {mode} at {s}, {m}");
                }
            }
        }
        // hard mix softer: half of Krita's, so nothing just where it lays nothing
        let h = KritaHeight::of(11).unwrap();
        for s in strengths {
            for m in masks {
                let laid = 3.0 * s - 2.0 * (1.0 - m);
                assert!(near(ours(h, s, m), (laid / 2.0).clamp(0.0, 1.0)), "hard mix softer at {s}, {m}");
            }
        }
        // the linear ones multiply as well; the others aren't heights
        for mode in [13, 15] {
            assert_eq!(KritaHeight::of(mode).map(KritaHeight::mode), Some(GRAIN_LINEAR_HEIGHT));
        }
        assert!([0, 2, 4, 5, 6, 10].iter().all(|&mode| KritaHeight::of(mode).is_none()));
        // as a preset gives it: a height, stamp by stamp, as deep as the strength at the pressure
        // raises a stamp
        let grey: Vec<u8> = (0..16 * 16).flat_map(|_| [128, 128, 128, 255]).collect();
        let texture = KritaTexture {
            picture: KritaPicture::Encoded(crate::project::rgba_png(16, 16, &grey)),
            scale: 1.0,
            strength: 1.0,
            strength_pressure: Some(vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0)]),
            soft: false,
            invert: false,
            mode: 12,
            brightness: 0.0,
            contrast: 1.0,
            neutral: 0.5,
            cutoff: (0, 0.0, 1.0),
        };
        let crease = KritaBrush {
            name: "Crease".into(),
            tip: KritaTip::Round { hardness: 1.0, roundness: 1.0 },
            spacing: None,
            angle: 0.0,
            follows: false,
            turns_at_random: false,
            speckled: false,
            rotation_random: 0.0,
            rotation_per_stroke: false,
            follows_tilt: false,
            mirror: (false, false),
            scatter: None,
            color_random: [0.0; 4],
            color_per_stroke: [0.0; 4],
            ratio_random: 0.0,
            ratio_pressure: None,
            mix_pressure: None,
            size_pressure: None,
            opacity_pressure: None,
            flow_pressure: None,
            opacity: 1.0,
            flow: 1.0,
            wash: true,
            texture: Some(texture.clone()),
            speed: Default::default(),
            missing: Vec::new(),
            masking: None,
        };
        let b = krita_brush(&crease);
        assert!(b.grain_each_stamp() && b.grain.depth == 1.0);
        assert_eq!(b.setting("grain_blend"), GRAIN_HEIGHT as f32);
        let depth = b.pressure_curves.get(PressureCurve::GrainDepth).unwrap();
        let height = KritaHeight::Height { linear: false };
        assert!(
            near(depth.eval(0.0), 0.0) && near(depth.eval(0.5), height.raise(0.5) / 12.0) && near(depth.eval(1.0), 1.0)
        );
        // the grain the mask itself
        let source = b.grain.source.as_ref().unwrap();
        assert!(source.pixels.iter().all(|&v| v.abs_diff(128) <= 1));
        // a speckled tip (its holes drawn once) textures the stroke as a whole while the strength
        // holds still; by the pressure, stamp by stamp all the same
        let speckled = KritaBrush { speckled: true, ..crease.clone() };
        assert!(krita_brush(&speckled).grain_each_stamp());
        let still = KritaTexture { strength_pressure: None, ..texture };
        let b = krita_brush(&KritaBrush { texture: Some(still.clone()), ..speckled });
        assert!(!b.grain_each_stamp() && b.grain.depth == 1.0);
        assert!(krita_brush(&KritaBrush { texture: Some(still), ..crease }).grain_each_stamp());
    }

    #[test]
    fn a_krita_brush_follows_the_pen_and_lays_as_its_painting_mode_says() {
        use procraft_engine::brush::{FLOW_POWER, PressureCurve};
        use procraft_engine::geom::Vec2;
        use procraft_engine::krita::{KritaBrush, KritaTip};
        let near = |a: f32, b: f32| (a - b).abs() < 2e-3;
        let straight = vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0)];
        let built = KritaBrush {
            name: "Pen".into(),
            tip: KritaTip::Round { hardness: 1.0, roundness: 1.0 },
            spacing: None,
            angle: 0.0,
            follows: false,
            turns_at_random: false,
            speckled: false,
            rotation_random: 0.0,
            rotation_per_stroke: false,
            follows_tilt: false,
            mirror: (false, false),
            scatter: None,
            color_random: [0.0; 4],
            color_per_stroke: [0.0; 4],
            ratio_random: 0.0,
            ratio_pressure: None,
            mix_pressure: None,
            size_pressure: Some(vec![Vec2::new(0.0, 0.2), Vec2::new(1.0, 1.0)]),
            opacity_pressure: Some(straight.clone()),
            flow_pressure: None,
            opacity: 0.8,
            flow: 0.5,
            wash: false,
            texture: None,
            speed: Default::default(),
            missing: Vec::new(),
            masking: None,
        };
        // the size from its curve's least up to all of it
        let b = krita_brush(&built);
        assert!(b.pressure_size == 1.0 && near(b.size_curve.eval(0.0), 0.2) && near(b.size_curve.eval(1.0), 1.0));
        // from nothing, whatever the size slider's least: its curve's least is the least there is
        assert_eq!(b.min_size, 0.0);
        // built up: each stamp lays the opacity times the flow, by the opacity's curve once eased
        assert!(near(b.flow, 0.4) && b.pressure_opacity == 1.0);
        assert!(near(b.opacity_curve.eval(0.5).powf(FLOW_POWER), 0.5));
        // washed: each stamp lays the flow, the stroke building up to the opacity by the pressure
        let w = krita_brush(&KritaBrush { wash: true, ..built.clone() });
        assert!(near(w.flow, 0.5) && w.pressure_opacity == 0.0 && w.setting("rendering_mode") == 1.0);
        let most = w.pressure_curves.get(PressureCurve::Flow).unwrap();
        assert!(near(most.eval(0.5), 0.4) && near(most.eval(1.0), 0.8));
        // no pressure on the size: it stays as set
        assert_eq!(krita_brush(&KritaBrush { size_pressure: None, ..built }).pressure_size, 0.0);
    }

    /// A stamp's opacity by pressure is what its file's curve says at a light touch too: the curve
    /// unwinding the easing rises steeply from nothing, and read off too few places it laid a quarter
    /// of what the file says pressed 0.02.
    #[test]
    fn an_imported_brushs_opacity_is_its_curves_at_the_lightest_touch() {
        use procraft_engine::brush::FLOW_POWER;
        use procraft_engine::geom::Vec2;
        let curves: [(&str, &[(f32, f32)]); 4] = [
            ("straight", &[(0.0, 0.0), (1.0, 1.0)]),
            ("from 0.3 on", &[(0.0, 0.0), (0.3, 0.0), (0.31, 0.01), (1.0, 1.0)]),
            ("bent", &[(0.0, 0.0), (0.25, 0.1), (0.6, 0.8), (1.0, 1.0)]),
            ("never under a fifth", &[(0.0, 0.2), (1.0, 1.0)]),
        ];
        for (name, points) in curves {
            let curve = Curve::new(&points.iter().map(|&(x, y)| Vec2::new(x, y)).collect::<Vec<_>>());
            let root = eased_root(&curve);
            let lays = |p: f32| root.eval(p).powf(FLOW_POWER);
            let said: Vec<String> = [0.02, 0.05, 0.1, 0.25, 0.5, 1.0]
                .map(|p: f32| format!("{p}: {:.4} (file {:.4})", lays(p), curve.eval(p)))
                .to_vec();
            println!("{name}, {} points: {}", root.points().len(), said.join(", "));
            assert!(root.points().len() <= 48, "{name}: {} points", root.points().len());
            for p in (0..=400).map(|i| i as f32 / 400.0) {
                assert!((lays(p) - curve.eval(p)).abs() < 6e-3, "{name} at {p}: {} not {}", lays(p), curve.eval(p));
            }
        }
    }

    #[test]
    fn a_krita_brush_turns_mirrors_and_scatters_as_its_preset_says() {
        use procraft_engine::brush::PressureCurve;
        use procraft_engine::geom::Vec2;
        use procraft_engine::krita::{KritaBrush, KritaScatter, KritaTip};
        let straight = vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0)];
        let k = KritaBrush {
            name: "Spray".into(),
            tip: KritaTip::Round { hardness: 1.0, roundness: 1.0 },
            spacing: None,
            angle: 0.0,
            follows: false,
            turns_at_random: false,
            speckled: false,
            rotation_random: 0.6,
            rotation_per_stroke: true,
            follows_tilt: true,
            mirror: (true, false),
            scatter: Some(KritaScatter { amount: 0.5, pressure: Some(straight), along: true, across: false }),
            color_random: [0.4, 0.0, 0.3, 0.3],
            color_per_stroke: [0.0, 0.5, 0.0, 0.0],
            ratio_random: 0.7,
            ratio_pressure: None,
            mix_pressure: None,
            size_pressure: None,
            opacity_pressure: None,
            flow_pressure: None,
            opacity: 1.0,
            flow: 1.0,
            wash: true,
            texture: None,
            speed: Default::default(),
            missing: Vec::new(),
            masking: None,
        };
        let b = krita_brush(&k);
        assert!((b.shape.scatter - 0.6).abs() < 1e-6 && b.shape.randomise && b.shape.follow_azimuth);
        assert_eq!((b.setting("flip_x"), b.setting("flip_y")), (1.0, 0.0));
        // half a diameter at most along the stroke: our jitter's control to the power 2.2, times its
        // scale, of half the round stamp's diagonal; by the pressure; none across
        let thrown =
            procraft_engine::stroke::JITTER_FILE_SCALE * b.setting("jitter_linear").powf(2.2) * 0.5 * 2f32.sqrt();
        assert!((thrown - 0.5).abs() < 1e-3, "{thrown}");
        assert!(b.pressure_curves.get(PressureCurve::LinearJitter).is_some());
        assert!(b.pressure_curves.get(PressureCurve::LateralJitter).is_none());
        // its colour at random each stamp and each stroke, and flattened at random
        let stamp = ["stamp_hue", "stamp_saturation", "stamp_lightness", "stamp_darkness"].map(|k| b.setting(k));
        assert_eq!((stamp, b.setting("stroke_saturation")), ([0.4, 0.0, 0.3, 0.3], 0.5));
        assert_eq!(b.setting("roundness_jitter_y"), 0.7);
        // its colour by the pressure: the secondary colour where light, its own where full
        let mixed =
            krita_brush(&KritaBrush { mix_pressure: Some(vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0)]), ..k });
        let curve = mixed.pressure_curves.get(PressureCurve::Secondary).unwrap();
        assert_eq!(mixed.setting("pressure_secondary"), 1.0);
        assert!((curve.eval(0.0) - 1.0).abs() < 1e-3 && curve.eval(1.0).abs() < 1e-3);
    }

    #[test]
    fn a_masking_brush_lays_as_krita_s_wash_mode_does() {
        use procraft_engine::brush::{FLOW_POWER, PressureCurve, Rendering};
        use procraft_engine::geom::Vec2;
        use procraft_engine::krita::{KritaBrush, KritaMasking, KritaTip};
        let brush = KritaBrush {
            name: "Mask".into(),
            tip: KritaTip::Round { hardness: 1.0, roundness: 1.0 },
            spacing: None,
            angle: 0.0,
            follows: false,
            turns_at_random: false,
            speckled: false,
            rotation_random: 0.0,
            rotation_per_stroke: false,
            follows_tilt: false,
            mirror: (false, false),
            scatter: None,
            color_random: [0.0; 4],
            color_per_stroke: [0.0; 4],
            ratio_random: 0.0,
            ratio_pressure: None,
            mix_pressure: None,
            size_pressure: Some(vec![
                procraft_engine::geom::Vec2::new(0.0, 0.0),
                procraft_engine::geom::Vec2::new(1.0, 1.0),
            ]),
            opacity_pressure: None,
            flow_pressure: None,
            opacity: 1.0,
            flow: 1.0,
            wash: true,
            texture: None,
            speed: Default::default(),
            missing: Vec::new(),
            masking: None,
        };
        let curve = vec![Vec2::new(0.6, 0.0), Vec2::new(0.9, 0.75)];
        let m = KritaMasking {
            brush,
            op: "linear_dodge".into(),
            size: 0.5,
            opacity: 0.8,
            flow: 0.3,
            opacity_pressure: Some(curve.clone()),
            flow_pressure: Some(curve),
        };
        let mut second = Brush::round_pen();
        masking_paint(&mut second, &m);
        assert_eq!((second.rendering, second.max_opacity, second.flow), (Rendering::Capped, 1.0, 0.3));
        // the stroke reaches the opacity times its curve: none under 0.6, 0.8 x 0.75 from 0.9
        let most = second.pressure_curves.get(PressureCurve::Flow).unwrap();
        assert!(most.eval(0.5) < 1e-3 && (most.eval(1.0) - 0.6).abs() < 1e-3);
        assert_eq!(second.setting("pressure_flow"), 1.0);
        // a stamp lays the flow's curve: its opacity's pressure to the power FLOW_POWER
        assert_eq!(second.pressure_opacity, 1.0);
        let laid = |p: f32| second.opacity_curve.eval(p).powf(FLOW_POWER);
        assert!(laid(0.5) < 1e-3 && (laid(1.0) - 0.75).abs() < 5e-3);
        // without pressure, a constant: none at full opacity, else the opacity
        let fixed = KritaMasking { opacity_pressure: None, flow_pressure: None, ..m.clone() };
        let mut second = Brush::round_pen();
        masking_paint(&mut second, &fixed);
        assert_eq!(second.pressure_opacity, 0.0);
        assert!((second.pressure_curves.get(PressureCurve::Flow).unwrap().eval(0.1) - 0.8).abs() < 1e-3);
        let mut second = Brush::round_pen();
        masking_paint(&mut second, &KritaMasking { opacity: 1.0, ..fixed });
        assert!(second.pressure_curves.get(PressureCurve::Flow).is_none());
        assert_eq!(second.setting("pressure_flow"), 0.0);
    }

    /// Whether a grain (as [`grain_for`] gives it) is a plain image all `value`: none of ours, a
    /// picture of its own of that one value throughout.
    fn plain_grain(grain: &(Option<u32>, Option<Source>), value: u8) -> bool {
        grain.0.is_none() && grain.1.as_ref().is_some_and(|s| s.pixels.iter().all(|&v| v == value))
    }

    #[test]
    fn a_grain_with_nothing_to_show_is_the_blank_grain_white_all_over() {
        // the stock blank grain by its name, none at all, a picture that can't be read: white
        let blank = |inverted| Texture::Stock { name: "Brush-Preset-Blank.png".into(), inverted };
        let unreadable = |inverted| Texture::Image { bytes: b"not a picture".to_vec(), inverted };
        for t in [blank(false), Texture::None, unreadable(false)] {
            assert!(plain_grain(&grain_for(&t, None), 255), "{t:?}");
        }
        // inverted (as the grain is read through, whatever it is): black
        for t in [blank(true), unreadable(true)] {
            assert!(plain_grain(&grain_for(&t, None), 0), "{t:?}");
        }
        // each the same picture, drawn once for every brush that has it
        let (Some(a), Some(b)) = (grain_for(&Texture::None, None).1, grain_for(&blank(false), None).1) else {
            panic!("no grain")
        };
        assert_eq!(a.id, b.id);
        assert!(procraft_engine::brush::Pixels::same(&a.pixels, &b.pixels));
        // a file's own white picture is white too, and its metalness and roughness on the blank
        // image stay the amount all over
        let white = Texture::Image { bytes: crate::project::rgba_png(8, 8, &[255; 256]), inverted: false };
        assert!(plain_grain(&grain_for(&white, None), 255));
        assert_eq!(material_for(&blank(false)), (None, None));
    }

    #[test]
    fn stock_names_find_our_nearest() {
        // a hard tip: our disc as its picture; a medium one, the round tip by its hardness
        let (image, source, hardness) = shape_for(&Texture::Stock { name: "Brush-Hard.png".into(), inverted: false });
        assert_eq!((image, hardness), (None, Some(0.95)));
        assert!(*source.unwrap().pixels == textures::hard_round_at(TEXTURE_SIZE));
        assert_eq!(
            shape_for(&Texture::Stock { name: "Brush-Medium.png".into(), inverted: false }),
            (None, None, Some(0.5))
        );
        // the small point: our soft dot, not a square of grain
        let (image, source, hardness) = drawn_shape(&shape_stand_in("Brush-Small-Point.png", false));
        assert_eq!((image, hardness), (None, None));
        assert!(*source.unwrap().pixels == textures::point_at(TEXTURE_SIZE));
        assert_eq!(shape_for(&Texture::Stock { name: "Soft.png".into(), inverted: false }).0, Some(shape::SOFT_ROUND));
        let ultra = Texture::Stock { name: "Ultra-Soft.jpg".into(), inverted: false };
        assert_eq!(shape_for(&ultra).0, Some(shape::ULTRA_SOFT_ROUND));
        assert_eq!(
            shape_for(&Texture::Stock { name: "Slim-Oval.png".into(), inverted: false }),
            (Some(shape::SLIM_OVAL), None, None)
        );
        assert_eq!(shape_for(&Texture::Stock { name: "Spray-Fine.jpg".into(), inverted: false }).0, Some(shape::SPRAY));
        // a flat brush's stroke, streaked; dots, not the round or square they fill
        let shape = |name: &str| shape_for(&Texture::Stock { name: name.into(), inverted: false }).0;
        assert_eq!(shape("Old-Flat-Brush.jpg"), Some(shape::STOCK_FLAT_STROKE));
        assert_eq!(shape("Flat-Marker.jpg"), Some(shape::FLAT));
        assert_eq!(shape("Fine-Round-Dots.png"), Some(shape::STOCK_DOTS));
        assert_eq!(shape("Old-Square-Dots.jpg"), Some(shape::STOCK_SQUARE_DOTS));
        // a stock blot keeps its drops close, not ours that are pushed out for stamps that turn
        assert_eq!(shape("Old-Ink-Blot.jpg"), Some(shape::STOCK_BLOT));
        assert!(plain_grain(&grain_for(&Texture::Stock { name: "Blank.png".into(), inverted: false }, None), 255));
        assert_eq!(
            grain_for(&Texture::Stock { name: "Old-Canvas.jpg".into(), inverted: false }, None).0,
            Some(grain::ROUGH_CANVAS)
        );
        assert_eq!(
            grain_for(&Texture::Stock { name: "Old-Weave.jpg".into(), inverted: false }, None).0,
            Some(grain::WEAVE)
        );
        // a brick wall's face, not the joints between its bricks
        assert_eq!(
            grain_for(&Texture::Stock { name: "Old-Brick.jpg".into(), inverted: false }, None).0,
            Some(grain::CONCRETE)
        );
        // a name we don't know: a light mottle, a dark speckle if the brush's preview is faint, or
        // none if its middle is even
        let mystery = Texture::Stock { name: "Mystery.png".into(), inverted: false };
        let preview = |alpha: u8| crate::project::rgba_png(40, 10, &[alpha, alpha, alpha, alpha].repeat(400));
        assert_eq!(grain_for(&mystery, None).0, Some(grain::MOTTLED));
        assert_eq!(grain_for(&mystery, Some(&preview(60))).0, Some(grain::SPECKLED));
        assert_eq!(grain_for(&mystery, Some(&preview(200))).0, Some(grain::MOTTLED));
        let stroke = |alpha: &dyn Fn(usize) -> u8| {
            let px: Vec<u8> = (0..60 * 30).flat_map(|i| [alpha(i); 4]).collect();
            crate::project::rgba_png(60, 30, &px)
        };
        assert!(plain_grain(&grain_for(&mystery, Some(&stroke(&|_| 220))), 255));
        assert_eq!(grain_for(&mystery, Some(&stroke(&|i| if i % 3 == 0 { 120 } else { 240 }))).0, Some(grain::MOTTLED));
        assert_eq!(
            grain_for(&Texture::Stock { name: "Munched-Paper.png".into(), inverted: false }, None).0,
            Some(grain::SHEET)
        );
        assert_eq!(
            grain_for(&Texture::Stock { name: "Dirty-Paper.jpg".into(), inverted: false }, None).0,
            Some(grain::WORN)
        );
        assert_eq!(
            grain_for(&Texture::Stock { name: "Charcoal-Corse.jpg".into(), inverted: false }, None).0,
            Some(grain::CHARCOAL)
        );
        // willow charcoal's grain is a charcoal's
        assert_eq!(
            grain_for(&Texture::Stock { name: "Willow-Grain.jpg".into(), inverted: false }, None).0,
            Some(grain::CHARCOAL)
        );
    }

    #[test]
    fn a_sub_tools_texture_becomes_its_grain() {
        let px: Vec<u8> = (0..64 * 64).flat_map(|i| [(i % 64 * 4) as u8, 0, 0, 255]).collect();
        let paper = crate::project::rgba_png(64, 64, &px);
        let c = procraft_engine::csp::CspBrush {
            name: "Pencil".into(),
            texture: Some(procraft_engine::csp::CspTexture {
                pngs: vec![b"not a picture".to_vec(), crate::project::rgba_png(8, 8, &[0; 256]), paper],
                density: Some(0.6),
                scale: Some(2.0),
                ..Default::default()
            }),
            ..Default::default()
        };
        let b = csp_brush(&c);
        // the picture that reads and isn't blank, shown at 60 %, its 64 px tiles twice as big
        assert!(b.grain.source.is_some() && b.grain.image.is_none());
        assert_eq!((b.grain.depth, b.grain.scale), (0.6, 128.0));
        // none: no grain
        let plain = csp_brush(&procraft_engine::csp::CspBrush { texture: None, ..c });
        assert!(plain.grain.source.is_none());
    }

    #[test]
    fn a_sub_tools_texture_comes_at_its_pictures_own_size_with_its_settings() {
        use procraft_engine::csp::{CspBrush, CspTexture, TextureMode};
        let shown = |b: &Brush, key: &str| (b.setting(key) * 100.0).round() / 100.0;
        // a thumbnail 100 px wide of a picture 600 px wide, black dots on clear
        let dots: Vec<u8> = (0..100 * 100).flat_map(|i| [0, 0, 0, if i % 7 == 0 { 255 } else { 0 }]).collect();
        let t = CspTexture {
            pngs: vec![crate::project::rgba_png(100, 100, &dots)],
            width: Some(600),
            density: Some(0.3),
            scale: Some(0.5),
            mode: TextureMode::Subtract,
            rotation: 270f32.to_radians(),
            brightness: 0.4,
            contrast: -0.2,
            ..Default::default()
        };
        let c = CspBrush { name: "Chalk".into(), texture: Some(t.clone()), ..Default::default() };
        let b = csp_brush(&c);
        // tiled at half the picture's 600 px, fixed to the canvas, 30 % deep, taking paint away
        assert_eq!((b.grain.scale, b.grain.mode, b.grain.depth), (300.0, GrainMode::Texturized, 0.3));
        assert_eq!(b.setting("grain_blend") as u32, procraft_engine::document::BlendMode::Subtract.id());
        // lighter is less ink; three quarters round is a quarter back; smooth, not a pixel pattern
        let kept = ["grain_brightness", "grain_contrast", "grain_turn", "grain_filtering"].map(|k| shown(&b, k));
        assert_eq!(kept, [-0.4, -0.2, -0.5, 2.0]);
        // reversed, lighter is more; its differences made stronger: from half its density on, fully
        let reversed = csp_brush(&CspBrush {
            texture: Some(CspTexture { reverse: true, emphasized: true, density: Some(0.6), ..t.clone() }),
            ..c.clone()
        });
        assert_eq!((shown(&reversed, "grain_brightness"), reversed.grain.depth), (0.4, 1.0));
        // a dither's few pixels, at its own size (no material size given): read sharp
        let dither: Vec<u8> = (0..25).flat_map(|i| [0, 0, 0, if i == 0 { 255 } else { 0 }]).collect();
        let pattern = CspTexture { pngs: vec![crate::project::rgba_png(5, 5, &dither)], width: None, scale: None, ..t };
        let b = csp_brush(&CspBrush { texture: Some(pattern), ..c });
        assert_eq!((b.grain.scale, shown(&b, "grain_filtering")), (5.0, 0.0));
    }

    #[test]
    fn a_large_sampled_tip_keeps_its_own_detail_beside_the_small_square() {
        use procraft_engine::abr::AbrTip;
        // a tip twice as wide as tall, solid across its top half and shading off left to right below
        let tip = |w: u32, h: u32| AbrTip {
            name: "Tip".into(),
            spacing: None,
            width: w,
            height: h,
            pixels: (0..w * h).map(|i| if i / w < h / 2 { 255 } else { (255 - (i % w) * 255 / w) as u8 }).collect(),
        };
        let b = tip_brush(&tip(600, 300));
        let full = &b.shape_file.as_ref().expect("a full shape").full;
        assert_eq!(full.side, 512);
        assert_eq!(b.shape_file.as_ref().unwrap().source, b.shape.source.as_ref().unwrap().id);
        // framed as the small square is: the tip across the middle, as wide as the square
        let small = &b.shape.source.as_ref().unwrap().pixels;
        let pixels = full.pixels.as_deref().unwrap();
        let (n, m) = (TEXTURE_SIZE, 512usize);
        for (x, y) in [(10, 70), (128, 100), (250, 120), (128, 20), (128, 200), (60, 160)] {
            let big = (0..4).map(|k| u32::from(pixels[(y * 2 + k / 2) * m + x * 2 + k % 2])).sum::<u32>() / 4;
            assert!((big as i32 - i32::from(small[y * n + x])).abs() <= 2, "({x}, {y}): {big} {}", small[y * n + x]);
        }
        // no larger than a `Source` holds: none; very large: as large as is kept
        assert!(tip_brush(&tip(200, 100)).shape_file.is_none());
        assert_eq!(tip_brush(&tip(3000, 1500)).shape_file.unwrap().full.side, 1024);
    }

    #[test]
    fn a_sprayed_sub_tool_lays_its_particles_about_each_place() {
        use procraft_engine::csp::{CspBrush, CspSpray};
        use procraft_engine::stroke::JITTER_FILE_SCALE;
        let spray = CspSpray {
            particle: 10.0,
            density: 24,
            density_by: None,
            bias: -1.0,
            angle: 0.0,
            random_turn: 0.5,
            follows: false,
        };
        let c = CspBrush {
            name: "Spray".into(),
            size: Some(40.0),
            hardness: Some(1.0),
            spacing: Some(0.2),
            spray: Some(spray.clone()),
            ..Default::default()
        };
        let b = csp_brush(&c);
        // a stamp as wide as the area, its particle (a quarter of it) in its middle
        let pixels = &b.shape.source.as_ref().unwrap().pixels;
        let n = TEXTURE_SIZE;
        let at = |x: usize, y: usize| pixels[y * n + x];
        assert_eq!(at(n / 2, n / 2), 255);
        assert!(at(n / 2 + n / 8 - 4, n / 2) > 200 && at(n / 2, n / 2 - n / 8 + 4) > 200);
        assert_eq!((at(n / 2 + n / 8 + 4, n / 2), at(4, 4)), (0, 0));
        // as many to a place as ours lays, turned half way at random, the area round
        assert_eq!((b.shape.count, b.shape.scatter, b.shape.roundness), (16, 0.5, 1.0));
        assert!((b.spacing - 0.2).abs() < 1e-5, "{}", b.spacing);
        // each thrown as far as half the area, either way along the stroke and across it
        let reach = |b: &Brush| JITTER_FILE_SCALE * b.setting("jitter_lateral").powf(2.2) * 0.5 * 2f32.sqrt();
        assert!((reach(&b) - 0.5).abs() < 1e-3, "{}", reach(&b));
        assert_eq!(b.setting("jitter_linear"), b.setting("jitter_lateral"));
        // a particle larger than the area: the stamp as large as it, thrown half the area (a
        // quarter of the stamp), spaced by the area still
        let big = csp_brush(&CspBrush { spray: Some(CspSpray { particle: 80.0, ..spray.clone() }), ..c.clone() });
        assert!((big.max_size / b.max_size - 2.0).abs() < 1e-4, "{} {}", big.max_size, b.max_size);
        assert!((reach(&big) - 0.25).abs() < 1e-3, "{}", reach(&big));
        assert!((big.spacing - 0.1).abs() < 1e-5, "{}", big.spacing);
        // gathered to the middle: thrown half as far
        let gathered = csp_brush(&CspBrush { spray: Some(CspSpray { bias: 1.0, ..spray.clone() }), ..c.clone() });
        assert!((reach(&gathered) - 0.25).abs() < 1e-3, "{}", reach(&gathered));
        // fewer with less pressure, down to a fifth, and some at random
        let by = procraft_engine::csp::CspDynamics {
            pressure: Some(procraft_engine::csp::CspCurve { points: vec![(0.0, 0.0), (1.0, 1.0)], least: 0.2 }),
            random: Some(0.6),
            ..Default::default()
        };
        let pressed = csp_brush(&CspBrush { spray: Some(CspSpray { density_by: Some(by), ..spray }), ..c });
        let curve = pressed.pressure_curves.get(procraft_engine::brush::PressureCurve::Count).unwrap();
        assert!((curve.eval(0.0) - 0.2).abs() < 0.02 && (curve.eval(1.0) - 1.0).abs() < 0.02);
        assert!((pressed.setting("count_jitter") - 0.4).abs() < 1e-5);
    }

    #[test]
    fn a_sub_tools_tip_turns_as_it_says_and_a_ribbon_lays_its_pictures_end_to_end() {
        use procraft_engine::csp::CspBrush;
        use std::f32::consts::FRAC_PI_2;
        // a picture twice as wide as it is tall
        let wide: Vec<u8> = (0..40 * 20).flat_map(|_| [0, 0, 0, 255]).collect();
        let c = CspBrush {
            name: "Wood".into(),
            angle: FRAC_PI_2,
            tip_pngs: vec![crate::project::rgba_png(40, 20, &wide)],
            ..Default::default()
        };
        // held still: its angle as it is
        let b = csp_brush(&c);
        assert_eq!((b.shape.follow, b.shape.rotation, b.shape.scatter), (0.0, FRAC_PI_2, 0.0));
        // turning with the stroke, and a fifth of the way at random: its 0 is a quarter turn on
        let b = csp_brush(&CspBrush { follows: true, random_turn: 0.2, ..c.clone() });
        assert_eq!((b.shape.follow, b.shape.rotation, b.shape.scatter), (1.0, 0.0, 0.2));
        // a ribbon follows the stroke, its pictures (as long as the stamp along it) touching
        let b = csp_brush(&CspBrush { ribbon: true, ..c.clone() });
        assert_eq!((b.shape.follow, b.spacing), (1.0, 1.0));
        // turned across the stroke, each is half as long along it
        let b = csp_brush(&CspBrush { ribbon: true, angle: 0.0, ..c.clone() });
        assert!((b.spacing - 0.5).abs() < 1e-5, "{}", b.spacing);
        // a round tip flattened side to side, ours a quarter turned (turning with the stroke: as
        // it goes, so thin across it); flattened top to bottom, as ours is
        let oval = CspBrush { follows: true, roundness: Some(0.5), tip_pngs: Vec::new(), ..c.clone() };
        assert_eq!(csp_brush(&CspBrush { angle: 0.0, ..oval.clone() }).shape.rotation, 0.0);
        let upright = CspBrush { angle: 0.0, flattened_vertically: true, ..oval };
        assert!((csp_brush(&upright).shape.rotation - 3.0 * FRAC_PI_2).abs() < 1e-5);
        // its opacity, flow and size
        let b = csp_brush(&CspBrush { opacity: Some(0.4), flow: Some(0.7), size: Some(100.0), ..c.clone() });
        assert_eq!(b.max_opacity, 0.4);
        assert!(b.min_opacity <= 0.4);
        assert!((b.setting("flow") - 0.7).abs() < 1e-5);
        let half = csp_brush(&CspBrush { size: Some(50.0), ..c });
        assert!((b.max_size / half.max_size - 2.0).abs() < 1e-3);
    }

    #[test]
    fn a_sub_tools_pen_dynamics_and_its_start_and_end_become_ours() {
        use procraft_engine::brush::PressureCurve;
        use procraft_engine::csp::{CspBrush, CspCurve, CspDynamics, CspPen, CspTaper, CspTexture};
        let near = |a: f32, b: f32| (a - b).abs() < 5e-3;
        let straight = || CspCurve { least: 0.0, points: vec![(0.0, 0.0), (1.0, 1.0)] };
        let bent = CspCurve { least: 0.3, points: vec![(0.0, 0.0), (0.75, 0.25), (1.0, 1.0)] };
        let dots: Vec<u8> = (0..16 * 16).flat_map(|i| [0, 0, 0, if i % 3 == 0 { 255 } else { 0 }]).collect();
        let c = CspBrush {
            name: "Ribbon".into(),
            pen: CspPen {
                size: Some(CspDynamics { pressure: Some(bent.clone()), random: Some(0.6), ..Default::default() }),
                opacity: Some(CspDynamics {
                    tilt: Some(CspCurve { least: 0.2, ..straight() }),
                    speed: Some(CspCurve { least: 0.5, points: vec![(0.0, 1.0), (1.0, 0.0)] }),
                    ..Default::default()
                }),
                flow: Some(CspDynamics { pressure: Some(straight()), random: Some(0.9), ..Default::default() }),
                thickness: Some(CspDynamics { pressure: Some(straight()), ..Default::default() }),
                texture_density: Some(CspDynamics {
                    pressure: Some(CspCurve { least: 0.4, ..straight() }),
                    ..Default::default()
                }),
            },
            taper: Some(CspTaper { start: Some(128.0), end: None, of_stroke: false, size: 1.0, opacity: 0.5 }),
            texture: Some(CspTexture { pngs: vec![crate::project::rgba_png(16, 16, &dots)], ..Default::default() }),
            ..Default::default()
        };
        let b = csp_brush(&c);
        // pressure takes the size down to 30 % along its own curve (through its points); chance
        // up to 40 %
        assert!(near(b.pressure_size, 0.7));
        for (x, y) in [(0.0, 0.0), (0.75, 0.25), (1.0, 1.0)] {
            assert!(near(b.size_curve.eval(x), y), "{x}: {}", b.size_curve.eval(x));
        }
        let (none, full) = (b.pressure_factors(0.0).0, b.pressure_factors(1.0).0);
        assert!(near(none, 0.3) && near(full, 1.0), "{none} {full}");
        assert!(near(b.setting("jitter_size"), 0.4));
        // no pressure on the opacity; leaning fades it to 20 % and chance (the flow's) takes a
        // tenth: tilt scales it before it is eased, so by its root, and
        // speed, a little under its root (see `by_pace`)
        assert_eq!(b.pressure_opacity, 0.0);
        let kept = ["tilt_opacity", "speed_opacity", "jitter_opacity"].map(|k| b.setting(k));
        let root = |v: f32| 1.0 - v.powf(1.0 / procraft_engine::brush::FLOW_POWER);
        assert!(near(kept[0], root(0.2)) && (0.15..root(0.5)).contains(&kept[1]) && near(kept[2], 0.1), "{kept:?}");
        // pressure on the opacity: a stamp lays what the curve says once eased
        let pressed = csp_brush(&CspBrush {
            pen: CspPen {
                opacity: Some(CspDynamics { pressure: Some(bent.clone()), ..Default::default() }),
                ..Default::default()
            },
            ..Default::default()
        });
        let laid = |p: f32| pressed.pressure_factors(p).1.powf(procraft_engine::brush::FLOW_POWER);
        assert!(near(laid(0.0), 0.3) && near(laid(1.0), 1.0), "{} {}", laid(0.0), laid(1.0));
        // and between, not only at its ends
        let want = csp_curve(&bent.points, 0.3).eval(0.5);
        assert!((laid(0.5) - want).abs() < 0.01, "{} {want}", laid(0.5));
        // the flow and the roundness follow the pressure all the way, straight
        assert!(near(b.setting("pressure_flow"), 1.0) && near(b.setting("pressure_roundness"), 1.0));
        assert!(b.pressure_curves.get(PressureCurve::Flow).is_some());
        assert!(b.pressure_curves.get(PressureCurve::Roundness).is_some());
        // the texture shows from 40 % at no pressure to all of it at full
        assert!(near(b.pressure_curves.at(PressureCurve::GrainDepth, 0.0), 0.4));
        assert!(near(b.pressure_curves.at(PressureCurve::GrainDepth, 1.0), 1.0));
        // 128 px in (a quarter of a classic taper's span), no end, thinning to nothing and half
        // fading, for a pen and a finger alike
        for t in [&b.pen_taper, &b.touch_taper] {
            assert_eq!((t.start, t.end, t.size, t.opacity), (0.25, 0.0, 1.0, 0.5));
        }
        assert_eq!(b.setting("classic_taper"), 1.0);
        // a size the file has, that no pressure drives, doesn't follow it; nothing said, ours stays
        let flat =
            csp_brush(&CspBrush { pen: CspPen { size: Some(CspDynamics::default()), ..Default::default() }, ..c });
        assert_eq!(flat.pressure_size, 0.0);
        assert_eq!(csp_brush(&CspBrush::default()).pressure_size, Brush::round_pen().pressure_size);
    }

    /// The size and the opacity of a stamp well into a straight pen stroke of `b`, at the largest its
    /// slider goes, drawn at `pace` screen points a second.
    fn stamp_at(b: &Brush, pace: f32) -> (f32, f32) {
        use procraft_engine::geom::Vec2;
        use procraft_engine::input::{Pointer, Sample};
        use procraft_engine::stroke::StrokeBuilder;
        let along = |i: i32| 20.0 + pace / 240.0 * i as f32;
        let samples: Vec<Sample> =
            (0..=60).map(|i| Sample::at(Vec2::new(along(i), 50.0), 1.0, f64::from(i) * 1000.0 / 240.0)).collect();
        // (no taper: a slow stroke is all taper)
        let mut plain = b.clone();
        for key in ["pen_taper_size", "pen_taper_opacity"] {
            plain.set_setting(key, 0.0);
        }
        let mut s = StrokeBuilder::new(plain, b.diameter(1.0), Pointer::Stylus);
        s.add(&samples);
        let off = |x: f32| (x - along(40)).abs();
        let stamps = s.finish();
        let at = stamps.iter().min_by(|a, b| off(a.center.x).total_cmp(&off(b.center.x))).unwrap();
        (at.radius * 2.0, at.alpha)
    }

    /// Clip Studio's velocity, as measured: a quick stroke is thinner and fainter (the other way
    /// about, if its curve is turned round), by as much at each pace of a hand as there.
    #[test]
    fn a_sub_tool_thins_and_fades_by_the_pens_speed_as_clip_studio_does() {
        use procraft_engine::csp::{CspBrush, CspCurve, CspDynamics, CspPen};
        let falling = [(0.0, 1.0), (1.0, 0.0)];
        let rising = [(0.0, 0.0), (1.0, 1.0)];
        let tool = |speed: Option<(f32, [(f32, f32); 2])>| {
            let driven = || CspDynamics {
                speed: speed.map(|(least, p)| CspCurve { least, points: p.into() }),
                ..Default::default()
            };
            let pen = CspPen { size: Some(driven()), flow: Some(driven()), ..Default::default() };
            csp_brush(&CspBrush { name: "Pen".into(), size: Some(40.0), pen, ..Default::default() })
        };
        let plain = tool(None);
        assert_eq!((plain.setting("speed_size"), plain.setting("speed_opacity")), (0.0, 0.0));
        // the leasts of real files' sizes and flows, and none at all
        for (least, points) in [(0.62, falling), (0.4, falling), (0.9, falling), (0.0, falling), (0.4, rising)] {
            let b = tool(Some((least, points)));
            for pace in [500.0, 1500.0, 3000.0, 4500.0, 6000.0, 7500.0] {
                // worked out apart from the reader
                let quick = (pace / 9150.0f32).powf(0.934);
                let want = least + (1.0 - least) * if points == falling { 1.0 - quick } else { quick };
                let ((size, ink), (size0, ink0)) = (stamp_at(&b, pace), stamp_at(&plain, pace));
                let (sized, inked) = (size / size0, ink / ink0);
                let near = |got: f32| (got - want).abs() < 0.19 * (1.0 - least) + 0.01;
                assert!(near(sized), "size at {pace}, least {least}: {sized} for {want}");
                assert!(near(inked), "ink at {pace}, least {least}: {inked} for {want}");
            }
        }
        // a hand held still draws the size the file says
        assert!((stamp_at(&tool(Some((0.4, falling))), 100.0).0 / stamp_at(&plain, 100.0).0 - 1.0).abs() < 1e-3);
    }

    /// Krita's speed sensor: straight up to 30 pixels a millisecond, along the preset's own curve.
    #[test]
    fn a_krita_brush_thins_or_widens_by_the_hands_speed_as_its_sensor_says() {
        use procraft_engine::geom::Vec2;
        use procraft_engine::krita::{KritaBrush, KritaSpeed, KritaTip};
        let line = |a: (f32, f32), b: (f32, f32)| Some(vec![Vec2::new(a.0, a.1), Vec2::new(b.0, b.1)]);
        let read = |speed: KritaSpeed| {
            krita_brush(&KritaBrush {
                name: "Pen".into(),
                tip: KritaTip::Round { hardness: 1.0, roundness: 1.0 },
                spacing: None,
                angle: 0.0,
                follows: false,
                turns_at_random: false,
                speckled: false,
                rotation_random: 0.0,
                rotation_per_stroke: false,
                follows_tilt: false,
                mirror: (false, false),
                scatter: None,
                color_random: [0.0; 4],
                color_per_stroke: [0.0; 4],
                ratio_random: 0.0,
                ratio_pressure: None,
                mix_pressure: None,
                size_pressure: None,
                opacity_pressure: None,
                flow_pressure: None,
                speed,
                opacity: 1.0,
                flow: 1.0,
                wash: false,
                texture: None,
                missing: Vec::new(),
                masking: None,
            })
        };
        let plain = read(KritaSpeed::default());
        // the size: a fine pen thinning to nothing at full speed (a quarter of the way at the
        // quickest of ours), and one that widens from all but nothing, as wide as chosen when quick
        let thins = read(KritaSpeed { size: line((0.0, 1.0), (1.0, 0.0)), ..Default::default() });
        let widens = read(KritaSpeed { size: line((0.0, 0.08), (0.525, 1.0)), ..Default::default() });
        for pace in [500.0, 1500.0, 3000.0, 4500.0, 6000.0, 7500.0] {
            let share = |b: &Brush| stamp_at(b, pace).0 / stamp_at(&plain, pace).0;
            let quick = pace / 30_000.0;
            assert!((share(&thins) - (1.0 - quick)).abs() < 0.06, "{pace}: {}", share(&thins));
            // its quickest here leaves 0.52, drawn by ours at the size chosen
            let want = (0.08 + 1.752 * quick) / 0.518;
            assert!((share(&widens) - want).abs() < 0.15, "{pace}: {} for {want}", share(&widens));
        }
        // the ink: both sensors at once
        let faded = line((0.0, 1.0), (1.0, 0.0));
        let fades = read(KritaSpeed { opacity: faded.clone(), flow: faded, size: None });
        for pace in [1500.0, 3000.0, 6000.0] {
            let (share, want) =
                (stamp_at(&fades, pace).1 / stamp_at(&plain, pace).1, (1.0 - pace / 30_000.0f32).powi(2));
            assert!((share - want).abs() < 0.11, "{pace}: {share} for {want}");
        }
        assert_eq!((plain.setting("speed_size"), plain.setting("speed_opacity")), (0.0, 0.0));
    }

    #[test]
    fn a_sub_tools_curve_is_joined_without_swinging_past_its_points() {
        use procraft_engine::geom::Vec2;
        // a real pen's flow: from 30 % up to 75 %, steeply in its last few hundredths (a natural
        // spline through the three swings below nothing in the middle)
        let flow = [(0.0, 0.301), (0.967, 0.62), (1.0, 0.748)];
        let ours = csp_curve(&flow, 0.0);
        let mut was = 0.0f32;
        for i in 0..=100 {
            let y = ours.eval(i as f32 / 100.0);
            assert!((0.29..=0.75).contains(&y) && y >= was - 1e-3, "{i}: {y}");
            was = y;
        }
        for (x, y) in flow {
            assert!((ours.eval(x) - y).abs() < 0.02, "{x}: {}", ours.eval(x));
        }
        // one that rises and falls back stays between its points, level where it turns
        let hump = csp_curve(&[(0.0, 0.534), (0.039, 0.62), (0.336, 0.675), (1.0, 0.552)], 0.0);
        assert!((0..=100).all(|i| (0.53..=0.68).contains(&hump.eval(i as f32 / 100.0))));
        // a gentle one keeps its own few points, for editing; scaled from what it leaves at none
        let gentle = csp_curve(&[(0.0, 0.0), (0.5, 0.4), (1.0, 1.0)], 0.5);
        assert_eq!(gentle.points(), [Vec2::new(0.0, 0.5), Vec2::new(0.5, 0.7), Vec2::new(1.0, 1.0)]);
    }

    #[test]
    fn a_sub_tools_pictures_lay_their_dark_ink_or_else_their_coverage() {
        use procraft_engine::csp::{CspBrush, CspTexture};
        let picture = |f: &dyn Fn(usize, usize) -> [u8; 4]| {
            let px: Vec<u8> = (0..16 * 16).flat_map(|i| f(i % 16, i / 16)).collect();
            crate::project::rgba_png(16, 16, &px)
        };
        // a material's ink: black, opaque in its left half, clear in its right
        let ink = picture(&|x, _| [0, 0, 0, if x < 8 { 255 } else { 0 }]);
        let texture =
            |pngs: Vec<Vec<u8>>, reverse: bool| CspTexture { pngs, density: Some(1.0), reverse, ..Default::default() };
        let c =
            CspBrush { name: "Pencil".into(), texture: Some(texture(vec![ink.clone()], false)), ..Default::default() };
        let n = TEXTURE_SIZE;
        // (a row across the middle, left and right)
        let sides = |s: &Source| (s.pixels[n * n / 2 + n / 8], s.pixels[n * n / 2 + n - n / 8]);
        // the paper lets paint through where it is dark, not where it is clear; reversed, the other way
        let (left, right) = sides(csp_brush(&c).grain.source.as_ref().unwrap());
        assert!(left > 200 && right < 50, "{left} {right}");
        let reversed = csp_brush(&CspBrush { texture: Some(texture(vec![ink.clone()], true)), ..c.clone() });
        let (left, right) = sides(reversed.grain.source.as_ref().unwrap());
        assert!(left < 50 && right > 200, "{left} {right}");
        // a tip: the dark ink, not the few faint light specks on its clear side
        let specks = picture(&|x, y| match (x < 8, (x + y) % 5 == 0) {
            (true, _) => [0, 0, 0, 255],
            (false, true) => [255, 255, 255, 14],
            (false, false) => [255, 255, 255, 0],
        });
        let tip = csp_brush(&CspBrush { tip_pngs: vec![specks], texture: None, ..c.clone() });
        let (left, right) = sides(tip.shape.source.as_ref().unwrap());
        assert!(left > 200 && right < 50, "{left} {right}");
        // light on clear has next to no dark: its coverage
        let light = picture(&|x, _| [255, 255, 255, if x < 8 { 255 } else { 0 }]);
        let tip = csp_brush(&CspBrush { tip_pngs: vec![light], texture: None, ..c.clone() });
        let (left, right) = sides(tip.shape.source.as_ref().unwrap());
        assert!(left > 200 && right < 50, "{left} {right}");
        // a picture on white (all opaque): its dark parts
        let on_white = picture(&|x, _| if x < 8 { [20, 20, 20, 255] } else { [255, 255, 255, 255] });
        let tip = csp_brush(&CspBrush { tip_pngs: vec![on_white], texture: None, ..c });
        let (left, right) = sides(tip.shape.source.as_ref().unwrap());
        assert!(left > 200 && right < 50, "{left} {right}");
    }

    #[test]
    fn a_photoshop_preset_comes_in_at_its_size_with_its_dynamics() {
        use procraft_engine::abr::{AbrBrush, AbrDynamics, AbrTip};
        let shown = |b: &Brush, key: &str| (b.setting(key) * 100.0).round();
        // a computed 10 px round, pressure on its size (down to 87%) and opacity
        let round = AbrBrush {
            name: "Hard".into(),
            tip: None,
            spacing: Some(0.09),
            angle: 129f32.to_radians(),
            roundness: Some(1.0),
            hardness: Some(1.0),
            diameter: Some(10.0),
            texture: None,
            dynamics: AbrDynamics {
                tip: true,
                size_control: 2,
                min_diameter: 0.87,
                paint: true,
                opacity_control: 2,
                ..AbrDynamics::default()
            },
            ..AbrBrush::default()
        };
        let b = abr_brush(&round);
        // a tip flatter than the app's least comes in at the least, as it is read back from our
        // own file
        let flat = abr_brush(&AbrBrush { roundness: Some(0.04), ..round.clone() });
        assert_eq!(flat.shape.roundness, LEAST_ROUNDNESS);
        // most size 33% (as the file keeps it), the least 1%
        assert_eq!(
            ((b.max_size / b.size_unit() * 100.0).round(), (b.min_size / b.size_unit() * 100.0).round()),
            (33.0, 1.0)
        );
        // pressure: size 6.5% (half of what the dynamics let go), the stylus page's opacity full
        assert!((b.setting("pressure_size") - 0.065).abs() < 1e-6);
        assert_eq!((shown(&b, "pressure_flow"), shown(&b, "pressure_opacity")), (100.0, 0.0));
        // untapered, no StreamLine, a uniformed glaze; turned the other way
        assert_eq!(
            (b.setting("pen_taper_size"), b.setting("touch_taper_size"), b.setting("streamline")),
            (0.0, 0.0, 0.0)
        );
        assert_eq!(b.setting("rendering_mode"), 1.0);
        assert!((b.shape.rotation + 129f32.to_radians()).abs() < 1e-6);
        // spacing, as the studio's control shows it: half a pixel closer than the file says, so
        // 9% at 10 px reads 13%, 7% at 35 px 16%, 7% at 12 px 11%, 1% at 35 px none, 9% at 201 px 20%
        for (spacing, diameter, reads) in
            [(0.09, 10.0, 13.0), (0.07, 35.0, 16.0), (0.07, 12.0, 11.0), (0.01, 35.0, 0.0), (0.09, 201.0, 20.0)]
        {
            let b = abr_brush(&AbrBrush { spacing: Some(spacing), diameter: Some(diameter), ..round.clone() });
            assert_eq!(shown(&b, "spacing"), reads, "{spacing} at {diameter} px");
        }
        // a sampled 165 x 91 tip at 165 px: no taller than its picture, 298%
        let tip = AbrTip { name: "Tip".into(), spacing: None, width: 165, height: 91, pixels: vec![255; 165 * 91] };
        let sampled = abr_brush(&AbrBrush {
            tip: Some(tip),
            diameter: Some(165.0),
            dynamics: AbrDynamics::default(),
            ..round.clone()
        });
        assert_eq!((sampled.max_size / sampled.size_unit() * 100.0).round(), 298.0);
        assert_eq!(sampled.setting("pressure_size"), 0.0);
        // as Kyle's charcoal: its tool's flow 76%, the flow by pressure down to 20% (61% on the
        // stylus page), size by tilt, and a texture of its own over the whole stroke in the Height
        // mode (its least depth only for a texture on each tip)
        let paper = (0..64 * 64).map(|i| (i * 7 % 251) as u8).collect();
        let kyle = abr_brush(&AbrBrush {
            texture: Some(procraft_engine::abr::AbrTexture {
                name: "Grainy".into(),
                width: 64,
                height: 64,
                pixels: paper,
                scale: Some(1.0),
                depth: Some(0.32),
                invert: false,
                min_depth: Some(0.17),
                depth_control: procraft_engine::abr::BY_TILT,
                depth_jitter: 0.0,
                brightness: 30,
                contrast: 20,
                blend: Some("Hght".into()),
                each_tip: false,
            }),
            dynamics: AbrDynamics {
                tip: true,
                size_control: 3,
                size_jitter: 0.09,
                paint: true,
                flow_control: 2,
                flow_min: 0.2,
                flow_jitter: 0.1,
                tool_flow: Some(0.76),
                ..AbrDynamics::default()
            },
            ..round
        });
        assert_eq!(
            (shown(&kyle, "flow"), shown(&kyle, "pressure_opacity"), shown(&kyle, "pressure_flow")),
            (76.0, 61.0, 0.0)
        );
        assert_eq!((shown(&kyle, "pressure_size"), shown(&kyle, "tilt_size")), (50.0, 100.0));
        assert_eq!((shown(&kyle, "jitter_size"), shown(&kyle, "jitter_opacity")), (9.0, 10.0));
        assert_eq!(kyle.setting("grain_blend") as u32, procraft_engine::document::BlendMode::Multiply.id());
        assert_eq!((shown(&kyle, "grain_brightness"), shown(&kyle, "grain_contrast")), (12.0, 20.0));
        assert_eq!((shown(&kyle, "grain_depth_min"), kyle.setting("grain_behavior")), (0.0, 1.0));
        assert!(!kyle.grain_each_stamp());
    }

    #[test]
    fn a_photoshop_texture_on_each_tip_stays_on_the_canvas_and_textures_each_stamp() {
        use procraft_engine::abr::{AbrBrush, AbrTexture, AbrTip, BY_PRESSURE};
        use procraft_engine::brush::{GRAIN_HEIGHT, GrainMode, PressureCurve};
        let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
        let tip = AbrTip { name: "Tip".into(), spacing: None, width: 40, height: 40, pixels: vec![255; 40 * 40] };
        let paper: Vec<u8> = (0..64 * 64).map(|i| (i * 7 % 251) as u8).collect();
        let texture = AbrTexture {
            name: "Rough".into(),
            width: 64,
            height: 64,
            pixels: paper,
            scale: Some(1.0),
            depth: Some(0.17),
            invert: false,
            min_depth: Some(0.05),
            depth_control: BY_PRESSURE,
            depth_jitter: 0.1,
            brightness: 50,
            contrast: 15,
            blend: Some("Hght".into()),
            each_tip: true,
        };
        let brush = |t: AbrTexture| {
            abr_brush(&AbrBrush {
                name: "Rowdy".into(),
                tip: Some(tip.clone()),
                spacing: Some(0.06),
                diameter: Some(40.0),
                texture: Some(t),
                ..AbrBrush::default()
            })
        };
        // each stamp textured as it is laid, the pattern fixed to the canvas (not moving with each
        // stamp: so close, the stamps would fill in each other's holes and leave none)
        let b = brush(texture.clone());
        assert_eq!(b.grain.mode, GrainMode::Texturized);
        assert!(b.grain_each_stamp());
        // a height ten times its depth over the twelve ours raises a stamp by, from its least
        // depth by the pressure, and at random
        assert_eq!(b.setting("grain_blend") as u32, GRAIN_HEIGHT);
        assert!(near(b.grain.depth, 10.0 * 0.17 / 12.0), "{}", b.grain.depth);
        assert!(near(b.setting("grain_depth_min"), 10.0 * 0.05 / 12.0));
        let curve = b.pressure_curves.get(PressureCurve::GrainDepth).unwrap();
        assert!(near(curve.eval(0.0), 0.0) && near(curve.eval(1.0), 1.0));
        assert!(near(b.setting("grain_depth_jitter"), 0.1));
        // the whole stroke textured: still on the canvas, its depth held, a height multiplied as
        // deep as its depth (as a height so shallow, it would leave no paint)
        let whole = brush(AbrTexture { each_tip: false, ..texture.clone() });
        assert_eq!(whole.grain.mode, GrainMode::Texturized);
        assert!(!whole.grain_each_stamp() && whole.pressure_curves.get(PressureCurve::GrainDepth).is_none());
        assert_eq!(whole.setting("grain_blend") as u32, procraft_engine::document::BlendMode::Multiply.id());
        assert!(near(whole.grain.depth, 0.17));
        // lightened before it is inverted: an inverted one darkened as far
        assert!(near(b.setting("grain_brightness"), 50.0 / 255.0));
        let inverted = brush(AbrTexture { invert: true, ..texture.clone() });
        assert!(near(inverted.setting("grain_brightness"), -50.0 / 255.0));
        // another mode as it says, as deep as it says
        let burnt = brush(AbrTexture { blend: Some("CBrn".into()), ..texture });
        assert_eq!(burnt.setting("grain_blend") as u32, procraft_engine::document::BlendMode::ColorBurn.id());
        assert!(near(burnt.grain.depth, 0.17));
    }

    #[test]
    fn a_photoshop_dual_brush_becomes_the_second_at_its_share_of_the_size() {
        use procraft_engine::abr::{AbrBrush, AbrScatter, AbrTip};
        use procraft_engine::document::BlendMode;
        let spatter = AbrTip { name: "Spatter".into(), spacing: None, width: 30, height: 30, pixels: vec![200; 900] };
        let dual = AbrBrush {
            name: "Spatter".into(),
            tip: Some(spatter),
            spacing: Some(0.25),
            diameter: Some(30.0),
            scatter: Some(AbrScatter {
                amount: 1.35,
                both_axes: false,
                control: 0,
                count: 2,
                count_jitter: 0.0,
                count_control: 0,
            }),
            ..AbrBrush::default()
        };
        let main = AbrBrush {
            name: "Conte".into(),
            hardness: Some(1.0),
            spacing: Some(0.1),
            diameter: Some(60.0),
            dual: Some(Box::new(dual)),
            dual_mode: Some("CBrn".into()),
            ..AbrBrush::default()
        };
        let b = abr_brush(&main);
        let second = b.secondary.as_deref().unwrap();
        // half the first's size, its own tip and scatter; combined by colour burn
        assert!(second.shape.source.is_some());
        assert!((second.max_size / b.max_size - 0.5).abs() < 1e-3, "{} {}", second.max_size, b.max_size);
        assert!(second.setting("jitter_lateral") > 0.0 && second.setting("jitter_linear") == 0.0);
        assert_eq!(second.shape.count, 2);
        assert_eq!(b.setting("dual_blend") as u32, BlendMode::ColorBurn.id());
        // the linear height, the hard mix
        let mode = |name: &str| {
            abr_brush(&AbrBrush { dual_mode: Some(name.into()), ..main.clone() }).setting("dual_blend") as u32
        };
        assert_eq!(mode("linearHeight"), procraft_engine::brush::GRAIN_LINEAR_HEIGHT);
        assert_eq!(mode("hardMix"), BlendMode::HardMix.id());
        // grit: a dual tip a sixtieth of the first's, thrown across the first's stroke (its
        // scatter by the first's size) farther than our jitter throws a stamp of its size: a spray,
        // a stamp as wide as it is thrown across with the tip small in its middle, as many a step
        // as fit
        let grit = AbrBrush {
            name: "Grit".into(),
            hardness: Some(1.0),
            spacing: Some(0.01),
            diameter: Some(1.5),
            scatter: Some(AbrScatter {
                amount: 1.39,
                both_axes: true,
                control: 0,
                count: 1,
                count_jitter: 0.0,
                count_control: 0,
            }),
            ..AbrBrush::default()
        };
        let dry = abr_brush(&AbrBrush { diameter: Some(98.0), dual: Some(Box::new(grit)), ..main.clone() });
        let second = dry.secondary.as_deref().unwrap();
        let stamp = 2.0 * 0.695 * 98.0 + 1.5;
        assert!((second.max_size / dry.max_size - stamp / 98.0).abs() < 1e-2, "{}", second.max_size / dry.max_size);
        assert!(second.setting("jitter_lateral") > 0.0 && second.setting("jitter_linear") > 0.0);
        assert_eq!(second.shape.count, 16);
        let pixels = &second.shape.source.as_ref().unwrap().pixels;
        let middle = TEXTURE_SIZE / 2;
        assert!(pixels[middle * TEXTURE_SIZE + middle] > 0 && pixels[(middle + 8) * TEXTURE_SIZE + middle] == 0);
    }

    #[test]
    fn a_photoshop_presets_scatter_and_jitters_come_with_it() {
        use procraft_engine::abr::{AbrBrush, AbrColor, AbrDynamics, AbrScatter, BY_PRESSURE};
        use procraft_engine::brush::PressureCurve;
        let a = AbrBrush {
            name: "Leaves".into(),
            hardness: Some(0.5),
            spacing: Some(0.25),
            diameter: Some(50.0),
            dynamics: AbrDynamics {
                tip: true,
                angle_jitter: 0.5,
                roundness_jitter: 0.8,
                min_roundness: 0.25,
                roundness_control: BY_PRESSURE,
                flip_y: true,
                ..AbrDynamics::default()
            },
            scatter: Some(AbrScatter {
                amount: 1.0,
                both_axes: true,
                control: BY_PRESSURE,
                count: 4,
                count_jitter: 0.5,
                count_control: 0,
            }),
            color: Some(AbrColor { hue: 0.05, saturation: 0.1, brightness: 0.2, background: 0.3, per_tip: true }),
            ..AbrBrush::default()
        };
        let b = abr_brush(&a);
        // turned at random half a turn's share, flattened at random down to its least and by the
        // pressure from it, mirrored top to bottom
        assert_eq!(b.shape.scatter, 0.5);
        assert!((b.setting("roundness_jitter_y") - 0.75).abs() < 1e-6);
        assert!((b.setting("pressure_roundness") - 0.75).abs() < 1e-6);
        assert_eq!((b.setting("flip_x"), b.setting("flip_y")), (0.0, 1.0));
        // thrown half a diameter either way on both axes, by the pressure; four a step, fewer at
        // random
        let thrown = jitter_control(&b, 0.5);
        assert!(thrown > 0.0);
        assert_eq!((b.setting("jitter_lateral"), b.setting("jitter_linear")), (thrown, thrown));
        assert!(b.pressure_curves.get(PressureCurve::LateralJitter).is_some());
        assert_eq!((b.shape.count, b.setting("count_jitter")), (4, 0.5));
        // its colour each stamp, the brightness either way
        assert_eq!(
            (b.setting("stamp_hue"), b.setting("stamp_lightness"), b.setting("stamp_darkness")),
            (0.05, 0.1, 0.1)
        );
        assert_eq!(b.setting("stamp_secondary"), 0.3);
        // none of it without shape dynamics on
        let plain = abr_brush(&AbrBrush { dynamics: AbrDynamics::default(), scatter: None, color: None, ..a });
        assert_eq!((plain.shape.scatter, plain.setting("roundness_jitter_y"), plain.shape.count), (0.0, 0.0, 1));
    }

    #[test]
    fn a_photoshop_presets_noise_speckles_its_soft_parts_where_no_texture_has_the_grain() {
        use procraft_engine::abr::AbrBrush;
        let a = AbrBrush {
            name: "Soft".into(),
            hardness: Some(0.0),
            diameter: Some(40.0),
            noise: true,
            ..AbrBrush::default()
        };
        let b = abr_brush(&a);
        assert!(b.grain_each_stamp());
        assert_eq!(b.setting("grain_blend") as u32, procraft_engine::brush::GRAIN_HEIGHT);
        // white noise: as many dark texels as light
        let pixels = &b.grain.source.as_ref().unwrap().pixels;
        let dark = pixels.iter().filter(|&&v| v < 128).count() as f32 / pixels.len() as f32;
        assert!((dark - 0.5).abs() < 0.02, "{dark}");
        assert!(abr_brush(&AbrBrush { noise: false, ..a }).grain.source.is_none());
    }

    #[test]
    fn a_mirrored_photoshop_tip_comes_in_mirrored() {
        use procraft_engine::abr::AbrTip;
        let t = AbrTip { name: String::new(), spacing: None, width: 3, height: 2, pixels: vec![1, 2, 3, 4, 5, 6] };
        assert_eq!(mirrored(&t, (true, false)).pixels, [3, 2, 1, 6, 5, 4]);
        assert_eq!(mirrored(&t, (false, true)).pixels, [4, 5, 6, 1, 2, 3]);
        assert_eq!(mirrored(&t, (true, true)).pixels, [6, 5, 4, 3, 2, 1]);
    }

    #[test]
    fn an_image_becomes_a_texture() {
        // a 4 × 4 grey PNG: white on the left half
        let px: Vec<u8> = (0..16).map(|i| if i % 4 < 2 { 255 } else { 0 }).collect();
        let mut png_bytes = Vec::new();
        let mut e = png::Encoder::new(&mut png_bytes, 4, 4);
        e.set_color(png::ColorType::Grayscale);
        let mut w = e.write_header().unwrap();
        w.write_image_data(&px).unwrap();
        w.finish().unwrap();
        let s = gray_texture(&png_bytes, false).unwrap();
        let n = TEXTURE_SIZE;
        assert_eq!((s.pixels[n / 2 * n + 10], s.pixels[n / 2 * n + n - 10]), (255, 0));
        // blown up smoothly: the edge between the halves fades across
        assert!((100..156).contains(&s.pixels[n / 2 * n + n / 2]), "{}", s.pixels[n / 2 * n + n / 2]);
        assert!(s.pixels[n / 2 * n + n / 2 - n / 16] > s.pixels[n / 2 * n + n / 2]);
        let inv = gray_texture(&png_bytes, true).unwrap();
        assert_eq!(inv.pixels[n / 2 * n + 10], 0);
        assert!(gray_texture(b"not an image", false).is_none());
        // our own textures go out and come back the same
        let back = gray_texture(&gray_png(&textures::grains()[3].pixels), false).unwrap();
        assert_eq!(*back.pixels, textures::grains()[3].pixels);
    }

    /// Another app's texture taken as its grey pixels is the grain it was when it was written out
    /// as a PNG and read back (which read a big picture back whole twice, #548): the same pixels,
    /// depth and scale, for pictures smaller and bigger than the grain, inverted or not; and none
    /// where it lets no paint through, or isn't the size it says.
    #[test]
    fn a_texture_taken_as_its_pixels_is_the_grain_its_picture_was() {
        // the way it was: a PNG of the pixels, read back for the grain and again for its width
        fn by_png(b: &mut Brush, (w, h): (usize, usize), pixels: &[u8], inverted: bool, depth: f32, scale: f32) {
            let png = sized_gray_png(w as u32, h as u32, pixels);
            let source = gray_texture(&png, inverted).filter(|s| s.pixels.iter().any(|&v| v > 0));
            if let Some((source, width)) = source.zip(decode_picture(&png).map(|p| p.0)) {
                b.grain.image = None;
                b.grain.source = Some(source);
                b.grain.depth = depth.clamp(0.0, 1.0);
                b.set_setting("grain_scale", width as f32 * scale / procraft_engine::studio::MAX_GRAIN_SCALE);
            }
        }
        let mut x = 0x9e37_79b9_7f4a_7c15u64;
        let mut noise = |n: usize| -> Vec<u8> {
            (0..n)
                .map(|_| {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    // (never blank, nor blank inverted: 1 to 254)
                    ((x >> 32) % 254 + 1) as u8
                })
                .collect()
        };
        let mut cases: Vec<((usize, usize), Vec<u8>)> =
            [(1, 1), (3, 5), (255, 256), (256, 256), (700, 300), (513, 2048)]
                .map(|(w, h)| ((w, h), noise(w * h)))
                .into();
        // blank either way, and pictures that aren't the size they say
        cases.extend([((64, 64), vec![0; 64 * 64]), ((64, 64), vec![255; 64 * 64])]);
        cases.extend([((0, 8), vec![]), ((8, 0), vec![]), ((8, 8), vec![9; 63]), ((8, 8), vec![9; 65])]);
        let mut grained = 0;
        for ((w, h), pixels) in &cases {
            for inverted in [false, true] {
                let (mut ours, mut was) = (Brush::round_pen(), Brush::round_pen());
                paper(&mut ours, (*w, *h), pixels, inverted, 0.7, 1.5);
                by_png(&mut was, (*w, *h), pixels, inverted, 0.7, 1.5);
                let source = |b: &Brush| b.grain.source.as_ref().map(|s| (s.id, s.pixels.to_vec()));
                assert_eq!(source(&ours), source(&was), "{w} x {h}, inverted {inverted}");
                assert_eq!(ours.setting("grain_scale"), was.setting("grain_scale"), "{w} x {h}");
                assert_eq!(ours, was, "{w} x {h}, inverted {inverted}");
                grained += usize::from(ours.grain.source.is_some());
            }
        }
        // the noise both ways, and each blank one the way it lets paint through
        assert_eq!(grained, 6 * 2 + 2);
    }

    #[test]
    fn a_brush_file_s_jpeg_is_read_as_its_image_not_taken_for_a_bad_one() {
        // a bright disc on black
        let n = 64usize;
        let disc: Vec<u8> = (0..n * n)
            .map(|i| {
                let (x, y) = ((i % n) as f32 - 31.5, (i / n) as f32 - 31.5);
                if x.hypot(y) < 20.0 { 255 } else { 0 }
            })
            .collect();
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 95)
            .encode(&disc, n as u32, n as u32, image::ExtendedColorType::L8)
            .unwrap();
        let (image, source, _) = shape_for(&Texture::Image { bytes, inverted: false });
        assert_eq!(image, None, "not the grainy disc");
        let pixels = source.unwrap().pixels;
        let at = |x: usize, y: usize| pixels[y * TEXTURE_SIZE + x];
        let half = TEXTURE_SIZE / 2;
        assert!(at(half, half) > 240 && at(4, 4) < 16, "{} {}", at(half, half), at(4, 4));
    }

    #[test]
    fn a_brush_file_s_shape_keeps_as_much_of_its_image_as_is_worth_keeping() {
        let source = Source::new(vec![0; TEXTURE_SIZE * TEXTURE_SIZE]).unwrap();
        let file = |n: usize| {
            let bytes = sized_gray_png(n as u32, n as u32, &vec![128; n * n]);
            shape_file_for(&Texture::Image { bytes, inverted: false }, Some(&source))
        };
        // no more than the brush's own image holds, none kept apart
        assert!(file(200).is_none() && file(TEXTURE_SIZE).is_none());
        // a side that isn't a power of two takes the next, as far as the most
        assert_eq!(file(400).unwrap().full.side, 512);
        assert_eq!(file(1500).unwrap().full.side, FULL_GRAIN_MOST as u32);
        assert_eq!(file(400).unwrap().source, source.id);
        // nothing without an image in the file
        let stock = Texture::Stock { name: "Acrylic-Stamp-5.png".into(), inverted: false };
        assert!(shape_file_for(&stock, Some(&source)).is_none());
    }

    #[test]
    fn a_brush_file_s_grain_keeps_its_width_and_as_much_of_its_image_as_is_worth_keeping() {
        let source = Source::new(vec![0; TEXTURE_SIZE * TEXTURE_SIZE]).unwrap();
        let file = |n: usize| {
            let bytes = sized_gray_png(n as u32, n as u32, &vec![128; n * n]);
            grain_file_for(&Texture::Image { bytes, inverted: false }, Some(&source)).unwrap()
        };
        // no more than the brush's own image holds, none kept apart
        let small = file(200);
        assert_eq!((small.width, small.full.is_none()), (200, true));
        // a side that isn't a power of two takes the next, as far as the most
        let middle = file(400);
        assert_eq!((middle.width, middle.full.unwrap().side), (400, 512));
        let large = file(1500);
        assert_eq!((large.width, large.full.unwrap().side), (1500, FULL_GRAIN_MOST as u32));
        // nothing without an image in the file
        let stock = Texture::Stock { name: "Paper".into(), inverted: false };
        assert!(grain_file_for(&stock, Some(&source)).is_none());
    }

    #[test]
    fn folder_ids_look_like_the_files_own() {
        let id = folder_id(42, 3);
        assert_eq!(id.len(), 36);
        assert_eq!(id.matches('-').count(), 4);
        assert_ne!(id, folder_id(42, 4));
    }

    /// Sharing the library as it ships on this machine's GPU (each brush's preview drawn): how long
    /// it takes, and how much of that is the previews (drawn a piece at a time, each waited for, so
    /// a weak GPU's driver never stops one), the other pictures and the file: writing the file adds
    /// little to making the pictures. Absolute numbers:
    /// `cargo test -p procraft-core --lib brush_library_export_time -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn brush_library_export_time() {
        let Ok(gpu) = procraft_gpu::Gpu::headless() else { return };
        let s = crate::CanvasSession::new(200, 200);
        {
            let mut st = s.shared.lock();
            st.window_size = (200, 200);
            st.view = Some(procraft_engine::view::View::fit((200, 200), (200, 200)));
            st.gpu = Some(gpu);
            st.ensure_canvas();
        }
        let brushes: Vec<(u32, u32, Brush)> = {
            let st = s.shared.lock();
            st.library
                .iter()
                .enumerate()
                .flat_map(|(set, entry)| {
                    entry.brushes.iter().enumerate().map(move |(i, b)| (set as u32, i as u32, b.clone()))
                })
                .collect()
        };
        // each part alone
        let started = std::time::Instant::now();
        let mut previews = std::time::Duration::ZERO;
        for (set, i, brush) in &brushes {
            if brush.thumbnail.is_none() {
                let t = std::time::Instant::now();
                std::hint::black_box(s.brush_preview(*set, *i, THUMBNAIL.0, THUMBNAIL.1));
                previews += t.elapsed();
            }
        }
        let mut pictures = std::time::Duration::ZERO;
        for (set, i, brush) in &brushes {
            let id = s.shared.lock().library[*set as usize].slots[*i as usize].id;
            let t = std::time::Instant::now();
            std::hint::black_box(s.brush_pictures(brush, id));
            pictures += t.elapsed();
        }
        let parts = started.elapsed();
        let dir = std::env::temp_dir().join(format!("procraft-library-time-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Library.brushlibrary").to_string_lossy().into_owned();
        let t = std::time::Instant::now();
        s.write_brush_library_file(path.clone(), None).unwrap();
        let written = t.elapsed();
        let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let _ = std::fs::remove_dir_all(&dir);
        let drawn = brushes.iter().filter(|(_, _, b)| b.thumbnail.is_none()).count();
        println!(
            "{} brushes ({drawn} previews drawn): previews {} ms ({:.1} ms each), all pictures {} ms \
             (parts {} ms); the library file written in {} ms, {} KB",
            brushes.len(),
            previews.as_millis(),
            previews.as_secs_f64() * 1000.0 / drawn.max(1) as f64,
            pictures.as_millis(),
            parts.as_millis(),
            written.as_millis(),
            bytes >> 10
        );
        assert!(written <= pictures * 3 / 2, "written in {written:?}, its pictures made in {pictures:?}");
    }

    /// Sharing the library as it ships after the library has shown every brush (each row's sample
    /// stroke drawn at the size the Android library draws it): the file takes the strokes the
    /// library drew and keeps (all but the oldest, past what may be kept), drawing only the rest,
    /// so it is written quicker than with none shown (its other pictures take the rest of the
    /// time). Prints both times and what the kept strokes hold. Bounds: nine in ten of the kept
    /// strokes taken, and quicker than with none shown.
    /// `cargo test -p procraft-core --lib brush_library_export_after_its_previews_were_shown -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn brush_library_export_after_its_previews_were_shown() {
        let Ok(gpu) = procraft_gpu::Gpu::headless() else { return };
        let s = crate::CanvasSession::new(200, 200);
        {
            let mut st = s.shared.lock();
            st.window_size = (200, 200);
            st.view = Some(procraft_engine::view::View::fit((200, 200), (200, 200)));
            st.gpu = Some(gpu);
            st.ensure_canvas();
        }
        let dir = std::env::temp_dir().join(format!("procraft-library-shown-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Library.brushlibrary").to_string_lossy().into_owned();
        let write = || {
            let t = std::time::Instant::now();
            s.write_brush_library_file(path.clone(), None).unwrap();
            (t.elapsed(), std::fs::read(&path).unwrap())
        };
        // none shown: every stroke drawn for the file (none kept), and nothing left kept
        let (cold, cold_file) = write();
        let drawn = s.shared.lock().drawn_previews.missed;
        s.shared.lock().drawn_previews = Default::default();
        // the library shows every brush, as its rows ask
        let brushes: Vec<(u32, u32)> = s
            .brush_library()
            .iter()
            .enumerate()
            .flat_map(|(set, entry)| (0..entry.brushes.len()).map(move |i| (set as u32, i as u32)))
            .collect();
        let t = std::time::Instant::now();
        for &(set, i) in &brushes {
            std::hint::black_box(s.brush_preview(set, i, 530, 162));
        }
        let shown = t.elapsed();
        let (kept, bytes) = s.shared.lock().drawn_previews.held();
        let (warm, warm_file) = write();
        let found = s.shared.lock().drawn_previews.found;
        let _ = std::fs::remove_dir_all(&dir);
        println!(
            "{} brushes, {drawn} strokes drawn for the file: written in {} ms with none shown; the library shown in {} ms              ({kept} strokes kept, {} KB); then written in {} ms ({found} strokes taken from those kept)",
            brushes.len(),
            cold.as_millis(),
            shown.as_millis(),
            bytes >> 10,
            warm.as_millis()
        );
        // the same file either way, but for the folders' names (made from the clock)
        assert!(
            cold_file.len().abs_diff(warm_file.len()) < cold_file.len() / 100,
            "{} against {}",
            cold_file.len(),
            warm_file.len()
        );
        assert!(found >= kept as u64 * 9 / 10, "{found} strokes taken of {kept} kept");
        assert!(warm < cold, "written in {warm:?} after the library was shown, {cold:?} before");
    }

    /// A soft blending brush as another app's file keeps it: every key that softens a stroke set
    /// away from where it starts (the opacity and the flow following the pressure on curves of
    /// their own, a soft tip, a low flow in a glaze that builds up, tapers that fade, wet mix and
    /// opacity jitter).
    fn soft_brush_file() -> Vec<u8> {
        use procraft_engine::keyed::Builder;
        use procraft_engine::plist::Value;
        let mut b = Builder::new();
        let root = b.reserve();
        let curve = |b: &mut Builder, points: &[(f32, f32)]| {
            let points: Vec<Value> = points.iter().map(|(x, y)| b.string(&format!("{{{x}, {y}}}"))).collect();
            let list = b.array(points, true);
            b.object(&["ValkyrieMagnitudinalCurve", "NSObject"], vec![("points", list)])
        };
        let mut fields = vec![
            ("name", b.string("Soft Blend")),
            ("bundledShapePath", b.string("Brush-Preset-Soft.png")),
            ("dynamicsPressureOpacityCurve", curve(&mut b, &[(0.0, 0.0), (0.5, 0.25), (1.0, 1.0)])),
            ("dynamicsPressureTransferModulationCurve", curve(&mut b, &[(0.0, 0.2), (1.0, 1.0)])),
            ("dynamicsPressureOpacityJitterCurve", curve(&mut b, &[(0.0, 1.0), (1.0, 0.0)])),
        ];
        let reals = [
            ("maxSize", 1.0),
            ("minSize", 0.0),
            ("plotSpacing", 0.04),
            ("dynamicsPressureOpacity", 1.0),
            ("dynamicsPressureSize", 0.0),
            ("dynamicsPressureOpacitySpeed", 0.0),
            ("dynamicsPressureResponse", 0.0),
            ("dynamicsPressureOpacityTransfer", 0.6),
            ("dynamicsGlazedFlow", 0.45),
            ("pencilTaperStartLength", 0.3),
            ("pencilTaperEndLength", 0.6),
            ("pencilTaperOpacity", 0.7),
            ("pencilTaperSize", 0.0),
            ("pencilTaperShape", 0.0),
            ("taperPressure", 0.0),
            ("taperStartLength", 0.1),
            ("taperEndLength", 0.2),
            ("taperOpacity", 0.4),
            ("taperSize", 0.0),
            ("dynamicsJitterOpacity", 0.25),
            ("dynamicsMix", 0.6),
            ("dynamicsLoad", 0.4),
            ("dynamicsPressureMix", 0.5),
            ("dynamicsWetAccumulation", 0.3),
            ("dynamicsMixSoftening", -0.2),
            ("minOpacity", 0.05),
            ("maxOpacity", 0.8),
        ];
        fields.extend(reals.map(|(k, v)| (k, Value::Real(v))));
        fields.extend([
            ("renderingRecursiveMixing", Value::Bool(false)),
            ("renderingMaxTransfer", Value::Bool(false)),
            ("renderingModulatedTransfer", Value::Bool(true)),
            ("taperVersion", Value::Int(1)),
        ]);
        b.fill(&root, &["SilicaBrush", "ValkyrieBrush", "NSObject"], fields);
        let mut zip = procraft_engine::zip::ZipWriter::new();
        zip.add("Brush.archive", &b.finish(root));
        zip.finish()
    }

    #[test]
    fn a_soft_brush_file_s_softening_keys_read_as_what_they_say() {
        use procraft_engine::brush::{PressureCurve, Rendering};
        let b = brush_from(&brushfile::read(&soft_brush_file()).unwrap());
        for (key, want) in [
            ("pressure_opacity", 1.0),
            ("pressure_size", 0.0),
            ("pressure_opacity_response", 0.0),
            ("pressure_flow", 0.6),
            ("flow", 0.45),
            ("rendering_mode", 3.0),
            ("pen_taper_start", 0.3),
            ("pen_taper_end", 0.6),
            ("pen_taper_opacity", 0.7),
            ("pen_taper_size", 0.0),
            ("touch_taper_start", 0.1),
            ("touch_taper_end", 0.2),
            ("touch_taper_opacity", 0.4),
            ("classic_taper", 0.0),
            ("jitter_opacity", 0.25),
            ("wet_dilution", 0.6),
            ("wet_charge", 0.4),
            ("wet_attack", 0.5),
            ("wet_pull", 0.3),
            ("wet_grade", -0.2),
            ("min_opacity", 0.05),
            ("max_opacity", 0.8),
        ] {
            let got = b.setting(key);
            assert!((got - want).abs() < 1e-4, "{key}: {got}, the file's {want}");
        }
        // a glaze that builds up by what is left (the file's modulated transfer alone)
        assert_eq!(b.rendering, Rendering::Gradual);
        // the curves: the opacity's own, the flow's (the transfer's) and the opacity jitter's
        assert!((b.opacity_curve.eval(0.5) - 0.25).abs() < 0.01, "{}", b.opacity_curve.eval(0.5));
        let curves = &b.pressure_curves;
        assert!((curves.through(PressureCurve::Flow, 0.0) - 0.2).abs() < 0.01);
        assert!((curves.at(PressureCurve::OpacityJitter, 0.0) - 1.0).abs() < 0.01);
        assert!(curves.at(PressureCurve::OpacityJitter, 1.0) < 0.01);
        assert_eq!(b.shape.image, None);
        let source = b.shape.source.unwrap();
        assert_eq!(source.stand_in_for, Some(textures::stock_key("Brush-Preset-Soft.png")));
        let n = TEXTURE_SIZE;
        assert!(source.pixels[n / 2 * n + n / 2] > source.pixels[0]);
    }

    /// A stamp's opacity under a pen pressing `p` (upright, slow, nothing fallen off) as the
    /// reference works it out for brush `b`: the flow times the pressure's share (its amount
    /// taking away along its opacity curve) through the opacity range, held to 0.01..1, to the
    /// power 2.5, times what the transfer lets through (its amount taking away along its curve).
    fn reference_stamp_alpha(b: &Brush, p: f32) -> f32 {
        use procraft_engine::brush::PressureCurve;
        let amount = b.setting("pressure_opacity");
        let c = b.opacity_curve.eval(p);
        let pressed = if amount >= 0.0 { 1.0 - amount * (1.0 - c) } else { 1.0 + amount * c };
        let (least, most) = (b.setting("min_opacity"), b.setting("max_opacity"));
        let opacity = (least + (most - least) * b.setting("flow") * pressed).clamp(0.01, 1.0).powf(2.5);
        let transfer = 1.0 - b.setting("pressure_flow") * (1.0 - b.pressure_curves.through(PressureCurve::Flow, p));
        opacity * transfer.clamp(0.0, 1.0)
    }

    /// `brush`'s stamps along a line from x 50 to 450, the pen pressing as `pressure` says at each
    /// share of the way, taken as it comes (no lag, no speed).
    fn pressed_line(brush: &Brush, pressure: impl Fn(f32) -> f32) -> Vec<procraft_engine::stroke::Stamp> {
        use procraft_engine::geom::Vec2;
        use procraft_engine::input::{Pointer, Sample};
        let samples: Vec<Sample> = (0..=200)
            .map(|i| {
                let t = i as f32 / 200.0;
                Sample::at(Vec2::new(50.0 + 400.0 * t, 100.0), pressure(t), f64::from(i) * 4.0)
            })
            .collect();
        let mut s = procraft_engine::stroke::StrokeBuilder::new(brush.clone(), 40.0, Pointer::Stylus).steady();
        s.add(&samples);
        s.finish()
    }

    #[test]
    fn a_soft_brush_s_stroke_fades_with_the_pen_as_its_file_says() {
        // pressing from nothing to fully and back: each stamp as faint as the reference's rule
        // makes it at its pressure (its random opacity jitter and wet paint aside, and no taper)
        let mut b = brush_from(&brushfile::read(&soft_brush_file()).unwrap());
        for key in ["jitter_opacity", "wet_dilution", "pen_taper_opacity"] {
            b.set_setting(key, 0.0);
        }
        let ramp = |t: f32| 1.0 - (2.0 * t - 1.0).abs();
        let stamps = pressed_line(&b, ramp);
        assert!(stamps.len() > 100, "{} stamps", stamps.len());
        let (mut worst, mut fullest) = (0.0f32, 0.0f32);
        for s in &stamps {
            let p = ramp(((s.center.x - 50.0) / 400.0).clamp(0.0, 1.0));
            let want = reference_stamp_alpha(&b, p);
            // relative to what it should be, but no finer than a ten-thousandth
            worst = worst.max((s.alpha - want).abs() / want.max(1e-4));
            fullest = fullest.max(s.alpha);
        }
        let light = reference_stamp_alpha(&b, 0.3) / reference_stamp_alpha(&b, 1.0);
        println!(
            "{} stamps: worst {:.2}% off the reference's rule; fullest {fullest:.4} (the rule's {:.4}); at a \
             third of the pressure {:.1}% of the full press's",
            stamps.len(),
            worst * 100.0,
            reference_stamp_alpha(&b, 1.0),
            light * 100.0
        );
        assert!(worst < 0.02, "{:.2}% off", worst * 100.0);
        // (the stamps lie a few pixels apart, so the fullest is a press a little short of full)
        assert!((fullest / reference_stamp_alpha(&b, 1.0) - 1.0).abs() < 0.05, "{fullest}");
        // a light press is a faint fraction of a full one: the soft brush doesn't draw like an ink pen
        assert!(light < 0.1, "{light}");
    }

    #[test]
    fn a_soft_brush_s_stroke_fades_in_and_out_by_its_taper_s_opacity() {
        // pressing fully throughout: its ends as faint as the taper's opacity says at their tips
        // (an opacity o leaves 1 - o^2.5 of the stamp where the taper hasn't grown at all)
        for o in [0.4f32, 0.7, 1.0] {
            let mut b = brush_from(&brushfile::read(&soft_brush_file()).unwrap());
            for key in ["jitter_opacity", "wet_dilution"] {
                b.set_setting(key, 0.0);
            }
            b.set_setting("pen_taper_opacity", o);
            let stamps = pressed_line(&b, |_| 1.0);
            let mid = stamps[stamps.len() / 2].alpha;
            let (first, last) = (stamps[0].alpha / mid, stamps[stamps.len() - 1].alpha / mid);
            let want = 1.0 - o.powf(2.5);
            println!(
                "taper opacity {o}: the stroke starts at {first:.3} and ends at {last:.3} of its middle (rule {want:.3})"
            );
            assert!((first - want).abs() < 0.05 && (last - want).abs() < 0.05, "{o}: {first} {last}, {want}");
            assert!((mid - reference_stamp_alpha(&b, 1.0)).abs() < 1e-3);
        }
    }

    /// #553 (imported watercolour brushes blended and showed through wrongly): every stock brush
    /// that paints wet or glazes, shared as a file and brought back, keeps every setting its file
    /// holds (the wet mix, rendering, blend modes, flow, wet and burnt edges and the rest) and its
    /// sizes, and still paints wet or glazes as it did. Two are written changed on purpose and
    /// checked by what they keep: a grain fixed to the canvas, its scale over the width of the
    /// picture written (see `as_written`), keeps its tile; our round tip, written as a picture
    /// inside a bigger square, its most size grown to match, is as wide where half covered (as
    /// `a_soft_round_brush_shared_and_brought_back_is_as_wide_and_as_soft` has it).
    #[test]
    fn wet_and_glazing_stock_brushes_shared_and_brought_back_keep_their_settings() {
        let s = CanvasSession::new(32, 32);
        let plain = Brush::round_pen().setting("rendering_mode");
        let wet: Vec<(u32, u32, Brush)> = {
            let st = s.shared.lock();
            st.library
                .iter()
                .enumerate()
                .flat_map(|(set, l)| {
                    l.brushes
                        .iter()
                        .enumerate()
                        .filter(|(_, b)| b.mixes_wet() || b.setting("rendering_mode") != plain)
                        .map(move |(i, b)| (set as u32, i as u32, b.clone()))
                })
                .collect()
        };
        assert!(wet.len() > 20, "{} wet or glazing stock brushes", wet.len());
        // every one shared before any comes back: the first brought back makes the "Imported" set
        // at the top of the library, moving the stock sets down one
        let files: Vec<(&Brush, Vec<u8>)> = wet
            .iter()
            .map(|(set, index, was)| {
                let file = s.brush_as_file(*set, *index);
                (was, file.unwrap_or_else(|| panic!("{} (set {set}, brush {index}) not shared", was.name)))
            })
            .collect();
        let (mut off, mut rounds, mut tiles) = (Vec::new(), Vec::new(), 0);
        for (was, file) in files {
            let keys = brushfile::read(&file).unwrap_or_else(|| panic!("{}'s file not read", was.name)).settings;
            let back_set = s
                .import_any_brushes(file, Some("Wet.brush".into()), 0)
                .unwrap_or_else(|| panic!("{} not brought back", was.name));
            let back = s.shared.lock().library[back_set as usize].brushes[0].clone();
            let tiled = was.grain.mode == GrainMode::Texturized && was.grain_file_now().is_some();
            for (key, _) in &keys {
                let (a, b) = (was.setting(key), back.setting(key));
                if (a - b).abs() > 2e-3 && !(tiled && key == "grain_scale") {
                    off.push(format!("{}: {key} {a} -> {b}", was.name));
                }
            }
            if tiled {
                let (a, b) = (was.grain_tile(), back.grain_tile());
                tiles += 1;
                if (a - b).abs() > a * 1e-2 {
                    off.push(format!("{}: grain tile {a} -> {b} px", was.name));
                }
            }
            let (was_width, back_width) = if was.round_tip() {
                // where its stamp is half covered, at its most size: the round tip's edge fades
                // from its hardness's share of its radius out; brought back, the picture's middle row
                let n = TEXTURE_SIZE;
                let covered = back.shape.source.as_ref().map_or(0.0, |source| {
                    let pixels = source.pixels.to_vec();
                    pixels.get(n * (n / 2)..n * (n / 2 + 1)).map_or(0, |row| row.iter().filter(|&&v| v >= 128).count())
                        as f32
                        / n as f32
                });
                rounds.push(format!("{} {:.3}", was.name, back.biggest() / was.biggest()));
                (was.biggest() * (1.0 + was.hardness) / 2.0, back.biggest() * covered)
            } else {
                (was.biggest(), back.biggest())
            };
            let tolerance = if was.round_tip() { 3e-2 } else { 1e-3 };
            if (was_width - back_width).abs() > was_width * tolerance
                || was.mixes_wet() != back.mixes_wet()
                || was.laid_in_place() != back.laid_in_place()
            {
                off.push(format!(
                    "{}: width {was_width} -> {back_width} px, wet {} -> {}, in place {} -> {}",
                    was.name,
                    was.mixes_wet(),
                    back.mixes_wet(),
                    was.laid_in_place(),
                    back.laid_in_place()
                ));
            }
        }
        println!(
            "{} wet or glazing stock brushes shared and brought back ({tiles} with grains fixed to the canvas, round tips' \
             most sizes grown: {}); {} changes",
            wet.len(),
            rounds.join(", "),
            off.len()
        );
        assert!(off.is_empty(), "{}", off.join("\n"));
    }

    #[test]
    fn a_soft_round_brush_shared_and_brought_back_is_as_wide_and_as_soft() {
        // a stock brush drawn with our round tip at a medium hardness: its file's shape is that
        // tip drawn as a stock tip is, as big a share of the stamp's square as the sizes in files
        // go by, so that brought back (here, or in the other app) its stamp is as wide
        let s = CanvasSession::new(32, 32);
        let (set, index, was) = {
            let st = s.shared.lock();
            st.library
                .iter()
                .enumerate()
                .find_map(|(set, l)| {
                    let i =
                        l.brushes.iter().position(|b| b.round_tip() && b.hardness < 0.8 && b.secondary.is_none())?;
                    Some((set, i, l.brushes[i].clone()))
                })
                .expect("a stock brush with a soft round tip")
        };
        let file = s.brush_as_file(set as u32, index as u32).unwrap();
        let back_set = s.import_any_brushes(file, Some("Round.brush".into()), 0).unwrap();
        let back = s.shared.lock().library[back_set as usize].brushes[0].clone();
        // the width at which its stamp is half covered, at its most size: the round tip's edge fades
        // from its hardness's share of its radius out
        let was_half = was.biggest() * (1.0 + was.hardness) / 2.0;
        let pixels = back.shape.source.as_ref().expect("the tip as a picture").pixels.to_vec();
        let n = TEXTURE_SIZE;
        let covered = pixels[n * (n / 2)..n * (n / 2 + 1)].iter().filter(|&&v| v >= 128).count() as f32 / n as f32;
        let back_half = back.biggest() * covered;
        println!(
            "{}: half covered across {was_half:.1} px, brought back {back_half:.1} px ({:.3} times)",
            was.name,
            back_half / was_half
        );
        assert!((back_half / was_half - 1.0).abs() < 0.02, "{back_half} against {was_half}");
    }

    /// ibisPaint brushes' QR codes users shared, as their bytes (base64). "Sketch Pencil", 14.0.2:
    /// thinning to nothing and fading at its end, half opaque, its pressure on its opacity half.
    const IBIS_SKETCH_PENCIL: &str = "SVBCWgACIuJjZGBiYmBgjGcAkgwM6kJA4qijWlqa0wcGBrsdgW9AovYNDAw2yte5QGxbnzNn7YH0CgUhWRANk0cG6HxiALoeu5kzZwEpgQ0vLM0yj96+0vIlxGHipyo3kNhSfwbHlQ+jWflVjyR/vF3iycAbnJ1akpyhEJCal5yZA9L+Hwjsoc51WIDVRkxj0MB+/xhN24fu6yA8JhQH2hsk+YEEYU5Hcj42MaB7/s0EAA==";
    /// "XD Line", 10.1.0: no ends, no pressure.
    const IBIS_XD_LINE: &str = "SVBCWgABhwRjZGBiYmBglGUAkgwM2tJAgsXhAAOD4wIGBvsGVAwCNsrXuUDsFQoCogw4AEwtKQBdjwOEL7DUn8Fx5cNoVn7VI8kfb5d4YhVjj3BR8MnMSwXp+A8E9kDa1ufMWYcFWO3CZihe8P//v9sA";
    /// "manga lineart (pen pressure)", 14.1.0: its thickness by pressure, thinner when fast.
    const IBIS_MANGA_LINEART: &str = "SVBCWgACI0RjZGBiYmBgnMgAJBkY1EVBpMNmY2PHBQxw4ADFzpYMDDbK17nsGxgYXigIyILkQGx0gE0MHeznOXMWnx4HCCXwwfYL70wJx3BB2XnXthf8XAgSW+rP4LjyYTQrv+qR5I+3SzwZ5HMT89ITFXIy81ITi0oUNApS8xQKilKLi0uLUjUfzVkBMuk/ENgDaVufM2cdFjBgA5gGo3tMcuYsBI8JRc4uSmYNTBDkGSQPYRPD4IPNOHPmLAhD3PsvHQA=";
    /// "Scattered Flowers", 13.1.9: scattered far.
    const IBIS_FLOWERS: &str = "SVBCWgAB/D1jZGBiYmBgdGEAkgwM6slA4pJjtLGxswkDg30DKnbawsBgyyq3A8ReoSAky4ADgOQdplQ9xCWPSw8WvsCGF5ZmmUdvX2n5EuIw8VOVG0hsqT+D48qH0az8qkeSP94u8WSQC05OLClJLUpNUXDLyS9PLSpWeLtg39tdK94u2PN2zx6QQf+BwB5I2/qcOeuwAKsTMM1FA/v5YzSRuCgutjdI8vv//98WAA==";
    /// A brush keeping its base brush's name, 14.0.0: fading in and out.
    const IBIS_NAMELESS: &str = "SVBCWgACIuBjZGBiYmBgDGAAkgwM6oJAQsdxAQOD0wcGBvsGCLZRvs4Fwk5bGBjsfM6ctZecOWuFAgNILVyNPQMCgPikAnQ9UL7AUxNfPwaxxK9n197YFt2kHQQSW+rP4LjyYTQrv+qR5I+3SzxBCv8DAcgNtkD3OSzAagVWfbgBEwrPLrPiKkwQ5mdkhWhiQPf8WwEA";

    fn ibis_code(base64: &str) -> Vec<u8> {
        procraft_engine::base64::decode(base64).unwrap()
    }

    fn ibis(base64: &str) -> Brush {
        ibis_brush(&procraft_engine::ibis::read_code(&ibis_code(base64)).unwrap())
    }

    /// A picture of `codes` side by side, each 4 pixels a module, black on a white ground with room
    /// around them: its width, height and grey pixels.
    fn ibis_picture(codes: &[&[u8]]) -> (u32, u32, Vec<u8>) {
        let drawn: Vec<qrcode::QrCode> =
            codes.iter().map(|c| qrcode::QrCode::with_error_correction_level(c, qrcode::EcLevel::M).unwrap()).collect();
        let (scale, margin) = (4, 16);
        let side = drawn.iter().map(|q| q.width()).max().unwrap() * scale;
        let (w, h) = (margin + drawn.len() * (side + margin), side + 2 * margin);
        let mut pixels = vec![255u8; w * h];
        for (k, q) in drawn.iter().enumerate() {
            let left = margin + k * (side + margin);
            for y in 0..q.width() * scale {
                for x in 0..q.width() * scale {
                    if q[(x / scale, y / scale)] == qrcode::Color::Dark {
                        pixels[(margin + y) * w + left + x] = 0;
                    }
                }
            }
        }
        (w as u32, h as u32, pixels)
    }

    fn set_of(read: Option<ReadBrushes>) -> (String, Vec<String>) {
        match read {
            Some(ReadBrushes::Set { name, brushes, .. }) => (name, brushes.into_iter().map(|b| b.name).collect()),
            _ => panic!("not a set"),
        }
    }

    #[test]
    fn a_picture_of_ibis_brushes_codes_comes_in_as_a_set_of_them() {
        let (sketch, manga) = (ibis_code(IBIS_SKETCH_PENCIL), ibis_code(IBIS_MANGA_LINEART));
        let (w, h, grey) = ibis_picture(&[&sketch, &manga]);
        let named = ["Sketch Pencil", "manga lineart (pen pressure)\u{2728}"];
        // a PNG, by any name
        let png = sized_gray_png(w, h, &grey);
        assert_eq!(
            set_of(read_any_brushes(&png, Some("shared.png".into()))),
            ("shared".to_owned(), named.map(String::from).to_vec())
        );
        assert_eq!(set_of(read_any_brushes(&png, None)).1, named);
        // in colour, its ground see-through (and black where it is)
        let mut rgba = Vec::new();
        let mut encoder = png::Encoder::new(&mut rgba, w, h);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let clear: Vec<u8> =
            grey.iter().flat_map(|&v| if v < 128 { [30, 20, 60, 255] } else { [0, 0, 0, 0] }).collect();
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&clear).unwrap();
        writer.finish().unwrap();
        assert_eq!(set_of(read_any_brushes(&rgba, Some("clear.png".into()))).1, named);
        // a JPEG, as a photo is sent
        let mut jpeg = Vec::new();
        let rgb: Vec<u8> = grey.iter().flat_map(|&v| [v, v, v]).collect();
        image::ImageEncoder::write_image(
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 70),
            &rgb,
            w,
            h,
            image::ExtendedColorType::Rgb8,
        )
        .unwrap();
        assert_eq!(set_of(read_any_brushes(&jpeg, Some("photo.jpg".into()))).1, named);
    }

    /// A picture of brush codes saved from the web or sent on as a WebP, a GIF or a BMP comes in as
    /// a PNG does, and plugins' engines decode it as the app does; a photo of a kind the app reads
    /// no codes in (HEIC) says so, and how to bring it in (#572).
    #[test]
    fn a_picture_saved_from_the_web_comes_in_and_one_the_app_cant_read_says_so() {
        let (sketch, manga) = (ibis_code(IBIS_SKETCH_PENCIL), ibis_code(IBIS_MANGA_LINEART));
        let (w, h, grey) = ibis_picture(&[&sketch, &manga]);
        let named = ["Sketch Pencil", "manga lineart (pen pressure)\u{2728}"];
        let rgb: Vec<u8> = grey.iter().flat_map(|&v| [v, v, v]).collect();
        for (format, name) in [
            (image::ImageFormat::WebP, "saved.webp"),
            (image::ImageFormat::Gif, "sent.gif"),
            (image::ImageFormat::Bmp, "old.bmp"),
        ] {
            let mut bytes = std::io::Cursor::new(Vec::new());
            image::RgbImage::from_raw(w, h, rgb.clone()).unwrap().write_to(&mut bytes, format).unwrap();
            let bytes = bytes.into_inner();
            assert_eq!(set_of(read_any_brushes(&bytes, Some(name.into()))).1, named, "{name}");
            // the plugins' engines decode it as the app does
            let (dw, dh, rgba) = crate::plugin_commands::decoded_image(&bytes).unwrap();
            assert_eq!((dw, dh, rgba.len()), (w, h, (w * h * 4) as usize), "{name}");
        }
        // a phone's HEIC photo: no codes read in it, and it says what to do
        let dir = std::env::temp_dir().join(format!("procraft-heic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let photo = dir.join("photo.heic");
        std::fs::write(&photo, b"\x00\x00\x00\x18ftypheic\x00\x00\x00\x00mif1heic\x00\x00\x00\x00").unwrap();
        let reading = BrushFileReading::default();
        assert!(read_brushes_from(&photo, Some("photo.heic".into()), &reading).is_none());
        assert_eq!(reading.notice().as_deref(), Some(UNREAD_PICTURE));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// With `IBIS_CORPUS=<folder>`: pictures of brush QR codes people shared, kept outside the
    /// repository, and its `counts.tsv` (a picture's file name, a tab, how many brushes it brings, a
    /// line each). Each picture is read as an import reads it, and none may bring fewer brushes than
    /// it says; what each brings, and how many codes it shows that couldn't be read, is printed.
    #[test]
    fn shared_pictures_bring_their_brushes() {
        let Some(dir) = std::env::var_os("IBIS_CORPUS").map(std::path::PathBuf::from) else { return };
        let counts = std::fs::read_to_string(dir.join("counts.tsv")).unwrap();
        let (mut want, mut got, mut short) = (0, 0, Vec::new());
        for line in counts.lines() {
            let mut fields = line.split('\t');
            let (Some(name), Some(n)) = (fields.next(), fields.next().and_then(|n| n.trim().parse::<usize>().ok()))
            else {
                continue;
            };
            let bytes = std::fs::read(dir.join(name)).unwrap();
            let (read, said) = match ibis_brushes(&bytes) {
                Ok((brushes, _, missed)) => (brushes.len(), missed),
                Err(why) => (0, why),
            };
            println!("{name}\t{read} of {n}\t{}", said.unwrap_or_default());
            want += n;
            got += read.min(n);
            if read < n {
                short.push(format!("{name}: {read} of {n}"));
            }
        }
        println!("shared pictures: {got} of {want} brushes");
        assert!(short.is_empty(), "{short:?}");
    }

    #[test]
    fn a_picture_without_ibis_brushes_codes_brings_none() {
        let white = sized_gray_png(64, 64, &[255; 64 * 64]);
        assert!(read_any_brushes(&white, Some("white.png".into())).is_none());
        // a code of something else
        let (w, h, grey) = ibis_picture(&[b"https://example.com/"]);
        assert!(read_any_brushes(&sized_gray_png(w, h, &grey), Some("link.png".into())).is_none());
    }

    #[test]
    fn an_ibis_brush_starts_at_its_thickness_and_opacity_and_tapers_as_far_as_its_ends_go() {
        let b = ibis(IBIS_SKETCH_PENCIL);
        assert_eq!(b.name, "Sketch Pencil");
        assert!(b.round_tip());
        let [size, opacity] = b.sliders[0].unwrap();
        assert!((b.diameter(size) - 10.4).abs() < 0.01, "{}", b.diameter(size));
        // fully opaque, each stamp at half (its pattern's opacity)
        assert!((b.opacity(opacity) - 1.0).abs() < 1e-4);
        assert!((b.flow - 0.5).abs() < 1e-4);
        assert!((b.min_size - 0.3).abs() < 1e-4 && b.max_size <= 120.0);
        assert!((b.spacing - Brush::spacing_within_reach(0.05)).abs() < 1e-6);
        // thinning to 36% at its start and to nothing at its end, fading to 1% there: both ends
        // thin and fade as far as the end that goes furthest, over our pen's lengths
        let pen = Brush::round_pen();
        for (t, own) in [(&b.pen_taper, &pen.pen_taper), (&b.touch_taper, &pen.touch_taper)] {
            assert_eq!((t.start, t.end), (own.start, own.end));
            assert!((t.size - 1.0).abs() < 1e-6 && (t.opacity - 0.99).abs() < 1e-4);
        }
        // its thickness half by pressure, its opacity not
        assert!((b.pressure_size - 0.5).abs() < 1e-6);
        assert_eq!(b.pressure_opacity, 0.0);

        // a brush as thick and opaque at its ends as in its middle has no taper
        let b = ibis(IBIS_XD_LINE);
        let [size, _] = b.sliders[0].unwrap();
        assert!((b.diameter(size) - 6.0).abs() < 0.01 && (b.min_size - IBIS_LEAST_DAB).abs() < 1e-4);
        assert_eq!((b.pen_taper.start, b.pen_taper.end, b.touch_taper.start, b.touch_taper.end), (0.0, 0.0, 0.0, 0.0));
        assert_eq!((b.pressure_size, b.pressure_opacity), (0.0, 0.0));

        // one that only fades in and out keeps its thickness at its ends
        let b = ibis(IBIS_NAMELESS);
        assert_eq!(b.name, "Untitled Brush");
        assert_eq!(b.pen_taper.size, 0.0);
        assert!((b.pen_taper.opacity - 0.99).abs() < 1e-4 && b.pen_taper.start > 0.0 && b.pen_taper.end > 0.0);
    }

    /// Pressure leaves 1 - k (1 - p) of an ibisPaint brush's thickness and opacity, k up to 2, as its
    /// app does: a part of it by pressure keeps the rest at a light touch (its opacity came in as
    /// little as a third of it), and past full nothing is left below 1 - 1/k. Its curves count only
    /// where they are switched on.
    #[test]
    fn an_ibis_brush_thins_and_fades_by_pressure_as_its_app_does() {
        use procraft_engine::brush::FLOW_POWER;
        use procraft_engine::geom::Vec2;
        let mut i = procraft_engine::ibis::read_code(&ibis_code(IBIS_XD_LINE)).unwrap();
        i.pattern_opacity = 1.0;
        let bent = vec![Vec2::new(0.0, 0.0), Vec2::new(0.5, 0.2), Vec2::new(1.0, 1.0)];
        for (curves, on) in [(false, 0), (true, 0), (true, IBIS_THICKNESS_CURVE | IBIS_OPACITY_CURVE)] {
            i.curves = if curves { vec![bent.clone(); 2] } else { Vec::new() };
            i.switches_b = (i.switches_b & !(IBIS_THICKNESS_CURVE | IBIS_OPACITY_CURVE)) | on;
            let through = Curve::new(&bent);
            for k in [0.25_f32, 0.5, 1.0, 1.5, 2.0] {
                (i.pressure_thickness, i.pressure_opacity) = (k, k);
                let b = ibis_brush(&i);
                let mut said = format!("k {k}, curves {}:", if on != 0 { "on" } else { "off" });
                for p in [0.0, 0.02, 0.05, 0.1, 0.25, 0.4, 0.5, 0.75, 1.0_f32] {
                    let c = if on != 0 { through.eval(p) } else { p };
                    let want = (1.0 - k * (1.0 - c)).max(0.0);
                    let (size, opacity) = b.pressure_factors(p);
                    let laid = opacity.max(0.0).powf(FLOW_POWER);
                    said += &format!(" {p}: {size:.3} {laid:.3} ({want:.3})");
                    assert!((size - want).abs() < 0.015, "k {k} pressed {p}: {size} of its thickness, not {want}");
                    assert!((laid - want).abs() < 0.015, "k {k} pressed {p}: {laid} of its opacity, not {want}");
                }
                println!("{said}");
            }
        }
    }

    #[test]
    fn an_ibis_brush_follows_pressure_and_speed_and_scatters_as_its_code_says() {
        let b = ibis(IBIS_MANGA_LINEART);
        assert_eq!((b.pressure_size, b.pressure_opacity), (0.0, 1.0));
        // thinner when faster
        assert!((b.setting("speed_size") - 0.55).abs() < 1e-4);
        assert_eq!(b.setting("speed_straight"), 1.0);
        assert_eq!([b.setting("speed_from"), b.setting("speed_full")], IBIS_SPEED);
        assert_eq!(b.setting("jitter_lateral"), 0.0);

        let b = ibis(IBIS_FLOWERS);
        assert!(b.setting("jitter_lateral") > 0.5, "{}", b.setting("jitter_lateral"));
        assert_eq!(b.setting("jitter_lateral"), b.setting("jitter_linear"));
        assert_eq!(b.setting("speed_size"), 0.0);
        assert_eq!(b.setting("speed_straight"), 0.0);
    }

    /// A code's speed on opacity comes too (it was left out), either way round and no further than
    /// its app's settings go; and a brush whose size slider starts where it stands thins below that.
    #[test]
    fn an_ibis_brush_fades_by_speed_and_thins_below_its_slider_s_least() {
        let mut i = procraft_engine::ibis::read_code(&ibis_code(IBIS_XD_LINE)).unwrap();
        (i.speed_thickness, i.speed_opacity) = (0.0, -1.04);
        let b = ibis_brush(&i);
        assert!((b.setting("speed_opacity") - 1.04).abs() < 1e-4, "{}", b.setting("speed_opacity"));
        assert_eq!((b.setting("speed_size"), b.setting("speed_straight")), (0.0, 1.0));
        (i.speed_thickness, i.speed_opacity) = (-5.0, 1.5);
        let b = ibis_brush(&i);
        assert_eq!((b.setting("speed_size"), b.setting("speed_opacity")), (2.0, -1.5));
        (i.thickness, i.min_thickness) = (1.0, 1.0);
        let b = ibis_brush(&i);
        let [size, _] = b.sliders[0].unwrap();
        assert!((b.diameter(size) - 1.0).abs() < 0.01 && b.min_size < 0.5, "{} {}", b.diameter(size), b.min_size);
    }

    /// A quick zigzag (three legs in 0.2 s each, still at its ends and turns; the middle one 233
    /// screen points long, 1830 points a second at its quickest) by a brush of a code whose thickness
    /// (-50 %) and opacity (-100 %) fall with speed: at the middle leg's middle it thins and fades as its app's rule
    /// says, zoomed out and in, at 60, 120 and 240 samples a second, 8 px across and 1 px at its
    /// slider's least (which drew one even line). With `SPEED_DYN_OUT` naming a folder, their
    /// pictures (stamps laid by this test).
    #[test]
    fn an_ibis_brush_s_quick_zigzag_thins_and_fades_where_the_hand_is_quick() {
        use procraft_engine::geom::Vec2;
        use procraft_engine::input::{Pointer, Sample};
        use procraft_engine::stroke::StrokeBuilder;
        let corners = [(40.0_f32, 40.0_f32), (252.0, 252.0), (120.0, 60.0), (332.0, 272.0)];
        // its app at the middle of the middle leg, where the hand is at its quickest there: the
        // leg's length times pi over twice its time, and g = (that - 500) / 2000
        let quickest = (corners[2].0 - corners[1].0).hypot(corners[2].1 - corners[1].1) * std::f32::consts::PI / 0.4;
        let g = (quickest - 500.0) / 2000.0;
        let mut off = Vec::new();
        for across in [8.0_f32, 1.0] {
            let mut i = procraft_engine::ibis::read_code(&ibis_code(IBIS_XD_LINE)).unwrap();
            (i.thickness, i.min_thickness, i.opacity, i.pattern_opacity) = (across, 1.0, 1.0, 1.0);
            (i.speed_thickness, i.speed_opacity, i.pressure_thickness, i.pressure_opacity) = (-0.5, -1.0, 0.0, 0.0);
            let b = ibis_brush(&i);
            let [size, _] = b.sliders[0].unwrap();
            for (seen, rate) in [(0.5_f32, 240.0_f64), (0.5, 120.0), (0.5, 60.0), (0.125, 240.0), (2.0, 240.0)] {
                let per_leg = (rate * 0.2) as usize;
                let samples: Vec<Sample> = (0..=3 * per_leg)
                    .map(|n| {
                        let leg = (n / per_leg).min(2);
                        let along =
                            (1.0 - (std::f32::consts::PI * (n - leg * per_leg) as f32 / per_leg as f32).cos()) / 2.0;
                        let (a, c) = (corners[leg], corners[leg + 1]);
                        let at = Vec2::new(a.0 + (c.0 - a.0) * along, a.1 + (c.1 - a.1) * along);
                        Sample::at(Vec2::new(at.x / seen, at.y / seen), 1.0, n as f64 * 1000.0 / rate)
                    })
                    .collect();
                let mut s = StrokeBuilder::new(b.clone(), b.diameter(size), Pointer::Stylus).seen_at(seen);
                s.add(&samples);
                let stamps = s.finish();
                // the stamp nearest a place given in screen points: how thick and how opaque it is
                let near = |x: f32, y: f32| {
                    let d = |c: Vec2| (c.x * seen - x).hypot(c.y * seen - y);
                    let st = stamps.iter().min_by(|p, q| d(p.center).total_cmp(&d(q.center))).unwrap();
                    (st.radius * 2.0, st.alpha)
                };
                let (turn, quick) = (near(252.0, 252.0), near(186.0, 156.0));
                let (thick, opaque) = (quick.0 / turn.0, quick.1 / turn.1);
                println!(
                    "{across} px, seen {seen} at {rate}/s: turn {turn:?}, quick {quick:?}: {thick:.3} of the thickness (its app {:.3}), {opaque:.3} of the opacity ({:.3})",
                    1.0 - 0.5 * g,
                    1.0 - g
                );
                // (a 1 px dab thins towards its least, 0.3 px: its share of 1 px doesn't say how far;
                // at 60 samples a second a leg is 12 samples, and the one nearest a turn isn't at rest)
                let bound = if rate < 100.0 { 0.1 } else { 0.06 };
                let thins = across <= 1.0 || (thick - (1.0 - 0.5 * g)).abs() < bound;
                if !thins || (opaque - (1.0 - g)).abs() > bound {
                    off.push(format!(
                        "{across} px, seen {seen} at {rate}/s: {thick} of the thickness, {opaque} of the opacity"
                    ));
                }
                if let (Ok(dir), true) = (std::env::var("SPEED_DYN_OUT"), rate == 240.0) {
                    let (w, h) = ((372.0 / seen) as usize, (312.0 / seen) as usize);
                    let mut ink = vec![0.0_f32; w * h];
                    for st in &stamps {
                        let r = st.radius.max(0.01);
                        let (x0, x1) =
                            ((st.center.x - r - 1.0).floor() as isize, (st.center.x + r + 1.0).ceil() as isize);
                        let (y0, y1) =
                            ((st.center.y - r - 1.0).floor() as isize, (st.center.y + r + 1.0).ceil() as isize);
                        for y in y0.max(0)..y1.min(h as isize) {
                            for x in x0.max(0)..x1.min(w as isize) {
                                // how much of the pixel the stamp covers, at 4 by 4 places in it
                                let inside = (0..16)
                                    .filter(|k| {
                                        let px = x as f32 + (k % 4) as f32 / 4.0 + 0.125;
                                        let py = y as f32 + (k / 4) as f32 / 4.0 + 0.125;
                                        (px - st.center.x).hypot(py - st.center.y) <= r
                                    })
                                    .count();
                                let at = y as usize * w + x as usize;
                                ink[at] += (1.0 - ink[at]) * st.alpha * inside as f32 / 16.0;
                            }
                        }
                    }
                    let grey: Vec<u8> = ink.iter().map(|a| (255.0 * (1.0 - a)).round() as u8).collect();
                    let which = if across > 1.0 { "-8px" } else { "" };
                    let name = format!("{dir}/builtin-zigzag{which}-seen{seen}.png");
                    std::fs::write(name, sized_gray_png(w as u32, h as u32, &grey)).unwrap();
                }
            }
        }
        assert!(off.is_empty(), "off its app's rule: {off:#?}");
    }

    #[test]
    fn a_picture_without_codes_read_says_so_and_another_file_says_nothing() {
        let dir = std::env::temp_dir().join(format!("procraft-no-codes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (white, text) = (dir.join("white.png"), dir.join("words.txt"));
        std::fs::write(&white, sized_gray_png(64, 64, &[255; 64 * 64])).unwrap();
        std::fs::write(&text, b"no brushes here").unwrap();
        let reading = BrushFileReading::default();
        assert!(read_brushes_from(&white, Some("white.png".into()), &reading).is_none());
        assert_eq!(reading.notice().as_deref(), Some(NO_QR_CODES));
        // the next file read starts with nothing said
        assert!(read_brushes_from(&text, Some("words.txt".into()), &reading).is_none());
        assert_eq!(reading.notice(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `picture` (as [`ibis_picture`] draws it) with code `k`'s middle blacked out, a band 14 modules
    /// high right across it: its corner marks still show, but it can't be read.
    fn ibis_blotted((w, h, mut grey): (u32, u32, Vec<u8>), codes: &[&[u8]], k: usize) -> (u32, u32, Vec<u8>) {
        let (scale, margin) = (4, 16);
        let width = |c: &[u8]| qrcode::QrCode::with_error_correction_level(c, qrcode::EcLevel::M).unwrap().width();
        let side = codes.iter().map(|c| width(c)).max().unwrap() * scale;
        let n = width(codes[k]);
        let left = margin + k * (side + margin);
        for y in margin + (n / 2 - 7) * scale..margin + (n / 2 + 7) * scale {
            grey[y * w as usize + left..y * w as usize + left + n * scale].fill(0);
        }
        (w, h, grey)
    }

    /// A picture's QR codes that don't come in as brushes say why, plainly (#572): a code of
    /// something else (a link) isn't a brush's; a code whose corner marks show but that can't be
    /// read couldn't be read; and beside brushes that came in, such a code is said after them.
    #[test]
    fn a_picture_says_why_a_code_in_it_didnt_come_in_as_a_brush() {
        let dir = std::env::temp_dir().join(format!("procraft-why-codes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let said = |name: &str, (w, h, grey): (u32, u32, Vec<u8>)| {
            let path = dir.join(name);
            std::fs::write(&path, sized_gray_png(w, h, &grey)).unwrap();
            let reading = BrushFileReading::default();
            let read = read_brushes_from(&path, Some(name.into()), &reading)
                .map(|read| BrushEngines::of(None).make_following(read, &reading));
            (read.map(|read| set_of(Some(read)).1), reading.notice())
        };
        let link: &[u8] = b"https://example.com/";
        assert_eq!(
            said("link.png", ibis_picture(&[link])),
            (None, Some("The QR code in this picture isn't a brush QR code.".to_owned()))
        );
        let palette: &[u8] = b"IPCP\x00\x02";
        assert_eq!(
            said("two.png", ibis_picture(&[link, palette])),
            (None, Some("The QR codes in this picture aren't brush QR codes.".to_owned()))
        );
        let (xd, sketch) = (ibis_code(IBIS_XD_LINE), ibis_code(IBIS_SKETCH_PENCIL));
        let one: [&[u8]; 1] = [&sketch];
        assert_eq!(
            said("blotted.png", ibis_blotted(ibis_picture(&one), &one, 0)),
            (
                None,
                Some(
                    "This picture shows a QR code that couldn't be read. Try a sharper, larger picture of it."
                        .to_owned()
                )
            )
        );
        let two: [&[u8]; 2] = [&xd, &sketch];
        assert_eq!(
            said("one-blotted.png", ibis_blotted(ibis_picture(&two), &two, 1)),
            (
                Some(vec!["XD Line".to_owned()]),
                Some(
                    "The built-in reader drew this brush on a round tip of its own. \
                     Turn on ibisPaint brushes in Actions › Plugins to use their original settings. \
                     1 more QR code in this picture couldn't be read. Try a sharper, larger picture of it."
                        .to_owned()
                )
            )
        );
        // and a picture whose codes all come in says nothing of the kind
        let (names, notice) = said("both.png", ibis_picture(&two));
        assert_eq!(names, Some(vec!["XD Line".to_owned(), "Sketch Pencil".to_owned()]));
        assert!(!notice.unwrap_or_default().contains("couldn't be read"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_an_ibis_brush_uses_that_our_engine_leaves_out_is_said_once_for_a_picture() {
        use procraft_engine::ibis::IbisKind;
        let plain = procraft_engine::ibis::read_code(&ibis_code(IBIS_XD_LINE)).unwrap();
        assert_eq!(ibis_left_out(&plain), Vec::<&str>::new());
        let moved = |f: &dyn Fn(&mut procraft_engine::ibis::IbisBrush)| {
            let mut i = plain.clone();
            f(&mut i);
            ibis_left_out(&i)
        };
        assert_eq!(moved(&|i| i.kind = IbisKind::Water), ["Watercolor"]);
        assert_eq!(moved(&|i| i.kind = IbisKind::Double), ["Double brush"]);
        assert_eq!(moved(&|i| i.start_thickness = 0.0), ["timed taper"]);
        assert_eq!(moved(&|i| i.end_opacity = 2.0), ["timed taper"]);
        assert!(moved(&|i| i.speed_opacity = -1.04).is_empty());
        assert_eq!(moved(&|i| i.speed_blur = 0.5), ["blur"]);
        assert_eq!(moved(&|i| i.blur[1] = 0.5), ["blur"]);
        assert_eq!(moved(&|i| i.switches |= IBIS_SCATTER), ["particles"]);
        assert_eq!(moved(&|i| i.blend = 14), ["blend modes"]);
        assert_eq!(moved(&|i| i.texture = Some([7; 16])), ["pictures"]);
        // what the built-in reader does draw says nothing
        assert!(moved(&|i| (i.pressure_thickness, i.jitter[1], i.speed_thickness) = (0.5, 0.3, -1.0)).is_empty());
        // a picture of a plain brush and a tapered one: said once, for the one
        let (sketch, xd) = (ibis_code(IBIS_SKETCH_PENCIL), ibis_code(IBIS_XD_LINE));
        let (w, h, grey) = ibis_picture(&[&sketch, &xd]);
        let read = read_any_brushes(&sized_gray_png(w, h, &grey), Some("two.png".into())).unwrap();
        let Some(note) = (match &read {
            ReadBrushes::Set { note, .. } => note.clone(),
            _ => None,
        }) else {
            panic!("no note")
        };
        assert!(
            note.starts_with(
                "The built-in reader only approximates these settings in 1 of these 2 brushes: timed taper, pictures."
            ),
            "{note}"
        );
        assert!(
            note.ends_with("Turn on ibisPaint brushes in Actions › Plugins to use their original settings."),
            "{note}"
        );
        // no engine reading it: said when the brushes come in, under its title (an alert)
        let reading = BrushFileReading::default();
        let made = BrushEngines::of(None).make_following(read, &reading);
        assert_eq!(reading.notice(), Some(note));
        assert_eq!(reading.notice_title().as_deref(), Some("Drawn by the built-in reader"));
        assert!(matches!(made, ReadBrushes::Set { note: None, .. }));
        // Discord: a picture of the plain one alone (its base brush's own tip, no blur) came in as
        // a hard round brush and said nothing; it says the built-in reader drew it, and how to
        // draw it as made
        let (w, h, grey) = ibis_picture(&[&xd]);
        let read = read_any_brushes(&sized_gray_png(w, h, &grey), Some("one.png".into())).unwrap();
        let reading = BrushFileReading::default();
        BrushEngines::of(None).make_following(read, &reading);
        assert_eq!(
            reading.notice().as_deref(),
            Some(
                "The built-in reader drew this brush on a round tip of its own. \
                 Turn on ibisPaint brushes in Actions › Plugins to use their original settings."
            )
        );
        assert_eq!(reading.notice_title().as_deref(), Some("Drawn by the built-in reader"));
        // two plain ones
        let plain = procraft_engine::ibis::read_code(&xd).unwrap();
        assert!(ibis_note(&[plain.clone(), plain]).is_some_and(|n| n.starts_with(
            "The built-in reader drew these brushes on a round tip of its own. Turn on ibisPaint brushes"
        )));
        assert_eq!(ibis_note(&[]), None);
    }

    /// With `IBIS_KNOWN=<folder>` (see `procraft_engine::ibis`'s known exports test), each export of
    /// the series made a brush of ours: what changed from the one before, where it lands in our
    /// brush, and the note for what it uses that we leave out, printed; each control the built-in
    /// reader draws must move its place in our brush, and each it leaves out must be in the note.
    #[test]
    fn known_exports_land_where_our_brush_keeps_each_or_in_the_note() {
        use procraft_engine::ibis::IbisBrush;
        let Some(dir) = std::env::var_os("IBIS_KNOWN").map(std::path::PathBuf::from) else { return };
        let ours = |b: &Brush| -> Vec<(&'static str, String)> {
            let settings =
                |keys: &[&str]| keys.iter().map(|k| format!("{:.4}", b.setting(k))).collect::<Vec<_>>().join(" ");
            vec![
                ("size", format!("{:?} {:.3} {:.3}", b.sliders[0].map(|s| s[0]), b.min_size, b.max_size)),
                ("opacity", format!("{:?}", b.sliders[0].map(|s| s[1]))),
                ("flow", format!("{:.4}", b.flow)),
                ("spacing", format!("{:.5}", b.spacing)),
                ("pressure_size", format!("{:.4}", b.pressure_size)),
                ("pressure_opacity", format!("{:.4}", b.pressure_opacity)),
                ("size_curve", format!("{:?}", b.size_curve)),
                ("opacity_curve", format!("{:?}", b.opacity_curve)),
                ("taper", format!("{:?} {:?}", b.pen_taper, b.touch_taper)),
                (
                    "jitter",
                    settings(&["jitter_lateral", "jitter_linear", "jitter_size", "jitter_opacity", "spacing_jitter"]),
                ),
                ("stamp", settings(&["stamp_hue", "stamp_saturation", "stamp_lightness", "stamp_darkness"])),
                ("speed_size", format!("{:.4}", b.setting("speed_size"))),
            ]
        };
        // where a change of the code lands: a place of ours, or a word of the note
        let lands = |was: &IbisBrush, now: &IbisBrush| -> Vec<&'static str> {
            let mut out = Vec::new();
            let mut need = |moved: bool, place: &'static str| {
                if moved && !out.contains(&place) {
                    out.push(place);
                }
            };
            need(was.thickness != now.thickness || was.min_thickness != now.min_thickness, "size");
            need(was.max_thickness != now.max_thickness, "size");
            need(was.opacity != now.opacity, "opacity");
            need(was.pattern_opacity != now.pattern_opacity, "flow");
            need(was.spacing != now.spacing, "spacing");
            need(was.pressure_thickness.clamp(-1.0, 1.0) != now.pressure_thickness.clamp(-1.0, 1.0), "pressure_size");
            // (an amount above none is worked into the opacity's curve)
            let worked_in = was.pressure_opacity > 0.0 && now.pressure_opacity > 0.0;
            let place = if worked_in { "opacity_curve" } else { "pressure_opacity" };
            need(was.pressure_opacity != now.pressure_opacity, place);
            let ends = |i: &IbisBrush| {
                [i.start_thickness, i.end_thickness, i.start_opacity, i.end_opacity].map(|e| e.min(1.0))
            };
            need(ends(was) != ends(now), "taper");
            need(was.jitter[..4] != now.jitter[..4], "jitter");
            need(was.colour_jitter != now.colour_jitter, "stamp");
            need(was.speed_thickness != now.speed_thickness, "speed_size");
            // (its curves only where they are on)
            let on = |i: &IbisBrush, which: usize, switch: u32| {
                i.curves.get(which).filter(|_| i.switches_b & switch != 0).cloned()
            };
            need(on(was, 0, IBIS_THICKNESS_CURVE) != on(now, 0, IBIS_THICKNESS_CURVE), "size_curve");
            let opacity_curve = on(was, 1, IBIS_OPACITY_CURVE) != on(now, 1, IBIS_OPACITY_CURVE);
            need(opacity_curve && now.pressure_opacity != 0.0, "opacity_curve");
            for word in ibis_left_out(now) {
                if !ibis_left_out(was).contains(&word) {
                    need(true, word);
                }
            }
            out
        };
        let log = std::fs::read_to_string(dir.join("log.txt")).unwrap();
        let (mut last, mut wrong) = (None::<(IbisBrush, Brush)>, Vec::new());
        for line in log.lines() {
            let tag = line.split_whitespace().next().unwrap_or_default();
            let Ok(bytes) = std::fs::read(dir.join("bin").join(format!("{tag}.bin"))) else { continue };
            let i = procraft_engine::ibis::read_code(&bytes).unwrap_or_else(|| panic!("{tag} doesn't read"));
            let b = ibis_brush(&i);
            if let Some((was_i, was_b)) = &last {
                let (before, after) = (ours(was_b), ours(&b));
                let moved: Vec<&str> =
                    before.iter().zip(&after).filter(|(x, y)| x.1 != y.1).map(|(x, _)| x.0).collect();
                let noted = ibis_left_out(&i);
                println!("core {tag}: ours {moved:?}, noted {noted:?}");
                for place in lands(was_i, &i) {
                    if !moved.contains(&place) && !noted.contains(&place) {
                        wrong.push(format!("{tag}: {place} didn't move"));
                    }
                }
            }
            last = Some((i, b));
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn an_ibis_brush_of_known_settings_comes_in_with_each_where_it_belongs() {
        // the numbers of an export with every control moved, each in the field it was read into
        let mut i = procraft_engine::ibis::read_code(&ibis_code(IBIS_XD_LINE)).unwrap();
        i.opacity = 0.5;
        i.pattern_opacity = 0.41;
        (i.pressure_thickness, i.pressure_opacity) = (-1.53, 0.8);
        i.jitter = [0.0, 0.31, 0.41, 0.76, 0.6];
        i.colour_jitter = [0.7, 0.41, -0.59];
        i.blur = [0.31, 0.5, 0.7];
        let b = ibis_brush(&i);
        // blurred half way in its middle: half as hard as the round tip (a soft brush came in hard)
        assert!((b.hardness - Brush::round_pen().hardness * 0.5).abs() < 1e-6, "{}", b.hardness);
        let [_, opacity] = b.sliders[0].unwrap();
        assert!((b.opacity(opacity) - 0.5).abs() < 1e-4 && (b.flow - 0.41).abs() < 1e-6);
        // (its amount worked into its curve)
        assert_eq!((b.pressure_size, b.pressure_opacity), (-1.0, 1.0));
        for (key, want) in [
            ("jitter_size", 0.31),
            ("jitter_opacity", 0.41),
            ("spacing_jitter", 0.76),
            ("stamp_hue", 0.7),
            ("stamp_saturation", 0.41),
            ("stamp_lightness", 0.0),
            ("stamp_darkness", 0.59),
        ] {
            assert!((b.setting(key) - want).abs() < 1e-6, "{key}: {}", b.setting(key));
        }
    }
}
