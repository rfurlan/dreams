//! UGC/level container reader.
//!
//! The dev-level container has not been decoded yet. This type exists so callers have a
//! typed boundary and `RENDERER.md` can mark the CSG/UGC reader blocked rather than
//! silently treating an opaque zip payload as an edit list.

use serde_json::{Value, json};

use crate::asset::AssetData;
use crate::error::FormatError;

pub struct Level {
    raw_bytes: usize,
}

impl Level {
    pub fn parse(data: Vec<u8>) -> Result<Self, FormatError> {
        Err(FormatError::LevelUnresolved(format!(
            "{} bytes read; UGC record layout is not confirmed",
            data.len()
        )))
    }

    pub fn raw_bytes(&self) -> usize {
        self.raw_bytes
    }
}

impl AssetData for Level {
    fn inspect(&self) -> Value {
        json!({
            "asset": "level",
            "bytes": self.raw_bytes,
            "status": "blocked: UGC record layout is not confirmed",
        })
    }
}
