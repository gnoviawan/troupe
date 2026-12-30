//! The words beside an amount on a page, without those that surely mean nothing:
//! counts, dates and plain words of a sale. The list is short on purpose. A word
//! that is missing here costs a person one question, and a wrong one here costs
//! them a wrong "reached".

use std::sync::LazyLock;

use regex::Regex;

use super::dates::{self, WHEN_SIGN};

static HARMLESS: LazyLock<Regex> = LazyLock::new(|| {
    let much = r"\d{1,3}(?:[.,]\d+)?\s*%";
    let sale = r"\b(?:hemat|diskon|discount|disc|save|potongan|promo|sale|turun)\b[\s:.]*";
    let up_to = r"(?:up\s+to|hingga|sampai|s[./]?d\.?)?\s*";
    let many = r"\d+(?:[.,]\d+)*\s*(?:rb|ribu|k|jt)?\+?";
    let of = r"(?:ulasan|penilaian|reviews?|ratings?|terjual|sold|dilihat|dibeli|views?|viewed|stok|stock|tersisa|sisa)";
    let who = r"(?:(?:customers?|pelanggan|orang|people)\s+)?";
    let doing = r"(?:orang|people)\s+(?:sedang\s+|are\s+)?(?:membeli|melihat|viewing|watching)";
    let time = r"(?:\d+\s*(?:hari|jam|menit|detik|days?|hours?|mins?|minutes?|secs?|seconds?|[dhms])\b[\s,:]*)+";
    let all = [
        // "Hemat 26%", "-26%", "26% off".
        format!(r"{sale}{up_to}[-–−]?{much}(?:\s*off\b)?|(?:^|\s)[-–−]{much}|{much}\s*off\b"),
        // "4,8 (120 ulasan)", "dilihat 230 kali".
        format!(r"(?:\b[0-5][.,]\d\s*\(\s*)?\b{many}\s*{who}{of}\b(?:\s+pelanggan\b)?"),
        format!(r"\b{many}\s*{doing}\b|\b{of}\b[\s:(]*{many}(?:\s+(?:kali|times)\b)?"),
        format!(r"\b(?:berakhir|ends)\s+(?:dalam|in)[\s:]*(?:{WHEN_SIGN}|{time})"),
        format!(r"\b(?:sampai|hingga|until)\s+{WHEN_SIGN}"),
        r"\bharga\s+(?:diskon|promo|hemat|spesial|normal)\b|\b(?:discount|special)\s+price\b"
            .into(),
        r"\b(?:setelah|after)\s+(?:diskon|discount)\b|\bflash\s+sale\b|\bbulan\s+ini\b".into(),
        r"\b(?:harga|price|promo|sale|hanya|cuma|only|just|sekarang|now)\b".into(),
    ];
    Regex::new(&all.join("|")).expect("a fixed pattern")
});
/// Behind a price. In front of an amount it says from when on the shipping is free.
static FREE_SHIPPING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:gratis|bebas|free)\s+(?:ongkos\s+kirim|ongkir|pengiriman|shipping|delivery)\b",
    )
    .expect("a fixed pattern")
});

/// Letters and digits, in lower case, a space between the words.
pub(super) fn plain(text: &str) -> String {
    let words = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty());
    words.map(str::to_lowercase).collect::<Vec<_>>().join(" ")
}

/// The words of `text` that may mean something, as [`plain`] has them.
pub(super) fn telling(text: &str) -> String {
    plain(&HARMLESS.replace_all(&dates::without(text), " "))
}

/// The same for what stands behind the last amount of a line.
pub(super) fn telling_behind(text: &str) -> String {
    telling(&FREE_SHIPPING.replace_all(text, " "))
}

/// Whether one of the two stands in the other, word by word.
pub(super) fn are_like(one: &str, other: &str) -> bool {
    let is_in = |one: &str, other: &str| format!(" {other} ").contains(&format!(" {one} "));
    !one.is_empty() && !other.is_empty() && (is_in(one, other) || is_in(other, one))
}
