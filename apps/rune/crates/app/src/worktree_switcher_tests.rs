use client::http::{HttpError, HttpRequest};
use model::prefs::{ClientFields, Worktree};
use model::projects::{Event as ProjectEvent, ProjectUpdates};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use crate::State;
use crate::tests::{loaded, present, runtime_with, tap};
use crate::worktrees::WorktreeFetch;

const ONE: &str = "/w/alpha/.termul/worktrees/one";
const TWO: &str = "/w/alpha/.termul/worktrees/two";

fn wt(id: &str, branch: &str, path: &str) -> Worktree {
    Worktree {
        id: id.into(),
        name: id.into(),
        branch: branch.into(),
        path: path.into(),
        created_at: "t".into(),
        outside_project_root: None,
    }
}

fn git_project(s: &mut State, worktrees: Vec<Worktree>, symlinks: Option<Vec<String>>) {
    s.projects_step(ProjectEvent::UpdateProject(
        "p-a".into(),
        ProjectUpdates {
            client: ClientFields {
                is_git_repo: Some(true),
                git_branch: Some("main".into()),
                worktrees: Some(worktrees),
                symlink_dirs: symlinks,
                ..ClientFields::default()
            },
            ..ProjectUpdates::default()
        },
    ));
}

fn desktop() -> Runtime<State> {
    let mut s = loaded();
    git_project(&mut s, vec![wt("w2", "feat-two", TWO), wt("w1", "feat-one", ONE)], None);
    runtime_with(s, (1280.0, 800.0))
}

fn frame(rt: &mut Runtime<State>) {
    rt.frame(0.016);
    rt.frame(0.032);
}

fn open(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| {
        s.open_worktree_switcher("p-a");
        true
    });
    frame(rt);
}

fn key(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    frame(rt);
}

fn typed(rt: &mut Runtime<State>, text: &str) {
    for ch in text.chars() {
        key(rt, Key::Text(ch.to_string()));
    }
}

fn pick(rt: &Runtime<State>) -> Option<String> {
    rt.state.layout.record.worktree_pick_by_project.get("p-a").cloned()
}

fn sent(rt: &Runtime<State>, path: &str) -> Vec<HttpRequest> {
    rt.state.session.worktrees.sent.iter().filter(|r| r.path == path).cloned().collect()
}

fn reply(rt: &mut Runtime<State>, tag: WorktreeFetch, result: Result<Value, HttpError>) {
    rt.update_if(move |s, _| {
        s.worktree_replied(tag.clone(), result.clone());
        true
    });
    frame(rt);
}

#[test]
fn the_switcher_lists_working_copies_and_picks_one() {
    let mut rt = desktop();
    open(&mut rt);
    assert!(present(&rt, "worktree-switcher-content"));
    assert!(present(&rt, "option-0") && present(&rt, "option-1") && present(&rt, "option-2"));
    assert_eq!(rt.state.session.worktrees.switcher.highlight, 0, "the project folder is picked");
    tap(&mut rt, "option-2");
    assert_eq!(pick(&rt).as_deref(), Some(ONE));
    assert!(rt.state.session.worktrees.switcher.open.is_none());
    assert!(present(&rt, "worktree-branch"), "the rail shows the pick");

    // Reopened, it starts on the picked row; Down then Enter picks the next one.
    open(&mut rt);
    assert_eq!(rt.state.session.worktrees.switcher.highlight, 2);
    key(&mut rt, Key::Down);
    assert_eq!(rt.state.session.worktrees.switcher.highlight, 0, "the highlight wraps");
    key(&mut rt, Key::Enter);
    assert_eq!(pick(&rt), None, "the project folder clears the pick");
}

/// A press on the branch chip's start: its end sits under the row's hover actions, as in
/// React's `ProjectItem`.
fn tap_chip(rt: &mut Runtime<State>) {
    let rect = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("worktree-branch") && !e.exiting).expect("the branch chip").rect;
    let (x, y) = (rect[0] + 12.0, rect[1] + rect[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    rt.frame(0.032);
}

#[test]
fn the_branch_chip_opens_the_switcher() {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        s.layout.record.worktree_pick_by_project.insert("p-a".into(), TWO.into());
        true
    });
    frame(&mut rt);
    tap_chip(&mut rt);
    assert_eq!(rt.state.session.worktrees.switcher.open.as_deref(), Some("p-a"));
}

#[test]
fn the_branch_chip_does_not_also_select_its_project() {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        s.layout.record.worktree_pick_by_project.insert("p-a".into(), TWO.into());
        s.select_project("p-b");
        true
    });
    frame(&mut rt);
    tap_chip(&mut rt);
    assert_eq!(rt.state.session.worktrees.switcher.open.as_deref(), Some("p-a"));
    assert_eq!(rt.state.active_project().map(|p| p.id.as_str()), Some("p-b"), "the chip stops at the switcher");
}

#[test]
fn a_query_filters_and_offers_a_new_worktree() {
    let mut rt = desktop();
    open(&mut rt);
    typed(&mut rt, "one");
    assert!(present(&rt, "option-0") && !present(&rt, "option-1"));
    for _ in 0..3 {
        key(&mut rt, Key::Backspace);
    }
    typed(&mut rt, "new idea");
    assert!(present(&rt, "no-match"));
    assert!(present(&rt, "create-worktree"));
    key(&mut rt, Key::Enter);
    let creates = sent(&rt, "/worktree/create");
    assert_eq!(creates.len(), 1);
    let body = creates[0].body.clone().unwrap_or_default();
    assert_eq!(body["name"], json!("new-idea"));
    assert_eq!(body["branch"], json!("new-idea"));
    assert_eq!(body["isNewBranch"], json!(true));
    assert!(rt.state.session.projects.store.is_worktree_operation_locked);
    let progress = rt.state.session.worktrees.switcher.creating.clone().expect("a create").progress;

    let made = "/w/alpha/.termul/worktrees/new-idea";
    reply(
        &mut rt,
        WorktreeFetch::Create { progress },
        Ok(json!({"name": "new-idea", "branch": "new-idea", "path": made, "headCommit": "c"})),
    );
    assert!(!rt.state.session.projects.store.is_worktree_operation_locked);
    assert!(rt.state.session.worktrees.switcher.open.is_none(), "a create closes the switcher");
    assert!(rt.state.session.worktrees.ops.is_empty());
    assert_eq!(pick(&rt), None, "picked once listed, not before");
    let request = rt.state.session.worktrees.list_reads["p-a"];
    reply(
        &mut rt,
        WorktreeFetch::List { project: "p-a".into(), root: "/w/alpha".into(), request },
        Ok(json!([
            {"name": "one", "branch": "feat-one", "path": ONE, "headCommit": "a"},
            {"name": "two", "branch": "feat-two", "path": TWO, "headCommit": "b"},
            {"name": "new-idea", "branch": "new-idea", "path": made, "headCommit": "c"}
        ])),
    );
    assert_eq!(pick(&rt).as_deref(), Some(made));
}

#[test]
fn the_switcher_refuses_an_existing_name_and_a_failed_create_toasts() {
    let mut rt = desktop();
    open(&mut rt);
    rt.update_if(|s, _| {
        s.switcher_create("feat-one");
        true
    });
    frame(&mut rt);
    assert_eq!(rt.state.session.worktrees.switcher.error.as_deref(), Some("A worktree for branch \"feat-one\" already exists"));
    assert!(sent(&rt, "/worktree/create").is_empty());

    rt.update_if(|s, _| {
        s.switcher_create("fresh");
        true
    });
    let progress = rt.state.session.worktrees.switcher.creating.clone().expect("a create").progress;
    reply(&mut rt, WorktreeFetch::Create { progress }, Err(HttpError::Refused { status: 500, code: "GIT_ERROR".into(), message: "boom".into() }));
    assert!(!rt.state.session.projects.store.is_worktree_operation_locked);
    assert_eq!(rt.state.session.worktrees.switcher.open.as_deref(), Some("p-a"), "a failed create keeps the switcher");
    assert_eq!(rt.state.toasts.visible().len(), 1);
}

#[test]
fn a_created_worktree_links_the_symlink_folders() {
    let mut s = loaded();
    git_project(&mut s, vec![], Some(vec!["node_modules".into()]));
    let mut rt = runtime_with(s, (1280.0, 800.0));
    open(&mut rt);
    rt.update_if(|s, _| {
        s.switcher_create("linked");
        true
    });
    let progress = rt.state.session.worktrees.switcher.creating.clone().expect("a create").progress;
    let made = "/w/alpha/.termul/worktrees/linked";
    reply(&mut rt, WorktreeFetch::Create { progress }, Ok(json!({"name": "linked", "branch": "linked", "path": made, "headCommit": "c"})));
    let links = sent(&rt, "/worktree/create-symlinks");
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].body.clone().unwrap_or_default()["symlinkDirs"], json!(["node_modules"]));
}

#[test]
fn a_read_only_server_cannot_create_from_the_switcher() {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        s.first_run.gate = crate::first_run::Gate::Ok;
        s.first_run.writes = model::setup::Writes::Refused;
        true
    });
    open(&mut rt);
    typed(&mut rt, "nope");
    assert!(present(&rt, "create-worktree"));
    key(&mut rt, Key::Enter);
    assert!(sent(&rt, "/worktree/create").is_empty());
}

#[test]
fn the_keys_cycle_the_pick_and_go_back_to_the_folder() {
    let mut rt = desktop();
    let fire = |rt: &mut Runtime<State>, id: &'static str| {
        rt.update_if(move |s, _| {
            s.worktree_switch_shortcut(id);
            true
        });
        frame(rt);
    };
    fire(&mut rt, "worktreeSwitchNext");
    assert_eq!(pick(&rt).as_deref(), Some(ONE));
    fire(&mut rt, "worktreeSwitchNext");
    assert_eq!(pick(&rt).as_deref(), Some(TWO));
    fire(&mut rt, "worktreeSwitchNext");
    assert_eq!(pick(&rt).as_deref(), Some(ONE), "wraps among worktrees");
    fire(&mut rt, "worktreeSwitchPrev");
    assert_eq!(pick(&rt).as_deref(), Some(TWO));
    fire(&mut rt, "worktreeSwitchRoot");
    assert_eq!(pick(&rt), None);
}

#[test]
fn a_rows_terminal_opens_in_that_working_copy() {
    let mut rt = desktop();
    open(&mut rt);
    tap(&mut rt, "worktree-terminal-1");
    assert!(rt.state.session.worktrees.switcher.open.is_none());
    assert_eq!(rt.state.session.terms.sessions.spawning.len(), 1);
}

#[test]
fn a_newer_project_pick_drops_the_deferred_terminal() {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        assert!(matches!(s.open_terminal_at("p-b", "/w/beta".into()), crate::worktree_switcher::TerminalOpen::Deferred));
        true
    });
    assert!(rt.state.session.worktrees.switcher.terminal_when_shown.is_some());
    rt.update_if(|s, _| {
        s.select_project("p-b");
        true
    });
    assert!(rt.state.session.worktrees.switcher.terminal_when_shown.is_some(), "the switch it waits on keeps it");
    rt.update_if(|s, _| {
        s.select_project("p-c");
        true
    });
    assert!(rt.state.session.worktrees.switcher.terminal_when_shown.is_none());
    frame(&mut rt);
    rt.update_if(|s, _| {
        s.select_project("p-b");
        true
    });
    frame(&mut rt);
    assert!(rt.state.session.terms.sessions.spawning.is_empty(), "no terminal opens later in beta");
}

#[test]
fn a_read_only_server_disables_new_worktree_in_the_launcher() {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        s.first_run.gate = crate::first_run::Gate::Ok;
        s.first_run.writes = model::setup::Writes::Refused;
        true
    });
    frame(&mut rt);
    let ws = rt.state.launch_workspace("p-a", Some("main")).expect("a git project");
    assert_eq!(ws.new_reason.as_deref(), Some(ui::base::READ_ONLY_SERVER_REASON));
    rt.update_if(|s, _| {
        s.launch_workspace_act(&crate::composer::Host::Launcher("p-a".into()), ui::composer::view::WorkspaceAct::Mode(ui::composer::view::Mode::New));
        true
    });
    assert_eq!(rt.state.effective_pick("p-a").0, ui::composer::view::Mode::Current);
}

#[test]
fn a_chats_relative_file_link_resolves_in_its_worktree() {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        let chat = json!({ "sessionId": "chat-w", "projectId": "p-a", "title": "w", "lastActivityAt": 0.0, "cwd": ONE });
        let first = json!({ "sessionId": "chat-1", "projectId": "p-a", "title": "first", "lastActivityAt": 0.0 });
        s.session.chats.replace(vec![serde_json::from_value(first).expect("a chat"), serde_json::from_value(chat).expect("a chat")]);
        true
    });
    let (cwd, root) = rt.state.file_link_roots(Some("chat-w"));
    let got = model::file_links::candidates("./src/a.rs", cwd.as_deref(), root.as_deref());
    assert_eq!(got, Ok(vec![format!("{ONE}/src/a.rs"), "/w/alpha/src/a.rs".to_owned()]));
    assert_eq!(rt.state.file_link_roots(None), (None, None));
    let got = model::file_links::candidates("/abs/x.rs", cwd.as_deref(), root.as_deref());
    assert_eq!(got, Err(model::file_links::Failure::NotFound));
}

#[test]
fn open_in_split_moves_the_chat_beside_the_active_pane() {
    let mut rt = desktop();
    // Alpha's workspace and terminal records (calls 9 and 10, after the layout write): placement
    // waits for the settled tree.
    rt.update_if(|s, _| {
        s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
        s.apply(client::ws::Output::Reply { call: 10, result: Ok(None) });
        true
    });
    assert!(rt.state.workspace_settled(), "alpha's tree has loaded");
    rt.update_if(|s, _| {
        s.open_chat("chat-1");
        true
    });
    frame(&mut rt);
    // A second tab in the chat's pane, so the chat can split off it.
    rt.update_if(|s, _| {
        s.session.workspace.step(model::workspace::Event::AddEditorTab("/w/alpha/a.md".into(), None));
        true
    });
    let before = model::workspace::find_pane_containing_tab(rt.state.session.workspace.root(), "chat-chat-1").map(|l| l.id.clone());
    let panes = model::workspace::leaves(rt.state.session.workspace.root()).len();
    rt.update_if(|s, _| {
        s.open_chat_in_split("chat-1");
        true
    });
    frame(&mut rt);
    let after = model::workspace::find_pane_containing_tab(rt.state.session.workspace.root(), "chat-chat-1").map(|l| l.id.clone());
    assert!(after.is_some(), "the chat tab is open");
    assert_ne!(after, before, "the chat moved to another pane");
    assert_eq!(model::workspace::leaves(rt.state.session.workspace.root()).len(), panes + 1, "a new split");
}

#[test]
fn a_newer_choice_or_a_failed_listing_does_not_lose_the_pick_order() {
    let mut rt = desktop();
    let made = "/w/alpha/.termul/worktrees/fresh";
    let create = |rt: &mut Runtime<State>, name: &'static str| {
        rt.update_if(move |s, _| {
            s.open_worktree_switcher("p-a");
            s.switcher_create(name);
            true
        });
        let progress = rt.state.session.worktrees.switcher.creating.clone().expect("a create").progress;
        let path = format!("/w/alpha/.termul/worktrees/{name}");
        reply(rt, WorktreeFetch::Create { progress }, Ok(json!({"name": name, "branch": name, "path": path, "headCommit": "c"})));
    };
    let listing = json!([
        {"name": "one", "branch": "feat-one", "path": ONE, "headCommit": "a"},
        {"name": "fresh", "branch": "fresh", "path": made, "headCommit": "c"}
    ]);
    // A failed listing leaves the pick waiting for the next one.
    create(&mut rt, "fresh");
    let request = rt.state.session.worktrees.list_reads["p-a"];
    reply(&mut rt, WorktreeFetch::List { project: "p-a".into(), root: "/w/alpha".into(), request }, Err(HttpError::Network("down".into())));
    assert!(rt.state.session.worktrees.switcher.pending_pick.is_some());
    rt.update_if(|s, _| {
        s.reconcile_worktrees("p-a");
        true
    });
    let request = rt.state.session.worktrees.list_reads["p-a"];
    reply(&mut rt, WorktreeFetch::List { project: "p-a".into(), root: "/w/alpha".into(), request }, Ok(listing.clone()));
    assert_eq!(pick(&rt).as_deref(), Some(made));

    // A key pressed before the listing lands wins over the created worktree.
    rt.update_if(|s, _| {
        s.worktree_switch_shortcut("worktreeSwitchRoot");
        true
    });
    create(&mut rt, "later");
    rt.update_if(|s, _| {
        s.worktree_switch_shortcut("worktreeSwitchRoot");
        true
    });
    let mut later = listing.clone();
    later.as_array_mut().expect("a list").push(json!({"name": "later", "branch": "later", "path": "/w/alpha/.termul/worktrees/later", "headCommit": "d"}));
    let request = rt.state.session.worktrees.list_reads["p-a"];
    reply(&mut rt, WorktreeFetch::List { project: "p-a".into(), root: "/w/alpha".into(), request }, Ok(later));
    assert_eq!(pick(&rt), None);
}

#[test]
fn a_choice_made_while_the_create_runs_is_kept() {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        s.layout.record.worktree_pick_by_project.insert("p-a".into(), ONE.into());
        s.open_worktree_switcher("p-a");
        s.switcher_create("mid");
        s.worktree_switch_shortcut("worktreeSwitchRoot");
        true
    });
    let progress = rt.state.session.worktrees.switcher.creating.clone().expect("a create").progress;
    let made = "/w/alpha/.termul/worktrees/mid";
    reply(&mut rt, WorktreeFetch::Create { progress }, Ok(json!({"name": "mid", "branch": "mid", "path": made, "headCommit": "c"})));
    assert!(!rt.state.session.projects.store.is_worktree_operation_locked, "the create still settles");
    assert!(rt.state.session.worktrees.switcher.pending_pick.is_none());
    let request = rt.state.session.worktrees.list_reads["p-a"];
    reply(
        &mut rt,
        WorktreeFetch::List { project: "p-a".into(), root: "/w/alpha".into(), request },
        Ok(json!([{"name": "mid", "branch": "mid", "path": made, "headCommit": "c"}])),
    );
    assert_eq!(pick(&rt), None, "the root choice stays");
}

fn right_click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    frame(rt);
}

fn menu_item(rt: &Runtime<State>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.role == "menuitem" && e.label.as_deref() == Some("Open terminal here"))
        .and_then(|e| e.key)
}

#[test]
fn a_rows_right_click_opens_its_terminal_menu() {
    let mut rt = desktop();
    open(&mut rt);
    right_click(&mut rt, "row-1");
    assert!(rt.state.overlays.is_open(crate::worktree_switcher::ROW_MENU), "the row's menu opens");
    let item = menu_item(&rt).expect("the menu lists Open terminal here");
    tap(&mut rt, &item);
    assert!(rt.state.session.worktrees.switcher.open.is_none(), "the switcher closes");
    assert!(!rt.state.overlays.is_open(crate::worktree_switcher::ROW_MENU), "the menu closes");
    assert_eq!(rt.state.session.terms.sessions.spawning.len(), 1, "a terminal opens in that working copy");
}

#[test]
fn escape_closes_the_row_menu_and_keeps_the_switcher() {
    let mut rt = desktop();
    open(&mut rt);
    right_click(&mut rt, "row-1");
    key(&mut rt, Key::Escape);
    assert!(!rt.state.overlays.is_open(crate::worktree_switcher::ROW_MENU));
    assert!(rt.state.session.worktrees.switcher.menu.is_none());
    assert!(rt.state.session.worktrees.switcher.open.is_some(), "the switcher stays open");
}

/// The folder each terminal asked for so far opens in.
fn terminal_folders(rt: &Runtime<State>) -> Vec<String> {
    use client::terminal::Command;
    use troupe_protocol::terminal::WebTerminalRequestType;
    let folder = |c: &Command| match c {
        Command::Call { kind: WebTerminalRequestType::Spawn, payload, .. } => Some(payload["cwd"].as_str().unwrap_or("none").to_owned()),
        _ => None,
    };
    rt.state.session.terms.sent.iter().filter_map(folder).collect()
}

/// A command typed in the wrong checkout changes the wrong files. A new terminal starts where the user works: in the
/// picked worktree, or in the one whose row was pressed.
#[test]
fn a_new_terminal_starts_in_the_working_copy_it_was_asked_for() {
    let mut rt = desktop();
    rt.on_key = Some(|s, ev, tx| crate::keys::on_key(s, ev, tx));
    let new_terminal = |rt: &mut Runtime<State>| {
        let mac = crate::keys::platform().mac;
        let mods = Mods { ctrl: !mac, cmd: true, shift: true, alt: true, ..Mods::default() };
        rt.key(KeyEvent { key: Key::Command('t'), mods });
        frame(rt);
    };
    new_terminal(&mut rt);
    assert_eq!(terminal_folders(&rt), ["/w/alpha"], "nothing is picked: the project's folder");
    open(&mut rt);
    tap(&mut rt, "option-2");
    assert_eq!(pick(&rt).as_deref(), Some(ONE));
    new_terminal(&mut rt);
    assert_eq!(terminal_folders(&rt).last().map(String::as_str), Some(ONE), "the picked worktree");
    open(&mut rt);
    tap(&mut rt, "worktree-terminal-1");
    assert_eq!(terminal_folders(&rt).last().map(String::as_str), Some(TWO), "the pressed row's worktree, not the picked one");
    assert_eq!(terminal_folders(&rt).len(), 3, "one terminal each");
}
