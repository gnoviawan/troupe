//! Property tests for reopening a project's saved folders, from f8321d4dd (#2780) (#3012, P1.2l).
//!
//! Each saved folder is generated with its kind (the root, a folder under it, a sibling that
//! shares the root's prefix, a folder elsewhere), so what should open follows from the kind,
//! not from the path test under check.

use std::collections::BTreeSet;

use proptest::prelude::*;
use proptest::sample::select;

use super::{Effect, Event, Explorer, step};

/// A root, how it separates folders, the saved spelling of folders that share its prefix
/// without being under it, and saved folders outside it.
#[derive(Clone, Copy, Debug)]
struct Root {
    root: &'static str,
    sep: char,
    siblings: &'static [&'static str],
    outside: &'static [&'static str],
}

const ROOTS: [Root; 6] = [
    Root {
        root: "/p",
        sep: '/',
        siblings: &["/pp", "/pp/x", "/p.x"],
        outside: &["/q", "/q/p", "relative/p"],
    },
    Root {
        root: "/p/",
        sep: '/',
        siblings: &["/pp/x"],
        outside: &["/q/p"],
    },
    Root {
        root: "/",
        sep: '/',
        siblings: &[],
        outside: &["relative"],
    },
    Root {
        root: "C:\\p",
        sep: '\\',
        siblings: &["C:/pp", "C:/pp/x"],
        outside: &["D:/p/x", "C:/q"],
    },
    Root {
        root: "C:\\",
        sep: '\\',
        siblings: &[],
        outside: &["D:/x"],
    },
    Root {
        root: "/home/me/proj",
        sep: '/',
        siblings: &["/home/me/project/x"],
        outside: &["/home/me", "/home"],
    },
];

#[derive(Clone, Debug)]
enum Saved {
    /// The root itself, as the record spells it.
    Root,
    /// A folder under the root: its path segments.
    Under(Vec<&'static str>),
    Sibling(usize),
    Outside(usize),
}

fn saved() -> impl Strategy<Value = Saved> {
    prop_oneof![
        1 => Just(Saved::Root),
        3 => proptest::collection::vec(select(&["src", "ui", "a b", "é"][..]), 1..4).prop_map(Saved::Under),
        1 => any::<usize>().prop_map(Saved::Sibling),
        1 => any::<usize>().prop_map(Saved::Outside),
    ]
}

/// The saved spelling (always `/`) and, for a folder under the root, its spelling as the
/// explorer holds it (the root's separator).
fn spell(root: &Root, saved: &Saved) -> Option<(String, Option<String>)> {
    let base = root.root.trim_end_matches(['/', '\\']);
    Some(match saved {
        Saved::Root => (root.root.replace('\\', "/"), None),
        Saved::Under(segments) => {
            let tail = segments.join("/");
            let saved = format!("{}/{tail}", base.replace('\\', "/"));
            let held = format!(
                "{base}{}{}",
                root.sep,
                tail.replace('/', &root.sep.to_string())
            );
            (saved, Some(held))
        }
        Saved::Sibling(i) => (
            root.siblings
                .get(i % root.siblings.len().max(1))?
                .to_string(),
            None,
        ),
        Saved::Outside(i) => (root.outside[i % root.outside.len()].to_string(), None),
    })
}

fn rooted(root: &str) -> Explorer {
    let mut x = Explorer::default();
    step(&mut x, Event::Root(Some(root.into())));
    x
}

proptest! {
    /// From f8321d4dd (#2780): reopening a project opens exactly its saved folders under the
    /// root, in the root's spelling, and lists each once. The root, siblings that share its
    /// prefix and folders elsewhere stay closed, and folders open before are closed.
    #[test]
    fn exactly_the_saved_folders_under_the_root_open(
        root in select(&ROOTS[..]),
        before in proptest::collection::vec(saved(), 0..4),
        now in proptest::collection::vec(saved(), 0..8),
    ) {
        let mut x = rooted(root.root);
        let before: Vec<String> = before.iter().filter_map(|s| spell(&root, s)).map(|(s, _)| s).collect();
        x.restore_open(&before);

        let spelled: Vec<(String, Option<String>)> = now.iter().filter_map(|s| spell(&root, s)).collect();
        let saved: Vec<String> = spelled.iter().map(|(s, _)| s.clone()).collect();
        let fx = x.restore_open(&saved);

        let want: BTreeSet<String> = spelled.iter().filter_map(|(_, held)| held.clone()).collect();
        prop_assert_eq!(&x.open, &want, "saved {:?}", saved);
        let listed: Vec<&str> = fx
            .iter()
            .filter_map(|e| match e {
                Effect::List(dir) => Some(dir.as_str()),
                _ => None,
            })
            .collect();
        let unique: BTreeSet<&str> = listed.iter().copied().collect();
        prop_assert_eq!(unique.len(), listed.len(), "a folder listed twice: {:?}", listed);
        prop_assert!(listed.iter().all(|d| want.contains(*d)), "listed {:?}, want {:?}", listed, want);
    }

    /// The folders the record keeps (`open_dirs`, always `/`) open the same folders again.
    #[test]
    fn saved_open_folders_reopen_the_same_folders(
        root in select(&ROOTS[..]),
        now in proptest::collection::vec(saved(), 0..8),
    ) {
        let mut x = rooted(root.root);
        let saved: Vec<String> = now.iter().filter_map(|s| spell(&root, s)).map(|(s, _)| s).collect();
        x.restore_open(&saved);
        let open = x.open.clone();
        let kept = x.open_dirs();
        prop_assert!(kept.iter().all(|d| !d.contains('\\')), "{:?}", kept);

        let mut y = rooted(root.root);
        y.restore_open(&kept);
        prop_assert_eq!(y.open, open);
    }
}
