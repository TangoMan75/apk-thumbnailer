//! Error type shared by the core, CLI and settings app.

use std::path::PathBuf;

/// Errors that can happen while extracting an icon or writing a thumbnail.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("invalid ZIP archive: {0}")]
    Zip(#[from] zip::result::ZipError),

    #[error("invalid image: {0}")]
    Image(#[from] image::ImageError),

    #[error("invalid SVG: {0}")]
    Svg(#[from] resvg::usvg::Error),

    #[error("{0}")]
    Tool(String),

    #[error("{0}")]
    Config(String),

    #[error("member too large: {0}")]
    MemberTooLarge(String),

    #[error("image too large: {width}x{height}")]
    ImageTooLarge { width: u32, height: u32 },

    #[error("input not found: {}", .0.display())]
    InputNotFound(PathBuf),

    #[error("refusing to overwrite input file: {}", .0.display())]
    SameFile(PathBuf),

    #[error("no icon found in {}", .0.display())]
    NoIcon(PathBuf),
}

/// Convenient result alias used throughout the crate.
pub type Result<T> = std::result::Result<T, Error>;
