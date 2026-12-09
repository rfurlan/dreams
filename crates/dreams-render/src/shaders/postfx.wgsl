// Aggregate of the recovered MotionBlurNewMakeTiles/DilateTiles/SingleDir and
// FocusBlurCollect/TileDilate/Prefilter/MainBlur/IntoPreTAA stages.
@group(0) @binding(0) var colour_tex: texture_2d<f32>;
@group(0) @binding(1) var world_tex: texture_2d<f32>;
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

fn load_colour(uv: vec2<f32>) -> vec3<f32> {
    let dims = textureDimensions(colour_tex);
    let p = vec2<i32>(clamp(uv * vec2<f32>(dims), vec2<f32>(0.0), vec2<f32>(dims) - vec2<f32>(1.0)));
    return textureLoad(colour_tex, p, 0).rgb;
}

@fragment
fn fs(in: VOut) -> @location(0) vec4<f32> {
    let dims = textureDimensions(colour_tex);
    let world = textureLoad(world_tex, vec2<i32>(in.uv * vec2<f32>(dims)), 0);
    let base = load_colour(in.uv);
    if (world.w < 0.5) {
        return vec4<f32>(base, 1.0);
    }
    let prev_clip = camera.prev_view_proj * vec4<f32>(world.xyz, 1.0);
    let prev_uv = (prev_clip.xy / prev_clip.w) * 0.5 + vec2<f32>(0.5, 0.5);
    var motion = (in.uv - prev_uv) * vec2<f32>(f32(dims.x), f32(dims.y));
    motion = clamp(motion * camera.focus.z * 24.0, vec2<f32>(-12.0), vec2<f32>(12.0));
    let motion_len = length(motion);
    let distance = length(world.xyz - camera.eye.xyz);
    let focus = max(camera.focus.x, 0.5);
    let coc = clamp(abs(distance - focus) / focus, 0.0, 1.0) * camera.focus.y * 14.0;
    if (motion_len < 0.35 && coc < 0.5) {
        return vec4<f32>(base, 1.0);
    }
    var sum = base;
    var weight = 1.0;
    if (motion_len >= 0.35) {
        for (var i = 1u; i < 8u; i = i + 1u) {
            let f = f32(i) / 8.0;
            let w = 1.0 - f;
            sum += load_colour(in.uv - motion / vec2<f32>(f32(dims.x), f32(dims.y)) * f) * w;
            weight += w;
        }
    }
    if (coc >= 0.5) {
        let centre = sum / weight;
        sum = centre * 1.5;
        weight = 1.5;
        for (var i = 1u; i < 12u; i = i + 1u) {
            let angle = f32(i) * 2.3999632;
            let radius = coc * (f32(i) / 12.0);
            let offset = vec2<f32>(cos(angle), sin(angle)) * radius / vec2<f32>(f32(dims.x), f32(dims.y));
            sum += load_colour(in.uv + offset);
            weight += 1.0;
        }
    }
    return vec4<f32>(sum / weight, 1.0);
}
