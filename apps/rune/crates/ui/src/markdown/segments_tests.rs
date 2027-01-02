//! How a reply splits into prose, table and code runs.

use super::segments::{definitions_outside, seam_margin, split};
use super::{Segment, segments};

/// The definitions each run of `src` gets from the others.
fn definitions_of(src: &str, parts: &[Segment]) -> Vec<String> {
    let all = split(src);
    let mut at = 0;
    let places = all.parts.iter().map(|part| {
        let start = at;
        at += part.text().len();
        (start..at, part)
    });
    let drawn: Vec<_> = places.filter(|(_, part)| !part.is_blank()).collect();
    assert!(drawn.iter().map(|(_, part)| *part).eq(parts));
    drawn.into_iter().map(|(range, part)| definitions_outside(&all.defs, &range, part)).collect()
}

#[test]
fn an_unindented_fence_is_its_own_segment_and_a_list_items_fence_is_not() {
    let src = "Intro\n```rust\nlet a = 1;\n```\nAfter\n- item\n  ```\n  y\n  ```\n";
    assert_eq!(
        segments(src),
        vec![
            Segment::Prose("Intro\n".into()),
            Segment::Code("```rust\nlet a = 1;\n```\n".into()),
            Segment::Prose("After\n- item\n  ```\n  y\n  ```\n".into()),
        ]
    );
    // Still open while it streams: the code run grows to the end.
    assert_eq!(segments("Intro\n```\nx\n")[1], Segment::Code("```\nx\n".into()));
}

#[test]
fn a_backtick_run_with_a_backtick_after_it_is_inline_code_not_a_fence() {
    let src = "```a`b```\nstill prose\n| a | b |\n";
    assert_eq!(segments(src), vec![Segment::Prose("```a`b```\nstill prose\n".into()), Segment::Table("| a | b |\n".into())]);
}

#[test]
fn a_fence_indented_four_spaces_inside_code_does_not_close_it() {
    let src = "```md\n    ```\nmore code\n```\nprose\n";
    assert_eq!(
        segments(src),
        vec![Segment::Code("```md\n    ```\nmore code\n```\n".into()), Segment::Prose("prose\n".into())]
    );
}

#[test]
fn each_run_gets_the_definitions_made_in_other_runs() {
    // A multi-line definition, a duplicate label (the first wins), a label with no destination
    // and a definition-like line inside a paragraph or a code block are the parser's call.
    let src = "See [docs][r] and [x].\n\n```\n[x]: https://code.example/\n```\n\n[r]:\n  https://example.com/\n  \"Docs\"\n\n[R]: https://later.example/\n\nText\n[p]: https://para.example/\n\n[e]:\n";
    let parts = segments(src);
    let defs = definitions_of(src, &parts);
    assert_eq!(parts.len(), 3, "{parts:?}");
    assert_eq!(defs[0], "[r]:\n  https://example.com/\n  \"Docs\"\n\n");
    assert_eq!(defs[1], "", "code runs take none");
    assert_eq!(defs[2], "", "the run that makes the definition keeps its own");
}

#[test]
fn a_top_level_fence_indented_one_to_three_spaces_is_its_own_segment() {
    for pad in [" ", "  ", "   "] {
        let fence = format!("{pad}```rust\n{pad}let x = 1;\n{pad}```\n");
        let src = format!("Intro\n\n{fence}After\n");
        assert_eq!(
            segments(&src),
            vec![Segment::Prose("Intro\n\n".into()), Segment::Code(fence.clone()), Segment::Prose("After\n".into())],
            "{} space indent",
            pad.len()
        );
    }
    // The closing fence may sit at another 0-3 space indent than the opener.
    assert_eq!(segments("  ```\nx\n```\nAfter\n")[0], Segment::Code("  ```\nx\n```\n".into()));
}

#[test]
fn a_fence_indented_four_spaces_or_in_a_quote_or_list_stays_prose() {
    // Four spaces make an indented code block, not a fence.
    let src = "Intro\n\n    ```rust\n    let x = 1;\n    ```\n";
    assert_eq!(segments(src), vec![Segment::Prose(src.into())]);
    let src = "> ```\n> x\n> ```\n";
    assert_eq!(segments(src), vec![Segment::Prose(src.into())]);
    let src = "1. item\n\n   ```\n   y\n   ```\n";
    assert_eq!(segments(src), vec![Segment::Prose(src.into())]);
}

#[test]
fn a_fence_marker_in_an_indented_code_block_does_not_swallow_a_later_table() {
    // Four spaces in: indented code, not a fence opener, so nothing stays open past it.
    let src = "    ```rust\n    let x = 1;\n\n| a | b |\n| --- | --- |\n| c | d |\n";
    assert_eq!(
        segments(src),
        vec![
            Segment::Prose("    ```rust\n    let x = 1;\n\n".into()),
            Segment::Table("| a | b |\n| --- | --- |\n| c | d |\n".into()),
        ]
    );
    // A list item's fence four spaces in is still a fence of its prose run.
    let src = "1.  item\n\n    ```\n    | x |\n    ```\n";
    assert_eq!(segments(src), vec![Segment::Prose(src.into())]);
}

#[test]
fn a_definition_in_a_block_quote_is_shared_without_its_quote_markers() {
    let src = "See [docs][r].\n\n```\nx\n```\n\n> [r]:\n>   https://example.com/\n>   \"Do\\\"cs\"\n";
    let parts = segments(src);
    assert_eq!(parts.len(), 3, "{parts:?}");
    let defs = definitions_of(src, &parts);
    assert_eq!(defs[0], "[r]: <https://example.com/> \"Do\\\"cs\"\n\n");
    // It parses back to the same definition, so `[docs][r]` resolves in the first run.
    let joined = format!("{}{}", defs[0], "See [docs][r].\n");
    let parser = pulldown_cmark::Parser::new(&joined);
    let def = parser.reference_definitions().get("r").expect("the definition parses");
    assert_eq!((&*def.dest, def.title.as_deref()), ("https://example.com/", Some("Do\"cs")));
}

#[test]
fn the_seam_below_a_fence_skips_a_definition_to_the_first_drawn_block() {
    let code = Segment::Code("```\nx\n```\n".into());
    let after = Segment::Prose("[r]: https://example.com/\n\n## Heading\n".into());
    assert_eq!(seam_margin(Some(&code), &after), 24.0, "the H2's top margin");
    assert_eq!(seam_margin(Some(&code), &Segment::Prose("## Heading\n".into())), 24.0);
    let before = Segment::Prose("Text\n\n[r]: https://example.com/\n".into());
    assert_eq!(seam_margin(Some(&before), &code), 12.0, "the paragraph's bottom margin");
}

#[test]
fn indented_pipe_lines_stay_in_their_code_block() {
    let src = "    ```rust\n    | a | b |\n    | --- | --- |\n";
    assert_eq!(segments(src), vec![Segment::Prose(src.into())]);
}

#[test]
fn a_shared_definition_keeps_its_entities_and_escaped_label() {
    // `&amp;amp;` decodes to `&amp;`; written back unescaped it would decode once more.
    let src = "See [a][x\\]y].\n\n```\nc\n```\n\n> [x\\]y]: /p?q=&amp;amp; \"T &amp;amp;\"\n";
    let parts = segments(src);
    let defs = definitions_of(src, &parts);
    let joined = format!("{}See [a][x\\]y].\n", defs[0]);
    let parser = pulldown_cmark::Parser::new(&joined);
    let def = parser.reference_definitions().get("x\\]y").expect("the label still matches");
    assert_eq!((&*def.dest, def.title.as_deref()), ("/p?q=&amp;", Some("T &amp;")));
}

#[test]
fn the_seam_margin_collapses_through_quotes_and_lists() {
    let code = Segment::Code("```\nx\n```\n".into());
    let below = |p: &str| seam_margin(Some(&code), &Segment::Prose(p.into()));
    let above = |p: &str| seam_margin(Some(&Segment::Prose(p.into())), &code);
    assert_eq!(below("> # Heading\n"), 28.0, "the quote's 16 collapses with the H1's 28");
    assert_eq!(below("> text\n"), 16.0);
    assert_eq!(below("## Heading\n"), 24.0);
    assert_eq!(below("Title\n=====\n"), 28.0, "a Setext heading");
    assert_eq!(below("- item\n"), 8.0);
    assert_eq!(below("![a](b.png)\n"), 24.0);
    assert_eq!(above("- a\n- b\n"), 12.0);
    assert_eq!(above("> text\n>\n> ---\n"), 32.0, "the rule's 32 passes through the quote");
    assert_eq!(above("Text\n"), 12.0);
}
