@group(0) @binding(1) var<storage, read> aux: array<f32>;
@group(0) @binding(2) var<storage, read> coverage: array<u32>;
@group(0) @binding(3) var<storage, read_write> aux_out: array<vec4<f32>>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = vec2<u32>(u32(params.size.x), u32(params.size.y));
    if (gid.x >= dims.x || gid.y >= dims.y) {
        return;
    }
    let idx = gid.y * dims.x + gid.x;
    let arow = u32(params.fleck2.z);
    let crow = u32(params.fleck2.y);
    let packed = coverage[gid.y * crow + gid.x * 2u];
    let cov = clamp(unpack2x16float(packed).x * 0.2, 0.0, 1.0);
    aux_out[idx] = vec4<f32>(aux[gid.y * arow + gid.x], cov, 0.0, 0.0);
}
