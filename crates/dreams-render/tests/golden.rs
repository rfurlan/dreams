use std::io::Cursor;
use std::path::{Path, PathBuf};

use base64::Engine;

use dreams_render::{RenderSettings, render_scene};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/scenes")
        .join(name)
}

#[test]
#[ignore = "requires DREAMS_ASSET_ROOT and the accepted 512x288 golden"]
fn fleck_gallery_matches_accepted_golden() {
    if std::env::var_os("DREAMS_ASSET_ROOT").is_none() {
        eprintln!("DREAMS_ASSET_ROOT unset; skipping golden test");
        return;
    }
    let actual = render_scene(
        &fixture("fleck_gallery.json"),
        RenderSettings {
            width: 512,
            height: 288,
            frames: 1,
            exposure: 1.0,
            bloom: 0.35,
            fleck_mix: 1.0,
            debug: 0,
            focus: 4.7,
            dof: 0.0,
            motion_blur: 0.0,
        },
    )
    .expect("render golden");
    let expected_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/expected/fleck_gallery_512x288.png.b64");
    let expected = decode_png(&expected_path).expect("decode expected golden");
    assert_eq!(actual.width, expected.0);
    assert_eq!(actual.height, expected.1);
    let error = mean_abs_error(&actual.pixels, &expected.2);
    assert!(
        error <= 2.0,
        "golden MAE {error} > 2 at {}",
        expected_path.display()
    );
}

fn decode_png(path: &Path) -> Result<(u32, u32, Vec<u8>), Box<dyn std::error::Error>> {
    let encoded = std::fs::read_to_string(path)?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(encoded.trim())?;
    let decoder = png::Decoder::new(Cursor::new(bytes));
    let mut reader = decoder.read_info()?;
    let mut buffer = vec![0; reader.output_buffer_size().expect("PNG output size")];
    let info = reader.next_frame(&mut buffer)?;
    assert_eq!(info.color_type, png::ColorType::Rgba);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    buffer.truncate(info.buffer_size());
    Ok((info.width, info.height, buffer))
}

fn mean_abs_error(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let sum: u64 = a.iter().zip(b).map(|(x, y)| x.abs_diff(*y) as u64).sum();
    sum as f64 / a.len() as f64
}

#[test]
#[ignore = "requires DREAMS_ASSET_ROOT with extracted game assets"]
fn fleck_mix_changes_the_resolved_image() {
    if std::env::var_os("DREAMS_ASSET_ROOT").is_none() {
        eprintln!("DREAMS_ASSET_ROOT unset; skipping Fleck mix test");
        return;
    }
    let render = |mix: f32| {
        render_scene(
            &fixture("fleck_gallery.json"),
            RenderSettings {
                width: 192,
                height: 108,
                frames: 1,
                exposure: 1.0,
                bloom: 0.0,
                fleck_mix: mix,
                debug: 0,
                focus: 4.7,
                dof: 0.0,
                motion_blur: 0.0,
            },
        )
        .expect("render mix comparison")
    };
    let off = render(0.0);
    let on = render(1.0);
    assert_ne!(off.pixels, on.pixels, "FleckMix had no effect");
}
