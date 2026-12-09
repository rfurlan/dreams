struct VIn {
    @location(0) pos: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(2) size: f32,
};

struct VOut {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec3<f32>,
    @location(1) shade: f32,
};

const corners = array<vec3<f32>, 8>(
    vec3<f32>(-0.5, -0.5, -0.5), vec3<f32>(0.5, -0.5, -0.5),
    vec3<f32>(-0.5, 0.5, -0.5), vec3<f32>(0.5, 0.5, -0.5),
    vec3<f32>(-0.5, -0.5, 0.5), vec3<f32>(0.5, -0.5, 0.5),
    vec3<f32>(-0.5, 0.5, 0.5), vec3<f32>(0.5, 0.5, 0.5),
);
const indices = array<u32, 36>(
    0u, 2u, 1u, 1u, 2u, 3u,
    4u, 5u, 6u, 5u, 7u, 6u,
    0u, 1u, 4u, 1u, 5u, 4u,
    2u, 6u, 3u, 3u, 6u, 7u,
    0u, 4u, 2u, 4u, 6u, 2u,
    1u, 3u, 5u, 3u, 7u, 5u,
);

@vertex
fn vs(in: VIn, @builtin(vertex_index) vi: u32) -> VOut {
    var out: VOut;
    let c = corners[indices[vi]];
    let fwd = normalize(params.look.xyz - params.cam.xyz);
    let right = normalize(cross(fwd, vec3<f32>(0.0, 1.0, 0.0)));
    let up = cross(right, fwd);
    let world = in.pos + c * in.size;
    let rel = world - params.cam.xyz;
    let z = max(dot(rel, fwd), 0.02);
    let ndc = vec2<f32>(dot(rel, right) / (z * aspect_ratio() * FOV),
                        dot(rel, up) / (z * FOV));
    let jitter = params.misc.xy * params.size.zw * 2.0;
    let depth = clamp(z / 50.0, 0.0, 1.0);
    out.position = vec4<f32>((ndc + jitter) * z, depth * z, z);
    out.color = in.color;
    out.shade = 0.5 + 0.5 * f32(vi / 6u) / 5.0;
    return out;
}

struct VoxelFragOut {
    @location(0) colour: vec4<f32>,
    @location(1) aux: vec4<f32>,
    @location(2) coverage: vec4<f32>,
};

@fragment
fn fs(in: VOut) -> VoxelFragOut {
    var out: VoxelFragOut;
    out.colour = vec4<f32>(in.color * in.shade, 1.0);
    out.aux = vec4<f32>(0.0);
    out.coverage = vec4<f32>(1.0, 0.0, 0.0, 0.0);
    return out;
}
