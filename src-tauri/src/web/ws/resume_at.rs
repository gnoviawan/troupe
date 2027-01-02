//! The `at` of a `set_*_resume` request.

use serde::{Deserialize, Deserializer};
use serde_json::Number;

/// 2^64, the first float past `u64`.
const PAST_U64: f64 = 18_446_744_073_709_551_616.0;

/// Epoch milliseconds as an integer, or as a float without a fraction:
/// earlier Rune clients sent `2000000000000.0`. `null` stays `None`.
pub(super) fn deserialize<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<u64>, D::Error> {
    let Some(at) = Option::<Number>::deserialize(deserializer)? else {
        return Ok(None);
    };
    if let Some(at) = at.as_u64() {
        return Ok(Some(at));
    }
    match at.as_f64() {
        Some(float) if at.is_f64() && float.fract() == 0.0 && (0.0..PAST_U64).contains(&float) => {
            Ok(Some(float as u64))
        }
        _ => Err(serde::de::Error::custom(format!(
            "invalid value: {at}, expected a whole number of milliseconds"
        ))),
    }
}

#[cfg(test)]
#[path = "resume_at_tests.rs"]
mod tests;
