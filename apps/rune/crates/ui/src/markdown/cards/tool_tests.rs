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
fn a_tables_cell_holds_a_button_that_works() {
    let mut rt = drawn("root = Card([Table([\"Plan\", \"Seats\", \"\"], [[\"Team\", 12, Button(\"Add a seat\", @Set($n, $n + 1))]]), Text(\"added \" + $n)])\n$n = 0");
    assert!(!says(&rt, BROKEN_NOTE) && shows(&rt, "Team"), "{:?}", texts(&rt));
    press(&mut rt, "Add a seat");
    assert!(shows(&rt, "added 1"), "{:?}", texts(&rt));
}

#[test]
fn a_column_of_short_numbers_leaves_its_room_to_the_others() {
    let rt = drawn("root = Card([Text(\"Issues\"), Table([\"No.\", \"Title\", \"Updated\", \"\"], [[41, \"Cart total ignores a coupon\", \"Oct 2, 2026\", Button(\"Close\", @Set($n, 1))]])])\n$n = 0");
    let [start, title, updated] = ["Issues", "Title", "Updated"].map(|words| rect(&rt, words)[0]);
    assert!((title - start) * 1.5 < updated - title, "{start} {title} {updated}");
}

#[test]
fn a_drawing_takes_the_room_its_view_box_asks_for() {
    for width in ["", ", \"100%\""] {
        let rt = drawn(&format!("root = Col([Svg([Circle(50, 25, 20), SvgText(\"Hub\", 50, 40, 5)], \"0 0 100 50\", \"A wheel\"{width}), Text(\"Under it\")])"));
        let picture = rt.elements().into_iter().find(|e| e.role == "image" && e.label.as_deref() == Some("A wheel")).expect("the drawing").rect;
        assert!(picture[2] >= 280.0 && (picture[2] / picture[3] - 2.0).abs() < 0.02, "{picture:?}");
        let words = rect(&rt, "Hub");
        assert!(words[1] > picture[1] + picture[3] / 2.0 && rect(&rt, "Under it")[1] >= picture[1] + picture[3], "{words:?}");
    }
}

#[test]
fn a_picture_keeps_its_shape_before_it_loads() {
    let rt = drawn("root = Col([Image(\"https://example.com/a.png\", \"A cat\", 2), Text(\"Under it\")])");
    let picture = rt.elements().into_iter().find(|e| e.role == "image" && e.label.as_deref() == Some("A cat")).expect("the picture").rect;
    assert!(picture[2] > 300.0 && (picture[2] / picture[3] - 2.0).abs() < 0.02, "{picture:?}");
    assert!(rect(&rt, "Under it")[1] >= picture[1] + picture[3], "nothing lies over it");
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
fn a_button_asks_the_app_for_what_reaches_past_its_card() {
    let mut rt = drawn(
        "root = Col([Text(\"n \" + $n), Button(\"Ask\", @ToAssistant(\"hi \" + $n)), Button(\"Bare\"), Button(\"Both\", Action([@Set($n, 2), @ToAssistant(\"two\")])), Button(\"Open\", @OpenUrl(\"https://example.com\")), Button(\"Script\", @OpenUrl(\"javascript:alert(1)\")), Button(\"Copy\", @CopyToClipboard(\"milk\"))])\n$n = 1",
    );
    for label in ["Ask", "Bare", "Both", "Open", "Script", "Copy"] {
        press(&mut rt, label);
    }
    let asked = [CardAsk::Send("hi 1".into()), CardAsk::Send("Bare".into()), CardAsk::Send("two".into()), CardAsk::OpenUrl("https://example.com".into()), CardAsk::Copy("milk".into())];
    assert_eq!(rt.state.asks, asked, "a script address opens nothing");
    assert!(shows(&rt, "n 2"));
}

#[test]
fn a_button_sends_nothing_while_its_reply_still_arrives() {
    let reply = "```openui\nroot = Col([Text(\"n \" + $n), Button(\"Ask\", @ToAssistant(\"hi\")), Button(\"Add\", @Set($n, $n + 1))])\n$n = 1\n```\n";
    let mut rt = open(S { reply: reply.into(), streaming: true, ..S::default() }, 760.0);
    press(&mut rt, "Ask");
    press(&mut rt, "Add");
    assert!(rt.state.asks.is_empty() && shows(&rt, "n 2"), "{:?} {:?}", rt.state.asks, texts(&rt));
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
fn a_component_not_drawn_yet_is_left_out_and_said_so() {
    let rt = drawn("root = Row([SearchImage(\"cats\"), Text(\"Kept\")])");
    assert!(says(&rt, "Kept") && says(&rt, BROKEN_NOTE), "{:?}", texts(&rt));
}

#[test]
fn what_a_card_only_shows_draws_without_the_note() {
    let rt = drawn(
        r##"root = Col([Box([Text("Boxed")], "row", 2, 3, "#0f766e", "lg", true), List(["First", ListItem("Second", "More on it", "9:00", [Badge("Tag", "purple", "clock")])], "number", true), Quote("Said so", "Someone"), Code("let a = 1", "rust"), Markdown("**Bold** words"), Label("A label"), Link("Docs", "https://example.com/docs"), Icon("map-pin", "lg", "info"), Image("https://example.com/a.png", "A hill"), Carousel([Card([Text("One")]), Card([Text("Two")])]), YouTube("dQw4w9WgXcQ", "A song"), Celebration(true), Text("Done", null, null, null, true, true)])"##,
    );
    for words in ["Boxed", "First", "Second", "More on it", "9:00", "Tag", "Said so", "Someone", "let a = 1", "A label", "Docs", "A hill", "One", "Two", "A song", "Done"] {
        assert!(says(&rt, words), "{words:?} is not drawn: {:?}", texts(&rt));
    }
    assert!(!says(&rt, BROKEN_NOTE));
}

#[test]
fn a_link_opens_through_the_app_and_only_a_web_address() {
    let mut rt = drawn("root = Col([Link(\"Docs\", \"https://example.com/docs\"), Link(\"Local\", \"file:///etc/passwd\")])");
    press(&mut rt, "Docs");
    press(&mut rt, "Local");
    assert_eq!(rt.state.links, [LinkTarget::Url("https://example.com/docs".into())]);
}

#[test]
fn a_flashcard_turns_over_and_back() {
    let mut rt = drawn("root = Flashcard(\"Capital of France?\", \"Paris\")");
    assert!(shows(&rt, "Capital of France?") && !shows(&rt, "Paris"));
    press(&mut rt, "Capital of France?");
    assert!(shows(&rt, "Paris") && !shows(&rt, "Capital of France?"));
    press(&mut rt, "Paris");
    assert!(shows(&rt, "Capital of France?"));
}

#[test]
fn a_popover_opens_over_the_page_and_closes() {
    let mut rt = drawn("root = Col([Popover(\"APR\", \"What a loan costs in a year.\")])");
    assert!(!says(&rt, "What a loan costs"));
    press(&mut rt, "APR");
    assert!(says(&rt, "What a loan costs"), "{:?}", texts(&rt));
    let (words, panel) = (rect(&rt, "APR"), rect(&rt, "What a loan costs in a year."));
    assert!(panel[1] >= words[1] + words[3] && panel[1] < words[1] + 80.0 && (panel[0] - words[0]).abs() < 40.0, "under its words: {words:?} {panel:?}");
    rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
    settle(&mut rt);
    assert!(!says(&rt, "What a loan costs"));
}

#[test]
fn a_pressable_box_is_one_button() {
    let mut rt = drawn("root = Grid(@Each([\"S\", \"M\"], \"size\", Pressable([Text(\"Size \" + size)], @Set($size, size), $size == size)), 2)\n$size = \"S\"");
    press(&mut rt, "Size M");
    let state = rt.state.views.values().next().expect("the card's view").state.clone();
    assert_eq!(state.get("$size"), Some(&openui_lang::Value::Str("M".into())), "{state:?}");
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

#[test]
fn every_kind_of_chart_draws_what_its_rows_hold() {
    for (kind, stacked) in [("bar", true), ("area", false), ("area", true), ("pie", false), ("donut", false), ("scatter", false)] {
        let rt = drawn(&format!("root = Chart(\"{kind}\", [{{m: \"1\", Rent: 300, Food: \"$1,00\"}}, {{m: \"2\", Rent: 100, Food: 50}}], \"m\", [\"Rent\", \"Food\"], null, {stacked})"));
        assert!(is_card(&rt) && !says(&rt, BROKEN_NOTE), "{kind}: {:?}", texts(&rt));
        let said: Vec<String> = rt.elements().into_iter().filter_map(|e| e.label).collect();
        let words = match kind {
            "pie" | "donut" => "300 · 75%",
            "scatter" => "Rent, m 1, value 300",
            _ => "1: Rent 300, Food 100",
        };
        assert!(says(&rt, words) || said.iter().any(|s| s == words), "{kind}: {:?} {said:?}", texts(&rt));
    }
}

#[test]
fn a_pie_with_many_slices_counts_the_small_ones_together() {
    let rt = drawn("root = Chart(\"pie\", @Each(@Range(1, 10), \"n\", {name: \"P\" + n, share: n}), \"name\", [\"share\"], \"number\")");
    assert!(says(&rt, "P9") && says(&rt, "Other (4)") && !says(&rt, "P4"), "{:?}", texts(&rt));
}

#[test]
fn a_formula_draws_in_a_card_and_an_empty_one_is_left_out() {
    let rt = drawn(r#"root = Col([Math("E = mc^2"), Text([Text("so"), Math("c^2", true)]), Markdown("Then $$x$$")])"#);
    assert!(shows(&rt, "so") && !says(&rt, BROKEN_NOTE), "{:?}", texts(&rt));
    let rt = drawn(r#"root = Col([Math(""), Text("Kept")])"#);
    assert!(says(&rt, "Kept"), "{:?}", texts(&rt));
}

#[test]
fn a_page_gets_a_place_as_tall_as_it_is_and_waits_for_the_reply_to_end() {
    let place = |rt: &Runtime<S>| rt.elements().iter().find(|e| e.label.as_deref() == Some("Game")).map(|e| e.rect[3]);
    let program = |height: &str| format!("$n = 500\nroot = Col([HtmlView(\"<b>x</b>\", {height}, \"Game\", {{level: $n}})])");
    assert_eq!(place(&drawn(&program("null"))), Some(502.0), "as tall as it measured, and its border");
    assert_eq!(place(&drawn(&program("120"))), Some(120.0), "as tall as it says");
    let named = drawn(&program("120")).elements().into_iter().any(|e| e.key.is_some_and(|key| key.ends_with("-page")));
    assert!(named, "the app finds its place by its key");
    let rt = open(S { reply: fence(&program("null")), streaming: true, ..S::default() }, 760.0);
    assert!(place(&rt).is_none() && says(&rt, "Preparing"), "{:?}", texts(&rt));
}

#[test]
fn a_pages_policy_comes_before_the_agents_markup() {
    let page = CardPage { key: String::new(), html: "<p>mine</p>".to_owned(), title: String::new(), height: None, data: Vec::new() };
    let document = page.document(true);
    let (policy, mine) = (document.find("default-src 'none'").expect("a policy"), document.find("<p>mine</p>").expect("the markup"));
    assert!(policy < document.find("<script>").expect("the helper") && policy < mine);
}

#[test]
fn a_drawing_places_its_labels_in_its_own_units() {
    let rt = drawn(
        "root = Svg([Rect(0, 0, 200, 100, \"surface\"), G([Circle(20, 20, 10, \"#f00\")], \"translate(10 0)\"), Path(\"M0 0 L10 10\", null, \"info\"), SvgText(\"left\", 0, 50), SvgText(\"middle\", 100, 50, 12, null, \"middle\")], \"0 0 200 100\", \"Two labels\", 400)",
    );
    assert!(!says(&rt, BROKEN_NOTE), "{:?}", texts(&rt));
    let (left, middle) = (rect(&rt, "left"), rect(&rt, "middle"));
    assert!((middle[0] + middle[2] / 2.0 - left[0] - 200.0).abs() < 1.0, "the middle of a drawing 400 wide: {left:?} {middle:?}");
    assert!(rt.elements().iter().any(|e| e.label.as_deref() == Some("Two labels")));
}

/// The drawing named "A wheel", and the label "Hub" in it.
fn hub(shapes: &str, rest: &str) -> ([f32; 4], [f32; 4]) {
    let rt = drawn(&format!("root = Col([Svg([{shapes}], \"0 0 100 100\", \"A wheel\", {rest}), Text(\"Under it\")])"));
    let picture = rt.elements().into_iter().find(|e| e.role == "image" && e.label.as_deref() == Some("A wheel")).expect("the drawing").rect;
    (picture, rect(&rt, "Hub"))
}

#[test]
fn a_label_is_as_large_as_its_drawing_and_its_group_make_it() {
    let (picture, words) = hub("SvgText(\"Hub\", 50, 50, 10)", "100");
    assert!((picture[2] - 100.0).abs() < 1.0 && (words[3] - 12.0).abs() < 1.0, "{picture:?} {words:?}");
    assert!((words[0] - picture[0] - 50.0).abs() < 1.0, "{picture:?} {words:?}");
    let (picture, words) = hub("G([SvgText(\"Hub\", 10, 10, 10)], \"scale(2)\")", "100");
    assert!((words[3] - 24.0).abs() < 1.0 && (words[0] - picture[0] - 20.0).abs() < 1.0, "{picture:?} {words:?}");
}

#[test]
fn a_label_outside_its_drawing_stays_there() {
    let (picture, words) = hub("SvgText(\"Hub\", -5, 50, 10)", "100");
    assert!((words[0] - picture[0] + 5.0).abs() < 1.0, "{picture:?} {words:?}");
}

#[test]
fn a_drawing_takes_the_height_it_states_and_stays_in_the_middle() {
    let (picture, words) = hub("SvgText(\"Hub\", 0, 50, 10)", "200, 80");
    assert!((picture[2] - 200.0).abs() < 1.0 && (picture[3] - 80.0).abs() < 1.0, "{picture:?}");
    assert!((words[0] - picture[0] - 60.0).abs() < 1.0, "80 px of units in the middle of 200: {picture:?} {words:?}");
}

#[test]
fn a_path_too_long_to_draw_is_said_to_be_left_out() {
    let rt = drawn(&format!("root = Svg([Circle(5, 5, 5), Path(\"M0 0{}\")], \"0 0 10 10\")", " L1 1".repeat(4100)));
    assert!(is_card(&rt) && says(&rt, BROKEN_NOTE), "{:?}", texts(&rt));
}

#[test]
fn a_chart_without_columns_named_puts_names_along_the_axis() {
    let rt = drawn("root = Chart(\"pie\", [{sales: \"30\", month: \"Jan\"}, {sales: \"10\", month: \"Feb\"}])");
    assert!(says(&rt, "Jan") && says(&rt, "75%"), "{:?}", texts(&rt));
}

#[test]
fn a_pie_of_huge_values_still_has_shares() {
    let rt = drawn("root = Chart(\"pie\", [{n: \"a\", v: \"3e38\"}, {n: \"b\", v: \"3e38\"}], \"n\", [\"v\"], \"percent\")");
    assert_eq!(texts(&rt).iter().filter(|t| *t == "50%").count(), 2, "{:?}", texts(&rt));
}

#[test]
fn a_huge_drawing_is_cut_off() {
    let rt = drawn("root = Svg(@Each(@Range(1, 1500), \"n\", Circle(n, n, 1)), \"0 0 10 10\")");
    assert!(is_card(&rt) && says(&rt, BROKEN_NOTE));
}

#[test]
fn a_page_asks_nothing_of_the_network_but_the_script_cdns() {
    let page = CardPage { key: "k".into(), html: "<b>x</b>".into(), title: "Game".into(), height: None, data: Vec::new() };
    let document = page.document(false);
    let policy = document.split("content=\"").nth(1).and_then(|rest| rest.split('"').next()).expect("a policy");
    let hosts: std::collections::BTreeSet<&str> = policy.split([' ', ';']).filter(|word| word.starts_with("http")).collect();
    assert_eq!(hosts.into_iter().collect::<Vec<_>>(), ["https://cdn.jsdelivr.net", "https://cdnjs.cloudflare.com", "https://esm.sh", "https://unpkg.com"]);
    assert!(policy.contains("img-src data: blob:;"), "{policy}");
}
