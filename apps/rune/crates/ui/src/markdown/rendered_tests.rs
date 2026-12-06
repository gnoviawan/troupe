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
