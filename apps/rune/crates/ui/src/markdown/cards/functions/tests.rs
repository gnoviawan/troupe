//! The card functions against results recorded from the published Intelligent UI library
//! (`cases.json`: statements, an expression, its value, and the clock or random numbers it had).

use std::cell::{Cell, RefCell};

use openui_lang::Value;
use serde_json::Value as J;

use super::{World, call_in};
use crate::markdown::cards::{CardView, Page};

thread_local! {
    static OFFSET: Cell<f64> = const { Cell::new(0.0) };
    static DRAWS: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) };
}

/// The recording's clock (2026-10-09T21:30Z), its random numbers, and a zone `OFFSET` minutes on.
const RECORDED: World = World {
    now: || 1_791_581_400_000.0,
    offset: |_| OFFSET.get() * 60_000.0,
    random: || {
        DRAWS.with_borrow_mut(|draws| {
            draws.rotate_left(1);
            draws.last().copied().unwrap_or(0.5)
        })
    },
};

/// What `expression` gives inside a program, parsed and checked as an agent's is.
fn value(statements: &str, expression: &str) -> J {
    let mut page = Page::open(&format!("{statements}root = Table([\"v\"], [[{expression}]])"), "card", &CardView::default(), false);
    page.runtime.functions = |name, args| call_in(&RECORDED, name, args);
    let (root, _) = page.runtime.tree();
    match root.as_ref().and_then(|root| root.props.get("rows")) {
        Some(Value::List(rows)) => match rows.first() {
            Some(Value::List(cells)) => cells.first().map_or(J::Null, Value::to_json),
            _ => J::Null,
        },
        _ => J::Null,
    }
}

/// Equal, with numbers to twelve digits: the last bits of a power differ between engines.
fn close(a: &J, b: &J) -> bool {
    match (a, b) {
        (J::Number(a), J::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap_or(f64::NAN), b.as_f64().unwrap_or(f64::NAN));
            (a - b).abs() <= 1e-12 * a.abs().max(b.abs())
        }
        (J::Array(a), J::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| close(a, b)),
        (J::Object(a), J::Object(b)) => a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|other| close(v, other))),
        _ => a == b,
    }
}

#[test]
fn functions_give_the_published_librarys_results() {
    let cases: Vec<Vec<J>> = serde_json::from_str(include_str!("cases.json")).expect("the recorded cases");
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let (statements, expression, expected) = (case[0].as_str()?, case[1].as_str()?, &case[2]);
            let world = case.get(3);
            OFFSET.set(world.and_then(|w| w["offset"].as_f64()).unwrap_or(0.0));
            DRAWS.set(world.and_then(|w| w["draws"].as_array()).into_iter().flatten().filter_map(J::as_f64).collect());
            let got = value(statements, expression);
            (!close(&got, expected)).then(|| format!("{} {expression}: {got}, not {expected}", statements.replace('\n', "; ")))
        })
        .collect();
    assert!(cases.len() > 1000 && wrong.is_empty(), "{} of {} differ:\n{}", wrong.len(), cases.len(), wrong.join("\n"));
}

#[test]
fn amounts_read_as_their_currency_writes_them() {
    let shown = |args: &str| value("", &format!("@Format({args})"));
    assert_eq!(shown("1234.5, \"currency\""), "$1,234.50");
    assert_eq!(shown("1234.5, \"currency\", 0, \"yen\""), "¥1,235");
    assert_eq!(shown("1234.5, \"currency\", null, \"JPY\""), "¥1,235");
    assert_eq!(shown("1500000, \"currency\", 0, \"IDR\""), "IDR\u{a0}1,500,000");
    assert_eq!(shown("-0.001"), "0", "no minus on zero");
}

/// A clock that is an hour ahead until 01:00Z on 2026-10-25, then on UTC, as London's is.
#[test]
fn a_time_without_a_zone_is_read_on_the_readers_clock() {
    const LONDON: World = World { now: || 0.0, offset: |at| if at < 1_792_890_000_000.0 { 3_600_000.0 } else { 0.0 }, random: || 0.0 };
    let shown = |date: &str| {
        let args = [("date", date), ("style", "datetime")].map(|(k, v)| (k.to_owned(), Value::Str(v.to_owned())));
        call_in(&LONDON, "FormatDate", &args.into_iter().collect())
    };
    let at = |text: &str| Ok(Value::Str(text.to_owned()));
    assert_eq!(shown("2026-10-24T21:30Z"), at("Oct 24, 10:30 PM"));
    assert_eq!(shown("2026-10-25T21:30Z"), at("Oct 25, 9:30 PM"));
    for same in ["2026-10-24T21:30", "2026-10-25T00:30", "2026-10-25T01:30", "2026-10-25T09:05"] {
        let (day, time) = same.split_once('T').expect("a time");
        let hour: u32 = time[..2].parse().expect("an hour");
        let (clock, half) = ((hour + 11) % 12 + 1, if hour < 12 { "AM" } else { "PM" });
        assert_eq!(shown(same), at(&format!("Oct {}, {clock}:{} {half}", &day[8..], &time[3..])), "{same}");
    }
}
