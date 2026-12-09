use std::path::{Path, PathBuf};

use dreams_formats::{Gnf, load_gnf, load_hsmb, load_shader_package, load_unimesh};

fn asset_root() -> Option<PathBuf> {
    std::env::var_os("DREAMS_ASSET_ROOT").map(PathBuf::from)
}

fn collect(root: &Path, extension: &str) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(path) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&path) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some(extension) {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

#[test]
#[ignore = "requires DREAMS_ASSET_ROOT with extracted game assets"]
fn extracted_asset_manifest() {
    let Some(root) = asset_root() else {
        eprintln!("DREAMS_ASSET_ROOT unset; skipping asset-gated test");
        return;
    };
    let gnf_files = collect(&root, "gnf");
    assert_eq!(gnf_files.len(), 143, "GNF count");
    for path in &gnf_files {
        Gnf::parse(std::fs::read(path).expect("read GNF")).expect("parse GNF");
    }
    let unimesh_files = collect(&root, "unimesh");
    assert_eq!(unimesh_files.len(), 31, "unimesh count");
    for path in &unimesh_files {
        load_unimesh(path).expect("parse unimesh");
    }

    let hsmb = load_hsmb(&root.join("data/splats/brushstroke_meshes.bin")).expect("HSMB");
    assert_eq!(hsmb.header.mesh_count, 896);
    assert_eq!(hsmb.header.vertex_count, 318836);
    assert_eq!(hsmb.header.index_count, 1687533);
    assert_eq!(hsmb.meshes.iter().filter(|mesh| mesh.valid).count(), 896);
    assert_eq!(hsmb.raw_vertex(0), Some([41084, 31323, 35291, 0]));

    let shaders = load_shader_package(&root.join("shaders/dd.shaders")).expect("shaders");
    assert_eq!(shaders.records.len(), 604);
    assert_eq!(shaders.records.iter().filter(|r| r.size != 0).count(), 557);
    assert_eq!(shaders.orb_offsets().len(), 145);
}

#[test]
#[ignore = "requires DREAMS_ASSET_ROOT with extracted game assets"]
fn brush_atlas_decodes_stably() {
    let Some(root) = asset_root() else {
        eprintln!("DREAMS_ASSET_ROOT unset; skipping asset-gated test");
        return;
    };
    let gnf = load_gnf(&root.join("data/splats/brushstroke_alpha.gnf")).expect("atlas");
    assert_eq!(gnf.texture.width, 256);
    assert_eq!(gnf.texture.height, 256);
    assert_eq!(gnf.texture.slices, 512);
    assert_eq!(gnf.texture.base_mip, 0);
    assert_eq!(gnf.texture.last_mip, 8);
    assert_eq!(gnf.texture.tile_mode, 13);
    assert_eq!(gnf.texture.data_offset, 0x100);
    let image = gnf.decode_slice(0).expect("decode slice");
    assert_eq!(image.width, 256);
    assert_eq!(image.height, 256);
    assert!(image.pixels.chunks_exact(4).any(|p| p[3] > 0));
    assert_eq!(image.rgba_hash(), 0xbbda21b69de7af8c);
    let second = gnf.decode_slice(1).expect("decode slice 1");
    assert_ne!(image.rgba_hash(), second.rgba_hash());
}
