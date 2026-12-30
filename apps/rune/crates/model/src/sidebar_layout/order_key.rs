//! Fractional order keys of the Rail's shared layout. Port of
//! `src/renderer/lib/sidebar-layout/order-key.ts`: a key is a string over the
//! base-62 digits below, read as a fraction and compared byte by byte (the
//! digits are in ASCII order). No key ends in `0`, so there is always room
//! between two keys and above the smallest one.

pub const DIGITS: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
const BASE: u64 = 62;

fn digit(byte: u8) -> usize {
    DIGITS.iter().position(|d| *d == byte).expect("a key digit")
}

/// A valid key: base-62 digits, at least one, not ending in `0`.
#[must_use]
pub fn is_order_key(key: &str) -> bool {
    !key.is_empty() && !key.ends_with('0') && key.bytes().all(|b| DIGITS.contains(&b))
}

/// `a` and `b` are digit strings with `a < b` (empty `a` is 0, `None` is 1). A loop, not
/// recursion: a key's length has no bound, so a long run of shared or leading `z` digits must
/// not grow the stack.
fn midpoint(mut a: &[u8], mut b: Option<&[u8]>) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        if let Some(upper) = b {
            let mut shared = 0;
            while upper.get(shared).is_some_and(|&d| a.get(shared).copied().unwrap_or(b'0') == d) {
                shared += 1;
            }
            out.extend_from_slice(&upper[..shared]);
            a = a.get(shared..).unwrap_or(&[]);
            b = Some(&upper[shared..]);
        }
        let low = a.first().map_or(0, |&d| digit(d));
        let high = b.map_or(DIGITS.len(), |b| digit(b[0]));
        if high - low > 1 {
            // `Math.round` of the half: round half up.
            out.push(DIGITS[(low + high).div_ceil(2)]);
            return out;
        }
        if let Some(upper) = b.filter(|b| b.len() > 1) {
            out.push(upper[0]);
            return out;
        }
        out.push(DIGITS[low]);
        a = a.get(1..).unwrap_or(&[]);
        b = None;
    }
}

/// A key that sorts after `lower` and before `upper`; `None` is the open end.
/// `None` when a bound is not a key or `lower >= upper` (TS `keyBetween` throws).
#[must_use]
pub fn key_between(lower: Option<&str>, upper: Option<&str>) -> Option<String> {
    if lower.is_some_and(|k| !is_order_key(k)) || upper.is_some_and(|k| !is_order_key(k)) {
        return None;
    }
    if let (Some(lower), Some(upper)) = (lower, upper)
        && lower >= upper
    {
        return None;
    }
    let key = midpoint(lower.unwrap_or("").as_bytes(), upper.map(str::as_bytes));
    Some(String::from_utf8(key).expect("ASCII digits"))
}

/// `key_between` for bounds the layout already holds (valid and ordered).
pub(crate) fn between(lower: Option<&str>, upper: Option<&str>) -> String {
    key_between(lower, upper).expect("ordered layout keys")
}

fn fixed_width(mut value: u64, width: usize) -> String {
    let mut out = vec![b'0'; width];
    for slot in out.iter_mut().rev() {
        *slot = DIGITS[(value % BASE) as usize];
        value /= BASE;
    }
    String::from_utf8(out).expect("ASCII digits")
}

/// `count` keys in ascending order, spread evenly and as short as possible.
#[must_use]
pub fn spread_keys(count: usize) -> Vec<String> {
    let mut width = 1u32;
    while u128::from(BASE).pow(width) <= count as u128 {
        width += 1;
    }
    let span = u128::from(BASE).pow(width);
    (1..=count as u128)
        .map(|index| {
            let value = u64::try_from(index * span / (count as u128 + 1)).expect("fits");
            fixed_width(value, width as usize).trim_end_matches('0').to_string()
        })
        .collect()
}

const IMPLIED_WIDTH: usize = 8;
/// 62^8 - 1 ms is past the year 8000.
const IMPLIED_MAX: u64 = 62u64.pow(8) - 1;

/// The key of a chat nobody placed: newer activity sorts first. The trailing
/// `V` keeps the key valid with room on both sides.
#[must_use]
pub fn implied_key(activity_ms: f64) -> String {
    let clamped = activity_ms.floor().clamp(0.0, IMPLIED_MAX as f64);
    // In range and integral: the cast is exact.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let ms = clamped as u64;
    format!("{}V", fixed_width(IMPLIED_MAX - ms, IMPLIED_WIDTH))
}
