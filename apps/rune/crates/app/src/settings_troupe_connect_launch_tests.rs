//! Deferred workspace launches: their deadline and the parked-workspace re-entry.

use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::launch_claim_tests::{calls, ready};
use crate::settings_troupe_connect::WaitingWorkspaceLaunch;
use crate::tests::read_reply;

fn waiting_launch_into(s: &mut crate::State, project: &str, path: &str, deadline: f64) {
    s.session.composer.launch_seq += 1;
    let seq = s.session.composer.launch_seq;
    s.session.composer.launching = Some(crate::launch::Launch {
        project_id: project.into(),
        config_id: "cfg-a".into(),
        cwd: path.into(),
        send: ui::composer::Send::Text { text: "fix the build".into() },
        pane: None,
        spawn: json!({ "config": {}, "projectId": project }),
        worktree_progress: None,
        worktree: None,
        handoff: None,
        replaces: None,
        saved: None,
    });
    s.troupe_connect.waiting_workspace_launch = Some(WaitingWorkspaceLaunch {
        seq,
        project_id: project.into(),
        project_path: path.into(),
        make_worktree: false,
        worktree_base: None,
        deadline,
    });
}

#[test]
fn a_project_that_never_becomes_ready_ends_the_launch_at_its_deadline() {
    let mut s = ready();
    waiting_launch_into(&mut s, "p-never", "/w/never", 100.0);
    s.now = 50.0;
    s.troupe_connect_check_waiting_launch();
    assert!(s.session.composer.launching.is_some(), "still within its wait");
    s.now = 100.0;
    s.troupe_connect_check_waiting_launch();
    assert!(s.session.composer.launching.is_none(), "the launch no longer blocks later sends");
    assert!(s.troupe_connect.waiting_workspace_launch.is_none());
    assert_ne!(s.session.sync.select_when_listed.as_deref(), Some("p-never"));
    assert!(calls(&s, WsRequestType::SpawnAgent).is_empty());
}

#[test]
fn a_launch_into_a_parked_project_starts_one_agent() {
    let mut s = ready();
    // Visit beta so its tree is parked, then come back to alpha.
    s.select_project("p-b");
    for _ in 0..2 {
        if let Some((call, _)) = calls(&s, WsRequestType::StoreRead).last().cloned() {
            s.apply(read_reply(call, Value::Null));
        }
    }
    assert_eq!(s.session.workspace.project(), Some("p-b"));
    s.select_project("p-a");
    assert_eq!(s.session.workspace.project(), Some("p-a"));

    waiting_launch_into(&mut s, "p-b", "/w/beta", 1.0e9);
    s.troupe_connect_check_waiting_launch();
    assert_eq!(calls(&s, WsRequestType::SpawnAgent).len(), 1, "exactly one agent starts");
}

#[test]
fn switching_computers_drops_the_last_computers_settings_drafts() {
    let mut s = ready();
    s.troupe_connect.name_edit = rune::TextEdit::new("Studio Mac");
    s.troupe_connect.workspace_edit = rune::TextEdit::new("/Users/dev/Troupe");
    s.reset_for_host_switch();
    assert!(s.troupe_connect.name_edit.text.is_empty());
    assert!(s.troupe_connect.workspace_edit.text.is_empty());
}
