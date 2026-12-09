@group(0) @binding(0) var<uniform> camera: Camera;

struct VIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
};

struct VOut {
    @builtin(position) position: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(2) world: vec3<f32>,
};

@vertex
fn vs(in: VIn) -> VOut {
    var out: VOut;
    out.position = camera.view_proj * vec4<f32>(in.position, 1.0);
    out.normal = in.normal;
    out.color = in.color;
    out.world = in.position;
    return out;
}

struct FOut {
    @location(0) albedo: vec4<f32>,
    @location(1) normal_rough: vec4<f32>,
    @location(2) world: vec4<f32>,
    @location(3) aux: vec4<f32>,
};

@fragment
fn fs(in: VOut) -> FOut {
    var out: FOut;
    let n = normalize(in.normal);
    out.albedo = vec4<f32>(in.color, 1.0);
    out.normal_rough = vec4<f32>(n, 0.65);
    out.world = vec4<f32>(in.world, 1.0);
    out.aux = vec4<f32>(1.0, 0.0, 0.0, 1.0);
    return out;
}
