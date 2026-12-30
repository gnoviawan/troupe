//! `ChatStartContextRow` and `sendFromChatStart`: an empty chat's composer foot holds the
//! launcher's strip; the first send applies the pick. A pick of where the chat already runs
//! sends in place; another folder or a new worktree starts the chat again there, and the new
//! chat takes the old one's tab.

use client::ws::Command;
use model::prefs::Worktree;
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;
use ui::composer::agent_menu::SwitchAct;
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
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    let project = s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-a").expect("alpha");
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
    s.session.composer.namespaces.insert("chat-1".into(), "config:cfg".into());
    s.session.composer.launched.insert("chat-1".into(), crate::composer::Launched { project_id: "p-a".into(), cwd: cwd.into() });
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
    s.session.chat.start_morph.borrow_mut().insert("chat-1".into(), Morph::Start);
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
    calls_with_id(s, kind).into_iter().map(|(_, payload)| payload).collect()
}

fn calls_with_id(s: &State, kind: WsRequestType) -> Vec<(u64, Value)> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind: k, payload, .. } if *k == kind => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

fn chat_tabs(s: &State) -> Vec<String> {
    model::workspace::leaves(s.session.workspace.root())
        .iter()
        .flat_map(|leaf| leaf.tabs.iter())
        .filter_map(|tab| match tab {
            model::workspace::Tab::AgentChat { session_id, .. } => Some(session_id.clone()),
            _ => None,
        })
        .collect()
}

fn base_info(s: &mut State) {
    s.worktree_replied(WorktreeFetch::BaseInfo { project: "p-a".into() }, Ok(json!({ "defaultBase": "main", "currentBranch": "main", "isDetached": false })));
}

fn branches(s: &mut State) {
    s.worktree_replied(
        WorktreeFetch::LaunchBranches { project: "p-a".into() },
        Ok(json!([{ "name": "main", "isRemote": false, "isCurrent": true }, { "name": "feat", "isRemote": false, "isCurrent": false }])),
    );
}

/// The agent's saved choice: a New worktree off `base`.
fn saved_new(s: &mut State, base: &str) {
    s.session.chat.saved_picks.insert("cfg".into(), crate::controls::SavedPicks::Read(json!({ "isolationMode": "worktree", "baseBranch": base })));
}

#[test]
fn the_strip_starts_where_the_chat_runs() {
    let s = empty_chat("/w/alpha");
    assert_eq!(strip(&s).mode, Mode::Current, "the project folder: Current checkout");
    let s = empty_chat(FEAT);
    let w = strip(&s);
    assert_eq!((w.mode, w.existing.as_deref()), (Mode::Existing, Some("wt-1")), "a worktree chat: that worktree");
    let s = empty_chat("/w/alpha");
    s.session.chat.start_morph.borrow_mut().insert("chat-1".into(), Morph::Done);
    assert!(matches!(s.foot(&host()), Foot::Chat { .. }), "a working chat keeps the read-only label");
}

#[test]
fn the_strip_names_the_computer_shown() {
    let mut s = empty_chat("/w/alpha");
    crate::settings_troupe_connect_tests::with_remote_fleet_target(&mut s);
    let host = troupe_protocol::ws::AuthHost {
        id: "host-remote-3".into(),
        display_name: "Cloud Box".into(),
        public_spki: "spki".into(),
        generation: 1,
    };
    s.remote_hosts.upsert_host(&host, &[], 1).unwrap();
    assert_eq!(strip(&s).current_computer_label, "This computer");

    s.host_switcher.active_host_id = "host-remote-3".into();
    assert_eq!(strip(&s).current_computer_label, "Cloud Box");
}

#[test]
fn picking_where_the_chat_already_runs_sends_in_place() {
    let mut s = empty_chat("/w/alpha");
    s.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::Existing));
    s.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::Current));
    send(&mut s);
    assert_eq!(calls(&s, WsRequestType::SendPrompt).len(), 1, "the prompt goes to the chat");
    assert!(calls(&s, WsRequestType::SpawnAgent).is_empty(), "nothing starts again");
    assert!(s.session.worktrees.start_picks.is_empty(), "the pick is done with");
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
    assert_eq!(s.session.composer.launching.as_ref().map(|l| l.cwd.as_str()), Some(FEAT), "in the picked worktree");
    assert_eq!(s.draft(&host()).map(|d| d.edit.text.as_str()), Some("go"), "the draft stays until the chat opens");

    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-2" }))));
    assert_eq!(calls(&s, WsRequestType::CreateSession)[0]["worktreePath"], FEAT);
    s.launch_created("agent-2".into(), Vec::new(), Ok(Some(json!({ "sessionId": "chat-9" }))));
    assert_eq!(chat_tabs(&s), ["chat-9"], "the new chat takes the empty chat's tab");
    let prompts = calls(&s, WsRequestType::SendPrompt);
    assert_eq!(prompts.len(), 1);
    assert_eq!(prompts[0]["sessionId"], "chat-9", "the message goes to the new chat");
    assert_eq!(s.draft(&host()).map(|d| d.edit.text.as_str()).unwrap_or(""), "");
    assert_eq!(calls(&s, WsRequestType::CloseSession).iter().map(|c| c["sessionId"].clone()).collect::<Vec<_>>(), [json!("chat-1")], "the empty chat is closed");
    let discard = calls_with_id(&s, WsRequestType::DeleteSession);
    assert_eq!(discard.iter().map(|(_, c)| c.clone()).collect::<Vec<_>>(), [json!({ "sessionId": "chat-1", "onlyIfEmpty": true })], "and forgotten while still empty");
    // The host deleted it: the rest of the delete runs (`deleteHistorySession`).
    s.apply(client::ws::Output::Reply { call: discard[0].0, result: Ok(Some(json!({ "deleted": true }))) });
    let forgets = calls(&s, WsRequestType::DeleteAgentSession).len() + calls(&s, WsRequestType::DeleteSession).len();
    assert!(forgets > 1, "the agent session and the history go next");
}

/// #2529: another client sent to the empty chat before the restart discarded it. The host
/// keeps the chat, and nothing more is deleted here.
#[test]
fn an_empty_chat_another_client_sent_to_is_kept() {
    let mut s = empty_chat("/w/alpha");
    s.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::Existing));
    send(&mut s);
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-2" }))));
    s.launch_created("agent-2".into(), Vec::new(), Ok(Some(json!({ "sessionId": "chat-9" }))));
    let discard = calls_with_id(&s, WsRequestType::DeleteSession);
    assert_eq!(discard.len(), 1);
    s.apply(client::ws::Output::Reply { call: discard[0].0, result: Ok(Some(json!({ "deleted": false, "kept": true }))) });
    assert!(calls(&s, WsRequestType::DeleteAgentSession).is_empty(), "the agent keeps its session");
    assert_eq!(calls(&s, WsRequestType::DeleteSession).len(), 1, "no second delete");
}

/// Cancel drops the picks the restart stored. The next restart, with nothing on the chips,
/// does not apply them.
#[test]
fn a_cancelled_restart_does_not_keep_the_on_screen_picks() {
    let mut s = empty_chat("/w/alpha");
    s.session.chat.acp.sessions.get_mut("chat-1").expect("the empty chat").rest.insert(
        "models".into(),
        json!({
            "currentModelId": "opus",
            "availableModels": [{ "modelId": "opus", "name": "Opus" }, { "modelId": "fast", "name": "Fast" }]
        }),
    );
    s.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::Existing));
    send(&mut s);
    assert!(s.session.composer.restart_shown.contains_key("chat-1"), "the restart stored the chip's model");
    s.cancel_launch("test");
    assert!(s.session.composer.restart_shown.is_empty(), "cancel drops those picks");
    s.session.chat.acp.sessions.get_mut("chat-1").expect("the empty chat").rest.remove("models");
    send(&mut s);
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-2" }))));
    s.launch_created(
        "agent-2".into(),
        Vec::new(),
        Ok(Some(json!({
            "sessionId": "chat-9",
            "models": {
                "currentModelId": "fast",
                "availableModels": [{ "modelId": "opus", "name": "Opus" }, { "modelId": "fast", "name": "Fast" }]
            }
        }))),
    );
    s.flush_chat();
    assert!(calls(&s, WsRequestType::SetModel).is_empty(), "the saved default stays; the old chip pick does not return");
    assert_eq!(calls(&s, WsRequestType::SendPrompt).len(), 1, "the message goes without waiting for picks");
}

/// The chips showed Opus, Plan and high effort. The new session advertises Fast, Default
/// and low effort, which is what the saved agent would start on. The restart applies the chips first.
#[test]
fn a_restart_applies_the_options_the_empty_chat_shows() {
    let mut s = empty_chat("/w/alpha");
    let rest = &mut s.session.chat.acp.sessions.get_mut("chat-1").expect("the empty chat").rest;
    rest.insert(
        "models".into(),
        json!({
            "currentModelId": "opus",
            "availableModels": [{ "modelId": "opus", "name": "Opus" }, { "modelId": "fast", "name": "Fast" }]
        }),
    );
    rest.insert(
        "modes".into(),
        json!({
            "currentModeId": "plan",
            "availableModes": [{ "id": "default", "name": "Default" }, { "id": "plan", "name": "Plan" }]
        }),
    );
    rest.insert(
        "configOptions".into(),
        json!([{
            "id": "effort",
            "name": "Effort",
            "type": "select",
            "currentValue": "high",
            "options": [{ "value": "low", "name": "Low" }, { "value": "high", "name": "High" }]
        }]),
    );
    s.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::Existing));
    send(&mut s);
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-2" }))));
    let advertised = json!({
        "sessionId": "chat-9",
        "models": {
            "currentModelId": "fast",
            "availableModels": [{ "modelId": "opus", "name": "Opus" }, { "modelId": "fast", "name": "Fast" }]
        },
        "modes": {
            "currentModeId": "default",
            "availableModes": [{ "id": "default", "name": "Default" }, { "id": "plan", "name": "Plan" }]
        },
        "configOptions": [{
            "id": "effort",
            "name": "Effort",
            "type": "select",
            "currentValue": "low",
            "options": [{ "value": "low", "name": "Low" }, { "value": "high", "name": "High" }]
        }]
    });
    s.launch_created("agent-2".into(), Vec::new(), Ok(Some(advertised)));
    s.flush_chat();
    assert!(calls(&s, WsRequestType::SendPrompt).is_empty(), "the prompt waits until the options are applied");
    let mode = calls_with_id(&s, WsRequestType::SetMode);
    assert_eq!(mode.last().map(|(_, p)| (p["sessionId"].clone(), p["modeId"].clone())), Some((json!("chat-9"), json!("plan"))));
    let (call, _) = mode.last().cloned().expect("set_mode sent");
    s.apply(client::ws::Output::Reply { call, result: Ok(Some(json!({}))) });
    s.flush_chat();
    let model = calls_with_id(&s, WsRequestType::SetModel);
    assert_eq!(
        model.last().map(|(_, p)| (p["sessionId"].clone(), p["modelId"].clone())),
        Some((json!("chat-9"), json!("opus"))),
        "the new chat takes the model on screen, not the saved default"
    );
    let (call, _) = model.last().cloned().expect("set_model sent");
    s.apply(client::ws::Output::Reply { call, result: Ok(Some(json!({}))) });
    s.flush_chat();
    // A model change can wait for the agent to advertise options again before the other values go.
    s.fire_readvertise_waits(1_000_000.0);
    s.flush_chat();
    let effort = calls_with_id(&s, WsRequestType::SetConfigOption);
    assert_eq!(effort.last().map(|(_, p)| (p["configId"].clone(), p["valueId"].clone())), Some((json!("effort"), json!("high"))));
    let (call, _) = effort.last().cloned().expect("set_config_option sent");
    s.apply(client::ws::Output::Reply { call, result: Ok(Some(json!({}))) });
    s.flush_chat();
    assert_eq!(calls(&s, WsRequestType::SendPrompt).len(), 1, "then the message goes");
    assert!(s.session.composer.restart_shown.is_empty(), "the on-screen picks are used once");
}

#[test]
fn a_new_worktree_needs_a_base_then_is_made_first() {
    let mut s = empty_chat("/w/alpha");
    s.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::New));
    send(&mut s);
    assert!(calls(&s, WsRequestType::SendPrompt).is_empty() && calls(&s, WsRequestType::SpawnAgent).is_empty(), "no base: nothing sent");
    assert_eq!(s.draft(&host()).map(|d| d.edit.text.as_str()), Some("go"), "the draft stays");
    base_info(&mut s);
    assert_eq!(strip(&s).base.as_deref(), Some("main"), "the default base fills the pick once it is read");
    branches(&mut s);
    send(&mut s);
    let c = s.session.worktrees.launch.clone().expect("the worktree is made first");
    assert_eq!((c.root.as_str(), c.base.as_str()), ("/w/alpha", "main"));
    assert_eq!(s.session.composer.launching.as_ref().and_then(|l| l.replaces.as_deref()), Some("chat-1"));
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

/// A restored base the project no longer has: the first send reads the branch list, then
/// makes the worktree off the default base without another press.
#[test]
fn a_restored_base_that_is_gone_waits_for_the_branches_and_takes_the_default() {
    let mut s = empty_chat("/w/alpha");
    saved_new(&mut s, "gone");
    assert_eq!((strip(&s).mode, strip(&s).base.as_deref()), (Mode::New, Some("gone")), "the saved choice shows until the list is read");
    send(&mut s);
    assert!(s.session.worktrees.launch.is_none() && s.session.composer.launching.is_none(), "nothing is made before the branch list");
    assert_eq!(s.draft(&host()).map(|d| d.edit.text.as_str()), Some("go"), "the draft stays");
    base_info(&mut s);
    assert!(s.session.worktrees.launch.is_none());
    branches(&mut s);
    let c = s.session.worktrees.launch.clone().expect("the send goes on once the branches are read");
    assert_eq!(c.base, "main", "the default base, not the gone one");
}

/// The base menu opened on a restored pick before the list loads: once it loads, the stored
/// pick's gone base gives way to the default too.
#[test]
fn a_restored_pick_stored_by_its_base_menu_is_checked_once_the_branches_load() {
    let mut s = empty_chat("/w/alpha");
    saved_new(&mut s, "gone");
    s.launch_workspace_act(&host(), WorkspaceAct::Open(Some(ui::composer::view::StripMenu::Base)));
    assert!(s.session.worktrees.start_picks.contains_key("chat-1"), "the menu stores the pick");
    base_info(&mut s);
    branches(&mut s);
    assert_eq!(strip(&s).base.as_deref(), Some("main"));
    send(&mut s);
    assert_eq!(s.session.worktrees.launch.clone().map(|c| c.base).as_deref(), Some("main"));
}

/// While the chat starts again elsewhere, a drop or a late picker result adds nothing the
/// replacement would then clear unsent, and says so.
#[test]
fn a_pending_restart_takes_no_attachments() {
    let mut s = empty_chat("/w/alpha");
    s.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::Existing));
    send(&mut s);
    assert!(s.composer_locked(&host()));
    s.attach_files(&host(), vec![crate::composer_attach::ReadFile { name: "a.md".into(), mime: None, size: 2, bytes: b"hi".to_vec() }]);
    assert!(s.draft(&host()).is_some_and(|d| d.attachments.is_empty()));
    let toasts: Vec<(String, Option<String>)> = s.toasts.visible().iter().map(|t| (t.title.clone(), t.description.clone())).collect();
    assert!(toasts.iter().any(|(_, d)| d.as_deref() == Some("Add the file again once it opens.")), "the refusal is visible: {toasts:?}");
}

/// The replacement agent takes no images: the chat's image is linked by path, and the send
/// keeps what the chat's Send captured, even a note deleted while the agent starts.
#[test]
fn a_relinked_restart_keeps_the_notes_the_send_carried() {
    let mut s = empty_chat("/w/alpha");
    // The desktop on its own server: a temp file the local agent reads is what links the image.
    s.host_switcher.active_host_id = model::remote_cache::LOCAL_HOST_ID.to_owned();
    s.host_switcher.is_local_supervised = true;
    s.session.chat.acp.agents.insert("agent-1".into(), json!({ "capabilities": { "promptCapabilities": { "image": true } } }));
    s.notes_loaded(
        "chat-1".into(),
        Ok(Some(json!({ "revision": 1, "value": { "version": 1, "notes": [
            { "id": "n1", "chatId": "chat-1", "kind": "freeform", "color": "amber", "comment": "keep me", "createdAt": 1, "updatedAt": 1 }
        ] } }))),
    );
    assert_eq!(s.notes_of("chat-1").len(), 1, "the note record is read");
    s.attach_files(&host(), vec![crate::composer_attach::ReadFile { name: "shot.png".into(), mime: Some("image/png".into()), size: 3, bytes: vec![1, 2, 3] }]);
    s.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::Existing));
    s.draft_mut(&host()).edit = TextEdit::new(format!("see {}", ui::composer::doc::note_token("Keep", "n1")));
    s.composer_send(&host());
    // The note is deleted while the agent starts: the captured send still carries it.
    s.session.chat.notes.by_chat.insert("chat-1".into(), Vec::new());
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-2", "capabilities": { "promptCapabilities": { "image": false } }, "authMethods": [], "hostAuthReady": false }))));
    let launch = s.session.composer.launching.clone().expect("the restart goes on");
    let ui::composer::Send::Blocks { wire, .. } = &launch.send else { panic!("blocks") };
    assert!(wire.iter().any(|b| b["type"] == "resource_link"), "the image is linked by path: {wire:?}");
    assert!(!wire.iter().any(|b| b["type"] == "image"), "no inline image for this agent");
    assert!(wire.iter().any(|b| b["text"].as_str().is_some_and(|t| t.contains("keep me"))), "the note's body rides along: {wire:?}");
    if let Some(ui::composer::Attachment::FileRef { path, .. }) = s.draft(&host()).and_then(|d| d.attachments.first().cloned()) {
        let _ = std::fs::remove_file(path);
    }
}

/// The base info or the branch list cannot be read: a saved base cannot be checked, so the
/// first send makes nothing, says so and keeps the draft.
#[test]
fn a_failed_branch_read_keeps_the_send_and_says_so() {
    let failed = |s: &mut State, fetch: WorktreeFetch| s.worktree_replied(fetch, Err(client::http::HttpError::Network("offline".into())));
    for base_info_fails in [true, false] {
        let mut s = empty_chat("/w/alpha");
        saved_new(&mut s, "gone");
        send(&mut s);
        if base_info_fails {
            failed(&mut s, WorktreeFetch::BaseInfo { project: "p-a".into() });
        } else {
            base_info(&mut s);
            failed(&mut s, WorktreeFetch::LaunchBranches { project: "p-a".into() });
        }
        assert!(s.session.worktrees.launch.is_none() && s.session.composer.launching.is_none(), "nothing is made ({base_info_fails})");
        assert_eq!(s.draft(&host()).map(|d| d.edit.text.as_str()), Some("go"), "the draft stays");
        let titles: Vec<String> = s.toasts.visible().iter().map(|t| t.title.clone()).collect();
        assert!(titles.contains(&"Couldn't read the branches".to_owned()), "{titles:?}");
    }
}

/// A file read that started before Send and lands after the replacement opened goes to the
/// new chat's composer, not the gone chat's hidden draft.
#[test]
fn a_late_file_read_lands_in_the_replacement() {
    let mut s = empty_chat("/w/alpha");
    s.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::Existing));
    send(&mut s);
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-2" }))));
    s.launch_created("agent-2".into(), Vec::new(), Ok(Some(json!({ "sessionId": "chat-9" }))));
    assert!(!s.composer_locked(&host()), "the restart is over");
    s.attach_files(&host(), vec![crate::composer_attach::ReadFile { name: "a.md".into(), mime: None, size: 2, bytes: b"hi".to_vec() }]);
    assert!(s.draft(&host()).is_none_or(|d| d.attachments.is_empty()), "nothing in the gone chat's draft");
    let new = Host::Chat("chat-9".into());
    assert_eq!(s.draft(&new).map(|d| d.attachments.len()), Some(1), "the file is in the new chat's composer");
}

/// A send that waits for the branch list goes on only as it was pressed: a file added
/// meanwhile, or a new pick, drops it, and the user sends again.
#[test]
fn a_waiting_send_is_dropped_when_its_files_or_pick_change() {
    for change in ["file", "pick"] {
        let mut s = empty_chat("/w/alpha");
        saved_new(&mut s, "gone");
        send(&mut s);
        assert!(s.session.worktrees.start_waiting.contains_key("chat-1"), "the send waits ({change})");
        match change {
            "file" => s.attach_files(&host(), vec![crate::composer_attach::ReadFile { name: "a.md".into(), mime: None, size: 2, bytes: b"hi".to_vec() }]),
            _ => s.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::Existing)),
        }
        base_info(&mut s);
        branches(&mut s);
        assert!(s.session.worktrees.launch.is_none() && s.session.composer.launching.is_none(), "nothing starts after the {change} changed");
        assert_eq!(s.draft(&host()).map(|d| d.edit.text.as_str()), Some("go"), "the draft stays to send again ({change})");
    }
}

/// A base picked from the menu is kept, even when the branch list read earlier does not have
/// it yet (a branch made after the list was read).
#[test]
fn a_picked_base_is_kept_over_an_older_branch_list() {
    let mut s = empty_chat("/w/alpha");
    s.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::New));
    base_info(&mut s);
    branches(&mut s);
    s.launch_workspace_act(&host(), WorkspaceAct::Base("fresh".into()));
    assert_eq!(strip(&s).base.as_deref(), Some("fresh"), "the pick is not swapped for the default");
    send(&mut s);
    assert_eq!(s.session.worktrees.launch.clone().map(|c| c.base).as_deref(), Some("fresh"));
}

/// A saved draft read that lands after an attachment-only Send is not part of that send and
/// is not lost with the old chat: it fills the replacement's composer, or comes back to the
/// old one when the restart fails.
#[test]
fn a_saved_draft_landing_during_the_restart_is_kept() {
    for restart_fails in [false, true] {
        let mut s = empty_chat("/w/alpha");
        s.session.composer.attach.shown.borrow_mut().push(host());
        s.composer_drafts_tick();
        assert!(s.session.composer.saved.by_host.get(&host()).is_some_and(|d| d.reading), "the saved draft is being read");
        s.attach_files(&host(), vec![crate::composer_attach::ReadFile { name: "a.md".into(), mime: None, size: 2, bytes: b"hi".to_vec() }]);
        s.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::Existing));
        s.composer_send(&host());
        assert!(s.composer_locked(&host()), "the chat starts again ({restart_fails})");
        s.saved_draft_read(host(), Ok(Some(json!({ "revision": 3, "value": model::persistence::stored(json!("left over")) }))));
        assert_eq!(s.draft(&host()).map(|d| d.edit.text.as_str()), Some(""), "nothing lands in the locked composer");
        let launch = s.session.composer.launching.clone().expect("the restart");
        assert!(!format!("{:?}", launch.send).contains("left over"), "the captured send is unchanged");
        if restart_fails {
            s.launch_spawned(Err(troupe_protocol::ws::WsError { code: "INTERNAL".into(), message: "no agent".into(), details: None }));
            assert!(!s.composer_locked(&host()), "the restart is over");
            s.composer_drafts_tick();
            assert_eq!(s.draft(&host()).map(|d| d.edit.text.as_str()), Some("left over"), "the text comes back to the chat");
        } else {
            s.launch_spawned(Ok(Some(json!({ "agentId": "agent-2", "capabilities": { "promptCapabilities": { "embeddedContext": true } } }))));
            s.launch_created("agent-2".into(), Vec::new(), Ok(Some(json!({ "sessionId": "chat-9" }))));
            let new = Host::Chat("chat-9".into());
            assert_eq!(s.draft(&new).map(|d| d.edit.text.as_str()), Some("left over"), "the text is in the new chat's composer");
        }
    }
}

/// The agent's settings are still being read: a pick that starts the chat again cannot go yet,
/// so the first send waits and says so instead of sending in place without the pick.
#[test]
fn a_restart_waits_for_the_agents_settings() {
    let mut s = empty_chat("/w/alpha");
    s.session.composer.agents.clear();
    s.session.composer.agents_read = false;
    s.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::Existing));
    send(&mut s);
    assert!(calls(&s, WsRequestType::SendPrompt).is_empty() && s.session.composer.launching.is_none(), "nothing is sent in place");
    assert_eq!(s.draft(&host()).map(|d| d.edit.text.as_str()), Some("go"), "the draft stays");
    let titles: Vec<String> = s.toasts.visible().iter().map(|t| t.title.clone()).collect();
    assert!(titles.contains(&"The agent is still loading".to_owned()), "{titles:?}");
}

/// The agent list was read but no longer has the chat's agent: a pick that starts the chat
/// again cannot go, so the send is kept and the reason shows.
#[test]
fn a_restart_whose_agent_is_gone_is_kept_and_says_so() {
    let mut s = empty_chat("/w/alpha");
    s.session.composer.agents.clear();
    s.session.composer.agents_read = true;
    s.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::Existing));
    send(&mut s);
    assert!(calls(&s, WsRequestType::SendPrompt).is_empty() && s.session.composer.launching.is_none(), "nothing is sent in place");
    assert_eq!(s.draft(&host()).map(|d| d.edit.text.as_str()), Some("go"), "the draft stays");
    let titles: Vec<String> = s.toasts.visible().iter().map(|t| t.title.clone()).collect();
    assert!(titles.contains(&"This chat's agent is no longer available".to_owned()), "{titles:?}");
}

/// An older host refuses the unknown `onlyIfEmpty` field; the plain delete it always had runs.
#[test]
fn an_older_host_gets_the_plain_delete() {
    let mut s = empty_chat("/w/alpha");
    s.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::Existing));
    send(&mut s);
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-2" }))));
    s.launch_created("agent-2".into(), Vec::new(), Ok(Some(json!({ "sessionId": "chat-9" }))));
    let discard = calls_with_id(&s, WsRequestType::DeleteSession);
    let refused = troupe_protocol::ws::WsError { code: "unsupported".into(), message: "malformed delete_session payload".into(), details: None };
    s.apply(client::ws::Output::Reply { call: discard[0].0, result: Err(refused) });
    let forgets = calls(&s, WsRequestType::DeleteAgentSession).len() + calls(&s, WsRequestType::DeleteSession).len();
    assert!(forgets > 1, "the rest of the delete runs");
}

fn last_selected_writes(s: &State) -> Vec<Value> {
    calls(s, WsRequestType::StoreWrite)
        .into_iter()
        .filter(|c| c["key"].as_str().is_some_and(|k| k.ends_with("/agents/last-selected")))
        .map(|c| c["value"]["data"].clone())
        .collect()
}

/// `replaceEmptyChat` (`rememberNewChatAgent`): an empty chat that picks another agent remembers
/// it at the pick, and starting again on its own agent does not.
#[test]
fn an_empty_chat_moved_to_another_agent_remembers_it() {
    let mut s = empty_chat("/w/alpha");
    s.agents_loaded(Some(json!([{ "id": "cfg", "name": "A", "command": "a-acp" }, { "id": "cfg-b", "name": "B", "command": "b-acp" }])));
    s.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::Existing));
    let mut tx = rune::Tx::default();
    s.composer_switch(&host(), SwitchAct::Agent("cfg-b".into()), &mut tx);
    assert_eq!(last_selected_writes(&s), [json!({ "agentId": "cfg-b", "mode": "acp" })], "the pick is remembered before any send");
    send(&mut s);
    assert_eq!(calls(&s, WsRequestType::SpawnAgent)[0]["config"]["configId"], "cfg-b", "it starts again on the armed agent");
    assert_eq!(s.session.chat.acp.selected_agent_config_id.as_deref(), Some("cfg-b"), "the agent is selected");
    assert_eq!(s.session.composer.picked.as_deref(), Some("cfg-b"), "the launcher starts new chats on it");
    assert_eq!(last_selected_writes(&s), [json!({ "agentId": "cfg-b", "mode": "acp" })], "the send does not remember it twice");

    let mut same = empty_chat("/w/alpha");
    same.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::Existing));
    send(&mut same);
    assert!(last_selected_writes(&same).is_empty(), "the chat's own agent is not remembered");
}

/// An empty chat switched to another agent and sent where it already runs: the switch runs in
/// place, and the agent is remembered at the pick, as React moves the chat then
/// (`replaceEmptyChat`). A plain send in place remembers nothing.
#[test]
fn an_empty_chat_switched_in_place_remembers_its_new_agent() {
    let mut s = empty_chat("/w/alpha");
    s.agents_loaded(Some(json!([{ "id": "cfg", "name": "A", "command": "a-acp" }, { "id": "cfg-b", "name": "B", "command": "b-acp" }])));
    let mut tx = rune::Tx::default();
    s.composer_switch(&host(), SwitchAct::Agent("cfg-b".into()), &mut tx);
    assert_eq!(last_selected_writes(&s), [json!({ "agentId": "cfg-b", "mode": "acp" })], "the pick is remembered");
    send(&mut s);
    assert_eq!(s.session.chat.acp.selected_agent_config_id.as_deref(), Some("cfg-b"), "the agent is selected");
    assert_eq!(s.session.composer.picked.as_deref(), Some("cfg-b"), "the launcher starts new chats on it");
    assert_eq!(last_selected_writes(&s), [json!({ "agentId": "cfg-b", "mode": "acp" })], "the send does not remember it twice");

    let mut plain = empty_chat("/w/alpha");
    send(&mut plain);
    assert!(last_selected_writes(&plain).is_empty(), "a send with no switch remembers nothing");
}

/// A chat with a transcript that switches agents keeps the new-chat agent alone: React arms the
/// switch and only an empty chat moves to it (`replaceEmptyChat`).
#[test]
fn a_started_chat_switching_agents_remembers_nothing() {
    let mut s = empty_chat("/w/alpha");
    s.agents_loaded(Some(json!([{ "id": "cfg", "name": "A", "command": "a-acp" }, { "id": "cfg-b", "name": "B", "command": "b-acp" }])));
    let message = serde_json::from_value(json!({
        "id": "u", "role": "user", "blocks": [{ "type": "text", "text": "Fix the build" }],
        "streaming": false, "timestamp": 1.0, "seq": 1,
    }))
    .expect("message");
    s.session.chat.acp.messages.insert("chat-1".into(), vec![message]);
    let mut tx = rune::Tx::default();
    s.composer_switch(&host(), SwitchAct::Agent("cfg-b".into()), &mut tx);
    assert!(last_selected_writes(&s).is_empty(), "a started chat does not change the new-chat agent");
}

/// An undone pick must not stay remembered: an empty chat that returns to its own agent after
/// arming another remembers that agent, as React's `replaceEmptyChat` does at the same pick.
#[test]
fn an_empty_chat_that_cancels_its_switch_remembers_its_own_agent() {
    let mut s = empty_chat("/w/alpha");
    s.agents_loaded(Some(json!([{ "id": "cfg", "name": "A", "command": "a-acp" }, { "id": "cfg-b", "name": "B", "command": "b-acp" }])));
    s.session.composer.picked = Some("cfg".into());
    let mut tx = rune::Tx::default();
    s.composer_switch(&host(), SwitchAct::Agent("cfg-b".into()), &mut tx);
    assert_eq!(last_selected_writes(&s), [json!({ "agentId": "cfg-b", "mode": "acp" })], "the pick is remembered");

    s.composer_switch(&host(), SwitchAct::Cancel, &mut tx);
    assert_eq!(
        last_selected_writes(&s),
        [json!({ "agentId": "cfg-b", "mode": "acp" }), json!({ "agentId": "cfg", "mode": "acp" })],
        "the cancelled pick returns the new-chat agent to the chat's own"
    );
}

/// Picking the chat's own agent again after arming another is the same undone pick.
#[test]
fn picking_its_own_agent_again_remembers_that_agent() {
    let mut s = empty_chat("/w/alpha");
    s.agents_loaded(Some(json!([{ "id": "cfg", "name": "A", "command": "a-acp" }, { "id": "cfg-b", "name": "B", "command": "b-acp" }])));
    s.session.composer.picked = Some("cfg".into());
    let mut tx = rune::Tx::default();
    s.composer_switch(&host(), SwitchAct::Agent("cfg-b".into()), &mut tx);
    s.composer_switch(&host(), SwitchAct::Agent("cfg".into()), &mut tx);
    assert_eq!(
        last_selected_writes(&s),
        [json!({ "agentId": "cfg-b", "mode": "acp" }), json!({ "agentId": "cfg", "mode": "acp" })],
        "picking the chat's own agent again is remembered"
    );
}

/// The arm lands before the composer's agent list loads: the pick is written all the same, since
/// React always remembers it.
#[test]
fn arming_another_agent_remembers_it_before_the_agent_list_loads() {
    let mut s = empty_chat("/w/alpha");
    // The model has the reply to a reload; the composer's list is still its older one.
    let cfg = |id: &str, name: &str| serde_json::json!({ "id": id, "name": name, "command": format!("{id}-acp") });
    s.acp_step(model::acp::Event::AgentConfigsChanged(vec![
        cfg("cfg", "A").as_object().cloned().expect("object"),
        cfg("cfg-b", "B").as_object().cloned().expect("object"),
    ]));
    assert!(s.session.composer.agents.iter().all(|agent| agent.id != "cfg-b"), "the composer's list has not caught up");
    let mut tx = rune::Tx::default();
    s.composer_switch(&host(), SwitchAct::Agent("cfg-b".into()), &mut tx);
    assert_eq!(last_selected_writes(&s), [json!({ "agentId": "cfg-b", "mode": "acp" })], "the pick is remembered anyway");
}

#[test]
fn an_empty_chat_starting_again_elsewhere_says_so_in_its_field() {
    let mut s = empty_chat("/w/alpha");
    s.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::Existing));
    send(&mut s);
    assert!(s.restart_pending("chat-1"));
    s.draft_mut(&host()).edit = TextEdit::new("");
    let view = |s: &State, _: &mut rune::Cx<State>| crate::chat_docks::bottom(s, s.tokens(), "chat-1", ui::composer::view::Place::Chat);
    let mut rt = rune::Runtime::new(s, view, (800.0, 400.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let shown: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(shown.iter().any(|t| t == crate::launch::STARTING), "{shown:?}");
}

/// The picks of an armed switch are what the empty chat shows; the restart keeps them.
#[test]
fn a_restart_keeps_the_model_that_was_picked_for_an_armed_switch() {
    let mut s = empty_chat("/w/alpha");
    s.agents_loaded(Some(json!([{ "id": "cfg", "name": "A", "command": "a-acp" }, { "id": "cfg-b", "name": "B", "command": "b-acp" }])));
    s.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::Existing));
    s.composer_switch(&host(), SwitchAct::Agent("cfg-b".into()), &mut rune::Tx::default());
    let listed = json!({ "currentModelId": "opus", "availableModels": [{ "modelId": "opus", "name": "Opus" }, { "modelId": "fast", "name": "Fast" }] });
    s.session.chat.acp.agent_options_cache.insert("cfg-b".into(), json!({ "models": listed }));
    let rest = &mut s.session.chat.acp.sessions.get_mut("chat-1").expect("the empty chat").rest;
    let mut switching = rest["switching"].clone();
    switching["pendingOptions"] = json!({ "modelId": "fast" });
    rest.insert("switching".into(), switching);
    send(&mut s);
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-2" }))));
    let advertised = json!({ "sessionId": "chat-9", "models": {
        "currentModelId": "opus",
        "availableModels": [{ "modelId": "opus", "name": "Opus" }, { "modelId": "fast", "name": "Fast" }]
    } });
    s.launch_created("agent-2".into(), Vec::new(), Ok(Some(advertised)));
    s.flush_chat();
    let model = calls_with_id(&s, WsRequestType::SetModel);
    assert_eq!(model.last().map(|(_, p)| (p["sessionId"].clone(), p["modelId"].clone())), Some((json!("chat-9"), json!("fast"))));
}

/// The picked repository belongs to another project, which came on screen for the launch.
#[test]
fn a_failed_launch_in_another_project_brings_the_empty_chat_back() {
    for (elsewhere, moved_on) in [(true, false), (true, true), (false, false)] {
        let mut s = empty_chat("/w/alpha");
        s.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::Existing));
        send(&mut s);
        assert!(s.session.composer.launching.is_some());
        if elsewhere {
            s.session.composer.launching.as_mut().expect("a launch").project_id = "p-b".into();
            s.select_project("p-b");
        }
        if moved_on {
            s.select_project("p-c");
        }
        s.launch_spawned(Err(troupe_protocol::ws::WsError { code: "SPAWN_FAILED".into(), message: "no".into(), details: None }));
        let active = s.active_project().map(|p| p.id.clone());
        assert_eq!(active.as_deref(), Some(if moved_on { "p-c" } else { "p-a" }), "elsewhere {elsewhere}, moved on {moved_on}");
        assert_eq!(s.draft(&host()).expect("the draft").edit.text, "go", "it still holds the message");
    }
}

#[test]
fn a_failed_launch_leaves_what_was_opened_meanwhile_on_screen() {
    let opened: [fn(&mut State); 3] = [
        |s| s.open_snapshots(),
        |s| s.new_chat.quick = Some(crate::new_chat::QuickView::Launcher),
        |s| s.crew.mode = model::crew::WorkspaceMode::Crew,
    ];
    for open in opened {
        let mut s = empty_chat("/w/alpha");
        s.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::Existing));
        send(&mut s);
        s.session.composer.launching.as_mut().expect("a launch").project_id = "p-b".into();
        s.select_project("p-b");
        open(&mut s);
        let before = (s.route.clone(), s.new_chat.quick.clone());
        s.launch_spawned(Err(troupe_protocol::ws::WsError { code: "SPAWN_FAILED".into(), message: "no".into(), details: None }));
        assert_eq!(s.active_project().map(|p| p.id.as_str()), Some("p-b"));
        assert!((s.route.clone(), s.new_chat.quick.clone()) == before);
    }
}

/// An empty chat has nothing to hand over: no switch is written down, and the new chat opens
/// without a separator (`docs/in-chat-agent-switch.md`).
#[test]
fn an_empty_chat_starts_on_the_picked_agent_without_a_switch() {
    for (cwd, folder) in [("/w/alpha", "/w/alpha"), (FEAT, FEAT)] {
        let mut s = empty_chat(cwd);
        s.agents_loaded(Some(json!([{ "id": "cfg", "name": "A", "command": "a-acp" }, { "id": "cfg-b", "name": "B", "command": "b-acp" }])));
        s.composer_switch(&host(), SwitchAct::Agent("cfg-b".into()), &mut rune::Tx::default());
        send(&mut s);
        assert_eq!(calls(&s, WsRequestType::SpawnAgent)[0]["config"]["configId"], "cfg-b");
        s.launch_spawned(Ok(Some(json!({ "agentId": "agent-2" }))));
        assert_eq!(calls(&s, WsRequestType::CreateSession)[0]["cwd"], folder);
        s.launch_created("agent-2".into(), Vec::new(), Ok(Some(json!({ "sessionId": "chat-9" }))));
        s.flush_chat();
        assert!(calls(&s, WsRequestType::RecordAgentSwitch).is_empty(), "nothing to hand over");
        assert_eq!(chat_tabs(&s), ["chat-9"], "it takes the empty chat's tab");
        assert!(s.session.chat.acp.agent_switches.get("chat-9").is_none_or(Vec::is_empty), "no separator");
        let sent = calls(&s, WsRequestType::SendPrompt);
        assert_eq!((sent.len(), sent[0]["content"][0]["text"].as_str()), (1, Some("go")), "only what was written");
    }
}

/// An agent that never ran here has no lists yet: what was picked for it goes along all the same.
#[test]
fn an_empty_chat_starts_with_the_picks_for_an_agent_without_lists() {
    let sent_with = |picked: Value, cached: Option<Value>, still_there: bool| {
        let mut s = empty_chat("/w/alpha");
        s.agents_loaded(Some(json!([{ "id": "cfg", "name": "A", "command": "a-acp" }, { "id": "cfg-b", "name": "B", "command": "b-acp" }])));
        s.composer_switch(&host(), SwitchAct::Agent("cfg-b".into()), &mut rune::Tx::default());
        let rest = &mut s.session.chat.acp.sessions.get_mut("chat-1").expect("the empty chat").rest;
        let mut switching = rest["switching"].clone();
        switching["pendingOptions"] = picked;
        rest.insert("switching".into(), switching);
        assert!(!s.session.chat.acp.agent_options_cache.contains_key("cfg-b"));
        if let Some(cached) = cached {
            s.session.chat.acp.agent_options_cache.insert("cfg-b".into(), cached);
        }
        if !still_there {
            s.session.composer.agents.retain(|agent| agent.id == "cfg");
            s.launch_workspace_act(&host(), WorkspaceAct::Mode(Mode::Existing));
        }
        send(&mut s);
        s
    };
    let all = json!({ "modelId": "fast", "modeId": "plan", "configValues": { "effort": "high" } });
    assert_eq!(sent_with(all.clone(), None, true).session.composer.restart_shown["chat-1"], all);
    let empty = json!({ "models": { "availableModels": [] }, "modes": { "availableModes": [] }, "configOptions": [] });
    assert_eq!(sent_with(all.clone(), Some(empty), true).session.composer.restart_shown["chat-1"], all, "empty lists tell nothing");
    let gone = sent_with(all, None, false);
    assert_eq!(gone.session.composer.launching.as_ref().map(|l| l.config_id.as_str()), Some("cfg"), "the picked agent was removed");
    assert!(!gone.session.composer.restart_shown.contains_key("chat-1"), "its picks are not the other agent's");

    let mut s = sent_with(json!({ "modelId": "fast" }), None, true);
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-2" }))));
    let advertised = json!({ "sessionId": "chat-9", "models": {
        "currentModelId": "opus",
        "availableModels": [{ "modelId": "opus", "name": "Opus" }, { "modelId": "fast", "name": "Fast" }]
    } });
    s.launch_created("agent-2".into(), Vec::new(), Ok(Some(advertised)));
    s.flush_chat();
    let model = calls_with_id(&s, WsRequestType::SetModel);
    assert_eq!(model.last().map(|(_, p)| p["modelId"].clone()), Some(json!("fast")));
}

#[test]
fn an_empty_chat_keeps_its_worktree_when_the_list_is_not_there() {
    let mut s = empty_chat(FEAT);
    s.agents_loaded(Some(json!([{ "id": "cfg", "name": "A", "command": "a-acp" }, { "id": "cfg-b", "name": "B", "command": "b-acp" }])));
    s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-a").expect("alpha").client.worktrees = None;
    let rest = &mut s.session.chat.acp.sessions.get_mut("chat-1").expect("the empty chat").rest;
    rest.insert("worktreePath".into(), json!(FEAT));
    rest.insert("worktreeBranch".into(), json!("feat"));
    s.composer_switch(&host(), SwitchAct::Agent("cfg-b".into()), &mut rune::Tx::default());
    send(&mut s);
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-2" }))));
    let created = &calls(&s, WsRequestType::CreateSession)[0];
    assert_eq!((&created["cwd"], &created["worktreePath"], &created["worktreeBranch"]), (&json!(FEAT), &json!(FEAT), &json!("feat")));
}
