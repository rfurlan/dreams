@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var volume_tex: texture_3d<f32>;

struct VOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

struct FOut {
    @location(0) albedo: vec4<f32>,
    @location(1) normal_rough: vec4<f32>,
    @location(2) world: vec4<f32>,
    @location(3) aux: vec4<f32>,
    @builtin(frag_depth) depth: f32,
};

@vertex
fn vs(@builtin(vertex_index) vertex_index: u32) -> VOut {
    let positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let p = positions[vertex_index];
    var out: VOut;
    out.position = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>((p.x + 1.0) * 0.5, (1.0 - p.y) * 0.5);
    return out;
}

fn load_volume(coord: vec3<i32>) -> vec4<f32> {
    let dims = vec3<i32>(textureDimensions(volume_tex));
    return textureLoad(volume_tex, clamp(coord, vec3<i32>(0), dims - vec3<i32>(1)), 0);
}

fn sample_volume(p: vec3<f32>) -> vec4<f32> {
    let dims = textureDimensions(volume_tex);
    let size = camera.volume_max.xyz - camera.volume_min.xyz;
    let q = (p - camera.volume_min.xyz) / max(size, vec3<f32>(1.0e-5))
        * vec3<f32>(dims) - vec3<f32>(0.5);
    let base = vec3<i32>(floor(q));
    let f = q - floor(q);
    let c000 = load_volume(base);
    let c100 = load_volume(base + vec3<i32>(1, 0, 0));
    let c010 = load_volume(base + vec3<i32>(0, 1, 0));
    let c110 = load_volume(base + vec3<i32>(1, 1, 0));
    let c001 = load_volume(base + vec3<i32>(0, 0, 1));
    let c101 = load_volume(base + vec3<i32>(1, 0, 1));
    let c011 = load_volume(base + vec3<i32>(0, 1, 1));
    let c111 = load_volume(base + vec3<i32>(1, 1, 1));
    let c00 = mix(c000, c100, f.x);
    let c10 = mix(c010, c110, f.x);
    let c01 = mix(c001, c101, f.x);
    let c11 = mix(c011, c111, f.x);
    let c0 = mix(c00, c10, f.y);
    let c1 = mix(c01, c11, f.y);
    return mix(c0, c1, f.z);
}

fn ray_box(origin: vec3<f32>, direction: vec3<f32>) -> vec2<f32> {
    let inv = 1.0 / direction;
    let t0 = (camera.volume_min.xyz - origin) * inv;
    let t1 = (camera.volume_max.xyz - origin) * inv;
    let tmin = min(t0, t1);
    let tmax = max(t0, t1);
    let enter = max(max(tmin.x, tmin.y), tmin.z);
    let exit = min(min(tmax.x, tmax.y), tmax.z);
    return vec2<f32>(enter, exit);
}

fn shadow_factor(p: vec3<f32>) -> f32 {
    let light = normalize(camera.sun.xyz);
    var t = 0.06;
    for (var i = 0u; i < 72u; i = i + 1u) {
        let sample = sample_volume(p + light * t);
        if (sample.x < 0.006) {
            return 0.0;
        }
        t += clamp(sample.x, 0.025, 0.35);
        if (t > 22.0) {
            break;
        }
    }
    return 1.0;
}

fn emission_colour(material: u32) -> vec3<f32> {
    if (material == 6u) {
        return vec3<f32>(1.0, 0.08, 0.65);
    }
    if (material == 7u) {
        return vec3<f32>(0.008, 0.09, 0.24);
    }
    if (material == 8u) {
        return vec3<f32>(0.0, 0.9, 1.0);
    }
    return vec3<f32>(0.0);
}

fn material_colour(material: u32) -> vec3<f32> {
    if (material == 7u) {
        return vec3<f32>(0.01, 0.025, 0.07);
    }
    if (material == 8u) {
        return vec3<f32>(0.0, 0.35, 0.42);
    }
    if (material == 9u) {
        return vec3<f32>(0.30, 0.62, 0.80);
    }
    let palette = array<vec3<f32>, 6>(
        vec3<f32>(0.18, 0.20, 0.22),
        vec3<f32>(0.78, 0.31, 0.20),
        vec3<f32>(0.22, 0.48, 0.72),
        vec3<f32>(0.64, 0.63, 0.28),
        vec3<f32>(0.42, 0.30, 0.62),
        vec3<f32>(0.82, 0.72, 0.52),
    );
    return palette[material % 6u];
}

@fragment
fn fs(in: VOut) -> FOut {
    var out: FOut;
    let ndc = vec2<f32>(in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0);
    let near4 = camera.inv_view_proj * vec4<f32>(ndc, 0.0, 1.0);
    let far4 = camera.inv_view_proj * vec4<f32>(ndc, 1.0, 1.0);
    let near = near4.xyz / near4.w;
    let far = far4.xyz / far4.w;
    let origin = camera.eye.xyz;
    let direction = normalize(far - near);
    let hit_range = ray_box(origin, direction);
    if (hit_range.y < max(hit_range.x, 0.0)) {
        out.albedo = vec4<f32>(0.0);
        out.normal_rough = vec4<f32>(0.0, 1.0, 0.0, 1.0);
        out.world = vec4<f32>(0.0);
        out.aux = vec4<f32>(0.0);
        out.depth = 1.0;
        return out;
    }
    var t = max(hit_range.x, 0.01);
    let tmax = min(hit_range.y, 60.0);
    var hit = false;
    var hit_point = vec3<f32>(0.0);
    var hit_sample = vec4<f32>(0.0);
    for (var i = 0u; i < 256u; i = i + 1u) {
        if (t > tmax) {
            break;
        }
        let p = origin + direction * t;
        let s = sample_volume(p);
        if (s.x < 0.008) {
            hit = true;
            hit_point = p;
            hit_sample = s;
            break;
        }
        t += max(s.x * 0.7, 0.025);
    }
    if (!hit) {
        out.albedo = vec4<f32>(0.0);
        out.normal_rough = vec4<f32>(0.0, 1.0, 0.0, 1.0);
        out.world = vec4<f32>(0.0);
        out.aux = vec4<f32>(0.0);
        out.depth = 1.0;
        return out;
    }
    let e = 0.035;
    let nx = sample_volume(hit_point + vec3<f32>(e, 0.0, 0.0)).x
        - sample_volume(hit_point - vec3<f32>(e, 0.0, 0.0)).x;
    let ny = sample_volume(hit_point + vec3<f32>(0.0, e, 0.0)).x
        - sample_volume(hit_point - vec3<f32>(0.0, e, 0.0)).x;
    let nz = sample_volume(hit_point + vec3<f32>(0.0, 0.0, e)).x
        - sample_volume(hit_point - vec3<f32>(0.0, 0.0, e)).x;
    let normal = normalize(vec3<f32>(nx, ny, nz));
    let material = u32(clamp(hit_sample.y, 0.0, 8.0));
    let shadow = shadow_factor(hit_point + normal * 0.035);
    out.albedo = vec4<f32>(material_colour(material), shadow);
    out.normal_rough = vec4<f32>(normal, 0.65);
    out.world = vec4<f32>(hit_point, 1.0);
    out.aux = vec4<f32>(emission_colour(material), f32(material) / 16.0);
    let clip = camera.view_proj * vec4<f32>(hit_point, 1.0);
    out.depth = clamp(clip.z / clip.w, 0.0, 1.0);
    return out;
}
