//! `ChatStartContextRow` and `sendFromChatStart`: an empty chat's composer foot holds the
//! launcher's strip; the first send applies the pick. A pick of where the chat already runs
//! sends in place; another folder or a new worktree starts the chat again there, and the new
//! chat takes the old one's tab.

use client::ws::Command;
use model::prefs::Worktree;
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;
use ui::composer::view::{Foot, Mode, Workspace, WorkspaceAct};

use crate::State;
use crate::chat_start::Morph;
use crate::composer::Host;
use crate::worktrees::WorktreeFetch;

const FEAT: &str = "/w/alpha/.termul/worktrees/feat";

fn host() -> Host {
    Host::Chat("chat-1".into())
}

/// Alpha, a git repo with one worktree, and an empty chat of it running in `cwd` on the start
/// screen.
fn empty_chat(cwd: &str) -> State {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 7, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    let project = s.projects.store.projects.iter_mut().find(|p| p.id == "p-a").expect("alpha");
    project.client.is_git_repo = Some(true);
    project.client.git_branch = Some("main".into());
    project.client.worktrees = Some(vec![Worktree {
        id: "wt-1".into(),
        name: "feat".into(),
        branch: "feat".into(),
        path: FEAT.into(),
        created_at: "t".into(),
        outside_project_root: None,
    }]);
    s.agents_loaded(Some(json!([{ "id": "cfg", "name": "A", "command": "a-acp" }])));
    s.install_chat("chat-1", json!({ "agentId": "agent-1", "turnActive": false, "projectId": "p-a", "cwd": cwd }));
    s.composer.namespaces.insert("chat-1".into(), "config:cfg".into());
    s.composer.launched.insert("chat-1".into(), crate::composer::Launched { project_id: "p-a".into(), cwd: cwd.into() });
    s.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
    s.chat.start_morph.borrow_mut().insert("chat-1".into(), Morph::Start);
    s
}

fn strip(s: &State) -> Workspace {
    match s.foot(&host()) {
        Foot::Launcher { workspace: Some(w), .. } => w,
        other => panic!("no strip: {other:?}"),
    }
}

fn send(s: &mut State) {
    s.draft_mut(&host()).edit = TextEdit::new("go");
    s.composer_send(&host());
}

fn calls(s: &State, kind: WsRequestType) -> Vec<Value> {
    s.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: k, payload, .. } if *k == kind => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

fn chat_tabs(s: &State) -> Vec<String> {
    model::workspace::leaves(s.workspace.root())
        .iter()
        .flat_map(|leaf| leaf.tabs.iter())
        .filter_map(|tab| match tab {
            model::workspace::Tab::AgentChat { session_id, .. } => Some(session_id.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn the_strip_starts_where_the_chat_runs() {
    let s = empty_chat("/w/alpha");
    assert_eq!(strip(&s).mode, Mode::Current, "the project folder: Current checkout");
    let s = empty_chat(FEAT);
    let w = strip(&s);
    assert_eq!((w.mode, w.existing.as_deref()), (Mode::Existing, Some("wt-1")), "a worktree chat: that worktree");
    let mut s = empty_chat("/w/alpha");
    s.chat.start_morph.borrow_mut().insert("chat-1".into(), Morph::Done);
    assert!(matches!(s.foot(&host()), Foot::Chat { .. }), "a working chat keeps the read-only label");
}

#[test]
fn picking_where_the_chat_already_runs_sends_in_place() {
    let mut s = empty_chat("/w/alpha");
    s.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::Existing));
    s.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::Current));
    send(&mut s);
    assert_eq!(calls(&s, WsRequestType::SendPrompt).len(), 1, "the prompt goes to the chat");
    assert!(calls(&s, WsRequestType::SpawnAgent).is_empty(), "nothing starts again");
    assert!(s.worktrees.start_picks.is_empty(), "the pick is done with");
}

#[test]
fn an_existing_worktree_pick_starts_the_chat_there_and_takes_its_tab() {
    let mut s = empty_chat("/w/alpha");
    s.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::Existing));
    assert_eq!(strip(&s).existing.as_deref(), Some("wt-1"));
    send(&mut s);
    assert!(calls(&s, WsRequestType::SendPrompt).is_empty(), "nothing goes to the empty chat");
    let spawned = calls(&s, WsRequestType::SpawnAgent);
    assert_eq!(spawned.len(), 1, "the same agent starts again");
    assert_eq!(spawned[0]["config"]["configId"], "cfg");
    assert_eq!(s.composer.launching.as_ref().map(|l| l.cwd.as_str()), Some(FEAT), "in the picked worktree");
    assert_eq!(s.draft(&host()).map(|d| d.edit.text.as_str()), Some("go"), "the draft stays until the chat opens");

    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-2" }))));
    assert_eq!(calls(&s, WsRequestType::CreateSession)[0]["worktreePath"], FEAT);
    s.launch_created("agent-2".into(), Ok(Some(json!({ "sessionId": "chat-9" }))));
    assert_eq!(chat_tabs(&s), ["chat-9"], "the new chat takes the empty chat's tab");
    let prompts = calls(&s, WsRequestType::SendPrompt);
    assert_eq!(prompts.len(), 1);
    assert_eq!(prompts[0]["sessionId"], "chat-9", "the message goes to the new chat");
    assert_eq!(s.draft(&host()).map(|d| d.edit.text.as_str()).unwrap_or(""), "");
    assert_eq!(calls(&s, WsRequestType::CloseSession).iter().map(|c| c["sessionId"].clone()).collect::<Vec<_>>(), [json!("chat-1")], "the empty chat is closed");
    assert_eq!(calls(&s, WsRequestType::DeleteSession).iter().map(|c| c["sessionId"].clone()).collect::<Vec<_>>(), [json!("chat-1")], "and forgotten");
}

#[test]
fn a_new_worktree_needs_a_base_then_is_made_first() {
    let mut s = empty_chat("/w/alpha");
    s.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::New));
    send(&mut s);
    assert!(calls(&s, WsRequestType::SendPrompt).is_empty() && calls(&s, WsRequestType::SpawnAgent).is_empty(), "no base: nothing sent");
    assert_eq!(s.draft(&host()).map(|d| d.edit.text.as_str()), Some("go"), "the draft stays");
    s.worktree_replied(WorktreeFetch::BaseInfo { project: "p-a".into() }, Ok(json!({ "defaultBase": "main", "currentBranch": "main", "isDetached": false })));
    assert_eq!(strip(&s).base.as_deref(), Some("main"), "the default base fills the pick once it is read");
    send(&mut s);
    let c = s.worktrees.launch.clone().expect("the worktree is made first");
    assert_eq!((c.root.as_str(), c.base.as_str()), ("/w/alpha", "main"));
    assert_eq!(s.composer.launching.as_ref().and_then(|l| l.replaces.as_deref()), Some("chat-1"));
}

/// While the empty chat starts again elsewhere, it takes no other send and its pick holds: the
/// old chat is about to be closed and deleted.
#[test]
fn a_pending_restart_blocks_sends_and_picks_on_the_old_chat() {
    let mut s = empty_chat("/w/alpha");
    s.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::Existing));
    send(&mut s);
    assert!(s.restart_pending("chat-1"));
    s.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::Current));
    assert_eq!(strip(&s).mode, Mode::Existing, "the pick holds while the restart runs");
    s.draft_mut(&host()).edit = TextEdit::new("again");
    s.composer_send(&host());
    assert!(calls(&s, WsRequestType::SendPrompt).is_empty(), "nothing goes to the chat being replaced");
    assert_eq!(calls(&s, WsRequestType::SpawnAgent).len(), 1, "no second restart");
}
