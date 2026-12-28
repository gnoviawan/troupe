//! Numbers and lists as text, and text changed.

use openui_lang::{Value, js};

use super::number_text::{self, Decimals};
use super::{Args, World, read, within};

pub(super) fn call(_: &World, name: &str, args: &Args) -> Result<Option<Value>, String> {
    Ok(Some(match name {
        "Format" => Value::Str(format(args.number("value")?, args.text("kind").unwrap_or("number"), args.optional("decimals"), args.text("currency"))?),
        "Join" => {
            let field = args.text("field").unwrap_or_default();
            let shown = args.list("list")?.iter().filter_map(|item| read(item, field)).filter(|v| !v.is_null());
            let shown = shown.map(|v| if v.is_object() { v.to_json().to_string() } else { js::to_string(&v) });
            Value::Str(shown.collect::<Vec<_>>().join(args.text("sep").unwrap_or(", ")))
        }
        "Plural" => {
            let (n, word) = (args.number("n")?, args.words("word")?);
            let word = if n.abs() == 1.0 { word.to_owned() } else { args.text("plural").map_or_else(|| format!("{word}s"), str::to_owned) };
            Value::Str(format!("{} {word}", counted(n)))
        }
        "Pad" => {
            let text = js::to_string(&args.value("value"));
            let wanted = args.number("length")?.clamp(0.0, 1000.0) as usize;
            let missing = wanted.saturating_sub(js::utf16_len(&text));
            let filler: Vec<u16> = args.text("char").filter(|c| !c.is_empty()).unwrap_or("0").encode_utf16().collect();
            let filler: Vec<u16> = filler.into_iter().cycle().take(missing).collect();
            Value::Str(String::from_utf16_lossy(&filler) + &text)
        }
        "Upper" => Value::Str(args.words("text")?.to_uppercase()),
        "Lower" => Value::Str(args.words("text")?.to_lowercase()),
        "Trim" => Value::Str(js::trim(args.words("text")?).to_owned()),
        "Capitalize" => Value::Str(capitalized(args.words("text")?)),
        "Split" => {
            let (text, sep) = (args.words("text")?, args.text("sep").unwrap_or(","));
            let parts: Vec<&str> = if sep.is_empty() { text.char_indices().map(|(at, c)| &text[at..at + c.len_utf8()]).collect() } else { text.split(sep).collect() };
            let parts: Vec<Value> = parts.into_iter().map(js::trim).filter(|part| !part.is_empty()).map(|part| Value::Str(part.to_owned())).collect();
            within(parts.len())?;
            Value::List(parts)
        }
        "Replace" => {
            let (text, find) = (args.words("text")?, args.words("find")?);
            Value::Str(if find.is_empty() { text.to_owned() } else { text.replace(find, args.words("replacement")?) })
        }
        "Duration" => Value::Str(duration(args.number("seconds")?, args.text("style") == Some("clock"))?),
        "Default" => match args.0.get("value") {
            None | Some(Value::Null) => args.value("fallback"),
            Some(Value::Str(s)) if s.is_empty() => args.value("fallback"),
            Some(Value::Num(n)) if n.is_nan() => args.value("fallback"),
            Some(value) => value.clone(),
        },
        _ => return Ok(None),
    }))
}

/// A count as `@Plural` writes it.
fn counted(n: f64) -> String {
    if n.is_infinite() { "∞".to_owned() } else { number_text::plain(n, Decimals { min: 0, max: 2 }) }
}

/// Each word with a capital first letter.
fn capitalized(text: &str) -> String {
    // Alphabetic to Unicode, but numerals, symbols and a mark rather than letters.
    let letter = |c: char| c.is_alphabetic() && !matches!(c, '\u{345}' | '\u{2160}'..='\u{2188}' | '\u{24b6}'..='\u{24e9}');
    let mut out = String::with_capacity(text.len());
    let mut starts = true;
    for c in text.chars() {
        if starts && letter(c) { out.extend(c.to_uppercase()) } else { out.push(c) }
        starts = js::is_space(c) || matches!(c, '-' | '(' | '/' | '"');
    }
    out
}

fn duration(seconds: f64, clock: bool) -> Result<String, String> {
    if !seconds.is_finite() {
        return Err("seconds is not a finite number".to_owned());
    }
    let sign = if seconds < 0.0 { "-" } else { "" };
    let total = js::round(seconds.abs());
    let (hours, m, s) = ((total / 3600.0).floor(), (total % 3600.0 / 60.0).floor() as u32, (total % 60.0) as u32);
    let h = js::number_to_string(hours);
    Ok(match (hours > 0.0, m) {
        (true, _) if clock => format!("{sign}{h}:{m:02}:{s:02}"),
        (false, _) if clock => format!("{sign}{m}:{s:02}"),
        (true, 0) => format!("{sign}{h}h"),
        (true, _) => format!("{sign}{h}h {m}m"),
        (false, 0) => format!("{sign}{s}s"),
        (false, _) if s == 0 => format!("{sign}{m}m"),
        (false, _) => format!("{sign}{m}m {s:02}s"),
    })
}

/// `value` as text. `decimals` is the most it shows; a currency always shows that many.
pub(in crate::markdown::cards) fn format(value: f64, kind: &str, decimals: Option<f64>, currency: Option<&str>) -> Result<String, String> {
    if !value.is_finite() {
        return Err("value is not a finite number".to_owned());
    }
    let asked = decimals.map(|d| d.trunc().clamp(0.0, 10.0) as usize);
    let most = |default: usize| Decimals { min: 0, max: asked.unwrap_or(default) };
    Ok(match kind {
        "currency" => number_text::currency(value, asked.map(|d| Decimals { min: d, max: d }), &currency_code(currency.unwrap_or("USD"))),
        "percent" => format!("{}%", number_text::plain(value, most(1))),
        "compact" => number_text::compact(value, most(1), currency.filter(|c| !c.is_empty()).map(currency_code).as_deref()),
        _ => number_text::plain(value, most(2)),
    })
}

/// The currency a model named: a code, a sign or an English word; US dollars when it is none.
fn currency_code(named: &str) -> String {
    const NAMES: [(&str, &[&str]); 6] = [
        ("USD", &["$", "DOLLAR", "DOLLARS"]),
        ("EUR", &["€", "EURO", "EUROS"]),
        ("GBP", &["£", "POUND", "POUNDS"]),
        ("JPY", &["¥", "YEN"]),
        ("INR", &["₹", "RUPEE", "RUPEES"]),
        ("KRW", &["₩", "WON"]),
    ];
    let upper = named.trim().to_uppercase();
    // Names first: YEN and WON are three letters too.
    if let Some((code, _)) = NAMES.iter().find(|(_, names)| upper.split_whitespace().any(|word| names.contains(&word))) {
        return (*code).to_owned();
    }
    if upper.len() == 3 && upper.bytes().all(|b| b.is_ascii_uppercase()) { upper } else { "USD".to_owned() }
}
