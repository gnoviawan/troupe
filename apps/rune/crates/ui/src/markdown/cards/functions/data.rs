//! Rows summed, grouped and shaped for charts.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};

use openui_lang::{Map, Value, js};

use super::dates::{day_of, iso, next_period, start_of};
use super::numbers::fixed;
use super::{Args, World, finite, read, within};

pub(super) fn call(world: &World, name: &str, args: &Args) -> Result<Option<Value>, String> {
    let field = args.text("field").unwrap_or_default();
    // A field without a kind of total is summed; rows without a field are counted.
    let how = args.text("agg").unwrap_or(if field.is_empty() { "count" } else { "sum" });
    Ok(Some(match name {
        "GroupBy" => {
            let groups = groups(args.list("rows")?, args.words("key")?);
            Value::List(groups.into_iter().map(|(key, rows)| pair(key, total(&rows, field, how))).collect())
        }
        "Pivot" => {
            let (rows, column) = (args.list("rows")?, args.words("colKey")?);
            let columns: Vec<String> = groups(rows, column).into_iter().map(|(key, _)| js::to_string(&key)).collect();
            let rows = groups(rows, args.words("rowKey")?).into_iter().map(|(key, members)| {
                let mut out = Map::new();
                out.insert("key".to_owned(), key);
                out.extend(columns.iter().map(|column| (column.clone(), Value::Num(0.0))));
                for (key, cell) in groups(members, column) {
                    out.insert(js::to_string(&key), Value::Num(total(&cell, field, how)));
                }
                Value::Map(out)
            });
            Value::List(rows.collect())
        }
        "Top" => {
            let mut rows: Vec<(Option<f64>, &Value)> = args.list("rows")?.iter().map(|row| (at(row, field), row)).collect();
            let up = args.text("direction") == Some("asc");
            rows.sort_by(|(a, _), (b, _)| match (a, b) {
                (Some(a), Some(b)) => if up { a.partial_cmp(b) } else { b.partial_cmp(a) }.unwrap_or(Ordering::Equal),
                (a, b) => a.is_none().cmp(&b.is_none()),
            });
            rows.truncate(args.number("n")?.max(0.0) as usize);
            Value::List(rows.into_iter().map(|(_, row)| row.clone()).collect())
        }
        "Between" => {
            let (min, max) = (args.value("min"), args.value("max"));
            let inside = |row: &&Value| {
                let Some(v) = read(row, field).filter(|v| !v.is_null()) else { return false };
                (min.is_null() || compare(world, &v, &min).is_ge()) && (max.is_null() || compare(world, &v, &max).is_le())
            };
            Value::List(args.list("rows")?.iter().filter(inside).cloned().collect())
        }
        "Bucket" => bucket(world, args.list("rows")?, args.words("dateField")?, args.words("unit")?, field, how)?,
        "Cumulative" => {
            let rows = args.list("rows")?;
            let mut sum = 0.0;
            replaced(rows, field, rows.iter().map(|row| {
                sum += at(row, field).unwrap_or(0.0);
                sum
            }))
        }
        "MovingAvg" => {
            let (rows, window) = (args.list("rows")?, args.number("window")?.trunc());
            if window < 1.0 {
                return Err("window must be at least 1".to_owned());
            }
            let values: Vec<f64> = rows.iter().map(|row| at(row, field).unwrap_or(0.0)).collect();
            let averages = (0..values.len()).map(|n| {
                let span = &values[(n + 1).saturating_sub(window as usize)..=n];
                span.iter().sum::<f64>() / span.len() as f64
            });
            replaced(rows, field, averages)
        }
        "Change" => match (args.number("current")?, args.number("previous")?) {
            (_, 0.0) => Value::Null,
            (current, previous) => finite((current - previous) / previous.abs() * 100.0)?,
        },
        "Histogram" => histogram(&numbers(args.list("values")?), args.number("bins")?.trunc(), args.optional("min"), args.optional("max"))?,
        "Stats" => stats(numbers(args.list("values")?)),
        _ => return Ok(None),
    }))
}

fn pair(key: Value, value: f64) -> Value {
    Value::Map([("key".to_owned(), key), ("value".to_owned(), Value::Num(value))].into_iter().collect())
}

/// A value that counts as a number: one, or text that is one.
fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Num(n) => Some(*n),
        Value::Str(s) if !js::trim(s).is_empty() => Some(js::string_to_number(s)),
        _ => None,
    }
    .filter(|n| n.is_finite())
}

fn at(row: &Value, field: &str) -> Option<f64> {
    number(&*read(row, field)?)
}

fn numbers(values: &[Value]) -> Vec<f64> {
    values
        .iter()
        .filter_map(|v| match v {
            Value::Num(n) if n.is_finite() => Some(*n),
            _ => None,
        })
        .collect()
}

/// Rows by `key`, in the order the keys first appear.
fn groups<'v>(rows: impl IntoIterator<Item = &'v Value>, key: &str) -> Vec<(Value, Vec<&'v Value>)> {
    let mut places: HashMap<(bool, String), usize> = HashMap::new();
    let mut out: Vec<(Value, Vec<&Value>)> = Vec::new();
    for row in rows {
        let key = match read(row, key).as_deref() {
            Some(Value::Num(n)) => Value::Num(*n),
            None | Some(Value::Null) => Value::Str("Unknown".to_owned()),
            Some(Value::Str(s)) if s.is_empty() => Value::Str("Unknown".to_owned()),
            Some(other) => Value::Str(js::to_string(other)),
        };
        let place = *places.entry((matches!(key, Value::Num(_)), js::to_string(&key))).or_insert(out.len());
        if place == out.len() {
            out.push((key, Vec::new()));
        }
        out[place].1.push(row);
    }
    out
}

fn total(rows: &[&Value], field: &str, how: &str) -> f64 {
    if how == "count" {
        return rows.len() as f64;
    }
    let values: Vec<f64> = rows.iter().filter_map(|row| at(row, field)).collect();
    if values.is_empty() {
        return 0.0;
    }
    match how {
        "avg" => values.iter().sum::<f64>() / values.len() as f64,
        "min" => values.iter().copied().fold(f64::INFINITY, f64::min),
        "max" => values.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        _ => values.iter().sum(),
    }
}

/// Numbers by value, dates by day, anything else as text.
fn compare(world: &World, a: &Value, b: &Value) -> Ordering {
    let (x, y) = (number(a), number(b));
    if let (Some(x), Some(y)) = (x, y) {
        return x.partial_cmp(&y).unwrap_or(Ordering::Equal);
    }
    let dated = |v: &Value| {
        v.as_str().is_some_and(|s| {
            let head: Vec<u8> = js::trim(s).bytes().take(10).collect();
            head.len() == 10 && head.iter().enumerate().all(|(n, b)| if matches!(n, 4 | 7) { *b == b'-' } else { b.is_ascii_digit() })
        })
    };
    let (a_dated, b_dated) = (dated(a), dated(b));
    if (a_dated || b_dated)
        && (a_dated || x.is_some())
        && (b_dated || y.is_some())
        && let (Ok(a), Ok(b)) = (day_of(world, a), day_of(world, b))
    {
        return a.total_cmp(&b);
    }
    js::to_string(a).encode_utf16().cmp(js::to_string(b).encode_utf16())
}

fn bucket(world: &World, rows: &[Value], date_field: &str, unit: &str, field: &str, how: &str) -> Result<Value, String> {
    let mut periods: BTreeMap<i64, Vec<&Value>> = BTreeMap::new();
    for row in rows {
        if let Some(Ok(day)) = read(row, date_field).map(|date| day_of(world, &date)) {
            periods.entry(start_of(day, unit)? as i64).or_default().push(row);
        }
    }
    let (Some(first), Some(last)) = (periods.keys().next().copied(), periods.keys().last().copied()) else { return Ok(Value::List(Vec::new())) };
    let mut out = Vec::new();
    let mut start = first as f64;
    while start <= last as f64 {
        let label = iso(start)?;
        let label = Value::Str(if unit == "month" { label[..7].to_owned() } else { label });
        match periods.get(&(start as i64)) {
            Some(rows) => out.push(pair(label, total(rows, field, how))),
            None if matches!(how, "sum" | "count") => out.push(pair(label, 0.0)),
            None => {}
        }
        within(out.len())?;
        start = next_period(start, unit)?;
    }
    Ok(Value::List(out))
}

/// Copies of `rows` with `field` holding `values` instead; "" for a list of numbers.
fn replaced(rows: &[Value], field: &str, values: impl Iterator<Item = f64>) -> Value {
    let copy = |(row, value): (&Value, f64)| {
        if field.is_empty() {
            return Value::Num(value);
        }
        let mut out = match row {
            Value::Map(fields) => fields.clone(),
            Value::List(items) => items.iter().enumerate().map(|(n, item)| (n.to_string(), item.clone())).collect(),
            Value::Str(text) => text.chars().enumerate().map(|(n, c)| (n.to_string(), Value::Str(c.to_string()))).collect(),
            _ => Map::new(),
        };
        out.insert(field.to_owned(), Value::Num(value));
        Value::Map(out)
    };
    Value::List(rows.iter().zip(values).map(copy).collect())
}

fn histogram(values: &[f64], bins: f64, min: Option<f64>, max: Option<f64>) -> Result<Value, String> {
    if !(1.0..=500.0).contains(&bins) {
        return Err("bins must be from 1 to 500".to_owned());
    }
    let low = min.or_else(|| values.iter().copied().reduce(f64::min)).unwrap_or(0.0);
    let high = max.or_else(|| values.iter().copied().reduce(f64::max)).unwrap_or(1.0);
    let high = if high <= low { low + 1.0 } else { high };
    let width = (high - low) / bins;
    let decimals = (1.0 - width.log10().floor()).max(0.0);
    if !width.is_finite() || width <= 0.0 || decimals > 100.0 {
        return Err("the range cannot be cut into bins".to_owned());
    }
    let mut counts = vec![0u32; bins as usize];
    for v in values.iter().filter(|v| (low..=high).contains(*v)) {
        counts[(((v - low) / width) as usize).min(bins as usize - 1)] += 1;
    }
    let row = |(n, count): (usize, u32)| {
        let start = fixed(low + n as f64 * width, decimals as usize).parse().unwrap_or(low);
        pair(Value::Str(js::number_to_string(start)), f64::from(count))
    };
    Ok(Value::List(counts.into_iter().enumerate().map(row).collect()))
}

fn stats(mut values: Vec<f64>) -> Value {
    values.sort_by(f64::total_cmp);
    let count = values.len();
    let mut out = [0.0; 6];
    if count > 0 {
        let mean = values.iter().sum::<f64>() / count as f64;
        let middle = count / 2;
        let median = if count % 2 == 1 { values[middle] } else { (values[middle - 1] + values[middle]) / 2.0 };
        let spread = values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / count as f64;
        out = [count as f64, values[0], values[count - 1], mean, median, spread.sqrt()];
    }
    Value::Map(["count", "min", "max", "mean", "median", "stdev"].into_iter().zip(out).map(|(name, n)| (name.to_owned(), Value::Num(n))).collect())
}
