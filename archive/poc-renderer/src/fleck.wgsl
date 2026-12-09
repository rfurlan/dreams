@group(0) @binding(1) var brush_tex: texture_2d<f32>;
@group(0) @binding(2) var brush_sampler: sampler;

struct FleckIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) size: f32,
    @location(4) seed: f32,
};

struct FleckOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec3<f32>,
    @location(2) seed: f32,
    @location(3) distance: f32,
};

struct FleckFragOut {
    @location(0) colour: vec4<f32>,
    @location(1) aux: vec4<f32>,
    @location(2) coverage: vec4<f32>,
};

fn hash12(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.xyx) * 0.1031);
    p3 += dot(p3, p3.zyx + 31.32);
    return fract((p3.x + p3.y) * p3.z);
}

@vertex
fn vs(
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) size: f32,
    @location(4) seed: f32,
    @builtin(vertex_index) vi: u32,
) -> FleckOut {
    var out: FleckOut;
    let fwd = normalize(params.look.xyz - params.cam.xyz);
    let right = normalize(cross(fwd, vec3<f32>(0.0, 1.0, 0.0)));
    let up = cross(right, fwd);
    let corners = array<vec2<f32>, 4>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(-1.0, 1.0),
        vec2<f32>(1.0, 1.0),
    );
    let c = corners[vi];
    let base_z = max(dot(pos - params.cam.xyz, fwd), 0.02);
    let projected_min = base_z * (2.0 * FOV / params.size.y) * params.fleck.z;
    let drawn_size = max(size * params.fleck.y, projected_min);
    let world = pos + (right * c.x + up * c.y) * drawn_size;
    let rel = world - params.cam.xyz;
    let z = max(dot(rel, fwd), 0.02);
    let aspect = aspect_ratio();
    let ndc = vec2<f32>(dot(rel, right) / (z * aspect * FOV),
                        dot(rel, up) / (z * FOV));
    let jitter = params.misc.xy * params.size.zw * 2.0;
    let depth = clamp(z / 50.0, 0.0, 1.0);
    out.position = vec4<f32>((ndc + jitter) * z, depth * z, z);
    out.uv = c * 0.5 + vec2<f32>(0.5);
    out.color = color;
    out.seed = seed;
    out.distance = length(world - params.cam.xyz);
    return out;
}

@fragment
fn fs(in: FleckOut) -> FleckFragOut {
    let r = length(in.uv - vec2<f32>(0.5));
    let edge = smoothstep(0.5, 0.18, r);
    let tile = u32(in.seed * 15.999);
    let tile_uv = (in.uv + vec2<f32>(f32(tile % 4u), f32(tile / 4u))) / 4.0;
    let brush = textureSample(brush_tex, brush_sampler, tile_uv).a;
    let d = hash12(in.uv * params.size.xy + vec2<f32>(in.seed * 37.0));
    let alpha = edge * brush * (0.55 + 0.45 * hash12(in.uv * 9.0 + vec2<f32>(in.seed)));
    if (alpha < 0.14 + 0.40 * d) {
        discard;
    }
    var out: FleckFragOut;
 out.colour = vec4<f32>(in.color, 1.0);
 out.aux = vec4<f32>(in.distance, 1.0, 0.0, 0.0);
 out.coverage = vec4<f32>(alpha, 0.0, 0.0, 0.0);
 return out;
}
