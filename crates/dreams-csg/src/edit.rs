//! Ordered SDF edit list produced by the CSG/UGC reader or authored fixtures.

use serde::{Deserialize, Serialize};

/// Primitive kinds observed in the authored CSG fixture and recovered CSG vocabulary.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SdfPrimitive {
    Sphere {
        radius: f32,
    },
    #[serde(rename = "box")]
    Box {
        half_extents: [f32; 3],
    },
    Torus {
        major: f32,
        minor: f32,
    },
    #[serde(rename = "ring_xy")]
    RingXy {
        major: f32,
        minor: f32,
    },
    #[serde(rename = "disc_xy")]
    DiscXy {
        radius: f32,
        thickness: f32,
    },
    Capsule {
        a: [f32; 3],
        b: [f32; 3],
        radius: f32,
    },
    Plane {
        normal: [f32; 3],
        offset: f32,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum SdfOp {
    Union,
    Subtract,
    Intersect,
    SmoothUnion { k: f32 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Edit {
    pub op: SdfOp,
    pub primitive: SdfPrimitive,
    /// World-space translation applied before primitive evaluation.
    pub offset: [f32; 3],
    pub material: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EditList {
    pub edits: Vec<Edit>,
}

impl EditList {
    pub fn new(edits: Vec<Edit>) -> Self {
        Self { edits }
    }

    pub fn is_empty(&self) -> bool {
        self.edits.is_empty()
    }
}
