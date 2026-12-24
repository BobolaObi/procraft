//! A 3D artwork in a layered package: the model painted on (`Mesh/Mesh.<extension>`), its texture
//! sets' layers (each with a picture for its colour, its roughness and its metalness), and how the
//! model is lit and seen (`scene`).
//!
//! The pictures are kept as a flat canvas's layers are: a folder of tiles each, rows stored
//! bottom-up, which is a texture's own way up (v from 0). Colours are premultiplied RGBA, the
//! roughness and metalness a value (premultiplied) and its alpha, masks one grey byte. What the
//! package makes again from these (each set's finished pictures, the model as triangles) isn't
//! read.

use std::collections::HashSet;

use super::{
    About, Canvas, MOST_DEPTH, ReadError, about, blend_from, model_extension, parse_size, profile_of, tile_of,
};
use crate::cms::CanvasIcc;
use crate::document::{BlendMode, Layer, LayerId, LayerKind};
use crate::keyed::{Archive, Object};
use crate::profile::Profile;
use crate::zip::ZipReader;

/// Where the model and any files of its own are.
const MODEL_FOLDER: &str = "Mesh/";
/// The most layers a texture set, and texture sets an artwork, may have.
const MOST_LAYERS: u64 = 4096;
const MOST_SETS: usize = 1024;
/// The largest a texture's side may be.
const MOST_SIDE: u32 = 8192;

/// A 3D artwork's package, open: what it says of the artwork, its pictures read one at a time
/// ([`ModelPackage::pixels`]).
pub struct ModelPackage<'a> {
    zip: ZipReader<'a>,
    tile: u32,
    /// The kind of file the model is (its extension, lower case), and its bytes.
    pub extension: String,
    pub model: Vec<u8>,
    /// The other files kept beside the model (an OBJ's material file and images), by name.
    pub files: Vec<(String, Vec<u8>)>,
    pub sets: Vec<PackedSet>,
    /// The texture set the chosen layer is in.
    pub selected: Option<usize>,
    pub scene: PackedScene,
    pub about: About,
    /// The profile its colours are in (see [`super::Imported::document`]'s).
    pub profile: Profile,
    pub icc: Option<CanvasIcc>,
    pub dpi: Option<f32>,
}

/// A texture set: its layers, each one's settings shared by its colour, roughness and metalness.
#[derive(Clone, Debug, PartialEq)]
pub struct PackedSet {
    /// What it goes by: the model's name for its material first, then the name it was given.
    pub names: Vec<String>,
    /// The longest side among its pictures, pixels.
    pub side: u32,
    /// Bottom first.
    pub layers: Vec<Layer>,
    pub current: LayerId,
    /// The layers' pictures that hold anything, and their masks.
    pub images: Vec<PackedImage>,
    pub normal: Option<PackedImage>,
    pub occlusion: Option<PackedImage>,
    pub meshes: Vec<PackedMesh>,
    pub hidden: bool,
    pub locked: bool,
}

impl PackedSet {
    /// Whether anything is kept painted on it, in any of its pictures.
    pub fn is_painted(&self) -> bool {
        self.images.iter().any(|i| i.kind != ImageKind::Mask)
    }
}

/// What a picture is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageKind {
    Colour,
    Roughness,
    Metalness,
    /// A layer's mask, for all three.
    Mask,
}

/// A picture kept in the package: the layer it is of, and where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct PackedImage {
    pub layer: LayerId,
    pub kind: ImageKind,
    folder: String,
    pub width: u32,
    pub height: u32,
}

/// One of the model's meshes painted in a texture set.
#[derive(Clone, Debug, PartialEq)]
pub struct PackedMesh {
    pub name: String,
    pub hidden: bool,
    pub locked: bool,
}

/// How the model is lit and seen; what the package doesn't say is none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PackedScene {
    pub lights: Option<Vec<PackedLight>>,
    /// The environment's number (0 to 10), how bright it is taken and whether it shows.
    pub environment: Option<i64>,
    pub exposure: Option<f32>,
    pub environment_shown: Option<bool>,
    pub paint_through: Option<bool>,
    pub camera: Option<PackedCamera>,
    /// How the camera it was lit through is turned (as [`PackedCamera::rotation`]): the light
    /// stays with the camera, as it was seen from there.
    pub light_turn: Option<[f32; 4]>,
}

/// A light: its place about the model's middle, where the model's largest side is 4; its colour's
/// hue (0 to 1) and saturation; its intensity (0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PackedLight {
    pub place: [f32; 3],
    pub hue: f32,
    pub saturation: f32,
    pub intensity: f32,
}

/// Where the model is seen from, in the lights' lengths: the camera is `distance` back along its
/// own z from `centre` moved `offset` along its own axes, and is turned by `rotation` (i, j, k,
/// real).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PackedCamera {
    pub centre: [f32; 3],
    pub offset: [f32; 3],
    pub rotation: [f32; 4],
    pub distance: f32,
}

impl<'a> ModelPackage<'a> {
    /// The 3D artwork in the package `zip`; [`ReadError::NotAPackage`] if it holds a flat one.
    pub fn read(zip: ZipReader<'a>) -> Result<ModelPackage<'a>, ReadError> {
        let archive = Archive::read(&zip.read("Document.archive").ok_or(ReadError::NotAPackage)?)
            .ok_or(ReadError::Damaged("document"))?;
        let root = archive.root().ok_or(ReadError::Damaged("document"))?;
        let extension = model_extension(&root).ok_or(ReadError::NotAPackage)?;
        let (model, files) = model_files(&zip, &extension)?;
        let size = root.string("size").and_then(|s| parse_size(&s)).unwrap_or((0, 0));
        // the folders with tiles in them: a layer with none is clear
        let painted: HashSet<&str> = zip
            .names()
            .filter(|n| n.ends_with(".lz4") || n.ends_with(".chunk"))
            .filter_map(|n| n.rsplit_once('/').map(|(folder, _)| folder))
            .collect();
        let packed = root.array("unwrappedLayers3D");
        if packed.len() > MOST_SETS {
            return Err(ReadError::TooLarge);
        }
        let chosen = root.object("primaryItem3D").and_then(|l| l.string("UUID"));
        let mut sets = Vec::with_capacity(packed.len());
        let mut selected = None;
        for set in &packed {
            let mut tree = Tree {
                size,
                painted: &painted,
                chosen: chosen.as_deref(),
                current: None,
                layers: Vec::new(),
                images: Vec::new(),
                ids: 0,
            };
            let (set, holds_chosen) = read_set(set, &mut tree)?;
            if holds_chosen {
                selected = Some(sets.len());
            }
            sets.push(set);
        }
        let (profile, icc) = profile_of(&root);
        Ok(ModelPackage {
            tile: tile_of(&root),
            extension,
            model,
            files,
            sets,
            selected,
            scene: root.object("scene").map(|s| read_scene(&s)).unwrap_or_default(),
            about: about(&root, &zip),
            profile,
            icc,
            dpi: root.real("SilicaDocumentArchiveDPIKey").filter(|d| d.is_finite() && *d > 0.0).map(|d| d as f32),
            zip,
        })
    }

    /// `image`'s pixels (premultiplied RGBA8, its size, top row first): a roughness or metalness
    /// is its value in all three, a mask grey and opaque.
    pub fn pixels(&self, image: &PackedImage) -> Result<Vec<u8>, ReadError> {
        let canvas = Canvas {
            zip: &self.zip,
            w: image.width,
            h: image.height,
            tile: self.tile,
            turns: 0,
            flip_x: false,
            flip_y: false,
            profile: self.profile,
        };
        let (usual, blank) = match image.kind {
            ImageKind::Colour => (4, 0),
            ImageKind::Roughness | ImageKind::Metalness => (2, 0),
            ImageKind::Mask => (1, 255),
        };
        let deep = canvas.pixel_bytes(&image.folder).unwrap_or(usual);
        let raw = canvas.pixels(&image.folder, deep, blank)?;
        let grey = image.kind != ImageKind::Colour;
        Ok(match deep {
            // only a value: opaque
            1 => raw.iter().flat_map(|&v| [v, v, v, 255]).collect(),
            2 => raw.as_chunks::<2>().0.iter().flat_map(|&[v, a]| [v, v, v, a]).collect(),
            4 if grey => raw.as_chunks::<4>().0.iter().flat_map(|&[v, _, _, a]| [v, v, v, a]).collect(),
            _ => raw,
        })
    }
}

/// The model's bytes, and the files beside it.
#[allow(clippy::type_complexity)]
fn model_files(zip: &ZipReader<'_>, extension: &str) -> Result<(Vec<u8>, Vec<(String, Vec<u8>)>), ReadError> {
    let inside =
        |n: &str| n.strip_prefix(MODEL_FOLDER).filter(|r| !r.is_empty() && !r.ends_with('/')).map(str::to_owned);
    let ends = |n: &str| n.rsplit_once('.').is_some_and(|(_, e)| e.eq_ignore_ascii_case(extension));
    // the one nearest the folder's top, as a model's own files may be in folders of theirs
    let name = zip
        .names()
        .filter(|n| inside(n).is_some() && ends(n))
        .min_by_key(|n| (n.matches('/').count(), n.len()))
        .ok_or(ReadError::Damaged("model"))?
        .to_owned();
    let model = zip.read(&name).ok_or(ReadError::Damaged("model"))?;
    // a USDZ packs its own
    let files = if extension == "usdz" {
        Vec::new()
    } else {
        zip.names().filter(|n| **n != *name).filter_map(|n| Some((inside(n)?, zip.read(n)?))).collect()
    };
    Ok((model, files))
}

/// The layers of a texture set as they are read.
struct Tree<'p> {
    /// The size a picture is where it doesn't say.
    size: (u32, u32),
    painted: &'p HashSet<&'p str>,
    /// The chosen layer's UUID, and that layer once read.
    chosen: Option<&'p str>,
    current: Option<LayerId>,
    layers: Vec<Layer>,
    images: Vec<PackedImage>,
    /// How many ids have been given out.
    ids: u64,
}

impl Tree<'_> {
    fn id(&mut self) -> LayerId {
        self.ids += 1;
        LayerId(self.ids)
    }

    /// The picture `image` (an archived layer) for `layer`: none if nothing is kept of it.
    fn picture(
        &self,
        image: Option<Object<'_>>,
        layer: LayerId,
        kind: ImageKind,
    ) -> Result<Option<PackedImage>, ReadError> {
        let Some(image) = image else { return Ok(None) };
        let folder = image.string("UUID").unwrap_or_default();
        // (a mask with nothing painted on it shows all of its layer: kept)
        if kind != ImageKind::Mask && !self.painted.contains(folder.as_str()) {
            return Ok(None);
        }
        let side = |key: &str, otherwise: u32| {
            image.int(key).and_then(|v| u32::try_from(v).ok()).filter(|v| *v > 0).unwrap_or(otherwise)
        };
        let (width, height) = (side("sizeWidth", self.size.0), side("sizeHeight", self.size.1));
        if width == 0 || height == 0 {
            return Err(ReadError::Damaged("size"));
        }
        if width > MOST_SIDE || height > MOST_SIDE {
            return Err(ReadError::TooLarge);
        }
        Ok(Some(PackedImage { layer, kind, folder, width, height }))
    }

    /// Adds an archived item: a layer with its mask, or a group with what it holds.
    fn add(&mut self, item: &Object<'_>, parent: Option<LayerId>, depth: usize) -> Result<(), ReadError> {
        if self.ids > MOST_LAYERS || depth > MOST_DEPTH {
            return Err(ReadError::TooLarge);
        }
        let id = self.id();
        // (a layer's own flags and a material's are named apart)
        let flag = |a: &str, b: &str| item.bool(a).or_else(|| item.bool(b)).unwrap_or(false);
        let opacity = item.real("opacity").unwrap_or(1.0) as f32;
        let children = item.array("children");
        let group = item.class().is_some_and(|c| c.ends_with("Group"));
        if group || !children.is_empty() {
            // the group sits above what it holds
            for child in children.iter().rev() {
                self.add(child, Some(id), depth + 1)?;
            }
            self.layers.push(Layer {
                name: item.string("name").unwrap_or_else(|| "New group".to_owned()),
                visible: !flag("isHidden", "hidden"),
                opacity,
                clipped: flag("isClipped", "clipped"),
                locked: flag("isLocked", "locked"),
                collapsed: item.bool("isCollapsed").unwrap_or(false),
                ..plain(id, LayerKind::Group, parent)
            });
            return Ok(());
        }
        let materials = [
            ("albedoLayer", ImageKind::Colour),
            ("roughnessLayer", ImageKind::Roughness),
            ("metallicLayer", ImageKind::Metalness),
        ];
        for (key, kind) in materials {
            let image = self.picture(item.object(key), id, kind)?;
            self.images.extend(image);
        }
        // the colour's picture has the mode in its full numbering, the layer in the oldest
        let mode = |o: &Object<'_>| o.int("extendedBlend2").or_else(|| o.int("extendedBlend"));
        let blend = item.object("albedoLayer").and_then(|c| mode(&c)).filter(|b| *b != 0);
        let blend = blend.or_else(|| mode(item)).or_else(|| item.int("blend")).unwrap_or(0);
        if self.chosen.is_some() && item.string("UUID").as_deref() == self.chosen {
            self.current = Some(id);
        }
        self.layers.push(Layer {
            name: item.string("name").unwrap_or_else(|| "Layer".to_owned()),
            visible: !flag("isHidden", "hidden"),
            opacity,
            blend: blend_from(blend),
            alpha_lock: item.bool("preserve").unwrap_or(false),
            clipped: flag("isClipped", "clipped"),
            locked: flag("isLocked", "locked"),
            ..plain(id, LayerKind::Paint, parent)
        });
        // a mask goes just above its layer
        if let Some(mask) = item.object("mask") {
            let mask_id = self.id();
            let image = self.picture(Some(mask), mask_id, ImageKind::Mask)?;
            self.images.extend(image);
            self.layers.push(Layer {
                name: "Layer Mask".to_owned(),
                visible: !mask.bool("hidden").unwrap_or(false),
                locked: mask.bool("locked").unwrap_or(false),
                ..plain(mask_id, LayerKind::Mask, Some(id))
            });
        }
        Ok(())
    }

    /// The lowest layer that takes paint given the first id, as a new texture set's Base Layer
    /// has, in place of whichever had it.
    fn base_first(&mut self) {
        let first = LayerId(1);
        let Some(base) = self.layers.iter().find(|l| l.kind == LayerKind::Paint).map(|l| l.id) else { return };
        let swap = |id: LayerId| {
            if id == base {
                first
            } else if id == first {
                base
            } else {
                id
            }
        };
        for layer in &mut self.layers {
            layer.id = swap(layer.id);
            layer.parent = layer.parent.map(swap);
        }
        for image in &mut self.images {
            image.layer = swap(image.layer);
        }
        self.current = self.current.map(swap);
    }
}

/// A layer with nothing set.
fn plain(id: LayerId, kind: LayerKind, parent: Option<LayerId>) -> Layer {
    Layer {
        id,
        name: String::new(),
        visible: true,
        opacity: 1.0,
        blend: BlendMode::Normal,
        alpha_lock: false,
        clipped: false,
        locked: false,
        reference: false,
        kind,
        parent,
        collapsed: false,
        text: None,
        private: false,
        assisted: false,
        plugin: None,
        filter: None,
        marks: Default::default(),
        outside: None,
    }
}

/// Reads the texture set `set` with `tree`; and whether the chosen layer is one of its.
fn read_set(set: &Object<'_>, tree: &mut Tree<'_>) -> Result<(PackedSet, bool), ReadError> {
    // the archive lists the top first; ours goes bottom first
    for item in set.array("layers").iter().rev() {
        tree.add(item, None, 0)?;
    }
    tree.base_first();
    // its normal and occlusion maps, in keys of their own
    let map = |key: &str| tree.picture(set.object(key), LayerId(0), ImageKind::Colour);
    let (normal, occlusion) = (map("normalLayer")?, map("ambientOcclusionLayer")?);
    let all = tree.images.iter().chain(&normal).chain(&occlusion);
    let side = all.map(|i| i.width.max(i.height)).max().unwrap_or(0);
    let mut names: Vec<String> = ["originalName", "name"].iter().filter_map(|k| set.string(k)).collect();
    names.dedup();
    let mesh = |m: &Object<'_>| PackedMesh {
        name: m.string("name").unwrap_or_default(),
        hidden: m.bool("isHidden").unwrap_or(false),
        locked: m.bool("isLocked").unwrap_or(false),
    };
    let meshes = set.array("meshes").iter().map(mesh).collect();
    let packed = PackedSet {
        names,
        side,
        current: tree.current.unwrap_or(LayerId(1)),
        layers: std::mem::take(&mut tree.layers),
        images: std::mem::take(&mut tree.images),
        normal,
        occlusion,
        meshes,
        hidden: set.bool("isHidden").unwrap_or(false),
        locked: set.bool("isLocked").unwrap_or(false),
    };
    Ok((packed, tree.current.is_some()))
}

/// How the archived `scene` lights and sees the model.
fn read_scene(scene: &Object<'_>) -> PackedScene {
    let number = |o: &Object<'_>, key: &str| o.real(key).map(|v| v as f32).filter(|v| v.is_finite());
    let three = |o: &Object<'_>, keys: [&str; 3]| -> Option<[f32; 3]> {
        Some([number(o, keys[0])?, number(o, keys[1])?, number(o, keys[2])?])
    };
    let light = |l: &Object<'_>| -> Option<PackedLight> {
        let colour = l.object("lightColor");
        let part = |key: &str| colour.as_ref().and_then(|c| number(c, key)).unwrap_or(0.0).clamp(0.0, 1.0);
        Some(PackedLight {
            place: three(l, ["lightPositionX", "lightPositionY", "lightPositionZ"])?,
            hue: part("SiColorArchiveHueKey"),
            saturation: part("SiColorArchiveSaturationKey"),
            intensity: number(l, "lightIntensity")?.clamp(0.0, 1.0),
        })
    };
    // every light taken away is no lights, not none said
    let lights = scene.object("lights").map(|_| scene.array("lights").iter().filter_map(light).collect());
    let environment = scene.object("environment_ALPHA");
    let kind = environment.as_ref().and_then(|e| e.int("environmentType"));
    // each environment keeps an exposure of its own
    let exposure = environment
        .as_ref()
        .and_then(|e| e.object("environmentExposures"))
        .and_then(|all| all.numbered(kind.unwrap_or(0)))
        .and_then(|v| v.real())
        .map(|v| v as f32)
        .filter(|v| v.is_finite());
    let rotation = |c: &Object<'_>| -> Option<[f32; 4]> {
        let [i, j, k] = three(c, ["cameraRotationX", "cameraRotationY", "cameraRotationZ"])?;
        Some([i, j, k, number(c, "cameraRotationW")?])
    };
    let cameras = scene.object("cameraManager");
    let camera = cameras.as_ref().and_then(|m| m.object("canvasCamera")).and_then(|c| {
        let offset = three(&c, ["cameraPostPivotOffsetX", "cameraPostPivotOffsetY", "cameraPostPivotOffsetZ"]);
        Some(PackedCamera {
            centre: three(&c, ["cameraCenterX", "cameraCenterY", "cameraCenterZ"])?,
            offset: offset.unwrap_or_default(),
            rotation: rotation(&c)?,
            distance: number(&c, "cameraZoom").filter(|z| *z > 0.0)?,
        })
    });
    PackedScene {
        lights,
        environment: kind,
        exposure,
        environment_shown: environment.as_ref().and_then(|e| e.bool("environmentVisibleKey")),
        paint_through: scene.bool("paintThroughMesh"),
        camera,
        light_turn: cameras.and_then(|m| m.object("lightingStudioCamera")).and_then(|c| rotation(&c)),
    }
}

/// (What the sample in `sample` calls this crate.)
#[cfg(test)]
use crate as engine;
#[cfg(test)]
mod sample;
#[cfg(test)]
mod tests;
