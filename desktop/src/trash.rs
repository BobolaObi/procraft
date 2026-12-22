//! Artworks and stacks deleted in the gallery go to the system's own trash (the Recycle Bin on
//! Windows, the Trash on a Mac, the desktop's trash on Linux), not erased: one deleted by mistake,
//! or deleted because it looked lost (Discord, 12-02: an artwork whose layers a GPU had filled with
//! garbage, deleted, gone for good though an earlier version of it was still on the disk), comes
//! back from there. Where the trash won't take it, it is erased, as before, and the log says so; where
//! the system asked whether to erase it for good and was told no, it stays.
//! The gallery looks as before; its Delete asks saying where they go ([`DELETED_GO`]).

use std::path::Path;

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
enum Refused {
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

/// Deletes the artwork or stack in `dir` from `store`: into the system's trash, or erased where the
/// trash won't take it; left where it is if the user said no to erasing it.
pub fn delete(store: &procraft_core::ArtworkStore, dir: String) {
    delete_by(store, dir, to_trash);
}

/// [`delete`], put in the trash by `to_trash`.
fn delete_by(store: &procraft_core::ArtworkStore, dir: String, to_trash: impl FnOnce(&Path) -> Result<(), Refused>) {
    match to_trash(Path::new(&dir)) {
        Ok(()) => log::info!("an artwork's folder put in the system's trash"),
        Err(Refused::Kept) => log::info!("an artwork's folder kept: it wasn't to be erased for good"),
        Err(Refused::CantTake(e)) => {
            log::warn!("the system's trash didn't take an artwork's folder ({e}): it is erased");
            store.delete(dir);
        }
    }
}

/// What the shell's delete came to, by the code it gave, whether anything of it was called off, and
/// whether what was deleted is still `there`. Only a failure of the shell's own lets the app erase:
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
fn to_trash(path: &Path) -> Result<(), Refused> {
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
fn to_trash(path: &Path) -> Result<(), Refused> {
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
fn to_trash(path: &Path) -> Result<(), Refused> {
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

    /// "No" to erasing an artwork for good leaves it whole; one the trash can't take is erased. (Neither
    /// goes near the system's own trash.)
    #[test]
    fn an_artwork_the_user_said_no_to_erasing_stays() {
        let root = std::env::temp_dir().join(format!("procraft-trash-no-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = procraft_core::ArtworkStore::open(root.join("gallery").to_string_lossy().into_owned());
        let dir = root.join("gallery").join("1f2e");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("artwork.json"), "doc").unwrap();
        let named = || dir.to_string_lossy().into_owned();
        // each way the shell tells of a no: called off, or a code of its own
        for (code, called_off) in [(0, true), (0, false), (0x75, false), (1223, false), (1223, true)] {
            delete_by(&store, named(), |path| shell_said(code, called_off, path.exists()));
            assert_eq!(std::fs::read_to_string(dir.join("artwork.json")).unwrap(), "doc", "{code:#x} {called_off}");
        }
        delete_by(&store, named(), |path| shell_said(0x78, false, path.exists()));
        assert!(!dir.exists(), "what the trash can't take is erased, as before");
        assert_eq!(shell_said(0, false, false), Ok(()));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// On this computer, a folder deleted goes to the system's trash, not erased (nothing left where
    /// it was); one that isn't there is refused, so the gallery's erasing takes over.
    #[cfg(windows)]
    #[test]
    fn a_missing_folder_is_refused_by_the_trash() {
        let gone = std::env::temp_dir().join(format!("procraft-trash-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&gone);
        assert!(to_trash(&gone).is_err());
    }
}
