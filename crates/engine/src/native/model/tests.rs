use super::sample::{Item, Package, Set, painted, picture, squares};
use super::*;
use crate::native::read;

/// The sample's model, with images that say nothing.
fn model() -> Vec<u8> {
    squares([1, 2].map(|part| [3, 4, 5].map(|kind| vec![part, kind])))
}

fn open(bytes: &[u8]) -> Result<ModelPackage<'_>, ReadError> {
    ModelPackage::read(ZipReader::new(bytes).ok_or(ReadError::NotAPackage)?)
}

/// Why `package` can't be read.
fn refused(package: &Package) -> Option<ReadError> {
    let bytes = package.write();
    let read = open(&bytes);
    read.and_then(|p| p.sets.iter().flat_map(|s| &s.images).try_for_each(|i| p.pixels(i).map(|_| ()))).err()
}

#[test]
fn a_3d_artworks_package_gives_its_model_and_each_texture_sets_layers() {
    let bytes = painted(model()).write();
    let p = open(&bytes).unwrap();
    assert_eq!((p.extension.as_str(), &p.model, p.files.len()), ("usdz", &model(), 0));
    assert_eq!((p.about.name.as_str(), p.about.author.as_str(), p.about.strokes), ("Squares", "Someone", 12));
    assert_eq!(p.about.tracked_seconds, 34.5);
    let [right, left] = p.sets.as_slice() else { panic!("{} sets", p.sets.len()) };
    assert_eq!(right.names, ["right", "Front of it"]);
    assert_eq!(left.names, ["left"]);
    assert_eq!((right.side, left.side), (96, 96));
    assert_eq!((right.locked, left.locked), (false, true));
    assert_eq!(right.meshes, [PackedMesh { name: "Right".to_owned(), hidden: false, locked: true }]);

    // bottom first, the lowest the first id; the mask just above its layer, the group above what
    // it holds
    let row = |l: &Layer| (l.name.clone(), l.kind, l.blend, l.opacity, l.visible);
    let rows: Vec<_> = right.layers.iter().map(row).collect();
    let (paint, normal) = (LayerKind::Paint, BlendMode::Normal);
    assert_eq!(
        rows,
        [
            ("Base".to_owned(), paint, normal, 1.0, true),
            ("Shade".to_owned(), paint, BlendMode::Multiply, 0.75, true),
            ("Layer Mask".to_owned(), LayerKind::Mask, normal, 1.0, true),
            ("Notes".to_owned(), paint, normal, 1.0, false),
            ("Above".to_owned(), LayerKind::Group, normal, 1.0, true),
        ]
    );
    let [base, shade, mask, notes, above] = right.layers.as_slice() else { panic!() };
    assert_eq!((base.id, base.locked, base.clipped, base.alpha_lock), (LayerId(1), true, false, false));
    assert_eq!((shade.locked, shade.clipped, shade.alpha_lock), (false, true, true));
    assert_eq!((mask.parent, notes.parent, above.parent), (Some(shade.id), Some(above.id), None));
    // the chosen layer, and the set it is in
    assert_eq!((p.selected, right.current), (Some(0), shade.id));

    // only the pictures that hold anything, as they were painted: the top row first
    let kinds: Vec<_> = right.images.iter().map(|i| (i.layer, i.kind)).collect();
    use ImageKind::{Colour, Mask, Metalness, Roughness};
    let there = [(base.id, Colour), (base.id, Roughness), (base.id, Metalness), (shade.id, Colour), (mask.id, Mask)];
    assert_eq!(kinds, there);
    let px = |n: usize| p.pixels(&right.images[n]).unwrap();
    assert!(px(0) == picture(96, |_, y| if y < 48 { [255, 0, 0, 255] } else { [0, 0, 255, 255] }));
    assert!(
        px(1)
            == picture(96, |x, _| {
                let v = (x * 2) as u8;
                [v, v, v, 255]
            })
    );
    assert!(px(2) == picture(96, |_, y| if y < 48 { [200, 200, 200, 255] } else { [0; 4] }));
    assert!(px(4) == picture(96, |x, _| if x < 24 { [0, 0, 0, 255] } else { [255; 4] }));
    let normal = right.normal.as_ref().unwrap();
    assert!(p.pixels(normal).unwrap() == picture(96, |_, _| [128, 128, 255, 255]));
    assert!(right.occlusion.is_none() && left.normal.is_none());
}

#[test]
fn a_3d_artworks_package_says_how_it_is_lit_and_seen() {
    let bytes = painted(model()).write();
    let scene = open(&bytes).unwrap().scene;
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let light = |place, hue, saturation, intensity| PackedLight { place, hue, saturation, intensity };
    let want = PackedScene {
        lights: Some(vec![light([1.0, 2.0, 3.0], 0.0, 0.0, 0.5), light([-2.0, 0.5, 4.0], 0.66, 1.0, 0.25)]),
        environment: Some(9),
        // its own, not another environment's
        exposure: Some(2.5),
        environment_shown: Some(false),
        paint_through: Some(true),
        camera: Some(PackedCamera {
            centre: [0.0; 3],
            offset: [0.5, 0.0, 0.0],
            rotation: [0.0, half, 0.0, half],
            distance: 6.0,
        }),
        light_turn: Some([0.0, 1.0, 0.0, 0.0]),
    };
    assert_eq!(scene, want);
}

#[test]
fn a_3d_artworks_package_isnt_read_as_a_flat_canvas() {
    let bytes = painted(model()).write();
    assert_eq!(read(&bytes).err(), Some(ReadError::Model));
    // nor the other way round
    let doc = crate::document::Document::new(64, 48);
    let flat = crate::native::write(&crate::native::Export {
        document: &doc,
        pixels: &std::collections::HashMap::new(),
        composite: &[255; 64 * 48 * 4],
        thumbnail_png: &[],
        name: "Flat",
        author: "",
        strokes: 0,
        tracked_seconds: 0.0,
        seed: 1,
        time_lapse: None,
        reference: None,
        reference_picture: None,
        turns: 0,
    });
    assert!(read(&flat).is_ok());
    assert_eq!(open(&flat).err(), Some(ReadError::NotAPackage));
}

#[test]
fn an_odd_3d_artworks_package_is_refused() {
    let good = painted(model());
    assert_eq!(refused(&good), None);
    let no_model = Package { files: vec![("Mesh/readme.txt", vec![1])], ..good.clone() };
    assert_eq!(refused(&no_model), Some(ReadError::Damaged("model")));
    // a group that holds itself
    assert_eq!(refused(&Package { endless: true, ..good.clone() }), Some(ReadError::TooLarge));
    // a tile that isn't one, and one of too few pixels
    let bad = Package { first_tile: Some(vec![7; 40]), ..good.clone() };
    assert!(matches!(refused(&bad), Some(ReadError::Damaged(_))));
    let short = Package { first_tile: Some(crate::applz4::encode(&[9; 40])), ..good.clone() };
    assert!(matches!(refused(&short), Some(ReadError::Damaged(_))));
    // one with no texture sets is still a model
    assert_eq!(refused(&Package { sets: Vec::new(), ..good }), None);
}

#[test]
fn the_lowest_layer_that_takes_paint_is_the_base_layer() {
    let mut package = painted(model());
    let held = Item { name: "Held", ..Item::default() };
    let group = Item { name: "Lowest", group: Some(vec![held]), ..Item::default() };
    package.sets = vec![Set { side: 96, items: vec![group], ..Set::default() }];
    package.chosen = "Held";
    let bytes = package.write();
    let p = open(&bytes).unwrap();
    let ids: Vec<_> = p.sets[0].layers.iter().map(|l| (l.name.as_str(), l.id, l.parent)).collect();
    assert_eq!(ids, [("Held", LayerId(1), Some(LayerId(2))), ("Lowest", LayerId(2), None)]);
    assert_eq!((p.selected, p.sets[0].current), (Some(0), LayerId(1)));
    assert!(!p.sets[0].is_painted());
}

#[test]
fn a_damaged_3d_artworks_package_never_panics() {
    let bytes = painted(model()).write();
    crate::damaged::survives("a 3D artwork's package", &bytes, |bytes| {
        let _ = read(bytes);
        let Ok(p) = open(bytes) else { return };
        for set in &p.sets {
            for image in set.images.iter().chain(&set.normal).chain(&set.occlusion) {
                let _ = p.pixels(image);
            }
        }
    });
}
