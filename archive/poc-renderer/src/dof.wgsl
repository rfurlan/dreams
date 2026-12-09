@group(0) @binding(1) var<storage, read> colour: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> gbuf_c: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> dof_out: array<vec4<f32>>;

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
    let depth = gbuf_c[idx].w;
    if (depth <= 0.0) {
        dof_out[idx] = vec4<f32>(centre, 1.0);
        return;
    }
    let focus = max(params.grid.y, 0.5);
    let aperture = params.grid.z;
    let coc = clamp(abs(depth - focus) / focus, 0.0, 1.0) * aperture * 8.0;
    if (coc < 0.45) {
        dof_out[idx] = vec4<f32>(centre, 1.0);
        return;
    }
    let ip = vec2<i32>(gid.xy);
    let idims = vec2<i32>(dims);
    var sum = centre;
    var wsum = 1.0;
    for (var i = 0; i < 8; i = i + 1) {
        let a = f32(i) * (6.2831853 / 8.0);
        let off = vec2<i32>(vec2<f32>(cos(a), sin(a)) * coc);
        let w = 0.5 + 0.5 * cos(a * 2.0);
        sum += load(ip + off, idims) * w;
        wsum += w;
    }
    dof_out[idx] = vec4<f32>(sum / wsum, 1.0);
}
