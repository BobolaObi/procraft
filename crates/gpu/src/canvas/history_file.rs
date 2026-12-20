use std::collections::{BTreeSet, HashSet};
use std::sync::{Arc, OnceLock};

use procraft_engine::canvas_history as file;
use procraft_engine::document::Document;
use procraft_engine::geom::IRect;

use crate::{Gpu, GpuError};

use super::{
    Canvas, Held, LayerStore, MAX_UNDO, MAX_UNDO_BYTES, Readback, ReadyToPark, Snapshot, Step, pack_region, padded_row,
    start_reading_part,
};

enum PendingPixels {
    Packed(file::Pixels),
    Coverage(Vec<u8>),
    Reading(Readback, Option<Arc<OnceLock<file::Pixels>>>),
}

impl PendingPixels {
    fn finish(self) -> Result<file::Pixels, GpuError> {
        Ok(match self {
            Self::Packed(pixels) => pixels,
            Self::Coverage(bytes) => file::Pixels::pack(&bytes),
            Self::Reading(read, saved) => {
                let pixels = file::Pixels::pack(&read.pixels()?);
                if let Some(saved) = saved {
                    let _ = saved.set(pixels.clone());
                }
                pixels
            }
        })
    }
}

/// The copies have been submitted. Waiting and compression can happen after the canvas is free.
pub struct PendingHistory(file::History<PendingPixels>);

impl PendingHistory {
    pub fn finish(self) -> Result<file::History, GpuError> {
        fn finish_steps(steps: Vec<file::Step<PendingPixels>>) -> Result<Vec<file::Step>, GpuError> {
            steps
                .into_iter()
                .map(|step| {
                    let selection = match step.selection {
                        Some(file::Selection::Mask(mask)) => Some(file::Selection::Mask(mask.finish()?)),
                        Some(file::Selection::Clear) => Some(file::Selection::Clear),
                        None => None,
                    };
                    let pixels = step
                        .pixels
                        .into_iter()
                        .map(|p| Ok(file::Region { layer: p.layer, rect: p.rect, pixels: p.pixels.finish()? }))
                        .collect::<Result<_, GpuError>>()?;
                    Ok(file::Step {
                        made: step.made,
                        name: step.name,
                        doc: step.doc,
                        pixels,
                        selection,
                        flip: step.flip,
                        stores: step.stores,
                    })
                })
                .collect()
        }
        let history = self.0;
        Ok(file::History {
            steps_made: history.steps_made,
            undo: finish_steps(history.undo)?,
            redo: finish_steps(history.redo)?,
            selection: history.selection.map(PendingPixels::finish).transpose()?,
            layers: history.layers.into_iter().map(|(id, p)| Ok((id, p.finish()?))).collect::<Result<_, GpuError>>()?,
            stores: history.stores,
            next_plane: history.next_plane,
        })
    }
}

impl Canvas {
    /// Includes the layers hidden in either stack. A canvas on the other side of a crop also
    /// needs all its current layers, since the artwork stores only the side it opened on.
    pub fn start_history(&self, gpu: &Gpu, doc: &Document, whole: bool) -> Result<PendingHistory, GpuError> {
        let mut wanted = BTreeSet::new();
        let mut owners: HashSet<_> = doc.layer_ids().collect();
        let mut planes = BTreeSet::new();
        let mut read_bytes = 0u64;
        let mut band = None;

        // A save starts the reads before a subsequent step can swap a texture's contents.
        // Past this much mapped memory, read in bands through one small staging buffer.
        let mut read_texture = |texture: &wgpu::Texture, size: IRect, cache: Option<Arc<OnceLock<file::Pixels>>>| {
            let needed = padded_row(size.width()) * u64::from(size.height());
            if read_bytes + needed <= 96 << 20 {
                read_bytes += needed;
                return Ok(PendingPixels::Reading(start_reading_part(gpu, texture, size), cache));
            }
            let packed = pack_region(gpu, &mut band, texture, size)
                .map(|bytes| file::Pixels(Arc::new(bytes)))
                .ok_or_else(|| GpuError::Readback("reading undo pixels".into()))?;
            if let Some(cache) = cache {
                let _ = cache.set(packed.clone());
            }
            Ok(PendingPixels::Packed(packed))
        };

        let mut steps = |stack: &[Step]| {
            stack
                .iter()
                .map(|step| {
                    if let Some(doc) = &step.doc {
                        wanted.extend(doc.pixel_layer_ids());
                        owners.extend(doc.layer_ids());
                    }
                    for &(id, ref store) in &step.stores {
                        owners.insert(id);
                        if let Some(store) = store {
                            planes.extend(store.planes.iter().copied());
                        }
                    }
                    if let Some((ids, _)) = &step.flip {
                        wanted.extend(ids.iter().copied());
                    }
                    let pixels = step
                        .pixels
                        .iter()
                        .map(|snapshot| {
                            wanted.insert(snapshot.layer);
                            let size = IRect::from_size(snapshot.rect.width(), snapshot.rect.height());
                            let pixels = match &snapshot.pixels {
                                Held::Packed(bytes) => PendingPixels::Packed(bytes.clone()),
                                Held::Texture(texture) => match snapshot.saved.get() {
                                    Some(bytes) => PendingPixels::Packed(bytes.clone()),
                                    None => read_texture(texture, size, Some(snapshot.saved.clone()))?,
                                },
                            };
                            let IRect { x0, y0, x1, y1 } = snapshot.rect;
                            Ok(file::Region { layer: snapshot.layer, rect: [x0, y0, x1, y1], pixels })
                        })
                        .collect::<Result<_, GpuError>>()?;
                    Ok(file::Step {
                        made: step.made,
                        name: step.name.clone(),
                        doc: step.doc.clone(),
                        pixels,
                        selection: step.selection.as_ref().map(|mask| match mask {
                            Some(bytes) => file::Selection::Mask(PendingPixels::Coverage(bytes.clone())),
                            None => file::Selection::Clear,
                        }),
                        flip: step.flip.clone(),
                        stores: step.stores.iter().map(|(id, store)| (*id, store.as_ref().map(keep_store))).collect(),
                    })
                })
                .collect::<Result<_, GpuError>>()
        };

        let undo = steps(&self.undo)?;
        let redo = steps(&self.redo)?;
        let stores: Vec<_> = self
            .stores()
            .into_iter()
            .filter(|(id, _)| owners.contains(id))
            .map(|(id, store)| {
                planes.extend(store.planes.iter().copied());
                (id, keep_store(&store))
            })
            .collect();

        if whole {
            wanted.extend(doc.pixel_layer_ids());
        } else {
            for id in doc.pixel_layer_ids() {
                wanted.remove(&id);
            }
        }
        wanted.extend(planes);
        let layers = wanted
            .into_iter()
            .filter(|id| self.layers.contains_key(id) || self.parked.contains_key(id))
            .map(|id| {
                let pixels = match self.layers.get(&id) {
                    Some(layer) => read_texture(&layer.texture, self.full(), None)?,
                    None => PendingPixels::Reading(self.start_reading_layer(gpu, id)?, None),
                };
                Ok((id, pixels))
            })
            .collect::<Result<_, GpuError>>()?;

        Ok(PendingHistory(file::History {
            steps_made: self.steps_made,
            undo,
            redo,
            selection: self.selection().map(|bytes| PendingPixels::Coverage(bytes.to_vec())),
            layers,
            stores,
            next_plane: self.next_plane,
        }))
    }

    /// The current document's regular layers have already been loaded. The rest can stay parked
    /// until a step needs them.
    pub fn restore_history(&mut self, gpu: &Gpu, history: file::History) -> Result<(), GpuError> {
        let invalid = || GpuError::Readback("invalid artwork history".into());
        let full = self.full();
        let area = full.width() as usize * full.height() as usize;
        let masks = history
            .undo
            .iter()
            .chain(&history.redo)
            .filter(|s| matches!(&s.selection, Some(file::Selection::Mask(_))))
            .count() as u64;
        if history.undo.len().saturating_add(history.redo.len()) > MAX_UNDO
            || masks.saturating_mul(area as u64) > MAX_UNDO_BYTES
            || history.steps_made > i64::MAX as u64
            || history.next_plane >= 1 << 62
        {
            return Err(invalid());
        }
        let store = |s: file::Store| {
            let count = LayerStore::planes_of(s.kind);
            if count == 0 || count != s.planes.len() {
                return Err(invalid());
            }
            Ok(LayerStore { kind: s.kind, planes: s.planes })
        };
        let load_steps = |steps: Vec<file::Step>| {
            steps
                .into_iter()
                .map(|s| {
                    if s.made == 0
                        || s.made > history.steps_made
                        || s.doc.as_ref().is_some_and(|doc| (doc.width(), doc.height()) != self.size())
                    {
                        return Err(invalid());
                    }
                    let selection = match s.selection {
                        Some(file::Selection::Mask(bytes)) => Some(Some(bytes.unpack(area).ok_or_else(invalid)?)),
                        Some(file::Selection::Clear) => Some(None),
                        None => None,
                    };
                    let pixels = s
                        .pixels
                        .into_iter()
                        .map(|p| {
                            let [x0, y0, x1, y1] = p.rect;
                            let rect = IRect { x0, y0, x1, y1 };
                            if x0 < 0
                                || y0 < 0
                                || x1 > full.x1
                                || y1 > full.y1
                                || rect.is_empty()
                                || !p.pixels.fits(rect.width() as usize * rect.height() as usize * 4)
                            {
                                return Err(invalid());
                            }
                            Ok(Snapshot { layer: p.layer, rect, pixels: Held::Packed(p.pixels), saved: Arc::default() })
                        })
                        .collect::<Result<_, GpuError>>()?;
                    let stores = s
                        .stores
                        .into_iter()
                        .map(|(id, saved)| Ok((id, saved.map(store).transpose()?)))
                        .collect::<Result<_, GpuError>>()?;
                    Ok(Step {
                        made: s.made,
                        name: s.name,
                        doc: s.doc.map(|d| Box::new(d.repaired())),
                        pixels,
                        selection,
                        flip: s.flip,
                        stores,
                    })
                })
                .collect::<Result<Vec<_>, GpuError>>()
        };
        let undo = load_steps(history.undo)?;
        let redo = load_steps(history.redo)?;
        let selection = history.selection.map(|s| s.unpack(area).ok_or_else(invalid)).transpose()?;
        let stores = history.stores.into_iter().map(|(id, s)| Ok((id, store(s)?))).collect::<Result<_, GpuError>>()?;
        let layers = history
            .layers
            .into_iter()
            .map(|(id, p)| {
                let pixels = p.unpack(area * 4).ok_or_else(invalid)?;
                Ok((id, ReadyToPark::of(&pixels, self.width, self.height)))
            })
            .collect::<Result<Vec<_>, GpuError>>()?;

        for (id, pixels) in layers {
            self.park_ready(id, pixels);
        }
        self.undo = undo;
        self.redo = redo;
        self.steps_made = history.steps_made;
        // (the steps read were made before the layers found blank were: undone, they may bring paint back)
        self.blank.values_mut().for_each(|since| *since = history.steps_made);
        self.next_plane = history.next_plane;
        self.stores = stores;
        self.set_selection(gpu, selection.as_deref());
        Ok(())
    }
}

fn keep_store(store: &LayerStore) -> file::Store {
    file::Store { kind: store.kind, planes: store.planes.clone() }
}
