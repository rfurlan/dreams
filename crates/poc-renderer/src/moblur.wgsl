@group(0) @binding(1) var<storage, read> colour: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> motion: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> blur_out: array<vec4<f32>>;

fn load(p: vec2<i32>, dims: vec2<i32>) -> vec3<f32> {
    let q = clamp(p, vec2<i32>(0), dims - vec2<i32>(1));
    return colour[u32(q.y) * u32(dims.x) + u32(q.x)].rgb;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = vec2<u32>(u32(params.size.x), u32(params.size.y));
    if (gid.x >= dims.x || gid.y >= dims.y) {
        return;
    }
    let idx = gid.y * dims.x + gid.x;
    let centre = colour[idx].rgb;
    let m = motion[idx].xy * params.size.xy * params.grid.w;
    let dist = length(m);
    if (dist < 0.5) {
        blur_out[idx] = vec4<f32>(centre, 1.0);
        return;
    }
    let step = m * (min(dist, 4.0) / max(dist, 0.001)) / 8.0;
    let ip = vec2<i32>(gid.xy);
    let idims = vec2<i32>(dims);
    var sum = vec3<f32>(0.0);
    var wsum = 0.0;
    for (var i = 0; i < 8; i = i + 1) {
        let q = vec2<i32>(vec2<f32>(ip) - step * f32(i));
        let w = 1.0 - f32(i) / 9.0;
        sum += load(q, idims) * w;
        wsum += w;
    }
    blur_out[idx] = vec4<f32>(sum / wsum, 1.0);
}
