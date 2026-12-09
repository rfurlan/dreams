@group(0) @binding(1) var<storage, read> current: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> history: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> motion: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read_write> taa_out: array<vec4<f32>>;

fn load_current(p: vec2<i32>, dims: vec2<i32>) -> vec3<f32> {
    let q = clamp(p, vec2<i32>(0), dims - vec2<i32>(1));
    return current[u32(q.y) * u32(dims.x) + u32(q.x)].rgb;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = vec2<u32>(u32(params.size.x), u32(params.size.y));
    if (gid.x >= dims.x || gid.y >= dims.y) {
        return;
    }
    let idx = gid.y * dims.x + gid.x;
    let cur = current[idx].rgb;
    if (params.look.w < 1.0) {
        taa_out[idx] = vec4<f32>(cur, 1.0);
        return;
    }

    let uv = (vec2<f32>(gid.xy) + vec2<f32>(0.5)) / params.size.xy;
    let hist_uv = uv + motion[idx].xy;
    if (hist_uv.x < 0.0 || hist_uv.x > 1.0 || hist_uv.y < 0.0 || hist_uv.y > 1.0) {
        taa_out[idx] = vec4<f32>(cur, 1.0);
        return;
    }
    let hp = vec2<i32>(hist_uv * params.size.xy);
    let hidx = u32(clamp(hp.y, 0, i32(dims.y) - 1)) * dims.x + u32(clamp(hp.x, 0, i32(dims.x) - 1));
    var hist = history[hidx].rgb;

    // Clamp the history to the 3x3 neighbourhood of the current frame.
    let ip = vec2<i32>(gid.xy);
    let idims = vec2<i32>(dims);
    var mn = cur;
    var mx = cur;
    for (var y = -1; y <= 1; y = y + 1) {
        for (var x = -1; x <= 1; x = x + 1) {
            let s = load_current(ip + vec2<i32>(x, y), idims);
            mn = min(mn, s);
            mx = max(mx, s);
        }
    }
    hist = clamp(hist, mn, mx);
    let blend = 0.86;
    taa_out[idx] = vec4<f32>(mix(cur, hist, blend), 1.0);
}
