//! Hilbert-ordered surface samples ("Flecks").
//!
//! The 3D Hilbert order is the recursive octant curve used by the recovered brushstroke
//! sampler: a 2x2x2 Gray-code base, with oriented 4x4x4 and larger refinements. For
//! non-cubic brick grids the sampler uses the smallest enclosing power-of-two cube and
//! filters to the configured dimensions.

use serde::{Deserialize, Serialize};

use dreams_formats::Gnf;
use dreams_formats::Hsmb;

use crate::bricker::BrickTree;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BrushAtlas {
    pub width: u32,
    pub height: u32,
    pub slices: u32,
}

impl From<&Gnf> for BrushAtlas {
    fn from(gnf: &Gnf) -> Self {
        Self {
            width: gnf.texture.width,
            height: gnf.texture.height,
            slices: gnf.texture.slices,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fleck {
    pub origin: [f32; 3],
    pub normal: [f32; 3],
    pub tangent: [f32; 3],
    pub color: [f32; 3],
    pub material: u32,
    pub brush_slice: u32,
    pub projected_size: f32,
    pub world_size: f32,
    pub ordinal: u32,
    pub hilbert_key: u64,
}

pub struct FleckSampler;

impl FleckSampler {
    pub fn sample(tree: &BrickTree, atlas: &BrushAtlas, hsmb: &Hsmb) -> Vec<Fleck> {
        let dims = tree.config.dims;
        let grid = dims[0].max(dims[1]).max(dims[2]).next_power_of_two();
        let order = hilbert3d_order(grid);
        let mut key_of = vec![u64::MAX; (grid * grid * grid) as usize];
        for (index, point) in order.iter().enumerate() {
            let linear = (point[2] * grid * grid + point[1] * grid + point[0]) as usize;
            if linear < key_of.len() {
                key_of[linear] = index as u64;
            }
        }

        let palette = [
            [0.78, 0.31, 0.20],
            [0.22, 0.48, 0.72],
            [0.64, 0.63, 0.28],
            [0.42, 0.30, 0.62],
            [0.82, 0.72, 0.52],
        ];
        let mesh_count = hsmb.header.mesh_count.max(1);
        let mut flecks = Vec::with_capacity(tree.cells.len() * 4);
        for cell in &tree.cells {
            let hilbert_key = key_of[cell.brick.x as usize
                + cell.brick.y as usize * grid as usize
                + cell.brick.z as usize * grid as usize * grid as usize];
            let normal = cell.normal;
            let tangent = tangent_for(normal);
            let bitangent = cross(normal, tangent);
            let mesh_slice = if atlas.slices > 0 {
                (hilbert_key as u32 + cell.material * 17) % mesh_count
            } else {
                0
            };
            let mesh_cell_size = if let Some(mesh) = hsmb.mesh(mesh_slice as usize) {
                (mesh.vertex_count.max(1) as f32).sqrt()
            } else {
                1.0
            };
            let world_size = cell.half_extents.iter().copied().fold(0.0f32, f32::max)
                * 1.5
                * mesh_cell_size.min(2.0);
            for sample in 0..2u32 {
                let phase = sample as f32 * 0.25 + cell.material as f32 * 0.13;
                let ox = ((phase * 12.9898).sin() * 0.5).clamp(-0.7, 0.7);
                let oy = ((phase * 78.233).cos() * 0.5).clamp(-0.7, 0.7);
                let offset = [
                    tangent[0] * ox * cell.half_extents[0]
                        + bitangent[0] * oy * cell.half_extents[1],
                    tangent[1] * ox * cell.half_extents[0]
                        + bitangent[1] * oy * cell.half_extents[1],
                    tangent[2] * ox * cell.half_extents[0]
                        + bitangent[2] * oy * cell.half_extents[1],
                ];
                let p = [
                    cell.center[0] + offset[0],
                    cell.center[1] + offset[1],
                    cell.center[2] + offset[2],
                ];
                let surface = [
                    p[0] + normal[0] * 0.01,
                    p[1] + normal[1] * 0.01,
                    p[2] + normal[2] * 0.01,
                ];
                let brush_slice = if atlas.slices > 0 {
                    (hilbert_key as u32 * 4 + sample + cell.material * 17) % atlas.slices
                } else {
                    0
                };
                let color = palette[(cell.material as usize + sample as usize) % palette.len()];
                flecks.push(Fleck {
                    origin: surface,
                    normal,
                    tangent,
                    color,
                    material: cell.material,
                    brush_slice,
                    projected_size: 2.0,
                    world_size,
                    ordinal: 0,
                    hilbert_key,
                });
            }
        }
        flecks.sort_by_key(|fleck| (fleck.hilbert_key, fleck.material));
        for (ordinal, fleck) in flecks.iter_mut().enumerate() {
            fleck.ordinal = ordinal as u32;
        }
        flecks
    }
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn tangent_for(normal: [f32; 3]) -> [f32; 3] {
    let up = if normal[1].abs() < 0.95 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let cross = [
        normal[1] * up[2] - normal[2] * up[1],
        normal[2] * up[0] - normal[0] * up[2],
        normal[0] * up[1] - normal[1] * up[0],
    ];
    let length = (cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]).sqrt();
    if length <= 1.0e-6 {
        [1.0, 0.0, 0.0]
    } else {
        [cross[0] / length, cross[1] / length, cross[2] / length]
    }
}

/// Return the 3D Hilbert order for a power-of-two cube. The sequence is a bijection
/// and every consecutive pair is Manhattan-adjacent.
pub fn hilbert3d_order(grid: u32) -> Vec<[u32; 3]> {
    if grid <= 1 {
        return vec![[0, 0, 0]];
    }
    let bits = grid.trailing_zeros();
    let iterations = bits.saturating_sub(1) as i32;
    let mut points = Vec::new();
    hilbert_rec(
        [0.0, 0.0, 0.0],
        1.0,
        iterations,
        [0, 1, 2, 3, 4, 5, 6, 7],
        &mut points,
    );
    let step = 4.0 / grid as f64;
    let min = -((grid as f64 - 1.0) * step * 0.5);
    points
        .into_iter()
        .map(|point| {
            [
                ((point[0] - min) / step)
                    .round()
                    .clamp(0.0, grid as f64 - 1.0) as u32,
                ((point[1] - min) / step)
                    .round()
                    .clamp(0.0, grid as f64 - 1.0) as u32,
                ((point[2] - min) / step)
                    .round()
                    .clamp(0.0, grid as f64 - 1.0) as u32,
            ]
        })
        .collect()
}

fn hilbert_rec(
    center: [f64; 3],
    half: f64,
    iterations: i32,
    perm: [usize; 8],
    out: &mut Vec<[f64; 3]>,
) {
    let corners = [
        [center[0] - half, center[1] + half, center[2] - half],
        [center[0] - half, center[1] + half, center[2] + half],
        [center[0] - half, center[1] - half, center[2] + half],
        [center[0] - half, center[1] - half, center[2] - half],
        [center[0] + half, center[1] - half, center[2] - half],
        [center[0] + half, center[1] - half, center[2] + half],
        [center[0] + half, center[1] + half, center[2] + half],
        [center[0] + half, center[1] + half, center[2] - half],
    ];
    let vec = [
        corners[perm[0]],
        corners[perm[1]],
        corners[perm[2]],
        corners[perm[3]],
        corners[perm[4]],
        corners[perm[5]],
        corners[perm[6]],
        corners[perm[7]],
    ];
    if iterations <= 0 {
        out.extend_from_slice(&vec);
        return;
    }
    let v = perm;
    let next = [
        [v[0], v[3], v[4], v[7], v[6], v[5], v[2], v[1]],
        [v[0], v[7], v[6], v[1], v[2], v[5], v[4], v[3]],
        [v[0], v[7], v[6], v[1], v[2], v[5], v[4], v[3]],
        [v[2], v[3], v[0], v[1], v[6], v[7], v[4], v[5]],
        [v[2], v[3], v[0], v[1], v[6], v[7], v[4], v[5]],
        [v[4], v[3], v[2], v[5], v[6], v[1], v[0], v[7]],
        [v[4], v[3], v[2], v[5], v[6], v[1], v[0], v[7]],
        [v[6], v[5], v[2], v[1], v[0], v[3], v[4], v[7]],
    ];
    for i in 0..8 {
        hilbert_rec(vec[i], half * 0.5, iterations - 1, next[i], out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bricker::{BrickConfig, Bricker2};
    use crate::edit::{Edit, EditList, SdfOp, SdfPrimitive};

    #[test]
    fn four_cubed_hilbert_is_bijective_and_adjacent() {
        let order = hilbert3d_order(4);
        assert_eq!(order.len(), 64);
        let mut seen = vec![false; 64];
        for point in &order {
            let index = (point[2] * 16 + point[1] * 4 + point[0]) as usize;
            assert!(!seen[index], "duplicate {point:?}");
            seen[index] = true;
        }
        for pair in order.windows(2) {
            let dx = pair[0][0].abs_diff(pair[1][0]);
            let dy = pair[0][1].abs_diff(pair[1][1]);
            let dz = pair[0][2].abs_diff(pair[1][2]);
            assert_eq!(
                dx + dy + dz,
                1,
                "not adjacent: {:?} -> {:?}",
                pair[0],
                pair[1]
            );
        }
    }

    #[test]
    fn sampled_flecks_are_finite_and_ordered() {
        let tree = Bricker2::build(
            &EditList::new(vec![Edit {
                op: SdfOp::Union,
                primitive: SdfPrimitive::Sphere { radius: 0.9 },
                offset: [0.0; 3],
                material: 1,
            }]),
            &BrickConfig::default(),
        );
        let atlas = BrushAtlas {
            width: 256,
            height: 256,
            slices: 512,
        };
        // A synthetic HSMB is not needed for the sampler's provenance test; use the
        // first valid mesh contract only when the caller supplies real data.
        let data = synthetic_hsmb();
        let hsmb = Hsmb::parse(data).expect("synthetic HSMB");
        let flecks = FleckSampler::sample(&tree, &atlas, &hsmb);
        assert!(!flecks.is_empty());
        assert!(flecks.iter().all(|f| {
            f.origin.iter().all(|v| v.is_finite())
                && f.normal.iter().all(|v| v.is_finite())
                && f.color.iter().all(|v| v.is_finite())
                && f.hilbert_key != u64::MAX
        }));
        assert!(
            flecks
                .windows(2)
                .all(|w| w[0].hilbert_key <= w[1].hilbert_key)
        );
    }

    fn synthetic_hsmb() -> Vec<u8> {
        let mut data = Vec::new();
        data.extend_from_slice(b"HSMB");
        data.extend_from_slice(&4u32.to_le_bytes());
        data.extend_from_slice(&1u32.to_le_bytes());
        data.extend_from_slice(&8u32.to_le_bytes());
        data.extend_from_slice(&12u32.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        data.extend_from_slice(&12u32.to_le_bytes());
        for _ in 0..8 {
            data.extend_from_slice(&[0u8; 8]);
        }
        for index in [0u16, 1, 2, 1, 2, 3, 4, 5, 6, 7, 0, 1] {
            data.extend_from_slice(&index.to_le_bytes());
        }
        data
    }
}
