//! Lists held in `$state`: copies with items added, dropped, changed, cut and mixed.

use std::collections::HashSet;

use openui_lang::{Value, js};

use super::{Args, World, clean, matches, same, within};

pub(super) fn call(world: &World, name: &str, args: &Args) -> Result<Option<Value>, String> {
    Ok(Some(match name {
        "Append" => joined(&[args.list("list")?, &[args.value("item")]])?,
        "Prepend" => joined(&[&[args.value("item")], args.list("list")?])?,
        "Concat" => joined(&[args.list("list")?, args.list("more")?])?,
        "Remove" => {
            let (field, value) = (args.words("field")?, args.value("value"));
            kept(args.list("list")?, |item| !matches(item, field, &value))
        }
        "RemoveAt" => {
            let list = args.list("list")?;
            let at = args.number("index")?.trunc();
            let at = if at < 0.0 { list.len() as f64 + at } else { at };
            Value::List(list.iter().enumerate().filter(|(n, _)| *n as f64 != at).map(|(_, item)| item.clone()).collect())
        }
        "Update" => {
            let (field, value) = (args.words("field")?, args.value("value"));
            let (set_field, set_value) = (args.words("setField")?, args.value("setValue"));
            let changed = args.list("list")?.iter().map(|item| match item {
                Value::Map(fields) if matches(item, field, &value) => {
                    let mut fields = fields.clone();
                    fields.insert(set_field.to_owned(), set_value.clone());
                    Value::Map(fields)
                }
                item => item.clone(),
            });
            Value::List(changed.collect())
        }
        "Toggle" => {
            let (list, item) = (args.list("list")?, args.value("item"));
            if list.iter().any(|x| same(x, &item)) { kept(list, |x| !same(x, &item)) } else { joined(&[list, &[item]])? }
        }
        "Includes" => Value::Bool(match (args.text("list"), args.value("item")) {
            (Some(_), Value::Null) => false,
            (Some(text), item) => text.contains(&js::to_string(&item)),
            (None, item) => args.list("list")?.iter().any(|x| same(x, &item)),
        }),
        "Find" => {
            let (field, value) = (args.words("field")?, args.value("value"));
            args.list("list")?.iter().find(|item| matches(item, field, &value)).cloned().unwrap_or(Value::Null)
        }
        "IndexOf" => {
            let item = args.value("item");
            Value::Num(args.list("list")?.iter().position(|x| same(x, &item)).map_or(-1.0, |n| n as f64))
        }
        "Take" => {
            let (list, n) = (args.list("list")?, args.number("n")?.trunc());
            let (from, to) = if n >= 0.0 { span(list.len(), 0.0, Some(n)) } else { span(list.len(), n, None) };
            Value::List(list[from..to].to_vec())
        }
        "Slice" => {
            let (start, end) = (args.number("start")?, args.optional("end"));
            match args.text("list") {
                Some(text) => {
                    let units: Vec<u16> = text.encode_utf16().collect();
                    let (from, to) = span(units.len(), start, end);
                    Value::Str(String::from_utf16_lossy(&units[from..to]))
                }
                None => {
                    let list = args.list("list")?;
                    let (from, to) = span(list.len(), start, end);
                    Value::List(list[from..to].to_vec())
                }
            }
        }
        "Unique" => {
            let mut plain = HashSet::new();
            let mut objects: Vec<&Value> = Vec::new();
            kept(args.list("list")?, |item| {
                if !matches!(item, Value::List(_) | Value::Map(_)) {
                    return plain.insert(js::to_string(item));
                }
                let new = !objects.iter().any(|seen| same(seen, item));
                if new {
                    objects.push(item);
                }
                new
            })
        }
        "Reverse" => Value::List(args.list("list")?.iter().rev().cloned().collect()),
        "Range" => range(args.number("start")?, args.number("end")?, args.optional("step").unwrap_or(1.0))?,
        "Pick" => {
            let list = args.list("list")?;
            if list.is_empty() { Value::Null } else { list[drawn(world, list.len())].clone() }
        }
        "Shuffle" => {
            let mut list = args.list("list")?.to_vec();
            for n in (1..list.len()).rev() {
                list.swap(n, drawn(world, n + 1));
            }
            Value::List(list)
        }
        "Flatten" => {
            let mut out = Vec::new();
            for item in args.list("list")? {
                match item {
                    Value::List(items) => out.extend(items.iter().cloned()),
                    item => out.push(item.clone()),
                }
                within(out.len())?;
            }
            Value::List(out)
        }
        "Chunk" => {
            let (list, size) = (args.list("list")?, args.number("size")?.trunc());
            if size < 1.0 {
                return Err("size must be 1 or more".to_owned());
            }
            Value::List(list.chunks(size as usize).map(|part| Value::List(part.to_vec())).collect())
        }
        _ => return Ok(None),
    }))
}

/// A place among `count`, at random.
fn drawn(world: &World, count: usize) -> usize {
    (((world.random)() * count as f64) as usize).min(count - 1)
}

fn joined(parts: &[&[Value]]) -> Result<Value, String> {
    within(parts.iter().map(|part| part.len()).sum())?;
    Ok(Value::List(parts.concat()))
}

fn kept<'v>(list: &'v [Value], mut keep: impl FnMut(&'v Value) -> bool) -> Value {
    Value::List(list.iter().filter(|item| keep(item)).cloned().collect())
}

/// Where `start` up to `end` falls in `len` items; a negative place counts from the end.
fn span(len: usize, start: f64, end: Option<f64>) -> (usize, usize) {
    let at = |n: f64| if n.trunc() < 0.0 { (len as f64 + n.trunc()).max(0.0) as usize } else { (n as usize).min(len) };
    let (from, to) = (at(start), end.map_or(len, at));
    (from, to.max(from))
}

fn range(start: f64, end: f64, step: f64) -> Result<Value, String> {
    if step == 0.0 || !step.is_finite() {
        return Err("step must be a non-zero number".to_owned());
    }
    let count = ((end - start) / step).ceil().max(0.0) as usize;
    within(count)?;
    let whole = start.fract() == 0.0 && step.fract() == 0.0;
    let at = |i: usize| start + i as f64 * step;
    Ok(Value::List((0..count).map(|i| Value::Num(if whole { at(i) } else { clean(at(i)) })).collect()))
}
