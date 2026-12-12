//! The pasted-code fallback of OAuth sign-in, for providers whose registered redirect URI cannot be a loopback
//! address: the provider shows a code (or PIN) after approval and the user pastes it into the app.

use crate::url;

/// Longest code or PIN accepted. Real codes are a few dozen to a few hundred characters.
pub const MAX_PASTED_CODE: usize = 2048;

/// Turns what the user pasted into the authorization code or PIN.
///
/// Accepts the bare code, or the whole address of the page the provider redirected to (`...?code=...`), because
/// users copy either. Surrounding whitespace is dropped. Rejects empty input, anything over [`MAX_PASTED_CODE`],
/// inner whitespace or control characters, and a pasted address with an `error` or a repeated `code`.
pub fn normalize_pasted_code(input: &str) -> Result<String, String> {
    let text = input.trim();
    if text.is_empty() {
        return Err("Paste the code the provider showed.".into());
    }
    if text.len() > MAX_PASTED_CODE {
        return Err("That text is too long to be a sign-in code.".into());
    }
    let candidate = if text.contains("://") || text.contains('?') {
        // `?code=` may be followed by a `#fragment`; the query ends at it.
        let no_fragment = text.split('#').next().unwrap_or(text);
        let query = url::parse_query(no_fragment);
        if query.iter().any(|(k, _)| k == "error") {
            return Err("The provider reported an error instead of a code.".into());
        }
        let mut codes = query.iter().filter(|(k, _)| k == "code");
        let first = codes.next().map(|(_, v)| v.clone());
        if codes.next().is_some() {
            return Err("That address has more than one code.".into());
        }
        first.ok_or_else(|| "That address has no code in it.".to_string())?
    } else {
        text.to_string()
    };
    if candidate.is_empty() || candidate.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("That does not look like a sign-in code.".into());
    }
    Ok(candidate)
}

/// Turns what the user pasted into an OAuth 1.0a verifier or PIN.
///
/// Accepts the bare verifier, or the whole callback address (`...?oauth_token=...&oauth_verifier=...`).
/// Rejects empty input, anything over [`MAX_PASTED_CODE`], inner whitespace or control characters, and a pasted
/// address with an `error` or a repeated `oauth_verifier`.
pub fn normalize_pasted_verifier(input: &str) -> Result<String, String> {
    let text = input.trim();
    if text.is_empty() {
        return Err("Paste the verification code the provider showed.".into());
    }
    if text.len() > MAX_PASTED_CODE {
        return Err("That text is too long to be a verification code.".into());
    }
    let candidate = if text.contains("://") || text.contains('?') {
        let no_fragment = text.split('#').next().unwrap_or(text);
        let query = url::parse_query(no_fragment);
        if query.iter().any(|(k, _)| k == "error") {
            return Err("The provider reported an error instead of a verification code.".into());
        }
        let mut verifiers = query.iter().filter(|(k, _)| k == "oauth_verifier");
        let first = verifiers.next().map(|(_, v)| v.clone());
        if verifiers.next().is_some() {
            return Err("That address has more than one verification code.".into());
        }
        first.ok_or_else(|| "That address has no verification code in it.".to_string())?
    } else {
        text.to_string()
    };
    if candidate.is_empty() || candidate.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("That does not look like a verification code.".into());
    }
    Ok(candidate)
}
