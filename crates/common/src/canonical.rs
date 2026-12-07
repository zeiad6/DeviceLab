//! Canonical JSON serialisation.
//!
//! Two builds of the same logical document must produce byte-identical JSON
//! before hashing, otherwise a report fingerprint would depend on hash-map
//! iteration order or field order. This writer sorts object keys and uses the
//! shortest round-trippable number representation from `serde_json`.

use serde::Serialize;
use serde_json::Value;

/// Serialise a value as canonical JSON: object keys sorted, no insignificant
/// whitespace, deterministic escaping.
pub fn canonical_json<T: Serialize>(value: &T) -> Result<String, serde_json::Error> {
    let value = serde_json::to_value(value)?;
    let mut out = String::new();
    write_value(&value, &mut out);
    Ok(out)
}

fn write_value(value: &Value, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
        Value::Number(number) => out.push_str(&number.to_string()),
        Value::String(text) => {
            // `to_string` on a string never fails for a borrowed &str.
            if let Ok(escaped) = serde_json::to_string(text) {
                out.push_str(&escaped);
            }
        }
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_value(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (index, key) in keys.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                if let Ok(escaped) = serde_json::to_string(key) {
                    out.push_str(&escaped);
                }
                out.push(':');
                if let Some(item) = map.get(*key) {
                    write_value(item, out);
                }
            }
            out.push('}');
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn object_keys_are_sorted() {
        let mut map = BTreeMap::new();
        map.insert("z", 1);
        map.insert("a", 2);
        assert_eq!(canonical_json(&map).unwrap(), r#"{"a":2,"z":1}"#);
    }

    #[test]
    fn nested_values_are_canonical() {
        let value = serde_json::json!({
            "b": [{"y": 1, "x": 2}],
            "a": null
        });
        assert_eq!(
            canonical_json(&value).unwrap(),
            r#"{"a":null,"b":[{"x":2,"y":1}]}"#
        );
    }

    #[test]
    fn strings_are_escaped_once() {
        let value = serde_json::json!({"quote": "a\"b\n"});
        assert_eq!(canonical_json(&value).unwrap(), r#"{"quote":"a\"b\n"}"#);
    }
}
