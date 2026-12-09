@group(0) @binding(0) var albedo_tex: texture_2d<f32>;
@group(0) @binding(1) var normal_tex: texture_2d<f32>;
@group(0) @binding(2) var world_tex: texture_2d<f32>;
@group(0) @binding(3) var gbuffer_sampler: sampler;
@group(1) @binding(0) var<uniform> camera: Camera;

struct VOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) vertex_index: u32) -> VOut {
    let positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let p = positions[vertex_index];
    var out: VOut;
    out.position = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>((p.x + 1.0) * 0.5, (1.0 - p.y) * 0.5);
    return out;
}

@fragment
fn fs(in: VOut) -> @location(0) vec4<f32> {
    let world = textureSample(world_tex, gbuffer_sampler, in.uv);
    if (world.w < 0.5) {
        return vec4<f32>(0.018, 0.026, 0.04, 1.0);
    }
    let albedo = textureSample(albedo_tex, gbuffer_sampler, in.uv);
    let normal_rough = textureSample(normal_tex, gbuffer_sampler, in.uv);
    let n = normalize(normal_rough.xyz);
    let l = normalize(camera.sun.xyz);
    let diffuse = max(dot(n, l), 0.0);
    let rim = pow(1.0 - abs(dot(n, normalize(camera.eye.xyz - world.xyz))), 2.0);
    let lit = albedo.rgb * (0.22 + 0.78 * diffuse) + vec3<f32>(0.08) * rim;
    return vec4<f32>(lit, 1.0);
}
