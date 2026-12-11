use super::rendered::{Rendered, rendered_text};

#[test]
fn a_reply_saves_its_shown_text_without_markdown_syntax_or_the_plan_fence() {
    let raw = "## Plan\n\nRead **the** `router` and [docs](https://example.com).\nThen:\n\n- one\n- two\n\n```termul-plan\n{\"entries\":[]}\n```\n";
    assert_eq!(
        rendered_text(raw),
        Rendered { text: "Plan\n\nRead the router and docs. Then:\n\none\ntwo".into(), is_code: false },
    );
}

#[test]
fn a_reply_that_is_one_code_block_saves_as_code() {
    let raw = "```rust\nfn main() {}\n```\n";
    assert_eq!(rendered_text(raw), Rendered { text: "fn main() {}".into(), is_code: true });
    let mixed = "Here:\n\n```rust\nfn main() {}\n```\n";
    assert_eq!(rendered_text(mixed), Rendered { text: "Here:\n\nfn main() {}".into(), is_code: false });
}

#[test]
fn table_cells_split_by_tabs_and_images_show_nothing() {
    let raw = "| a | b |\n|---|---|\n| 1 | 2 |\n\n![alt](x.png) after";
    assert_eq!(rendered_text(raw).text, "a\tb\n1\t2\n\nafter");
}

#[test]
fn a_row_starting_with_an_empty_cell_stays_on_its_own_line() {
    let raw = "| a | b |\n|---|---|\n|   | c |";
    assert_eq!(rendered_text(raw).text, "a\tb\n\tc");
}

#[test]
fn a_bare_url_saves_as_the_chip_title_the_bubble_shows() {
    let chips: super::LinkChips = std::rc::Rc::new(|_: &str, _: bool| Some(super::LinkChipView { label: "Example".into(), icon: None }));
    let hooks = super::Hooks::<()> { link_chips: Some(chips), ..super::Hooks::default() };
    let shown = super::display_source("See https://example.com today", false, &hooks);
    assert_eq!(rendered_text(&shown).text, "See Example today");
}

#[test]
fn a_br_saves_as_the_line_break_the_bubble_shows() {
    assert_eq!(rendered_text("one<br>two").text, "one
two");
    assert_eq!(rendered_text("one<br />two").text, "one
two");
}

/// #2467: React's `messageExcerpt` (`lib/thread-notes/excerpt-dom.ts:142-146`) saves a bubble
/// as code when its only code block's text is the whole bubble's text, wherever the block sits.
#[test]
fn a_reply_that_is_one_quoted_code_block_saves_as_code() {
    let quoted = "> ```rust\n> fn main() {}\n> ```\n";
    assert_eq!(rendered_text(quoted), Rendered { text: "fn main() {}".into(), is_code: true });
    let quoted_with_prose = "> Here:\n>\n> ```rust\n> fn main() {}\n> ```\n";
    assert!(!rendered_text(quoted_with_prose).is_code);
    let two = "> ```\n> a\n> ```\n\n```\nb\n```\n";
    assert!(!rendered_text(two).is_code, "two code blocks are not one");
}
