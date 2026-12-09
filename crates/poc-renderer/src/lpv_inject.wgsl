@group(0) @binding(1) var<storage, read_write> lpv_out: array<vec4<f32>>;

fn lpv_index(gid: vec3<u32>) -> u32 {
    return gid.x + LPV_DIM.x * (gid.y + LPV_DIM.y * gid.z);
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
    let p = BOUNDS_MIN + (vec3<f32>(gid) + vec3<f32>(0.5)) * LPV_CELL;
    let d = scene_opaque(p);
    var c = vec3<f32>(0.0);
    if (d < 0.85) {
        let m = material(p);
        c = m.albedo * 0.7 + m.emis * 3.0;
    }
    // A warm practical light near the sculpture, plus a cool bounce lobe.
    let wp = p - vec3<f32>(0.4, 1.3, -0.8);
    let warm = max(0.0, 1.0 - length(wp) / 4.0);
    c += vec3<f32>(1.0, 0.45, 0.16) * warm * 0.11;
    let cp = p - vec3<f32>(2.8, 0.7, 2.0);
    let cool = max(0.0, 1.0 - length(cp) / 3.5);
    c += vec3<f32>(0.1, 0.35, 0.8) * cool * 0.07;
    lpv_out[lpv_index(gid)] = vec4<f32>(c, 1.0);
}
