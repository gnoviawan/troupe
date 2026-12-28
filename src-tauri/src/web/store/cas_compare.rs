//! The `expected` value of a `shared/cas` write against the stored one.
//!
//! Clients hold JSON numbers in different shapes: a JavaScript client parses
//! `1797780454787.0` to the number `1797780454787` and sends it back as an
//! integer, while a Rust client may keep it as a float. Both are the same JSON
//! number, so the compare treats numbers by value, not by their `serde_json`
//! representation. Everything else compares exactly (object key order never
//! matters for a `serde_json::Map`).

use serde_json::{Number, Value};

/// Whether `stored` and `expected` hold the same JSON value, numbers compared by value.
pub(super) fn same_json(stored: &Value, expected: &Value) -> bool {
    match (stored, expected) {
        (Value::Number(a), Value::Number(b)) => same_number(a, b),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_json(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, a)| b.get(key).is_some_and(|b| same_json(a, b)))
        }
        _ => stored == expected,
    }
}

/// Two integers compare exactly (no rounding past 2^53); otherwise by their `f64` value, so
/// `5` and `5.0` match and `5` and `5.5` do not.
fn same_number(a: &Number, b: &Number) -> bool {
    if let (Some(a), Some(b)) = (a.as_i64(), b.as_i64()) {
        return a == b;
    }
    if let (Some(a), Some(b)) = (a.as_u64(), b.as_u64()) {
        return a == b;
    }
    match (a.as_f64(), b.as_f64()) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}
