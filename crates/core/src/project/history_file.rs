use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use procraft_engine::canvas_history::History;
use procraft_engine::document::{Document, LayerId};
use procraft_gpu::{Canvas, PendingHistory};
use serde::{Deserialize, Serialize};

use crate::{MobileError, State};

use super::file_error;

const VERSION: u32 = 1;

/// The undo history's file in an artwork's folder. It is kept out of the artwork's own file, which
/// the gallery reads for every artwork it shows, and names the save it was written with: one
/// written by an earlier version (which drops that name) or a save cut short leaves it unused.
pub(crate) const FILE: &str = "history.json";

#[derive(Serialize)]
struct WriteFile<'a> {
    save: &'a str,
    history: &'a ProjectHistory,
}

#[derive(Deserialize)]
struct ReadFile {
    save: String,
    history: ProjectHistory,
}

/// Writes `history` whole into `path`, as saved with the artwork file naming `save`.
pub(super) fn write(path: &Path, save: &str, history: &ProjectHistory) -> Result<(), MobileError> {
    use std::io::Write;
    let out = crate::storage::create(path).map_err(|e| file_error(crate::message!("writing undo history"), e))?;
    let mut out = std::io::BufWriter::new(out);
    serde_json::to_writer(&mut out, &WriteFile { save, history })
        .map_err(|e| file_error(crate::message!("writing undo history"), e))?;
    out.flush().map_err(|e| file_error(crate::message!("writing undo history"), e))
}

/// The undo history saved in `dir` with the artwork file naming `save`. None if it is missing,
/// damaged or from another save, which leaves one line in the log: the artwork opens without it.
pub(super) fn read(dir: &Path, save: &str) -> Option<ProjectHistory> {
    let read = || -> Result<ProjectHistory, String> {
        let bytes = fs::read(dir.join(FILE)).map_err(|e| e.to_string())?;
        let file: ReadFile = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if file.save != save {
            return Err("it is from another save".to_owned());
        }
        Ok(file.history)
    };
    read().inspect_err(|e| log::warn!("opening without undo history: {e}")).ok()
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct ProjectHistory {
    version: u32,
    canvas: History,
    pub(crate) crop: Option<CropHistory>,
    layers: Vec<(LayerId, u64)>,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct CropHistory {
    document: Box<Document>,
    canvas: History,
    pub(crate) redo_after: Option<u64>,
}

impl ProjectHistory {
    pub(super) fn steps_made(&self) -> u64 {
        self.canvas.steps_made
    }

    /// Every document it keeps, the crop's other side's with them.
    pub(crate) fn documents(&self) -> impl Iterator<Item = &Document> {
        documents_of(&self.canvas).chain(self.crop.iter().flat_map(CropHistory::documents))
    }
}

impl CropHistory {
    /// Every document it keeps.
    pub(crate) fn documents(&self) -> impl Iterator<Item = &Document> {
        std::iter::once(&*self.document).chain(documents_of(&self.canvas))
    }
}

fn documents_of(history: &History) -> impl Iterator<Item = &Document> {
    history.undo.iter().chain(&history.redo).filter_map(|step| step.doc.as_deref())
}

pub(super) enum Capture {
    Opened(Arc<ProjectHistory>),
    Reading(Box<HistoryReads>),
}

pub(super) struct HistoryReads {
    canvas: PendingHistory,
    crop: Option<CropCapture>,
}

pub(super) enum CropCapture {
    Opened(CropHistory),
    Reading(Box<Document>, PendingHistory, Option<u64>),
}

impl Capture {
    /// The hashes are from the same save as the history. A save interrupted while replacing
    /// layer files can leave a different picture beside the old artwork.json.
    pub(super) fn finish(self, layers: Vec<(LayerId, u64)>) -> Result<ProjectHistory, MobileError> {
        match self {
            Self::Opened(history) => Ok(Arc::unwrap_or_clone(history)),
            Self::Reading(reads) => {
                let HistoryReads { canvas, crop } = *reads;
                let read = |history: PendingHistory| {
                    history.finish().map_err(|e| file_error(crate::message!("reading undo history"), e))
                };
                let crop = match crop {
                    Some(CropCapture::Opened(crop)) => Some(crop),
                    Some(CropCapture::Reading(document, canvas, redo_after)) => {
                        Some(CropHistory { document, canvas: read(canvas)?, redo_after })
                    }
                    None => None,
                };
                Ok(ProjectHistory { version: VERSION, canvas: read(canvas)?, crop, layers })
            }
        }
    }
}

impl State {
    pub(super) fn capture_history(&self) -> Result<Option<Capture>, MobileError> {
        let (Some(canvas), Some(gpu)) = (self.canvas.as_deref(), self.gpu.as_ref()) else {
            return Ok(self.opened_history.clone().map(Capture::Opened));
        };
        if !self.idle() || self.scene.is_some() {
            return Ok(None);
        }
        let read = |canvas: &Canvas, doc: &Document, whole| {
            canvas.start_history(gpu, doc, whole).map_err(|e| file_error(crate::message!("reading undo history"), e))
        };
        let crop = if let Some((canvas, doc)) = &self.crop_undo {
            Some(CropCapture::Reading(Box::new(doc.clone()), read(canvas, doc, true)?, None))
        } else if let Some((canvas, doc, steps)) =
            self.crop_redo.as_ref().filter(|(_, _, after)| canvas.steps_made() == *after)
        {
            Some(CropCapture::Reading(Box::new(doc.clone()), read(canvas, doc, true)?, Some(*steps)))
        } else {
            self.opened_crop
                .as_ref()
                .filter(|c| c.redo_after.is_none_or(|after| canvas.steps_made() == after))
                .cloned()
                .map(CropCapture::Opened)
        };
        if crop.is_none() && !canvas.can_undo() && !canvas.can_redo() {
            return Ok(None);
        }
        Ok(Some(Capture::Reading(Box::new(HistoryReads { canvas: read(canvas, &self.doc, false)?, crop }))))
    }

    pub(crate) fn restore_opened_history(&mut self, hashes: &HashMap<LayerId, u64>) -> bool {
        let Some(history) = self.opened_history.take() else { return false };
        if history.version != VERSION || history.layers.iter().any(|(id, hash)| hashes.get(id) != Some(hash)) {
            log::warn!("undo history does not match the saved layers");
            return false;
        }
        let (Some(canvas), Some(gpu)) = (self.canvas.as_deref_mut(), self.gpu.as_ref()) else { return false };
        let history = Arc::unwrap_or_clone(history);
        if let Err(e) = canvas.restore_history(gpu, history.canvas) {
            log::warn!("opening undo history: {e}");
            return false;
        }
        self.opened_crop = history.crop;
        self.pending_stores.clear();
        self.sync_selection();
        true
    }

    /// The other side of a crop stays compressed until it is needed.
    pub(crate) fn load_opened_crop(&mut self, undo: bool) -> bool {
        let Some(saved) = self.opened_crop.as_ref().filter(|c| c.redo_after.is_none() == undo) else {
            return true;
        };
        let Some(gpu) = self.gpu.as_ref() else { return false };
        let doc = (*saved.document).clone().repaired();
        let made = Canvas::unfilled(gpu, &doc).and_then(|mut canvas| {
            if let Some(current) = &self.canvas {
                canvas.set_resident_budget(current.resident_budget());
            }
            canvas.restore_history(gpu, saved.canvas.clone())?;
            canvas.fill_rest(gpu, &doc);
            Ok(Box::new(canvas))
        });
        match made {
            Ok(canvas) => {
                if let Some(after) = saved.redo_after {
                    self.crop_redo = Some((canvas, doc, after));
                } else {
                    self.crop_undo = Some((canvas, doc));
                }
                self.opened_crop = None;
                true
            }
            Err(e) => {
                log::warn!("opening crop history: {e}");
                false
            }
        }
    }
}
