//! The card functions against results recorded from the published Intelligent UI library
//! (`functions_cases.json`: statements, an expression, and its value).

use openui_lang::{Map, Value};
use serde_json::Value as J;

use crate::markdown::cards::Page;

/// What `expression` gives inside a program, parsed and checked as an agent's is.
fn value(statements: &str, expression: &str) -> J {
    let page = Page::open(&format!("{statements}root = Table([\"v\"], [[{expression}]])"), &Map::new());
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
    let cases: Vec<(String, String, J)> = serde_json::from_str(include_str!("functions_cases.json")).expect("the recorded cases");
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(statements, expression, expected)| {
            let got = value(statements, expression);
            (!close(&got, expected)).then(|| format!("{} {expression}: {got}, not {expected}", statements.replace('\n', "; ")))
        })
        .collect();
    assert!(cases.len() > 300 && wrong.is_empty(), "{} of {} differ:\n{}", wrong.len(), cases.len(), wrong.join("\n"));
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
