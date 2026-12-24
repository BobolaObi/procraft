//! The small files the app's settings are kept in between runs, in its folder: the interface's, the
//! gestures', the QuickMenu's, the canvas sizes'.

use std::path::Path;

/// What is kept in the app's file `name`; none if there is none, or it can't be read.
pub fn read(name: &str) -> Option<String> {
    read_in(&crate::files::app_dir(), name)
}

/// Keeps `text` in the app's file `name`, replaced whole (a failure only logged: the setting holds
/// this run).
pub fn keep(name: &str, text: &str) {
    keep_in(&crate::files::app_dir(), name, text);
}

/// [`read`], from folder `dir`. A file that is no text, or has nulls in it (what a power cut leaves of
/// one the system had not put on the disk yet), is set aside beside itself: the settings as they come
/// are used in its place, and the next one kept would have been written over all it held.
fn read_in(dir: &Path, name: &str) -> Option<String> {
    let path = dir.join(name);
    let bytes = std::fs::read(&path)
        .inspect_err(|e| {
            if e.kind() != std::io::ErrorKind::NotFound {
                log::warn!("reading {name}: {e}");
            }
        })
        .ok()?;
    let text = String::from_utf8(bytes).ok().filter(|text| !text.contains('\0'));
    if text.is_none() {
        procraft_core::set_unreadable_aside(&path);
    }
    text
}

fn keep_in(dir: &Path, name: &str, text: &str) {
    let kept = std::fs::create_dir_all(dir).and_then(|()| crate::files::write_whole(&dir.join(name), text.as_bytes()));
    if let Err(e) = kept {
        log::warn!("keeping {name}: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
