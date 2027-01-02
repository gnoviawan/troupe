//! The `at` of a `set_*_resume` payload.

use serde::{Deserialize, Deserializer};
use serde_json::Number;

/// Epoch milliseconds or `null`. Older Rune clients send the time as a float
/// (`2000000000000.0`), so a whole-number float is taken too.
pub(super) fn deserialize<'de, D: Deserializer<'de>>(input: D) -> Result<Option<u64>, D::Error> {
    let Some(at) = Option::<Number>::deserialize(input)? else {
        return Ok(None);
    };
    if let Some(at) = at.as_u64() {
        return Ok(Some(at));
    }
    match at.as_f64() {
        // `u64::MAX as f64` rounds up to 2^64, which does not fit.
        Some(float)
            if at.is_f64() && float >= 0.0 && float.fract() == 0.0 && float < u64::MAX as f64 =>
        {
            Ok(Some(float as u64))
        }
        _ => Err(serde::de::Error::custom(format!(
            "invalid value: {at}, expected whole epoch milliseconds"
        ))),
    }
}
