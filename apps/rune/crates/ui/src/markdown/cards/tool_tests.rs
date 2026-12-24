//! Tool cards: a control changes the program's state, everything worked out from it follows,
//! and nothing a program asks for reaches past its own card.

use super::*;

const LOAN: &str = r#"root = Card([head, Grid([sum, rate], 2, 200), chart, sliders])
$amount = 100
$rate = 10
head = Row([Col([Title("Loan", "lg"), Text("What you pay back.", "sm", "muted")], 1), Spacer(), Button("Reset", @Reset($amount, $rate), "ghost", null, "sm")])
total = $amount * (1 + $rate / 100)
sum = Card([Caption("Total"), Title(@Format(total, "currency", 0), "xl")], "soft")
rate = Card([Caption("Rate"), Title(@Format($rate, "percent"), "xl")], "soft")
chart = Chart("area", @Each(@Range(0, 4), "y", {year: "Y" + y, Owed: total - total * y / 3}), "year", ["Owed"])
sliders = Grid([Slider($amount, 0, 1000, 50, "Amount", "$"), Slider($rate, 0, 20, 0.5, "Interest", "%")], 2, 240)"#;

fn shows(rt: &Runtime<S>, words: &str) -> bool {
    texts(rt).iter().any(|t| t == words)
}

fn track(rt: &Runtime<S>, label: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| e.label.as_deref() == Some(label)).unwrap_or_else(|| panic!("the {label} slider")).rect
}

/// Drags the slider `label` from its left end to `to`, a share of its width.
fn drag(rt: &mut Runtime<S>, label: &str, to: f32) {
    let [x, y, w, h] = track(rt, label);
    let y = y + h / 2.0;
    rt.pointer_move(x + 1.0, y);
    rt.pointer_down(x + 1.0, y);
    for step in 1..=8 {
        rt.pointer_move(x + 1.0 + (w * to - 2.0) * step as f32 / 8.0, y);
        rt.frame(1.0 / 30.0);
    }
    rt.pointer_up(x - 1.0 + w * to, y);
    settle(rt);
}

#[test]
fn a_dragged_slider_changes_what_is_worked_out_from_it_and_reset_puts_it_back() {
    let mut rt = drawn(LOAN);
    assert!(is_card(&rt) && shows(&rt, "$110") && shows(&rt, "10%"), "{:?}", texts(&rt));
    assert!(!says(&rt, BROKEN_NOTE));
    drag(&mut rt, "Amount", 1.0);
    assert!(shows(&rt, "$1,100") && shows(&rt, "$1,000"), "the total and the slider's own value: {:?}", texts(&rt));
    drag(&mut rt, "Interest", 1.0);
    assert!(shows(&rt, "$1,200"), "both changes hold: {:?}", texts(&rt));
    assert_eq!(rt.state.views.len(), 1);
    press(&mut rt, "Reset");
    assert!(shows(&rt, "$110") && shows(&rt, "10%"), "{:?}", texts(&rt));
}

#[test]
fn a_slider_lands_on_its_steps() {
    let mut rt = drawn("root = Col([Text(\"at \" + $x), Slider($x, 0, 1, 0.1, \"Share\")])\n$x = 0");
    drag(&mut rt, "Share", 0.7);
    let shown = texts(&rt).into_iter().find(|t| t.starts_with("at ")).expect("the value");
    assert!(shown.len() == "at 0.7".len(), "one decimal, without binary noise: {shown}");
}

#[test]
fn a_choice_and_a_button_change_the_state() {
    let program = "root = Col([Text(\"plan \" + $plan + \", \" + @Plural($n, \"seat\")), SegmentedControl($plan, [\"Free\", {value: \"pro\", label: \"Paid\"}]), Button(\"Add\", @Set($n, $n + 1))])\n$plan = \"Free\"\n$n = 1";
    let mut rt = drawn(program);
    assert!(shows(&rt, "plan Free, 1 seat"), "{:?}", texts(&rt));
    press(&mut rt, "Paid");
    press(&mut rt, "Add");
    press(&mut rt, "Add");
    assert!(shows(&rt, "plan pro, 3 seats"), "{:?}", texts(&rt));
}

#[test]
fn a_button_that_would_leave_the_card_does_nothing() {
    let mut rt = drawn("root = Row([Button(\"Ask\", @ToAssistant(\"hi\")), Button(\"Open\", @OpenUrl(\"https://example.com\")), Button(\"Bare\"), Button(\"Both\", Action([@Set($n, 2), @ToAssistant(\"hi\")]))])\n$n = 1");
    for label in ["Ask", "Open", "Bare", "Both"] {
        press(&mut rt, label);
    }
    assert!(rt.state.views.is_empty());
}

#[test]
fn every_prefix_of_a_streaming_tool_draws_and_never_shows_the_note() {
    let whole = format!("```openui\n{LOAN}");
    let mut rt = open(S { streaming: true, ..S::default() }, 760.0);
    for end in (0..=whole.len()).filter(|n| n % 7 == 0 || *n == whole.len()) {
        rt.update(|s, _| s.reply = whole[..end].to_owned());
        rt.frame(1.0 / 30.0);
        assert!(!says(&rt, BROKEN_NOTE), "at byte {end}");
    }
    settle(&mut rt);
    assert!(shows(&rt, "$110"));
}

#[test]
fn a_tool_stays_inside_a_phone() {
    let phone = open(S { reply: fence(LOAN), ..S::default() }, 340.0);
    for e in phone.elements().into_iter().filter(|e| !e.exiting && e.text.is_some()) {
        assert!(e.rect[0] >= 0.0 && e.rect[0] + e.rect[2] <= 340.5, "{:?} at {:?}", e.text, e.rect);
    }
    assert!(track(&phone, "Interest")[1] > track(&phone, "Amount")[1], "the sliders stack");
    assert!(track(&phone, "Amount")[2] > 240.0, "and take the card's width: {:?}", track(&phone, "Amount"));
}

#[test]
fn a_card_reads_as_the_list_its_names_come_from() {
    for program in ["root = Card([CardHeader(\"Report\")], \"sunk\")", "root = Card([Title(\"Tool\")], \"soft\")", "root = Table([Col(\"Name\", [\"a\"])])", "root = Table([\"Name\", \"Count\"], [[\"a|b\", 3], [Badge(\"New\"), 4]])"] {
        let rt = drawn(program);
        assert!(is_card(&rt) && !says(&rt, BROKEN_NOTE), "{program}: {:?}", texts(&rt));
    }
}

#[test]
fn an_icon_is_left_out_and_said_so() {
    let rt = drawn("root = Row([Icon(\"clock\"), Text(\"Kept\")])");
    assert!(says(&rt, "Kept") && says(&rt, BROKEN_NOTE), "{:?}", texts(&rt));
}

#[test]
fn a_chart_names_each_series_once() {
    for kind in ["area", "line", "bar"] {
        let rt = drawn(&format!("root = Chart(\"{kind}\", [{{m: \"Jan\", Before: 3, After: 2}}, {{m: \"Feb\", Before: 4, After: 1}}], \"m\", [\"Before\", \"After\"])"));
        for name in ["Before", "After"] {
            assert_eq!(texts(&rt).iter().filter(|t| *t == name).count(), 1, "{kind}: {:?}", texts(&rt));
        }
    }
}
