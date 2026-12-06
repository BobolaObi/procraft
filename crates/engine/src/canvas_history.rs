use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::document::{Document, LayerId};

/// Compressed with applz4. Shared while an artwork saves and when it is opened.
#[derive(Clone)]
pub struct Pixels(pub Arc<Vec<u8>>);

impl Pixels {
    pub fn pack(bytes: &[u8]) -> Self {
        Self(Arc::new(crate::applz4::encode(bytes)))
    }

    pub fn fits(&self, len: usize) -> bool {
        crate::applz4::decoded_size(&self.0, len) == Some(len)
    }

    pub fn unpack(&self, len: usize) -> Option<Vec<u8>> {
        crate::applz4::decode(&self.0, len).filter(|bytes| bytes.len() == len)
    }
}

impl Serialize for Pixels {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        (crate::zip::crc32(&self.0), crate::base64::encode(&self.0)).serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Pixels {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let (checksum, text) = <(u32, std::borrow::Cow<'_, str>)>::deserialize(deserializer)?;
        crate::base64::decode(&text)
            .filter(|bytes| crate::zip::crc32(bytes) == checksum)
            .map(|bytes| Self(Arc::new(bytes)))
            .ok_or_else(|| serde::de::Error::custom("invalid history pixels"))
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Region<P = Pixels> {
    pub layer: LayerId,
    pub rect: [i32; 4],
    pub pixels: P,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Store {
    pub kind: u32,
    pub planes: Vec<LayerId>,
}

#[derive(Clone, Deserialize, Serialize)]
pub enum Selection<P = Pixels> {
    Clear,
    Mask(P),
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Step<P = Pixels> {
    pub made: u64,
    pub name: Option<String>,
    pub doc: Option<Box<Document>>,
    pub pixels: Vec<Region<P>>,
    pub selection: Option<Selection<P>>,
    pub flip: Option<(Vec<LayerId>, bool)>,
    pub stores: Vec<(LayerId, Option<Store>)>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct History<P = Pixels> {
    pub steps_made: u64,
    pub undo: Vec<Step<P>>,
    pub redo: Vec<Step<P>>,
    pub selection: Option<P>,
    pub layers: Vec<(LayerId, P)>,
    pub stores: Vec<(LayerId, Store)>,
    pub next_plane: u64,
}
