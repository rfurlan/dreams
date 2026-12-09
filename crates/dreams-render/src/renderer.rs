//! Headless WGPU frame graph for the port.
//!
//! Passes: Hull cubes -> Fleck brush quads -> bloom compute -> post. The Hull pass uses
//! the CPU [`Hull`] cube list and the Fleck pass consumes the Hilbert-ordered samples
//! and decoded GNF atlas. The archived PoC's GBuffer/LPV stack is not silently claimed
//! here; its contracts are documented in `RENDERER.md` and remain the next port slice.

use std::path::Path;

use anyhow::{Context, Result, bail};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use wgpu::util::DeviceExt;

use dreams_csg::{Aabb, EditList, Fleck};

use crate::scene::{AtlasData, Camera, CameraPath, LoadedScene, Scene};

const COMMON: &str = include_str!("shaders/common.wgsl");
const HULL: &str = include_str!("shaders/hull.wgsl");
const FLECK: &str = include_str!("shaders/fleck.wgsl");
const BLOOM: &str = include_str!("shaders/bloom.wgsl");
const POST: &str = include_str!("shaders/post.wgsl");
const DEFERRED: &str = include_str!("shaders/deferred.wgsl");
const SDF_GBUFFER: &str = include_str!("shaders/sdf_gbuffer.wgsl");
const SSR: &str = include_str!("shaders/ssr.wgsl");
const POSTFX: &str = include_str!("shaders/postfx.wgsl");
const TAA: &str = include_str!("shaders/taa.wgsl");
const LPV_INJECT: &str = include_str!("shaders/lpv_inject.wgsl");
const LPV_PROPAGATE: &str = include_str!("shaders/lpv_propagate.wgsl");

#[derive(Clone, Copy, Debug)]
pub struct RenderSettings {
    pub width: u32,
    pub height: u32,
    pub frames: u32,
    pub exposure: f32,
    pub bloom: f32,
    pub fleck_mix: f32,
    pub debug: u32,
    pub focus: f32,
    pub dof: f32,
    pub motion_blur: f32,
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self {
            width: 512,
            height: 288,
            frames: 1,
            exposure: 1.0,
            bloom: 0.35,
            fleck_mix: 1.0,
            debug: 0,
            focus: 4.7,
            dof: 0.3,
            motion_blur: 0.03,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Image {
    pub fn write_png(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, self.width, self.height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header()?;
            writer.write_image_data(&self.pixels)?;
        }
        std::fs::write(path, out).with_context(|| format!("write {}", path.display()))?;
        Ok(())
    }
}

pub fn render_scene(path: &Path, settings: RenderSettings) -> Result<Image> {
    let scene = Scene::load(path)?;
    let loaded = scene.build(None)?;
    render_loaded(&loaded, settings)
}

pub fn render_loaded(scene: &LoadedScene, settings: RenderSettings) -> Result<Image> {
    if settings.width == 0 || settings.height == 0 {
        bail!("render size must be non-zero");
    }
    if settings.width > 4096 || settings.height > 4096 {
        bail!("render size must be <= 4096");
    }
    if settings.frames == 0 {
        bail!("frames must be >= 1");
    }
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
        apply_limit_buckets: false,
    }))
    .map_err(|e| anyhow::anyhow!("no WGPU adapter: {e}"))?;
    let mut limits = wgpu::Limits::default();
    limits.max_texture_array_layers = adapter.limits().max_texture_array_layers.max(1);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("dreams-port"),
        required_features: wgpu::Features::empty(),
        required_limits: limits,
        memory_hints: wgpu::MemoryHints::Performance,
        ..Default::default()
    }))?;
    let frame = Frame::new(&device, &queue, scene, settings)?;
    let has_path = frame.camera_path.is_some();
    if has_path {
        let mut last = None;
        for frame_index in 0..settings.frames {
            last = Some(frame.render(&device, &queue, settings, frame_index)?);
        }
        return Ok(last.expect("at least one frame"));
    }
    let mut accumulator = vec![0u64; settings.width as usize * settings.height as usize * 4];
    for frame_index in 0..settings.frames {
        let image = frame.render(&device, &queue, settings, frame_index)?;
        for (sum, value) in accumulator.iter_mut().zip(image.pixels.iter()) {
            *sum += *value as u64;
        }
    }
    let count = settings.frames as u64;
    let pixels = accumulator
        .into_iter()
        .map(|sum| ((sum + count / 2) / count) as u8)
        .collect();
    Ok(Image {
        width: settings.width,
        height: settings.height,
        pixels,
    })
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct CameraUniform {
    view_proj: [[f32; 4]; 4],
    inv_view_proj: [[f32; 4]; 4],
    prev_view_proj: [[f32; 4]; 4],
    eye: [f32; 4],
    sun: [f32; 4],
    params: [f32; 4],
    misc: [f32; 4],
    focus: [f32; 4],
    volume_min: [f32; 4],
    volume_max: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct HullVertex {
    position: [f32; 3],
    normal: [f32; 3],
    color: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct FleckGpu {
    origin: [f32; 4],
    normal: [f32; 4],
    tangent: [f32; 4],
    color: [f32; 4],
    uv_rect: [f32; 4],
    info: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct BrushVertex {
    position: [f32; 3],
}

#[derive(Clone, Copy, Debug)]
struct BrushDrawRange {
    index_start: u32,
    index_count: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct BloomParams {
    params: [f32; 4],
}

#[allow(dead_code)]
struct Frame {
    _atlas_texture: wgpu::Texture,
    width: u32,
    height: u32,
    camera: CameraUniform,
    camera_source: Camera,
    camera_path: Option<CameraPath>,
    layer_count: u32,
    bounds: Aabb,
    camera_buffer: wgpu::Buffer,
    camera_bind_group: wgpu::BindGroup,
    hull_pipeline: wgpu::RenderPipeline,
    hull_vertices: wgpu::Buffer,
    hull_count: u32,
    _volume_texture: wgpu::Texture,
    volume_view: wgpu::TextureView,
    sdf_gbuffer_pipeline: wgpu::RenderPipeline,
    volume_bind_group: wgpu::BindGroup,
    fleck_pipeline: wgpu::RenderPipeline,
    fleck_bind_group: wgpu::BindGroup,
    fleck_storage: wgpu::Buffer,
    fleck_count: u32,
    brush_vertex_buffer: wgpu::Buffer,
    brush_index_buffer: wgpu::Buffer,
    brush_ranges: Vec<BrushDrawRange>,
    mesh_instance_ranges: Vec<(u32, u32, u32)>,
    scene_color: wgpu::Texture,
    scene_view: wgpu::TextureView,
    _gbuffer_albedo: wgpu::Texture,
    gbuffer_albedo_view: wgpu::TextureView,
    _gbuffer_normal: wgpu::Texture,
    gbuffer_normal_view: wgpu::TextureView,
    _gbuffer_world: wgpu::Texture,
    gbuffer_world_view: wgpu::TextureView,
    _gbuffer_aux: wgpu::Texture,
    gbuffer_aux_view: wgpu::TextureView,
    deferred_pipeline: wgpu::RenderPipeline,
    deferred_bind_group: wgpu::BindGroup,
    lpv_a: wgpu::Buffer,
    lpv_b: wgpu::Buffer,
    lpv_inject_pipeline: wgpu::ComputePipeline,
    lpv_propagate_pipeline: wgpu::ComputePipeline,
    lpv_inject_bind_group: wgpu::BindGroup,
    lpv_ab: wgpu::BindGroup,
    lpv_ba: wgpu::BindGroup,
    _ssr_color: wgpu::Texture,
    ssr_view: wgpu::TextureView,
    ssr_pipeline: wgpu::RenderPipeline,
    ssr_bind_group: wgpu::BindGroup,
    _postfx_color: wgpu::Texture,
    postfx_view: wgpu::TextureView,
    postfx_pipeline: wgpu::RenderPipeline,
    postfx_bind_group: wgpu::BindGroup,
    _taa_history: wgpu::Texture,
    taa_history_view: wgpu::TextureView,
    _taa_color: wgpu::Texture,
    taa_view: wgpu::TextureView,
    taa_pipeline: wgpu::RenderPipeline,
    taa_bind_group: wgpu::BindGroup,
    depth_view: wgpu::TextureView,
    sampler: wgpu::Sampler,
    bloom_pipeline: wgpu::ComputePipeline,
    bloom_bind_group: wgpu::BindGroup,
    bloom_texture: wgpu::Texture,
    bloom_view: wgpu::TextureView,
    post_pipeline: wgpu::RenderPipeline,
    post_bind_group: wgpu::BindGroup,
    final_texture: wgpu::Texture,
    final_view: wgpu::TextureView,
}

impl Frame {
    fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &LoadedScene,
        settings: RenderSettings,
    ) -> Result<Self> {
        let width = settings.width;
        let height = settings.height;
        let max_array_layers = device.limits().max_texture_array_layers;
        let layer_count = scene
            .atlas
            .as_ref()
            .map(|a| a.layers.min(max_array_layers).max(1))
            .unwrap_or(1);
        let camera = camera_uniform(
            &scene.camera,
            settings,
            layer_count,
            scene.tree.config.bounds,
            scene.camera_path.as_ref(),
            0,
        );
        let camera_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("camera"),
            contents: bytemuck::bytes_of(&camera),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let camera_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("camera_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("camera_bind_group"),
            layout: &camera_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            }],
        });

        let scene_color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scene_color"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2),
        });
        let scene_view = scene_color.create_view(&Default::default());
        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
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
        let depth_view = depth.create_view(&Default::default());

        let mut hull_vertices = cube_vertices(&scene.cubes);
        let hull_count = hull_vertices.len() as u32;
        if hull_vertices.is_empty() {
            hull_vertices.push(HullVertex {
                position: [0.0; 3],
                normal: [0.0, 1.0, 0.0],
                color: [0.0; 3],
            });
        }
        let hull_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("hull_vertices"),
            contents: bytemuck::cast_slice(&hull_vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let hull_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hull"),
            source: wgpu::ShaderSource::Wgsl(program(&[COMMON, HULL]).into()),
        });
        let hull_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("hull_layout"),
            bind_group_layouts: &[Some(&camera_layout)],
            immediate_size: 0,
        });
        let hull_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hull_pipeline"),
            layout: Some(&hull_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &hull_shader,
                entry_point: Some("vs"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<HullVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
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
                    ],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &hull_shader,
                entry_point: Some("fs"),
                targets: &[
                    Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    }),
                    Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba16Float,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    }),
                    Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba16Float,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    }),
                    Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    }),
                ],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let gbuffer_albedo = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("gbuffer_albedo"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2),
        });
        let gbuffer_albedo_view = gbuffer_albedo.create_view(&Default::default());
        let gbuffer_normal = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("gbuffer_normal"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2),
        });
        let gbuffer_normal_view = gbuffer_normal.create_view(&Default::default());
        let gbuffer_world = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("gbuffer_world"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2),
        });
        let gbuffer_world_view = gbuffer_world.create_view(&Default::default());
        let gbuffer_aux = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("gbuffer_aux"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2),
        });
        let gbuffer_aux_view = gbuffer_aux.create_view(&Default::default());
        let deferred_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("deferred_sampler"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let deferred_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("deferred_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::NonFiltering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let lpv_cells = 32u64 * 16u64 * 32u64;
        let lpv_bytes = lpv_cells * 16;
        let lpv_a = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("lpv_a"),
            size: lpv_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let lpv_b = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("lpv_b"),
            size: lpv_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let deferred_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("deferred_bind_group"),
            layout: &deferred_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&gbuffer_albedo_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&gbuffer_normal_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&gbuffer_world_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&gbuffer_aux_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&deferred_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: lpv_a.as_entire_binding(),
                },
            ],
        });
        let deferred_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("deferred"),
            source: wgpu::ShaderSource::Wgsl(program(&[COMMON, DEFERRED]).into()),
        });
        let deferred_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("deferred_pipeline_layout"),
                bind_group_layouts: &[Some(&deferred_layout), Some(&camera_layout)],
                immediate_size: 0,
            });
        let deferred_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("deferred_pipeline"),
            layout: Some(&deferred_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &deferred_shader,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &deferred_shader,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let volume_resolution = 192u32;
        let volume_data = build_sdf_volume(
            &scene.edit_list,
            scene.tree.config.bounds,
            volume_resolution,
        );
        let volume_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sdf_volume"),
            size: wgpu::Extent3d {
                width: volume_resolution,
                height: volume_resolution,
                depth_or_array_layers: volume_resolution,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D3),
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &volume_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&volume_data),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(volume_resolution * 16),
                rows_per_image: Some(volume_resolution),
            },
            wgpu::Extent3d {
                width: volume_resolution,
                height: volume_resolution,
                depth_or_array_layers: volume_resolution,
            },
        );
        let volume_view = volume_texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("sdf_volume_view"),
            format: None,
            dimension: Some(wgpu::TextureViewDimension::D3),
            usage: None,
            aspect: wgpu::TextureAspect::All,
            base_mip_level: 0,
            mip_level_count: None,
            base_array_layer: 0,
            array_layer_count: None,
            swizzle: Default::default(),
        });
        let volume_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("volume_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D3,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let volume_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("volume_bind_group"),
            layout: &volume_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&volume_view),
            }],
        });
        let lpv_inject_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("lpv_inject_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D3,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let lpv_inject_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("lpv_inject_bind_group"),
            layout: &lpv_inject_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&volume_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: lpv_a.as_entire_binding(),
                },
            ],
        });
        let lpv_propagate_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("lpv_propagate_layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
        let lpv_ab = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("lpv_ab"),
            layout: &lpv_propagate_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: lpv_a.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: lpv_b.as_entire_binding(),
                },
            ],
        });
        let lpv_ba = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("lpv_ba"),
            layout: &lpv_propagate_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: lpv_b.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: lpv_a.as_entire_binding(),
                },
            ],
        });
        let lpv_inject_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("lpv_inject"),
            source: wgpu::ShaderSource::Wgsl(program(&[COMMON, LPV_INJECT]).into()),
        });
        let lpv_inject_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("lpv_inject_pipeline"),
                layout: Some(
                    &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("lpv_inject_pipeline_layout"),
                        bind_group_layouts: &[Some(&camera_layout), Some(&lpv_inject_layout)],
                        immediate_size: 0,
                    }),
                ),
                module: &lpv_inject_shader,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            });
        let lpv_propagate_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("lpv_propagate"),
            source: wgpu::ShaderSource::Wgsl(program(&[LPV_PROPAGATE]).into()),
        });
        let lpv_propagate_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("lpv_propagate_pipeline"),
                layout: Some(
                    &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("lpv_propagate_pipeline_layout"),
                        bind_group_layouts: &[
                            Some(&lpv_propagate_layout),
                            Some(&lpv_propagate_layout),
                        ],
                        immediate_size: 0,
                    }),
                ),
                module: &lpv_propagate_shader,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            });
        let sdf_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sdf_gbuffer"),
            source: wgpu::ShaderSource::Wgsl(program(&[COMMON, SDF_GBUFFER]).into()),
        });
        let sdf_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sdf_gbuffer_layout"),
            bind_group_layouts: &[Some(&camera_layout), Some(&volume_layout)],
            immediate_size: 0,
        });
        let sdf_gbuffer_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sdf_gbuffer_pipeline"),
            layout: Some(&sdf_layout),
            vertex: wgpu::VertexState {
                module: &sdf_shader,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &sdf_shader,
                entry_point: Some("fs"),
                targets: &[
                    Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    }),
                    Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba16Float,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    }),
                    Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba16Float,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    }),
                    Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    }),
                ],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let ssr_color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ssr_color"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2),
        });
        let ssr_view = ssr_color.create_view(&Default::default());
        let ssr_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ssr_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let ssr_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ssr_bind_group"),
            layout: &ssr_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&scene_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&gbuffer_world_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&gbuffer_normal_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&gbuffer_aux_view),
                },
            ],
        });
        let ssr_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ssr"),
            source: wgpu::ShaderSource::Wgsl(program(&[COMMON, SSR]).into()),
        });
        let ssr_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ssr_pipeline_layout"),
            bind_group_layouts: &[Some(&ssr_layout), Some(&camera_layout)],
            immediate_size: 0,
        });
        let ssr_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ssr_pipeline"),
            layout: Some(&ssr_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &ssr_shader,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &ssr_shader,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let postfx_color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("postfx_color"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2),
        });
        let postfx_view = postfx_color.create_view(&Default::default());
        let postfx_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("postfx_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let postfx_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("postfx_bind_group"),
            layout: &postfx_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&ssr_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&gbuffer_world_view),
                },
            ],
        });
        let postfx_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("postfx"),
            source: wgpu::ShaderSource::Wgsl(program(&[COMMON, POSTFX]).into()),
        });
        let postfx_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("postfx_pipeline_layout"),
                bind_group_layouts: &[Some(&postfx_layout), Some(&camera_layout)],
                immediate_size: 0,
            });
        let postfx_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("postfx_pipeline"),
            layout: Some(&postfx_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &postfx_shader,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &postfx_shader,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let taa_history = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("taa_history"),
            size: wgpu::Extent3d {
                width,
                height,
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
        let taa_history_view = taa_history.create_view(&Default::default());
        let zero_history = vec![0u8; width as usize * height as usize * 4];
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &taa_history,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &zero_history,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let taa_color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("taa_color"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2),
        });
        let taa_view = taa_color.create_view(&Default::default());
        let taa_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("taa_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let taa_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("taa_bind_group"),
            layout: &taa_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&postfx_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&taa_history_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&gbuffer_world_view),
                },
            ],
        });
        let taa_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("taa"),
            source: wgpu::ShaderSource::Wgsl(program(&[COMMON, TAA]).into()),
        });
        let taa_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("taa_pipeline_layout"),
            bind_group_layouts: &[Some(&taa_layout), Some(&camera_layout)],
            immediate_size: 0,
        });
        let taa_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("taa_pipeline"),
            layout: Some(&taa_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &taa_shader,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &taa_shader,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let (brush_vertices, brush_indices, brush_ranges) =
            build_brush_geometry(scene.hsmb.as_ref());
        let brush_vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("brush_vertices"),
            contents: bytemuck::cast_slice(&brush_vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let brush_index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("brush_indices"),
            contents: bytemuck::cast_slice(&brush_indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        let mut sorted_flecks = scene.flecks.clone();
        sorted_flecks.sort_by_key(|fleck| fleck.mesh_index);
        let mut mesh_instance_ranges: Vec<(u32, u32, u32)> = Vec::new();
        for (index, fleck) in sorted_flecks.iter().enumerate() {
            let mesh = fleck.mesh_index;
            if let Some((last_mesh, _, count)) = mesh_instance_ranges.last_mut()
                && *last_mesh == mesh
            {
                *count += 1;
            } else {
                mesh_instance_ranges.push((mesh, index as u32, 1));
            }
        }
        let fleck_count = sorted_flecks.len() as u32;
        let mut fleck_data: Vec<FleckGpu> = sorted_flecks.iter().map(fleck_gpu).collect();
        if fleck_data.is_empty() {
            fleck_data.push(FleckGpu {
                origin: [0.0; 4],
                normal: [0.0, 1.0, 0.0, 0.0],
                tangent: [1.0, 0.0, 0.0, 0.0],
                color: [0.0; 4],
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                info: [0; 4],
            });
        }
        let fleck_storage = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("flecks"),
            contents: bytemuck::cast_slice(&fleck_data),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let atlas_layers = scene
            .atlas
            .as_ref()
            .map(|atlas| atlas.layers)
            .unwrap_or(1)
            .min(device.limits().max_texture_array_layers)
            .max(1);
        let (_atlas_texture, atlas_view) =
            create_atlas(device, queue, scene.atlas.as_ref(), atlas_layers);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("atlas_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        let fleck_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fleck_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let fleck_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fleck_bind_group"),
            layout: &fleck_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: fleck_storage.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let fleck_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fleck"),
            source: wgpu::ShaderSource::Wgsl(program(&[COMMON, FLECK]).into()),
        });
        let fleck_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("fleck_pipeline_layout"),
                bind_group_layouts: &[Some(&camera_layout), Some(&fleck_layout)],
                immediate_size: 0,
            });
        let fleck_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("fleck_pipeline"),
            layout: Some(&fleck_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &fleck_shader,
                entry_point: Some("vs"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<BrushVertex>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x3,
                        offset: 0,
                        shader_location: 0,
                    }],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &fleck_shader,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let bloom_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("bloom"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2),
        });
        let bloom_view = bloom_texture.create_view(&Default::default());
        let bloom_params = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("bloom_params"),
            contents: bytemuck::bytes_of(&BloomParams {
                params: [0.72, 0.8, width as f32, height as f32],
            }),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bloom_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bloom_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let bloom_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bloom_bind_group"),
            layout: &bloom_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&taa_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&bloom_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: bloom_params.as_entire_binding(),
                },
            ],
        });
        let bloom_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("bloom"),
            source: wgpu::ShaderSource::Wgsl(program(&[BLOOM]).into()),
        });
        let bloom_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("bloom_pipeline_layout"),
                bind_group_layouts: &[Some(&bloom_layout)],
                immediate_size: 0,
            });
        let bloom_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("bloom_pipeline"),
            layout: Some(&bloom_pipeline_layout),
            module: &bloom_shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });

        let final_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("final"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2),
        });
        let final_view = final_texture.create_view(&Default::default());
        let post_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("post_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let post_bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post_bind_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let post_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("post_bind_group"),
            layout: &post_bind_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&taa_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&bloom_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&post_sampler),
                },
            ],
        });
        let post_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("post"),
            source: wgpu::ShaderSource::Wgsl(program(&[COMMON, POST]).into()),
        });
        let post_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("post_pipeline_layout"),
            bind_group_layouts: &[Some(&post_bind_layout), Some(&camera_layout)],
            immediate_size: 0,
        });
        let post_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("post_pipeline"),
            layout: Some(&post_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &post_shader,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &post_shader,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        Ok(Self {
            _atlas_texture,
            camera,
            camera_source: scene.camera,
            camera_path: scene.camera_path.clone(),
            layer_count,
            bounds: scene.tree.config.bounds,
            width,
            height,
            camera_buffer,
            camera_bind_group,
            hull_pipeline,
            hull_vertices: hull_buffer,
            hull_count,
            _volume_texture: volume_texture,
            volume_view,
            sdf_gbuffer_pipeline,
            volume_bind_group,
            fleck_pipeline,
            fleck_bind_group,
            fleck_storage,
            fleck_count,
            brush_vertex_buffer,
            brush_index_buffer,
            brush_ranges,
            mesh_instance_ranges,
            scene_color,
            scene_view,
            _gbuffer_albedo: gbuffer_albedo,
            gbuffer_albedo_view,
            _gbuffer_normal: gbuffer_normal,
            gbuffer_normal_view,
            _gbuffer_world: gbuffer_world,
            gbuffer_world_view,
            _gbuffer_aux: gbuffer_aux,
            gbuffer_aux_view,
            deferred_pipeline,
            deferred_bind_group,
            lpv_a,
            lpv_b,
            lpv_inject_pipeline,
            lpv_propagate_pipeline,
            lpv_inject_bind_group,
            lpv_ab,
            lpv_ba,
            _ssr_color: ssr_color,
            ssr_view,
            ssr_pipeline,
            ssr_bind_group,
            _postfx_color: postfx_color,
            postfx_view,
            postfx_pipeline,
            postfx_bind_group,
            _taa_history: taa_history,
            taa_history_view,
            _taa_color: taa_color,
            taa_view,
            taa_pipeline,
            taa_bind_group,
            depth_view,
            sampler,
            bloom_pipeline,
            bloom_bind_group,
            bloom_texture,
            bloom_view,
            post_pipeline,
            post_bind_group,
            final_texture,
            final_view,
        })
    }

    fn render(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _settings: RenderSettings,
        frame_index: u32,
    ) -> Result<Image> {
        let camera = camera_uniform(
            &self.camera_source,
            _settings,
            self.layer_count,
            self.bounds,
            self.camera_path.as_ref(),
            frame_index,
        );
        queue.write_buffer(&self.camera_buffer, 0, bytemuck::bytes_of(&camera));
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("frame"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("LPV_inject"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.lpv_inject_pipeline);
            pass.set_bind_group(0, &self.camera_bind_group, &[]);
            pass.set_bind_group(1, &self.lpv_inject_bind_group, &[]);
            pass.dispatch_workgroups(8, 4, 8);
        }
        for iteration in 0..12u32 {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("LPV_propagate"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.lpv_propagate_pipeline);
            let lpv_bind = if iteration % 2 == 0 {
                &self.lpv_ab
            } else {
                &self.lpv_ba
            };
            pass.set_bind_group(0, lpv_bind, &[]);
            pass.set_bind_group(1, lpv_bind, &[]);
            pass.dispatch_workgroups(8, 4, 8);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("sdf_gbuffer"),
                color_attachments: &[
                    Some(wgpu::RenderPassColorAttachment {
                        view: &self.gbuffer_albedo_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: 0.0,
                                g: 0.0,
                                b: 0.0,
                                a: 0.0,
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &self.gbuffer_normal_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: 0.0,
                                g: 0.0,
                                b: 0.0,
                                a: 0.0,
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &self.gbuffer_world_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: 0.0,
                                g: 0.0,
                                b: 0.0,
                                a: 0.0,
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &self.gbuffer_aux_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: 0.0,
                                g: 0.0,
                                b: 0.0,
                                a: 0.0,
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                ],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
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
            pass.set_pipeline(&self.sdf_gbuffer_pipeline);
            pass.set_bind_group(0, &self.camera_bind_group, &[]);
            pass.set_bind_group(1, &self.volume_bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("deferred_shading"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.scene_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.deferred_pipeline);
            pass.set_bind_group(0, &self.deferred_bind_group, &[]);
            pass.set_bind_group(1, &self.camera_bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ssr_glass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.ssr_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.ssr_pipeline);
            pass.set_bind_group(0, &self.ssr_bind_group, &[]);
            pass.set_bind_group(1, &self.camera_bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        if self.fleck_count > 0 {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("fleck_layer"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.ssr_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.camera_bind_group, &[]);
            pass.set_bind_group(1, &self.fleck_bind_group, &[]);
            pass.set_pipeline(&self.fleck_pipeline);
            pass.set_vertex_buffer(0, self.brush_vertex_buffer.slice(..));
            pass.set_index_buffer(self.brush_index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            for (mesh, instance_start, instance_count) in &self.mesh_instance_ranges {
                if let Some(range) = self.brush_ranges.get(*mesh as usize)
                    && range.index_count > 0
                {
                    pass.draw_indexed(
                        range.index_start..range.index_start + range.index_count,
                        0,
                        *instance_start..*instance_start + *instance_count,
                    );
                }
            }
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("MotionBlurNewMakeTiles_SingleDir_FocusBlurMain"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.postfx_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.postfx_pipeline);
            pass.set_bind_group(0, &self.postfx_bind_group, &[]);
            pass.set_bind_group(1, &self.camera_bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("taa"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.taa_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.taa_pipeline);
            pass.set_bind_group(0, &self.taa_bind_group, &[]);
            pass.set_bind_group(1, &self.camera_bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self._taa_color,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: &self._taa_history,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("bloom"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.bloom_pipeline);
            pass.set_bind_group(0, &self.bloom_bind_group, &[]);
            pass.dispatch_workgroups(self.width.div_ceil(8), self.height.div_ceil(8), 1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("post"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.final_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.post_pipeline);
            pass.set_bind_group(0, &self.post_bind_group, &[]);
            pass.set_bind_group(1, &self.camera_bind_group, &[]);
            pass.draw(0..3, 0..1);
        }

        let row_bytes = self.width * 4;
        let padded_row = row_bytes.div_ceil(256) * 256;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: padded_row as u64 * self.height as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.final_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(Some(encoder.finish()));
        let slice = readback.slice(..);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        device.poll(wgpu::PollType::wait_indefinitely())?;
        receiver
            .recv()
            .map_err(|e| anyhow::anyhow!("readback channel: {e}"))?
            .map_err(|e| anyhow::anyhow!("readback map: {e}"))?;
        let mapped = slice
            .get_mapped_range()
            .map_err(|e| anyhow::anyhow!("readback range: {e}"))?;
        let mut pixels = vec![0u8; row_bytes as usize * self.height as usize];
        for y in 0..self.height as usize {
            let src = y * padded_row as usize;
            let dst = y * row_bytes as usize;
            pixels[dst..dst + row_bytes as usize]
                .copy_from_slice(&mapped[src..src + row_bytes as usize]);
        }
        drop(mapped);
        readback.unmap();
        Ok(Image {
            width: self.width,
            height: self.height,
            pixels,
        })
    }
}

fn program(parts: &[&str]) -> String {
    let mut source = String::new();
    for part in parts {
        source.push_str(part);
        source.push('\n');
    }
    source
}

fn camera_uniform(
    camera: &Camera,
    settings: RenderSettings,
    layer_count: u32,
    bounds: Aabb,
    path: Option<&CameraPath>,
    frame: u32,
) -> CameraUniform {
    let current = path
        .map(|path| path.camera_at(camera, frame))
        .unwrap_or(*camera);
    let previous = path
        .map(|path| path.camera_at(camera, frame.saturating_sub(1)))
        .unwrap_or(current);
    let aspect = settings.width as f32 / settings.height as f32;
    let proj = Mat4::perspective_rh(current.fov_y, aspect, 0.05, 100.0);
    let view = Mat4::look_at_rh(
        Vec3::from_array(current.position),
        Vec3::from_array(current.target),
        Vec3::Y,
    );
    let prev_view = Mat4::look_at_rh(
        Vec3::from_array(previous.position),
        Vec3::from_array(previous.target),
        Vec3::Y,
    );
    let view_proj = proj * view;
    let prev_view_proj = proj * prev_view;
    CameraUniform {
        view_proj: view_proj.to_cols_array_2d(),
        inv_view_proj: view_proj.inverse().to_cols_array_2d(),
        prev_view_proj: prev_view_proj.to_cols_array_2d(),
        eye: [
            current.position[0],
            current.position[1],
            current.position[2],
            1.0,
        ],
        sun: [0.45, 0.78, 0.35, 0.0],
        params: [
            settings.exposure,
            settings.bloom,
            settings.fleck_mix,
            settings.debug as f32,
        ],
        misc: [
            layer_count as f32,
            0.0,
            frame as f32,
            if frame == 0 { 0.0 } else { 1.0 },
        ],
        focus: [
            settings.focus.max(0.1),
            settings.dof.max(0.0),
            settings.motion_blur.max(0.0),
            0.0,
        ],
        volume_min: [bounds.min[0], bounds.min[1], bounds.min[2], 1.0],
        volume_max: [bounds.max[0], bounds.max[1], bounds.max[2], 1.0],
    }
}

fn build_sdf_volume(edit_list: &EditList, bounds: Aabb, resolution: u32) -> Vec<[f32; 4]> {
    let size = bounds.size();
    let step = [
        size[0] / resolution as f32,
        size[1] / resolution as f32,
        size[2] / resolution as f32,
    ];
    let mut data = Vec::with_capacity((resolution * resolution * resolution) as usize);
    for z in 0..resolution {
        for y in 0..resolution {
            for x in 0..resolution {
                let p = [
                    bounds.min[0] + (x as f32 + 0.5) * step[0],
                    bounds.min[1] + (y as f32 + 0.5) * step[1],
                    bounds.min[2] + (z as f32 + 0.5) * step[2],
                ];
                let sample = edit_list.sample(p);
                data.push([sample.distance, sample.material as f32, 0.0, 1.0]);
            }
        }
    }
    data
}

fn create_atlas(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    atlas: Option<&AtlasData>,
    layers: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    let (width, height, bytes) = match atlas {
        Some(atlas) if atlas.layers > 0 => {
            let width = atlas.width;
            let height = atlas.height;
            let layer_bytes = width as usize * height as usize * 4;
            let used = layer_bytes * layers as usize;
            (
                width,
                height,
                atlas.pixels[..used.min(atlas.pixels.len())].to_vec(),
            )
        }
        _ => (1, 1, vec![255, 255, 255, 255]),
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("brush_atlas"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: layers.max(1),
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2Array),
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: layers.max(1),
        },
    );
    let view = texture.create_view(&wgpu::TextureViewDescriptor {
        label: Some("brush_atlas_view"),
        format: None,
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        usage: None,
        aspect: wgpu::TextureAspect::All,
        swizzle: Default::default(),
        base_mip_level: 0,
        mip_level_count: None,
        base_array_layer: 0,
        array_layer_count: Some(layers.max(1)),
    });
    (texture, view)
}

fn build_brush_geometry(
    hsmb: Option<&dreams_formats::Hsmb>,
) -> (Vec<BrushVertex>, Vec<u32>, Vec<BrushDrawRange>) {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let mut ranges = Vec::new();
    if let Some(hsmb) = hsmb {
        for mesh in &hsmb.meshes {
            let index_start = indices.len() as u32;
            if mesh.valid && mesh.index_count > 0 {
                let mut raw_vertices = Vec::new();
                for vertex in 0..mesh.vertex_count {
                    let source = mesh.vertex_start as usize + vertex as usize;
                    if let Some(raw) = hsmb.raw_vertex(source) {
                        raw_vertices.push(raw);
                    }
                }
                if !raw_vertices.is_empty() {
                    let mut min = [u16::MAX; 3];
                    let mut max = [0u16; 3];
                    for raw in &raw_vertices {
                        for axis in 0..3 {
                            min[axis] = min[axis].min(raw[axis]);
                            max[axis] = max[axis].max(raw[axis]);
                        }
                    }
                    let dest_vertex_start = vertices.len() as u32;
                    for raw in &raw_vertices {
                        let mut position = [0.0f32; 3];
                        for axis in 0..3 {
                            let span = max[axis].saturating_sub(min[axis]).max(1) as f32;
                            position[axis] = ((raw[axis] - min[axis]) as f32 / span) * 2.0 - 1.0;
                        }
                        vertices.push(BrushVertex { position });
                    }
                    if let Ok(mesh_indices) = hsmb.mesh_indices(mesh) {
                        indices.extend(
                            mesh_indices
                                .into_iter()
                                .map(|index| dest_vertex_start + index as u32),
                        );
                    }
                }
            }
            ranges.push(BrushDrawRange {
                index_start,
                index_count: indices.len() as u32 - index_start,
            });
        }
    }
    if vertices.is_empty() {
        vertices.push(BrushVertex {
            position: [0.0, 0.0, 0.0],
        });
    }
    if indices.is_empty() {
        indices.extend([0u32, 0, 0]);
    }
    (vertices, indices, ranges)
}

fn fleck_gpu(fleck: &Fleck) -> FleckGpu {
    FleckGpu {
        origin: [fleck.origin[0], fleck.origin[1], fleck.origin[2], 1.0],
        normal: [
            fleck.normal[0],
            fleck.normal[1],
            fleck.normal[2],
            fleck.projected_size,
        ],
        tangent: [
            fleck.tangent[0],
            fleck.tangent[1],
            fleck.tangent[2],
            fleck.world_size,
        ],
        color: [fleck.color[0], fleck.color[1], fleck.color[2], 1.0],
        uv_rect: fleck.uv_rect,
        info: [fleck.brush_slice, fleck.mesh_index, fleck.ordinal, 0],
    }
}

fn cube_vertices(cubes: &[dreams_csg::Cube]) -> Vec<HullVertex> {
    let palette = [
        [0.78, 0.31, 0.20],
        [0.22, 0.48, 0.72],
        [0.64, 0.63, 0.28],
        [0.42, 0.30, 0.62],
        [0.82, 0.72, 0.52],
    ];
    let faces: [([f32; 3], [[i8; 3]; 6]); 6] = [
        (
            [0.0, 0.0, 1.0],
            [
                [-1, -1, 1],
                [1, -1, 1],
                [1, 1, 1],
                [-1, -1, 1],
                [1, 1, 1],
                [-1, 1, 1],
            ],
        ),
        (
            [0.0, 0.0, -1.0],
            [
                [1, -1, -1],
                [-1, -1, -1],
                [-1, 1, -1],
                [1, -1, -1],
                [-1, 1, -1],
                [1, 1, -1],
            ],
        ),
        (
            [1.0, 0.0, 0.0],
            [
                [1, -1, 1],
                [1, -1, -1],
                [1, 1, -1],
                [1, -1, 1],
                [1, 1, -1],
                [1, 1, 1],
            ],
        ),
        (
            [-1.0, 0.0, 0.0],
            [
                [-1, -1, -1],
                [-1, -1, 1],
                [-1, 1, 1],
                [-1, -1, -1],
                [-1, 1, 1],
                [-1, 1, -1],
            ],
        ),
        (
            [0.0, 1.0, 0.0],
            [
                [-1, 1, 1],
                [1, 1, 1],
                [1, 1, -1],
                [-1, 1, 1],
                [1, 1, -1],
                [-1, 1, -1],
            ],
        ),
        (
            [0.0, -1.0, 0.0],
            [
                [-1, -1, -1],
                [1, -1, -1],
                [1, -1, 1],
                [-1, -1, -1],
                [1, -1, 1],
                [-1, -1, 1],
            ],
        ),
    ];
    let mut vertices = Vec::with_capacity(cubes.len() * 36);
    for cube in cubes {
        let color = palette[cube.material as usize % palette.len()];
        for (normal, corners) in faces {
            for corner in corners {
                vertices.push(HullVertex {
                    position: [
                        cube.center[0] + corner[0] as f32 * cube.half_extents[0],
                        cube.center[1] + corner[1] as f32 * cube.half_extents[1],
                        cube.center[2] + corner[2] as f32 * cube.half_extents[2],
                    ],
                    normal,
                    color,
                });
            }
        }
    }
    vertices
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cube_vertices_are_finite() {
        let cube = dreams_csg::Cube {
            center: [0.0, 0.0, 0.0],
            half_extents: [1.0, 1.0, 1.0],
            face_mask: 0xff,
            material: 0,
            brick_key: dreams_csg::BrickKey { x: 0, y: 0, z: 0 },
        };
        let vertices = cube_vertices(&[cube]);
        assert_eq!(vertices.len(), 36);
        assert!(
            vertices
                .iter()
                .all(|vertex| vertex.position.iter().all(|v| v.is_finite()))
        );
    }
}
