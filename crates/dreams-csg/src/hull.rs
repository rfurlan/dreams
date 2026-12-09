//! CPU Hull model: surface bricks become object-order cubes with a face mask.
//!
//! The GPU consumer is the cube raster pass; [`rasterize_cubes`] is the deterministic
//! CPU reference used by the render tests.

use serde::{Deserialize, Serialize};

use crate::bricker::{BrickKey, BrickTree};
use crate::sdf::Aabb;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cube {
    pub center: [f32; 3],
    pub half_extents: [f32; 3],
    pub face_mask: u8,
    pub material: u32,
    pub brick_key: BrickKey,
}

pub struct Hull;

impl Hull {
    pub fn emit(tree: &BrickTree) -> Vec<Cube> {
        tree.cells
            .iter()
            .filter_map(|cell| {
                tree.bricks
                    .iter()
                    .find(|brick| brick.key == cell.brick)
                    .map(|brick| Cube {
                        center: cell.center,
                        half_extents: cell.half_extents,
                        face_mask: brick.face_mask,
                        material: cell.material,
                        brick_key: cell.brick,
                    })
            })
            .collect()
    }
}

/// Orthographic front-to-back depth raster: x/y are the screen axes, z is depth.
/// This is intentionally small and deterministic; it is a reference for the GPU path.
pub fn rasterize_cubes(cubes: &[Cube], width: u32, height: u32, bounds: Aabb) -> Vec<f32> {
    let mut depth = vec![f32::INFINITY; width as usize * height as usize];
    let size = bounds.size();
    for cube in cubes {
        let x0 = ((cube.center[0] - cube.half_extents[0] - bounds.min[0]) / size[0] * width as f32)
            .floor()
            .clamp(0.0, width as f32 - 1.0) as u32;
        let x1 = ((cube.center[0] + cube.half_extents[0] - bounds.min[0]) / size[0] * width as f32)
            .ceil()
            .clamp(0.0, width as f32 - 1.0) as u32;
        let y0 = ((bounds.max[1] - (cube.center[1] + cube.half_extents[1])) / size[1]
            * height as f32)
            .floor()
            .clamp(0.0, height as f32 - 1.0) as u32;
        let y1 = ((bounds.max[1] - (cube.center[1] - cube.half_extents[1])) / size[1]
            * height as f32)
            .ceil()
            .clamp(0.0, height as f32 - 1.0) as u32;
        let front = cube.center[2] - cube.half_extents[2];
        for y in y0..=y1 {
            for x in x0..=x1 {
                let index = (y * width + x) as usize;
                depth[index] = depth[index].min(front);
            }
        }
    }
    depth
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bricker::{BrickConfig, Bricker2};
    use crate::edit::{Edit, EditList, SdfOp, SdfPrimitive};

    fn container() -> BrickTree {
        Bricker2::build(
            &EditList::new(vec![Edit {
                op: SdfOp::Union,
                primitive: SdfPrimitive::Sphere { radius: 0.9 },
                offset: [0.0; 3],
                material: 1,
            }]),
            &BrickConfig::default(),
        )
    }

    #[test]
    fn emitted_cubes_match_surface_cells() {
        let tree = container();
        let cubes = Hull::emit(&tree);
        assert_eq!(cubes.len(), tree.cells.len());
        assert!(!cubes.is_empty());
        assert!(cubes.iter().any(|cube| cube.face_mask != 0));
    }

    #[test]
    fn raster_depth_is_finite_on_surface_coverage() {
        let tree = container();
        let cubes = Hull::emit(&tree);
        let image = rasterize_cubes(&cubes, 32, 32, tree.config.bounds);
        assert!(image.iter().any(|d| d.is_finite()));
        assert!(image.iter().all(|d| d.is_finite() || *d == f32::INFINITY));
    }
}
