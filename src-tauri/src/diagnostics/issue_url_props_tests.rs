//! Property test for reading the filed issue's link from `gh issue create` output (#3012,
//! P1.3ak), from f0ee5db04 (#1792): around the termul -> troupe rename, `gh` can print the new
//! issue under either repo name, and a report that only accepted one read a filed issue as not
//! filed.
//!
//! The output is random tokens joined by random whitespace (spaces, tabs, newlines). Tokens are
//! issue links under either name, and decoys:
//! - another owner or repo;
//! - a pull request link;
//! - an issue number that's empty, has a letter, a trailing slash or a query;
//! - a capitalized owner;
//! - a bare word.
//!
//! The oracle is the documented shape, with the repo names written out here rather than read
//! from the production list: the first token that is `https://github.com/gnoviawan/<name>/
//! issues/<digits>` for one of the two names, or nothing.
//!
//! Links are built from the bare names, as `tests.rs` does, so the rebrand codemod, which
//! rewrites full repo URLs, can't turn the old-name case into a second new-name case.

use proptest::prelude::*;
use proptest::sample::select;

use super::parse_issue_url;

/// Every name the issue repo has had.
const NAMES: [&str; 2] = ["termul", "troupe"];
const OWNER: &str = "gnoviawan";

/// A token, and whether it is an issue link the parser must take.
fn token() -> impl Strategy<Value = (String, bool)> {
    let number = (1u32..100_000).prop_map(|n| n.to_string());
    let link = (select(&NAMES[..]), number.clone()).prop_map(|(name, n)| {
        (
            format!("https://github.com/{OWNER}/{name}/issues/{n}"),
            true,
        )
    });
    let decoy = (select(&NAMES[..]), number).prop_flat_map(|(name, n)| {
        prop_oneof![
            Just(format!("https://github.com/other/{name}/issues/{n}")),
            Just(format!("https://github.com/{OWNER}/other/issues/{n}")),
            Just(format!("https://github.com/{OWNER}/{name}/pull/{n}")),
            Just(format!("https://github.com/{OWNER}/{name}/issues/")),
            Just(format!("https://github.com/{OWNER}/{name}/issues/{n}a")),
            Just(format!("https://github.com/{OWNER}/{name}/issues/{n}/")),
            Just(format!("https://github.com/{OWNER}/{name}/issues/{n}?x=1")),
            Just(format!("https://github.com/Gnoviawan/{name}/issues/{n}")),
            Just(format!("http://github.com/{OWNER}/{name}/issues/{n}")),
            Just("https://github.com/settings/tokens".to_owned()),
            Just("Creating".to_owned()),
        ]
        .prop_map(|token| (token, false))
    });
    prop_oneof![1 => link, 3 => decoy]
}

fn whitespace() -> impl Strategy<Value = &'static str> {
    select(&[" ", "\n", "\t", "  ", "\r\n", " \n"][..])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn the_first_issue_link_under_either_name_is_taken(
        tokens in proptest::collection::vec((token(), whitespace()), 0..8),
        lead in whitespace(),
    ) {
        let mut stdout = lead.to_owned();
        for ((token, _), gap) in &tokens {
            stdout.push_str(token);
            stdout.push_str(gap);
        }
        let want = tokens.iter().find(|((_, link), _)| *link).map(|((token, _), _)| token.clone());
        prop_assert_eq!(parse_issue_url(&stdout), want, "{:?}", stdout);
    }
}
