//! Scores read from cmdk 1.1's `defaultFilter` for the same arguments. The palette's parity
//! vectors (`tools/parity/vectors/stores/palette.ts`) replay many more through the Rune model.

use super::command_score;

fn assert_score(value: &str, search: &str, keywords: &[&str], want: f64) {
    let keywords: Vec<String> = keywords.iter().map(|k| (*k).to_owned()).collect();
    let got = command_score(value, search, &keywords);
    assert!((got - want).abs() < 1e-12, "{value:?} for {search:?}: want {want}, got {got}");
}

#[test]
fn an_exact_name_scores_one() {
    assert_score("poteto-mode", "poteto-mode", &[], 1.0);
}

#[test]
fn a_subsequence_across_word_breaks_matches() {
    assert_score("poteto-mode", "potetomode", &[], 0.9);
    assert_score("Fuzzy slash command search", "fuzzyslash", &[], 0.890_910_900_000_000_1);
    assert_score("use-chat.ts", "usechat", &[], 0.891);
}

#[test]
fn characters_out_of_order_or_absent_score_zero() {
    assert_score("chat-use.ts", "usechat", &[], 0.0);
    assert_score("README.md", "xyz", &[], 0.0);
}

#[test]
fn keywords_join_the_value() {
    assert_score("open settings", "set", &["preferences"], 0.891);
}

#[test]
fn a_swapped_pair_scores_as_a_transposition() {
    assert_score("abc", "acb", &[], 0.1);
}

