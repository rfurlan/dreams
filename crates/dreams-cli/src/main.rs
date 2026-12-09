use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use dreams_formats::{load_gnf, load_path, load_shader_package};
use dreams_render::{RenderSettings, render_scene};

#[derive(Parser)]
#[command(about = "Inspect and render Dreams assets with the recovered port")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Inspect one asset or summarize an extracted asset root.
    Inspect {
        path: Option<PathBuf>,
        #[arg(long)]
        root: Option<PathBuf>,
        #[arg(long)]
        summary: bool,
        #[arg(long)]
        json: bool,
    },
    /// Decode one GNF array slice to PNG.
    DumpTexture {
        gnf: PathBuf,
        #[arg(long, default_value_t = 0)]
        slice: u32,
        #[arg(long)]
        out: PathBuf,
    },
    /// Dump the `dd.shaders` record table to CSV.
    DumpShaders {
        package: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Render an authored CSG/Fleck scene through the WGPU port.
    Render {
        #[arg(long)]
        scene: PathBuf,
        #[arg(long, default_value_t = 512)]
        width: u32,
        #[arg(long, default_value_t = 288)]
        height: u32,
        #[arg(long, default_value_t = 1)]
        frames: u32,
        #[arg(long, default_value_t = 1.0)]
        exposure: f32,
        #[arg(long, default_value_t = 0.35)]
        bloom: f32,
        #[arg(long, default_value_t = 1.0)]
        fleck_mix: f32,
        #[arg(long, default_value_t = 4.7)]
        focus: f32,
        #[arg(long, default_value_t = 0.3)]
        dof: f32,
        #[arg(long, default_value_t = 0.03)]
        motion_blur: f32,
        #[arg(long, default_value_t = 0)]
        debug: u32,
        #[arg(long)]
        out: PathBuf,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Inspect {
            path,
            root,
            summary,
            json,
        } => inspect(path, root, summary, json),
        Command::DumpTexture { gnf, slice, out } => dump_texture(&gnf, slice, &out),
        Command::DumpShaders { package, out } => dump_shaders(&package, &out),
        Command::Render {
            scene,
            width,
            height,
            frames,
            exposure,
            bloom,
            fleck_mix,
            focus,
            dof,
            motion_blur,
            debug,
            out,
        } => {
            let settings = RenderSettings {
                width,
                height,
                frames,
                exposure,
                bloom,
                fleck_mix,
                debug,
                focus,
                dof,
                motion_blur,
            };
            let image = render_scene(&scene, settings)?;
            image.write_png(&out)?;
            println!("wrote {} ({width}x{height})", out.display());
            Ok(())
        }
    }
}

fn inspect(path: Option<PathBuf>, root: Option<PathBuf>, summary: bool, json: bool) -> Result<()> {
    if let Some(root) = root {
        let summary = scan_root(&root)?;
        if json {
            println!("{}", serde_json::to_string_pretty(&summary)?);
        } else {
            println!("root: {}", root.display());
            for (kind, count) in summary["counts"].as_object().into_iter().flatten() {
                println!("{kind}: {count}");
            }
            if let Some(errors) = summary["errors"].as_array() {
                println!("errors: {}", errors.len());
            }
        }
        return Ok(());
    }
    let path = path.context("inspect needs <path> or --root")?;
    if summary {
        let kind = load_path(&path)?.kind;
        println!("{kind}: {}", path.display());
        return Ok(());
    }
    let asset = load_path(&path).with_context(|| format!("inspect {}", path.display()))?;
    let value = asset.root.inspect();
    if json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!("{}: {}", asset.kind, path.display());
        println!("{}", serde_json::to_string_pretty(&value)?);
    }
    Ok(())
}

fn dump_texture(path: &Path, slice: u32, out: &Path) -> Result<()> {
    let gnf = load_gnf(path).with_context(|| format!("open GNF {}", path.display()))?;
    let image = gnf
        .decode_slice(slice)
        .with_context(|| format!("decode {} slice {slice}", path.display()))?;
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = fs::File::create(out)?;
    file.write_all(&image.to_png_bytes()?)?;
    println!(
        "wrote {} ({}x{}, slice {slice})",
        out.display(),
        image.width,
        image.height
    );
    Ok(())
}

fn dump_shaders(path: &Path, out: &Path) -> Result<()> {
    let package = load_shader_package(path).with_context(|| format!("open {}", path.display()))?;
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = fs::File::create(out)?;
    writeln!(file, "index,offset,size,hash,contained,has_orb_shdr")?;
    for record in &package.records {
        writeln!(
            file,
            "{},{:#x},{},{:#018x},{},{}",
            record.index,
            record.offset,
            record.size,
            record.hash,
            record.contained,
            package.record_contains_orb(record)
        )?;
    }
    println!(
        "wrote {} ({} records)",
        out.display(),
        package.records.len()
    );
    Ok(())
}

fn scan_root(root: &Path) -> Result<serde_json::Value> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut errors = Vec::new();
    let mut files = Vec::new();
    collect_files(root, &mut files)?;
    files.sort();
    for path in files {
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let Some(_kind) = sniff(&bytes) else { continue };
        match load_path(&path) {
            Ok(asset) => *counts.entry(asset.kind.to_string()).or_default() += 1,
            Err(error) => errors.push(serde_json::json!({
                "path": path.display().to_string(),
                "error": error.to_string(),
            })),
        }
    }
    Ok(serde_json::json!({
        "root": root.display().to_string(),
        "counts": counts,
        "errors": errors,
    }))
}

fn sniff(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"GNF ") {
        Some("GNF")
    } else if data.starts_with(b"HSMB") {
        Some("HSMB")
    } else if data.starts_with(&0xBAD5_0BADu32.to_le_bytes()) {
        Some("unimesh")
    } else if data.starts_with(&0x1234_5678u32.to_le_bytes()) {
        Some("dd.shaders")
    } else {
        None
    }
}

fn collect_files(root: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(root).with_context(|| format!("read {}", root.display()))? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, out)?;
        } else if path.is_file() {
            out.push(path);
        }
    }
    Ok(())
}
