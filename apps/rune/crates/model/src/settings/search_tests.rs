//! `src/renderer/lib/settings-search.test.ts`, case for case.

use super::{Entry, Runtime, fuzzy_score, score_entry, search};

const fn entry(page: &'static str, label: &'static str, description: &'static str, keywords: &'static [&'static str]) -> Entry {
    Entry {
        page,
        label,
        description,
        keywords,
        anchor: None,
        reveal: None,
        runtime: Runtime::Any,
    }
}

#[test]
fn an_empty_query_scores_zero() {
    assert_eq!(fuzzy_score("", "Font Family"), Some(0));
}

#[test]
fn a_case_insensitive_subsequence_matches() {
    assert!(fuzzy_score("ff", "Font Family").is_some());
    assert!(fuzzy_score("FONT", "font family").is_some());
}

#[test]
fn characters_out_of_order_do_not_match() {
    assert_eq!(fuzzy_score("zx", "Font Family"), None);
    assert_eq!(fuzzy_score("yltimaf", "Font Family"), None);
}

#[test]
fn a_query_longer_than_the_text_does_not_match() {
    assert_eq!(fuzzy_score("abcdef", "abc"), None);
}

#[test]
fn consecutive_matches_outscore_scattered_ones() {
    let consecutive = fuzzy_score("font", "font family").expect("a match");
    let scattered = fuzzy_score("fnt", "font family").expect("a match");
    assert!(consecutive > scattered);
}

#[test]
fn word_starts_outscore_mid_word_matches() {
    let boundary = fuzzy_score("fa", "go fast").expect("a match");
    let midword = fuzzy_score("fa", "gofast").expect("a match");
    assert!(boundary > midword);
}

#[test]
fn scores_match_the_react_matcher_exactly() {
    // "font" in "font family": f at 0 (+4 start, -0), o/n/t consecutive (+6 each) = 22.
    assert_eq!(fuzzy_score("font", "font family"), Some(22));
    // "fa" in "go fast": f at 3 (+4, -3), a consecutive (+6) = 7.
    assert_eq!(fuzzy_score("fa", "go fast"), Some(7));
}

static FONT: Entry = entry("appearance", "Font Family", "Choose a monospace font for terminal text.", &["typeface"]);

#[test]
fn an_entry_scores_zero_for_an_empty_query() {
    assert_eq!(score_entry("", &FONT), Some(0));
}

#[test]
fn a_label_match_outranks_a_description_match() {
    let label = entry("shell", "Default Shell", "", &[]);
    let description = entry("updates", "Updates", "restart the shell after updating", &[]);
    let by_label = score_entry("shell", &label).expect("a match");
    let by_description = score_entry("shell", &description).expect("a match");
    assert!(by_label > by_description);
}

#[test]
fn an_entry_matches_through_its_keywords() {
    assert!(score_entry("typeface", &FONT).is_some());
}

#[test]
fn an_entry_without_a_match_scores_none() {
    assert_eq!(score_entry("zzz", &FONT), None);
}

static INDEX: [Entry; 4] = [
    entry("appearance", "Font Family", "monospace font", &[]),
    entry("appearance", "Font Size", "adjust text size", &[]),
    entry("updates", "Auto-update", "check for updates", &[]),
    entry("shell", "Default Shell", "", &["bash", "zsh"]),
];

fn index() -> Vec<&'static Entry> {
    INDEX.iter().collect()
}

#[test]
fn a_blank_query_returns_nothing() {
    assert!(search("", &index()).is_empty());
    assert!(search("   ", &index()).is_empty());
}

#[test]
fn font_surfaces_the_font_settings() {
    let hits = search("font", &index());
    assert!(hits.len() >= 2);
    assert!(hits.iter().all(|h| h.entry.label.starts_with("Font")));
}

#[test]
fn a_keyword_finds_its_setting() {
    assert_eq!(search("zsh", &index())[0].entry.label, "Default Shell");
}

#[test]
fn the_acp_v2_switch_is_found() {
    for query in ["ACP v2", "acp v2 (preview)", "v2"] {
        let hits = search(query, &super::super::search_index::APP.iter().collect::<Vec<_>>());
        assert_eq!(hits.first().map(|hit| hit.entry.label), Some("Available agents"), "{query}");
    }
}

#[test]
fn hits_come_best_first() {
    let hits = search("update", &index());
    assert!(hits.windows(2).all(|w| w[0].score >= w[1].score));
}

static TIED: [Entry; 3] = [entry("p", "Shell b", "", &[]), entry("p", "shell a", "", &[]), entry("p", "Shell c", "", &[])];

#[test]
fn equal_scores_sort_by_label() {
    let hits = search("shell", &TIED.iter().collect::<Vec<_>>());
    assert!(hits.windows(2).all(|w| w[0].score == w[1].score));
    let labels: Vec<_> = hits.iter().map(|h| h.entry.label).collect();
    assert_eq!(labels, ["shell a", "Shell b", "Shell c"]);
}
