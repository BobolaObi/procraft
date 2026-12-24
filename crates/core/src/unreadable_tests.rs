//! The person's brush libraries and palettes whose files can't be read. One damaged is set aside as it
//! was before anything is kept in its place; one that can't be read just now (another program has it
//! open, it isn't this user's to read) is never moved nor written over, and comes back once it can be.

use crate::storage::simulated::{FullDisk, ONE_AT_A_TIME, fresh};
use crate::storage::{Unread, read_soon, read_text};
use crate::{CanvasSession, Palettes};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// A file nobody can read until this goes, though it can be moved and written over all the same.
struct Shut {
    #[cfg(windows)]
    _open: std::fs::File,
    #[cfg(unix)]
    path: PathBuf,
}

impl Shut {
    /// None where it can be read even so (as root).
    fn at(path: &Path) -> Option<Shut> {
        #[cfg(windows)]
        let shut = {
            use std::os::windows::fs::OpenOptionsExt;
            const FILE_SHARE_DELETE: u32 = 4;
            Shut { _open: std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_DELETE).open(path).unwrap() }
        };
        #[cfg(unix)]
        let shut = {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0)).unwrap();
            Shut { path: path.to_path_buf() }
        };
        std::fs::read(path).is_err().then_some(shut)
    }
}

#[cfg(unix)]
impl Drop for Shut {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&self.path, std::fs::Permissions::from_mode(0o600));
    }
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("procraft-unreadable-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Every file straight in `dir`, by name, and what it holds.
fn files_in(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let files = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap()).filter(|e| e.path().is_file());
    files.map(|e| (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap())).collect()
}

/// A library kept in `dir` with a set called "Mine", and a brush of its chosen.
fn library_of_mine(dir: &Path) {
    let s = CanvasSession::new(32, 32);
    s.open_brushes(text(dir));
    let set = s.new_brush_set();
    assert!(s.rename_brush_set(set, "Mine".into()));
    assert!(s.select_brush(1, 2));
    assert!(s.keep_brushes(text(dir)));
}

fn has_mine(s: &CanvasSession) -> bool {
    s.brush_library().iter().any(|set| set.name == "Mine")
}

#[test]
fn why_a_file_cant_be_read_is_told_apart() {
    let dir = folder("why");
    let file = dir.join("library.json");
    assert_eq!(read_text(&file), Err(Unread::Gone));
    std::fs::write(&file, [b'[', 0xFF, 0xFE]).unwrap();
    assert_eq!(read_text(&file), Err(Unread::Damaged));
    std::fs::write(&file, "[]").unwrap();
    let shut = Shut::at(&file);
    let now = shut.as_ref().map(|_| read_text(&file));
    drop(shut);
    assert!(now.is_none_or(|read| read == Err(Unread::NotNow)));
    assert_eq!(read_text(&file).as_deref(), Ok("[]"));
    let _ = std::fs::remove_dir_all(dir);
    // one shut for a moment is tried again; one damaged isn't
    let mut tries = 0;
    let read = read_soon(|| {
        tries += 1;
        if tries < 3 { Err(Unread::NotNow) } else { Ok(tries) }
    });
    assert_eq!(read, Ok(3));
    let mut tries = 0;
    let read: Result<(), Unread> = read_soon(|| {
        tries += 1;
        Err(Unread::Damaged)
    });
    assert_eq!((read, tries), (Err(Unread::Damaged), 1));
}

#[test]
fn a_library_that_cant_be_read_just_now_is_never_moved_nor_kept_over() {
    let dir = folder("library-shut");
    library_of_mine(&dir);
    // (longer than when it was kept: as it was then, the app holds it still and needn't read it)
    let library = dir.join("library.json");
    let longer = [std::fs::read(&library).unwrap(), b"\n".to_vec()].concat();
    std::fs::write(&library, longer).unwrap();
    let before = files_in(&dir);
    let Some(shut) = Shut::at(&dir.join("library.json")) else { return };
    let s = CanvasSession::new(32, 32);
    assert!(!s.open_brushes(text(&dir)));
    assert!(s.brushes_stand_in());
    s.new_brush_set();
    let kept = [s.keep_brushes(text(&dir)), s.keep_brush_choices(text(&dir))];
    let duplicated = s.duplicate_brush_library(0);
    drop(shut);
    assert_eq!(kept, [false, false], "said to be kept");
    assert_eq!(duplicated, None);
    assert!(files_in(&dir) == before, "{:?}", files_in(&dir).keys());
    // nor once it can be read again, by the session that never read it
    assert!(!s.keep_brushes(text(&dir)));
    assert!(files_in(&dir) == before, "{:?}", files_in(&dir).keys());
    // the next artwork has it
    let next = CanvasSession::new(32, 32);
    assert!(next.open_brushes(text(&dir)));
    let (mine, stands_in) = (has_mine(&next), next.brushes_stand_in());
    let chosen = (next.current_brush().set, next.current_brush().index);
    let kept = next.keep_brushes(text(&dir));
    let _ = std::fs::remove_dir_all(dir);
    assert!(mine && !stands_in && kept);
    assert_eq!(chosen, (1, 2));
}

#[test]
fn the_libraries_index_is_left_while_it_cant_be_read_and_set_aside_damaged() {
    let dir = folder("index");
    library_of_mine(&dir);
    let index = dir.join("libraries.json");
    let s = CanvasSession::new(32, 32);
    assert!(s.open_brushes(text(&dir)));
    assert_eq!(s.new_brush_library(), Some(1));
    assert!(s.rename_brush_library(1, "Inks".into()));
    let before = std::fs::read(&index).unwrap();
    let Some(shut) = Shut::at(&index) else { return };
    let renamed = s.rename_brush_library(1, "Pens".into());
    drop(shut);
    assert!(!renamed);
    assert!(std::fs::read(&index).unwrap() == before, "written over");
    assert!(!dir.join("libraries.json.unreadable").exists(), "moved");
    // cut short: what it held stays beside it
    let cut = &before[..before.len() / 2];
    std::fs::write(&index, cut).unwrap();
    let renamed = s.rename_brush_library(1, "Chalks".into());
    let aside = std::fs::read(dir.join("libraries.json.unreadable")).ok();
    let _ = std::fs::remove_dir_all(dir);
    assert!(renamed);
    assert_eq!(aside.as_deref(), Some(cut));
}

/// A newer version's library: in the form it has now with more in it, it opens as ever; in a form this
/// version doesn't know, it is set aside whole, the pictures it names kept.
#[test]
fn a_newer_versions_library_opens_or_is_set_aside_whole() {
    use procraft_engine::brush::Source;
    use procraft_engine::textures::TEXTURE_SIZE;
    let dir = folder("newer");
    let file = dir.join("library.json");
    let s = CanvasSession::new(32, 32);
    s.open_brushes(text(&dir));
    let set = s.new_brush_set();
    assert!(s.rename_brush_set(set, "Mine".into()));
    assert_eq!(s.new_brush(set), Some(0));
    let shape = Source::new((0..TEXTURE_SIZE * TEXTURE_SIZE).map(|i| (i % 239) as u8).collect()).unwrap();
    s.shared.lock().library[set as usize].brushes[0].shape.source = Some(shape);
    assert!(s.keep_brushes(text(&dir)));
    let mut sets: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    sets[0]["later"] = serde_json::json!({ "colour": 5 });
    sets[0]["brushes"][0]["later"] = serde_json::json!(["x"]);
    std::fs::write(&file, sets.to_string()).unwrap();
    let t = CanvasSession::new(32, 32);
    assert!(t.open_brushes(text(&dir)));
    assert!(has_mine(&t));
    assert!(crate::storage::unreadable_in(&dir).is_empty());

    let newer = serde_json::json!({ "version": 9, "sets": sets }).to_string();
    std::fs::write(&file, &newer).unwrap();
    let pictures = dir.join(crate::brush_pictures::FOLDER);
    let picture = std::fs::read_dir(&pictures).unwrap().next().unwrap().unwrap().path();
    let long_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(60 * 24 * 60 * 60);
    std::fs::File::options().write(true).open(&picture).unwrap().set_modified(long_ago).unwrap();
    let u = CanvasSession::new(32, 32);
    assert!(!u.open_brushes(text(&dir)));
    assert!(!u.brushes_stand_in(), "it is out of the way: what changes here is kept");
    assert!(u.keep_brushes(text(&dir)));
    // the next opens the one kept in its place, and takes away the pictures nothing names
    assert!(CanvasSession::new(32, 32).open_brushes(text(&dir)));
    let aside = std::fs::read(dir.join("library.json.unreadable")).ok();
    let picture_there = picture.is_file();
    let _ = std::fs::remove_dir_all(dir);
    assert!(aside.as_deref() == Some(newer.as_bytes()), "not as it was");
    assert!(picture_there, "a picture only the one set aside names");
}

/// The storage full: a damaged library is set aside all the same (that takes no room), nothing half
/// written is left in its place, and what is used instead is kept once there is room. One damaged again
/// takes nothing from the first.
#[test]
fn a_damaged_library_is_set_aside_with_no_room_left() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = folder("no-room");
    library_of_mine(&dir);
    let file = dir.join("library.json");
    let whole = std::fs::read(&file).unwrap();
    let cut = &whole[..whole.len() / 3];
    std::fs::write(&file, cut).unwrap();
    let disk = FullDisk::at(&dir, 100);
    let s = CanvasSession::new(32, 32);
    assert!(!s.open_brushes(text(&dir)));
    let kept = s.keep_brushes(text(&dir));
    let full = files_in(&dir);
    disk.make_room(1 << 30);
    let kept_later = s.keep_brushes(text(&dir));
    drop(disk);
    fresh();
    assert!(!kept);
    assert_eq!(full.get("library.json.unreadable").map(Vec::as_slice), Some(cut));
    assert!(!full.contains_key("library.json"), "half of it kept");
    assert!(!full.keys().any(|name| name.ends_with(".tmp")), "{:?}", full.keys());
    assert!(kept_later && CanvasSession::new(32, 32).open_brushes(text(&dir)));
    std::fs::write(&file, b"[{").unwrap();
    assert!(!CanvasSession::new(32, 32).open_brushes(text(&dir)));
    let aside = |name: &str| std::fs::read(dir.join(name)).ok();
    let (first, second) = (aside("library.json.unreadable"), aside("library.json.unreadable-2"));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(first.as_deref(), Some(cut));
    assert_eq!(second.as_deref(), Some(b"[{".as_slice()));
}

#[test]
fn palettes_that_cant_be_read_just_now_are_never_moved_nor_written_over() {
    let dir = folder("palettes-shut");
    let file = dir.join("palettes.json");
    let mine = Palettes::open(text(&file));
    mine.add();
    mine.rename(0, "Mine".into());
    let theirs = mine.list();
    let before = files_in(&dir);
    let Some(shut) = Shut::at(&file) else { return };
    let p = Palettes::open(text(&file));
    p.add();
    let told = (p.take_failure().is_some(), p.take_failure());
    let stands_in = p.list();
    drop(shut);
    assert_eq!(told, (true, None), "told once");
    assert!(stands_in != theirs);
    assert!(files_in(&dir) == before, "{:?}", files_in(&dir).keys());
    // changed again before anything looks at them: still not theirs to write over
    p.add();
    assert!(files_in(&dir) == before, "written over");
    // looked at once they can be read, they are the person's, and kept as ever
    assert!(p.list() == theirs);
    p.add();
    let kept = Palettes::open(text(&file)).list().len();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(kept, theirs.len() + 1);
}
