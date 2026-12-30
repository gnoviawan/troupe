use client::ws::Output;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::WsWatchName;

use crate::State;
use crate::tests::{connected, present, projects_frame, read_reply, runtime_with, tap};

/// The seeded state with `n` chats in alpha (`chat-0` the newest) and `activity` as the
/// `chat_activity` watch state.
fn seeded(n: usize, activity: Value) -> State {
    let mut s = connected();
    for call in 1..=5 {
        s.apply(read_reply(call, Value::Null));
    }
    s.apply(projects_frame());
    let chats: Vec<_> = (0..n)
        .map(|i| json!({ "sessionId": format!("chat-{i}"), "projectId": "p-a", "title": format!("Chat {i}"), "createdAt": 1000.0 - i as f64, "lastActivityAt": 1000.0 - i as f64 }))
        .collect();
    s.apply(Output::Reply { call: 6, result: Ok(Some(json!(chats))) });
    s.apply(Output::WatchState { watch: WsWatchName::ChatActivity, scope: String::new(), state: json!({ "sessions": activity }) });
    s
}

fn record(busy: bool, needs_you: bool, unread: bool) -> Value {
    json!({ "busy": busy, "needsYou": needs_you, "unread": unread, "turnEnd": null, "projectId": "p-a" })
}

fn element(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no {key}"))
}

fn label(rt: &Runtime<State>, key: &str) -> String {
    element(rt, key).label.unwrap_or_default()
}

fn labelled(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.label.as_deref() == Some(words))
}

#[test]
fn chat_rows_say_running_needs_you_and_finished_not_opened_yet() {
    let rt = runtime_with(
        seeded(4, json!({ "chat-0": record(true, false, false), "chat-1": record(false, true, false), "chat-2": record(false, false, true) })),
        (1280.0, 800.0),
    );
    assert_eq!(label(&rt, "rail-chat-chat-0"), "Chat 0, Running");
    assert_eq!(label(&rt, "rail-chat-chat-1"), "Chat 1, Needs you");
    assert_eq!(label(&rt, "rail-chat-chat-2"), "Chat 2, Finished · not opened yet");
    assert_eq!(label(&rt, "rail-chat-chat-3"), "Chat 3");
    // The running trail is the spinner; the idle one is the age.
    assert!(labelled(&rt, "Running"));
    assert_eq!(element(&rt, "rail-chat-chat-0").help.as_deref(), Some("Chat 0\nRunning"));
    assert_eq!(element(&rt, "rail-chat-chat-2").help.as_deref(), Some("Chat 2\nFinished · not opened yet"));
}

#[test]
fn a_delta_updates_a_row_and_an_idle_one_clears_it() {
    let mut rt = runtime_with(seeded(2, json!({})), (1280.0, 800.0));
    assert_eq!(label(&rt, "rail-chat-chat-1"), "Chat 1");
    let delta = |busy| Output::WatchDelta {
        watch: WsWatchName::ChatActivity,
        scope: String::new(),
        delta: json!({ "sessionId": "chat-1", "busy": busy, "needsYou": false, "unread": false, "turnEnd": null }),
    };
    rt.update_if(|s, _| {
        s.apply(delta(true));
        true
    });
    rt.frame(0.1);
    assert_eq!(label(&rt, "rail-chat-chat-1"), "Chat 1, Running");
    rt.update_if(|s, _| {
        s.apply(delta(false));
        true
    });
    rt.frame(0.2);
    assert_eq!(label(&rt, "rail-chat-chat-1"), "Chat 1");
    assert!(rt.state.rail.live.activity.sessions.is_empty());
}

#[test]
fn the_project_count_shows_only_requests_past_the_drawn_rows_and_opens_one() {
    // chat-1 is drawn (its row says Needs you); chat-6 is past "Show N more".
    let mut rt = runtime_with(
        seeded(8, json!({ "chat-1": record(false, true, false), "chat-6": record(false, true, false) })),
        (1280.0, 800.0),
    );
    assert_eq!(label(&rt, "project-needs-you-p-a"), "1 needs you");
    assert_eq!(element(&rt, "project-needs-you-p-a").help.as_deref(), Some("1 needs you"));
    tap(&mut rt, "rail-show-more-p-a");
    assert!(!present(&rt, "project-needs-you-p-a"), "every request is on a row now");
    tap(&mut rt, "rail-show-more-p-a");
    tap(&mut rt, "project-needs-you-p-a");
    let opened = rt.state.session.workspace.record().is_some_and(|_| {
        model::workspace::leaves(rt.state.session.workspace.root())
            .iter()
            .any(|l| l.tabs.iter().any(|t| matches!(t, model::workspace::Tab::AgentChat { session_id, .. } if session_id == "chat-6")))
    });
    assert!(opened || rt.state.session.chat.open_when_shown == Some(("p-a".into(), "chat-6".into())), "the hidden request opens");
}

#[test]
fn a_folded_list_keeps_the_whole_count() {
    let mut rt = runtime_with(seeded(3, json!({ "chat-1": record(false, true, false), "chat-2": record(false, true, false) })), (1280.0, 800.0));
    assert!(!present(&rt, "project-needs-you-p-a"));
    tap(&mut rt, "project-chats-toggle-p-a");
    assert_eq!(label(&rt, "project-needs-you-p-a"), "2 need you");
}

#[test]
fn a_working_chat_spins_the_project_and_a_lost_terminal_marks_it_crashed() {
    let mut s = seeded(1, json!({ "chat-0": record(true, false, false) }));
    s.session.terms.sessions.sessions.insert(
        "pty-1".into(),
        model::terminal::Session {
            id: "pty-1".into(),
            project_id: "p-b".into(),
            shell: "bash".into(),
            cwd: "/w/beta".into(),
            pid: 1,
            cols: 80,
            rows: 24,
            claim: "c".into(),
            status: model::terminal::Status::Lost { reason: "gone".into() },
            title: String::new(),
            last_exit_code: None,
        },
    );
    let rt = runtime_with(s, (1280.0, 800.0));
    assert!(labelled(&rt, "Project activity"));
    assert!(labelled(&rt, "Terminal crashed"));
    assert_eq!(label(&rt, "project-item-p-b"), "Project: beta, terminal crashed");
    assert!(label(&rt, "project-item-p-a").starts_with("Project: alpha"));
}

#[test]
fn terminal_output_spins_its_project_for_two_seconds() {
    let mut s = seeded(0, json!({}));
    s.session.terms.sessions.sessions.insert(
        "pty-2".into(),
        model::terminal::Session {
            id: "pty-2".into(),
            project_id: "p-c".into(),
            shell: "bash".into(),
            cwd: "/w/gamma".into(),
            pid: 2,
            cols: 80,
            rows: 24,
            claim: "c".into(),
            status: model::terminal::Status::Live,
            title: String::new(),
            last_exit_code: None,
        },
    );
    s.rail_terminal_output("pty-2", 10.0);
    assert!(s.project_status("p-c").activity);
    assert_eq!(s.rail_live_tick(11.0), (false, Some(12.0)));
    assert_eq!(s.rail_live_tick(12.5), (true, None));
    assert!(!s.project_status("p-c").activity);
}

#[test]
fn a_multi_agent_chat_shows_its_stack_and_count() {
    let mut s = seeded(2, json!({}));
    *s.session.chat.acp.session_index = vec![
        json!({ "id": "chat-0", "title": "Chat 0", "agents": ["a", "a", "b", "c"], "startedBy": "chat-1" }),
        json!({ "id": "chat-1", "title": "Planner" }),
    ]
    .into_iter()
    .map(|v| v.as_object().cloned().unwrap())
    .collect();
    let rt = runtime_with(s, (1280.0, 800.0));
    assert_eq!(label(&rt, "rail-chat-chat-0"), "Chat 0, 3 agents, Started by Planner");
    assert!(labelled(&rt, "Conversation agents, 3 total"));
    let help = element(&rt, "rail-chat-chat-0").help.unwrap_or_default();
    assert!(help.starts_with("Chat 0\nStarted by Planner · "), "{help}");
}

#[test]
fn the_list_follows_the_projects_worktree_pick() {
    let mut s = seeded(0, json!({}));
    let chats = json!([
        { "sessionId": "root", "projectId": "p-a", "title": "Root", "lastActivityAt": 3.0, "cwd": "/w/alpha" },
        { "sessionId": "wt", "projectId": "p-a", "title": "Tree", "lastActivityAt": 2.0, "cwd": "/w/alpha/.termul/worktrees/feat" }
    ]);
    s.session.chats.replace(serde_json::from_value(chats).unwrap());
    let project = s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-a").unwrap();
    project.client.worktrees = Some(vec![model::prefs::Worktree {
        id: "w1".into(),
        name: "feat".into(),
        branch: "feat".into(),
        path: "/w/alpha/.termul/worktrees/feat".into(),
        created_at: String::new(),
        outside_project_root: None,
    }]);
    let project = s.session.projects.store.projects.iter().find(|p| p.id == "p-a").unwrap().clone();
    let ids = |s: &State| s.rail_project_chats(&project).iter().map(|c| c.session_id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&s), ["root", "wt"]);
    s.layout.record.worktree_pick_by_project.insert("p-a".into(), "/w/alpha/.termul/worktrees/feat".into());
    assert_eq!(ids(&s), ["wt"]);
}

#[test]
fn the_phone_recents_row_says_its_status() {
    let mut rt = runtime_with(seeded(2, json!({ "chat-0": record(false, true, false) })), (390.0, 844.0));
    rt.update_if(|s, _| {
        s.overlays.open(crate::DRAWER);
        true
    });
    rt.frame(0.2);
    assert!(present(&rt, "recent-status"));
    assert!(rt.elements().iter().any(|e| e.label.as_deref().is_some_and(|l| l.starts_with("Chat 0, Needs you, created "))));
}

#[test]
fn a_needs_you_press_leaves_snapshots_and_waits_for_a_project_still_loading() {
    let mut s = seeded(1, json!({ "chat-9": record(false, true, false) }));
    s.route = crate::Route::Snapshots;
    // Another project is selected while its workspace loads: the open waits for p-a.
    s.select_project("p-b");
    s.route = crate::Route::Snapshots;
    s.open_needs_you("p-a", Some("chat-9"));
    assert_eq!(s.route, crate::Route::Workspace);
    assert_eq!(s.session.chat.open_when_shown, Some(("p-a".into(), "chat-9".into())));
    assert_eq!(s.active_project().map(|p| p.id.as_str()), Some("p-a"));
}

/// Older clients mirrored the chats of an agent's own command line into the list.
#[test]
fn a_chat_that_another_program_started_is_in_no_list() {
    let with_mirror = || {
        let mut s = seeded(2, json!({}));
        let mirror = json!({ "sessionId": "cli", "projectId": "p-a", "title": "CLI chat", "createdAt": 2000.0, "lastActivityAt": 2000.0, "discovered": true });
        s.session.chats.list_mut().insert(0, serde_json::from_value(mirror).expect("a chat"));
        s
    };
    let rt = runtime_with(with_mirror(), (1280.0, 800.0));
    assert!(present(&rt, "rail-chat-chat-0") && !present(&rt, "rail-chat-cli"));
    let project = rt.state.active_project().expect("a project");
    let ids = |chats: Vec<std::borrow::Cow<'_, model::chats::Chat>>| chats.iter().map(|c| c.session_id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(rt.state.rail_project_chats(project)), ["chat-0", "chat-1"]);

    let mut rt = runtime_with(with_mirror(), (390.0, 844.0));
    rt.update_if(|s, _| {
        s.overlays.open(crate::DRAWER);
        true
    });
    rt.frame(0.2);
    let shown = |words: &str| rt.elements().iter().any(|e| e.label.as_deref().is_some_and(|l| l.starts_with(words)));
    assert!(shown("Chat 0, ") && !shown("CLI chat"));
}
