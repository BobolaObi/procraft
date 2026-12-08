//! A plugin's web panel in the system's web view, a child of the app's window over the panel's
//! frame: wry's on Windows (WebView2) and a Mac (WKWebView); on Linux WebKitGTK 4.1 through a
//! library of the app's own (`desktop/web-view`), loaded only where WebKitGTK is installed, so the
//! app starts without it. Its page and every file it asks for come from the core
//! (`Plugins::web_panel_request`, the plugin's assets under the content policy), over a scheme of
//! the app's own; it leaves only for its own pages; its posts go to the plugin and the plugin's to
//! it, as on Android and the iPad. Where no web view starts (WebView2 not there, WebKitGTK not
//! installed, Wayland without XWayland), the panel shows the card saying it needs one.

use std::sync::{Arc, OnceLock};

use procraft_core::{Plugins, WebPanel};

#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))] // its tests alone, off Linux
mod loader;

/// The app's window, which web views are children of.
static WINDOW: OnceLock<Arc<winit::window::Window>> = OnceLock::new();

/// The app's `window`, once it is made: web panels show in it from then on.
pub fn attach(window: &Arc<winit::window::Window>) {
    let _ = WINDOW.set(Arc::clone(window));
}

/// The scheme a panel's pages are served over.
const SCHEME: &str = "craft-plugin";

/// The page's posts reach the plugin through the web view's own channel (`window.ipc`), which
/// the core's bridge (`craft.post`) takes as Android's.
const DESKTOP_BRIDGE: &str = r#"(function () {
  if (window.ipc && window.ipc.postMessage && !window.CraftBridge) {
    Object.defineProperty(window, "CraftBridge", {
      value: Object.freeze({ post: function (text) { window.ipc.postMessage(text); } }),
    });
  }
})();"#;

/// `url` as the web view has it, from the core's (`https://<origin_host>/…`).
fn shown_url(origin_host: &str, url: &str) -> String {
    let path = url.strip_prefix(&format!("https://{origin_host}")).unwrap_or(url);
    if cfg!(windows) {
        // WebView2 serves an app's scheme as https on a host of its name
        format!("https://{SCHEME}.{origin_host}{path}")
    } else {
        format!("{SCHEME}://{origin_host}{path}")
    }
}

/// `url` as the web view gave it, as the core reads it (`https://<origin_host>/…`).
fn core_url(origin_host: &str, url: &str) -> String {
    for shown in [format!("https://{SCHEME}.{origin_host}"), format!("{SCHEME}://{origin_host}")] {
        if let Some(path) = url.strip_prefix(&shown) {
            return format!("https://{origin_host}{path}");
        }
    }
    url.to_owned()
}

/// The panel's page in a web view, while one is open.
#[derive(Default)]
pub struct WebView {
    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    shown: Option<shown::Shown>,
    /// The page no web view could show (its plugin, panel, page and policy): not tried each frame.
    failed: Option<[String; 4]>,
}

fn key_of(panel: &WebPanel) -> [String; 4] {
    [panel.plugin.clone(), panel.id.clone(), panel.page_url.clone(), panel.policy.clone()]
}

impl WebView {
    /// Shows `panel`'s page at `rect` (the window's physical pixels: left, top, width, height):
    /// whether it shows. A page or policy changed makes the view again.
    pub fn show(&mut self, plugins: &Arc<Plugins>, panel: &WebPanel, rect: [f64; 4]) -> bool {
        let key = key_of(panel);
        if self.failed.as_ref() == Some(&key) {
            return false;
        }
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        {
            if self.shown.as_ref().is_some_and(|s| s.key != key) {
                self.shown = None;
            }
            if self.shown.is_none() {
                match shown::Shown::make(plugins, panel, rect, key.clone()) {
                    Ok(made) => self.shown = Some(made),
                    Err(why) => {
                        log::warn!("plugin {}'s web panel shows no web view: {why}", panel.plugin);
                        self.failed = Some(key);
                        return false;
                    }
                }
            }
            if let Some(shown) = self.shown.as_mut() {
                shown.turn(plugins, rect);
                return true;
            }
        }
        let _ = (plugins, rect);
        self.failed = Some(key);
        false
    }

    /// No web panel is open: its view goes.
    pub fn hide(&mut self) {
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        {
            self.shown = None;
        }
        self.failed = None;
    }
}

#[cfg(target_os = "linux")]
use in_library as shown;

#[cfg(any(windows, target_os = "macos"))]
mod shown {
    use std::borrow::Cow;
    use std::sync::{Arc, Mutex};

    use procraft_core::{Plugins, WebAnswer, WebPanel};
    use wry::http::{Request, Response, header};

    use super::{DESKTOP_BRIDGE, SCHEME, WINDOW, core_url, shown_url};

    /// What the page did since the interface last looked: began loading, finished.
    #[derive(Default)]
    struct Told {
        loading: bool,
        loaded: bool,
    }

    pub(super) struct Shown {
        pub(super) key: [String; 4],
        view: wry::WebView,
        told: Arc<Mutex<Told>>,
    }

    fn bounds(rect: [f64; 4]) -> wry::Rect {
        wry::Rect {
            position: wry::dpi::PhysicalPosition::new(rect[0], rect[1]).into(),
            size: wry::dpi::PhysicalSize::new(rect[2].max(1.0), rect[3].max(1.0)).into(),
        }
    }

    /// What the page asked for, from the core.
    fn answer(plugins: &Plugins, origin_host: &str, request: &Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
        let url = core_url(origin_host, &request.uri().to_string());
        let (status, bytes, mime, policy) = match plugins.web_panel_request(url) {
            WebAnswer::Asset { bytes, mime, policy } => (200, bytes, mime, Some(policy)),
            WebAnswer::Missing => (404, Vec::new(), "text/plain".to_owned(), None),
            // the network is the web view's own, held to the page's policy: nothing of it comes here
            WebAnswer::Network | WebAnswer::Blocked => (403, Vec::new(), "text/plain".to_owned(), None),
        };
        let mut response = Response::builder().status(status).header(header::CONTENT_TYPE, mime);
        if let Some(policy) = policy {
            response = response.header("Content-Security-Policy", policy);
        }
        response.body(Cow::Owned(bytes)).unwrap_or_else(|_| Response::new(Cow::Borrowed(&[][..])))
    }

    impl Shown {
        pub(super) fn make(
            plugins: &Arc<Plugins>,
            panel: &WebPanel,
            rect: [f64; 4],
            key: [String; 4],
        ) -> Result<Shown, String> {
            let window = WINDOW.get().ok_or("the window isn't made yet")?;
            let told = Arc::new(Mutex::new(Told::default()));
            let (served, posted, leaves, loads) =
                (Arc::clone(plugins), Arc::clone(plugins), Arc::clone(plugins), Arc::clone(&told));
            let (origin, origin_too) = (panel.origin_host.clone(), panel.origin_host.clone());
            let builder = wry::WebViewBuilder::new()
                .with_bounds(bounds(rect))
                .with_incognito(true)
                .with_initialization_script(DESKTOP_BRIDGE)
                .with_initialization_script(&panel.bridge)
                .with_custom_protocol(SCHEME.to_owned(), move |_, request| answer(&served, &origin, &request))
                .with_ipc_handler(move |request: Request<String>| {
                    posted.web_panel_message(request.into_body());
                })
                .with_navigation_handler(move |url| leaves.web_panel_navigates(core_url(&origin_too, &url)))
                .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
                .with_on_page_load_handler(move |event, _| {
                    let mut told = loads.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    match event {
                        wry::PageLoadEvent::Started => told.loading = true,
                        wry::PageLoadEvent::Finished => told.loaded = true,
                    }
                })
                .with_url(shown_url(&panel.origin_host, &panel.page_url));
            #[cfg(windows)]
            let builder = {
                use wry::WebViewBuilderExtWindows;
                builder.with_https_scheme(true)
            };
            let view = builder.build_as_child(window.as_ref()).map_err(|e| e.to_string())?;
            Ok(Shown { key, view, told })
        }

        /// Each frame: where it is, what its page did, and the plugin's posts handed to it.
        pub(super) fn turn(&mut self, plugins: &Plugins, rect: [f64; 4]) {
            let _ = self.view.set_bounds(bounds(rect));
            let (loading, loaded) = {
                let mut told = self.told.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                (std::mem::take(&mut told.loading), std::mem::take(&mut told.loaded))
            };
            if loading {
                plugins.web_panel_loading();
            }
            let mut scripts = if loaded { plugins.web_panel_loaded() } else { Vec::new() };
            scripts.extend(plugins.take_web_scripts());
            for script in scripts {
                let _ = self.view.evaluate_script(&script);
            }
        }
    }
}

/// The app's X11 window (or XWayland's), which a view from the library is a child of.
#[cfg(target_os = "linux")]
fn parent_window() -> Result<std::ffi::c_ulong, String> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let window = WINDOW.get().ok_or("the window isn't made yet")?;
    match window.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Xlib(h)) => Ok(h.window),
        Ok(RawWindowHandle::Xcb(h)) => Ok(std::ffi::c_ulong::from(h.window.get())),
        _ => Err("a web view needs X11 or XWayland".to_owned()),
    }
}

/// The panel's page in a view of the web view library (Linux), its calls answered here.
#[cfg(any(target_os = "linux", test))]
#[allow(unsafe_code)] // the library's calls, and the app's side handed to it
#[cfg_attr(not(target_os = "linux"), allow(dead_code))] // its tests alone, off Linux
mod in_library {
    use std::ffi::{c_ulong, c_void};
    use std::sync::{Arc, Mutex, PoisonError};

    use procraft_core::{Plugins, WebAnswer, WebPanel};

    use super::loader::{Library, abi};
    use super::{DESKTOP_BRIDGE, SCHEME, core_url, shown_url};

    /// What the page did since the interface last looked, and why a view didn't open.
    #[derive(Default)]
    struct Told {
        loading: bool,
        loaded: bool,
        why: Option<String>,
    }

    /// The app's side of one view, lent to the library until it calls `release`.
    struct Side {
        plugins: Arc<Plugins>,
        origin: String,
        told: Arc<Mutex<Told>>,
    }

    /// # Safety (each call below)
    /// `ctx` is a `Side` this module made and the library hasn't released; texts lent for the call.
    unsafe fn side<'a>(ctx: *mut c_void) -> &'a Side {
        // SAFETY: as above
        unsafe { &*ctx.cast::<Side>() }
    }

    unsafe extern "C" fn serve(ctx: *mut c_void, url: abi::Text, reply: abi::Reply, to: *mut c_void) {
        // SAFETY: the library's promise (`abi::Host`)
        let (side, url) = unsafe { (side(ctx), url.read()) };
        let (status, body, mime, policy) = match side.plugins.web_panel_request(core_url(&side.origin, &url)) {
            WebAnswer::Asset { bytes, mime, policy } => (200, bytes, mime, policy),
            WebAnswer::Missing => (404, Vec::new(), "text/plain".to_owned(), String::new()),
            // the network is the web view's own, held to the page's policy: nothing of it comes here
            WebAnswer::Network | WebAnswer::Blocked => (403, Vec::new(), "text/plain".to_owned(), String::new()),
        };
        let answer = abi::Answer {
            status,
            body: abi::Text { ptr: body.as_ptr(), len: body.len() },
            mime: abi::Text::of(&mime),
            policy: abi::Text::of(&policy),
        };
        // SAFETY: the library's call, its `to`; the answer lives through it
        unsafe { reply(to, &answer) }
    }

    unsafe extern "C" fn post(ctx: *mut c_void, text: abi::Text) {
        // SAFETY: the library's promise
        let (side, text) = unsafe { (side(ctx), text.read()) };
        side.plugins.web_panel_message(text);
    }

    unsafe extern "C" fn navigates(ctx: *mut c_void, url: abi::Text) -> bool {
        // SAFETY: the library's promise
        let (side, url) = unsafe { (side(ctx), url.read()) };
        side.plugins.web_panel_navigates(core_url(&side.origin, &url))
    }

    unsafe extern "C" fn page_load(ctx: *mut c_void, event: u32) {
        // SAFETY: the library's promise
        let side = unsafe { side(ctx) };
        let mut told = side.told.lock().unwrap_or_else(PoisonError::into_inner);
        match event {
            abi::LOAD_STARTED => told.loading = true,
            abi::LOAD_FINISHED => told.loaded = true,
            _ => {}
        }
    }

    unsafe extern "C" fn failed(ctx: *mut c_void, why: abi::Text) {
        // SAFETY: the library's promise
        let (side, why) = unsafe { (side(ctx), why.read()) };
        side.told.lock().unwrap_or_else(PoisonError::into_inner).why = Some(why);
    }

    unsafe extern "C" fn release(ctx: *mut c_void) {
        // SAFETY: made by `Box::into_raw` in `Shown::make_in`, released once
        drop(unsafe { Box::from_raw(ctx.cast::<Side>()) });
    }

    fn rect_of([left, top, width, height]: [f64; 4]) -> abi::Rect {
        abi::Rect { left, top, width, height }
    }

    /// The library, loaded the first time a web panel opens, GTK started: or why not (kept, so
    /// it is looked for once).
    #[cfg(target_os = "linux")]
    fn library() -> Result<&'static Library, String> {
        static LIBRARY: std::sync::OnceLock<Result<Library, String>> = std::sync::OnceLock::new();
        let loaded = LIBRARY.get_or_init(|| {
            let app = std::env::current_exe().ok();
            let told = std::env::var_os("PROCRAFT_WEB_VIEW").map(std::path::PathBuf::from);
            let library = super::loader::find(&super::loader::places(app.as_deref(), told))?;
            // SAFETY: on the interface's thread, the app's main one, as every call of the library
            if unsafe { (library.start)() } { Ok(library) } else { Err("GTK didn't start (no X11 display)".to_owned()) }
        });
        loaded.as_ref().map_err(Clone::clone)
    }

    pub(super) struct Shown {
        pub(super) key: [String; 4],
        view: *mut c_void,
        library: &'static Library,
        told: Arc<Mutex<Told>>,
    }

    impl Shown {
        #[cfg(target_os = "linux")]
        pub(super) fn make(
            plugins: &Arc<Plugins>,
            panel: &WebPanel,
            rect: [f64; 4],
            key: [String; 4],
        ) -> Result<Shown, String> {
            // the window first: no library is loaded (nor GTK started) where no view could go
            let parent = super::parent_window()?;
            Shown::make_in(library(), Ok(parent), plugins, panel, rect, key)
        }

        /// `panel`'s page in a view of `library`, in the window `parent`: or why not.
        pub(super) fn make_in(
            library: Result<&'static Library, String>,
            parent: Result<c_ulong, String>,
            plugins: &Arc<Plugins>,
            panel: &WebPanel,
            rect: [f64; 4],
            key: [String; 4],
        ) -> Result<Shown, String> {
            let library = library?;
            let parent = parent?;
            let told = Arc::new(Mutex::new(Told::default()));
            let side =
                Side { plugins: Arc::clone(plugins), origin: panel.origin_host.clone(), told: Arc::clone(&told) };
            let host = abi::Host {
                ctx: Box::into_raw(Box::new(side)).cast(),
                serve,
                post,
                navigates,
                page_load,
                failed,
                release,
            };
            let url = shown_url(&panel.origin_host, &panel.page_url);
            let scripts = format!("{DESKTOP_BRIDGE}\n{}", panel.bridge);
            let page = abi::Page {
                parent,
                rect: rect_of(rect),
                url: abi::Text::of(&url),
                scheme: abi::Text::of(SCHEME),
                scripts: abi::Text::of(&scripts),
            };
            // SAFETY: the page's texts live through the call; `host`'s calls are this module's,
            // on this thread (the interface's), its side released by the library once
            let view = unsafe { (library.open)(&page, host) };
            if view.is_null() {
                let why = told.lock().unwrap_or_else(PoisonError::into_inner).why.take();
                return Err(why.unwrap_or_else(|| "the web view didn't open".to_owned()));
            }
            Ok(Shown { key, view, library, told })
        }

        /// Each frame: GTK's events, where it is, what its page did, and the plugin's posts
        /// handed to it.
        pub(super) fn turn(&mut self, plugins: &Plugins, rect: [f64; 4]) {
            // SAFETY: the library's calls on its thread, the view its own and open
            unsafe {
                (self.library.turn)();
                (self.library.place)(self.view, rect_of(rect));
            }
            let (loading, loaded) = {
                let mut told = self.told.lock().unwrap_or_else(PoisonError::into_inner);
                (std::mem::take(&mut told.loading), std::mem::take(&mut told.loaded))
            };
            if loading {
                plugins.web_panel_loading();
            }
            let mut scripts = if loaded { plugins.web_panel_loaded() } else { Vec::new() };
            scripts.extend(plugins.take_web_scripts());
            for script in scripts {
                // SAFETY: as above; the script lives through the call
                unsafe { (self.library.run)(self.view, abi::Text::of(&script)) }
            }
        }
    }

    impl Drop for Shown {
        fn drop(&mut self) {
            // SAFETY: the view the library made, closed once
            unsafe { (self.library.close)(self.view) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_s_address_goes_to_the_web_view_and_back_as_the_core_has_it() {
        let origin = "jane-mixer.plugin.invalid";
        let core = format!("https://{origin}/assets/mixer.html?a=1#b");
        let shown = shown_url(origin, &core);
        assert!(shown.contains(origin) && shown.contains("craft-plugin"), "{shown}");
        assert_eq!(core_url(origin, &shown), core);
        // another site's address is left as it is
        assert_eq!(core_url(origin, "https://example.com/x"), "https://example.com/x");
        assert_eq!(core_url(origin, "craft-plugin://other.plugin.invalid/x"), "craft-plugin://other.plugin.invalid/x");
    }

    fn panel() -> WebPanel {
        WebPanel {
            plugin: "jane.mixer".to_owned(),
            id: "mixer".to_owned(),
            title: "Mixer".to_owned(),
            width: 320.0,
            height: 240.0,
            origin_host: "jane-mixer.plugin.invalid".to_owned(),
            page: "assets/mixer.html".to_owned(),
            page_url: "https://jane-mixer.plugin.invalid/assets/mixer.html".to_owned(),
            policy: "default-src 'self'".to_owned(),
            bridge: String::new(),
        }
    }

    #[test]
    fn without_the_web_view_library_the_panel_shows_the_card_and_isn_t_tried_each_frame() {
        let (plugins, panel) = (Plugins::new(), panel());
        let key = key_of(&panel);
        // WebKitGTK not installed: the library didn't load, and the reason is passed on
        let places = loader::places(Some(std::path::Path::new("/nowhere/bin/procraft")), None);
        let Err(missing) = loader::find(&places) else { panic!("a library loaded from nowhere") };
        let Err(why) = in_library::Shown::make_in(Err(missing), Ok(1), &plugins, &panel, [0.0; 4], key.clone()) else {
            panic!("a view without its library")
        };
        assert!(why.contains(loader::abi::FILE), "{why}");
        // the panel: no view (no window to put one in here), so the card; remembered until hidden
        let mut view = WebView::default();
        assert!(!view.show(&plugins, &panel, [0.0, 0.0, 320.0, 240.0]));
        assert_eq!(view.failed.as_ref(), Some(&key));
        assert!(!view.show(&plugins, &panel, [0.0, 0.0, 320.0, 240.0]));
        view.hide();
        assert!(view.failed.is_none());
    }
}
