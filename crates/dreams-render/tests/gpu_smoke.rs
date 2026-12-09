use std::path::PathBuf;

use dreams_csg::{Hull, rasterize_cubes};
use dreams_render::{RenderSettings, Scene, render_loaded};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/scenes")
        .join(name)
}

#[test]
fn gpu_smoke_tile_and_cpu_raster_have_coverage() {
    let scene = Scene::load(&fixture("csg_gallery.json")).expect("scene");
    let loaded = scene.build(None).expect("build scene");
    let image = render_loaded(
        &loaded,
        RenderSettings {
            width: 32,
            height: 32,
            frames: 1,
            ..Default::default()
        },
    )
    .expect("GPU render");
    assert_eq!(image.width, 32);
    assert_eq!(image.height, 32);
    assert_eq!(image.pixels.len(), 32 * 32 * 4);
    let gpu_covered = image
        .pixels
        .chunks_exact(4)
        .filter(|pixel| pixel[0] > 12 || pixel[1] > 12 || pixel[2] > 20)
        .count();
    assert!(gpu_covered > 0, "GPU tile is blank");

    let cubes = Hull::emit(&loaded.tree);
    let depth = rasterize_cubes(&cubes, 32, 32, loaded.tree.config.bounds);
    let cpu_covered = depth.iter().filter(|d| d.is_finite()).count();
    assert!(cpu_covered > 0, "CPU cube raster is blank");
    assert!(
        gpu_covered.abs_diff(cpu_covered) < 32 * 32,
        "GPU {gpu_covered} vs CPU {cpu_covered} coverage diverged"
    );
}
