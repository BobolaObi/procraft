//! The Krita plugin the app comes with laying its reference pictures: its switch, its panel, what its
//! pickers answer, and Krita's own sets (`.krf`) read and written.

use std::sync::Mutex;

use super::*;
use crate::PanelRow;
use crate::plugin_migrate_tests::bundled_id;
use crate::plugins::{PluginControl, PluginPick, PluginPickFrom, PluginPlatform, PluginRequest, PluginResponse};

/// An app whose pickers and savers the test answers.
#[derive(Default)]
struct Platform {
    picks: Mutex<Vec<(u64, PluginPick)>>,
    saves: Mutex<Vec<(u64, String, String)>>,
}

impl PluginPlatform for Platform {
    fn wake(&self) {}
    fn fetch(&self, _: PluginRequest) -> PluginResponse {
        PluginResponse { status: 0, headers: Vec::new(), body: Vec::new(), error: Some("none".into()) }
    }
    fn pick_file(&self, _: String, request: u64, pick: PluginPick) -> bool {
        self.picks.lock().unwrap().push((request, pick));
        true
    }
    fn save_file(&self, _: String, request: u64, path: String, name: String) -> bool {
        self.saves.lock().unwrap().push((request, path, name));
        true
    }
    fn pick_folder(&self, _: String, _: u64) -> bool {
        false
    }
}

/// The app with the plugin on, over a canvas of 100 x 100.
struct App {
    s: Arc<CanvasSession>,
    plugins: Arc<Plugins>,
    platform: Arc<Platform>,
    id: String,
    dir: PathBuf,
}

impl App {
    fn new(name: &str) -> Option<App> {
        let s = session(100, WINDOW)?;
        s.shared.lock().doc.dpi = 144.0;
        let dir = folder(&format!("krita-{name}"));
        let plugins = Plugins::with_bundled(dir.join("plugins").to_string_lossy().into_owned());
        let platform = Arc::new(Platform::default());
        plugins.use_platform(Arc::clone(&platform) as Arc<dyn PluginPlatform>);
        assert!(plugins.set_restricted(false));
        let id = bundled_id("krita-brushes");
        assert!(plugins.set_on(id.clone(), true));
        s.use_plugins(Arc::clone(&plugins));
        let app = App { s, plugins, platform, id, dir };
        app.until("it runs", || {
            app.plugins.hooks().v2_host(&app.id).is_some_and(|h| !h.registry().settings.is_empty())
        });
        Some(app)
    }

    fn until(&self, what: &str, ok: impl Fn() -> bool) {
        let started = Instant::now();
        while !ok() {
            assert!(started.elapsed() < Duration::from_secs(20), "waited too long for: {what}");
            self.s.use_plugins(Arc::clone(&self.plugins));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn command(&self, name: &str) -> bool {
        self.plugins.run_command(format!("{}:{name}", self.id), String::new())
    }

    fn offers(&self, name: &str) -> bool {
        let name = format!("{}:{name}", self.id);
        self.plugins.commands().iter().any(|c| c.name == name)
    }

    fn open(&self) {
        assert!(self.plugins.set_switch(format!("{}.references", self.id), true));
        self.until("the command", || self.offers("references"));
        assert!(self.command("references"));
        self.until("the panel", || self.row("Add").is_some());
    }

    /// Its card's switches: each one's name, and whether it is on.
    fn card(&self) -> Vec<(String, bool)> {
        let card = self.plugins.plugins().into_iter().find(|p| p.id == self.id).unwrap();
        let switch = |c: PluginControl| match c {
            PluginControl::Switch { control } => Some((control.label, control.on)),
            _ => None,
        };
        card.controls.into_iter().filter_map(switch).collect()
    }

    /// The panel's row called `label`.
    fn row(&self, label: &str) -> Option<usize> {
        self.plugins.panel()?.rows.iter().position(|r| match r {
            PanelRow::Buttons { label: l, .. }
            | PanelRow::Slider { label: l, .. }
            | PanelRow::Switch { label: l, .. } => l == label,
            _ => false,
        })
    }

    fn touch(&self, label: &str, value: f32) {
        let row = self.row(label).unwrap_or_else(|| panic!("no row {label}"));
        assert!(self.plugins.panel_touched(row as u32, value, Arc::clone(&self.s)), "{label}");
    }

    /// The picker's ask, once it comes, answered with `files`.
    fn answer(&self, files: Vec<PathBuf>) -> PluginPick {
        self.until("the picker", || !self.platform.picks.lock().unwrap().is_empty());
        let (request, pick) = self.platform.picks.lock().unwrap().remove(0);
        let files = files.into_iter().map(|p| PickedFile {
            name: p.file_name().unwrap().to_string_lossy().into_owned(),
            path: p.to_string_lossy().into_owned(),
            width: 0,
            height: 0,
        });
        self.plugins.files_picked(self.id.clone(), request, files.collect());
        pick
    }

    fn pictures(&self) -> Vec<BoardPicture> {
        self.s.board_pictures().0
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.plugins.set_on(self.id.clone(), false);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn near(a: [f32; 6], b: [f32; 6]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01)
}

#[test]
fn the_pictures_come_with_their_switch_and_go_with_it_the_brushes_either_way() {
    let Some(app) = App::new("switch") else { return };
    app.until("its engine", || !app.plugins.hooks().engines_reading(Some("kpp")).is_empty());
    // as it comes: brushes alone, its card offering the pictures
    let card = |on: bool| {
        [("Reference pictures".to_owned(), on), ("Pick colours from the pictures".to_owned(), true)].to_vec()
    };
    assert_eq!(app.card(), card(false));
    assert!(!app.offers("references") && !app.command("references"));
    app.open();
    assert!(app.offers("references-toggle") && app.s.arranging_pictures());
    assert!(app.s.shared.lock().board.on, "they show");
    assert_eq!(app.card(), card(true));
    assert!(app.plugins.set_switch(format!("{}.references", app.id), false));
    app.until("the panel gone", || app.plugins.panel().is_none() && !app.s.arranging_pictures());
    app.until("hidden", || !app.s.shared.lock().board.on);
    assert!(!app.plugins.hooks().engines_reading(Some("kpp")).is_empty());
    // off altogether, its card still has them, and one set there is set as it comes on again
    assert!(app.plugins.set_on(app.id.clone(), false));
    assert_eq!(app.card(), card(false));
    assert!(app.plugins.set_switch(format!("{}.references", app.id), true));
    assert_eq!(app.card(), card(true));
    assert!(app.plugins.set_on(app.id.clone(), true));
    app.until("offered again", || app.offers("references"));
}

#[test]
fn several_photos_go_beside_the_canvas_and_the_panel_changes_what_is_selected() {
    let Some(app) = App::new("photos") else { return };
    app.open();
    let files: Vec<PathBuf> = (0..3)
        .map(|i| {
            let path = app.dir.join(format!("{i}.png"));
            std::fs::write(&path, png(30 + i, 40, RED)).unwrap();
            path
        })
        .collect();
    app.touch("Add", 1.0);
    let pick = app.answer(files);
    assert_eq!((pick.from, pick.many, pick.most_side), (PluginPickFrom::Photos, true, Some(2048)));
    app.until("them all", || app.pictures().len() == 3 && app.row("Opacity").is_some());
    assert!(app.pictures().iter().all(|p| p.place[4] > 100.0), "none over the canvas: {:?}", app.pictures());
    app.touch("Opacity", 40.0);
    app.until("all three", || app.pictures().iter().all(|p| (p.opacity - 0.4).abs() < 1e-3));
    // the last alone, turned right about its middle, and set back
    app.touch("Select", 1.0);
    app.until("none", || app.s.board_pictures().1.is_empty() && app.row("Opacity").is_none());
    let id = app.pictures()[2].id;
    app.s.board_pick(&[id]);
    app.s.shared.lock().told_board();
    app.until("its rows", || app.row("Turn and mirror").is_some());
    let was = app.pictures()[2].place;
    app.touch("Turn and mirror", 1.0);
    app.until("turned", || (app.pictures()[2].place[1] - 1.0).abs() < 1e-3);
    app.touch("Turn and mirror", 5.0);
    app.until("as it was", || near(app.pictures()[2].place, was));
    app.touch("Order", 3.0);
    app.until("under the others", || app.pictures()[0].id == id);
    app.touch("Delete", 0.0);
    app.until("gone", || app.pictures().len() == 2);
    // the photos the person picked are as they were, and the plugin keeps no copies
    assert!(app.dir.join("0.png").is_file());
    let copies = app.dir.join("plugins").join(&app.id).join("data/picked");
    assert!(std::fs::read_dir(copies).map_or(0, |d| d.count()) == 0);
    // a tap on one, then the whole undone to nothing
    while app.s.undo().is_some() {}
    assert!(app.pictures().is_empty());
}

/// A set as Krita lays one out: pictures of `size` pixels and the list's text.
fn krf(path: &Path, list: &str, pictures: &[(&str, Vec<u8>)]) {
    let mut zip = procraft_engine::zip::ZipWriter::new();
    zip.add_ready("mimetype", procraft_engine::zip::Ready::of(b"application/x-krita-reference-images", false));
    zip.add("reference_images.xml", list.as_bytes());
    for (name, bytes) in pictures {
        zip.add(name, bytes);
    }
    std::fs::write(path, zip.finish()).unwrap();
}

#[test]
fn a_set_krita_saved_is_loaded_where_it_says_and_one_saved_here_comes_back_the_same() {
    let Some(app) = App::new("krf") else { return };
    app.open();
    let set = app.dir.join("board.krf");
    // (points: on a canvas of 144 dpi, 2 pixels each)
    let list = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE referenceimages>
<referenceimages>
 <referenceimage src="reference_images/0.png" width="20" height="10" keepAspectRatio="true" transform="translate(-30, 5)"
  opacity="1" saturation="1" cropLeft="0" cropTop="0" cropWidth="1" cropHeight="1"/>
 <referenceimage src="file:///home/jane/cat.jpg" width="10" height="10" transform=""/>
 <referenceimage src="reference_images/1.png" width="10" height="10" keepAspectRatio="false" transform="matrix(0 2 -2 0 60 10)"
  opacity="0.5" saturation="0.25" cropLeft="0.25" cropTop="0" cropWidth="0.5" cropHeight="1"/>
</referenceimages>"#;
    krf(&set, list, &[("reference_images/0.png", png(40, 20, RED)), ("reference_images/1.png", png(80, 80, BLUE))]);
    app.touch("Picture set (.krf)", 0.0);
    let pick = app.answer(vec![set]);
    assert_eq!((pick.accept.as_slice(), pick.many), (&[".krf".to_owned()][..], false));
    app.until("both", || app.pictures().len() == 2 && (app.pictures()[1].opacity - 0.5).abs() < 1e-3);
    let loaded = app.pictures();
    // 20 points = 40 pixels across for 40 of its own
    assert!(near(loaded[0].place, [1.0, 0.0, 0.0, 1.0, -60.0, 10.0]), "{:?}", loaded[0]);
    // 10 points = 20 pixels for 80 of its own, twice as big and turned
    assert!(near(loaded[1].place, [0.0, 0.5, -0.5, 0.0, 120.0, 20.0]), "{:?}", loaded[1]);
    assert_eq!((loaded[1].saturation, loaded[1].crop, loaded[1].keep_shape), (0.25, [0.25, 0.0, 0.5, 1.0], false));
    assert!(loaded[0].keep_shape && loaded[0].opacity == 1.0);
    // and they show there
    let px = window(&app.s);
    let to = app.s.shared.lock().view.unwrap().to_screen();
    let spot = to.apply(Vec2::new(-40.0, 20.0));
    if spot.x > 0.0 {
        assert_eq!(super::at(&px, spot.x as u32, spot.y as u32), RED);
    }

    // saved: handed to the system's saver whole
    app.until("the panel as it is", || app.row("Show the pictures").is_some());
    app.touch("Picture set (.krf)", 1.0);
    app.until("the saver", || !app.platform.saves.lock().unwrap().is_empty());
    let (request, path, name) = app.platform.saves.lock().unwrap().remove(0);
    assert_eq!(name, "References.krf");
    let ours = app.dir.join("ours.krf");
    std::fs::copy(&path, &ours).unwrap();
    app.plugins.file_saved(app.id.clone(), request, true);
    let bytes = std::fs::read(&ours).unwrap();
    let zip = procraft_engine::zip::ZipReader::new(&bytes).unwrap();
    let names: Vec<&str> = zip.names().collect();
    assert_eq!(names, ["mimetype", "reference_images.xml", "reference_images/0.png", "reference_images/1.png"]);
    // the first thing in the file, as it is: what tells the kind of a file that is a zip
    assert_eq!(&bytes[30..38], b"mimetype");
    assert_eq!(&bytes[38..74], b"application/x-krita-reference-images");
    app.until("the plugin's own copy gone", || !Path::new(&path).exists());

    // all taken away, and that set loaded
    app.touch("Delete", 1.0);
    app.until("none", || app.pictures().is_empty());
    app.touch("Picture set (.krf)", 0.0);
    app.answer(vec![ours]);
    app.until("both again", || app.pictures().len() == 2 && (app.pictures()[1].opacity - 0.5).abs() < 1e-3);
    for (a, b) in app.pictures().iter().zip(&loaded) {
        assert!(near(a.place, b.place), "{a:?} {b:?}");
        let rest = |p: &BoardPicture| (p.file, p.size, p.opacity, p.saturation, p.crop, p.keep_shape);
        assert_eq!(rest(a), rest(b));
    }
    // something else isn't one
    let not = app.dir.join("not.krf");
    std::fs::write(&not, b"not a set").unwrap();
    app.touch("Picture set (.krf)", 0.0);
    app.answer(vec![not]);
    app.until("it says so", || {
        app.plugins.hooks().take_said().is_some_and(|n| n.contains("isn't a set of reference pictures"))
    });
    assert_eq!(app.pictures().len(), 2);
}
