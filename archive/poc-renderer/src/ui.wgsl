@group(0) @binding(1) var<storage, read> colour: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> ui_out: array<vec4<f32>>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = vec2<u32>(u32(params.size.x), u32(params.size.y));
    if (gid.x >= dims.x || gid.y >= dims.y) {
        return;
    }
    let idx = gid.y * dims.x + gid.x;
    var c = colour[idx].rgb;
    let uv = (vec2<f32>(gid.xy) + 0.5) / params.size.xy;

    // Thin luminous frame; the alpha/UI layer in Dreams is a separate composite.
    let edge = min(min(uv.x, 1.0 - uv.x), min(uv.y, 1.0 - uv.y));
    let frame_line = smoothstep(0.007, 0.0, edge);
    c = mix(c, vec3<f32>(0.25, 0.75, 1.0), frame_line * 0.45);

    // Thermometer-style progress bar.
    let bar = step(0.08, uv.y) * step(uv.y, 0.115) * step(0.10, uv.x) * step(uv.x, 0.90);
    let t = clamp((uv.x - 0.10) / 0.80, 0.0, 1.0);
    let bar_col = 0.5 + 0.5 * cos(6.28318 * (t * vec3<f32>(0.85, 0.55, 0.25) + vec3<f32>(0.05, 0.55, 0.2)));
    c = mix(c, bar_col * 0.85, bar * 0.65);
    let outline = step(0.075, uv.y) * step(uv.y, 0.12) * step(0.095, uv.x) * step(uv.x, 0.905);
    c = mix(c, vec3<f32>(0.02, 0.03, 0.05), outline * (1.0 - bar) * 0.5);

    // Small status dot.
    let dp = uv - vec2<f32>(0.5, 0.94);
    let dotmask = smoothstep(0.018, 0.012, length(dp));
    c = mix(c, vec3<f32>(0.95, 0.35, 0.55), dotmask * 0.7);

    ui_out[idx] = vec4<f32>(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
