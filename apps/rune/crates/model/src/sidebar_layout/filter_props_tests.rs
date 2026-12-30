//! Property tests for the Rail filter, from 15e44af05 (#3012, P1.2q).
//!
//! The Rail filter narrows the sidebar to the projects, chats and folders whose names hold
//! the query, as React's `src/renderer/lib/sidebar-layout/filter.ts` does. Both clients read
//! the same query, so Rune trims it with JavaScript's whitespace set, not Rust's.

use proptest::prelude::*;
use proptest::sample::select;

use super::{FilterChat, FilterFolder, FilterProject, matches, normalize};

/// What `String.prototype.trim` strips (ECMAScript WhiteSpace and LineTerminator). Node
/// strips exactly these 25 code points from `c + "x" + c`.
const JS_WHITESPACE: [u32; 25] = [
    0x9, 0xa, 0xb, 0xc, 0xd, 0x20, 0xa0, 0x1680, 0x2000, 0x2001, 0x2002, 0x2003, 0x2004, 0x2005,
    0x2006, 0x2007, 0x2008, 0x2009, 0x200a, 0x2028, 0x2029, 0x202f, 0x205f, 0x3000, 0xfeff,
];

/// From 15e44af05: every Unicode scalar is trimmed from both ends of the query exactly
/// when JavaScript's `trim` would trim it. U+FEFF is stripped and U+0085 is kept, unlike
/// Rust's `trim`.
#[test]
fn the_query_is_trimmed_as_javascript_trims_it() {
    for c in (0..=0x10_ffff_u32).filter_map(char::from_u32) {
        let padded = format!("{c}x{c}");
        let want = if JS_WHITESPACE.contains(&(c as u32)) {
            "x".to_owned()
        } else {
            padded.to_lowercase()
        };
        assert_eq!(normalize(&padded), want, "U+{:04X}", c as u32);
    }
}

fn word() -> impl Strategy<Value = String> {
    "[a-zA-Z]{1,6}( [a-zA-Z]{1,6})?"
}

fn project() -> impl Strategy<Value = FilterProject> {
    (
        word(),
        proptest::option::of(word()),
        proptest::collection::vec((word(), proptest::option::of(word())), 0..5),
        proptest::collection::vec(word(), 0..4),
    )
        .prop_map(|(name, group_name, chats, folders)| FilterProject {
            name,
            group_name,
            chats: chats
                .into_iter()
                .enumerate()
                .map(|(i, (title, folder_name))| FilterChat {
                    id: format!("chat-{i}"),
                    title,
                    folder_name,
                })
                .collect(),
            folders: folders
                .into_iter()
                .enumerate()
                .map(|(i, name)| FilterFolder {
                    id: format!("folder-{i}"),
                    name,
                })
                .collect(),
        })
}

/// Which field a query is taken from.
#[derive(Clone, Copy, Debug)]
enum Field {
    Project,
    Group,
    ChatTitle(usize),
    ChatFolder(usize),
    Folder(usize),
}

fn field_text(p: &FilterProject, f: Field) -> Option<&str> {
    match f {
        Field::Project => Some(&p.name),
        Field::Group => p.group_name.as_deref(),
        Field::ChatTitle(i) => p.chats.get(i).map(|c| c.title.as_str()),
        Field::ChatFolder(i) => p.chats.get(i).and_then(|c| c.folder_name.as_deref()),
        Field::Folder(i) => p.folders.get(i).map(|f| f.name.as_str()),
    }
}

proptest! {
    /// A query taken from any name, in any letter case and padded with JavaScript
    /// whitespace, finds that name's owner: the whole project for its name or group, the
    /// chat for its title or folder, and the folder for its name, even a folder with no chats
    /// in it (15e44af05). Ids come back in project order, each once, and every one holds the
    /// query.
    #[test]
    fn a_query_from_any_name_finds_its_owner(
        p in project(),
        field in prop_oneof![
            Just(Field::Project),
            Just(Field::Group),
            (0usize..5).prop_map(Field::ChatTitle),
            (0usize..5).prop_map(Field::ChatFolder),
            (0usize..4).prop_map(Field::Folder),
        ],
        range in (any::<prop::sample::Index>(), any::<prop::sample::Index>()),
        upper in any::<bool>(),
        pad in select(&["", " ", "\t", "\u{feff}", "\u{3000}", "\n "][..]),
    ) {
        let Some(text) = field_text(&p, field) else { return Ok(()) };
        let (a, b) = (range.0.index(text.len()), range.1.index(text.len()));
        let (from, to) = (a.min(b), a.max(b) + 1);
        let piece = &text[from..to.min(text.len())];
        prop_assume!(!piece.trim().is_empty());
        let raw = if upper { piece.to_uppercase() } else { piece.to_lowercase() };
        let query = normalize(&format!("{pad}{raw}{pad}"));
        let hit = matches(&query, &p).expect("a query from a name matches");

        match field {
            Field::Project | Field::Group => prop_assert!(hit.all, "{:?}", hit),
            Field::ChatTitle(i) | Field::ChatFolder(i) => prop_assert!(hit.chat_ids.contains(&p.chats[i].id), "{:?}", hit),
            Field::Folder(i) => prop_assert!(hit.folder_ids.contains(&p.folders[i].id), "{:?}", hit),
        }
        let holds = |t: Option<&str>| t.is_some_and(|t| t.to_lowercase().contains(&query));
        let chats: Vec<String> = p.chats.iter().filter(|c| holds(Some(&c.title)) || holds(c.folder_name.as_deref())).map(|c| c.id.clone()).collect();
        let folders: Vec<String> = p.folders.iter().filter(|f| holds(Some(&f.name))).map(|f| f.id.clone()).collect();
        prop_assert_eq!(&hit.chat_ids, &chats);
        prop_assert_eq!(&hit.folder_ids, &folders);
        prop_assert_eq!(hit.all, holds(Some(&p.name)) || holds(p.group_name.as_deref()));
    }

    /// A query that's in no name matches nothing.
    #[test]
    fn a_query_in_no_name_matches_nothing(p in project(), query in "[0-9]{1,4}") {
        prop_assert_eq!(matches(&normalize(&query), &p), None);
    }
}
