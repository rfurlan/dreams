@group(0) @binding(0) var<uniform> camera: Camera;

struct FleckGpu {
    origin: vec4<f32>,
    normal: vec4<f32>,
    tangent: vec4<f32>,
    color: vec4<f32>,
    info: vec4<u32>, // atlas slice, ordinal, reserved, reserved
};

@group(1) @binding(0) var<storage, read> flecks: array<FleckGpu>;
@group(1) @binding(1) var atlas_tex: texture_2d_array<f32>;
@group(1) @binding(2) var atlas_sampler: sampler;

struct VOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) layer: f32,
    @location(3) facing: f32,
};

@vertex
fn vs(@builtin(vertex_index) vertex_index: u32, @builtin(instance_index) instance_index: u32) -> VOut {
    let f = flecks[instance_index];
    let uv = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    )[vertex_index];
    let n = normalize(f.normal.xyz);
    let t = normalize(f.tangent.xyz);
    var b = cross(n, t);
    if (length(b) < 1.0e-4) {
        b = normalize(cross(n, vec3<f32>(0.0, 1.0, 0.0)));
    } else {
        b = normalize(b);
    }
    let corner = uv * 2.0 - vec2<f32>(1.0);
    let world = f.origin.xyz
        + t * corner.x * f.tangent.w
        + b * corner.y * f.tangent.w
        + n * 0.01;
    var out: VOut;
    out.position = camera.view_proj * vec4<f32>(world, 1.0);
    out.uv = uv;
    out.color = f.color;
    out.facing = dot(n, normalize(camera.eye.xyz - f.origin.xyz));
    out.layer = f32(min(f.info.x, u32(max(camera.misc.x, 1.0)) - 1u));
    return out;
}

@fragment
fn fs(in: VOut) -> @location(0) vec4<f32> {
    if (in.facing <= 0.0) {
        discard;
    }
    let brush = textureSample(atlas_tex, atlas_sampler, in.uv, i32(in.layer));
    let alpha = brush.a * clamp(camera.params.z, 0.0, 1.0);
    if (alpha < 0.02) {
        discard;
    }
    return vec4<f32>(in.color.rgb * brush.rgb, alpha);
}
