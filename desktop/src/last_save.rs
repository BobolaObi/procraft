//! The artwork open saved once more as the app ends other than by its window closing: a panic on the
//! window's thread, or the system signing out. What was done since the last autosave would go otherwise,
//! and all of a tool left open (the autosave waits for it to end).

use std::sync::{Arc, Mutex, Weak, mpsc};
use std::time::Duration;

use procraft_core::CanvasSession;

/// The artwork open and its folder, as the window's loop last saw it.
static OPEN: Mutex<Option<(Weak<CanvasSession>, String)>> = Mutex::new(None);

/// How long the save may take: after a panic, and as the system signs out (it asks whether to end
/// the app anyway a few seconds in).
pub const AFTER_PANIC: Duration = Duration::from_secs(60);
#[cfg(windows)]
pub const SIGNING_OUT: Duration = Duration::from_secs(20);

/// `open` is the artwork open now, with its folder; none in the gallery, or while its canvas is made.
pub fn follow(open: Option<(&Arc<CanvasSession>, &str)>) {
    let mut held = OPEN.lock().unwrap_or_else(|e| e.into_inner());
    let same = match (&*held, open) {
        (Some((was, dir)), Some((now, folder))) => std::ptr::eq(was.as_ptr(), Arc::as_ptr(now)) && dir == folder,
        (None, None) => true,
        _ => false,
    };
    if !same {
        *held = open.map(|(session, dir)| (Arc::downgrade(session), dir.to_owned()));
    }
}

/// Saves the artwork open, if any, waiting at most `most`: on a thread of its own, as the canvas may be
/// held by what failed, or the save fail as it did. True if there was one and it is saved.
pub fn save(most: Duration) -> bool {
    let open = OPEN.lock().unwrap_or_else(|e| e.into_inner()).take();
    let Some((session, dir)) = open.and_then(|(session, dir)| Some((session.upgrade()?, dir))) else { return false };
    let (done, saved) = mpsc::channel();
    let thread = std::thread::Builder::new().name("procraft-last-save".to_owned());
    let started = thread.spawn(move || {
        let kept = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| session.save(dir).is_ok()));
        let _ = done.send(kept.unwrap_or(false));
        // (let go by the system: a driver that failed may not take back what the artwork holds)
        std::mem::forget(session);
    });
    let saved = started.is_ok() && saved.recv_timeout(most).unwrap_or(false);
    if saved {
        log::info!("the artwork open was saved as the app ended");
    } else {
        log::error!("the artwork open couldn't be saved as the app ended");
    }
    saved
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The app ending with a transform open (where the autosave waits) saves the artwork, once; with none open
    /// there is nothing to save, and a save that can't be made says so rather than failing itself.
    #[test]
    fn the_artwork_open_is_saved_as_the_app_ends() {
        let Ok(gpu) = procraft_gpu::Gpu::headless().map_err(|e| eprintln!("skipped: {e}")) else { return };
        let dir = std::env::temp_dir().join(format!("procraft-last-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let folder = dir.to_string_lossy().into_owned();
        let session = CanvasSession::new(64, 64);
        session.use_gpu(gpu);
        session.show_in(64, 64);
        session.add_layer();
        let layers = session.layers().len();
        let most = Duration::from_secs(60);
        follow(None);
        assert!(!save(most), "nothing open");
        follow(Some((&session, &folder)));
        assert!(save(most));
        assert_eq!(CanvasSession::open(folder.clone()).expect("saved").layers().len(), layers);
        assert!(!save(most), "once");
        // where nothing can be written
        let file = dir.join("artwork.json").join("under a file").to_string_lossy().into_owned();
        follow(Some((&session, &file)));
        assert!(!save(most));
        follow(Some((&session, &folder)));
        drop(session);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
