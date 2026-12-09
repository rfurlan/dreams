use std::path::PathBuf;

/// Asset decode failure.
#[derive(Debug, thiserror::Error)]
pub enum FormatError {
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("truncated {what}: need {needed} bytes at {offset:#x}, have {available}")]
    Truncated {
        what: &'static str,
        offset: usize,
        needed: usize,
        available: usize,
    },
    #[error("bad {what} magic: expected {expected}, found {found}")]
    BadMagic {
        what: &'static str,
        expected: &'static str,
        found: String,
    },
    #[error("unsupported {what}: {detail}")]
    Unsupported { what: &'static str, detail: String },
    #[error("invalid {what}: {detail}")]
    Invalid { what: &'static str, detail: String },
    #[error("unrecognized asset magic")]
    UnknownAsset,
    #[error("level container is not decoded yet: {0}")]
    LevelUnresolved(String),
}
