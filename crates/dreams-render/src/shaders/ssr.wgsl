@group(0) @binding(0) var scene_tex: texture_2d<f32>;
@group(0) @binding(1) var world_tex: texture_2d<f32>;
@group(0) @binding(2) var normal_tex: texture_2d<f32>;
@group(0) @binding(3) var aux_tex: texture_2d<f32>;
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

fn load_tex(tex: texture_2d<f32>, uv: vec2<f32>) -> vec4<f32> {
    let dims = textureDimensions(tex);
    let coord = vec2<i32>(clamp(uv * vec2<f32>(dims), vec2<f32>(0.0), vec2<f32>(dims) - vec2<f32>(1.0)));
    return textureLoad(tex, coord, 0);
}

fn project(p: vec3<f32>) -> vec2<f32> {
    let clip = camera.view_proj * vec4<f32>(p, 1.0);
    return (clip.xy / clip.w) * 0.5 + vec2<f32>(0.5, 0.5);
}

@fragment
fn fs(in: VOut) -> @location(0) vec4<f32> {
    let base = load_tex(scene_tex, in.uv).rgb;
    let world = load_tex(world_tex, in.uv);
    if (world.w < 0.5) {
        return vec4<f32>(base, 1.0);
    }
    let material = u32(round(load_tex(aux_tex, in.uv).a * 16.0));
    let n = normalize(load_tex(normal_tex, in.uv).xyz);
    let view = normalize(camera.eye.xyz - world.xyz);
    let fresnel = pow(1.0 - clamp(dot(n, view), 0.0, 1.0), 3.0);

    if (material == 9u) {
        let refract_uv = clamp(in.uv + n.xy * 0.045, vec2<f32>(0.0), vec2<f32>(1.0));
        let refracted = load_tex(scene_tex, refract_uv).rgb * vec3<f32>(0.72, 0.92, 1.0);
        let glass = mix(base, refracted, 0.72) + vec3<f32>(0.22) * fresnel;
        return vec4<f32>(glass, 1.0);
    }

    if (material == 5u) {
        let reflected = reflect(-view, n);
        var t = 0.08;
        for (var i = 0u; i < 36u; i = i + 1u) {
            let p = world.xyz + n * 0.02 + reflected * t;
            let uv = project(p);
            if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
                break;
            }
            let hit = load_tex(world_tex, uv);
            if (hit.w > 0.5 && distance(hit.xyz, p) < 0.20) {
                let reflected_colour = load_tex(scene_tex, uv).rgb;
                return vec4<f32>(mix(base, reflected_colour, 0.45 + 0.45 * fresnel), 1.0);
            }
            t += 0.12;
        }
        return vec4<f32>(base, 1.0);
    }
    return vec4<f32>(base, 1.0);
}
