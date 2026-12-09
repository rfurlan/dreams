@group(0) @binding(0) var albedo_tex: texture_2d<f32>;
@group(0) @binding(1) var normal_tex: texture_2d<f32>;
@group(0) @binding(2) var world_tex: texture_2d<f32>;
@group(0) @binding(3) var aux_tex: texture_2d<f32>;
@group(0) @binding(5) var<storage, read> lpv: array<vec4<f32>>;
@group(0) @binding(4) var gbuffer_sampler: sampler;
@group(1) @binding(0) var<uniform> camera: Camera;

struct VOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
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

fn hash21(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn sky_radiance(direction: vec3<f32>) -> vec3<f32> {
    let up = clamp(direction.y, 0.0, 1.0);
    let horizon = mix(
        vec3<f32>(0.010, 0.028, 0.060),
        vec3<f32>(0.040, 0.105, 0.165),
        smoothstep(0.0, 0.22, up),
    );
    let zenith = vec3<f32>(0.003, 0.009, 0.026);
    var colour = mix(horizon, zenith, pow(up, 0.62));
    let sun = normalize(camera.sun.xyz);
    let sun_amount = max(dot(direction, sun), 0.0);
    colour += vec3<f32>(0.50, 0.31, 0.12) * pow(sun_amount, 96.0) * 0.65;
    colour += vec3<f32>(0.035, 0.060, 0.110) * pow(sun_amount, 8.0) * 0.12;

    let cloud_plane = direction.xz / max(direction.y + 0.18, 0.08);
    let cloud = value_noise(cloud_plane * 2.4 + vec2<f32>(3.0, 1.0))
        * value_noise(cloud_plane * 5.1 - vec2<f32>(1.0, 2.0));
    let cloud_mask = smoothstep(0.22, 0.66, cloud)
        * smoothstep(0.02, 0.22, direction.y)
        * (1.0 - smoothstep(0.62, 0.96, direction.y));
    colour = mix(colour, vec3<f32>(0.045, 0.080, 0.140), cloud_mask * 0.55);
    return colour;
}

fn ray_direction(uv: vec2<f32>) -> vec3<f32> {
    let ndc = vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    let near4 = camera.inv_view_proj * vec4<f32>(ndc, 0.0, 1.0);
    let far4 = camera.inv_view_proj * vec4<f32>(ndc, 1.0, 1.0);
    return normalize(far4.xyz / far4.w - near4.xyz / near4.w);
}

const LPV_DIM: vec3<u32> = vec3<u32>(32u, 16u, 32u);

fn lpv_index(p: vec3<i32>) -> u32 {
    let x = clamp(p.x, 0, i32(LPV_DIM.x) - 1);
    let y = clamp(p.y, 0, i32(LPV_DIM.y) - 1);
    let z = clamp(p.z, 0, i32(LPV_DIM.z) - 1);
    return u32(x) + LPV_DIM.x * (u32(y) + LPV_DIM.y * u32(z));
}

fn lpv_sample(p: vec3<f32>) -> vec3<f32> {
    let cell = (camera.volume_max.xyz - camera.volume_min.xyz) / vec3<f32>(LPV_DIM);
    let q = (p - camera.volume_min.xyz) / cell - vec3<f32>(0.5);
    let i = vec3<i32>(floor(q));
    let f = fract(q);
    let c000 = lpv[lpv_index(i)].rgb;
    let c100 = lpv[lpv_index(i + vec3<i32>(1, 0, 0))].rgb;
    let c010 = lpv[lpv_index(i + vec3<i32>(0, 1, 0))].rgb;
    let c110 = lpv[lpv_index(i + vec3<i32>(1, 1, 0))].rgb;
    let c001 = lpv[lpv_index(i + vec3<i32>(0, 0, 1))].rgb;
    let c101 = lpv[lpv_index(i + vec3<i32>(1, 0, 1))].rgb;
    let c011 = lpv[lpv_index(i + vec3<i32>(0, 1, 1))].rgb;
    let c111 = lpv[lpv_index(i + vec3<i32>(1, 1, 1))].rgb;
    let x00 = mix(c000, c100, f.x);
    let x10 = mix(c010, c110, f.x);
    let x01 = mix(c001, c101, f.x);
    let x11 = mix(c011, c111, f.x);
    let y0 = mix(x00, x10, f.y);
    let y1 = mix(x01, x11, f.y);
    return mix(y0, y1, f.z);
}

@fragment
fn fs(in: VOut) -> @location(0) vec4<f32> {
    let world = textureSample(world_tex, gbuffer_sampler, in.uv);
    let direction = ray_direction(in.uv);
    if (world.w < 0.5) {
        return vec4<f32>(sky_radiance(direction), 1.0);
    }
    let albedo = textureSample(albedo_tex, gbuffer_sampler, in.uv);
    let normal_rough = textureSample(normal_tex, gbuffer_sampler, in.uv);
    let n = normalize(normal_rough.xyz);
    let view = normalize(camera.eye.xyz - world.xyz);
    let sun = normalize(camera.sun.xyz);
    let shadow = clamp(albedo.a, 0.0, 1.0);
    let diffuse = max(dot(n, sun), 0.0) * shadow;
    let sky_ambient = mix(
        vec3<f32>(0.018, 0.022, 0.030),
        vec3<f32>(0.115, 0.175, 0.280),
        clamp(n.y * 0.5 + 0.5, 0.0, 1.0),
    );
    let sun_radiance = vec3<f32>(1.35, 1.02, 0.66);
    let rim = pow(1.0 - abs(dot(n, view)), 2.4);
    var colour = albedo.rgb * (sky_ambient * 0.48 + sun_radiance * diffuse * 1.55);
    colour += sky_ambient * rim * 0.22;
    let emissive = textureSample(aux_tex, gbuffer_sampler, in.uv).rgb;
    colour += emissive * 1.8;
    let indirect = (albedo.rgb * 0.9 + vec3<f32>(0.012)) * lpv_sample(world.xyz);
    colour += indirect * 1.25;
    let fog = 1.0 - exp(-length(world.xyz - camera.eye.xyz) * 0.012);
    colour = mix(colour, sky_radiance(-direction) * 0.7, fog * 0.25);
    return vec4<f32>(colour, 1.0);
}
