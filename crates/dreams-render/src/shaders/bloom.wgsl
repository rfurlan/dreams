@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(2) var<uniform> params: vec4<f32>;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let dims = textureDimensions(src_tex);
    if (id.x >= dims.x || id.y >= dims.y) {
        return;
    }
    let threshold = params.x;
    let strength = params.y;
    var colour = vec3<f32>(0.0);
    for (var dy = -1; dy <= 1; dy = dy + 1) {
        for (var dx = -1; dx <= 1; dx = dx + 1) {
            let p = clamp(
                vec2<i32>(i32(id.x) + dx, i32(id.y) + dy),
                vec2<i32>(0, 0),
                vec2<i32>(i32(dims.x) - 1, i32(dims.y) - 1),
            );
            let sample = textureLoad(src_tex, p, 0).rgb;
            colour += max(sample - vec3<f32>(threshold), vec3<f32>(0.0));
        }
    }
    textureStore(
        dst_tex,
        vec2<i32>(i32(id.x), i32(id.y)),
        vec4<f32>(colour / 9.0 * strength, 1.0),
    );
}
