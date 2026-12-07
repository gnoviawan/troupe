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
        "XAF" => "FCFA",
        "XOF" => "F\u{202f}CFA",
        _ => return None,
    })
}

/// The currency's minor digits (ISO 4217), which `Intl` uses as the minimum.
fn minor_digits(code: &str) -> usize {
    match code {
        "JPY" | "KRW" | "VND" | "CLP" | "ISK" | "UGX" | "XAF" | "XOF" | "PYG" | "RWF" | "KMF" | "GNF" | "DJF" | "VUV" | "XPF" | "BIF" => 0,
        "BHD" | "IQD" | "JOD" | "KWD" | "LYD" | "OMR" | "TND" => 3,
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
    } else {
        crate::acp::js::string_of(serde_json::Number::from_f64(n).map(serde_json::Value::Number).as_ref())
    }
}

/// `amount` rounded half away from zero to `max` digits, trailing zeros trimmed down to `min`,
/// with comma thousands.
fn grouped(amount: f64, min: usize, max: usize) -> String {
    let scale = 10f64.powi(max as i32);
    let scaled = (amount * scale).round();
    let whole = (scaled / scale).trunc();
    let mut frac = format!("{:0width$}", (scaled - whole * scale) as u64, width = max);
    while frac.len() > min && frac.ends_with('0') {
        frac.pop();
    }
    let digits = format!("{whole:.0}");
    let mut out = String::new();
    for (n, ch) in digits.chars().enumerate() {
        if n > 0 && (digits.len() - n) % 3 == 0 {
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
