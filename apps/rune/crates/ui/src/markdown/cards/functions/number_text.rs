//! Numbers as English text, as `Intl.NumberFormat("en-US")` writes them: grouped digits, a
//! currency's symbol and decimals, and the compact `1.2M`. Halves round away from zero on the
//! number's shortest decimal form, so 1.005 to two decimals is 1.01.

/// How many decimals a number keeps: at least `min`, at most `max`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Decimals {
    pub min: usize,
    pub max: usize,
}

/// A number's decimal digits and how many of them stand before the point.
#[derive(Clone)]
struct Digits {
    all: Vec<u8>,
    whole: usize,
}

impl Digits {
    fn of(value: f64) -> Digits {
        let shown = format!("{}", value.abs());
        let (whole, rest) = shown.split_once('.').unwrap_or((&shown, ""));
        Digits { all: whole.bytes().chain(rest.bytes()).map(|b| b - b'0').collect(), whole: whole.len() }
    }

    /// Divided by ten `places` times.
    fn shifted(mut self, places: usize) -> Digits {
        if self.whole <= places {
            let zeros = places + 1 - self.whole;
            self.all.splice(0..0, std::iter::repeat_n(0, zeros));
            self.whole += zeros;
        }
        self.whole -= places;
        self
    }

    fn rounded(mut self, decimals: usize) -> Digits {
        let keep = self.whole + decimals;
        if self.all.len() <= keep {
            return self;
        }
        let up = self.all[keep] >= 5;
        self.all.truncate(keep);
        if up {
            for at in (0..keep).rev() {
                if self.all[at] < 9 {
                    self.all[at] += 1;
                    return self;
                }
                self.all[at] = 0;
            }
            self.all.insert(0, 1);
            self.whole += 1;
        }
        self
    }

    /// `min_grouped`: the whole digits a number needs before it is grouped.
    fn text(&self, decimals: Decimals, min_grouped: usize) -> String {
        let mut out = String::new();
        for (at, digit) in self.all[..self.whole].iter().enumerate() {
            if at > 0 && self.whole >= min_grouped && (self.whole - at) % 3 == 0 {
                out.push(',');
            }
            out.push(char::from(b'0' + digit));
        }
        let rest = &self.all[self.whole..];
        let shown = rest.iter().rposition(|d| *d != 0).map_or(0, |at| at + 1).max(decimals.min);
        if shown > 0 {
            out.push('.');
            out.extend((0..shown).map(|at| char::from(b'0' + rest.get(at).copied().unwrap_or(0))));
        }
        out
    }
}

/// `text` with its sign; a number that rounds to zero has none.
fn signed(value: f64, text: String) -> String {
    let zero = !text.bytes().any(|b| (b'1'..=b'9').contains(&b));
    if value < 0.0 && !zero { format!("-{text}") } else { text }
}

pub(super) fn plain(value: f64, decimals: Decimals) -> String {
    signed(value, Digits::of(value).rounded(decimals.max).text(decimals, 4))
}

/// `1.2M`, with a currency's symbol when it has one.
pub(super) fn compact(value: f64, decimals: Decimals, currency: Option<&str>) -> String {
    let digits = Digits::of(value);
    let mut group = ((digits.whole - 1) / 3).min(4);
    let mut short = digits.clone().shifted(group * 3).rounded(decimals.max);
    if short.whole > 3 && group < 4 {
        group += 1;
        short = digits.shifted(group * 3).rounded(decimals.max);
    }
    let sign = currency.map(symbol).unwrap_or_default();
    signed(value, format!("{sign}{}{}", short.text(decimals, 5), ["", "K", "M", "B", "T"][group]))
}

/// `decimals`: None for as many as the currency has.
pub(super) fn currency(value: f64, decimals: Option<Decimals>, code: &str) -> String {
    let own = match code {
        "BIF" | "CLP" | "DJF" | "GNF" | "ISK" | "JPY" | "KMF" | "KRW" | "PYG" | "RWF" | "UGX" | "VND" | "VUV" | "XAF" | "XOF" | "XPF" => 0,
        "BHD" | "IQD" | "JOD" | "KWD" | "LYD" | "OMR" | "TND" => 3,
        _ => 2,
    };
    let decimals = decimals.unwrap_or(Decimals { min: own, max: own });
    let digits = Digits::of(value).rounded(decimals.max).text(decimals, 4);
    signed(value, format!("{}{digits}", symbol(code)))
}

/// What stands before an amount: the currency's sign, else its code and a no-break space.
fn symbol(code: &str) -> String {
    let sign = match code {
        "USD" => "$",
        "EUR" => "€",
        "GBP" => "£",
        "JPY" => "¥",
        "INR" => "₹",
        "KRW" => "₩",
        "AUD" => "A$",
        "BRL" => "R$",
        "CAD" => "CA$",
        "CNY" => "CN¥",
        "HKD" => "HK$",
        "ILS" => "₪",
        "MXN" => "MX$",
        "NZD" => "NZ$",
        "PHP" => "₱",
        "TWD" => "NT$",
        "VND" => "₫",
        "XAF" => "FCFA\u{a0}",
        "XCD" => "EC$",
        "XXX" => "¤",
        "XOF" => "F\u{a0}CFA\u{a0}",
        "XPF" => "CFPF\u{a0}",
        _ => return format!("{code}\u{a0}"),
    };
    sign.to_owned()
}
