@group(0) @binding(0) var scene_tex: texture_2d<f32>;
@group(0) @binding(1) var bloom_tex: texture_2d<f32>;
@group(0) @binding(2) var color_sampler: sampler;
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
    let scene = textureSample(scene_tex, color_sampler, in.uv).rgb;
    let bloom = textureSample(bloom_tex, color_sampler, in.uv).rgb;
    var colour = (scene + bloom * camera.params.y) * camera.params.x;
    colour = aces_tonemap(colour);
    colour = pow(max(colour, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
    return vec4<f32>(colour, 1.0);
}
