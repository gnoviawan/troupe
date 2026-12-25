use super::{Minute, add_months, day_first_text, field_text, month_cells};

#[test]
fn the_closed_field_matches_the_en_us_datetime_local_text() {
    let night = Minute {
        year: 2026,
        month: 12,
        day: 8,
        hour: 22,
        minute: 13,
    };
    assert_eq!(field_text(night), "12/08/2026, 10:13 PM");
    assert_eq!(
        field_text(Minute {
            hour: 0,
            minute: 5,
            ..night
        }),
        "12/08/2026, 12:05 AM"
    );
    assert_eq!(
        field_text(Minute {
            hour: 12,
            minute: 0,
            ..night
        }),
        "12/08/2026, 12:00 PM"
    );
}

#[test]
fn a_day_first_field_uses_a_24_hour_clock() {
    let night = Minute { year: 2026, month: 12, day: 8, hour: 22, minute: 3 };
    assert_eq!(day_first_text(night), "8 Dec 2026, 22:03");
    assert_eq!(day_first_text(Minute { hour: 0, ..night }), "8 Dec 2026, 00:03");
}

#[test]
fn january_1970_starts_on_thursday() {
    let cells = month_cells(1970, 1);
    assert_eq!(cells[4], Some(1));
    assert_eq!(cells[34], Some(31));
    assert_eq!(cells[0], None);
    assert_eq!(cells[35], None);
}

#[test]
fn december_2026_starts_on_tuesday_and_has_31_days() {
    let cells = month_cells(2026, 12);
    assert_eq!(cells[2], Some(1));
    assert_eq!(cells[9], Some(8));
    assert_eq!(cells[32], Some(31));
    assert_eq!(cells[33], None);
}

#[test]
fn months_wrap_the_year() {
    assert_eq!(add_months(2026, 12, 1), (2027, 1));
    assert_eq!(add_months(2026, 1, -1), (2025, 12));
}

fn open_picker(_: &(), _cx: &mut rune::Cx<()>) -> rune::El {
    let t = theme::tokens("termul", true);
    let mut layer = Vec::new();
    let value = Minute {
        year: 2026,
        month: 12,
        day: 8,
        hour: 22,
        minute: 13,
    };
    let field = super::DateTimeField::new("due")
        .label("Due")
        .value(value)
        .open(true)
        .on_change(|_: &mut (), _| {})
        .on_close(|_: &mut ()| {})
        .build(t, &mut layer);
    super::super::root(rune::col().padding(16.0).child(field), layer)
}

fn a11y_find<'a>(node: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    if node.get("key").and_then(serde_json::Value::as_str) == Some(key) {
        return Some(node);
    }
    node.get("children")?.as_array()?.iter().find_map(|child| a11y_find(child, key))
}

fn states(node: &serde_json::Value) -> Vec<&str> {
    node["states"].as_array().map_or(Vec::new(), |s| s.iter().filter_map(serde_json::Value::as_str).collect())
}

/// `aria-selected` is not valid on a `button`, so a picked day said so to nobody: the day is a
/// toggle button and the picked one is pressed.
#[test]
fn the_picked_day_reads_as_a_pressed_button() {
    let mut rt = rune::Runtime::new((), open_picker, (600.0, 700.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    let tree: serde_json::Value = serde_json::from_str(&rt.accessibility_json().to_string()).expect("the tree is JSON");
    let picked = a11y_find(&tree, "due-day-8").unwrap_or_else(|| panic!("the picked day: {tree}"));
    assert_eq!(picked.get("role").and_then(serde_json::Value::as_str), Some("button"), "{picked}");
    assert!(states(picked).contains(&"checked"), "the picked day is pressed: {picked}");
    let other = a11y_find(&tree, "due-day-9").expect("another day");
    assert!(states(other).contains(&"unchecked"), "the others are not: {other}");
    assert!(!states(picked).contains(&"selected"), "no selected state on a button: {picked}");
}
