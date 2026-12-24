use std::path::PathBuf;

use procraft_engine as engine;
use procraft_engine::document::{BlendMode, Layer};
use procraft_gpu::{Gpu, wgpu};

use super::super::empty_texture;
use super::*;

#[path = "../../../../engine/src/native/model/sample.rs"]
mod sample;

use sample::{Item, Package, SQUARES, painted, picture, squares};

const SIDE: u32 = 96;

/// A folder of the test's own, empty, taken away with it.
pub(in crate::scene3d) struct Folder(PathBuf);

impl Folder {
    pub(in crate::scene3d) fn new(name: &str) -> Folder {
        let dir = std::env::temp_dir().join(format!("procraft-3d-package-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Folder(dir)
    }

    pub(in crate::scene3d) fn at(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The squares' own images: each part's colour, roughness and metalness of one value all over.
fn model() -> Vec<u8> {
    let png = |v: u8| png_of(8, 8, &[v, v, v, 255].repeat(64)).unwrap();
    squares([[10, 20, 30].map(png), [40, 50, 60].map(png)])
}

fn opened(folder: &Folder, package: &Package) -> Result<Arc<CanvasSession>, MobileError> {
    let path = folder.at("squares.package");
    std::fs::write(&path, package.write()).unwrap();
    CanvasSession::open_package(path)
}

/// Texture set `part`'s layers in `channel` (0 colour, 1 roughness, 2 metalness) as they wait for
/// the GPU, bottom first: each with its pixels, none for one nothing waits for.
fn waiting(s: &CanvasSession, part: usize, channel: usize) -> Vec<(Layer, Option<Vec<u8>>)> {
    let mut guard = s.shared.lock();
    let st = &mut *guard;
    let scene = st.scene.as_mut().unwrap();
    let (doc, pending) = if channel == 0 && part == scene.current {
        (&st.doc, st.pending_pixels.clone())
    } else {
        let Some(set) = scene.slot(part, channel).unwrap().as_ref() else { return Vec::new() };
        (&set.doc, set.pending_with_fill())
    };
    let (w, h) = (doc.width(), doc.height());
    let pixels = |id: LayerId| pending.iter().find(|(at, _)| *at == id).map(|(_, l)| l.clone().pixels(w, h).unwrap());
    doc.layers().iter().map(|l| (l.clone(), pixels(l.id))).collect()
}

/// [`waiting`] of every set and channel, by the layers' ids and pixels.
fn everything(s: &CanvasSession) -> Vec<Vec<(LayerId, Option<Vec<u8>>)>> {
    let all = (0..2).flat_map(|part| (0..3).map(move |channel| (part, channel)));
    all.map(|(part, channel)| waiting(s, part, channel).into_iter().map(|(l, px)| (l.id, px)).collect()).collect()
}

fn alike(a: &[f32], b: &[f32]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4)
}

#[test]
fn a_3d_artworks_package_opens_with_its_texture_sets_layers_and_channels() {
    let folder = Folder::new("opens");
    let s = opened(&folder, &painted(model())).unwrap();
    assert_eq!(s.name(), "Squares");
    let about = s.artwork_info();
    assert_eq!((about.strokes, about.tracked_ms, about.author.as_str()), (12, 34_500, "Someone"));
    let info = s.model_info().unwrap();
    assert_eq!((info.texture_sets.as_slice(), info.texture_size), (&["left".to_owned(), "right".to_owned()][..], SIDE));

    // the right one, kept first in the package, by the name of its material; the chosen layer in it
    assert_eq!(s.texture_set(), 1);
    let colour = waiting(&s, 1, 0);
    let names: Vec<&str> = colour.iter().map(|(l, _)| l.name.as_str()).collect();
    assert_eq!(names, ["Base", "Shade", "Layer Mask", "Notes", "Above"]);
    let [(base, base_px), (shade, shade_px), (mask, mask_px), (notes, notes_px), (above, _)] = colour.as_slice() else {
        panic!()
    };
    assert_eq!((base.id, base.locked), (LayerId(1), true));
    assert_eq!((shade.blend, shade.opacity, shade.clipped, shade.alpha_lock), (BlendMode::Multiply, 0.75, true, true));
    assert_eq!((mask.kind, mask.parent), (LayerKind::Mask, Some(shade.id)));
    assert_eq!((notes.visible, notes.parent, above.kind), (false, Some(above.id), LayerKind::Group));
    assert_eq!(s.shared.lock().doc.current(), shade.id);
    let halves = |top: [u8; 4], bottom: [u8; 4]| picture(96, move |_, y| if y < 48 { top } else { bottom });
    assert!(base_px.as_ref() == Some(&halves([255, 0, 0, 255], [0, 0, 255, 255])), "the top row first");
    assert!(shade_px.as_ref() == Some(&picture(96, |x, _| if x < 48 { [0, 60, 0, 120] } else { [0; 4] })));
    assert!(mask_px.as_ref() == Some(&picture(96, |x, _| if x < 24 { [0, 0, 0, 255] } else { [255; 4] })));
    assert!(notes_px.as_ref().is_some_and(|px| px.iter().all(|v| *v == 0)));

    // its roughness and metalness: the same layers, each with its own picture and the mask
    let roughness = waiting(&s, 1, 1);
    assert!(roughness.iter().map(|(l, _)| l).eq(colour.iter().map(|(l, _)| l)));
    let ramp = |x: usize, _: usize| [(x * 2) as u8; 3];
    assert!(
        roughness[0].1
            == Some(picture(96, |x, y| {
                let [v, ..] = ramp(x, y);
                [v, v, v, 255]
            }))
    );
    assert!(roughness[1].1.is_none() && roughness[2].1 == *mask_px);
    assert!(waiting(&s, 1, 2)[0].1 == Some(halves([200, 200, 200, 255], [0; 4])));

    // the left one has a colour only: its roughness and metalness are the model's own images
    let left = waiting(&s, 0, 0);
    assert_eq!(left.len(), 1);
    assert!(left[0].1 == Some(picture(96, |_, _| [0, 200, 0, 255])));
    for (channel, v) in [(1, 20), (2, 30)] {
        assert!(waiting(&s, 0, channel)[0].1 == Some(picture(96, |_, _| [v, v, v, 255])), "{channel}");
    }
    let st = s.shared.lock();
    let maps = &st.scene.as_ref().unwrap().surface_maps;
    assert!(maps[1][0].as_deref() == Some(&picture(96, |_, _| [128, 128, 255, 255])));
    assert!(maps[0][0].is_none() && maps[1][1].is_none());
}

#[test]
fn a_3d_artworks_package_opens_lit_and_seen_as_it_was_left() {
    let folder = Folder::new("scene");
    let s = opened(&folder, &painted(model())).unwrap();
    assert_eq!(s.model_environment().as_deref(), Some("nightlife"));
    assert_eq!((s.model_exposure(), s.model_environment_shown(), s.paint_through()), (2.5, false, true));
    let lights = s.model_lights();
    let [white, blue] = lights.as_slice() else { panic!("{} lights", lights.len()) };
    assert!(alike(&[white.x, white.y, white.z, white.saturation, white.intensity], &[1.0, 2.0, 3.0, 0.0, 0.5]));
    assert!(alike(&[blue.x, blue.y, blue.z, blue.saturation, blue.intensity], &[-2.0, 0.5, 4.0, 1.0, 0.25]));
    assert!((hue_of(hue_color(blue.hue)) - 0.66).abs() < 0.01, "{}", blue.hue);
    assert_eq!((s.texture_sets_locked(), s.texture_sets_hidden()), (vec![true, false], vec![false, false]));
    assert_eq!((s.submeshes_locked(), s.submeshes_hidden()), (vec![false, true], vec![false, false]));
    // a quarter turn to the model's right: from +x, its right along -z (the model is 4 across, so
    // its lengths are the package's)
    let orbit = s.shared.lock().scene.as_ref().unwrap().orbit().unwrap();
    assert!(alike(&orbit.target, &[0.0, 0.0, -0.5]), "{:?}", orbit.target);
    assert!((orbit.distance - 6.0).abs() < 1e-4);
    assert!(alike(&orbit.right(), &[0.0, 0.0, -1.0]) && alike(&orbit.up(), &[0.0, 1.0, 0.0]));
    // and lit as seen from behind it
    assert_eq!(s.shared.lock().scene.as_ref().unwrap().light_turn, Some([0.0, 1.0, 0.0, 0.0]));
}

#[test]
fn a_3d_artworks_package_saves_as_an_artwork_and_opens_again_the_same() {
    let folder = Folder::new("saves");
    let s = opened(&folder, &painted(model())).unwrap();
    let before = everything(&s);
    s.save(folder.at("artwork")).unwrap();
    let again = CanvasSession::open(folder.at("artwork")).unwrap();
    assert_eq!((again.texture_set(), again.name()), (1, "Squares".to_owned()));
    let kept = |all: Vec<Vec<(LayerId, Option<Vec<u8>>)>>| -> Vec<Vec<(LayerId, Option<Vec<u8>>)>> {
        // (one with nothing on it may come back as clear pixels, or none)
        let some = |px: Option<Vec<u8>>| px.filter(|px| px.iter().any(|v| *v != 0));
        all.into_iter().map(|c| c.into_iter().map(|(id, px)| (id, some(px))).collect()).collect()
    };
    assert!(kept(everything(&again)) == kept(before.clone()));
    assert_eq!(again.model_environment().as_deref(), Some("nightlife"));
    assert_eq!(again.model_lights(), s.model_lights());

    // the other set painted on next, before anything is drawn, and saved twice: the two sets'
    // layers have the same ids, and neither's files are written as the other's
    again.choose_texture_set(0);
    again.save(folder.at("artwork")).unwrap();
    again.save(folder.at("artwork")).unwrap();
    let last = CanvasSession::open(folder.at("artwork")).unwrap();
    assert_eq!(last.texture_set(), 0);
    assert!(kept(everything(&last)) == kept(before));
}

#[test]
fn the_library_imports_a_3d_artworks_package_as_one() {
    let folder = Folder::new("import");
    let path = folder.at("squares.package");
    std::fs::write(&path, painted(model()).write()).unwrap();
    let dir = folder.0.join("artwork");
    let naming = craft_plugin_host::documents::Naming::Named("Mine");
    crate::folders::import_package(Path::new(&path), &dir, naming).unwrap();
    let s = CanvasSession::open(dir.to_string_lossy().into_owned()).unwrap();
    assert_eq!((s.name(), s.model_info().map(|m| m.texture_sets.len())), ("Mine".to_owned(), Some(2)));
}

#[test]
fn an_obj_with_its_files_opens_from_a_package() {
    let folder = Folder::new("obj");
    let png = |v: u8| png_of(8, 8, &[v, v, v, 255].repeat(64)).unwrap();
    let mtl = "newmtl left\nmap_Kd wood.png\nnewmtl right\nKd 0 1 0\n";
    let mut package = painted(Vec::new());
    package.extension = "obj";
    package.files = vec![
        ("Mesh/Mesh.obj", format!("mtllib squares.mtl\n{SQUARES}").into_bytes()),
        ("Mesh/squares.mtl", mtl.as_bytes().to_vec()),
        ("Mesh/wood.png", png(70)),
    ];
    // nothing painted on either: the left takes its image, the right its material's colour
    let bare = |name: &'static str| Item { name, ..Item::default() };
    package.sets[0].items = vec![bare("Upper"), bare("Lower")];
    package.sets[0].normal = None;
    package.sets[1].items = vec![bare("Only")];
    let s = opened(&folder, &package).unwrap();
    let left = waiting(&s, 0, 0);
    assert!(left[0].0.name == "Only" && left[0].1 == Some(picture(SIDE_NEW, |_, _| [70, 70, 70, 255])));
    let right = waiting(&s, 1, 0);
    assert_eq!(right.iter().map(|(l, _)| l.name.as_str()).collect::<Vec<_>>(), ["Lower", "Upper"]);
    assert!(right[0].1 == Some(picture(SIDE_NEW, |_, _| [0, 255, 0, 255])));
}

/// A new texture set's side.
const SIDE_NEW: usize = DEFAULT_TEXTURE_SIZE as usize;

#[test]
fn an_odd_3d_artworks_package_isnt_opened() {
    let folder = Folder::new("odd");
    let good = painted(model());
    let reason = |package: &Package| match opened(&folder, package) {
        Ok(_) => "opened".to_owned(),
        Err(e) => e.to_string(),
    };
    let not_a_model = Package { files: vec![("Mesh/Mesh.usdz", vec![1, 2, 3])], ..good.clone() };
    let missing = Package { files: Vec::new(), ..good.clone() };
    let endless = Package { endless: true, ..good.clone() };
    let damaged = Package { first_tile: Some(vec![7; 40]), ..good };
    for (package, what) in [(not_a_model, "model"), (missing, "file"), (endless, "file"), (damaged, "file")] {
        let said = reason(&package);
        assert!(said.contains(&format!("opening the {what}")), "{said}");
    }
}

#[test]
fn texture_sets_are_matched_by_name_and_then_in_order() {
    let part = |name: &str| Part { material: name.to_owned(), first: 0, count: 0 };
    let layer = empty_texture(1).layers().to_vec();
    let set = |names: &[&str]| PackedSet {
        names: names.iter().map(|n| (*n).to_owned()).collect(),
        side: 64,
        layers: layer.clone(),
        current: LayerId(1),
        images: Vec::new(),
        normal: None,
        occlusion: None,
        meshes: Vec::new(),
        hidden: false,
        locked: false,
    };
    let places = |parts: &[&str], sets: &[&[&str]]| {
        let parts: Vec<Part> = parts.iter().map(|n| part(n)).collect();
        sets_by_part(&parts, &sets.iter().map(|n| set(n)).collect::<Vec<_>>())
    };
    assert_eq!(places(&["a", "b"], &[&["b"], &["a"]]), [Some(1), Some(0)]);
    // renamed: by the model's name for it first
    assert_eq!(places(&["a", "b"], &[&["b", "a"], &["a", "b"]]), [Some(1), Some(0)]);
    assert_eq!(places(&["Gold_Foil", "b"], &[&["b"], &["Gold foil"]]), [Some(1), Some(0)]);
    // the ones left over in order, only when there are as many
    assert_eq!(places(&["a", "b", "c"], &[&["x"], &["b"], &["y"]]), [Some(0), Some(1), Some(2)]);
    assert_eq!(places(&["a", "b", "c"], &[&["x"], &["b"]]), [None, Some(1), None]);
}

#[test]
fn texture_sets_too_large_for_the_device_are_made_smaller() {
    let layer = empty_texture(1).layers().first().unwrap().clone();
    let set = |side: u32, layers: usize| PackedSet {
        names: Vec::new(),
        side,
        layers: vec![layer.clone(); layers],
        current: LayerId(1),
        images: Vec::new(),
        normal: None,
        occlusion: None,
        meshes: Vec::new(),
        hidden: false,
        locked: false,
    };
    let gib = 1u64 << 30;
    // three layers: twelve pictures of 64 MB with the finished ones
    assert_eq!(side_for(&[set(4096, 3)], gib), 4096);
    assert_eq!(side_for(&[set(4096, 3)], gib / 2), 2048);
    assert_eq!(side_for(&[set(4096, 3), set(1024, 9)], gib / 4), 1024);
    // never under the least for want of memory, never over what a texture set may be
    assert_eq!(side_for(&[set(4096, 200)], gib / 4), LEAST_FOR_MEMORY);
    assert_eq!(side_for(&[set(8192, 1)], 64 * gib), MOST_TEXTURE_SIZE);
    assert_eq!(side_for(&[set(512, 200)], gib / 4), 512);
    assert_eq!(side_for(&[], gib), DEFAULT_TEXTURE_SIZE);
}

#[test]
fn a_hue_is_found_along_the_hue_bar() {
    for i in 0..60 {
        let hue = i as f32 / 60.0;
        let got = hue_of(hue_color(along_hue_bar(hue)));
        let off = (got - hue).rem_euclid(1.0);
        assert!(off.min(1.0 - off) < 0.01, "{hue}: {got}");
    }
}

/// Gives `s` a GPU and a window `side` square; false if there is none here.
pub(in crate::scene3d) fn shown(s: &CanvasSession, side: u32) -> bool {
    let gpu = match Gpu::headless() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("skipped: {e}");
            return false;
        }
    };
    let mut st = s.shared.lock();
    st.window_size = (side, side);
    st.gpu = Some(gpu);
    st.ensure_canvas();
    true
}

pub(in crate::scene3d) fn look_from(s: &CanvasSession, orbit: Orbit) {
    let mut st = s.shared.lock();
    let scene = st.scene.as_mut().unwrap();
    scene.orbit = Some(orbit);
    if let Some(view) = scene.view.as_mut() {
        view.orbit = orbit;
    }
}

/// A frame of `s`'s model, `side` square (RGBA8).
pub(in crate::scene3d) fn frame(s: &CanvasSession, side: u32) -> Vec<u8> {
    let mut guard = s.shared.lock();
    let st = &mut *guard;
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = st.gpu.as_ref().unwrap().device.create_texture(&wgpu::TextureDescriptor {
        label: Some("test frame"),
        size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    // (what the first frame asks for, its environment and canvases, is there by the next)
    for _ in 0..3 {
        st.render_scene(&view, format, (side, side), None);
    }
    let gpu = st.gpu.as_ref().unwrap();
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
    procraft_gpu::read_texture(gpu, &target, side, side).unwrap()
}

#[test]
fn a_3d_artworks_package_shows_the_right_way_up_on_the_right_parts() {
    let folder = Folder::new("shows");
    let s = opened(&folder, &painted(model())).unwrap();
    if !shown(&s, 200) {
        return;
    }
    // square on from the front
    let front = {
        let st = s.shared.lock();
        Orbit::framing(&st.scene.as_ref().unwrap().mesh)
    };
    look_from(&s, front);
    let px = frame(&s, 200);
    let at = |x: usize, y: usize| <[u8; 3]>::try_from(&px[(y * 200 + x) * 4..][..3]).unwrap();
    // the model is 4 across, 8 off, 50 degrees: about 107 of the 200 pixels wide
    let most = |[r, g, b]: [u8; 3]| {
        if r > g && r > b {
            'r'
        } else if g > r && g > b {
            'g'
        } else {
            'b'
        }
    };
    let seen = [at(75, 90), at(75, 110), at(140, 90), at(140, 110)];
    assert_eq!(seen.map(most), ['g', 'g', 'r', 'b'], "{seen:?}");
}

#[test]
fn saving_a_model_reads_back_only_the_layers_painted_on_since_it_was_opened() {
    let folder = Folder::new("reads");
    let s = opened(&folder, &painted(model())).unwrap();
    s.save(folder.at("artwork")).unwrap();
    let again = CanvasSession::open(folder.at("artwork")).unwrap();
    if !shown(&again, 200) {
        return;
    }
    frame(&again, 200);
    // which of the waiting layers a save would write from their pixels
    let read = |s: &CanvasSession| -> Vec<(usize, usize, LayerId)> {
        let snapshot = s.shared.lock().model_snapshot().unwrap().unwrap();
        let colour = snapshot.layers.into_iter().map(|(part, px)| (part, 0, px));
        let channels = snapshot.channel_layers.into_iter();
        let all = colour.chain(channels).flat_map(|(part, channel, px)| {
            px.into_iter().filter(|(_, l)| matches!(l, Opened::Pixels(_))).map(move |(id, _)| (part, channel, id))
        });
        all.collect()
    };
    // (the layers a roughness or metalness has nothing on have no file)
    let written = read(&again);
    assert!(written.iter().all(|(part, channel, id)| *part == 1 && *channel > 0 && *id != LayerId(1)), "{written:?}");
    // the left one's roughness changed: that is read too, and what is saved is what it is now
    let mine = [90, 90, 90, 255].repeat((SIDE * SIDE) as usize);
    assert!(again.set_model_texture(0, 1, mine.clone()));
    frame(&again, 200);
    let now = read(&again);
    assert!(now.contains(&(0, 1, LayerId(1))) && now.len() == written.len() + 1, "{now:?}");
    again.save(folder.at("artwork")).unwrap();
    let last = CanvasSession::open(folder.at("artwork")).unwrap();
    assert!(waiting(&last, 0, 1)[0].1 == Some(mine));
    assert!(waiting(&last, 0, 2)[0].1 == waiting(&s, 0, 2)[0].1);
    assert!(waiting(&last, 1, 1)[0].1 == waiting(&s, 1, 1)[0].1);
}

/// Each texture set's colour, roughness and metalness of `s` as finished on the GPU (none for one
/// it hasn't of its own), by the set's name and the channel.
fn finished(s: &CanvasSession) -> Vec<(String, usize, Option<Vec<u8>>)> {
    let mut guard = s.shared.lock();
    let st = &mut *guard;
    let gpu = st.gpu.clone().unwrap();
    let names = st.scene.as_ref().unwrap().set_names();
    let mut out = Vec::new();
    for (part, name) in names.into_iter().enumerate() {
        for channel in 0..3 {
            let scene = st.scene.as_mut().unwrap();
            let px = if scene.current == part && scene.channel == channel {
                let canvas = st.canvas.as_mut().unwrap();
                canvas.render_finished(&gpu, &mut st.doc);
                Some(canvas.read_composite(&gpu).unwrap())
            } else {
                scene.slot(part, channel).and_then(Option::as_mut).map(|set| {
                    let canvas = set.canvas.as_mut().unwrap();
                    canvas.render_finished(&gpu, &mut set.doc);
                    canvas.read_composite(&gpu).unwrap()
                })
            };
            out.push((name.clone(), channel, px));
        }
    }
    out
}

/// How far apart two pictures are: the mean over their bytes, and the share of them more than 8 off.
fn apart(a: &[u8], b: &[u8]) -> (f64, f64) {
    assert_eq!(a.len(), b.len());
    let off = || a.iter().zip(b).map(|(a, b)| a.abs_diff(*b));
    let all = a.len() as f64;
    (off().map(f64::from).sum::<f64>() / all, off().filter(|d| *d > 8).count() as f64 / all)
}

/// Opens the 3D artwork's package at `MODEL_PACKAGE` and writes pictures of it to the folder
/// `MODEL_PACKAGE_OUT`: as it was left, square on from the front and the back (lit by its
/// environment, `MODEL_ENVIRONMENTS`' `<name>.hdr`), turned a little, its edge from close
/// by, and each texture set's colour, roughness and metalness; and the same of its model opened on
/// its own (`model-`), with how far apart the two are.
#[test]
#[ignore = "needs a package"]
fn a_package_shows_as_pictures_to_look_at() {
    let set = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} isn't set"));
    let (path, out) = (PathBuf::from(set("MODEL_PACKAGE")), PathBuf::from(set("MODEL_PACKAGE_OUT")));
    std::fs::create_dir_all(&out).unwrap();
    let began = std::time::Instant::now();
    let s = CanvasSession::open_package(path.to_string_lossy().into_owned()).unwrap();
    println!("opened in {:?}: {:?}", began.elapsed(), s.model_info().unwrap());
    let save = |name: &str, side: u32, px: &[u8]| {
        std::fs::write(out.join(format!("{name}.png")), png_of(side, side, px).unwrap()).unwrap();
    };
    println!("environment {:?} x{} shown {}", s.model_environment(), s.model_exposure(), s.model_environment_shown());
    println!("lights {:?}", s.model_lights());
    println!("locked {:?} {:?}", s.texture_sets_locked(), s.submeshes_locked());
    // saved and opened again, as it comes into the gallery
    let folder = Folder::new("pictures");
    let began = std::time::Instant::now();
    s.save(folder.at("artwork")).unwrap();
    println!("saved in {:?}", began.elapsed());
    let s = CanvasSession::open(folder.at("artwork")).unwrap();
    // and its model on its own, lit the same
    let package = ModelPackage::read(ZipReader::open(&path).unwrap()).unwrap();
    let side = s.model_info().unwrap().texture_size;
    let file = format!("Mesh.{}", package.extension);
    let model = CanvasSession::open_model(package.model.clone(), file, Vec::new(), "Model".into(), side).unwrap();
    println!("the model brings {} images", model.load_model_textures());
    model.set_model_lights(s.model_lights());
    model.set_model_exposure(s.model_exposure());
    model.set_model_environment_shown(s.model_environment_shown());

    let window = 1000;
    let environment = s.model_environment().unwrap_or_else(|| "mountain".to_owned());
    let hdr = PathBuf::from(set("MODEL_ENVIRONMENTS")).join(format!("{environment}.hdr"));
    let hdr = std::fs::read(hdr).unwrap();
    for s in [&s, &model] {
        assert!(shown(s, window), "no GPU");
        assert!(s.set_model_environment(environment.clone(), hdr.clone()));
    }
    let began = std::time::Instant::now();
    let left = frame(&s, window);
    println!("first shown in {:?}", began.elapsed());
    save("as-left", window, &left);
    let framing = Orbit::framing(&s.shared.lock().scene.as_ref().unwrap().mesh);
    let half = std::f32::consts::PI;
    // (the last from close by, at the edge on the right)
    let (_, corner) = s.shared.lock().scene.as_ref().unwrap().mesh.bounds().unwrap();
    let edge = [corner[0], framing.target[1], corner[2]];
    for (name, yaw, pitch, nearer) in [
        ("front", 0.0, 0.0, 1.0),
        ("back", half, 0.0, 1.0),
        ("turned", 0.6, 0.35, 1.0),
        ("left", 1.3, 0.1, 1.0),
        ("edge", 1.3, 0.1, 0.15),
    ] {
        let target = if nearer < 1.0 { edge } else { framing.target };
        let distance = framing.distance * nearer;
        let orbit = Orbit { rotation: Orbit::rotation_of(yaw, pitch), target, distance, ..framing };
        let pictures = [("", &s), ("model-", &model)].map(|(kind, s)| {
            // (its view is there once it has been drawn)
            frame(s, window);
            look_from(s, orbit);
            let px = frame(s, window);
            save(&format!("{kind}{name}"), window, &px);
            px
        });
        let [ours, alone] = &pictures;
        println!("{name}: apart from the model on its own {:?}", apart(ours, alone));
    }
    for ((name, channel, ours), (_, _, alone)) in finished(&s).into_iter().zip(finished(&model)) {
        let kind = ["colour", "roughness", "metalness"][channel];
        if let (Some(a), Some(b)) = (&ours, &alone) {
            println!("{name} {kind}: apart from the model's own {:?}", apart(a, b));
        }
        for (of, px) in [("", ours), ("model-", alone)] {
            let Some(px) = px else {
                println!("{of}{name} has no {kind} of its own");
                continue;
            };
            let whole = image::RgbaImage::from_raw(side, side, px).unwrap();
            let small = image::imageops::resize(&whole, 1024, 1024, image::imageops::FilterType::Triangle);
            save(&format!("{of}{name}-{kind}"), 1024, &small);
        }
    }
}
