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
pub struct CameraPath {
    pub radius: f32,
    pub height: f32,
    pub target: [f32; 3],
    pub start_angle: f32,
    pub angular_speed: f32,
    pub frame_step: f32,
}

impl CameraPath {
    pub fn camera_at(&self, base: &Camera, frame: u32) -> Camera {
        let angle = self.start_angle + frame as f32 * self.frame_step * self.angular_speed;
        Camera {
            position: [
                angle.cos() * self.radius,
                self.height,
                angle.sin() * self.radius,
            ],
            target: self.target,
            fov_y: base.fov_y,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Scene {
    pub camera: Camera,
    pub camera_path: Option<CameraPath>,
    pub edit_list: EditList,
    pub brush: Option<BrushPaths>,
}

#[derive(Clone, Debug)]
pub struct BrushPaths {
    pub atlas: PathBuf,
    pub meshes: PathBuf,
    pub procedural: bool,
}

#[derive(Clone, Debug)]
pub struct AtlasData {
    pub width: u32,
    pub height: u32,
    pub layers: u32,
    pub pixels: Vec<u8>,
    pub uv_rects: Vec<[f32; 4]>,
}

#[derive(Clone, Debug)]
pub struct LoadedScene {
    pub camera: Camera,
    pub camera_path: Option<CameraPath>,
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
        let camera_path = file.camera.path.map(|path| CameraPath {
            radius: path.radius,
            height: path.height,
            target: path.target,
            start_angle: path.start_angle,
            angular_speed: path.angular_speed,
            frame_step: path.frame_step,
        });
        if let Some(path) = &camera_path {
            if !path.radius.is_finite()
                || !path.height.is_finite()
                || !path.start_angle.is_finite()
                || !path.angular_speed.is_finite()
                || !path.frame_step.is_finite()
                || path.radius <= 0.0
                || !path.target.iter().all(|v| v.is_finite())
            {
                bail!("camera.path must contain finite, positive orbit values");
            }
        }
        let brush = file.brush.map(|brush| BrushPaths {
            atlas: PathBuf::from(brush.atlas),
            meshes: PathBuf::from(brush.meshes),
            procedural: brush.procedural,
        });
        Ok(Self {
            camera,
            camera_path,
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
            if brush.procedural {
                let decoded = procedural_atlas(256);
                let brush_atlas = BrushAtlas {
                    width: decoded.width,
                    height: decoded.height,
                    slices: decoded.uv_rects.len() as u32,
                    uv_rects: decoded.uv_rects.clone(),
                };
                flecks = FleckSampler::sample(&tree, &brush_atlas, None);
                atlas = Some(decoded);
            } else {
                let atlas_path = resolve_path(&root, &brush.atlas);
                let mesh_path = resolve_path(&root, &brush.meshes);
                let gnf = load_gnf(&atlas_path)
                    .with_context(|| format!("load atlas {}", atlas_path.display()))?;
                let hsmb_asset = load_hsmb(&mesh_path)
                    .with_context(|| format!("load meshes {}", mesh_path.display()))?;
                let decoded = decode_atlas(&gnf)?;
                let brush_atlas = BrushAtlas::from(&gnf).with_rects(decoded.uv_rects.clone());
                flecks = FleckSampler::sample(&tree, &brush_atlas, Some(&hsmb_asset));
                atlas = Some(decoded);
                hsmb = Some(hsmb_asset);
            }
        }
        Ok(LoadedScene {
            camera: self.camera,
            camera_path: self.camera_path.clone(),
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
    let mut uv_rects = Vec::with_capacity(layers as usize);
    for slice in 0..layers {
        let image = gnf
            .decode_slice(slice)
            .with_context(|| format!("decode atlas slice {slice}"))?;
        uv_rects.push(alpha_rect(&image.pixels, width, height));
        pixels.extend_from_slice(&image.pixels);
    }
    Ok(AtlasData {
        width,
        height,
        layers,
        pixels,
        uv_rects,
    })
}

fn procedural_atlas(size: u32) -> AtlasData {
    let tiles = 4u32;
    let tile = size / tiles;
    let mut pixels = vec![0u8; (size * size * 4) as usize];
    for ty in 0..tiles {
        for tx in 0..tiles {
            let k = ty * tiles + tx;
            for y in 0..tile {
                for x in 0..tile {
                    let u = (x as f32 + 0.5) / tile as f32 * 2.0 - 1.0;
                    let v = (y as f32 + 0.5) / tile as f32 * 2.0 - 1.0;
                    let r = (u * u + v * v).sqrt();
                    let n = fleck_hash(x as f32 * 0.37, y as f32 * 0.61, k as f32 * 1.7);
                    let a = match k % 8 {
                        0 => smoothstep(1.0, 0.25, r) * (0.55 + 0.45 * n),
                        1 => smoothstep(0.22, 0.0, (r - 0.62).abs()) * (0.5 + 0.5 * n),
                        2 => smoothstep(1.0, 0.0, r) * (-v * v * 12.0).exp(),
                        3 => {
                            smoothstep(1.0, 0.0, r)
                                * smoothstep(0.5, 0.15, ((u + v) * 6.0).fract().abs())
                        }
                        4 => {
                            if (u * u + v * v) < 0.7 && n > 0.35 {
                                1.0
                            } else {
                                0.0
                            }
                        }
                        5 => smoothstep(0.18, 0.0, (r - 0.35).abs()) * (0.4 + 0.6 * n),
                        6 => {
                            smoothstep(1.0, 0.1, r)
                                * smoothstep(0.35, 0.6, ((u - v) * 4.5).fract().abs())
                        }
                        _ => smoothstep(1.0, 0.0, r) * (0.3 + 0.7 * smoothstep(0.3, 0.7, n)),
                    };
                    let i = ((ty * tile + y) * size + tx * tile + x) as usize * 4;
                    pixels[i] = 255;
                    pixels[i + 1] = 255;
                    pixels[i + 2] = 255;
                    pixels[i + 3] = (a.clamp(0.0, 1.0) * 255.0) as u8;
                }
            }
        }
    }
    let mut uv_rects = Vec::with_capacity((tiles * tiles) as usize);
    for ty in 0..tiles {
        for tx in 0..tiles {
            uv_rects.push([
                tx as f32 / tiles as f32,
                ty as f32 / tiles as f32,
                (tx + 1) as f32 / tiles as f32,
                (ty + 1) as f32 / tiles as f32,
            ]);
        }
    }
    AtlasData {
        width: size,
        height: size,
        layers: 1,
        pixels,
        uv_rects,
    }
}

fn fleck_hash(x: f32, y: f32, z: f32) -> f32 {
    let value = (x * 12.9898 + y * 78.233 + z * 37.719).sin() * 43758.5453;
    value.fract().abs()
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn alpha_rect(pixels: &[u8], width: u32, height: u32) -> [f32; 4] {
    let mut min_x = width;
    let mut min_y = height;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    let mut found = false;
    for y in 0..height {
        for x in 0..width {
            let alpha = pixels[((y * width + x) * 4 + 3) as usize];
            if alpha > 8 {
                found = true;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x + 1);
                max_y = max_y.max(y + 1);
            }
        }
    }
    if !found {
        return [0.0, 0.0, 1.0, 1.0];
    }
    [
        min_x as f32 / width as f32,
        min_y as f32 / height as f32,
        max_x as f32 / width as f32,
        max_y as f32 / height as f32,
    ]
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
        "ring_xy" => {
            require_len(&op.params, "ring_xy", 2)?;
            SdfPrimitive::RingXy {
                major: op.params[0],
                minor: op.params[1],
            }
        }
        "disc_xy" => {
            require_len(&op.params, "disc_xy", 2)?;
            SdfPrimitive::DiscXy {
                radius: op.params[0],
                thickness: op.params[1],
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
        SdfPrimitive::RingXy { .. } => 2,
        SdfPrimitive::DiscXy { .. } => 2,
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
        SdfPrimitive::RingXy { major, minor } => {
            *major > 0.0 && *minor > 0.0 && major.is_finite() && minor.is_finite()
        }
        SdfPrimitive::DiscXy { radius, thickness } => {
            *radius > 0.0 && *thickness > 0.0 && radius.is_finite() && thickness.is_finite()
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
    #[serde(default)]
    path: Option<PathFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PathFile {
    radius: f32,
    height: f32,
    target: [f32; 3],
    start_angle: f32,
    angular_speed: f32,
    frame_step: f32,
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
    #[serde(default)]
    procedural: bool,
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
