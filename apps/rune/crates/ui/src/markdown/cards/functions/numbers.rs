//! Arithmetic, units and colours.

use openui_lang::{Value, js};

use super::{Args, World, finite};

pub(super) fn call(world: &World, name: &str, args: &Args) -> Result<Option<Value>, String> {
    Ok(Some(match name {
        "Pow" => {
            let (base, exponent) = (args.number("base")?, args.number("exponent")?);
            // JavaScript has no answer for 1 to an unbounded power; Rust says 1.
            finite(if base.abs() == 1.0 && !exponent.is_finite() { f64::NAN } else { base.powf(exponent) })?
        }
        "Sqrt" => match args.number("number")? {
            n if n < 0.0 => Value::Null,
            n => finite(n.sqrt())?,
        },
        "Random" => {
            let (a, b) = (args.number("min")?, args.number("max")?);
            if !a.is_finite() || !b.is_finite() {
                return Err("min and max must be numbers".to_owned());
            }
            let (low, high) = (a.min(b), a.max(b));
            if args.value("integer") != Value::Bool(true) {
                return Ok(Some(Value::Num(low + (world.random)() * (high - low))));
            }
            let (low, high) = (low.ceil(), high.floor());
            if low > high {
                return Err("no whole number between min and max".to_owned());
            }
            Value::Num(low + ((world.random)() * (high - low + 1.0)).floor())
        }
        "Clamp" => {
            let (n, a, b) = (args.number("number")?, args.number("min")?, args.number("max")?);
            finite(n.max(a.min(b)).min(a.max(b)))?
        }
        "Percent" => match (args.number("part")?, args.number("total")?) {
            (_, 0.0) => Value::Num(0.0),
            (part, total) => finite(part / total * 100.0)?,
        },
        "Lerp" => {
            let (a, b, t) = (args.number("a")?, args.number("b")?, args.number("t")?);
            finite(a + (b - a) * t)?
        }
        "Allocate" => {
            let weights: Option<Vec<f64>> = args
                .list("weights")?
                .iter()
                .map(|w| match w {
                    Value::Num(n) if n.is_finite() && *n >= 0.0 => Some(*n),
                    _ => None,
                })
                .collect();
            let weights = weights.filter(|w| !w.is_empty()).ok_or("weights must be zero or more")?;
            allocate(args.number("total")?, &weights, args.optional("decimals"))
        }
        "Payment" => payment(args.number("principal")?, args.number("rate")?, args.number("periods")?, args.text("rateUnit") == Some("decimal"))?,
        "Convert" => convert(args.number("value")?, args.words("from")?, args.words("to")?)?,
        "MixColor" => {
            let (from, to) = (channels(args.words("from")?)?, channels(args.words("to")?)?);
            let share = args.number("t")?.clamp(0.0, 1.0);
            let mixed = from.iter().zip(to).map(|(a, b)| format!("{:02x}", js::round(a + (b - a) * share) as u8));
            Value::Str(std::iter::once("#".to_owned()).chain(mixed).collect())
        }
        _ => return Ok(None),
    }))
}

/// `n` without the digits binary fractions add past the twelfth: 0.1 * 3 is 0.3.
pub(in crate::markdown::cards) fn clean(n: f64) -> f64 {
    if !n.is_finite() || n == 0.0 {
        return n;
    }
    let digits = |n: f64, count: usize| format!("{n:.*e}", count - 1);
    // Half rounds away from zero, and Rust rounds an exact half to even.
    let long = digits(n, 42);
    let half = long.split_once('e').is_some_and(|(mantissa, _)| mantissa.bytes().filter(u8::is_ascii_digit).skip(12).eq(std::iter::once(b'5').chain(std::iter::repeat_n(b'0', 29))));
    digits(if half { f64::from_bits(n.to_bits() + 1) } else { n }, 12).parse().unwrap_or(n)
}

/// `n` to `decimals` places, an exact half away from zero (`Number.prototype.toFixed`).
pub(super) fn fixed(n: f64, decimals: usize) -> String {
    let long = format!("{n:.*}", decimals + 30);
    let half = long.ends_with(&format!("5{}", "0".repeat(29)));
    format!("{:.*}", decimals, if half { f64::from_bits(n.to_bits() + 1) } else { n })
}

/// `total` split by `weights`, rounded so that the parts still add up to it: what is left over
/// goes to the largest remainders.
fn allocate(total: f64, weights: &[f64], decimals: Option<f64>) -> Value {
    let sum: f64 = weights.iter().sum();
    if sum == 0.0 {
        return Value::List(vec![Value::Num(0.0); weights.len()]);
    }
    let places = decimals.filter(|d| d.is_finite()).unwrap_or(2.0);
    let scale = 10f64.powi(js::round(places).clamp(0.0, 6.0) as i32);
    let units = js::round(total.abs() * scale);
    let exact: Vec<f64> = weights.iter().map(|w| units * w / sum).collect();
    let mut parts: Vec<f64> = exact.iter().map(|x| x.floor()).collect();
    let mut left = units - parts.iter().sum::<f64>();
    let mut order: Vec<usize> = (0..parts.len()).collect();
    order.sort_by(|a, b| exact[*b].fract().total_cmp(&exact[*a].fract()));
    for n in order {
        if left <= 0.0 {
            break;
        }
        parts[n] += 1.0;
        left -= 1.0;
    }
    Value::List(parts.into_iter().map(|part| Value::Num(if total < 0.0 { -part } else { part } / scale)).collect())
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

/// A unit's kind, and how many of the kind's base unit (m, kg, l, m/s, m²) it is.
fn unit(name: &str) -> Option<(&'static str, f64)> {
    Some(match name {
        "mm" => ("length", 0.001),
        "cm" => ("length", 0.01),
        "m" => ("length", 1.0),
        "km" => ("length", 1000.0),
        "in" => ("length", 0.0254),
        "ft" => ("length", 0.3048),
        "yd" => ("length", 0.9144),
        "mi" => ("length", 1609.344),
        "mg" => ("mass", 1e-6),
        "g" => ("mass", 0.001),
        "kg" => ("mass", 1.0),
        "oz" => ("mass", 0.028349523125),
        "lb" => ("mass", 0.45359237),
        "st" => ("mass", 6.35029318),
        "ml" => ("volume", 0.001),
        "l" => ("volume", 1.0),
        "tsp" => ("volume", 0.00492892159375),
        "tbsp" => ("volume", 0.0147867647812),
        "floz" => ("volume", 0.0295735295625),
        "cup" => ("volume", 0.2365882365),
        "pt" => ("volume", 0.473176473),
        "qt" => ("volume", 0.946352946),
        "gal" => ("volume", 3.785411784),
        "m/s" => ("speed", 1.0),
        "km/h" => ("speed", 1.0 / 3.6),
        "mph" => ("speed", 0.44704),
        "kn" => ("speed", 0.514444),
        "m2" => ("area", 1.0),
        "km2" => ("area", 1e6),
        "ft2" => ("area", 0.09290304),
        "ha" => ("area", 10000.0),
        "acre" => ("area", 4046.8564224),
        _ => return None,
    })
}

fn convert(value: f64, from: &str, to: &str) -> Result<Value, String> {
    let (a, b) = (js::trim(from).to_lowercase(), js::trim(to).to_lowercase());
    let celsius = match a.as_str() {
        "c" => Some(value),
        "f" => Some((value - 32.0) * 5.0 / 9.0),
        "k" => Some(value - 273.15),
        _ => None,
    };
    match (celsius, b.as_str()) {
        (Some(c), "c") => return finite(c),
        (Some(c), "f") => return finite(c * 9.0 / 5.0 + 32.0),
        (Some(c), "k") => return finite(c + 273.15),
        _ => {}
    }
    match (unit(&a), unit(&b)) {
        (Some((kind, a)), Some((other, b))) if kind == other => finite(value * a / b),
        _ => Err(format!("cannot convert {from} to {to}")),
    }
}

/// `#rgb` or `#rrggbb`, with or without the `#`.
fn channels(color: &str) -> Result<[f64; 3], String> {
    let hex = js::trim(color);
    let hex = hex.strip_prefix('#').unwrap_or(hex);
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) || !matches!(hex.len(), 3 | 6) {
        return Err(format!("not a hex color: {color}"));
    }
    let width = hex.len() / 3;
    Ok([0, 1, 2].map(|n| {
        let part = u8::from_str_radix(&hex[n * width..(n + 1) * width], 16).unwrap_or(0);
        f64::from(if width == 1 { part * 17 } else { part })
    }))
}
