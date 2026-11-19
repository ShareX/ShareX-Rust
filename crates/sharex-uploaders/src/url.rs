//! `URLHelpers`: URL encoding and building like ShareX.

const URL_CHARACTERS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~";
const PREFIXES: [&str; 6] = ["http://", "https://", "ftp://", "ftps://", "file://", "//"];

/// `URLEncode`: percent-encodes every UTF-8 byte except the unreserved characters (and `/` in paths).
pub fn url_encode(text: &str, is_path: bool) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        let c = b as char;
        if b < 128 && (URL_CHARACTERS.contains(c) || (is_path && c == '/')) {
            out.push(c);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `HttpUtility.UrlEncode`: spaces as `+`, lower-case hex, `-_.!*()` kept.
pub fn form_encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'*' | b'(' | b')' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02x}")),
        }
    }
    out
}

/// `CreateQueryString`: `key=value` pairs (a key alone when the value is empty) joined with `&`.
pub fn query_string(args: &[(String, String)], custom_encoding: bool) -> String {
    args.iter()
        .map(|(k, v)| {
            if v.is_empty() {
                k.clone()
            } else {
                format!("{k}={}", if custom_encoding { url_encode(v, false) } else { form_encode(v) })
            }
        })
        .collect::<Vec<_>>()
        .join("&")
}

pub fn with_query(url: &str, args: &[(String, String)]) -> String {
    let query = query_string(args, false);
    if query.is_empty() {
        url.to_string()
    } else if url.contains('?') {
        format!("{url}&{query}")
    } else {
        format!("{url}?{query}")
    }
}

pub fn has_prefix(url: &str) -> bool {
    PREFIXES.iter().any(|p| url.len() >= p.len() && url[..p.len()].eq_ignore_ascii_case(p))
}

/// `FixPrefix`: adds `https://` when the URL has no scheme.
pub fn fix_prefix(url: &str) -> String {
    if !url.is_empty() && !has_prefix(url) { format!("https://{url}") } else { url.to_string() }
}

/// `CombineURL`.
pub fn combine(a: &str, b: &str) -> String {
    match (a.is_empty(), b.is_empty()) {
        (true, true) => String::new(),
        (true, false) => b.to_string(),
        (false, true) => a.to_string(),
        _ => format!("{}/{}", a.strip_suffix('/').unwrap_or(a), b.strip_prefix('/').unwrap_or(b)),
    }
}

/// `GetHostName`: the host without `www.`.
pub fn host_name(url: &str) -> String {
    let rest = PREFIXES.iter().find_map(|p| (url.len() >= p.len() && url[..p.len()].eq_ignore_ascii_case(p)).then(|| &url[p.len()..]));
    let Some(rest) = rest else { return String::new() };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit('@').next().unwrap_or(host);
    let host = host.split(':').next().unwrap_or(host);
    host.strip_prefix("www.").unwrap_or(host).to_string()
}

/// `RemoveQueryString`.
pub fn remove_query(url: &str) -> &str {
    url.split('?').next().unwrap_or(url)
}

/// The query string of a URL as pairs (`ParseQueryString`).
pub fn parse_query(url: &str) -> Vec<(String, String)> {
    let Some((_, query)) = url.split_once('?') else { return Vec::new() };
    query
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|p| match p.split_once('=') {
            Some((k, v)) => (url_decode(k), url_decode(v)),
            None => (url_decode(p), String::new()),
        })
        .collect()
}

pub fn url_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                match std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()).ok_or(()) {
                    Ok(b) => {
                        out.push(b);
                        i += 3;
                        continue;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `JSONEncode`: a string escaped for inside JSON quotes.
pub fn json_encode(text: &str) -> String {
    let quoted = serde_json::to_string(text).unwrap_or_default();
    quoted[1..quoted.len() - 1].to_string()
}

/// `SecurityElement.Escape`.
pub fn xml_encode(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoding() {
        assert_eq!(url_encode("a b/ü", false), "a%20b%2F%C3%BC");
        assert_eq!(url_encode("a/b", true), "a/b");
        assert_eq!(form_encode("a b/c"), "a+b%2fc");
        assert_eq!(with_query("https://x.com/a", &[("k".into(), "v w".into()), ("f".into(), String::new())]), "https://x.com/a?k=v+w&f");
        assert_eq!(host_name("https://www.example.com:8080/path?q"), "example.com");
        assert_eq!(combine("https://a.com/", "/b.png"), "https://a.com/b.png");
        assert_eq!(url_decode("a%20b+c"), "a b c");
        assert_eq!(parse_query("https://x/y?a=1&b"), vec![("a".into(), "1".into()), ("b".into(), String::new())]);
        assert_eq!(json_encode("a\"b"), "a\\\"b");
    }
}
