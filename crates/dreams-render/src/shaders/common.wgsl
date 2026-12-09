struct Camera {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    prev_view_proj: mat4x4<f32>,
    eye: vec4<f32>,
    sun: vec4<f32>,
    params: vec4<f32>, // exposure, bloom, fleck_mix, debug
    misc: vec4<f32>,   // atlas_layers, reserved, frame, reserved
    focus: vec4<f32>,  // focus distance, aperture, motion blur, reserved
    volume_min: vec4<f32>,
    volume_max: vec4<f32>,
};

fn aces_tonemap(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3(0.0), vec3(1.0));
}
