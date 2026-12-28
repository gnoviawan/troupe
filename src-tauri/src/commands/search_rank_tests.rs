use super::search::SearchFileHit;
use super::search_rank::*;

fn file(path: &str, ignored: bool) -> SearchFileHit {
    SearchFileHit {
        path: path.to_string(),
        ignored,
        kind: None,
    }
}

fn ranked(
    query: &str,
    hits: Vec<SearchFileHit>,
    cap: usize,
    ignored_cap: usize,
) -> (Vec<String>, bool) {
    let mut scored = ScoredHits::new(query);
    for hit in hits {
        scored.push(hit);
    }
    let (hits, left_out) = scored.rank(cap, ignored_cap);
    (hits.into_iter().map(|h| h.path).collect(), left_out)
}

#[test]
fn the_glob_is_the_query_as_an_escaped_subsequence() {
    assert_eq!(subsequence_glob("usechat"), "u*s*e*c*h*a*t");
    assert_eq!(subsequence_glob("a*b[c]"), r"a*\**b*\[*c*\]");
    // The scorer reads a space or dash as a word break that matches either.
    assert_eq!(subsequence_glob("use chat"), "u*s*e*c*h*a*t");
    assert_eq!(subsequence_glob("use-chat"), "u*s*e*c*h*a*t");
    // A folder separator can span nested folders.
    assert_eq!(subsequence_glob("chat/use"), "c*h*a*t*/**/*u*s*e");
}

#[test]
fn names_rank_best_first_and_out_of_order_names_drop() {
    let (paths, left_out) = ranked(
        "usechat",
        vec![
            file("lib/museum-chat.ts", false),
            file("src/hooks/use-chat.ts", false),
            file("chat-use.ts", false),
            file("use-chat-rehydrate.ts", false),
        ],
        100,
        20,
    );
    // Equal scores go to the shallower path.
    assert_eq!(
        paths,
        vec![
            "use-chat-rehydrate.ts",
            "src/hooks/use-chat.ts",
            "lib/museum-chat.ts"
        ]
    );
    assert!(!left_out);
}

#[test]
fn only_the_name_is_scored_unless_the_query_spans_folders() {
    let (paths, _) = ranked(
        "chat",
        vec![file("chat/other.ts", false), file("src/my-chat.ts", false)],
        100,
        20,
    );
    assert_eq!(paths, vec!["src/my-chat.ts"]);
    let (paths, _) = ranked(
        "chat/use",
        vec![
            file("src/chat/use-x.ts", false),
            file("src/chat/other.ts", false),
        ],
        100,
        20,
    );
    assert_eq!(paths, vec!["src/chat/use-x.ts"]);
}

#[test]
fn the_caps_keep_the_best_and_report_what_was_left_out() {
    let (paths, left_out) = ranked(
        "comp",
        vec![
            file("x/mycomponents.ts", false),
            file("compose.ts", false),
            file("node_modules/comp.js", true),
            file("node_modules/components.js", true),
        ],
        2,
        1,
    );
    assert_eq!(paths, vec!["compose.ts", "x/mycomponents.ts"]);
    assert!(left_out);

    let (paths, left_out) = ranked(
        "comp",
        vec![
            file("node_modules/components.js", true),
            file("compose.ts", false),
            file("node_modules/comp.js", true),
        ],
        3,
        1,
    );
    // Non-ignored first, then the best ignored hit within its own cap.
    assert_eq!(paths, vec!["compose.ts", "node_modules/comp.js"]);
    assert!(left_out);
}
