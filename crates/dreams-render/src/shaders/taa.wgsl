// Recovered TAA stage (src/gfx/draw/taa.cpp): reproject history with the previous
// view-projection, clamp to the current 3x3 neighbourhood, blend at 0.86.
@group(0) @binding(0) var current_tex: texture_2d<f32>;
@group(0) @binding(1) var history_tex: texture_2d<f32>;
@group(0) @binding(2) var world_tex: texture_2d<f32>;
@group(1) @binding(0) var<uniform> camera: Camera;

struct VOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) vertex_index: u32) -> VOut {
    let positions = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    let p = positions[vertex_index];
    var out: VOut;
    out.position = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>((p.x + 1.0) * 0.5, (1.0 - p.y) * 0.5);
    return out;
}

fn load_colour(tex: texture_2d<f32>, coord: vec2<i32>) -> vec3<f32> {
    let dims = textureDimensions(tex);
    let p = clamp(coord, vec2<i32>(0), vec2<i32>(dims) - vec2<i32>(1));
    return textureLoad(tex, p, 0).rgb;
}

@fragment
fn fs(in: VOut) -> @location(0) vec4<f32> {
    let dims = textureDimensions(current_tex);
    let p = vec2<i32>(clamp(in.uv * vec2<f32>(dims), vec2<f32>(0.0), vec2<f32>(dims) - vec2<f32>(1.0)));
    let current = load_colour(current_tex, p);
    let world = textureLoad(world_tex, p, 0);
    if (camera.misc.w < 0.5 || world.w < 0.5) {
        return vec4<f32>(current, 1.0);
    }
    let prev_clip = camera.prev_view_proj * vec4<f32>(world.xyz, 1.0);
    let prev_uv = (prev_clip.xy / prev_clip.w) * 0.5 + vec2<f32>(0.5, 0.5);
    if (prev_uv.x < 0.0 || prev_uv.x > 1.0 || prev_uv.y < 0.0 || prev_uv.y > 1.0) {
        return vec4<f32>(current, 1.0);
    }
    let hp = vec2<i32>(prev_uv * vec2<f32>(dims));
    var history = load_colour(history_tex, hp);
    var mn = current;
    var mx = current;
    for (var y = -1; y <= 1; y = y + 1) {
        for (var x = -1; x <= 1; x = x + 1) {
            let s = load_colour(current_tex, p + vec2<i32>(x, y));
            mn = min(mn, s);
            mx = max(mx, s);
        }
    }
    history = clamp(history, mn, mx);
    let blend = 0.86;
    let resolved = mix(current, history, blend);
    return vec4<f32>(resolved, 1.0);
}
