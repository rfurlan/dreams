@group(0) @binding(1) var<storage, read> gbuf_a: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> gbuf_b: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> gbuf_c: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read> gbuf_d: array<vec4<f32>>;
@group(0) @binding(5) var<storage, read> lpv: array<vec4<f32>>;
@group(0) @binding(6) var<storage, read> colour: array<vec4<f32>>;
@group(0) @binding(7) var<storage, read> bloom: array<vec4<f32>>;
@group(0) @binding(8) var<storage, read_write> final_out: array<vec4<f32>>;

fn lpv_index3(p: vec3<i32>) -> u32 {
    let x = clamp(p.x, 0, i32(LPV_DIM.x) - 1);
    let y = clamp(p.y, 0, i32(LPV_DIM.y) - 1);
    let z = clamp(p.z, 0, i32(LPV_DIM.z) - 1);
    return u32(x) + LPV_DIM.x * (u32(y) + LPV_DIM.y * u32(z));
}

fn lpv_sample(p: vec3<f32>) -> vec3<f32> {
    let q = (p - BOUNDS_MIN) / LPV_CELL - vec3<f32>(0.5);
    let i = vec3<i32>(floor(q));
    let f = fract(q);
    let c000 = lpv[lpv_index3(i)].rgb;
    let c100 = lpv[lpv_index3(i + vec3<i32>(1, 0, 0))].rgb;
    let c010 = lpv[lpv_index3(i + vec3<i32>(0, 1, 0))].rgb;
    let c110 = lpv[lpv_index3(i + vec3<i32>(1, 1, 0))].rgb;
    let c001 = lpv[lpv_index3(i + vec3<i32>(0, 0, 1))].rgb;
    let c101 = lpv[lpv_index3(i + vec3<i32>(1, 0, 1))].rgb;
    let c011 = lpv[lpv_index3(i + vec3<i32>(0, 1, 1))].rgb;
    let c111 = lpv[lpv_index3(i + vec3<i32>(1, 1, 1))].rgb;
    let x00 = mix(c000, c100, f.x);
    let x10 = mix(c010, c110, f.x);
    let x01 = mix(c001, c101, f.x);
    let x11 = mix(c011, c111, f.x);
    let y0 = mix(x00, x10, f.y);
    let y1 = mix(x01, x11, f.y);
    return mix(y0, y1, f.z);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = vec2<u32>(u32(params.size.x), u32(params.size.y));
    if (gid.x >= dims.x || gid.y >= dims.y) {
        return;
    }
    let idx = gid.y * dims.x + gid.x;
    let mode = u32(params.grid.x);
 if (mode == 8u || mode == 9u) {
 let f = bloom[gid.y * u32(params.fx.y) + gid.x];
 final_out[idx] = vec4<f32>(f.rgb * (0.35 + 0.65 * f.a) + vec3<f32>(f.a * 0.15), 1.0);
 return;
 }
 if (mode == 10u) {
 let a = bloom[idx];
 final_out[idx] = vec4<f32>(vec3<f32>(clamp(a.y, 0.0, 1.0)), 1.0);
 return;
 }
 if (mode == 11u) {
 let f = bloom[gid.y * u32(params.fx.y) + gid.x];
 final_out[idx] = vec4<f32>(f.rgb * (0.4 + 0.6 * f.a), 1.0);
 return;
 }
    var c = vec3<f32>(0.0);
    switch mode {
        case 1u: { c = gbuf_a[idx].rgb; }
        case 2u: { c = gbuf_b[idx].xyz * 0.5 + vec3<f32>(0.5); }
        case 3u: { c = vec3<f32>(clamp(gbuf_c[idx].w / 12.0, 0.0, 1.0)); }
        case 4u: { c = vec3<f32>(gbuf_d[idx].a); }
        case 5u: { c = lpv_sample(gbuf_c[idx].xyz); }
        case 6u: { c = bloom[idx].rgb; }
        case 7u: { c = colour[idx].rgb; }
        default: { c = colour[idx].rgb; }
    }
    final_out[idx] = vec4<f32>(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
