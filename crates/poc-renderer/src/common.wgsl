struct Params {
    size: vec4<f32>,       // width, height, 1/width, 1/height
    cam: vec4<f32>,        // camera position.xyz, time
    look: vec4<f32>,     // look target.xyz, frame
    prev_cam: vec4<f32>,
    prev_target: vec4<f32>,
    sun: vec4<f32>,        // direction to sun.xyz, intensity
    misc: vec4<f32>,       // jitter.x, jitter.y (pixels), exposure, bloom
    prev_misc: vec4<f32>,  // previous jitter.x/y, frame, unused
    grid: vec4<f32>,       // spare
    fx: vec4<f32>,         // transition amount, UI state, spare, spare
    fleck: vec4<f32>,      // FleckMix, size boost, projected-size floor, valid bitfield
    fleck2: vec4<f32>,     // prelit flag, coverage stride, aux stride, spare
};

@group(0) @binding(0) var<uniform> params: Params;

const PI: f32 = 3.141592653589793;
const FOV: f32 = 0.85;

fn aspect_ratio() -> f32 {
    return params.size.x / params.size.y;
}
