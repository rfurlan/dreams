@group(0) @binding(1) var<storage, read> colour: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> bloom: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> bloom2: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read_write> final_out: array<vec4<f32>>;

fn aces(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = vec2<u32>(u32(params.size.x), u32(params.size.y));
    if (gid.x >= dims.x || gid.y >= dims.y) {
        return;
    }
    let idx = gid.y * dims.x + gid.x;
    var col = colour[idx].rgb + bloom[idx].rgb * params.misc.w + bloom2[idx].rgb * params.misc.w * 0.45;
    col *= params.misc.z;

    let uv = (vec2<f32>(gid.xy) + 0.5) / params.size.xy;
    let d = distance(uv, vec2<f32>(0.5));
    col *= 1.0 - 0.28 * d * d;

    col = aces(col);
    col = smoothstep(vec3<f32>(0.015), vec3<f32>(0.985), col);
    let luma = dot(col, vec3<f32>(0.299, 0.587, 0.114));
    col = mix(vec3<f32>(luma), col, 1.16);
    col *= mix(vec3<f32>(0.92, 0.97, 1.08), vec3<f32>(1.06, 1.0, 0.92), smoothstep(0.0, 0.9, luma));
    col = pow(col, vec3<f32>(1.0 / 2.35));
    let grain = (hash12(vec2<f32>(gid.xy) + vec2<f32>(params.look.w * 17.0)) - 0.5) * 0.018;
    col += vec3<f32>(grain);
    final_out[idx] = vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
