//! The calls between the desktop app and its web view library on Linux, in C's terms: the app
//! loads the library only where WebKitGTK is installed, so the two are never linked together. The
//! library takes these from this file, and the app (`desktop/src/web_view/loader.rs`) the same file.
//! A library of another `ABI` is turned down.

use std::ffi::{c_ulong, c_void};

/// This version of the calls: the app takes only a library of the same.
pub const ABI: u32 = 1;

/// The library's file, as the app looks for it.
pub const FILE: &str = "libprocraft_web_view.so";

/// The calls' names in the library (the version first: read before any other).
pub const SYMBOL_ABI: &[u8] = b"procraft_web_view_abi\0";
pub const SYMBOL_START: &[u8] = b"procraft_web_view_start\0";
pub const SYMBOL_OPEN: &[u8] = b"procraft_web_view_open\0";
pub const SYMBOL_TURN: &[u8] = b"procraft_web_view_turn\0";
pub const SYMBOL_PLACE: &[u8] = b"procraft_web_view_place\0";
pub const SYMBOL_RUN: &[u8] = b"procraft_web_view_run\0";
pub const SYMBOL_CLOSE: &[u8] = b"procraft_web_view_close\0";

/// The page began loading.
pub const LOAD_STARTED: u32 = 0;
/// The page finished loading.
pub const LOAD_FINISHED: u32 = 1;

/// A text handed across: UTF-8 bytes, lent for the call alone.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Text {
    pub ptr: *const u8,
    pub len: usize,
}

impl Text {
    /// `text`, lent: it must outlive the call it is handed to.
    pub fn of(text: &str) -> Text {
        Text { ptr: text.as_ptr(), len: text.len() }
    }

    /// The text, copied (bytes not UTF-8 replaced).
    ///
    /// # Safety
    /// `ptr` is null or points to `len` bytes readable for this call.
    pub unsafe fn read(&self) -> String {
        if self.ptr.is_null() || self.len == 0 {
            return String::new();
        }
        // SAFETY: the caller's promise
        let bytes = unsafe { std::slice::from_raw_parts(self.ptr, self.len) };
        String::from_utf8_lossy(bytes).into_owned()
    }

    /// The bytes, copied.
    ///
    /// # Safety
    /// As [`Text::read`].
    pub unsafe fn bytes(&self) -> Vec<u8> {
        if self.ptr.is_null() || self.len == 0 {
            return Vec::new();
        }
        // SAFETY: the caller's promise
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }.to_vec()
    }
}

/// Where the view sits in the app's window, in its physical pixels.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

/// A page to show: the X11 window it goes in, where, its address, the scheme the app serves its
/// files over, and the script run before the page's own.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Page {
    pub parent: c_ulong,
    pub rect: Rect,
    pub url: Text,
    pub scheme: Text,
    pub scripts: Text,
}

/// The app's answer to a request of the page: its status, bytes, type and content policy (empty:
/// none), lent for the `Reply` call.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Answer {
    pub status: u16,
    pub body: Text,
    pub mime: Text,
    pub policy: Text,
}

/// How the app hands its answer back, during `Host::serve`: `to` as the library passed it.
pub type Reply = unsafe extern "C" fn(to: *mut c_void, answer: *const Answer);

/// The app's side of one view, its calls all on the thread that opened the view. The library
/// calls `release` once when it is done with `ctx` (the view closed, or never opened).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Host {
    pub ctx: *mut c_void,
    /// The page asked for `url`: the app answers it through `reply(to, ..)` before returning.
    pub serve: unsafe extern "C" fn(ctx: *mut c_void, url: Text, reply: Reply, to: *mut c_void),
    /// The page posted `text` (`window.ipc.postMessage`).
    pub post: unsafe extern "C" fn(ctx: *mut c_void, text: Text),
    /// Whether the page may go to `url`.
    pub navigates: unsafe extern "C" fn(ctx: *mut c_void, url: Text) -> bool,
    /// [`LOAD_STARTED`] or [`LOAD_FINISHED`].
    pub page_load: unsafe extern "C" fn(ctx: *mut c_void, event: u32),
    /// The view didn't open, and why.
    pub failed: unsafe extern "C" fn(ctx: *mut c_void, why: Text),
    /// The library is done with `ctx`.
    pub release: unsafe extern "C" fn(ctx: *mut c_void),
}

/// The version: `extern "C" fn() -> u32`.
pub type AbiFn = unsafe extern "C" fn() -> u32;
/// Starts GTK on the calling thread, once: whether it started (an X11 display).
pub type StartFn = unsafe extern "C" fn() -> bool;
/// Opens `page` (read for the call) as a child of its window: the view, or null (`host.failed`
/// told why). `host.release` is called once either way.
pub type OpenFn = unsafe extern "C" fn(page: *const Page, host: Host) -> *mut c_void;
/// Runs GTK's waiting events.
pub type TurnFn = unsafe extern "C" fn();
/// Moves `view` to `rect`.
pub type PlaceFn = unsafe extern "C" fn(view: *mut c_void, rect: Rect);
/// Runs `script` in `view`'s page.
pub type RunFn = unsafe extern "C" fn(view: *mut c_void, script: Text);
/// Closes `view`.
pub type CloseFn = unsafe extern "C" fn(view: *mut c_void);
