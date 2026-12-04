//! End-to-end tests using synthetic APK/bundle archives.

use std::fs::File;
use std::io::Write;
use std::path::Path;

use apk_thumbnailer_core::{bundle, thumbnail, Config, Error, Toolchain};
use image::{Rgba, RgbaImage};
use zip::write::SimpleFileOptions;

fn png(size: u32) -> Vec<u8> {
    let mut image = RgbaImage::new(size, size);
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        // Noisy enough that the PNG exceeds the 1 KiB scan threshold.
        *pixel = Rgba([(x % 256) as u8, (y % 256) as u8, ((x * y) % 256) as u8, 255]);
    }
    let mut buffer = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut buffer, image::ImageFormat::Png)
        .unwrap();
    buffer.into_inner()
}

fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let file = File::create(path).unwrap();
    let mut writer = zip::ZipWriter::new(file);
    for (name, data) in entries {
        writer
            .start_file::<_, ()>(*name, SimpleFileOptions::default())
            .unwrap();
        writer.write_all(data).unwrap();
    }
    writer.finish().unwrap();
}

#[test]
fn oversized_base_falls_back_to_root_icon() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("app.xapk");
    let icon = png(16);
    write_zip(
        &path,
        &[
            (
                "manifest.json",
                br#"{"split_apks":[{"file":"app.apk","id":"base"}]}"#,
            ),
            ("app.apk", &[b'x'; 64]),
            ("icon.png", &icon),
        ],
    );

    let config = Config {
        bundle_max_mib: 0,
        ..Config::default()
    };
    let tools = Toolchain::detect();
    let image = bundle::extract_bundle_icon(&path, ".xapk", 32, &config, &tools, false)
        .unwrap()
        .expect("root icon should be used");
    assert_eq!(image.dimensions(), (32, 32));
}

#[test]
fn disabled_bundles_are_skipped() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("app.xapk");
    write_zip(&path, &[("icon.png", &png(16))]);

    let config = Config {
        bundles: false,
        ..Config::default()
    };
    let tools = Toolchain::detect();
    let error = thumbnail(&path, 32, &config, &tools).unwrap_err();
    assert!(matches!(error, Error::NoIcon(_)));
}

#[test]
fn standalone_apk_falls_back_to_scanning_res() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("app.apk");
    write_zip(&path, &[("res/mipmap-xxxhdpi/ic_launcher.png", &png(256))]);

    let config = Config::default();
    let tools = Toolchain::detect();
    let image = thumbnail(&path, 32, &config, &tools).unwrap();
    assert_eq!(image.dimensions(), (32, 32));
}
