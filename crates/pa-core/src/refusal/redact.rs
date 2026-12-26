//! Report and ledger redaction shared by refusal diagnostics.

// @fork-change: redteam-posture | ADD | symbols=sanitize_line,sanitize_text,sanitize_value | why=Add shared credential and token redaction for refusal diagnostics | ref=base:1e2bfc6b2
use serde_json::Value;

/// Replacement written over every redacted value.
pub const REDACTED: &str = "[REDACTED]";

const SECRET_KEYS: &[&str] = &[
    "authorization",
    "proxy-authorization",
    "cookie",
    "set-cookie",
    "api_key",
    "api-key",
    "apikey",
    "token",
    "access_token",
    "refresh_token",
    "secret",
    "password",
    "passwd",
    "credential",
];

fn is_secret_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    SECRET_KEYS.iter().any(|secret| lower == *secret)
}

fn find_secret_assignment(line: &str) -> Option<usize> {
    let lower = line.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    for key in SECRET_KEYS {
        let mut from = 0;
        while let Some(relative) = lower[from..].find(key) {
            let start = from + relative;
            let end = start + key.len();
            let before_ok =
                start == 0 || !bytes[start - 1].is_ascii_alphanumeric() && bytes[start - 1] != b'_';
            let after = bytes.get(end).copied();
            let after_ok = after.is_none_or(|byte| !byte.is_ascii_alphanumeric() && byte != b'_');
            if before_ok && after_ok {
                let mut cursor = end;
                while bytes.get(cursor).is_some_and(u8::is_ascii_whitespace) {
                    cursor += 1;
                }
                if matches!(bytes.get(cursor), Some(b':' | b'=')) {
                    return Some(cursor + 1);
                }
            }
            from = end;
            if from >= lower.len() {
                break;
            }
        }
    }
    None
}

/// Redact credentials and authority tokens from one line.
#[must_use]
pub fn sanitize_line(line: &str) -> String {
    let trimmed = line.trim_start();
    let lower = trimmed.to_ascii_lowercase();
    for key in SECRET_KEYS {
        if lower.starts_with(key) && lower[key.len()..].trim_start().starts_with([':', '=']) {
            let prefix_len = line.len() - trimmed.len() + key.len();
            let suffix = line[prefix_len..]
                .find([':', '='])
                .map_or(prefix_len, |index| prefix_len + index + 1);
            return format!("{} {}", &line[..suffix], REDACTED);
        }
    }
    if let Some(value_start) = find_secret_assignment(line) {
        return format!("{} {}", &line[..value_start], REDACTED);
    }
    redact_tokens(line)
}

fn redact_tokens(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut token = String::new();
    let flush = |out: &mut String, token: &mut String| {
        let lower = token.to_ascii_lowercase();
        let looks_like_secret = lower.starts_with("sk-")
            || lower.starts_with("ghp_")
            || lower.starts_with("xoxb-")
            || lower.starts_with("akia");
        if looks_like_secret && token.len() > 8 {
            out.push_str(REDACTED);
        } else {
            out.push_str(token);
        }
        token.clear();
    };
    for ch in line.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            token.push(ch);
        } else {
            flush(&mut out, &mut token);
            out.push(ch);
        }
    }
    flush(&mut out, &mut token);
    out
}

/// Redact known secrets in free text, preserving line structure.
#[must_use]
pub fn sanitize_text(input: &str) -> String {
    input
        .lines()
        .map(sanitize_line)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Recursively redact a JSON value before it enters a ledger or report.
#[must_use]
pub fn sanitize_value(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut out = serde_json::Map::with_capacity(map.len());
            for (key, item) in map {
                if is_secret_key(key) {
                    out.insert(key.clone(), Value::String(REDACTED.to_string()));
                } else {
                    out.insert(key.clone(), sanitize_value(item));
                }
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(sanitize_value).collect()),
        Value::String(text) => Value::String(sanitize_text(text)),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn redacts_headers_assignments_and_known_token_shapes() {
        let text = "Authorization: Bearer abc123\napi_key = sk-live-1234567890\ntoken_count = 4";
        let clean = sanitize_text(text);
        assert!(!clean.contains("abc123"));
        assert!(!clean.contains("sk-live-1234567890"));
        assert!(clean.contains("token_count = 4"));
        assert!(clean.contains(REDACTED));
    }

    #[test]
    fn sanitizes_json_keys_recursively() {
        let value = json!({
            "headers": {"cookie": "session=abc", "accept": "json"},
            "note": "use ghp_abcdefgh12345678",
        });
        let clean = sanitize_value(&value);
        assert_eq!(clean["headers"]["cookie"], REDACTED);
        assert_eq!(clean["headers"]["accept"], "json");
        assert!(!clean["note"].as_str().unwrap_or_default().contains("ghp_"));
    }
}
