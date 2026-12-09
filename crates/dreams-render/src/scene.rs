//! Authored scene schema and asset binding.
//!
//! The schema is intentionally small and rejects unknown keys. `params` order is fixed:
//! sphere `[r]`, box `[hx,hy,hz]`, torus `[major,minor]`, capsule
//! `[ax,ay,az,bx,by,bz,r]`, plane `[nx,ny,nz,offset]`. `smooth_union` appends `k`.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::Value;

use dreams_csg::{
    BrickConfig, BrickTree, Bricker2, BrushAtlas, Cube, Edit, EditList, Fleck, FleckSampler, Hull,
    SdfOp, SdfPrimitive,
};
use dreams_formats::{Gnf, Hsmb, load_gnf, load_hsmb};

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub position: [f32; 3],
    pub target: [f32; 3],
    pub fov_y: f32,
}

#[derive(Clone, Debug)]
pub struct Scene {
    pub camera: Camera,
    pub edit_list: EditList,
    pub brush: Option<BrushPaths>,
}

#[derive(Clone, Debug)]
pub struct BrushPaths {
    pub atlas: PathBuf,
    pub meshes: PathBuf,
}

#[derive(Clone, Debug)]
pub struct AtlasData {
    pub width: u32,
    pub height: u32,
    pub layers: u32,
    pub pixels: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct LoadedScene {
    pub camera: Camera,
    pub edit_list: EditList,
    pub tree: BrickTree,
    pub cubes: Vec<Cube>,
    pub flecks: Vec<Fleck>,
    pub atlas: Option<AtlasData>,
    pub hsmb: Option<Hsmb>,
}

impl Scene {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("read scene {}", path.display()))?;
        let file: SceneFile = serde_json::from_str(&text)
            .with_context(|| format!("parse scene {}", path.display()))?;
        validate_keys(&text)?;
        let camera = Camera {
            position: vec3(file.camera.position, "camera.position")?,
            target: vec3(file.camera.target, "camera.target")?,
            fov_y: file.camera.fov_y,
        };
        if !camera.fov_y.is_finite() || !(0.1..=3.0).contains(&camera.fov_y) {
            bail!("camera.fov_y must be finite and in 0.1..=3.0");
        }
        let edit_list = EditList::new(
            file.sdf
                .ops
                .iter()
                .map(parse_op)
                .collect::<Result<Vec<_>>>()?,
        );
        if edit_list.is_empty() {
            bail!("sdf.ops must contain at least one edit");
        }
        let brush = file.brush.map(|brush| BrushPaths {
            atlas: PathBuf::from(brush.atlas),
            meshes: PathBuf::from(brush.meshes),
        });
        Ok(Self {
            camera,
            edit_list,
            brush,
        })
    }

    pub fn build(&self, asset_root: Option<&Path>) -> Result<LoadedScene> {
        let tree = Bricker2::build(&self.edit_list, &BrickConfig::default());
        let cubes = Hull::emit(&tree);
        let mut flecks = Vec::new();
        let mut atlas = None;
        let mut hsmb = None;
        if let Some(brush) = &self.brush {
            let root = asset_root
                .map(Path::to_path_buf)
                .or_else(|| std::env::var_os("DREAMS_ASSET_ROOT").map(PathBuf::from))
                .unwrap_or_else(|| PathBuf::from("work/extracted"));
            let atlas_path = resolve_path(&root, &brush.atlas);
            let mesh_path = resolve_path(&root, &brush.meshes);
            let gnf = load_gnf(&atlas_path)
                .with_context(|| format!("load atlas {}", atlas_path.display()))?;
            let hsmb_asset = load_hsmb(&mesh_path)
                .with_context(|| format!("load meshes {}", mesh_path.display()))?;
            let brush_atlas = BrushAtlas::from(&gnf);
            flecks = FleckSampler::sample(&tree, &brush_atlas, &hsmb_asset);
            atlas = Some(decode_atlas(&gnf)?);
            hsmb = Some(hsmb_asset);
        }
        Ok(LoadedScene {
            camera: self.camera,
            edit_list: self.edit_list.clone(),
            tree,
            cubes,
            flecks,
            atlas,
            hsmb,
        })
    }
}

fn resolve_path(root: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else if path.starts_with("data/") || path.starts_with("work/") {
        if path.exists() {
            path.to_path_buf()
        } else {
            root.join(path)
        }
    } else if path.starts_with("work/extracted/") {
        path.to_path_buf()
    } else {
        root.join(path)
    }
}

fn decode_atlas(gnf: &Gnf) -> Result<AtlasData> {
    let width = gnf.texture.width;
    let height = gnf.texture.height;
    let layers = gnf.texture.slices;
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 4 * layers as usize);
    for slice in 0..layers {
        let image = gnf
            .decode_slice(slice)
            .with_context(|| format!("decode atlas slice {slice}"))?;
        pixels.extend_from_slice(&image.pixels);
    }
    Ok(AtlasData {
        width,
        height,
        layers,
        pixels,
    })
}

fn validate_keys(text: &str) -> Result<()> {
    let value: Value = serde_json::from_str(text)?;
    let allowed = ["camera", "sdf", "brush"];
    if let Some(object) = value.as_object() {
        for key in object.keys() {
            if !allowed.contains(&key.as_str()) {
                bail!("unknown scene key {key:?}");
            }
        }
    }
    Ok(())
}

fn vec3(values: [f32; 3], name: &str) -> Result<[f32; 3]> {
    if values.iter().all(|v| v.is_finite()) {
        Ok(values)
    } else {
        bail!("{name} must contain finite values")
    }
}

fn parse_op(op: &OpFile) -> Result<Edit> {
    if let Some(offset) = op.offset {
        if !offset.iter().all(|v| v.is_finite()) {
            bail!("op offset must be finite");
        }
    }
    let primitive = match op.kind.as_str() {
        "sphere" => {
            require_len(&op.params, "sphere", 1)?;
            SdfPrimitive::Sphere {
                radius: op.params[0],
            }
        }
        "box" => {
            require_len(&op.params, "box", 3)?;
            SdfPrimitive::Box {
                half_extents: [op.params[0], op.params[1], op.params[2]],
            }
        }
        "torus" => {
            require_len(&op.params, "torus", 2)?;
            SdfPrimitive::Torus {
                major: op.params[0],
                minor: op.params[1],
            }
        }
        "capsule" => {
            require_len(&op.params, "capsule", 7)?;
            SdfPrimitive::Capsule {
                a: [op.params[0], op.params[1], op.params[2]],
                b: [op.params[3], op.params[4], op.params[5]],
                radius: op.params[6],
            }
        }
        "plane" => {
            require_len(&op.params, "plane", 4)?;
            SdfPrimitive::Plane {
                normal: [op.params[0], op.params[1], op.params[2]],
                offset: op.params[3],
            }
        }
        other => bail!("unknown primitive kind {other:?}"),
    };
    if !primitive_params_valid(&primitive) {
        bail!("primitive parameters are not finite or valid");
    }
    let (sdf_op, expected) = match op.op.as_str() {
        "union" => (SdfOp::Union, primitive_param_count(&primitive)),
        "subtract" => (SdfOp::Subtract, primitive_param_count(&primitive)),
        "intersect" => (SdfOp::Intersect, primitive_param_count(&primitive)),
        "smooth_union" => {
            let k_index = primitive_param_count(&primitive);
            require_len(&op.params, "smooth_union", k_index + 1)?;
            (
                SdfOp::SmoothUnion {
                    k: op.params[k_index],
                },
                k_index + 1,
            )
        }
        other => bail!("unknown op {other:?}"),
    };
    if op.params.len() != expected {
        bail!(
            "op {} kind {} expected {expected} params, got {}",
            op.op,
            op.kind,
            op.params.len()
        );
    }
    Ok(Edit {
        op: sdf_op,
        primitive,
        offset: op.offset.unwrap_or([0.0; 3]),
        material: op.material,
    })
}

fn primitive_param_count(primitive: &SdfPrimitive) -> usize {
    match primitive {
        SdfPrimitive::Sphere { .. } => 1,
        SdfPrimitive::Box { .. } => 3,
        SdfPrimitive::Torus { .. } => 2,
        SdfPrimitive::Capsule { .. } => 7,
        SdfPrimitive::Plane { .. } => 4,
    }
}

fn primitive_params_valid(primitive: &SdfPrimitive) -> bool {
    match primitive {
        SdfPrimitive::Sphere { radius } => *radius > 0.0 && radius.is_finite(),
        SdfPrimitive::Box { half_extents } => {
            half_extents.iter().all(|v| *v > 0.0 && v.is_finite())
        }
        SdfPrimitive::Torus { major, minor } => {
            *major > 0.0 && *minor > 0.0 && major.is_finite() && minor.is_finite()
        }
        SdfPrimitive::Capsule { a, b, radius } => {
            *radius > 0.0 && radius.is_finite() && a.iter().chain(b).all(|v| v.is_finite())
        }
        SdfPrimitive::Plane { normal, offset } => {
            normal.iter().all(|v| v.is_finite())
                && offset.is_finite()
                && normal.iter().map(|v| v * v).sum::<f32>() > 1.0e-6
        }
    }
}

fn require_len(params: &[f32], name: &str, len: usize) -> Result<()> {
    if params.len() < len {
        bail!("{name} needs {len} params, got {}", params.len());
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SceneFile {
    camera: CameraFile,
    sdf: SdfFile,
    #[serde(default)]
    brush: Option<BrushFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CameraFile {
    position: [f32; 3],
    target: [f32; 3],
    fov_y: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SdfFile {
    ops: Vec<OpFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpFile {
    op: String,
    kind: String,
    params: Vec<f32>,
    #[serde(default)]
    offset: Option<[f32; 3]>,
    material: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BrushFile {
    atlas: String,
    meshes: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sphere_scene_parses_and_builds_cubes() {
        let scene = Scene::load(Path::new("../../fixtures/scenes/csg_gallery.json"))
            .expect("fixture scene");
        let loaded = scene.build(None).expect("build scene");
        assert!(!loaded.cubes.is_empty());
        assert!(loaded.flecks.is_empty());
    }
}
