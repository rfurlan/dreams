@group(0) @binding(1) var<storage, read> gbuf_a: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> gbuf_b: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> gbuf_c: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read> gbuf_d: array<vec4<f32>>;
@group(0) @binding(5) var<storage, read> lpv: array<vec4<f32>>;
@group(0) @binding(6) var<storage, read> fleck_pixels: array<vec4<f32>>;
@group(0) @binding(7) var<storage, read> fleck_aux: array<vec4<f32>>;
@group(0) @binding(8) var<storage, read_write> colour_out: array<vec4<f32>>;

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

fn soft_shadow_fast(ro: vec3<f32>, rd: vec3<f32>) -> f32 {
    var res = 1.0;
    var t = 0.04;
    for (var i = 0; i < 24; i = i + 1) {
        let h = scene_opaque(ro + rd * t);
        res = min(res, 9.0 * h / t);
        t += clamp(h, 0.015, 0.32);
        if (res < 0.01 || t > 7.0) {
            break;
        }
    }
    return clamp(res, 0.0, 1.0);
}

fn soft_shadow(ro: vec3<f32>, rd: vec3<f32>) -> f32 {
    var res = 1.0;
    var t = 0.04;
    for (var i = 0; i < 48; i = i + 1) {
        let h = scene_opaque(ro + rd * t);
        res = min(res, 10.0 * h / t);
        t += clamp(h, 0.012, 0.3);
        if (res < 0.01 || t > 9.0) {
            break;
        }
    }
    return clamp(res, 0.0, 1.0);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = vec2<u32>(u32(params.size.x), u32(params.size.y));
    if (gid.x >= dims.x || gid.y >= dims.y) {
        return;
    }
    let idx = gid.y * dims.x + gid.x;
    let a = gbuf_a[idx];
    let b = gbuf_b[idx];
    let c = gbuf_c[idx];
    let d = gbuf_d[idx];
    let sun_dir = normalize(params.sun.xyz);
    let sun_col = vec3<f32>(1.0, 0.82, 0.58) * params.sun.w;

    if (c.w <= 0.0) {
        colour_out[idx] = vec4<f32>(d.rgb, 1.0);
        return;
    }

    let p = c.xyz;
    let n = normalize(b.xyz);
    var albedo = a.rgb;
    var fleck_col = vec3<f32>(0.0);
    var fleck_valid = 0.0;
    let fleck_row = u32(params.fx.y);
    if (fleck_row > 0u) {
        let f = fleck_pixels[gid.y * fleck_row + gid.x];
        let aux = fleck_aux[gid.y * fleck_row + gid.x];
        let z_valid = select(1.0 - smoothstep(0.05, 0.65, abs(aux.x - c.w)), 1.0, aux.x <= 0.0);
        let coverage = clamp(aux.y, 0.0, 1.0);
        fleck_col = f.rgb;
        fleck_valid = f.a * z_valid * (0.55 + 0.45 * coverage);
        if (fleck_valid > 0.05) {
            albedo = mix(albedo, f.rgb, clamp(fleck_valid * params.fleck.x, 0.0, 1.0));
        }
    }
    let rough = b.w;
    if (a.a < 0.5) {
        let cell = floor(p.xz * 7.0);
        let n = hash12(cell);
        albedo *= 0.90 + 0.18 * n;
        let brush = fbm2(p.xz * 3.0 + vec2<f32>(1.7, -0.4));
        albedo = mix(albedo, albedo * vec3<f32>(1.12, 1.02, 0.88), brush * 0.45);
        let line = smoothstep(0.018, 0.0, abs(fract(p.x * 2.0) - 0.5));
        albedo *= 1.0 - 0.05 * line;
    }
    let emis = d.rgb;
    let sky_vis = d.a;
    let view = normalize(params.cam.xyz - p);
    let ndl = max(dot(n, sun_dir), 0.0);
    let shadow = soft_shadow(p + n * 0.012, sun_dir);
    let direct = albedo * sun_col * ndl * shadow;

    let ambient_tint = mix(vec3<f32>(0.03, 0.045, 0.07), vec3<f32>(0.10, 0.15, 0.24), n.y * 0.5 + 0.5);
    let ambient = albedo * ambient_tint * (0.35 + 0.65 * sky_vis);

    let gi = lpv_sample(p);
    let indirect = (albedo * 0.9 + vec3<f32>(0.015)) * gi;

    let h = normalize(sun_dir + view);
    let spec_power = mix(48.0, 8.0, rough);
    let spec = pow(max(dot(n, h), 0.0), spec_power) * (0.5 - 0.35 * rough) * shadow;
    let refl = reflect(-view, n);
    let env = sky_color(refl, sun_dir);
    let reflection = env * (1.0 - rough) * (0.22 + 0.35 * pow(1.0 - max(dot(n, view), 0.0), 3.0));

    let local_p = vec3<f32>(1.8, 1.1, -1.4);
    let ldir = normalize(local_p - p);
    let ldist = length(local_p - p);
    let lsh = soft_shadow(p + n * 0.012, ldir);
    let local = albedo * vec3<f32>(1.0, 0.34, 0.12) * max(dot(n, ldir), 0.0)
        * lsh * (1.0 / (1.0 + ldist * ldist * 0.22)) * 2.4;

    // SpotLight / SpotShadow: analytic cone with an SDF shadow.
    let spot_pos = vec3<f32>(-1.6, 2.1, 1.8);
    let spot_dir = normalize(vec3<f32>(-0.1, 0.0, 0.0) - spot_pos);
    let sp = spot_pos - p;
    let sd = normalize(sp);
    let sdist = length(sp);
    let cone = smoothstep(0.52, 0.88, dot(-sd, spot_dir));
    let ssh = soft_shadow_fast(p + n * 0.012, sd);
    let spot = albedo * vec3<f32>(0.18, 0.62, 1.0) * max(dot(n, sd), 0.0)
        * cone * ssh * (1.0 / (1.0 + sdist * sdist * 0.18)) * 2.0;

    // OrthoShadow / fill: a second directional light with a soft analytic shadow.
    let fill_dir = normalize(vec3<f32>(0.5, 0.55, -0.7));
    let fsh = soft_shadow_fast(p + n * 0.012, fill_dir);
    let fill = albedo * vec3<f32>(0.28, 0.34, 0.55)
        * max(dot(n, fill_dir), 0.0) * fsh * 0.55;

    let rim = pow(1.0 - max(dot(n, view), 0.0), 3.0);
    let rim_col = vec3<f32>(0.15, 0.35, 0.55) * rim * (0.25 + 0.45 * sky_vis);
    var col = direct + ambient + indirect + local + spot + fill
        + emis * 1.8 + sun_col * spec + reflection + rim_col;

    // BrushstrokePreLitMesh approximation: overlay the prelit Fleck color after lighting.
    if (params.fleck2.x > 0.5 && fleck_valid > 0.05) {
        let prelit = fleck_col * (0.4 + 0.6 * sky_vis);
        col = mix(col, prelit, clamp(fleck_valid * params.fleck.x, 0.0, 1.0) * 0.7);
    }

    // Depth fog plus a warm/cool atmosphere tint.
    let depth = c.w;
    let fog = 1.0 - exp(-depth * 0.010);
    let fog_col = vec3<f32>(0.055, 0.105, 0.16);
    col = mix(col, fog_col, fog * 0.42);

    colour_out[idx] = vec4<f32>(col, 1.0);
}
