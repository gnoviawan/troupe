//! Forms: what the reader enters stays where it was entered, a send checks it first, and goes
//! with what every field holds.

use rune::{Key, KeyEvent, Mods};

use super::*;

const TRIP: &str = r#"root = Form([Input($city, "City", "text", "Where to?", {required: true}), Input($nights, "Nights", "number", "", {min: 1, max: 30}), Select($room, ["Single", {value: "dbl", label: "Double"}], "Room", "Pick a room"), Checkbox($sea, "Sea view"), RadioGroup($pay, ["Card", {value: "cash", label: "Cash", description: "At the desk"}], "Pay with"), TextArea($note, "Note"), Button("Book", @ToAssistant("Book a room"))])
$city = ""
$nights = 2
$room = ""
$sea = false
$pay = "Card"
$note = """#;

pub(super) fn field(rt: &Runtime<S>, label: &str) -> [f32; 4] {
    let fields = ["textbox", "spinbutton", "combobox"];
    rt.elements().into_iter().find(|e| fields.contains(&e.role) && e.label.as_deref() == Some(label)).unwrap_or_else(|| panic!("the {label} field")).rect
}

pub(super) fn press_at(rt: &mut Runtime<S>, [x, y, w, h]: [f32; 4]) {
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn key(rt: &mut Runtime<S>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    settle(rt);
}

pub(super) fn write(rt: &mut Runtime<S>, label: &str, words: &str) {
    let at = field(rt, label);
    press_at(rt, at);
    rt.key(KeyEvent { key: Key::End, mods: Mods::default() });
    rt.paste(words);
    settle(rt);
}

#[test]
fn a_send_waits_for_its_fields_and_takes_what_they_hold() {
    let mut rt = drawn(TRIP);
    assert!(!says(&rt, BROKEN_NOTE) && !says(&rt, "This field is required"), "{:?}", texts(&rt));
    press(&mut rt, "Book");
    assert!(rt.state.asks.is_empty() && says(&rt, "This field is required"), "{:?}", texts(&rt));
    write(&mut rt, "City", "Oslo");
    assert!(!says(&rt, "This field is required"));
    press(&mut rt, "Sea view");
    press(&mut rt, "Cash");
    let room = field(&rt, "Room");
    press_at(&mut rt, room);
    press(&mut rt, "Double");
    press(&mut rt, "Book");
    let sent = "Book a room\n- City: Oslo\n- Nights: 2\n- Room: dbl\n- Sea view: yes\n- Pay with: cash";
    assert_eq!(rt.state.asks, [CardAsk::Send(sent.into())]);
}

#[test]
fn a_number_out_of_its_range_is_said_so() {
    let mut rt = drawn(TRIP);
    write(&mut rt, "City", "Oslo");
    write(&mut rt, "Nights", "00");
    press(&mut rt, "Book");
    assert!(rt.state.asks.is_empty(), "200 nights: {:?}", rt.state.asks);
}

#[test]
fn return_in_a_field_sends_a_form_with_one_button_to_do_it() {
    let mut rt = drawn(TRIP);
    write(&mut rt, "City", "Rome");
    key(&mut rt, Key::Enter);
    assert!(matches!(rt.state.asks.as_slice(), [CardAsk::Send(words)] if words.contains("- City: Rome")), "{:?}", rt.state.asks);
}

#[test]
fn what_is_typed_changes_what_is_worked_out_from_it() {
    let mut rt = drawn("root = Col([Input($n, \"Amount\", \"number\"), Text(\"twice \" + $n * 2)])\n$n = 4");
    write(&mut rt, "Amount", "0");
    assert!(says(&rt, "twice 80"), "{:?}", texts(&rt));
}

#[test]
fn a_date_is_picked_from_its_month_within_its_limits() {
    let mut rt = drawn("root = Col([DatePicker($d, \"Leave\", \"2026-12-10\", \"2026-12-20\"), Text(\"on \" + $d)])\n$d = \"\"");
    assert!(says(&rt, "Choose a date"));
    let at = field(&rt, "Leave");
    press_at(&mut rt, at);
    let day = |rt: &Runtime<S>, name: &str| rt.elements().into_iter().find(|e| e.role == "button" && e.label.as_deref() == Some(name)).map(|e| e.rect);
    assert!(day(&rt, "December 9, 2026").is_none(), "before its first day");
    let at = day(&rt, "December 12, 2026").expect("a day within them");
    press_at(&mut rt, at);
    assert!(says(&rt, "on 2026-12-12") && says(&rt, "12/12/2026"), "{:?}", texts(&rt));
}

#[test]
fn a_timer_counts_down_while_the_app_ticks_it() {
    let mut rt = drawn("root = Timer($s, \"Tea\")\n$s = 90");
    assert!(says(&rt, "1:30"));
    let start = rt.elements().into_iter().find(|e| e.label.as_deref() == Some("Start")).expect("the start button").rect;
    press_at(&mut rt, start);
    let tick = |rt: &mut Runtime<S>, now: f64| {
        let mut next = (false, None);
        rt.update(|s, _| next = s.views.values_mut().next().expect("the card's view").tick(now));
        settle(rt);
        next
    };
    assert_eq!(tick(&mut rt, 100.0), (false, Some(101.0)));
    assert_eq!(tick(&mut rt, 103.5), (true, Some(104.0)), "three seconds passed");
    assert!(says(&rt, "1:27"), "{:?}", texts(&rt));
    assert_eq!(tick(&mut rt, 300.0), (true, None), "it stops at nothing");
    assert!(says(&rt, "0:00"));
}

#[test]
fn a_form_stays_inside_a_phone() {
    let phone = open(S { reply: fence(TRIP), ..S::default() }, 340.0);
    for e in phone.elements().into_iter().filter(|e| !e.exiting && (e.text.is_some() || e.focusable)) {
        assert!(e.rect[0] >= 0.0 && e.rect[0] + e.rect[2] <= 340.5, "{:?} {:?} at {:?}", e.text, e.label, e.rect);
    }
}
