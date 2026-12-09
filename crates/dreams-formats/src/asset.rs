use std::fmt;
use std::path::{Path, PathBuf};

use crate::error::FormatError;
use crate::gnf::Gnf;
use crate::hsmb::Hsmb;
use crate::level::Level;
use crate::shaders::ShaderPackage;
use crate::unimesh::Unimesh;

/// Recognized Dreams asset families.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetKind {
    Gnf,
    Hsmb,
    Unimesh,
    ShaderPackage,
    Level,
    Unknown,
}

impl fmt::Display for AssetKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Gnf => "GNF",
            Self::Hsmb => "HSMB",
            Self::Unimesh => "unimesh",
            Self::ShaderPackage => "dd.shaders",
            Self::Level => "level",
            Self::Unknown => "unknown",
        };
        f.write_str(name)
    }
}

/// A parsed asset, retained as a trait object for generic inspection.
pub struct Asset {
    pub kind: AssetKind,
    pub root: Box<dyn AssetData>,
}

/// Stable introspection contract for the CLI and tests.
pub trait AssetData {
    fn inspect(&self) -> serde_json::Value;
}

/// Parse one file by its magic, keeping the reader in memory for later decoding.
pub fn load_path(path: &Path) -> Result<Asset, FormatError> {
    let data = std::fs::read(path).map_err(|source| FormatError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    if data.starts_with(b"GNF ") {
        let gnf = Gnf::parse(data)?;
        Ok(Asset {
            kind: AssetKind::Gnf,
            root: Box::new(gnf),
        })
    } else if data.starts_with(b"HSMB") {
        let hsmb = Hsmb::parse(data)?;
        Ok(Asset {
            kind: AssetKind::Hsmb,
            root: Box::new(hsmb),
        })
    } else if data.starts_with(&0xBAD5_0BADu32.to_le_bytes()) {
        let unimesh = Unimesh::parse(data)?;
        Ok(Asset {
            kind: AssetKind::Unimesh,
            root: Box::new(unimesh),
        })
    } else if data.starts_with(&0x1234_5678u32.to_le_bytes()) {
        let shaders = ShaderPackage::parse(data)?;
        Ok(Asset {
            kind: AssetKind::ShaderPackage,
            root: Box::new(shaders),
        })
    } else if looks_like_level(&data) {
        let level = Level::parse(data)?;
        Ok(Asset {
            kind: AssetKind::Level,
            root: Box::new(level),
        })
    } else {
        Err(FormatError::UnknownAsset)
    }
}

/// Inspect one asset without exposing the concrete reader type.
pub fn inspect_path(path: &Path) -> Result<serde_json::Value, FormatError> {
    Ok(load_path(path)?.root.inspect())
}

/// Load a GNF with a typed result (used by the renderer/CLI texture path).
pub fn load_gnf(path: &Path) -> Result<Gnf, FormatError> {
    let data = std::fs::read(path).map_err(|source| FormatError::Io {
        path: PathBuf::from(path),
        source,
    })?;
    Gnf::parse(data)
}

/// Load an HSMB with a typed result (used by the Fleck path).
pub fn load_hsmb(path: &Path) -> Result<Hsmb, FormatError> {
    let data = std::fs::read(path).map_err(|source| FormatError::Io {
        path: PathBuf::from(path),
        source,
    })?;
    Hsmb::parse(data)
}

/// Load a shader package with a typed result.
pub fn load_shader_package(path: &Path) -> Result<ShaderPackage, FormatError> {
    let data = std::fs::read(path).map_err(|source| FormatError::Io {
        path: PathBuf::from(path),
        source,
    })?;
    ShaderPackage::parse(data)
}

/// Load an unimesh with a typed result.
pub fn load_unimesh(path: &Path) -> Result<Unimesh, FormatError> {
    let data = std::fs::read(path).map_err(|source| FormatError::Io {
        path: PathBuf::from(path),
        source,
    })?;
    Unimesh::parse(data)
}

fn looks_like_level(_data: &[u8]) -> bool {
    false
}
