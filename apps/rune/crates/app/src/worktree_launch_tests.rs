use client::http::HttpError;
use client::ws::Command;
use model::prefs::Worktree;
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;
use ui::composer::view::{Foot, Mode, StripMenu, WorkspaceAct};

use crate::State;
use crate::composer::Host;
use crate::worktree_launch::Checkout;
use crate::worktrees::WorktreeFetch;

fn launcher() -> Host {
    Host::Launcher("p-a".into())
}

fn worktree(id: &str, branch: &str) -> Worktree {
    Worktree {
        id: id.into(),
        name: branch.into(),
        branch: branch.into(),
        path: format!("/w/alpha/.termul/worktrees/{branch}"),
        created_at: "t".into(),
        outside_project_root: None,
    }
}

/// Alpha on screen, a git repo, with its launcher's agent read.
fn ready(worktrees: Option<Vec<Worktree>>) -> State {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    let project = s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-a").expect("alpha");
    project.client.is_git_repo = Some(true);
    project.client.git_branch = Some("main".into());
    project.client.worktrees = worktrees;
    s.agents_loaded(Some(json!([{ "id": "cfg", "name": "A" }])));
    s.last_agent_loaded(Some(json!({ "agentId": "cfg", "mode": "acp" })));
    s
}

fn spawns(s: &State) -> Vec<Value> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: WsRequestType::SpawnAgent, payload, .. } => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

/// The `session/new` payloads sent.
fn creates(s: &State) -> Vec<Value> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: WsRequestType::CreateSession, payload, .. } => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

/// The `/worktree/remove` bodies sent.
fn removes(s: &State) -> Vec<Value> {
    s.session.worktrees.sent.iter().filter(|r| r.path == "/worktree/remove").filter_map(|r| r.body.clone()).collect()
}

/// A launch's worktree made and its `.worktree-include` copy settled: the agent spawns next.
fn made(s: &mut State) -> (crate::worktree_launch::LaunchCreate, String) {
    base_known(s);
    send(s, "go");
    let c = s.session.worktrees.launch.clone().expect("the worktree is being made");
    let path = format!("/w/alpha/.termul/worktrees/{}", c.id);
    s.worktree_replied(
        WorktreeFetch::Create { progress: c.progress.clone() },
        Ok(json!({ "name": c.id, "branch": format!("chat/{}", c.id), "path": path, "headCommit": "a" })),
    );
    (c, path)
}

fn send(s: &mut State, text: &str) {
    s.draft_mut(&launcher()).edit = TextEdit::new(text);
    s.launch_from(&launcher());
}

fn base_known(s: &mut State) {
    s.launch_workspace_act(&launcher(), WorkspaceAct::Mode(Mode::New));
    s.worktree_replied(
        WorktreeFetch::BaseInfo { project: "p-a".into() },
        Ok(json!({ "defaultBase": "main", "currentBranch": "dev", "isDetached": false })),
    );
}

#[test]
fn the_strip_follows_the_switcher_pick_until_chosen() {
    let mut s = ready(Some(vec![worktree("wt-1", "feat")]));
    let foot = |s: &State| match s.foot(&launcher()) {
        Foot::Launcher { workspace: Some(w), .. } => w,
        other => panic!("no strip: {other:?}"),
    };
    assert_eq!(foot(&s).mode, Mode::Current);
    s.layout.record.worktree_pick_by_project.insert("p-a".into(), "/w/alpha/.termul/worktrees/feat".into());
    assert_eq!((foot(&s).mode, foot(&s).existing.as_deref()), (Mode::Existing, Some("wt-1")));
    assert_eq!(s.launch_checkout("p-a"), Ok(Checkout::Existing { path: "/w/alpha/.termul/worktrees/feat".into(), branch: "feat".into() }));
    s.launch_workspace_act(&launcher(), WorkspaceAct::Open(Some(StripMenu::Workspace)));
    assert_eq!(foot(&s).open, Some(StripMenu::Workspace));
    s.launch_workspace_act(&launcher(), WorkspaceAct::Mode(Mode::Current));
    assert_eq!((foot(&s).mode, foot(&s).open), (Mode::Current, None));
    assert_eq!(s.launch_checkout("p-a"), Ok(Checkout::Current), "a user choice stops following the pick");
}

#[test]
fn new_worktree_takes_the_resolved_base_and_lists_the_options() {
    let mut s = ready(None);
    s.launch_workspace_act(&launcher(), WorkspaceAct::Mode(Mode::New));
    assert_eq!(s.launch_checkout("p-a"), Err("Pick a base branch for the worktree".into()));
    base_known(&mut s);
    s.worktree_replied(
        WorktreeFetch::LaunchBranches { project: "p-a".into() },
        Ok(json!([{ "name": "dev", "isRemote": false, "isCurrent": true }, { "name": "main", "isRemote": false, "isCurrent": false }, { "name": "origin/x", "isRemote": true, "isCurrent": false }])),
    );
    let Foot::Launcher { workspace: Some(w), .. } = s.foot(&launcher()) else { panic!("strip") };
    assert_eq!(w.base.as_deref(), Some("main"));
    assert_eq!(w.bases.iter().map(|(v, _)| v.as_str()).collect::<Vec<_>>(), ["dev", "main"]);
    s.launch_workspace_act(&launcher(), WorkspaceAct::Base("dev".into()));
    assert_eq!(s.launch_checkout("p-a"), Ok(Checkout::New("dev".into())));
}

#[test]
fn a_new_worktree_launch_makes_the_worktree_then_starts_the_agent_in_it() {
    let mut s = ready(None);
    base_known(&mut s);
    send(&mut s, "go");
    assert!(s.session.composer.launching.is_some());
    assert!(spawns(&s).is_empty(), "the agent waits for its worktree");
    let c = s.session.worktrees.launch.clone().expect("the worktree is being made");
    assert_eq!(c.base, "main");
    let tag = WorktreeFetch::Create { progress: c.progress.clone() };
    s.worktree_frame(&tag, &json!({ "type": "progress", "line": "Updating files:  20% (1/5)" }));
    let t = s.tokens();
    assert!(s.launcher_worktree_card(t, "p-a").is_some(), "the launcher shows git's progress");
    assert_eq!(s.session.worktrees.ops[&c.progress].branch.as_deref(), Some(format!("chat/{}", c.id).as_str()));

    let path = format!("/w/alpha/.termul/worktrees/{}", c.id);
    s.worktree_replied(tag, Ok(json!({ "name": c.id, "branch": format!("chat/{}", c.id), "path": path, "headCommit": "a" })));
    // With no host link the `.worktree-include` copy settles at once; then the agent starts.
    assert!(s.session.worktrees.ops[&c.progress].lines.iter().any(|l| l.starts_with("Copying .worktree-include")));
    assert_eq!(spawns(&s).len(), 1, "then the agent starts");
    assert_eq!(s.session.composer.launching.as_ref().map(|l| l.cwd.as_str()), Some(path.as_str()));
    assert!(s.session.worktrees.launch.is_none());

    // `session/new` links the chat to its worktree, as `newSession` does.
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-1" }))));
    assert_eq!(
        creates(&s),
        [json!({ "agentId": "agent-1", "cwd": path, "projectId": "p-a", "worktreePath": path, "worktreeBranch": format!("chat/{}", c.id), "mcpServers": [] })]
    );

    // The chat keeps the done card after its first message.
    s.launch_created("agent-1".into(), Vec::new(), Ok(Some(json!({ "sessionId": "chat-9" }))));
    assert_eq!(s.session.worktrees.session_cards.get("chat-9"), Some(&c.progress));
    assert!(s.session_worktree_card(t, "chat-9").is_some());
}

#[test]
fn a_collision_retries_once_under_dash_two_then_fails() {
    let mut s = ready(None);
    base_known(&mut s);
    send(&mut s, "go");
    let c = s.session.worktrees.launch.clone().expect("making");
    let collide = || Err(HttpError::Refused { status: 200, code: "BRANCH_EXISTS".into(), message: "exists".into() });
    s.worktree_replied(WorktreeFetch::Create { progress: c.progress.clone() }, collide());
    assert!(s.session.worktrees.launch.as_ref().is_some_and(|l| l.retry));
    assert_eq!(s.session.worktrees.ops[&c.progress].branch.as_deref(), Some(format!("chat/{}-2", c.id).as_str()));
    s.worktree_replied(WorktreeFetch::Create { progress: c.progress.clone() }, collide());
    assert!(s.session.worktrees.launch.is_none());
    assert!(s.session.composer.launching.is_none(), "the launch ends; its draft stays");
    assert!(spawns(&s).is_empty());
    // The card stays in the launcher with the failure, until the next launch.
    let op = &s.session.worktrees.ops[&c.progress];
    assert_eq!((op.status, op.error.as_deref()), (model::worktrees::Status::Error, Some("Worktree creation failed: exists")));
    let t = s.tokens();
    assert!(s.launcher_worktree_card(t, "p-a").is_some());
    send(&mut s, "again");
    assert!(!s.session.worktrees.ops.contains_key(&c.progress), "the next launch drops the failed card");
}

#[test]
fn a_retried_worktree_links_its_dash_two_branch() {
    let mut s = ready(None);
    base_known(&mut s);
    send(&mut s, "go");
    let c = s.session.worktrees.launch.clone().expect("making");
    s.worktree_replied(
        WorktreeFetch::Create { progress: c.progress.clone() },
        Err(HttpError::Refused { status: 200, code: "WORKTREE_EXISTS".into(), message: "exists".into() }),
    );
    let path = format!("/w/alpha/.termul/worktrees/{}-2", c.id);
    s.worktree_replied(WorktreeFetch::Create { progress: c.progress.clone() }, Ok(json!({ "name": "n", "branch": "b", "path": path, "headCommit": "a" })));
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-1" }))));
    let create = &creates(&s)[0];
    assert_eq!(create["worktreePath"], json!(path));
    assert_eq!(create["worktreeBranch"], json!(format!("chat/{}-2", c.id)));
}

#[test]
fn with_no_host_link_a_launch_create_fails_instead_of_waiting() {
    let mut s = ready(None);
    s.session.worktrees.offline = true;
    base_known(&mut s);
    send(&mut s, "go");
    assert!(s.session.worktrees.launch.is_none());
    assert!(s.session.composer.launching.is_none(), "the launch ends; its draft stays");
    let failed = s.session.worktrees.failed_launch.get("p-a").cloned().expect("a failed card");
    assert_eq!(
        s.session.worktrees.ops[&failed].error.as_deref(),
        Some(format!("Worktree creation failed: {}", crate::worktrees::NOT_CONNECTED).as_str())
    );
}

#[test]
fn a_launch_called_off_after_its_worktree_was_made_removes_it() {
    // Called off while `.worktree-include` files copy.
    let mut s = ready(None);
    base_known(&mut s);
    send(&mut s, "go");
    let c = s.session.worktrees.launch.clone().expect("making");
    let path = format!("/w/alpha/.termul/worktrees/{}", c.id);
    // A host link keeps the copy in flight.
    s.session.worktrees.launch.as_mut().expect("making").path = Some(path.clone());
    s.cancel_launch("test");
    assert_eq!(removes(&s), [json!({ "projectPath": "/w/alpha", "worktreePath": path, "force": true })]);
    assert!(s.session.worktrees.abandoned.is_empty());
    s.worktree_replied(WorktreeFetch::Include { progress: c.progress.clone() }, Ok(Value::Null));
    assert!(spawns(&s).is_empty(), "the late copy reply starts nothing");

    // Called off while its agent spawns.
    let mut s = ready(None);
    let (_, path) = made(&mut s);
    assert_eq!(spawns(&s).len(), 1);
    s.cancel_launch("test");
    assert_eq!(removes(&s), [json!({ "projectPath": "/w/alpha", "worktreePath": path, "force": true })]);
    let before = s.session.worktrees.list_reads.get("p-a").copied();
    s.worktree_replied(WorktreeFetch::Remove { project: "p-a".into(), path: path.clone() }, Ok(Value::Null));
    assert_ne!(s.session.worktrees.list_reads.get("p-a").copied(), before, "the project is listed again");

    // A failed remove says so.
    s.worktree_replied(WorktreeFetch::Remove { project: "p-a".into(), path: path.clone() }, Err(HttpError::Network("down".into())));
    let removed = format!("Couldn't remove the unused worktree {path}. Remove it from the worktree list.");
    assert!(s.toasts.visible().iter().any(|t| t.title == removed));
}

/// A file copied into a folder that should be a link would make a real folder of it, and the link would never come.
#[test]
fn the_include_copy_names_the_projects_linked_folders() {
    for dirs in [None, Some(vec!["node_modules".to_owned(), ".venv".to_owned()])] {
        let mut s = ready(None);
        let project = s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-a").expect("alpha");
        project.client.symlink_dirs = dirs.clone();
        let (_, path) = made(&mut s);
        let copies: Vec<_> = s.session.worktrees.sent.iter().filter(|r| r.path == "/worktree/copy-include-files").filter_map(|r| r.body.clone()).collect();
        assert_eq!(copies, [json!({ "projectPath": "/w/alpha", "worktreePath": path, "symlinkDirs": dirs.unwrap_or_default() })]);
    }
}

#[test]
fn an_existing_worktree_launch_is_never_removed_when_called_off() {
    let mut s = ready(Some(vec![worktree("wt-1", "feat")]));
    s.launch_workspace_act(&launcher(), WorkspaceAct::Mode(Mode::Existing));
    send(&mut s, "go");
    s.cancel_launch("test");
    assert!(removes(&s).is_empty());
}

#[test]
fn closing_the_chat_drops_its_worktree_card() {
    let mut s = ready(None);
    let (c, _) = made(&mut s);
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-1" }))));
    s.launch_created("agent-1".into(), Vec::new(), Ok(Some(json!({ "sessionId": "chat-9" }))));
    s.run_agent_command(model::acp::Effect::RemapChatTab { from: "chat-9".into(), to: "chat-10".into() });
    assert_eq!(s.session.worktrees.session_cards.get("chat-10"), Some(&c.progress), "the card follows its tab");
    s.run_agent_command(model::acp::Effect::DeleteSessionTempFiles { session_id: "chat-10".into(), deleted: false, queued: Vec::new() });
    assert!(s.session.worktrees.session_cards.is_empty());
    assert!(!s.session.worktrees.ops.contains_key(&c.progress));
}

#[test]
fn an_existing_worktree_launch_runs_in_its_folder() {
    let mut s = ready(Some(vec![worktree("wt-1", "feat")]));
    s.launch_workspace_act(&launcher(), WorkspaceAct::Mode(Mode::Existing));
    send(&mut s, "go");
    assert_eq!(s.session.composer.launching.as_ref().map(|l| l.cwd.as_str()), Some("/w/alpha/.termul/worktrees/feat"));
    assert_eq!(spawns(&s).len(), 1);
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-1" }))));
    assert_eq!(
        creates(&s),
        [json!({
            "agentId": "agent-1",
            "cwd": "/w/alpha/.termul/worktrees/feat",
            "projectId": "p-a",
            "worktreePath": "/w/alpha/.termul/worktrees/feat",
            "worktreeBranch": "feat",
            "mcpServers": [],
        })]
    );
}

#[test]
fn a_current_checkout_launch_links_no_worktree() {
    let mut s = ready(None);
    send(&mut s, "go");
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-1" }))));
    assert_eq!(creates(&s), [json!({ "agentId": "agent-1", "cwd": "/w/alpha", "projectId": "p-a", "mcpServers": [] })]);
}

#[test]
fn a_called_off_launch_removes_its_worktree_when_it_lands() {
    let mut s = ready(None);
    base_known(&mut s);
    send(&mut s, "go");
    let c = s.session.worktrees.launch.clone().expect("making");
    s.cancel_launch("test");
    assert!(s.session.worktrees.launch.is_none());
    assert!(removes(&s).is_empty(), "nothing to remove yet");
    s.worktree_replied(WorktreeFetch::Create { progress: c.progress.clone() }, Ok(json!({ "name": c.id, "branch": "b", "path": "/w/alpha/x", "headCommit": "a" })));
    assert_eq!(removes(&s), [json!({ "projectPath": "/w/alpha", "worktreePath": "/w/alpha/x", "force": true })], "the late worktree goes");
    assert!(s.session.worktrees.abandoned.is_empty());
    assert!(spawns(&s).is_empty());
}

#[test]
fn a_called_off_launch_whose_create_failed_relists() {
    let mut s = ready(None);
    base_known(&mut s);
    send(&mut s, "go");
    let c = s.session.worktrees.launch.clone().expect("making");
    s.cancel_launch("test");
    let before = s.session.worktrees.list_reads.get("p-a").copied();
    s.worktree_replied(WorktreeFetch::Create { progress: c.progress }, Err(HttpError::Network("down".into())));
    assert_ne!(s.session.worktrees.list_reads.get("p-a").copied(), before, "the project is listed again");
    assert!(removes(&s).is_empty());
}

#[test]
fn the_strip_holds_its_pick_while_a_launch_is_pending() {
    let mut s = ready(None);
    base_known(&mut s);
    send(&mut s, "go");
    s.launch_workspace_act(&launcher(), WorkspaceAct::Mode(Mode::Current));
    s.launch_workspace_act(&launcher(), WorkspaceAct::Base("dev".into()));
    assert_eq!(s.launch_checkout("p-a"), Ok(Checkout::New("main".into())));
}

/// The launcher drawn in a window of `size`, before and while its worktree is made: the rects of
/// `keys` in each.
fn drawn_before_and_while_making(size: (f32, f32), keys: [&str; 3]) -> [[Option<[f32; 4]>; 3]; 2] {
    let mut s = ready(None);
    base_known(&mut s);
    let mut rt = rune::Runtime::new(s, crate::view, size, rune::Env::new(true, 1.0));
    let rects = |rt: &mut rune::Runtime<State>| {
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
        let shown = rt.elements();
        keys.map(|key| shown.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).map(|e| e.rect))
    };
    let before = rects(&mut rt);
    rt.update_if(|s, _| {
        send(s, "go");
        true
    });
    [before, rects(&mut rt)]
}

#[test]
fn the_worktree_being_made_shows_under_the_composer_which_stays_put() {
    let key = launcher().key();
    let (card, foot) = (format!("{key}-card"), format!("{key}-foot"));
    let [before, after] = drawn_before_and_while_making((1280.0, 800.0), [&card, &foot, "launcher-worktree-card"]);
    assert_eq!(before[2], None);
    assert_eq!((before[0], before[1]), (after[0], after[1]), "the composer does not move");
    let (foot, making) = (after[1].expect("the foot row"), after[2].expect("the worktree's card"));
    assert_eq!(making[1], foot[1] + foot[3] + 6.0, "6 points under the foot row");
}

#[test]
fn on_the_phone_the_worktree_being_made_shows_in_the_composers_card() {
    let card = format!("{}-card", launcher().key());
    let [_, after] = drawn_before_and_while_making((390.0, 844.0), [&card, "launcher-hero", "launcher-worktree-card"]);
    let (card, making) = (after[0].expect("the card"), after[2].expect("the worktree's card"));
    assert!(making[1] >= card[1] && making[1] + making[3] <= card[1] + card[3], "{making:?} in {card:?}");
}

#[test]
fn in_a_short_window_the_worktrees_card_stays_in_it_and_the_composer_too() {
    let mut s = ready(None);
    base_known(&mut s);
    send(&mut s, "go");
    let c = s.session.worktrees.launch.clone().expect("the worktree is being made");
    let tag = WorktreeFetch::Create { progress: c.progress };
    for n in 0..20 {
        s.worktree_frame(&tag, &json!({ "type": "progress", "line": format!("Updating files: ({n}/20)") }));
    }
    for height in [360.0, 480.0, 600.0] {
        let mut rt = rune::Runtime::new(std::mem::take(&mut s), crate::view, (1280.0, height), rune::Env::new(true, 1.0));
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
        let rect = |key: &str| rt.presented(key).unwrap_or_else(|| panic!("no {key} at {height}")).0;
        let (bottom, composer) = (rect("launcher-bottom"), rect(&format!("{}-foot", launcher().key())));
        assert!(bottom[1] + bottom[3] <= height, "the card's room ends in the window at {height}: {bottom:?}");
        assert!(composer[1] + composer[3] <= height, "{composer:?} at {height}");
        s = std::mem::take(&mut rt.state);
    }
}
