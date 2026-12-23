//! An artwork is open in one ProCraft at a time: a second one started beside it (from the Start menu, or by
//! a file opened with it) would save over what the first keeps saving, each deleting the layers it doesn't know.
//! While an artwork is open a file named for it stands locked in the app's folder; the system lets the lock go
//! with the process, however it ends. The gallery asks the same locks before it deletes or moves one. The
//! brush library is held so too, by the first ProCraft started: a second paints with a copy of it, which
//! goes with it, as each would write its own library over the other's.

use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};

/// The artworks this run holds, by their folders.
#[derive(Default)]
pub struct Held(Vec<(String, Option<File>)>);

impl Held {
    /// Holds the artwork in folder `dir` for this run, its lock in the app's folder `locks`; false if
    /// another run has it open. Where the lock can't be made or asked for, the artwork opens as ever.
    pub fn take(&mut self, dir: &str, locks: &Path) -> bool {
        if self.0.iter().any(|(held, _)| held == dir) {
            return true;
        }
        let path = locks.join(lock_name(dir));
        let file = std::fs::create_dir_all(locks)
            .and_then(|()| File::options().read(true).write(true).create(true).truncate(false).open(&path));
        let lock = match file.map(|f| (f.try_lock(), f)) {
            Ok((Ok(()), f)) => Some(f),
            Ok((Err(TryLockError::WouldBlock), _)) => return false,
            Ok((Err(TryLockError::Error(e)), _)) | Err(e) => {
                log::warn!("an artwork couldn't be held for this run alone: {e}");
                None
            }
        };
        self.0.push((dir.to_owned(), lock));
        true
    }

    /// Lets go of every artwork but those in `open`.
    pub fn keep_only(&mut self, open: &[&str]) {
        self.0.retain(|(dir, _)| open.contains(&dir.as_str()));
    }
}

/// Whether the artwork in folder `dir`, or one in the stack there, is open in another ProCraft.
pub fn open_elsewhere(dir: &str, locks: &Path) -> bool {
    let locked = |dir: &str| {
        let file = File::options().read(true).write(true).open(locks.join(lock_name(dir)));
        file.is_ok_and(|f| matches!(f.try_lock(), Err(TryLockError::WouldBlock)))
    };
    let inside = std::fs::read_dir(dir).into_iter().flatten().flatten();
    locked(dir)
        || inside.filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).any(|e| locked(&e.path().to_string_lossy()))
}

/// The brush library as this run has it.
pub struct Brushes {
    /// The folder it is read from and kept in.
    pub dir: PathBuf,
    /// Another run has the library: this folder is a copy, which a later run takes away once this
    /// one ended.
    pub copied: bool,
    /// Held as long as the run lasts: the library's lock, or the copy's own.
    _lock: Option<File>,
}

/// How long a run that ends may still have the library as the one it started takes it.
const ENDING: std::time::Duration = std::time::Duration::from_secs(2);

/// What a copy of the brush library is called, before the number of the run it is for. Its lock is
/// beside it, held while that run lasts.
const COPY: &str = "procraft-brushes-";

/// The lock of the copy `copy`, as the file it is and whether it could be locked.
fn copy_lock(copy: &Path) -> std::io::Result<(File, Result<(), TryLockError>)> {
    let path = copy.with_extension("lock");
    let file = File::options().read(true).write(true).create(true).truncate(false).open(path)?;
    let locked = file.try_lock();
    Ok((file, locked))
}

/// Holds the copy `copy` for this run. A run clearing away old copies may have its lock for a moment,
/// and take the file away: then it is made again.
fn hold_copy(copy: &Path) -> std::io::Result<File> {
    let until = std::time::Instant::now() + ENDING;
    loop {
        let (file, locked) = copy_lock(copy)?;
        match locked {
            Ok(()) if copy.with_extension("lock").exists() => return Ok(file),
            Err(TryLockError::Error(e)) => return Err(e),
            _ if std::time::Instant::now() >= until => return Err(std::io::ErrorKind::WouldBlock.into()),
            _ => std::thread::sleep(std::time::Duration::from_millis(5)),
        }
    }
}

/// Takes away the copies in `copies` of runs that ended: those whose lock no run holds. One whose
/// lock can't be asked for stays.
fn clear_copies(copies: &Path) {
    let entries = std::fs::read_dir(copies).into_iter().flatten().flatten().map(|e| e.path());
    // (its folder, its lock, or both may be left)
    let left: std::collections::BTreeSet<PathBuf> = entries
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(COPY)))
        .map(|p| p.with_extension(""))
        .collect();
    for copy in left {
        let Ok((lock, Ok(()))) = copy_lock(&copy) else { continue };
        let _ = std::fs::remove_dir_all(&copy);
        drop(lock);
        if !copy.exists() {
            let _ = std::fs::remove_file(copy.with_extension("lock"));
        }
    }
}

impl Brushes {
    /// The library in folder `dir`, held for this run by its lock in `locks`; a copy of it made in
    /// `copies` if another run holds it. Where no lock can be asked for, the library itself.
    pub fn take(dir: PathBuf, locks: &Path, copies: &Path) -> Self {
        let file = std::fs::create_dir_all(locks).and_then(|()| {
            let path = locks.join("brushes.lock");
            File::options().read(true).write(true).create(true).truncate(false).open(path)
        });
        // (a run started by one that ends waits for it)
        let until = std::time::Instant::now() + ENDING;
        let held = |f: &File| loop {
            match f.try_lock() {
                Err(TryLockError::WouldBlock) if std::time::Instant::now() < until => {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                locked => break locked,
            }
        };
        let lock = match file.map(|f| (held(&f), f)) {
            Ok((Ok(()), f)) => Some(f),
            Ok((Err(TryLockError::WouldBlock), _)) => {
                let copy = copies.join(format!("{COPY}{}", std::process::id()));
                // (held before there is a folder for another run to find)
                let own = std::fs::create_dir_all(copies).and_then(|()| hold_copy(&copy));
                let own = own.inspect_err(|e| log::warn!("the brush library's copy couldn't be held: {e}")).ok();
                let _ = std::fs::remove_dir_all(&copy);
                if let Err(e) = copy_folder(&dir, &copy) {
                    log::warn!("the brush library couldn't be copied whole for this window: {e}");
                }
                log::info!("the brush library is another ProCraft's: this one paints with a copy of it");
                return Self { dir: copy, copied: true, _lock: own };
            }
            Ok((Err(TryLockError::Error(e)), _)) | Err(e) => {
                log::warn!("the brush library couldn't be held for this run alone: {e}");
                None
            }
        };
        // the copies of runs that ended go; a second run's, still open, stays as this third one starts
        if lock.is_some() {
            clear_copies(copies);
        }
        Self { dir, copied: false, _lock: lock }
    }
}

/// Copies folder `from` (nothing, if it isn't there) into `to`.
fn copy_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    if !from.is_dir() {
        return Ok(());
    }
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let into = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_folder(&entry.path(), &into)?;
        } else {
            std::fs::copy(entry.path(), into)?;
        }
    }
    Ok(())
}

/// The locks' folder.
pub fn locks() -> PathBuf {
    crate::files::app_dir().join("open")
}

/// The lock's file name for the artwork in folder `dir`: its last two folders (a stack's artworks lie in it).
fn lock_name(dir: &str) -> String {
    let parts: Vec<&str> = dir.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    let last = parts.get(parts.len().saturating_sub(2)..).unwrap_or_default().join("-");
    let mut name: String = last.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).collect();
    name.push_str(".lock");
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A second run (its own locks on the same files) can't take an artwork the first has open, may
    /// take another, and takes it once the first let go.
    #[test]
    fn an_artwork_is_open_in_one_run_at_a_time() {
        let locks = std::env::temp_dir().join(format!("procraft-held-{}", std::process::id()));
        let (mut first, mut second) = (Held::default(), Held::default());
        assert!(first.take("g/artworks/a", &locks));
        assert!(first.take("g/artworks/a", &locks), "its own again");
        assert!(!second.take("g/artworks/a", &locks), "open in the first");
        assert!(second.take("g/artworks/b", &locks));
        first.keep_only(&["g/artworks/a"]);
        assert!(!second.take("g/artworks/a", &locks));
        first.keep_only(&[]);
        assert!(second.take("g/artworks/a", &locks), "let go");
        drop(second);
        let _ = std::fs::remove_dir_all(&locks);
    }

    /// An artwork open in one run is known as open in the others, by itself and by the stack it lies in,
    /// until it is left.
    #[test]
    fn an_artwork_open_elsewhere_is_known_and_the_stack_it_is_in() {
        let root = std::env::temp_dir().join(format!("procraft-held-elsewhere-{}", std::process::id()));
        let locks = root.join("open");
        let folder = |name: &str| {
            let dir = root.join("artworks").join(name);
            std::fs::create_dir_all(&dir).expect("a folder");
            dir.to_string_lossy().into_owned()
        };
        let (stack, inside, beside) = (folder("pair"), folder("pair/a"), folder("b"));
        assert!(!open_elsewhere(&inside, &locks), "no locks yet");
        let mut first = Held::default();
        assert!(first.take(&inside, &locks));
        assert!(open_elsewhere(&inside, &locks) && open_elsewhere(&stack, &locks));
        assert!(!open_elsewhere(&beside, &locks));
        first.keep_only(&[]);
        assert!(!open_elsewhere(&inside, &locks) && !open_elsewhere(&stack, &locks));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A second run started beside the first has the brush library's copy: what it writes leaves the
    /// first's library alone. Started once the first ended, a run has the library itself, and the copy goes.
    #[test]
    fn a_second_run_leaves_the_first_ones_brush_library_alone() {
        let root = std::env::temp_dir().join(format!("procraft-held-brushes-{}", std::process::id()));
        let (dir, locks, copies) = (root.join("brushes"), root.join("open"), root.join("copies"));
        std::fs::create_dir_all(dir.join("grains")).expect("folders");
        std::fs::create_dir_all(&copies).expect("a folder");
        std::fs::write(dir.join("library.json"), "first").expect("a library");
        std::fs::write(dir.join("grains").join("a"), "grain").expect("a grain");
        let first = Brushes::take(dir.clone(), &locks, &copies);
        assert!(!first.copied && first.dir == dir);
        let second = Brushes::take(dir.clone(), &locks, &copies);
        assert!(second.copied && second.dir != dir);
        assert_eq!(std::fs::read(second.dir.join("grains").join("a")).expect("copied"), b"grain");
        std::fs::write(second.dir.join("library.json"), "second").expect("written");
        assert_eq!(std::fs::read(dir.join("library.json")).expect("kept"), b"first");
        drop((first, second));
        let third = Brushes::take(dir.clone(), &locks, &copies);
        assert!(!third.copied && third.dir == dir);
        assert_eq!(std::fs::read_dir(&copies).expect("the folder").count(), 0, "the copy is left");
        drop(third);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The first run ended and a third started while the second goes on: the third has the library, and
    /// the second's copy is left whole; it goes once the second ended too. One a run that crashed left,
    /// its lock gone or not, goes at once.
    #[test]
    fn a_third_run_leaves_the_copy_a_second_still_paints_with() {
        let root = std::env::temp_dir().join(format!("procraft-held-third-{}", std::process::id()));
        let (dir, locks, copies) = (root.join("brushes"), root.join("open"), root.join("copies"));
        for made in [&dir, &copies.join(format!("{COPY}1")), &copies.join(format!("{COPY}2"))] {
            std::fs::create_dir_all(made).expect("a folder");
            std::fs::write(made.join("library.json"), "brushes").expect("a library");
        }
        std::fs::write(copies.join(format!("{COPY}2.lock")), "").expect("a lock left");
        let first = Brushes::take(dir.clone(), &locks, &copies);
        assert_eq!(std::fs::read_dir(&copies).expect("the folder").count(), 0, "those left stay");
        let second = Brushes::take(dir.clone(), &locks, &copies);
        assert!(second.copied);
        drop(first);
        let third = Brushes::take(dir.clone(), &locks, &copies);
        assert!(!third.copied);
        assert_eq!(std::fs::read(second.dir.join("library.json")).expect("the second's copy is gone"), b"brushes");
        drop((second, third));
        let _fourth = Brushes::take(dir.clone(), &locks, &copies);
        assert_eq!(std::fs::read_dir(&copies).expect("the folder").count(), 0, "the copy is left");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Without a folder for the locks an artwork still opens.
    #[test]
    fn an_artwork_opens_where_no_lock_can_be_made() {
        let file = std::env::temp_dir().join(format!("procraft-held-file-{}", std::process::id()));
        std::fs::write(&file, b"not a folder").expect("a file");
        assert!(Held::default().take("g/a", &file));
        let _ = std::fs::remove_file(&file);
    }
}
