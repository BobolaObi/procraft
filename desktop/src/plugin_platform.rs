//! What plugins ask of the desktop app (crates/core plugins/v2.rs): the window drawn again when
//! one changed something the interface shows, from a plugin's thread (a version 2 plugin's, or the
//! one a plugin's code compiled on, the plugin now on), and the pickers of folders and files, shown
//! on the interface's thread as it next draws ([`take_folder_asks`], [`take_file_asks`]). Requests
//! come with the plugin list (docs/plugins/v2.md, step 2): until then they answer that the desktop
//! can't.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use procraft_core::{PluginPick, PluginPlatform, PluginRequest, PluginResponse};
use winit::event_loop::EventLoopProxy;

use crate::plugin_files::Ask;

pub struct DesktopPlatform(pub egui::Context);

/// The window's event loop, woken as a plugin wakes the app (see [`wake_window_with`]).
static WINDOW: OnceLock<Mutex<EventLoopProxy<()>>> = OnceLock::new();

/// Whether a plugin woke the app since the window last drew for it.
static WOKEN: AtomicBool = AtomicBool::new(false);

/// The folders plugins asked for, each its plugin and request, waiting for the interface's thread.
static FOLDER_ASKS: Mutex<Vec<(String, u64)>> = Mutex::new(Vec::new());

/// The files plugins asked for, or asked to have saved, each its plugin and request, waiting likewise.
static FILE_ASKS: Mutex<Vec<(String, u64, Ask)>> = Mutex::new(Vec::new());

/// The most asks of each kind kept waiting: a plugin asking on and on doesn't open a picker for each.
const MOST_ASKS: usize = 8;

/// A plugin's wake comes to the window through `wake`: egui's own repaint asked from another thread
/// doesn't wake a window waiting for events, so what the plugin changed (the library's strokes in
/// its colour, say) would show only at the next input.
pub fn wake_window_with(wake: EventLoopProxy<()>) {
    let _ = WINDOW.set(Mutex::new(wake));
}

/// Whether a plugin woke the app since this was last asked: the window is then drawn again.
pub fn take_woken() -> bool {
    WOKEN.swap(false, Ordering::AcqRel)
}

/// The folders plugins asked for since this was last asked, in order: for the interface to show
/// the folder picker for each, and to hand back what was picked (`Plugins::folder_picked`).
pub fn take_folder_asks() -> Vec<(String, u64)> {
    std::mem::take(&mut *FOLDER_ASKS.lock().unwrap_or_else(|e| e.into_inner()))
}

/// The files plugins asked for since this was last asked, in order (see
/// [`crate::plugin_files::carry_out`]).
pub fn take_file_asks() -> Vec<(String, u64, Ask)> {
    std::mem::take(&mut *FILE_ASKS.lock().unwrap_or_else(|e| e.into_inner()))
}

impl DesktopPlatform {
    /// `ask` kept for the interface's thread, woken to take it; false with too many waiting.
    fn ask_file(&self, plugin: String, request: u64, ask: Ask) -> bool {
        let mut asks = FILE_ASKS.lock().unwrap_or_else(|e| e.into_inner());
        if asks.len() >= MOST_ASKS {
            return false;
        }
        asks.push((plugin, request, ask));
        drop(asks);
        self.wake();
        true
    }
}

impl PluginPlatform for DesktopPlatform {
    fn wake(&self) {
        self.0.request_repaint();
        WOKEN.store(true, Ordering::Release);
        if let Some(window) = WINDOW.get() {
            let _ = window.lock().unwrap_or_else(|e| e.into_inner()).send_event(());
        }
    }

    fn fetch(&self, _request: PluginRequest) -> PluginResponse {
        PluginResponse {
            status: 0,
            headers: Vec::new(),
            body: Vec::new(),
            error: Some("the desktop app can't make requests for plugins yet".to_owned()),
        }
    }

    fn pick_file(&self, plugin: String, request: u64, pick: PluginPick) -> bool {
        self.ask_file(plugin, request, Ask::Pick(pick))
    }

    fn save_file(&self, plugin: String, request: u64, path: String, name: String) -> bool {
        self.ask_file(plugin, request, Ask::Save { path, name })
    }

    fn pick_folder(&self, plugin: String, request: u64) -> bool {
        let mut asks = FOLDER_ASKS.lock().unwrap_or_else(|e| e.into_inner());
        if asks.len() >= MOST_ASKS {
            return false;
        }
        asks.push((plugin, request));
        drop(asks);
        // the picker opens as the window next draws, which a wait for events would hold back
        self.wake();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plugin_waking_the_app_has_the_window_drawn_again() {
        DesktopPlatform(egui::Context::default()).wake();
        assert!(take_woken());
    }

    #[test]
    fn file_asks_wait_for_the_interface_in_order() {
        let platform = DesktopPlatform(egui::Context::default());
        let _ = take_file_asks();
        let pick = PluginPick {
            accept: vec!["image/*".into()],
            from: procraft_core::PluginPickFrom::Files,
            many: true,
            most_side: Some(2048),
        };
        assert!(platform.pick_file("jane.refs".into(), 1, pick.clone()));
        assert!(platform.save_file("jane.refs".into(), 2, "set.krf".into(), "Set.krf".into()));
        let asks = take_file_asks();
        assert_eq!(asks[0], ("jane.refs".to_owned(), 1, Ask::Pick(pick)));
        assert_eq!(asks[1].2, Ask::Save { path: "set.krf".into(), name: "Set.krf".into() });
        assert!(take_file_asks().is_empty());
    }

    #[test]
    fn folder_asks_wait_for_the_interface_in_order_and_only_so_many() {
        let platform = DesktopPlatform(egui::Context::default());
        let _ = take_folder_asks();
        assert!(platform.pick_folder("jane.sync".into(), 1));
        assert!(platform.pick_folder("jane.other".into(), 2));
        assert_eq!(take_folder_asks(), [("jane.sync".to_owned(), 1), ("jane.other".to_owned(), 2)]);
        assert!(take_folder_asks().is_empty());
        for n in 0..MOST_ASKS as u64 {
            assert!(platform.pick_folder("jane.sync".into(), n));
        }
        assert!(!platform.pick_folder("jane.sync".into(), 99), "past the most kept waiting");
        assert_eq!(take_folder_asks().len(), MOST_ASKS);
    }
}
