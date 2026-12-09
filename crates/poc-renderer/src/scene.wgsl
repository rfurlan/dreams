const BOUNDS_MIN: vec3<f32> = vec3<f32>(-5.0, -2.0, -5.0);
const BOUNDS_MAX: vec3<f32> = vec3<f32>(5.0, 2.0, 5.0);
const GRID_U: vec3<u32> = vec3<u32>(16u, 8u, 16u);
const GRID_I: vec3<i32> = vec3<i32>(16, 8, 16);
const BRICK_SIZE: vec3<f32> = vec3<f32>(0.625, 0.5, 0.625);
const LPV_DIM: vec3<u32> = vec3<u32>(32u, 16u, 32u);
const LPV_CELL: vec3<f32> = vec3<f32>(0.3125, 0.25, 0.3125);

struct Mat {
    albedo: vec3<f32>,
    rough: f32,
    emis: vec3<f32>,
    id: f32,
};

fn sd_sphere(p: vec3<f32>, r: f32) -> f32 {
    return length(p) - r;
}

fn sd_torus(p: vec3<f32>, t: vec2<f32>) -> f32 {
    let q = vec2<f32>(length(p.xz) - t.x, p.y);
    return length(q) - t.y;
}

fn sd_ring_xy(p: vec3<f32>, t: vec2<f32>) -> f32 {
    let q = vec2<f32>(length(p.xy) - t.x, p.z);
    return length(q) - t.y;
}

fn sd_round_box(p: vec3<f32>, b: vec3<f32>, r: f32) -> f32 {
    let q = abs(p) - b;
    return length(max(q, vec3<f32>(0.0))) + min(max(q.x, max(q.y, q.z)), 0.0) - r;
}

fn sd_cylinder_y(p: vec3<f32>, h: f32, r: f32) -> f32 {
    let d = abs(vec2<f32>(length(p.xz), p.y)) - vec2<f32>(r, h);
    return min(max(d.x, d.y), 0.0) + length(max(d, vec2<f32>(0.0)));
}

fn sd_capsule(p: vec3<f32>, a: vec3<f32>, b: vec3<f32>, r: f32) -> f32 {
    let pa = p - a;
    let ba = b - a;
    let h = clamp(dot(pa, ba) / dot(ba, ba), 0.0, 1.0);
    return length(pa - ba * h) - r;
}

fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = clamp(0.5 + 0.5 * (b - a) / k, 0.0, 1.0);
    return mix(b, a, h) - k * h * (1.0 - h);
}

fn ground_d(p: vec3<f32>) -> f32 {
    return p.y + 1.0;
}

fn pedestal_d(p: vec3<f32>) -> f32 {
    return sd_cylinder_y(p - vec3<f32>(0.0, -0.82, 0.0), 0.18, 1.75);
}

fn body_d(p: vec3<f32>) -> f32 {
    let sphere = sd_sphere(p - vec3<f32>(-1.05, -0.15, 0.0), 0.75);
    let torus = sd_torus(p - vec3<f32>(0.95, -0.42, 0.0), vec2<f32>(0.6, 0.18));
    let box = sd_round_box(p - vec3<f32>(-0.15, -0.32, 0.95), vec3<f32>(0.5, 0.3, 0.42), 0.1);
    return smin(smin(sphere, torus, 0.2), box, 0.12);
}

fn ribbon_d(p: vec3<f32>) -> f32 {
    var d = sd_capsule(p, vec3<f32>(-2.7, -0.85, -1.4), vec3<f32>(-1.35, -0.05, -2.2), 0.09);
    d = min(d, sd_capsule(p, vec3<f32>(-2.7, -0.85, -1.4), vec3<f32>(-2.25, 0.25, -0.3), 0.065));
    d = min(d, sd_capsule(p, vec3<f32>(2.8, -0.86, 1.1), vec3<f32>(1.4, 0.3, 2.0), 0.075));
    d = min(d, sd_capsule(p, vec3<f32>(2.8, -0.86, 1.1), vec3<f32>(2.5, 0.1, -0.55), 0.06));
    d = min(d, sd_capsule(p, vec3<f32>(-1.9, -0.96, 1.9), vec3<f32>(1.6, -0.96, 1.9), 0.05));
    d = min(d, sd_capsule(p, vec3<f32>(-3.2, -0.9, -0.1), vec3<f32>(-2.45, 0.05, -1.35), 0.055));
    d = min(d, sd_capsule(p, vec3<f32>(3.2, -0.9, 0.3), vec3<f32>(2.45, 0.15, 1.35), 0.055));
    d = min(d, sd_capsule(p, vec3<f32>(0.1, -0.95, -2.6), vec3<f32>(1.45, -0.2, -2.15), 0.045));
    return d;
}

fn splat_d(p: vec3<f32>) -> f32 {
    var d = sd_sphere(p - vec3<f32>(-2.55, -0.82, 2.0), 0.2);
    d = min(d, sd_sphere(p - vec3<f32>(2.4, -0.84, -1.55), 0.16));
    d = min(d, sd_sphere(p - vec3<f32>(0.45, -0.88, -2.4), 0.13));
    d = min(d, sd_sphere(p - vec3<f32>(-0.3, -0.86, 2.5), 0.15));
    d = min(d, sd_sphere(p - vec3<f32>(2.7, -0.8, 2.3), 0.11));
    d = min(d, sd_sphere(p - vec3<f32>(-3.0, -0.86, 0.8), 0.1));
    return d;
}

fn moving_orb_pos(t: f32) -> vec3<f32> {
    return vec3<f32>(
        1.7 * cos(t * 1.4),
        0.9 + 0.2 * sin(t * 2.0),
        -1.2 + 0.7 * sin(t * 1.1),
    );
}

fn moving_orb_d(p: vec3<f32>) -> f32 {
    return sd_sphere(p - moving_orb_pos(params.cam.w), 0.16);
}

fn floater_d(p: vec3<f32>) -> f32 {
    var d = sd_sphere(p - vec3<f32>(-2.2, 0.75, -1.1), 0.18);
    d = min(d, sd_sphere(p - vec3<f32>(2.25, 0.65, 0.8), 0.15));
    d = min(d, sd_sphere(p - vec3<f32>(-0.2, 1.2, 1.2), 0.13));
    d = min(d, sd_sphere(p - vec3<f32>(1.35, 0.95, -1.8), 0.1));
    d = min(d, sd_sphere(p - vec3<f32>(-1.6, 1.0, -2.2), 0.09));
    d = min(d, moving_orb_d(p));
    return d;
}

fn mirror_d(p: vec3<f32>) -> f32 {
    return sd_sphere(p - vec3<f32>(-2.95, -0.55, 0.15), 0.42);
}

fn glass_d(p: vec3<f32>) -> f32 {
    return sd_sphere(p - vec3<f32>(2.3, -0.5, -1.7), 0.45);
}

fn gate_d(p: vec3<f32>) -> f32 {
    return sd_ring_xy(p - vec3<f32>(0.0, 0.05, -3.15), vec2<f32>(1.9, 0.12));
}

fn column_d(p: vec3<f32>) -> f32 {
    var d = sd_round_box(p - vec3<f32>(-4.0, 0.15, -4.0), vec3<f32>(0.24, 1.15, 0.24), 0.07);
    d = min(d, sd_round_box(p - vec3<f32>(4.0, 0.15, -4.0), vec3<f32>(0.24, 1.15, 0.24), 0.07));
    return d;
}

fn scene_opaque(p: vec3<f32>) -> f32 {
    var d = min(ground_d(p), pedestal_d(p));
    d = min(d, body_d(p));
    d = min(d, ribbon_d(p));
    d = min(d, splat_d(p));
    d = min(d, floater_d(p));
    d = min(d, mirror_d(p));
    d = min(d, gate_d(p));
    d = min(d, column_d(p));
    return d;
}

fn scene(p: vec3<f32>) -> f32 {
    return min(scene_opaque(p), glass_d(p));
}

fn material(p: vec3<f32>) -> Mat {
    let dg = ground_d(p);
    let dp = pedestal_d(p);
    let db = body_d(p);
    let dr = ribbon_d(p);
    let ds = splat_d(p);
    let df = floater_d(p);
    let dmo = moving_orb_d(p);
    let dm = mirror_d(p);
    let dgate = gate_d(p);
    let dc = column_d(p);
    let nearest = min(min(dg, dp), min(db, min(dr, min(ds, min(df, min(dmo, min(dm, min(dgate, dc))))))));

    if (dmo <= nearest) {
        let col = vec3<f32>(1.0, 0.28, 0.55);
        return Mat(col, 0.16, col * 2.2, 13.0);
    }
    if (dm <= nearest) {
        return Mat(vec3<f32>(0.055, 0.065, 0.075), 0.035, vec3<f32>(0.0), 10.0);
    }
    if (dgate <= nearest) {
        return Mat(vec3<f32>(0.72, 0.2, 0.92), 0.22, vec3<f32>(0.65, 0.1, 1.4), 11.0);
    }
    if (dc <= nearest) {
        return Mat(vec3<f32>(0.1, 0.12, 0.14), 0.82, vec3<f32>(0.0), 12.0);
    }
    if (dr <= nearest) {
        let warm = p.x < 0.0;
        let base = select(vec3<f32>(0.12, 0.7, 0.78), vec3<f32>(0.95, 0.6, 0.18), warm);
        let glow = select(vec3<f32>(0.02, 0.25, 0.3), vec3<f32>(0.55, 0.22, 0.03), warm);
        return Mat(base, 0.3, glow, 4.0);
    }
    if (df <= nearest) {
        var col = vec3<f32>(1.0, 0.55, 0.15);
        if (p.x > 0.0) { col = vec3<f32>(0.2, 0.7, 0.95); }
        if (p.z > 0.35) { col = vec3<f32>(0.95, 0.25, 0.55); }
        return Mat(col, 0.2, col * 1.4, 6.0);
    }
    if (ds <= nearest) {
        return Mat(vec3<f32>(0.98, 0.55, 0.16), 0.22, vec3<f32>(1.2, 0.45, 0.06), 5.0);
    }
    if (dp <= nearest) {
        return Mat(vec3<f32>(0.15, 0.18, 0.2), 0.7, vec3<f32>(0.0), 8.0);
    }
    if (db <= nearest) {
        let sphere = sd_sphere(p - vec3<f32>(-1.05, -0.15, 0.0), 0.75);
        let torus = sd_torus(p - vec3<f32>(0.95, -0.42, 0.0), vec2<f32>(0.6, 0.18));
        let box = sd_round_box(p - vec3<f32>(-0.15, -0.32, 0.95), vec3<f32>(0.5, 0.3, 0.42), 0.1);
        if (sphere <= torus && sphere <= box) {
            return Mat(vec3<f32>(0.92, 0.3, 0.16), 0.38, vec3<f32>(0.025, 0.005, 0.002), 1.0);
        }
        if (torus <= box) {
            return Mat(vec3<f32>(0.1, 0.62, 0.74), 0.25, vec3<f32>(0.02, 0.16, 0.2), 2.0);
        }
        return Mat(vec3<f32>(0.55, 0.2, 0.62), 0.45, vec3<f32>(0.08, 0.01, 0.1), 3.0);
    }

    return Mat(vec3<f32>(0.045, 0.08, 0.075), 0.92, vec3<f32>(0.005, 0.008, 0.009), 0.0);
}

fn scene_normal(p: vec3<f32>) -> vec3<f32> {
    let e = vec2<f32>(0.0014, 0.0);
    return normalize(vec3<f32>(
        scene_opaque(p + e.xyy) - scene_opaque(p - e.xyy),
        scene_opaque(p + e.yxy) - scene_opaque(p - e.yxy),
        scene_opaque(p + e.yyx) - scene_opaque(p - e.yyx),
    ));
}

fn glass_normal(p: vec3<f32>) -> vec3<f32> {
    let e = vec2<f32>(0.0012, 0.0);
    return normalize(vec3<f32>(
        glass_d(p + e.xyy) - glass_d(p - e.xyy),
        glass_d(p + e.yxy) - glass_d(p - e.yxy),
        glass_d(p + e.yyx) - glass_d(p - e.yyx),
    ));
}

fn noise2(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash12(i);
    let b = hash12(i + vec2<f32>(1.0, 0.0));
    let c = hash12(i + vec2<f32>(0.0, 1.0));
    let d = hash12(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn fbm2(p: vec2<f32>) -> f32 {
    var v = 0.0;
    var a = 0.5;
    var q = p;
    for (var i = 0; i < 4; i = i + 1) {
        v += a * noise2(q);
        q = q * 2.03 + vec2<f32>(17.0, 9.0);
        a *= 0.5;
    }
    return v;
}

fn sky_color(rd: vec3<f32>, sun_dir: vec3<f32>) -> vec3<f32> {
    let h = clamp(rd.y * 0.5 + 0.5, 0.0, 1.0);
    var c = mix(vec3<f32>(0.008, 0.018, 0.045), vec3<f32>(0.10, 0.18, 0.32), h);
    let sun = max(dot(rd, sun_dir), 0.0);
    c += vec3<f32>(1.0, 0.68, 0.36) * pow(sun, 220.0) * 7.0;
    c += vec3<f32>(1.0, 0.42, 0.18) * pow(sun, 8.0) * 0.08;
    c += vec3<f32>(0.32, 0.18, 0.09) * pow(1.0 - abs(rd.y), 8.0) * 0.08;
    let cloud_uv = rd.xz / max(rd.y + 0.22, 0.08) * 0.9;
    let cloud = smoothstep(0.52, 0.78, fbm2(cloud_uv + vec2<f32>(3.0, 1.0)));
    let cloud_fade = smoothstep(-0.02, 0.22, rd.y) * (1.0 - smoothstep(0.7, 1.0, rd.y));
    c = mix(c, vec3<f32>(0.62, 0.56, 0.52), cloud * cloud_fade * 0.35);
    return c;
}

fn hash12(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn hash13(p: vec3<f32>) -> f32 {
    var p3 = fract(p * 0.1031);
    p3 += dot(p3, p3.zyx + 31.32);
    return fract((p3.x + p3.y) * p3.z);
}
