use std::collections::BTreeSet;

use troupe_editor::Rope;

use super::{depth_label, headings, parent_keys, rows};

fn rope(text: &str) -> Rope {
    Rope::from_str(text)
}

#[test]
fn atx_and_setext_headings_skip_fenced_code_and_keep_inline_source_text() {
    let text = "# **Guide** `intro`\n\n```\n# not a heading\n```\n\nA *setext* title\n===\n\n## [Install](https://example.com) ##\n";
    let all = headings(&rope(text));
    assert_eq!(
        all.iter()
            .map(|h| (h.level, h.text.as_str(), h.line))
            .collect::<Vec<_>>(),
        [
            (1, "**Guide** `intro`", 0),
            (1, "A *setext* title", 6),
            (2, "[Install](https://example.com)", 9)
        ]
    );
    assert_eq!(all[0].key, "1:**Guide** `intro`:0");
}

#[test]
fn collapsing_a_parent_hits_only_its_descendants_and_counts_them() {
    let text = "# One\n## A\n### Deep\n## B\n# Two\n";
    let all = headings(&rope(text));
    let a = all.iter().find(|h| h.text == "A").unwrap().key.clone();
    let collapsed = BTreeSet::from([a]);
    let rows = rows(&all, 3, &collapsed);
    assert_eq!(
        rows.iter()
            .map(|r| r.heading.text.as_str())
            .collect::<Vec<_>>(),
        ["One", "A", "B", "Two"]
    );
    let a = rows.iter().find(|r| r.heading.text == "A").unwrap();
    assert!(a.parent && a.collapsed && a.hidden == 1);
    assert_eq!(
        rows.iter().map(|r| r.depth).collect::<Vec<_>>(),
        [1, 2, 2, 1]
    );
}

#[test]
fn duplicate_headings_get_duplicate_sensitive_collapse_keys() {
    let all = headings(&rope("# Same\n\n## Same\n\n# Same\n"));
    assert_eq!(
        all.iter().map(|h| h.key.as_str()).collect::<Vec<_>>(),
        ["1:Same:0", "2:Same:0", "1:Same:1"]
    );
}

#[test]
fn the_depth_filter_hides_deeper_headings_before_collapse_is_read() {
    let text = "# One\n## Two\n### Three\n";
    let all = headings(&rope(text));
    assert_eq!(rows(&all, 2, &BTreeSet::new()).len(), 2);
    assert_eq!(depth_label(1), "H1");
    assert_eq!(depth_label(3), "H1–H3");
}

#[test]
fn nested_collapsed_parents_count_rows_like_the_react_outline_model() {
    let text = "# One\n## A\n### Deep\n#### Deeper\n## B\n";
    let all = headings(&rope(text));
    let one = all.iter().find(|h| h.text == "One").unwrap().key.clone();
    let a = all.iter().find(|h| h.text == "A").unwrap().key.clone();
    let rows = rows(&all, 4, &BTreeSet::from([one, a]));
    assert_eq!(
        rows.iter().map(|r| (r.heading.text.as_str(), r.hidden)).collect::<Vec<_>>(),
        [("One", 4)]
    );
}

#[test]
fn leading_yaml_front_matter_contributes_no_headings() {
    let all = headings(&rope("---\n# Internal metadata\n---\n\n# Public\n"));
    assert_eq!(
        all.iter().map(|h| (h.level, h.text.as_str(), h.line)).collect::<Vec<_>>(),
        [(1, "Public", 4)]
    );
    let dots = headings(&rope("---\ntitle: x\n# Hidden\n...\n## Shown\n"));
    assert_eq!(dots.iter().map(|h| h.text.as_str()).collect::<Vec<_>>(), ["Shown"]);
    // An unclosed block is not front matter, and a later `---` is a setext/thematic line.
    let open = headings(&rope("---\n# Kept\n"));
    assert_eq!(open.iter().map(|h| h.text.as_str()).collect::<Vec<_>>(), ["Kept"]);
}

#[test]
fn parent_keys_follow_the_depth_filter_and_include_parents_under_a_collapsed_one() {
    let text = "# One\n## A\n### Deep\n## B\n# Two\n";
    let all = headings(&rope(text));
    assert_eq!(parent_keys(&all, 3), ["1:One:0", "2:A:0"]);
    // At H1–H2, A has nothing deeper left under it.
    assert_eq!(parent_keys(&all, 2), ["1:One:0"]);
    assert!(parent_keys(&all, 1).is_empty());
}
