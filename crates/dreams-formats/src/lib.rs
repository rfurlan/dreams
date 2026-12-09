//! Asset decoders for the Dreams renderer port.
//!
//! Parsers are intentionally strict: every offset is bounds-checked and malformed
//! input produces a typed [`error::FormatError`] instead of a panic.

pub mod asset;
pub mod error;
pub mod gnf;
pub mod hsmb;
pub mod level;
pub mod shaders;
pub mod unimesh;

pub use asset::{
    Asset, AssetData, AssetKind, inspect_path, load_gnf, load_hsmb, load_path, load_shader_package,
    load_unimesh,
};
pub use error::FormatError;
pub use gnf::{Gnf, GnfHeader, GnfTexture, Rgba8Image};
pub use hsmb::{BrushMesh, Hsmb, HsmbHeader};
pub use level::Level;
pub use shaders::{ShaderPackage, ShaderRecord};
pub use unimesh::{Unimesh, UnimeshHeader};
