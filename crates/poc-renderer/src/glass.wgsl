@group(0) @binding(1) var<storage, read> colour: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> gbuf_c: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> glass_out: array<vec4<f32>>;

fn camera_ray(uv: vec2<f32>) -> vec3<f32> {
    let ndc = vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0)
        + params.misc.xy * params.size.zw * 2.0;
    let fwd = normalize(params.look.xyz - params.cam.xyz);
    let right = normalize(cross(fwd, vec3<f32>(0.0, 1.0, 0.0)));
    let up = cross(right, fwd);
    return normalize(fwd + right * ndc.x * aspect_ratio() * FOV + up * ndc.y * FOV);
}

fn project_current(p: vec3<f32>) -> vec2<f32> {
    let fwd = normalize(params.look.xyz - params.cam.xyz);
    let right = normalize(cross(fwd, vec3<f32>(0.0, 1.0, 0.0)));
    let up = cross(right, fwd);
    let rel = p - params.cam.xyz;
    let z = max(dot(rel, fwd), 0.001);
    let ndc = vec2<f32>(
        dot(rel, right) / (z * aspect_ratio() * FOV),
        dot(rel, up) / (z * FOV),
    );
    return ndc * 0.5 + 0.5;
}

fn trace_glass(ro: vec3<f32>, rd: vec3<f32>) -> f32 {
    var t = 0.02;
    for (var i = 0; i < 80; i = i + 1) {
        let d = glass_d(ro + rd * t);
        if (d < 0.001) {
            return t;
        }
        t += max(d, 0.01);
        if (t > 30.0) {
            break;
        }
    }
    return -1.0;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = vec2<u32>(u32(params.size.x), u32(params.size.y));
    if (gid.x >= dims.x || gid.y >= dims.y) {
        return;
    }
    let idx = gid.y * dims.x + gid.x;
    let base = colour[idx];
    let uv = (vec2<f32>(gid.xy) + 0.5) / params.size.xy;
    let rd = camera_ray(uv);
    let ro = params.cam.xyz;
    let t = trace_glass(ro, rd);
    if (t < 0.0) {
        glass_out[idx] = base;
        return;
    }
    let opaque_depth = gbuf_c[idx].w;
    if (opaque_depth > 0.0 && opaque_depth < t) {
        glass_out[idx] = base;
        return;
    }

    let p = ro + rd * t;
    let n = glass_normal(p);
    let view = normalize(params.cam.xyz - p);
    let sun_dir = normalize(params.sun.xyz);
    let sun_col = vec3<f32>(1.0, 0.82, 0.58) * params.sun.w;

    let refl = reflect(-view, n);
    let refr = refract(-view, n, 0.69);
    let env = sky_color(refl, sun_dir);
    var behind = sky_color(refr, sun_dir);
    let ruv = project_current(p + refr * 0.75);
    if (ruv.x >= 0.0 && ruv.x <= 1.0 && ruv.y >= 0.0 && ruv.y <= 1.0) {
        let ip = vec2<i32>(ruv * params.size.xy);
        let sx = clamp(ip.x, 0, i32(dims.x) - 1);
        let sy = clamp(ip.y, 0, i32(dims.y) - 1);
        let hidx = u32(sy) * dims.x + u32(sx);
        let sc = gbuf_c[hidx];
        if (sc.w <= 0.0 || sc.w > t * 0.98) {
            behind = colour[hidx].rgb;
        }
    }

    let fres = pow(1.0 - max(dot(n, view), 0.0), 4.0);
    let tint = vec3<f32>(0.72, 0.9, 1.0);
    let h = normalize(sun_dir + view);
    let glint = pow(max(dot(n, h), 0.0), 128.0) * 2.0;
    let glass = mix(behind * tint, env, fres) * 0.9
        + sun_col * glint
        + vec3<f32>(0.04, 0.1, 0.14)
        + vec3<f32>(0.25, 0.4, 0.5) * pow(1.0 - max(dot(n, view), 0.0), 2.0) * 0.35;
    glass_out[idx] = vec4<f32>(glass, 1.0);
}
