//! The JSONPath subset custom uploaders use (`JToken.SelectToken`): `$.a.b[0]['c d'].e`, `[-1]`, `..name`.

use serde_json::Value;

enum Step {
    Key(String),
    Index(i64),
    /// `..name`: the first descendant with this key.
    Descendant(String),
}

fn parse(path: &str) -> Option<Vec<Step>> {
    let path = path.trim();
    let path = path.strip_prefix('$').unwrap_or(path);
    let chars: Vec<char> = path.chars().collect();
    let mut steps = Vec::new();
    let mut i = 0;
    let read_name = |i: &mut usize| {
        let start = *i;
        while *i < chars.len() && chars[*i] != '.' && chars[*i] != '[' {
            *i += 1;
        }
        chars[start..*i].iter().collect::<String>()
    };
    while i < chars.len() {
        match chars[i] {
            '.' if chars.get(i + 1) == Some(&'.') => {
                i += 2;
                steps.push(Step::Descendant(read_name(&mut i)));
            }
            '.' => {
                i += 1;
                let name = read_name(&mut i);
                if !name.is_empty() {
                    steps.push(Step::Key(name));
                }
            }
            '[' => {
                let end = chars[i..].iter().position(|&c| c == ']')? + i;
                let inner: String = chars[i + 1..end].iter().collect();
                let inner = inner.trim();
                if let Some(q) = inner.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')).or_else(|| inner.strip_prefix('"').and_then(|s| s.strip_suffix('"'))) {
                    steps.push(Step::Key(q.to_string()));
                } else {
                    steps.push(Step::Index(inner.parse().ok()?));
                }
                i = end + 1;
            }
            _ => steps.push(Step::Key(read_name(&mut i))),
        }
    }
    Some(steps)
}

fn descendant<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    match value {
        Value::Object(map) => map.get(name).or_else(|| map.values().find_map(|v| descendant(v, name))),
        Value::Array(items) => items.iter().find_map(|v| descendant(v, name)),
        _ => None,
    }
}

pub fn select<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    let mut current = value;
    for step in parse(path)? {
        current = match step {
            Step::Key(k) => current.get(&k)?,
            Step::Index(n) => {
                let items = current.as_array()?;
                let index = if n < 0 { items.len() as i64 + n } else { n };
                items.get(usize::try_from(index).ok()?)?
            }
            Step::Descendant(k) => descendant(current, &k)?,
        };
    }
    Some(current)
}

/// `(string)JToken`: strings as they are, other values as .NET writes them (`True`, numbers, JSON for objects).
pub fn to_string(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => if *b { "True" } else { "False" }.into(),
        Value::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        let v: Value = serde_json::from_str(r#"{"a":{"b c":[1,{"d":"x"}]},"e":[{"f":{"g":"deep"}}]}"#).unwrap();
        assert_eq!(select(&v, "$.a['b c'][1].d").map(to_string), Some("x".into()));
        assert_eq!(select(&v, "a.b c").is_none(), false);
        assert_eq!(select(&v, "$..g").map(to_string), Some("deep".into()));
        assert_eq!(select(&v, "a['b c'][-2]").map(to_string), Some("1".into()));
        assert!(select(&v, "a.z").is_none());
    }
}
