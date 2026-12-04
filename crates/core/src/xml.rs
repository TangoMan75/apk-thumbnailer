//! Parsing of `aapt2 dump resources` and `aapt2 dump xmltree` output.

use std::collections::HashMap;
use std::sync::OnceLock;

use regex::Regex;

/// A resource table entry.
#[derive(Debug, Clone, Default)]
pub struct Resource {
    pub rid: u32,
    #[allow(dead_code)]
    pub rtype: String,
    #[allow(dead_code)]
    pub name: String,
    /// `(config, path)` pairs.
    pub files: Vec<(String, String)>,
    /// `(config, raw value)` pairs.
    pub values: Vec<(String, String)>,
}

/// A node from Android binary XML as printed by `aapt2 dump xmltree`.
#[derive(Debug, Clone, Default)]
pub struct XmlNode {
    pub tag: String,
    pub attrs: HashMap<String, String>,
    pub children: Vec<XmlNode>,
}

impl XmlNode {
    pub fn new(tag: impl Into<String>) -> Self {
        Self {
            tag: tag.into(),
            attrs: HashMap::new(),
            children: Vec::new(),
        }
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.get(name).map(String::as_str)
    }

    pub fn attr_or(&self, name: &str, default: &'static str) -> &str {
        self.attr(name).unwrap_or(default)
    }
}

/// Densities understood by the legacy implementation.
pub const DENSITY_RANK: &[(&str, u32)] = &[
    ("ldpi", 120),
    ("mdpi", 160),
    ("hdpi", 240),
    ("xhdpi", 320),
    ("xxhdpi", 480),
    ("xxxhdpi", 640),
    ("nodpi", 900),
    ("anydpi", 1000),
];

fn resource_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^\s+resource 0x([0-9a-fA-F]+) (\w+)/(\S+)\s*$").expect("valid regex")
    })
}

fn config_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\s+\(([^)]*)\)\s+(.*)$").expect("valid regex"))
}

fn file_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\(file\)\s+(\S+)").expect("valid regex"))
}

/// Parse the output of `aapt2 dump resources`.
pub fn parse_resources(text: &str) -> HashMap<u32, Resource> {
    let mut table: HashMap<u32, Resource> = HashMap::new();
    let mut current: Option<u32> = None;
    for line in text.lines() {
        if let Some(captures) = resource_re().captures(line) {
            let Ok(rid) = u32::from_str_radix(&captures[1], 16) else {
                continue;
            };
            let resource = Resource {
                rid,
                rtype: captures[2].to_owned(),
                name: captures[3].to_owned(),
                ..Resource::default()
            };
            table.insert(rid, resource);
            current = Some(rid);
            continue;
        }
        let Some(captures) = config_re().captures(line) else {
            continue;
        };
        let Some(rid) = current else { continue };
        let config = captures[1].to_owned();
        let rest = captures[2].trim();
        if rest.is_empty() {
            continue;
        }
        let Some(resource) = table.get_mut(&rid) else {
            continue;
        };
        if rest.contains("(file)") {
            if let Some(file) = file_re().captures(rest) {
                resource.files.push((config, file[1].to_owned()));
            }
        } else if rest.starts_with('#') || rest.starts_with('@') {
            let value = rest.split_whitespace().next().unwrap_or_default();
            resource.values.push((config, value.to_owned()));
        }
    }
    table
}

/// Numeric density rank for a resource config string.
pub fn density_rank(config: &str) -> u32 {
    let mut rank = 0;
    for token in config.split(['-', '+']) {
        if let Some((_, value)) = DENSITY_RANK.iter().find(|(name, _)| *name == token) {
            rank = rank.max(*value);
        }
    }
    rank
}

/// Pick the highest-density file for a drawable resource.
pub fn resolve_file(resource: Option<&Resource>) -> Option<String> {
    let resource = resource?;
    resource
        .files
        .iter()
        .max_by_key(|(config, _)| density_rank(config))
        .map(|(_, path)| path.clone())
}

/// Extract a `@0x7f010001` reference.
pub fn ref_id(value: &str) -> Option<u32> {
    let value = value.strip_prefix("@0x")?;
    u32::from_str_radix(value, 16).ok()
}

fn element_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(\s*)E: (\S+)").expect("valid regex"))
}

fn attribute_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\s*A: (.+)$").expect("valid regex"))
}

fn raw_suffix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s+\(Raw: .*\)$").expect("valid regex"))
}

fn attr_id_suffix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\(0x[0-9a-fA-F]+\)$").expect("valid regex"))
}

#[derive(Debug)]
struct TempNode {
    tag: String,
    attrs: HashMap<String, String>,
    children: Vec<usize>,
}

/// Parse the output of `aapt2 dump xmltree`.
pub fn parse_xmltree(text: &str) -> Option<XmlNode> {
    let mut nodes: Vec<TempNode> = vec![TempNode {
        tag: "#document".to_owned(),
        attrs: HashMap::new(),
        children: Vec::new(),
    }];
    let mut stack: Vec<(isize, usize)> = vec![(-1, 0)];

    for line in text.lines() {
        if let Some(captures) = element_re().captures(line) {
            let indent = captures[1].len() as isize;
            let index = nodes.len();
            nodes.push(TempNode {
                tag: captures[2].to_owned(),
                attrs: HashMap::new(),
                children: Vec::new(),
            });
            while stack.len() > 1 && stack.last().is_some_and(|(level, _)| *level >= indent) {
                stack.pop();
            }
            if let Some((_, parent)) = stack.last() {
                nodes[*parent].children.push(index);
            }
            stack.push((indent, index));
            continue;
        }
        let Some(captures) = attribute_re().captures(line) else {
            continue;
        };
        let body = raw_suffix_re().replace(&captures[1], "");
        let Some((qname, mut value)) = body.split_once('=') else {
            continue;
        };
        value = value.trim();
        if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
            value = &value[1..value.len() - 1];
        }
        let name = qname.rsplit(':').next().unwrap_or(qname);
        let name = attr_id_suffix_re().replace(name, "");
        if let Some((_, index)) = stack.last() {
            nodes[*index]
                .attrs
                .insert(name.into_owned(), value.to_owned());
        }
    }

    let root = nodes.first()?.children.first().copied()?;
    Some(build_node(&nodes, root))
}

fn build_node(nodes: &[TempNode], index: usize) -> XmlNode {
    let node = &nodes[index];
    XmlNode {
        tag: node.tag.clone(),
        attrs: node.attrs.clone(),
        children: node
            .children
            .iter()
            .map(|child| build_node(nodes, *child))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn density_rank_matches_legacy_values() {
        assert_eq!(density_rank(""), 0);
        assert_eq!(density_rank("xxxhdpi"), 640);
        assert_eq!(density_rank("anydpi-v26"), 1000);
    }

    #[test]
    fn resolve_file_prefers_density() {
        let resource = Resource {
            files: vec![
                ("mdpi".into(), "res/a.png".into()),
                ("xxxhdpi".into(), "res/b.png".into()),
            ],
            ..Resource::default()
        };
        assert_eq!(resolve_file(Some(&resource)).as_deref(), Some("res/b.png"));
        assert_eq!(resolve_file(None), None);
    }

    #[test]
    fn ref_id_parses_hex_references() {
        assert_eq!(ref_id("@0x7f010001"), Some(0x7F010001));
        assert_eq!(ref_id("@android:color/white"), None);
    }

    #[test]
    fn parses_resource_dump() {
        let text = r#"
    resource 0x7f010001 color/accent
      (default) #ff112233
    resource 0x7f020001 mipmap/icon
      (mdpi) (file) res/mipmap-mdpi/icon.png
      (xxxhdpi) (file) res/mipmap-xxxhdpi/icon.png
"#;
        let table = parse_resources(text);
        assert_eq!(table.len(), 2);
        assert_eq!(table[&0x7f010001].values[0].1, "#ff112233");
        assert_eq!(
            resolve_file(Some(&table[&0x7f020001])).unwrap(),
            "res/mipmap-xxxhdpi/icon.png"
        );
    }

    #[test]
    fn parses_xmltree_indentation_and_attributes() {
        let text = r#"
E: vector (line=1)
  A: http://schemas.android.com/apk/res/android:viewportWidth(0x0101)=24.0
  E: path (line=2)
    A: http://schemas.android.com/apk/res/android:pathData(0x0102)="M0,0h5v5z"
"#;
        let root = parse_xmltree(text).unwrap();
        assert_eq!(root.tag, "vector");
        assert_eq!(root.attr("viewportWidth"), Some("24.0"));
        assert_eq!(root.children.len(), 1);
        assert_eq!(root.children[0].tag, "path");
        assert_eq!(root.children[0].attr("pathData"), Some("M0,0h5v5z"));
    }
}
