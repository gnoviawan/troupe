//! The cost an agent reported for a session (`SessionUsage.cost`): `isMeaningfulReportedCost`
//! and `formatReportedCost` from `context-usage-utils.ts`.
//!
//! React formats with `Intl.NumberFormat(undefined, { style: 'currency', currency,
//! maximumFractionDigits: 4 })`. Rune has no ICU, so this is the `en-US` result: the
//! currency's symbol (or its code and a no-break space when `en-US` has no symbol), grouped
//! thousands, at least the currency's own minor digits and at most four. A code `Intl`
//! rejects (not three ASCII letters) falls back to `"{amount} {currency}"`, as React's
//! `catch` does.

use crate::acp::types::UsageCost;

/// `isMeaningfulReportedCost`: a finite amount above zero with a currency.
pub fn is_meaningful(cost: Option<&UsageCost>) -> bool {
    cost.is_some_and(|c| c.amount.is_finite() && c.amount > 0.0 && !c.currency.is_empty())
}

/// The card's "Reported cost" value, when the report is meaningful.
pub fn reported(cost: Option<&UsageCost>) -> Option<String> {
    is_meaningful(cost).then(|| cost.map(|c| format(c.amount, &c.currency))).flatten()
}

/// `en-US` currency symbols (`Intl` `currencyDisplay: 'symbol'`).
fn symbol(code: &str) -> Option<&'static str> {
    Some(match code {
        "USD" => "$",
        "EUR" => "€",
        "GBP" => "£",
        "JPY" => "¥",
        "CNY" => "CN¥",
        "INR" => "₹",
        "KRW" => "₩",
        "CAD" => "CA$",
        "AUD" => "A$",
        "NZD" => "NZ$",
        "HKD" => "HK$",
        "MXN" => "MX$",
        "BRL" => "R$",
        "ILS" => "₪",
        "VND" => "₫",
        "TWD" => "NT$",
        "PHP" => "₱",
        "XCD" => "EC$",
        // Symbols Intl sets apart from the number with a no-break space.
        "XAF" => "FCFA\u{a0}",
        "XOF" => "F\u{202f}CFA\u{a0}",
        "XPF" => "CFPF\u{a0}",
        _ => return None,
    })
}

/// The currency's fraction digits as `Intl.NumberFormat` gives them (Chromium's CLDR data),
/// which it uses as the minimum.
fn minor_digits(code: &str) -> usize {
    match code {
        "AFN" | "ALL" | "BIF" | "CLP" | "COP" | "DJF" | "GNF" | "HUF" | "IDR" | "IQD" | "IRR" | "ISK" | "JPY" | "KMF" | "KPW" | "KRW" | "LAK" | "LBP" | "MGA" | "MMK" | "PKR" | "PYG" | "RSD" | "RWF" | "SLL" | "SOS" | "SYP" | "UGX" | "UYI" | "VND" | "VUV" | "XAF" | "XOF" | "XPF" | "YER" => 0,
        "BHD" | "JOD" | "KWD" | "LYD" | "OMR" | "TND" => 3,
        "CLF" | "UYW" => 4,
        _ => 2,
    }
}

/// `formatReportedCost(amount, currency)`.
pub fn format(amount: f64, currency: &str) -> String {
    if currency.len() != 3 || !currency.bytes().all(|b| b.is_ascii_alphabetic()) || !amount.is_finite() {
        return format!("{} {currency}", js_number(amount));
    }
    let code = currency.to_ascii_uppercase();
    let min = minor_digits(&code).min(4);
    let number = grouped(amount.abs(), min, 4);
    let sign = if amount < 0.0 && number.bytes().any(|b| b.is_ascii_digit() && b != b'0') { "-" } else { "" };
    match symbol(&code) {
        Some(s) => format!("{sign}{s}{number}"),
        None => format!("{sign}{code}\u{a0}{number}"),
    }
}

/// `String(n)` for a number.
fn js_number(n: f64) -> String {
    if n.is_nan() {
        "NaN".to_owned()
    } else if n.is_infinite() {
        if n > 0.0 { "Infinity" } else { "-Infinity" }.to_owned()
    } else if n == 0.0 {
        "0".to_owned()
    } else {
        // `Number.prototype.toString`: the shortest round-trip digits, written plainly for a
        // decimal exponent in -6..21 and in exponent form outside it (`1e-7`, `1e+21`).
        let sci = format!("{:e}", n.abs());
        let (mantissa, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
        let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
        let k = digits.len() as i32;
        let point = exp.parse::<i32>().unwrap_or(0) + 1;
        let sign = if n < 0.0 { "-" } else { "" };
        let body = if (k..=21).contains(&point) {
            format!("{digits}{}", "0".repeat((point - k) as usize))
        } else if (1..=21).contains(&point) {
            format!("{}.{}", &digits[..point as usize], &digits[point as usize..])
        } else if (-5..=0).contains(&point) {
            format!("0.{}{digits}", "0".repeat((-point) as usize))
        } else {
            let e = point - 1;
            let rest = if k > 1 { format!(".{}", &digits[1..]) } else { String::new() };
            format!("{}{rest}e{}{}", &digits[..1], if e < 0 { "-" } else { "+" }, e.abs())
        };
        format!("{sign}{body}")
    }
}

/// `amount` rounded half away from zero to `max` digits, trailing zeros trimmed down to `min`,
/// with comma thousands. Like `Intl.NumberFormat`, it rounds the number's shortest decimal
/// form (`0.00015` is `0.0002`), never the binary product `amount * 10^max`, which can land
/// just under a tie.
fn grouped(amount: f64, min: usize, max: usize) -> String {
    // Rust prints an `f64` in its shortest round-trip decimal form, with no exponent.
    let shortest = format!("{}", amount.abs());
    let (whole, frac) = shortest.split_once('.').unwrap_or((&shortest, ""));
    let mut digits: Vec<u8> = whole.bytes().chain(frac.bytes().chain(std::iter::repeat(b'0')).take(max)).map(|b| b - b'0').collect();
    if frac.as_bytes().get(max).is_some_and(|d| *d >= b'5') {
        // Carry the round-up through the kept digits, growing a digit on overflow (9.99995).
        let mut i = digits.len();
        loop {
            if i == 0 {
                digits.insert(0, 1);
                break;
            }
            i -= 1;
            if digits[i] == 9 {
                digits[i] = 0;
            } else {
                digits[i] += 1;
                break;
            }
        }
    }
    let split = digits.len() - max;
    let whole: String = digits[..split].iter().map(|d| char::from(b'0' + d)).collect();
    let whole = whole.trim_start_matches('0');
    let whole = if whole.is_empty() { "0" } else { whole };
    let mut frac: String = digits[split..].iter().map(|d| char::from(b'0' + d)).collect();
    while frac.len() > min && frac.ends_with('0') {
        frac.pop();
    }
    let mut out = String::new();
    for (n, ch) in whole.chars().enumerate() {
        if n > 0 && (whole.len() - n) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if !frac.is_empty() {
        out.push('.');
        out.push_str(&frac);
    }
    out
}

#[cfg(test)]
#[path = "reported_cost_tests.rs"]
mod tests;
