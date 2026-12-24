//! Room on the device for what the app keeps. A write of the user's work that finds the storage
//! full (no space left, a quota met, the disk full) fails soft: the artwork stays open and paints
//! from memory, its last save stays whole (a save is written beside its files and put in place only
//! once all of it is written), the time-lapse pauses, and the apps say so once, as [`NO_ROOM`]
//! puts it, whichever write meets it first, until a save of the artwork works again.
//!
//! The core's files are written through [`write`] and [`create`], which note a full storage as
//! they meet it. In tests they also meet the full disks a test makes ([`FullDisk`]): so many bytes
//! taken, the rest refused as a real disk refuses it, the file left partly written.

use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// What the apps say, once, when the storage is full.
pub const NO_ROOM: &str = crate::message!("Not enough storage: free some space to keep saving");

/// The system's numbers for a full storage: no space left, and a quota met.
#[cfg(windows)]
const FULL_CODES: [i32; 2] = [112, 39]; // ERROR_DISK_FULL, ERROR_HANDLE_DISK_FULL
#[cfg(target_vendor = "apple")]
const FULL_CODES: [i32; 2] = [28, 69]; // ENOSPC, EDQUOT
#[cfg(not(any(windows, target_vendor = "apple")))]
const FULL_CODES: [i32; 2] = [28, 122]; // ENOSPC, EDQUOT

/// Where the storage stands: found full since a save last worked there, and whether that was told.
struct Room {
    full: bool,
    told: bool,
}

static ROOM: Mutex<Room> = Mutex::new(Room { full: false, told: false });

/// How many writes have found the storage full since the app started.
static FULL_WRITES: AtomicU64 = AtomicU64::new(0);

fn room() -> MutexGuard<'static, Room> {
    ROOM.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether `e` is the storage being full.
pub(crate) fn is_full(e: &io::Error) -> bool {
    matches!(e.kind(), io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded)
        || e.raw_os_error().is_some_and(|code| FULL_CODES.contains(&code))
}

/// Whether `reason`, an error made into text (a failed save's), says the storage was full.
pub(crate) fn says_full(reason: &str) -> bool {
    let reason = reason.to_lowercase();
    FULL_CODES.iter().any(|code| reason.contains(&format!("(os error {code})")))
        || ["no space left", "no storage space", "not enough space", "quota exceeded", "enospc"]
            .iter()
            .any(|words| reason.contains(words))
}

/// `e`, noted if it is the storage being full.
pub(crate) fn noted(e: io::Error) -> io::Error {
    if is_full(&e) {
        FULL_WRITES.fetch_add(1, Ordering::Relaxed);
        found_full();
    }
    e
}

/// A write found the storage full.
pub(crate) fn found_full() {
    room().full = true;
}

/// Whether a write has found the storage full since a save last worked after one did.
pub(crate) fn full() -> bool {
    room().full
}

/// A save worked after one found the storage full: there is room again, and the next time it fills
/// is told again.
pub(crate) fn room_again() {
    *room() = Room { full: false, told: false };
}

/// Whether to tell now that the storage is full: the first time since it last had room (noted as
/// told).
pub(crate) fn tell_full() -> bool {
    let mut room = room();
    room.full = true;
    !std::mem::replace(&mut room.told, true)
}

/// How many of the core's writes have found the storage full since the app started: one that
/// changed over an import that failed was the storage full, for the apps to say so.
#[uniffi::export]
pub fn storage_full_writes() -> u64 {
    full_writes()
}

pub(crate) fn full_writes() -> u64 {
    FULL_WRITES.load(Ordering::Relaxed)
}

/// What to tell of a save that failed for `reason` (its error), if anything: the storage being full
/// is told once ([`NO_ROOM`]), by whichever failure meets it first (a save, the time-lapse), until a
/// save works again; any other failure as [`crate::save_failure_said`] puts it.
#[uniffi::export]
pub fn save_failure_to_tell(reason: String) -> Option<String> {
    if says_full(&reason) {
        tell_full().then(|| crate::tr(NO_ROOM).to_owned())
    } else {
        Some(crate::save_failure_said(reason))
    }
}

/// What is asked when an artwork being left couldn't be saved for `reason` (the save's error),
/// whether it had been saved before (`ever_saved`): a title, and what it says, which tells what
/// leaving without saving loses. The storage full says so first, plainly.
pub(crate) fn leave_unsaved_said(reason: &str, ever_saved: bool) -> (String, String) {
    let loses = if ever_saved {
        crate::tr("Leaving without saving loses the changes made since it was last saved.")
    } else {
        crate::tr("Leaving without saving loses this artwork.")
    };
    if says_full(reason) {
        (
            crate::tr("Not enough storage").to_owned(),
            crate::trf("Free some space to keep saving. {0}", &[("0", &loses)]),
        )
    } else {
        (crate::tr("This artwork couldn't be saved").to_owned(), loses.to_owned())
    }
}

/// Whether `reason` (a failed write's or import's error) was the storage being full, for the apps
/// to say so rather than that the file was wrong.
#[uniffi::export]
pub fn storage_was_full(reason: String) -> bool {
    says_full(&reason)
}

/// The bytes free where the folder `dir` is, as the system tells; none where it isn't asked (Windows)
/// or doesn't say.
pub(crate) fn free_at(dir: &Path) -> Option<u64> {
    #[cfg(test)]
    if let Some(disk) = simulated::disk_for(dir) {
        return disk.told();
    }
    #[cfg(unix)]
    {
        // (a new artwork's folder isn't made yet: the one it goes in)
        let at = dir.ancestors().find(|d| d.is_dir())?;
        let stat = rustix::fs::statvfs(at).ok()?;
        Some(stat.f_bavail.saturating_mul(stat.f_frsize))
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        None
    }
}

/// Writes `bytes` to the file at `path` (made, or cut to nothing first), as `std::fs::write` does;
/// a full storage noted.
pub(crate) fn write(path: impl AsRef<Path>, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    create(path.as_ref())?.write_all(bytes.as_ref())
}

/// The bytes of the file at `path` put on the disk itself, not left for the system to write when it
/// likes. An error only where they had no room there; a disk that can't be asked keeps them as it
/// always did, said in the log.
pub(crate) fn flush(path: &Path) -> io::Result<()> {
    #[cfg(test)]
    FLUSHED.with_borrow_mut(|f| f.push(path.to_path_buf()));
    #[cfg(test)]
    simulated::stall(path);
    let flushed = std::fs::OpenOptions::new().write(true).open(path).and_then(|f| f.sync_all());
    match flushed.map_err(noted) {
        Err(e) if says_full(&e.to_string()) => Err(e),
        Err(e) => {
            log::warn!("{} not flushed to the disk: {e}", path.display());
            Ok(())
        }
        Ok(()) => Ok(()),
    }
}

#[cfg(test)]
std::thread_local! {
    /// The files this thread flushed, in order.
    pub(crate) static FLUSHED: std::cell::RefCell<Vec<std::path::PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Writes `bytes` to the file at `path` whole or not at all: beside it, put on the disk itself, then
/// renamed over it, so that a write cut short leaves what was there. (Renamed before it was on the
/// disk, a power cut just after could leave the file blank.)
pub fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let next = path.with_extension("next");
    // (one cut short, the disk full, goes: it would only take room)
    write(&next, bytes).and_then(|()| flush(&next)).and_then(|()| std::fs::rename(&next, path)).inspect_err(|_| {
        let _ = std::fs::remove_file(&next);
    })
}

/// Takes away the file at `path`, as `std::fs::remove_file` does: its room is free for what is
/// written next.
pub(crate) fn remove(path: &Path) -> io::Result<()> {
    #[cfg(test)]
    let freed = simulated::disk_for(path).map(|disk| (disk, std::fs::metadata(path).map_or(0, |m| m.len())));
    std::fs::remove_file(path)?;
    #[cfg(test)]
    if let Some((disk, bytes)) = freed {
        disk.give(bytes);
    }
    Ok(())
}

/// Why a file of the person's (a library of brushes, the palettes) couldn't be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unread {
    /// None is there.
    Gone,
    /// It was read, and isn't what it should be: cut short by a power cut, or a form a newer version
    /// of the app gave it.
    Damaged,
    /// It is there but can't be read just now (another program has it open, it isn't this user's to
    /// read, its disk doesn't answer): it may be whole, so it is never moved nor written over.
    NotNow,
}

/// The text of the person's file at `path`, or why it can't be had.
pub(crate) fn read_text(path: &Path) -> Result<String, Unread> {
    let bytes = std::fs::read(path).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            return Unread::Gone;
        }
        log::warn!("{} can't be read just now: {e}", path.display());
        Unread::NotNow
    })?;
    String::from_utf8(bytes).map_err(|_| Unread::Damaged)
}

/// What `read` reads, tried again for a third of a second while its file can't be read just now: a
/// virus checker or a backup has it open for a moment, or it is being replaced.
pub(crate) fn read_soon<T>(mut read: impl FnMut() -> Result<T, Unread>) -> Result<T, Unread> {
    for wait in [20, 80, 230] {
        match read() {
            Err(Unread::NotNow) => std::thread::sleep(std::time::Duration::from_millis(wait)),
            other => return other,
        }
    }
    read()
}

/// Whether a file with anything in it is at `path`, or may be (it can't be told).
pub(crate) fn holds_something(path: &Path) -> bool {
    match std::fs::metadata(path) {
        Ok(meta) => meta.len() > 0,
        Err(e) => e.kind() != io::ErrorKind::NotFound,
    }
}

/// What a file of the person's that is there but couldn't be read is called once it is set aside:
/// its own name with this after it (and a number after that, for a later one of the same name).
pub(crate) const UNREADABLE: &str = ".unreadable";

/// Sets the file at `path`, there but [`Unread::Damaged`], aside beside itself under a name of its own
/// ([`UNREADABLE`]) before what is used in its place is written over it: what it held (a library of
/// brushes, the palettes) can still be got back from it by hand. Where it went; none if no file is
/// there, it holds nothing, or it couldn't be moved (it stays where it is, said in the log).
pub fn set_unreadable_aside(path: &Path) -> Option<std::path::PathBuf> {
    let name = path.file_name()?.to_str()?;
    let held = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    if held.len() == 0 {
        return None;
    }
    let aside = (1..=9999u32)
        .map(|n| match n {
            1 => path.with_file_name(format!("{name}{UNREADABLE}")),
            n => path.with_file_name(format!("{name}{UNREADABLE}-{n}")),
        })
        .find(|aside| !aside.exists())?;
    match std::fs::rename(path, &aside) {
        Ok(()) => {
            log::warn!("{} couldn't be read: kept as {}", path.display(), aside.display());
            Some(aside)
        }
        Err(e) => {
            log::error!("{} couldn't be read, nor set aside: {e}", path.display());
            None
        }
    }
}

/// The files set aside in folder `dir` (see [`set_unreadable_aside`]).
pub(crate) fn unreadable_in(dir: &Path) -> Vec<std::path::PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.contains(UNREADABLE)))
        .collect()
}

/// The file at `path` made to be written (cut to nothing if it is there), as `File::create`
/// makes it; a full storage noted as its writes meet it.
pub(crate) fn create(path: &Path) -> io::Result<File> {
    #[cfg(test)]
    simulated::stall(path);
    let file = std::fs::File::create(path).map_err(noted)?;
    Ok(File {
        file,
        #[cfg(test)]
        disk: simulated::disk_for(path),
    })
}

/// A file being written (see [`create`]).
pub(crate) struct File {
    file: std::fs::File,
    /// The full disk a test made it on, if it did.
    #[cfg(test)]
    disk: Option<std::sync::Arc<simulated::Disk>>,
}

impl Write for File {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        #[cfg(test)]
        let buf = match &self.disk {
            Some(disk) => match disk.take(buf.len()) {
                0 if !buf.is_empty() => return Err(noted(disk.refuse())),
                n => buf.get(..n).unwrap_or(buf),
            },
            None => buf,
        };
        self.file.write(buf).map_err(noted)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush().map_err(noted)
    }
}

impl io::Seek for File {
    fn seek(&mut self, to: io::SeekFrom) -> io::Result<u64> {
        self.file.seek(to)
    }
}

/// The full disks tests make: a folder whose writes, through [`write`] and [`create`], take so
/// many bytes in all and then fail as a full storage's do.
#[cfg(test)]
pub(crate) mod simulated {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, Mutex, PoisonError};
    use std::time::{Duration, Instant};

    pub(crate) struct Disk {
        root: PathBuf,
        /// Bytes it still takes, and whether it says so when asked what is free.
        room: Mutex<u64>,
        says: std::sync::atomic::AtomicBool,
        /// Bytes written to it, and writes it refused.
        pub(crate) taken: AtomicU64,
        pub(crate) refused: AtomicU64,
    }

    static DISKS: Mutex<Vec<Arc<Disk>>> = Mutex::new(Vec::new());

    /// The full disk `path` is on, if a test made one there.
    pub(crate) fn disk_for(path: &Path) -> Option<Arc<Disk>> {
        DISKS.lock().unwrap_or_else(PoisonError::into_inner).iter().find(|d| path.starts_with(&d.root)).cloned()
    }

    impl Disk {
        /// Of a write of `want` bytes, how many it takes.
        pub(crate) fn take(&self, want: usize) -> usize {
            let mut room = self.room.lock().unwrap_or_else(PoisonError::into_inner);
            let n = (*room).min(want as u64);
            *room -= n;
            self.taken.fetch_add(n, Ordering::Relaxed);
            n as usize
        }

        /// `bytes` of it free again.
        pub(crate) fn give(&self, bytes: u64) {
            let mut room = self.room.lock().unwrap_or_else(PoisonError::into_inner);
            *room = room.saturating_add(bytes);
        }

        /// The bytes free, where it says.
        pub(crate) fn told(&self) -> Option<u64> {
            let room = *self.room.lock().unwrap_or_else(PoisonError::into_inner);
            self.says.load(Ordering::Relaxed).then_some(room)
        }

        /// A write refused: the error a full storage gives here.
        pub(crate) fn refuse(&self) -> std::io::Error {
            self.refused.fetch_add(1, Ordering::Relaxed);
            std::io::Error::from_raw_os_error(super::FULL_CODES[0])
        }
    }

    /// A full disk at a folder (and in it), while this is held.
    pub(crate) struct FullDisk(Arc<Disk>);

    impl FullDisk {
        /// The folder `root` is a disk with `room` bytes left.
        pub(crate) fn at(root: &Path, room: u64) -> FullDisk {
            let disk = Arc::new(Disk {
                root: root.to_path_buf(),
                room: Mutex::new(room),
                says: std::sync::atomic::AtomicBool::new(false),
                taken: AtomicU64::new(0),
                refused: AtomicU64::new(0),
            });
            DISKS.lock().unwrap_or_else(PoisonError::into_inner).push(Arc::clone(&disk));
            FullDisk(disk)
        }

        /// It says from now on what it has free, as a system does (or no longer).
        pub(crate) fn say(&self, says: bool) {
            self.0.says.store(says, Ordering::Relaxed);
        }

        /// `bytes` more made room for (files deleted elsewhere).
        pub(crate) fn make_room(&self, bytes: u64) {
            self.0.give(bytes);
        }

        /// Bytes written to it so far, and writes it refused.
        pub(crate) fn taken(&self) -> u64 {
            self.0.taken.load(Ordering::Relaxed)
        }

        pub(crate) fn refused(&self) -> u64 {
            self.0.refused.load(Ordering::Relaxed)
        }
    }

    impl Drop for FullDisk {
        fn drop(&mut self) {
            DISKS.lock().unwrap_or_else(PoisonError::into_inner).retain(|d| !Arc::ptr_eq(d, &self.0));
        }
    }

    /// A disk that stands still now and then, as a tablet's storage or a busy PC's disk does, for all
    /// that is asked of it (a file made or flushed) meanwhile: as long as `stalls` says, over and over,
    /// `between` after it last did. (By time, not by files: a drawing's saves write a file for each of
    /// its strokes, so one that stood still at each ninth file took longer the longer the last had.)
    struct Slow {
        root: PathBuf,
        stalls: Vec<Duration>,
        between: Duration,
        /// How often it stood still, and until when it last did.
        stood: Mutex<(usize, Option<Instant>)>,
        /// When each file was made or flushed.
        asked: Mutex<Vec<Instant>>,
    }

    static SLOW: Mutex<Vec<Arc<Slow>>> = Mutex::new(Vec::new());

    /// Waits where the disk `path` is on stands still.
    pub(crate) fn stall(path: &Path) {
        // (the list let go before the wait: other tests' files aren't on this disk)
        let slow = {
            let all = SLOW.lock().unwrap_or_else(PoisonError::into_inner);
            all.iter().find(|d| path.starts_with(&d.root)).cloned()
        };
        let Some(slow) = slow else { return };
        let now = Instant::now();
        slow.asked.lock().unwrap_or_else(PoisonError::into_inner).push(now);
        let until = {
            let mut stood = slow.stood.lock().unwrap_or_else(PoisonError::into_inner);
            let (n, last) = *stood;
            match last {
                Some(until) if now < until + slow.between => until,
                _ => {
                    let until = now + slow.stalls.get(n % slow.stalls.len().max(1)).copied().unwrap_or_default();
                    *stood = (n + 1, Some(until));
                    until
                }
            }
        };
        std::thread::sleep(until.saturating_duration_since(now));
    }

    /// Such a disk at a folder (and in it), while this is held.
    pub(crate) struct SlowDisk(Arc<Slow>);

    impl SlowDisk {
        pub(crate) fn at(root: &Path, between: Duration, stalls: Vec<Duration>) -> SlowDisk {
            let (stood, asked) = (Mutex::new((0, None)), Mutex::default());
            let slow = Arc::new(Slow { root: root.to_path_buf(), stalls, between, stood, asked });
            SLOW.lock().unwrap_or_else(PoisonError::into_inner).push(Arc::clone(&slow));
            SlowDisk(slow)
        }

        /// The files made or flushed from `from` to `to`.
        pub(crate) fn asked(&self, from: Instant, to: Instant) -> usize {
            let asked = self.0.asked.lock().unwrap_or_else(PoisonError::into_inner);
            asked.iter().filter(|&&at| at >= from && at < to).count()
        }
    }

    impl Drop for SlowDisk {
        fn drop(&mut self) {
            SLOW.lock().unwrap_or_else(PoisonError::into_inner).retain(|d| !Arc::ptr_eq(d, &self.0));
        }
    }

    /// Held by each test that fills a disk: the storage's state is the app's, one at a time.
    pub(crate) static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    /// The storage's state as the app starts (for a test that fills a disk, under [`ONE_AT_A_TIME`]).
    pub(crate) fn fresh() {
        super::room_again();
    }
}

#[cfg(test)]
pub(crate) use simulated::FullDisk;

#[cfg(test)]
mod tests {
    use super::*;

    /// An empty folder of the test's own.
    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("procraft-storage-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A small file kept whole is on the disk itself before it takes the last one's place, and one the
    /// disk has no room for leaves the last one, and nothing beside it.
    #[test]
    fn a_file_kept_whole_is_on_the_disk_before_it_takes_the_last_ones_place() {
        let dir = folder("whole");
        let file = dir.join("gestures");
        write_whole(&file, b"first").unwrap();
        FLUSHED.take();
        write_whole(&file, b"second").unwrap();
        assert_eq!(FLUSHED.take(), [dir.join("gestures.next")]);
        assert_eq!(std::fs::read(&file).unwrap(), b"second");
        let full = FullDisk::at(&dir, 3);
        assert!(write_whole(&file, b"the third").is_err());
        drop(full);
        assert_eq!(std::fs::read(&file).unwrap(), b"second");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A full disk takes what fits and then refuses the rest as a real one does: the file written
    /// as far as there was room, the error the system's for no space, the storage noted full.
    #[test]
    fn a_full_disk_takes_what_fits_then_refuses_as_the_system_does() {
        let _one = simulated::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        simulated::fresh();
        let dir = folder("takes");
        let disk = FullDisk::at(&dir, 1000);
        let before = full_writes();
        write(dir.join("a"), [1u8; 600]).unwrap();
        let e = write(dir.join("b"), [2u8; 600]).unwrap_err();
        assert!(is_full(&e), "{e}");
        assert!(says_full(&e.to_string()), "{e}");
        assert_eq!(std::fs::read(dir.join("b")).unwrap().len(), 400, "written as far as there was room");
        assert_eq!((disk.taken(), disk.refused()), (1000, 1));
        assert_eq!(full_writes() - before, 1);
        assert!(full());
        // elsewhere, writes go on
        let other = folder("takes-other");
        write(other.join("c"), [3u8; 5000]).unwrap();
        // room made: written whole again
        disk.make_room(600);
        write(dir.join("b"), [2u8; 600]).unwrap();
        assert_eq!(std::fs::read(dir.join("b")).unwrap(), [2u8; 600]);
        drop(disk);
        write(dir.join("d"), [4u8; 100_000]).unwrap();
        simulated::fresh();
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&other);
    }

    /// The storage full is told once, by whichever failure meets it first, until a save works
    /// again; other failures are told as they were.
    #[test]
    fn the_storage_full_is_told_once_until_a_save_works_again() {
        let _one = simulated::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        simulated::fresh();
        let reasons = [
            "writing a layer: No space left on device (os error 28)",
            "saving: There is not enough space on the disk. (os error 112)",
            "saving: no storage space",
            "writing the artwork: Disk quota exceeded (os error 122)",
        ];
        let told: Vec<Option<String>> = reasons.iter().map(|r| save_failure_to_tell((*r).to_owned())).collect();
        assert_eq!(told.iter().flatten().count(), 1, "{told:?}");
        assert_eq!(told[0].as_deref(), Some(NO_ROOM));
        // another failure still says what it is
        assert_eq!(
            save_failure_to_tell("making the folder: Access is denied. (os error 5)".into()).as_deref(),
            Some("This artwork couldn't be saved.")
        );
        // a save worked: the next fill told again
        room_again();
        assert_eq!(save_failure_to_tell(reasons[0].to_owned()).as_deref(), Some(NO_ROOM));
        assert_eq!(save_failure_to_tell(reasons[0].to_owned()), None);
        simulated::fresh();
        // what isn't the storage full isn't taken for it
        for other in [
            "Access is denied. (os error 5)",
            "Not a directory (os error 20)",
            "The system cannot find the path specified. (os error 3)",
        ] {
            assert!(!says_full(other), "{other}");
        }
    }

    /// A real full device (Linux's /dev/full refuses every write with no space left) is told as
    /// full, as the apps meet it.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_systems_own_full_device_reads_as_full() {
        let _one = simulated::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let e = write("/dev/full", [0u8; 4096]).unwrap_err();
        assert!(is_full(&e), "{e}");
        assert!(says_full(&format!("saving: {e}")), "{e}");
        simulated::fresh();
    }
}
