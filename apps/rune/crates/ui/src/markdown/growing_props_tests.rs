//! An answer that grows draws the same as one that is read in full for every update. If it didn't,
//! a word or a link would be missing until the answer ends, and then jump into place.

use std::collections::BTreeSet;

use proptest::prelude::*;
use proptest::sample::{Index, select};
use proptest::test_runner::TestCaseError;

use super::*;

/// Lines that open, close, continue or look like something in Markdown, for one of the passes at least.
const LINES: [&str; 62] = [
    "", "", "", "", "  ", "plain words", "more words, and `code`", "# Title", "## **Bold** title", "===", "---", "***", "> quote", "> - in a quote", ">",
    "- item", "- ", "-", "* other list", "  nested text", "  - nested", "1. one", "2) two", "```", "```rust", "~~~", "````", "  ```", "    indented code", "\tindented",
    "let a = b[1]: c;", "| a | b |", "|---|---|", "| 1 | 2 |", "  | x |", "<div>", "</div>", "<!-- note", "-->", "<pre>", "</pre>",
    "[docs]: https://docs.dev/a 'T'", "[docs]:", "https://docs.dev/later", "> [docs]: /in-a-quote", "[two", "lines]: /x", "\"a title", "see [docs] and [x][docs]", "[a](https://a.dev \"t\") ![i](https://i.dev/p.png)",
    "go to https://a.dev/x. and www.b.dev", "HTTPS://UP.dev/ <https://auto.dev>", "[see https://in.dev][docs]", "src/main.rs:12 and C:\\x\\y.rs", "\\", "$$x$$ and \\(y\\)", "```math",
    "gr\u{fc}\u{df}e \u{1f600} \u{6f22}\u{5b57}", "\u{a0}", "words ```termul-plan", "```termul-plan", "{\"entries\":[]}",
];

fn text() -> impl Strategy<Value = String> {
    let end = prop_oneof![12 => Just("\n"), 2 => Just("\r\n"), 1 => Just("\r"), 1 => Just("")];
    // Plan fences are read in full, so most answers have none.
    let line = (0..LINES.len() + 200).prop_map(|at| if at < LINES.len() { LINES[at] } else { LINES[at % (LINES.len() - 3)] });
    prop::collection::vec((line, end), 0..28).prop_map(|lines| lines.into_iter().flat_map(|(line, end)| [line, end]).collect())
}

#[derive(Clone, Debug)]
enum Step {
    /// The next piece arrives, up to some place in the text.
    Grow(Index),
    /// The reply is another text now, as after an edit or in a chat that was read again.
    Replace(String),
    /// It is cut short.
    Shrink(Index),
    /// The other chat is shown.
    Switch,
    /// A preview arrives, so the links have other labels.
    Preview,
    /// Chips are turned on or off.
    Chips,
    Release,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        30 => any::<Index>().prop_map(Step::Grow),
        1 => text().prop_map(Step::Replace),
        1 => any::<Index>().prop_map(Step::Shrink),
        3 => Just(Step::Switch),
        1 => Just(Step::Preview),
        1 => Just(Step::Chips),
        1 => Just(Step::Release),
    ]
}

fn hooks(preview: u8, chips: bool, asked: &Rc<RefCell<BTreeSet<String>>>) -> Hooks<()> {
    let asked = asked.clone();
    let view: LinkChips = Rc::new(move |url, resolve| {
        asked.borrow_mut().insert(format!("{url} {resolve}"));
        // Some links have no chip, and one gets its title late.
        (url.len() % 5 != 0).then(|| LinkChipView { label: if url.contains("a.dev") { format!("title {preview}") } else { url.to_owned() }, icon: None })
    });
    Hooks { link_chips: chips.then_some(view), ..Hooks::default() }
}

fn seen(runs: &[Run]) -> Vec<(&Segment, &str, u32)> {
    runs.iter().map(|run| (&*run.part, &*run.defs, run.top.to_bits())).collect()
}

fn same(key: &str, raw: &str, preview: u8, chips: bool) -> Result<(), TestCaseError> {
    let asked = [Rc::default(), Rc::default()];
    let grown = runs(key, raw, true, &hooks(preview, chips, &asked[0]));
    let full = whole(raw, true, &hooks(preview, chips, &asked[1]));
    prop_assert_eq!(seen(&grown), seen(&full), "after {:?}", raw);
    // A row is built again when an answer changes, so none may be missing. One too many does no harm.
    prop_assert!(asked[0].borrow().is_superset(&asked[1].borrow()), "{:?} of {:?}", asked[0], asked[1]);
    for run in &grown {
        prop_assert!(run.digest.is_none_or(|digest| digest == probe::hash_of(&*run.part)));
    }
    Ok(())
}

fn kept() -> usize {
    GROWING.with_borrow(|all| all.values().map(|kept| kept.raw.len()).sum())
}

fn floor(text: &str, at: usize) -> usize {
    (0..=at).rev().find(|&at| text.is_char_boundary(at)).unwrap_or(0)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1500))]

    #[test]
    fn a_growing_answer_draws_what_the_whole_text_draws(texts in [text(), text()], steps in prop::collection::vec(step(), 1..40)) {
        let mut chats = [(texts[0].clone(), 0), (texts[1].clone(), 0)];
        let (mut at, mut preview, mut chips, mut now) = (0, 0, true, 0.0);
        for step in steps {
            let (text, shown) = &mut chats[at];
            match step {
                // Mostly small pieces, as they stream.
                Step::Grow(by) => *shown = floor(text, (*shown + 1 + by.index(text.len() / 6 + 1)).min(text.len())),
                Step::Replace(other) => (*text, *shown) = (other.clone(), other.len()),
                Step::Shrink(to) => *shown = floor(text, to.index(*shown + 1)),
                Step::Switch => at = 1 - at,
                Step::Preview => preview += 1,
                Step::Chips => chips = !chips,
                Step::Release => {
                    now += IDLE;
                    release_idle(now);
                }
            }
            let (text, shown) = &chats[at];
            same(&format!("chat-{at}"), &text[..*shown], preview, chips)?;
        }
        for (at, (text, _)) in chats.iter().enumerate() {
            same(&format!("chat-{at}"), text, preview, chips)?;
            let hooks = hooks(preview, chips, &Rc::default());
            let (last, full) = (runs(&format!("chat-{at}"), text, false, &hooks), whole(text, false, &hooks));
            prop_assert_eq!(seen(&last), seen(&full), "the answer at its end");
        }
        prop_assert_eq!(GROWING.with_borrow(HashMap::len), 0, "an answer that ended is forgotten");
    }

    /// What was settled at any place still holds at any later one.
    #[test]
    fn an_answer_can_be_cut_at_any_place(text in text(), places in [any::<Index>(), any::<Index>()]) {
        GROWING.with_borrow_mut(HashMap::clear);
        let mut places = places.map(|at| floor(&text, at.index(text.len() + 1)));
        places.sort_unstable();
        for end in [places[0], places[1], text.len()] {
            same("one", &text[..end], 0, true)?;
        }
    }

    /// The quick looks say no only where reading the text would find nothing.
    #[test]
    fn a_quick_look_misses_nothing(text in text(), word in select(vec!["", "&#104;ttp://e.dev", "[x](<ht\ttp://t.dev>)", "[x](http\\://s.dev/)", "LaTeX", "maTH", "latemath", "m", "x", "www.", "htt", "wwW.q.dev"]), at in any::<Index>()) {
        let at = floor(&text, at.index(text.len() + 1));
        let text = format!("{}{word}{}", &text[..at], &text[at..]);
        prop_assert_eq!(super::super::formulas::may_have_any(&text), rune_kit::math::may_have_math(&text));
        let hooks = hooks(0, true, &Rc::default());
        let chips = hooks.link_chips.expect("chips");
        let ask = |url: &str, resolve: bool| chips(url, resolve);
        prop_assert_eq!(rewrite_chips(&text, false, &mut &ask), super::super::chips::rewrite_all(&text, false, &mut &ask));
    }
}

/// An entity can stand for a letter of `http`.
#[test]
fn an_address_written_with_an_entity_is_found() {
    let text = "[x](&#104;ttps://e.dev/)";
    assert_ne!(rewrite_chips(text, true, &mut |_, _| None), text);
}

/// Without this the tests above could pass with nothing kept at all.
#[test]
fn the_settled_start_is_kept_and_not_read_again() {
    let hooks = hooks(0, true, &Rc::default());
    let block = "Words about https://a.dev/x and src/main.rs.\n\n```rust\nfn a() {}\n```\n\n- one\n- two\n\n| a |\n|---|\n\n";
    let text = block.repeat(20);
    for end in (0..=text.len()).step_by(37) {
        runs("one", &text[..end], true, &hooks);
    }
    assert!(text.len() - kept() < 3 * block.len(), "{} of {} are settled", kept(), text.len());
    let bytes = GROWING.with_borrow(|all| all["one"].bytes());
    assert!(bytes < text.len() * 3, "{bytes} bytes for a text of {}", text.len());

    // Another reply, and then nobody draws the first one any more.
    runs("two", &text, true, &hooks);
    release_idle(IDLE);
    runs("two", &text, true, &hooks);
    release_idle(IDLE * 1.5);
    assert_eq!(GROWING.with_borrow(HashMap::len), 2, "only every {IDLE} seconds");
    release_idle(IDLE * 2.0);
    assert!(GROWING.with_borrow(|all| all.contains_key("two") && !all.contains_key("one")));
    runs("two", &text, false, &hooks);
    assert!(GROWING.with_borrow(HashMap::is_empty));

    for reply in 0..100 {
        runs(&format!("reply-{reply}"), &text, true, &hooks);
    }
    assert!(GROWING.with_borrow(HashMap::len) <= KEPT);
}

/// A definition changes links that were drawn long before it.
#[test]
fn a_late_definition_still_reaches_the_links_above_it() {
    let hooks = hooks(0, true, &Rc::default());
    let above = "See [docs] here.\n\nAnd [https://in.dev][docs].\n\n".repeat(4);
    for end in 1..=above.len() {
        runs("late", &above[..end], true, &hooks);
    }
    assert!(kept() > above.len() / 2);
    let text = format!("{above}```\ncode\n```\n\n[docs]: https://docs.dev/\n");
    let drawn = runs("late", &text, true, &hooks);
    assert_eq!(seen(&drawn), seen(&whole(&text, true, &hooks)));
    assert!(drawn[0].defs.contains("[docs]:"), "{drawn:?}");
}

/// Each is read up to every place, and from there on to every later one. Each was drawn wrong once,
/// or would be without one of the checks before a cut.
#[test]
fn answers_that_are_easy_to_cut_wrong() {
    for text in [
        // A blank line to us, a paragraph to the parser.
        "\u{a0}\n```\n",
        // A comment begins in a run that is none in the whole reply.
        "<div>\n| a | b |\n<!-- note\n\n[two\n```\n",
        // Prose keeps its distance to the table above it while both are written.
        "| a |\n|---|\n\nwords\n\nmore words\n\n| b |\n|---|\n\n## Title\n\nend\n",
        // An empty fence at the end, and the line break before it.
        "some words\n\n```\n```",
        // The plan goes on to a fence at the start of a line, the code block only to the indented one.
        "```termul-plan\n{}\n  ```\n\nwords\n\n```\nend\n",
        // A fence to the scan for paths, a paragraph to the parser.
        "```a`b\n\nwords\n\nsrc/net/main.rs\n",
        // A fence in a list ends with it, but the lines after it count as in a fence, so no table.
        "- one\n  - two\n\n    ```\n    code\n\nwords\n\n| a |\n|---|\n",
        // Without the empty fence the line above and the one below it are a heading.
        "some words\n```\n```\n---\n```\nend\n",
    ] {
        let places: Vec<usize> = (0..=text.len()).filter(|&at| text.is_char_boundary(at)).collect();
        for (n, &first) in places.iter().enumerate() {
            for &then in &places[n..] {
                GROWING.with_borrow_mut(HashMap::clear);
                for end in [first, then] {
                    same("one", &text[..end], 0, true).unwrap_or_else(|error| panic!("{error}"));
                }
            }
        }
    }
}
