//! The font files of a Linux system, wherever it keeps them: `/usr/share/fonts` on most, but also
//! the folders it names itself (the XDG data folders, fontconfig's configuration), which are all
//! there is on NixOS. Only folders are read here, no font.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Every font file of this Linux system, each once however many folders or links lead to it, those
/// of `/usr/share/fonts` first; a folder's by their names.
pub fn linux_font_files() -> Vec<PathBuf> {
    files_in(&folders(Path::new("/"), |name| std::env::var_os(name)))
}

/// The folders fonts are looked for in, in turn, there or not, of the system at `root` with the
/// environment `env`.
fn folders(root: &Path, env: impl Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    // set to nothing, or to a path that isn't whole, is as not set (the XDG specification's words)
    let whole = |path: PathBuf| path.is_absolute().then_some(path);
    let home = env("HOME").map(PathBuf::from).and_then(whole);
    let data =
        env("XDG_DATA_HOME").map(PathBuf::from).and_then(whole).or_else(|| Some(home.as_ref()?.join(".local/share")));
    let mut folders = vec![root.join("usr/share/fonts"), root.join("usr/local/share/fonts")];
    folders.extend(data.as_ref().map(|data| data.join("fonts")));
    folders.extend(home.as_ref().map(|home| home.join(".fonts")));
    if let Some(dirs) = env("XDG_DATA_DIRS") {
        folders.extend(std::env::split_paths(&dirs).filter_map(whole).map(|dir| dir.join("fonts")));
    }
    // NixOS, where its configuration asks for a folder of all its fonts
    folders.push(root.join("run/current-system/sw/share/X11/fonts"));
    folders.extend(fontconfig_folders(&root.join("etc/fonts"), home.as_deref(), data.as_deref()));
    folders
}

/// The folders fontconfig's configuration in `etc` names (its `<dir>`s): NixOS lists each font
/// package there, and nowhere else unless asked to.
fn fontconfig_folders(etc: &Path, home: Option<&Path>, data: Option<&Path>) -> Vec<PathBuf> {
    let mut parts: Vec<PathBuf> =
        std::fs::read_dir(etc.join("conf.d")).into_iter().flatten().flatten().map(|entry| entry.path()).collect();
    parts.retain(|part| part.extension().is_some_and(|e| e == "conf"));
    parts.sort();
    let mut folders = Vec::new();
    for file in [etc.join("fonts.conf"), etc.join("local.conf")].into_iter().chain(parts) {
        let Ok(text) = std::fs::read_to_string(file) else { continue };
        // what is commented out left aside
        let text: String =
            text.split("<!--").enumerate().map(|(i, t)| if i == 0 { t } else { after(t, "-->") }).collect();
        for dir in text.split("<dir").skip(1) {
            let Some((marks, rest)) = dir.split_once('>') else { continue };
            let Some((path, _)) = rest.split_once("</dir>") else { continue };
            let path = path.trim();
            let folder = if marks.contains("\"xdg\"") {
                data.map(|data| data.join(path))
            } else if let Some(path) = path.strip_prefix("~/") {
                home.map(|home| home.join(path))
            } else {
                Some(PathBuf::from(path))
            };
            folders.extend(folder.filter(|folder| folder.is_absolute()));
        }
    }
    folders
}

/// What of `text` comes after `mark`: nothing where it isn't there.
fn after<'a>(text: &'a str, mark: &str) -> &'a str {
    text.split_once(mark).map_or("", |(_, rest)| rest)
}

/// The font files in `folders` and the folders in them, links followed; each file, and each folder,
/// once by its own path.
fn files_in(folders: &[PathBuf]) -> Vec<PathBuf> {
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut files = Vec::new();
    // the next to read last
    let mut left: Vec<PathBuf> = folders.iter().rev().filter_map(|folder| folder.canonicalize().ok()).collect();
    while let Some(folder) = left.pop() {
        if !seen.insert(folder.clone()) {
            continue;
        }
        let mut inside = Vec::new();
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let (Ok(kind), path) = (entry.file_type(), entry.path()) else { continue };
            if kind.is_symlink() {
                inside.extend(path.canonicalize().ok().map(|path| (path.is_dir(), path)));
            } else {
                inside.push((kind.is_dir(), path));
            }
        }
        inside.sort();
        for (_, file) in inside.iter().filter(|(dir, path)| !dir && is_font(path)) {
            if seen.insert(file.clone()) {
                files.push(file.clone());
            }
        }
        left.extend(inside.into_iter().rev().filter_map(|(dir, path)| dir.then_some(path)));
    }
    files
}

/// Whether a file's name is a font's (one the app can read).
fn is_font(path: &Path) -> bool {
    let Some(kind) = path.extension() else { return false };
    ["ttf", "ttc", "otf", "otc"].iter().any(|font| kind.eq_ignore_ascii_case(font))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up system in a folder of its own, gone with it.
    struct System(PathBuf);

    impl System {
        fn new(name: &str) -> System {
            let root = std::env::temp_dir().join(format!("procraft-font-files-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            System(root.canonicalize().unwrap())
        }

        fn file(&self, path: &str, text: &str) {
            let at = self.0.join(path);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        }

        /// The font files found with the environment `env`, from the system's root, `/` between.
        fn found(&self, env: &[(&str, OsString)]) -> Vec<String> {
            let env = |name: &str| env.iter().find(|(n, _)| *n == name).map(|(_, value)| value.clone());
            files_in(&folders(&self.0, env))
                .iter()
                .map(|file| file.strip_prefix(&self.0).unwrap().to_string_lossy().replace('\\', "/"))
                .collect()
        }

        fn at(&self, path: &str) -> OsString {
            self.0.join(path).into_os_string()
        }
    }

    impl Drop for System {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_fonts_of_each_folder_a_system_names_are_found_once_and_usr_share_s_first() {
        let system = System::new("named");
        for font in [
            "usr/share/fonts/truetype/noto/NotoSansThai-Regular.ttf",
            "usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "usr/local/share/fonts/Local.OTF",
            "home/u/data/fonts/Mine.ttf",
            "home/u/.fonts/old/Older.ttf",
            "home/u/.local/share/fonts/NotLookedIn.ttf",
            "opt/one/share/fonts/One.ttf",
            "opt/two/share/fonts/deep/down/Two.otc",
            "run/current-system/sw/share/X11/fonts/Nix.ttf",
        ] {
            system.file(font, "");
        }
        system.file("usr/share/fonts/truetype/noto/README.txt", "");
        system.file("usr/share/fonts/X11/misc/6x13.pcf.gz", "");
        let dirs =
            std::env::join_paths([system.at("opt/one/share"), system.at("usr/share"), system.at("opt/two/share")]);
        let env = [
            ("HOME", system.at("home/u")),
            ("XDG_DATA_HOME", system.at("home/u/data")),
            ("XDG_DATA_DIRS", dirs.unwrap()),
        ];
        assert_eq!(
            system.found(&env),
            [
                "usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                "usr/share/fonts/truetype/noto/NotoSansThai-Regular.ttf",
                "usr/local/share/fonts/Local.OTF",
                "home/u/data/fonts/Mine.ttf",
                "home/u/.fonts/old/Older.ttf",
                "opt/one/share/fonts/One.ttf",
                "opt/two/share/fonts/deep/down/Two.otc",
                "run/current-system/sw/share/X11/fonts/Nix.ttf",
            ]
        );
        // nothing said: the folders every system has, and the user's own usual one
        assert_eq!(system.found(&[("HOME", system.at("home/u")), ("XDG_DATA_HOME", OsString::new())]).len(), 6);
        // not even a home, and paths that aren't whole: no harm
        let bare = [("XDG_DATA_HOME", "data".into()), ("XDG_DATA_DIRS", "share".into())];
        assert_eq!(system.found(&bare).len(), 4);
    }

    #[test]
    fn the_folders_fontconfig_names_are_read_as_on_nixos() {
        let system = System::new("fontconfig");
        system.file("nix/store/a-noto/share/fonts/noto/NotoSansThai[wdth,wght].ttf", "");
        system.file("nix/store/b-dejavu/share/fonts/truetype/DejaVuSans.ttf", "");
        system.file("nix/store/c-gone/share/fonts/Gone.ttf", "");
        system.file("home/u/.local/share/fonts/Mine.ttf", "");
        system.file("home/u/more/More.ttf", "");
        let store = |package: &str| system.0.join("nix/store").join(package).to_string_lossy().into_owned();
        system.file(
            "etc/fonts/fonts.conf",
            "<fontconfig><dir>/no/such/folder</dir><dir prefix=\"xdg\">fonts</dir><dir>~/more</dir><dir>x</dir></fontconfig>",
        );
        let packages = format!(
            "<fontconfig>\n<!-- Font directories -->\n<dir>{}</dir>\n<dir> {} </dir>\n<!-- <dir>{}</dir> -->\n</fontconfig>",
            store("a-noto"),
            store("b-dejavu"),
            store("c-gone")
        );
        system.file("etc/fonts/conf.d/00-nixos-cache.conf", &packages);
        system.file("etc/fonts/conf.d/README", &format!("<dir>{}</dir>", store("c-gone")));
        system.file("etc/fonts/conf.d/99-cut-short.conf", "<fontconfig><dir>/half");
        assert_eq!(
            system.found(&[("HOME", system.at("home/u"))]),
            [
                "home/u/.local/share/fonts/Mine.ttf",
                "home/u/more/More.ttf",
                "nix/store/a-noto/share/fonts/noto/NotoSansThai[wdth,wght].ttf",
                "nix/store/b-dejavu/share/fonts/truetype/DejaVuSans.ttf",
            ]
        );
    }

    /// NixOS's folder of fonts is links into its store, and a link may lead back up.
    #[cfg(unix)]
    #[test]
    fn links_are_followed_to_each_font_once_and_never_round() {
        use std::os::unix::fs::symlink;
        let system = System::new("links");
        system.file("nix/store/a/Arabic.ttf", "");
        system.file("nix/store/b/fonts/Thai.ttf", "");
        let all = system.0.join("run/current-system/sw/share/X11/fonts");
        std::fs::create_dir_all(&all).unwrap();
        symlink(system.0.join("nix/store/a/Arabic.ttf"), all.join("Arabic.ttf")).unwrap();
        symlink(system.0.join("nix/store/a/Arabic.ttf"), all.join("Again.ttf")).unwrap();
        symlink(system.0.join("nix/store/b/fonts"), all.join("more")).unwrap();
        symlink(system.0.join("nowhere.ttf"), all.join("Broken.ttf")).unwrap();
        symlink(&all, system.0.join("nix/store/b/fonts/round")).unwrap();
        assert_eq!(system.found(&[]), ["nix/store/a/Arabic.ttf", "nix/store/b/fonts/Thai.ttf"]);
    }
}
