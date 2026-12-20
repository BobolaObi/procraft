//! The files plugins have picked and saved (`files.pick`, `files.save`): the system's dialogs, shown
//! on the interface's thread as it next draws, and the picture on the clipboard, read on a thread of
//! its own. What is picked is handed to the core to copy into the plugin's folder.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use procraft_core::{PickedFile, PluginPick, PluginPickFrom, Plugins};

/// The pictures a dialog offers.
const PICTURES: [&str; 7] = ["png", "jpg", "jpeg", "webp", "gif", "bmp", "jfif"];

/// What a plugin asked for: a file picked, or one of its own saved.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Pick(PluginPick),
    Save { path: String, name: String },
}

/// The extensions a dialog takes for `accept` (MIME types, and extensions such as `.krf`); none: any
/// file.
fn extensions(accept: &[String]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for kind in accept.iter().map(|a| a.trim().to_ascii_lowercase()) {
        match kind.strip_prefix('.') {
            Some(extension) if !extension.is_empty() => found.push(extension.to_owned()),
            _ if kind.starts_with("image/") => found.extend(PICTURES.map(str::to_owned)),
            // a kind no extension is known of: any file
            _ => return Vec::new(),
        }
    }
    found.dedup();
    found
}

/// A folder of a pick's own for what is made to hand over, deleted as it is let go.
struct Passing(PathBuf);

impl Passing {
    fn new(request: u64) -> Passing {
        let dir = std::env::temp_dir().join(format!("procraft-picked-{}-{request}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        Passing(dir)
    }
}

impl Drop for Passing {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `paths` as the core takes them, pictures over `most_side` made smaller in `passing`.
fn handed(paths: &[PathBuf], most_side: Option<u32>, passing: &Passing) -> Vec<PickedFile> {
    let mut files = Vec::with_capacity(paths.len());
    for (i, path) in paths.iter().enumerate() {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let to = passing.0.join(i.to_string());
        let smaller = most_side.and_then(|most| procraft_core::picture_made_smaller(path, &to, most));
        let (path, (width, height)) = match smaller {
            Some(size) => (to, size),
            None => (path.clone(), (0, 0)),
        };
        files.push(PickedFile { name, path: path.to_string_lossy().into_owned(), width, height });
    }
    files
}

/// `ask` of plugin `plugin` (called `name`) done: a dialog shown and waited for, or the clipboard
/// read on a thread of its own.
pub fn carry_out(plugins: &Arc<Plugins>, plugin: String, name: &str, request: u64, ask: Ask) {
    let pick = match ask {
        Ask::Save { path, name: file } => {
            let chosen = crate::files::dialog().set_title(name).set_file_name(&file).save_file();
            let saved = chosen.is_some_and(|to| saved(Path::new(&path), &to));
            return plugins.file_saved(plugin, request, saved);
        }
        Ask::Pick(pick) => pick,
    };
    if pick.from == PluginPickFrom::Clipboard {
        let plugins = Arc::clone(plugins);
        std::thread::spawn(move || {
            let passing = Passing::new(request);
            let files = clipboard_files(&passing);
            plugins.files_picked(plugin, request, handed(&files, pick.most_side, &passing));
        });
        return;
    }
    let photos = ["image/*".to_owned()];
    let accept = if pick.from == PluginPickFrom::Photos { &photos[..] } else { &pick.accept };
    let extensions = extensions(accept);
    let mut dialog = crate::files::dialog().set_title(name);
    if !extensions.is_empty() {
        dialog = dialog.add_filter(name, &extensions);
    }
    let paths = if pick.many { dialog.pick_files() } else { dialog.pick_file().map(|p| vec![p]) };
    // (copied, and big photos made smaller, off the interface's thread)
    let plugins = Arc::clone(plugins);
    std::thread::spawn(move || {
        let passing = Passing::new(request);
        plugins.files_picked(plugin, request, handed(&paths.unwrap_or_default(), pick.most_side, &passing));
    });
}

/// The plugin's file `from` copied to `to`, where the person chose.
fn saved(from: &Path, to: &Path) -> bool {
    let copied = crate::files::copy_whole(from, to);
    if let Err(e) = &copied {
        log::warn!("a plugin's file couldn't be saved: {e}");
    }
    copied.is_ok()
}

/// The pictures on the clipboard as files: those copied in a file manager, or the picture itself (the
/// app's own copy, unless another app's took its place) written in `passing`.
fn clipboard_files(passing: &Passing) -> Vec<PathBuf> {
    let picture = match crate::system_clipboard::own_copy_unless_replaced() {
        Some(own) => Some(procraft_core::copy_straight(&own)),
        None => match crate::system_clipboard::held_pictures(is_picture) {
            (Some(picture), _) => Some(picture),
            (None, files) => return files,
        },
    };
    let Some(png) = picture.and_then(|p| procraft_core::picture_png(&p, &[])) else { return Vec::new() };
    let path = passing.0.join("clipboard.png");
    if std::fs::write(&path, png).is_ok() { vec![path] } else { Vec::new() }
}

fn is_picture(path: &Path) -> bool {
    let extension = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    PICTURES.contains(&extension.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dialog_goes_by_the_kinds_asked_for() {
        let of = |accept: &[&str]| extensions(&accept.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>());
        assert!(of(&[]).is_empty());
        assert_eq!(of(&[".krf"]), ["krf"]);
        assert!(of(&["image/*"]).contains(&"webp".to_owned()));
        // one it knows no extension of: any file
        assert!(of(&["image/*", "application/pdf"]).is_empty());
    }

    #[test]
    fn a_big_picture_is_handed_over_smaller_with_its_size_and_anything_else_as_it_is() {
        let dir = std::env::temp_dir().join(format!("procraft-plugin-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let picture = |w: u32, h: u32| {
            let rgba = vec![200_u8; (w * h * 4) as usize];
            procraft_core::picture_png(&procraft_core::ThumbnailImage { width: w, height: h, rgba }, &[]).unwrap()
        };
        std::fs::write(dir.join("big.png"), picture(300, 100)).unwrap();
        std::fs::write(dir.join("small.png"), picture(30, 10)).unwrap();
        std::fs::write(dir.join("set.krf"), b"a zip").unwrap();
        let paths = ["big.png", "small.png", "set.krf"].map(|n| dir.join(n));
        let passing = Passing::new(1);
        let files = handed(&paths, Some(150), &passing);
        assert_eq!((files[0].name.as_str(), files[0].width, files[0].height), ("big.png", 300, 100));
        assert!(files[0].path != paths[0].to_string_lossy() && Path::new(&files[0].path).is_file());
        for (file, path) in files.iter().zip(&paths).skip(1) {
            assert_eq!((file.path.as_str(), file.width), (&*path.to_string_lossy(), 0));
        }
        // asked for no size: each as it is
        assert!(handed(&paths, None, &passing).iter().all(|f| f.width == 0));
        let kept = passing.0.clone();
        drop(passing);
        assert!(!kept.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
