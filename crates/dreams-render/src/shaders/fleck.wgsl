@group(0) @binding(0) var<uniform> camera: Camera;

struct FleckGpu {
    origin: vec4<f32>,
    normal: vec4<f32>,
    tangent: vec4<f32>,
    color: vec4<f32>,
    uv_rect: vec4<f32>, // min.xy, max.xy within the atlas slice
    info: vec4<u32>, // atlas slice, mesh index, ordinal, reserved
};

@group(1) @binding(0) var<storage, read> flecks: array<FleckGpu>;
@group(1) @binding(1) var atlas_tex: texture_2d_array<f32>;
@group(1) @binding(2) var atlas_sampler: sampler;

struct BrushVertex {
    @location(0) position: vec3<f32>,
};

struct VOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) layer: f32,
    @location(3) facing: f32,
};

@vertex
fn vs(
    in: BrushVertex,
    @builtin(instance_index) instance_index: u32,
) -> VOut {
    let f = flecks[instance_index];
    let n = normalize(f.normal.xyz);
    let t = normalize(f.tangent.xyz);
    var b = cross(n, t);
    if (length(b) < 1.0e-4) {
        b = normalize(cross(n, vec3<f32>(0.0, 1.0, 0.0)));
    } else {
        b = normalize(b);
    }
    let local = in.position;
    let uv = mix(
        f.uv_rect.xy,
        f.uv_rect.zw,
        clamp(local.xy * 0.5 + 0.5, vec2<f32>(0.0), vec2<f32>(1.0)),
    );
    let world = f.origin.xyz
        + t * local.x * f.tangent.w
        + b * local.y * f.normal.w
        + n * (local.z * f.normal.w * 0.35 + 0.012);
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
    // Mesh geometry is the HSMB brush silhouette. The atlas UV mapping is still
    // unresolved, so use the recovered mesh shape and the sampled brush colour with
    // a conservative constant coverage.
    let coverage = 0.20 * clamp(camera.params.z, 0.0, 1.0);
    let paint = mix(in.color.rgb, brush.rgb, 0.35);
    return vec4<f32>(paint, coverage);
}
