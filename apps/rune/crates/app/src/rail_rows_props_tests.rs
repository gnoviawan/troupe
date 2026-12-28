//! What the rail says about a project's chats against the rows it draws (#3012, from #2957, #3641): the
//! project's needs-you count, "Show N more", and the rows Up and Down move between.

use client::ws::Command;
use proptest::prelude::*;
use rune::Runtime;
use serde_json::json;
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::tests::{confirm_write, runtime_with, shared_layout_state};

const FOLDERS: [&str; 2] = ["f", "g"];

#[derive(Clone, Debug)]
struct Chat {
    folder: Option<usize>,
    pinned: bool,
    archived: bool,
    needs_you: bool,
}

#[derive(Clone, Debug)]
struct Case {
    chats: Vec<Chat>,
    /// Which folders exist, and are folded.
    folders: [Option<bool>; 2],
    show_all: bool,
    folded: bool,
    shelf_open: bool,
    open: Option<usize>,
    /// The rail's filter: every chat matches "chat", one of them "chat <n>".
    filter: Option<Option<usize>>,
    collapsed_rail: bool,
}

fn a_case() -> impl Strategy<Value = Case> {
    let chat = (prop::option::weighted(0.3, 0..2usize), prop::bool::weighted(0.1), prop::bool::weighted(0.15), prop::bool::weighted(0.4))
        .prop_map(|(folder, pinned, archived, needs_you)| Chat { folder, pinned, archived, needs_you });
    let folder = || prop::option::weighted(0.6, any::<bool>());
    (
        // Mostly past the five rows a list shows.
        prop_oneof![1 => prop::collection::vec(chat.clone(), 0..5), 3 => prop::collection::vec(chat, 5..10)],
        [folder(), folder()],
        prop::bool::weighted(0.3),
        prop::bool::weighted(0.15),
        any::<bool>(),
        prop::option::weighted(0.6, 0..10usize),
        prop::option::weighted(0.25, prop::option::of(0..10usize)),
        prop::bool::weighted(0.15),
    )
        .prop_map(|(chats, folders, show_all, folded, shelf_open, open, filter, collapsed_rail)| Case {
            chats, folders, show_all, folded, shelf_open, open, filter, collapsed_rail,
        })
}

fn sent(s: &mut State, act: impl FnOnce(&mut State)) {
    let before = s.session.sync.sent.len();
    act(s);
    if s.session.sync.sent.len() > before {
        confirm_write(s);
    }
}

fn draw(case: &Case) -> Runtime<State> {
    let mut s = shared_layout_state(case.chats.len());
    for (id, folded) in FOLDERS.iter().zip(case.folders) {
        let Some(folded) = folded else { continue };
        sent(&mut s, |s| {
            s.sidebar_apply(model::sidebar_layout::Op::AddFolder {
                id: (*id).into(), project_id: "p-a".into(), name: format!("Folder {id}"), color: None, before: None, after: None,
            });
        });
        if folded {
            sent(&mut s, |s| {
                s.sidebar_apply(model::sidebar_layout::Op::SetCollapsed { target: model::sidebar_layout::ops::FoldTarget::Folder, id: (*id).into(), collapsed: true });
            });
        }
    }
    let mut sessions = serde_json::Map::new();
    for (i, chat) in case.chats.iter().enumerate() {
        let id = format!("chat-{i}");
        if let Some(folder) = chat.folder.filter(|at| case.folders[*at].is_some()) {
            sent(&mut s, |s| s.file_chat(&id, Some(FOLDERS[folder])));
        }
        if chat.pinned {
            sent(&mut s, |s| s.pin_chat("p-a", &id, true));
        }
        if chat.archived {
            sent(&mut s, |s| s.archive_chat(&id, true));
        }
        sessions.insert(id, json!({ "busy": false, "needsYou": chat.needs_you, "unread": false, "turnEnd": null, "projectId": "p-a" }));
    }
    s.apply(client::ws::Output::WatchState {
        watch: troupe_protocol::ws::WsWatchName::ChatActivity,
        scope: String::new(),
        state: json!({ "sessions": sessions }),
    });
    if case.show_all {
        sent(&mut s, |s| s.toggle_chats_shown_all("p-a"));
    }
    if case.shelf_open != s.archived_shelf_open("p-a") {
        sent(&mut s, |s| s.toggle_archived_shelf("p-a"));
    }
    if case.folded {
        sent(&mut s, |s| s.toggle_project_chats("p-a"));
    }
    s.layout.record.rail_expanded = !case.collapsed_rail;
    let mut rt = runtime_with(s, (1280.0, 2400.0));
    if let Some(open) = case.open.filter(|at| *at < case.chats.len()) {
        let id = format!("chat-{open}");
        rt.update(|s, _| s.show_chat(&id));
        // Its project opens first: the host has no saved panes for it, which takes two reads.
        for _ in 0..2 {
            rt.frame(1.0);
            let sync = &rt.state.session.sync;
            let reads: Vec<u64> = sync
                .sent
                .iter()
                .filter_map(|command| match command {
                    Command::Call { call, kind: WsRequestType::StoreRead, .. } if sync.pending.contains_key(call) => Some(*call),
                    _ => None,
                })
                .collect();
            rt.update(|s, _| {
                for call in reads {
                    s.apply(client::ws::Output::Reply { call, result: Ok(None) });
                }
            });
        }
        rt.update(|s, _| s.sync_chats());
        rt.frame(1.0);
        assert_eq!(crate::view::active_chat_session(&rt.state).as_deref(), Some(id.as_str()), "the chat is open");
    }
    if let Some(filter) = case.filter.filter(|_| !case.collapsed_rail) {
        rt.update(|s, tx| s.toggle_rail_filter(tx));
        rt.update(|s, _| s.rail.filter.as_mut().expect("the field").text = filter.map_or("chat".into(), |at| format!("chat {at}")));
    }
    for _ in 0..4 {
        rt.frame(1.0);
    }
    rt.settle_all();
    rt.frame(1.0);
    rt
}

/// The number the element keyed `key` says, 0 without one.
fn says(rt: &Runtime<State>, key: &str) -> usize {
    let label = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).and_then(|e| e.label);
    label.map_or(0, |label| label.split(' ').find_map(|word| word.parse().ok()).unwrap_or(0))
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 96, ..ProptestConfig::default() })]

    /// The count and the rows between them say each chat that needs you once. "Show N more" names
    /// the rows left out, and Up and Down reach the rows on screen, in their order.
    #[test]
    fn the_rail_says_what_its_rows_leave_out(case in a_case()) {
        let rt = draw(&case);
        let elements = rt.elements();
        let drawn: Vec<String> = elements.iter().filter(|e| !e.exiting).filter_map(|e| e.key.clone()).collect();
        let chat_drawn = |at: usize| drawn.contains(&format!("rail-chat-chat-{at}"));
        for at in 0..case.chats.len() {
            let times = drawn.iter().filter(|key| **key == format!("rail-chat-chat-{at}")).count();
            prop_assert!(times <= 1, "chat {at} has {times} rows");
        }

        let project = drawn.iter().any(|key| key == "project-item-p-a");
        if project && !case.collapsed_rail {
            let left: Vec<usize> = (0..case.chats.len()).filter(|at| case.chats[*at].needs_you && !chat_drawn(*at)).collect();
            prop_assert_eq!(says(&rt, "project-needs-you-p-a"), left.len(), "chats without a row that need you: {:?}", left);
        }

        if !case.collapsed_rail && !case.folded && case.filter.is_none() {
            let folded = |chat: &Chat| !chat.pinned && chat.folder.is_some_and(|at| case.folders[at] == Some(true));
            let listed = (0..case.chats.len()).filter(|at| !case.chats[*at].archived && !folded(&case.chats[*at]));
            let chats_left = listed.filter(|at| !chat_drawn(*at)).count();
            let folders_left = (0..2).filter(|at| case.folders[*at].is_some() && !drawn.contains(&format!("rail-chat-folder-{}", FOLDERS[*at]))).count();
            prop_assert_eq!(says(&rt, "rail-show-more-p-a"), chats_left + folders_left, "rows left out");
        }

        let is_row = |key: &String| {
            key.starts_with("project-item-") || key.starts_with("rail-chat-folder-") && key.len() == "rail-chat-folder-f".len() || key.starts_with("rail-chat-chat-")
        };
        let rows: Vec<String> = drawn.iter().filter(|key| is_row(key)).cloned().collect();
        prop_assert_eq!(rt.state.rail.rows.keys(), rows, "Up and Down");
    }
}
