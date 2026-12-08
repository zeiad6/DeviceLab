//! Lenient accessors for probe JSON.
//!
//! Platform probes disagree on types. WMI serialises 64-bit sizes as strings
//! on older PowerShell builds, `system_profiler` emits numbers inside strings,
//! and both collapse a single-element array to a scalar. These helpers accept
//! every shape the probes are known to produce and return `None` for anything
//! else; a caller can therefore treat a missing value as unknown without
//! risking a wrong number.

use serde_json::Value;

/// A field as a list. A scalar becomes a one-element list, `null` or a missing
/// key becomes an empty list.
#[must_use]
pub fn array<'a>(value: &'a Value, key: &str) -> Vec<&'a Value> {
    match value.get(key) {
        Some(Value::Array(items)) => items.iter().filter(|item| !item.is_null()).collect(),
        Some(Value::Null) | None => Vec::new(),
        Some(other) => vec![other],
    }
}

/// A non-empty string. Numbers and booleans are rendered as text, which is how
/// `ConvertTo-Json` represents values that were typed as strings upstream.
#[must_use]
pub fn text(value: &Value, key: &str) -> Option<String> {
    match value.get(key)? {
        Value::String(text) => {
            let trimmed = text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        }
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}

/// A floating-point number, also accepted from a numeric string.
#[must_use]
pub fn number(value: &Value, key: &str) -> Option<f64> {
    match value.get(key)? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse::<f64>().ok(),
        _ => None,
    }
}

/// A non-negative integer.
#[must_use]
pub fn unsigned(value: &Value, key: &str) -> Option<u64> {
    number(value, key)
        .filter(|number| *number >= 0.0)
        .map(|number| number.round() as u64)
}

/// A signed integer.
#[must_use]
pub fn integer(value: &Value, key: &str) -> Option<i64> {
    number(value, key).map(|number| number.round() as i64)
}

/// A boolean from `true`/`false`, `0`/`1` or `"yes"`/`"no"`.
#[must_use]
pub fn boolean(value: &Value, key: &str) -> Option<bool> {
    match value.get(key)? {
        Value::Bool(flag) => Some(*flag),
        Value::Number(number) => Some(number.as_i64()? != 0),
        Value::String(text) => match text.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => Some(true),
            "false" | "0" | "no" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// A list of integers, accepted from numbers or numeric strings.
#[must_use]
pub fn integers(value: &Value, key: &str) -> Vec<i64> {
    array(value, key)
        .iter()
        .filter_map(|item| match item {
            Value::Number(number) => number.as_i64(),
            Value::String(text) => text.trim().parse().ok(),
            _ => None,
        })
        .collect()
}

/// Parse a byte count written as `16 GB`, `512 MB` or `1.5 TB`.
///
/// Units are binary (1 GB = 1024³ bytes). That is how `system_profiler` prints
/// memory and video memory; storage sizes are read from explicit byte fields
/// instead of this helper.
#[must_use]
pub fn byte_size(text: &str) -> Option<u64> {
    let cleaned = text.trim().replace(',', "");
    let (number, unit) = cleaned
        .split_once(char::is_whitespace)
        .map_or((cleaned.as_str(), ""), |(number, unit)| (number, unit));
    let number: f64 = number.parse().ok()?;
    let multiplier = match unit.trim().to_ascii_lowercase().as_str() {
        "" | "b" | "bytes" => 1.0,
        "kb" | "kib" => 1024.0,
        "mb" | "mib" => 1024.0 * 1024.0,
        "gb" | "gib" => 1024.0 * 1024.0 * 1024.0,
        "tb" | "tib" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    (number > 0.0).then(|| (number * multiplier).round() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn arrays_accept_scalars_and_ignore_null() {
        assert_eq!(array(&json!({"items": [1, 2]}), "items").len(), 2);
        assert_eq!(array(&json!({"items": 7}), "items").len(), 1);
        assert!(array(&json!({"items": null}), "items").is_empty());
        assert!(array(&json!({}), "items").is_empty());
    }

    #[test]
    fn numbers_accept_numeric_strings() {
        assert_eq!(unsigned(&json!({"size": "1024"}), "size"), Some(1024));
        assert_eq!(number(&json!({"speed": "2.5"}), "speed"), Some(2.5));
        assert_eq!(unsigned(&json!({"size": -4}), "size"), None);
        assert_eq!(integer(&json!({"delta": -4}), "delta"), Some(-4));
    }

    #[test]
    fn booleans_accept_the_shapes_probes_emit() {
        for (value, expected) in [
            (json!(true), Some(true)),
            (json!("Yes"), Some(true)),
            (json!("FALSE"), Some(false)),
            (json!(1), Some(true)),
            (json!(0), Some(false)),
        ] {
            assert_eq!(boolean(&json!({ "flag": value }), "flag"), expected);
        }
        assert_eq!(boolean(&json!({"flag": "maybe"}), "flag"), None);
    }

    #[test]
    fn byte_sizes_use_binary_units() {
        assert_eq!(byte_size("16 GB"), Some(17_179_869_184));
        assert_eq!(byte_size("512 MB"), Some(536_870_912));
        assert_eq!(byte_size("1.5 TB"), Some(1_649_267_441_664));
        assert_eq!(byte_size("1024"), Some(1024));
        assert_eq!(byte_size("many"), None);
    }
}
