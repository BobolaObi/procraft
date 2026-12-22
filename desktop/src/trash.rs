//! Artworks and stacks deleted in the gallery go to the system's own trash (the Recycle Bin on
//! Windows, the Trash on a Mac, the desktop's trash on Linux), not erased: one deleted by mistake,
//! or deleted because it looked lost (Discord, 12-02: an artwork whose layers a GPU had filled with
//! garbage, deleted, gone for good though an earlier version of it was still on the disk), comes
//! back from there. The gallery's Delete asks saying where they go ([`DELETED_GO`]).
//! Nothing is erased unasked: what the trash doesn't take is tried again while something still uses
//! its files ([`Deletes`]), then stays, and the gallery asks whether to erase it for good
//! ([`for_good`], [`erase`]). Where the system asked that itself and was told no, it stays too.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use procraft_core::{tr, trf};

/// How the gallery's Delete question ends: where deleted artworks go, by the name the system's
/// trash goes by (in place of the tablets' "This can't be undone.").
#[cfg(windows)]
pub const DELETED_GO: &str =
    procraft_core::message!("Deleted artworks go to the Recycle Bin, where you can get them back.");
#[cfg(target_os = "macos")]
pub const DELETED_GO: &str = procraft_core::message!("Deleted artworks go to the Trash, where you can get them back.");
#[cfg(all(unix, not(target_os = "macos")))]
pub const DELETED_GO: &str = procraft_core::message!("Deleted artworks go to the trash, where you can get them back.");

/// Why something didn't go to the trash.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// The user, asked whether to erase it for good, said no (or it was left for want of an answer).
    #[cfg_attr(not(windows), allow(dead_code))]
    Kept,
    /// The trash can't take it.
    CantTake(String),
}

impl From<&str> for Refused {
    fn from(why: &str) -> Self {
        Refused::CantTake(why.to_owned())
    }
}

/// How something is put in the trash: [`to_trash`], or a test's.
pub type ToTrash = Box<dyn FnMut(&Path) -> Result<(), Refused>>;

/// What the trash didn't take is tried again this often, for this long after the app itself last had
/// its files in hand. Only Windows holds on to a folder whose files are open; elsewhere a no is a no.
const AGAIN: Duration = Duration::from_millis(150);
const TRY_FOR: Duration = Duration::from_millis(if cfg!(windows) { 1500 } else { 0 });
/// The longest the app's own work with the files is waited for.
const HELD_AT_MOST: Duration = Duration::from_secs(20);

/// An artwork or stack being deleted: its folder, and its name as the gallery shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Doomed {
    pub dir: String,
    pub name: String,
}

/// Artworks and stacks on their way into the system's trash.
pub struct Deletes {
    to_trash: ToTrash,
    /// Those it hasn't taken yet, since when, when the app last had their files in hand, and when
    /// they were last tried.
    waiting: Vec<Doomed>,
    began: Instant,
    held: Instant,
    tried: Instant,
}

impl Deletes {
    pub fn new(to_trash: ToTrash) -> Deletes {
        let now = Instant::now();
        Deletes { to_trash, waiting: Vec::new(), began: now, held: now, tried: now }
    }

    /// Puts `doomed` in the trash; what it doesn't take at once waits ([`Self::go_on`]).
    pub fn start(&mut self, doomed: Vec<Doomed>, now: Instant) {
        self.waiting.extend(doomed);
        (self.began, self.held) = (now, now);
        self.try_again(now);
    }

    /// Whether some are still waiting to be taken.
    pub fn under_way(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// Tries those waiting again when it is time, `held` while the app itself still works with
    /// artworks' files. Those the trash won't take, once it is given up: still where they were.
    pub fn go_on(&mut self, now: Instant, held: bool) -> Vec<Doomed> {
        if self.waiting.is_empty() {
            return Vec::new();
        }
        if held {
            self.held = now;
        }
        let over =
            now.duration_since(self.began) >= HELD_AT_MOST || (!held && now.duration_since(self.held) >= TRY_FOR);
        if over || now.duration_since(self.tried) >= AGAIN {
            self.try_again(now);
        }
        if over { std::mem::take(&mut self.waiting) } else { Vec::new() }
    }

    fn try_again(&mut self, now: Instant) {
        self.tried = now;
        let Deletes { to_trash, waiting, .. } = self;
        waiting.retain(|d| {
            let path = Path::new(&d.dir);
            // gone already
            if matches!(path.try_exists(), Ok(false)) {
                return false;
            }
            match to_trash(path) {
                Ok(()) => log::info!("an artwork's folder put in the system's trash"),
                Err(Refused::Kept) => log::info!("an artwork's folder kept: it wasn't to be erased for good"),
                Err(Refused::CantTake(e)) => {
                    log::warn!("the system's trash didn't take an artwork's folder: {e}");
                    return true;
                }
            }
            false
        });
    }
}

/// What is asked about `kept`, which the trash didn't take: the title and what it says.
pub fn for_good(kept: &[Doomed]) -> (String, String) {
    let message = match kept {
        [one] => trf(
            "\u{201c}{0}\u{201d} couldn't be put where you can get it back, so it was kept. Deleting it for good can't be undone.",
            &[("0", &one.name)],
        ),
        _ => trf(
            "{0} items couldn't be put where you can get them back, so they were kept. Deleting them for good can't be undone.",
            &[("0", &kept.len())],
        ),
    };
    (tr("Delete for good?").to_owned(), message)
}

/// Erases the artwork or stack in `dir` for good, as the person chose; false if it is still there.
/// It takes another name first, which nothing with a file of it open allows (on Windows): it goes
/// whole or stays whole, never half erased.
pub fn erase(store: &procraft_core::ArtworkStore, dir: &str) -> bool {
    let path = Path::new(dir);
    if matches!(path.try_exists(), Ok(false)) {
        return true;
    }
    let aside = (0..100).map(|n| PathBuf::from(format!("{dir}.erased{n}"))).find(|p| !p.exists());
    let Some(aside) = aside else { return false };
    if let Err(e) = std::fs::rename(path, &aside) {
        log::warn!("an artwork's folder couldn't be erased: {e}");
        return false;
    }
    store.delete(aside.to_string_lossy().into_owned());
    if aside.exists() {
        log::warn!("an artwork's folder couldn't be erased whole");
        let _ = std::fs::rename(&aside, path);
        return false;
    }
    log::info!("an artwork's folder erased for good, as chosen");
    true
}

/// What the shell's delete came to, by the code it gave, whether anything of it was called off, and
/// whether what was deleted is still `there`. Only a failure of the shell's own has the app ask:
/// a no comes back as a success called off, or as one of two codes.
#[cfg(any(test, windows))]
fn shell_said(code: i32, called_off: bool, there: bool) -> Result<(), Refused> {
    /// The shell's own code for a delete the user called off, and the system's.
    const CALLED_OFF: [i32; 2] = [0x75, 1223];
    if !there {
        Ok(())
    } else if code == 0 || called_off || CALLED_OFF.contains(&code) {
        Err(Refused::Kept)
    } else {
        Err(Refused::CantTake(format!("the shell said {code:#x}")))
    }
}

/// Moves the file or folder at `path` into the Recycle Bin, asking the system not to erase it for
/// good without saying so (one too big for the bin is asked about, over the app's window).
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn to_trash(path: &Path) -> Result<(), Refused> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW,
        SHFileOperationW,
    };
    use windows::core::PCWSTR;
    if !path.exists() {
        return Err("it isn't there".into());
    }
    // the path ended by two nulls (a list of one)
    let from: Vec<u16> = path.as_os_str().encode_wide().chain([0, 0]).collect();
    let flags = FOF_ALLOWUNDO.0 | FOF_NOCONFIRMATION.0 | FOF_NOERRORUI.0 | FOF_SILENT.0 | FOF_WANTNUKEWARNING.0;
    let mut op = SHFILEOPSTRUCTW {
        hwnd: crate::files::dialog_window().unwrap_or_default(),
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: u16::try_from(flags).unwrap_or(u16::MAX),
        ..Default::default()
    };
    // SAFETY: `op` names one path, null-ended twice, alive for the call; the window (if any) is the
    // app's own, on this thread
    let code = unsafe { SHFileOperationW(&mut op) };
    shell_said(code, op.fAnyOperationsAborted.as_bool(), path.exists())
}

/// Moves the file or folder at `path` into the Trash.
#[cfg(target_os = "macos")]
pub fn to_trash(path: &Path) -> Result<(), Refused> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, None)
        .map_err(|e| Refused::CantTake(e.localizedDescription().to_string()))
}

/// Moves the file or folder at `path` into the desktop's trash, as the freedesktop.org trash
/// specification lays it out: its note in `info` (written first, a name of its own), then it into
/// `files` under the same name. Only within one file system (a move, never a copy).
#[cfg(all(unix, not(target_os = "macos")))]
pub fn to_trash(path: &Path) -> Result<(), Refused> {
    let data = std::env::var_os("XDG_DATA_HOME")
        .filter(|d| !d.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/share")))
        .ok_or("no home folder")?;
    trash_into(&data.join("Trash"), path, std::time::SystemTime::now()).map_err(Refused::CantTake)
}

/// [`to_trash`] into the trash folder `trash`, deleted at `now`.
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn trash_into(trash: &Path, path: &Path, now: std::time::SystemTime) -> Result<(), String> {
    use std::io::Write;
    let (files, info) = (trash.join("files"), trash.join("info"));
    std::fs::create_dir_all(&files).and_then(|()| std::fs::create_dir_all(&info)).map_err(|e| e.to_string())?;
    let whole = std::path::absolute(path).map_err(|e| e.to_string())?;
    let base = whole.file_name().ok_or("no name")?.to_string_lossy().into_owned();
    for n in 1..1000 {
        let name = if n == 1 { base.clone() } else { format!("{base}.{n}") };
        if files.join(&name).exists() {
            continue;
        }
        // the note made new, so two deletes never take one name
        let note_path = info.join(format!("{name}.trashinfo"));
        let Ok(mut note) = std::fs::OpenOptions::new().write(true).create_new(true).open(&note_path) else {
            continue;
        };
        let text = format!(
            "[Trash Info]\nPath={}\nDeletionDate={}\n",
            percent_encoded(&whole.to_string_lossy()),
            deletion_date(now)
        );
        if let Err(e) = note.write_all(text.as_bytes()) {
            let _ = std::fs::remove_file(&note_path);
            return Err(e.to_string());
        }
        drop(note);
        return std::fs::rename(&whole, files.join(&name)).map_err(|e| {
            let _ = std::fs::remove_file(&note_path);
            e.to_string()
        });
    }
    Err("no name free in the trash".to_owned())
}

/// `path` as a trash note writes it: each byte but letters, digits, `-_.~` and `/` as `%XX`.
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn percent_encoded(path: &str) -> String {
    path.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// `at` as a trash note dates a deletion (`YYYY-MM-DDThh:mm:ss`, in UTC: the time zone isn't known
/// here).
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn deletion_date(at: std::time::SystemTime) -> String {
    let secs = at.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, rest) = (secs / 86_400, secs % 86_400);
    // the civil date of a day count (Howard Hinnant's days_from_civil, reversed)
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}", rest / 3600, rest % 3600 / 60, rest % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder put in the desktop's trash as the specification lays it out: moved whole into
    /// `files`, its note in `info` saying where it was (percent-encoded) and when; a second of the
    /// same name takes a name of its own beside it.
    #[test]
    fn a_folder_goes_into_the_trash_whole_with_its_note() {
        let root = std::env::temp_dir().join(format!("procraft-trash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let trash = root.join("Trash");
        let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_764_633_600 + 3 * 3600 + 4 * 60 + 5);
        for k in 0..2 {
            let artwork = root.join("art works").join("1f2e");
            std::fs::create_dir_all(artwork.join("layers")).unwrap();
            std::fs::write(artwork.join("artwork.json"), format!("doc {k}")).unwrap();
            trash_into(&trash, &artwork, at).unwrap();
            assert!(!artwork.exists(), "moved out");
        }
        assert_eq!(std::fs::read_to_string(trash.join("files/1f2e/artwork.json")).unwrap(), "doc 0");
        assert_eq!(std::fs::read_to_string(trash.join("files/1f2e.2/artwork.json")).unwrap(), "doc 1");
        let note = std::fs::read_to_string(trash.join("info/1f2e.trashinfo")).unwrap();
        assert!(note.starts_with("[Trash Info]\nPath="), "{note}");
        // (the folder's path as this system writes it, its separators encoded on Windows)
        let sep = percent_encoded(std::path::MAIN_SEPARATOR_STR);
        assert!(note.contains(&format!("art%20works{sep}1f2e\nDeletionDate=")), "{note}");
        assert!(note.ends_with("DeletionDate=2025-12-02T03:04:05\n"), "{note}");
        assert_eq!(deletion_date(at), "2025-12-02T03:04:05");
        assert_eq!(deletion_date(std::time::UNIX_EPOCH), "1970-01-01T00:00:00");
        assert_eq!(percent_encoded("/home/ä b/x"), "/home/%C3%A4%20b/x");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A gallery of its own on a temporary folder holding artworks named `names`.
    fn with_artworks(
        test: &str,
        names: &[&str],
    ) -> (PathBuf, std::sync::Arc<procraft_core::ArtworkStore>, Vec<Doomed>) {
        let root = std::env::temp_dir().join(format!("procraft-trash-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = procraft_core::ArtworkStore::open(root.join("gallery").to_string_lossy().into_owned());
        let doomed = names.iter().map(|name| {
            let dir = root.join("gallery").join(name);
            std::fs::create_dir_all(dir.join("layers")).unwrap();
            std::fs::write(dir.join("artwork.json"), "doc").unwrap();
            std::fs::write(dir.join("layers/1"), "paint").unwrap();
            Doomed { dir: dir.to_string_lossy().into_owned(), name: (*name).to_owned() }
        });
        let doomed = doomed.collect();
        (root, store, doomed)
    }

    fn whole(d: &Doomed) -> bool {
        let read = |f: &str| std::fs::read_to_string(Path::new(&d.dir).join(f)).unwrap_or_default();
        read("artwork.json") == "doc" && read("layers/1") == "paint"
    }

    /// "No" to erasing an artwork for good, asked by the system, leaves it whole and isn't asked again.
    /// (None of these goes near the system's own trash.)
    #[test]
    fn an_artwork_the_user_said_no_to_erasing_stays() {
        let (root, _, art) = with_artworks("no", &["a"]);
        // each way the shell tells of a no: called off, or a code of its own
        for (code, called_off) in [(0, true), (0, false), (0x75, false), (1223, false), (1223, true)] {
            let mut deletes = Deletes::new(Box::new(move |path| shell_said(code, called_off, path.exists())));
            deletes.start(art.clone(), Instant::now());
            assert!(!deletes.under_way(), "{code:#x} {called_off}");
            assert!(whole(&art[0]), "{code:#x} {called_off}");
        }
        assert_eq!(shell_said(0, false, false), Ok(()));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// What the trash can't take stays whole and is handed back to be asked about, all at once; what
    /// it took, and what was gone already, isn't.
    #[test]
    fn what_the_trash_can_not_take_stays_and_is_asked_about_together() {
        let (root, _, art) = with_artworks("refused", &["a", "b", "c", "d"]);
        std::fs::remove_dir_all(&art[3].dir).unwrap();
        let mut deletes = Deletes::new(Box::new(|path| {
            if path.ends_with("b") {
                std::fs::remove_dir_all(path).unwrap();
            }
            shell_said(0x78, false, path.exists())
        }));
        let start = Instant::now();
        deletes.start(art.clone(), start);
        assert!(deletes.under_way());
        let kept = deletes.go_on(start + TRY_FOR, false);
        assert_eq!(kept, [art[0].clone(), art[2].clone()]);
        assert!(!deletes.under_way());
        assert!(whole(&art[0]) && whole(&art[2]));
        let (title, said) = for_good(&kept);
        assert_eq!(title, "Delete for good?");
        assert!(said.starts_with("2 items couldn't"), "{said}");
        assert!(for_good(&kept[..1]).1.starts_with("\u{201c}a\u{201d} couldn't"));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// One the app itself still has files of open is tried again, for as long as it does (but not for
    /// ever) and once more after, and goes without a question.
    #[test]
    fn an_artwork_in_use_is_tried_again_until_it_is_let_go_of() {
        let (root, _, art) = with_artworks("in-use", &["a"]);
        let in_use = std::rc::Rc::new(std::cell::Cell::new(true));
        let shell = std::rc::Rc::clone(&in_use);
        let mut deletes = Deletes::new(Box::new(move |path| {
            if !shell.get() {
                std::fs::remove_dir_all(path).unwrap();
            }
            shell_said(0x20, false, path.exists())
        }));
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        deletes.start(art.clone(), start);
        for ms in (0..10_000).step_by(50) {
            assert!(deletes.go_on(at(ms), true).is_empty());
        }
        assert!(deletes.under_way() && whole(&art[0]));
        in_use.set(false);
        assert!(deletes.go_on(at(10_150), false).is_empty());
        assert!(!deletes.under_way() && !Path::new(&art[0].dir).exists());
        // never let go of: asked about in the end
        let (_, _, art) = with_artworks("in-use", &["a"]);
        in_use.set(true);
        deletes.start(art.clone(), start);
        assert_eq!(deletes.go_on(start + HELD_AT_MOST, true), art);
        assert!(whole(&art[0]));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Erased for good when chosen; with a file of it open on Windows it stays whole, not half erased.
    #[test]
    fn erasing_for_good_takes_all_of_an_artwork_or_nothing() {
        let (root, store, art) = with_artworks("erase", &["a"]);
        #[cfg(windows)]
        {
            let open = std::fs::File::open(Path::new(&art[0].dir).join("layers/1")).unwrap();
            assert!(!erase(&store, &art[0].dir));
            assert!(whole(&art[0]));
            drop(open);
        }
        assert!(erase(&store, &art[0].dir));
        assert_eq!(
            std::fs::read_dir(root.join("gallery"))
                .unwrap()
                .filter(|e| { e.as_ref().unwrap().file_name().to_string_lossy().starts_with('a') })
                .count(),
            0
        );
        assert!(erase(&store, &art[0].dir), "gone already");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A folder that isn't there is refused before the shell is asked.
    #[cfg(windows)]
    #[test]
    fn a_missing_folder_is_refused_by_the_trash() {
        let gone = std::env::temp_dir().join(format!("procraft-trash-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&gone);
        assert!(to_trash(&gone).is_err());
    }
}
