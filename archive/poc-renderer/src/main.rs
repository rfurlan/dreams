// Headless WGPU proof-of-concept renderer for the Dreams renderer study.
//
// Recovered Dreams pipeline (see RENDERER.md):
//   Bricker2 voxel/CSG -> Hull/brushstroke -> deferred GBuffer A-D
//   -> LPV + cone visibility + sun shadow -> TAA -> bloom -> post.
//
// This implementation keeps the same pass decomposition but uses a conservative
// brick-distance grid and a compute raymarch in place of the PS4 Hull raster path.
use std::path::PathBuf;

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

const COMMON: &str = include_str!("common.wgsl");
const SCENE: &str = include_str!("scene.wgsl");
const GBUFFER: &str = include_str!("gbuffer.wgsl");
const LPV_INJECT: &str = include_str!("lpv_inject.wgsl");
const LPV_PROPAGATE: &str = include_str!("lpv_propagate.wgsl");
const SHADING: &str = include_str!("shading.wgsl");
const TAA: &str = include_str!("taa.wgsl");
const BLOOM: &str = include_str!("bloom.wgsl");
const POST: &str = include_str!("post.wgsl");
const DEBUG: &str = include_str!("debug.wgsl");
const SSR: &str = include_str!("ssr.wgsl");
const GLASS: &str = include_str!("glass.wgsl");
const PORTAL: &str = include_str!("portal.wgsl");
const UI: &str = include_str!("ui.wgsl");
const SELECTION: &str = include_str!("selection.wgsl");
const TRANSITION: &str = include_str!("transition.wgsl");
const FLECK: &str = include_str!("fleck.wgsl");
const VOXEL: &str = include_str!("voxel.wgsl");
const FLECK_RESOLVE: &str = include_str!("fleck_resolve.wgsl");
const DOF: &str = include_str!("dof.wgsl");
const MOBLUR: &str = include_str!("moblur.wgsl");
const BLOOM2: &str = include_str!("bloom2.wgsl");
const BLOOM3: &str = include_str!("bloom3.wgsl");

const GRID: [u32; 3] = [16, 8, 16];
const BOUNDS_MIN: [f32; 3] = [-5.0, -2.0, -5.0];
const BOUNDS_MAX: [f32; 3] = [5.0, 2.0, 5.0];
const LPV_DIM: [u32; 3] = [32, 16, 32];

fn program(parts: &[&str]) -> String {
    let mut s = String::new();
    for p in parts {
        s.push_str(p);
        s.push('\n');
    }
    s
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Fleck {
    pos: [f32; 3],
    normal: [f32; 3],
    color: [f32; 3],
    size: f32,
    seed: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Voxel {
    pos: [f32; 3],
    color: [f32; 3],
    size: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Params {
    size: [f32; 4],
    cam: [f32; 4],
    look: [f32; 4],
    prev_cam: [f32; 4],
    prev_target: [f32; 4],
    sun: [f32; 4],
    misc: [f32; 4],
    prev_misc: [f32; 4],
    grid: [f32; 4],
    fx: [f32; 4],
    fleck: [f32; 4],
    fleck2: [f32; 4],
}

fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    b * (1.0 - h) + a * h - k * h * (1.0 - h)
}

fn sd_sphere(p: [f32; 3], r: f32) -> f32 {
    (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt() - r
}

fn sd_torus(p: [f32; 3], major: f32, minor: f32) -> f32 {
    let qx = (p[0] * p[0] + p[2] * p[2]).sqrt() - major;
    (qx * qx + p[1] * p[1]).sqrt() - minor
}

fn sd_ring_xy(p: [f32; 3], major: f32, minor: f32) -> f32 {
    let qx = (p[0] * p[0] + p[1] * p[1]).sqrt() - major;
    (qx * qx + p[2] * p[2]).sqrt() - minor
}

fn sd_cylinder_y(p: [f32; 3], h: f32, r: f32) -> f32 {
    let dx = (p[0] * p[0] + p[2] * p[2]).sqrt() - r;
    let dy = p[1].abs() - h;
    let ox = dx.max(0.0);
    let oy = dy.max(0.0);
    (ox * ox + oy * oy).sqrt() + dx.max(dy).min(0.0)
}

fn sd_round_box(p: [f32; 3], b: [f32; 3], r: f32) -> f32 {
    let q = [p[0].abs() - b[0], p[1].abs() - b[1], p[2].abs() - b[2]];
    let outside = [q[0].max(0.0), q[1].max(0.0), q[2].max(0.0)];
    (outside[0] * outside[0] + outside[1] * outside[1] + outside[2] * outside[2]).sqrt()
        + q[0].max(q[1].max(q[2])).min(0.0)
        - r
}

fn sd_capsule(p: [f32; 3], a: [f32; 3], b: [f32; 3], r: f32) -> f32 {
    let pa = [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
    let ba = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let denom = ba[0] * ba[0] + ba[1] * ba[1] + ba[2] * ba[2];
    let h = ((pa[0] * ba[0] + pa[1] * ba[1] + pa[2] * ba[2]) / denom).clamp(0.0, 1.0);
    let d = [pa[0] - ba[0] * h, pa[1] - ba[1] * h, pa[2] - ba[2] * h];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() - r
}

fn splat_sdf(p: [f32; 3]) -> f32 {
    let mut d = sd_sphere([p[0] + 2.55, p[1] + 0.82, p[2] - 2.0], 0.2);
    d = d.min(sd_sphere([p[0] - 2.4, p[1] + 0.84, p[2] + 1.55], 0.16));
    d = d.min(sd_sphere([p[0] - 0.45, p[1] + 0.88, p[2] + 2.4], 0.13));
    d = d.min(sd_sphere([p[0] + 0.3, p[1] + 0.86, p[2] - 2.5], 0.15));
    d = d.min(sd_sphere([p[0] - 2.7, p[1] + 0.8, p[2] - 2.3], 0.11));
    d = d.min(sd_sphere([p[0] + 3.0, p[1] + 0.86, p[2] - 0.8], 0.1));
    d
}

fn moving_orb_pos(t: f32) -> [f32; 3] {
    [
        1.7 * (t * 1.4).cos(),
        0.9 + 0.2 * (t * 2.0).sin(),
        -1.2 + 0.7 * (t * 1.1).sin(),
    ]
}

fn floater_sdf(p: [f32; 3], t: f32) -> f32 {
    let mut d = sd_sphere([p[0] + 2.2, p[1] - 0.75, p[2] + 1.1], 0.18);
    d = d.min(sd_sphere([p[0] - 2.25, p[1] - 0.65, p[2] - 0.8], 0.15));
    d = d.min(sd_sphere([p[0] + 0.2, p[1] - 1.2, p[2] - 1.2], 0.13));
    d = d.min(sd_sphere([p[0] - 1.35, p[1] - 0.95, p[2] + 1.8], 0.1));
    d = d.min(sd_sphere([p[0] + 1.6, p[1] - 1.0, p[2] + 2.2], 0.09));
    let o = moving_orb_pos(t);
    d = d.min(sd_sphere([p[0] - o[0], p[1] - o[1], p[2] - o[2]], 0.16));
    d
}

fn ribbon_sdf(p: [f32; 3]) -> f32 {
    let mut d = sd_capsule(p, [-2.7, -0.85, -1.4], [-1.35, -0.05, -2.2], 0.09);
    d = d.min(sd_capsule(
        p,
        [-2.7, -0.85, -1.4],
        [-2.25, 0.25, -0.3],
        0.065,
    ));
    d = d.min(sd_capsule(p, [2.8, -0.86, 1.1], [1.4, 0.3, 2.0], 0.075));
    d = d.min(sd_capsule(p, [2.8, -0.86, 1.1], [2.5, 0.1, -0.55], 0.06));
    d = d.min(sd_capsule(p, [-1.9, -0.96, 1.9], [1.6, -0.96, 1.9], 0.05));
    d = d.min(sd_capsule(
        p,
        [-3.2, -0.9, -0.1],
        [-2.45, 0.05, -1.35],
        0.055,
    ));
    d = d.min(sd_capsule(p, [3.2, -0.9, 0.3], [2.45, 0.15, 1.35], 0.055));
    d = d.min(sd_capsule(
        p,
        [0.1, -0.95, -2.6],
        [1.45, -0.2, -2.15],
        0.045,
    ));
    d
}

fn scene_sdf(p: [f32; 3], t: f32) -> f32 {
    let ground = p[1] + 1.0;
    let pedestal = sd_cylinder_y([p[0], p[1] + 0.82, p[2]], 0.18, 1.75);
    let sphere = sd_sphere([p[0] + 1.05, p[1] + 0.15, p[2]], 0.75);
    let torus = sd_torus([p[0] - 0.95, p[1] + 0.42, p[2]], 0.6, 0.18);
    let boxp = sd_round_box(
        [p[0] + 0.15, p[1] + 0.32, p[2] - 0.95],
        [0.5, 0.3, 0.42],
        0.1,
    );
    let body = smin(smin(sphere, torus, 0.2), boxp, 0.12);
    let mirror = sd_sphere([p[0] + 2.95, p[1] + 0.55, p[2] - 0.15], 0.42);
    let gate = sd_ring_xy([p[0], p[1] - 0.05, p[2] + 3.15], 1.9, 0.12);
    let mut columns = sd_round_box(
        [p[0] + 3.5, p[1] - 0.2, p[2] + 2.5],
        [0.28, 1.3, 0.28],
        0.08,
    );
    columns = columns.min(sd_round_box(
        [p[0] - 3.5, p[1] - 0.2, p[2] + 2.5],
        [0.28, 1.3, 0.28],
        0.08,
    ));
    ground
        .min(pedestal)
        .min(body)
        .min(ribbon_sdf(p))
        .min(splat_sdf(p))
        .min(floater_sdf(p, t))
        .min(mirror)
        .min(gate)
        .min(columns)
}

fn fleck_hash(p: [f32; 3]) -> f32 {
    let v = (p[0] * 12.9898 + p[1] * 78.233 + p[2] * 37.719).sin() * 43758.5453;
    v.fract().abs()
}

fn fleck_color(p: [f32; 3]) -> [f32; 3] {
    let dg = p[1] + 1.0;
    let dp = sd_cylinder_y([p[0], p[1] + 0.82, p[2]], 0.18, 1.75);
    let ds = sd_sphere([p[0] + 1.05, p[1] + 0.15, p[2]], 0.75);
    let dt = sd_torus([p[0] - 0.95, p[1] + 0.42, p[2]], 0.6, 0.18);
    let db = sd_round_box(
        [p[0] + 0.15, p[1] + 0.32, p[2] - 0.95],
        [0.5, 0.3, 0.42],
        0.1,
    );
    let dr = ribbon_sdf(p);
    let dsp = splat_sdf(p);
    let df = floater_sdf(p, 0.0);
    let dm = sd_sphere([p[0] + 2.95, p[1] + 0.55, p[2] - 0.15], 0.42);
    let dgate = sd_ring_xy([p[0], p[1] - 0.05, p[2] + 3.15], 1.9, 0.12);
    let mut dc = sd_round_box(
        [p[0] + 3.5, p[1] - 0.2, p[2] + 2.5],
        [0.28, 1.3, 0.28],
        0.08,
    );
    dc = dc.min(sd_round_box(
        [p[0] - 3.5, p[1] - 0.2, p[2] + 2.5],
        [0.28, 1.3, 0.28],
        0.08,
    ));
    let mut best = dg;
    let mut c = [0.045, 0.08, 0.075];
    if dp < best {
        best = dp;
        c = [0.18, 0.2, 0.22];
    }
    if ds < best {
        best = ds;
        c = [0.95, 0.35, 0.16];
    }
    if dt < best {
        best = dt;
        c = [0.1, 0.62, 0.74];
    }
    if db < best {
        best = db;
        c = [0.55, 0.2, 0.62];
    }
    if dr < best {
        best = dr;
        c = if p[0] < 0.0 {
            [0.95, 0.6, 0.18]
        } else {
            [0.12, 0.7, 0.78]
        };
    }
    if dsp < best {
        best = dsp;
        c = [0.98, 0.55, 0.16];
    }
    if df < best {
        best = df;
        c = if p[0] > 0.0 {
            [0.2, 0.7, 0.95]
        } else {
            [1.0, 0.55, 0.15]
        };
        if p[2] > 0.35 {
            c = [0.95, 0.25, 0.55];
        }
    }
    if dm < best {
        best = dm;
        c = [0.04, 0.05, 0.06];
    }
    if dgate < best {
        best = dgate;
        c = [0.75, 0.2, 0.95];
    }
    if dc < best {
        c = [0.1, 0.12, 0.14];
    }
    c
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn build_brush_atlas(size: u32) -> Vec<u8> {
    let tiles = 4u32;
    let tile = size / tiles;
    let mut out = vec![0u8; (size * size * 4) as usize];
    for ty in 0..tiles {
        for tx in 0..tiles {
            let k = ty * tiles + tx;
            for y in 0..tile {
                for x in 0..tile {
                    let u = (x as f32 + 0.5) / tile as f32 * 2.0 - 1.0;
                    let v = (y as f32 + 0.5) / tile as f32 * 2.0 - 1.0;
                    let r = (u * u + v * v).sqrt();
                    let n = fleck_hash([x as f32 * 0.37, y as f32 * 0.61, k as f32 * 1.7]);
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
                    out[i] = 255;
                    out[i + 1] = 255;
                    out[i + 2] = 255;
                    out[i + 3] = (a.clamp(0.0, 1.0) * 255.0) as u8;
                }
            }
        }
    }
    out
}

fn build_flecks() -> Vec<Fleck> {
    let spacing = 0.065f32;
    let nx = ((BOUNDS_MAX[0] - BOUNDS_MIN[0]) / spacing).ceil() as i32;
    let ny = ((BOUNDS_MAX[1] - BOUNDS_MIN[1]) / spacing).ceil() as i32;
    let nz = ((BOUNDS_MAX[2] - BOUNDS_MIN[2]) / spacing).ceil() as i32;
    let mut out = Vec::new();
    let mut samples = 0u64;
    for z in 0..nz {
        for y in 0..ny {
            for x in 0..nx {
                samples += 1;
                let h = fleck_hash([x as f32, y as f32, z as f32]);
                let p = [
                    BOUNDS_MIN[0] + (x as f32 + 0.2 + 0.6 * h) * spacing,
                    BOUNDS_MIN[1] + (y as f32 + 0.2 + 0.6 * h) * spacing,
                    BOUNDS_MIN[2] + (z as f32 + 0.2 + 0.6 * h) * spacing,
                ];
                let d = scene_sdf(p, 0.0);
                if d.abs() > spacing * 0.35 {
                    continue;
                }
                let e = 0.008;
                let n = [
                    scene_sdf([p[0] + e, p[1], p[2]], 0.0) - scene_sdf([p[0] - e, p[1], p[2]], 0.0),
                    scene_sdf([p[0], p[1] + e, p[2]], 0.0) - scene_sdf([p[0], p[1] - e, p[2]], 0.0),
                    scene_sdf([p[0], p[1], p[2] + e], 0.0) - scene_sdf([p[0], p[1], p[2] - e], 0.0),
                ];
                let nl = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(0.0001);
                out.push(Fleck {
                    pos: p,
                    normal: [n[0] / nl, n[1] / nl, n[2] / nl],
                    color: {
                        let c = fleck_color(p);
                        let k = 0.55 + 0.90 * h;
                        [c[0] * k, c[1] * (1.15 - 0.35 * h), c[2] * (0.80 + 0.55 * h)]
                    },
                    size: spacing * (0.9 + 0.9 * h),
                    seed: h,
                });
            }
        }
    }
    eprintln!("fleck samples: {samples}, surface: {}", out.len());
    out.sort_by_key(|f| {
        let bx = ((f.pos[0] - BOUNDS_MIN[0]) / 0.625)
            .floor()
            .clamp(0.0, 15.0) as u64;
        let by = ((f.pos[1] - BOUNDS_MIN[1]) / 0.5).floor().clamp(0.0, 7.0) as u64;
        let bz = ((f.pos[2] - BOUNDS_MIN[2]) / 0.625)
            .floor()
            .clamp(0.0, 15.0) as u64;
        let brick = bx + 16 * (by + 8 * bz);
        let morton = (((bx ^ by) << 1) ^ bz) & 0xffff;
        (brick << 16) | morton
    });
    out
}

fn build_voxels(flecks: &[Fleck]) -> Vec<Voxel> {
    flecks
        .iter()
        .map(|f| Voxel {
            pos: f.pos,
            color: f.color,
            size: f.size * 1.35,
        })
        .collect()
}

fn build_bricks_grid(t: f32, dims: [u32; 3]) -> Vec<[f32; 4]> {
    let size = [
        (BOUNDS_MAX[0] - BOUNDS_MIN[0]) / dims[0] as f32,
        (BOUNDS_MAX[1] - BOUNDS_MIN[1]) / dims[1] as f32,
        (BOUNDS_MAX[2] - BOUNDS_MIN[2]) / dims[2] as f32,
    ];
    let half_diag = 0.5 * (size[0] * size[0] + size[1] * size[1] + size[2] * size[2]).sqrt();
    let mut out = Vec::with_capacity((dims[0] * dims[1] * dims[2]) as usize);
    for z in 0..dims[2] {
        for y in 0..dims[1] {
            for x in 0..dims[0] {
                let lo = [
                    BOUNDS_MIN[0] + x as f32 * size[0],
                    BOUNDS_MIN[1] + y as f32 * size[1],
                    BOUNDS_MIN[2] + z as f32 * size[2],
                ];
                let mut min_d = f32::INFINITY;
                for cz in 0..=1 {
                    for cy in 0..=1 {
                        for cx in 0..=1 {
                            let p = [
                                lo[0] + cx as f32 * size[0],
                                lo[1] + cy as f32 * size[1],
                                lo[2] + cz as f32 * size[2],
                            ];
                            min_d = min_d.min(scene_sdf(p, t));
                        }
                    }
                }
                let center = [
                    lo[0] + size[0] * 0.5,
                    lo[1] + size[1] * 0.5,
                    lo[2] + size[2] * 0.5,
                ];
                min_d = min_d.min(scene_sdf(center, t));
                // SDF is 1-Lipschitz; subtracting half the brick diagonal is conservative.
                out.push([min_d - half_diag, 0.0, 0.0, 0.0]);
            }
        }
    }
    out
}

fn build_bricks(t: f32) -> Vec<[f32; 4]> {
    build_bricks_grid(t, GRID)
}

fn build_coarse_bricks(t: f32) -> Vec<[f32; 4]> {
    build_bricks_grid(t, [8, 4, 8])
}

fn halton(mut index: u32, base: u32) -> f32 {
    let mut f = 1.0;
    let mut r = 0.0;
    while index > 0 {
        f /= base as f32;
        r += f * (index % base) as f32;
        index /= base;
    }
    r
}

struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    width: u32,
    height: u32,
    params: wgpu::Buffer,
    portal_params: wgpu::Buffer,
    bricks: wgpu::Buffer,
    coarse_bricks: wgpu::Buffer,
    colour: wgpu::Buffer,
    portal_colour: wgpu::Buffer,
    history: wgpu::Buffer,
    taa_out: wgpu::Buffer,
    gbuffer_pipeline: wgpu::ComputePipeline,
    gbuffer_bg: wgpu::BindGroup,
    gbuffer_portal_bg: wgpu::BindGroup,
    lpv_inject_pipeline: wgpu::ComputePipeline,
    lpv_inject_bg: wgpu::BindGroup,
    lpv_prop_pipeline: wgpu::ComputePipeline,
    lpv_ab: wgpu::BindGroup,
    lpv_ba: wgpu::BindGroup,
    shading_pipeline: wgpu::ComputePipeline,
    shading_bg: wgpu::BindGroup,
    shading_portal_bg: wgpu::BindGroup,
    ssr_pipeline: wgpu::ComputePipeline,
    ssr_bg: wgpu::BindGroup,
    glass_pipeline: wgpu::ComputePipeline,
    glass_bg: wgpu::BindGroup,
    portal_pipeline: wgpu::ComputePipeline,
    portal_bg: wgpu::BindGroup,
    transition_pipeline: wgpu::ComputePipeline,
    transition_bg: wgpu::BindGroup,
    transition_out: wgpu::Buffer,
    selection_pipeline: wgpu::ComputePipeline,
    selection_bg: wgpu::BindGroup,
    selection_out: wgpu::Buffer,
    fleck_pipeline: wgpu::RenderPipeline,
    fleck_bg: wgpu::BindGroup,
    fleck_vertex_buffer: wgpu::Buffer,
    fleck_count: u32,
    voxel_pipeline: wgpu::RenderPipeline,
    voxel_bg: wgpu::BindGroup,
    voxel_vertex_buffer: wgpu::Buffer,
    voxel_count: u32,
    fleck_color: wgpu::Texture,
    fleck_color_view: wgpu::TextureView,
    fleck_aux: wgpu::Texture,
    fleck_aux_view: wgpu::TextureView,
    fleck_coverage: wgpu::Texture,
    fleck_coverage_view: wgpu::TextureView,
    fleck_depth_view: wgpu::TextureView,
    fleck_pixels: wgpu::Buffer,
    fleck_aux_pixels: wgpu::Buffer,
    fleck_coverage_pixels: wgpu::Buffer,
    fleck_row_bytes: u32,
    fleck_aux_row_bytes: u32,
    fleck_coverage_row_bytes: u32,
    fleck_resolve_pipeline: wgpu::ComputePipeline,
    fleck_resolve_bg: wgpu::BindGroup,
    ui_pipeline: wgpu::ComputePipeline,
    ui_bg: wgpu::BindGroup,
    ui_out: wgpu::Buffer,
    dof_pipeline: wgpu::ComputePipeline,
    dof_bg: wgpu::BindGroup,
    moblur_pipeline: wgpu::ComputePipeline,
    moblur_bg: wgpu::BindGroup,
    taa_pipeline: wgpu::ComputePipeline,
    taa_bg: wgpu::BindGroup,
    bloom_pipeline: wgpu::ComputePipeline,
    bloom_bg: wgpu::BindGroup,
    bloom2_pipeline: wgpu::ComputePipeline,
    bloom2_bg: wgpu::BindGroup,
    bloom3_pipeline: wgpu::ComputePipeline,
    bloom3_bg: wgpu::BindGroup,
    post_pipeline: wgpu::ComputePipeline,
    post_bg: wgpu::BindGroup,
    debug_pipeline: wgpu::ComputePipeline,
    debug_bg: wgpu::BindGroup,
    debug_fleck_bg: wgpu::BindGroup,
    debug_aux_bg: wgpu::BindGroup,
}

fn storage_buffer(device: &wgpu::Device, label: &str, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage: wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_SRC
            | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn compute_pipeline(
    device: &wgpu::Device,
    label: &str,
    source: String,
    entry: &str,
) -> wgpu::ComputePipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(label),
        layout: None,
        module: &module,
        entry_point: Some(entry),
        compilation_options: Default::default(),
        cache: None,
    })
}

fn fleck_render_pipeline(device: &wgpu::Device) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("fleck"),
        source: wgpu::ShaderSource::Wgsl(program(&[COMMON, FLECK]).into()),
    });
    let attrs = [
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x3,
            offset: 0,
            shader_location: 0,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x3,
            offset: 12,
            shader_location: 1,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x3,
            offset: 24,
            shader_location: 2,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32,
            offset: 36,
            shader_location: 3,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32,
            offset: 40,
            shader_location: 4,
        },
    ];
    let layout = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<Fleck>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &attrs,
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("fleck"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            buffers: &[Some(layout)],
            compilation_options: Default::default(),
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            unclipped_depth: false,
            polygon_mode: wgpu::PolygonMode::Fill,
            conservative: false,
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            targets: &[
                Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba32Float,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                }),
                Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::R32Float,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                }),
                Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba16Float,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                }),
            ],
            compilation_options: Default::default(),
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn fleck_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    params: &wgpu::Buffer,
    brush_view: &wgpu::TextureView,
    brush_sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("fleck"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: params.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(brush_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(brush_sampler),
            },
        ],
    })
}

fn voxel_render_pipeline(device: &wgpu::Device) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("voxel"),
        source: wgpu::ShaderSource::Wgsl(program(&[COMMON, VOXEL]).into()),
    });
    let attrs = [
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x3,
            offset: 0,
            shader_location: 0,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x3,
            offset: 12,
            shader_location: 1,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32,
            offset: 24,
            shader_location: 2,
        },
    ];
    let layout = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<Voxel>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &attrs,
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("voxel"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            buffers: &[Some(layout)],
            compilation_options: Default::default(),
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            unclipped_depth: false,
            polygon_mode: wgpu::PolygonMode::Fill,
            conservative: false,
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            targets: &[
                Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba32Float,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                }),
                Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::R32Float,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                }),
                Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba16Float,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                }),
            ],
            compilation_options: Default::default(),
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn bind_group(
    device: &wgpu::Device,
    label: &str,
    layout: &wgpu::BindGroupLayout,
    buffers: &[&wgpu::Buffer],
) -> wgpu::BindGroup {
    let entries: Vec<_> = buffers
        .iter()
        .enumerate()
        .map(|(i, b)| wgpu::BindGroupEntry {
            binding: i as u32,
            resource: b.as_entire_binding(),
        })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &entries,
    })
}

impl Renderer {
    fn new(width: u32, height: u32, device: wgpu::Device, queue: wgpu::Queue) -> Self {
        let pixels = width as u64 * height as u64;
        let pixel_bytes = pixels * 16;
        let lpv_cells = LPV_DIM[0] as u64 * LPV_DIM[1] as u64 * LPV_DIM[2] as u64;
        let lpv_bytes = lpv_cells * 16;

        let flecks = build_flecks();
        let fleck_count = flecks.len() as u32;
        let voxels = build_voxels(&flecks);
        let voxel_count = voxels.len() as u32;
        let voxel_vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("voxel_vertices"),
            contents: bytemuck::cast_slice(&voxels),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        });
        eprintln!("surface flecks: {fleck_count}");
        let fleck_vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("fleck_vertices"),
            contents: bytemuck::cast_slice(&flecks),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        });
        let fleck_color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("fleck_color"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2),
        });
        let fleck_color_view = fleck_color.create_view(&Default::default());
        let fleck_aux = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("fleck_aux"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2),
        });
        let fleck_aux_view = fleck_aux.create_view(&Default::default());
        let fleck_coverage = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("fleck_coverage"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2),
        });
        let fleck_coverage_view = fleck_coverage.create_view(&Default::default());
        let fleck_depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("fleck_depth"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2),
        });
        let fleck_depth_view = fleck_depth.create_view(&Default::default());
        let brush_size = 256u32;
        let brush_data = build_brush_atlas(brush_size);
        let fleck_brush = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("fleck_brush_atlas"),
            size: wgpu::Extent3d {
                width: brush_size,
                height: brush_size,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2),
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &fleck_brush,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &brush_data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(brush_size * 4),
                rows_per_image: Some(brush_size),
            },
            wgpu::Extent3d {
                width: brush_size,
                height: brush_size,
                depth_or_array_layers: 1,
            },
        );
        let fleck_brush_view = fleck_brush.create_view(&Default::default());
        let fleck_brush_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("fleck_brush_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        let fleck_row_bytes = ((width as u64 * 16 + 255) / 256 * 256) as u32;
        let fleck_pixels = storage_buffer(
            &device,
            "fleck_pixels",
            fleck_row_bytes as u64 * height as u64,
        );
        let fleck_aux_row_bytes = ((width as u64 * 4 + 255) / 256 * 256) as u32;
        let fleck_aux_pixels = storage_buffer(
            &device,
            "fleck_aux_pixels",
            fleck_aux_row_bytes as u64 * height as u64,
        );
        let fleck_coverage_row_bytes = ((width as u64 * 8 + 255) / 256 * 256) as u32;
        let fleck_coverage_pixels = storage_buffer(
            &device,
            "fleck_coverage_pixels",
            fleck_coverage_row_bytes as u64 * height as u64,
        );
        let fleck_aux2 = storage_buffer(&device, "fleck_aux2", pixel_bytes);
        let fleck_pipeline = fleck_render_pipeline(&device);
        let voxel_pipeline = voxel_render_pipeline(&device);

        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("params"),
            size: std::mem::size_of::<Params>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let fleck_bg = fleck_bind_group(
            &device,
            &fleck_pipeline.get_bind_group_layout(0),
            &params,
            &fleck_brush_view,
            &fleck_brush_sampler,
        );
        let voxel_bg = bind_group(
            &device,
            "voxel",
            &voxel_pipeline.get_bind_group_layout(0),
            &[&params],
        );
        let fleck_resolve_pipeline = compute_pipeline(
            &device,
            "fleck_resolve",
            program(&[COMMON, FLECK_RESOLVE]),
            "main",
        );
        let fleck_resolve_bg = bind_group(
            &device,
            "fleck_resolve",
            &fleck_resolve_pipeline.get_bind_group_layout(0),
            &[
                &params,
                &fleck_aux_pixels,
                &fleck_coverage_pixels,
                &fleck_aux2,
            ],
        );
        let portal_params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("portal_params"),
            size: std::mem::size_of::<Params>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bricks = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("bricks"),
            contents: bytemuck::cast_slice(&build_bricks(0.0)),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let coarse_bricks = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("coarse_bricks"),
            contents: bytemuck::cast_slice(&build_coarse_bricks(0.0)),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });

        let gbuf_a = storage_buffer(&device, "gbuf_a", pixel_bytes);
        let gbuf_b = storage_buffer(&device, "gbuf_b", pixel_bytes);
        let gbuf_c = storage_buffer(&device, "gbuf_c", pixel_bytes);
        let gbuf_d = storage_buffer(&device, "gbuf_d", pixel_bytes);
        let motion = storage_buffer(&device, "motion", pixel_bytes);
        let colour = storage_buffer(&device, "colour", pixel_bytes);
        let colour_ssr = storage_buffer(&device, "colour_ssr", pixel_bytes);
        let colour_glass = storage_buffer(&device, "colour_glass", pixel_bytes);
        let colour_portal = storage_buffer(&device, "colour_portal", pixel_bytes);
        let portal_colour = storage_buffer(&device, "portal_colour", pixel_bytes);
        let transition_out = storage_buffer(&device, "transition_out", pixel_bytes);
        let selection_out = storage_buffer(&device, "selection_out", pixel_bytes);
        let ui_out = storage_buffer(&device, "ui_out", pixel_bytes);
        let dof_out = storage_buffer(&device, "dof_out", pixel_bytes);
        let moblur_out = storage_buffer(&device, "moblur_out", pixel_bytes);
        let history = storage_buffer(&device, "history", pixel_bytes);
        let taa_out = storage_buffer(&device, "taa_out", pixel_bytes);
        let bloom = storage_buffer(&device, "bloom", pixel_bytes);
        let bloom2 = storage_buffer(&device, "bloom2", pixel_bytes);
        let bloom3 = storage_buffer(&device, "bloom3", pixel_bytes);
        let final_out = storage_buffer(&device, "final_out", pixel_bytes);
        let lpv_a = storage_buffer(&device, "lpv_a", lpv_bytes);
        let lpv_b = storage_buffer(&device, "lpv_b", lpv_bytes);

        let gbuffer_pipeline = compute_pipeline(
            &device,
            "gbuffer",
            program(&[COMMON, SCENE, GBUFFER]),
            "main",
        );
        let gbuffer_bg = bind_group(
            &device,
            "gbuffer",
            &gbuffer_pipeline.get_bind_group_layout(0),
            &[
                &params,
                &bricks,
                &coarse_bricks,
                &gbuf_a,
                &gbuf_b,
                &gbuf_c,
                &gbuf_d,
                &motion,
            ],
        );
        let gbuffer_portal_bg = bind_group(
            &device,
            "gbuffer_portal",
            &gbuffer_pipeline.get_bind_group_layout(0),
            &[
                &portal_params,
                &bricks,
                &coarse_bricks,
                &gbuf_a,
                &gbuf_b,
                &gbuf_c,
                &gbuf_d,
                &motion,
            ],
        );

        let lpv_inject_pipeline = compute_pipeline(
            &device,
            "lpv_inject",
            program(&[COMMON, SCENE, LPV_INJECT]),
            "main",
        );
        let lpv_inject_bg = bind_group(
            &device,
            "lpv_inject",
            &lpv_inject_pipeline.get_bind_group_layout(0),
            &[&params, &lpv_a],
        );

        let lpv_prop_pipeline = compute_pipeline(
            &device,
            "lpv_propagate",
            program(&[COMMON, SCENE, LPV_PROPAGATE]),
            "main",
        );
        let lpv_ab = bind_group(
            &device,
            "lpv_a_to_b",
            &lpv_prop_pipeline.get_bind_group_layout(0),
            &[&params, &lpv_a, &lpv_b],
        );
        let lpv_ba = bind_group(
            &device,
            "lpv_b_to_a",
            &lpv_prop_pipeline.get_bind_group_layout(0),
            &[&params, &lpv_b, &lpv_a],
        );

        let shading_pipeline = compute_pipeline(
            &device,
            "shading",
            program(&[COMMON, SCENE, SHADING]),
            "main",
        );
        let shading_bg = bind_group(
            &device,
            "shading",
            &shading_pipeline.get_bind_group_layout(0),
            &[
                &params,
                &gbuf_a,
                &gbuf_b,
                &gbuf_c,
                &gbuf_d,
                &lpv_a,
                &fleck_pixels,
                &fleck_aux2,
                &colour,
            ],
        );
        let shading_portal_bg = bind_group(
            &device,
            "shading_portal",
            &shading_pipeline.get_bind_group_layout(0),
            &[
                &portal_params,
                &gbuf_a,
                &gbuf_b,
                &gbuf_c,
                &gbuf_d,
                &lpv_a,
                &fleck_pixels,
                &fleck_aux2,
                &colour,
            ],
        );

        let ssr_pipeline = compute_pipeline(&device, "ssr", program(&[COMMON, SCENE, SSR]), "main");
        let ssr_bg = bind_group(
            &device,
            "ssr",
            &ssr_pipeline.get_bind_group_layout(0),
            &[&params, &colour, &gbuf_b, &gbuf_c, &colour_ssr],
        );

        let glass_pipeline =
            compute_pipeline(&device, "glass", program(&[COMMON, SCENE, GLASS]), "main");
        let glass_bg = bind_group(
            &device,
            "glass",
            &glass_pipeline.get_bind_group_layout(0),
            &[&params, &colour_ssr, &gbuf_c, &colour_glass],
        );

        let portal_pipeline =
            compute_pipeline(&device, "portal", program(&[COMMON, SCENE, PORTAL]), "main");
        let portal_bg = bind_group(
            &device,
            "portal",
            &portal_pipeline.get_bind_group_layout(0),
            &[
                &params,
                &colour_glass,
                &gbuf_c,
                &portal_colour,
                &colour_portal,
            ],
        );

        let transition_pipeline = compute_pipeline(
            &device,
            "transition",
            program(&[COMMON, TRANSITION]),
            "main",
        );
        let transition_bg = bind_group(
            &device,
            "transition",
            &transition_pipeline.get_bind_group_layout(0),
            &[&params, &final_out, &history, &transition_out],
        );

        let selection_pipeline =
            compute_pipeline(&device, "selection", program(&[COMMON, SELECTION]), "main");
        let selection_bg = bind_group(
            &device,
            "selection",
            &selection_pipeline.get_bind_group_layout(0),
            &[&params, &gbuf_a, &gbuf_c, &transition_out, &selection_out],
        );
        let ui_pipeline = compute_pipeline(&device, "ui", program(&[COMMON, UI]), "main");
        let ui_bg = bind_group(
            &device,
            "ui",
            &ui_pipeline.get_bind_group_layout(0),
            &[&params, &selection_out, &ui_out],
        );

        let dof_pipeline = compute_pipeline(&device, "dof", program(&[COMMON, DOF]), "main");
        let dof_bg = bind_group(
            &device,
            "dof",
            &dof_pipeline.get_bind_group_layout(0),
            &[&params, &colour_portal, &gbuf_c, &dof_out],
        );

        let moblur_pipeline =
            compute_pipeline(&device, "moblur", program(&[COMMON, MOBLUR]), "main");
        let moblur_bg = bind_group(
            &device,
            "moblur",
            &moblur_pipeline.get_bind_group_layout(0),
            &[&params, &dof_out, &motion, &moblur_out],
        );

        let taa_pipeline = compute_pipeline(&device, "taa", program(&[COMMON, TAA]), "main");
        let taa_bg = bind_group(
            &device,
            "taa",
            &taa_pipeline.get_bind_group_layout(0),
            &[&params, &moblur_out, &history, &motion, &taa_out],
        );

        let bloom_pipeline = compute_pipeline(&device, "bloom", program(&[COMMON, BLOOM]), "main");
        let bloom_bg = bind_group(
            &device,
            "bloom",
            &bloom_pipeline.get_bind_group_layout(0),
            &[&params, &taa_out, &bloom],
        );

        let bloom2_pipeline =
            compute_pipeline(&device, "bloom2", program(&[COMMON, BLOOM2]), "main");
        let bloom2_bg = bind_group(
            &device,
            "bloom2",
            &bloom2_pipeline.get_bind_group_layout(0),
            &[&params, &bloom, &bloom2],
        );

        let bloom3_pipeline =
            compute_pipeline(&device, "bloom3", program(&[COMMON, BLOOM3]), "main");
        let bloom3_bg = bind_group(
            &device,
            "bloom3",
            &bloom3_pipeline.get_bind_group_layout(0),
            &[&params, &bloom2, &bloom3],
        );
        let post_pipeline =
            compute_pipeline(&device, "post", program(&[COMMON, SCENE, POST]), "main");
        let post_bg = bind_group(
            &device,
            "post",
            &post_pipeline.get_bind_group_layout(0),
            &[&params, &taa_out, &bloom, &bloom2, &final_out],
        );

        let debug_pipeline =
            compute_pipeline(&device, "debug", program(&[COMMON, SCENE, DEBUG]), "main");
        let debug_bg = bind_group(
            &device,
            "debug",
            &debug_pipeline.get_bind_group_layout(0),
            &[
                &params,
                &gbuf_a,
                &gbuf_b,
                &gbuf_c,
                &gbuf_d,
                &lpv_a,
                &colour_ssr,
                &bloom,
                &final_out,
            ],
        );
        let debug_fleck_bg = bind_group(
            &device,
            "debug_fleck",
            &debug_pipeline.get_bind_group_layout(0),
            &[
                &params,
                &gbuf_a,
                &gbuf_b,
                &gbuf_c,
                &gbuf_d,
                &lpv_a,
                &colour_ssr,
                &fleck_pixels,
                &final_out,
            ],
        );
        let debug_aux_bg = bind_group(
            &device,
            "debug_aux",
            &debug_pipeline.get_bind_group_layout(0),
            &[
                &params,
                &gbuf_a,
                &gbuf_b,
                &gbuf_c,
                &gbuf_d,
                &lpv_a,
                &colour_ssr,
                &fleck_aux2,
                &final_out,
            ],
        );

        Self {
            device,
            queue,
            width,
            height,
            params,
            portal_params,
            bricks,
            coarse_bricks,
            colour,
            portal_colour,
            history,
            taa_out,
            gbuffer_pipeline,
            gbuffer_bg,
            gbuffer_portal_bg,
            lpv_inject_pipeline,
            lpv_inject_bg,
            lpv_prop_pipeline,
            lpv_ab,
            lpv_ba,
            shading_pipeline,
            shading_bg,
            shading_portal_bg,
            ssr_pipeline,
            ssr_bg,
            glass_pipeline,
            glass_bg,
            portal_pipeline,
            portal_bg,
            transition_pipeline,
            transition_bg,
            transition_out,
            selection_pipeline,
            selection_bg,
            selection_out,
            fleck_pipeline,
            fleck_bg,
            fleck_vertex_buffer,
            fleck_count,
            voxel_pipeline,
            voxel_bg,
            voxel_vertex_buffer,
            voxel_count,
            fleck_color,
            fleck_color_view,
            fleck_aux,
            fleck_aux_view,
            fleck_coverage,
            fleck_coverage_view,
            fleck_depth_view,
            fleck_pixels,
            fleck_aux_pixels,
            fleck_coverage_pixels,
            fleck_row_bytes,
            fleck_aux_row_bytes,
            fleck_coverage_row_bytes,
            fleck_resolve_pipeline,
            fleck_resolve_bg,
            ui_pipeline,
            ui_bg,
            ui_out,
            dof_pipeline,
            dof_bg,
            moblur_pipeline,
            moblur_bg,
            taa_pipeline,
            taa_bg,
            bloom_pipeline,
            bloom_bg,
            bloom2_pipeline,
            bloom2_bg,
            bloom3_pipeline,
            bloom3_bg,
            post_pipeline,
            post_bg,
            debug_pipeline,
            debug_bg,
            debug_fleck_bg,
            debug_aux_bg,
        }
    }

    fn render(
        &mut self,
        frames: u32,
        exposure: f32,
        bloom_strength: f32,
        debug: u32,
        focus: f32,
        dof_strength: f32,
        motion_blur: f32,
        ui: bool,
        transition: f32,
        stereo: f32,
        voxels: bool,
        fleck_mix: f32,
        fleck_size: f32,
        fleck_proj: f32,
        fleck_prelit: f32,
        selected: u32,
    ) {
        let mut prev_cam = [0.0; 3];
        let mut prev_target = [0.0; 3];
        let mut prev_jitter = [0.0; 2];
        let mut prev_time = 0.0f32;

        for frame in 0..frames {
            let t = frame as f32 * 0.10;
            let angle = -0.10 + t * 0.12;
            let radius = 4.8;
            let cam = [angle.cos() * radius, 1.3, angle.sin() * radius];
            let target = [0.0, -0.05, 0.0];
            let jitter = [halton(frame + 1, 2) - 0.5, halton(frame + 1, 3) - 0.5];
            self.queue
                .write_buffer(&self.bricks, 0, bytemuck::cast_slice(&build_bricks(t)));
            self.queue.write_buffer(
                &self.coarse_bricks,
                0,
                bytemuck::cast_slice(&build_coarse_bricks(t)),
            );
            let params = Params {
                size: [
                    self.width as f32,
                    self.height as f32,
                    1.0 / self.width as f32,
                    1.0 / self.height as f32,
                ],
                cam: [cam[0], cam[1], cam[2], t],
                look: [target[0], target[1], target[2], frame as f32],
                prev_cam: [prev_cam[0], prev_cam[1], prev_cam[2], prev_time],
                prev_target: [prev_target[0], prev_target[1], prev_target[2], 0.0],
                sun: [0.55, 0.8, 0.35, 2.2],
                misc: [jitter[0], jitter[1], exposure, bloom_strength],
                prev_misc: [prev_jitter[0], prev_jitter[1], 0.0, 0.0],
                grid: [debug as f32, focus, dof_strength, motion_blur],
                fx: [
                    transition,
                    self.fleck_row_bytes as f32 / 16.0,
                    stereo,
                    selected as f32,
                ],
                fleck: [fleck_mix, fleck_size, fleck_proj, 1.0],
                fleck2: [
                    fleck_prelit,
                    self.fleck_coverage_row_bytes as f32 / 4.0,
                    self.fleck_aux_row_bytes as f32 / 4.0,
                    0.0,
                ],
            };
            self.queue
                .write_buffer(&self.params, 0, bytemuck::bytes_of(&params));

            let portal_params = Params {
                size: params.size,
                cam: [0.0, 0.15, -6.2, t],
                look: [0.0, 0.05, 0.0, frame as f32],
                prev_cam: [0.0, 0.15, -6.2, t],
                prev_target: [0.0, 0.05, 0.0, 0.0],
                sun: params.sun,
                misc: [0.0, 0.0, exposure, bloom_strength],
                prev_misc: [0.0, 0.0, 0.0, 0.0],
                grid: [0.0, focus, dof_strength, motion_blur],
                fx: [0.0, 0.0, stereo, 0.0],
                fleck: [0.0, 1.0, 0.0, 0.0],
                fleck2: [0.0, 0.0, 0.0, 0.0],
            };
            self.queue
                .write_buffer(&self.portal_params, 0, bytemuck::bytes_of(&portal_params));

            let mut encoder = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("frame"),
                });

            self.pass(
                &mut encoder,
                "lpv_inject",
                &self.lpv_inject_pipeline,
                &self.lpv_inject_bg,
                (
                    LPV_DIM[0].div_ceil(4),
                    LPV_DIM[1].div_ceil(4),
                    LPV_DIM[2].div_ceil(4),
                ),
            );
            for i in 0..12 {
                let bg = if i % 2 == 0 {
                    &self.lpv_ab
                } else {
                    &self.lpv_ba
                };
                self.pass(
                    &mut encoder,
                    "lpv_propagate",
                    &self.lpv_prop_pipeline,
                    bg,
                    (
                        LPV_DIM[0].div_ceil(4),
                        LPV_DIM[1].div_ceil(4),
                        LPV_DIM[2].div_ceil(4),
                    ),
                );
            }
            self.pass(
                &mut encoder,
                "portal_gbuffer",
                &self.gbuffer_pipeline,
                &self.gbuffer_portal_bg,
                (self.width.div_ceil(8), self.height.div_ceil(8), 1),
            );
            self.pass(
                &mut encoder,
                "portal_shading",
                &self.shading_pipeline,
                &self.shading_portal_bg,
                (self.width.div_ceil(8), self.height.div_ceil(8), 1),
            );
            encoder.copy_buffer_to_buffer(
                &self.colour,
                0,
                &self.portal_colour,
                0,
                self.width as u64 * self.height as u64 * 16,
            );
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("flecks"),
                    color_attachments: &[
                        Some(wgpu::RenderPassColorAttachment {
                            view: &self.fleck_color_view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                store: wgpu::StoreOp::Store,
                            },
                        }),
                        Some(wgpu::RenderPassColorAttachment {
                            view: &self.fleck_aux_view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                store: wgpu::StoreOp::Store,
                            },
                        }),
                        Some(wgpu::RenderPassColorAttachment {
                            view: &self.fleck_coverage_view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                store: wgpu::StoreOp::Store,
                            },
                        }),
                    ],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.fleck_depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                if voxels || debug == 9 {
                    pass.set_pipeline(&self.voxel_pipeline);
                    pass.set_bind_group(0, &self.voxel_bg, &[]);
                    pass.set_vertex_buffer(0, self.voxel_vertex_buffer.slice(..));
                    pass.draw(0..36, 0..self.voxel_count);
                } else {
                    pass.set_pipeline(&self.fleck_pipeline);
                    pass.set_bind_group(0, &self.fleck_bg, &[]);
                    pass.set_vertex_buffer(0, self.fleck_vertex_buffer.slice(..));
                    pass.draw(0..4, 0..self.fleck_count);
                }
            }
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.fleck_color,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &self.fleck_pixels,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(self.fleck_row_bytes),
                        rows_per_image: Some(self.height),
                    },
                },
                wgpu::Extent3d {
                    width: self.width,
                    height: self.height,
                    depth_or_array_layers: 1,
                },
            );
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.fleck_aux,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &self.fleck_aux_pixels,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(self.fleck_aux_row_bytes),
                        rows_per_image: Some(self.height),
                    },
                },
                wgpu::Extent3d {
                    width: self.width,
                    height: self.height,
                    depth_or_array_layers: 1,
                },
            );
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.fleck_coverage,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &self.fleck_coverage_pixels,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(self.fleck_coverage_row_bytes),
                        rows_per_image: Some(self.height),
                    },
                },
                wgpu::Extent3d {
                    width: self.width,
                    height: self.height,
                    depth_or_array_layers: 1,
                },
            );
            self.pass(
                &mut encoder,
                "fleck_resolve",
                &self.fleck_resolve_pipeline,
                &self.fleck_resolve_bg,
                (self.width.div_ceil(8), self.height.div_ceil(8), 1),
            );
            self.pass(
                &mut encoder,
                "gbuffer",
                &self.gbuffer_pipeline,
                &self.gbuffer_bg,
                (self.width.div_ceil(8), self.height.div_ceil(8), 1),
            );
            self.pass(
                &mut encoder,
                "shading",
                &self.shading_pipeline,
                &self.shading_bg,
                (self.width.div_ceil(8), self.height.div_ceil(8), 1),
            );
            self.pass(
                &mut encoder,
                "ssr",
                &self.ssr_pipeline,
                &self.ssr_bg,
                (self.width.div_ceil(8), self.height.div_ceil(8), 1),
            );
            self.pass(
                &mut encoder,
                "glass",
                &self.glass_pipeline,
                &self.glass_bg,
                (self.width.div_ceil(8), self.height.div_ceil(8), 1),
            );
            self.pass(
                &mut encoder,
                "portal",
                &self.portal_pipeline,
                &self.portal_bg,
                (self.width.div_ceil(8), self.height.div_ceil(8), 1),
            );
            self.pass(
                &mut encoder,
                "dof",
                &self.dof_pipeline,
                &self.dof_bg,
                (self.width.div_ceil(8), self.height.div_ceil(8), 1),
            );
            self.pass(
                &mut encoder,
                "moblur",
                &self.moblur_pipeline,
                &self.moblur_bg,
                (self.width.div_ceil(8), self.height.div_ceil(8), 1),
            );
            self.pass(
                &mut encoder,
                "taa",
                &self.taa_pipeline,
                &self.taa_bg,
                (self.width.div_ceil(8), self.height.div_ceil(8), 1),
            );
            self.pass(
                &mut encoder,
                "bloom",
                &self.bloom_pipeline,
                &self.bloom_bg,
                (self.width.div_ceil(8), self.height.div_ceil(8), 1),
            );
            self.pass(
                &mut encoder,
                "bloom2",
                &self.bloom2_pipeline,
                &self.bloom2_bg,
                (self.width.div_ceil(8), self.height.div_ceil(8), 1),
            );
            self.pass(
                &mut encoder,
                "bloom3",
                &self.bloom3_pipeline,
                &self.bloom3_bg,
                (self.width.div_ceil(8), self.height.div_ceil(8), 1),
            );
            self.pass(
                &mut encoder,
                "post",
                &self.post_pipeline,
                &self.post_bg,
                (self.width.div_ceil(8), self.height.div_ceil(8), 1),
            );
            if debug != 0 {
                self.pass(
                    &mut encoder,
                    "debug",
                    &self.debug_pipeline,
                    if debug == 8 || debug == 9 || debug == 11 {
                        &self.debug_fleck_bg
                    } else if debug == 10 {
                        &self.debug_aux_bg
                    } else {
                        &self.debug_bg
                    },
                    (self.width.div_ceil(8), self.height.div_ceil(8), 1),
                );
            }
            self.pass(
                &mut encoder,
                "transition",
                &self.transition_pipeline,
                &self.transition_bg,
                (self.width.div_ceil(8), self.height.div_ceil(8), 1),
            );
            self.pass(
                &mut encoder,
                "selection",
                &self.selection_pipeline,
                &self.selection_bg,
                (self.width.div_ceil(8), self.height.div_ceil(8), 1),
            );
            if ui {
                self.pass(
                    &mut encoder,
                    "ui",
                    &self.ui_pipeline,
                    &self.ui_bg,
                    (self.width.div_ceil(8), self.height.div_ceil(8), 1),
                );
            }
            encoder.copy_buffer_to_buffer(
                &self.taa_out,
                0,
                &self.history,
                0,
                self.width as u64 * self.height as u64 * 16,
            );
            self.queue.submit(Some(encoder.finish()));

            prev_cam = cam;
            prev_target = target;
            prev_jitter = jitter;
            prev_time = t;
            eprintln!("rendered frame {}/{}", frame + 1, frames);
        }
    }

    fn pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        label: &str,
        pipeline: &wgpu::ComputePipeline,
        bg: &wgpu::BindGroup,
        groups: (u32, u32, u32),
    ) {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some(label),
            timestamp_writes: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bg, &[]);
        pass.dispatch_workgroups(groups.0, groups.1, groups.2);
    }

    fn readback(&self, source: &wgpu::Buffer) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let bytes = self.width as u64 * self.height as u64 * 16;
        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: bytes,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("readback"),
            });
        encoder.copy_buffer_to_buffer(source, 0, &staging, 0, bytes);
        self.queue.submit(Some(encoder.finish()));

        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        self.device.poll(wgpu::PollType::wait_indefinitely())?;
        rx.recv()??;
        let mapped = slice.get_mapped_range()?;
        let mut rgba = vec![0u8; self.width as usize * self.height as usize * 4];
        for (dst, src) in rgba.chunks_exact_mut(4).zip(mapped.chunks_exact(16)) {
            for c in 0..4 {
                let v = f32::from_le_bytes(src[c * 4..c * 4 + 4].try_into().unwrap());
                dst[c] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
        drop(mapped);
        staging.unmap();
        Ok(rgba)
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut width = 1280u32;
    let mut height = 720u32;
    let mut frames = 12u32;
    let mut exposure = 0.76f32;
    let mut bloom_strength = 0.42f32;
    let mut debug = 0u32;
    let mut focus = 4.7f32;
    let mut dof_strength = 0.3f32;
    let mut motion_blur = 0.03f32;
    let mut ui = false;
    let mut photo = false;
    let mut voxels = false;
    let mut fleck_mix = 1.0f32;
    let mut fleck_size = 1.5f32;
    let mut fleck_proj = 2.0f32;
    let mut fleck_prelit = 0.0f32;
    let mut selected = 2u32;
    let mut stereo = 0.0f32;
    let mut transition = 0.0f32;
    let mut out = PathBuf::from("renders/poc.png");

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--width" => width = args.next().ok_or("missing --width")?.parse()?,
            "--height" => height = args.next().ok_or("missing --height")?.parse()?,
            "--frames" => frames = args.next().ok_or("missing --frames")?.parse()?,
            "--exposure" => exposure = args.next().ok_or("missing --exposure")?.parse()?,
            "--bloom" => bloom_strength = args.next().ok_or("missing --bloom")?.parse()?,
            "--debug" => debug = args.next().ok_or("missing --debug")?.parse()?,
            "--focus" => focus = args.next().ok_or("missing --focus")?.parse()?,
            "--dof" => dof_strength = args.next().ok_or("missing --dof")?.parse()?,
            "--motion-blur" => motion_blur = args.next().ok_or("missing --motion-blur")?.parse()?,
            "--ui" => ui = true,
            "--photo" => photo = true,
            "--voxels" => voxels = true,
            "--fleck-mix" => fleck_mix = args.next().ok_or("missing --fleck-mix")?.parse()?,
            "--fleck-size" => fleck_size = args.next().ok_or("missing --fleck-size")?.parse()?,
            "--fleck-proj" => fleck_proj = args.next().ok_or("missing --fleck-proj")?.parse()?,
            "--stereo" => stereo = 0.25,
            "--fleck-prelit" => fleck_prelit = 1.0,
            "--select" => selected = args.next().ok_or("missing --select")?.parse()?,
            "--transition" => transition = args.next().ok_or("missing --transition")?.parse()?,
            "--out" => out = args.next().ok_or("missing --out")?.into(),
            other => return Err(format!("unknown argument: {other}").into()),
        }
    }
    if width == 0 || height == 0 || width > 4096 || height > 4096 {
        return Err("resolution must be 1..=4096".into());
    }
    if frames == 0 || frames > 256 {
        return Err("--frames must be 1..=256".into());
    }
    if photo {
        ui = false;
        transition = 0.0;
        motion_blur = 0.0;
        dof_strength = dof_strength.min(0.12);
    }

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
        apply_limit_buckets: false,
    }))?;
    eprintln!(
        "adapter: {} ({:?})",
        adapter.get_info().name,
        adapter.get_info().backend
    );
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("dreams-poc"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::default(),
        memory_hints: wgpu::MemoryHints::Performance,
        ..Default::default()
    }))?;

    let mut renderer = Renderer::new(width, height, device, queue);
    renderer.render(
        frames,
        exposure,
        bloom_strength,
        debug,
        focus,
        dof_strength,
        motion_blur,
        ui,
        transition,
        stereo,
        voxels,
        fleck_mix,
        fleck_size,
        fleck_proj,
        fleck_prelit,
        selected,
    );
    let rgba = renderer.readback(if ui {
        &renderer.ui_out
    } else {
        &renderer.selection_out
    })?;

    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = std::fs::File::create(&out)?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(&rgba)?;
    eprintln!("wrote {}", out.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    fn sources() -> Vec<(&'static str, String)> {
        vec![
            (
                "gbuffer",
                super::program(&[super::COMMON, super::SCENE, super::GBUFFER]),
            ),
            (
                "lpv_inject",
                super::program(&[super::COMMON, super::SCENE, super::LPV_INJECT]),
            ),
            (
                "lpv_propagate",
                super::program(&[super::COMMON, super::SCENE, super::LPV_PROPAGATE]),
            ),
            (
                "shading",
                super::program(&[super::COMMON, super::SCENE, super::SHADING]),
            ),
            ("taa", super::program(&[super::COMMON, super::TAA])),
            ("bloom", super::program(&[super::COMMON, super::BLOOM])),
            (
                "post",
                super::program(&[super::COMMON, super::SCENE, super::POST]),
            ),
            (
                "debug",
                super::program(&[super::COMMON, super::SCENE, super::DEBUG]),
            ),
            (
                "ssr",
                super::program(&[super::COMMON, super::SCENE, super::SSR]),
            ),
            (
                "glass",
                super::program(&[super::COMMON, super::SCENE, super::GLASS]),
            ),
            (
                "portal",
                super::program(&[super::COMMON, super::SCENE, super::PORTAL]),
            ),
            ("dof", super::program(&[super::COMMON, super::DOF])),
            ("moblur", super::program(&[super::COMMON, super::MOBLUR])),
            (
                "fleck_resolve",
                super::program(&[super::COMMON, super::FLECK_RESOLVE]),
            ),
            ("bloom2", super::program(&[super::COMMON, super::BLOOM2])),
            ("bloom3", super::program(&[super::COMMON, super::BLOOM3])),
            ("ui", super::program(&[super::COMMON, super::UI])),
            (
                "transition",
                super::program(&[super::COMMON, super::TRANSITION]),
            ),
            ("fleck", super::program(&[super::COMMON, super::FLECK])),
            ("voxel", super::program(&[super::COMMON, super::VOXEL])),
        ]
    }

    #[test]
    fn all_shaders_parse() {
        for (name, src) in sources() {
            if let Err(e) = naga::front::wgsl::parse_str(&src) {
                panic!("{name}: {e}");
            }
        }
    }
}
