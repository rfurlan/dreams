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
const DOF: &str = include_str!("dof.wgsl");
const MOBLUR: &str = include_str!("moblur.wgsl");
const BLOOM2: &str = include_str!("bloom2.wgsl");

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
    let mut d = sd_sphere([p[0] + 2.35, p[1] + 0.82, p[2] - 1.75], 0.2);
    d = d.min(sd_sphere([p[0] - 2.15, p[1] + 0.84, p[2] + 1.45], 0.16));
    d = d.min(sd_sphere([p[0] - 0.35, p[1] + 0.88, p[2] + 2.25], 0.13));
    d = d.min(sd_sphere([p[0] + 0.25, p[1] + 0.86, p[2] - 2.35], 0.15));
    d = d.min(sd_sphere([p[0] - 2.45, p[1] + 0.8, p[2] - 2.15], 0.11));
    d
}

fn glass_sdf(p: [f32; 3]) -> f32 {
    sd_sphere([p[0] - 2.35, p[1] - 0.55, p[2] - 0.4], 0.38)
}

fn scene_sdf(p: [f32; 3]) -> f32 {
    let ground = p[1] + 1.0;
    let sphere = sd_sphere([p[0] + 1.35, p[1] + 0.18, p[2] - 0.15], 0.78);
    let torus = sd_torus([p[0] - 1.05, p[1] + 0.72, p[2] + 0.1], 0.72, 0.2);
    let boxp = [p[0], p[1] + 0.62, p[2] + 1.1];
    let boxp = sd_round_box(boxp, [0.55, 0.3, 0.42], 0.12);
    let body = smin(smin(sphere, torus, 0.28), boxp, 0.18);
    let mut ribbon = sd_capsule(p, [-2.5, -0.85, -1.5], [-1.2, -0.15, -2.1], 0.085);
    ribbon = ribbon.min(sd_capsule(p, [-2.5, -0.85, -1.5], [-2.1, 0.2, -0.4], 0.07));
    ribbon = ribbon.min(sd_capsule(p, [2.5, -0.88, 1.0], [1.15, 0.35, 1.85], 0.075));
    ribbon = ribbon.min(sd_capsule(p, [2.5, -0.88, 1.0], [2.25, 0.15, -0.35], 0.06));
    ribbon = ribbon.min(sd_capsule(p, [-1.7, -0.97, 1.9], [1.5, -0.97, 1.9], 0.055));
    ribbon = ribbon.min(sd_capsule(
        p,
        [-3.0, -0.9, -0.2],
        [-2.35, 0.05, -1.25],
        0.06,
    ));
    ribbon = ribbon.min(sd_capsule(p, [3.0, -0.9, 0.2], [2.3, 0.15, 1.25], 0.06));
    ribbon = ribbon.min(sd_capsule(p, [0.0, -0.95, -2.5], [1.3, -0.25, -2.1], 0.05));
    ground.min(body.min(ribbon.min(splat_sdf(p).min(floater_sdf(p).min(glass_sdf(p))))))
}

fn floater_sdf(p: [f32; 3]) -> f32 {
    let mut d = sd_sphere([p[0] + 2.1, p[1] - 0.75, p[2] + 1.1], 0.18);
    d = d.min(sd_sphere([p[0] - 2.2, p[1] - 0.55, p[2] - 0.8], 0.15));
    d = d.min(sd_sphere([p[0] + 0.2, p[1] - 1.1, p[2] - 1.2], 0.13));
    d = d.min(sd_sphere([p[0] - 1.3, p[1] - 0.9, p[2] + 1.8], 0.1));
    d
}

fn build_bricks() -> Vec<[f32; 4]> {
    let size = [
        (BOUNDS_MAX[0] - BOUNDS_MIN[0]) / GRID[0] as f32,
        (BOUNDS_MAX[1] - BOUNDS_MIN[1]) / GRID[1] as f32,
        (BOUNDS_MAX[2] - BOUNDS_MIN[2]) / GRID[2] as f32,
    ];
    let half_diag = 0.5 * (size[0] * size[0] + size[1] * size[1] + size[2] * size[2]).sqrt();
    let mut out = Vec::with_capacity((GRID[0] * GRID[1] * GRID[2]) as usize);
    for z in 0..GRID[2] {
        for y in 0..GRID[1] {
            for x in 0..GRID[0] {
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
                            min_d = min_d.min(scene_sdf(p));
                        }
                    }
                }
                let center = [
                    lo[0] + size[0] * 0.5,
                    lo[1] + size[1] * 0.5,
                    lo[2] + size[2] * 0.5,
                ];
                min_d = min_d.min(scene_sdf(center));
                // SDF is 1-Lipschitz; subtracting half the brick diagonal is conservative.
                out.push([min_d - half_diag, 0.0, 0.0, 0.0]);
            }
        }
    }
    out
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
    history: wgpu::Buffer,
    taa_out: wgpu::Buffer,
    final_out: wgpu::Buffer,
    gbuffer_pipeline: wgpu::ComputePipeline,
    gbuffer_bg: wgpu::BindGroup,
    lpv_inject_pipeline: wgpu::ComputePipeline,
    lpv_inject_bg: wgpu::BindGroup,
    lpv_prop_pipeline: wgpu::ComputePipeline,
    lpv_ab: wgpu::BindGroup,
    lpv_ba: wgpu::BindGroup,
    shading_pipeline: wgpu::ComputePipeline,
    shading_bg: wgpu::BindGroup,
    ssr_pipeline: wgpu::ComputePipeline,
    ssr_bg: wgpu::BindGroup,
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
    post_pipeline: wgpu::ComputePipeline,
    post_bg: wgpu::BindGroup,
    debug_pipeline: wgpu::ComputePipeline,
    debug_bg: wgpu::BindGroup,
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

        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("params"),
            size: std::mem::size_of::<Params>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bricks = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("bricks"),
            contents: bytemuck::cast_slice(&build_bricks()),
            usage: wgpu::BufferUsages::STORAGE,
        });

        let gbuf_a = storage_buffer(&device, "gbuf_a", pixel_bytes);
        let gbuf_b = storage_buffer(&device, "gbuf_b", pixel_bytes);
        let gbuf_c = storage_buffer(&device, "gbuf_c", pixel_bytes);
        let gbuf_d = storage_buffer(&device, "gbuf_d", pixel_bytes);
        let motion = storage_buffer(&device, "motion", pixel_bytes);
        let colour = storage_buffer(&device, "colour", pixel_bytes);
        let colour_ssr = storage_buffer(&device, "colour_ssr", pixel_bytes);
        let dof_out = storage_buffer(&device, "dof_out", pixel_bytes);
        let moblur_out = storage_buffer(&device, "moblur_out", pixel_bytes);
        let history = storage_buffer(&device, "history", pixel_bytes);
        let taa_out = storage_buffer(&device, "taa_out", pixel_bytes);
        let bloom = storage_buffer(&device, "bloom", pixel_bytes);
        let bloom2 = storage_buffer(&device, "bloom2", pixel_bytes);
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
                &params, &bricks, &gbuf_a, &gbuf_b, &gbuf_c, &gbuf_d, &motion,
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
            &[&params, &gbuf_a, &gbuf_b, &gbuf_c, &gbuf_d, &lpv_a, &colour],
        );

        let ssr_pipeline = compute_pipeline(&device, "ssr", program(&[COMMON, SCENE, SSR]), "main");
        let ssr_bg = bind_group(
            &device,
            "ssr",
            &ssr_pipeline.get_bind_group_layout(0),
            &[&params, &colour, &gbuf_b, &gbuf_c, &colour_ssr],
        );

        let dof_pipeline = compute_pipeline(&device, "dof", program(&[COMMON, DOF]), "main");
        let dof_bg = bind_group(
            &device,
            "dof",
            &dof_pipeline.get_bind_group_layout(0),
            &[&params, &colour_ssr, &gbuf_c, &dof_out],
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

        Self {
            device,
            queue,
            width,
            height,
            params,
            history,
            taa_out,
            final_out,
            gbuffer_pipeline,
            gbuffer_bg,
            lpv_inject_pipeline,
            lpv_inject_bg,
            lpv_prop_pipeline,
            lpv_ab,
            lpv_ba,
            shading_pipeline,
            shading_bg,
            ssr_pipeline,
            ssr_bg,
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
            post_pipeline,
            post_bg,
            debug_pipeline,
            debug_bg,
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
    ) {
        let mut prev_cam = [0.0; 3];
        let mut prev_target = [0.0; 3];
        let mut prev_jitter = [0.0; 2];

        for frame in 0..frames {
            let t = frame as f32 * 0.10;
            let angle = -0.72 + t * 0.20;
            let radius = 3.95;
            let cam = [angle.cos() * radius, 1.05, angle.sin() * radius];
            let target = [0.0, -0.08, 0.0];
            let jitter = [halton(frame + 1, 2) - 0.5, halton(frame + 1, 3) - 0.5];
            let params = Params {
                size: [
                    self.width as f32,
                    self.height as f32,
                    1.0 / self.width as f32,
                    1.0 / self.height as f32,
                ],
                cam: [cam[0], cam[1], cam[2], t],
                look: [target[0], target[1], target[2], frame as f32],
                prev_cam: [prev_cam[0], prev_cam[1], prev_cam[2], 0.0],
                prev_target: [prev_target[0], prev_target[1], prev_target[2], 0.0],
                sun: [0.55, 0.8, 0.35, 2.2],
                misc: [jitter[0], jitter[1], exposure, bloom_strength],
                prev_misc: [prev_jitter[0], prev_jitter[1], 0.0, 0.0],
                grid: [debug as f32, focus, dof_strength, motion_blur],
            };
            self.queue
                .write_buffer(&self.params, 0, bytemuck::bytes_of(&params));

            let mut encoder = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("frame"),
                });

            self.pass(
                &mut encoder,
                "gbuffer",
                &self.gbuffer_pipeline,
                &self.gbuffer_bg,
                (self.width.div_ceil(8), self.height.div_ceil(8), 1),
            );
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
                    &self.debug_bg,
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

    fn readback(&self) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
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
        encoder.copy_buffer_to_buffer(&self.final_out, 0, &staging, 0, bytes);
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
    let mut focus = 4.1f32;
    let mut dof_strength = 0.25f32;
    let mut motion_blur = 0.03f32;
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
    );
    let rgba = renderer.readback()?;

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
