//! A 3D artwork brought in from a layered package: its model, a texture set for each of the
//! package's, and how it is lit and seen. Every layer is unpacked, fitted to the texture sets' side
//! and packed again on its own, so that a large artwork is never all in memory at once.

use std::path::Path;
use std::sync::Arc;

use procraft_engine::document::{Document, LayerId, LayerKind, layer_budget};
use procraft_engine::mesh::{Mesh, Part};
use procraft_engine::native::ReadError;
use procraft_engine::native::model::{
    ImageKind, ModelPackage, PackedCamera, PackedImage, PackedLight, PackedMesh, PackedScene, PackedSet,
};
use procraft_engine::zip::ZipReader;
use procraft_gpu::{MOST_LIGHTS, Orbit};

use super::{
    DEFAULT_TEXTURE_SIZE, FARTHEST, HUE_STOPS, MOST_EXPOSURE, MOST_TEXTURE_SIZE, MeshLook, ModelFile, ModelLight,
    ModelSource, NEAREST, Pixels, Scene, TextureSet, base_layer, companions, hue_color, mesh_error_text, opaque,
    read_model,
};
use crate::project::{Opened, file_error, png_of};
use crate::{CanvasSession, MobileError};

/// The environments by the numbers a package keeps them by, as the app names them.
const ENVIRONMENTS: [&str; 11] = [
    "studio",
    "sunrise",
    "beach",
    "coast",
    "mountain",
    "city",
    "industrial",
    "auditorium",
    "daytime",
    "nightlife",
    "portside",
];

/// The smallest the texture sets are made for want of memory, pixels a side.
const LEAST_FOR_MEMORY: u32 = 1024;

/// The 3D artwork in the package at `path`.
pub(crate) fn open(path: &Path) -> Result<Arc<CanvasSession>, MobileError> {
    let failed = |e: ReadError| file_error(crate::message!("opening the file"), format!("{e:?}"));
    let zip = ZipReader::open(path).ok_or_else(|| failed(ReadError::NotAPackage))?;
    let mut package = ModelPackage::read(zip).map_err(failed)?;
    let extension = package.extension.clone();
    let bytes = std::mem::take(&mut package.model);
    let files = std::mem::take(&mut package.files).into_iter().map(|(name, bytes)| ModelFile { name, bytes });
    let (mtl, picked) = companions(&bytes, &extension, files.collect());
    let mesh = read_model(&bytes, &extension, mtl.as_deref())
        .map_err(|e| file_error(crate::message!("opening the model"), mesh_error_text(&e)))?;

    let places = sets_by_part(&mesh.parts, &package.sets);
    let set_of = |part: usize| places.get(part).copied().flatten().and_then(|i| package.sets.get(i));
    let side = side_for(&package.sets, layer_budget());
    let current = places.iter().position(|p| p.is_some() && *p == package.selected).unwrap_or(0);

    // each texture set's colour, roughness and metalness, and its maps
    let mut colours = Vec::with_capacity(places.len());
    let mut channels = Vec::with_capacity(places.len());
    let mut maps = Vec::with_capacity(places.len());
    for part in 0..mesh.parts.len() {
        let Some(set) = set_of(part) else {
            colours.push(None);
            channels.push([None, None]);
            maps.push([None, None]);
            continue;
        };
        let [colour, roughness, metalness] = texture_sets(&package, set, side).map_err(failed)?;
        colours.push(colour);
        channels.push([roughness, metalness]);
        let map = |image: &Option<PackedImage>| -> Result<Option<Arc<Vec<u8>>>, ReadError> {
            image.as_ref().map(|i| fitted(&package, i, side).map(Arc::new)).transpose()
        };
        maps.push([map(&set.normal).map_err(failed)?, map(&set.occlusion).map_err(failed)?]);
    }

    let look = look_of(&mesh, &places, &package.sets);
    let orbit = package.scene.camera.and_then(|c| orbit_of(&mesh, c));
    let own = colours.get_mut(current).and_then(Option::take);
    let mut scene = Scene::new(mesh, ModelSource { bytes, extension, mtl }, side, current, colours);
    scene.picked = picked;
    scene.channels = channels;
    scene.surface_maps = maps;
    scene.look = look;
    scene.orbit = orbit;
    light(&mut scene, &package.scene);

    // a part the package has nothing painted on is as in a new artwork: the model's own images,
    // else its material's colour
    let brings = scene.brings_colour();
    let painted = |part: usize| set_of(part).is_some_and(PackedSet::is_painted);
    let fill = |part: usize| {
        let own_image = brings.get(part).copied().unwrap_or(false);
        (!painted(part) && !own_image).then(|| (base_layer(), opaque(scene.mesh.surface(part).0)))
    };
    let fills: Vec<_> = (0..scene.sets.len()).map(fill).collect();
    for (set, fill) in scene.sets.iter_mut().zip(&fills) {
        if let Some(set) = set {
            set.fill = *fill;
        }
    }
    let mut own = own.unwrap_or_else(|| {
        let fill = fills.get(current).copied().flatten();
        TextureSet { fill, ..TextureSet::empty(side) }
    });
    // (every texture in the package's profile, one with nothing of its own too)
    let waiting = scene.sets.iter_mut().chain(scene.channels.iter_mut().flatten()).flatten();
    for set in waiting.chain([&mut own]) {
        set.doc.profile = package.profile;
        set.doc.icc = package.icc.clone();
        set.doc.dpi = package.dpi.unwrap_or(set.doc.dpi);
    }

    // what the package has nothing of is the model's own, if it brings any: each part's colour
    // (where nothing at all is painted), roughness, metalness and maps
    let has = |part: usize| -> [bool; 5] {
        let kept = |kind| set_of(part).is_some_and(|s| s.images.iter().any(|i| i.kind == kind));
        let set = set_of(part);
        [
            painted(part),
            kept(ImageKind::Roughness),
            kept(ImageKind::Metalness),
            set.is_some_and(|s| s.normal.is_some()),
            set.is_some_and(|s| s.occlusion.is_some()),
        ]
    };
    let has: Vec<[bool; 5]> = (0..places.len()).map(has).collect();
    let about = package.about;
    let pending = own.take_pending();
    let session = CanvasSession::with_document(own.doc, about.name, Vec::new());
    {
        let mut st = session.shared.lock();
        st.pending_pixels = pending;
        st.scene = Some(Box::new(scene));
    }
    session
        .load_textures(|part, channel| !has.get(part).and_then(|h| h.get(channel as usize)).copied().unwrap_or(false));
    // (what the model warns of, it did when it was first painted on)
    let made = (about.strokes, about.tracked_seconds, about.author);
    session.keep_about(made, about.reference, about.reference_picture);
    Ok(session)
}

/// The place among `sets` of the texture set painted on each of `parts`: the one that goes by the
/// name of the part's material, and those left over in the order they come if as many parts are
/// left. None for one without layers.
fn sets_by_part(parts: &[Part], sets: &[PackedSet]) -> Vec<Option<usize>> {
    let mut out: Vec<Option<usize>> = vec![None; parts.len()];
    let mut taken = vec![false; sets.len()];
    // a model's file may keep a name as the letters, digits and _ it can
    let plain = |s: &str| -> String {
        s.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect()
    };
    // by the model's own name for it before one it was given since: names as they are first, then
    // as a file may have kept them
    for (nearly, which) in [(false, 0), (false, 1), (true, 0), (true, 1)] {
        let same = |a: &str, b: &str| if nearly { plain(a) == plain(b) } else { a == b };
        for (place, part) in out.iter_mut().zip(parts).filter(|(place, _)| place.is_none()) {
            let named = |(i, set): &(usize, &PackedSet)| {
                !taken.get(*i).copied().unwrap_or(true) && set.names.get(which).is_some_and(|n| same(n, &part.material))
            };
            *place = sets.iter().enumerate().find(named).map(|(i, _)| i);
            if let Some(slot) = place.and_then(|i| taken.get_mut(i)) {
                *slot = true;
            }
        }
    }
    let left: Vec<usize> = taken.iter().enumerate().filter(|(_, t)| !**t).map(|(i, _)| i).collect();
    if left.len() == out.iter().filter(|p| p.is_none()).count() {
        for (place, i) in out.iter_mut().filter(|p| p.is_none()).zip(left) {
            *place = Some(i);
        }
    }
    for place in &mut out {
        let layers = |i: &usize| sets.get(*i).is_some_and(|s| s.layers.iter().any(|l| l.kind == LayerKind::Paint));
        *place = place.filter(layers);
    }
    out
}

/// The side the texture sets are made: the package's largest, as far as ProCraft's go; and halved
/// while their layers (each in colour, roughness and metalness, and each of those finished) would
/// take more than `budget` bytes, what this device has for layers.
fn side_for(sets: &[PackedSet], budget: u64) -> u32 {
    let kept = sets.iter().map(|s| s.side).max().filter(|s| *s > 0).unwrap_or(DEFAULT_TEXTURE_SIZE);
    let kept = kept.clamp(64, MOST_TEXTURE_SIZE);
    let pictures: u64 = sets.iter().map(|s| 3 * (s.layers.len() as u64 + 1)).sum();
    let mut side = kept;
    while side > LEAST_FOR_MEMORY && pictures.saturating_mul(u64::from(side) * u64::from(side) * 4) > budget {
        side /= 2;
    }
    if side < kept {
        log::warn!("a 3D artwork's textures made {side} px a side, not {kept}: {pictures} pictures are too much here");
    }
    side
}

/// `set`'s colour, roughness and metalness, `side` square, each with the set's layers; none for
/// a roughness or metalness nothing is kept of, which stays the material's own.
fn texture_sets(package: &ModelPackage<'_>, set: &PackedSet, side: u32) -> Result<[Option<TextureSet>; 3], ReadError> {
    let mut doc = Document::from_layers(side, side, set.layers.clone(), set.current).repaired();
    doc.background_visible = false;
    let kinds = [ImageKind::Colour, ImageKind::Roughness, ImageKind::Metalness];
    let mut pending: [Pixels; 3] = Default::default();
    let has = |kind: ImageKind| set.images.iter().any(|i| i.kind == kind);
    for image in &set.images {
        let packed = png_of(side, side, &fitted(package, image, side)?).map_err(|_| ReadError::Damaged("layer"))?;
        for (kind, pending) in kinds.iter().zip(&mut pending) {
            // a mask is over all three
            if image.kind == *kind || (image.kind == ImageKind::Mask && (*kind == ImageKind::Colour || has(*kind))) {
                pending.push((image.layer, Opened::Png(packed.clone())));
            }
        }
    }
    // the colour's clear layers as one clear pixel each, rather than whole ones made as it is saved
    // (the lowest of a set not painted on is given the model's own)
    let clear = png_of(1, 1, &[0; 4]).map_err(|_| ReadError::Damaged("layer"))?;
    let [colour, _, _] = &mut pending;
    let given = (!set.is_painted()).then(base_layer);
    let empty = |id: &LayerId| given != Some(*id) && !colour.iter().any(|(at, _)| at == id);
    let paint = doc.layers().iter().filter(|l| l.kind == LayerKind::Paint).map(|l| l.id);
    let empty: Vec<LayerId> = paint.filter(empty).collect();
    colour.extend(empty.into_iter().map(|id| (id, Opened::Png(clear.clone()))));
    let mut kinds = kinds.into_iter();
    Ok(pending.map(|pending| {
        let kind = kinds.next().unwrap_or(ImageKind::Colour);
        (kind == ImageKind::Colour || has(kind)).then(|| TextureSet::opened(doc.clone(), pending))
    }))
}

/// `image`'s pixels (premultiplied RGBA8), `side` square.
fn fitted(package: &ModelPackage<'_>, image: &PackedImage, side: u32) -> Result<Vec<u8>, ReadError> {
    let rgba = package.pixels(image)?;
    if (image.width, image.height) == (side, side) {
        return Ok(rgba);
    }
    let picture = image::RgbaImage::from_raw(image.width, image.height, rgba).ok_or(ReadError::Damaged("layer"))?;
    Ok(image::imageops::resize(&picture, side, side, image::imageops::FilterType::Triangle).into_raw())
}

/// What of the model is hidden and locked: the texture sets, and their meshes by name (or, named
/// otherwise in the package, in the order they come).
fn look_of(mesh: &Mesh, places: &[Option<usize>], sets: &[PackedSet]) -> MeshLook {
    let set = |part: usize| places.get(part).copied().flatten().and_then(|i| sets.get(i));
    let of_sets = |flag: &dyn Fn(&PackedSet) -> bool| (0..mesh.parts.len()).map(|p| set(p).is_some_and(flag)).collect();
    let packed = |i: usize| -> Option<&PackedMesh> {
        let here = mesh.submeshes.get(i)?;
        let meshes = &set(here.part)?.meshes;
        meshes.iter().find(|m| m.name == here.name).or_else(|| {
            let of_part =
                |part: usize, upto: usize| mesh.submeshes.iter().take(upto).filter(|m| m.part == part).count();
            let all = of_part(here.part, mesh.submeshes.len());
            (all == meshes.len()).then(|| meshes.get(of_part(here.part, i))).flatten()
        })
    };
    let of_meshes = |flag: &dyn Fn(&PackedMesh) -> bool| -> Vec<bool> {
        (0..mesh.submeshes.len()).map(|i| packed(i).is_some_and(flag)).collect()
    };
    MeshLook {
        hidden: of_meshes(&|m| m.hidden),
        locked: of_meshes(&|m| m.locked),
        sets_hidden: of_sets(&|s| s.hidden),
        sets_locked: of_sets(&|s| s.locked),
        ..MeshLook::default()
    }
}

/// The camera as ours is kept: about a point in the model's own lengths.
fn orbit_of(mesh: &Mesh, camera: PackedCamera) -> Option<Orbit> {
    let framed = Orbit::framing(mesh);
    let unit = Orbit::unit(mesh);
    let length = camera.rotation.iter().map(|v| v * v).sum::<f32>().sqrt();
    if !(length > 1e-3 && length.is_finite()) {
        return None;
    }
    let turned = Orbit {
        rotation: camera.rotation.map(|v| v / length),
        distance: camera.distance.clamp(NEAREST, FARTHEST) * unit,
        ..framed
    };
    // its own right, up and back, in the world
    let (right, up) = (turned.right(), turned.up());
    let ([a, b, c], [d, e, f]) = (right, up);
    let back = [b * f - c * e, c * d - a * f, a * e - b * d];
    let [x, y, z] = camera.offset;
    let mut target = framed.target;
    let along = right.iter().zip(up).zip(back).map(|((r, u), b)| r * x + u * y + b * z);
    for ((t, centre), along) in target.iter_mut().zip(camera.centre).zip(along) {
        *t += unit * (centre + along);
    }
    target.iter().all(|v| v.is_finite()).then_some(Orbit { target, ..turned })
}

/// Lights `scene` as `packed` says.
fn light(scene: &mut Scene, packed: &PackedScene) {
    if let Some(lights) = &packed.lights {
        scene.lights = lights.iter().take(MOST_LIGHTS).map(light_of).collect();
    }
    let environment = packed.environment.and_then(|n| ENVIRONMENTS.get(usize::try_from(n).ok()?));
    scene.environment_name = environment.map(|n| (*n).to_owned());
    if let Some(exposure) = packed.exposure {
        scene.exposure = exposure.clamp(0.0, MOST_EXPOSURE);
    }
    scene.environment_shown = packed.environment_shown.unwrap_or(true);
    scene.paint_through = packed.paint_through.unwrap_or(false);
}

fn light_of(l: &PackedLight) -> ModelLight {
    let [x, y, z] = l.place;
    let hue = if l.saturation > 0.0 { along_hue_bar(l.hue) } else { 0.0 };
    ModelLight { x, y, z, hue, saturation: l.saturation, intensity: l.intensity }.sane()
}

/// Where along the hue bar its colour has `hue` (0 to 1).
fn along_hue_bar(hue: f32) -> f32 {
    let steps = (HUE_STOPS.len() - 1) * 256;
    // how far round the colours' circle the bar's colour there is from it
    let off = |t: f32| {
        let away = (hue_of(hue_color(t)) - hue).rem_euclid(1.0);
        away.min(1.0 - away)
    };
    let places = (0..=steps).map(|i| i as f32 / steps as f32);
    places.min_by(|a, b| off(*a).total_cmp(&off(*b))).unwrap_or(0.0)
}

/// A colour's hue (0 to 1).
fn hue_of([r, g, b]: [f32; 3]) -> f32 {
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let range = most - least;
    if range <= 0.0 {
        return 0.0;
    }
    let sixth = if most == r {
        (g - b) / range
    } else if most == g {
        (b - r) / range + 2.0
    } else {
        (r - g) / range + 4.0
    };
    (sixth / 6.0).rem_euclid(1.0)
}

#[cfg(test)]
mod tests;
