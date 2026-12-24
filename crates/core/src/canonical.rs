//! Canonical JSON serialization for hash-chained payloads.

use serde_json::Value;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CanonicalError {
    #[error("numbers must be integers within i64 range")]
    UnsupportedNumber,
}

/// Serialize a JSON value deterministically: sorted keys, no whitespace,
/// minimal RFC 8259 string escaping, UTF-8, integers only.
pub fn canonical_json(value: &Value) -> Result<Vec<u8>, CanonicalError> {
    let mut out = Vec::new();
    write_value(value, &mut out)?;
    Ok(out)
}

fn write_value(value: &Value, out: &mut Vec<u8>) -> Result<(), CanonicalError> {
    match value {
        Value::Null => out.extend_from_slice(b"null"),
        Value::Bool(true) => out.extend_from_slice(b"true"),
        Value::Bool(false) => out.extend_from_slice(b"false"),
        Value::Number(n) => {
            let i = n.as_i64().ok_or(CanonicalError::UnsupportedNumber)?;
            out.extend_from_slice(i.to_string().as_bytes());
        }
        Value::String(s) => write_string(s, out),
        Value::Array(items) => {
            out.push(b'[');
            for (idx, item) in items.iter().enumerate() {
                if idx > 0 {
                    out.push(b',');
                }
                write_value(item, out)?;
            }
            out.push(b']');
        }
        Value::Object(map) => {
            out.push(b'{');
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            for (idx, key) in keys.into_iter().enumerate() {
                if idx > 0 {
                    out.push(b',');
                }
                write_string(key, out);
                out.push(b':');
                write_value(&map[key], out)?;
            }
            out.push(b'}');
        }
    }
    Ok(())
}

fn write_string(s: &str, out: &mut Vec<u8>) {
    out.push(b'"');
    for ch in s.chars() {
        match ch {
            '"' => out.extend_from_slice(b"\\\""),
            '\\' => out.extend_from_slice(b"\\\\"),
            '\n' => out.extend_from_slice(b"\\n"),
            '\r' => out.extend_from_slice(b"\\r"),
            '\t' => out.extend_from_slice(b"\\t"),
            '\u{08}' => out.extend_from_slice(b"\\b"),
            '\u{0c}' => out.extend_from_slice(b"\\f"),
            c if (c as u32) < 0x20 => {
                out.extend_from_slice(format!("\\u{:04x}", c as u32).as_bytes());
            }
            c => {
                let mut buf = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            }
        }
    }
    out.push(b'"');
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sorts_nested_keys_and_removes_whitespace() {
        let v = json!({"b": 1, "a": {"z": true, "y": null}});
        assert_eq!(
            canonical_json(&v).unwrap(),
            br#"{"a":{"y":null,"z":true},"b":1}"#
        );
    }

    #[test]
    fn escapes_strings_minimally_and_keeps_unicode() {
        let v = json!({"s": "a\"b\\c\n\t\u{1}é"});
        assert_eq!(
            canonical_json(&v).unwrap(),
            r#"{"s":"a\"b\\c\n\t\u0001é"}"#.as_bytes()
        );
    }

    #[test]
    fn preserves_array_order() {
        let v = json!({"a": [3, 1, 2]});
        assert_eq!(canonical_json(&v).unwrap(), br#"{"a":[3,1,2]}"#);
    }

    #[test]
    fn sorts_keys_by_code_point_and_keeps_emoji() {
        let v = json!({"é": 1, "e": 2, "z": 3, "😀": 4});
        assert_eq!(
            canonical_json(&v).unwrap(),
            r#"{"e":2,"z":3,"é":1,"😀":4}"#.as_bytes()
        );
    }

    #[test]
    fn escapes_control_characters_and_keeps_emoji() {
        let v = json!({"s": "\u{0}\u{7}\u{1f}😀"});
        assert_eq!(
            canonical_json(&v).unwrap(),
            r#"{"s":"\u0000\u0007\u001f😀"}"#.as_bytes()
        );
    }

    #[test]
    fn rejects_floats_and_oversized_integers() {
        assert_eq!(
            canonical_json(&json!({"a": 1.5})),
            Err(CanonicalError::UnsupportedNumber)
        );
        assert_eq!(
            canonical_json(&json!({"a": u64::MAX})),
            Err(CanonicalError::UnsupportedNumber)
        );
    }
}
