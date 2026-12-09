struct Params {
    size: vec2<f32>,
    frame: f32,
    pad: f32,
};

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read_write> pixels: array<vec4<f32>>;

fn sd_sphere(p: vec3<f32>, r: f32) -> f32 {
    return length(p) - r;
}

fn sd_torus(p: vec3<f32>, t: vec2<f32>) -> f32 {
    let q = vec2<f32>(length(p.xz) - t.x, p.y);
    return length(q) - t.y;
}

fn sd_box(p: vec3<f32>, b: vec3<f32>) -> f32 {
    let q = abs(p) - b;
    return length(max(q, vec3<f32>(0.0))) + min(max(q.x, max(q.y, q.z)), 0.0);
}

fn scene(p: vec3<f32>) -> f32 {
    // A small CSG composition: ground, sphere, torus, and a sunken box.
    let ground = p.y + 1.0;
    let sphere = sd_sphere(p - vec3<f32>(0.0, -0.15, 0.0), 0.62);
    let torus = sd_torus(p - vec3<f32>(0.0, 0.15, 0.0), vec2<f32>(1.05, 0.12));
    let box = sd_box(p - vec3<f32>(-1.35, -0.75, 0.35), vec3<f32>(0.45, 0.25, 0.45)) - 0.05;
    return min(min(ground, sphere), min(torus, box));
}

fn normal(p: vec3<f32>) -> vec3<f32> {
    let e = vec2<f32>(0.001, 0.0);
    return normalize(vec3<f32>(
        scene(p + e.xyy) - scene(p - e.xyy),
        scene(p + e.yxy) - scene(p - e.yxy),
        scene(p + e.yyx) - scene(p - e.yyx),
    ));
}

fn soft_shadow(ro: vec3<f32>, rd: vec3<f32>) -> f32 {
    var res = 1.0;
    var t = 0.04;
    for (var i = 0; i < 48; i++) {
        let h = scene(ro + rd * t);
        res = min(res, 8.0 * h / t);
        t += clamp(h, 0.01, 0.25);
        if (res < 0.01 || t > 12.0) { break; }
    }
    return clamp(res, 0.0, 1.0);
}

fn sky(rd: vec3<f32>) -> vec3<f32> {
    let t = clamp(rd.y * 0.5 + 0.55, 0.0, 1.0);
    return mix(vec3<f32>(0.035, 0.045, 0.075), vec3<f32>(0.22, 0.31, 0.45), t);
}

fn aces(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = vec2<u32>(u32(params.size.x), u32(params.size.y));
    if (gid.x >= dims.x || gid.y >= dims.y) { return; }

    var uv = (vec2<f32>(gid.xy) + 0.5) / params.size * 2.0 - 1.0;
    uv.y = -uv.y; // image rows run top-to-bottom; camera space is y-up
    let aspect = params.size.x / params.size.y;
    let ro = vec3<f32>(0.0, 0.6, -4.6);
    let aim = vec3<f32>(0.0, -0.05, 0.0);
    let fwd = normalize(aim - ro);
    let right = normalize(cross(fwd, vec3<f32>(0.0, 1.0, 0.0)));
    let up = cross(right, fwd);
    let rd = normalize(fwd + right * uv.x * aspect * 0.85 + up * uv.y * 0.85);

    var t = 0.0;
    var hit = false;
    for (var i = 0; i < 160; i++) {
        let p = ro + rd * t;
        let d = scene(p);
        if (d < 0.0008) { hit = true; break; }
        t += d;
        if (t > 40.0) { break; }
    }

    var color = sky(rd);
    if (hit) {
        let p = ro + rd * t;
        let n = normal(p);
        let key_dir = normalize(vec3<f32>(-0.6, 0.8, -0.35));
        let key = max(dot(n, key_dir), 0.0);
        let shadow = soft_shadow(p + n * 0.003, key_dir);
        let rim_dir = normalize(vec3<f32>(0.7, 0.35, 0.6));
        let rim = pow(1.0 - max(dot(n, -rd), 0.0), 3.0) * max(dot(n, rim_dir), 0.0);

        // Material read from position so the composition is easy to read.
        var albedo = vec3<f32>(0.72, 0.28, 0.16);
        if (p.y > -0.98) {
            albedo = vec3<f32>(0.20, 0.42, 0.75);
            if (length(p.xz) < 1.25 && abs(p.y - 0.15) < 0.18) {
                albedo = vec3<f32>(0.95, 0.62, 0.18);
            }
        }
        let ambient = mix(vec3<f32>(0.06, 0.07, 0.1), vec3<f32>(0.16, 0.19, 0.26), n.y * 0.5 + 0.5);
        let direct = vec3<f32>(1.0, 0.86, 0.68) * (8.0 * key * shadow);
        color = albedo * (ambient + direct) + vec3<f32>(1.0, 0.55, 0.22) * rim * 1.8;
        color = mix(color, color * vec3<f32>(0.85, 0.9, 1.0), smoothstep(1.0, 6.0, t) * 0.55);
    }

    color = aces(color);
    color = pow(color, vec3<f32>(1.0 / 2.2));
    let idx = gid.y * dims.x + gid.x;
    pixels[idx] = vec4<f32>(color, 1.0);
}
