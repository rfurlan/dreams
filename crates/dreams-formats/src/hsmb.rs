//! HSMB brushstroke mesh bundle.
//!
//! Observed layout (Dreams `brushstroke_meshes.bin`, 5,936,526 bytes):
//! ```text
//! 0x00 u32 magic "HSMB"
//! 0x04 u32 version (4)
//! 0x08 u32 mesh_count (896)
//! 0x0c u32 vertex_count (318836)
//! 0x10 u32 index_count (1687533)
//! 0x14 table: mesh_count * 12-byte (vertex_start, index_start, index_count)
//!      vertex stream: vertex_count * 8 bytes
//!      index stream: index_count * u16
//! ```
//! The three streams exactly fill the observed file. Vertex fields are exposed raw
//! until the loader semantics are confirmed; indices are validated against the local
//! mesh vertex range.

use serde_json::{Value, json};

use crate::asset::AssetData;
use crate::error::FormatError;

const HEADER_BYTES: usize = 0x14;
const TABLE_OFFSET: usize = 0x14;
const TABLE_STRIDE: usize = 12;
const VERTEX_STRIDE: usize = 8;

#[derive(Clone, Debug)]
pub struct HsmbHeader {
    pub version: u32,
    pub mesh_count: u32,
    pub vertex_count: u32,
    pub index_count: u32,
}

#[derive(Clone, Debug)]
pub struct BrushMesh {
    pub index: usize,
    pub vertex_start: u32,
    pub vertex_count: u32,
    pub index_start: u32,
    pub index_count: u32,
    pub max_index: Option<u16>,
    pub valid: bool,
}

#[derive(Clone, Debug)]
pub struct Hsmb {
    pub header: HsmbHeader,
    pub meshes: Vec<BrushMesh>,
    data: Vec<u8>,
    vertex_offset: usize,
    index_offset: usize,
}

impl AssetData for Hsmb {
    fn inspect(&self) -> Value {
        let valid = self.meshes.iter().filter(|m| m.valid).count();
        let first: Vec<Value> = self
            .meshes
            .iter()
            .take(8)
            .map(|m| {
                json!({
                    "index": m.index,
                    "vertex_start": m.vertex_start,
                    "vertex_count": m.vertex_count,
                    "index_start": m.index_start,
                    "index_count": m.index_count,
                    "max_index": m.max_index,
                    "valid": m.valid,
                })
            })
            .collect();
        json!({
            "asset": "HSMB",
            "header": {
                "version": self.header.version,
                "mesh_count": self.header.mesh_count,
                "vertex_count": self.header.vertex_count,
                "index_count": self.header.index_count,
            },
            "layout": {
                "table_offset": format!("0x{TABLE_OFFSET:x}"),
                "table_stride": TABLE_STRIDE,
                "vertex_offset": format!("0x{:x}", self.vertex_offset),
                "vertex_stride": VERTEX_STRIDE,
                "index_offset": format!("0x{:x}", self.index_offset),
                "index_stride": 2,
                "file_bytes": self.data.len(),
                "trailing_bytes": self.data.len().saturating_sub(
                    self.index_offset + self.header.index_count as usize * 2
                ),
            },
            "meshes": {
                "validated": valid,
                "invalid": self.meshes.len() - valid,
                "first": first,
            },
            "first_vertex_raw": self.meshes.first().and_then(|m| {
                self.raw_vertex(m.vertex_start as usize)
            }),
        })
    }
}

impl Hsmb {
    pub fn parse(data: Vec<u8>) -> Result<Self, FormatError> {
        if data.len() < HEADER_BYTES {
            return Err(FormatError::Truncated {
                what: "HSMB header",
                offset: 0,
                needed: HEADER_BYTES,
                available: data.len(),
            });
        }
        if &data[..4] != b"HSMB" {
            return Err(FormatError::BadMagic {
                what: "HSMB",
                expected: "HSMB",
                found: String::from_utf8_lossy(&data[..4]).into_owned(),
            });
        }
        let version = u32_at(&data, 0x04, "HSMB version")?;
        let mesh_count = u32_at(&data, 0x08, "HSMB mesh count")?;
        let vertex_count = u32_at(&data, 0x0c, "HSMB vertex count")?;
        let total_index_count = u32_at(&data, 0x10, "HSMB index count")?;
        if mesh_count == 0 {
            return Err(FormatError::Invalid {
                what: "HSMB",
                detail: "zero meshes".into(),
            });
        }
        if version != 4 {
            return Err(FormatError::Unsupported {
                what: "HSMB version",
                detail: format!("{version}; only version 4 is decoded"),
            });
        }

        let table_bytes =
            mesh_count
                .checked_mul(TABLE_STRIDE as u32)
                .ok_or_else(|| FormatError::Invalid {
                    what: "HSMB table",
                    detail: "mesh table size overflow".into(),
                })? as usize;
        let vertex_offset =
            TABLE_OFFSET
                .checked_add(table_bytes)
                .ok_or_else(|| FormatError::Invalid {
                    what: "HSMB",
                    detail: "vertex offset overflow".into(),
                })?;
        let vertex_bytes = (vertex_count as usize)
            .checked_mul(VERTEX_STRIDE)
            .ok_or_else(|| FormatError::Invalid {
                what: "HSMB",
                detail: "vertex stream size overflow".into(),
            })?;
        let index_offset =
            vertex_offset
                .checked_add(vertex_bytes)
                .ok_or_else(|| FormatError::Invalid {
                    what: "HSMB",
                    detail: "index offset overflow".into(),
                })?;
        let index_bytes =
            (total_index_count as usize)
                .checked_mul(2)
                .ok_or_else(|| FormatError::Invalid {
                    what: "HSMB",
                    detail: "index stream size overflow".into(),
                })?;
        let data_end =
            index_offset
                .checked_add(index_bytes)
                .ok_or_else(|| FormatError::Invalid {
                    what: "HSMB",
                    detail: "stream end overflow".into(),
                })?;
        if data_end > data.len() {
            return Err(FormatError::Truncated {
                what: "HSMB streams",
                offset: index_offset,
                needed: index_bytes,
                available: data.len().saturating_sub(index_offset),
            });
        }

        let mut meshes = Vec::with_capacity(mesh_count as usize);
        for index in 0..mesh_count as usize {
            let offset = TABLE_OFFSET + index * TABLE_STRIDE;
            let vertex_start =
                u32::from_le_bytes(data[offset..offset + 4].try_into().expect("4 bytes"));
            let index_start =
                u32::from_le_bytes(data[offset + 4..offset + 8].try_into().expect("4 bytes"));
            let index_count =
                u32::from_le_bytes(data[offset + 8..offset + 12].try_into().expect("4 bytes"));
            let next_vertex_start = if index + 1 < mesh_count as usize {
                let next = TABLE_OFFSET + (index + 1) * TABLE_STRIDE;
                u32::from_le_bytes(data[next..next + 4].try_into().expect("4 bytes"))
            } else {
                vertex_count
            };
            let vertex_count_for_mesh = next_vertex_start.saturating_sub(vertex_start);
            let mut max_index = None;
            let mut valid = vertex_start <= vertex_count
                && next_vertex_start <= vertex_count
                && index_start
                    .checked_add(index_count)
                    .is_some_and(|end| end <= total_index_count);
            if valid && index_count > 0 {
                let first = index_offset + index_start as usize * 2;
                let end = first + index_count as usize * 2;
                if end <= data.len() {
                    for bytes in data[first..end].chunks_exact(2) {
                        let value = u16::from_le_bytes([bytes[0], bytes[1]]);
                        if value as u32 >= vertex_count_for_mesh {
                            valid = false;
                        }
                        max_index = Some(max_index.map_or(value, |m: u16| m.max(value)));
                    }
                } else {
                    valid = false;
                }
            }
            meshes.push(BrushMesh {
                index,
                vertex_start,
                vertex_count: vertex_count_for_mesh,
                index_start,
                index_count,
                max_index,
                valid,
            });
        }

        Ok(Self {
            header: HsmbHeader {
                version,
                mesh_count,
                vertex_count,
                index_count: total_index_count,
            },
            meshes,
            data,
            vertex_offset,
            index_offset,
        })
    }

    pub fn raw_vertex(&self, vertex: usize) -> Option<[u16; 4]> {
        if vertex >= self.header.vertex_count as usize {
            return None;
        }
        let offset = self.vertex_offset + vertex * VERTEX_STRIDE;
        Some([
            u16::from_le_bytes(self.data[offset..offset + 2].try_into().ok()?),
            u16::from_le_bytes(self.data[offset + 2..offset + 4].try_into().ok()?),
            u16::from_le_bytes(self.data[offset + 4..offset + 6].try_into().ok()?),
            u16::from_le_bytes(self.data[offset + 6..offset + 8].try_into().ok()?),
        ])
    }

    pub fn mesh_indices(&self, mesh: &BrushMesh) -> Result<Vec<u16>, FormatError> {
        let start = self.index_offset + mesh.index_start as usize * 2;
        let end = start + mesh.index_count as usize * 2;
        if end > self.data.len() {
            return Err(FormatError::Truncated {
                what: "HSMB mesh indices",
                offset: start,
                needed: mesh.index_count as usize * 2,
                available: self.data.len().saturating_sub(start),
            });
        }
        Ok(self.data[start..end]
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect())
    }

    pub fn mesh(&self, index: usize) -> Option<&BrushMesh> {
        self.meshes.get(index)
    }

    pub fn first_valid_mesh(&self) -> Option<&BrushMesh> {
        self.meshes.iter().find(|m| m.valid)
    }

    /// Atlas layer carried by the first vertex of a mesh. The fourth `u16` in the
    /// observed 8-byte vertices ranges 0..=511 and matches the brush atlas layer count.
    pub fn mesh_atlas_slice(&self, index: usize) -> Option<u32> {
        let mesh = self.mesh(index)?;
        self.raw_vertex(mesh.vertex_start as usize)
            .map(|vertex| vertex[3] as u32)
    }

    pub fn bytes(&self) -> &[u8] {
        &self.data
    }
}

fn u32_at(data: &[u8], offset: usize, what: &'static str) -> Result<u32, FormatError> {
    let end = offset + 4;
    if end > data.len() {
        return Err(FormatError::Truncated {
            what,
            offset,
            needed: 4,
            available: data.len().saturating_sub(offset),
        });
    }
    Ok(u32::from_le_bytes(
        data[offset..end].try_into().expect("4 bytes"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncated_mesh_fixture_is_typed_error() {
        let data = b"HSMB".to_vec();
        let error = Hsmb::parse(data).unwrap_err();
        assert!(matches!(error, FormatError::Truncated { .. }));
    }

    #[test]
    fn malformed_counts_fail_bounds() {
        let mut data = vec![0u8; HEADER_BYTES];
        data[..4].copy_from_slice(b"HSMB");
        data[0x04..0x08].copy_from_slice(&4u32.to_le_bytes());
        data[0x08..0x0c].copy_from_slice(&1u32.to_le_bytes());
        data[0x0c..0x10].copy_from_slice(&100u32.to_le_bytes());
        data[0x10..0x14].copy_from_slice(&100u32.to_le_bytes());
        let error = Hsmb::parse(data).unwrap_err();
        assert!(matches!(error, FormatError::Truncated { .. }));
    }
}
