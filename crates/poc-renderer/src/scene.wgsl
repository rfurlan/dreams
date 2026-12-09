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

fn sd_round_box(p: vec3<f32>, b: vec3<f32>, r: f32) -> f32 {
    let q = abs(p) - b;
    return length(max(q, vec3<f32>(0.0))) + min(max(q.x, max(q.y, q.z)), 0.0) - r;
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

fn body_d(p: vec3<f32>) -> f32 {
    let sphere = sd_sphere(p - vec3<f32>(-1.35, -0.18, 0.15), 0.78);
    let torus = sd_torus(p - vec3<f32>(1.05, -0.72, -0.1), vec2<f32>(0.72, 0.2));
    let box = sd_round_box(p - vec3<f32>(0.0, -0.62, -1.1), vec3<f32>(0.55, 0.3, 0.42), 0.12);
    return smin(smin(sphere, torus, 0.28), box, 0.18);
}

fn ribbon_d(p: vec3<f32>) -> f32 {
    var d = sd_capsule(p, vec3<f32>(-2.5, -0.85, -1.5), vec3<f32>(-1.2, -0.15, -2.1), 0.085);
    d = min(d, sd_capsule(p, vec3<f32>(-2.5, -0.85, -1.5), vec3<f32>(-2.1, 0.2, -0.4), 0.07));
    d = min(d, sd_capsule(p, vec3<f32>(2.5, -0.88, 1.0), vec3<f32>(1.15, 0.35, 1.85), 0.075));
    d = min(d, sd_capsule(p, vec3<f32>(2.5, -0.88, 1.0), vec3<f32>(2.25, 0.15, -0.35), 0.06));
    d = min(d, sd_capsule(p, vec3<f32>(-1.7, -0.97, 1.9), vec3<f32>(1.5, -0.97, 1.9), 0.055));
    d = min(d, sd_capsule(p, vec3<f32>(-3.0, -0.9, -0.2), vec3<f32>(-2.35, 0.05, -1.25), 0.06));
    d = min(d, sd_capsule(p, vec3<f32>(3.0, -0.9, 0.2), vec3<f32>(2.3, 0.15, 1.25), 0.06));
    d = min(d, sd_capsule(p, vec3<f32>(0.0, -0.95, -2.5), vec3<f32>(1.3, -0.25, -2.1), 0.05));
    return d;
}

fn splat_d(p: vec3<f32>) -> f32 {
    var d = sd_sphere(p - vec3<f32>(-2.35, -0.82, 1.75), 0.2);
    d = min(d, sd_sphere(p - vec3<f32>(2.15, -0.84, -1.45), 0.16));
    d = min(d, sd_sphere(p - vec3<f32>(0.35, -0.88, -2.25), 0.13));
    d = min(d, sd_sphere(p - vec3<f32>(-0.25, -0.86, 2.35), 0.15));
    d = min(d, sd_sphere(p - vec3<f32>(2.45, -0.8, 2.15), 0.11));
    return d;
}

fn floater_d(p: vec3<f32>) -> f32 {
    var d = sd_sphere(p - vec3<f32>(-2.1, 0.75, -1.1), 0.18);
    d = min(d, sd_sphere(p - vec3<f32>(2.2, 0.55, 0.8), 0.15));
    d = min(d, sd_sphere(p - vec3<f32>(-0.2, 1.1, 1.2), 0.13));
    d = min(d, sd_sphere(p - vec3<f32>(1.3, 0.9, -1.8), 0.1));
    return d;
}

fn glass_d(p: vec3<f32>) -> f32 {
    return sd_sphere(p - vec3<f32>(2.35, 0.55, 0.4), 0.38);
}

fn scene(p: vec3<f32>) -> f32 {
    return min(ground_d(p), min(body_d(p), min(ribbon_d(p), min(splat_d(p), min(floater_d(p), glass_d(p))))));
}

fn material(p: vec3<f32>) -> Mat {
    let dg = ground_d(p);
    let db = body_d(p);
    let dr = ribbon_d(p);
    let ds = splat_d(p);
    let df = floater_d(p);
    let dgl = glass_d(p);

    if (dgl <= dg && dgl <= db && dgl <= dr && dgl <= ds && dgl <= df) {
        return Mat(vec3<f32>(0.45, 0.78, 0.9), 0.05, vec3<f32>(0.0), 7.0);
    }

    if (df <= dg && df <= db && df <= dr && df <= ds) {
        var col = vec3<f32>(1.0, 0.55, 0.15);
        if (p.x > 0.0) {
            col = vec3<f32>(0.2, 0.7, 0.95);
        }
        if (p.z > 0.35) {
            col = vec3<f32>(0.95, 0.25, 0.55);
        }
        return Mat(col, 0.2, col * 1.4, 6.0);
    }

    if (ds <= dg && ds <= db && ds <= dr) {
        return Mat(vec3<f32>(0.98, 0.55, 0.16), 0.22, vec3<f32>(1.2, 0.45, 0.06), 5.0);
    }

    if (dr <= dg && dr <= db) {
        let warm = p.x < 0.0;
        let base = select(vec3<f32>(0.12, 0.7, 0.78), vec3<f32>(0.95, 0.6, 0.18), warm);
        let glow = select(vec3<f32>(0.02, 0.25, 0.3), vec3<f32>(0.55, 0.22, 0.03), warm);
        return Mat(base, 0.3, glow, 4.0);
    }

    if (db <= dg) {
        let sphere = sd_sphere(p - vec3<f32>(-1.35, -0.18, 0.15), 0.78);
        let torus = sd_torus(p - vec3<f32>(1.05, -0.72, -0.1), vec2<f32>(0.72, 0.2));
        let box = sd_round_box(p - vec3<f32>(0.0, -0.62, -1.1), vec3<f32>(0.55, 0.3, 0.42), 0.12);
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
        scene(p + e.xyy) - scene(p - e.xyy),
        scene(p + e.yxy) - scene(p - e.yxy),
        scene(p + e.yyx) - scene(p - e.yyx),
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
