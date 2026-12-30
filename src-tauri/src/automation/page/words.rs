//! The words beside an amount on a page: what is left of them when all is gone
//! that may stand beside any price, and whether they are those of a price at all.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::dates;

/// Says that a price is lower, and not what it is for.
static BADGE: LazyLock<Regex> = LazyLock::new(|| {
    let much = r"\d{1,3}(?:[.,]\d+)?\s*%";
    let sale = r"\b(?:hemat|diskon|discount|disc|save|potongan|promo|sale|turun|cicilan)\b[\s:.]*";
    let up_to = r"(?:up\s+to|hingga|sampai|s[./]?d\.?)?\s*";
    let all = format!(
        r"(?i){sale}{up_to}[-–−]?{much}(?:\s*off\b)?|[-–−]\s?{much}(?:\s*off\b)?|{much}\s*off\b|\b(?:setelah|sebelum|after|before)\s+(?:diskon|promo|discount)\b"
    );
    Regex::new(&all).expect("a fixed pattern")
});
/// How often something was sold, seen or praised, how many are left, and for how
/// long. Goes up and down while the price stays. "Tenda 4 orang" is a size.
static COUNT: LazyLock<Regex> = LazyLock::new(|| {
    let many = r"\d+(?:[.,]\d+)*\s*(?:rb|ribu|k|jt)?\+?";
    let of = r"(?:ulasan|penilaian|reviews?|ratings?|terjual|sold|dilihat|dibeli|views?|viewed|stok|stock|tersisa|sisa|left|pembeli|buyers?|komentar|comments?|qty)";
    let who = r"(?:(?:customers?|pelanggan|orang|people)\s+)?";
    let time = r"(?:\d+\s*(?:hari|jam|menit|detik|days?|hours?|mins?|minutes?|secs?|seconds?|[dhms])\b[\s,:]*)+";
    let all = format!(
        r"(?i)\b(?:berakhir|sisa\s+waktu|ends?)\s*(?:dalam|in)?[\s:]*{time}|\b{many}\s*{who}{of}\b|\b{many}\s*(?:orang|people)\s+(?:sedang\s+|are\s+|have\s+)?(?:membeli|melihat|bought|viewing|watching)\b|\b{of}\b[\s:(]*{many}"
    );
    Regex::new(&all).expect("a fixed pattern")
});
/// Behind a price. In front of an amount it says what the shipping costs, or from
/// when on it is free.
static FREE_SHIPPING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:gratis|bebas|free)\s+(?:ongkos\s+kirim|ongkir|pengiriman|shipping|delivery)\b",
    )
    .expect("a fixed pattern")
});
/// Behind an amount that is only a part of a price, or a price by the piece.
static PART: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(?:/|×|(?:per|off|x|sebulan|cashback)\b)").expect("a fixed pattern")
});
/// In front of an amount that is paid several times: "3 x".
static TIMES: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\d\s*(?:x|×|kali)\s*@?\s*$").expect("a fixed pattern"));

/// Can stand beside any price, so they do not tell which one it is.
const OF_ANY_PRICE: [&str; 78] = [
    "harga",
    "hanya",
    "cuma",
    "sekarang",
    "jadi",
    "menjadi",
    "mulai",
    "dari",
    "promo",
    "spesial",
    "khusus",
    "normal",
    "awal",
    "asli",
    "coret",
    "lama",
    "hari",
    "bulan",
    "ini",
    "sampai",
    "lagi",
    "berakhir",
    "dalam",
    "terbatas",
    "termurah",
    "terlaris",
    "terjual",
    "ulasan",
    "penilaian",
    "stok",
    "tersisa",
    "sisa",
    "tersedia",
    "dilihat",
    "kali",
    "orang",
    "membeli",
    "pelanggan",
    "beli",
    "atau",
    "price",
    "only",
    "just",
    "now",
    "today",
    "from",
    "was",
    "is",
    "or",
    "sale",
    "special",
    "limited",
    "ends",
    "in",
    "flash",
    "deal",
    "regular",
    "original",
    "current",
    "our",
    "sold",
    "customer",
    "customers",
    "review",
    "reviews",
    "rating",
    "ratings",
    "stock",
    "left",
    "available",
    "bestseller",
    "buy",
    "qty",
    "view",
    "views",
    "viewed",
    "comments",
    "komentar",
];
/// A price, whatever else is said of it.
const PRICE: [&str; 2] = ["harga", "price"];
/// Beside what is saved, and beside the price after that.
const SAVED: [&str; 6] = ["hemat", "diskon", "potongan", "save", "discount", "off"];
/// Beside an amount that is no price: the shipping, a rate, what one has to spend.
const OF_NO_PRICE: [&str; 20] = [
    "cashback",
    "voucher",
    "kupon",
    "poin",
    "ongkir",
    "ongkos",
    "kirim",
    "pengiriman",
    "cicilan",
    "angsuran",
    "min",
    "minimal",
    "minimum",
    "belanja",
    "coupon",
    "points",
    "shipping",
    "delivery",
    "installments",
    "installment",
];
/// Shops say so of a lower price that they put beside the old one.
const OF_A_SALE: [&str; 12] = [
    "promo", "sale", "flash", "diskon", "discount", "hemat", "deal", "spesial", "special",
    "khusus", "member", "jadi",
];

/// May be said of any price, so it counts only right below the watched one.
const OF_WHAT_IS_PAID: [&str; 11] = [
    "harga", "price", "bayar", "pay", "hanya", "cuma", "only", "sekarang", "now", "setelah",
    "after",
];
/// "Setelah kupon" is what is paid.
const COUPONS: [&str; 5] = ["kupon", "voucher", "coupon", "cashback", "potongan"];

/// Letters and digits, in lower case, a space between the words.
pub(super) fn plain(text: &str) -> String {
    let words = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty());
    words.map(str::to_lowercase).collect::<Vec<_>>().join(" ")
}

/// `text` without "Gratis ongkir".
pub(super) fn without_free_shipping(text: &str) -> String {
    FREE_SHIPPING.replace_all(text, " ").into_owned()
}

/// Whether what stands behind an amount says that it is only a part.
pub(super) fn is_part(after: &str) -> bool {
    PART.is_match(after)
}

/// Whether what stands in front of an amount says that it is paid several times.
pub(super) fn is_paid_often(before: &str) -> bool {
    TIMES.is_match(before)
}

/// What the words beside an amount make of it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    #[default]
    Price,
    /// A price or what is saved: "Potongan harga".
    Unsure,
    /// The shipping, what is saved, a rate.
    NoPrice,
}

/// Words of a page to know a price by.
#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Words {
    /// As [`plain`] has them, without "Hemat 26%", "12 ulasan" and any date.
    pub said: String,
    /// Only those that tell which price it is; empty when none does.
    pub core: String,
}

impl Words {
    pub(super) fn of(text: &str) -> Self {
        let text = dates::without(text);
        let text = BADGE.replace_all(&text, " ");
        let said = plain(&COUNT.replace_all(&text, " "));
        let is_price = kind_of(&said) == Kind::Price;
        let mut core: Vec<&str> = said.split(' ').collect();
        core.retain(|word| !(OF_ANY_PRICE.contains(word) || (is_price && SAVED.contains(word))));
        // "1rb+", "4,8".
        let is_count = |word: &&str| {
            let unit = word.trim_start_matches(|c: char| c.is_ascii_digit());
            unit.is_empty() || (unit.len() < word.len() && matches!(unit, "rb" | "jt" | "k"))
        };
        let core = if core.iter().all(is_count) {
            String::new()
        } else {
            core.join(" ")
        };
        Self { said, core }
    }

    /// Whether they could stand beside any price.
    pub(super) fn tell_nothing(&self) -> bool {
        self.core.is_empty()
    }

    /// Whether both tell the same.
    pub(super) fn are(&self, other: &Self) -> bool {
        self.core == other.core
    }

    /// Whether both tell the same but for a number: "Nomor 12 di Kopi".
    pub(super) fn are_like(&self, other: &Self) -> bool {
        let without_numbers = |words: &Self| -> Vec<String> {
            let words = words.core.split(' ');
            let words = words.filter(|word| !word.starts_with(|c: char| c.is_ascii_digit()));
            words.map(str::to_string).collect()
        };
        self.are(other) || {
            let own = without_numbers(self);
            !own.is_empty() && own == without_numbers(other)
        }
    }

    /// Whether `other` stands here, among other words.
    pub(super) fn have(&self, other: &Self) -> bool {
        !other.core.is_empty() && format!(" {} ", self.core).contains(&format!(" {} ", other.core))
    }

    /// Of what kind an amount behind them is.
    pub(super) fn kind(&self) -> Kind {
        kind_of(&self.said)
    }

    pub(super) fn are_of_a_sale(&self) -> bool {
        has(&self.said, &OF_A_SALE)
    }

    pub(super) fn are_of_what_is_paid(&self) -> bool {
        has(&self.said, &OF_WHAT_IS_PAID)
    }
}

fn has(said: &str, words: &[&str]) -> bool {
    said.split(' ').any(|word| words.contains(&word))
}

/// "Harga diskon" and "discount price" are prices, "diskon" is what is saved, and
/// "potongan harga" may be either.
fn kind_of(said: &str) -> Kind {
    let words: Vec<&str> = said.split(' ').collect();
    let is_after =
        |pair: &[&str]| matches!(pair, ["setelah" | "after", coupon] if COUPONS.contains(coupon));
    let is_named = has(said, &PRICE) || has(said, &["promo"]) || words.windows(2).any(is_after);
    let doubt = if is_named {
        Kind::Unsure
    } else {
        Kind::NoPrice
    };
    if has(said, &OF_NO_PRICE) {
        return doubt;
    }
    let Some(saved) = words.iter().position(|word| SAVED.contains(word)) else {
        return Kind::Price;
    };
    let is_price = words[..saved].iter().any(|word| PRICE.contains(word))
        || words.get(saved + 1) == Some(&"price");
    if is_price {
        Kind::Price
    } else {
        doubt
    }
}
