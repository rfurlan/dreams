//! Signed-distance evaluation for the recovered edit-list model.
//!
//! Distances are in scene units. The operations are deliberately sequential: Dreams
//! evaluates edits in order, and the first primitive establishes the initial field.

use serde::{Deserialize, Serialize};

use crate::edit::{EditList, SdfOp, SdfPrimitive};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Aabb {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Aabb {
    pub fn new(min: [f32; 3], max: [f32; 3]) -> Self {
        Self { min, max }
    }

    pub fn center(&self) -> [f32; 3] {
        [
            (self.min[0] + self.max[0]) * 0.5,
            (self.min[1] + self.max[1]) * 0.5,
            (self.min[2] + self.max[2]) * 0.5,
        ]
    }

    pub fn size(&self) -> [f32; 3] {
        [
            self.max[0] - self.min[0],
            self.max[1] - self.min[1],
            self.max[2] - self.min[2],
        ]
    }

    pub fn half_extents(&self) -> [f32; 3] {
        let size = self.size();
        [size[0] * 0.5, size[1] * 0.5, size[2] * 0.5]
    }

    pub fn contains(&self, p: [f32; 3]) -> bool {
        (0..3).all(|i| p[i] >= self.min[i] && p[i] <= self.max[i])
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub distance: f32,
    pub material: u32,
}

pub fn smin(a: f32, b: f32, k: f32) -> f32 {
    let k = k.max(1.0e-5);
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    b * (1.0 - h) + a * h - k * h * (1.0 - h)
}

pub fn primitive_distance(primitive: &SdfPrimitive, p: [f32; 3]) -> f32 {
    match *primitive {
        SdfPrimitive::Sphere { radius } => length(p) - radius,
        SdfPrimitive::Box { half_extents } => {
            let q = [
                p[0].abs() - half_extents[0],
                p[1].abs() - half_extents[1],
                p[2].abs() - half_extents[2],
            ];
            length([q[0].max(0.0), q[1].max(0.0), q[2].max(0.0)])
                + q[0].max(q[1]).max(q[2]).min(0.0)
        }
        SdfPrimitive::Torus { major, minor } => {
            let radial = (p[0] * p[0] + p[2] * p[2]).sqrt() - major;
            (radial * radial + p[1] * p[1]).sqrt() - minor
        }
        SdfPrimitive::RingXy { major, minor } => {
            let radial = (p[0] * p[0] + p[1] * p[1]).sqrt() - major;
            (radial * radial + p[2] * p[2]).sqrt() - minor
        }
        SdfPrimitive::DiscXy { radius, thickness } => {
            let disc = (p[0] * p[0] + p[1] * p[1]).sqrt() - radius;
            disc.max(p[2].abs() - thickness)
        }
        SdfPrimitive::Capsule { a, b, radius } => {
            let pa = sub(p, a);
            let ba = sub(b, a);
            let h = (dot(pa, ba) / dot(ba, ba).max(1.0e-8)).clamp(0.0, 1.0);
            length(sub(pa, scale(ba, h))) - radius
        }
        SdfPrimitive::Plane { normal, offset } => {
            dot(normal, p) / length(normal).max(1.0e-6) - offset
        }
    }
}

impl EditList {
    pub fn sample(&self, p: [f32; 3]) -> Sample {
        if self.edits.is_empty() {
            return Sample {
                distance: f32::INFINITY,
                material: 0,
            };
        }
        let mut distance = f32::INFINITY;
        let mut material = 0;
        let mut initialized = false;
        for edit in &self.edits {
            let local = [
                p[0] - edit.offset[0],
                p[1] - edit.offset[1],
                p[2] - edit.offset[2],
            ];
            let primitive_distance = primitive_distance(&edit.primitive, local);
            match edit.op {
                SdfOp::Union => {
                    if !initialized || primitive_distance < distance {
                        distance = primitive_distance;
                        material = edit.material;
                        initialized = true;
                    }
                }
                SdfOp::Subtract => {
                    if !initialized {
                        distance = -primitive_distance;
                        material = edit.material;
                        initialized = true;
                    } else if -primitive_distance > distance {
                        distance = -primitive_distance;
                        material = edit.material;
                    }
                }
                SdfOp::Intersect => {
                    if !initialized || primitive_distance > distance {
                        distance = if initialized {
                            distance.max(primitive_distance)
                        } else {
                            primitive_distance
                        };
                        material = edit.material;
                        initialized = true;
                    } else {
                        distance = distance.max(primitive_distance);
                    }
                }
                SdfOp::SmoothUnion { k } => {
                    if !initialized {
                        distance = primitive_distance;
                        material = edit.material;
                        initialized = true;
                    } else {
                        let blended = smin(distance, primitive_distance, k);
                        if primitive_distance < distance {
                            material = edit.material;
                        }
                        distance = blended;
                    }
                }
            }
        }
        Sample { distance, material }
    }

    pub fn distance(&self, p: [f32; 3]) -> f32 {
        self.sample(p).distance
    }

    pub fn normal(&self, p: [f32; 3], eps: f32) -> [f32; 3] {
        let eps = eps.max(1.0e-5);
        let dx = self.distance([p[0] + eps, p[1], p[2]]) - self.distance([p[0] - eps, p[1], p[2]]);
        let dy = self.distance([p[0], p[1] + eps, p[2]]) - self.distance([p[0], p[1] - eps, p[2]]);
        let dz = self.distance([p[0], p[1], p[2] + eps]) - self.distance([p[0], p[1], p[2] - eps]);
        normalize([dx, dy, dz])
    }

    pub fn bounds(&self) -> Option<Aabb> {
        let mut bounds: Option<Aabb> = None;
        for edit in &self.edits {
            if matches!(edit.op, SdfOp::Subtract) {
                continue;
            }
            let primitive = offset_bounds(primitive_bounds(&edit.primitive), edit.offset);
            bounds = Some(match bounds {
                Some(existing) => Aabb::new(
                    [
                        existing.min[0].min(primitive.min[0]),
                        existing.min[1].min(primitive.min[1]),
                        existing.min[2].min(primitive.min[2]),
                    ],
                    [
                        existing.max[0].max(primitive.max[0]),
                        existing.max[1].max(primitive.max[1]),
                        existing.max[2].max(primitive.max[2]),
                    ],
                ),
                None => primitive,
            });
        }
        bounds
    }
}

fn offset_bounds(bounds: Aabb, offset: [f32; 3]) -> Aabb {
    Aabb::new(
        [
            bounds.min[0] + offset[0],
            bounds.min[1] + offset[1],
            bounds.min[2] + offset[2],
        ],
        [
            bounds.max[0] + offset[0],
            bounds.max[1] + offset[1],
            bounds.max[2] + offset[2],
        ],
    )
}

pub fn primitive_bounds(primitive: &SdfPrimitive) -> Aabb {
    match *primitive {
        SdfPrimitive::Sphere { radius } => {
            Aabb::new([-radius, -radius, -radius], [radius, radius, radius])
        }
        SdfPrimitive::Box { half_extents } => Aabb::new(
            [-half_extents[0], -half_extents[1], -half_extents[2]],
            half_extents,
        ),
        SdfPrimitive::Torus { major, minor } => {
            let radius = major + minor;
            Aabb::new([-radius, -minor, -radius], [radius, minor, radius])
        }
        SdfPrimitive::RingXy { major, minor } => {
            let radius = major + minor;
            Aabb::new([-radius, -radius, -minor], [radius, radius, minor])
        }
        SdfPrimitive::DiscXy { radius, thickness } => {
            Aabb::new([-radius, -radius, -thickness], [radius, radius, thickness])
        }
        SdfPrimitive::Capsule { a, b, radius } => Aabb::new(
            [
                a[0].min(b[0]) - radius,
                a[1].min(b[1]) - radius,
                a[2].min(b[2]) - radius,
            ],
            [
                a[0].max(b[0]) + radius,
                a[1].max(b[1]) + radius,
                a[2].max(b[2]) + radius,
            ],
        ),
        SdfPrimitive::Plane { .. } => Aabb::new([-1.0e6; 3], [1.0e6; 3]),
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn length(a: [f32; 3]) -> f32 {
    dot(a, a).sqrt()
}

fn normalize(a: [f32; 3]) -> [f32; 3] {
    let len = length(a);
    if len <= 1.0e-8 {
        [0.0, 1.0, 0.0]
    } else {
        [a[0] / len, a[1] / len, a[2] / len]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{Edit, SdfOp, SdfPrimitive};

    fn sphere(radius: f32) -> EditList {
        EditList::new(vec![Edit {
            op: SdfOp::Union,
            primitive: SdfPrimitive::Sphere { radius },
            offset: [0.0; 3],
            material: 7,
        }])
    }

    #[test]
    fn sphere_distance_matches_analytic() {
        let sdf = sphere(1.0);
        for point in [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.5, 0.5, 0.5],
            [2.0, 0.0, 0.0],
        ] {
            let expected = length(point) - 1.0;
            assert!((sdf.distance(point) - expected).abs() < 1.0e-4);
        }
    }

    #[test]
    fn box_and_torus_are_finite() {
        let box_sdf = EditList::new(vec![Edit {
            op: SdfOp::Union,
            primitive: SdfPrimitive::Box {
                half_extents: [1.0, 0.5, 2.0],
            },
            offset: [0.0; 3],
            material: 1,
        }]);
        let torus_sdf = EditList::new(vec![Edit {
            op: SdfOp::Union,
            primitive: SdfPrimitive::Torus {
                major: 1.0,
                minor: 0.25,
            },
            offset: [0.0; 3],
            material: 2,
        }]);
        let ring_sdf = EditList::new(vec![Edit {
            op: SdfOp::Union,
            primitive: SdfPrimitive::RingXy {
                major: 1.0,
                minor: 0.1,
            },
            offset: [0.0; 3],
            material: 3,
        }]);
        let disc_sdf = EditList::new(vec![Edit {
            op: SdfOp::Union,
            primitive: SdfPrimitive::DiscXy {
                radius: 0.8,
                thickness: 0.05,
            },
            offset: [0.0; 3],
            material: 4,
        }]);
        for point in [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.2, 0.4, 0.5]] {
            assert!(box_sdf.distance(point).is_finite());
            assert!(torus_sdf.distance(point).is_finite());
            assert!(ring_sdf.distance(point).is_finite());
            assert!(disc_sdf.distance(point).is_finite());
        }
    }

    #[test]
    fn edit_offset_translates_the_field_and_bounds() {
        let sdf = EditList::new(vec![Edit {
            op: SdfOp::Union,
            primitive: SdfPrimitive::Sphere { radius: 1.0 },
            offset: [2.0, 0.0, 0.0],
            material: 1,
        }]);
        assert!((sdf.distance([2.0, 0.0, 0.0]) + 1.0).abs() < 1.0e-4);
        assert!((sdf.distance([3.0, 0.0, 0.0])).abs() < 1.0e-4);
        let bounds = sdf.bounds().expect("bounds");
        assert!((bounds.min[0] - 1.0).abs() < 1.0e-4);
        assert!((bounds.max[0] - 3.0).abs() < 1.0e-4);
    }

    #[test]
    fn normal_points_outward_on_sphere() {
        let sdf = sphere(1.0);
        let normal = sdf.normal([1.0, 0.0, 0.0], 1.0e-3);
        assert!(normal[0] > 0.99);
    }
}
