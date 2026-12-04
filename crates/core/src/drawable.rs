//! Recursive drawable rendering: adaptive icons, layer lists, bitmaps,
//! vectors and plain shapes.

use std::collections::HashMap;
use std::path::Path;

use image::RgbaImage;

use crate::archive::{read_entry, sniff_bytes};
use crate::color::{color_value, parse_color, resolve_color};
use crate::error::Result;
use crate::render::{alpha_composite_full, open_image, resize, solid, transparent};
use crate::tool::Toolchain;
use crate::vector::{render_svg, vector_to_svg};
use crate::xml::{parse_xmltree, ref_id, resolve_file, Resource, XmlNode};
use crate::MAX_IMAGE_BYTES;

/// Render a parsed binary-XML drawable node.
pub fn render_node(
    apk: &Path,
    node: &XmlNode,
    resources: &HashMap<u32, Resource>,
    size: u32,
    depth: usize,
    tools: &Toolchain,
    debug: bool,
) -> Result<Option<RgbaImage>> {
    match node.tag.as_str() {
        "vector" => {
            let Some(document) = vector_to_svg(node, resources) else {
                return Ok(None);
            };
            Ok(Some(render_svg(&document, size)?))
        }
        "adaptive-icon" => render_adaptive(apk, node, resources, size, depth, tools, debug),
        "layer-list" => {
            let mut canvas = transparent(size);
            let mut rendered = false;
            for item in &node.children {
                if item.tag != "item" {
                    continue;
                }
                let mut image: Option<RgbaImage> = None;
                if let Some(rid) = item.attr("drawable").and_then(ref_id) {
                    if let Some(resource) = resources.get(&rid) {
                        if let Some(colour) = resolve_color(rid, resources) {
                            if let Some(rgba) = parse_color(&colour) {
                                image = Some(solid(size, rgba));
                            }
                        }
                        if image.is_none() {
                            if let Some(path) = resolve_file(Some(resource)) {
                                image = load_drawable(
                                    apk,
                                    &path,
                                    resources,
                                    size,
                                    depth + 1,
                                    tools,
                                    debug,
                                )?;
                            }
                        }
                    }
                }
                if image.is_none() {
                    for nested in &item.children {
                        image = render_node(apk, nested, resources, size, depth + 1, tools, debug)?;
                        if image.is_some() {
                            break;
                        }
                    }
                }
                if let Some(image) = image {
                    let image = if image.dimensions() != (size, size) {
                        resize(&image, size, size)
                    } else {
                        image
                    };
                    alpha_composite_full(&mut canvas, &image);
                    rendered = true;
                }
            }
            Ok(if rendered { Some(canvas) } else { None })
        }
        "bitmap" | "inset" | "selector" | "animated-vector" => {
            let mut candidates: Vec<Option<&str>> = Vec::new();
            match node.tag.as_str() {
                "bitmap" => candidates.push(node.attr("src")),
                _ => candidates.push(node.attr("drawable")),
            }
            for child in &node.children {
                if child.tag == "item" || child.tag == "bitmap" {
                    candidates.push(child.attr("drawable").or_else(|| child.attr("src")));
                }
            }
            candidates.push(node.attr("src").or_else(|| node.attr("drawable")));
            for value in candidates.into_iter().flatten() {
                let Some(rid) = ref_id(value) else { continue };
                let Some(resource) = resources.get(&rid) else {
                    continue;
                };
                let Some(path) = resolve_file(Some(resource)) else {
                    continue;
                };
                let image = load_drawable(apk, &path, resources, size, depth + 1, tools, debug)?;
                if image.is_some() {
                    return Ok(image);
                }
            }
            Ok(None)
        }
        "shape" => {
            for child in &node.children {
                if child.tag != "solid" {
                    continue;
                }
                if let Some(colour) = color_value(child.attr_or("color", ""), resources) {
                    if let Some(rgba) = parse_color(&colour) {
                        return Ok(Some(solid(size, rgba)));
                    }
                }
            }
            Ok(None)
        }
        _ => Ok(None),
    }
}

/// Load a drawable by ZIP entry name and render it.
pub fn load_drawable(
    apk: &Path,
    entry: &str,
    resources: &HashMap<u32, Resource>,
    size: u32,
    depth: usize,
    tools: &Toolchain,
    debug: bool,
) -> Result<Option<RgbaImage>> {
    if depth > 8 {
        return Ok(None);
    }
    let data = read_entry(apk, entry, MAX_IMAGE_BYTES)?;
    match sniff_bytes(&data) {
        Some("png") | Some("webp") | Some("jpeg") => Ok(Some(open_image(&data)?)),
        Some("xml") => {
            let apk_text = apk.to_string_lossy();
            let text = tools.run(&["dump", "xmltree", "--file", entry, &apk_text])?;
            let Some(node) = parse_xmltree(&text) else {
                return Ok(None);
            };
            render_node(apk, &node, resources, size, depth, tools, debug)
        }
        _ => Ok(None),
    }
}

/// Render an `<adaptive-icon>` by compositing background and foreground.
pub fn render_adaptive(
    apk: &Path,
    node: &XmlNode,
    resources: &HashMap<u32, Resource>,
    size: u32,
    depth: usize,
    tools: &Toolchain,
    debug: bool,
) -> Result<Option<RgbaImage>> {
    let mut background: Option<RgbaImage> = None;
    let mut foreground: Option<RgbaImage> = None;
    for child in &node.children {
        if child.tag != "background" && child.tag != "foreground" {
            continue;
        }
        let mut image: Option<RgbaImage> = None;
        if let Some(rid) = child.attr("drawable").and_then(ref_id) {
            if let Some(colour) = resolve_color(rid, resources) {
                if let Some(rgba) = parse_color(&colour) {
                    image = Some(solid(size, rgba));
                }
            }
            if image.is_none() {
                if let Some(path) = resolve_file(resources.get(&rid)) {
                    image = load_drawable(apk, &path, resources, size, depth + 1, tools, debug)?;
                }
            }
        }
        if image.is_none() {
            for nested in &child.children {
                image = render_node(apk, nested, resources, size, depth + 1, tools, debug)?;
                if image.is_some() {
                    break;
                }
            }
        }
        if child.tag == "background" {
            background = image;
        } else {
            foreground = image;
        }
    }

    let mut background = match background {
        Some(background) => background,
        None => solid(size, crate::color::Rgba::WHITE),
    };
    if background.dimensions() != (size, size) {
        background = resize(&background, size, size);
    }
    if let Some(foreground) = foreground {
        let foreground = if foreground.dimensions() != (size, size) {
            resize(&foreground, size, size)
        } else {
            foreground
        };
        alpha_composite_full(&mut background, &foreground);
    }
    let _ = debug;
    Ok(Some(background))
}
