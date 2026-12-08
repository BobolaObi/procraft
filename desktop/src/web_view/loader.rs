#![allow(unsafe_code)] // loading a library and its calls
//! The web view library on Linux (`desktop/web-view`), found and loaded while the app runs: never
//! linked, so the app starts where WebKitGTK isn't installed, and its web panels show the card
//! saying they need a web view. Loaded once and never let go (GTK can't be unloaded).

use std::path::{Path, PathBuf};

#[allow(dead_code)] // the library's side of the calls is here too
#[path = "../../web-view/src/abi.rs"]
pub mod abi;

/// The library, loaded, its calls read.
pub struct Library {
    pub start: abi::StartFn,
    pub open: abi::OpenFn,
    pub turn: abi::TurnFn,
    pub place: abi::PlaceFn,
    pub run: abi::RunFn,
    pub close: abi::CloseFn,
    /// Held so the calls stay loaded.
    _library: libloading::Library,
}

/// Where the app looks for the library, in turn: `PROCRAFT_WEB_VIEW` (a file), beside the app,
/// then `../lib/procraft/` from it (the packages' `/usr/lib/procraft/`).
pub fn places(app: Option<&Path>, told: Option<PathBuf>) -> Vec<PathBuf> {
    let mut places: Vec<PathBuf> = told.into_iter().collect();
    if let Some(dir) = app.and_then(Path::parent) {
        places.push(dir.join(abi::FILE));
        places.push(dir.join("../lib/procraft").join(abi::FILE));
    }
    places
}

/// The library at `path`, or why not: missing, a library missing one of its own (WebKitGTK not
/// installed), not ours, or of another version.
pub fn load(path: &Path) -> Result<Library, String> {
    // SAFETY: loading runs the library's initialisers: ours has none, and WebKitGTK's and GTK's
    // only register their types
    let library = unsafe { libloading::Library::new(path) }.map_err(|e| format!("{}: {e}", path.display()))?;
    let not_ours = |_| format!("{} isn't the app's web view", path.display());
    // SAFETY: the name is the version call's, read before any other, of `abi::AbiFn`'s type
    let version = unsafe { library.get::<abi::AbiFn>(abi::SYMBOL_ABI) }.map_err(not_ours)?;
    // SAFETY: as above
    let version = unsafe { version() };
    if version != abi::ABI {
        return Err(format!("{} is of version {version}, not {}", path.display(), abi::ABI));
    }
    // SAFETY (each): the library of this version has these calls, of these types (`abi`)
    unsafe {
        Ok(Library {
            start: *library.get::<abi::StartFn>(abi::SYMBOL_START).map_err(not_ours)?,
            open: *library.get::<abi::OpenFn>(abi::SYMBOL_OPEN).map_err(not_ours)?,
            turn: *library.get::<abi::TurnFn>(abi::SYMBOL_TURN).map_err(not_ours)?,
            place: *library.get::<abi::PlaceFn>(abi::SYMBOL_PLACE).map_err(not_ours)?,
            run: *library.get::<abi::RunFn>(abi::SYMBOL_RUN).map_err(not_ours)?,
            close: *library.get::<abi::CloseFn>(abi::SYMBOL_CLOSE).map_err(not_ours)?,
            _library: library,
        })
    }
}

/// The first of `places` that loads, or each one's reason.
pub fn find(places: &[PathBuf]) -> Result<Library, String> {
    let mut why = Vec::new();
    for place in places {
        match load(place) {
            Ok(library) => return Ok(library),
            Err(e) => why.push(e),
        }
    }
    if why.is_empty() {
        why.push(format!("no place to look for {}", abi::FILE));
    }
    Err(why.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_library_is_told_with_each_place_looked_in() {
        let app = Path::new("/nowhere/procraft-test/bin/procraft");
        let places = places(Some(app), Some(PathBuf::from("/nowhere/told.so")));
        assert_eq!(places.len(), 3);
        assert!(places[1].ends_with(abi::FILE) && places[2].to_string_lossy().contains("lib/procraft"));
        let Err(why) = find(&places) else { panic!("a library loaded from nowhere") };
        for place in &places {
            assert!(why.contains(&place.display().to_string()), "{why}");
        }
        assert!(find(&[]).is_err_and(|why| why.contains(abi::FILE)));
    }

    #[test]
    fn a_library_not_the_web_view_is_turned_down() {
        // one every system has, without the web view's calls
        let other = if cfg!(windows) {
            "kernel32.dll"
        } else if cfg!(target_os = "macos") {
            "/usr/lib/libSystem.B.dylib"
        } else {
            "libc.so.6"
        };
        let Err(why) = load(Path::new(other)) else { panic!("{other} taken for the web view") };
        assert!(why.contains("isn't the app's web view"), "{why}");
    }
}
