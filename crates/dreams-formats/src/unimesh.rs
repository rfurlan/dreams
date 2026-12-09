//! Dreams `unimesh` model-mesh container.
//!
//! Only the header and raw payload are exposed here. The 0x08/0x0c/0x10 fields are
//! recorded verbatim; their count/offset interpretation is not claimed until the loader
//! anchors confirm it.

use serde_json::{Value, json};

use crate::asset::AssetData;
use crate::error::FormatError;

pub const UNIMESH_MAGIC: u32 = 0xBAD5_0BAD;
const HEADER_BYTES: usize = 0x14;

#[derive(Clone, Debug)]
pub struct UnimeshHeader {
    pub version: u32,
    pub word_08: u32,
    pub word_0c: u32,
    pub word_10: u32,
    pub raw_words: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct Unimesh {
    pub header: UnimeshHeader,
    data: Vec<u8>,
}

impl AssetData for Unimesh {
    fn inspect(&self) -> Value {
        json!({
            "asset": "unimesh",
            "header": {
                "magic": format!("0x{:08x}", UNIMESH_MAGIC),
                "version": self.header.version,
                "word_08": self.header.word_08,
                "word_0c": self.header.word_0c,
                "word_10": self.header.word_10,
                "raw_words": self.header.raw_words,
            },
            "payload": {
                "offset": "0x14",
                "bytes": self.data.len().saturating_sub(HEADER_BYTES),
                "note": "raw payload; section semantics unverified",
            },
            "file_bytes": self.data.len(),
        })
    }
}

impl Unimesh {
    pub fn parse(data: Vec<u8>) -> Result<Self, FormatError> {
        if data.len() < HEADER_BYTES {
            return Err(FormatError::Truncated {
                what: "unimesh header",
                offset: 0,
                needed: HEADER_BYTES,
                available: data.len(),
            });
        }
        let magic = u32::from_le_bytes(data[0..4].try_into().expect("4 bytes"));
        if magic != UNIMESH_MAGIC {
            return Err(FormatError::BadMagic {
                what: "unimesh",
                expected: "0xBAD50BAD",
                found: format!("{magic:#x}"),
            });
        }
        let version = u32::from_le_bytes(data[4..8].try_into().expect("4 bytes"));
        let word_08 = u32::from_le_bytes(data[8..12].try_into().expect("4 bytes"));
        let word_0c = u32::from_le_bytes(data[12..16].try_into().expect("4 bytes"));
        let word_10 = u32::from_le_bytes(data[16..20].try_into().expect("4 bytes"));
        let mut raw_words = Vec::new();
        for offset in (0..data.len().min(0x40)).step_by(4) {
            raw_words.push(u32::from_le_bytes(
                data[offset..offset + 4].try_into().expect("4 bytes"),
            ));
        }
        Ok(Self {
            header: UnimeshHeader {
                version,
                word_08,
                word_0c,
                word_10,
                raw_words,
            },
            data,
        })
    }

    pub fn bytes(&self) -> &[u8] {
        &self.data
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncated_unimesh_is_typed_error() {
        let error = Unimesh::parse(vec![0u8; 8]).unwrap_err();
        assert!(matches!(error, FormatError::Truncated { .. }));
    }

    #[test]
    fn wrong_magic_is_typed_error() {
        let error = Unimesh::parse(vec![0u8; HEADER_BYTES]).unwrap_err();
        assert!(matches!(error, FormatError::BadMagic { .. }));
    }
}
