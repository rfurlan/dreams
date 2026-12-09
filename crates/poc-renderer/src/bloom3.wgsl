@group(0) @binding(1) var<storage, read> bloom2: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> bloom3: array<vec4<f32>>;

fn load(x: i32, y: i32, dims: vec2<i32>) -> vec3<f32> {
    let p = clamp(vec2<i32>(x, y), vec2<i32>(0), dims - vec2<i32>(1));
    return bloom2[u32(p.y) * u32(dims.x) + u32(p.x)].rgb;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (params.size.x <= 0.0) { return; }
    let dims = vec2<i32>(i32(params.size.x), i32(params.size.y));
    let ip = vec2<i32>(gid.xy);
    if (ip.x >= dims.x || ip.y >= dims.y) { return; }
    let offsets = array<vec2<i32>, 9>(
        vec2<i32>(0, 0),
        vec2<i32>(28, 0), vec2<i32>(-28, 0), vec2<i32>(0, 28), vec2<i32>(0, -28),
        vec2<i32>(20, 20), vec2<i32>(-20, 20), vec2<i32>(20, -20), vec2<i32>(-20, -20),
    );
    var sum = vec3<f32>(0.0);
    var wsum = 0.0;
    for (var i = 0; i < 9; i = i + 1) {
        let w = 1.0 / (1.0 + f32(offsets[i].x * offsets[i].x + offsets[i].y * offsets[i].y) * 0.0006);
        sum += load(ip.x + offsets[i].x, ip.y + offsets[i].y, dims) * w;
        wsum += w;
    }
    bloom3[gid.y * u32(dims.x) + gid.x] = vec4<f32>(sum / wsum, 1.0);
}
