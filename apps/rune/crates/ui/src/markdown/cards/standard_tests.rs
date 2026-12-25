//! The standard library's components: fields that keep and send what that library keeps, blocks
//! whose presses send what was pressed, dialogs and notices over a card, and every chart.

use super::form::{field, press_at, write};
use super::*;

fn asks(rt: &Runtime<S>) -> Vec<String> {
    rt.state.asks.iter().map(|ask| if let CardAsk::Send(words) = ask { words.clone() } else { format!("{ask:?}") }).collect()
}

pub(super) const VISIT: &str = r#"root = Card([form])
form = Form("visit", Buttons([Button("Book", null, "primary"), Button("Skip", Action([@ToAssistant("Skip it")]), "secondary")]), [who, size, days, extras, news, colour, plan])
who = FormControl("Your name", Input("who", "Name", "text", {required: true}), "As on the ticket")
size = FormControl("Party", Slider("size", "discrete", 1, 9, 1, [2]))
days = FormControl("Stay", RadioGroup("days", [RadioItem("One night", "", "1"), RadioItem("A week", "Seven nights", "7")], "1"))
extras = FormControl("Extras", CheckBoxGroup("extras", [CheckBoxItem("Breakfast", "", "food", true), CheckBoxItem("Parking", "", "car")]))
news = SwitchGroup("news", [SwitchItem("Send me news", "", "mail")])
colour = FormControl("Colours", Chips("colour", "multiple", [ChipItem("r", "Red"), ChipItem("b", "Blue")], null, ["b"]))
plan = FormControl("Plan", OptionCards("plan", "single", [OptionCard("s", "Simple", "Room only", Icon("bed")), OptionCard("f", "Full", "All meals")]))"#;

#[test]
fn a_form_sends_every_field_once_the_required_one_is_filled() {
    let mut rt = drawn(VISIT);
    assert!(!says(&rt, BROKEN_NOTE), "{:?}", texts(&rt));
    assert!(says(&rt, "As on the ticket"));
    press(&mut rt, "Book");
    assert!(rt.state.asks.is_empty() && says(&rt, "This field is required"), "{:?}", texts(&rt));
    write(&mut rt, "Your name", "Ana");
    for pick in ["A week", "Parking", "Send me news", "Red", "Full"] {
        press(&mut rt, pick);
    }
    press(&mut rt, "Book");
    let sent = "Book\n- Your name: Ana\n- Party: 2\n- Stay: 7\n- Extras: food, car\n- news: mail\n- Colours: b, r\n- Plan: f";
    assert_eq!(asks(&rt), [sent]);
}

#[test]
fn only_a_primary_button_waits_for_the_form() {
    let mut rt = drawn(VISIT);
    press(&mut rt, "Skip");
    assert!(asks(&rt)[0].starts_with("Skip it\n- Party: 2"), "{:?}", asks(&rt));
}

#[test]
fn tags_in_a_row_share_a_line() {
    let rt = drawn(r#"root = Stack([Tag("New"), Tag("Old")], "row")"#);
    let (new, old) = (rect(&rt, "New"), rect(&rt, "Old"));
    assert!(new[1] == old[1] && old[0] > new[0], "{new:?} {old:?}");
}

#[test]
fn a_password_stays_out_of_the_message() {
    let mut rt = drawn(r#"root = Form("in", Buttons([Button("Go")]), [FormControl("Secret", Input("pw", "", "password"))])"#);
    // The toolkit lists a password field without its label.
    let at = rt.elements().into_iter().find(|e| e.role == "textbox").expect("the field").rect;
    press_at(&mut rt, at);
    rt.paste("hunter2");
    settle(&mut rt);
    assert!(!says(&rt, "hunter2"), "{:?}", texts(&rt));
    press(&mut rt, "Go");
    assert_eq!(asks(&rt), ["Go\n- Secret: (entered, not sent)"]);
}

#[test]
fn a_bound_field_changes_what_the_card_shows() {
    let mut rt = drawn("root = Stack([SwitchGroup(\"s\", [SwitchItem(\"Details\", \"\", \"on\")], \"clear\", $show), $show.on ? TextContent(\"Shown now\") : null])\n$show = {on: false}");
    assert!(!says(&rt, "Shown now"));
    press(&mut rt, "Details");
    assert!(says(&rt, "Shown now"), "{:?}", texts(&rt));
}

#[test]
fn a_dialog_opens_over_the_page_and_closes() {
    let mut rt = drawn("root = Stack([Button(\"Edit\", Action([@Set($open, true)])), Modal(\"Edit it\", $open, [TextContent(\"Inside\"), Select(\"room\", [SelectItem(\"a\", \"Attic\"), SelectItem(\"b\", \"Barn\")], \"Pick a room\")])])\n$open = false");
    assert!(!says(&rt, "Inside"));
    press(&mut rt, "Edit");
    assert!(says(&rt, "Edit it") && says(&rt, "Inside"), "{:?}", texts(&rt));
    let room = field(&rt, "Pick a room");
    press_at(&mut rt, room);
    press(&mut rt, "Barn");
    assert!(says(&rt, "Inside") && !says(&rt, "Attic"), "the list closed, the dialog did not: {:?}", texts(&rt));
    let close = rt.elements().into_iter().find(|e| e.label.as_deref() == Some("Close")).expect("the close button").rect;
    press_at(&mut rt, close);
    assert!(!says(&rt, "Inside"));
}

#[test]
fn a_notice_hides_itself_after_three_seconds() {
    let mut rt = drawn("root = Stack([Button(\"Save\", Action([@Set($saved, true)])), Callout(\"success\", \"Saved\", \"All **done**.\", $saved)])\n$saved = false");
    assert!(!says(&rt, "Saved"));
    press(&mut rt, "Save");
    assert!(says(&rt, "Saved"));
    let tick = |rt: &mut Runtime<S>, now: f64| {
        let mut due = None;
        rt.update(|s, _| due = s.views.values_mut().next().expect("the card").tick(now).1);
        settle(rt);
        due
    };
    assert_eq!(tick(&mut rt, 10.0), Some(13.0));
    assert!(says(&rt, "Saved"));
    assert_eq!(tick(&mut rt, 13.0), None);
    assert!(!says(&rt, "Saved"));
}

#[test]
fn sections_open_side_by_side_and_the_first_one_starts_open() {
    let mut rt = drawn(r#"root = SectionBlock([SectionItem("a", "First", [TextContent("In first")]), SectionItem("b", "Second", [TextContent("In second")])])"#);
    assert!(says(&rt, "In first") && !says(&rt, "In second"));
    press(&mut rt, "Second");
    assert!(says(&rt, "In first") && says(&rt, "In second"));
    press(&mut rt, "First");
    assert!(!says(&rt, "In first") && says(&rt, "In second"));
}

#[test]
fn a_press_sends_the_follow_up_the_line_or_the_card_it_was_on() {
    let mut rt = drawn(
        r#"root = Stack([FollowUpBlock([FollowUpItem("Tell me more")]), ListBlock([ListItem("Plain"), ListItem("Paris", "France", null, "Go", Action([@ToAssistant("Plan a trip")]))]), tiles])
tiles = SnippetCardBlock([SnippetCardItem("x", IconText(Icon("sun"), "info", "m", "Sunny"), Text("number", "31")), SnippetCardItem("y", IconText(Icon("cloud"), "info", "m", "Cloudy"))], "grid", true, Action([@ToAssistant("Weather")]))"#,
    );
    assert!(!says(&rt, BROKEN_NOTE), "{:?}", texts(&rt));
    for words in ["Tell me more", "Plain", "Paris", "Sunny"] {
        press(&mut rt, words);
    }
    let card = r#"{"itemIndex":0,"itemId":"x","itemTitle":"Sunny","itemValue":"31"}"#;
    assert_eq!(asks(&rt), ["Tell me more".to_owned(), "Plan a trip".to_owned(), format!("Weather\n\nSelected item: {card}")]);
}

#[test]
fn a_table_draws_the_buttons_in_its_cells() {
    let mut rt = drawn("root = Table([Col(\"Task\", [\"Write\", \"Test\"]), Col(\"Do\", @Each([\"Write\", \"Test\"], \"t\", Button(\"Open \" + t, Action([@ToAssistant(\"Open \" + t)]))), \"action\")])");
    assert!(says(&rt, "Task") && says(&rt, "Write"), "{:?}", texts(&rt));
    press(&mut rt, "Open Test");
    assert_eq!(asks(&rt), ["Open Test"]);
}

#[test]
fn an_edited_table_sends_only_what_changed() {
    let mut rt = drawn(r#"root = EditableTable("stock", [{type: "text", key: "name", header: "Name"}, {type: "number", key: "left", header: "Left"}], [{id: "r1", values: ["Nails", 5]}, {id: "r2", values: ["Screws", 8]}])"#);
    assert!(!says(&rt, BROKEN_NOTE) && !says(&rt, "Save changes"), "{:?}", texts(&rt));
    write(&mut rt, "Left", "0");
    assert!(says(&rt, "1 cell changed"), "{:?}", texts(&rt));
    press(&mut rt, "Save changes");
    assert_eq!(asks(&rt), ["Save changes to stock\n- r1, Left: 50 (was 5)"]);
    assert!(!says(&rt, "Save changes"), "what was sent is the new start");
    write(&mut rt, "Left", "0");
    press(&mut rt, "Reset");
    assert!(!says(&rt, "1 cell changed"));
}

#[test]
fn a_cards_sources_are_listed_and_cited() {
    let mut rt = drawn(r#"root = Card([TextContent("Water boils at 100 C [1].")], [{title: "Boiling", sourceName: "Physics", url: "https://physics.test/b"}])"#);
    assert!(says(&rt, "Sources") && says(&rt, "Boiling (Physics)"), "{:?}", texts(&rt));
    press(&mut rt, "Boiling (Physics)");
    assert!(matches!(rt.state.links.as_slice(), [LinkTarget::Url(url)] if url == "https://physics.test/b"));
}

#[test]
fn an_action_written_as_an_object_still_runs() {
    let mut rt = drawn(r#"root = Buttons([Button("Site", {type: "open_url", url: "https://a.test"}), Button("Ask", {type: "continue_conversation", context: "about tea"}), Button("Host", {type: "refund"})])"#);
    for words in ["Site", "Ask", "Host"] {
        press(&mut rt, words);
    }
    assert_eq!(rt.state.asks, [CardAsk::OpenUrl("https://a.test".into()), CardAsk::Send("Ask\n\nabout tea".into())]);
}

#[test]
fn every_chart_draws_on_a_phone_and_names_its_parts() {
    let two = r#"["Mon", "Tue", "Wed"], [Series("Up", [3, 5, 2]), Series("Down", [1, 2, 4])]"#;
    let whole = r#"["Tea", "Coffee"], [30, 70]"#;
    let charts = [
        (format!("AreaChart({two}, \"natural\")"), "Up"),
        (format!("LineChart({two}, \"step\")"), "Up"),
        (format!("BarChart({two}, \"stacked\")"), "Down"),
        (format!("HorizontalBarChart({two})"), "Mon"),
        (format!("HorizontalBarChart({two}, \"stacked\")"), "Wed"),
        (format!("RadarChart({two})"), "Tue"),
        (format!("PieChart({whole}, \"donut\", \"semiCircular\")"), "Coffee"),
        (format!("RadialChart({whole})"), "Tea"),
        (format!("SingleStackedBarChart({whole})"), "Coffee"),
        ("PieChart([Slice(\"Tea\", 1), Slice(\"Milk\", 2)], [])".to_owned(), "Milk"),
        ("ScatterChart([ScatterSeries(\"Cars\", [Point(1, 2, 3), Point(4, 5, 9)])], \"Weight\", \"Speed\")".to_owned(), "Weight"),
        ("BarChart([\"day\", \"views\"], [[\"Mon\", 100], [\"Tue\", 200]])".to_owned(), "Tue"),
    ];
    for (chart, words) in charts {
        let rt = open(S { reply: fence(&format!("root = Card([{chart}])")), ..S::default() }, 340.0);
        assert!(says(&rt, words) && !says(&rt, BROKEN_NOTE), "{chart}: {:?}", texts(&rt));
        for e in rt.elements().into_iter().filter(|e| e.text.is_some()) {
            assert!(e.rect[0] >= -0.5 && e.rect[0] + e.rect[2] <= 340.5, "{chart}: {:?} at {:?}", e.text, e.rect);
        }
    }
}

#[test]
fn every_other_component_draws() {
    let shown = [
        (r#"InlineHeader("Head", "Under")"#, "Under"),
        (r#"TextCallout("danger", "Careful", "It is **hot**")"#, "Careful"),
        (r#"ImageBlock("https://a.test/x.png", "A cat")"#, "A cat"),
        (r#"ImageGallery([{src: "https://a.test/x.png", alt: "Cat", details: "Asleep"}])"#, "Asleep"),
        (r#"Carousel([[TextContent("One")], [TextContent("Two")]], "sunk")"#, "Two"),
        (r#"EntityList([{left: "Total", right: "42"}], "default", {left: "Name", right: "Value"})"#, "Value"),
        (r#"Label("Named")"#, "Named"),
        (r#"DatePicker("when", "range")"#, "From"),
        (r#"OverviewCardBlock([OverviewCardItem("a", Text("text", "Sales"), MetricIndicatorInline("$9k", "this week", {direction: "up", value: 12})), OverviewCardItem("b", Text("text", "Costs"))])"#, "+12%"),
        (r#"ContextCardBlock([ContextCardItem("a", "Tip", "Drink water", "gray"), ContextCardItem("b", Tag("New"), "Rest")], "carousel")"#, "New"),
        (r#"CompositeCardBlock([CompositeCardItem("a", ImageText("https://a.test/x.png", "Shoe", "Runner"), [TagBlock(["Red"])], {price: MetricIndicatorWithStrikethrough("$80", null, "$99"), button: Button("Buy")}), CompositeCardItem("b", null, [])])"#, "$99"),
        (r#"VisualCardBlock([VisualCardItem(BoldText("text", "Bali"), "a", "https://a.test/b.png", Tag("Beach")), VisualCardItem(BoldText("text", "Oslo"))])"#, "Beach"),
        (r#"SnippetCardBlock([SnippetCardItem("a", ImageText("https://a.test/x.png", "", "Bus"), BoldText("number", "7", "-2%", "metric")), SnippetCardItem("b", IconText(Icon("nope", "travel"), "soft", "l", "Trip", "Soon", true, "vertical"))])"#, "-2%"),
    ];
    for (part, words) in shown {
        let rt = drawn(&format!("root = Stack([{part}])"));
        assert!(says(&rt, words) && !says(&rt, BROKEN_NOTE), "{part}: {:?}", texts(&rt));
    }
}
