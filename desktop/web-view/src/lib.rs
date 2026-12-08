//! A plugin's web panel on Linux: WebKitGTK 4.1 through wry, as a child of the app's X11 window. A
//! library of its own, which the desktop app loads while it runs and only where WebKitGTK is
//! installed: without it the app starts as ever and the panel shows a card saying it needs a web
//! view. The app's side of each view (the files the page asks for, its posts, where it may go)
//! comes through the calls in [`abi`]; this side only drives the view. Elsewhere it is empty: on
//! Windows and a Mac the app holds its web view itself.
#![allow(unsafe_code)] // the calls to and from the app are C's

pub mod abi;

#[cfg(target_os = "linux")]
mod linux {
    use std::borrow::Cow;
    use std::ffi::{c_ulong, c_void};
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::rc::Rc;

    use wry::http::{Request, Response, header};
    use wry::raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle, WindowHandle, XlibWindowHandle};

    use crate::abi::{self, Answer, Host, Page, Rect, Text};

    /// The app's side of a view, released once the last of the view's handlers lets it go.
    struct App(Host);

    impl Drop for App {
        fn drop(&mut self) {
            // SAFETY: the app's call, once, as `abi::Host` says
            unsafe { (self.0.release)(self.0.ctx) }
        }
    }

    impl App {
        fn serve(&self, url: &str) -> Response<Cow<'static, [u8]>> {
            struct Got(Option<(u16, Vec<u8>, String, String)>);
            unsafe extern "C" fn reply(to: *mut c_void, answer: *const Answer) {
                // SAFETY: `to` is the `Got` lent below, `answer` the app's, both for this call
                let (got, answer) = unsafe { (&mut *to.cast::<Got>(), &*answer) };
                // SAFETY: the answer's texts are lent for this call
                let (body, mime, policy) = unsafe { (answer.body.bytes(), answer.mime.read(), answer.policy.read()) };
                got.0 = Some((answer.status, body, mime, policy));
            }
            let mut got = Got(None);
            // SAFETY: the app's call; `url` and `got` live through it
            unsafe { (self.0.serve)(self.0.ctx, Text::of(url), reply, (&raw mut got).cast()) };
            let (status, body, mime, policy) =
                got.0.unwrap_or((404, Vec::new(), "text/plain".to_owned(), String::new()));
            let mut response = Response::builder().status(status).header(header::CONTENT_TYPE, mime);
            if !policy.is_empty() {
                response = response.header("Content-Security-Policy", policy);
            }
            response.body(Cow::Owned(body)).unwrap_or_else(|_| Response::new(Cow::Borrowed(&[][..])))
        }
    }

    /// The app's X11 window, as wry takes a parent.
    struct Parent(c_ulong);

    impl HasWindowHandle for Parent {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            let raw = RawWindowHandle::Xlib(XlibWindowHandle::new(self.0));
            // SAFETY: the app's window outlives its web views (it closes them first)
            Ok(unsafe { WindowHandle::borrow_raw(raw) })
        }
    }

    fn bounds(rect: Rect) -> wry::Rect {
        wry::Rect {
            position: wry::dpi::PhysicalPosition::new(rect.left, rect.top).into(),
            size: wry::dpi::PhysicalSize::new(rect.width.max(1.0), rect.height.max(1.0)).into(),
        }
    }

    pub fn start() -> bool {
        // the app's window is X11's (or XWayland's), so GTK's must be too
        gtk::gdk::set_allowed_backends("x11");
        gtk::init().is_ok()
    }

    /// `page` in a view, or why not (told to the app before its side is released).
    pub fn open(page: &Page, host: Host) -> Result<wry::WebView, String> {
        let app = Rc::new(App(host));
        let made = build(page, &app);
        if let Err(why) = &made {
            // SAFETY: the app's call, its context still its own; the text lives through it
            unsafe { (host.failed)(host.ctx, Text::of(why)) }
        }
        made
    }

    fn build(page: &Page, app: &Rc<App>) -> Result<wry::WebView, String> {
        // SAFETY: the page's texts are lent for this call
        let (url, scheme, scripts) = unsafe { (page.url.read(), page.scheme.read(), page.scripts.read()) };
        if page.parent == 0 {
            return Err("no window".to_owned());
        }
        let parent = Parent(page.parent);
        if !gtk::is_initialized_main_thread() {
            return Err("GTK isn't started on this thread".to_owned());
        }
        let (served, posted, leaves, loads) = (Rc::clone(app), Rc::clone(app), Rc::clone(app), Rc::clone(app));
        let builder = wry::WebViewBuilder::new()
            .with_bounds(bounds(page.rect))
            .with_incognito(true)
            .with_initialization_script(scripts)
            .with_custom_protocol(scheme, move |_, request: Request<Vec<u8>>| served.serve(&request.uri().to_string()))
            .with_ipc_handler(move |request: Request<String>| {
                // SAFETY: the app's call; the text lives through it
                unsafe { (posted.0.post)(posted.0.ctx, Text::of(request.body())) }
            })
            .with_navigation_handler(move |url| {
                // SAFETY: the app's call; the text lives through it
                unsafe { (leaves.0.navigates)(leaves.0.ctx, Text::of(&url)) }
            })
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_on_page_load_handler(move |event, _| {
                let event = match event {
                    wry::PageLoadEvent::Started => abi::LOAD_STARTED,
                    wry::PageLoadEvent::Finished => abi::LOAD_FINISHED,
                };
                // SAFETY: the app's call
                unsafe { (loads.0.page_load)(loads.0.ctx, event) }
            })
            .with_url(url);
        // a panic in GTK or wry stays here: the app goes on with the card
        match catch_unwind(AssertUnwindSafe(|| builder.build_as_child(&parent))) {
            Ok(Ok(view)) => Ok(view),
            Ok(Err(e)) => Err(e.to_string()),
            Err(_) => Err("the web view stopped while opening".to_owned()),
        }
    }

    pub fn turn() {
        if gtk::is_initialized_main_thread() {
            while gtk::events_pending() {
                gtk::main_iteration_do(false);
            }
        }
    }

    pub fn place(view: &wry::WebView, rect: Rect) {
        let _ = view.set_bounds(bounds(rect));
    }

    pub fn run(view: &wry::WebView, script: &str) {
        let _ = view.evaluate_script(script);
    }
}

/// [`abi::AbiFn`].
#[unsafe(no_mangle)]
pub extern "C" fn procraft_web_view_abi() -> u32 {
    abi::ABI
}

/// [`abi::StartFn`].
///
/// # Safety
/// Called on the app's main thread, the one its views are opened, turned and closed on.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn procraft_web_view_start() -> bool {
    #[cfg(target_os = "linux")]
    {
        std::panic::catch_unwind(linux::start).unwrap_or(false)
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// [`abi::OpenFn`].
///
/// # Safety
/// `page` points to a page whose texts are readable for the call; `host`'s calls are the app's,
/// as [`abi::Host`] says. On the thread [`procraft_web_view_start`] started GTK on.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn procraft_web_view_open(page: *const abi::Page, host: abi::Host) -> *mut std::ffi::c_void {
    // SAFETY: the caller's promise
    let Some(page) = (unsafe { page.as_ref() }) else {
        // SAFETY: the app's call, once
        unsafe { (host.release)(host.ctx) };
        return std::ptr::null_mut();
    };
    #[cfg(target_os = "linux")]
    {
        match linux::open(page, host) {
            Ok(view) => Box::into_raw(Box::new(view)).cast(),
            // told why and released already
            Err(_) => std::ptr::null_mut(),
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = page;
        // SAFETY: the app's calls, once each
        unsafe {
            (host.failed)(host.ctx, abi::Text::of("no web view here"));
            (host.release)(host.ctx);
        }
        std::ptr::null_mut()
    }
}

/// [`abi::TurnFn`].
///
/// # Safety
/// On the thread GTK started on.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn procraft_web_view_turn() {
    #[cfg(target_os = "linux")]
    linux::turn();
}

#[cfg(target_os = "linux")]
fn view_of<'a>(view: *mut std::ffi::c_void) -> Option<&'a wry::WebView> {
    // SAFETY: a view `procraft_web_view_open` made and not yet closed, or null
    unsafe { view.cast::<wry::WebView>().as_ref() }
}

/// [`abi::PlaceFn`].
///
/// # Safety
/// `view` is null or one [`procraft_web_view_open`] made and not yet closed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn procraft_web_view_place(view: *mut std::ffi::c_void, rect: abi::Rect) {
    #[cfg(target_os = "linux")]
    if let Some(view) = view_of(view) {
        linux::place(view, rect);
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (view, rect);
}

/// [`abi::RunFn`].
///
/// # Safety
/// As [`procraft_web_view_place`]; `script` readable for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn procraft_web_view_run(view: *mut std::ffi::c_void, script: abi::Text) {
    #[cfg(target_os = "linux")]
    if let Some(view) = view_of(view) {
        // SAFETY: the caller's promise
        linux::run(view, &unsafe { script.read() });
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (view, script);
}

/// [`abi::CloseFn`].
///
/// # Safety
/// As [`procraft_web_view_place`]; `view` is not used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn procraft_web_view_close(view: *mut std::ffi::c_void) {
    #[cfg(target_os = "linux")]
    if !view.is_null() {
        // SAFETY: the caller's promise: made by `procraft_web_view_open`, closed once
        drop(unsafe { Box::from_raw(view.cast::<wry::WebView>()) });
        // its window goes now, not at the next panel's turn
        linux::turn();
    }
    #[cfg(not(target_os = "linux"))]
    let _ = view;
}
