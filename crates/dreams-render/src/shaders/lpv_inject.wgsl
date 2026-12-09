@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var volume_tex: texture_3d<f32>;
@group(1) @binding(1) var<storage, read_write> lpv_out: array<vec4<f32>>;

const LPV_DIM: vec3<u32> = vec3<u32>(32u, 16u, 32u);

fn lpv_index(p: vec3<u32>) -> u32 {
    return p.x + LPV_DIM.x * (p.y + LPV_DIM.y * p.z);
}

fn palette(material: u32) -> vec3<f32> {
    let colours = array<vec3<f32>, 9>(
        vec3<f32>(0.36, 0.38, 0.42),
        vec3<f32>(0.82, 0.24, 0.16),
        vec3<f32>(0.16, 0.42, 0.78),
        vec3<f32>(0.72, 0.62, 0.18),
        vec3<f32>(0.58, 0.42, 0.82),
        vec3<f32>(0.86, 0.72, 0.42),
        vec3<f32>(0.95, 0.08, 0.62),
        vec3<f32>(0.02, 0.08, 0.20),
        vec3<f32>(0.05, 0.85, 0.72),
    );
    return colours[material % 9u];
}

@compute @workgroup_size(4, 4, 4)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= LPV_DIM.x || gid.y >= LPV_DIM.y || gid.z >= LPV_DIM.z) {
        return;
    }
    let cell = (camera.volume_max.xyz - camera.volume_min.xyz) / vec3<f32>(LPV_DIM);
    let p = camera.volume_min.xyz + (vec3<f32>(gid) + vec3<f32>(0.5)) * cell;
    let volume_dims = vec3<f32>(textureDimensions(volume_tex));
    let uvw = (p - camera.volume_min.xyz) / (camera.volume_max.xyz - camera.volume_min.xyz);
    let coord = vec3<i32>(clamp(uvw * volume_dims, vec3<f32>(0.0), volume_dims - vec3<f32>(1.0)));
    let sample = textureLoad(volume_tex, coord, 0);
    var flux = vec3<f32>(0.0);
    if (abs(sample.x) < 0.38) {
        let material = u32(clamp(sample.y, 0.0, 8.0));
        var emission = vec3<f32>(0.0);
        if (material == 6u) { emission = vec3<f32>(1.0, 0.06, 0.65); }
        if (material == 8u) { emission = vec3<f32>(0.01, 0.65, 0.55); }
        if (material == 7u) { emission = vec3<f32>(0.01, 0.08, 0.22); }
        flux = palette(material) * 0.60 + emission * 2.8;
    }
    lpv_out[lpv_index(gid)] = vec4<f32>(flux, 1.0);
}
