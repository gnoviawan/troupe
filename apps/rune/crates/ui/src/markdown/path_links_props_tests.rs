//! Property test for the file paths in prose, from a04bd4d8b (#2685) (#3012).

use proptest::prelude::*;
use proptest::sample::select;

use super::links::find_paths;

/// A path that is one by itself, whatever stands around it.
fn a_path() -> impl Strategy<Value = String> {
    let folder = || select(vec!["src", "a", "v2.0", "node_modules", "(app)", "[id]", "@scope", "été", "2024"]);
    let file = select(vec!["main.rs", "a.test.ts", "README.md", ".env", "page.tsx", "données.csv", "[slug].tsx"]);
    let start = select(vec!["", "", "", "./", "../", "~/", "/", "C:/", "/usr/"]);
    let line = select(vec!["", "", "", ":12", ":12:4"]);
    (start, prop::collection::vec(folder(), 1..4), file, line, any::<bool>()).prop_map(|(start, folders, file, line, windows)| {
        let path = format!("{start}{}/{file}", folders.join("/"));
        format!("{}{line}", if windows { path.replace('/', "\\") } else { path })
    })
}

/// A path as prose has it, with what is around it.
fn a_mention() -> impl Strategy<Value = (String, String, String)> {
    let wrapper = select(vec![("", ""), ("", ""), ("'", "'"), ("\"", "\""), ("(", ")"), ("[", "]"), ("('", "')"), ("([", "])"), ("(\"", "\")")]);
    // Also half of what wraps it: the rest stands further off.
    let half = select(vec![(true, true), (true, true), (true, true), (true, false), (false, true)]);
    let before = select(vec!["", "", "", "error:", "<", "|"]);
    let after = select(vec!["", "", "", ".", ",", ";", "!", "?", "...", ":", ">", "|"]);
    (a_path(), wrapper, half, before, after).prop_map(|(path, (open, close), (opens, closes), before, after)| {
        let (open, close) = (if opens { open } else { "" }, if closes { close } else { "" });
        // Half of a pair around a path with the other half in it can be either's.
        let own = |part: &str| part.chars().any(|c| path.contains(c));
        let bare = opens != closes && ["'", "()", "[]"].iter().any(|pair| own(pair));
        let (open, close) = if bare { ("", "") } else { (open, close) };
        (format!("{before}{open}"), path, format!("{close}{after}"))
    })
}

/// Words with slashes, dots and colons that are no path.
fn prose() -> impl Strategy<Value = String> {
    let words = vec!["see", "and/or", "Page / board", "2.5/3.0", "/", "~/", "it's", "https://troupe.dev/a/b.html", "(http://x.io/src/a.rs)", "12:30", "e.g.", "n/a", "'quoted'", "«é»"];
    prop::collection::vec(select(words), 0..4).prop_map(|words| words.join(" "))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    /// Each path in prose is found, with its line and without the quotes, brackets and
    /// punctuation around it, and nothing else is.
    #[test]
    fn the_paths_of_a_text_are_found_bare((texts, last) in (prop::collection::vec((prose(), a_mention()), 0..4), prose())) {
        let (mut text, mut paths) = (String::new(), Vec::new());
        for (prose, (before, path, after)) in &texts {
            text += &format!("{prose} {before}");
            paths.push(text.len()..text.len() + path.len());
            text += &format!("{path}{after} ");
        }
        text += &last;
        let found = find_paths(&text);
        prop_assert_eq!(&found, &paths, "{:?}: {:?}", text, found.iter().map(|at| &text[at.clone()]).collect::<Vec<_>>());
    }
}
