//! CPU model of the recovered Bricker2 brick/voxel build.
//!
//! The recovered stage names are kept as separate functions so they can be tested and
//! mapped back to `FUN_0126f740`'s ordered calls. A brick's bound is conservative:
//! `min(sampled SDF) - half_diagonal`, which is valid for every point in the brick for a
//! 1-Lipschitz SDF.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::edit::EditList;
use crate::sdf::Aabb;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct BrickKey {
    pub x: u32,
    pub y: u32,
    pub z: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BrickConfig {
    pub dims: [u32; 3],
    pub bounds: Aabb,
}

impl Default for BrickConfig {
    fn default() -> Self {
        Self {
            dims: [16, 8, 16],
            bounds: Aabb::new([-5.0, -2.0, -5.0], [5.0, 2.0, 5.0]),
        }
    }
}

impl BrickConfig {
    pub fn cell_size(&self) -> [f32; 3] {
        let size = self.bounds.size();
        [
            size[0] / self.dims[0].max(1) as f32,
            size[1] / self.dims[1].max(1) as f32,
            size[2] / self.dims[2].max(1) as f32,
        ]
    }

    pub fn brick_bounds(&self, key: BrickKey) -> Aabb {
        let size = self.cell_size();
        let min = [
            self.bounds.min[0] + key.x as f32 * size[0],
            self.bounds.min[1] + key.y as f32 * size[1],
            self.bounds.min[2] + key.z as f32 * size[2],
        ];
        Aabb::new(min, [min[0] + size[0], min[1] + size[1], min[2] + size[2]])
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Brick {
    pub key: BrickKey,
    pub bounds: Aabb,
    pub bound: f32,
    pub material: u32,
    pub surface: bool,
    pub face_mask: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cell {
    pub brick: BrickKey,
    pub center: [f32; 3],
    pub half_extents: [f32; 3],
    pub normal: [f32; 3],
    pub material: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BrickTree {
    pub config: BrickConfig,
    pub bricks: Vec<Brick>,
    pub cells: Vec<Cell>,
    pub hash: u64,
    pub sdf: EditList,
}

impl BrickTree {
    pub fn surface_cells(&self) -> &[Cell] {
        &self.cells
    }
}

pub struct Bricker2;

impl Bricker2 {
    pub fn build(edit_list: &EditList, config: &BrickConfig) -> BrickTree {
        let keys = collect_bricks(config);
        let mut bricks = gather_voxels(edit_list, config, &keys);
        let hash = hash_bricks(&bricks);
        bricks = write_open_faces(bricks);
        bricks = write_tree(bricks);
        let cells = compact_voxels(edit_list, config, &bricks);
        BrickTree {
            config: *config,
            bricks,
            cells,
            hash,
            sdf: edit_list.clone(),
        }
    }
}

pub fn collect_bricks(config: &BrickConfig) -> Vec<BrickKey> {
    let mut keys = Vec::with_capacity((config.dims[0] * config.dims[1] * config.dims[2]) as usize);
    for z in 0..config.dims[2] {
        for y in 0..config.dims[1] {
            for x in 0..config.dims[0] {
                keys.push(BrickKey { x, y, z });
            }
        }
    }
    keys
}

pub fn gather_voxels(edit_list: &EditList, config: &BrickConfig, keys: &[BrickKey]) -> Vec<Brick> {
    let mut bricks = Vec::with_capacity(keys.len());
    for &key in keys {
        let bounds = config.brick_bounds(key);
        let center = bounds.center();
        let half = bounds.half_extents();
        let half_diagonal = (half[0] * half[0] + half[1] * half[1] + half[2] * half[2]).sqrt();
        let mut min_distance = f32::INFINITY;
        for i in 0..8 {
            let p = [
                if i & 1 == 0 {
                    bounds.min[0]
                } else {
                    bounds.max[0]
                },
                if i & 2 == 0 {
                    bounds.min[1]
                } else {
                    bounds.max[1]
                },
                if i & 4 == 0 {
                    bounds.min[2]
                } else {
                    bounds.max[2]
                },
            ];
            min_distance = min_distance.min(edit_list.distance(p));
        }
        min_distance = min_distance.min(edit_list.distance(center));
        let bound = min_distance - half_diagonal;
        let sample = edit_list.sample(center);
        let surface = bound <= 0.0 && min_distance <= half_diagonal;
        bricks.push(Brick {
            key,
            bounds,
            bound,
            material: sample.material,
            surface,
            face_mask: 0,
        });
    }
    bricks
}

pub fn hash_bricks(bricks: &[Brick]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for brick in bricks.iter().filter(|b| b.surface) {
        for byte in [
            brick.key.x as u8,
            brick.key.y as u8,
            brick.key.z as u8,
            brick.material as u8,
        ] {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    hash
}

pub fn write_open_faces(mut bricks: Vec<Brick>) -> Vec<Brick> {
    let surface: HashMap<BrickKey, usize> = bricks
        .iter()
        .enumerate()
        .filter_map(|(index, brick)| brick.surface.then_some((brick.key, index)))
        .collect();
    let neighbors = [
        (1u32, 0u32, 0u32, 1u8),
        (u32::MAX, 0, 0, 2),
        (0, 1, 0, 4),
        (0, u32::MAX, 0, 8),
        (0, 0, 1, 16),
        (0, 0, u32::MAX, 32),
    ];
    for brick in &mut bricks {
        if !brick.surface {
            continue;
        }
        let mut mask = 0u8;
        for (dx, dy, dz, bit) in neighbors {
            let key = BrickKey {
                x: brick.key.x.wrapping_add(dx),
                y: brick.key.y.wrapping_add(dy),
                z: brick.key.z.wrapping_add(dz),
            };
            if !surface.contains_key(&key) {
                mask |= bit;
            }
        }
        brick.face_mask = mask;
    }
    bricks
}

pub fn write_tree(mut bricks: Vec<Brick>) -> Vec<Brick> {
    bricks.sort_by_key(|brick| brick.key);
    bricks
}

pub fn compact_voxels(edit_list: &EditList, config: &BrickConfig, bricks: &[Brick]) -> Vec<Cell> {
    let mut cells = Vec::new();
    for brick in bricks.iter().filter(|brick| brick.surface) {
        let center = brick.bounds.center();
        let half = brick.bounds.half_extents();
        cells.push(Cell {
            brick: brick.key,
            center,
            half_extents: half,
            normal: edit_list.normal(center, config.cell_size()[0].max(1.0e-4) * 0.5),
            material: brick.material,
        });
    }
    cells
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{Edit, SdfOp, SdfPrimitive};

    fn sphere_scene() -> EditList {
        EditList::new(vec![Edit {
            op: SdfOp::Union,
            primitive: SdfPrimitive::Sphere { radius: 0.9 },
            offset: [0.0; 3],
            material: 3,
        }])
    }

    #[test]
    fn conservative_bounds_cover_random_points() {
        let config = BrickConfig::default();
        let tree = Bricker2::build(&sphere_scene(), &config);
        for brick in tree.bricks.iter().filter(|b| b.surface) {
            let mut state = 0x1234_5678u32;
            for _ in 0..64 {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                let p = [
                    brick.bounds.min[0]
                        + (state & 0xff) as f32 / 255.0
                            * (brick.bounds.max[0] - brick.bounds.min[0]),
                    brick.bounds.min[1]
                        + ((state >> 8) & 0xff) as f32 / 255.0
                            * (brick.bounds.max[1] - brick.bounds.min[1]),
                    brick.bounds.min[2]
                        + ((state >> 16) & 0xff) as f32 / 255.0
                            * (brick.bounds.max[2] - brick.bounds.min[2]),
                ];
                assert!(tree.sdf.distance(p) + 1.0e-4 >= brick.bound);
            }
        }
    }

    #[test]
    fn surface_cells_have_finite_normals_and_materials() {
        let tree = Bricker2::build(&sphere_scene(), &BrickConfig::default());
        assert!(!tree.cells.is_empty());
        for cell in &tree.cells {
            assert!(cell.normal.iter().all(|v| v.is_finite()));
            assert!(cell.normal[0].abs() + cell.normal[1].abs() + cell.normal[2].abs() > 0.5);
            assert_eq!(cell.material, 3);
        }
    }

    #[test]
    fn open_faces_are_marked_for_surface_neighbors() {
        let tree = Bricker2::build(&sphere_scene(), &BrickConfig::default());
        assert!(tree.bricks.iter().any(|b| b.surface && b.face_mask != 0));
    }
}
