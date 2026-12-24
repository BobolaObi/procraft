//! The palettes, the same in every app: kept in a JSON file the app names, each change written at
//! once; with the default one shown under the colour pickers. Colours are 0xRRGGBB.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use procraft_engine::palette::{self, Palette};

use crate::storage::{self, Unread};
use crate::two_runs::merged_lists;
use crate::{message, tr, trf};

/// A palette as the panels show it: its name and its thirty swatches (empty slots none).
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PaletteInfo {
    pub name: String,
    pub colors: Vec<Option<u32>>,
}

impl From<&Palette> for PaletteInfo {
    fn from(p: &Palette) -> PaletteInfo {
        PaletteInfo { name: p.name.clone(), colors: p.colors.clone() }
    }
}

/// The palettes kept in `file` and which is the default, or why they can't be had.
fn read_file(file: &std::path::Path) -> Result<(Vec<Palette>, usize), Unread> {
    palette::read_store(&storage::read_text(file)?).ok_or(Unread::Damaged)
}

/// `ours`, the palettes as this run has them now, as they are written to `file`: with what another run
/// changed there since this one `held` it (see [`merged_lists`]). Not while the file can't be read just
/// now: written over, what it holds would be gone.
fn with_other_runs(
    file: &std::path::Path,
    held: &(Vec<Palette>, usize),
    ours: &(Vec<Palette>, usize),
) -> std::io::Result<String> {
    let theirs = match storage::read_soon(|| read_file(file)) {
        Ok(theirs) => theirs,
        Err(Unread::NotNow) => return Err(std::io::ErrorKind::PermissionDenied.into()),
        Err(why) => {
            if why == Unread::Damaged {
                storage::set_unreadable_aside(file);
            }
            return Ok(palette::write_store(&ours.0, ours.1));
        }
    };
    if theirs == *held {
        return Ok(palette::write_store(&ours.0, ours.1));
    }
    let all = merged_lists(&held.0, &ours.0, &theirs.0);
    let default_of = |(list, at): &(Vec<Palette>, usize)| list.get(*at).cloned();
    let place = |of: Option<Palette>| of.and_then(|of| all.iter().position(|p| *p == of));
    // the default chosen there, unless another was here
    let chosen_here = ours.1 != held.1 && default_of(ours) != default_of(held);
    let theirs = if chosen_here { None } else { place(default_of(&theirs)) };
    Ok(palette::write_store(&all, theirs.or_else(|| place(default_of(ours))).unwrap_or(0)))
}

/// The palettes and which one is the default.
#[derive(uniffi::Object)]
pub struct Palettes {
    file: Option<PathBuf>,
    kept: Mutex<(Vec<Palette>, usize)>,
    /// What was kept as the file was last read or written: another run of the app (two windows on a
    /// computer) may have changed it since ([`merged_lists`]).
    held: Mutex<(Vec<Palette>, usize)>,
    /// Why writing them out failed, not yet asked for, and whether it is failing (told once
    /// until a write works again).
    failure: Mutex<(Option<String>, bool)>,
    /// The file is there but couldn't be read as it was opened (nor set aside): the palettes here only
    /// stand in for the ones in it, and are never written over them.
    unread: AtomicBool,
    /// The person's couldn't be read as they were opened, and the starters are in their place: not told
    /// yet ([`Self::take_unread`]).
    replaced: AtomicBool,
}

#[uniffi::export]
impl Palettes {
    /// The palettes kept at `path` (or, when there are none there yet, the ones a new install
    /// starts with).
    #[uniffi::constructor]
    pub fn open(path: String) -> Arc<Palettes> {
        let file = PathBuf::from(path);
        let read = storage::read_soon(|| read_file(&file));
        let damaged = read.as_ref().is_err_and(|why| *why == Unread::Damaged);
        if damaged {
            // set aside before the first change writes the starters over it
            storage::set_unreadable_aside(&file);
        }
        // one that can't be read just now may be whole: it stays, and nothing is written over it
        let unread = AtomicBool::new(read.is_err() && storage::holds_something(&file));
        let kept = read.unwrap_or_else(|_| (palette::starters(), 0));
        Arc::new(Palettes {
            file: Some(file),
            held: Mutex::new(kept.clone()),
            kept: Mutex::new(kept),
            failure: Mutex::default(),
            unread,
            replaced: damaged.into(),
        })
    }

    /// Why writing the palettes out failed, once until a write works and another fails (for the
    /// app to tell); none if it hasn't.
    pub fn take_failure(&self) -> Option<String> {
        self.failure.lock().unwrap_or_else(|e| e.into_inner()).0.take()
    }

    /// What to tell, once, of palettes that couldn't be read as they were opened: the ones the app comes
    /// with are in their place (theirs set aside beside them). None if they were read.
    pub fn take_unread(&self) -> Option<String> {
        self.replaced.swap(false, Relaxed).then(|| {
            tr("The palettes couldn't be read, so the ones ProCraft comes with are in their place.").to_owned()
        })
    }

    pub fn list(&self) -> Vec<PaletteInfo> {
        self.read_again();
        self.kept().0.iter().map(PaletteInfo::from).collect()
    }

    /// The palette shown under the colour pickers.
    pub fn default_palette(&self) -> u32 {
        self.kept().1 as u32
    }

    /// A new empty palette at the end.
    pub fn add(&self) {
        self.change(|p, _| p.push(Palette::empty(tr("Untitled Palette"))));
    }

    /// Our example palettes back, those missing added at the end.
    pub fn restore_examples(&self) {
        self.change(|p, _| {
            let missing: Vec<Palette> =
                palette::starters().into_iter().filter(|s| p.iter().all(|q| q.name != s.name)).collect();
            p.extend(missing);
        });
    }

    pub fn rename(&self, index: u32, name: String) {
        let name = name.trim().to_owned();
        if name.is_empty() {
            return;
        }
        self.change(|p, _| {
            if let Some(q) = p.get_mut(index as usize) {
                q.name = name;
            }
        });
    }

    /// A copy right after it.
    pub fn duplicate(&self, index: u32) {
        self.change(|p, _| {
            let i = index as usize;
            if let Some(q) = p.get(i).cloned() {
                p.insert(i + 1, Palette { name: trf("{name} copy", &[("name", &q.name)]), ..q });
            }
        });
    }

    /// Deletes it (never the last one); the default moves with the list.
    pub fn delete(&self, index: u32) {
        self.change(|p, default| {
            let i = index as usize;
            if p.len() <= 1 || i >= p.len() {
                return;
            }
            p.remove(i);
            *default = match (*default).cmp(&i) {
                std::cmp::Ordering::Equal => 0,
                std::cmp::Ordering::Greater => *default - 1,
                std::cmp::Ordering::Less => *default,
            };
        });
    }

    /// Moves palette `from` to place `to`, the ones between closing up; the default stays the
    /// same palette wherever it ends up. Places past the end do nothing.
    pub fn move_palette(&self, from: u32, to: u32) {
        let (from, to) = (from as usize, to as usize);
        let len = self.kept().0.len();
        if from == to || from >= len || to >= len {
            return;
        }
        self.change(|p, default| {
            let q = p.remove(from);
            p.insert(to, q);
            let d = *default;
            *default = if d == from {
                to
            } else if from < d && d <= to {
                d - 1
            } else if to <= d && d < from {
                d + 1
            } else {
                d
            };
        });
    }

    pub fn choose_default(&self, index: u32) {
        self.change(|p, default| {
            if (index as usize) < p.len() {
                *default = index as usize;
            }
        });
    }

    /// Puts `rgb` in a palette's `slot`, or empties it when none.
    pub fn set_swatch(&self, index: u32, slot: u32, rgb: Option<u32>) {
        self.change(|p, _| {
            if let Some(c) = p.get_mut(index as usize).and_then(|q| q.colors.get_mut(slot as usize)) {
                *c = rgb.map(|v| v & 0xFF_FFFF);
            }
        });
    }

    /// A palette file (ours, or another program's colour swatch or swatch exchange file) added at
    /// the end; false if it isn't one.
    pub fn import_file(&self, bytes: Vec<u8>, file_name: Option<String>) -> bool {
        let read = palette::read_swatches(&bytes).or_else(|| palette::read_other(&bytes, file_name.as_deref()));
        match read {
            Some(p) => {
                self.change(|list, _| list.push(p));
                true
            }
            None => false,
        }
    }

    /// Palette `index` as a swatches file, to share.
    pub fn swatches_file(&self, index: u32) -> Option<Vec<u8>> {
        let kept = self.kept();
        let p = kept.0.get(index as usize)?;
        Some(palette::write_swatches(p, &crate::layers::srgb_profile()))
    }

    /// A palette of a picture's colours (`pixels` 0xAARRGGBB, straight, sRGB), by hue, added at
    /// the end (see [`palette::main_colours`]: a picture of few colours gives exactly its own);
    /// false if it has none (all see-through).
    pub fn add_from_pixels(&self, pixels: Vec<u32>) -> bool {
        self.add_picture_colours(pixels.into_iter())
    }

    /// [`Self::add_from_pixels`] with the pixels as bytes, four a pixel (alpha, red, green, blue):
    /// a whole picture crosses from the app at once, not a number at a time.
    pub fn add_from_argb(&self, argb: Vec<u8>) -> bool {
        self.add_picture_colours(argb.as_chunks::<4>().0.iter().map(|p| u32::from_be_bytes(*p)))
    }
}

impl Palettes {
    fn add_picture_colours(&self, pixels: impl Iterator<Item = u32>) -> bool {
        let opaque: Vec<u32> = pixels.filter(|p| *p >> 24 > 128).map(|p| p & 0xFF_FFFF).collect();
        let colours = palette::main_colours(&opaque, palette::SLOTS);
        if colours.is_empty() {
            return false;
        }
        self.change(|p, _| p.push(Palette::new(tr("Palette from image"), colours.into_iter().map(Some))));
        true
    }
}

/// A plain name for a colour (0xRRGGBB), as a palette's cards show it: a grey by its lightness, or
/// a hue with "Dark", "Light" or "Grayish" before it.
#[uniffi::export]
pub fn colour_name(rgb: u32) -> String {
    let [r, g, b] = [16, 8, 0].map(|shift| ((rgb >> shift) & 0xFF) as f32 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let lightness = (max + min) / 2.0;
    let saturation = if max > 0.0 { (max - min) / max } else { 0.0 };
    if saturation < 0.05 {
        let grey = if lightness > 0.98 {
            message!("White")
        } else if lightness > 0.75 {
            message!("Light Gray")
        } else if lightness > 0.35 {
            message!("Gray")
        } else if lightness > 0.08 {
            message!("Dark Gray")
        } else {
            message!("Black")
        };
        return tr(grey).to_owned();
    }
    // the hue in degrees, as a colour picker reads it
    let d = max - min;
    let hue = if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    // each name up to the hue it ends at
    const NAMES: [(f32, &str); 18] = [
        (8.0, message!("Red")),
        (20.0, message!("Red Orange")),
        (40.0, message!("Orange")),
        (50.0, message!("Yellow Orange")),
        (65.0, message!("Yellow")),
        (80.0, message!("Yellow Green")),
        (150.0, message!("Green")),
        (170.0, message!("Green Cyan")),
        (195.0, message!("Cyan")),
        (220.0, message!("Sky Blue")),
        (250.0, message!("Blue")),
        (275.0, message!("Violet")),
        (290.0, message!("Purple")),
        (320.0, message!("Magenta")),
        (325.0, message!("Magenta Pink")),
        (342.0, message!("Pink")),
        (352.0, message!("Pink Red")),
        (361.0, message!("Red")),
    ];
    let name = tr(NAMES.iter().find(|(end, _)| hue < *end).map_or("Red", |(_, n)| n));
    if saturation < 0.2 {
        trf("Grayish {name}", &[("name", &name)])
    } else if lightness < 0.5 {
        trf("Dark {name}", &[("name", &name)])
    } else if lightness > 0.8 {
        trf("Light {name}", &[("name", &name)])
    } else {
        name.to_owned()
    }
}

impl Palettes {
    /// Palettes kept nowhere (tests).
    #[cfg(test)]
    pub(crate) fn in_memory() -> Arc<Palettes> {
        Arc::new(Palettes {
            file: None,
            kept: Mutex::new((palette::starters(), 0)),
            held: Mutex::default(),
            failure: Mutex::default(),
            unread: AtomicBool::new(false),
            replaced: AtomicBool::new(false),
        })
    }

    /// The person's palettes in place of the ones standing in for them, once their file can be read.
    fn read_again(&self) {
        let Some(file) = self.file.as_deref().filter(|_| self.unread.load(Relaxed)) else { return };
        match read_file(file) {
            Ok(read) => {
                self.held.lock().unwrap_or_else(|e| e.into_inner()).clone_from(&read);
                *self.kept() = read;
            }
            Err(Unread::Gone) => {}
            Err(_) => return,
        }
        self.unread.store(false, Relaxed);
    }

    fn kept(&self) -> std::sync::MutexGuard<'_, (Vec<Palette>, usize)> {
        self.kept.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Changes the palettes and writes them out at once.
    fn change(&self, f: impl FnOnce(&mut Vec<Palette>, &mut usize)) {
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        let ours = {
            let mut kept = self.kept();
            let (list, default) = &mut *kept;
            f(list, default);
            *default = (*default).min(list.len().saturating_sub(1));
            kept.clone()
        };
        if let Some(file) = &self.file {
            if let Some(dir) = file.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let tmp = file.with_extension("json.tmp");
            let stands_in = self.unread.load(Relaxed) && storage::holds_something(file);
            // on the disk before they take the last ones' place: the machine stopping just after
            // could otherwise leave the palettes' name on a file never written
            let written = if stands_in {
                Err(std::io::ErrorKind::PermissionDenied.into())
            } else {
                with_other_runs(file, &held, &ours).and_then(|text| {
                    storage::write(&tmp, text)?;
                    storage::flush(&tmp)?;
                    std::fs::rename(&tmp, file)
                })
            };
            let mut failure = self.failure.lock().unwrap_or_else(|e| e.into_inner());
            match written {
                Ok(()) => {
                    *held = ours;
                    failure.1 = false;
                }
                Err(e) => {
                    log::error!("saving the palettes: {e}");
                    if !failure.1 {
                        *failure = (Some(e.to_string()), true);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palettes_that_cant_be_written_say_so_once() {
        // a file where their folder would be
        let blocked = std::env::temp_dir().join(format!("procraft-palettes-blocked-{}", std::process::id()));
        std::fs::write(&blocked, b"not a folder").unwrap();
        let p = Palettes::open(blocked.join("palettes.json").to_string_lossy().into_owned());
        assert_eq!(p.take_failure(), None);
        p.add();
        let told = p.take_failure();
        p.add();
        let again = p.take_failure();
        let _ = std::fs::remove_file(&blocked);
        assert!(told.is_some(), "a failed write told");
        assert_eq!(again, None, "not told again while failing");
        assert_eq!(p.list().len(), 4, "the palettes as changed, though not kept");
    }

    /// Palettes whose file is there but can't be read (cut short here) aren't the starters written
    /// over it at the first change: the file is set aside beside its place, as it was.
    #[test]
    fn palettes_that_cant_be_read_are_set_aside_not_written_over() {
        let dir = std::env::temp_dir().join(format!("procraft-palettes-unreadable-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("palettes.json");
        let cut: &[u8] = br#"{"default":0,"palettes":[{"name":"Mine","colors":[255,"#;
        std::fs::write(&file, cut).unwrap();
        let p = Palettes::open(file.to_string_lossy().into_owned());
        let told = p.take_unread().expect("nothing told of palettes that went");
        assert!(told.starts_with("The palettes couldn't be read"), "{told}");
        assert_eq!(p.take_unread(), None, "told twice");
        p.add();
        let aside = std::fs::read(dir.join("palettes.json.unreadable")).ok();
        let written = std::fs::read_to_string(&file).ok().and_then(|t| palette::read_store(&t));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(aside.as_deref(), Some(cut), "what the file held is still there");
        assert_eq!(written.map(|(list, _)| list.len()), Some(3), "the palettes in use are kept in its place");
    }

    /// The palettes are on the disk itself before they take the last ones' place.
    #[test]
    fn palettes_are_on_the_disk_before_they_take_the_last_ones_place() {
        let dir = std::env::temp_dir().join(format!("procraft-palettes-flushed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("palettes.json");
        let p = Palettes::open(file.to_string_lossy().into_owned());
        assert_eq!(p.take_unread(), None, "a first start");
        crate::storage::FLUSHED.with_borrow_mut(Vec::clear);
        p.add();
        let flushed = crate::storage::FLUSHED.with_borrow(|files| files.contains(&file.with_extension("json.tmp")));
        let kept = file.is_file();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(kept, "the palettes are kept");
        assert!(flushed, "the palettes written beside their place weren't flushed");
    }

    /// Two windows open at once: a palette made, renamed or taken out in one is still so once the other
    /// has written its own change, and again as the first writes its next.
    #[test]
    fn palettes_changed_in_two_windows_are_all_kept() {
        let dir = std::env::temp_dir().join(format!("procraft-palettes-two-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("palettes.json");
        let open = || Palettes::open(file.to_string_lossy().into_owned());
        let names = || open().list().into_iter().map(|p| p.name).collect::<Vec<_>>();
        let starters = names();
        let (one, two) = (open(), open());
        one.rename(0, "First's".into());
        two.rename(1, "Second's".into());
        two.choose_default(1);
        assert_eq!(names(), ["First's", "Second's"], "of {starters:?}");
        one.duplicate(0);
        one.set_swatch(0, 29, Some(0x123456));
        let (all, default) = (names(), open().default_palette());
        assert_eq!((all.len(), all.contains(&"Second's".into())), (3, true), "{all:?}");
        assert_eq!(all.get(default as usize).map(String::as_str), Some("Second's"), "the default chosen there");
        two.delete(0);
        assert_eq!(names().len(), 3, "one deleted there as it was, changed here since: kept as changed");
        assert_eq!((one.take_failure(), two.take_failure()), (None, None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn palettes_change_and_keep_their_default() {
        let p = Palettes::in_memory();
        assert_eq!(p.list().len(), 2);
        p.add();
        p.choose_default(2);
        p.set_swatch(2, 0, Some(0x123456));
        p.rename(2, "  Mine ".into());
        assert_eq!(
            p.list().get(2).map(|q| (q.name.clone(), q.colors.first().copied().flatten())),
            Some(("Mine".into(), Some(0x123456)))
        );
        p.delete(0);
        assert_eq!(p.default_palette(), 1);
        p.delete(1);
        assert_eq!(p.default_palette(), 0);
        p.delete(0);
        assert_eq!(p.list().len(), 1, "the last palette stays");
        p.restore_examples();
        assert_eq!(p.list().len(), 2);
        let file = p.swatches_file(0).unwrap();
        assert!(p.import_file(file, Some("Basics.swatches".into())));
        assert!(!p.import_file(vec![1, 2, 3], None));
        assert!(p.add_from_pixels(vec![0xFF102030, 0x00FFFFFF, 0xFFF0E0D0]));
        assert_eq!(p.list().last().map(|q| q.colors[..3].to_vec()), Some(vec![Some(0xF0E0D0), Some(0x102030), None]));
        // the same as bytes, as the tablet sends a picture (the see-through pixel left out)
        let argb: Vec<u8> = [0xFF102030u32, 0x00FFFFFF, 0xFFF0E0D0].iter().flat_map(|p| p.to_be_bytes()).collect();
        assert!(p.add_from_argb(argb));
        assert_eq!(p.list().last().map(|q| q.colors[..3].to_vec()), Some(vec![Some(0xF0E0D0), Some(0x102030), None]));
        assert!(!p.add_from_argb(vec![0, 1, 2, 3]), "all see-through");
    }

    #[test]
    fn palettes_move_and_the_default_follows() {
        let p = Palettes::in_memory();
        let names = |p: &Palettes| p.list().into_iter().map(|q| q.name).collect::<Vec<_>>();
        let starters = names(&p);
        let (a, b) = (starters[0].as_str(), starters[1].as_str());
        p.add();
        p.rename(2, "C".into());
        p.add();
        p.rename(3, "D".into());
        p.choose_default(1);
        // a new palette brought to the front, as the phone shows one made
        p.move_palette(3, 0);
        assert_eq!(names(&p), ["D", a, b, "C"]);
        assert_eq!(p.default_palette(), 2, "the default moved back with its palette");
        // the default itself moved
        p.move_palette(2, 0);
        assert_eq!(names(&p), [b, "D", a, "C"]);
        assert_eq!(p.default_palette(), 0);
        // moved past the default, towards the end
        p.move_palette(1, 3);
        assert_eq!(names(&p), [b, a, "C", "D"]);
        assert_eq!(p.default_palette(), 0);
        p.choose_default(2);
        p.move_palette(0, 3);
        assert_eq!(names(&p), [a, "C", "D", b]);
        assert_eq!(p.default_palette(), 1, "C moved up one");
        // places past the end, or the same place, change nothing
        p.move_palette(4, 0);
        p.move_palette(0, 4);
        p.move_palette(2, 2);
        assert_eq!(names(&p), [a, "C", "D", b]);
        assert_eq!(p.default_palette(), 1);
    }

    #[test]
    fn colours_get_plain_names() {
        assert_eq!(colour_name(0xFFFFFF), "White");
        assert_eq!(colour_name(0x808080), "Gray");
        assert_eq!(colour_name(0x000000), "Black");
        assert_eq!(colour_name(0xFF0000), "Red");
        assert_eq!(colour_name(0x800000), "Dark Red");
        assert_eq!(colour_name(0x0000FF), "Blue");
        assert_eq!(colour_name(0xA0C8FF), "Light Sky Blue");
        assert_eq!(colour_name(0x8C7A7A), "Grayish Red");
    }
}
