//! A small 3D artwork's package made for tests, here and in the core's: a model of two squares side
//! by side, each its own texture set. (`engine`: this crate, as whichever crate reads this names
//! it.)

use super::engine::applz4;
use super::engine::keyed::Builder;
use super::engine::mesh::{PartImages, read_obj};
use super::engine::plist::Value;
use super::engine::usd::write_usdz;
use super::engine::zip::ZipWriter;

/// The edge of the package's tiles: none of the sample's sides is a whole number of them.
const TILE: usize = 64;

/// Two squares facing +z, painted in the materials `left` and `right`: 4 across, about the origin.
pub const SQUARES: &str = "v -2 -1 0\nv -0.2 -1 0\nv -0.2 1 0\nv -2 1 0\nv 0.2 -1 0\nv 2 -1 0\nv 2 1 0\nv 0.2 1 0\n\
                           vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\n\
                           usemtl left\no Left\nf 1/1 2/2 3/3 4/4\nusemtl right\no Right\nf 5/1 6/2 7/3 8/4\n";

/// The squares as a USDZ, each with an image of its own colour, roughness and metalness (`images`,
/// left then right).
pub fn squares(images: [[Vec<u8>; 3]; 2]) -> Vec<u8> {
    let mut names = ["left", "right"].iter();
    let images = images.map(|maps| {
        let part = names.next().unwrap();
        let mut kinds = ["colour", "roughness", "metalness"].iter();
        PartImages {
            maps: maps.map(|png| (format!("{part}-{}.png", kinds.next().unwrap()), png)),
            normal: None,
            occlusion: None,
        }
    });
    write_usdz(&read_obj(SQUARES, None).unwrap(), &images)
}

/// A layer, or a group if it holds any; its pictures top row first.
#[derive(Clone, Default)]
pub struct Item {
    pub name: &'static str,
    pub blend: i64,
    /// Its opacity taken away, 0 to 1.
    pub clear: f64,
    pub hidden: bool,
    pub locked: bool,
    pub clipped: bool,
    pub preserve: bool,
    /// RGBA, and a value and its alpha each.
    pub colour: Option<Vec<u8>>,
    pub roughness: Option<Vec<u8>>,
    pub metalness: Option<Vec<u8>>,
    /// Grey.
    pub mask: Option<Vec<u8>>,
    pub group: Option<Vec<Item>>,
}

#[derive(Clone, Default)]
pub struct Set {
    pub original: &'static str,
    pub name: &'static str,
    /// Its pictures' side.
    pub side: usize,
    /// Top first.
    pub items: Vec<Item>,
    pub normal: Option<Vec<u8>>,
    pub hidden: bool,
    pub locked: bool,
    /// Its mesh's name, and whether that is hidden and locked.
    pub mesh: (&'static str, bool, bool),
}

#[derive(Clone)]
pub struct Package {
    pub extension: &'static str,
    pub files: Vec<(&'static str, Vec<u8>)>,
    pub sets: Vec<Set>,
    /// The chosen layer's name.
    pub chosen: &'static str,
    /// The environment's number.
    pub environment: i64,
    /// A group that holds itself, in the first set.
    pub endless: bool,
    /// A tile's bytes in place of the first one's.
    pub first_tile: Option<Vec<u8>>,
}

/// What is being written: the archive, the tiles and how many pictures there are.
struct Writer {
    archive: Builder,
    zip: ZipWriter<Vec<u8>>,
    pictures: usize,
    chosen: &'static str,
    found: Option<Value>,
    first_tile: Option<Vec<u8>>,
}

impl Writer {
    /// A picture of `bytes` a pixel, as an archived layer; one with none is there, but no tiles.
    fn picture(&mut self, side: usize, bytes: usize, px: Option<&Vec<u8>>, blend: i64) -> Value {
        self.pictures += 1;
        let uuid = format!("00000000-0000-4000-8000-{:012X}", self.pictures);
        if let Some(px) = px {
            assert_eq!(px.len(), side * side * bytes);
            let across = side.div_ceil(TILE);
            for (ty, tx) in (0..across * across).map(|i| (i / across, i % across)) {
                let (w, h) = (TILE.min(side - tx * TILE), TILE.min(side - ty * TILE));
                // the bottom row first
                let rows = (0..h).map(|r| ((side - 1 - (ty * TILE + r)) * side + tx * TILE) * bytes);
                let raw: Vec<u8> = rows.flat_map(|at| px[at..at + w * bytes].to_vec()).collect();
                let tile = self.first_tile.take().unwrap_or_else(|| applz4::encode(&raw));
                self.zip.add(&format!("{uuid}/{tx}~{ty}.lz4"), &tile);
            }
        }
        let uuid = self.archive.string(&uuid);
        let side = Value::Int(side as i64);
        self.archive.object(
            &["SilicaLayer", "NSObject"],
            vec![
                ("UUID", uuid),
                ("sizeWidth", side.clone()),
                ("sizeHeight", side),
                ("extendedBlend2", Value::Int(blend)),
            ],
        )
    }

    fn item(&mut self, side: usize, item: &Item) -> Value {
        let name = self.archive.string(item.name);
        let mut fields = vec![
            ("name", name),
            ("opacity", Value::Real(1.0 - item.clear)),
            ("isHidden", Value::Bool(item.hidden)),
            ("isLocked", Value::Bool(item.locked)),
            ("isClipped", Value::Bool(item.clipped)),
        ];
        if let Some(held) = &item.group {
            let held = held.iter().map(|i| self.item(side, i)).collect();
            fields.push(("children", self.archive.array(held, true)));
            return self.archive.object(&["SilicaGroup", "NSObject"], fields);
        }
        fields.push(("preserve", Value::Bool(item.preserve)));
        fields.push(("blend", Value::Int(item.blend)));
        let id = self.archive.string(&format!("layer {}", item.name));
        fields.push(("UUID", id));
        fields.push(("albedoLayer", self.picture(side, 4, item.colour.as_ref(), item.blend)));
        fields.push(("roughnessLayer", self.picture(side, 2, item.roughness.as_ref(), 0)));
        fields.push(("metallicLayer", self.picture(side, 2, item.metalness.as_ref(), 0)));
        if item.mask.is_some() {
            fields.push(("mask", self.picture(side, 1, item.mask.as_ref(), 0)));
        }
        let made = self.archive.object(&["ValkyrieMaterialLayer", "NSObject"], fields);
        if item.name == self.chosen {
            self.found = Some(made.clone());
        }
        made
    }

    fn set(&mut self, set: &Set, endless: bool) -> Value {
        let mut items: Vec<Value> = set.items.iter().map(|i| self.item(set.side, i)).collect();
        if endless {
            let group = self.archive.reserve();
            let held = self.archive.array(vec![group.clone()], true);
            self.archive.fill(&group, &["SilicaGroup", "NSObject"], vec![("children", held)]);
            items.push(group);
        }
        let mesh = self.archive.string(set.mesh.0);
        let mesh = vec![("name", mesh), ("isHidden", Value::Bool(set.mesh.1)), ("isLocked", Value::Bool(set.mesh.2))];
        let mesh = self.archive.object(&["ValkyrieDocumentMesh", "NSObject"], mesh);
        let fields = vec![
            ("originalName", self.archive.string(set.original)),
            ("name", self.archive.string(set.name)),
            ("layers", self.archive.array(items, true)),
            ("meshes", self.archive.array(vec![mesh], true)),
            ("normalLayer", self.picture(set.side, 4, set.normal.as_ref(), 0)),
            ("isHidden", Value::Bool(set.hidden)),
            ("isLocked", Value::Bool(set.locked)),
        ];
        self.archive.object(&["ValkyrieDocumentTextureSet", "NSObject"], fields)
    }

    /// Two lights, `kind`'s environment two and a half times as bright and not shown, painting
    /// through the mesh, and the camera a quarter turn round the model's right side, 6 off, its
    /// middle half a length to the camera's right; lit as seen from behind the model.
    fn scene(&mut self, kind: i64) -> Value {
        let reals = |all: &[(&'static str, f64)]| all.iter().map(|&(k, v)| (k, Value::Real(v))).collect::<Vec<_>>();
        let mut light = |at: [f64; 3], hue: f64, saturation: f64, intensity: f64| {
            let colour = [
                ("SiColorArchiveHueKey", hue),
                ("SiColorArchiveSaturationKey", saturation),
                ("SiColorArchiveBrightnessKey", 1.0),
            ];
            let colour = self.archive.object(&["SilicaColor", "NSObject"], reals(&colour));
            let [x, y, z] = at;
            let mut fields = reals(&[
                ("lightPositionX", x),
                ("lightPositionY", y),
                ("lightPositionZ", z),
                ("lightIntensity", intensity),
            ]);
            fields.push(("lightColor", colour));
            self.archive.object(&["ValkyrieLight", "NSObject"], fields)
        };
        let lights = vec![light([1.0, 2.0, 3.0], 0.0, 0.0, 0.5), light([-2.0, 0.5, 4.0], 0.66, 1.0, 0.25)];
        let lights = self.archive.array(lights, true);
        let keys = [0, kind].map(|k| self.archive.add(Value::Int(k)));
        let exposures = [1.0, 2.5].map(|v| self.archive.add(Value::Real(v)));
        let exposures = self.archive.object(
            &["NSDictionary", "NSObject"],
            vec![("NS.keys", Value::Array(keys.to_vec())), ("NS.objects", Value::Array(exposures.to_vec()))],
        );
        let environment = vec![
            ("environmentType", Value::Int(kind)),
            ("environmentExposures", exposures),
            ("environmentVisibleKey", Value::Bool(false)),
        ];
        let environment = self.archive.object(&["ValkyrieEnvironment", "NSObject"], environment);
        let half = std::f64::consts::FRAC_1_SQRT_2;
        let camera = reals(&[
            ("cameraCenterX", 0.0),
            ("cameraCenterY", 0.0),
            ("cameraCenterZ", 0.0),
            ("cameraRotationX", 0.0),
            ("cameraRotationY", half),
            ("cameraRotationZ", 0.0),
            ("cameraRotationW", half),
            ("cameraZoom", 6.0),
            ("cameraPostPivotOffsetX", 0.5),
            ("cameraPostPivotOffsetY", 0.0),
            ("cameraPostPivotOffsetZ", 0.0),
        ]);
        let camera = self.archive.object(&["ValkyrieCamera", "NSObject"], camera);
        let studio = reals(&[
            ("cameraRotationX", 0.0),
            ("cameraRotationY", 1.0),
            ("cameraRotationZ", 0.0),
            ("cameraRotationW", 0.0),
            ("cameraZoom", 20.0),
        ]);
        let studio = self.archive.object(&["ValkyrieCamera", "NSObject"], studio);
        let cameras = vec![("canvasCamera", camera), ("lightingStudioCamera", studio)];
        let cameras = self.archive.object(&["ValkyrieCameraManager", "NSObject"], cameras);
        let scene = vec![
            ("lights", lights),
            ("environment_ALPHA", environment),
            ("cameraManager", cameras),
            ("paintThroughMesh", Value::Bool(true)),
        ];
        self.archive.object(&["ValkyrieScene", "NSObject"], scene)
    }
}

impl Package {
    pub fn write(&self) -> Vec<u8> {
        let mut w = Writer {
            archive: Builder::new(),
            zip: ZipWriter::new(),
            pictures: 0,
            chosen: self.chosen,
            found: None,
            first_tile: self.first_tile.clone(),
        };
        let root = w.archive.reserve();
        let sets: Vec<Value> = self.sets.iter().enumerate().map(|(i, s)| w.set(s, self.endless && i == 0)).collect();
        let sets = w.archive.array(sets, true);
        let fields = vec![
            ("size", w.archive.string("{96, 96}")),
            ("tileSize", Value::Int(TILE as i64)),
            ("name", w.archive.string("Squares")),
            ("authorName", w.archive.string("Someone")),
            ("strokeCount", Value::Int(12)),
            ("SilicaDocumentTrackedTimeKey", Value::Real(34.5)),
            // kept with the package turned: a texture isn't
            ("orientation", Value::Int(3)),
            ("meshExtension", w.archive.string(self.extension)),
            ("unwrappedLayers3D", sets),
            ("primaryItem3D", w.found.clone().unwrap_or_else(Builder::null)),
            ("scene", w.scene(self.environment)),
        ];
        w.archive.fill(&root, &["SilicaDocument", "NSObject"], fields);
        let mut zip = w.zip;
        zip.add("Document.archive", &w.archive.finish(root));
        for (name, bytes) in &self.files {
            zip.add(name, bytes);
        }
        zip.finish()
    }
}

/// `side` square, each pixel `f` of its column and row (the top row first).
pub fn picture<const N: usize>(side: usize, f: impl Fn(usize, usize) -> [u8; N]) -> Vec<u8> {
    (0..side * side).flat_map(|i| f(i % side, i / side)).collect()
}

/// The squares painted: the right one's set first, under another name, its layers a group, a
/// clipped layer with a mask, and a base with all three pictures and a normal map, red above blue;
/// the left one's a base with a colour only.
pub fn painted(model: Vec<u8>) -> Package {
    let base = Item {
        name: "Base",
        locked: true,
        colour: Some(picture(96, |_, y| if y < 48 { [255, 0, 0, 255] } else { [0, 0, 255, 255] })),
        roughness: Some(picture(96, |x, _| [(x * 2) as u8, 255])),
        metalness: Some(picture(96, |_, y| if y < 48 { [200, 255] } else { [0, 0] })),
        ..Item::default()
    };
    let shade = Item {
        name: "Shade",
        blend: 1,
        clear: 0.25,
        clipped: true,
        preserve: true,
        colour: Some(picture(96, |x, _| if x < 48 { [0, 60, 0, 120] } else { [0; 4] })),
        mask: Some(picture(96, |x, _| [if x < 24 { 0 } else { 255 }])),
        ..Item::default()
    };
    let notes = Item { name: "Notes", hidden: true, ..Item::default() };
    let group = Item { name: "Above", group: Some(vec![notes]), ..Item::default() };
    let right = Set {
        original: "right",
        name: "Front of it",
        side: 96,
        items: vec![group, shade, base],
        normal: Some(picture(96, |_, _| [128, 128, 255, 255])),
        mesh: ("Right", false, true),
        ..Set::default()
    };
    let plain = Item { name: "Base", colour: Some(picture(96, |_, _| [0, 200, 0, 255])), ..Item::default() };
    let left = Set {
        original: "left",
        name: "left",
        side: 96,
        items: vec![plain],
        locked: true,
        mesh: ("Left", false, false),
        ..Set::default()
    };
    Package {
        extension: "usdz",
        files: vec![("Mesh/Mesh.usdz", model)],
        sets: vec![right, left],
        chosen: "Shade",
        environment: 9,
        endless: false,
        first_tile: None,
    }
}
