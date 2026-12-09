@group(0) @binding(0) var<uniform> camera: Camera;

struct FleckGpu {
    origin: vec4<f32>,
    normal: vec4<f32>,
    tangent: vec4<f32>,
    color: vec4<f32>,
    uv_rect: vec4<f32>, // min.xy, max.xy within the atlas slice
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
    @location(4) quad_uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) vertex_index: u32, @builtin(instance_index) instance_index: u32) -> VOut {
    let f = flecks[instance_index];
    let quad_uv = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    )[vertex_index];
    var uv = mix(f.uv_rect.xy, f.uv_rect.zw, quad_uv);
    let frame = camera.misc.z;
    uv = clamp(
        uv + vec2<f32>(sin(frame * 1.7 + f32(f.info.y)) * 0.008,
                       cos(frame * 2.3 + f32(f.info.y)) * 0.008),
        f.uv_rect.xy,
        f.uv_rect.zw,
    );
    let n = normalize(f.normal.xyz);
    let t = normalize(f.tangent.xyz);
    var b = cross(n, t);
    if (length(b) < 1.0e-4) {
        b = normalize(cross(n, vec3<f32>(0.0, 1.0, 0.0)));
    } else {
        b = normalize(b);
    }
    let corner = quad_uv * 2.0 - vec2<f32>(1.0);
    let forward = normalize(f.origin.xyz - camera.eye.xyz);
    let up_hint = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(forward.y) > 0.95);
    let billboard_right = normalize(cross(forward, up_hint));
    let billboard_up = cross(billboard_right, forward);
    let world = f.origin.xyz
        + billboard_right * corner.x * f.tangent.w
        + billboard_up * corner.y * f.normal.w
        + n * 0.01;
    var out: VOut;
    out.position = camera.view_proj * vec4<f32>(world, 1.0);
    out.uv = uv;
    out.quad_uv = quad_uv;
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
    let coverage = brush.a * 0.075 * clamp(camera.params.z, 0.0, 1.0);
    if (coverage < 0.01) {
        discard;
    }
    let paint = mix(in.color.rgb, brush.rgb, 0.25);
    return vec4<f32>(paint, coverage);
}
