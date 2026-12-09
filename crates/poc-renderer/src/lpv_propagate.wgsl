@group(0) @binding(1) var<storage, read> lpv_in: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> lpv_out: array<vec4<f32>>;

fn lpv_index3(p: vec3<i32>) -> u32 {
    let x = clamp(p.x, 0, i32(LPV_DIM.x) - 1);
    let y = clamp(p.y, 0, i32(LPV_DIM.y) - 1);
    let z = clamp(p.z, 0, i32(LPV_DIM.z) - 1);
    return u32(x) + LPV_DIM.x * (u32(y) + LPV_DIM.y * u32(z));
}

@compute @workgroup_size(4, 4, 4)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    // Keep the shared Params binding in the reflected layout.
    if (params.size.x <= 0.0) {
        return;
    }
    if (gid.x >= LPV_DIM.x || gid.y >= LPV_DIM.y || gid.z >= LPV_DIM.z) {
        return;
    }
    let i = vec3<i32>(gid);
    let c = lpv_in[lpv_index3(i)];
    var sum = vec3<f32>(0.0);
    sum += lpv_in[lpv_index3(i + vec3<i32>(1, 0, 0))].rgb;
    sum += lpv_in[lpv_index3(i - vec3<i32>(1, 0, 0))].rgb;
    sum += lpv_in[lpv_index3(i + vec3<i32>(0, 1, 0))].rgb;
    sum += lpv_in[lpv_index3(i - vec3<i32>(0, 1, 0))].rgb;
    sum += lpv_in[lpv_index3(i + vec3<i32>(0, 0, 1))].rgb;
    sum += lpv_in[lpv_index3(i - vec3<i32>(0, 0, 1))].rgb;
    let avg = sum / 6.0;
    lpv_out[lpv_index3(i)] = vec4<f32>(mix(c.rgb, avg * 0.94, 0.58), 1.0);
}
