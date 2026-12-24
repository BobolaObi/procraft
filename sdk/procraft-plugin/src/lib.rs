//! Write ProCraft plugins in Rust.
//!
//! A plugin is a WebAssembly module built against the `procraft@1` interface. This crate is the safe
//! side of it: every API method as a Rust function, the messages the app sends as an enum, and one
//! macro that exports what the app calls. See `docs/plugins/v2.md` in the ProCraft repository for
//! the whole design.
//!
//! ```ignore
//! use procraft_plugin::{commands, layers, ui, Message, Plugin};
//!
//! #[derive(Default)]
//! struct Hello;
//!
//! impl Plugin for Hello {
//!     fn start(&mut self) -> procraft_plugin::Result<()> {
//!         commands::register("hello", "Add a Hello layer")?;
//!         ui::menu_item("hello", "Add a Hello layer", "hello", ui::Place::Layers)?;
//!         Ok(())
//!     }
//!
//!     fn command(&mut self, name: &str, _args: serde_json::Value) {
//!         if name == "hello" {
//!             let _ = layers::add(Some("Hello"));
//!         }
//!     }
//! }
//!
//! procraft_plugin::export!(Hello);
//! ```
//!
//! ## Drawn and web panels
//!
//! Past a panel of rows ([`ui::Panel`]), a plugin can draw a panel itself ([`ui::DrawnPanel`]),
//! painted by the app's own painter, or show a page of its own in the platform's web view
//! ([`ui::WebPanel`]). A drawn panel answers [`Plugin::draw`] with a [`ui::Picture`], and touches on
//! it come to [`Plugin::pointer`]:
//!
//! ```no_run
//! use procraft_plugin::Plugin;
//! use procraft_plugin::serde_json::Value;
//! use procraft_plugin::ui::{self, Align, Colour, Paint, Picture, Pointer, Touch};
//!
//! #[derive(Default)]
//! struct Level {
//!     level: f32,
//!     width: f32,
//! }
//!
//! impl Plugin for Level {
//!     fn command(&mut self, name: &str, _args: Value) {
//!         if name == "level" {
//!             let _ = ui::DrawnPanel::new("level", 240.0, 48.0).title("Level").show();
//!         }
//!     }
//!
//!     fn draw(&mut self, _panel: &str, width: f32, height: f32) -> Option<Picture> {
//!         self.width = width;
//!         let words = format!("{:.0}%", self.level * 100.0);
//!         let picture = Picture::new()
//!             .round_rect([0.0, 0.0, width, height], 8.0, Paint::fill(Colour::rgb(0x2c2c2e)))
//!             .round_rect([0.0, 0.0, width * self.level, height], 8.0, Paint::fill(Colour::rgb(0x0a84ff)))
//!             .text([width / 2.0, height / 2.0 + 5.0], &words, 15.0, Colour::rgb(0xffffff), Align::Middle);
//!         Some(picture)
//!     }
//!
//!     fn pointer(&mut self, panel: &str, touch: Touch) {
//!         if touch.pointer != Pointer::Cancel && self.width > 0.0 {
//!             self.level = (touch.x / self.width).clamp(0.0, 1.0);
//!             let _ = ui::redraw(panel);
//!         }
//!     }
//! }
//! ```
//!
//! A web panel's page is one of the plugin's `assets/`, and nothing outside them reaches it (the
//! internet only once the person lets the plugin, to the domains its manifest names). Page and
//! plugin talk in JSON: the page's `craft.post(data)` comes to [`Plugin::web`], and
//! [`ui::web_post`] reaches the page as a `message` event:
//!
//! ```html
//! <!-- assets/mixer.html -->
//! <input id="level" type="range" min="0" max="100">
//! <script>
//!   const level = document.getElementById("level");
//!   level.oninput = () => craft.post({ level: Number(level.value) });
//!   window.addEventListener("message", (event) => { level.value = event.data.level; });
//! </script>
//! ```
//!
//! ```no_run
//! use procraft_plugin::serde_json::{Value, json};
//! use procraft_plugin::{Plugin, ui};
//!
//! #[derive(Default)]
//! struct Mixer {
//!     level: u64,
//! }
//!
//! impl Plugin for Mixer {
//!     fn command(&mut self, name: &str, _args: Value) {
//!         if name == "mixer" {
//!             let _ = ui::WebPanel::new("mixer", "mixer.html", 320.0, 120.0).title("Mixer").show();
//!             // (kept until the page has loaded)
//!             let _ = ui::web_post("mixer", &json!({ "level": self.level }));
//!         }
//!     }
//!
//!     fn web(&mut self, _panel: &str, data: Value) {
//!         if let Some(level) = data["level"].as_u64() {
//!             self.level = level.min(100);
//!         }
//!     }
//! }
//! ```
//!
//! **Updates don't break plugins.** A plugin built with this crate keeps working on every later
//! ProCraft: the interface it imports (`procraft@1`) is kept for good, its methods, events and
//! command names are only ever added to, renamed ones keep their old names, and deprecated ones go
//! on working. A newer app's replies may carry fields this crate doesn't know; they are passed over.
//!
//! ## Jobs and GPU compute
//!
//! Long work goes to a **job**: [`jobs::start`] hands it to a worker, a fresh copy of the plugin
//! on a thread of its own, which runs [`Plugin::job`] and answers with a [`Message::Job`] (so a
//! slow job never holds up the plugin's own messages, let alone the interface). Work over many
//! pixels or numbers goes to the **GPU**: [`gpu::Compute`] runs a WGSL `fn work(i: u32)` once
//! for each item over buffers and layers. Both have limits the app enforces: a job's two minutes
//! and memory, a GPU run's buffer sizes and each item's loop budget.
//!
//! ```no_run
//! use procraft_plugin::serde_json::{self, Value};
//! use procraft_plugin::{gpu, jobs, ui, Plugin, Result};
//!
//! #[derive(Default)]
//! struct Primes;
//!
//! impl Plugin for Primes {
//!     fn start(&mut self) -> Result<()> {
//!         procraft_plugin::commands::register("count", "Count primes")?;
//!         procraft_plugin::commands::register("invert", "Invert the layer on the GPU")?;
//!         Ok(())
//!     }
//!
//!     fn command(&mut self, name: &str, _args: Value) {
//!         match name {
//!             "count" => {
//!                 let _ = jobs::start("count", &serde_json::json!({ "below": 10_000_000 }));
//!             }
//!             "invert" => {
//!                 let Ok(Some(layer)) = procraft_plugin::layers::current() else { return };
//!                 // each pixel a word, RGBA from its lowest byte: the colour flipped, alpha kept
//!                 let code = "fn work(i: u32) { let p = load(0u, i); store(0u, i, (~p & 0xffffffu) | (p & 0xff000000u)); }";
//!                 let size = procraft_plugin::document::info().map(|d| d.width * d.height).unwrap_or(0);
//!                 let run = gpu::Compute::new(code, size).layer("pixels", layer.id).write_layer("pixels", layer.id);
//!                 if let Err(e) = run.run() {
//!                     let _ = ui::notice(&format!("Couldn't invert: {}", e.message));
//!                 }
//!             }
//!             _ => {}
//!         }
//!     }
//!
//!     // on the worker: no interface, no artwork, only its input
//!     fn job(&mut self, _name: &str, input: Value) -> Result<Value> {
//!         let below = input["below"].as_u64().unwrap_or(0);
//!         let mut sieve = vec![true; below as usize];
//!         let mut count = 0;
//!         for n in 2..below as usize {
//!             if n % 100_000 == 0 {
//!                 jobs::progress(n as f32 / below as f32);
//!             }
//!             if sieve[n] {
//!                 count += 1;
//!                 (n * n..below as usize).step_by(n).for_each(|m| sieve[m] = false);
//!             }
//!         }
//!         Ok(serde_json::json!(count))
//!     }
//!
//!     fn job_done(&mut self, _job: u64, _name: &str, result: Result<Value>) {
//!         let words = match result {
//!             Ok(count) => format!("{count} primes"),
//!             Err(e) => format!("Counting stopped: {}", e.message),
//!         };
//!         let _ = ui::notice(&words);
//!     }
//! }
//!
//! procraft_plugin::export!(Primes);
//! ```
//!
//! ## Stepping in on the app's commands
//!
//! [`commands::wrap`] tells the plugin [`Message::Before`] and [`Message::After`] around one of
//! the app's commands however it is run (a button, a key, a gesture); [`commands::replace`] takes
//! it over ([`Message::Instead`], with [`commands::pass`] to let the app's own go ahead). The app's
//! own methods are there by name too ([`app::api`], [`app::method`]), generated from what its
//! screens call: unlike the rest of this crate, they may change with the app.
//!
//! ```no_run
//! use procraft_plugin::serde_json::Value;
//! use procraft_plugin::{commands, Plugin, Result};
//!
//! #[derive(Default)]
//! struct Careful;
//!
//! impl Plugin for Careful {
//!     fn start(&mut self) -> Result<()> {
//!         commands::replace("layer.clear")
//!     }
//!
//!     fn instead(&mut self, _command: &str, _args: Value, call: u64) {
//!         // keep a copy first, then let the app clear it as it would have
//!         let _ = commands::run("layer.duplicate", Value::Null);
//!         let _ = commands::pass(call);
//!     }
//! }
//!
//! procraft_plugin::export!(Careful);
//! ```

use serde::de::DeserializeOwned;
use serde_json::{Value, json};

pub use serde_json;

/// The interface this crate is built against: the app's `procraft@1`.
pub const API: u32 = 1;

/// What went wrong with a call: a code to act on (`unknown_method`, `bad_arguments`,
/// `no_document`, `not_found`, `refused`, `unsupported`, `too_big`, `busy`: try again before long,
/// `unreachable`: a granted folder can't be reached) and words for a person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub code: String,
    pub message: String,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for Error {}

impl Error {
    fn local(code: &str, message: impl Into<String>) -> Error {
        Error { code: code.to_owned(), message: message.into() }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// The functions the app gives, from `procraft@1` (`craft@1` with the `craft` feature).
#[cfg(target_arch = "wasm32")]
mod sys {
    #[cfg_attr(feature = "craft", link(wasm_import_module = "craft@1"))]
    #[cfg_attr(not(feature = "craft"), link(wasm_import_module = "procraft@1"))]
    unsafe extern "C" {
        pub fn call(method: *const u8, method_len: i32, args: *const u8, args_len: i32) -> i32;
        pub fn reply(to: *mut u8) -> i32;
        pub fn read_pixels(layer: i64, x: i32, y: i32, w: i32, h: i32, to: *mut u8) -> i32;
        pub fn write_pixels(layer: i64, x: i32, y: i32, w: i32, h: i32, from: *const u8) -> i32;
        pub fn read_mask(x: i32, y: i32, w: i32, h: i32, to: *mut u8) -> i32;
        pub fn write_mask(x: i32, y: i32, w: i32, h: i32, from: *const u8) -> i32;
        pub fn log(level: i32, at: *const u8, len: i32);
    }
}

/// Runs API method `method` with `args`, and reads its reply.
pub fn call(method: &str, args: &Value) -> Result<Value> {
    let args = if args.is_null() { Vec::new() } else { serde_json::to_vec(args).unwrap_or_default() };
    let (ok, reply) = raw_call(method, &args)?;
    let value: Value =
        if reply.is_empty() { Value::Null } else { serde_json::from_slice(&reply).unwrap_or(Value::Null) };
    if ok {
        Ok(value)
    } else {
        let field = |name: &str| value.get(name).and_then(Value::as_str).unwrap_or_default().to_owned();
        Err(Error { code: field("error"), message: field("message") })
    }
}

/// [`call`], its reply read as `T`.
pub fn call_as<T: DeserializeOwned>(method: &str, args: &Value) -> Result<T> {
    let value = call(method, args)?;
    serde_json::from_value(value).map_err(|e| Error::local("bad_reply", e.to_string()))
}

#[cfg(target_arch = "wasm32")]
fn raw_call(method: &str, args: &[u8]) -> Result<(bool, Vec<u8>)> {
    // SAFETY: the app reads `method` and `args` within their lengths, and writes the reply's
    // length of bytes into the buffer it is handed.
    unsafe {
        let n = sys::call(method.as_ptr(), method.len() as i32, args.as_ptr(), args.len() as i32);
        let (ok, len) = if n >= 0 { (true, n as usize) } else { (false, (-(n + 1)) as usize) };
        let mut reply = vec![0_u8; len];
        if len > 0 && sys::reply(reply.as_mut_ptr()) != 1 {
            return Err(Error::local("no_reply", "the reply couldn't be read"));
        }
        Ok((ok, reply))
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn raw_call(method: &str, args: &[u8]) -> Result<(bool, Vec<u8>)> {
    #[cfg(test)]
    tests::CALLS
        .with(|c| c.borrow_mut().push((method.to_owned(), serde_json::from_slice(args).unwrap_or(Value::Null))));
    #[cfg(not(test))]
    let _ = (method, args);
    Err(Error::local("unsupported", "a plugin runs as WebAssembly inside ProCraft"))
}

/// A line in the app's log.
pub fn log(level: LogLevel, text: &str) {
    #[cfg(target_arch = "wasm32")]
    // SAFETY: the app reads `text` within its length.
    unsafe {
        sys::log(level as i32, text.as_ptr(), text.len() as i32);
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = (level, text);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    Info = 0,
    Warning = 1,
    Error = 2,
}

/// The app itself.
pub mod app {
    use super::*;

    #[derive(Clone, Debug, serde::Deserialize)]
    pub struct Info {
        /// The app's version, as `0.1.0` or `0.1.0-beta`.
        pub version: String,
        /// The plugin interfaces it gives.
        pub api: Vec<u32>,
        /// `android`, `ios`, `windows`, `macos` or `linux`.
        pub platform: String,
    }

    pub fn info() -> Result<Info> {
        call_as("app.info", &Value::Null)
    }

    /// A value of the app's own features a plugin may hold.
    #[derive(Clone, Debug, serde::Deserialize)]
    pub struct AppValue {
        pub key: String,
        pub words: String,
        /// `switch` or `whole`.
        pub kind: String,
        #[serde(default)]
        pub least: Option<i64>,
        #[serde(default)]
        pub most: Option<i64>,
        /// The app's own value, without any plugin.
        pub usual: Value,
        /// Whether this plugin holds it, and at what.
        pub held: bool,
        #[serde(default)]
        pub value: Option<Value>,
    }

    /// Every value of the app's own features a plugin may hold (`guide.radial_segments`,
    /// `view.smooth`, …), and whether this one holds each.
    pub fn values() -> Result<Vec<AppValue>> {
        call_as("app.values", &Value::Null)
    }

    /// Holds the app's value `key` at `value` while this plugin runs: the app's own features use it
    /// as they would their usual one, which comes back when the plugin lets go or stops.
    pub fn hold(key: &str, value: Value) -> Result<()> {
        call("app.hold", &json!({ "key": key, "value": value })).map(|_| ())
    }

    /// Lets go of the app's value `key`: the app's usual comes back.
    pub fn release(key: &str) -> Result<()> {
        call("app.release", &json!({ "key": key })).map(|_| ())
    }

    /// The app's own methods, generated from what its screens call (`app.api`): `{ "tier",
    /// "methods": [{ "name", "args", "answer", "doc" }], "left_out" }`. Unlike every other call
    /// here, they **may change with the app**: check this first.
    pub fn api() -> Result<Value> {
        call("app.api", &Value::Null)
    }

    /// One of them by its name in [`api`] (`canvas.<method>`, `plugins.<method>`), its arguments
    /// by name: `app::method("canvas.set_layer_name", &json!({ "id": 3, "name": "Sky" }))`.
    pub fn method(name: &str, args: &Value) -> Result<Value> {
        call(&format!("app.{name}"), args)
    }
}

/// Doors: where the app asks the plugin's code directly, on its own paths (each sample of a stroke,
/// a key, a fill), through a copy of the code of its own (`docs/plugins/v2.md`). A door calls the
/// exports version 1's hook of the same name calls (`docs/plugins.md`), written with
/// `#[unsafe(no_mangle)] pub extern "C" fn procraft_position(x: f32, y: f32) -> i64 { … }` and so on.
/// That copy is told the plugin's settings by their place, through [`door_settings!`]; it calls
/// nothing of the app's.
pub mod doors {
    use super::*;
    use core::sync::atomic::{AtomicU32, Ordering};

    /// Opens door `door` (`position`, `pressure`, `fill_mask`, …).
    pub fn open(door: &str) -> Result<()> {
        call("doors.open", &json!({ "door": door })).map(|_| ())
    }

    pub fn close(door: &str) -> Result<()> {
        call("doors.close", &json!({ "door": door })).map(|_| ())
    }

    /// The doors open.
    pub fn list() -> Result<Vec<String>> {
        call_as("doors.list", &Value::Null)
    }

    /// The plugin's settings as the copy behind its doors is told them, by their place in
    /// `ui::settings` (a switch is 1 or 0): `static SETTINGS: Settings<2> = Settings::new([0.0, 1.0]);`
    pub struct Settings<const N: usize> {
        values: [AtomicU32; N],
    }

    impl<const N: usize> Settings<N> {
        pub const fn new(starts: [f32; N]) -> Settings<N> {
            let mut values = [const { AtomicU32::new(0) }; N];
            let mut i = 0;
            while i < N {
                values[i] = AtomicU32::new(starts[i].to_bits());
                i += 1;
            }
            Settings { values }
        }

        pub fn get(&self, at: usize) -> f32 {
            self.values.get(at).map_or(0.0, |v| f32::from_bits(v.load(Ordering::Relaxed)))
        }

        pub fn on(&self, at: usize) -> bool {
            self.get(at) != 0.0
        }

        pub fn set(&self, at: i32, value: f32) {
            if let Some(v) = usize::try_from(at).ok().and_then(|at| self.values.get(at)) {
                v.store(value.to_bits(), Ordering::Relaxed);
            }
        }
    }

    /// A point as a door answers one (`procraft_position`, a picker's): `x` in the low half.
    pub fn point(x: f32, y: f32) -> i64 {
        (u64::from(x.to_bits()) | (u64::from(y.to_bits()) << 32)) as i64
    }
}

/// Exports `procraft_control`, by which the copy behind a plugin's doors is told its settings, into
/// the [`doors::Settings`] `$settings`.
#[macro_export]
macro_rules! door_settings {
    ($settings:path) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn procraft_control(index: i32, value: f32) {
            $settings.set(index, value);
        }
    };
}

/// How the canvas shows on the screen.
pub mod view {
    use super::*;

    /// How far the canvas is turned on the screen, radians (anticlockwise from upright).
    pub fn turn() -> Result<f32> {
        let reply = call("view.get", &Value::Null)?;
        Ok(reply.get("turn").and_then(Value::as_f64).unwrap_or(0.0) as f32)
    }

    /// Turns the canvas to `radians` on the screen, about the window's middle.
    pub fn set_turn(radians: f32) -> Result<()> {
        call("view.set", &json!({ "turn": radians })).map(|_| ())
    }
}

/// Every app action by name, and commands of the plugin's own.
pub mod commands {
    use super::*;

    #[derive(Clone, Debug, serde::Deserialize)]
    pub struct Command {
        pub name: String,
        pub label: String,
        pub group: String,
        #[serde(default)]
        pub args: Vec<String>,
    }

    /// Every command: the app's (`layer.new`, `view.fit`, …) and the plugins'.
    pub fn list() -> Result<Vec<Command>> {
        call_as("commands.list", &Value::Null)
    }

    /// Runs a command, as if the person had tapped it. The app's run on the interface's next turn;
    /// a plugin's (`<id>:<name>`) go to that plugin.
    pub fn run(name: &str, args: Value) -> Result<()> {
        call("commands.run", &json!({ "name": name, "args": args })).map(|_| ())
    }

    /// Adds a command of this plugin's, run by name as `<plugin id>:<name>`: running it sends this
    /// plugin [`crate::Plugin::command`] with `name`. Its full name.
    pub fn register(name: &str, label: &str) -> Result<String> {
        let reply = call("commands.register", &json!({ "name": name, "label": label }))?;
        Ok(reply.get("name").and_then(Value::as_str).unwrap_or(name).to_owned())
    }

    /// Steps in on one of the app's commands however it is run (a button, a key, a gesture, a
    /// menu): told [`crate::Message::Before`] as it starts and [`crate::Message::After`] once done.
    /// The app doesn't wait for either.
    pub fn wrap(name: &str) -> Result<()> {
        call("commands.wrap", &json!({ "name": name })).map(|_| ())
    }

    /// Takes one of the app's commands over: the app's own isn't done, and this plugin is told
    /// [`crate::Message::Instead`]. It lets the app's own go ahead with [`pass`]; one that doesn't
    /// answer within the app's time (two seconds), fails or stops lets it go ahead too. One plugin
    /// replaces a command at a time: the first to ask.
    pub fn replace(name: &str) -> Result<()> {
        call("commands.replace", &json!({ "name": name })).map(|_| ())
    }

    /// Takes back [`wrap`] or [`replace`].
    pub fn unwrap(name: &str) -> Result<()> {
        call("commands.unwrap", &json!({ "name": name })).map(|_| ())
    }

    /// Lets the app's own command go ahead after all, for the `call` of an `instead` message.
    pub fn pass(call_number: u64) -> Result<()> {
        call("commands.pass", &json!({ "call": call_number })).map(|_| ())
    }

    /// What this plugin steps in on.
    #[derive(Clone, Debug, serde::Deserialize)]
    pub struct Wrapped {
        pub name: String,
        /// Taken over, not only wrapped.
        pub replace: bool,
    }

    pub fn wrapped() -> Result<Vec<Wrapped>> {
        call_as("commands.wrapped", &Value::Null)
    }
}

/// The artwork open.
pub mod document {
    use super::*;

    #[derive(Clone, Debug, Default, serde::Deserialize)]
    pub struct Info {
        pub open: bool,
        #[serde(default)]
        pub width: u32,
        #[serde(default)]
        pub height: u32,
        #[serde(default)]
        pub dpi: f32,
        /// Changes whenever the layers or their settings change.
        #[serde(default)]
        pub revision: u64,
    }

    pub fn info() -> Result<Info> {
        call_as("document.info", &Value::Null)
    }

    /// What [`export()`] wrote: where (`name`, `size`, and `modified` in a granted folder), what the
    /// document held as it was written (its revision, read before), and the extension Share gives
    /// such a file.
    #[derive(Clone, Debug, Default, serde::Deserialize)]
    pub struct Exported {
        #[serde(default)]
        pub name: String,
        #[serde(default)]
        pub size: u64,
        #[serde(default)]
        pub modified: i64,
        #[serde(default)]
        pub revision: String,
        #[serde(default)]
        pub extension: String,
    }

    /// Document `document` (the app's id for it, as [`crate::gallery::list`] gives it; none: the
    /// one open) written out as the app's own file, the file Share makes, to `to`, whole. `busy`
    /// while something under way on it keeps it from being written: try again before long.
    pub fn export(document: Option<&str>, to: &crate::files::Place) -> Result<Exported> {
        call_as("document.export", &json!({ "document": document, "format": "document", "to": to.to_json() }))
    }
}

/// The documents in the gallery (artworks, projects: the app's word for them is `app.info`'s).
pub mod gallery {
    use super::*;

    /// A document, as the gallery has it.
    #[derive(Clone, Debug, Default, serde::Deserialize)]
    pub struct Document {
        /// The app's id for it: the same while it is there.
        pub document: String,
        pub name: String,
        /// What Share names its file, without the extension, and the extension.
        #[serde(default)]
        pub file_name: String,
        #[serde(default)]
        pub extension: String,
        /// Another whenever what it holds changes, and only then: compare it, never read it.
        #[serde(default)]
        pub revision: String,
        #[serde(default)]
        pub open: bool,
        /// The stack it is in, by the app's id for it.
        #[serde(default)]
        pub stack: Option<String>,
        #[serde(default)]
        pub modified: i64,
    }

    /// Every document, the stacks' too, in the gallery's order.
    pub fn list() -> Result<Vec<Document>> {
        call_as("gallery.list", &Value::Null)
    }

    /// Document `document`, if it is there.
    pub fn get(document: &str) -> Result<Option<Document>> {
        let found: Vec<Document> = call_as("gallery.list", &json!({ "document": document }))?;
        Ok(found.into_iter().next())
    }

    /// Where a document brought in goes.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Placing<'a> {
        New,
        /// Beside this document, in its stack.
        Beside(&'a str),
        /// In this document's place, which goes (`busy` while it is open).
        Replace(&'a str),
    }

    /// The file at `from` brought in as a document, `placing` it, named as it came or, with
    /// `suffix`, with that after its name in brackets: the new document.
    pub fn import(from: &crate::files::Place, placing: Placing<'_>, suffix: Option<&str>) -> Result<Document> {
        let mut args = from.to_json();
        match placing {
            Placing::New => {}
            Placing::Beside(id) => args["beside"] = json!(id),
            Placing::Replace(id) => args["replace"] = json!(id),
        }
        if let Some(suffix) = suffix {
            args["suffix"] = json!(suffix);
        }
        call_as("gallery.import", &args)
    }
}

/// The artwork's layers.
pub mod layers {
    use super::*;

    /// A layer, by the id the app gives it (never 0).
    pub type LayerId = u64;

    #[derive(Clone, Debug, serde::Deserialize)]
    pub struct Layer {
        pub id: LayerId,
        pub name: String,
        /// `paint`, `text`, `plugin`, `group` or `mask`.
        pub kind: String,
        pub visible: bool,
        pub opacity: f32,
        pub blend: u32,
        pub alpha_lock: bool,
        pub clipped: bool,
        pub locked: bool,
        pub current: bool,
        pub parent: Option<LayerId>,
        pub depth: u32,
        #[serde(default)]
        pub reference: bool,
    }

    /// Every layer, top first.
    pub fn list() -> Result<Vec<Layer>> {
        call_as("layers.list", &Value::Null)
    }

    /// The current layer, if there is one.
    pub fn current() -> Result<Option<Layer>> {
        Ok(list()?.into_iter().find(|l| l.current))
    }

    /// A new pixel layer above the current one.
    pub fn add(name: Option<&str>) -> Result<LayerId> {
        let reply = call("layers.add", &json!({ "name": name }))?;
        reply.get("id").and_then(Value::as_u64).ok_or_else(|| Error::local("bad_reply", "no id"))
    }

    pub fn delete(id: LayerId) -> Result<()> {
        call("layers.delete", &json!({ "id": id })).map(|_| ())
    }

    pub fn duplicate(id: LayerId) -> Result<LayerId> {
        let reply = call("layers.duplicate", &json!({ "id": id }))?;
        reply.get("id").and_then(Value::as_u64).ok_or_else(|| Error::local("bad_reply", "no id"))
    }

    /// Moves it to place `to` in the stack, 0 the bottom.
    pub fn move_to(id: LayerId, to: u32) -> Result<()> {
        call("layers.move", &json!({ "id": id, "to": to })).map(|_| ())
    }

    /// Makes it current.
    pub fn select(id: LayerId) -> Result<()> {
        call("layers.select", &json!({ "id": id })).map(|_| ())
    }

    /// What to change of a layer: only what is set.
    #[derive(Clone, Debug, Default, serde::Serialize)]
    pub struct Change {
        #[serde(skip_serializing_if = "Option::is_none")]
        pub name: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub opacity: Option<f32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub visible: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub blend: Option<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub alpha_lock: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub clipped: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub locked: Option<bool>,
    }

    pub fn set(id: LayerId, change: &Change) -> Result<()> {
        let mut args = serde_json::to_value(change).unwrap_or_else(|_| json!({}));
        if let Some(map) = args.as_object_mut() {
            map.insert("id".into(), json!(id));
        }
        call("layers.set", &args).map(|_| ())
    }
}

/// A layer's pixels: premultiplied RGBA8, rows from the top, in canvas pixels.
pub mod pixels {
    use super::*;
    use crate::layers::LayerId;

    /// `w` × `h` pixels of `layer` from (`x`, `y`): the rectangle must be on the canvas.
    pub fn read(layer: LayerId, x: i32, y: i32, w: u32, h: u32) -> Result<Vec<u8>> {
        #[cfg_attr(not(target_arch = "wasm32"), allow(unused_mut))]
        let mut pixels = vec![0_u8; w as usize * h as usize * 4];
        #[cfg(target_arch = "wasm32")]
        // SAFETY: the app writes `w` × `h` × 4 bytes, the buffer's size.
        let ok = unsafe { sys::read_pixels(layer as i64, x, y, w as i32, h as i32, pixels.as_mut_ptr()) == 1 };
        #[cfg(not(target_arch = "wasm32"))]
        let ok = {
            let _ = (layer, x, y);
            false
        };
        if ok { Ok(pixels) } else { Err(Error::local("refused", "those pixels can't be read")) }
    }

    /// Writes `pixels` (`w` × `h`) over `layer` from (`x`, `y`). A locked layer, or one that isn't a
    /// pixel layer, refuses.
    pub fn write(layer: LayerId, x: i32, y: i32, w: u32, h: u32, pixels: &[u8]) -> Result<()> {
        if pixels.len() != w as usize * h as usize * 4 {
            return Err(Error::local("bad_arguments", "the pixels aren't the rectangle's size"));
        }
        #[cfg(target_arch = "wasm32")]
        // SAFETY: the app reads `w` × `h` × 4 bytes, the slice's length.
        let ok = unsafe { sys::write_pixels(layer as i64, x, y, w as i32, h as i32, pixels.as_ptr()) == 1 };
        #[cfg(not(target_arch = "wasm32"))]
        let ok = {
            let _ = (layer, x, y);
            false
        };
        if ok { Ok(()) } else { Err(Error::local("refused", "those pixels can't be written")) }
    }
}

/// The selection.
pub mod selection {
    use super::*;

    #[derive(Clone, Debug, serde::Deserialize)]
    pub struct Selection {
        pub active: bool,
        /// x, y, width, height.
        pub bounds: Option<[u32; 4]>,
    }

    pub fn get() -> Result<Selection> {
        call_as("selection.get", &Value::Null)
    }

    /// Selects a rectangle (or the ellipse in it), in canvas pixels, in place of what was.
    pub fn set_rect(x: f32, y: f32, w: f32, h: f32, ellipse: bool) -> Result<()> {
        call("selection.set_rect", &json!({ "x": x, "y": y, "w": w, "h": h, "ellipse": ellipse })).map(|_| ())
    }

    pub fn clear() -> Result<()> {
        call("selection.clear", &Value::Null).map(|_| ())
    }

    pub fn invert() -> Result<()> {
        call("selection.invert", &Value::Null).map(|_| ())
    }

    /// A rectangle of the selection, a byte a pixel (0 out, 255 in).
    pub fn read_mask(x: i32, y: i32, w: u32, h: u32) -> Result<Vec<u8>> {
        #[cfg_attr(not(target_arch = "wasm32"), allow(unused_mut))]
        let mut mask = vec![0_u8; w as usize * h as usize];
        #[cfg(target_arch = "wasm32")]
        // SAFETY: the app writes `w` × `h` bytes, the buffer's size.
        let ok = unsafe { sys::read_mask(x, y, w as i32, h as i32, mask.as_mut_ptr()) == 1 };
        #[cfg(not(target_arch = "wasm32"))]
        let ok = {
            let _ = (x, y);
            false
        };
        if ok { Ok(mask) } else { Err(Error::local("refused", "the selection can't be read there")) }
    }

    /// Sets a rectangle of the selection.
    pub fn write_mask(x: i32, y: i32, w: u32, h: u32, mask: &[u8]) -> Result<()> {
        if mask.len() != w as usize * h as usize {
            return Err(Error::local("bad_arguments", "the mask isn't the rectangle's size"));
        }
        #[cfg(target_arch = "wasm32")]
        // SAFETY: the app reads `w` × `h` bytes, the slice's length.
        let ok = unsafe { sys::write_mask(x, y, w as i32, h as i32, mask.as_ptr()) == 1 };
        #[cfg(not(target_arch = "wasm32"))]
        let ok = {
            let _ = (x, y);
            false
        };
        if ok { Ok(()) } else { Err(Error::local("refused", "the selection can't be set there")) }
    }
}

/// The brush, the colour and the tool.
pub mod brush {
    use super::*;

    #[derive(Clone, Debug, serde::Deserialize)]
    pub struct Brush {
        pub name: String,
        pub set: u32,
        pub index: u32,
        /// The size and opacity sliders, 0 to 1.
        pub size: f32,
        pub opacity: f32,
        pub tool: String,
    }

    pub fn get() -> Result<Brush> {
        call_as("brush.get", &Value::Null)
    }

    pub fn set_size(size: f32) -> Result<()> {
        call("brush.set", &json!({ "size": size })).map(|_| ())
    }

    pub fn set_opacity(opacity: f32) -> Result<()> {
        call("brush.set", &json!({ "opacity": opacity })).map(|_| ())
    }

    /// The paint colour, `0xRRGGBB`.
    pub fn colour() -> Result<u32> {
        let reply = call("colour.get", &Value::Null)?;
        Ok(reply.get("rgb").and_then(Value::as_u64).unwrap_or(0) as u32)
    }

    pub fn set_colour(rgb: u32) -> Result<()> {
        call("colour.set", &json!({ "rgb": rgb & 0xFF_FFFF })).map(|_| ())
    }

    /// `paint`, `erase` or `smudge`.
    pub fn tool() -> Result<String> {
        let reply = call("tool.get", &Value::Null)?;
        Ok(reply.get("tool").and_then(Value::as_str).unwrap_or_default().to_owned())
    }

    pub fn set_tool(tool: &str) -> Result<()> {
        call("tool.set", &json!({ "tool": tool })).map(|_| ())
    }
}

/// What the plugin shows: menu items, panels (of rows, drawn, or a web page), notices, settings.
pub mod ui {
    use super::*;

    /// Where a menu item shows.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Place {
        /// On the plugin's card, on the Plugins page.
        Card,
        /// In the current layer's options.
        Layer,
        /// A row in the Layers panel.
        Layers,
        /// The Actions panel's Canvas tab.
        Canvas,
        /// The Adjustments menu.
        Adjustments,
        /// Animation Assist's frame options.
        Frame,
        /// A choice for a pen's buttons, in Prefs › Pen buttons.
        Pen,
    }

    impl Place {
        fn name(self) -> &'static str {
            match self {
                Place::Card => "card",
                Place::Layer => "layer",
                Place::Layers => "layers",
                Place::Canvas => "canvas",
                Place::Adjustments => "adjustments",
                Place::Frame => "frame",
                Place::Pen => "pen",
            }
        }
    }

    /// A row at `place` that runs `command` (one of this plugin's names, or an app command).
    pub fn menu_item(id: &str, label: &str, command: &str, place: Place) -> Result<()> {
        let args = json!({ "id": id, "label": label, "command": command, "place": place.name() });
        call("ui.menu_item", &args).map(|_| ())
    }

    pub fn remove_menu_item(id: &str) -> Result<()> {
        call("ui.remove_menu_item", &json!({ "id": id })).map(|_| ())
    }

    /// A short notice, as the app's own.
    pub fn notice(text: &str) -> Result<()> {
        call("ui.notice", &json!({ "text": text })).map(|_| ())
    }

    /// A panel, drawn as the app's own panels are. Touches come back as
    /// [`crate::Plugin::panel`], by the row's key.
    #[derive(Clone, Debug)]
    pub struct Panel {
        id: String,
        title: String,
        rows: Vec<Value>,
        ring: bool,
    }

    impl Panel {
        pub fn new(id: &str, title: &str) -> Panel {
            Panel { id: id.to_owned(), title: title.to_owned(), rows: Vec::new(), ring: false }
        }

        fn row(mut self, row: Value) -> Panel {
            self.rows.push(row);
            self
        }

        pub fn text(self, text: &str) -> Panel {
            self.row(json!({ "type": "text", "text": text }))
        }

        #[allow(clippy::too_many_arguments)]
        pub fn slider(self, key: &str, label: &str, least: f32, most: f32, step: f32, value: f32, unit: &str) -> Panel {
            self.row(json!({ "type": "slider", "key": key, "label": label, "least": least, "most": most,
                "step": step, "value": value, "unit": unit }))
        }

        pub fn switch(self, key: &str, label: &str, on: bool) -> Panel {
            self.row(json!({ "type": "switch", "key": key, "label": label, "on": on }))
        }

        pub fn choice(self, key: &str, label: &str, options: &[&str], chosen: u32) -> Panel {
            self.row(json!({ "type": "choice", "key": key, "label": label, "options": options, "chosen": chosen }))
        }

        pub fn button(self, key: &str, label: &str) -> Panel {
            self.row(json!({ "type": "button", "key": key, "label": label }))
        }

        /// Colours to tap (`0xRRGGBB` each), the one at `chosen` ringed.
        pub fn colours(self, key: &str, label: &str, colours: &[u32], chosen: Option<u32>) -> Panel {
            self.row(json!({ "type": "colours", "key": key, "label": label, "colours": colours, "chosen": chosen }))
        }

        /// Shown as a ring round where its menu item came from (a pen's button): rows of colours alone.
        pub fn ring(mut self) -> Panel {
            self.ring = true;
            self
        }

        pub fn show(&self) -> Result<()> {
            let args = json!({ "id": self.id, "title": self.title, "rows": self.rows, "ring": self.ring });
            call("ui.show_panel", &args).map(|_| ())
        }
    }

    /// Closes its panel: of rows, drawn or a web page.
    pub fn close_panel() -> Result<()> {
        call("ui.close_panel", &Value::Null).map(|_| ())
    }

    /// A panel the plugin draws itself (a graph, a curve to drag, a preview), in place of a panel
    /// of rows, under a bar with its title and Done. Its size is in points, 40 to 2000 each way.
    ///
    /// The app asks for its picture as it shows, when its size changes and after [`redraw`]: the
    /// plugin is called on [`crate::Plugin::draw`] and answers with a [`Picture`]. Touches on it
    /// come to [`crate::Plugin::pointer`], in its points.
    #[derive(Clone, Debug)]
    pub struct DrawnPanel {
        id: String,
        title: Option<String>,
        size: [f32; 2],
    }

    impl DrawnPanel {
        /// `id`: lowercase letters, digits, `-` and `_`, at most 64.
        pub fn new(id: &str, width: f32, height: f32) -> DrawnPanel {
            DrawnPanel { id: id.to_owned(), title: None, size: [width, height] }
        }

        /// The words on its bar (at most 60 characters).
        pub fn title(mut self, title: &str) -> DrawnPanel {
            self.title = Some(title.to_owned());
            self
        }

        pub fn show(&self) -> Result<()> {
            call("ui.draw_panel", &json!({ "id": self.id, "title": self.title, "size": self.size })).map(|_| ())
        }
    }

    /// Asks for a new picture of drawn panel `panel` (what it shows changed): a
    /// [`crate::Plugin::draw`] follows.
    pub fn redraw(panel: &str) -> Result<()> {
        call("ui.redraw", &json!({ "panel": panel })).map(|_| ())
    }

    /// Answers a `draw` message for drawn panel `panel` with its picture (once per message).
    /// [`crate::Plugin::draw`]'s default handling calls it with the picture returned; this is for a
    /// plugin handling [`crate::Message::Draw`] itself.
    pub fn draw(panel: &str, picture: &Picture) -> Result<()> {
        call("ui.draw", &json!({ "panel": panel, "ops": picture.ops })).map(|_| ())
    }

    /// A colour to draw with, as `0xRRGGBBAA`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Colour(u32);

    impl Colour {
        /// `0xRRGGBB`, opaque.
        pub const fn rgb(rgb: u32) -> Colour {
            Colour(((rgb & 0x00ff_ffff) << 8) | 0xff)
        }

        /// `0xRRGGBBAA`.
        pub const fn rgba(rgba: u32) -> Colour {
            Colour(rgba)
        }

        /// The same colour, `alpha` (0 to 1) opaque.
        pub fn with_alpha(self, alpha: f32) -> Colour {
            let alpha = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
            Colour((self.0 & 0xffff_ff00) | alpha)
        }

        /// As the app reads it: `#rrggbb`, or `#rrggbbaa` when it isn't opaque.
        pub fn hex(self) -> String {
            if self.0 & 0xff == 0xff { format!("#{:06x}", self.0 >> 8) } else { format!("#{:08x}", self.0) }
        }
    }

    /// How a shape is painted: filled, outlined, or both.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Paint {
        fill: Option<Colour>,
        stroke: Option<Colour>,
        width: f32,
    }

    impl Paint {
        pub fn fill(colour: Colour) -> Paint {
            Paint { fill: Some(colour), stroke: None, width: 1.0 }
        }

        /// An outline `width` points wide (more than 0, at most 100).
        pub fn stroke(colour: Colour, width: f32) -> Paint {
            Paint { fill: None, stroke: Some(colour), width }
        }

        /// The fill outlined too.
        pub fn and_stroke(mut self, colour: Colour, width: f32) -> Paint {
            self.stroke = Some(colour);
            self.width = width;
            self
        }

        fn add_to(self, op: &mut Value) {
            if let Some(fill) = self.fill {
                op["fill"] = json!(fill.hex());
            }
            if let Some(stroke) = self.stroke {
                op["stroke"] = json!(stroke.hex());
                op["width"] = json!(self.width);
            }
        }
    }

    /// Where text sits about its point.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Align {
        Start,
        Middle,
        End,
    }

    /// A drawn panel's picture: what it draws, in order, in the panel's points from its top left.
    /// At most 4096 ops, 65536 points in all its paths and 16384 characters of text.
    #[derive(Clone, Debug, Default)]
    pub struct Picture {
        ops: Vec<Value>,
    }

    impl Picture {
        pub fn new() -> Picture {
            Picture::default()
        }

        fn op(mut self, op: Value) -> Picture {
            self.ops.push(op);
            self
        }

        fn painted(self, mut op: Value, paint: Paint) -> Picture {
            paint.add_to(&mut op);
            self.op(op)
        }

        /// A rectangle, `[x, y, width, height]`.
        pub fn rect(self, rect: [f32; 4], paint: Paint) -> Picture {
            self.painted(json!({ "op": "rect", "rect": rect }), paint)
        }

        /// A rectangle with its corners rounded by `radius`.
        pub fn round_rect(self, rect: [f32; 4], radius: f32, paint: Paint) -> Picture {
            self.painted(json!({ "op": "round_rect", "rect": rect, "radius": radius }), paint)
        }

        pub fn line(self, from: [f32; 2], to: [f32; 2], colour: Colour, width: f32) -> Picture {
            self.op(json!({ "op": "line", "from": from, "to": to, "stroke": colour.hex(), "width": width }))
        }

        /// Straight lines through `points` (at least two), closed back to the first if `closed`.
        pub fn path(self, points: &[[f32; 2]], closed: bool, paint: Paint) -> Picture {
            self.painted(json!({ "op": "path", "points": points, "closed": closed }), paint)
        }

        /// `text` on its baseline at `at`, `size` points high (1 to 200).
        pub fn text(self, at: [f32; 2], text: &str, size: f32, colour: Colour, align: Align) -> Picture {
            let align = match align {
                Align::Start => "start",
                Align::Middle => "middle",
                Align::End => "end",
            };
            self.op(json!({ "op": "text", "at": at, "text": text, "size": size, "fill": colour.hex(), "align": align }))
        }

        /// One of its package's `assets/` (a path as [`crate::files::asset`] takes it), drawn into
        /// `rect`.
        pub fn image(self, asset: &str, rect: [f32; 4]) -> Picture {
            self.op(json!({ "op": "image", "asset": asset, "rect": rect }))
        }

        /// What follows is drawn only inside `rect`, until [`Picture::unclip`] or the next clip.
        pub fn clip(self, rect: [f32; 4]) -> Picture {
            self.op(json!({ "op": "clip", "rect": rect }))
        }

        pub fn unclip(self) -> Picture {
            self.op(json!({ "op": "unclip" }))
        }

        /// How many ops it has.
        pub fn len(&self) -> usize {
            self.ops.len()
        }

        pub fn is_empty(&self) -> bool {
            self.ops.is_empty()
        }
    }

    /// What a touch on a drawn panel does.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Pointer {
        Down,
        Move,
        Up,
        /// The touch went to something else (a gesture took it, the panel closed).
        Cancel,
    }

    /// A touch on a drawn panel, in its points, with the pen's pressure (0 to 1) if it has one.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Touch {
        pub pointer: Pointer,
        pub x: f32,
        pub y: f32,
        pub pressure: Option<f32>,
    }

    /// A panel of the plugin's own web page (`html`: a page in its package's `assets/`, ending
    /// `.html` or `.htm`), shown in the platform's web view in place of any other panel it showed,
    /// under a bar with its title and Done. Its size is in points, 40 to 2000 each way.
    ///
    /// The page and all it loads come from its `assets/` only. The page's `craft.post(data)` comes to
    /// [`crate::Plugin::web`]; [`web_post`] hands the page data as a `message` event. Shown again
    /// with the same id, the page keeps what it was posted. `not_found` if its assets hold no such
    /// page.
    #[derive(Clone, Debug)]
    pub struct WebPanel {
        id: String,
        title: Option<String>,
        html: String,
        size: [f32; 2],
    }

    impl WebPanel {
        /// `id`: lowercase letters, digits, `-` and `_`, at most 64.
        pub fn new(id: &str, html: &str, width: f32, height: f32) -> WebPanel {
            WebPanel { id: id.to_owned(), title: None, html: html.to_owned(), size: [width, height] }
        }

        /// The words on its bar (at most 60 characters).
        pub fn title(mut self, title: &str) -> WebPanel {
            self.title = Some(title.to_owned());
            self
        }

        pub fn show(&self) -> Result<()> {
            let args = json!({ "id": self.id, "title": self.title, "html": self.html, "size": self.size });
            call("ui.web_panel", &args).map(|_| ())
        }
    }

    /// Hands `data` (as JSON, at most 256 KB) to web panel `panel`'s page, as a `message` event whose
    /// `data` it is. Posts before the page has loaded wait for it (at most 64, the oldest going
    /// first).
    pub fn web_post<T: serde::Serialize + ?Sized>(panel: &str, data: &T) -> Result<()> {
        let data = serde_json::to_value(data).map_err(|e| Error::local("bad_arguments", e.to_string()))?;
        call("ui.web_post", &json!({ "panel": panel, "data": data })).map(|_| ())
    }

    /// One of the plugin's settings, shown on its card and kept by the app.
    #[derive(Clone, Debug)]
    pub struct Setting(Value);

    impl Setting {
        pub fn switch(key: &str, label: &str, value: bool) -> Setting {
            Setting(json!({ "type": "switch", "key": key, "label": label, "value": value }))
        }

        pub fn slider(key: &str, label: &str, least: f32, most: f32, step: f32, value: f32, unit: &str) -> Setting {
            Setting(json!({ "type": "slider", "key": key, "label": label, "least": least, "most": most,
                "step": step, "value": value, "unit": unit }))
        }

        /// A colour picked on the app's colour wheel, standing for three sliders of the same rows, which
        /// keep its values: `hue` (0 to 360), `saturation` and `brightness` (within 0 to 1).
        pub fn colour(key: &str, label: &str, hue: &str, saturation: &str, brightness: &str) -> Setting {
            Setting(json!({ "type": "colour", "key": key, "label": label, "hue": hue,
                "saturation": saturation, "brightness": brightness }))
        }

        /// A slider shown as its value times `times` (a share as a percentage: 100).
        pub fn shown_times(mut self, times: f32) -> Setting {
            self.0["shown_times"] = json!(times);
            self
        }

        /// A slider with a word shown in place of its least value ("None").
        pub fn least_label(mut self, words: &str) -> Setting {
            self.0["least_label"] = json!(words);
            self
        }
    }

    /// The plugin's settings. Their values are kept by the app; changes come as
    /// [`crate::Plugin::setting`].
    pub fn settings(rows: &[Setting]) -> Result<()> {
        let rows: Vec<&Value> = rows.iter().map(|s| &s.0).collect();
        call("ui.settings", &json!({ "rows": rows })).map(|_| ())
    }

    /// Each setting's value now, by key.
    pub fn setting_values() -> Result<serde_json::Map<String, Value>> {
        call_as("settings.get", &Value::Null)
    }
}

/// What the plugin is told as it happens.
pub mod events {
    use super::*;

    /// The events there are to subscribe to.
    pub const STROKE_END: &str = "stroke.end";
    pub const LAYER_ADD: &str = "layer.add";
    pub const LAYER_CHANGE: &str = "layer.change";
    pub const DOCUMENT_OPEN: &str = "document.open";
    pub const DOCUMENT_SAVE: &str = "document.save";
    pub const COLOUR_CHANGE: &str = "colour.change";
    pub const TOOL_CHANGE: &str = "tool.change";
    pub const FRAME_CHANGE: &str = "frame.change";
    /// `kind`, `name`, `file_name`, `extension`, and `file`: a copy of what was exported in the
    /// plugin's own folder, for it to take and delete.
    pub const EXPORT_DONE: &str = "export.done";
    pub const GALLERY_OPEN: &str = "gallery.open";
    /// `document`: the document open was left, saved.
    pub const DOCUMENT_CLOSE: &str = "document.close";

    pub fn subscribe(events: &[&str]) -> Result<()> {
        call("events.subscribe", &json!({ "events": events })).map(|_| ())
    }

    pub fn unsubscribe(events: &[&str]) -> Result<()> {
        call("events.unsubscribe", &json!({ "events": events })).map(|_| ())
    }
}

/// What the plugin keeps between starts: any JSON value by key, 1 MiB in all.
/// Background jobs: long work on a worker of its own, so neither the interface nor this plugin's
/// own messages wait for it. A job runs [`crate::Plugin::job`] on a fresh copy of the plugin (no
/// [`crate::Plugin::start`]), reaches nothing of the app's (hand it what it needs as its input),
/// and ends with a [`crate::Message::Job`] here. Two of a plugin's run at once, the rest wait;
/// each has two minutes, and the person can cancel it on the plugin's card.
pub mod jobs {
    use super::*;

    /// Starts job `name` (lowercase letters, digits, `-` and `_`) with `input`: its number.
    pub fn start(name: &str, input: &Value) -> Result<u64> {
        let reply = call("jobs.start", &json!({ "name": name, "input": input }))?;
        reply.get("job").and_then(Value::as_u64).ok_or_else(|| Error::local("bad_reply", "no job number"))
    }

    /// Cancels one: whether there was such a job.
    pub fn cancel(job: u64) -> Result<bool> {
        let reply = call("jobs.cancel", &json!({ "job": job }))?;
        Ok(reply.get("cancelled").and_then(Value::as_bool).unwrap_or(false))
    }

    #[derive(Clone, Debug, serde::Deserialize)]
    pub struct Job {
        pub job: u64,
        pub name: String,
        /// Running, or waiting its turn.
        pub running: bool,
        /// How far it said it is, 0 to 1.
        pub done: f32,
        pub cancelling: bool,
    }

    /// This plugin's jobs, in the order they were started.
    pub fn list() -> Result<Vec<Job>> {
        call_as("jobs.list", &Value::Null)
    }

    /// Inside a job: how far it is, 0 to 1 (told to the plugin at most ten times a second).
    pub fn progress(done: f32) {
        let _ = call("jobs.progress", &json!({ "done": done }));
    }

    /// Inside a job: whether it was cancelled. It is stopped anyway; a long loop may look, to end
    /// tidily sooner.
    pub fn cancelled() -> bool {
        call("jobs.cancelled", &Value::Null)
            .ok()
            .and_then(|v| v.get("cancelled").and_then(Value::as_bool))
            .unwrap_or(false)
    }
}

/// GPU compute: WGSL run on the app's GPU over buffers of words and the artwork's layers.
///
/// The code is a function `fn work(i: u32)`, run once for each item, given `load(buffer, at) ->
/// u32`, `store(buffer, at, word)` (buffers by their place in the list), `items()`,
/// `canvas_size() -> vec2<u32>` and the values as `v.<key>`. It declares functions, constants and
/// types, nothing else; its loops pay from a budget each item has, so no run can hang the GPU.
/// A layer's buffer holds its pixels, a word each (RGBA from the lowest byte), rows from the top.
pub mod gpu {
    use super::*;

    /// A run, built up and then [`Compute::run`].
    #[derive(Clone, Debug, Default)]
    pub struct Compute {
        code: String,
        items: u32,
        buffers: Vec<Value>,
        outputs: Vec<Value>,
        values: serde_json::Map<String, Value>,
    }

    /// What a run gave back.
    #[derive(Clone, Debug, Default)]
    pub struct Computed {
        /// Each buffer read back, by its name.
        pub outputs: std::collections::BTreeMap<String, Vec<u8>>,
        /// The layers written, one step undo takes back with the rest of the message's changes.
        pub written: Vec<u64>,
    }

    impl Compute {
        /// `code` run for `items` items (at most 2^26).
        pub fn new(code: &str, items: u32) -> Compute {
            Compute { code: code.to_owned(), items, ..Compute::default() }
        }

        /// A buffer of these bytes (whole words).
        pub fn data(mut self, name: &str, bytes: &[u8]) -> Compute {
            self.buffers.push(json!({ "name": name, "data": base64::encode(bytes) }));
            self
        }

        /// A buffer of a layer's pixels.
        pub fn layer(mut self, name: &str, layer: u64) -> Compute {
            self.buffers.push(json!({ "name": name, "layer": layer }));
            self
        }

        /// A buffer of `size` bytes of zeros.
        pub fn zeros(mut self, name: &str, size: usize) -> Compute {
            self.buffers.push(json!({ "name": name, "size": size }));
            self
        }

        /// Buffer `name` read back after the run.
        pub fn read(mut self, name: &str) -> Compute {
            self.outputs.push(json!({ "buffer": name }));
            self
        }

        /// Buffer `name` (a layer's size) written to `layer` after the run.
        pub fn write_layer(mut self, name: &str, layer: u64) -> Compute {
            self.outputs.push(json!({ "buffer": name, "layer": layer }));
            self
        }

        /// A value the code reads as `v.<key>`.
        pub fn value(mut self, key: &str, value: f32) -> Compute {
            self.values.insert(key.to_owned(), json!(value));
            self
        }

        /// Runs it. The plugin's message waits for the GPU (it is the plugin's own thread, never
        /// the interface's).
        pub fn run(&self) -> Result<Computed> {
            let reply = call(
                "gpu.compute",
                &json!({ "code": self.code, "items": self.items, "buffers": self.buffers,
                    "outputs": self.outputs, "values": self.values }),
            )?;
            let mut computed = Computed::default();
            if let Some(read) = reply.get("outputs").and_then(Value::as_object) {
                for (name, text) in read {
                    let bytes = text.as_str().and_then(base64::decode);
                    let bytes = bytes.ok_or_else(|| Error::local("bad_reply", "an output wasn't base64"))?;
                    computed.outputs.insert(name.clone(), bytes);
                }
            }
            if let Some(written) = reply.get("written").and_then(Value::as_array) {
                computed.written = written.iter().filter_map(Value::as_u64).collect();
            }
            Ok(computed)
        }
    }
}

pub mod storage {
    use super::*;

    pub fn get(key: &str) -> Result<Option<Value>> {
        let reply = call("storage.get", &json!({ "key": key }))?;
        Ok(reply.get("value").filter(|v| !v.is_null()).cloned())
    }

    pub fn set(key: &str, value: Value) -> Result<()> {
        call("storage.set", &json!({ "key": key, "value": value })).map(|_| ())
    }

    pub fn delete(key: &str) -> Result<()> {
        call("storage.delete", &json!({ "key": key })).map(|_| ())
    }

    pub fn keys() -> Result<Vec<String>> {
        call_as("storage.keys", &Value::Null)
    }
}

/// The plugin's own folder, files it ships with, and files the person picks.
pub mod files {
    use super::*;

    fn data(reply: &Value) -> Result<Vec<u8>> {
        let text = reply.get("data").and_then(Value::as_str).unwrap_or_default();
        crate::base64::decode(text).ok_or_else(|| Error::local("bad_reply", "the data isn't base64"))
    }

    /// A file of its own folder, by a path inside it (`notes/today.txt`).
    pub fn read(path: &str) -> Result<Vec<u8>> {
        data(&call("files.read", &json!({ "path": path }))?)
    }

    pub fn write(path: &str, bytes: &[u8]) -> Result<()> {
        call("files.write", &json!({ "path": path, "data": crate::base64::encode(bytes) })).map(|_| ())
    }

    pub fn delete(path: &str) -> Result<()> {
        call("files.delete", &json!({ "path": path })).map(|_| ())
    }

    #[derive(Clone, Debug, serde::Deserialize)]
    pub struct Entry {
        pub name: String,
        pub folder: bool,
        pub size: u64,
    }

    pub fn list(path: Option<&str>) -> Result<Vec<Entry>> {
        call_as("files.list", &json!({ "path": path }))
    }

    /// A file from the package's `assets/` folder.
    pub fn asset(path: &str) -> Result<Vec<u8>> {
        data(&call("assets.read", &json!({ "path": path }))?)
    }

    /// Asks the person to pick a file (of `accept` MIME types; none: any). It comes back as
    /// [`crate::Message::Picked`] with this request's number.
    pub fn pick(accept: &[&str]) -> Result<u64> {
        let reply = call("files.pick", &json!({ "accept": accept }))?;
        Ok(reply.get("request").and_then(Value::as_u64).unwrap_or(0))
    }

    /// Where a file is: in its own folder, or in one granted to it (a `folder` control on its
    /// card, by its key) by the name of one file there.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Place {
        Own(String),
        Folder(String, String),
    }

    impl Place {
        pub fn to_json(&self) -> Value {
            match self {
                Place::Own(path) => json!({ "path": path }),
                Place::Folder(folder, path) => json!({ "folder": folder, "path": path }),
            }
        }
    }

    /// A folder granted to it: its handle, and what its card calls it.
    #[derive(Clone, Debug, serde::Deserialize)]
    pub struct Granted {
        pub folder: String,
        #[serde(default)]
        pub label: String,
    }

    /// Asks the person to pick a folder for it. Picked, it is granted to it, and comes back as
    /// [`crate::Message::FolderPicked`] with this request's number and the folder's handle.
    pub fn pick_folder() -> Result<u64> {
        let reply = call("files.pick_folder", &Value::Null)?;
        Ok(reply.get("request").and_then(Value::as_u64).unwrap_or(0))
    }

    /// The folders granted to it.
    pub fn folders() -> Result<Vec<Granted>> {
        call_as("files.folders", &Value::Null)
    }

    /// A file in a granted folder: its name, size, and when it last changed (milliseconds since
    /// 1970).
    #[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
    pub struct FolderFile {
        pub name: String,
        pub size: u64,
        #[serde(default)]
        pub modified: i64,
    }

    /// The files in granted folder `folder` (its folders and hidden files left out).
    pub fn folder_list(folder: &str) -> Result<Vec<FolderFile>> {
        call_as("files.list", &json!({ "folder": folder }))
    }

    /// Granted folder `folder`'s file `from` named `to`, never over a file there.
    pub fn folder_rename(folder: &str, from: &str, to: &str) -> Result<FolderFile> {
        call_as("files.rename", &json!({ "folder": folder, "path": from, "to": to }))
    }

    /// A file copied whole from `from` to `to`, never through the plugin's memory: what it is
    /// there now.
    pub fn copy(from: &Place, to: &Place) -> Result<FolderFile> {
        call_as("files.copy", &json!({ "from": from.to_json(), "to": to.to_json() }))
    }

    /// What it keeps of granted folder `folder` (null if nothing): gone when another folder takes
    /// its place.
    pub fn note(folder: &str) -> Result<Value> {
        let reply = call("files.note", &json!({ "folder": folder }))?;
        Ok(reply.get("note").cloned().unwrap_or(Value::Null))
    }

    pub fn set_note(folder: &str, note: &Value) -> Result<()> {
        call("files.set_note", &json!({ "folder": folder, "note": note })).map(|_| ())
    }
}

/// Timers: a [`crate::Plugin::timer`] once, or every so often.
pub mod timers {
    use super::*;

    pub fn after(ms: u32) -> Result<u64> {
        let reply = call("timers.after", &json!({ "ms": ms }))?;
        Ok(reply.get("timer").and_then(Value::as_u64).unwrap_or(0))
    }

    pub fn every(ms: u32) -> Result<u64> {
        let reply = call("timers.every", &json!({ "ms": ms }))?;
        Ok(reply.get("timer").and_then(Value::as_u64).unwrap_or(0))
    }

    pub fn cancel(timer: u64) -> Result<bool> {
        let reply = call("timers.cancel", &json!({ "timer": timer }))?;
        Ok(reply.get("cancelled").and_then(Value::as_bool).unwrap_or(false))
    }
}

/// The network.
pub mod http {
    use super::*;

    /// Makes a request: its number at once, its answer later as [`crate::Message::Http`].
    pub fn request(method: &str, url: &str, headers: &[(&str, &str)], body: Option<&[u8]>) -> Result<u64> {
        let headers: serde_json::Map<String, Value> =
            headers.iter().map(|(k, v)| ((*k).to_owned(), Value::String((*v).to_owned()))).collect();
        let body = body.map(crate::base64::encode);
        let reply = call("http.request", &json!({ "method": method, "url": url, "headers": headers, "body": body }))?;
        Ok(reply.get("request").and_then(Value::as_u64).unwrap_or(0))
    }

    pub fn get(url: &str) -> Result<u64> {
        request("GET", url, &[], None)
    }
}

/// Base64, as files and bodies cross as.
pub mod base64 {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    pub fn encode(bytes: &[u8]) -> String {
        let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
        for chunk in bytes.chunks(3) {
            let get = |i: usize| u32::from(chunk.get(i).copied().unwrap_or(0));
            let n = (get(0) << 16) | (get(1) << 8) | get(2);
            for i in 0..4 {
                let digit = ALPHABET.get(((n >> (18 - 6 * i)) & 63) as usize).copied().unwrap_or(b'A');
                out.push(if i <= chunk.len() { char::from(digit) } else { '=' });
            }
        }
        out
    }

    pub fn decode(text: &str) -> Option<Vec<u8>> {
        let digits: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace() && *b != b'=').collect();
        let mut out = Vec::with_capacity(digits.len() * 3 / 4);
        let (mut acc, mut bits) = (0_u32, 0_u32);
        for d in digits {
            acc = (acc << 6) | ALPHABET.iter().position(|&a| a == d)? as u32;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((acc >> bits) as u8);
                acc &= (1 << bits) - 1;
            }
        }
        Some(out)
    }
}

/// A file the person picked: its name, and where it was put in the plugin's folder.
#[derive(Clone, Debug, serde::Deserialize)]
pub struct Picked {
    pub name: String,
    pub path: String,
}

/// What the app sends a plugin.
#[derive(Clone, Debug)]
pub enum Message {
    /// One of its commands was run (a menu item tapped, a key, another plugin).
    Command {
        command: String,
        args: Value,
    },
    /// An event it subscribed to: its name and fields.
    Event {
        event: String,
        fields: Value,
    },
    /// A row of its panel touched: the row's place and key, and the value (a slider's, a switch's
    /// 1 or 0, a choice's place, 1 for a button).
    Panel {
        panel: String,
        row: u32,
        key: Option<String>,
        value: f64,
    },
    /// Its panel (of rows, drawn or a web page) was closed by the person.
    PanelClosed {
        panel: String,
    },
    /// Its drawn panel's picture is asked for, at its size now in points: answer with [`ui::draw`].
    Draw {
        panel: String,
        width: f32,
        height: f32,
    },
    /// A touch on its drawn panel.
    Pointer {
        panel: String,
        touch: ui::Touch,
    },
    /// Its web panel's page posted `data` (`craft.post(data)`; text that isn't JSON comes as that
    /// text).
    Web {
        panel: String,
        data: Value,
    },
    /// One of its settings was changed on its card.
    Setting {
        key: String,
        value: Value,
    },
    Timer {
        timer: u64,
    },
    /// The answer to a request: status 0 and `error` if it couldn't be made.
    Http {
        request: u64,
        status: u16,
        headers: Value,
        body: Vec<u8>,
        error: Option<String>,
    },
    /// The files picked for a request (none: cancelled).
    Picked {
        request: u64,
        files: Vec<Picked>,
    },
    /// The folder picked for a request ([`files::pick_folder`]), granted to it, by its handle, and
    /// what it is called (none: cancelled).
    FolderPicked {
        request: u64,
        folder: Option<String>,
        label: String,
    },
    /// A message this crate doesn't know yet, from a newer app.
    /// A job of this plugin's ended: its result, or why not (`cancelled`, `too_slow`, `crashed`,
    /// `memory`, or the job's own error).
    Job {
        job: u64,
        name: String,
        result: Result<Value>,
    },
    /// A job of this plugin's said how far it is, 0 to 1.
    JobProgress {
        job: u64,
        name: String,
        done: f32,
    },
    /// One of the app's commands this plugin wraps is starting.
    Before {
        command: String,
        args: Value,
    },
    /// One of the app's commands this plugin wraps was done.
    After {
        command: String,
        args: Value,
    },
    /// One of the app's commands this plugin replaces was run: [`commands::pass`] with `call`
    /// lets the app's own go ahead.
    Instead {
        command: String,
        args: Value,
        call: u64,
    },
    Other(Value),
}

impl Message {
    /// `text` read as a message.
    pub fn parse(text: &str) -> Message {
        let value: Value = serde_json::from_str(text).unwrap_or(Value::Null);
        let s = |name: &str| value.get(name).and_then(Value::as_str).unwrap_or_default().to_owned();
        let n = |name: &str| value.get(name).and_then(Value::as_u64).unwrap_or(0);
        let f = |name: &str| value.get(name).and_then(Value::as_f64).unwrap_or(0.0) as f32;
        match value.get("type").and_then(Value::as_str) {
            Some("command") => {
                // the plugin's own name, without its id
                let full = s("command");
                let command = full.split_once(':').map_or(full.clone(), |(_, name)| name.to_owned());
                Message::Command { command, args: value.get("args").cloned().unwrap_or(Value::Null) }
            }
            Some("event") => {
                let mut fields = value.clone();
                if let Some(map) = fields.as_object_mut() {
                    map.remove("type");
                    map.remove("event");
                }
                Message::Event { event: s("event"), fields }
            }
            Some("panel") => Message::Panel {
                panel: s("panel"),
                row: n("row") as u32,
                key: value.get("key").and_then(Value::as_str).map(str::to_owned),
                value: value.get("value").and_then(Value::as_f64).unwrap_or(0.0),
            },
            Some("panel_closed") => Message::PanelClosed { panel: s("panel") },
            Some("draw") => Message::Draw { panel: s("panel"), width: f("width"), height: f("height") },
            Some("pointer") => {
                let pointer = match value.get("pointer").and_then(Value::as_str) {
                    Some("down") => ui::Pointer::Down,
                    Some("move") => ui::Pointer::Move,
                    Some("up") => ui::Pointer::Up,
                    Some("cancel") => ui::Pointer::Cancel,
                    // a touch of a newer app's
                    _ => return Message::Other(value),
                };
                let pressure = value.get("pressure").and_then(Value::as_f64).map(|p| p as f32);
                Message::Pointer { panel: s("panel"), touch: ui::Touch { pointer, x: f("x"), y: f("y"), pressure } }
            }
            Some("web") => Message::Web { panel: s("panel"), data: value.get("data").cloned().unwrap_or(Value::Null) },
            Some("setting") => {
                Message::Setting { key: s("key"), value: value.get("value").cloned().unwrap_or(Value::Null) }
            }
            Some("timer") => Message::Timer { timer: n("timer") },
            Some("http") => Message::Http {
                request: n("request"),
                status: n("status") as u16,
                headers: value.get("headers").cloned().unwrap_or(Value::Null),
                body: base64::decode(&s("body")).unwrap_or_default(),
                error: value.get("error").and_then(Value::as_str).map(str::to_owned),
            },
            Some("folder_picked") => Message::FolderPicked {
                request: n("request"),
                folder: value.get("folder").and_then(Value::as_str).map(str::to_owned),
                label: s("label"),
            },
            Some("picked") => Message::Picked {
                request: n("request"),
                files: value.get("files").cloned().and_then(|f| serde_json::from_value(f).ok()).unwrap_or_default(),
            },
            Some("job") => Message::Job {
                job: n("job"),
                name: s("name"),
                result: match value.get("error").and_then(Value::as_str) {
                    Some(code) => Err(Error { code: code.to_owned(), message: s("message") }),
                    None => Ok(value.get("result").cloned().unwrap_or(Value::Null)),
                },
            },
            Some("job_progress") => Message::JobProgress { job: n("job"), name: s("name"), done: f("done") },
            Some("before") => {
                Message::Before { command: s("command"), args: value.get("args").cloned().unwrap_or(Value::Null) }
            }
            Some("after") => {
                Message::After { command: s("command"), args: value.get("args").cloned().unwrap_or(Value::Null) }
            }
            Some("instead") => Message::Instead {
                command: s("command"),
                args: value.get("args").cloned().unwrap_or(Value::Null),
                call: n("call"),
            },
            _ => Message::Other(value),
        }
    }
}

/// A plugin. Each method has a default that does nothing, so a plugin writes only what it needs.
pub trait Plugin {
    /// Called once as the plugin is turned on: register commands, menu items and settings, and
    /// subscribe to events here. An error keeps it from starting.
    fn start(&mut self) -> Result<()> {
        Ok(())
    }

    /// Called before it is turned off.
    fn stop(&mut self) {}

    /// Each message, as it comes. The default hands each to the methods below.
    fn message(&mut self, message: Message) {
        match message {
            Message::Command { command, args } => self.command(&command, args),
            Message::Event { event, fields } => self.event(&event, fields),
            Message::Panel { panel, key, value, .. } => self.panel(&panel, key.as_deref(), value),
            Message::PanelClosed { panel } => self.panel_closed(&panel),
            Message::Draw { panel, width, height } => {
                if let Some(picture) = self.draw(&panel, width, height)
                    && let Err(e) = ui::draw(&panel, &picture)
                {
                    log(LogLevel::Error, &format!("panel {panel}'s picture: {e}"));
                }
            }
            Message::Pointer { panel, touch } => self.pointer(&panel, touch),
            Message::Web { panel, data } => self.web(&panel, data),
            Message::Setting { key, value } => self.setting(&key, value),
            Message::Timer { timer } => self.timer(timer),
            Message::Job { job, name, result } => self.job_done(job, &name, result),
            Message::JobProgress { job, name, done } => self.job_progress(job, &name, done),
            Message::Before { command, args } => self.before(&command, args),
            Message::After { command, args } => self.after(&command, args),
            Message::Instead { command, args, call } => self.instead(&command, args, call),
            other => self.other(other),
        }
    }

    /// One of its commands was run, by its name (without the plugin's id).
    fn command(&mut self, _name: &str, _args: Value) {}
    fn event(&mut self, _event: &str, _fields: Value) {}
    fn panel(&mut self, _panel: &str, _key: Option<&str>, _value: f64) {}
    fn panel_closed(&mut self, _panel: &str) {}
    /// Its drawn panel's picture, at `width` by `height` points: as it shows, when its size changes
    /// and after [`ui::redraw`]. None leaves the picture as it was.
    fn draw(&mut self, _panel: &str, _width: f32, _height: f32) -> Option<ui::Picture> {
        None
    }
    /// A touch on its drawn panel.
    fn pointer(&mut self, _panel: &str, _touch: ui::Touch) {}
    /// What its web panel's page posted.
    fn web(&mut self, _panel: &str, _data: Value) {}
    fn setting(&mut self, _key: &str, _value: Value) {}
    fn timer(&mut self, _timer: u64) {}
    /// Answers to requests, picked files, and messages from a newer app.
    /// A job's work, on a worker: a fresh copy of the plugin made with `Default` (its
    /// [`Plugin::start`] not run), `input` what [`jobs::start`] was given. What it answers comes
    /// back as [`Message::Job`].
    fn job(&mut self, _name: &str, _input: Value) -> Result<Value> {
        Err(Error::local("unsupported", "this plugin runs no jobs"))
    }
    /// A job ended ([`Message::Job`]).
    fn job_done(&mut self, _job: u64, _name: &str, _result: Result<Value>) {}
    /// A job said how far it is ([`Message::JobProgress`]).
    fn job_progress(&mut self, _job: u64, _name: &str, _done: f32) {}
    /// A command this plugin wraps is starting ([`commands::wrap`]).
    fn before(&mut self, _command: &str, _args: Value) {}
    /// A command this plugin wraps was done.
    fn after(&mut self, _command: &str, _args: Value) {}
    /// A command this plugin replaces was run ([`commands::replace`]). By default the app's own
    /// goes ahead.
    fn instead(&mut self, _command: &str, _args: Value, call: u64) {
        if let Err(e) = commands::pass(call) {
            log(LogLevel::Error, &format!("letting the app's own command go ahead: {e}"));
        }
    }
    fn other(&mut self, _message: Message) {}
}

/// What [`export!`] keeps between calls: the message buffer the app writes into.
#[doc(hidden)]
pub mod exported {
    use std::cell::RefCell;

    std::thread_local! {
        static BUFFER: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    }

    /// Where the app may write `len` bytes.
    pub fn alloc(len: i32) -> i32 {
        BUFFER.with(|b| {
            let mut b = b.borrow_mut();
            *b = vec![0_u8; usize::try_from(len).unwrap_or(0)];
            b.as_mut_ptr() as usize as i32
        })
    }

    /// The message written there, as text.
    /// A job, on a worker: `{ "job", "name", "input" }` handed to a fresh `P`'s
    /// [`crate::Plugin::job`], its answer told back. 0 once answered.
    pub fn job<P: crate::Plugin + Default>(at: i32, len: i32) -> i32 {
        let Some(text) = take(at, len) else { return 1 };
        let asked: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
        let name = asked.get("name").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned();
        let input = asked.get("input").cloned().unwrap_or_default();
        let mut plugin = P::default();
        let answer = match crate::Plugin::job(&mut plugin, &name, input) {
            Ok(result) => serde_json::json!({ "result": result }),
            Err(e) => serde_json::json!({ "error": e.code, "message": e.message }),
        };
        match crate::call("jobs.answer", &answer) {
            Ok(_) => 0,
            Err(_) => 1,
        }
    }

    pub fn take(at: i32, len: i32) -> Option<String> {
        BUFFER.with(|b| {
            let bytes = std::mem::take(&mut *b.borrow_mut());
            let ours =
                bytes.as_ptr() as usize as i32 == at && bytes.len() == usize::try_from(len).unwrap_or(usize::MAX);
            if ours { String::from_utf8(bytes).ok() } else { None }
        })
    }
}

/// Exports what the app calls, for a plugin type that is [`Plugin`] and [`Default`]:
/// `procraft_plugin::export!(MyPlugin);`. Their names carry the interface's prefix: `procraft_`, or
/// `craft_` with the `craft` feature.
#[macro_export]
macro_rules! export {
    ($plugin:ty) => {
        std::thread_local! {
            static PROCRAFT_PLUGIN: std::cell::RefCell<Option<$plugin>> = const { std::cell::RefCell::new(None) };
        }
        $crate::__exports!(PROCRAFT_PLUGIN, $plugin);
    };
}

/// [`export!`]'s functions under the neutral names.
#[cfg(feature = "craft")]
#[doc(hidden)]
#[macro_export]
macro_rules! __exports {
    ($state:ident, $plugin:ty) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn craft_alloc(len: i32) -> i32 {
            $crate::exported::alloc(len)
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn craft_start() -> i32 {
            $state.with(|p| {
                let mut plugin = <$plugin as ::core::default::Default>::default();
                let started = $crate::Plugin::start(&mut plugin);
                *p.borrow_mut() = Some(plugin);
                match started {
                    Ok(()) => 0,
                    Err(e) => {
                        $crate::log($crate::LogLevel::Error, &e.to_string());
                        1
                    }
                }
            })
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn craft_message(at: i32, len: i32) -> i32 {
            let Some(text) = $crate::exported::take(at, len) else { return 1 };
            let message = $crate::Message::parse(&text);
            $state.with(|p| {
                if let Some(plugin) = p.borrow_mut().as_mut() {
                    $crate::Plugin::message(plugin, message);
                }
            });
            0
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn craft_job(at: i32, len: i32) -> i32 {
            $crate::exported::job::<$plugin>(at, len)
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn craft_stop() {
            $state.with(|p| {
                if let Some(plugin) = p.borrow_mut().as_mut() {
                    $crate::Plugin::stop(plugin);
                }
            });
        }
    };
}

/// [`export!`]'s functions under ProCraft's names.
#[cfg(not(feature = "craft"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __exports {
    ($state:ident, $plugin:ty) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn procraft_alloc(len: i32) -> i32 {
            $crate::exported::alloc(len)
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn procraft_start() -> i32 {
            $state.with(|p| {
                let mut plugin = <$plugin as ::core::default::Default>::default();
                let started = $crate::Plugin::start(&mut plugin);
                *p.borrow_mut() = Some(plugin);
                match started {
                    Ok(()) => 0,
                    Err(e) => {
                        $crate::log($crate::LogLevel::Error, &e.to_string());
                        1
                    }
                }
            })
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn procraft_message(at: i32, len: i32) -> i32 {
            let Some(text) = $crate::exported::take(at, len) else { return 1 };
            let message = $crate::Message::parse(&text);
            $state.with(|p| {
                if let Some(plugin) = p.borrow_mut().as_mut() {
                    $crate::Plugin::message(plugin, message);
                }
            });
            0
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn procraft_job(at: i32, len: i32) -> i32 {
            $crate::exported::job::<$plugin>(at, len)
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn procraft_stop() {
            $state.with(|p| {
                if let Some(plugin) = p.borrow_mut().as_mut() {
                    $crate::Plugin::stop(plugin);
                }
            });
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    std::thread_local! {
        /// Each call made off the app on this thread: its method and arguments.
        pub(crate) static CALLS: std::cell::RefCell<Vec<(String, Value)>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    /// The calls made since the last time asked.
    fn calls() -> Vec<(String, Value)> {
        CALLS.with(|c| std::mem::take(&mut *c.borrow_mut()))
    }

    fn called(method: &str, args: Value) -> (String, Value) {
        (method.to_owned(), args)
    }

    #[test]
    fn jobs_gpu_runs_and_the_dispatcher_s_messages_read_as_the_app_sends_them() {
        let _ = calls();
        // as the host's jobs::ended and the dispatcher make them
        let done = Message::parse(r#"{"type":"job","job":3,"name":"count","result":664579}"#);
        assert!(
            matches!(done, Message::Job { job: 3, ref name, result: Ok(ref r) } if name == "count" && *r == 664579)
        );
        let cut = Message::parse(
            r#"{"type":"job","job":4,"name":"count","error":"cancelled","message":"the job was cancelled"}"#,
        );
        assert!(matches!(cut, Message::Job { result: Err(ref e), .. } if e.code == "cancelled"));
        let far = Message::parse(r#"{"type":"job_progress","job":4,"name":"count","done":0.25}"#);
        assert!(matches!(far, Message::JobProgress { job: 4, done, .. } if done == 0.25));
        let before = Message::parse(r#"{"type":"before","command":"layer.clear","args":{"id":2}}"#);
        assert!(
            matches!(before, Message::Before { ref command, ref args } if command == "layer.clear" && args["id"] == 2)
        );
        let instead = Message::parse(r#"{"type":"instead","command":"layer.clear","args":null,"call":9}"#);
        assert!(matches!(instead, Message::Instead { call: 9, .. }));
        // a plugin that doesn't answer `instead` lets the app's own go ahead
        #[derive(Default)]
        struct Quiet;
        impl Plugin for Quiet {}
        Quiet.message(instead);
        assert_eq!(calls(), vec![called("commands.pass", json!({ "call": 9 }))]);
        // off the app every call fails, but each is made as the app reads it
        let _ = jobs::start("count", &json!({ "below": 10 }));
        let _ = jobs::cancel(3);
        let _ = commands::wrap("layer.clear");
        let _ = app::method("canvas.set_layer_name", &json!({ "id": 3, "name": "Sky" }));
        let run =
            gpu::Compute::new("fn work(i: u32) {}", 8).layer("src", 2).zeros("out", 32).read("out").value("k", 0.5);
        let _ = run.data("raw", &[1, 2, 3, 4]).write_layer("src", 2).run();
        assert_eq!(
            calls(),
            vec![
                called("jobs.start", json!({ "name": "count", "input": { "below": 10 } })),
                called("jobs.cancel", json!({ "job": 3 })),
                called("commands.wrap", json!({ "name": "layer.clear" })),
                called("app.canvas.set_layer_name", json!({ "id": 3, "name": "Sky" })),
                called(
                    "gpu.compute",
                    json!({ "code": "fn work(i: u32) {}", "items": 8, "values": { "k": 0.5 },
                        "buffers": [{ "name": "src", "layer": 2 }, { "name": "out", "size": 32 },
                            { "name": "raw", "data": "AQIDBA==" }],
                        "outputs": [{ "buffer": "out" }, { "buffer": "src", "layer": 2 }] })
                ),
            ]
        );
        // a job's default answers that it runs none
        assert_eq!(Quiet.job("x", Value::Null).unwrap_err().code, "unsupported");
    }

    #[test]
    fn drawn_and_web_panel_messages_read_as_the_app_sends_them() {
        // as the host's draw::draw_message, draw::pointer_message and web::web_message make them
        let draw = Message::parse(r#"{"type":"draw","panel":"curve","width":200.0,"height":100.5}"#);
        assert!(
            matches!(draw, Message::Draw { ref panel, width, height } if panel == "curve" && width == 200.0 && height == 100.5)
        );
        let down =
            Message::parse(r#"{"type":"pointer","panel":"curve","pointer":"down","x":12.5,"y":40,"pressure":0.25}"#);
        let touch = ui::Touch { pointer: ui::Pointer::Down, x: 12.5, y: 40.0, pressure: Some(0.25) };
        assert!(matches!(down, Message::Pointer { ref panel, touch: t } if panel == "curve" && t == touch));
        for (kind, pointer) in [("move", ui::Pointer::Move), ("up", ui::Pointer::Up), ("cancel", ui::Pointer::Cancel)] {
            let text = format!(r#"{{"type":"pointer","panel":"p","pointer":"{kind}","x":1,"y":2}}"#);
            let touch = ui::Touch { pointer, x: 1.0, y: 2.0, pressure: None };
            assert!(matches!(Message::parse(&text), Message::Pointer { touch: t, .. } if t == touch), "{kind}");
        }
        let newer = Message::parse(r#"{"type":"pointer","panel":"p","pointer":"hover","x":1,"y":2}"#);
        assert!(matches!(newer, Message::Other(ref v) if v["pointer"] == "hover"), "a touch of a newer app's is kept");
        let web = Message::parse(r#"{"type":"web","panel":"mixer","data":{"level":3}}"#);
        assert!(matches!(web, Message::Web { ref panel, ref data } if panel == "mixer" && data["level"] == 3));
        let text = Message::parse(r#"{"type":"web","panel":"mixer","data":"not json"}"#);
        assert!(matches!(text, Message::Web { ref data, .. } if data == "not json"));
        let none = Message::parse(r#"{"type":"web","panel":"mixer"}"#);
        assert!(matches!(none, Message::Web { data: Value::Null, .. }));
    }

    #[test]
    fn a_picture_is_the_display_list_the_app_reads() {
        use ui::{Align, Colour, Paint, Picture};
        // the host's documented example (its draw module), op for op
        let picture = Picture::new()
            .rect([0.0, 0.0, 200.0, 100.0], Paint::fill(Colour::rgb(0x202020)))
            .round_rect([10.0, 10.0, 80.0, 30.0], 6.0, Paint::stroke(Colour::rgba(0xffff_ff80), 1.0))
            .line([0.0, 50.0], [200.0, 50.0], Colour::rgb(0xff3b30), 2.0)
            .path(&[[0.0, 0.0], [10.0, 20.0], [30.0, 5.0]], true, Paint::fill(Colour::rgba(0x34c7_5940)))
            .text([10.0, 90.0], "Hello", 13.0, Colour::rgb(0xffffff), Align::Start)
            .image("knob.png", [150.0, 10.0, 40.0, 40.0])
            .clip([0.0, 0.0, 100.0, 100.0])
            .unclip();
        assert_eq!(picture.len(), 8);
        calls();
        let _ = ui::draw("curve", &picture);
        let ops = json!([
            { "op": "rect", "rect": [0.0, 0.0, 200.0, 100.0], "fill": "#202020" },
            { "op": "round_rect", "rect": [10.0, 10.0, 80.0, 30.0], "radius": 6.0, "stroke": "#ffffff80", "width": 1.0 },
            { "op": "line", "from": [0.0, 50.0], "to": [200.0, 50.0], "stroke": "#ff3b30", "width": 2.0 },
            { "op": "path", "points": [[0.0, 0.0], [10.0, 20.0], [30.0, 5.0]], "closed": true, "fill": "#34c75940" },
            { "op": "text", "at": [10.0, 90.0], "text": "Hello", "size": 13.0, "fill": "#ffffff", "align": "start" },
            { "op": "image", "asset": "knob.png", "rect": [150.0, 10.0, 40.0, 40.0] },
            { "op": "clip", "rect": [0.0, 0.0, 100.0, 100.0] },
            { "op": "unclip" }
        ]);
        assert_eq!(calls(), vec![called("ui.draw", json!({ "panel": "curve", "ops": ops }))]);
        // a fill outlined too, and the other aligns
        let both = Picture::new()
            .round_rect(
                [0.0, 0.0, 40.0, 40.0],
                4.0,
                Paint::fill(Colour::rgb(0x112233)).and_stroke(Colour::rgb(0x445566), 3.0),
            )
            .text([0.0, 0.0], "a", 10.0, Colour::rgb(0), Align::Middle)
            .text([0.0, 0.0], "b", 10.0, Colour::rgb(0), Align::End);
        let _ = ui::draw("p", &both);
        let ops = &calls()[0].1["ops"];
        assert_eq!(ops[0]["fill"], "#112233");
        assert_eq!((ops[0]["stroke"].as_str(), ops[0]["width"].as_f64()), (Some("#445566"), Some(3.0)));
        assert_eq!((ops[1]["align"].as_str(), ops[2]["align"].as_str()), (Some("middle"), Some("end")));
        assert!(Picture::new().is_empty());
    }

    #[test]
    fn colours_read_as_the_app_takes_them() {
        use ui::Colour;
        assert_eq!(Colour::rgb(0x202020).hex(), "#202020");
        assert_eq!(Colour::rgb(0x0100_0000 | 0xff3b30).hex(), "#ff3b30", "only 24 bits");
        assert_eq!(Colour::rgba(0xffff_ff80).hex(), "#ffffff80");
        assert_eq!(Colour::rgba(0x1234_56ff).hex(), "#123456", "opaque: six digits");
        assert_eq!(Colour::rgba(0x0000_0000).hex(), "#00000000");
        assert_eq!(Colour::rgb(0xff3b30).with_alpha(0.5).hex(), "#ff3b3080");
        assert_eq!(Colour::rgb(0xff3b30).with_alpha(2.0), Colour::rgb(0xff3b30));
        assert_eq!(Colour::rgb(0xff3b30).with_alpha(-1.0).hex(), "#ff3b3000");
    }

    #[test]
    fn panels_ask_as_the_app_reads_them() {
        #[derive(serde::Serialize)]
        struct Level {
            level: u8,
        }
        calls();
        let _ = ui::DrawnPanel::new("curve", 200.0, 100.0).title("Curve").show();
        let _ = ui::DrawnPanel::new("dial", 120.0, 120.0).show();
        let _ = ui::redraw("curve");
        let _ = ui::WebPanel::new("mixer", "mixer.html", 320.0, 240.0).title("Mixer").show();
        let _ = ui::web_post("mixer", &json!({ "level": 3 }));
        let _ = ui::web_post("mixer", &Level { level: 4 });
        let _ = ui::web_post("mixer", "words");
        let _ = ui::close_panel();
        assert_eq!(
            calls(),
            vec![
                called("ui.draw_panel", json!({ "id": "curve", "title": "Curve", "size": [200.0, 100.0] })),
                called("ui.draw_panel", json!({ "id": "dial", "title": null, "size": [120.0, 120.0] })),
                called("ui.redraw", json!({ "panel": "curve" })),
                called(
                    "ui.web_panel",
                    json!({ "id": "mixer", "title": "Mixer", "html": "mixer.html", "size": [320.0, 240.0] })
                ),
                called("ui.web_post", json!({ "panel": "mixer", "data": { "level": 3 } })),
                called("ui.web_post", json!({ "panel": "mixer", "data": { "level": 4 } })),
                called("ui.web_post", json!({ "panel": "mixer", "data": "words" })),
                called("ui.close_panel", Value::Null),
            ]
        );
    }

    #[derive(Default)]
    struct Curve {
        asked: Vec<String>,
        touches: Vec<ui::Touch>,
        posted: Vec<Value>,
    }

    impl Plugin for Curve {
        fn draw(&mut self, panel: &str, width: f32, height: f32) -> Option<ui::Picture> {
            self.asked.push(panel.to_owned());
            let picture =
                ui::Picture::new().rect([0.0, 0.0, width, height], ui::Paint::fill(ui::Colour::rgb(0x202020)));
            (panel == "curve").then_some(picture)
        }

        fn pointer(&mut self, _panel: &str, touch: ui::Touch) {
            self.touches.push(touch);
        }

        fn web(&mut self, _panel: &str, data: Value) {
            self.posted.push(data);
        }
    }

    #[test]
    fn the_default_handling_answers_a_draw_with_its_picture_and_hands_on_touches_and_posts() {
        calls();
        let mut plugin = Curve::default();
        plugin.message(Message::parse(r#"{"type":"draw","panel":"curve","width":200,"height":100}"#));
        plugin.message(Message::parse(r#"{"type":"draw","panel":"other","width":50,"height":50}"#));
        plugin.message(Message::parse(r#"{"type":"pointer","panel":"curve","pointer":"move","x":3,"y":4}"#));
        plugin.message(Message::parse(r#"{"type":"web","panel":"mixer","data":[1,2]}"#));
        assert_eq!(plugin.asked, ["curve", "other"]);
        let ops = json!([{ "op": "rect", "rect": [0.0, 0.0, 200.0, 100.0], "fill": "#202020" }]);
        assert_eq!(calls(), vec![called("ui.draw", json!({ "panel": "curve", "ops": ops }))], "none drawn: no answer");
        assert_eq!(plugin.touches, [ui::Touch { pointer: ui::Pointer::Move, x: 3.0, y: 4.0, pressure: None }]);
        assert_eq!(plugin.posted, [json!([1, 2])]);
        // a plugin that draws nothing answers nothing
        struct Plain;
        impl Plugin for Plain {}
        Plain.message(Message::parse(r#"{"type":"draw","panel":"curve","width":200,"height":100}"#));
        assert!(calls().is_empty());
    }

    #[test]
    fn messages_read_as_what_they_are_and_unknown_ones_are_kept() {
        let command = Message::parse(r#"{"type":"command","command":"jane.grid:add","args":{"n":2}}"#);
        assert!(matches!(command, Message::Command { ref command, ref args } if command == "add" && args["n"] == 2));
        let event = Message::parse(r#"{"type":"event","event":"colour.change","rgb":255}"#);
        assert!(
            matches!(event, Message::Event { ref event, ref fields } if event == "colour.change" && fields["rgb"] == 255)
        );
        let panel = Message::parse(r#"{"type":"panel","panel":"p","row":1,"key":"size","value":8}"#);
        assert!(
            matches!(panel, Message::Panel { row: 1, ref key, value, .. } if key.as_deref() == Some("size") && value == 8.0)
        );
        let picked = Message::parse(r#"{"type":"folder_picked","request":4,"folder":"f1","label":"Sync"}"#);
        assert!(
            matches!(picked, Message::FolderPicked { request: 4, ref folder, .. } if folder.as_deref() == Some("f1"))
        );
        let cancelled = Message::parse(r#"{"type":"folder_picked","request":5,"folder":null}"#);
        assert!(matches!(cancelled, Message::FolderPicked { request: 5, folder: None, .. }));
        let http = Message::parse(r#"{"type":"http","request":3,"status":200,"headers":{},"body":"aGk="}"#);
        assert!(matches!(http, Message::Http { request: 3, status: 200, ref body, .. } if body == b"hi"));
        assert!(matches!(Message::parse(r#"{"type":"from-the-future"}"#), Message::Other(_)));
    }

    #[test]
    fn base64_goes_there_and_back() {
        for bytes in [&b""[..], b"a", b"ab", b"abc", b"abcd", &[0, 255, 7]] {
            assert_eq!(base64::decode(&base64::encode(bytes)).unwrap(), bytes);
        }
    }

    #[test]
    fn off_the_app_calls_say_unsupported() {
        assert_eq!(layers::list().unwrap_err().code, "unsupported");
    }
}
