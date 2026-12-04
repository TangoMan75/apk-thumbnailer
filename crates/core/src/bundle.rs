//! Base-APK selection in `.xapk`/`.apks`/`.apkm` bundles and extraction.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use image::RgbaImage;
use regex::Regex;
use serde_json::Value;

use crate::archive::{self, Archive};
use crate::config::Config;
use crate::error::Result;
use crate::icon::extract_apk_icon;
use crate::render::{fit_icon, open_image};
use crate::tool::Toolchain;
use crate::{debug_log, MAX_METADATA_BYTES};

/// Select the base APK inside a bundle.
pub fn choose_base_member(archive: &mut Archive, extension: &str) -> Result<Option<String>> {
    let names = archive::names(archive);
    if names.is_empty() {
        return Ok(None);
    }

    if extension == ".apks" {
        for pattern in [
            r"^splits/base-master\.apk$",
            r"^splits/base-[^/]*\.apk$",
            r"^standalones/[^/]*\.apk$",
            r"^[^/]*\.apk$",
        ] {
            let Ok(regex) = Regex::new(&format!("(?i){pattern}")) else {
                continue;
            };
            let matches: Vec<&String> = names.iter().filter(|name| regex.is_match(name)).collect();
            if let Some(best) = best_by_size(archive, &matches)? {
                return Ok(Some(best));
            }
        }
    }

    if extension == ".xapk" {
        let manifest = archive::read_member(archive, "manifest.json", MAX_METADATA_BYTES)
            .ok()
            .and_then(|data| serde_json::from_slice::<Value>(&data).ok());
        if let Some(splits) = manifest
            .as_ref()
            .and_then(|value| value.get("split_apks"))
            .and_then(Value::as_array)
        {
            for split in splits {
                let Some(candidate) = split
                    .get("file")
                    .or_else(|| split.get("name"))
                    .and_then(Value::as_str)
                else {
                    continue;
                };
                if !names.iter().any(|name| name == candidate) {
                    continue;
                }
                let base_name = candidate
                    .rsplit('/')
                    .next()
                    .unwrap_or(candidate)
                    .to_lowercase();
                if base_name.contains("config.") || base_name.starts_with("split") {
                    continue;
                }
                let split_id = split
                    .get("id")
                    .or_else(|| split.get("split_name"))
                    .map(value_to_lowercase)
                    .unwrap_or_default();
                if split_id.contains("base") || split_id.is_empty() {
                    return Ok(Some(candidate.to_owned()));
                }
            }
        }
    }

    if extension == ".apkm" {
        let info = archive::read_member(archive, "info.json", MAX_METADATA_BYTES)
            .ok()
            .and_then(|data| serde_json::from_slice::<Value>(&data).ok());
        if let Some(info) = info.as_ref() {
            let mut objects = Vec::new();
            walk_dicts(info, &mut objects);
            for item in objects {
                let Some(candidate) = item
                    .get("name")
                    .or_else(|| item.get("file"))
                    .or_else(|| item.get("path"))
                    .and_then(Value::as_str)
                else {
                    continue;
                };
                let kind = item
                    .get("type")
                    .or_else(|| item.get("id"))
                    .or_else(|| item.get("split_type"))
                    .map(value_to_lowercase)
                    .unwrap_or_default();
                if names.iter().any(|name| name == candidate) && kind.contains("base") {
                    return Ok(Some(candidate.to_owned()));
                }
            }
        }
    }

    let mut best: Option<(i32, u64, String)> = None;
    for name in &names {
        let points = score(name);
        let size = archive::entry_size(archive, name).unwrap_or(0);
        let better = best
            .as_ref()
            .is_none_or(|(best_points, best_size, _)| (points, size) > (*best_points, *best_size));
        if better {
            best = Some((points, size, name.clone()));
        }
    }
    Ok(best.map(|(_, _, name)| name))
}

fn score(name: &str) -> i32 {
    let base = name.rsplit('/').next().unwrap_or(name).to_lowercase();
    let mut points = 0;
    if base == "base.apk" {
        points += 100;
    }
    if !base.contains("config.") && !base.starts_with("split") {
        points += 50;
    }
    if base.contains("base") {
        points += 30;
    }
    points
}

fn best_by_size(archive: &mut Archive, names: &[&String]) -> Result<Option<String>> {
    let mut best: Option<(u64, String)> = None;
    for name in names {
        let size = archive::entry_size(archive, name)?;
        if best.as_ref().is_none_or(|(current, _)| size > *current) {
            best = Some((size, (*name).clone()));
        }
    }
    Ok(best.map(|(_, name)| name))
}

fn value_to_lowercase(value: &Value) -> String {
    match value {
        Value::String(text) => text.to_lowercase(),
        Value::Number(number) => number.to_string(),
        other => other.to_string().to_lowercase(),
    }
}

fn walk_dicts<'a>(value: &'a Value, output: &mut Vec<&'a Value>) {
    match value {
        Value::Object(map) => {
            output.push(value);
            for child in map.values() {
                walk_dicts(child, output);
            }
        }
        Value::Array(items) => {
            for child in items {
                walk_dicts(child, output);
            }
        }
        _ => {}
    }
}

/// Root-level bundle icon (`icon.png` and friends).
pub fn root_icon(archive: &mut Archive) -> Option<RgbaImage> {
    let names = archive::names(archive);
    for name in ["icon.png", "icon.webp", "icon.jpg", "app_icon.png"] {
        if !names.iter().any(|entry| entry == name) {
            continue;
        }
        let Ok(data) = archive::read_image_member(archive, name) else {
            continue;
        };
        if let Ok(image) = open_image(&data) {
            return Some(image);
        }
    }
    None
}

/// Extract the icon from a bundle, falling back to its root-level icon.
pub fn extract_bundle_icon(
    path: &Path,
    extension: &str,
    size: u32,
    config: &Config,
    tools: &Toolchain,
    debug: bool,
) -> Result<Option<RgbaImage>> {
    let mut archive = match archive::open(path) {
        Ok(archive) => archive,
        Err(error) => {
            debug_log(debug, format_args!("bundle open failed: {error}"));
            return Ok(None);
        }
    };

    if let Some(member) = choose_base_member(&mut archive, extension)? {
        let member_size = archive::entry_size(&mut archive, &member)?;
        let free = fs2::available_space(std::env::temp_dir()).ok();
        if member_size > config.bundle_max_bytes() {
            debug_log(debug, format_args!("base apk too large: {member}"));
        } else if free
            .is_some_and(|free| free < member_size.saturating_add(config.free_space_margin_bytes()))
        {
            debug_log(debug, format_args!("not enough free space for {member}"));
        } else {
            let directory = tempfile::tempdir()?;
            let base_path = directory.path().join("base.apk");
            match copy_member(&mut archive, &member, &base_path, config.bundle_max_bytes()) {
                Ok(()) => match extract_apk_icon(&base_path, size, config, tools, debug) {
                    Ok(Some(image)) => return Ok(Some(image)),
                    Ok(None) => {}
                    Err(error) => debug_log(
                        debug,
                        format_args!("bundle member {member} failed: {error}"),
                    ),
                },
                Err(error) => debug_log(
                    debug,
                    format_args!("bundle member {member} failed: {error}"),
                ),
            }
        }
    }

    Ok(root_icon(&mut archive).and_then(|image| fit_icon(&image, size)))
}

fn copy_member(
    archive: &mut Archive,
    member: &str,
    destination: &Path,
    limit: u64,
) -> io::Result<()> {
    let mut source = archive
        .by_name(member)
        .map_err(|error| io::Error::other(error.to_string()))?;
    let mut target = File::create(destination)?;
    let copied = io::copy(
        &mut source.by_ref().take(limit.saturating_add(1)),
        &mut target,
    )?;
    if copied > limit {
        let _ = std::fs::remove_file(destination);
        return Err(io::Error::other(format!(
            "member exceeds the {limit}-byte limit: {member}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn make_archive(entries: &[(&str, &[u8])]) -> (tempfile::TempDir, std::path::PathBuf) {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("bundle.xapk");
        let file = File::create(&path).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        for (name, data) in entries {
            writer
                .start_file::<_, ()>(*name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap();
        (directory, path)
    }

    fn choose(path: &Path, extension: &str) -> Option<String> {
        let mut archive = archive::open(path).unwrap();
        choose_base_member(&mut archive, extension).unwrap()
    }

    #[test]
    fn xapk_prefers_explicit_base() {
        let (_dir, path) = make_archive(&[
            (
                "manifest.json",
                br#"{"split_apks":[{"file":"config.arm64_v8a.apk","id":"config.arm64_v8a"},{"file":"org.example.apk","id":"base"}]}"#,
            ),
            ("config.arm64_v8a.apk", b"x"),
            ("org.example.apk", b"x"),
        ]);
        assert_eq!(choose(&path, ".xapk").as_deref(), Some("org.example.apk"));
    }

    #[test]
    fn xapk_without_ids_skips_config_split() {
        let (_dir, path) = make_archive(&[
            (
                "manifest.json",
                br#"{"split_apks":[{"file":"config.arm64_v8a.apk"},{"file":"org.example.apk"}]}"#,
            ),
            ("config.arm64_v8a.apk", b"x"),
            ("org.example.apk", b"x"),
        ]);
        assert_eq!(choose(&path, ".xapk").as_deref(), Some("org.example.apk"));
    }

    #[test]
    fn apks_prefers_base_master() {
        let (_dir, path) = make_archive(&[
            ("splits/base-master.apk", b"x"),
            ("splits/config.arm64_v8a.apk", b"y"),
            ("standalones/standalone.apk", b"z"),
        ]);
        assert_eq!(
            choose(&path, ".apks").as_deref(),
            Some("splits/base-master.apk")
        );
    }

    #[test]
    fn apkm_uses_info_json() {
        let (_dir, path) = make_archive(&[
            (
                "info.json",
                br#"{"apks":[{"name":"config.xxhdpi.apk","type":"SPLIT"},{"name":"base.apk","type":"BASE"}]}"#,
            ),
            ("config.xxhdpi.apk", b"x"),
            ("base.apk", b"x"),
        ]);
        assert_eq!(choose(&path, ".apkm").as_deref(), Some("base.apk"));
    }

    #[test]
    fn fallback_skips_config_names() {
        let (_dir, path) = make_archive(&[("config.arm64_v8a.apk", b"x"), ("app.apk", b"x")]);
        assert_eq!(choose(&path, ".zip").as_deref(), Some("app.apk"));
    }
}
