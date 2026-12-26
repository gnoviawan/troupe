//! The functions a card's program calls to work its numbers, text, dates and rows out, each named
//! and typed in [`tool.json`](../tool.json). They follow the published Intelligent UI library's,
//! so a program written for it gives the same results here.

mod data;
mod dates;
mod lists;
mod number_text;
mod numbers;
mod text;

use std::borrow::Cow;

use openui_lang::{Map, Value, js};

pub(super) use numbers::clean;
pub(super) use text::format;

/// The longest list a function returns.
const MAX_ITEMS: usize = 10_000;

/// What a function reads besides its arguments.
struct World {
    /// Milliseconds since 1970.
    now: fn() -> f64,
    /// What the reader's clock adds to UTC at an instant, in milliseconds.
    offset: fn(f64) -> f64,
    /// From 0 up to 1.
    random: fn() -> f64,
}

#[cfg(target_arch = "wasm32")]
const HERE: World = World {
    now: js_sys::Date::now,
    offset: |at| js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(at)).get_timezone_offset() * -60_000.0,
    random: js_sys::Math::random,
};

#[cfg(not(target_arch = "wasm32"))]
const HERE: World = World {
    now: || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64),
    offset: |at| {
        use chrono::{Local, Offset, TimeZone};
        Local.timestamp_millis_opt(at as i64).single().map_or(0.0, |t| f64::from(t.offset().fix().local_minus_utc()) * 1000.0)
    },
    random: || {
        use std::hash::{BuildHasher, Hasher, RandomState};
        // Every RandomState has its own keys.
        (RandomState::new().build_hasher().finish() >> 11) as f64 / (1u64 << 53) as f64
    },
};

/// Runs `@name(args)`. An error makes its result null; the parser has checked the args.
pub(super) fn call(name: &str, args: &Map) -> Result<Value, String> {
    call_in(&HERE, name, args)
}

/// The reader's day, `2026-12-24`.
pub(super) fn today() -> String {
    call("Today", &Map::default()).map(|day| super::draw::words(&day)).unwrap_or_default()
}

fn call_in(world: &World, name: &str, args: &Map) -> Result<Value, String> {
    let args = &Args(args);
    for group in [lists::call, numbers::call, text::call, dates::call, data::call] {
        if let Some(value) = group(world, name, args)? {
            return Ok(value);
        }
    }
    Err(format!("no implementation of @{name}"))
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

    fn words(&self, name: &str) -> Result<&'a str, String> {
        self.text(name).ok_or_else(|| format!("{name} is not text"))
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

/// `count` items, unless that is too many.
fn within(count: usize) -> Result<(), String> {
    if count > MAX_ITEMS { Err(format!("more than {MAX_ITEMS} items")) } else { Ok(()) }
}

/// `field` of an item, with dots for a field inside a field; "" is the item itself.
fn read<'v>(item: &'v Value, field: &str) -> Option<Cow<'v, Value>> {
    if field.is_empty() {
        return Some(Cow::Borrowed(item));
    }
    let mut at = item;
    let mut keys = field.split('.').peekable();
    while let Some(key) = keys.next() {
        at = match at {
            Value::Map(fields) => fields.get(key)?,
            Value::List(items) if key == "length" => return keys.peek().is_none().then(|| Cow::Owned(Value::Num(items.len() as f64))),
            Value::List(items) => items.get(key.parse::<usize>().ok().filter(|n| n.to_string() == key)?)?,
            _ => return None,
        };
    }
    Some(Cow::Borrowed(at))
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

/// Whether `field` of `item` is there and equals `value`.
fn matches(item: &Value, field: &str, value: &Value) -> bool {
    match read(item, field) {
        Some(found) => same(&found, value),
        None => false,
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
