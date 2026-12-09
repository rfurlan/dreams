@group(0) @binding(1) var<storage, read> gbuf_a: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> gbuf_c: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> colour: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read_write> selection_out: array<vec4<f32>>;

fn selected(mat: f32, bit: u32) -> bool {
    return (mat >= 0.0) && (mat < 32.0) && ((1u << u32(mat + 0.5)) & bit) != 0u;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = vec2<i32>(i32(params.size.x), i32(params.size.y));
    let ip = vec2<i32>(gid.xy);
    if (ip.x >= dims.x || ip.y >= dims.y) {
        return;
    }
    let idx = gid.y * u32(dims.x) + gid.x;
    var col = colour[idx].rgb;
    let sid = u32(params.fx.w);
    if (sid < 32u && gbuf_c[idx].w > 0.0) {
        let bit = 1u << sid;
        let center = selected(gbuf_a[idx].a, bit);
        var edge = false;
        var glow = false;
        let offsets = array<vec2<i32>, 8>(
            vec2<i32>(1, 0), vec2<i32>(-1, 0), vec2<i32>(0, 1), vec2<i32>(0, -1),
            vec2<i32>(1, 1), vec2<i32>(-1, 1), vec2<i32>(1, -1), vec2<i32>(-1, -1),
        );
        for (var i = 0; i < 8; i = i + 1) {
            let q = clamp(ip + offsets[i], vec2<i32>(0), dims - vec2<i32>(1));
            let j = u32(q.y) * u32(dims.x) + u32(q.x);
            let s = selected(gbuf_a[j].a, bit);
            if (center != s) { edge = true; }
            if (s) { glow = true; }
        }
        let edge_col = vec3<f32>(1.0, 0.55, 0.12);
        if (center) {
            col = mix(col, edge_col, select(0.0, 0.55, edge));
        } else if (glow) {
            col = mix(col, edge_col, 0.22);
        }
    }
    selection_out[idx] = vec4<f32>(col, 1.0);
}
