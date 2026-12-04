//! Finding and extracting the launcher icon from an APK.

use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

use image::RgbaImage;
use regex::Regex;

use crate::archive;
use crate::config::Config;
use crate::drawable::load_drawable;
use crate::error::Result;
use crate::render::{fit_icon, open_image};
use crate::tool::Toolchain;
use crate::xml::{parse_resources, Resource};
use crate::{debug_log, MAX_IMAGE_BYTES};

fn icon_dpi_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"application-icon-(\d+):'([^']+)'").expect("valid regex"))
}

fn application_icon_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?m)^application:.*?\bicon='([^']+)'").expect("valid regex"))
}

/// Icon candidates from `aapt2 dump badging`, highest density first.
pub fn badging_icons(apk: &Path, tools: &Toolchain, debug: bool) -> Vec<(u32, String)> {
    let apk_text = apk.to_string_lossy();
    let text = match tools.run(&["dump", "badging", &apk_text]) {
        Ok(text) => text,
        Err(error) => {
            debug_log(debug, format_args!("badging failed: {error}"));
            return Vec::new();
        }
    };
    let mut icons: Vec<(u32, String)> = icon_dpi_re()
        .captures_iter(&text)
        .filter_map(|captures| {
            let dpi = captures[1].parse().ok()?;
            Some((dpi, captures[2].to_owned()))
        })
        .collect();
    if let Some(captures) = application_icon_re().captures(&text) {
        icons.push((0, captures[1].to_owned()));
    }
    icons.sort_by_key(|(dpi, _)| std::cmp::Reverse(*dpi));
    let mut seen = std::collections::HashSet::new();
    icons.retain(|(_, path)| seen.insert(path.clone()));
    icons
}

fn read_raster(apk: &Path, entry: &str) -> Result<RgbaImage> {
    let data = archive::read_entry(apk, entry, MAX_IMAGE_BYTES)?;
    open_image(&data)
}

fn scan_for_icon(apk: &Path, debug: bool) -> Option<RgbaImage> {
    let Ok(mut archive) = archive::open(apk) else {
        return None;
    };
    let mut candidates: Vec<(i32, u64, String)> = Vec::new();
    for name in archive::names(&archive) {
        let lower = name.to_lowercase();
        if !lower.ends_with(".png")
            && !lower.ends_with(".webp")
            && !lower.ends_with(".jpg")
            && !lower.ends_with(".jpeg")
        {
            continue;
        }
        if lower.ends_with(".9.png") {
            continue;
        }
        let Ok(size) = archive::entry_size(&mut archive, &name) else {
            continue;
        };
        if !(1024..=MAX_IMAGE_BYTES).contains(&size) {
            continue;
        }
        let mut score = 0;
        for (token, points) in [
            ("mipmap-xxxhdpi", 500),
            ("mipmap-xxhdpi", 400),
            ("mipmap-xhdpi", 300),
            ("mipmap-hdpi", 200),
            ("mipmap-mdpi", 100),
        ] {
            if lower.contains(token) {
                score += points;
                break;
            }
        }
        if lower.contains("launcher") || lower.contains("icon") {
            score += 50;
        }
        candidates.push((score, size, name));
    }
    candidates.sort_by(|left, right| right.cmp(left));
    for (_, _, entry) in candidates.into_iter().take(30) {
        let Ok(image) = read_raster(apk, &entry) else {
            continue;
        };
        if image.width().min(image.height()) < 48 {
            continue;
        }
        let ratio = f64::from(image.width()) / f64::from(image.height());
        if (0.75..=1.33).contains(&ratio) {
            debug_log(debug, format_args!("scan picked {entry}"));
            return Some(image);
        }
    }
    None
}

fn try_xml(
    apk: &Path,
    xmls: &[(u32, String)],
    size: u32,
    resources: &mut Option<HashMap<u32, Resource>>,
    tools: &Toolchain,
    debug: bool,
) -> Result<Option<RgbaImage>> {
    if xmls.is_empty() {
        return Ok(None);
    }
    if resources.is_none() {
        let apk_text = apk.to_string_lossy();
        let text = match tools.run(&["dump", "resources", &apk_text]) {
            Ok(text) => text,
            Err(error) => {
                debug_log(debug, format_args!("resources failed: {error}"));
                return Ok(None);
            }
        };
        *resources = Some(parse_resources(&text));
    }
    let resources = resources.as_ref().expect("resources were just loaded");
    for (_, entry) in xmls {
        let image = match load_drawable(apk, entry, resources, size, 0, tools, debug) {
            Ok(image) => image,
            Err(error) => {
                debug_log(debug, format_args!("xml {entry} failed: {error}"));
                continue;
            }
        };
        let Some(image) = image else { continue };
        if let Some(fitted) = fit_icon(&image, size) {
            return Ok(Some(fitted));
        }
    }
    Ok(None)
}

/// Extract the best icon from a standalone APK.
pub fn extract_apk_icon(
    apk: &Path,
    size: u32,
    _config: &Config,
    tools: &Toolchain,
    debug: bool,
) -> Result<Option<RgbaImage>> {
    let mut rasters: Vec<(u32, String)> = Vec::new();
    let mut xmls: Vec<(u32, String)> = Vec::new();
    for (dpi, entry) in badging_icons(apk, tools, debug) {
        match archive::sniff_entry(apk, &entry) {
            Ok(Some("png" | "webp" | "jpeg")) => rasters.push((dpi, entry)),
            Ok(Some("xml")) => xmls.push((dpi, entry)),
            Ok(_) => {}
            Err(error) => debug_log(debug, format_args!("sniff {entry} failed: {error}")),
        }
    }

    let mut best_raster: Option<RgbaImage> = None;
    for (_, entry) in rasters.iter() {
        let image = match read_raster(apk, entry) {
            Ok(image) => image,
            Err(error) => {
                debug_log(debug, format_args!("raster {entry} failed: {error}"));
                continue;
            }
        };
        let better = best_raster.as_ref().is_none_or(|current| {
            u64::from(image.width()) * u64::from(image.height())
                > u64::from(current.width()) * u64::from(current.height())
        });
        if better {
            best_raster = Some(image);
        }
    }

    let raster_fits = best_raster
        .as_ref()
        .is_some_and(|image| image.width().min(image.height()) >= size);
    let prefer_xml = !xmls.is_empty() && !raster_fits;
    let mut resources: Option<HashMap<u32, Resource>> = None;

    if prefer_xml {
        if let Some(fitted) = try_xml(apk, &xmls, size, &mut resources, tools, debug)? {
            return Ok(Some(fitted));
        }
        if let Some(image) = best_raster.as_ref() {
            if let Some(fitted) = fit_icon(image, size) {
                return Ok(Some(fitted));
            }
        }
    } else {
        if let Some(image) = best_raster.as_ref() {
            if let Some(fitted) = fit_icon(image, size) {
                return Ok(Some(fitted));
            }
        }
        if let Some(fitted) = try_xml(apk, &xmls, size, &mut resources, tools, debug)? {
            return Ok(Some(fitted));
        }
    }

    Ok(scan_for_icon(apk, debug).and_then(|image| fit_icon(&image, size)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badging_regex_extracts_density_and_path() {
        let text = "application-icon-480:'res/mipmap-xxhdpi/icon.png'\n\
                    application-icon-640:'res/mipmap-xxxhdpi/icon.png'\n\
                    application: label='Demo' icon='res/mipmap/icon.png'\n";
        let mut icons: Vec<(u32, String)> = icon_dpi_re()
            .captures_iter(text)
            .map(|captures| (captures[1].parse().unwrap(), captures[2].to_owned()))
            .collect();
        if let Some(captures) = application_icon_re().captures(text) {
            icons.push((0, captures[1].to_owned()));
        }
        icons.sort_by_key(|(dpi, _)| std::cmp::Reverse(*dpi));
        assert_eq!(icons[0], (640, "res/mipmap-xxxhdpi/icon.png".to_owned()));
        assert_eq!(icons.last().unwrap().0, 0);
    }
}
