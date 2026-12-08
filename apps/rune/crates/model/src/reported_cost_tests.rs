use super::{format, is_meaningful, reported};
use crate::acp::types::UsageCost;

fn cost(amount: f64, currency: &str) -> UsageCost {
    UsageCost { amount, currency: currency.to_owned() }
}

/// Expected values are `new Intl.NumberFormat('en-US', { style: 'currency', currency,
/// maximumFractionDigits: 4 }).format(amount)`.
#[test]
fn formats_like_intl_en_us() {
    assert_eq!(format(1.5, "USD"), "$1.50");
    assert_eq!(format(0.012345, "USD"), "$0.0123");
    assert_eq!(format(0.00005, "USD"), "$0.0001");
    assert_eq!(format(1234.5, "USD"), "$1,234.50");
    assert_eq!(format(1234567.891, "usd"), "$1,234,567.891");
    assert_eq!(format(2.0, "EUR"), "€2.00");
    assert_eq!(format(0.42, "GBP"), "£0.42");
    assert_eq!(format(150.0, "JPY"), "¥150");
    assert_eq!(format(0.5, "JPY"), "¥0.5");
    assert_eq!(format(15000.0, "IDR"), "IDR\u{a0}15,000");
    assert_eq!(format(1.0, "KWD"), "KWD\u{a0}1.000");
}

/// Each code's fraction digits as Chromium's `Intl` gives them: four for the unit-of-account
/// funds, none for MGA, UYI and IQD, three for the dinars it keeps at three.
#[test]
fn fraction_digits_follow_chromium_intl() {
    assert_eq!(format(1.0, "CLF"), "CLF\u{a0}1.0000");
    assert_eq!(format(1.5, "UYW"), "UYW\u{a0}1.5000");
    assert_eq!(format(1.0, "MGA"), "MGA\u{a0}1");
    assert_eq!(format(1.25, "MGA"), "MGA\u{a0}1.25");
    assert_eq!(format(3.0, "UYI"), "UYI\u{a0}3");
    assert_eq!(format(1.0, "IQD"), "IQD\u{a0}1");
    assert_eq!(format(2.0, "HUF"), "HUF\u{a0}2");
    assert_eq!(format(1.0, "USD"), "$1.00", "two digits stay the default");
}

/// Intl rounds the decimal number, not `amount * 10000`: `0.00015 * 10000` is
/// `1.4999999999999998` in binary64, which would round down.
#[test]
fn a_tie_rounds_away_from_zero_on_the_decimal_value() {
    assert_eq!(format(0.00015, "USD"), "$0.0002");
    assert_eq!(format(0.00014999, "USD"), "$0.0001");
    assert_eq!(format(9.99995, "USD"), "$10.00", "the carry grows the whole part");
    assert_eq!(format(0.00004, "USD"), "$0.00");
    assert_eq!(format(-0.00015, "USD"), "-$0.0002");
}

#[test]
fn a_code_intl_rejects_falls_back_to_amount_and_code() {
    assert_eq!(format(1.5, "DOLLARS"), "1.5 DOLLARS");
    assert_eq!(format(2.0, "U$"), "2 U$");
}

#[test]
fn only_a_positive_finite_amount_with_a_currency_is_meaningful() {
    assert!(is_meaningful(Some(&cost(0.01, "USD"))));
    assert!(!is_meaningful(Some(&cost(0.0, "USD"))));
    assert!(!is_meaningful(Some(&cost(-1.0, "USD"))));
    assert!(!is_meaningful(Some(&cost(f64::NAN, "USD"))));
    assert!(!is_meaningful(Some(&cost(1.0, ""))));
    assert!(!is_meaningful(None));
    assert_eq!(reported(Some(&cost(0.25, "USD"))).as_deref(), Some("$0.25"));
    assert_eq!(reported(Some(&cost(0.0, "USD"))), None);
}

/// en-US symbols as Chromium's `Intl` prints them, with the no-break space the franc
/// symbols take before the number; a code with no symbol (XXX) keeps code, space, number.
#[test]
fn symbols_and_their_spacing_follow_chromium_intl() {
    assert_eq!(format(1.0, "XCD"), "EC$1.00");
    assert_eq!(format(1.0, "XAF"), "FCFA\u{a0}1");
    assert_eq!(format(1.0, "XOF"), "F\u{202f}CFA\u{a0}1");
    assert_eq!(format(1.0, "XPF"), "CFPF\u{a0}1");
    assert_eq!(format(1.0, "XXX"), "XXX\u{a0}1.00");
    assert_eq!(format(1.0, "USD"), "$1.00");
}

/// A code Intl rejects falls back to `${amount} ${currency}`, with JavaScript's number text.
#[test]
fn the_fallback_prints_the_amount_as_javascript_does() {
    assert_eq!(format(1e-7, "DOLLARS"), "1e-7 DOLLARS");
    assert_eq!(format(1.5, "DOLLARS"), "1.5 DOLLARS");
    assert_eq!(format(2.0, "U$"), "2 U$");
    assert_eq!(format(0.000001, "DOLLARS"), "0.000001 DOLLARS");
    assert_eq!(format(1.5e21, "DOLLARS"), "1.5e+21 DOLLARS");
    assert_eq!(format(1e21, "DOLLARS"), "1e+21 DOLLARS");
    assert_eq!(format(123456789012345680000.0, "DOLLARS"), "123456789012345680000 DOLLARS");
    assert_eq!(format(0.1234, "DOLLARS"), "0.1234 DOLLARS");
    assert_eq!(format(1234.5678, "DOLLARS"), "1234.5678 DOLLARS");
}
