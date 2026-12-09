@group(0) @binding(1) var<storage, read> current: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> previous: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> transition_out: array<vec4<f32>>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = vec2<u32>(u32(params.size.x), u32(params.size.y));
    if (gid.x >= dims.x || gid.y >= dims.y) {
        return;
    }
    let idx = gid.y * dims.x + gid.x;
    let uv = (vec2<f32>(gid.xy) + 0.5) / params.size.xy;
    let amount = clamp(params.fx.x, 0.0, 1.0);
    let c = current[idx].rgb;
    if (amount <= 0.001) {
        transition_out[idx] = vec4<f32>(c, 1.0);
        return;
    }
    // Diagonal wipe between the previous final frame and this one.
    let phase = uv.x * 0.65 + uv.y * 0.35;
    let edge = smoothstep(amount - 0.06, amount + 0.02, phase);
    var col = mix(previous[idx].rgb, c, edge);
    let rim = smoothstep(0.035, 0.0, abs(phase - amount));
    col += rim * vec3<f32>(0.25, 0.65, 1.0) * (1.0 - amount);
    transition_out[idx] = vec4<f32>(col, 1.0);
}
