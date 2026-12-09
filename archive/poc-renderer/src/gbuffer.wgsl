@group(0) @binding(1) var<storage, read> bricks: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> coarse_bricks: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> gbuf_a: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read_write> gbuf_b: array<vec4<f32>>;
@group(0) @binding(5) var<storage, read_write> gbuf_c: array<vec4<f32>>;
@group(0) @binding(6) var<storage, read_write> gbuf_d: array<vec4<f32>>;
@group(0) @binding(7) var<storage, read_write> motion_out: array<vec4<f32>>;

struct TraceHit {
    hit: bool,
    t: f32,
};

fn fine_brick_min(p: vec3<f32>) -> f32 {
    let q = (p - BOUNDS_MIN) / BRICK_SIZE;
    let i = vec3<i32>(floor(q));
    let x = clamp(i.x, 0, GRID_I.x - 1);
    let y = clamp(i.y, 0, GRID_I.y - 1);
    let z = clamp(i.z, 0, GRID_I.z - 1);
    let idx = u32(x) + GRID_U.x * (u32(y) + GRID_U.y * u32(z));
    return bricks[idx].x;
}

fn coarse_brick_min(p: vec3<f32>) -> f32 {
 let q = (p - BOUNDS_MIN) / (BRICK_SIZE * 2.0);
 let i = vec3<i32>(floor(q));
 let ix = clamp(i.x, 0, 7);
 let iy = clamp(i.y, 0, 3);
 let iz = clamp(i.z, 0, 7);
 let idx = u32(ix) + 8u * (u32(iy) + 4u * u32(iz));
 return coarse_bricks[idx].x;
}

fn brick_min(p: vec3<f32>) -> f32 {
 return max(fine_brick_min(p), coarse_brick_min(p));
}

fn trace(ro: vec3<f32>, rd: vec3<f32>) -> TraceHit {
    var t = 0.02;
    for (var i = 0; i < 220; i = i + 1) {
        let p = ro + rd * t;
        let d = scene_opaque(p);
        if (d < 0.001) {
            return TraceHit(true, t);
        }
        let b = brick_min(p);
        t += max(max(d, b * 0.9), 0.004);
        if (t > 48.0) {
            break;
        }
    }
    return TraceHit(false, t);
}

fn camera_right() -> vec3<f32> {
    let fwd = normalize(params.look.xyz - params.cam.xyz);
    return normalize(cross(fwd, vec3<f32>(0.0, 1.0, 0.0)));
}

fn camera_origin(eye: f32) -> vec3<f32> {
    return params.cam.xyz + camera_right() * eye * params.fx.z;
}

fn camera_ray(uv: vec2<f32>) -> vec3<f32> {
    // Image rows increase downward; camera space is y-up.
    let ndc = vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0)
        + params.misc.xy * params.size.zw * 2.0;
    let fwd = normalize(params.look.xyz - params.cam.xyz);
    let right = normalize(cross(fwd, vec3<f32>(0.0, 1.0, 0.0)));
    let up = cross(right, fwd);
    return normalize(fwd + right * ndc.x * aspect_ratio() * FOV + up * ndc.y * FOV);
}

fn project_previous(p: vec3<f32>, eye: f32) -> vec2<f32> {
    let fwd = normalize(params.prev_target.xyz - params.prev_cam.xyz);
    let right = normalize(cross(fwd, vec3<f32>(0.0, 1.0, 0.0)));
    let up = cross(right, fwd);
    let rel = p - (params.prev_cam.xyz + right * eye * params.fx.z);
    let z = max(dot(rel, fwd), 0.001);
    let ndc = vec2<f32>(
        dot(rel, right) / (z * aspect_ratio() * FOV),
        dot(rel, up) / (z * FOV),
    );
    return ndc * 0.5 + 0.5 - params.prev_misc.xy * params.size.zw;
}

fn sky_visibility(p: vec3<f32>, n: vec3<f32>) -> f32 {
    let t = normalize(cross(n, select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(n.y) > 0.9)));
    let b = cross(n, t);
    let dirs = array<vec3<f32>, 5>(
        normalize(n + t * 0.55 + b * 0.2),
        normalize(n - t * 0.55 + b * 0.2),
        normalize(n + t * 0.2 - b * 0.55),
        normalize(n - t * 0.2 - b * 0.55),
        normalize(n + vec3<f32>(0.0, 0.9, 0.0)),
    );
    var visible = 0.0;
    for (var k = 0; k < 5; k = k + 1) {
        var t0 = 0.05;
        var blocked = false;
        for (var s = 0; s < 20; s = s + 1) {
            let d = scene_opaque(p + n * 0.01 + dirs[k] * t0);
            if (d < 0.008) {
                blocked = true;
                break;
            }
            t0 += max(d, 0.035);
            if (t0 > 2.4) {
                break;
            }
        }
        if (!blocked) {
            visible += 1.0;
        }
    }
    return visible / 5.0;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = vec2<u32>(u32(params.size.x), u32(params.size.y));
    if (gid.x >= dims.x || gid.y >= dims.y) {
        return;
    }
    let uv = (vec2<f32>(gid.xy) + 0.5) / params.size.xy;
    let eye = select(-1.0, 1.0, gid.x >= dims.x / 2u) * params.fx.z;
    let rd = camera_ray(uv);
    let ro = camera_origin(eye);
    let hit = trace(ro, rd);
    let idx = gid.y * dims.x + gid.x;
    let sun_dir = normalize(params.sun.xyz);

    if (hit.hit) {
        let p = ro + rd * hit.t;
        let n = scene_normal(p);
        let m = material(p);
        let vis = sky_visibility(p, n);
        var prev_p = p;
        if (m.id > 12.5) {
            prev_p = p - (moving_orb_pos(params.cam.w) - moving_orb_pos(params.prev_cam.w));
        }
        let prev_uv = project_previous(prev_p, eye);
        gbuf_a[idx] = vec4<f32>(m.albedo, m.id);
        gbuf_b[idx] = vec4<f32>(n, m.rough);
        gbuf_c[idx] = vec4<f32>(p, hit.t);
        gbuf_d[idx] = vec4<f32>(m.emis, vis);
        motion_out[idx] = vec4<f32>(prev_uv - uv, 0.0, 0.0);
    } else {
        let sky = sky_color(rd, sun_dir);
        gbuf_a[idx] = vec4<f32>(sky, 0.0);
        gbuf_b[idx] = vec4<f32>(0.0, 0.0, 1.0, 1.0);
        gbuf_c[idx] = vec4<f32>(0.0, 0.0, 0.0, 0.0);
        gbuf_d[idx] = vec4<f32>(sky, 0.0);
        motion_out[idx] = vec4<f32>(0.0);
    }
}
