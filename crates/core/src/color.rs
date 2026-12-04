//! Android colour parsing and resource resolution.

use std::collections::{HashMap, HashSet};

use crate::xml::{density_rank, ref_id, Resource};

/// Straight-alpha RGBA colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const TRANSPARENT: Self = Self {
        r: 0,
        g: 0,
        b: 0,
        a: 0,
    };
    pub const WHITE: Self = Self {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
    };

    pub fn to_array(self) -> [u8; 4] {
        [self.r, self.g, self.b, self.a]
    }
}

/// Stable framework colour IDs that may leak into vector drawables.
pub fn framework_color(rid: u32) -> Option<&'static str> {
    match rid {
        0x0106000B => Some("#ffffffff"),
        0x0106000C => Some("#ff000000"),
        0x0106000D => Some("#00000000"),
        _ => None,
    }
}

/// Framework colour names used by `@android:color/...`.
pub fn framework_color_name(name: &str) -> Option<&'static str> {
    match name {
        "white" => Some("#ffffffff"),
        "black" => Some("#ff000000"),
        "transparent" => Some("#00000000"),
        _ => None,
    }
}

/// Parse Android `#AARRGGBB` (also `#RGB`, `#ARGB`, `#RRGGBB`).
pub fn parse_color(value: &str) -> Option<Rgba> {
    let raw = value.strip_prefix('#')?;
    let byte = |index: usize| u8::from_str_radix(&raw[index..index + 2], 16).ok();
    match raw.len() {
        3 => {
            let r = u8::from_str_radix(&raw[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&raw[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&raw[2..3], 16).ok()? * 17;
            Some(Rgba { r, g, b, a: 255 })
        }
        4 => {
            let a = u8::from_str_radix(&raw[0..1], 16).ok()? * 17;
            let r = u8::from_str_radix(&raw[1..2], 16).ok()? * 17;
            let g = u8::from_str_radix(&raw[2..3], 16).ok()? * 17;
            let b = u8::from_str_radix(&raw[3..4], 16).ok()? * 17;
            Some(Rgba { r, g, b, a })
        }
        6 => Some(Rgba {
            r: byte(0)?,
            g: byte(2)?,
            b: byte(4)?,
            a: 255,
        }),
        8 => Some(Rgba {
            r: byte(2)?,
            g: byte(4)?,
            b: byte(6)?,
            a: byte(0)?,
        }),
        _ => None,
    }
}

/// Convert an Android colour to a CSS colour accepted by usvg.
pub fn css_color(value: &str) -> Option<String> {
    let rgba = parse_color(value)?;
    if rgba.a == 255 {
        Some(format!("#{:02x}{:02x}{:02x}", rgba.r, rgba.g, rgba.b))
    } else {
        Some(format!(
            "rgba({},{},{},{:.4})",
            rgba.r,
            rgba.g,
            rgba.b,
            rgba.a as f32 / 255.0
        ))
    }
}

/// Resolve a colour resource, following references and trying lower-density
/// configs in order.
pub fn resolve_color(rid: u32, resources: &HashMap<u32, Resource>) -> Option<String> {
    resolve_color_inner(rid, resources, &mut HashSet::new())
}

fn resolve_color_inner(
    rid: u32,
    resources: &HashMap<u32, Resource>,
    seen: &mut HashSet<u32>,
) -> Option<String> {
    if let Some(colour) = framework_color(rid) {
        return Some(colour.to_owned());
    }
    if !seen.insert(rid) {
        return None;
    }
    let resource = resources.get(&rid)?;
    let mut ranked: Vec<&(String, String)> = resource.values.iter().collect();
    ranked.sort_by_key(|(config, _)| std::cmp::Reverse(density_rank(config)));
    for (_, value) in ranked {
        let colour = if value.starts_with('#') {
            Some(value.clone())
        } else if let Some(name) = value.strip_prefix("@android:color/") {
            framework_color_name(name).map(str::to_owned)
        } else {
            ref_id(value).and_then(|reference| resolve_color_inner(reference, resources, seen))
        };
        if colour.is_some() {
            return colour;
        }
    }
    None
}

/// Resolve a raw drawable colour attribute.
pub fn color_value(value: &str, resources: &HashMap<u32, Resource>) -> Option<String> {
    if value.starts_with('#') {
        return Some(value.to_owned());
    }
    if let Some(name) = value.strip_prefix("@android:color/") {
        return framework_color_name(name).map(str::to_owned);
    }
    ref_id(value).and_then(|rid| resolve_color(rid, resources))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_argb_and_short_forms() {
        assert_eq!(
            parse_color("#80ff0000"),
            Some(Rgba {
                r: 255,
                g: 0,
                b: 0,
                a: 128
            })
        );
        assert_eq!(
            parse_color("#123"),
            Some(Rgba {
                r: 17,
                g: 34,
                b: 51,
                a: 255
            })
        );
        assert_eq!(parse_color("not-a-color"), None);
    }

    #[test]
    fn formats_css_colours() {
        assert_eq!(css_color("#ffff0000").as_deref(), Some("#ff0000"));
        assert_eq!(
            css_color("#80ff0000").as_deref(),
            Some("rgba(255,0,0,0.5020)")
        );
    }

    #[test]
    fn resolves_references() {
        let mut table = HashMap::new();
        table.insert(
            0x7F010001,
            Resource {
                rid: 0x7F010001,
                values: vec![("".into(), "@0x7f010002".into())],
                ..Resource::default()
            },
        );
        table.insert(
            0x7F010002,
            Resource {
                rid: 0x7F010002,
                values: vec![("".into(), "#ff112233".into())],
                ..Resource::default()
            },
        );
        assert_eq!(
            resolve_color(0x7F010001, &table).as_deref(),
            Some("#ff112233")
        );
    }

    #[test]
    fn tries_lower_density_config_after_missing_reference() {
        let mut table = HashMap::new();
        table.insert(
            0x7F010003,
            Resource {
                rid: 0x7F010003,
                values: vec![
                    ("xxxhdpi".into(), "@0x7f999999".into()),
                    ("".into(), "#ff00ff00".into()),
                ],
                ..Resource::default()
            },
        );
        assert_eq!(
            resolve_color(0x7F010003, &table).as_deref(),
            Some("#ff00ff00")
        );
    }

    #[test]
    fn resolves_framework_colours() {
        let table = HashMap::new();
        assert_eq!(
            resolve_color(0x0106000B, &table).as_deref(),
            Some("#ffffffff")
        );
        assert_eq!(
            resolve_color(0x0106000C, &table).as_deref(),
            Some("#ff000000")
        );
        assert_eq!(
            color_value("@android:color/transparent", &table).as_deref(),
            Some("#00000000")
        );
    }
}
