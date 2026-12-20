//! Property tests for the Rail layout, one per past fix (#3012, P1.2a).
//!
//! Layouts are built the way the app builds them: a random sequence of ops
//! applied to the empty layout, over small id pools so ops collide often.

use proptest::prelude::*;
use proptest::sample::{select, subsequence};

use super::ops::ChatBlock;
use super::{
    Chat, Layout, Op, RESERVED_ID, apply, cmp_ids, implied_key, layout_chats, layout_projects,
    parse,
};

const PROJECTS: [&str; 4] = ["p0", "p1", "p2", "p3"];
const GROUPS: [&str; 2] = ["g0", "g1"];
const FOLDERS: [&str; 3] = ["f0", "f1", "f2"];
const CHATS: [&str; 5] = ["c0", "c1", "c2", "c3", "c4"];

fn id(pool: &'static [&'static str]) -> impl Strategy<Value = String> {
    select(pool).prop_map(str::to_string)
}

fn ids(pool: &'static [&'static str]) -> impl Strategy<Value = Vec<String>> {
    subsequence(pool, 0..=pool.len()).prop_map(|ids| ids.into_iter().map(str::to_string).collect())
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        id(&GROUPS).prop_map(|id| Op::AddGroup {
            id,
            name: "group".into(),
            color: None,
            before: None,
            after: None
        }),
        id(&GROUPS).prop_map(|id| Op::RemoveGroup { id }),
        (
            id(&PROJECTS),
            proptest::option::of(id(&GROUPS)),
            proptest::option::of(id(&PROJECTS))
        )
            .prop_map(|(id, group_id, after)| Op::MoveProject {
                id,
                group_id,
                before: None,
                after
            }),
        ids(&PROJECTS).prop_map(|ids| Op::PlaceProjects { ids }),
        id(&PROJECTS).prop_map(|id| Op::ForgetProject { id }),
        (ids(&PROJECTS), proptest::option::of(any::<bool>()))
            .prop_map(|(ids, collapsed)| Op::FoldProjects { ids, collapsed }),
        (id(&FOLDERS), id(&PROJECTS)).prop_map(|(id, project_id)| Op::AddFolder {
            id,
            project_id,
            name: "folder".into(),
            color: None,
            before: None,
            after: None,
        }),
        id(&FOLDERS).prop_map(|id| Op::RemoveFolder { id }),
        (id(&CHATS), proptest::option::of(id(&FOLDERS)))
            .prop_map(|(id, folder_id)| Op::FileChat { id, folder_id }),
        (id(&CHATS), proptest::option::of(id(&FOLDERS))).prop_map(|(id, folder_id)| Op::MoveChat {
            id,
            to: ChatBlock::Recent,
            folder_id,
            lower: None,
            upper: None,
        }),
        (id(&CHATS), any::<bool>()).prop_map(|(id, pinned)| Op::SetPinned {
            id,
            pinned,
            lower: None,
            upper: None
        }),
        (id(&CHATS), any::<bool>(), 0.0..1e6f64).prop_map(|(id, archived, at)| Op::SetArchived {
            id,
            archived,
            at
        }),
        id(&CHATS).prop_map(|id| Op::ResetChatPosition { id }),
    ]
}

fn layout() -> impl Strategy<Value = Layout> {
    (any::<bool>(), proptest::collection::vec(op(), 0..24)).prop_map(|(focus_mode, ops)| {
        let mut layout = Layout {
            focus_mode,
            ..Layout::default()
        };
        for op in &ops {
            apply(&mut layout, op);
        }
        layout
    })
}

/// Every project row in the order the Rail lists it, with its group.
fn listed(layout: &Layout, open: &[String]) -> Vec<(Option<String>, String)> {
    let view = layout_projects(layout, open);
    let mut rows: Vec<(Option<String>, String)> = Vec::new();
    for group in view.groups {
        rows.extend(
            group
                .project_ids
                .into_iter()
                .map(|p| (Some(group.id.clone()), p)),
        );
    }
    rows.extend(view.ungrouped.into_iter().map(|p| (None, p)));
    rows
}

fn chats() -> impl Strategy<Value = Vec<Chat>> {
    proptest::collection::vec(0.0..1e6f64, CHATS.len()).prop_map(|at| {
        CHATS
            .iter()
            .zip(at)
            .map(|(id, at)| Chat {
                id: (*id).to_string(),
                last_activity_at: at,
            })
            .collect()
    })
}

proptest! {
    /// From b864d3c7b (#2957): folding or unfolding projects only changes what they show, never
    /// where they list. Folding an unplaced project used to give it a place after the placed
    /// ones, so it jumped above unplaced projects that came before it.
    #[test]
    fn folding_never_changes_the_project_order(
        layout in layout(),
        open in Just(PROJECTS.iter().map(|p| (*p).to_string()).collect::<Vec<_>>()).prop_shuffle(),
        fold in ids(&PROJECTS),
        collapsed in proptest::option::of(any::<bool>()),
    ) {
        let before = listed(&layout, &open);
        let mut folded = layout.clone();
        apply(&mut folded, &Op::FoldProjects { ids: fold, collapsed });
        prop_assert_eq!(listed(&folded, &open), before);
    }

    /// From 219cbe530 (#2957): a chat drop that lands after another device removed its
    /// destination folder leaves the chat where it was. It used to clear the chat's folder and
    /// give it a new place in Recent.
    #[test]
    fn a_move_into_a_folder_that_is_gone_changes_nothing(layout in layout(), chat in id(&CHATS)) {
        let mut after = layout.clone();
        apply(&mut after, &Op::MoveChat {
            id: chat,
            to: ChatBlock::Recent,
            folder_id: Some("gone".into()),
            lower: None,
            upper: None,
        });
        prop_assert_eq!(after, layout);
    }

    /// From 1582c4f48 (#2957): `__proto__` is no id. In JavaScript a table entry with that id
    /// sets the table's prototype and vanishes, so an op naming it must change nothing in
    /// either client.
    #[test]
    fn an_op_naming_the_reserved_id_changes_nothing(layout in layout(), op in op()) {
        let mut wire = serde_json::to_value(&op).unwrap();
        let fields = wire.as_object_mut().unwrap();
        let named: Vec<String> = fields
            .iter()
            .filter(|(field, value)| {
                ["id", "groupId", "projectId", "folderId", "before", "after"].contains(&field.as_str()) && value.is_string()
            })
            .map(|(field, _)| field.clone())
            .collect();
        prop_assume!(!named.is_empty());
        for field in named {
            fields.insert(field, serde_json::Value::String(RESERVED_ID.into()));
        }
        let reserved: Op = serde_json::from_value(wire).unwrap();
        let mut after = layout.clone();
        apply(&mut after, &reserved);
        prop_assert_eq!(after, layout);
    }

    /// From 1582c4f48 (#2957): a stored record never yields an entry with the reserved id.
    #[test]
    fn parse_drops_the_reserved_id(layout in layout()) {
        let mut wire = serde_json::to_value(&layout).unwrap();
        for table in ["groups", "projects", "folders", "chats", "sections"] {
            let entries = wire[table].as_object_mut().unwrap();
            let sample = entries.values().next().cloned().unwrap_or_else(|| serde_json::json!({}));
            entries.insert(RESERVED_ID.into(), sample);
        }
        let parsed = parse(&wire);
        prop_assert!(!parsed.groups.contains_key(RESERVED_ID));
        prop_assert!(!parsed.projects.contains_key(RESERVED_ID));
        prop_assert!(!parsed.folders.contains_key(RESERVED_ID));
        prop_assert!(!parsed.chats.contains_key(RESERVED_ID));
        prop_assert!(!parsed.sections.contains_key(RESERVED_ID));
    }

    /// From 60895018e (#2957): each list sorts by its own key. Unpinned chats outside this
    /// project's folders, including chats filed in another project's folder, sort by
    /// `order_key`; chats inside a folder sort by `folder_key`. Either falls back to activity.
    #[test]
    fn each_chat_list_sorts_by_its_own_key(layout in layout(), project in id(&PROJECTS), chats in chats()) {
        let view = layout_chats(&layout, &project, &chats);
        let activity = |id: &str| chats.iter().find(|chat| chat.id == id).unwrap().last_activity_at;
        let order = |id: &str| {
            layout.chats.get(id).and_then(|entry| entry.order_key.clone()).unwrap_or_else(|| implied_key(activity(id)))
        };
        let in_folder = |id: &str| {
            layout.chats.get(id).and_then(|entry| entry.folder_key.clone()).unwrap_or_else(|| implied_key(activity(id)))
        };
        let sorted = |ids: &[String], key: &dyn Fn(&str) -> String| {
            ids.windows(2).all(|pair| {
                let (a, b) = (&pair[0], &pair[1]);
                key(a).cmp(&key(b)).then_with(|| cmp_ids(a, b)).is_lt()
            })
        };
        prop_assert!(sorted(&view.recent, &order), "recent {:?} is not in order_key order", view.recent);
        for folder in &view.folders {
            prop_assert!(sorted(&folder.chat_ids, &in_folder), "folder {} {:?} is not in folder_key order", folder.id, folder.chat_ids);
        }
    }
}

proptest! {
    /// From 77a056485 (#2957): folding or unfolding projects holds for each one named, in the
    /// same op, even a project with no entry yet. It used to skip a project with no entry, so its
    /// fold was lost. Every other project keeps its entry.
    #[test]
    fn a_fold_holds_for_every_named_project(
        layout in layout(),
        fold in ids(&PROJECTS),
        collapsed in any::<bool>(),
    ) {
        let mut folded = layout.clone();
        apply(&mut folded, &Op::FoldProjects { ids: fold.clone(), collapsed: Some(collapsed) });
        for id in &fold {
            prop_assert_eq!(folded.projects.get(id).and_then(|entry| entry.collapsed), Some(collapsed), "{}", id);
        }
        for id in PROJECTS.iter().filter(|id| !fold.iter().any(|f| f == *id)) {
            prop_assert_eq!(folded.projects.get(*id), layout.projects.get(*id), "{}", id);
        }
    }

    /// From 77a056485 (#2957): dropping the fold of projects leaves focus mode to decide, and
    /// leaves no entry that holds nothing: a project with a place keeps it, any other loses its
    /// entry. Every other project keeps its entry.
    #[test]
    fn dropping_a_fold_leaves_no_empty_entry(layout in layout(), fold in ids(&PROJECTS)) {
        let mut dropped = layout.clone();
        apply(&mut dropped, &Op::FoldProjects { ids: fold.clone(), collapsed: None });
        for id in &fold {
            let before = layout.projects.get(id);
            let after = dropped.projects.get(id);
            match before.and_then(|entry| entry.key.as_ref()) {
                Some(key) => {
                    let after = after.expect("a placed project keeps its entry");
                    prop_assert_eq!(after.key.as_ref(), Some(key));
                    prop_assert_eq!(&after.group_id, &before.expect("placed").group_id);
                    prop_assert_eq!(after.collapsed, None);
                }
                None => prop_assert!(after.is_none(), "{} kept {:?}", id, after),
            }
        }
        for id in PROJECTS.iter().filter(|id| !fold.iter().any(|f| f == *id)) {
            prop_assert_eq!(dropped.projects.get(*id), layout.projects.get(*id), "{}", id);
        }
    }
}
