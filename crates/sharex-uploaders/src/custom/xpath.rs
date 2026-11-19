//! The XPath subset custom uploaders use (`XPathNavigator.SelectSingleNode`): absolute and relative paths of
//! element names with `[n]` positions, `//name`, `*`, `@attribute` and `text()`.

use roxmltree::{Document, Node};

enum Step {
    Child { name: String, position: Option<usize> },
    Descendant { name: String, position: Option<usize> },
    Attribute(String),
    Text,
}

fn parse(path: &str) -> Vec<Step> {
    let mut steps = Vec::new();
    let mut rest = path.trim();
    let mut descendant = false;
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix("//") {
            descendant = true;
            rest = r;
            continue;
        }
        if let Some(r) = rest.strip_prefix('/') {
            rest = r;
            continue;
        }
        let end = rest.find('/').unwrap_or(rest.len());
        let part = &rest[..end];
        rest = &rest[end..];
        if let Some(a) = part.strip_prefix('@') {
            steps.push(Step::Attribute(a.to_string()));
        } else if part == "text()" {
            steps.push(Step::Text);
        } else {
            let (name, position) = match part.split_once('[') {
                Some((n, p)) => (n.to_string(), p.trim_end_matches(']').trim().parse().ok()),
                None => (part.to_string(), None),
            };
            steps.push(if descendant { Step::Descendant { name, position } } else { Step::Child { name, position } });
        }
        descendant = false;
    }
    steps
}

fn matches(node: &Node, name: &str) -> bool {
    node.is_element() && (name == "*" || node.tag_name().name() == name)
}

/// The string value of the first node the path selects.
pub fn select(xml: &str, path: &str) -> Result<Option<String>, String> {
    let doc = Document::parse(xml).map_err(|e| format!("XML: {e}"))?;
    let mut nodes: Vec<Node> = vec![doc.root()];
    for step in parse(path) {
        match step {
            Step::Child { name, position } => {
                let mut next = Vec::new();
                for n in &nodes {
                    let found: Vec<Node> = n.children().filter(|c| matches(c, &name)).collect();
                    match position {
                        Some(p) => next.extend(found.get(p.wrapping_sub(1)).copied()),
                        None => next.extend(found),
                    }
                }
                nodes = next;
            }
            Step::Descendant { name, position } => {
                let mut next = Vec::new();
                for n in &nodes {
                    let found: Vec<Node> = n.descendants().filter(|c| matches(c, &name)).collect();
                    match position {
                        Some(p) => next.extend(found.get(p.wrapping_sub(1)).copied()),
                        None => next.extend(found),
                    }
                }
                nodes = next;
            }
            Step::Attribute(a) => return Ok(nodes.first().and_then(|n| n.attribute(a.as_str())).map(str::to_string)),
            Step::Text => return Ok(nodes.first().map(|n| n.children().filter(|c| c.is_text()).filter_map(|c| c.text()).collect())),
        }
    }
    Ok(nodes.first().map(|n| n.descendants().filter(|d| d.is_text()).filter_map(|d| d.text()).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        let xml = r#"<r><f id="1"><u>a</u></f><f id="2"><u>b</u></f></r>"#;
        assert_eq!(select(xml, "/r/f[2]/u").unwrap(), Some("b".into()));
        assert_eq!(select(xml, "//u").unwrap(), Some("a".into()));
        assert_eq!(select(xml, "/r/f[2]/@id").unwrap(), Some("2".into()));
        assert_eq!(select(xml, "/r/x").unwrap(), None);
    }
}
