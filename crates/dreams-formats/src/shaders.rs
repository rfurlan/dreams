//! PS4 `dd.shaders` container.
//!
//! Observed layout: magic `0x12345678`, slot count at `0x04`, 604 16-byte records from
//! `0x20` (`u32 offset`, `u32 size`, `u64 hash`). Non-empty records point at `OrbShdr`
//! blobs or shader metadata. Invalid record bounds are exposed, not treated as panics.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::asset::AssetData;
use crate::error::FormatError;

const SHADER_MAGIC: u32 = 0x1234_5678;
const TABLE_OFFSET: usize = 0x20;
const RECORD_STRIDE: usize = 16;

#[derive(Clone, Debug)]
pub struct ShaderRecord {
    pub index: usize,
    pub offset: u32,
    pub size: u32,
    pub hash: u64,
    pub contained: bool,
}

#[derive(Clone, Debug)]
pub struct ShaderPackage {
    pub records: Vec<ShaderRecord>,
    data: Vec<u8>,
}

impl AssetData for ShaderPackage {
    fn inspect(&self) -> Value {
        let nonempty = self.records.iter().filter(|r| r.size != 0).count();
        let contained = self
            .records
            .iter()
            .filter(|r| r.size != 0 && r.contained)
            .count();
        let orb = self.orb_offsets();
        let strings = self.interface_strings(32);
        json!({
            "asset": "dd.shaders",
            "magic": format!("0x{SHADER_MAGIC:08x}"),
            "slots": self.records.len(),
            "nonempty": nonempty,
            "contained_records": contained,
            "invalid_records": nonempty.saturating_sub(contained),
            "orb_shdr_occurrences": orb.len(),
            "orb_shdr_contained": self
                .records
                .iter()
                .filter(|r| r.contained && self.record_contains_orb(r))
                .count(),
            "table_offset": format!("0x{TABLE_OFFSET:x}"),
            "record_stride": RECORD_STRIDE,
            "file_bytes": self.data.len(),
            "first_records": self.records.iter().take(8).map(|r| json!({
                "index": r.index,
                "offset": format!("0x{:x}", r.offset),
                "size": r.size,
                "hash": format!("0x{:016x}", r.hash),
                "contained": r.contained,
            })).collect::<Vec<_>>(),
            "interface_strings": strings,
        })
    }
}

impl ShaderPackage {
    pub fn parse(data: Vec<u8>) -> Result<Self, FormatError> {
        if data.len() < TABLE_OFFSET {
            return Err(FormatError::Truncated {
                what: "dd.shaders header",
                offset: 0,
                needed: TABLE_OFFSET,
                available: data.len(),
            });
        }
        let magic = u32::from_le_bytes(data[0..4].try_into().expect("4 bytes"));
        if magic != SHADER_MAGIC {
            return Err(FormatError::BadMagic {
                what: "dd.shaders",
                expected: "0x12345678",
                found: format!("{magic:#x}"),
            });
        }
        let count = u32::from_le_bytes(data[4..8].try_into().expect("4 bytes")) as usize;
        let table_end = TABLE_OFFSET
            .checked_add(count.saturating_mul(RECORD_STRIDE))
            .ok_or_else(|| FormatError::Invalid {
                what: "dd.shaders",
                detail: "record table overflow".into(),
            })?;
        if table_end > data.len() {
            return Err(FormatError::Truncated {
                what: "dd.shaders record table",
                offset: TABLE_OFFSET,
                needed: count.saturating_mul(RECORD_STRIDE),
                available: data.len().saturating_sub(TABLE_OFFSET),
            });
        }

        let mut records = Vec::with_capacity(count);
        for index in 0..count {
            let offset = TABLE_OFFSET + index * RECORD_STRIDE;
            let record_offset =
                u32::from_le_bytes(data[offset..offset + 4].try_into().expect("4 bytes"));
            let size =
                u32::from_le_bytes(data[offset + 4..offset + 8].try_into().expect("4 bytes"));
            let hash =
                u64::from_le_bytes(data[offset + 8..offset + 16].try_into().expect("8 bytes"));
            let contained = size == 0
                || record_offset
                    .checked_add(size)
                    .is_some_and(|end| end as usize <= data.len());
            records.push(ShaderRecord {
                index,
                offset: record_offset,
                size,
                hash,
                contained,
            });
        }
        Ok(Self { records, data })
    }

    pub fn record_bytes(&self, record: &ShaderRecord) -> Option<&[u8]> {
        if !record.contained || record.size == 0 {
            return None;
        }
        let start = record.offset as usize;
        let end = start + record.size as usize;
        self.data.get(start..end)
    }

    pub fn orb_offsets(&self) -> Vec<usize> {
        let needle = b"OrbShdr";
        self.data
            .windows(needle.len())
            .enumerate()
            .filter_map(|(index, bytes)| (bytes == needle).then_some(index))
            .collect()
    }

    pub fn record_contains_orb(&self, record: &ShaderRecord) -> bool {
        self.record_bytes(record)
            .is_some_and(|bytes| bytes.windows(7).any(|w| w == b"OrbShdr"))
    }

    pub fn interface_strings(&self, limit: usize) -> Vec<String> {
        let mut seen = BTreeSet::new();
        for record in &self.records {
            let Some(bytes) = self.record_bytes(record) else {
                continue;
            };
            for text in printable_runs(bytes) {
                if !is_interface_name(&text) {
                    continue;
                }
                if seen.len() >= limit {
                    return seen.into_iter().collect();
                }
                seen.insert(text);
            }
        }
        seen.into_iter().collect()
    }

    pub fn bytes(&self) -> &[u8] {
        &self.data
    }
}

fn is_interface_name(text: &str) -> bool {
    let trimmed = text.trim_matches(|c: char| c == ' ' || c == '\0');
    if trimmed.len() < 3 || trimmed.len() > 96 {
        return false;
    }
    trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '(' | ')'))
        && (trimmed.contains('.') || trimmed.starts_with("S_") || trimmed.starts_with('('))
}

fn printable_runs(bytes: &[u8]) -> impl Iterator<Item = String> + '_ {
    let mut runs = Vec::new();
    let mut start = 0usize;
    let mut current = Vec::new();
    for (index, &byte) in bytes.iter().enumerate() {
        if byte.is_ascii_graphic() || byte == b' ' {
            if current.is_empty() {
                start = index;
            }
            current.push(byte);
        } else {
            if current.len() >= 4 {
                let text = String::from_utf8_lossy(&current).into_owned();
                if text.chars().any(|c| c.is_ascii_alphabetic()) {
                    runs.push(text);
                }
            }
            current.clear();
        }
    }
    if current.len() >= 4 {
        let text = String::from_utf8_lossy(&current).into_owned();
        if text.chars().any(|c| c.is_ascii_alphabetic()) {
            runs.push(text);
        }
    }
    let _ = start;
    runs.into_iter()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncated_shader_fixture_is_typed_error() {
        let error = ShaderPackage::parse(vec![0u8; 4]).unwrap_err();
        assert!(matches!(error, FormatError::Truncated { .. }));
    }

    #[test]
    fn printable_runs_finds_interface_names() {
        let text: Vec<String> = printable_runs(b"\0\0ps.pos\0TEXCOORD\0").collect();
        assert!(text.iter().any(|s| s == "ps.pos"));
    }
}
