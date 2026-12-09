@group(0) @binding(1) var<storage, read> colour: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> gbuf_b: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> gbuf_c: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read_write> ssr_out: array<vec4<f32>>;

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

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = vec2<u32>(u32(params.size.x), u32(params.size.y));
    if (gid.x >= dims.x || gid.y >= dims.y) {
        return;
    }
    let idx = gid.y * dims.x + gid.x;
    let base = colour[idx];
    let c = gbuf_c[idx];
    if (c.w <= 0.0) {
        ssr_out[idx] = base;
        return;
    }
    let n = normalize(gbuf_b[idx].xyz);
    let rough = gbuf_b[idx].w;
    if (rough > 0.62) {
        ssr_out[idx] = base;
        return;
    }

    let p = c.xyz;
    let view = normalize(params.cam.xyz - p);
    let refl = reflect(-view, n);
    let fresnel = pow(1.0 - max(dot(n, view), 0.0), 5.0);
    let sun_dir = normalize(params.sun.xyz);

    var reflected = sky_color(refl, sun_dir);
    var hit = false;
    var t = 0.22;
    for (var i = 0; i < 28; i = i + 1) {
        let sp = p + n * 0.015 + refl * t;
        let uv = project_current(sp);
        if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
            break;
        }
        let ip = vec2<i32>(uv * params.size.xy);
        let sx = clamp(ip.x, 0, i32(dims.x) - 1);
        let sy = clamp(ip.y, 0, i32(dims.y) - 1);
        let hidx = u32(sy) * dims.x + u32(sx);
        let sc = gbuf_c[hidx];
        if (sc.w > 0.0 && length(sp - sc.xyz) < 0.24) {
            reflected = colour[hidx].rgb;
            hit = true;
            break;
        }
        t += max(0.16, t * 0.1);
        if (t > 14.0) { break; }
    }

    let gloss = (1.0 - rough) * (0.25 + 0.75 * fresnel);
    let weight = select(gloss * 0.32, gloss * 0.68, hit);
    ssr_out[idx] = vec4<f32>(base.rgb + reflected * weight, 1.0);
}
