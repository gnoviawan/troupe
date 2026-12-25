//! The functions a card's program calls to work its numbers and text out, each named and typed in
//! [`tool.json`](tool.json). They follow the published Intelligent UI library's, so a program
//! written for it gives the same results here.

use openui_lang::{Map, Value, js};

use super::number_text::{self, Decimals};

/// The longest list a function returns.
const MAX_ITEMS: usize = 10_000;

/// Runs `@name(args)`. An error makes its result null; the parser has checked the args.
pub(super) fn call(name: &str, args: &Map) -> Result<Value, String> {
    let args = Args(args);
    Ok(match name {
        "Range" => range(args.number("start")?, args.number("end")?, args.optional("step").unwrap_or(1.0))?,
        "Pow" => {
            let (base, exponent) = (args.number("base")?, args.number("exponent")?);
            // JavaScript has no answer for 1 to an unbounded power; Rust says 1.
            finite(if base.abs() == 1.0 && !exponent.is_finite() { f64::NAN } else { base.powf(exponent) })?
        }
        "Sqrt" => match args.number("number")? {
            n if n < 0.0 => Value::Null,
            n => finite(n.sqrt())?,
        },
        "Clamp" => {
            let (n, a, b) = (args.number("number")?, args.number("min")?, args.number("max")?);
            finite(n.max(a.min(b)).min(a.max(b)))?
        }
        "Percent" => match (args.number("part")?, args.number("total")?) {
            (_, 0.0) => Value::Num(0.0),
            (part, total) => finite(part / total * 100.0)?,
        },
        "Payment" => payment(args.number("principal")?, args.number("rate")?, args.number("periods")?, args.text("rateUnit") == Some("decimal"))?,
        "Format" => Value::Str(format(args.number("value")?, args.text("kind").unwrap_or("number"), args.optional("decimals"), args.text("currency"))?),
        "Plural" => {
            let (n, word) = (args.number("n")?, args.text("word").unwrap_or_default());
            let word = if n.abs() == 1.0 { word.to_owned() } else { args.text("plural").map_or_else(|| format!("{word}s"), str::to_owned) };
            Value::Str(format!("{} {word}", format(n, "number", None, None)?))
        }
        "Join" => {
            let field = args.text("field").unwrap_or_default();
            let shown = args.list("list")?.iter().filter_map(|item| read(item, field)).filter(|v| !v.is_null());
            Value::Str(shown.map(|v| if v.is_object() { v.to_json().to_string() } else { js::to_string(v) }).collect::<Vec<_>>().join(args.text("sep").unwrap_or(", ")))
        }
        "Default" => match args.0.get("value") {
            None | Some(Value::Null) => args.value("fallback"),
            Some(Value::Str(s)) if s.is_empty() => args.value("fallback"),
            Some(Value::Num(n)) if n.is_nan() => args.value("fallback"),
            Some(value) => value.clone(),
        },
        "Includes" => Value::Bool(match (args.0.get("list"), args.value("item")) {
            (Some(Value::Str(_)), Value::Null) => false,
            (Some(Value::Str(text)), item) => text.contains(&js::to_string(&item)),
            (_, item) => args.list("list")?.iter().any(|x| same(x, &item)),
        }),
        "Toggle" => {
            let (list, item) = (args.list("list")?, args.value("item"));
            if list.iter().any(|x| same(x, &item)) {
                Value::List(list.iter().filter(|x| !same(x, &item)).cloned().collect())
            } else {
                append(list, item)?
            }
        }
        "Append" => append(args.list("list")?, args.value("item"))?,
        "Remove" => {
            let (field, value) = (args.text("field").unwrap_or_default(), args.value("value"));
            Value::List(args.list("list")?.iter().filter(|item| !read(item, field).is_some_and(|v| same(v, &value))).cloned().collect())
        }
        "Take" => {
            let (list, n) = (args.list("list")?, args.number("n")?.trunc());
            let count = (n.abs() as usize).min(list.len());
            Value::List(if n >= 0.0 { &list[..count] } else { &list[list.len() - count..] }.to_vec())
        }
        _ => return Err(format!("no implementation of @{name}")),
    })
}

struct Args<'a>(&'a Map);

impl<'a> Args<'a> {
    fn optional(&self, name: &str) -> Option<f64> {
        match self.0.get(name) {
            Some(Value::Num(n)) => Some(*n),
            _ => None,
        }
    }

    fn number(&self, name: &str) -> Result<f64, String> {
        self.optional(name).ok_or_else(|| format!("{name} is not a number"))
    }

    fn text(&self, name: &str) -> Option<&'a str> {
        self.0.get(name).and_then(Value::as_str)
    }

    fn list(&self, name: &str) -> Result<&'a [Value], String> {
        match self.0.get(name) {
            Some(Value::List(items)) => Ok(items),
            _ => Err(format!("{name} is not a list")),
        }
    }

    fn value(&self, name: &str) -> Value {
        self.0.get(name).cloned().unwrap_or(Value::Null)
    }
}

fn finite(n: f64) -> Result<Value, String> {
    if n.is_finite() { Ok(Value::Num(n)) } else { Err("the result is not a finite number".to_owned()) }
}

/// `n` without the digits binary fractions add past the twelfth: 0.1 * 3 is 0.3.
pub(super) fn clean(n: f64) -> f64 {
    // Rust rounds an exact half to even; it goes away from zero here.
    let half = format!("{n:.42e}").split_once('e').is_some_and(|(digits, _)| digits.ends_with(&format!("5{}", "0".repeat(30))));
    let n = if half { f64::from_bits(n.to_bits() + 1) } else { n };
    format!("{n:.11e}").parse().unwrap_or(n)
}

fn range(start: f64, end: f64, step: f64) -> Result<Value, String> {
    if step == 0.0 || !step.is_finite() {
        return Err("step must be a non-zero number".to_owned());
    }
    let count = ((end - start) / step).ceil().max(0.0);
    if count > MAX_ITEMS as f64 {
        return Err(format!("more than {MAX_ITEMS} items"));
    }
    let whole = start.fract() == 0.0 && step.fract() == 0.0;
    let at = |i: usize| start + i as f64 * step;
    Ok(Value::List((0..count as usize).map(|i| Value::Num(if whole { at(i) } else { clean(at(i)) })).collect()))
}

fn payment(principal: f64, rate: f64, periods: f64, decimal: bool) -> Result<Value, String> {
    if periods.is_nan() || periods <= 0.0 {
        return Err("periods must be positive".to_owned());
    }
    let rate = if decimal { rate } else { rate / 100.0 };
    if rate <= -1.0 {
        return Err("rate must exceed -100%".to_owned());
    }
    finite(if rate == 0.0 { principal / periods } else { principal * rate / -(-periods * rate.ln_1p()).exp_m1() })
}

fn append(list: &[Value], item: Value) -> Result<Value, String> {
    if list.len() >= MAX_ITEMS {
        return Err(format!("more than {MAX_ITEMS} items"));
    }
    let mut out = list.to_vec();
    out.push(item);
    Ok(Value::List(out))
}

/// `value` as text. `decimals` is the most it shows; a currency always shows that many.
pub(super) fn format(value: f64, kind: &str, decimals: Option<f64>, currency: Option<&str>) -> Result<String, String> {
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

/// `field` of an item, with dots for a field inside a field; "" is the item itself.
fn read<'v>(item: &'v Value, field: &str) -> Option<&'v Value> {
    if field.is_empty() {
        return Some(item);
    }
    field.split('.').try_fold(item, |at, key| match at {
        Value::Map(fields) => fields.get(key),
        Value::List(items) => items.get(key.parse::<usize>().ok()?),
        _ => None,
    })
}

/// Equal by value; a number equals its text, since an id from an input is often text.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Num(n), Value::Str(s)) | (Value::Str(s), Value::Num(n)) => js::number_to_string(*n) == *s,
        (Value::List(a), Value::List(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        (Value::Map(a), Value::Map(b)) => a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|other| same(v, other))),
        _ => a == b,
    }
}

#[cfg(test)]
#[path = "functions_tests.rs"]
mod tests;
