//! The pictures laid round the canvas, from a plugin's calls to the window: added, changed, arranged
//! by touch, undone, saved and opened again, and never part of the artwork.

#[path = "krita_tests.rs"]
mod krita;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use procraft_gpu::wgpu;
use serde_json::{Value, json};

use super::*;
use crate::plugin_api::{base64, call};
use crate::plugin_host::HostState;
use crate::plugins::{PickedFile, Plugins};
use crate::tests::{pixel, sample, session};
use crate::touch::TouchCommand;
use crate::{PointerKind, ToolKind};

/// The window a test's canvas (100 x 100) shows in, twice as big and with room round it.
const WINDOW: u32 = 400;

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

/// A picture of one colour as a PNG.
fn png(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
    crate::project::png_of(width, height, &rgba.repeat((width * height) as usize)).unwrap()
}

/// A folder of a test's own, empty.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("procraft-board-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A session with a plugin running, whose calls a test makes.
struct Stage {
    s: Arc<CanvasSession>,
    plugins: Arc<Plugins>,
    host: Arc<crate::plugin_host::HostShared>,
    store: PathBuf,
}

impl Stage {
    fn new(name: &str) -> Option<Stage> {
        Some(Stage::of(session(100, WINDOW)?, name))
    }

    fn of(s: Arc<CanvasSession>, name: &str) -> Stage {
        // a window pixel to a point, so what is taken by hand is as far off as the tests say
        s.set_display_scale(1.0);
        // twice as big, 100 window pixels round it
        s.shared.lock().view = Some(procraft_engine::view::View::from_affine(Affine {
            a: 2.0,
            b: 0.0,
            c: 0.0,
            d: 2.0,
            e: 100.0,
            f: 100.0,
        }));
        let store = folder(&format!("{name}-store"));
        let plugins = Plugins::with_store(store.to_string_lossy().into_owned());
        let host = crate::plugin_host::HostShared::new(
            "jane.refs".into(),
            "1.0.0".into(),
            Some(store.clone()),
            Arc::downgrade(&plugins),
            Default::default(),
        );
        plugins.hooks().put_on_v2(Arc::clone(&host));
        s.use_plugins(Arc::clone(&plugins));
        Stage { s, plugins, host, store }
    }

    /// The plugin's calls in one message.
    fn message(&self, calls: impl FnOnce(&mut HostState)) {
        let mut state = crate::plugin_host::tests::state_of(Arc::clone(&self.host));
        calls(&mut state);
        drop(state);
        // (the app takes the plugins up again as what they hold changes)
        self.s.use_plugins(Arc::clone(&self.plugins));
    }

    /// One call, a message of its own.
    fn call(&self, method: &str, args: Value) -> Value {
        let mut answer = Value::Null;
        self.message(|state| answer = call(state, method, args).unwrap_or_else(|e| e.to_json()));
        answer
    }

    fn show(&self) {
        self.call("app.hold", json!({ "key": "pictures.shown", "value": true }));
    }

    /// A picture of one colour laid with its top left corner at `at`, canvas pixels.
    fn lay(&self, size: [u32; 2], rgba: [u8; 4], at: [f32; 2]) -> u64 {
        let args = json!({ "data": base64(&png(size[0], size[1], rgba)), "matrix": [1, 0, 0, 1, at[0], at[1]] });
        self.call("pictures.add", args)["id"].as_u64().expect("it is added")
    }

    fn list(&self) -> Vec<Value> {
        self.call("pictures.list", Value::Null)["pictures"].as_array().cloned().unwrap()
    }

    fn place(&self, id: u64) -> [f32; 6] {
        self.s.board_pictures().0.iter().find(|p| p.id == id).expect("there").place
    }

    fn told(&self) -> Vec<Value> {
        self.host.take_waiting().into_iter().filter(|m| m["type"] == "pictures").collect()
    }

    fn window(&self) -> Vec<u8> {
        window(&self.s)
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        self.host.stop();
        let _ = std::fs::remove_dir_all(&self.store);
    }
}

/// Something to draw a window's worth of pixels into.
fn screen(gpu: &Gpu) -> wgpu::Texture {
    gpu.texture(&wgpu::TextureDescriptor {
        label: Some("window"),
        size: wgpu::Extent3d { width: WINDOW, height: WINDOW, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

/// What a second display shows: the canvas fitted in it.
fn second_display(s: &CanvasSession) -> Vec<u8> {
    let gpu = s.shared.lock().gpu.clone().unwrap();
    let texture = screen(&gpu);
    let view = texture.create_view(&Default::default());
    s.shared.lock().draw_fitted(&view, wgpu::TextureFormat::Rgba8Unorm, (WINDOW, WINDOW), Profile::Srgb);
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
    procraft_gpu::read_texture(&gpu, &texture, WINDOW, WINDOW).unwrap()
}

/// The window as it shows, once every picture has been read.
fn window(s: &CanvasSession) -> Vec<u8> {
    let gpu = s.shared.lock().gpu.clone().unwrap();
    let texture = screen(&gpu);
    let view = texture.create_view(&Default::default());
    let started = Instant::now();
    loop {
        let mut st = s.shared.lock();
        st.draw_frame(&view, wgpu::TextureFormat::Rgba8Unorm, (WINDOW, WINDOW), Profile::Srgb, started);
        if st.board.reading.is_none() {
            break;
        }
        assert!(st.frame_due.is_some(), "another frame is to come for the next");
        drop(st);
        assert!(started.elapsed() < Duration::from_secs(20), "the pictures never came");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
    procraft_gpu::read_texture(&gpu, &texture, WINDOW, WINDOW).unwrap()
}

fn at(px: &[u8], x: u32, y: u32) -> [u8; 4] {
    let i = ((y * WINDOW + x) * 4) as usize;
    px[i..i + 4].try_into().unwrap()
}

#[test]
fn twenty_pictures_fit_a_small_phone_and_the_usual_ones_are_held_whole() {
    let total = |sizes: &[(u32, u32)], halved: &[u32]| -> u64 {
        sizes.iter().zip(halved).map(|(&(w, h), n)| board_texture_bytes(w >> n, h >> n)).sum()
    };
    // a phone of 4 GB lets the layers take 1 GB: the pictures 128 MB
    let budget = board_budget(1 << 30);
    assert_eq!(budget, 128 << 20);
    let biggest = vec![(MOST_SIDE, MOST_SIDE); 20];
    let halved = halvings(&biggest, budget);
    println!("20 of {MOST_SIDE} x {MOST_SIDE} on a 4 GB phone: {} MB", total(&biggest, &halved) >> 20);
    assert!(total(&biggest, &halved) <= budget);
    assert!(halved.iter().all(|n| *n <= 1), "none under 1024 across: {halved:?}");
    // a mood board of pictures off the web: whole
    let usual = vec![(1000, 1000); 20];
    println!("20 of 1000 x 1000: {} MB", total(&usual, &halvings(&usual, budget)) >> 20);
    assert!(halvings(&usual, budget).iter().all(|n| *n == 0));
    // one big one among them gives way first
    let mixed = [vec![(2048, 2048)], vec![(1000, 1000); 22]].concat();
    let halved = halvings(&mixed, budget);
    assert!(halved[0] > 0 && halved[1..].iter().all(|n| *n == 0), "{halved:?}");
    // nothing says what the device has: a desktop's
    assert_eq!(board_budget(0), 256 << 20);
    assert_eq!(board_budget(64 << 20), BUDGET_LEAST);
    // however little there is, each stays something
    assert!(halvings(&[(4, 4), (2048, 1)], 1).iter().all(|n| *n <= 4));
    assert!(halvings(&[], budget).is_empty());
}

#[test]
fn a_picture_is_kept_as_it_came_unless_it_is_too_big_or_in_other_colours() {
    let small = png(60, 30, RED);
    let k = kept(small.clone()).unwrap();
    assert_eq!((k.bytes.as_slice(), k.size), (small.as_slice(), [60.0, 30.0]));
    // the same again is the same file
    assert_eq!(kept(small).unwrap().file, k.file);
    // a photo past the most: made smaller, its size remembered; with nothing see-through a JPEG
    let k = kept(png(3000, 1500, [200, 120, 40, 255])).unwrap();
    assert_eq!(k.size, [3000.0, 1500.0]);
    let made = decoded(&k.bytes, MOST_SIDE).unwrap();
    assert_eq!((made.width, made.height), (2048, 1024));
    assert!(k.bytes.starts_with(&[0xFF, 0xD8]) && made.rgba[0].abs_diff(200) < 4, "{:?}", &made.rgba[..4]);
    // a see-through one stays so
    let k = kept(png(3000, 1500, [200, 120, 40, 128])).unwrap();
    assert!(k.bytes.starts_with(b"\x89PNG") && decoded(&k.bytes, MOST_SIDE).unwrap().rgba[3] == 128);
    // colours of another profile come in as sRGB's: Display P3's red is past sRGB's
    let mut doc = Document::new(8, 8);
    doc.change_profile(Profile::DisplayP3);
    let image = crate::ThumbnailImage { width: 8, height: 8, rgba: [200, 100, 50, 255].repeat(64) };
    let k = kept(crate::picture_png(&image, &doc.picture_icc()).unwrap()).unwrap();
    let want = Profile::DisplayP3.convert([200.0 / 255.0, 100.0 / 255.0, 50.0 / 255.0], Profile::Srgb);
    let got = decoded(&k.bytes, MOST_SIDE).unwrap();
    assert!(got.as_it_is, "nothing left to turn");
    for (c, want) in want.iter().enumerate() {
        assert!((f32::from(got.rgba[c]) - want * 255.0).abs() < 4.0, "{:?} {want}", &got.rgba[..4]);
    }
    assert!(kept(b"not a picture".to_vec()).is_none());
}

#[test]
fn pictures_show_round_the_canvas_only_while_a_plugin_holds_them_shown_and_are_never_the_artwork_s() {
    let Some(stage) = Stage::new("show") else { return };
    let s = &stage.s;
    let before = s.copy_canvas().unwrap().rgba;
    let id = stage.lay([40, 40], RED, [-20.0, 30.0]);
    // nothing holds them shown: the window is as it was
    let grey = at(&stage.window(), 80, 200);
    assert_ne!(grey, RED);
    stage.show();
    let px = stage.window();
    assert_eq!((at(&px, 80, 200), at(&px, 120, 200)), (RED, RED), "round the canvas and over it");
    assert_eq!((at(&px, 160, 200), at(&px, 80, 120)), (WHITE, grey), "beside it");
    // no part of the canvas's pixels, its thumbnail, its layers or a copy of it
    assert_eq!(pixel(s, 5, 50), WHITE);
    assert_eq!(s.copy_canvas().unwrap().rgba, before);
    assert!(s.canvas_thumbnail(50).unwrap().rgba.as_chunks::<4>().0.iter().all(|p| *p == WHITE));
    assert_eq!(s.layers().len(), 1);
    let listed = stage.list();
    assert_eq!((listed.len(), &listed[0]["size"]), (1, &json!([40.0, 40.0])));
    // half seen and grey, through the plugin
    stage.call("pictures.set", json!({ "id": id, "opacity": 0.5, "saturation": 0 }));
    let [r, g, b, _] = at(&stage.window(), 120, 200);
    assert!(r == g && g == b && (165..180).contains(&r), "{r} {g} {b}");
    // let go of, they show no more and take no memory, and are still there
    stage.call("app.release", json!({ "key": "pictures.shown" }));
    assert_eq!(at(&stage.window(), 80, 200), grey);
    assert_eq!(s.shared.lock().board.texture_bytes(), 0);
    assert_eq!(stage.list().len(), 1);
}

/// What leaves the app has none of them, while the window shows one over most of the canvas: a PNG, the
/// kept artwork's thumbnail, the time-lapse's frame and a second display.
#[test]
fn an_export_the_gallery_s_thumbnail_the_time_lapse_and_a_second_display_have_none_of_them() {
    let Some(stage) = Stage::new("export") else { return };
    let s = &stage.s;
    let dir = folder("export-artwork");
    stage.show();
    stage.lay([80, 80], RED, [10.0, 10.0]);
    assert_eq!(at(&stage.window(), 200, 200), RED, "the window shows it");
    let white = |rgba: &[u8], what: &str| {
        assert!(!rgba.is_empty(), "{what}: nothing read");
        let red = rgba.as_chunks::<4>().0.iter().filter(|p| p[1] < 240 || p[2] < 240).count();
        assert_eq!(red, 0, "{what} has the picture in it");
    };
    let file = dir.join("out.png");
    s.export_png(file.to_string_lossy().into_owned()).unwrap();
    white(&decoded(&std::fs::read(&file).unwrap(), MOST_SIDE).unwrap().rgba, "a PNG");
    let artwork = dir.join("artwork").to_string_lossy().into_owned();
    s.save(artwork.clone()).unwrap();
    let thumbnail = std::fs::read(dir.join("artwork").join("thumbnail.png")).unwrap();
    white(&decoded(&thumbnail, MOST_SIDE).unwrap().rgba, "the gallery's thumbnail");
    let lapse = crate::TimeLapse::new(artwork);
    assert!(s.record_time_lapse(Arc::clone(&lapse)));
    // (taken with the window's next frame, which has the picture over it, and kept after)
    assert_eq!(at(&stage.window(), 200, 200), RED);
    s.keep_time_lapse();
    white(&lapse.frame(0).expect("a frame").rgba, "the time-lapse");
    // a second display's window, the canvas fitted in it
    white(&second_display(s), "a second display");
    assert_eq!(at(&stage.window(), 200, 200), RED, "and the window still shows it");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_stroke_over_a_picture_paints_the_canvas_under_it() {
    let Some(stage) = Stage::new("stroke") else { return };
    let s = &stage.s;
    stage.show();
    stage.lay([40, 40], RED, [30.0, 30.0]);
    let _ = stage.window();
    s.set_color(0.0, 0.0, 1.0);
    s.set_brush_size(1.0);
    s.touch_down(1, PointerKind::Stylus, vec![sample(150.0, 200.0, 0.0)]);
    for i in 1..10 {
        s.touch_move(1, vec![sample(150.0 + i as f32 * 10.0, 200.0, f64::from(i) * 8.0)]);
    }
    s.touch_up(1, vec![sample(250.0, 200.0, 90.0)]);
    let [r, _, b, _] = pixel(s, 50, 50);
    assert!(b > 200 && r < 100, "the canvas is painted under the picture: {r} {b}");
    assert_eq!(at(&stage.window(), 200, 200), RED, "the picture over it");
}

#[test]
fn each_change_is_undone_as_any_step_and_a_slider_s_run_is_one() {
    let Some(stage) = Stage::new("undo") else { return };
    let s = &stage.s;
    let id = stage.lay([10, 10], RED, [0.0, 0.0]);
    let opacity = || stage.list().first().map(|p| p["opacity"].as_f64().unwrap());
    for step in 1..=9 {
        stage.call("pictures.set", json!({ "id": id, "opacity": 1.0 - f64::from(step) / 10.0 }));
    }
    assert!((opacity().unwrap() - 0.1).abs() < 1e-6);
    // another slider is another step, and so is the first again
    stage.call("pictures.set", json!({ "id": id, "saturation": 0.5 }));
    stage.call("pictures.set", json!({ "id": id, "opacity": 0.9 }));
    assert_eq!(s.undo().as_deref(), Some("change pictures"));
    assert!((opacity().unwrap() - 0.1).abs() < 1e-6);
    assert_eq!(s.undo().as_deref(), Some("change pictures"));
    assert_eq!(s.undo().as_deref(), Some("change pictures"));
    assert_eq!(opacity(), Some(1.0), "the whole run back at once");
    assert_eq!(s.undo().as_deref(), Some("add picture"));
    assert_eq!(opacity(), None);
    s.redo();
    s.redo();
    assert!((opacity().unwrap() - 0.1).abs() < 1e-6);
    // a run that was undone isn't gone on with
    s.undo();
    stage.call("pictures.set", json!({ "id": id, "opacity": 0.3 }));
    s.undo();
    assert_eq!(opacity(), Some(1.0));
    // a stroke between ends one too
    stage.call("pictures.set", json!({ "id": id, "opacity": 0.5 }));
    let layer = s.shared.lock().doc.current().0;
    assert!(s.fill_layer(layer));
    stage.call("pictures.set", json!({ "id": id, "opacity": 0.4 }));
    s.undo();
    assert_eq!(opacity(), Some(0.5));
    // deleted and brought back, its pixels with it
    stage.show();
    stage.call("pictures.set", json!({ "id": id, "opacity": 1, "saturation": 1, "matrix": [1, 0, 0, 1, -20, 0] }));
    stage.call("pictures.remove", json!({ "ids": [id] }));
    assert!(stage.list().is_empty());
    assert_ne!(at(&stage.window(), 65, 110), RED);
    assert_eq!(s.undo().as_deref(), Some("delete pictures"));
    assert_eq!(at(&stage.window(), 65, 110), RED);
}

#[test]
fn what_one_message_adds_and_places_is_one_step_called_adding() {
    let Some(stage) = Stage::new("add") else { return };
    stage.message(|state| {
        for i in 0..3 {
            let added = call(state, "pictures.add", json!({ "data": base64(&png(10 + i, 10, RED)), "more": i > 0 }));
            let id = added.unwrap()["id"].as_u64().unwrap();
            call(state, "pictures.set", json!({ "id": id, "matrix": [1, 0, 0, 1, 200 * i, 0] })).unwrap();
        }
    });
    let (pictures, picked) = stage.s.board_pictures();
    assert_eq!((pictures.len(), picked.len()), (3, 3), "each picked");
    // and what is set next is another
    stage.call("pictures.set", json!({ "ids": picked, "matrix": [1, 0, 0, 1, 5, 5] }));
    assert_eq!(stage.s.undo().as_deref(), Some("move pictures"));
    assert_eq!(stage.place(picked[2]), [1.0, 0.0, 0.0, 1.0, 400.0, 0.0]);
    assert_eq!(stage.s.undo().as_deref(), Some("add picture"));
    assert!(stage.s.board_pictures().0.is_empty());
}

#[test]
fn the_order_is_changed_a_step_or_all_the_way() {
    let Some(stage) = Stage::new("order") else { return };
    let ids: Vec<u64> = (0..4).map(|i| stage.lay([10 + i, 10], RED, [0.0, 0.0])).collect();
    let order = |ids_moved: &[usize], to: &str| -> Vec<usize> {
        let moved: Vec<u64> = ids_moved.iter().map(|i| ids[*i]).collect();
        stage.call("pictures.order", json!({ "ids": moved, "to": to }));
        let now = stage.s.board_pictures().0;
        now.iter().map(|p| ids.iter().position(|id| *id == p.id).unwrap()).collect()
    };
    assert_eq!(order(&[0], "forward"), [1, 0, 2, 3]);
    assert_eq!(order(&[0], "front"), [1, 2, 3, 0]);
    assert_eq!(order(&[0, 3], "forward"), [1, 2, 3, 0], "those on top stay");
    assert_eq!(order(&[2, 0], "back"), [2, 0, 1, 3]);
    assert_eq!(order(&[1, 3], "backward"), [2, 1, 3, 0]);
    assert_eq!(order(&[2], "backward"), [2, 1, 3, 0]);
}

#[test]
fn they_are_saved_beside_the_layers_and_come_back_with_no_plugin_to_show_them() {
    let Some(stage) = Stage::new("save") else { return };
    let dir = folder("artwork");
    let path = dir.to_string_lossy().into_owned();
    let (a, b) = (stage.lay([40, 40], RED, [-60.0, 0.0]), stage.lay([20, 20], BLUE, [120.0, 50.0]));
    stage.call("pictures.set", json!({ "id": a, "opacity": 0.5, "crop": [0, 0, 0.5, 1] }));
    stage.call("pictures.remove", json!({ "id": b }));
    let kept = stage.s.board_pictures().0;
    stage.s.save(path.clone()).unwrap();
    let files = |dir: &Path| -> usize {
        let layers = std::fs::read_dir(dir.join("layers")).unwrap().flatten();
        layers.filter(|e| e.path().extension().is_some_and(|x| x == PICTURE)).count()
    };
    assert_eq!(files(&dir), 2, "the one deleted too: undo can bring it back");
    // their bytes are the folder's now
    assert!(stage.s.shared.lock().board.files.values().all(|h| matches!(h, Held::File(_))));
    // opened with no plugin: kept, not shown, and saved again as they are
    let opened = CanvasSession::open(path.clone()).unwrap();
    assert_eq!(opened.board_pictures().0, kept);
    opened.set_name("Again".into());
    opened.save(path.clone()).unwrap();
    assert_eq!(files(&dir), 2);
    drop(opened);
    // opened with it on again, on a screen: shown as they were, and the delete undone
    let opened = CanvasSession::open(path.clone()).unwrap();
    {
        let mut st = opened.shared.lock();
        st.window_size = (WINDOW, WINDOW);
        st.gpu = stage.s.shared.lock().gpu.clone();
        st.ensure_canvas();
    }
    let again = Stage::of(opened, "save-again");
    again.show();
    let px = again.window();
    let [r, g, _, _] = at(&px, 10, 140);
    assert!(r > g + 60, "half seen: {r} {g}");
    assert_ne!(at(&px, 360, 220), BLUE);
    assert_eq!(again.s.undo().as_deref(), Some("delete pictures"));
    assert_eq!(at(&again.window(), 360, 220), BLUE, "its file was still there");
    // once nothing names it, its file goes with the next save
    again.call("pictures.remove", json!({ "id": b }));
    {
        let mut st = again.s.shared.lock();
        st.flush();
        st.canvas.as_mut().unwrap().forget_history();
        st.revision += 1;
    }
    again.s.save(path).unwrap();
    assert_eq!(files(&dir), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_artwork_whose_picture_file_is_gone_opens_without_it_and_one_older_has_none() {
    let Some(stage) = Stage::new("gone") else { return };
    let dir = folder("gone-artwork");
    let path = dir.to_string_lossy().into_owned();
    stage.lay([40, 40], RED, [-60.0, 0.0]);
    stage.s.save(path.clone()).unwrap();
    for entry in std::fs::read_dir(dir.join("layers")).unwrap().flatten() {
        if entry.path().extension().is_some_and(|x| x == PICTURE) {
            std::fs::write(entry.path(), b"spoilt").unwrap();
        }
    }
    let opened = CanvasSession::open(path.clone()).unwrap();
    {
        let mut st = opened.shared.lock();
        (st.window_size, st.gpu) = ((WINDOW, WINDOW), stage.s.shared.lock().gpu.clone());
        st.ensure_canvas();
    }
    let again = Stage::of(opened, "gone-again");
    again.show();
    assert_ne!(at(&again.window(), 10, 140), RED);
    assert_eq!(again.list().len(), 1, "listed, to be taken away");
    again.s.save(path.clone()).unwrap();
    // a list that can't be read costs the list, never the artwork
    let json = std::fs::read_to_string(dir.join("artwork.json")).unwrap();
    std::fs::write(dir.join("artwork.json"), json.replacen("\"board\":[", "\"board\":[7,", 1)).unwrap();
    assert_eq!(CanvasSession::open(path.clone()).unwrap().board_pictures().0.len(), 1);
    let plain = CanvasSession::new(8, 8);
    plain.save(path).unwrap();
    let json = std::fs::read_to_string(dir.join("artwork.json")).unwrap();
    assert!(!json.contains("\"board\""), "an artwork without any is as it ever was");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_crop_and_a_flip_of_the_canvas_move_them_with_the_art() {
    let Some(stage) = Stage::new("crop") else { return };
    let s = &stage.s;
    let id = stage.lay([10, 10], RED, [20.0, 30.0]);
    // cropped to its right part and down: what is left moves, and the picture with it
    assert!(s.crop_canvas(10.0, 5.0, 50.0, 50.0, 0.0, false, 0, 0));
    assert_eq!(stage.place(id), [1.0, 0.0, 0.0, 1.0, 10.0, 25.0]);
    s.undo();
    assert_eq!(stage.place(id), [1.0, 0.0, 0.0, 1.0, 20.0, 30.0]);
    // made twice as big: so is it
    assert!(s.crop_canvas(0.0, 0.0, 100.0, 100.0, 0.0, true, 200, 200));
    assert_eq!(stage.place(id), [2.0, 0.0, 0.0, 2.0, 40.0, 60.0]);
    s.undo();
    s.flip_canvas(true);
    assert_eq!(stage.place(id), [-1.0, 0.0, 0.0, 1.0, 80.0, 30.0]);
    assert_eq!(s.undo().as_deref(), Some("flip canvas horizontally"));
    assert_eq!(stage.place(id), [1.0, 0.0, 0.0, 1.0, 20.0, 30.0]);
}

#[test]
fn the_eyedropper_reads_the_art_unless_a_plugin_has_it_read_the_pictures() {
    let Some(stage) = Stage::new("pick") else { return };
    let s = &stage.s;
    stage.show();
    stage.lay([40, 40], RED, [-20.0, 30.0]);
    let _ = stage.window();
    let (over, beside) = ((120.0, 200.0), (80.0, 200.0));
    let pick = |(x, y): (f32, f32)| s.pick(x, y, 9).unwrap();
    assert_eq!((pick(over).rgb, pick(beside).rgb), (Some(0xFFFFFF), None));
    // the loupe shows what the window does either way
    assert_eq!(&pick(over).pixels[..4], &RED);
    stage.call("app.hold", json!({ "key": "eyedropper.pictures", "value": true }));
    assert_eq!((pick(over).rgb, pick(beside).rgb), (Some(0xFF0000), Some(0xFF0000)));
    assert_eq!(pick((160.0, 160.0)).rgb, Some(0xFFFFFF), "the art where none lies");
    stage.call("app.release", json!({ "key": "pictures.shown" }));
    assert_eq!(pick(over).rgb, Some(0xFFFFFF), "nor one that doesn't show");
}

/// A finger down at `from`, moved to `to` and lifted.
fn drag(s: &CanvasSession, from: (f32, f32), to: (f32, f32)) -> Vec<TouchCommand> {
    static CLOCK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
    let t = f64::from(CLOCK.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) * 5000.0;
    let mut out = s.touch_down(1, PointerKind::Finger, vec![sample(from.0, from.1, t)]);
    if from != to {
        for i in 1..=4 {
            let k = i as f32 / 4.0;
            let (x, y) = (from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k);
            out.extend(s.touch_move(1, vec![sample(x, y, t + f64::from(i) * 10.0)]));
        }
    }
    out.extend(s.touch_up(1, vec![sample(to.0, to.1, t + 60.0)]));
    out
}

#[test]
fn arranged_by_hand_a_tap_picks_a_drag_moves_the_nodes_scale_and_turn_and_the_plugin_is_told() {
    let Some(stage) = Stage::new("arrange") else { return };
    let s = &stage.s;
    stage.show();
    let (a, b) = (stage.lay([40, 40], RED, [10.0, 10.0]), stage.lay([40, 40], BLUE, [-45.0, 50.0]));
    assert_eq!(stage.call("pictures.arrange", json!({ "on": true })), json!({ "arranging": true }));
    assert!(s.arranging_pictures());
    stage.call("pictures.select", json!({ "ids": [] }));
    let _ = stage.told();
    // a tap on the red one (its middle at window 160, 160)
    assert!(!drag(s, (160.0, 160.0), (160.0, 160.0)).contains(&TouchCommand::PicturesArranged));
    assert_eq!(stage.told(), [json!({ "type": "pictures", "selected": [a], "arranging": true, "changed": false })]);
    // tapped while a plugin's step is open: told once it ends
    let step = s.plugin_step();
    drag(s, (290.0, 100.0), (290.0, 100.0));
    assert!(stage.told().is_empty());
    drop(step);
    assert_eq!(stage.told().last().expect("told")["selected"], json!([]));
    let step = s.plugin_step();
    drag(s, (160.0, 160.0), (160.0, 160.0));
    drop(step);
    assert_eq!(stage.told().last().expect("told")["selected"], json!([a]));
    // its box shows on the window
    let px = stage.window();
    assert!(at(&px, 120, 160)[2] > 200 && at(&px, 120, 160)[0] < 90, "{:?}", at(&px, 120, 160));
    // dragged by 20 window pixels: 10 canvas ones
    assert!(drag(s, (160.0, 160.0), (180.0, 170.0)).contains(&TouchCommand::PicturesArranged));
    assert_eq!(stage.place(a), [1.0, 0.0, 0.0, 1.0, 20.0, 15.0]);
    assert_eq!(stage.told().last().unwrap()["changed"], true);
    assert_eq!(s.undo().as_deref(), Some("move pictures"));
    assert_eq!(stage.place(a), [1.0, 0.0, 0.0, 1.0, 10.0, 10.0]);
    assert_eq!(stage.told().last().unwrap()["changed"], true, "undone, told too");
    // its bottom right corner (window 200, 200) dragged twice as far from the other
    drag(s, (200.0, 200.0), (280.0, 280.0));
    let place = stage.place(a);
    assert!((place[0] - 2.0).abs() < 0.02 && place[4..] == [10.0, 10.0], "{place:?}");
    s.undo();
    // the turning node, above its top: a quarter round
    drag(s, (160.0, 120.0 - 30.0), (160.0 + 70.0, 160.0));
    let place = stage.place(a);
    assert!((place[1] - 1.0).abs() < 1e-3 && place[0].abs() < 1e-3, "{place:?}");
    s.undo();
    // the other taken and moved in one drag, picked by it
    drag(s, (50.0, 240.0), (70.0, 240.0));
    assert_eq!((stage.place(b)[4], s.board_pictures().1), (-35.0, vec![b]));
    // nothing painted by any of it
    assert_eq!(pixel(s, 30, 30), WHITE);
    // a tap where nothing lies leaves none picked; a drag there moves the canvas
    drag(s, (350.0, 350.0), (350.0, 350.0));
    assert!(s.board_pictures().1.is_empty());
    let view = s.shared.lock().view.unwrap().to_screen();
    let out = drag(s, (350.0, 350.0), (310.0, 330.0));
    assert!(out.contains(&TouchCommand::ViewMoved) && !out.contains(&TouchCommand::PicturesArranged));
    let now = s.shared.lock().view.unwrap().to_screen();
    assert!((now.e - view.e + 40.0).abs() < 12.0 && now.a == view.a, "{now:?}");
}

#[test]
fn several_are_picked_and_one_is_cropped_by_hand() {
    let Some(stage) = Stage::new("several") else { return };
    let s = &stage.s;
    stage.show();
    let (a, b) = (stage.lay([40, 40], RED, [10.0, 10.0]), stage.lay([40, 40], BLUE, [55.0, 10.0]));
    stage.call("pictures.select", json!({ "ids": [a] }));
    stage.call("pictures.arrange", json!({ "on": true, "several": true }));
    drag(s, (250.0, 160.0), (250.0, 160.0));
    assert_eq!(s.board_pictures().1, [a, b]);
    drag(s, (250.0, 160.0), (250.0, 180.0));
    assert_eq!((stage.place(a)[5], stage.place(b)[5]), (20.0, 20.0), "both moved");
    s.undo();
    drag(s, (250.0, 160.0), (250.0, 160.0));
    assert_eq!(s.board_pictures().1, [a], "taken away again");
    // the modify button held does the same without the panel's switch
    stage.call("pictures.arrange", json!({ "on": true }));
    s.set_modify_held(true);
    drag(s, (250.0, 160.0), (250.0, 160.0));
    s.set_modify_held(false);
    assert_eq!(s.board_pictures().1, [a, b]);
    // cropping: the right side of one (window 200, 160) brought in by half; the rest is kept
    stage.call("pictures.select", json!({ "ids": [a] }));
    stage.call("pictures.arrange", json!({ "on": true, "crop": true }));
    drag(s, (200.0, 160.0), (160.0, 160.0));
    let crop = s.board_pictures().0[0].crop;
    assert!((crop[2] - 0.5).abs() < 0.01 && crop[0] == 0.0, "{crop:?}");
    assert_eq!(stage.place(a), [1.0, 0.0, 0.0, 1.0, 10.0, 10.0]);
    // what is cut off shows faintly while it is cropped, and not at all after
    let faint = at(&stage.window(), 180, 140);
    assert!(faint[0] == 255 && (150..240).contains(&faint[1]), "{faint:?}");
    stage.call("pictures.arrange", json!({ "on": false }));
    assert_eq!(at(&stage.window(), 180, 140), WHITE);
    assert_eq!(s.undo().as_deref(), Some("crop picture"));
    assert_eq!(at(&stage.window(), 180, 140), RED);
}

#[test]
fn off_a_touch_paints_as_ever_and_a_brush_chosen_turns_it_off() {
    let Some(stage) = Stage::new("off") else { return };
    let s = &stage.s;
    stage.show();
    let id = stage.lay([40, 40], RED, [30.0, 30.0]);
    s.set_color(0.0, 0.0, 1.0);
    s.set_brush_size(1.0);
    drag(s, (160.0, 200.0), (240.0, 200.0));
    assert!(pixel(s, 50, 50)[0] < 100, "a stroke over it paints");
    assert_eq!(stage.place(id)[4], 30.0);
    // arranging, two fingers move the canvas and what one had taken goes back
    stage.call("pictures.arrange", json!({ "on": true }));
    let _ = stage.told();
    s.touch_down(1, PointerKind::Finger, vec![sample(200.0, 200.0, 900_000.0)]);
    s.touch_move(1, vec![sample(240.0, 200.0, 900_020.0)]);
    assert_ne!(stage.place(id)[4], 30.0);
    s.touch_down(2, PointerKind::Finger, vec![sample(300.0, 200.0, 900_040.0)]);
    assert_eq!(stage.place(id)[4], 30.0);
    s.touch_cancel();
    // a brush chosen: it paints again, and the plugin is told
    s.set_tool(ToolKind::Erase);
    assert!(!s.arranging_pictures());
    assert_eq!(stage.told().last().unwrap()["arranging"], false);
    // its plugin gone, nothing is arranged for it
    stage.call("pictures.arrange", json!({ "on": true }));
    assert!(s.arranging_pictures());
    stage.host.stop();
    assert!(!s.arranging_pictures());
}

#[test]
fn the_layer_and_the_canvas_are_laid_as_pictures_and_saved_out_whole() {
    let Some(stage) = Stage::new("layer") else { return };
    let s = &stage.s;
    let layer = s.shared.lock().doc.current().0;
    assert_eq!(stage.call("pictures.add", json!({ "layer": layer }))["error"], "not_found", "nothing painted yet");
    s.set_color(0.0, 0.0, 1.0);
    s.set_brush_size(0.6);
    drag(s, (200.0, 200.0), (240.0, 200.0));
    let added = stage.call("pictures.add", json!({ "layer": layer }));
    let [w, h] = [0, 1].map(|i| added["size"][i].as_f64().unwrap());
    assert!(w < 100.0 && h < 100.0 && w > h, "what is painted alone: {added}");
    let canvas = stage.call("pictures.add", json!({ "canvas": true, "crop": [0.5, 0, 0.5, 1] }));
    assert_eq!(canvas["size"], json!([100.0, 100.0]));
    // in the middle of what shows, upright
    assert_eq!(stage.place(canvas["id"].as_u64().unwrap()), [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    assert_eq!(stage.call("pictures.save", json!({ "id": canvas["id"], "path": "out/0.png" })), json!({}));
    let saved = std::fs::read(stage.store.join("jane.refs/data/out/0.png")).unwrap();
    let saved = decoded(&saved, MOST_SIDE).unwrap();
    assert_eq!((saved.width, saved.height), (100, 100), "the crop leaves it whole");
    assert_eq!(stage.call("pictures.save", json!({ "id": 99, "path": "out/1.png" }))["error"], "not_found");
}

#[test]
fn a_picked_photo_is_laid_at_the_size_it_came_with_and_bad_calls_are_refused() {
    let Some(stage) = Stage::new("picked") else { return };
    let dir = folder("picked-from");
    std::fs::write(dir.join("a.png"), png(80, 40, RED)).unwrap();
    std::fs::write(dir.join("b.txt"), b"words").unwrap();
    let file = |name: &str, width: u32, height: u32| PickedFile {
        name: name.into(),
        path: dir.join(name).to_string_lossy().into_owned(),
        width,
        height,
    };
    stage.plugins.files_picked("jane.refs".into(), 4, vec![file("a.png", 8000, 4000), file("b.txt", 0, 0)]);
    let told = stage.host.take_waiting();
    let picked = told.iter().find(|m| m["type"] == "picked").unwrap();
    let path = |i: usize| picked["files"][i]["path"].as_str().unwrap().to_owned();
    assert_eq!((picked["files"][0]["width"].as_u64(), picked["files"][1].get("width")), (Some(8000), None));
    assert!(dir.join("a.png").is_file(), "the person's own file stays");
    let added = stage.call("pictures.add", json!({ "path": path(0) }));
    assert_eq!(added["size"], json!([8000.0, 4000.0]));
    assert_eq!(stage.call("pictures.add", json!({ "path": path(1) }))["error"], "bad_arguments");
    for (method, args, error) in [
        ("pictures.add", json!({}), "bad_arguments"),
        ("pictures.add", json!({ "path": "../out.png" }), "bad_arguments"),
        ("pictures.add", json!({ "path": "none.png" }), "not_found"),
        ("pictures.set", json!({ "ids": [1], "matrix": [0, 0, 0, 0, 0, 0] }), "bad_arguments"),
        ("pictures.set", json!({ "opacity": 1 }), "bad_arguments"),
        ("pictures.order", json!({ "ids": [], "to": "sideways" }), "bad_arguments"),
        ("pictures.explode", json!({}), "unknown_method"),
        ("view.show", json!({ "rect": [0, 0, 0, 5] }), "bad_arguments"),
    ] {
        assert_eq!(stage.call(method, args.clone())["error"], error, "{method} {args}");
    }
    // as many as an artwork may have, and no more
    let data = base64(&png(1, 1, RED));
    for _ in 1..procraft_engine::board::MOST_PICTURES {
        assert!(stage.call("pictures.add", json!({ "data": data }))["id"].is_u64());
    }
    assert_eq!(stage.call("pictures.add", json!({ "data": data }))["error"], "refused");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_view_moves_out_to_show_what_lies_round_the_canvas() {
    let Some(stage) = Stage::new("view") else { return };
    stage.call("view.show", json!({ "rect": [-100, 0, 400, 100] }));
    let st = stage.s.shared.lock();
    let to = st.view_motion.as_ref().expect("it settles there").to.to_screen();
    let (a, b) = (to.apply(Vec2::new(-100.0, 0.0)), to.apply(Vec2::new(300.0, 100.0)));
    let window = WINDOW as f32;
    assert!(a.x >= 0.0 && b.x <= window && a.x < 0.05 * window, "{a:?} {b:?}");
    assert!((a.y + b.y - window).abs() < 1.0, "in the middle: {a:?} {b:?}");
}

#[test]
fn a_lost_device_s_artwork_opened_again_keeps_what_the_plugin_holds() {
    let Some(stage) = Stage::new("over") else { return };
    stage.show();
    let id = stage.lay([10, 10], RED, [0.0, 0.0]);
    stage.call("pictures.arrange", json!({ "on": true }));
    let (mut old, mut new) = (std::mem::take(&mut stage.s.shared.lock().board), Board::default());
    new.take_over(&mut old);
    assert!(new.on && new.arranging.is_some() && new.picked == [id] && new.files.is_empty());
    new.take_files(&mut old);
    assert_eq!(new.files.len(), 1);
}

/// #564: a board picture only the undo history opened with an artwork names (one taken off the board
/// before it was saved) is kept by a save made while that history is still being read: the board
/// was told the files as the artwork opened, its history not waited for, so those only that names
/// are held from the folder it was opened from once a save wants them. Must fail with only the
/// files told as it opened held.
#[test]
fn a_save_keeps_a_picture_only_the_history_still_being_read_names() {
    let dir = std::env::temp_dir().join(format!("procraft-board-history-only-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("layers")).unwrap();
    for file in [1u64, 2] {
        std::fs::write(picture_path(&dir, file), b"picture").unwrap();
    }
    let mut board = Board::default();
    // as it opened: the document names 1
    board.opened(&dir, [1]);
    // saved once the history is read: it names 2 as well, and 3, which isn't there
    let kept: BTreeSet<u64> = board.for_save(&BTreeSet::from([1, 2, 3])).into_iter().map(|(file, _)| file).collect();
    assert_eq!(kept, BTreeSet::from([1, 2]));
    let _ = std::fs::remove_dir_all(&dir);
}
