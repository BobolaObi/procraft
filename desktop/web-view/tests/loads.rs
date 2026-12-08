//! The app's loader (its own file) loading this library as built: on Linux, where it holds the web
//! view. `PROCRAFT_WEB_VIEW_REQUIRED` set (CI) makes a library not built a failure, not a skip.
//! With an X11 display (`DISPLAY`) a page is also opened in a window of the test's own, served,
//! loaded, posting back and running a script.
#![cfg(target_os = "linux")]
#![allow(unsafe_code)] // the library's calls

use std::ffi::c_void;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[path = "../../src/web_view/loader.rs"]
mod loader;

use loader::abi::{self, Text};

/// The library cargo built beside this test (`target/<profile>/`), where it is.
fn built() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let deps = exe.parent()?;
    [deps.parent()?.join(abi::FILE), deps.join(abi::FILE)].into_iter().find(|p| p.exists())
}

/// What the library told the app's side.
#[derive(Default)]
struct Seen {
    served: Vec<String>,
    posts: Vec<String>,
    loaded: bool,
    failed: Vec<String>,
    released: u32,
}

/// # Safety (each)
/// `ctx` is the test's `Seen`.
unsafe fn seen<'a>(ctx: *mut c_void) -> &'a mut Seen {
    unsafe { &mut *ctx.cast::<Seen>() }
}

const PAGE: &str = "<!doctype html><html><body>page<script>\
    window.addEventListener('load', () => window.ipc.postMessage('ready ' + location.href));\
    </script></body></html>";

unsafe extern "C" fn serve(ctx: *mut c_void, url: Text, reply: abi::Reply, to: *mut c_void) {
    let url = unsafe { url.read() };
    let found = url.ends_with("/page.html");
    unsafe { seen(ctx) }.served.push(url);
    let (status, body) = if found { (200, PAGE) } else { (404, "") };
    let answer = abi::Answer {
        status,
        body: Text::of(body),
        mime: Text::of("text/html"),
        policy: Text::of("default-src 'self' 'unsafe-inline'"),
    };
    unsafe { reply(to, &answer) }
}

unsafe extern "C" fn post(ctx: *mut c_void, text: Text) {
    unsafe { seen(ctx).posts.push(text.read()) }
}

unsafe extern "C" fn navigates(_: *mut c_void, url: Text) -> bool {
    unsafe { url.read() }.starts_with("craft-plugin://test.plugin.invalid/")
}

unsafe extern "C" fn page_load(ctx: *mut c_void, event: u32) {
    if event == abi::LOAD_FINISHED {
        unsafe { seen(ctx) }.loaded = true;
    }
}

unsafe extern "C" fn failed(ctx: *mut c_void, why: Text) {
    unsafe { seen(ctx).failed.push(why.read()) }
}

unsafe extern "C" fn release(ctx: *mut c_void) {
    unsafe { seen(ctx) }.released += 1;
}

fn host(seen: *mut Seen) -> abi::Host {
    abi::Host { ctx: seen.cast(), serve, post, navigates, page_load, failed, release }
}

const URL: &str = "craft-plugin://test.plugin.invalid/page.html";
const RECT: abi::Rect = abi::Rect { left: 0.0, top: 0.0, width: 320.0, height: 240.0 };

fn page(parent: std::ffi::c_ulong) -> abi::Page {
    abi::Page {
        parent,
        rect: RECT,
        url: Text::of(URL),
        scheme: Text::of("craft-plugin"),
        scripts: Text::of("window.__fromApp = 1;"),
    }
}

/// GTK's events run until `done` or `most` passes.
fn turn_until(library: &loader::Library, most: Duration, mut done: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < most {
        unsafe { (library.turn)() };
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

#[test]
fn the_app_loads_the_library_built_and_its_calls_answer() {
    let Some(path) = built() else {
        assert!(std::env::var_os("PROCRAFT_WEB_VIEW_REQUIRED").is_none(), "{} wasn't built", abi::FILE);
        eprintln!("skipped: {} not built beside the test", abi::FILE);
        return;
    };
    let library = loader::find(&loader::places(Some(&path), None)).unwrap_or_else(|why| panic!("{why}"));

    // no window: no view, the app told why, its side released once
    let mut nowhere = Seen::default();
    let view = unsafe { (library.open)(&page(0), host(&raw mut nowhere)) };
    assert!(view.is_null());
    assert_eq!(nowhere.failed, ["no window"]);
    assert_eq!(nowhere.released, 1);
    // a null view is let be
    unsafe {
        (library.place)(std::ptr::null_mut(), RECT);
        (library.run)(std::ptr::null_mut(), Text::of("1"));
        (library.close)(std::ptr::null_mut());
        (library.turn)();
    }

    // GTK starts where there is an X11 display; without one it says so, and nothing else breaks
    let display = std::env::var_os("DISPLAY").filter(|d| !d.is_empty());
    let started = unsafe { (library.start)() };
    eprintln!("GTK started: {started} (DISPLAY {display:?})");
    if display.is_none() {
        assert!(!started);
        return;
    }
    assert!(started, "GTK didn't start on {display:?}");

    // a window of the test's own, the page in it
    let xlib = x11_dl::xlib::Xlib::open().unwrap();
    let x = unsafe { (xlib.XOpenDisplay)(std::ptr::null()) };
    assert!(!x.is_null());
    let window = unsafe {
        let root = (xlib.XDefaultRootWindow)(x);
        let window = (xlib.XCreateSimpleWindow)(x, root, 0, 0, 400, 300, 0, 0, 0x00ff_ffff);
        (xlib.XMapWindow)(x, window);
        (xlib.XFlush)(x);
        window
    };
    // read only through this pointer, the library's callbacks writing through it between reads
    let shown: *mut Seen = Box::into_raw(Box::default());
    let now = || unsafe { &*shown };
    let view = unsafe { (library.open)(&page(window), host(shown)) };
    assert!(!view.is_null(), "{:?}", now().failed);
    let ready = || now().loaded && now().posts.iter().any(|p| p.starts_with("ready "));
    assert!(
        turn_until(&library, Duration::from_secs(30), ready),
        "no load and post: served {:?}, posts {:?}",
        now().served,
        now().posts
    );
    assert!(now().served.iter().any(|u| u.contains("test.plugin.invalid/page.html")), "{:?}", now().served);
    assert!(now().posts.iter().any(|p| p == &format!("ready {URL}")), "{:?}", now().posts);
    // the app's script runs in the page (and its script before the page's own ran)
    unsafe {
        (library.place)(view, abi::Rect { left: 10.0, top: 10.0, width: 200.0, height: 150.0 });
        (library.run)(view, Text::of("window.ipc.postMessage('ran ' + window.__fromApp)"));
    }
    assert!(
        turn_until(&library, Duration::from_secs(30), || now().posts.iter().any(|p| p == "ran 1")),
        "{:?}",
        now().posts
    );
    unsafe { (library.close)(view) };
    // released at most once (WebKitGTK keeps the scheme's handler with its context, which may
    // outlive the view: the app's side is then a few bytes left behind)
    let released = turn_until(&library, Duration::from_secs(2), || now().released > 0);
    assert!(now().released <= 1);
    eprintln!("released after closing: {released}");
    unsafe {
        (xlib.XDestroyWindow)(x, window);
        (xlib.XCloseDisplay)(x);
        if released {
            drop(Box::from_raw(shown));
        }
    }
}
