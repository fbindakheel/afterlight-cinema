//! Limits for JSON RPC arguments after decoding. HTTP callers also cap the bytes before decoding.
use serde_json::Value;

pub const MAX_REQUEST_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_SIGN_IN_BYTES: usize = 16 * 1024;
const MAX_DEPTH: usize = 32;
const MAX_ITEMS: usize = 8192;
const MAX_VALUES: usize = 65_536;

pub fn valid_method(method: &str) -> bool {
    !method.is_empty()
        && method.len() <= 80
        && method
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'))
}

/// Bound allocation-driving JSON syntax before Serde creates any collections. Serde
/// still checks syntax, UTF-8 and numeric types, and decoded values are checked below.
pub fn parse_params(bytes: &[u8], max_bytes: usize) -> Option<Value> {
    if bytes.len() > max_bytes {
        return None;
    }
    let (mut quoted, mut escaped) = (false, false);
    let (mut depth, mut tokens) = (0usize, MAX_VALUES * 2);
    for &byte in bytes {
        if escaped {
            escaped = false;
        } else if quoted {
            match byte {
                b'\\' => escaped = true,
                b'"' => quoted = false,
                _ => {}
            }
        } else {
            match byte {
                b'"' => quoted = true,
                b'[' | b'{' => {
                    depth += 1;
                    if depth > MAX_DEPTH {
                        return None;
                    }
                    tokens = tokens.checked_sub(1)?;
                }
                b']' | b'}' => depth = depth.checked_sub(1)?,
                b',' | b':' => tokens = tokens.checked_sub(1)?,
                _ => {}
            }
        }
    }
    let value = serde_json::from_slice(bytes).ok()?;
    valid_params(&value, max_bytes).then_some(value)
}

pub fn valid_params(value: &Value, max_bytes: usize) -> bool {
    fn visit(value: &Value, depth: usize, values: &mut usize, text: &mut usize) -> Option<()> {
        if depth > MAX_DEPTH {
            return None;
        }
        *values = values.checked_sub(1)?;
        match value {
            Value::String(s) => *text = text.checked_sub(s.len())?,
            Value::Array(items) if items.len() <= MAX_ITEMS => {
                for item in items {
                    visit(item, depth + 1, values, text)?;
                }
            }
            Value::Object(fields) if fields.len() <= MAX_ITEMS => {
                for (key, item) in fields {
                    *text = text.checked_sub(key.len())?;
                    visit(item, depth + 1, values, text)?;
                }
            }
            Value::Array(_) | Value::Object(_) => return None,
            _ => {}
        }
        Some(())
    }

    // Null is used by callers that omit arguments. Serde also accepts arrays as positional
    // struct arguments, but the RPC contract only defines named fields.
    let (mut values, mut text) = (MAX_VALUES, max_bytes);
    (value.is_object() || value.is_null()) && visit(value, 0, &mut values, &mut text).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn bounds_depth_width_total_nodes_and_text() {
        assert!(valid_params(&json!({"field":["ok", 123]}), 7));
        assert!(!valid_params(&json!({"field":["ok", 123]}), 6));
        assert!(!valid_params(&json!(["positional"]), MAX_REQUEST_BYTES));

        let list = |n| Value::Array(vec![Value::Null; n]);
        assert!(valid_params(&json!({"list":list(MAX_ITEMS)}), MAX_REQUEST_BYTES));
        assert!(!valid_params(&json!({"list":list(MAX_ITEMS + 1)}), MAX_REQUEST_BYTES));
        let wide = (0..8).map(|_| list(MAX_ITEMS)).collect::<Vec<_>>();
        assert!(!valid_params(&json!({"wide":wide}), MAX_REQUEST_BYTES));

        let nested = (0..MAX_DEPTH - 1).fold(Value::Null, |inner, _| Value::Array(vec![inner]));
        assert!(valid_params(&json!({"nested":nested}), MAX_REQUEST_BYTES));
        assert!(!valid_params(&json!({"nested":[nested]}), MAX_REQUEST_BYTES));
    }

    #[test]
    fn parse_rejects_malformed_and_over_budget_before_dispatch() {
        let parse = |s: &str| parse_params(s.as_bytes(), MAX_REQUEST_BYTES);
        let escaped = json!({"value":"[{ ,: \\ \" }]"});
        assert_eq!(parse(&escaped.to_string()), Some(escaped));
        assert_eq!(parse(r#"{"i":1e999}"#), None);
        assert_eq!(parse(r#"{"password":"truncated"#), None);
        assert_eq!(parse(r#"{"p":[}"#), None);
        assert_eq!(parse(&format!("{{\"p\":{}0{}}}", "[".repeat(MAX_DEPTH), "]".repeat(MAX_DEPTH))), None);
        assert_eq!(parse(&format!("{{\"p\":[{}0]}}", "0,".repeat(MAX_VALUES * 2))), None);
        assert_eq!(parse_params(b"{}", 1), None);
    }
}
