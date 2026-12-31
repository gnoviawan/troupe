use client::terminal::{Command as TermCommand, Output as TermOutput};
use client::ws::{Command, Output};
use model::github::handoff::Action;
use model::github::{Event, ItemKind, ItemRef, RepoSlot};
use serde_json::{Value, json};
use troupe_protocol::terminal::WebTerminalRequestType;
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::worktrees::WorktreeFetch;

const REPO: &str = r#"{ "host": "github.com", "owner": "acme", "name": "app" }"#;

fn repo() -> Value {
    serde_json::from_str(REPO).unwrap()
}

fn detail(kind: &str, number: u64) -> Value {
    let pr = (kind == "pr").then(|| {
        json!({
            "headRefName": "fix/crash", "headSha": "abc123", "baseRefName": "main", "isCrossRepository": false,
            "maintainerCanModify": true, "mergeable": "mergeable", "mergeStateStatus": "CLEAN", "autoMergeEnabled": false,
            "additions": 1, "deletions": 0, "changedFiles": 1, "reviewThreads": [],
        })
    });
    json!({
        "repo": repo(),
        "item": {
            "kind": kind, "number": number, "title": "Fix the crash", "state": "open", "author": "ann",
            "labels": [], "assignees": [], "commentCount": 0, "updatedAt": "2026-11-20T10:00:00Z",
            "url": format!("https://github.com/acme/app/issues/{number}"), "checks": null,
        },
        "body": "It crashes.", "createdAt": "2026-11-20T10:00:00Z", "comments": [], "timeline": [],
        "stateReason": null, "fetchedAt": "2026-11-20T10:00:00Z", "pr": pr,
    })
}

fn at(kind: ItemKind, number: u64) -> ItemRef {
    ItemRef { cwd: "/w/alpha".into(), repo: RepoSlot::Origin, kind, number }
}

/// Alpha on screen, a git repo with an agent configured, and item `at` loaded.
fn ready(item: &ItemRef) -> State {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    let project = s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-a").expect("alpha");
    project.client.is_git_repo = Some(true);
    s.agents_loaded(Some(json!([{ "id": "cfg", "name": "A" }])));
    s.last_agent_loaded(Some(json!({ "agentId": "cfg", "mode": "acp" })));
    s.github_step(Event::LoadItem(item.clone(), None));
    let kind = if item.kind == ItemKind::Pr { "pr" } else { "issue" };
    for (task, _) in std::mem::take(&mut s.session.github.unsent) {
        s.github_replied(task, Ok(detail(kind, item.number)));
    }
    s
}

/// The call of the newest store command of `kind` on the links key, and its payload.
fn links_call(s: &State, kind: WsRequestType) -> Option<(u64, Value)> {
    s.session.sync.sent.iter().rev().find_map(|c| match c {
        Command::Call { call, kind: k, payload, .. }
            if *k == kind && payload["key"].as_str().is_some_and(|key| key.ends_with("github/chat-links/p-a")) =>
        {
            Some((*call, payload.clone()))
        }
        _ => None,
    })
}

fn read_links(s: &mut State, stored: Value) {
    let (call, _) = links_call(s, WsRequestType::StoreRead).expect("the links are read");
    s.apply(crate::tests::read_reply(call, stored));
}

fn spawns(s: &State) -> usize {
    s.session.sync.sent.iter().filter(|c| matches!(c, Command::Call { kind: WsRequestType::SpawnAgent, .. })).count()
}

fn prompts(s: &State) -> Vec<Value> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: WsRequestType::SendPrompt, payload, .. } => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

fn start_chat(s: &mut State, session: &str) {
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-1" }))));
    s.launch_created("agent-1".into(), Vec::new(), Ok(Some(json!({ "sessionId": session }))));
}

fn stored_link(session: &str, action: &str, head: Option<&str>) -> Value {
    let mut link = json!({
        "sessionId": session, "action": action, "itemId": "github.com/acme/app#15",
        "item": { "repo": repo(), "kind": "pr", "number": 15 }, "createdAt": "2026-12-01T00:00:00.000Z",
    });
    if let Some(head) = head {
        link["headSha"] = json!(head);
    }
    link
}

#[test]
fn ask_waits_for_the_links_then_starts_a_linked_chat_with_its_question_as_a_draft() {
    let issue = at(ItemKind::Issue, 12);
    let mut s = ready(&issue);
    s.github_handoff(&issue, Action::Ask);
    let key = model::github::item_key("/w/alpha", RepoSlot::Origin, 12);
    assert_eq!(s.github_handoff_running(&key), Some(Action::Ask));
    assert_eq!(spawns(&s), 0, "nothing starts before the links are read");
    read_links(&mut s, Value::Null);
    assert_eq!(spawns(&s), 1);
    start_chat(&mut s, "chat-ask");
    assert!(s.github_handoff_running(&key).is_none());
    let draft = s.draft(&crate::composer::Host::Chat("chat-ask".into())).expect("a draft");
    assert_eq!(draft.edit.text, "Summarize this issue and point me to the code it involves.");
    assert!(prompts(&s).is_empty(), "Ask leaves its question unsent");
    let (_, write) = links_call(&s, WsRequestType::StoreWrite).expect("the link is saved");
    let saved = model::persistence::unwrap_stored(write["value"].clone());
    assert_eq!(saved[0]["sessionId"], "chat-ask");
    assert_eq!(saved[0]["action"], "ask");
    assert_eq!(saved[0]["itemId"], "github.com/acme/app#12");
    // Every turn of the chat carries the read-only guard, the first one included.
    assert!(s.session.chat.acp.book.read_only_guards["chat-ask"].contains("gh issue view 12 --repo acme/app"));
    let linked = s.github_linked_chats("p-a", "github.com/acme/app#12");
    assert_eq!(linked.iter().map(|l| (l.link.session_id.as_str(), l.link.action)).collect::<Vec<_>>(), [("chat-ask", Action::Ask)]);
    // Deleting the chat from the rail drops its link and guard, and saves the list.
    s.session.sync.sent.clear();
    s.github_unlink_chat("chat-ask");
    assert!(s.github_linked_chats("p-a", "github.com/acme/app#12").is_empty());
    assert!(!s.session.chat.acp.book.read_only_guards.contains_key("chat-ask"));
    let (_, write) = links_call(&s, WsRequestType::StoreWrite).expect("the list is saved");
    assert_eq!(model::persistence::unwrap_stored(write["value"].clone()), json!([]));
}

#[test]
fn review_sends_its_prompt_and_a_second_review_reopens_the_chat() {
    let pr = at(ItemKind::Pr, 15);
    let mut s = ready(&pr);
    s.github_hydrate_links("p-a");
    read_links(&mut s, Value::Null);
    s.github_handoff(&pr, Action::Review);
    start_chat(&mut s, "chat-review");
    let sent = prompts(&s);
    assert_eq!(sent.len(), 1, "Review's first turn goes at once");
    let text = sent[0].to_string();
    assert!(text.contains("TERMUL_READ_ONLY_GUARD"), "with the guard");
    assert!(text.contains("Review pull request acme/app#15."));
    assert_eq!(s.github_links("p-a")[0].head_sha.as_deref(), Some("abc123"));
    s.github_handoff(&pr, Action::Review);
    assert_eq!(spawns(&s), 1, "the same head reopens the review chat");
}

#[test]
fn hydrated_links_count_only_chats_that_still_exist_and_a_failed_read_stops_the_hand_off() {
    let pr = at(ItemKind::Pr, 15);
    let mut s = ready(&pr);
    s.github_handoff(&pr, Action::Ask);
    let (call, _) = links_call(&s, WsRequestType::StoreRead).expect("read");
    s.apply(Output::Reply {
        call,
        result: Err(troupe_protocol::ws::WsError { code: "STORE_FAILED".into(), message: "boom".into(), details: None }),
    });
    assert_eq!(spawns(&s), 0, "a write would replace the persisted list");
    assert!(!s.github_handoff_busy());
    s.github_hydrate_links("p-a");
    read_links(&mut s, json!([stored_link("gone", "review", Some("abc123")), stored_link("chat-1", "ask", None)]));
    s.install_launched_chat(
        "chat-1",
        "agent-1",
        &crate::launch::Launch {
            project_id: "p-a".into(),
            config_id: "cfg".into(),
            cwd: "/w/alpha".into(),
            send: ui::composer::Send::Text { text: String::new() },
            pane: None,
            spawn: Value::Null,
            worktree_progress: None,
            worktree: None,
            handoff: None, replaces: None,
            saved: None,
        },
    );
    let linked = s.github_linked_chats("p-a", "github.com/acme/app#15");
    assert_eq!(linked.iter().map(|l| l.link.session_id.as_str()).collect::<Vec<_>>(), ["chat-1"], "a deleted chat drops out");

    // The row says what the chat's tab and its rail row say, to a screen reader too.
    fn view(s: &State, _: &mut rune::Cx<State>) -> rune::El {
        let chats = s.github_linked_chats("p-a", "github.com/acme/app#15");
        rune::col().w(600.0).children(crate::github_handoff_view::linked_chats(theme::tokens("termul", true), &chats, false, None))
    }
    let mut rt = rune::Runtime::new(s, view, (600.0, 200.0), rune::Env::new(true, 1.0));
    let mut said = |busy: bool, needs_you: bool, unread: bool| {
        let record = json!({ "busy": busy, "needsYou": needs_you, "unread": unread, "turnEnd": null, "projectId": "p-a" });
        rt.update_if(|s, _| {
            s.apply(Output::WatchState { watch: troupe_protocol::ws::WsWatchName::ChatActivity, scope: String::new(), state: json!({ "sessions": { "chat-1": record } }) });
            true
        });
        rt.frame(0.1);
        let words = ["Running", "Needs you", "New activity"];
        let found: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
        let row = found.iter().find(|e| e.key.as_deref() == Some("github-linked-chat-1")).and_then(|e| e.label.clone()).expect("the row");
        let shown: Vec<_> = found.into_iter().filter_map(|e| e.text).filter(|t| words.contains(&t.as_str())).collect();
        (shown.join("|"), words.into_iter().find(|w| row.ends_with(w)).unwrap_or_default())
    };
    assert_eq!(said(true, false, false), ("Running".into(), "Running"));
    assert_eq!(said(true, true, false), ("Needs you".into(), "Needs you"), "also in the middle of a turn");
    assert_eq!(said(false, false, true), ("New activity".into(), "New activity"));
    assert_eq!(said(false, false, false), (String::new(), ""));
    assert!(rt.state.session.chat.acp.book.read_only_guards.contains_key("chat-1"));
}

#[test]
fn start_working_resolves_the_base_then_makes_a_worktree_named_after_the_issue() {
    let issue = at(ItemKind::Issue, 12);
    let mut s = ready(&issue);
    s.github_hydrate_links("p-a");
    read_links(&mut s, Value::Null);
    s.github_handoff(&issue, Action::Start);
    assert!(s.session.worktrees.sent.iter().any(|r| r.path == "/worktree/resolve-base-branch"));
    s.worktree_replied(WorktreeFetch::HandoffBase, Ok(json!({ "defaultBase": "main", "currentBranch": "dev", "isDetached": false })));
    let c = s.session.worktrees.launch.clone().expect("the worktree is being made");
    assert_eq!((c.base.as_str(), c.id.as_str()), ("main", "issue-12-fix-the-crash"));
    assert_eq!(c.names().1, "chat/issue-12-fix-the-crash");
    let mut retried = c.clone();
    retried.retry = true;
    let (name, branch) = retried.names();
    assert!(name.starts_with("issue-12-fix-the-crash-") && name.len() == "issue-12-fix-the-crash-".len() + 4);
    assert_eq!(branch, format!("chat/{name}"));
}

#[test]
fn sign_in_opens_a_named_terminal_and_types_the_login_command_once_the_shell_prints() {
    let item = at(ItemKind::Issue, 12);
    let mut s = ready(&item);
    s.session.terms.sent.clear();
    s.github_sign_in("gh auth login --hostname github.com");
    s.github_sign_in("gh auth login --hostname github.com");
    let spawns = s.session.terms.sent.iter().filter(|c| matches!(c, TermCommand::Call { kind: WebTerminalRequestType::Spawn, .. })).count();
    assert_eq!(spawns, 1, "a second press while it opens adds no terminal");
    let call = s
        .session.terms
        .sent
        .iter()
        .find_map(|c| match c {
            TermCommand::Call { call, kind: WebTerminalRequestType::Spawn, payload, .. } => {
                assert_eq!(payload["cwd"], "/w/alpha");
                Some(*call)
            }
            _ => None,
        })
        .expect("a terminal is asked for");
    s.terminal_output(TermOutput::Reply {
        call,
        result: Ok(json!({ "id": "pty-9", "shell": "bash", "cwd": "/w/alpha", "pid": 10, "cols": 80, "rows": 24, "claim": "c" })),
    });
    assert_eq!(s.session.terms.names.get("pty-9").map(String::as_str), Some(crate::github_handoff::SIGN_IN_TAB));
    let writes = |s: &State| -> Vec<String> {
        s.session.terms
            .sent
            .iter()
            .filter_map(|c| match c {
                TermCommand::Call { kind: WebTerminalRequestType::Write, payload, .. } => payload["data"].as_str().map(str::to_owned),
                _ => None,
            })
            .collect()
    };
    assert!(writes(&s).is_empty(), "it waits for the shell");
    let due = s.github_sign_in_tick().expect("a wake");
    s.now = due;
    s.github_sign_in_tick();
    assert_eq!(writes(&s), ["gh auth login --hostname github.com\r"]);
    s.github_sign_in_output("pty-9");
    assert_eq!(writes(&s).len(), 1, "typed once");
}

#[test]
fn sign_in_refuses_a_command_with_control_characters() {
    let item = at(ItemKind::Issue, 12);
    let mut s = ready(&item);
    s.session.terms.sent.clear();
    s.github_sign_in("gh auth login\nrm -rf ~");
    assert!(s.session.terms.sent.is_empty());
}

/// PR 15 loaded with a failing check (job 5) on its head and one unresolved review thread.
fn pr_with_work() -> (State, ItemRef) {
    let pr = at(ItemKind::Pr, 15);
    let mut s = ready(&pr);
    let mut item = detail("pr", 15);
    item["pr"]["reviewThreads"] = json!([{
        "id": "t1", "path": "src/app.ts", "line": 10, "isResolved": false, "isOutdated": false,
        "comments": [{ "id": "c1", "author": "rev", "isBot": false, "body": "Rename this.", "createdAt": "x", "url": "u" }],
    }]);
    s.github_step(Event::LoadItem(pr.clone(), None));
    s.github_step(Event::LoadChecks(pr.clone(), None));
    for (task, request) in std::mem::take(&mut s.session.github.unsent) {
        let reply = if request.path == "/github/checks" {
            json!({ "headSha": "abc123", "rollup": "failure", "fetchedAt": "x", "checks": [
                { "name": "test", "workflow": "CI", "status": "failure", "detailsUrl": null, "jobId": 5 },
            ] })
        } else {
            item.clone()
        };
        s.github_replied(task, Ok(reply));
    }
    s.github_hydrate_links("p-a");
    read_links(&mut s, Value::Null);
    (s, pr)
}

/// The hand-off's worktree made: the PR step runs next.
fn worktree_made(s: &mut State) {
    s.worktree_replied(WorktreeFetch::HandoffBase, Ok(json!({ "defaultBase": "main", "currentBranch": "dev", "isDetached": false })));
    let c = s.session.worktrees.launch.clone().expect("the worktree is being made");
    let path = format!("/w/alpha/.termul/worktrees/{}", c.id);
    s.worktree_replied(
        WorktreeFetch::Create { progress: c.progress.clone() },
        Ok(json!({ "name": c.id, "branch": format!("chat/{}", c.id), "path": path, "headCommit": "a" })),
    );
}

#[test]
fn fix_ci_checks_out_the_pr_head_and_reads_the_failed_logs_before_the_agent_starts() {
    let (mut s, pr) = pr_with_work();
    let names: Vec<_> = model::github::handoff::actions(&s.session.github.cache.item(&pr).unwrap().data.clone().unwrap(), s.github_current_checks(&pr).as_ref(), true)
        .iter()
        .map(|a| a.label)
        .collect();
    assert_eq!(names, ["Review", "Ask", "Fix CI", "Resolve comments"]);
    s.github_handoff(&pr, Action::FixCi);
    worktree_made(&mut s);
    assert_eq!(spawns(&s), 0, "the agent waits for the PR step");
    let sent = std::mem::take(&mut s.session.github.handoff.sent);
    assert_eq!(sent.iter().map(|(_, r)| r.path.as_str()).collect::<Vec<_>>(), ["/github/checkout-pr", "/github/check-log"]);
    assert_eq!(sent[0].1.body.as_ref().unwrap()["number"], 15);
    assert_eq!(sent[1].1.body.as_ref().unwrap()["jobId"], 5);
    let (checkout, log) = (sent[0].0.clone(), sent[1].0.clone());
    s.github_handoff_fetched(log, Ok(json!({ "jobId": 5, "tail": "Error: boom", "truncated": false })));
    assert_eq!(spawns(&s), 0);
    s.github_handoff_fetched(checkout, Ok(json!({ "headSha": "abc123", "headRefName": "fix/crash", "pushCommand": "git push origin HEAD:fix/crash" })));
    assert_eq!(spawns(&s), 1, "then the agent starts");
    let launch = s.session.composer.launching.clone().expect("launching");
    assert_eq!(launch.worktree.as_ref().map(|w| w.branch.as_str()), Some("fix/crash"), "the chat tracks the PR head branch");
    let ui::composer::Send::Text { text } = &launch.send else { panic!("a text turn") };
    assert!(text.starts_with("Fix the failing CI checks on pull request acme/app#15."));
    assert!(text.contains("Error: boom"));
    start_chat(&mut s, "chat-fix");
    assert_eq!(prompts(&s).len(), 1, "the first turn goes");
    assert!(!prompts(&s)[0].to_string().contains("TERMUL_READ_ONLY_GUARD"), "a write hand-off carries no guard");
    assert_eq!(s.github_links("p-a").last().map(|l| l.action), Some(Action::FixCi));
}

#[test]
fn a_refused_checkout_calls_the_launch_off_and_removes_its_worktree() {
    let (mut s, pr) = pr_with_work();
    s.github_handoff(&pr, Action::FixCi);
    worktree_made(&mut s);
    let worktree_path = s.session.composer.launching.as_ref().and_then(|l| l.worktree.as_ref()).expect("the launch worktree").path.clone();
    let sent = std::mem::take(&mut s.session.github.handoff.sent);
    s.github_handoff_fetched(
        sent[0].0.clone(),
        Err(client::http::HttpError::Refused { status: 200, code: "GH_FORK_PUSH_BLOCKED".into(), message: "You cannot push to this fork.".into() }),
    );
    assert!(s.session.composer.launching.is_none());
    assert_eq!(spawns(&s), 0);
    let remove = s.session.worktrees.sent.iter().find(|r| r.path == "/worktree/remove").expect("its worktree goes");
    let expected = json!({ "projectPath": "/w/alpha", "worktreePath": worktree_path, "force": true });
    assert_eq!(remove.body.as_ref(), Some(&expected), "rollback matches the desktop launch rollback exactly");
    // A late log reply of the called-off launch changes nothing.
    s.github_handoff_fetched(sent[1].0.clone(), Ok(json!({ "jobId": 5, "tail": "", "truncated": false })));
    assert_eq!(spawns(&s), 0);
}

#[test]
fn resolve_comments_hands_off_only_the_chosen_threads() {
    let (mut s, pr) = pr_with_work();
    s.github_handoff(&pr, Action::ResolveComments);
    assert!(s.overlays.is_open(crate::github_handoff_pr::RESOLVE_DIALOG));
    assert_eq!(s.session.github.handoff.resolve.as_ref().map(|p| p.selected.len()), Some(1), "every unresolved thread starts on");
    s.github_toggle_resolve("t1");
    s.github_confirm_resolve();
    assert!(s.session.worktrees.sent.iter().all(|r| r.path != "/worktree/resolve-base-branch"), "nothing chosen, nothing handed off");
    s.github_handoff(&pr, Action::ResolveComments);
    s.github_confirm_resolve();
    assert!(!s.overlays.is_open(crate::github_handoff_pr::RESOLVE_DIALOG));
    worktree_made(&mut s);
    let sent = std::mem::take(&mut s.session.github.handoff.sent);
    assert_eq!(sent.len(), 1, "no logs to read");
    s.github_handoff_fetched(sent[0].0.clone(), Ok(json!({ "headSha": "abc123", "headRefName": "fix/crash", "pushCommand": "git push" })));
    let launch = s.session.composer.launching.clone().expect("launching");
    let ui::composer::Send::Text { text } = &launch.send else { panic!("a text turn") };
    assert!(text.starts_with("Address one review thread on pull request acme/app#15."));
    assert!(text.contains("Thread 1: src/app.ts:10"));
}
