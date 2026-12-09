@group(0) @binding(1) var<storage, read> colour: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> gbuf_c: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> portal_colour: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read_write> portal_out: array<vec4<f32>>;

fn camera_ray(uv: vec2<f32>) -> vec3<f32> {
    let ndc = vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0)
        + params.misc.xy * params.size.zw * 2.0;
    let fwd = normalize(params.look.xyz - params.cam.xyz);
    let right = normalize(cross(fwd, vec3<f32>(0.0, 1.0, 0.0)));
    let up = cross(right, fwd);
    return normalize(fwd + right * ndc.x * aspect_ratio() * FOV + up * ndc.y * FOV);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = vec2<u32>(u32(params.size.x), u32(params.size.y));
    if (gid.x >= dims.x || gid.y >= dims.y) {
        return;
    }
    let idx = gid.y * dims.x + gid.x;
    let base = colour[idx];
    let rd = camera_ray((vec2<f32>(gid.xy) + 0.5) / params.size.xy);
    let ro = params.cam.xyz;
    let plane_z = -3.15;
    if (abs(rd.z) < 0.0001) {
        portal_out[idx] = base;
        return;
    }
    let t = (plane_z - ro.z) / rd.z;
    if (t <= 0.0) {
        portal_out[idx] = base;
        return;
    }
    let p = ro + rd * t;
    let local = vec2<f32>(p.x, p.y - 0.05);
    let r = length(local);
    if (r > 1.78) {
        portal_out[idx] = base;
        return;
    }
    let opaque = gbuf_c[idx];
    if (opaque.w > 0.0 && opaque.w < t) {
        portal_out[idx] = base;
        return;
    }
    let uv = vec2<f32>(0.5 + local.x / 3.56, 0.5 - local.y / 3.56);
    let ip = vec2<i32>(uv * params.size.xy);
    let sx = clamp(ip.x, 0, i32(dims.x) - 1);
    let sy = clamp(ip.y, 0, i32(dims.y) - 1);
    let port = portal_colour[u32(sy) * dims.x + u32(sx)].rgb;
    let edge = smoothstep(1.78, 1.55, r);
    portal_out[idx] = vec4<f32>(mix(base.rgb, port, edge * 0.92), 1.0);
}
