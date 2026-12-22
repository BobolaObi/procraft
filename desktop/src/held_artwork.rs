//! An artwork is open in one ProCraft at a time: a second one started beside it (from the Start menu, or by
//! a file opened with it) would save over what the first keeps saving, each deleting the layers it doesn't know.
//! While an artwork is open a file named for it stands locked in the app's folder; the system lets the lock go
//! with the process, however it ends.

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

    /// Without a folder for the locks an artwork still opens.
    #[test]
    fn an_artwork_opens_where_no_lock_can_be_made() {
        let file = std::env::temp_dir().join(format!("procraft-held-file-{}", std::process::id()));
        std::fs::write(&file, b"not a folder").expect("a file");
        assert!(Held::default().take("g/a", &file));
        let _ = std::fs::remove_file(&file);
    }
}
