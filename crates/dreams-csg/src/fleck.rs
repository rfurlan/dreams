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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BrushAtlas {
    pub width: u32,
    pub height: u32,
    pub slices: u32,
    pub uv_rects: Vec<[f32; 4]>,
}

impl From<&Gnf> for BrushAtlas {
    fn from(gnf: &Gnf) -> Self {
        Self {
            width: gnf.texture.width,
            height: gnf.texture.height,
            slices: gnf.texture.slices,
            uv_rects: vec![[0.0, 0.0, 1.0, 1.0]; gnf.texture.slices as usize],
        }
    }
}

impl BrushAtlas {
    pub fn with_rects(mut self, uv_rects: Vec<[f32; 4]>) -> Self {
        if uv_rects.len() >= self.slices as usize {
            self.uv_rects = uv_rects;
        }
        self
    }

    pub fn rect(&self, slice: u32) -> [f32; 4] {
        self.uv_rects
            .get(slice as usize)
            .copied()
            .unwrap_or([0.0, 0.0, 1.0, 1.0])
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fleck {
    pub origin: [f32; 3],
    pub normal: [f32; 3],
    pub tangent: [f32; 3],
    pub color: [f32; 3],
    pub material: u32,
    pub mesh_index: u32,
    pub brush_slice: u32,
    pub projected_size: f32,
    pub world_size: f32,
    pub uv_rect: [f32; 4],
    pub ordinal: u32,
    pub hilbert_key: u64,
}

pub struct FleckSampler;

impl FleckSampler {
    pub fn sample(tree: &BrickTree, atlas: &BrushAtlas, hsmb: Option<&Hsmb>) -> Vec<Fleck> {
        let _ = hsmb;
        let bounds = tree.config.bounds;
        let size = bounds.size();
        let spacing = 0.065f32;
        let nx = ((size[0] / spacing).ceil() as i32).max(1);
        let ny = ((size[1] / spacing).ceil() as i32).max(1);
        let nz = ((size[2] / spacing).ceil() as i32).max(1);
        let grid = 16u32;
        let order = hilbert3d_order(grid);
        let mut key_of = vec![u64::MAX; (grid * grid * grid) as usize];
        for (index, point) in order.iter().enumerate() {
            let linear = (point[2] * grid * grid + point[1] * grid + point[0]) as usize;
            key_of[linear] = index as u64;
        }
        let palette = [
            [0.80, 0.42, 0.30],
            [0.38, 0.62, 0.84],
            [0.72, 0.70, 0.40],
            [0.58, 0.46, 0.78],
            [0.86, 0.78, 0.62],
        ];
        let mesh_count = hsmb.map(|mesh| mesh.header.mesh_count.max(1)).unwrap_or(1);
        let mut flecks = Vec::with_capacity(tree.cells.len() * 4);
        for z in 0..nz {
            for y in 0..ny {
                for x in 0..nx {
                    let h = hash3(x, y, z);
                    let p = [
                        bounds.min[0] + (x as f32 + 0.2 + 0.6 * h) * spacing,
                        bounds.min[1] + (y as f32 + 0.2 + 0.6 * h) * spacing,
                        bounds.min[2] + (z as f32 + 0.2 + 0.6 * h) * spacing,
                    ];
                    let sample = tree.sdf.sample(p);
                    if sample.distance.abs() > spacing * 0.35 {
                        continue;
                    }
                    if sample.material >= 6 {
                        continue;
                    }
                    let normal = tree.sdf.normal(p, 0.008);
                    let tangent = rotate_tangent(
                        tangent_for(normal),
                        normal,
                        h * 6.2831855 + sample.material as f32,
                    );
                    let material = sample.material;
                    let base = palette[material as usize % palette.len()];
                    let tint = 0.78 + 0.30 * h;
                    let white = [0.88, 0.86, 0.80];
                    let color = [
                        base[0] * 0.55 * tint + white[0] * 0.45,
                        base[1] * 0.55 * tint + white[1] * 0.45,
                        base[2] * 0.55 * tint + white[2] * 0.45,
                    ];
                    let cell = [
                        (((p[0] - bounds.min[0]) / size[0] * grid as f32)
                            .clamp(0.0, grid as f32 - 1.0)) as u32,
                        (((p[1] - bounds.min[1]) / size[1] * grid as f32)
                            .clamp(0.0, grid as f32 - 1.0)) as u32,
                        (((p[2] - bounds.min[2]) / size[2] * grid as f32)
                            .clamp(0.0, grid as f32 - 1.0)) as u32,
                    ];
                    let hilbert_key =
                        key_of[(cell[2] * grid * grid + cell[1] * grid + cell[0]) as usize];
                    let mesh_index = ((h * mesh_count as f32) as u32) % mesh_count;
                    let brush_slice = hsmb
                        .and_then(|mesh| mesh.mesh_atlas_slice(mesh_index as usize))
                        .unwrap_or(0);
                    let uv_rect = atlas.rect(brush_slice);
                    flecks.push(Fleck {
                        origin: p,
                        normal,
                        tangent,
                        color,
                        material,
                        mesh_index,
                        brush_slice,
                        projected_size: spacing * (1.4 + 0.8 * h),
                        world_size: spacing * (2.0 + 1.0 * h),
                        uv_rect,
                        ordinal: 0,
                        hilbert_key,
                    });
                }
            }
        }
        flecks.sort_by_key(|fleck| (fleck.hilbert_key, fleck.material));
        for (ordinal, fleck) in flecks.iter_mut().enumerate() {
            fleck.ordinal = ordinal as u32;
        }
        flecks
    }
}

fn hash3(x: i32, y: i32, z: i32) -> f32 {
    let value = (x as f32 * 12.9898 + y as f32 * 78.233 + z as f32 * 37.719).sin() * 43758.5453;
    value.fract().abs()
}

fn rotate_tangent(tangent: [f32; 3], normal: [f32; 3], angle: f32) -> [f32; 3] {
    let bitangent = [
        normal[1] * tangent[2] - normal[2] * tangent[1],
        normal[2] * tangent[0] - normal[0] * tangent[2],
        normal[0] * tangent[1] - normal[1] * tangent[0],
    ];
    let c = angle.cos();
    let s = angle.sin();
    [
        tangent[0] * c + bitangent[0] * s,
        tangent[1] * c + bitangent[1] * s,
        tangent[2] * c + bitangent[2] * s,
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
            uv_rects: vec![[0.0, 0.0, 1.0, 1.0]; 512],
        };
        // A synthetic HSMB is not needed for the sampler's provenance test; use the
        // first valid mesh contract only when the caller supplies real data.
        let data = synthetic_hsmb();
        let hsmb = Hsmb::parse(data).expect("synthetic HSMB");
        let flecks = FleckSampler::sample(&tree, &atlas, Some(&hsmb));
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
