@group(0) @binding(1) var<storage, read> colour: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> bloom_out: array<vec4<f32>>;

fn sample(p: vec2<i32>, dims: vec2<i32>) -> vec3<f32> {
    let q = clamp(p, vec2<i32>(0), dims - vec2<i32>(1));
    return colour[u32(q.y) * u32(dims.x) + u32(q.x)].rgb;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    // Keep the shared Params binding in the reflected layout.
    if (params.size.x <= 0.0) {
        return;
    }
    let dims = vec2<u32>(u32(params.size.x), u32(params.size.y));
    if (gid.x >= dims.x || gid.y >= dims.y) {
        return;
    }
    let p = vec2<i32>(gid.xy);
    let idims = vec2<i32>(dims);
    var sum = vec3<f32>(0.0);
    var wsum = 0.0;
    let offsets = array<vec2<i32>, 9>(
        vec2<i32>(0, 0),
        vec2<i32>(2, 0), vec2<i32>(-2, 0), vec2<i32>(0, 2), vec2<i32>(0, -2),
        vec2<i32>(3, 3), vec2<i32>(-3, 3), vec2<i32>(3, -3), vec2<i32>(-3, -3),
    );
    for (var i = 0; i < 9; i = i + 1) {
        let c = sample(p + offsets[i], idims);
        let bright = max(c - vec3<f32>(0.42), vec3<f32>(0.0));
        let w = 1.0 / (1.0 + f32(offsets[i].x * offsets[i].x + offsets[i].y * offsets[i].y) * 0.08);
        sum += bright * w;
        wsum += w;
    }
    let idx = gid.y * dims.x + gid.x;
    bloom_out[idx] = vec4<f32>(sum / wsum, 1.0);
}
