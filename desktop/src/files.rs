//! Artworks on disk: new, open (ProCraft packages, PSDs and PNGs), save as .procraft, export,
//! and asking before unsaved changes are lost.

use procraft_core::tr;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use procraft_core::{
    CanvasPreset, CanvasSession, KeptGestures, ModelFile, PagesOutcome, PsdOutcome, ThumbnailImage, export_file_name,
    import_pages, import_psd, preset_height, preset_width,
};
use rfd::{FileDialog, MessageDialog, MessageLevel};

use crate::ui::Interface;

/// What an artwork is shared as (the Actions panel's Share tab): written to a file the user picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// The layered package, as .procraft or with the other app's extension.
    Procraft,
    Package,
    Psd,
    Pdf,
    Png,
    Jpeg,
    Tiff,
    /// Each layer a page, or a PNG file in a folder.
    LayersPdf,
    LayerPngs,
    /// The current and picked layers, each a PNG file in a folder.
    ChosenLayerPngs,
    /// A model: as an OBJ zipped with its material file and textures, or as a USDZ; as shown, as
    /// a PNG, a JPEG or a TIFF; its texture sets, a PNG each in a folder.
    ModelObj,
    ModelUsdz,
    ModelRender,
    ModelJpeg,
    ModelTiff,
    ModelTextures,
    ModelArtwork,
    /// A plugin's artwork, its shapes kept.
    Svg,
}

impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Format::Procraft | Format::ModelArtwork => "ProCraft",
            Format::Package => "Procreate",
            Format::Psd => "PSD",
            Format::Pdf | Format::LayersPdf => "PDF",
            Format::Png | Format::LayerPngs | Format::ChosenLayerPngs | Format::ModelRender | Format::ModelTextures => {
                "PNG"
            }
            Format::Tiff | Format::ModelTiff => "TIFF",
            Format::Jpeg | Format::ModelJpeg => "JPEG",
            Format::ModelObj => "OBJ",
            Format::ModelUsdz => "USDZ",
            Format::Svg => "SVG",
        }
    }

    /// A layered package: its file's name has underscores for spaces.
    fn package(self) -> bool {
        matches!(self, Format::Procraft | Format::Package | Format::ModelArtwork)
    }

    fn extension(self) -> &'static str {
        match self {
            Format::Procraft | Format::ModelArtwork => "procraft",
            Format::Package => "procreate",
            Format::Psd => "psd",
            Format::Pdf | Format::LayersPdf => "pdf",
            Format::Png | Format::LayerPngs | Format::ChosenLayerPngs | Format::ModelRender | Format::ModelTextures => {
                "png"
            }
            Format::Tiff | Format::ModelTiff => "tiff",
            Format::Jpeg | Format::ModelJpeg => "jpg",
            Format::ModelObj => "zip",
            Format::Svg => "svg",
            Format::ModelUsdz => "usdz",
        }
    }
}

/// Where the app keeps what it keeps between runs (palettes and the like): the platform's place
/// for an app's data.
pub fn app_dir() -> PathBuf {
    // (a test's own: the files of the app installed here are its user's)
    if cfg!(test) {
        return std::env::temp_dir().join(format!("procraft-desktop-tests-{}", std::process::id()));
    }
    let home = || std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(home).join("ProCraft")
    } else if cfg!(target_os = "macos") {
        home().join("Library/Application Support/ProCraft")
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join(".local/share"))
            .join("procraft")
    }
}

/// Shows a passing message with an OK button.
pub fn say(text: &str) {
    message().set_level(MessageLevel::Info).set_title(tr("ProCraft")).set_description(text).show();
}

/// Whether the file at `path` holds brushes, by its name (a zip by what it holds): ours (a brush,
/// a set or a library) or another app's.
pub fn is_brush_file(path: &Path) -> bool {
    let extension = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    ["brush", "brushset", "brushlibrary"].contains(&extension.as_str())
        || procraft_core::OTHER_BRUSH_EXTENSIONS.contains(&extension.as_str())
        // a brush or a set sent on as a plain zip (told by its names, not read whole)
        || (extension == "zip"
            && procraft_core::zip_file_kind(path.to_string_lossy().into_owned()) == procraft_core::ZipKind::Brushes)
}

/// Where brush files given while no canvas is open wait for one.
pub fn pending_brushes_dir() -> PathBuf {
    app_dir().join("pending-brushes")
}

/// Brush files given while no canvas is open, kept until one opens; says so, and says when any
/// couldn't be kept (the disk full, say): their brushes won't come in.
pub fn keep_pending_brushes(paths: &[PathBuf]) {
    let lost = keep_pending_in(&pending_brushes_dir(), paths);
    if lost < paths.len() {
        say(tr("Brushes will be added to the library when a canvas opens."));
    }
    match lost {
        0 => {}
        1 => tell(tr("Can't import"), tr("A file couldn't be imported.")),
        lost => {
            tell(tr("Can't import"), &procraft_core::trf("{0} files couldn't be imported.", &[("0", &lost)]));
        }
    }
}

/// Copies the brush files `paths` into folder `dir` under their own names, after a number that keeps
/// their order, each whole or not at all; how many couldn't be.
fn keep_pending_in(dir: &Path, paths: &[PathBuf]) -> usize {
    if let Err(e) = std::fs::create_dir_all(dir) {
        log::warn!("making the folder of brushes waiting for a canvas: {e}");
    }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let lost = paths.iter().enumerate().filter(|(i, path)| {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let kept = copy_whole(path, &dir.join(format!("{stamp}-{i}-{name}")));
        if let Err(e) = &kept {
            log::warn!("keeping a brush file until a canvas opens: {e}");
        }
        kept.is_err()
    });
    lost.count()
}

/// The brush files kept while no canvas was open, oldest first, each with its own name, to be
/// read where they are and then taken out of the folder.
pub fn take_pending_brushes() -> Vec<crate::library::BrushFileIn> {
    let Ok(read) = std::fs::read_dir(pending_brushes_dir()) else { return Vec::new() };
    let mut paths: Vec<PathBuf> = read.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    paths
        .into_iter()
        .filter_map(|path| {
            let kept = path.file_name()?.to_string_lossy().into_owned();
            // the name it came with, after the stamp and the number
            let name = kept.splitn(3, '-').nth(2).unwrap_or(&kept).to_owned();
            Some(crate::library::BrushFileIn { path, name, taken: true })
        })
        .collect()
}

/// Shows a message with an OK button; it reaches the log and the terminal as well, for a system
/// with no way of showing it.
pub fn tell(title: &str, text: &str) {
    log::error!("{title}: {text}");
    eprintln!("{title}: {text}");
    if cfg!(target_os = "linux") && !has_program("zenity") {
        // what shows the app's dialogs on Linux isn't there: the first that is of the others
        let shown = other_dialogs(title, text).iter().any(|(program, args)| {
            std::process::Command::new(program).args(args).status().is_ok_and(|done| done.success())
        });
        if shown {
            return;
        }
    }
    message().set_level(MessageLevel::Error).set_title(title).set_description(text).show();
}

/// Whether `program` can be run here.
fn has_program(program: &str) -> bool {
    std::process::Command::new(program)
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok()
}

/// The programs that can show a message where the app's own dialogs can't, in the order to try
/// them, each with its arguments.
fn other_dialogs(title: &str, text: &str) -> [(&'static str, Vec<String>); 3] {
    let (title, text) = (title.to_owned(), text.to_owned());
    [
        ("kdialog", vec!["--title".to_owned(), title.clone(), "--error".to_owned(), text.clone()]),
        ("xmessage", vec!["-center".to_owned(), format!("{title}\n\n{text}")]),
        ("notify-send", vec!["--urgency=critical".to_owned(), title, text]),
    ]
}

/// Files being written on threads of their own (exports, shares, Save As): since when, whether
/// from the artwork open (which takes no input meanwhile, so nothing the export would end is
/// started), and the thread, waited for before the app ends so none is cut short. And what they
/// had to say, shown on the window's thread (some systems show dialogs only from there).
type Writing = (std::time::Instant, bool, std::thread::JoinHandle<()>);
static WRITING: std::sync::Mutex<Vec<Writing>> = std::sync::Mutex::new(Vec::new());
static TOLD: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

/// Runs `write` on a thread of its own, among those the app waits for as it ends; `from_canvas`
/// when it writes the artwork open.
pub fn write_meanwhile(from_canvas: bool, write: impl FnOnce() + Send + 'static) {
    let started = std::thread::spawn(write);
    let mut writing = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    writing.retain(|(.., w)| !w.is_finished());
    writing.push((std::time::Instant::now(), from_canvas, started));
}

/// Whether a file is still being written.
pub fn still_writing() -> bool {
    WRITING.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|(.., w)| !w.is_finished())
}

/// Since when the artwork open has been written, if it still is.
pub fn exporting_since() -> Option<std::time::Instant> {
    let writing = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    writing.iter().filter(|(_, from_canvas, w)| *from_canvas && !w.is_finished()).map(|(since, ..)| *since).min()
}

/// Keeps `session`'s brushes on a thread of their own (a library with many brushes brought in is
/// tens of megabytes), among the writes the app waits for as it ends: closed meanwhile, the
/// library is written whole, not cut short and left as it was before.
pub fn keep_brushes_meanwhile(session: &Arc<procraft_core::CanvasSession>) {
    let kept = Arc::clone(session);
    let thread = std::thread::Builder::new().name("procraft-keep-brushes".to_owned());
    match thread.spawn(move || keep_brushes(&kept)) {
        Ok(started) => {
            let mut writing = WRITING.lock().unwrap_or_else(|e| e.into_inner());
            writing.retain(|(.., w)| !w.is_finished());
            writing.push((std::time::Instant::now(), false, started));
        }
        Err(e) => {
            log::warn!("keeping the brushes on a thread of their own: {e}");
            keep_brushes(session);
        }
    }
}

/// Waits for the files still being written.
pub fn finish_writing() {
    let writing = std::mem::take(&mut *WRITING.lock().unwrap_or_else(|e| e.into_inner()));
    for (.., w) in writing {
        let _ = w.join();
    }
}

/// A message from a thread of its own (writing, reading), to show on the window's
/// ([`tell_what_was_told`]).
pub fn tell_later(title: &str, text: &str) {
    TOLD.lock().unwrap_or_else(|e| e.into_inner()).push((title.to_owned(), text.to_owned()));
}

/// Opens the brush library in `session`, saying so if it couldn't be read ([`open_brushes_in`]).
pub fn open_brushes(session: &CanvasSession) {
    let text = match open_brushes_in(session, Path::new(&brushes_dir())) {
        BrushesRead::Read => return,
        BrushesRead::Aside(kept) => procraft_core::trf(
            "The brush library couldn't be read, so the one ProCraft comes with is in its place. What was there is kept in {0}.",
            &[("0", &kept.display())],
        ),
        BrushesRead::Empty => {
            tr("The brush library couldn't be read, so the one ProCraft comes with is in its place.").to_owned()
        }
        BrushesRead::Left => tr("The brush library can't be read right now, so the one ProCraft comes with is shown. \
             Yours stays as it is, and changes made to this one aren't kept. Open an artwork again to try once more.")
        .to_owned(),
    };
    tell_later(tr("Can't open the brush library"), &text);
}

/// How the brush library was read.
#[derive(Debug, PartialEq)]
enum BrushesRead {
    /// As it was kept, or a first start with none.
    Read,
    /// It is damaged (as a power cut can leave its file): set aside as this file, the shipped one in
    /// its place.
    Aside(PathBuf),
    /// It had nothing in it: the shipped one is in its place.
    Empty,
    /// It can't be read just now: left as it is, the shipped one only standing in for it.
    Left,
}

/// Opens the brush library in folder `dir` in `session`.
fn open_brushes_in(session: &CanvasSession, dir: &Path) -> BrushesRead {
    let set_aside = || -> Vec<PathBuf> {
        let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
        let paths = entries.flatten().map(|e| e.path());
        let aside = |p: &PathBuf| {
            p.file_name().is_some_and(|n| {
                let name = n.to_string_lossy();
                name.contains(".unreadable") && !name.starts_with("libraries.")
            })
        };
        paths.filter(aside).collect()
    };
    // (none there: a first start)
    let (there, before) = (dir.join("library.json").is_file(), set_aside());
    if session.open_brushes(dir.to_string_lossy().into_owned()) {
        return BrushesRead::Read;
    }
    if session.brushes_stand_in() {
        return BrushesRead::Left;
    }
    match set_aside().into_iter().find(|p| !before.contains(p)) {
        Some(kept) => BrushesRead::Aside(kept),
        None if there => BrushesRead::Empty,
        None => BrushesRead::Read,
    }
}

/// Keeps `session`'s brushes in their folder. One that can't (the disk full, say) is told once,
/// from the window's thread, and not again until they are kept once more (that those standing in for
/// the person's own aren't was told as they were opened).
pub fn keep_brushes(session: &procraft_core::CanvasSession) {
    static FAILING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if session.keep_brushes(brushes_dir()) {
        FAILING.store(false, std::sync::atomic::Ordering::Relaxed);
    } else if !session.brushes_stand_in() && !FAILING.swap(true, std::sync::atomic::Ordering::Relaxed) {
        tell_later(
            tr("Can't keep the brushes"),
            tr("The brush library couldn't be kept. The disk may be full: brushes brought in or changed \
             since are lost when ProCraft closes, unless some room is made."),
        );
    }
}

/// Shows the messages the writing threads left.
pub fn tell_what_was_told() {
    let told = std::mem::take(&mut *TOLD.lock().unwrap_or_else(|e| e.into_inner()));
    for (title, text) in told {
        tell(&title, &text);
    }
}

/// Asks where to keep a file called `name` (ending `extension`, a `kind` of file) and writes
/// `bytes` there.
pub fn save_file(bytes: &[u8], name: &str, extension: &str, kind: &str) {
    let safe: String = name.chars().map(|c| if c.is_alphanumeric() || " _-".contains(c) { c } else { '_' }).collect();
    let safe = if safe.trim().is_empty() { "Brush".to_owned() } else { safe };
    let Some(path) = dialog()
        .set_title(procraft_core::trf("Share {0}", &[("0", &kind)]))
        .add_filter(kind, &[extension])
        .set_file_name(format!("{safe}.{extension}"))
        .save_file()
    else {
        return;
    };
    // a file there already is replaced only once this one is written whole
    if let Err(e) = write_whole(&path, bytes) {
        tell(tr("Can't share"), &e.to_string());
    }
}

/// A sound the user picks (titled `title`): a WAV file, read whole, with its name.
pub fn pick_sound(title: &str) -> Option<(Vec<u8>, String)> {
    let path = dialog().set_title(title).add_filter(tr("Sounds"), &["wav", "wave"]).pick_file()?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match std::fs::read(&path) {
        Ok(bytes) => Some((bytes, name)),
        Err(_) => {
            say(tr("This file could not be read."));
            None
        }
    }
}

/// A folder the user picks (titled `title`) for a plugin's folder control: where it is, and its
/// name.
pub fn pick_plugin_folder(title: &str) -> Option<(String, String)> {
    let path = dialog().set_title(title).pick_folder()?;
    let name =
        path.file_name().map_or_else(|| path.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
    Some((path.to_string_lossy().into_owned(), name))
}

/// A picture the user picks (titled `title`), a PNG or a JPEG, read whole, with its name.
pub fn pick_control_picture(title: &str) -> Option<(Vec<u8>, String)> {
    let path = dialog().set_title(title).add_filter(tr("Pictures"), &["png", "jpg", "jpeg"]).pick_file()?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match std::fs::read(&path) {
        Ok(bytes) => Some((bytes, name)),
        Err(_) => {
            say(tr("This file could not be read."));
            None
        }
    }
}

/// A file the user picks (titled `title`), read whole, with its name.
/// A file the user picks, and its name; none if they pick none.
pub fn pick_path(title: &str) -> Option<(PathBuf, String)> {
    let path = dialog().set_title(title).pick_file()?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Some((path, name))
}

pub fn pick_file(title: &str) -> Option<(Vec<u8>, String)> {
    let path = dialog().set_title(title).pick_file()?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match std::fs::read(&path) {
        Ok(bytes) => Some((bytes, name)),
        Err(_) => {
            say(tr("This file could not be read."));
            None
        }
    }
}

/// Says the canvas holds no more layers, and how many it holds.
pub fn no_room(session: &CanvasSession) {
    tell(tr("No room"), &no_room_said(session));
}

/// [`no_room`], shown once the window's thread looks next.
pub fn no_room_later(session: &CanvasSession) {
    tell_later(tr("No room"), &no_room_said(session));
}

fn no_room_said(session: &CanvasSession) -> String {
    procraft_core::trf("This canvas holds at most {0} layers.", &[("0", &session.layer_stats().maximum)])
}

/// The brush library as this run has it: held for it, or a copy of another run's.
fn brushes_held() -> &'static crate::held_artwork::Brushes {
    static HELD: std::sync::OnceLock<crate::held_artwork::Brushes> = std::sync::OnceLock::new();
    HELD.get_or_init(|| {
        let (dir, locks) = (app_dir().join("brushes"), crate::held_artwork::locks());
        crate::held_artwork::Brushes::take(dir, &locks, &std::env::temp_dir())
    })
}

/// Where the brush library, the brushes' choices and their sliders are kept.
pub fn brushes_dir() -> String {
    brushes_held().dir.to_string_lossy().into_owned()
}

/// Brushes were brought in or changed: said once that they won't stay, where another ProCraft has the
/// brush library.
pub fn brushes_changed() {
    static TOLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if brushes_held().copied && !TOLD.swap(true, std::sync::atomic::Ordering::Relaxed) {
        tell_later(
            tr("Can't keep the brushes"),
            tr("The brush library is open in another ProCraft window. Brushes brought in or changed here are \
                gone once this window closes."),
        );
    }
}

/// The gesture settings kept: a line for each switch (`EYEDROPPER.HOLD true`) and each page's
/// delay (`EYEDROPPER.delay 0.4`).
pub fn kept_gestures() -> KeptGestures {
    let mut kept = KeptGestures::default();
    let text = crate::kept_files::read("gestures").unwrap_or_default();
    for line in text.lines() {
        let Some((name, value)) = line.split_once(' ') else { continue };
        if name.ends_with(".delay") {
            if let Ok(v) = value.parse() {
                kept.delays.insert(name.to_owned(), v);
            }
        } else if let Ok(v) = value.parse() {
            kept.switches.insert(name.to_owned(), v);
        }
    }
    // (every one of them, those never kept as they come: what is changed here is told by it)
    let all = procraft_core::GestureSettings::new(kept.clone()).kept();
    crate::kept_files::hold_lines("gestures", gesture_lines(&all));
    kept
}

pub fn keep_gestures(kept: &KeptGestures) {
    crate::kept_files::keep_lines("gestures", &gesture_lines(kept));
}

/// `kept` as the `gestures` file holds them, a line each.
fn gesture_lines(kept: &KeptGestures) -> String {
    let mut lines: Vec<String> = kept.switches.iter().map(|(name, on)| format!("{name} {on}")).collect();
    lines.extend(kept.delays.iter().map(|(name, s)| format!("{name} {s}")));
    lines.sort();
    lines.join("\n") + "\n"
}

/// The QuickMenu's buttons kept, as the core writes them.
pub fn kept_quick_menu() -> Option<String> {
    crate::kept_files::read("quick_menu").map(|s| s.trim().to_owned())
}

/// The QuickMenu's menus and which is active, as the core writes them (with none, the one kept
/// before there were several, by [`kept_quick_menu`]).
pub fn kept_quick_menus() -> (Option<String>, usize) {
    let menus = crate::kept_files::read("quick_menus");
    let active = crate::kept_files::read("quick_menu_active");
    (menus, active.and_then(|s| s.trim().parse().ok()).unwrap_or(0))
}

pub fn keep_quick_menus(saved: &str, active: usize) {
    crate::kept_files::keep("quick_menus", saved);
    crate::kept_files::keep("quick_menu_active", &active.to_string());
}

/// Writes `bytes` to the file `path` whole or not at all (the core's [`procraft_core::write_whole`]).
pub fn write_whole(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    procraft_core::write_whole(path, bytes)
}

/// The file `from` copied to `to` whole or not at all: beside it first, then renamed over it, so
/// a copy cut short (the disk full) leaves nothing (or what was there) rather than a file that
/// looks made.
pub fn copy_whole(from: &Path, to: &Path) -> std::io::Result<()> {
    let part = PathBuf::from(format!("{}.part", to.to_string_lossy()));
    std::fs::copy(from, &part).and_then(|_| std::fs::rename(&part, to)).inspect_err(|_| {
        let _ = std::fs::remove_file(&part);
    })
}

/// A new artwork as `preset` says: its size, DPI, background and colour profile.
pub fn new_from_preset(preset: &CanvasPreset) -> Arc<CanvasSession> {
    let rgb = [16, 8, 0].map(|shift| ((preset.background >> shift) & 0xFF) as f32 / 255.0).to_vec();
    let (w, h) = (preset_width(preset.clone()), preset_height(preset.clone()));
    let session = CanvasSession::new_custom(w, h, preset.dpi, rgb, !preset.background_hidden, String::new());
    session.set_new_profile(preset.profile.clone());
    session
}

/// The time-lapse settings `preset` gives a new artwork, kept in its folder `dir` before it opens.
pub fn keep_preset_time_lapse(preset: &CanvasPreset, dir: &str) {
    procraft_core::TimeLapse::new(dir.to_owned()).set_settings(procraft_core::TimeLapseSettings {
        resolution: preset.time_lapse_resolution,
        quality: preset.time_lapse_quality,
        hevc: preset.time_lapse_hevc,
    });
}

/// A new artwork saved into its gallery folder `dir` at once, on a thread of its own, as the
/// tablets save one: it is in the gallery from the moment it is made, not only from its first
/// change (the app may be ended before that is kept). One opened from the gallery is there
/// already: nothing is done. The thread, if one was started.
pub fn keep_new_artwork(session: &Arc<CanvasSession>, dir: &str) -> Option<std::thread::JoinHandle<()>> {
    if Path::new(dir).join("artwork.json").exists() {
        return None;
    }
    let (session, dir) = (Arc::clone(session), dir.to_owned());
    let started = std::thread::Builder::new().name("first save".into()).spawn(move || {
        if let Err(e) = session.save(dir) {
            log::error!("saving a new artwork: {e}");
        }
    });
    started.inspect_err(|e| log::error!("saving a new artwork: {e}")).ok()
}

/// A colour profile the user picks (an .icc file), added to those a canvas can be in; its name, or
/// none (said so) if it isn't one.
pub fn import_profile() -> Option<String> {
    let path = dialog().set_title(tr("Import")).add_filter(tr("Color profiles"), &["icc", "icm"]).pick_file()?;
    let name = std::fs::read(path).ok().and_then(procraft_core::import_profile);
    if name.is_none() {
        tell(tr("Can't import"), tr("This file isn't a color profile."));
    }
    name
}

/// What a plugin file's name ends with: `.craft-plugin`, the names the other Craft apps gave it
/// (read as the same), and ProCraft's old one.
const PLUGIN_EXTENSIONS: [&str; 4] = ["craft-plugin", "procraft-plugin", "tooncraft-plugin", "procraftplugin"];

/// Whether the file at `path` is a plugin, by its name.
pub fn is_plugin_file(path: &Path) -> bool {
    // (the format's every name, and the old one from before the hyphen)
    path.extension().is_some_and(|e| PLUGIN_EXTENSIONS.iter().any(|ext| e.eq_ignore_ascii_case(ext)))
}

/// A plugin file the user picks.
pub fn pick_plugin() -> Option<PathBuf> {
    dialog().set_title(tr("Import")).add_filter(tr("ProCraft plugins"), &PLUGIN_EXTENSIONS).pick_file()
}

/// A picture the user picks (PNG, JPEG, WebP, GIF, BMP or TIFF), to make a new artwork of
/// ([`picture_artwork`]).
pub fn pick_picture() -> Option<PathBuf> {
    dialog()
        .set_title(tr("Photo"))
        .add_filter(tr("Pictures"), &["png", "jpg", "jpeg", "webp", "gif", "bmp", "tif", "tiff"])
        .pick_file()
}

/// The picture at `path` as a new one-layer artwork its size, named after the file; why not if
/// it can't be read.
pub fn picture_artwork(path: &Path) -> Result<Arc<CanvasSession>, String> {
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let picture = procraft_core::open_upright(path).map_err(|e| e.to_string())?;
    let rgba = picture.to_rgba8();
    let image = ThumbnailImage { width: rgba.width(), height: rgba.height(), rgba: rgba.into_raw() };
    Ok(CanvasSession::from_image(image, name))
}

/// What a model to paint on can be: an OBJ, a USD (packaged or not), or a zip holding one with
/// its files.
const MODEL_EXTENSIONS: [&str; 6] = ["obj", "usdz", "usdc", "usda", "usd", "zip"];

/// Whether `path` is a model's file (or a zip holding one), by its name.
pub fn is_model_file(path: &Path) -> bool {
    MODEL_EXTENSIONS.contains(&extension_of(path).as_str())
}

fn extension_of(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// What a palette's file can be: Swatches, Adobe Swatch Exchange and Photoshop's colour swatches.
const PALETTE_EXTENSIONS: [&str; 3] = ["swatches", "ase", "aco"];

/// Whether `path` is a palette's file, by its name.
pub fn is_palette_file(path: &Path) -> bool {
    PALETTE_EXTENSIONS.contains(&extension_of(path).as_str())
}

/// The files the gallery's Import brings in, as the user picks them: an artwork or a model (as
/// [`pick_artwork`] takes), palettes and brushes.
pub fn pick_import() -> Option<Vec<PathBuf>> {
    let brushes: Vec<&str> =
        ["brush", "brushset", "brushlibrary"].into_iter().chain(procraft_core::OTHER_BRUSH_EXTENSIONS).collect();
    let more: Vec<&str> = PALETTE_EXTENSIONS.into_iter().chain(brushes).collect();
    pick_artwork_files(&more)
}

/// Artworks, models and the files with extensions `more`, as the user picks them.
pub fn pick_artwork_files(more: &[&str]) -> Option<Vec<PathBuf>> {
    let artworks = [
        "procraft",
        "procreate",
        "psd",
        "psb",
        "pdf",
        "png",
        "obj",
        "usdz",
        "usdc",
        "usda",
        "usd",
        "zip",
        "mtl",
        "jpg",
        "jpeg",
        "webp",
        "gif",
        "bmp",
        "tif",
        "tiff",
    ];
    let all: Vec<&str> = artworks.iter().chain(more).copied().collect();
    dialog().set_title(tr("Import")).add_filter(tr("Artworks and models"), &all).pick_files()
}

/// The artwork in the files `paths` (picked, or dropped on the gallery): a layered package, a
/// PSD, a PDF, a picture as a one-layer artwork, or a model to paint on with the other files
/// beside it.
pub fn open_artwork_files(paths: Vec<PathBuf>) -> Option<(Arc<CanvasSession>, Option<PathBuf>)> {
    // a model among them takes the rest as the files picked with it
    if let Some(model) = paths.iter().find(|p| is_model_file(p)) {
        return open_model(model, &paths)
            .map(|s| (s, None))
            .map_err(|e| tell_later(tr("Can't open the model"), &e))
            .ok();
    }
    let path = paths.into_iter().next()?;
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let extension = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    // a model's artwork opens from where it is unpacked, and is kept as any new artwork is
    if procraft_core::zip_file_kind(path.to_string_lossy().into_owned()) == procraft_core::ZipKind::ModelArtwork {
        let opened = open_model_artwork(&path).map(|s| (s, None));
        return opened.map_err(|e| tell_later(tr("Can't open the model"), &e)).ok();
    }
    let opened = match extension.as_str() {
        "psd" | "psb" => open_psd(&path, &name),
        "pdf" => open_pdf(&path, &name),
        "png" => read_png(&path).map(|image| CanvasSession::from_image(image, name)),
        "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "tif" | "tiff" => procraft_core::open_upright(&path)
            .map(|picture| {
                let rgba = picture.to_rgba8();
                let image = ThumbnailImage { width: rgba.width(), height: rgba.height(), rgba: rgba.into_raw() };
                CanvasSession::from_image(image, name)
            })
            .map_err(|e| e.to_string()),
        _ => CanvasSession::open_package(path.to_string_lossy().into_owned()).map_err(|e| e.to_string()),
    };
    // a package brings its time-lapse too
    let package = matches!(extension.as_str(), "procraft" | "procreate").then_some(path);
    opened.map(|s| (s, package)).map_err(|e| tell_later(tr("Can't open the file"), &e)).ok()
}

/// The model's artwork in file `path`, unpacked beside the other things opened from files.
fn open_model_artwork(path: &Path) -> Result<Arc<CanvasSession>, String> {
    let work = std::env::temp_dir().join(format!("procraft-model-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    let dir = work.to_string_lossy().into_owned();
    if !procraft_core::unpack_model_artwork(path.to_string_lossy().into_owned(), dir.clone()) {
        return Err(tr("This file can't be opened.").to_owned());
    }
    let opened = CanvasSession::open(dir).map_err(|e| e.to_string());
    // its layers' files read before their folder goes (they are read as the canvas is made)
    if let Ok(session) = &opened {
        session.hold_opened_files();
    }
    let _ = std::fs::remove_dir_all(&work);
    opened
}

/// The PDF in file `path` as a new artwork named `name`: each page a layer ("Page 1" at the
/// bottom), drawn on white at 300 dpi and fitted to the first page's size, with Page Assist on.
fn open_pdf(path: &Path, name: &str) -> Result<Arc<CanvasSession>, String> {
    let work = std::env::temp_dir().join(format!("procraft-pdf-{}", std::process::id()));
    let (pages, artwork) = (work.join("pages"), work.join("artwork"));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&pages).map_err(|e| e.to_string())?;
    let unreadable = || tr("This PDF can't be opened.").to_owned();
    let opened = crate::pdf::draw_pages(path, &pages)
        .map_err(|e| {
            log::error!("drawing a PDF's pages: {e}");
            if e.to_string() == crate::pdf::NO_POPPLER { tr(crate::pdf::NO_POPPLER).to_owned() } else { unreadable() }
        })
        .and_then(|(count, w, h)| {
            let dir = artwork.to_string_lossy().into_owned();
            match import_pages(
                pages.to_string_lossy().into_owned(),
                count,
                w,
                h,
                crate::pdf::DPI,
                dir.clone(),
                name.to_owned(),
            ) {
                PagesOutcome::Imported => CanvasSession::open(dir).map_err(|e| e.to_string()).inspect(|s| {
                    // its layers' files read before their folder goes
                    s.hold_opened_files();
                }),
                PagesOutcome::TooManyPages { most } => Err(procraft_core::trf(
                    "This PDF has more pages than a canvas its size can hold as layers ({0}).",
                    &[("0", &most)],
                )),
                PagesOutcome::Unreadable => Err(unreadable()),
            }
        });
    // the session holds what it read
    let _ = std::fs::remove_dir_all(&work);
    opened
}

/// The model in file `path` to paint on, with the other files `picked` along with it; its own
/// textures in its texture sets.
fn open_model(path: &Path, picked: &[PathBuf]) -> Result<Arc<CanvasSession>, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let file_name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let files = picked
        .iter()
        .filter(|p| p.as_path() != path)
        .filter_map(|p| std::fs::read(p).ok().map(|bytes| ModelFile { name: file_name(p), bytes }))
        .collect();
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).filter(|n| !n.trim().is_empty());
    let name = name.unwrap_or_else(|| tr("Untitled Artwork").to_owned());
    let session = CanvasSession::open_model(bytes, file_name(path), files, name, 0).map_err(|e| e.to_string())?;
    session.load_model_textures();
    Ok(session)
}

/// A PSD made an artwork in a folder of its own, then opened from there.
fn open_psd(path: &Path, name: &str) -> Result<Arc<CanvasSession>, String> {
    let dir = std::env::temp_dir().join(format!("procraft-psd-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let outcome = import_psd(path.to_string_lossy().into_owned(), dir.to_string_lossy().into_owned(), name.to_owned());
    let opened = match outcome {
        PsdOutcome::Imported => {
            CanvasSession::open(dir.to_string_lossy().into_owned()).map_err(|e| e.to_string()).inspect(|s| {
                // its layers' files read before their folder goes (they are read as the canvas is made)
                s.hold_opened_files();
            })
        }
        PsdOutcome::TooManyLayers { most } => {
            Err(procraft_core::trf("It has more layers than a canvas its size holds ({0}).", &[("0", &most)]))
        }
        PsdOutcome::TooLarge => Err(tr("Its canvas is larger than this computer can hold.").into()),
        PsdOutcome::Unsupported => {
            Err(tr("This kind of PSD isn't read (bitmap, indexed, Lab or 32 bits a channel).").into())
        }
        PsdOutcome::Unreadable => Err(tr("It isn't a PSD, or it's damaged.").into()),
    };
    // the opened artwork holds its layers' files by now
    let _ = std::fs::remove_dir_all(&dir);
    opened
}

/// A picture's pixels (in `bytes`: a PNG, JPEG, WebP, GIF, BMP or TIFF) as 0xAARRGGBB, for its
/// colours; none if it isn't one.
pub fn picture_pixels(bytes: &[u8]) -> Option<Vec<u32>> {
    let rgba = image::load_from_memory(bytes).ok()?.to_rgba8();
    let argb = |&[r, g, b, a]: &[u8; 4]| u32::from(a) << 24 | u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b);
    Some(rgba.as_raw().as_chunks::<4>().0.iter().map(argb).collect())
}

/// A PNG's size and pixels (in `bytes`), straight RGBA; none if it isn't one.
pub fn png_rgba(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut buf).ok()?;
    let data = buf.get(..frame.buffer_size())?;
    let rgba = match frame.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::GrayscaleAlpha => data.as_chunks::<2>().0.iter().flat_map(|&[g, a]| [g, g, g, a]).collect(),
        _ => return None,
    };
    Some((frame.width, frame.height, rgba))
}

/// A PNG's pixels, straight RGBA.
pub fn read_png(path: &Path) -> Result<ThumbnailImage, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or("too large")?];
    let frame = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let bytes = buf.get(..frame.buffer_size()).ok_or("short image")?;
    let rgba = match frame.color_type {
        png::ColorType::Rgba => bytes.to_vec(),
        png::ColorType::GrayscaleAlpha => bytes.as_chunks::<2>().0.iter().flat_map(|&[g, a]| [g, g, g, a]).collect(),
        other => return Err(format!("PNG colours not read: {other:?}")),
    };
    Ok(ThumbnailImage { width: frame.width, height: frame.height, rgba })
}

/// Shows the app's name and version.
pub fn about() {
    message()
        .set_level(MessageLevel::Info)
        .set_title(tr("ProCraft"))
        .set_description(format!("Version {}", env!("PROCRAFT_VERSION")))
        .show();
}

/// Saves the artwork as a .procraft package, where it was last saved unless `ask` (or it never
/// was): written on a thread of its own (a large one takes seconds), the interface told when it
/// is ([`Interface::saved_as`]).
pub fn save(session: &Arc<CanvasSession>, ui: &mut Interface, ask: bool) {
    let path = match ui.path.clone().filter(|_| !ask) {
        Some(p) => p,
        None => {
            let Some(p) = dialog()
                .set_title(tr("Save"))
                .add_filter(tr("ProCraft artwork"), &["procraft"])
                .set_file_name(format!("{}.procraft", session.name()))
                .save_file()
            else {
                return;
            };
            with_extension(p, "procraft")
        }
    };
    let edits = session.edits();
    let time_lapse = ui.artwork_dir.as_deref().map(crate::timelapse::for_package);
    let (session, (done, saved)) = (Arc::clone(session), std::sync::mpsc::channel());
    write_meanwhile(true, move || {
        let written = session.export_package(path.to_string_lossy().into_owned(), seed(), time_lapse);
        let _ = done.send(written.map(|()| (path, edits)).map_err(|e| e.to_string()));
    });
    ui.saving = Some(saved);
}

/// Writes the artwork as `format` where the user picks, its card showing how far it has come;
/// cancelled, nothing is left there.
/// The app's window, which the file dialogs belong to, and the thread that runs it.
static DIALOG_PARENT: std::sync::OnceLock<(Arc<winit::window::Window>, std::thread::ThreadId)> =
    std::sync::OnceLock::new();

/// The app's `window`, once it is made (on its own thread): the file dialogs open over it from
/// then on.
pub fn dialogs_over(window: &Arc<winit::window::Window>) {
    let _ = DIALOG_PARENT.set((Arc::clone(window), std::thread::current().id()));
}

/// The app's window, if this is the thread that runs it: a dialog owned by it from any other
/// thread could wait on that thread while it waits on the dialog.
#[cfg(windows)]
fn dialog_parent() -> Option<&'static winit::window::Window> {
    let (window, thread) = DIALOG_PARENT.get()?;
    if *thread != std::thread::current().id() {
        // unowned, it may open behind the window (full screen most of all): said, to be found
        log::warn!("a dialog opened off the window's thread belongs to no window");
        return None;
    }
    Some(&**window)
}

/// The app's window as Windows names it, if this is the thread that runs it: what a shell
/// operation asks (the Recycle Bin's, see `trash.rs`) opens over it.
#[cfg(windows)]
pub fn dialog_window() -> Option<windows::Win32::Foundation::HWND> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let window = dialog_parent()?;
    let RawWindowHandle::Win32(handle) = window.window_handle().ok()?.as_raw() else { return None };
    Some(windows::Win32::Foundation::HWND(handle.hwnd.get() as *mut core::ffi::c_void))
}

/// A file dialog. On Windows it belongs to the app's window, so it opens in front of it (full
/// screen too) and the window waits behind it, never left blocked on a dialog that opened unseen
/// behind it.
pub fn dialog() -> FileDialog {
    let dialog = FileDialog::new();
    #[cfg(windows)]
    if let Some(window) = dialog_parent() {
        return dialog.set_parent(window);
    }
    dialog
}

/// The name the log to share is saved under to begin with.
const SHARED_LOG: &str = "procraft-log.txt";

/// What is said when the log couldn't be made ready to share (the storage full, say).
const LOG_NOT_READY: &str = procraft_core::message!("The log couldn't be made ready to share.");

/// Share log, as the tablet's (Help's, and the one in the question about an artwork whose opening
/// closed the app): this run's log and the run before's, with the GPU start record, saved as one
/// text file where the person picks in the save dialog (`procraft-log.txt` in the Downloads folder
/// to begin with), then shown in its folder to send on; said once if it couldn't be saved.
pub fn share_log() {
    let app = app_dir();
    let home = if cfg!(windows) { std::env::var_os("USERPROFILE") } else { std::env::var_os("HOME") };
    let picked = dialog()
        .set_title(procraft_core::tr("Share Log"))
        .set_directory(log_share_folder(&app, home.as_deref().map(Path::new)))
        .set_file_name(SHARED_LOG)
        .add_filter(procraft_core::tr("Text"), &["txt"])
        .save_file();
    let Some(to) = picked else { return };
    if save_log_to_share(&app, &to) {
        log::info!("the log to share saved");
        reveal(&to);
    } else {
        say(procraft_core::tr(LOG_NOT_READY));
    }
}

/// Where the save dialog of the log to share begins: the Downloads folder in `home`, if there is
/// one, else `app` (the app's folder, beside the logs).
fn log_share_folder(app: &Path, home: Option<&Path>) -> PathBuf {
    home.map(|home| home.join("Downloads")).filter(|d| d.is_dir()).unwrap_or_else(|| app.to_path_buf())
}

/// Saves the log to share from the logs in `app` (the app's folder) whole at `to`; whether it was.
fn save_log_to_share(app: &Path, to: &Path) -> bool {
    procraft_core::write_log_to_share(app.to_string_lossy().into_owned(), to.to_string_lossy().into_owned())
}

/// Shows the file at `path` in the system's file manager (its folder, on Linux), for the person to
/// send it on.
pub fn reveal(path: &Path) {
    let shown = if cfg!(windows) {
        std::process::Command::new("explorer").arg("/select,").arg(path).spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg("-R").arg(path).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(path.parent().unwrap_or(path)).spawn()
    };
    if let Err(e) = shown {
        log::warn!("showing the log: {e}");
    }
}

/// A message box, belonging to the app's window as [`dialog`]s do.
fn message() -> MessageDialog {
    let message = MessageDialog::new();
    #[cfg(windows)]
    if let Some(window) = dialog_parent() {
        return message.set_parent(window);
    }
    message
}

pub fn export(
    session: &Arc<CanvasSession>,
    format: Format,
    dir: Option<&str>,
    pdf_quality: u8,
    card: &mut crate::export_card::ExportCard,
) {
    if card.busy() {
        return;
    }
    // each layer (or a model's texture set) a PNG file, in a folder the user picks
    if matches!(format, Format::LayerPngs | Format::ChosenLayerPngs | Format::ModelTextures) {
        let title = if format == Format::ModelTextures {
            tr("Share textures as PNG files")
        } else {
            tr("Share layers as PNG files")
        };
        let Some(dir) = dialog().set_title(title).pick_folder() else { return };
        writing(session, card, "Can't share", move |session| {
            pngs_into(&dir, |dir| match format {
                Format::LayerPngs => session.export_layer_pngs(dir),
                Format::ModelTextures => session.export_model_textures(dir),
                _ => session.export_chosen_pngs(dir),
            })
        });
        return;
    }
    let Some(path) = dialog()
        .set_title(procraft_core::trf("Export {0}", &[("0", &format.name())]))
        .add_filter(format.name(), &[format.extension()])
        .set_file_name(format!("{}.{}", export_file_name(session.name(), format.package()), format.extension()))
        .save_file()
    else {
        return;
    };
    let path = with_extension(path, format.extension());
    let artwork = dir.map(str::to_owned);
    writing(session, card, "Can't export", move |session| {
        // written beside it first, so a cancelled export leaves what was there as it was
        let part = PathBuf::from(format!("{}.part", path.to_string_lossy()));
        let at = part.to_string_lossy().into_owned();
        match format {
            Format::ModelArtwork => session.export_model_artwork(artwork.unwrap_or_default(), at),
            Format::Procraft | Format::Package => {
                let time_lapse = artwork.as_deref().map(crate::timelapse::for_package);
                session.export_package(at, seed(), time_lapse)
            }
            Format::Psd => session.export_psd(at),
            Format::Pdf => session.export_pdf(at, false, pdf_quality),
            Format::LayersPdf => session.export_pdf(at, true, pdf_quality),
            Format::Png => session.export_png(at),
            Format::Tiff => session.export_tiff(at),
            Format::Jpeg => session.export_jpeg(at),
            Format::ModelJpeg => session.export_model_jpeg(at),
            Format::ModelObj => session.export_model_obj(at),
            Format::ModelUsdz => session.export_model_usdz(at),
            Format::ModelRender => session.export_model_render(at, false),
            Format::ModelTiff => session.export_model_tiff(at),
            Format::Svg => session.export_svg(at),
            Format::LayerPngs | Format::ChosenLayerPngs | Format::ModelTextures => Ok(()),
        }?;
        Ok(vec![part])
    });
}

/// The PNGs `export` writes into the folder it is given, put into folder `dir`, a number after a name
/// a file there has already: another artwork's "Layer 1.png" isn't written over (nor deleted, the
/// export cancelled). Written in a folder of their own in it first, which goes; where they are.
fn pngs_into(
    dir: &Path,
    export: impl FnOnce(String) -> Result<Vec<String>, procraft_core::MobileError>,
) -> Result<Vec<PathBuf>, procraft_core::MobileError> {
    let part = dir.join(format!("procraft-{}.part", seed()));
    let made = export(part.to_string_lossy().into_owned()).and_then(|files| {
        let names = files.iter().map(|f| {
            let name = Path::new(f).file_stem().map(|n| n.to_string_lossy().into_owned());
            name.unwrap_or_default()
        });
        let mut placed = Vec::new();
        for (from, to) in files.iter().zip(free_names(dir, names.collect(), "png")) {
            std::fs::rename(from, &to).map_err(|e| procraft_core::MobileError::File { reason: e.to_string() })?;
            placed.push(to);
        }
        Ok(placed)
    });
    let _ = std::fs::remove_dir_all(&part);
    made
}

/// Writes the file plugin export `key` makes of the artwork's layers where the user picks, as
/// [`export`] writes the app's own.
pub fn export_plugin(session: &Arc<CanvasSession>, key: &str, card: &mut crate::export_card::ExportCard) {
    if card.busy() {
        return;
    }
    let Some(export) = session.plugin_exports().into_iter().find(|e| e.key == key) else { return };
    let extension = export.extension.clone();
    let Some(path) = dialog()
        .set_title(procraft_core::trf("Export {0}", &[("0", &export.label)]))
        .add_filter(export.label.as_str(), &[extension.as_str()])
        .set_file_name(format!("{}.{extension}", export_file_name(session.name(), false)))
        .save_file()
    else {
        return;
    };
    let path = with_extension(path, &extension);
    let key = key.to_owned();
    writing(session, card, "Can't export", move |session| {
        // written beside it first, so a cancelled export leaves what was there as it was
        let part = PathBuf::from(format!("{}.part", path.to_string_lossy()));
        session.export_plugin(key, part.to_string_lossy().into_owned())?;
        Ok(vec![part])
    });
}

/// Writes an export on a thread of its own (a large one takes seconds, the window drawing on
/// meanwhile, as the tablet's does), `card` showing how far it has come; telling `failed` with the
/// reason if it can't. `write` returns what it wrote: a file ending ".part" is put in place of the
/// one it was written beside once made; cancelled, everything it wrote goes.
fn writing(
    session: &Arc<CanvasSession>,
    card: &mut crate::export_card::ExportCard,
    failed: &'static str,
    write: impl FnOnce(&CanvasSession) -> Result<Vec<PathBuf>, procraft_core::MobileError> + Send + 'static,
) {
    session.reset_export_progress();
    let following = Arc::clone(session);
    let stopping = Arc::clone(session);
    let exporting = card.start_stopping(move || following.export_progress(), move || stopping.cancel_export());
    let session = Arc::clone(session);
    write_meanwhile(true, move || {
        // a panic on the way (the GPU's driver, or wgpu on a device lost) is said as any failure,
        // the card let go, not left turning
        let written =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| write(&session))).unwrap_or_else(|panic| {
                let reason = format!("it stopped: {}", procraft_gpu::panic_message(panic.as_ref()));
                Err(procraft_core::MobileError::File { reason })
            });
        let placed = written.map_err(|e| e.to_string()).and_then(|files| place_written(&files, exporting.cancelled()));
        match placed {
            Ok(made) => exporting.ended(made),
            Err(e) => {
                exporting.ended(false);
                if !exporting.cancelled() {
                    tell_later(failed, &e);
                }
            }
        }
    });
}

/// What an export wrote, put where it goes: a file ending ".part" moved over the one it was
/// written beside (others, as a folder's PNGs, are where they go already); `cancelled`, everything
/// it wrote removed instead, so what was there stays as it was. Whether it was put in place.
fn place_written(files: &[PathBuf], cancelled: bool) -> Result<bool, String> {
    if cancelled {
        for f in files {
            let _ = std::fs::remove_file(f);
        }
        return Ok(false);
    }
    for f in files {
        let name = f.to_string_lossy();
        if let Some(target) = name.strip_suffix(".part") {
            std::fs::rename(f, target).map_err(|e| e.to_string())?;
        }
    }
    Ok(true)
}

/// Where files called `names` go in folder `dir`, each ending in `.extension`: a number after a name
/// that a file there has already, or one before it here (big and small letters alike, as they are to
/// Windows and a Mac), so that none is written over.
fn free_names(dir: &Path, names: Vec<String>, extension: &str) -> Vec<PathBuf> {
    let mut used = std::collections::HashSet::new();
    names
        .into_iter()
        .map(|base| {
            let (mut name, mut n) = (base.clone(), 2);
            loop {
                let path = dir.join(format!("{name}.{extension}"));
                if used.insert(name.to_lowercase()) && std::fs::symlink_metadata(&path).is_err() {
                    break path;
                }
                name = format!("{base} {n}");
                n += 1;
            }
        })
        .collect()
}

/// Artworks from the gallery written as `format`: one where the user picks, several into a folder
/// the user picks, each named by its name (a number after it when two share one). Each is opened
/// on a GPU device of its own, never shown. `card` shows them made, an artwork at a time;
/// cancelled, none is left where it was going.
pub fn share_artworks(
    list: &[procraft_core::GalleryArtwork],
    format: Format,
    pdf_quality: u8,
    card: &mut crate::export_card::ExportCard,
) {
    if card.busy() {
        return;
    }
    let extension = format.extension();
    let file_name = |name: &str| export_file_name(name.to_owned(), false);
    let targets: Vec<(procraft_core::GalleryArtwork, PathBuf)> = if let [one] = list {
        let Some(path) = dialog()
            .set_title(procraft_core::trf("Share {0}", &[("0", &format.name())]))
            .add_filter(format.name(), &[extension])
            .set_file_name(format!("{}.{extension}", file_name(&one.name)))
            .save_file()
        else {
            return;
        };
        vec![(one.clone(), with_extension(path, extension))]
    } else {
        let Some(dir) = dialog().set_title(procraft_core::trf("Share as {0}", &[("0", &format.name())])).pick_folder()
        else {
            return;
        };
        let names = list.iter().map(|a| file_name(&a.name)).collect();
        list.iter().cloned().zip(free_names(&dir, names, extension)).collect()
    };
    // written on a thread of their own (each opened on a device of its own takes seconds), the
    // window drawing on meanwhile; each beside where it goes until all are made
    let done = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let following = Arc::clone(&done);
    let open = OpenToExport::default();
    let stopping = open.clone();
    let exporting = card.start_stopping(
        move || f32::from_bits(following.load(std::sync::atomic::Ordering::Relaxed)),
        move || stopping.cancel(),
    );
    let count = targets.len().max(1);
    write_meanwhile(false, move || {
        let mut written = Vec::new();
        for (i, (a, path)) in targets.into_iter().enumerate() {
            if exporting.cancelled() {
                break;
            }
            let part = PathBuf::from(format!("{}.part", path.to_string_lossy()));
            if let Err(e) = write_artwork_open(&a, format, &part.to_string_lossy(), pdf_quality, &open) {
                // those made before it are kept, as before (unless it was Cancel that stopped it)
                let cancelled = exporting.cancelled();
                if let Err(placed) = place_written(&written, cancelled) {
                    log::warn!(
                        "sharing from the gallery: what was made before {} couldn't be put in place: {placed}",
                        a.name
                    );
                }
                exporting.ended(false);
                if !cancelled {
                    tell_later(tr("Can't share"), &format!("{}: {e}", a.name));
                }
                return;
            }
            written.push(part);
            let progress = (i + 1) as f32 / count as f32;
            done.store(progress.to_bits(), std::sync::atomic::Ordering::Relaxed);
        }
        match place_written(&written, exporting.cancelled()) {
            Ok(made) => exporting.ended(made),
            Err(e) => {
                exporting.ended(false);
                tell_later(tr("Can't share"), &e);
            }
        }
    });
}

/// Artworks from the gallery as one PDF where the user picks (first named `group`): a page for
/// each in their order, each its artwork's picture at its own size, kept at `quality`. One alone
/// is shared as [`share_artworks`] shares it. `card` shows the pages made, an artwork at a time;
/// cancelled, nothing is left where it was going.
pub fn share_pdf(
    list: &[procraft_core::GalleryArtwork],
    quality: u8,
    group: &str,
    card: &mut crate::export_card::ExportCard,
) {
    if list.len() < 2 {
        share_artworks(list, Format::Pdf, quality, card);
        return;
    }
    if card.busy() {
        return;
    }
    let Some(path) = dialog()
        .set_title(procraft_core::trf("Share {0}", &[("0", &Format::Pdf.name())]))
        .add_filter(Format::Pdf.name(), &["pdf"])
        .set_file_name(format!("{}.pdf", export_file_name(group.to_owned(), false)))
        .save_file()
    else {
        return;
    };
    let path = with_extension(path, "pdf").to_string_lossy().into_owned();
    let list = list.to_vec();
    // written on a thread of its own (each artwork opened on a device of its own takes seconds),
    // a page at a time beside where it goes until all are in
    let done = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let following = Arc::clone(&done);
    let open = OpenToExport::default();
    let stopping = open.clone();
    let exporting = card.start_stopping(
        move || f32::from_bits(following.load(std::sync::atomic::Ordering::Relaxed)),
        move || stopping.cancel(),
    );
    write_meanwhile(false, move || {
        let count = list.len() as f32;
        let written = (|| -> Result<bool, String> {
            let book = procraft_core::PdfBook::create(path, quality).map_err(|e| e.to_string())?;
            for (i, a) in list.iter().enumerate() {
                // left unfinished, the book leaves nothing
                if exporting.cancelled() {
                    return Ok(false);
                }
                let s = CanvasSession::open(a.dir.clone()).map_err(|e| format!("{}: {e}", a.name))?;
                open.opened(Some(&s));
                let added = if s.prepare_offscreen() {
                    book.add(Arc::clone(&s)).map_err(|e| format!("{}: {e}", a.name))
                } else {
                    Err(procraft_core::trf("{0}: There's no GPU device to draw it with.", &[("0", &a.name)]))
                };
                open.opened(None);
                added?;
                let progress = (i + 1) as f32 / count;
                done.store(progress.to_bits(), std::sync::atomic::Ordering::Relaxed);
            }
            book.finish().map_err(|e| e.to_string())?;
            Ok(true)
        })();
        match written {
            Ok(made) => exporting.ended(made),
            Err(e) => {
                exporting.ended(false);
                if !exporting.cancelled() {
                    tell_later(tr("Can't share"), &e);
                }
            }
        }
    });
}

/// The gallery's artwork being written for a share, opened just for it, so the card's Cancel
/// reaches it (it stopped only between artworks, the one being written going on to its end).
#[derive(Clone, Default)]
struct OpenToExport(Arc<std::sync::Mutex<(Option<Arc<CanvasSession>>, bool)>>);

impl OpenToExport {
    /// The artwork being written now (none: it is closed); one opened after a Cancel stops at once.
    fn opened(&self, s: Option<&Arc<CanvasSession>>) {
        let mut open = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        open.0 = s.cloned();
        if let Some(s) = s {
            // (made ready first: a Cancel from here stops it as it begins)
            s.reset_export_progress();
            if open.1 {
                s.cancel_export();
            }
        }
    }

    fn cancel(&self) {
        let mut open = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        open.1 = true;
        if let Some(s) = &open.0 {
            s.cancel_export();
        }
    }
}

/// The artwork `a` from the gallery written as `format` at `path` (a PDF's pictures at
/// `pdf_quality`), opened on a GPU device of its own, never shown.
pub fn write_artwork(
    a: &procraft_core::GalleryArtwork,
    format: Format,
    path: &str,
    pdf_quality: u8,
) -> Result<(), String> {
    write_artwork_open(a, format, path, pdf_quality, &OpenToExport::default())
}

/// [`write_artwork`], the artwork told to `open` while it is written (for Cancel).
fn write_artwork_open(
    a: &procraft_core::GalleryArtwork,
    format: Format,
    path: &str,
    pdf_quality: u8,
    open: &OpenToExport,
) -> Result<(), String> {
    let path = path.to_owned();
    // a model's artwork whole, as sharing it open does: a package would leave the model out
    if format == Format::Procraft
        && procraft_core::share_model_artwork(a.dir.clone(), path.clone()).map_err(|e| e.to_string())?
    {
        return Ok(());
    }
    let s = CanvasSession::open(a.dir.clone()).map_err(|e| e.to_string())?;
    open.opened(Some(&s));
    let written = (|| {
        if !s.prepare_offscreen() {
            return Err(tr("There's no GPU device to draw it with.").to_owned());
        }
        match format {
            Format::Procraft | Format::Package => {
                s.export_package(path, seed(), Some(crate::timelapse::for_package(&a.dir)))
            }
            Format::Psd => s.export_psd(path),
            Format::Pdf | Format::LayersPdf => s.export_pdf(path, false, pdf_quality),
            Format::Tiff => s.export_tiff(path),
            Format::Jpeg => s.export_jpeg(path),
            _ => s.export_png(path),
        }
        .map_err(|e| e.to_string())
    })();
    open.opened(None);
    written
}

/// What an artwork dragged out of the gallery becomes, by Drag and Drop export's preferred file
/// format ([`crate::prefs::DRAG_FORMATS`]).
pub const DRAG_FORMATS: [Format; 5] = [Format::Procraft, Format::Psd, Format::Jpeg, Format::Png, Format::Tiff];

/// An artwork lifted out of the gallery (the folder `dir`, named `name`) written as `format` into
/// the system's temporary folder for dragging; its path.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn drag_file(a: &procraft_core::GalleryArtwork, format: Format) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join("ProCraft drags");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name = export_file_name(a.name.clone(), false);
    let path = dir.join(format!("{name}.{}", format.extension()));
    write_artwork(a, format, &path.to_string_lossy(), 100)?;
    Ok(path)
}

/// A dragged artwork's picture: its thumbnail fitted in `side` pixels, on white, as a PNG.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn drag_picture(dir: &str, side: u32) -> Option<Vec<u8>> {
    let thumbnail = image::open(Path::new(dir).join("thumbnail.png")).ok()?.thumbnail(side, side).to_rgba8();
    let mut on_white =
        image::RgbaImage::from_pixel(thumbnail.width(), thumbnail.height(), image::Rgba([255, 255, 255, 255]));
    image::imageops::overlay(&mut on_white, &thumbnail, 0, 0);
    let mut png = Vec::new();
    on_white.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
    Some(png)
}

/// `path`, ending in `.extension`. A name typed without it (not every system's dialog puts it on)
/// has it after all of it, "Cat v1.2" never made "Cat v1", and a number where a file is called that
/// already: the dialog asked nothing about writing over that one.
fn with_extension(path: PathBuf, extension: &str) -> PathBuf {
    let typed = extension_of(&path);
    // (a picture's, spelt its other way, is its own)
    if typed == extension.to_lowercase() || matches!((extension, typed.as_str()), ("jpg", "jpeg") | ("tiff", "tif")) {
        return path;
    }
    let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else { return path };
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    free_names(&dir, vec![name], extension).pop().unwrap_or(path)
}

/// A new number for a package's layer ids.
fn seed() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Several artworks shared into a folder leave the files there alone, and each other's.
    #[test]
    fn files_shared_into_a_folder_replace_none_there() {
        let dir = std::env::temp_dir().join(format!("procraft-desk-names-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        std::fs::write(dir.join("Cat.png"), "there").expect("a file");
        std::fs::write(dir.join("Dog.psd"), "there").expect("a file");
        let names = ["Cat", "cat", "Dog", "Dog"].map(String::from).to_vec();
        let named: Vec<String> = free_names(&dir, names, "png")
            .iter()
            .map(|p| p.file_name().expect("named").to_string_lossy().into_owned())
            .collect();
        assert_eq!(named, ["Cat 2.png", "cat 3.png", "Dog.png", "Dog 2.png"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Every file dialog and message box the app opens is made by `dialog()` or `message()`, so
    /// each belongs to the app's window: opened from anywhere else (an export's Save dialog in
    /// full screen above all), one could open behind the window, unseen, the app waiting on it.
    #[test]
    fn every_dialog_is_made_where_it_is_given_the_window() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = vec![src];
        let mut made = Vec::new();
        while let Some(at) = files.pop() {
            for entry in std::fs::read_dir(&at).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    files.push(path);
                    continue;
                }
                if path.extension().is_none_or(|e| e != "rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
                // the app's code, not its tests (this one names them)
                let code = text.split("\n#[cfg(test)]\nmod tests").next().unwrap_or("");
                for (n, line) in code.lines().enumerate() {
                    let code = line.split("//").next().unwrap_or("");
                    let names = ["FileDialog::new", "MessageDialog::new", "AsyncFileDialog", "AsyncMessageDialog"];
                    if names.iter().any(|name| code.contains(name)) {
                        made.push(format!("{}:{}", path.file_name().unwrap().to_string_lossy(), n + 1));
                    }
                }
            }
        }
        made.sort();
        // the two in this file: `dialog()`'s and `message()`'s
        assert_eq!(made.len(), 2, "{made:?}");
        assert!(made.iter().all(|m| m.starts_with("files.rs:")), "{made:?}");
        let here = include_str!("files.rs").replace("\r\n", "\n");
        for (made_by, name) in [
            ("pub fn dialog() -> FileDialog {", "FileDialog::new()"),
            ("fn message() -> MessageDialog {", "MessageDialog::new()"),
        ] {
            let body = here.split(made_by).nth(1).expect(made_by);
            let body = &body[..body.find("\n}").expect("its end")];
            assert!(body.contains(name) && body.contains(".set_parent(window)"), "{made_by}");
        }
    }

    /// A file made copied where the person picks is there whole, or not at all: a copy that can't
    /// be put in place leaves nothing begun beside it (it wrote straight over the place before,
    /// and one cut short looked made).
    #[test]
    fn a_copy_is_whole_or_leaves_nothing() {
        let dir = folder("copy-whole");
        let from = dir.join("made.mp4");
        std::fs::write(&from, [1u8, 2, 3]).unwrap();
        let to = dir.join("picked.mp4");
        copy_whole(&from, &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), [1, 2, 3]);
        // a place that can't take it (a folder there): nothing left beside it
        let taken = dir.join("a folder.mp4");
        std::fs::create_dir_all(taken.join("inside")).unwrap();
        assert!(copy_whole(&from, &taken).is_err());
        let left: Vec<String> =
            std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!left.iter().any(|n| n.ends_with(".part")), "{left:?}");
    }

    #[test]
    fn a_new_artwork_records_its_time_lapse_as_its_preset_says() {
        let dir = folder("preset-time-lapse");
        let mut preset = procraft_core::standard_presets().remove(0);
        (preset.time_lapse_resolution, preset.time_lapse_quality, preset.time_lapse_hevc) = (2, 3, true);
        keep_preset_time_lapse(&preset, &dir.to_string_lossy());
        let settings = procraft_core::TimeLapse::new(dir.to_string_lossy().into_owned()).settings();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(settings, procraft_core::TimeLapseSettings { resolution: 2, quality: 3, hevc: true });
    }

    /// A new artwork is in the gallery from the moment it is made, with nothing painted yet (the
    /// app ended before a change is kept loses nothing of it); one already saved isn't saved again.
    #[test]
    fn a_new_artwork_is_in_the_gallery_from_the_start() {
        let root = folder("new-artwork");
        let store = procraft_core::ArtworkStore::open(root.to_string_lossy().into_owned());
        let mut made = Vec::new();
        for n in 0..5 {
            let session = CanvasSession::new(64 + n, 48);
            let dir = store.new_folder(None);
            keep_new_artwork(&session, &dir).expect("saved on a thread").join().unwrap();
            assert!(keep_new_artwork(&session, &dir).is_none(), "saved once");
            made.push(dir);
        }
        let shown: Vec<String> = store
            .list(None)
            .into_iter()
            .filter_map(|e| match e {
                procraft_core::GalleryEntry::Artwork { artwork } => Some(artwork.dir),
                procraft_core::GalleryEntry::Stack { .. } => None,
            })
            .collect();
        let _ = std::fs::remove_dir_all(&root);
        println!("new artworks made: {}, in the gallery: {}", made.len(), shown.len());
        made.sort();
        let mut shown = shown;
        shown.sort();
        assert_eq!(shown, made);
    }

    #[test]
    fn a_message_has_other_ways_of_showing_with_its_words_in_each() {
        let ways = other_dialogs("No drawing", "no GPU");
        assert_eq!(ways.map(|(program, _)| program), ["kdialog", "xmessage", "notify-send"]);
        for (_, args) in other_dialogs("No drawing", "no GPU") {
            assert!(args.iter().any(|a| a.contains("no GPU")), "{args:?}");
        }
    }

    /// Share log saves both runs' logs and the GPU start record whole into one file, its dialog
    /// beginning in the Downloads folder (beside the logs when there is none), and it says so when
    /// it can't be saved.
    #[test]
    fn share_log_saves_both_logs_and_the_gpu_start_record_in_one_file() {
        let app = folder("share-log-app");
        std::fs::write(
            app.join("procraft.log"),
            "this run's line
",
        )
        .unwrap();
        std::fs::write(
            app.join("procraft-previous.log"),
            "the run before's line
",
        )
        .unwrap();
        std::fs::write(
            app.join("gpu-start.txt"),
            "3 drew
",
        )
        .unwrap();
        let home = folder("share-log-home");
        // no Downloads folder: beside the logs; then the Downloads folder
        assert_eq!(log_share_folder(&app, Some(&home)), app);
        assert_eq!(log_share_folder(&app, None), app);
        let downloads = home.join("Downloads");
        std::fs::create_dir(&downloads).unwrap();
        assert_eq!(log_share_folder(&app, Some(&home)), downloads);
        let to = downloads.join(SHARED_LOG);
        assert!(save_log_to_share(&app, &to));
        let text = std::fs::read_to_string(&to).unwrap();
        for part in [
            "GPU start record (gpu-start.txt): 3 drew",
            "===== This run (procraft.log) =====
this run's line
",
            "===== The run before (procraft-previous.log) =====
the run before's line
",
        ] {
            assert!(text.contains(part), "{part:?} not in {text}");
        }
        // saved whole: nothing left beside it
        assert_eq!(std::fs::read_dir(&downloads).unwrap().count(), 1);
        // saved again over the last one
        std::fs::write(
            app.join("procraft.log"),
            "a later line
",
        )
        .unwrap();
        assert!(save_log_to_share(&app, &to));
        assert!(std::fs::read_to_string(&to).unwrap().contains("a later line"));
        // a place it can't be saved (a file where its folder goes): not saved, to be said
        let blocked = home.join("a file");
        std::fs::write(&blocked, "").unwrap();
        assert!(!save_log_to_share(&app, &blocked.join(SHARED_LOG)));
        for dir in [app, home] {
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("procraft-place-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Two artworks' layers shared as PNGs into one folder: "Layer 1.png" of the second went over the
    /// first's, unasked. One that fails, or is cancelled, leaves the folder as it was.
    #[test]
    fn layers_shared_into_a_folder_write_over_none_there() {
        let dir = folder("layer-pngs");
        std::fs::write(dir.join("Layer 1.png"), b"the first artwork's").unwrap();
        let write = |into: String, names: &[&str]| -> Vec<String> {
            std::fs::create_dir_all(&into).unwrap();
            let paths = names.iter().map(|n| Path::new(&into).join(n));
            paths
                .map(|p| {
                    std::fs::write(&p, b"the second's").unwrap();
                    p.to_string_lossy().into_owned()
                })
                .collect()
        };
        let there = || {
            let mut names: Vec<String> = std::fs::read_dir(&dir)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        };
        let made = pngs_into(&dir, |into| Ok(write(into, &["Layer 1.png", "Layer 2.png"]))).unwrap();
        assert_eq!(there(), ["Layer 1 2.png", "Layer 1.png", "Layer 2.png"]);
        assert_eq!(std::fs::read(dir.join("Layer 1.png")).unwrap(), b"the first artwork's");
        assert_eq!(place_written(&made, true), Ok(false));
        assert_eq!(there(), ["Layer 1.png"]);
        let failed = pngs_into(&dir, |into| {
            write(into, &["Layer 1.png"]);
            Err(procraft_core::MobileError::File { reason: "the disk is full".into() })
        });
        let left = there();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(failed.is_err());
        assert_eq!(left, ["Layer 1.png"]);
    }

    /// A brush library whose file can't be read is told of, with where it was set aside: the shipped one
    /// was in its place with nothing said, as if all brushes brought in were gone.
    #[test]
    fn a_brush_library_that_cant_be_read_is_told_of() {
        let dir = folder("unread-brushes");
        let open = || open_brushes_in(&CanvasSession::new(64, 64), &dir);
        assert_eq!(open(), BrushesRead::Read, "a first start");
        let library = dir.join("library.json");
        let mut told = Vec::new();
        // (as a power cut leaves it, twice: each has a file of its own; then with nothing in it)
        for left in [vec![0u8; 64], vec![0u8; 32], Vec::new()] {
            std::fs::write(&library, left).unwrap();
            told.push(match open() {
                BrushesRead::Aside(kept) => Ok(std::fs::read(kept).unwrap()),
                other => Err(other),
            });
        }
        // the shipped one kept in its place reads
        assert!(CanvasSession::new(64, 64).keep_brushes(dir.to_string_lossy().into_owned()));
        let read = open();
        // one another program has open (it lets nobody read it) is left where it is (its file longer
        // than when it was last read: as it was then, the app holds it still and needn't read it)
        let mut longer = std::fs::read(&library).unwrap();
        longer.push(b'\n');
        std::fs::write(&library, longer).unwrap();
        #[cfg(windows)]
        let left = {
            use std::os::windows::fs::OpenOptionsExt;
            let _shut = std::fs::OpenOptions::new().read(true).share_mode(4).open(&library).unwrap();
            open()
        };
        #[cfg(not(windows))]
        let left = BrushesRead::Left;
        let there = library.is_file();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(told, [Ok(vec![0u8; 64]), Ok(vec![0u8; 32]), Err(BrushesRead::Empty)]);
        assert_eq!(read, BrushesRead::Read, "told of one that reads");
        assert_eq!((left, there), (BrushesRead::Left, true));
    }

    /// Brush files given on the gallery that can't be kept until a canvas opens are counted, to be told
    /// of: nothing was said, and their brushes never came.
    #[test]
    fn brush_files_that_cant_wait_for_a_canvas_are_counted() {
        let dir = folder("brushes-waiting");
        let (brush, gone) = (dir.join("Ink.brush"), dir.join("Gone.brush"));
        std::fs::write(&brush, b"a brush").unwrap();
        let waiting = dir.join("waiting");
        assert_eq!(keep_pending_in(&waiting, &[brush.clone(), gone]), 1);
        let kept: Vec<PathBuf> = std::fs::read_dir(&waiting).unwrap().map(|e| e.unwrap().path()).collect();
        assert_eq!(kept.len(), 1, "{kept:?}");
        assert!(kept[0].to_string_lossy().ends_with("-0-Ink.brush"), "{kept:?}");
        assert_eq!(std::fs::read(&kept[0]).unwrap(), b"a brush");
        // no folder to be had for them
        let blocked = dir.join("blocked");
        std::fs::write(&blocked, b"not a folder").unwrap();
        let lost = keep_pending_in(&blocked, &[brush.clone(), brush]);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(lost, 2);
    }

    /// A name picked without its extension has it after all of it: "Cat v1.2" went over "Cat v1", and
    /// "Cat" over the "Cat.procraft" there, neither asked about.
    #[test]
    fn a_name_picked_without_its_extension_writes_over_nothing() {
        let dir = folder("extension");
        for there in ["Cat v1.procraft", "Cat.procraft"] {
            std::fs::write(dir.join(there), b"there").unwrap();
        }
        let named = |typed: &str, extension: &str| {
            let path = with_extension(dir.join(typed), extension);
            path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
        };
        let names = [named("Cat v1.2", "procraft"), named("Cat", "procraft"), named("Cat v1.procraft", "procraft")];
        let pictures = [named("Dog.JPEG", "jpg"), named("Dog.tif", "tiff"), named("Dog 1.5", "png")];
        let _ = std::fs::remove_dir_all(&dir);
        // (one picked with it is the one the dialog asked about)
        assert_eq!(names, ["Cat v1.2.procraft", "Cat 2.procraft", "Cat v1.procraft"]);
        assert_eq!(pictures, ["Dog.JPEG", "Dog.tif", "Dog 1.5.png"]);
    }

    #[test]
    fn a_made_export_replaces_the_file_it_was_written_beside() {
        let dir = folder("made");
        let (target, part) = (dir.join("art.psd"), dir.join("art.psd.part"));
        std::fs::write(&target, b"old").unwrap();
        std::fs::write(&part, b"new").unwrap();
        assert_eq!(place_written(std::slice::from_ref(&part), false), Ok(true));
        assert_eq!(std::fs::read(&target).unwrap(), b"new");
        assert!(!part.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_cancelled_export_leaves_what_was_there_as_it_was() {
        let dir = folder("cancelled");
        let (target, part) = (dir.join("art.psd"), dir.join("art.psd.part"));
        std::fs::write(&target, b"old").unwrap();
        std::fs::write(&part, b"new").unwrap();
        // a folder's PNGs, written where they go: removed too
        let png = dir.join("Layer 1.png");
        std::fs::write(&png, b"png").unwrap();
        assert_eq!(place_written(&[part.clone(), png.clone()], true), Ok(false));
        assert_eq!(std::fs::read(&target).unwrap(), b"old");
        assert!(!part.exists() && !png.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
