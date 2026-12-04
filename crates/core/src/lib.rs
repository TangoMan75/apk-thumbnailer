//! Core library for the `apk-thumbnailer` Nautilus thumbnailer and its
//! settings application.
//!
//! The crate knows how to open APKs and Android bundles, read icons with
//! `aapt2`, convert vector drawables to SVG, rasterise them with `resvg`, and
//! produce the PNG requested by Nautilus. Every archive read is bounded.

pub mod archive;
pub mod bundle;
pub mod color;
pub mod config;
pub mod drawable;
pub mod error;
pub mod icon;
pub mod render;
pub mod tool;
pub mod vector;
pub mod xml;

use std::io::Read;
use std::path::Path;

pub use config::{Config, HARD_MAX_SIZE};
pub use error::{Error, Result};
pub use tool::Toolchain;

/// Largest image member we are willing to decompress.
pub const MAX_IMAGE_BYTES: u64 = 32 * 1024 * 1024;

/// Largest bundle metadata member (`manifest.json`, `info.json`).
pub const MAX_METADATA_BYTES: u64 = 2 * 1024 * 1024;

/// Largest accepted image edge.
pub const MAX_IMAGE_DIMENSION: u32 = 4096;

/// Largest accepted image pixel count.
pub const MAX_IMAGE_PIXELS: u64 = (MAX_IMAGE_DIMENSION as u64) * (MAX_IMAGE_DIMENSION as u64);

/// Bundle extensions handled by the thumbnailer.
pub const BUNDLE_EXTS: &[&str] = &[".xapk", ".apks", ".apkm"];

/// Print a diagnostic when debug mode is enabled.
pub fn debug_log(enabled: bool, arguments: std::fmt::Arguments<'_>) {
    if enabled {
        eprintln!("apk-thumbnailer: {arguments}");
    }
}

/// True when the file starts with a local ZIP header.
pub fn is_zip(path: &Path) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut header = [0u8; 4];
    file.read_exact(&mut header).is_ok() && header == [0x50, 0x4b, 0x03, 0x04]
}

/// True when the ZIP contains an `AndroidManifest.xml`.
pub fn zip_has_manifest(path: &Path) -> bool {
    archive::open(path)
        .map(|archive| {
            archive::names(&archive)
                .iter()
                .any(|name| name == "AndroidManifest.xml")
        })
        .unwrap_or(false)
}

/// Produce the thumbnail for `path`, exactly like the CLI does.
pub fn thumbnail(
    path: &Path,
    requested_size: u32,
    config: &Config,
    tools: &Toolchain,
) -> Result<image::RgbaImage> {
    let size = config.clamp_size(requested_size);
    let extension = path
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .map(|extension| format!(".{}", extension.to_lowercase()))
        .unwrap_or_default();

    let image = if BUNDLE_EXTS.contains(&extension.as_str()) {
        if !config.bundles {
            debug_log(
                config.debug,
                format_args!("bundles disabled, skipping {path:?}"),
            );
            None
        } else {
            bundle::extract_bundle_icon(path, &extension, size, config, tools, config.debug)?
        }
    } else if extension == ".apk" {
        icon::extract_apk_icon(path, size, config, tools, config.debug)?
    } else if is_zip(path) && !zip_has_manifest(path) {
        if !config.bundles {
            None
        } else {
            bundle::extract_bundle_icon(path, "", size, config, tools, config.debug)?
        }
    } else {
        icon::extract_apk_icon(path, size, config, tools, config.debug)?
    };

    image.ok_or_else(|| Error::NoIcon(path.to_path_buf()))
}
