//! Converting Android vector drawables to SVG and rasterising them with resvg.

use std::collections::HashMap;
use std::sync::OnceLock;

use regex::Regex;

use crate::color::{color_value, css_color};
use crate::error::{Error, Result};
use crate::render::open_image;
use crate::xml::{Resource, XmlNode};

fn number_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"-?\d+(?:\.\d+)?").expect("valid regex"))
}

/// Read a leading number from an attribute such as `24.0` or `12dp`.
pub fn number(value: Option<&str>, default: f64) -> f64 {
    let Some(value) = value else { return default };
    number_re()
        .find(value.trim())
        .and_then(|matched| matched.as_str().parse().ok())
        .unwrap_or(default)
}

/// Format a number like Python's `%.4f` with trailing zeros removed.
pub fn fmt(value: f64) -> String {
    let mut text = format!("{value:.4}");
    if text.contains('.') {
        text = text.trim_end_matches('0').trim_end_matches('.').to_owned();
    }
    if text == "-0" {
        text = "0".to_owned();
    }
    text
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// A generated SVG document plus its viewport size.
#[derive(Debug, Clone)]
pub struct SvgDocument {
    pub markup: String,
    pub width: f64,
    pub height: f64,
}

/// Convert a `<vector>` node to SVG. Returns `None` when there is nothing to
/// draw or the viewport is invalid.
pub fn vector_to_svg(node: &XmlNode, resources: &HashMap<u32, Resource>) -> Option<SvgDocument> {
    let mut view_w = number(node.attr("viewportWidth"), 0.0);
    let mut view_h = number(node.attr("viewportHeight"), 0.0);
    if view_w <= 0.0 || view_h <= 0.0 {
        view_w = number(node.attr("width"), 0.0);
        view_h = number(node.attr("height"), 0.0);
    }
    if view_w <= 0.0 || view_h <= 0.0 {
        return None;
    }

    let mut clip_definitions: Vec<String> = Vec::new();
    let mut clip_counter = 0usize;
    let body = children_svg(
        &node.children,
        &[],
        resources,
        &mut clip_definitions,
        &mut clip_counter,
    );
    if !body.contains("<path") {
        return None;
    }
    let definitions = if clip_definitions.is_empty() {
        String::new()
    } else {
        format!("<defs>{}</defs>", clip_definitions.join(""))
    };
    let markup = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {view_w} {view_h}">{definitions}{body}</svg>"#,
        view_w = fmt(view_w),
        view_h = fmt(view_h),
    );
    Some(SvgDocument {
        markup,
        width: view_w,
        height: view_h,
    })
}

fn transform_attribute(transforms: &[String]) -> String {
    let value = transforms.join(" ");
    if value.is_empty() {
        String::new()
    } else {
        format!(r#" transform="{value}""#)
    }
}

fn gradient_fill(path: &XmlNode, resources: &HashMap<u32, Resource>) -> Option<String> {
    for child in &path.children {
        if child.tag != "attr" {
            continue;
        }
        if !child.attr_or("name", "").contains("fillColor") {
            continue;
        }
        for gradient in &child.children {
            if gradient.tag != "gradient" {
                continue;
            }
            for key in ["startColor", "centerColor", "endColor"] {
                if let Some(value) = gradient.attr(key) {
                    if let Some(colour) = color_value(value, resources) {
                        return Some(colour);
                    }
                }
            }
        }
    }
    None
}

fn path_svg(path: &XmlNode, transforms: &[String], resources: &HashMap<u32, Resource>) -> String {
    let Some(data) = path.attr("pathData") else {
        return String::new();
    };
    let fill = color_value(path.attr_or("fillColor", ""), resources);
    let stroke = color_value(path.attr_or("strokeColor", ""), resources);
    let fill = fill.or_else(|| gradient_fill(path, resources)).or_else(|| {
        if stroke.is_some() {
            None
        } else {
            Some("#000000".to_owned())
        }
    });

    let mut attributes = vec![format!(r#"d="{}""#, xml_escape(data))];
    let fill_css = fill.as_deref().and_then(css_color);
    attributes.push(format!(
        r#"fill="{}""#,
        fill_css.as_deref().unwrap_or("none")
    ));
    if let Some(stroke) = stroke.as_deref() {
        if let Some(stroke_css) = css_color(stroke) {
            attributes.push(format!(r#"stroke="{stroke_css}""#));
            attributes.push(format!(
                r#"stroke-width="{}""#,
                fmt(number(path.attr("strokeWidth"), 0.0))
            ));
            if let Some(cap) = path.attr("strokeLineCap") {
                attributes.push(format!(r#"stroke-linecap="{cap}""#));
            }
            if let Some(join) = path.attr("strokeLineJoin") {
                attributes.push(format!(r#"stroke-linejoin="{join}""#));
            }
            if let Some(miter) = path.attr("strokeMiterLimit") {
                attributes.push(format!(r#"stroke-miterlimit="{miter}""#));
            }
        }
    }
    if let Some(alpha) = path.attr("fillAlpha") {
        attributes.push(format!(
            r#"fill-opacity="{}""#,
            fmt(number(Some(alpha), 1.0))
        ));
    }
    if let (Some(alpha), Some(_)) = (path.attr("strokeAlpha"), stroke.as_ref()) {
        attributes.push(format!(
            r#"stroke-opacity="{}""#,
            fmt(number(Some(alpha), 1.0))
        ));
    }
    if path.attr("fillType") == Some("evenOdd") {
        attributes.push(r#"fill-rule="evenodd""#.to_owned());
    }
    let transform = transforms.join(" ");
    if !transform.is_empty() {
        attributes.push(format!(r#"transform="{transform}""#));
    }
    format!("<path {}/>", attributes.join(" "))
}

fn group_steps(group: &XmlNode) -> Vec<String> {
    let translate_x = number(group.attr("translateX"), 0.0);
    let translate_y = number(group.attr("translateY"), 0.0);
    let scale_x = number(group.attr("scaleX"), 1.0);
    let scale_y = number(group.attr("scaleY"), 1.0);
    let rotation = number(group.attr("rotation"), 0.0);
    let pivot_x = number(group.attr("pivotX"), 0.0);
    let pivot_y = number(group.attr("pivotY"), 0.0);
    let mut steps: Vec<String> = Vec::new();
    if translate_x != 0.0 || translate_y != 0.0 || pivot_x != 0.0 || pivot_y != 0.0 {
        steps.push(format!(
            "translate({},{})",
            fmt(translate_x + pivot_x),
            fmt(translate_y + pivot_y)
        ));
    }
    if rotation != 0.0 {
        steps.push(format!("rotate({})", fmt(rotation)));
    }
    if scale_x != 1.0 || scale_y != 1.0 {
        steps.push(format!("scale({},{})", fmt(scale_x), fmt(scale_y)));
    }
    if pivot_x != 0.0 || pivot_y != 0.0 {
        steps.push(format!("translate({},{})", fmt(-pivot_x), fmt(-pivot_y)));
    }
    if steps.is_empty() {
        Vec::new()
    } else {
        vec![steps.join(" ")]
    }
}

fn children_svg(
    children: &[XmlNode],
    transforms: &[String],
    resources: &HashMap<u32, Resource>,
    clip_definitions: &mut Vec<String>,
    clip_counter: &mut usize,
) -> String {
    let mut output = String::new();
    let mut opened = 0usize;
    for child in children {
        match child.tag.as_str() {
            "clip-path" => {
                let Some(data) = child.attr("pathData") else {
                    continue;
                };
                let clip_id = format!("clip{clip_counter}");
                *clip_counter += 1;
                clip_definitions.push(format!(
                    r#"<clipPath id="{clip_id}"><path d="{}"{}/></clipPath>"#,
                    xml_escape(data),
                    transform_attribute(transforms),
                ));
                output.push_str(&format!(r#"<g clip-path="url(#{clip_id})">"#));
                opened += 1;
            }
            "path" => output.push_str(&path_svg(child, transforms, resources)),
            "group" => {
                let mut nested = transforms.to_vec();
                nested.extend(group_steps(child));
                output.push_str(&children_svg(
                    &child.children,
                    &nested,
                    resources,
                    clip_definitions,
                    clip_counter,
                ));
            }
            _ => output.push_str(&children_svg(
                &child.children,
                transforms,
                resources,
                clip_definitions,
                clip_counter,
            )),
        }
    }
    for _ in 0..opened {
        output.push_str("</g>");
    }
    output
}

/// Rasterise an SVG document at the requested size, preserving aspect ratio.
pub fn render_svg(document: &SvgDocument, size: u32) -> Result<image::RgbaImage> {
    let (width, height) = if document.width >= document.height {
        (
            size,
            (f64::from(size) * document.height / document.width)
                .round()
                .max(1.0) as u32,
        )
    } else {
        (
            (f64::from(size) * document.width / document.height)
                .round()
                .max(1.0) as u32,
            size,
        )
    };

    let options = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_str(&document.markup, &options)?;
    let tree_size = tree.size();
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| Error::Tool(format!("cannot allocate {width}x{height} SVG pixmap")))?;
    let scale_x = f32::from(width as u16) / tree_size.width();
    let scale_y = f32::from(height as u16) / tree_size.height();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale_x, scale_y),
        &mut pixmap.as_mut(),
    );
    let png = pixmap
        .encode_png()
        .map_err(|error| Error::Tool(format!("SVG PNG encoding failed: {error}")))?;
    open_image(&png)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xml::XmlNode;

    fn vector(children: Vec<XmlNode>) -> XmlNode {
        let mut root = XmlNode::new("vector");
        root.attrs.insert("viewportWidth".into(), "24".into());
        root.attrs.insert("viewportHeight".into(), "24".into());
        root.children = children;
        root
    }

    fn path(attrs: &[(&str, &str)]) -> XmlNode {
        let mut node = XmlNode::new("path");
        for (key, value) in attrs {
            node.attrs.insert((*key).into(), (*value).into());
        }
        node
    }

    #[test]
    fn path_colour_and_group_transform() {
        let mut group = XmlNode::new("group");
        group.attrs.insert("translateX".into(), "2".into());
        group.attrs.insert("scaleX".into(), "0.5".into());
        group.children = vec![path(&[("pathData", "M0,0h5v5z"), ("fillColor", "#ff0000")])];
        let document = vector_to_svg(&vector(vec![group]), &HashMap::new()).unwrap();
        assert!(document.markup.contains(r##"fill="#ff0000""##));
        assert!(document.markup.contains("translate(2,0)"));
        assert!(document.markup.contains("scale(0.5,1)"));
    }

    #[test]
    fn clip_path_wraps_following_siblings() {
        let mut clip = XmlNode::new("clip-path");
        clip.attrs.insert("pathData".into(), "M0,0h10v10z".into());
        let document = vector_to_svg(
            &vector(vec![
                clip,
                path(&[("pathData", "M0,0h5v5z"), ("fillColor", "#ff0000")]),
            ]),
            &HashMap::new(),
        )
        .unwrap();
        assert!(document.markup.contains("<clipPath"));
        assert!(document.markup.contains(r#"clip-path="url(#clip0)""#));
        assert!(
            document.markup.find("<g clip-path").unwrap()
                < document.markup.find(r#"<path d="M0,0h5v5z""#).unwrap()
        );
        assert!(
            document.markup.find("</g>").unwrap()
                > document.markup.find(r#"<path d="M0,0h5v5z""#).unwrap()
        );
    }

    #[test]
    fn gradient_falls_back_to_start_colour() {
        let mut gradient = XmlNode::new("gradient");
        gradient
            .attrs
            .insert("startColor".into(), "#ff00ff00".into());
        gradient.attrs.insert("endColor".into(), "#ffff0000".into());
        let mut wrapper = XmlNode::new("attr");
        wrapper
            .attrs
            .insert("name".into(), "android:fillColor".into());
        wrapper.children = vec![gradient];
        let mut node = path(&[("pathData", "M0,0h5v5z")]);
        node.children = vec![wrapper];
        let document = vector_to_svg(&vector(vec![node]), &HashMap::new()).unwrap();
        assert!(document.markup.contains(r##"fill="#00ff00""##));
    }

    #[test]
    fn path_data_is_xml_escaped() {
        let document = vector_to_svg(
            &vector(vec![path(&[
                ("pathData", "M0,0&<"),
                ("fillColor", "#ff0000"),
            ])]),
            &HashMap::new(),
        )
        .unwrap();
        assert!(document.markup.contains("M0,0&amp;&lt;"));
    }

    #[test]
    fn empty_vector_returns_none() {
        assert!(vector_to_svg(&vector(Vec::new()), &HashMap::new()).is_none());
    }

    #[test]
    fn renders_vector_to_png() {
        let document = vector_to_svg(
            &vector(vec![path(&[
                ("pathData", "M0,0h24v24H0z"),
                ("fillColor", "#ff0000"),
            ])]),
            &HashMap::new(),
        )
        .unwrap();
        let image = render_svg(&document, 32).unwrap();
        assert_eq!(image.dimensions(), (32, 32));
        assert_eq!(image.get_pixel(16, 16), &image::Rgba([255, 0, 0, 255]));
    }
}
