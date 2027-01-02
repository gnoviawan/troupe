//! Cards from `openui` fences: what a fence draws, what stays code, what a pick changes, and
//! that a hostile or broken program costs a bounded amount and never the reply around it.

use std::collections::HashMap;
use std::rc::Rc;

use rune::{Cx, El, Env, Runtime, Tx, col, el};

use super::{CardAsk, CardCall, CardHooks, CardPage, CardPageFace, CardView, LIBRARY, TOOL, layer, program};
use crate::markdown::{Hooks, LinkTarget, prose};

#[derive(Default)]
pub(super) struct S {
    pub(super) reply: String,
    pub(super) streaming: bool,
    pub(super) off: bool,
    pub(super) mute: bool,
    pub(super) views: HashMap<String, CardView>,
    pub(super) asks: Vec<CardAsk>,
    pub(super) links: Vec<LinkTarget>,
    pub(super) reads: Rc<std::cell::RefCell<Vec<CardCall>>>,
}

fn view(s: &S, _cx: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let views = s.views.clone();
    let cards = CardHooks {
        view: Rc::new(move |key: &str| views.get(key).cloned().unwrap_or_default()),
        card: Rc::new(|s: &mut S, key: &str| s.views.entry(key.to_owned()).or_default()),
        ask: Rc::new(|s: &mut S, ask: CardAsk, _: &mut Tx| s.asks.push(ask)),
        sends: !s.mute,
        page: Rc::new(|page: &CardPage| CardPageFace::Runs(page.data.first().map(|(_, n)| *n as f32))),
        calls: Rc::new({
            let reads = s.reads.clone();
            move |calls: &[CardCall]| reads.borrow_mut().extend_from_slice(calls)
        }),
    };
    let on_link = Rc::new(|s: &mut S, link: LinkTarget, _: &mut Tx| s.links.push(link));
    let hooks = Hooks::<S> { cards: (!s.off).then_some(cards), on_link, ..Hooks::default() };
    let mut over = Vec::new();
    for (key, _) in s.views.iter().filter(|(_, view)| view.over().is_some()) {
        layer(t, key, &hooks, &mut over);
    }
    let page = col().key("root").w_full().h_full().child(prose(t, "reply", &s.reply, s.streaming, &hooks));
    el().w_full().h_full().child(page).children(over)
}

pub(super) fn settle(rt: &mut Runtime<S>) {
    for _ in 0..40 {
        rt.frame(1.0 / 30.0);
    }
}

pub(super) fn open(s: S, width: f32) -> Runtime<S> {
    let mut rt = Runtime::new(s, view, (width, 2400.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn fence(program: &str) -> String {
    format!("Before.\n\n```openui\n{program}\n```\n\nAfter.\n")
}

pub(super) fn drawn(program: &str) -> Runtime<S> {
    open(S { reply: fence(program), ..S::default() }, 760.0)
}

/// The words on screen, without the isolates the toolkit sets around code-like words in Markdown.
fn texts(rt: &Runtime<S>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).map(|t| t.replace(['\u{2066}', '\u{2069}'], "")).collect()
}

pub(super) fn says(rt: &Runtime<S>, words: &str) -> bool {
    texts(rt).iter().any(|t| t.contains(words))
}

fn is_card(rt: &Runtime<S>) -> bool {
    rt.elements().iter().any(|e| e.label.as_deref() == Some("Card"))
}

fn rect(rt: &Runtime<S>, words: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| e.text.as_deref() == Some(words)).unwrap_or_else(|| panic!("{words} drawn")).rect
}

pub(super) fn press(rt: &mut Runtime<S>, words: &str) {
    let r = rect(rt, words);
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

const REPORT: &str = r#"root = Stack([summary, details, chart])
summary = Card([CardHeader("Test run", "3 failures"), tags, table])
tags = TagBlock([Tag("412 passed", null, "md", "success"), "7 skipped"])
table = Table([Col("Test", ["a|b *c*", "second"]), Col("Runs", [1, 2.5], "number")])
details = Tabs([TabItem("why", "Why", [TextContent("The clock moved.")]), TabItem("fix", "Fix", [more])])
more = Accordion([AccordionItem("one", "Section one", [TextContent("Inside one.")])])
chart = BarChart(["GET /a", "GET /b"], [Series("Before", [180, 410]), Series("After", [112, 205])])"#;

const BROKEN_NOTE: &str = "Part of this card could not be drawn.";

#[test]
fn a_fence_draws_its_components_between_the_prose_around_it() {
    let rt = drawn(REPORT);
    assert!(is_card(&rt));
    for words in ["Before.", "Test run", "3 failures", "412 passed", "7 skipped", "a|b *c*", "2.5", "Why", "The clock moved.", "GET /a", "180", "205", "After."] {
        assert!(says(&rt, words), "{words:?} is not drawn: {:?}", texts(&rt));
    }
    assert!(!says(&rt, "TabItem"), "no source shows");
    assert!(!says(&rt, "Inside one."), "the second tab is closed");
    assert!(!says(&rt, BROKEN_NOTE));
}

#[test]
fn a_fence_stays_code_without_hooks_or_in_another_language() {
    let off = open(S { reply: fence(REPORT), off: true, ..S::default() }, 760.0);
    assert!(!is_card(&off));
    let other = open(S { reply: fence(REPORT).replace("```openui", "```text"), ..S::default() }, 760.0);
    assert!(!is_card(&other));
}

/// Words that nobody can answer, such as work that is only to read: what sends is off, the rest works.
#[test]
fn a_card_where_nobody_can_write_sends_nothing() {
    let program = r#"root = Stack([Button("Go", Action([@ToAssistant("Go on")])), FollowUpBlock([FollowUpItem("Tell me more")]), Button("Site", Action([@OpenUrl("https://a.test")]))])"#;
    let mut rt = open(S { reply: fence(program), mute: true, ..S::default() }, 760.0);
    for words in ["Go", "Tell me more", "Site"] {
        press(&mut rt, words);
    }
    assert_eq!(rt.state.asks, [CardAsk::OpenUrl("https://a.test".into())]);
    rt.state.mute = false;
    rt.update_if(|_, _| true);
    settle(&mut rt);
    press(&mut rt, "Go");
    assert_eq!(rt.state.asks.len(), 2, "a card that is drawn already follows");
}

#[test]
fn a_program_that_draws_nothing_stays_code() {
    let rt = drawn("this is not a program");
    assert!(!is_card(&rt));
    assert!(says(&rt, "this is not a program"));
}

#[test]
fn a_program_with_an_unknown_component_draws_the_rest_and_says_so() {
    let rt = drawn("root = Stack([TextContent(\"Known part\"), Rocket(\"to the moon\")])");
    assert!(says(&rt, "Known part"));
    assert!(says(&rt, BROKEN_NOTE), "{:?}", texts(&rt));
}

#[test]
fn a_tab_and_a_section_open_on_a_press_and_a_section_closes_again() {
    let mut rt = drawn(REPORT);
    press(&mut rt, "Fix");
    assert!(!says(&rt, "The clock moved."));
    assert!(says(&rt, "Section one"));
    assert!(!says(&rt, "Inside one."), "sections start closed");
    press(&mut rt, "Section one");
    assert!(says(&rt, "Inside one."));
    press(&mut rt, "Section one");
    assert!(!says(&rt, "Inside one."));
    assert_eq!(rt.state.views.len(), 1, "one card keeps its picks: {:?}", rt.state.views.keys());
}

#[test]
fn every_prefix_of_a_streaming_card_draws_and_never_shows_the_note() {
    let whole = fence(REPORT);
    let whole = whole.split("\n```\n\nAfter").next().expect("the open fence").to_owned();
    let mut rt = open(S { streaming: true, reply: "Before.\n".into(), ..S::default() }, 760.0);
    for end in (0..=whole.len()).filter(|n| n % 7 == 0 || *n == whole.len()) {
        rt.update(|s, _| s.reply = whole[..end].to_owned());
        rt.frame(1.0 / 30.0);
        assert!(!says(&rt, BROKEN_NOTE), "at byte {end}");
    }
    settle(&mut rt);
    assert!(is_card(&rt) && says(&rt, "412 passed"));
}

#[test]
fn a_row_of_cards_shares_a_wide_chat_and_stacks_on_a_phone() {
    let program = "root = Stack([a, b, c], \"row\")\na = Card([TextContent(\"One\")])\nb = Card([TextContent(\"Two\")])\nc = Card([TextContent(\"Three\")])";
    let wide = drawn(program);
    assert_eq!(rect(&wide, "One")[1], rect(&wide, "Three")[1], "one line");
    let phone = open(S { reply: fence(program), ..S::default() }, 340.0);
    assert!(rect(&phone, "Three")[1] > rect(&phone, "One")[1], "the third card moves down");
    for words in ["One", "Two", "Three"] {
        let r = rect(&phone, words);
        assert!(r[0] >= 0.0 && r[0] + r[2] <= 340.0, "{words} stays inside: {r:?}");
    }
}

#[test]
fn long_labels_stay_inside_a_phone() {
    let words = "a label that is much longer than a phone is wide, so it has to wrap";
    let program = format!("root = Stack([Card([Tag(\"{words}\")]), Accordion([AccordionItem(\"a\", \"{words}, title\", [])])])");
    let phone = open(S { reply: fence(&program), ..S::default() }, 340.0);
    for shown in [words.to_owned(), format!("{words}, title")] {
        let r = rect(&phone, &shown);
        assert!(r[0] + r[2] <= 340.0, "{shown} ends at {}", r[0] + r[2]);
        assert!(r[3] > 24.0, "{shown} wraps: {r:?}");
    }
}

#[test]
fn a_tab_strip_is_as_wide_as_its_tabs() {
    let phone = open(S { reply: fence("root = Tabs([TabItem(\"x\", \"Only tab\", [])])"), ..S::default() }, 340.0);
    let strip = phone.elements().into_iter().find(|e| e.label.as_deref() == Some("Tabs")).expect("the strip");
    assert!(strip.rect[2] < 160.0, "the strip is as wide as its tab: {:?}", strip.rect);
}

#[test]
fn hostile_programs_are_cut_off() {
    // Each line doubles the one before: 2^22 texts if every use were drawn.
    let mut doubling = String::from("root = Stack([a0])\n");
    for n in 0..22 {
        doubling += &format!("a{n} = Stack([a{}, a{}])\n", n + 1, n + 1);
    }
    doubling += "a22 = TextContent(\"leaf\")";
    let rt = drawn(&doubling);
    assert!(texts(&rt).iter().filter(|t| *t == "leaf").count() < 1500);

    let mut deep = String::from("root = Stack([TextContent(\"Top\"), d0])\n");
    for n in 0..60 {
        deep += &format!("d{n} = Stack([d{}])\n", n + 1);
    }
    deep += "d60 = TextContent(\"bottom\")";
    let rt = drawn(&deep);
    assert!(says(&rt, "Top") && !says(&rt, "bottom") && says(&rt, BROKEN_NOTE));

    let long = format!("root = TextContent(\"{}\")", "x".repeat(super::MAX_PROGRAM));
    let rt = drawn(&long);
    assert!(!is_card(&rt), "too long to draw as a card");
}

#[test]
fn code_inside_a_card_cannot_close_its_own_fence() {
    let rt = open(S { reply: "~~~openui\nroot = CodeBlock(\"md\", \"```js\\nlet a = 1\\n```\\nstill code\")\n~~~\n".into(), ..S::default() }, 760.0);
    assert!(is_card(&rt));
    assert!(says(&rt, "still code") && says(&rt, "```js"), "{:?}", texts(&rt));
}

#[test]
fn sorted_text_ignores_case_and_accents() {
    let mut names = ["b", "Éa", "C", "eb", "a", "10x", "A", "-"];
    names.sort_by(|a, b| openui_lang::builtins::collate(a, b));
    assert_eq!(names, ["-", "10x", "a", "A", "b", "C", "Éa", "eb"]);
}

#[test]
fn the_program_is_the_fences_body() {
    assert_eq!(program("```openui\na = 1\n```\n"), Some("a = 1\n"));
    assert_eq!(program("```openui title\na = 1"), Some("a = 1"), "still open");
    assert_eq!(program("```openui\na = \"```\"\nb = 2\n```"), Some("a = \"```\"\nb = 2\n"));
    assert_eq!(program("```rust\na = 1\n```"), None);
    assert_eq!(program("```openui"), None, "no body yet");
}

#[test]
fn the_library_lists_what_it_draws() {
    assert_eq!(LIBRARY.components.len(), 86);
    assert_eq!(LIBRARY.root.as_deref(), Some("Stack"));
    assert_eq!(TOOL.components.len(), 52);
}

#[path = "standard_tests.rs"]
mod standard;
#[path = "design_tests.rs"]
mod design;

#[path = "tool_tests.rs"]
mod tool;

#[path = "form_tests.rs"]
mod form;
