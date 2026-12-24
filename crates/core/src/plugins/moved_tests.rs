//! The plugins the app comes with that moved to version 2: each answers, shows and keeps what it did
//! as the version 1 file it replaced (kept in `moved-plugins/`). Its card is its
//! manifest's, kept by the app under the same keys, so what someone set on the version 1 plugin is the
//! version 2 one's, whatever order the app reads it back in.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::*;
use crate::plugin_migrate_tests::{bundled_id, settled};

/// A folder of its own for each call: tests side by side ask for the same plugin's.
fn store(name: &str) -> String {
    static CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("procraft-moved-{name}-{}-{call}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir.to_string_lossy().into_owned()
}

fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let started = Instant::now();
    while !ok() {
        assert!(started.elapsed() < Duration::from_secs(30), "waited too long for: {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The version 1 file of `name` the app came with before it moved.
fn version_1(name: &str, version: &str) -> Vec<u8> {
    crate::plugin_migrate_tests::moved_file(name, version)
}

pub(super) fn card(plugins: &Plugins, id: &str) -> PluginInfo {
    plugins.plugins().into_iter().find(|p| p.id == id).unwrap()
}

/// What the app comes with, but `name`'s file the version 1 one.
fn shipped_with_version_1(name: &str, old: &[u8]) -> Vec<(&'static str, Vec<u8>)> {
    crate::bundled::BUNDLED
        .iter()
        .map(|(n, bytes)| (*n, if *n == name { old.to_vec() } else { bytes.to_vec() }))
        .collect()
}

fn as_files<'a>(files: &'a [(&'static str, Vec<u8>)]) -> Vec<(&'static str, &'a [u8])> {
    files.iter().map(|(n, b)| (*n, b.as_slice())).collect()
}

fn read_back(plugins: &Plugins, lines: &[String]) {
    for line in lines {
        let (key, value) = line.split_once(' ').unwrap();
        plugins.read_kept(key.into(), value.into());
    }
}

#[test]
fn radial_segments_on_version_2_answers_and_shows_as_its_version_1_file_did() {
    let id = bundled_id("radial-segments");
    let (a, b) = (store("radial-v1"), store("radial-v2"));
    let old = Plugins::with_store(a.clone());
    assert_eq!(old.install(version_1("radial-segments", "1.2.0")), None);
    let new = Plugins::with_bundled(b.clone());
    assert_eq!(card(&new, &id).api, 1, "the app comes with it on version 2");
    // off: the same card, its setting shown
    let controls = |p: &Plugins| format!("{:?}", card(p, &id).controls);
    assert_eq!(controls(&old), controls(&new));
    let mut answers: Vec<Vec<Option<u32>>> = Vec::new();
    for plugins in [&old, &new] {
        let mut said = vec![plugins.hooks().radial_segments()];
        assert!(plugins.set_on(id.clone(), true));
        settled(plugins);
        said.push(plugins.hooks().radial_segments());
        for value in [2.0, 3.0, 12.0, 12.4, 31.0, 32.0, 40.0, 1.0] {
            plugins.set_slider(format!("{id}.parts"), value);
            settled(plugins);
            said.push(plugins.hooks().radial_segments());
        }
        assert!(plugins.set_on(id.clone(), false));
        said.push(plugins.hooks().radial_segments());
        answers.push(said);
    }
    assert_eq!(answers[0], answers[1], "version 1 answered {:?}", answers[0]);
    assert_eq!(answers[1].get(1), Some(&Some(8)));
    // and off, the card as version 1's, at the value last set
    assert_eq!(controls(&old), controls(&new));
    drop((old, new));
    let _ = std::fs::remove_dir_all(&a);
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn what_someone_set_on_radial_segments_version_1_comes_across_to_version_2_in_either_order() {
    let id = bundled_id("radial-segments");
    let old_file = version_1("radial-segments", "1.2.0");
    for on_first in [true, false] {
        let dir = store(&format!("radial-carry-{on_first}"));
        // the app before: radial segments on version 1, on, set to 12
        let before_files = shipped_with_version_1("radial-segments", &old_file);
        let before = Plugins::shipping(Some(PathBuf::from(&dir)), &as_files(&before_files));
        assert_eq!(card(&before, &id).api, 0);
        assert!(before.set_on(id.clone(), true));
        assert!(before.set_slider(format!("{id}.parts"), 12.0).is_some());
        assert_eq!(before.hooks().radial_segments(), Some(12));
        let mut lines = before.kept_lines();
        drop(before);
        lines.sort_by_key(|l| l.starts_with(&format!("{id}.on")) != on_first);
        // the app now: its own version 2 file takes the place of the older one, what was set read back
        let after = Plugins::with_bundled(dir.clone());
        read_back(&after, &lines);
        assert_eq!(card(&after, &id).api, 1);
        until("it runs", || after.hooks().v2_host(&id).is_some());
        settled(&after);
        assert_eq!(after.hooks().radial_segments(), Some(12), "on first: {on_first}");
        let shown = card(&after, &id);
        assert!(shown.on && shown.problem.is_none(), "{shown:?}");
        assert!(format!("{:?}", shown.controls).contains("value: 12.0"), "{:?}", shown.controls);
        // set again on version 2: kept by the app as version 1's was, and read back so
        assert!(after.set_slider(format!("{id}.parts"), 20.0).is_some());
        settled(&after);
        assert_eq!(after.hooks().radial_segments(), Some(20));
        let lines = after.kept_lines();
        assert!(lines.contains(&format!("{id}.parts 20")), "{lines:?}");
        drop(after);
        let again = Plugins::with_bundled(dir.clone());
        read_back(&again, &lines);
        until("it runs again", || again.hooks().v2_host(&id).is_some());
        settled(&again);
        assert_eq!(again.hooks().radial_segments(), Some(20));
        drop(again);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn a_version_2_plugin_s_card_is_shown_and_set_while_it_is_off() {
    let dir = store("radial-off");
    let id = bundled_id("radial-segments");
    let plugins = Plugins::with_bundled(dir.clone());
    // never run: its card's slider shown
    assert!(format!("{:?}", card(&plugins, &id).controls).contains("value: 8.0"));
    assert_eq!(plugins.set_slider(format!("{id}.parts"), 5.0), Some(5.0));
    assert!(format!("{:?}", card(&plugins, &id).controls).contains("value: 5.0"));
    assert_eq!(plugins.set_slider(format!("{id}.nothing"), 5.0), None);
    // turned on: it starts with the value set
    assert!(plugins.set_on(id.clone(), true));
    settled(&plugins);
    assert_eq!(plugins.hooks().radial_segments(), Some(5));
    drop(plugins);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn krita_brushes_on_version_2_makes_and_draws_brushes_as_its_version_1_file_did() {
    use procraft_engine::brush::{Brush, OutsideBrush};
    let id = bundled_id("krita-brushes");
    let (a, b) = (store("krita-v1"), store("krita-v2"));
    let old = Plugins::with_store(a.clone());
    assert_eq!(old.install(version_1("krita-brushes", "1.2.0")), None);
    let new = Plugins::with_bundled(b.clone());
    assert!(new.set_restricted(false));
    assert_eq!(card(&new, &id).api, 1, "the app comes with it on version 2");
    let preset = crate::plugin_brushes::tests::square_preset();
    let mut answers = Vec::new();
    for plugins in [&old, &new] {
        assert!(plugins.set_on(id.clone(), true));
        let hooks = plugins.hooks();
        until("its engine", || !hooks.engines_reading(Some("kpp")).is_empty());
        let engines: Vec<(String, usize, String)> =
            hooks.engines_reading(None).into_iter().map(|(p, _, at, key)| (p, at, key)).collect();
        let studio = engines.first().and_then(|(_, _, key)| hooks.engine_studio(key));
        let made = crate::plugin_brushes::make_brushes(&hooks, "Square.kpp", &preset);
        let looks: Vec<String> = made
            .iter()
            .map(|m| {
                let brush = Brush {
                    engine: Some(OutsideBrush { engine: m.engine.clone(), data: m.data.clone().into() }),
                    ..Brush::round_pen()
                };
                format!("{:?}", crate::plugin_brushes::look_of(&hooks, &brush, true))
            })
            .collect();
        answers.push(format!(
            "engines {engines:?}
studio {studio:?}
made {made:?}
looks {looks:?}"
        ));
        assert!(plugins.set_on(id.clone(), false));
    }
    assert_eq!(
        answers[0], answers[1],
        "version 1 answered:
{}",
        answers[0]
    );
    assert!(answers[1].contains("made [MadeBrush"), "{}", answers[1]);
    drop((old, new));
    let _ = std::fs::remove_dir_all(&a);
    let _ = std::fs::remove_dir_all(&b);
}

/// A test's gallery and the folder its Storage folder keeps, with the folder watched and packages
/// made on the CPU, for the plugins kept in `plugins`.
struct FolderApp {
    root: PathBuf,
    store: Arc<crate::gallery::ArtworkStore>,
    folder: PathBuf,
}

impl FolderApp {
    fn new(name: &str) -> FolderApp {
        let root = std::env::temp_dir().join(format!("procraft-moved-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("synced")).unwrap();
        let store = crate::gallery::ArtworkStore::open(root.join("gallery").to_string_lossy().into_owned());
        FolderApp { folder: root.join("synced"), store, root }
    }

    fn plugins_dir(&self) -> PathBuf {
        self.root.join("plugins")
    }

    /// `plugins` given the folder's way in (watched) and packages made on the CPU, at once.
    fn hand(
        &self,
        plugins: &Plugins,
    ) -> (Arc<crate::folders::tests::Watched>, Arc<crate::folders::tests::CpuPackages>) {
        use crate::folders::{FolderAccess, MakesPackages};
        let access = Arc::new(crate::folders::tests::Watched::default());
        plugins.use_folder_access(
            Arc::clone(&access) as Arc<dyn FolderAccess>,
            self.root.join("work").to_string_lossy().into_owned(),
        );
        let cpu = Arc::new(crate::folders::tests::CpuPackages::default());
        plugins.folders().use_maker(Arc::clone(&cpu) as Arc<dyn MakesPackages>, crate::folders::tests::AT_ONCE);
        plugins.folders().note_gallery(PathBuf::from(self.store.root()));
        plugins.scale_timers(0.0);
        (access, cpu)
    }

    /// A new artwork named `name`, its one layer all `colour` (or the artwork in `dir` saved over).
    fn artwork(&self, dir: Option<&std::path::Path>, name: &str, colour: [u8; 4]) -> PathBuf {
        let dir = dir.map_or_else(|| PathBuf::from(self.store.new_folder(None)), std::path::Path::to_path_buf);
        let package = self.root.join("making.procraft");
        std::fs::write(&package, crate::folders::tests::package_bytes(name, colour)).unwrap();
        let s = crate::CanvasSession::open_package(package.to_string_lossy().into_owned()).unwrap();
        s.save(dir.to_string_lossy().into_owned()).unwrap();
        dir
    }

    /// The artwork in `dir` saved: `plugins` told as a session tells them, and their work done.
    fn saved(&self, plugins: &Plugins, dir: &std::path::Path) {
        plugins.folders().note_saved(dir);
        plugins.folders().artwork_saved(std::sync::Weak::new(), dir);
        let event = crate::plugin_host::PluginEvent::DocumentSave;
        plugins.hooks().post_v2(event, &crate::project::document_saved(dir));
        self.done(plugins);
    }

    fn done(&self, plugins: &Plugins) {
        assert!(plugins.folders().wait_done(Duration::from_secs(20)));
        crate::folders::tests::quiet(plugins);
    }

    fn video(&self, plugins: &Plugins, bytes: &[u8], name: &str) {
        let video = self.root.join("lapse.mp4");
        std::fs::write(&video, bytes).unwrap();
        plugins.video_exported(video.to_string_lossy().into_owned(), name.to_owned());
        self.done(plugins);
    }

    /// The folder's file `name` written as another device writes it, a few seconds on.
    fn written_elsewhere(&self, name: &str, bytes: &[u8]) {
        let path = self.folder.join(name);
        std::fs::write(&path, bytes).unwrap();
        let later = std::time::SystemTime::now() + Duration::from_secs(5);
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(later).unwrap();
    }

    fn files(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.folder)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

impl Drop for FolderApp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// The Storage folder moved to version 2 and does the work itself: what someone set on version 1
/// (on, its features, the folder picked) and what was noted of the folder come across, so nothing
/// kept there is written again or brought in twice, and it goes on from there.
#[test]
fn storage_folder_on_version_2_goes_on_from_what_its_version_1_file_kept_and_noted() {
    use crate::folders::tests::{ID, package_bytes, package_says};
    let id = bundled_id("storage-folder");
    assert_eq!(id, ID);
    let app = FolderApp::new("folder-carry");
    let plugins_dir = app.plugins_dir();
    // the app before: version 1, on, its features on, a folder picked, and some work done
    let old_file = version_1("storage-folder", "1.0.0");
    let before_files = shipped_with_version_1("storage-folder", &old_file);
    let before = Plugins::shipping(Some(plugins_dir.clone()), &as_files(&before_files));
    assert_eq!(card(&before, &id).api, 0);
    let location = app.folder.to_string_lossy().into_owned();
    assert!(before.set_folder(format!("{id}.folder"), location.clone(), "Synced".to_owned()));
    assert!(before.set_on(id.clone(), true));
    for feature in ["keep_artworks", "keep_videos", "bring_in"] {
        assert!(before.set_switch(format!("{id}.{feature}"), true));
    }
    let (_, _) = app.hand(&before);
    let cat = app.artwork(None, "Cat", [1, 2, 3, 255]);
    let dog = app.artwork(None, "Dog", [4, 5, 6, 255]);
    app.saved(&before, &cat);
    app.saved(&before, &dog);
    app.video(&before, &[7; 32], "Cat");
    app.written_elsewhere("Bird.procraft", &package_bytes("Bird", [8, 8, 8, 255]));
    assert_eq!(before.gallery_opened(Arc::clone(&app.store)).added, 1);
    let kept = ["Bird.procraft", "Cat time-lapse.mp4", "Cat.procraft", "Dog.procraft"];
    assert_eq!(app.files(), kept);
    let lines = before.kept_lines();
    drop(before);
    // the app now: its own version 2 file in the older one's place, what was set read back
    let after = Plugins::shipping(Some(plugins_dir), crate::bundled::BUNDLED);
    read_back(&after, &lines);
    let shown = card(&after, &id);
    assert_eq!(shown.api, 1);
    assert!(shown.on && shown.problem.is_none(), "{shown:?}");
    let folder = shown.top.iter().find_map(|c| match c {
        PluginControl::Folder { control } => control.location.clone(),
        _ => None,
    });
    assert_eq!(folder.as_deref(), Some(location.as_str()), "the folder picked comes across");
    let (access, cpu) = app.hand(&after);
    until("it runs", || after.hooks().v2_host(&id).is_some());
    app.done(&after);
    // told what its features need, as version 1 was put on their hooks
    use crate::plugin_run::Hook;
    let listens = [Hook::ArtworkSaved, Hook::VideoExported, Hook::GalleryOpened].map(|h| after.hooks().listens(h));
    assert_eq!(listens, [true; 3]);
    // nothing brought in again, nothing written again
    assert_eq!(after.gallery_opened(Arc::clone(&app.store)), crate::folders::FolderBroughtIn::default());
    app.saved(&after, &cat);
    app.saved(&after, &dog);
    let calls = |n: &std::sync::atomic::AtomicU32| n.load(std::sync::atomic::Ordering::Relaxed);
    assert_eq!((calls(&access.writes), calls(&access.reads)), (0, 0));
    assert!(calls(&access.lists) >= 3, "it looked");
    assert_eq!(app.files(), kept);
    // and from there on: a change written over its own file, its video over its own, theirs in
    app.artwork(Some(&dog), "Dog", [9, 9, 9, 255]);
    app.saved(&after, &dog);
    assert_eq!(cpu.made.load(std::sync::atomic::Ordering::Relaxed), 1);
    app.video(&after, &[1; 16], "Cat");
    assert_eq!(app.files(), kept, "the same files, written over");
    assert_eq!(std::fs::read(app.folder.join("Cat time-lapse.mp4")).unwrap(), [1; 16]);
    app.written_elsewhere("Cat.procraft", &package_bytes("Cat", [10, 20, 30, 255]));
    let brought = after.gallery_opened(Arc::clone(&app.store));
    assert_eq!((brought.added, brought.updated, brought.copies), (0, 1, 0));
    let names: Vec<String> = app
        .store
        .list(None)
        .into_iter()
        .filter_map(|e| match e {
            crate::gallery::GalleryEntry::Artwork { artwork } => Some(artwork.name),
            crate::gallery::GalleryEntry::Stack { .. } => None,
        })
        .collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(sorted, ["Bird", "Cat", "Dog"], "one of each");
    assert_eq!(package_says(&std::fs::read(app.folder.join("Dog.procraft")).unwrap()).0, "Dog");
    // its notes where version 1's were, in its own words now
    let notes = crate::plugin_file::chosen_folder_paths(&app.plugins_dir(), &id, &format!("{id}.folder")).2;
    let noted: serde_json::Value = serde_json::from_slice(&std::fs::read(notes).unwrap()).unwrap();
    assert!(noted["files"]["Dog.procraft"]["revision"].is_string(), "{noted}");
    drop(after);
}

/// The app before `name` moved and the app now, each with it installed (off) in a store of its own.
pub(super) fn before_and_now(name: &str, version: &str) -> [(Arc<Plugins>, String); 2] {
    let (a, b) = (store(&format!("{name}-v1")), store(&format!("{name}-v2")));
    let old = Plugins::with_store(a.clone());
    assert_eq!(old.install(version_1(name, version)), None);
    let new = Plugins::with_bundled(b.clone());
    let id = bundled_id(name);
    assert_eq!((card(&old, &id).api, card(&new, &id).api), (0, 1), "the app comes with {name} on version 2");
    [(old, a), (new, b)]
}

/// The app before with `name` on and `set` done, then the app now with what that kept read back, on
/// or off first: `check` is asked of it each time, once `name` runs.
pub(super) fn carried_across(
    name: &str,
    version: &str,
    set: &dyn Fn(&Plugins, &str),
    check: &dyn Fn(&Arc<Plugins>, &str),
) {
    let id = bundled_id(name);
    let old_file = version_1(name, version);
    for on_first in [true, false] {
        let dir = store(&format!("{name}-carry-{on_first}"));
        let before_files = shipped_with_version_1(name, &old_file);
        let before = Plugins::shipping(Some(PathBuf::from(&dir)), &as_files(&before_files));
        assert_eq!(card(&before, &id).api, 0);
        assert!(before.set_on(id.clone(), true));
        set(&before, &id);
        let kept = format!("{:?}", card(&before, &id).controls);
        let mut lines = before.kept_lines();
        drop(before);
        lines.sort_by_key(|l| l.starts_with(&format!("{id}.on")) != on_first);
        let after = Plugins::with_bundled(dir.clone());
        read_back(&after, &lines);
        until("it runs", || after.hooks().v2_host(&id).is_some());
        settled(&after);
        let shown = card(&after, &id);
        assert!(shown.on && shown.api == 1 && shown.problem.is_none(), "{shown:?}");
        assert_eq!(format!("{:?}", shown.controls), kept, "on first: {on_first}");
        check(&after, &id);
        // and kept by the app now as it was by the one before
        let mut again = after.kept_lines();
        again.sort();
        lines.sort();
        let own = |lines: &[String]| lines.iter().filter(|l| l.starts_with(&id)).cloned().collect::<Vec<_>>();
        assert_eq!(own(&again), own(&lines));
        drop(after);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A frame `w` by `h` with a square `side` across painted at (`x`, `y`).
fn square_frame(w: usize, h: usize, x: usize, y: usize, side: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    for row in y..y + side {
        out[(row * w + x) * 4..(row * w + x + side) * 4].fill(200);
    }
    out
}

#[test]
fn tweening_on_version_2_draws_as_its_version_1_file_did() {
    let id = bundled_id("tweening");
    let both = before_and_now("tweening", "1.1.24");
    let frames: Vec<(usize, usize, Vec<u8>, Vec<u8>)> = vec![
        (64, 48, square_frame(64, 48, 4, 6, 9), square_frame(64, 48, 40, 20, 21)),
        (33, 70, square_frame(33, 70, 1, 50, 8), vec![0; 33 * 70 * 4]),
        (512, 512, square_frame(512, 512, 20, 40, 100), square_frame(512, 512, 300, 260, 180)),
    ];
    let mut answers = Vec::new();
    let mut times = Vec::new();
    for (plugins, _) in &both {
        let mut said = Vec::new();
        let ask = |said: &mut Vec<Option<String>>| {
            for (w, h, this, next) in &frames {
                let made = plugins.hooks().inbetween(this, next, *w, *h);
                said.push(made.map(|made| crate::plugin_file::sha256(&made)));
            }
        };
        assert!(!plugins.tweens());
        ask(&mut said);
        assert!(plugins.set_on(id.clone(), true));
        settled(plugins);
        assert!(plugins.tweens());
        ask(&mut said);
        for (slide, near) in [(true, 0.1), (true, 0.9), (false, 0.9), (false, 0.35)] {
            plugins.set_switch(format!("{id}.slide"), slide);
            plugins.set_slider(format!("{id}.near"), near);
            settled(plugins);
            ask(&mut said);
        }
        // what a frame costs, at the quickest of five
        let (w, h, this, next) = &frames[2];
        let took = (0..5).map(|_| {
            let t = Instant::now();
            assert!(plugins.hooks().inbetween(this, next, *w, *h).is_some());
            t.elapsed()
        });
        times.push(took.min().unwrap());
        assert!(plugins.set_on(id.clone(), false));
        assert!(!plugins.tweens());
        ask(&mut said);
        answers.push(said);
    }
    assert_eq!(answers[0], answers[1]);
    assert_eq!(answers[1].iter().filter(|a| a.is_some()).count(), 15, "drawn while on: {:?}", answers[1]);
    println!("an in-between of 512 x 512: {:?} on version 1, {:?} on version 2", times[0], times[1]);
    assert!(times[1] < times[0] * 2 + Duration::from_millis(20), "{times:?}");
    for (plugins, dir) in both {
        drop(plugins);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn what_someone_set_on_tweening_version_1_comes_across_to_version_2() {
    let (this, next) = (square_frame(64, 48, 4, 6, 9), square_frame(64, 48, 40, 20, 21));
    let as_set = |plugins: &Plugins, id: &str| {
        assert!(plugins.set_switch(format!("{id}.slide"), false));
        assert!(plugins.set_slider(format!("{id}.near"), 0.8).is_some());
    };
    let version_1_draws = {
        let [(old, a), (new, b)] = before_and_now("tweening", "1.1.24");
        assert!(old.set_on(bundled_id("tweening"), true));
        as_set(&old, &bundled_id("tweening"));
        let made = old.hooks().inbetween(&this, &next, 64, 48).unwrap();
        drop((old, new));
        let _ = (std::fs::remove_dir_all(a), std::fs::remove_dir_all(b));
        made
    };
    carried_across("tweening", "1.1.24", &as_set, &|plugins, _| {
        assert!(plugins.hooks().inbetween(&this, &next, 64, 48).unwrap() == version_1_draws);
    });
}

/// The tablet asks what plugins do again as it is woken: once a plugin's door is open it is, so
/// In-between is offered with nothing else touched.
#[test]
fn the_app_is_woken_once_tweening_s_door_is_open() {
    struct Woken(std::sync::Mutex<std::sync::Weak<Plugins>>, std::sync::atomic::AtomicBool);
    impl PluginPlatform for Woken {
        fn wake(&self) {
            let plugins = self.0.lock().unwrap().upgrade();
            if plugins.is_some_and(|p| p.tweens()) {
                self.1.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        }
        fn fetch(&self, _: PluginRequest) -> PluginResponse {
            PluginResponse { status: 0, headers: Vec::new(), body: Vec::new(), error: Some("none".into()) }
        }
        fn pick_file(&self, _: String, _: u64, _: PluginPick) -> bool {
            false
        }
        fn save_file(&self, _: String, _: u64, _: String, _: String) -> bool {
            false
        }
        fn pick_folder(&self, _: String, _: u64) -> bool {
            false
        }
    }
    let dir = store("tweening-woken");
    let plugins = Plugins::with_bundled(dir.clone());
    let woken = Arc::new(Woken(std::sync::Mutex::new(Arc::downgrade(&plugins)), false.into()));
    plugins.use_platform(Arc::clone(&woken) as Arc<dyn PluginPlatform>);
    assert!(plugins.set_on(bundled_id("tweening"), true));
    until("woken with the door open", || woken.1.load(std::sync::atomic::Ordering::Relaxed));
    drop(plugins);
    let _ = std::fs::remove_dir_all(&dir);
}

/// An artwork with three colours and three brushes painted with before, going by `plugins`.
fn painted_with(plugins: &Arc<Plugins>) -> Arc<crate::CanvasSession> {
    let s = crate::CanvasSession::new(10, 10);
    s.use_plugins(Arc::clone(plugins));
    let history = crate::ColourHistory::new();
    s.use_colour_history(Arc::clone(&history));
    for rgb in [0x12_3456, 0x00_FF00, 0xFF_0000] {
        history.painted(rgb);
    }
    s.set_color(0.0, 1.0, 0.0);
    for place in [(0, 3), (1, 0), (0, 1)] {
        s.shared.lock().note_recent(place);
    }
    assert!(s.select_brush(0, 1));
    s
}

#[test]
fn pop_up_palette_on_version_2_opens_and_picks_as_its_version_1_file_did() {
    let id = bundled_id("pop-up-palette");
    let both = before_and_now("pop-up-palette", "1.0.24");
    let mut answers = Vec::new();
    for (plugins, _) in &both {
        let s = painted_with(plugins);
        let mut said = Vec::new();
        let open = format!("{id}.open");
        assert!(plugins.set_on(id.clone(), true));
        settled(plugins);
        said.push(format!("{:?}", plugins.actions_in(PluginPlace::Pen)));
        for (colours, brushes, close) in
            [(8.0, 8.0, true), (2.0, 0.0, false), (0.0, 1.0, false), (0.0, 0.0, false), (10.0, 12.0, false)]
        {
            plugins.set_slider(format!("{id}.colours"), colours);
            plugins.set_slider(format!("{id}.brushes"), brushes);
            plugins.set_switch(format!("{id}.close"), close);
            settled(plugins);
            for (row, value) in [(0, 0.0), (0, 1.0), (0, 11.0), (1, 2.0), (1, 0.0)] {
                assert!(plugins.run_action_at(open.clone(), Arc::clone(&s), 30.0, 40.0));
                settled(plugins);
                said.push(format!("{colours} {brushes} {close} opened {:?}", plugins.panel()));
                plugins.panel_touched(row, value, Arc::clone(&s));
                settled(plugins);
                let (brush, colour) = (s.current_brush(), s.color());
                said.push(format!(
                    "touched {row} {value}: {:?} {} {} {colour:?}",
                    plugins.panel(),
                    brush.set,
                    brush.index
                ));
            }
        }
        // from its card: in the window's middle; closed by a tap off it
        assert!(plugins.run_action(open.clone(), Arc::clone(&s)));
        settled(plugins);
        said.push(format!("{:?}", plugins.panel()));
        plugins.close_panel();
        said.push(format!("{:?}", plugins.panel()));
        assert!(plugins.set_on(id.clone(), false));
        said.push(format!("{} {:?}", plugins.run_action(open, Arc::clone(&s)), plugins.actions_in(PluginPlace::Pen)));
        answers.push(said);
    }
    for (old, new) in answers[0].iter().zip(&answers[1]) {
        assert_eq!(old, new);
    }
    assert_eq!(answers[0].len(), answers[1].len());
    assert!(answers[1][1].contains("Brushes") && answers[1][1].contains("ring: true"), "{}", answers[1][1]);
    for (plugins, dir) in both {
        drop(plugins);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn what_someone_set_on_pop_up_palette_version_1_comes_across_to_version_2() {
    let set = |plugins: &Plugins, id: &str| {
        assert!(plugins.set_slider(format!("{id}.colours"), 2.0).is_some());
        assert!(plugins.set_slider(format!("{id}.brushes"), 1.0).is_some());
        assert!(plugins.set_switch(format!("{id}.close"), false));
    };
    carried_across("pop-up-palette", "1.0.24", &set, &|plugins, id| {
        let s = painted_with(plugins);
        // (a pen's button keeps the action by this name)
        assert!(plugins.run_action_at(format!("{id}.open"), Arc::clone(&s), 1.0, 2.0));
        settled(plugins);
        let rows = plugins.panel().unwrap().rows;
        assert!(matches!(&rows[0], crate::PanelRow::Colours { colours, .. } if colours.len() == 2), "{rows:?}");
        assert!(matches!(&rows[1], crate::PanelRow::Brushes { brushes, .. } if brushes.len() == 1), "{rows:?}");
        assert!(plugins.panel_touched(0, 1.0, Arc::clone(&s)));
        settled(plugins);
        assert!(plugins.panel().is_some(), "it stays open, as set");
    });
}
