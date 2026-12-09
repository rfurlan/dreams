//! PS4 GNF texture container.
//!
//! The header/contents split and the AMD image-resource descriptor words follow the
//! observed Dreams files and the public GFD-Studio layout. Tile mode 13 is
//! `Thin_1DThin`: 8x8 micro-tiles in row-major order with the 6-bit x0,y0,x1,y1,x2,y2
//! interleave inside each tile.

use serde_json::{Value, json};

use crate::asset::AssetData;
use crate::error::FormatError;

const GNF_MAGIC: &[u8; 4] = b"GNF ";
const HEADER_BYTES: usize = 0x30;
const MIP_ALIGN: usize = 1024;

#[derive(Clone, Debug)]
pub struct GnfHeader {
    pub contents_size: u32,
    pub version: u8,
    pub texture_count: u8,
    pub alignment: u8,
    pub total_size: u32,
}

#[derive(Clone, Debug)]
pub struct GnfTexture {
    pub format: u32,
    pub format_name: &'static str,
    pub channel_type: u32,
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub slices: u32,
    pub base_mip: u32,
    pub last_mip: u32,
    pub tile_mode: u32,
    pub texture_type: u32,
    pub channel_order: [u32; 4],
    pub pitch: u32,
    pub data_size: u32,
    pub data_offset: usize,
    pub slice_stride: usize,
    pub mip_offsets: Vec<usize>,
}

impl GnfTexture {
    pub fn mip_count(&self) -> u32 {
        self.last_mip.saturating_sub(self.base_mip) + 1
    }

    pub fn mip_dimensions(&self, mip: u32) -> (u32, u32) {
        ((self.width >> mip).max(1), (self.height >> mip).max(1))
    }
}

#[derive(Clone, Debug)]
pub struct Gnf {
    pub header: GnfHeader,
    pub texture: GnfTexture,
    data: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rgba8Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Rgba8Image {
    /// Stable FNV-1a hash used by asset regression tests.
    pub fn rgba_hash(&self) -> u64 {
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        for byte in &self.pixels {
            hash ^= *byte as u64;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash
    }

    pub fn to_png_bytes(&self) -> Result<Vec<u8>, FormatError> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, self.width, self.height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().map_err(|e| FormatError::Invalid {
                what: "PNG encoder",
                detail: e.to_string(),
            })?;
            writer
                .write_image_data(&self.pixels)
                .map_err(|e| FormatError::Invalid {
                    what: "PNG encoder",
                    detail: e.to_string(),
                })?;
        }
        Ok(out)
    }
}

impl AssetData for Gnf {
    fn inspect(&self) -> Value {
        json!({
            "asset": "GNF",
            "header": {
                "contents_size": self.header.contents_size,
                "version": self.header.version,
                "texture_count": self.header.texture_count,
                "alignment": self.header.alignment,
                "total_size": self.header.total_size,
            },
            "texture": gnf_texture_json(&self.texture),
            "mip_range": format!("{}..{}", self.texture.base_mip, self.texture.last_mip),
            "data_offset": format!("0x{:x}", self.texture.data_offset),
            "data_size": self.texture.data_size,
            "file_bytes": self.data.len(),
        })
    }
}

fn gnf_texture_json(texture: &GnfTexture) -> Value {
    json!({
        "format": texture.format,
        "format_name": texture.format_name,
        "channel_type": texture.channel_type,
        "width": texture.width,
        "height": texture.height,
        "depth": texture.depth,
        "slices": texture.slices,
        "base_mip": texture.base_mip,
        "last_mip": texture.last_mip,
        "mip_count": texture.mip_count(),
        "tile_mode": texture.tile_mode,
        "texture_type": texture.texture_type,
        "channel_order": texture.channel_order,
        "pitch": texture.pitch,
        "data_offset": format!("0x{:x}", texture.data_offset),
        "data_size": texture.data_size,
        "slice_stride": texture.slice_stride,
        "mip_offsets": texture.mip_offsets,
    })
}

impl Gnf {
    pub fn parse(data: Vec<u8>) -> Result<Self, FormatError> {
        if data.len() < HEADER_BYTES {
            return Err(FormatError::Truncated {
                what: "GNF header",
                offset: 0,
                needed: HEADER_BYTES,
                available: data.len(),
            });
        }
        if &data[..4] != GNF_MAGIC {
            return Err(FormatError::BadMagic {
                what: "GNF",
                expected: "GNF ",
                found: String::from_utf8_lossy(&data[..4]).into_owned(),
            });
        }

        let contents_size = u32_at(&data, 0x04, "GNF contents size")?;
        let version = data[0x08];
        let texture_count = data[0x09];
        let alignment = data[0x0a];
        let total_size = u32_at(&data, 0x0c, "GNF total size")?;
        let word1 = u32_at(&data, 0x14, "GNF descriptor word1")?;
        let word2 = u32_at(&data, 0x18, "GNF descriptor word2")?;
        let word3 = u32_at(&data, 0x1c, "GNF descriptor word3")?;
        let word4 = u32_at(&data, 0x20, "GNF descriptor word4")?;
        let word5 = u32_at(&data, 0x24, "GNF descriptor word5")?;
        let data_size = u32_at(&data, 0x2c, "GNF pixel-data size")?;

        let data_offset =
            8usize
                .checked_add(contents_size as usize)
                .ok_or_else(|| FormatError::Invalid {
                    what: "GNF",
                    detail: "contents size overflows address space".into(),
                })?;
        let data_end =
            data_offset
                .checked_add(data_size as usize)
                .ok_or_else(|| FormatError::Invalid {
                    what: "GNF",
                    detail: "pixel-data size overflows address space".into(),
                })?;
        if data_end > data.len() {
            return Err(FormatError::Truncated {
                what: "GNF pixel data",
                offset: data_offset,
                needed: data_size as usize,
                available: data.len().saturating_sub(data_offset),
            });
        }

        let format = (word1 >> 20) & 0x3f;
        let channel_type = (word1 >> 26) & 0x0f;
        let width = (word2 & 0x3fff) + 1;
        let height = ((word2 >> 14) & 0x3fff) + 1;
        let channel_order = [
            word3 & 0x7,
            (word3 >> 3) & 0x7,
            (word3 >> 6) & 0x7,
            (word3 >> 9) & 0x7,
        ];
        let base_mip = (word3 >> 12) & 0x0f;
        let last_mip = (word3 >> 16) & 0x0f;
        let tile_mode = (word3 >> 20) & 0x1f;
        let texture_type = (word3 >> 28) & 0x0f;
        let depth = (word4 & 0x1fff) + 1;
        let pitch = ((word4 >> 13) & 0x3fff) + 1;
        let slices = ((word5 >> 13) & 0x1fff) + 1;

        if width == 0 || height == 0 || slices == 0 || last_mip < base_mip {
            return Err(FormatError::Invalid {
                what: "GNF descriptor",
                detail: format!(
                    "invalid dimensions {width}x{height}, slices {slices}, mips {base_mip}..{last_mip}"
                ),
            });
        }
        let mip_alignment = block_bytes(format)
            .map(|bytes| bytes * 64)
            .unwrap_or(MIP_ALIGN);
        let mut mip_offsets = Vec::with_capacity((last_mip - base_mip + 1) as usize);
        let mut cumulative = 0usize;
        let mut mip_table_supported = true;
        for mip in base_mip..=last_mip {
            let (w, h) = ((width >> mip).max(1), (height >> mip).max(1));
            let Ok(size) = surface_size(format, w, h, 1) else {
                mip_table_supported = false;
                break;
            };
            mip_offsets.push(cumulative);
            cumulative = align_up(cumulative + size, mip_alignment);
        }
        let slice_stride = (data_size as usize) / slices as usize;
        if slice_stride == 0 {
            return Err(FormatError::Invalid {
                what: "GNF slices",
                detail: "zero slice stride".into(),
            });
        }
        if mip_table_supported && cumulative > slice_stride {
            return Err(FormatError::Invalid {
                what: "GNF mip table",
                detail: format!(
                    "mip chain needs {cumulative} bytes but slice stride is {slice_stride}"
                ),
            });
        }
        if !mip_table_supported {
            mip_offsets.clear();
        }

        Ok(Self {
            header: GnfHeader {
                contents_size,
                version,
                texture_count,
                alignment,
                total_size,
            },
            texture: GnfTexture {
                format,
                format_name: format_name(format),
                channel_type,
                width,
                height,
                depth,
                slices,
                base_mip,
                last_mip,
                tile_mode,
                texture_type,
                channel_order,
                pitch,
                data_size,
                data_offset,
                slice_stride,
                mip_offsets,
            },
            data,
        })
    }

    /// Decode one array slice at mip 0. BC7 is the only codec required by the port.
    pub fn decode_slice(&self, slice: u32) -> Result<Rgba8Image, FormatError> {
        if slice >= self.texture.slices {
            return Err(FormatError::Invalid {
                what: "GNF slice",
                detail: format!("slice {slice} out of range 0..{}", self.texture.slices),
            });
        }
        if self.texture.format != 0x29 {
            return Err(FormatError::Unsupported {
                what: "GNF codec",
                detail: format!(
                    "{} is not BC7; only BC7 slices are decoded",
                    self.texture.format_name
                ),
            });
        }
        if self.texture.tile_mode != 13 && self.texture.tile_mode != 0 {
            return Err(FormatError::Unsupported {
                what: "GNF tile mode",
                detail: format!(
                    "tile mode {} is not Thin_1DThin (13) or linear (0)",
                    self.texture.tile_mode
                ),
            });
        }

        let width = self.texture.width;
        let height = self.texture.height;
        let blocks_x = width.div_ceil(4);
        let blocks_y = height.div_ceil(4);
        let base = self
            .texture
            .data_offset
            .checked_add(slice as usize * self.texture.slice_stride)
            .ok_or_else(|| FormatError::Invalid {
                what: "GNF slice",
                detail: "slice offset overflow".into(),
            })?;
        let mut pixels = vec![0u8; width as usize * height as usize * 4];
        let mut block = [0u8; 64];

        for by in 0..blocks_y {
            for bx in 0..blocks_x {
                let stored = if self.texture.tile_mode == 13 {
                    tile13_block_index(bx, by, blocks_x)
                } else {
                    (by * blocks_x + bx) as usize
                };
                let src = base + stored * 16;
                let src_end = src + 16;
                if src_end > self.data.len() {
                    return Err(FormatError::Truncated {
                        what: "GNF BC7 block",
                        offset: src,
                        needed: 16,
                        available: self.data.len().saturating_sub(src),
                    });
                }
                bcdec_rs::bc7(&self.data[src..src_end], &mut block, 16);
                for yy in 0..4u32 {
                    let y = by * 4 + yy;
                    if y >= height {
                        continue;
                    }
                    for xx in 0..4u32 {
                        let x = bx * 4 + xx;
                        if x >= width {
                            continue;
                        }
                        let dst = ((y * width + x) * 4) as usize;
                        let src_px = ((yy * 4 + xx) * 4) as usize;
                        pixels[dst..dst + 4].copy_from_slice(&block[src_px..src_px + 4]);
                    }
                }
            }
        }

        Ok(Rgba8Image {
            width,
            height,
            pixels,
        })
    }

    pub fn bytes(&self) -> &[u8] {
        &self.data
    }
}

fn format_name(format: u32) -> &'static str {
    match format {
        0x01 => "R8_UNORM",
        0x0a => "R8G8B8A8_UNORM",
        0x23 => "BC1",
        0x24 => "BC2",
        0x25 => "BC3",
        0x26 => "BC4",
        0x27 => "BC5",
        0x28 => "BC6",
        0x29 => "BC7",
        _ => "unknown",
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

fn align_up(value: usize, alignment: usize) -> usize {
    value.div_ceil(alignment) * alignment
}

fn block_bytes(format: u32) -> Result<usize, FormatError> {
    match format {
        0x23 | 0x26 => Ok(8),
        0x24 | 0x25 | 0x27 | 0x28 | 0x29 => Ok(16),
        _ => Err(FormatError::Unsupported {
            what: "GNF codec",
            detail: format!("surface format {format:#x} is not block-compressed"),
        }),
    }
}

fn surface_size(format: u32, width: u32, height: u32, depth: u32) -> Result<usize, FormatError> {
    let block = block_bytes(format)?;
    let bx = width.div_ceil(4) as usize;
    let by = height.div_ceil(4) as usize;
    Ok(bx * by * block * depth as usize)
}

/// Thin_1DThin micro-tile index: 8x8 blocks in row-major tile order, with the
/// x0,y0,x1,y1,x2,y2 interleave inside each tile.
fn tile13_block_index(bx: u32, by: u32, blocks_x: u32) -> usize {
    let tiles_x = blocks_x.div_ceil(8);
    let tile = (by / 8) * tiles_x + bx / 8;
    let lx = bx & 7;
    let ly = by & 7;
    let mut local = 0usize;
    for bit in 0..3 {
        local |= (((lx >> bit) & 1) as usize) << (2 * bit);
        local |= (((ly >> bit) & 1) as usize) << (2 * bit + 1);
    }
    tile as usize * 64 + local
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_index_is_a_bijection_for_an_8x8_tile() {
        let mut seen = [false; 64];
        for by in 0..8 {
            for bx in 0..8 {
                let index = tile13_block_index(bx, by, 8);
                assert!(!seen[index]);
                seen[index] = true;
            }
        }
        assert!(seen.into_iter().all(|v| v));
    }

    #[test]
    fn tile_index_interleaves_x_before_y() {
        assert_eq!(tile13_block_index(1, 0, 8), 1);
        assert_eq!(tile13_block_index(0, 1, 8), 2);
        assert_eq!(tile13_block_index(2, 0, 8), 4);
        assert_eq!(tile13_block_index(0, 2, 8), 8);
    }
}
