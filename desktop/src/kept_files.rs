//! The small files the app's settings are kept in between runs, in its folder: the interface's, the
//! gestures', the QuickMenu's, the canvas sizes'.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::sync::Mutex;

/// What this window holds of a file of settings, a line each (a name, a space and its value): the file as
/// it last read or wrote it, and the settings as it would write them then. Another ProCraft window may
/// have changed some since.
#[derive(Clone, Default)]
struct Held {
    file: String,
    ours: Option<String>,
}

static HELD: Mutex<BTreeMap<String, Held>> = Mutex::new(BTreeMap::new());

/// What is kept in the app's file `name`; none if there is none, or it can't be read.
pub fn read(name: &str) -> Option<String> {
    let text = read_in(&crate::files::app_dir(), name);
    let held = Held { file: text.clone().unwrap_or_default(), ours: None };
    HELD.lock().unwrap_or_else(|e| e.into_inner()).insert(name.to_owned(), held);
    text
}

/// Keeps `text` in the app's file `name`, replaced whole (a failure only logged: the setting holds
/// this run).
pub fn keep(name: &str, text: &str) {
    keep_in(&crate::files::app_dir(), name, text);
}

/// Keeps `ours`, a list as this window has it now, in the app's file `name`, `read` from its text and
/// `written` as it: with what another window changed there since this one `held` it. `held` follows only
/// once it is kept.
pub fn keep_list<T: Clone + PartialEq>(
    name: &str,
    held: &mut Vec<T>,
    ours: &[T],
    read: impl FnOnce(String) -> Vec<T>,
    written: impl FnOnce(Vec<T>) -> String,
) {
    keep_list_in(&crate::files::app_dir(), name, held, ours, read, written);
}

/// The settings just [`read`] from file `name` are, as this window would keep them, `ours`: those that
/// differ from it by the next [`keep_lines`] were changed here.
pub fn hold_lines(name: &str, ours: String) {
    HELD.lock().unwrap_or_else(|e| e.into_inner()).entry(name.to_owned()).or_default().ours = Some(ours);
}

/// [`keep`] for a file of settings a line each: those another window changed since this one read or kept
/// them stay as it left them, but the ones changed here.
pub fn keep_lines(name: &str, text: &str) {
    let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
    keep_lines_in(&crate::files::app_dir(), name, held.entry(name.to_owned()).or_default(), text);
}

/// The text in file `name` of folder `dir`, none if there is no such file, or why it can't be read just
/// now. One that is no text, or has nulls in it (what a power cut leaves of one the system had not put on
/// the disk yet), is set aside beside itself: the settings as they come are used in its place, and the
/// next one kept would have been written over all it held.
fn text_in(dir: &Path, name: &str) -> io::Result<Option<String>> {
    let path = dir.join(name);
    let bytes = match std::fs::read(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        read => read?,
    };
    let text = String::from_utf8(bytes).ok().filter(|text| !text.contains('\0'));
    if text.is_none() {
        procraft_core::set_unreadable_aside(&path);
    }
    Ok(text)
}

/// [`read`], from folder `dir`.
fn read_in(dir: &Path, name: &str) -> Option<String> {
    text_in(dir, name).inspect_err(|e| log::warn!("reading {name}: {e}")).ok().flatten()
}

/// [`keep`], in folder `dir`: whether it was. A file that can't be read just now (another program has it)
/// isn't written over: it may hold what this window never had.
fn keep_in(dir: &Path, name: &str, text: &str) -> bool {
    let kept = text_in(dir, name)
        .and_then(|_| std::fs::create_dir_all(dir))
        .and_then(|()| crate::files::write_whole(&dir.join(name), text.as_bytes()));
    kept.inspect_err(|e| log::warn!("keeping {name}: {e}")).is_ok()
}

/// The text in file `name` of folder `dir` now, for what another window changed in it to be kept (none:
/// there is no such file, and what this window has is kept whole); an error where it can't be read just
/// now, and nothing may be kept: what this window has would be written over what it never saw.
fn theirs_in(dir: &Path, name: &str) -> io::Result<Option<String>> {
    #[cfg(test)]
    if tests::UNREAD.take() {
        log::warn!("{name} not read, as a test has it");
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    text_in(dir, name).inspect_err(|e| log::warn!("keeping {name}, which can't be read: {e}"))
}

/// [`keep_list`], in folder `dir`.
fn keep_list_in<T: Clone + PartialEq>(
    dir: &Path,
    name: &str,
    held: &mut Vec<T>,
    ours: &[T],
    read: impl FnOnce(String) -> Vec<T>,
    written: impl FnOnce(Vec<T>) -> String,
) {
    let Ok(file) = theirs_in(dir, name) else { return };
    let all = file.map_or_else(|| ours.to_vec(), |file| procraft_core::merged_lists(held, ours, &read(file)));
    if keep_in(dir, name, &written(all)) {
        *held = ours.to_vec();
    }
}

fn keep_lines_in(dir: &Path, name: &str, held: &mut Held, text: &str) {
    let Ok(file) = theirs_in(dir, name) else { return };
    let all = match &file {
        Some(file) if *file != held.file => with_theirs(held, text, file),
        _ => text.to_owned(),
    };
    if keep_in(dir, name, &all) {
        *held = Held { file: all, ours: Some(text.to_owned()) };
    }
}

/// `text`, the settings as this window has them now, with those another window changed in `file` since
/// it `held` them, a setting changed in both as it is here.
fn with_theirs(held: &Held, text: &str, file: &str) -> String {
    let (was_file, was_ours) = (settings(&held.file), settings(held.ours.as_deref().unwrap_or(&held.file)));
    let (ours, theirs) = (settings(text), settings(file));
    let mut names: Vec<&str> = Vec::new();
    for line in text.lines().chain(file.lines()) {
        let name = name_of(line);
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let mut all = String::new();
    for name in names {
        let changed_here = ours.get(name) != was_ours.get(name);
        // (one in neither file is new to the app, and as this window has it)
        let unknown_there = !theirs.contains_key(name) && !was_file.contains_key(name);
        let lines = if changed_here || unknown_there { ours.get(name) } else { theirs.get(name) };
        for line in lines.into_iter().flatten() {
            all.push_str(line);
            all.push('\n');
        }
    }
    all
}

/// The name of the setting in `line`.
fn name_of(line: &str) -> &str {
    line.split_once(' ').map_or(line, |(name, _)| name)
}

/// The lines of `text` by their settings' names.
fn settings(text: &str) -> BTreeMap<&str, Vec<&str>> {
    let mut by_name: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for line in text.lines() {
        by_name.entry(name_of(line)).or_default().push(line);
    }
    by_name
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        /// The next look at a file before it is kept fails, as with another program at it just then.
        pub(super) static UNREAD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// A keep that fails (the disk full, the file another program's for a moment) loses nothing at the next
    /// that works: what was added meanwhile is added, what was taken out is gone, and what the file held
    /// that this window never saw stays.
    #[test]
    fn a_keep_that_failed_takes_nothing_from_the_next() {
        let dir = folder("failed");
        let letters = |text: String| text.chars().collect::<Vec<_>>();
        let list = |held: &mut Vec<char>, ours: &str| {
            keep_list_in(&dir, "sizes", held, &letters(ours.into()), letters, |all| all.into_iter().collect());
        };
        let kept = |name| read_in(&dir, name).unwrap_or_default();
        let mut held = letters("ab".into());
        list(&mut held, "ab");
        assert_eq!(kept("sizes"), "ab", "none there: kept whole");
        // the write fails, a folder where it is written first
        std::fs::create_dir(dir.join("sizes.next")).unwrap();
        list(&mut held, "bc");
        assert_eq!(kept("sizes"), "ab");
        std::fs::remove_dir(dir.join("sizes.next")).unwrap();
        list(&mut held, "bcd");
        assert_eq!(kept("sizes"), "bcd", "what the failed keep was for");
        // the read fails, and only that; another window has added one
        std::fs::write(dir.join("sizes"), "xbcd").unwrap();
        UNREAD.set(true);
        list(&mut held, "bcde");
        assert_eq!(kept("sizes"), "xbcd");
        list(&mut held, "bcdef");
        assert_eq!(kept("sizes"), "xbcdef");

        // the settings a line each, alike
        std::fs::write(dir.join("gestures"), "a 1\nb 1\n").unwrap();
        let mut held = Held { file: "a 1\n".into(), ours: Some("a 1\nb 0\n".into()) };
        UNREAD.set(true);
        keep_lines_in(&dir, "gestures", &mut held, "a 2\nb 0\n");
        assert_eq!(kept("gestures"), "a 1\nb 1\n");
        keep_lines_in(&dir, "gestures", &mut held, "a 2\nb 0\n");
        assert_eq!(kept("gestures"), "a 2\nb 1\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("procraft-kept-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Settings a power cut blanked are kept beside the file, not written over by the next setting
    /// changed; settings that can be read stay where they are.
    #[test]
    fn a_damaged_settings_file_is_set_aside_before_the_next_is_kept() {
        let dir = folder("damaged");
        assert_eq!(read_in(&dir, "interface"), None, "a first start");
        keep_in(&dir, "interface", "light_interface true\n");
        assert_eq!(read_in(&dir, "interface").as_deref(), Some("light_interface true\n"));
        for (n, damaged) in [b"light_interface\0\0\0\0".as_slice(), b"\xFF\xFElight".as_slice()].into_iter().enumerate()
        {
            std::fs::write(dir.join("interface"), damaged).unwrap();
            assert_eq!(read_in(&dir, "interface"), None);
            keep_in(&dir, "interface", "light_interface false\n");
            let aside =
                if n == 0 { "interface.unreadable".to_owned() } else { format!("interface.unreadable-{}", n + 1) };
            assert_eq!(std::fs::read(dir.join(aside)).unwrap(), damaged, "written over");
            assert_eq!(read_in(&dir, "interface").as_deref(), Some("light_interface false\n"));
        }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3, "a file left over");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Two windows open at once: a setting changed in one stays so as the other keeps its own, whichever
    /// writes last, and one taken away or new to the app too.
    #[test]
    fn settings_changed_in_two_windows_are_all_kept() {
        let dir = folder("two");
        let start = "light false\nsize 1.50\nlayout left\n";
        std::fs::write(dir.join("interface"), start).unwrap();
        let open = || Held { file: start.to_owned(), ours: Some("light false\nsize 1.5\nlayout left\nnew 7\n".into()) };
        let (mut one, mut two) = (open(), open());
        let kept = || read_in(&dir, "interface").unwrap();
        keep_lines_in(&dir, "interface", &mut one, "light true\nsize 1.5\nlayout left\nnew 7\n");
        assert_eq!(kept(), "light true\nsize 1.5\nlayout left\nnew 7\n");
        keep_lines_in(&dir, "interface", &mut two, "light false\nsize 2\nnew 7\nplugin.x true\n");
        assert_eq!(kept(), "light true\nsize 2\nnew 7\nplugin.x true\n", "the first's change went");
        // the first again, never having seen the second's
        keep_lines_in(&dir, "interface", &mut one, "light true\nsize 1.5\nlayout left\nnew 8\n");
        assert_eq!(kept(), "light true\nsize 2\nnew 8\nplugin.x true\n", "the second's changes went");
        // changed in both: the last one's
        keep_lines_in(&dir, "interface", &mut two, "light false\nsize 3\nnew 9\nplugin.x true\n");
        assert_eq!(kept(), "light true\nsize 3\nnew 9\nplugin.x true\n");
        // one that can't be read (a folder in its place here) isn't written over
        std::fs::create_dir(dir.join("gestures")).unwrap();
        assert!(!keep_in(&dir, "gestures", "x"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
