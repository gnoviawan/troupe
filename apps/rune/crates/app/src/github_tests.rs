use model::github::{FilterPatch, ItemKind, ItemRef, KindFilter, MergeAction, MergeMethod, RepoSlot};
use serde_json::{Value, json};

use crate::State;
use crate::github::*;
use crate::tests::{connected, projects_frame, read_reply};

/// A live state on project alpha (`/w/alpha`) with the GitHub side panel open.
fn on_alpha() -> State {
    let mut s = connected();
    s.apply(read_reply(2, Value::Null));
    s.apply(read_reply(3, Value::Null));
    s.apply(projects_frame());
    for call in 4..=10 {
        s.apply(read_reply(call, Value::Null));
    }
    let project = s.active_project().unwrap().id.clone();
    s.layout.record.last_column_tab_by_project.insert(project, model::shell_layout::Tab::Github);
    s.layout.record.side_panel_visible = true;
    s.now = 1.0;
    s
}

const REPO: &str = r#"{ "host": "github.com", "owner": "acme", "name": "app" }"#;

fn repo() -> Value {
    serde_json::from_str(REPO).unwrap()
}

fn item(number: u64) -> Value {
    json!({
        "kind": "pr", "number": number, "title": format!("Item {number}"), "state": "open", "author": "ann",
        "labels": [], "assignees": [], "commentCount": 0, "updatedAt": "2026-11-20T10:00:00Z",
        "url": format!("https://github.com/acme/app/pull/{number}"), "checks": null,
    })
}

fn detail(status: &str) -> Value {
    json!({
        "repo": repo(), "item": item(7), "body": "", "createdAt": "2026-11-20T10:00:00Z", "comments": [], "timeline": [],
        "stateReason": null, "fetchedAt": "2026-11-20T10:00:00Z",
        "pr": {
            "headRefName": "feature/x", "headSha": "abc", "baseRefName": "main", "isCrossRepository": false,
            "maintainerCanModify": true, "mergeable": "mergeable", "mergeStateStatus": status, "autoMergeEnabled": false,
            "additions": 1, "deletions": 0, "changedFiles": 1, "reviewThreads": [],
        },
    })
}

fn host(path: &str) -> Value {
    match path {
        "/github/context" => json!({
            "auth": { "state": "connected", "host": "github.com", "account": "ann", "scopes": [], "tokenSource": "keyring", "missingScopes": [], "fixCommands": [] },
            "repo": { "kind": "resolved", "origin": repo(), "upstream": null },
        }),
        "/github/items" => json!({ "repo": repo(), "items": [item(7), item(8)], "fetchedAt": "2026-11-20T10:00:00Z" }),
        "/github/item" => detail("CLEAN"),
        "/github/checks" => json!({ "headSha": "abc", "rollup": null, "checks": [], "fetchedAt": "x" }),
        "/github/repo-meta" => json!({ "repo": repo(), "labels": [], "assignableUsers": ["ann"], "viewer": "ann", "fetchedAt": "x" }),
        "/github/merge" => json!({ "number": 7 }),
        "/github/comment" => json!({ "comment": { "id": "C1", "author": "ann", "isBot": false, "body": "hi", "createdAt": "x", "url": "u" } }),
        _ => json!({ "number": 7 }),
    }
}

/// Answers every call in flight with `host`, until none is left. Returns the paths and bodies.
fn answer_all(s: &mut State) -> Vec<(String, Value)> {
    let mut sent = Vec::new();
    while !s.session.github.unsent.is_empty() {
        for (task, request) in std::mem::take(&mut s.session.github.unsent) {
            let reply = host(&request.path);
            sent.push((request.path.clone(), request.body.clone().unwrap_or_default()));
            s.github_replied(task, Ok(reply));
        }
    }
    sent
}

fn paths(sent: &[(String, Value)]) -> Vec<&str> {
    sent.iter().map(|(p, _)| p.as_str()).collect()
}

fn pr() -> ItemRef {
    ItemRef { cwd: "/w/alpha".into(), repo: RepoSlot::Origin, kind: ItemKind::Pr, number: 7 }
}

#[test]
fn the_open_panel_reads_the_context_then_the_list() {
    let mut s = on_alpha();
    s.github_tick();
    assert_eq!(paths(&answer_all(&mut s)), ["/github/context"]);
    s.github_tick();
    let sent = answer_all(&mut s);
    assert_eq!(paths(&sent), ["/github/items"]);
    assert_eq!(sent[0].1["filter"]["state"], "open");
    assert_eq!(s.session.github.cache.list("/w/alpha").data.map(|l| l.items.len()), Some(2));
    s.now = 60.0;
    s.github_tick();
    assert!(s.session.github.unsent.is_empty(), "the list polls every two minutes, not sooner");
}

#[test]
fn a_filter_change_reloads_the_list_with_that_filter() {
    let mut s = on_alpha();
    s.github_tick();
    answer_all(&mut s);
    s.github_tick();
    answer_all(&mut s);
    s.github_set_filter("/w/alpha", FilterPatch { kind: Some(KindFilter::Issue), ..FilterPatch::default() });
    let sent = answer_all(&mut s);
    assert_eq!(sent[0].1["filter"]["kind"], "issue");
}

#[test]
fn opening_a_row_adds_its_tab_and_the_tab_reads_the_item_checks_and_meta() {
    let mut s = on_alpha();
    s.github_tick();
    answer_all(&mut s);
    s.github_tick();
    answer_all(&mut s);
    let row = s.session.github.cache.list("/w/alpha").data.unwrap().items[0].clone();
    s.github_open_item("/w/alpha", &row);
    assert_eq!(s.github_visible_item(), Some(pr()));
    s.github_tick();
    let sent = answer_all(&mut s);
    assert_eq!(paths(&sent), ["/github/item", "/github/checks", "/github/repo-meta"]);
}

#[test]
fn merging_asks_first_and_only_the_confirm_posts_the_merge() {
    let mut s = on_alpha();
    s.github_step(model::github::Event::LoadItem(pr(), None));
    answer_all(&mut s);
    s.overlays.open(MERGE_CONFIRM);
    assert!(s.session.github.unsent.is_empty(), "opening the confirm posts nothing");
    s.close(MERGE_CONFIRM);
    assert!(s.session.github.unsent.is_empty(), "cancel posts nothing");
    s.github_merge(&pr(), MergeAction::Merge { method: MergeMethod::Squash });
    assert!(s.github_item_ui(&pr()).acting);
    let sent = answer_all(&mut s);
    assert_eq!(sent[0].0, "/github/merge");
    assert_eq!(sent[0].1, json!({ "cwd": "/w/alpha", "repo": "origin", "number": 7, "action": { "kind": "merge", "method": "squash" } }));
    assert!(!s.github_item_ui(&pr()).acting, "the re-read settles the merge");
}

#[test]
fn a_comment_clears_only_once_github_accepts_it() {
    let mut s = on_alpha();
    s.github_item_ui(&pr()).comment.body = rune::TextEdit::new("hi");
    s.github_post_comment(&pr(), None);
    assert!(s.github_item_ui(&pr()).comment.posting);
    let (task, _) = s.session.github.unsent.remove(0);
    s.github_replied(task, Err(client::http::HttpError::Refused { code: "GH_FAILED".into(), message: "nope".into(), status: 502 }));
    let draft = &s.github_item_ui(&pr()).comment;
    assert_eq!((draft.body.text.as_str(), draft.error.as_deref(), draft.posting), ("hi", Some("nope"), false));
    s.github_post_comment(&pr(), None);
    answer_all(&mut s);
    assert_eq!(s.github_item_ui(&pr()).comment.body.text, "");
}

#[test]
fn a_picker_applies_only_the_difference_from_what_it_opened_with() {
    let mut s = on_alpha();
    s.github_open_picker(PickerFor::Assignees(pr()), vec!["bob".into()]);
    s.session.github.unsent.clear();
    s.github_toggle_pick("bob");
    s.github_toggle_pick("ann");
    s.github_apply_picker();
    let sent = answer_all(&mut s);
    assert_eq!(sent[0].1["addAssignees"], json!(["ann"]));
    assert_eq!(sent[0].1["removeAssignees"], json!(["bob"]));
    assert!(s.session.github.picker.is_none(), "Done closes the picker once GitHub accepts it");
}

#[test]
fn the_timeline_orders_by_time_and_drops_the_close_a_merge_implies() {
    let mut d: model::github::ItemDetail = serde_json::from_value(detail("CLEAN")).unwrap();
    let event = |id: &str, kind: &str, at: &str| serde_json::from_value(json!({ "id": id, "kind": kind, "actor": "ann", "createdAt": at, "label": null, "assignee": null })).unwrap();
    d.timeline = vec![event("M", "merged", "2026-11-20T10:00:00Z"), event("X", "closed", "2026-11-20T10:00:02Z"), event("R", "reopened", "2026-11-20T09:00:00Z")];
    d.comments = vec![serde_json::from_value(json!({ "id": "C", "author": "b", "isBot": false, "body": "", "createdAt": "2026-11-20T10:00:00Z", "url": "" })).unwrap()];
    let order: Vec<String> = crate::github_logic::timeline_entries(&d)
        .into_iter()
        .map(|e| match e {
            crate::github_logic::Entry::Comment(c) => c.id.clone(),
            crate::github_logic::Entry::Event(e) => e.id.clone(),
        })
        .collect();
    assert_eq!(order, ["R", "C", "M"]);
}

#[test]
fn the_merge_box_follows_githubs_merge_state() {
    let d: model::github::ItemDetail = serde_json::from_value(detail("BLOCKED")).unwrap();
    let pr = d.pr.unwrap();
    let rules = crate::github_logic::merge_box(model::github::ItemState::Open, &pr, MergeMethod::Rebase).unwrap();
    assert!(!rules.can_merge);
    assert_eq!(rules.reason.as_deref(), Some("Merging is blocked by required reviews or checks."));
    assert_eq!(rules.auto_merge, Some(MergeAction::EnableAutoMerge { method: MergeMethod::Rebase }));
    assert_eq!(crate::github_logic::merge_box(model::github::ItemState::Merged, &pr, MergeMethod::Merge), None);
}

#[test]
fn small_words_match_the_web_client() {
    use crate::github_logic::*;
    assert_eq!(done_label(&["a".into(), "b".into()], &["c".into()], "label"), "Done \u{b7} +2 \u{2212}1 labels");
    assert_eq!(done_label(&["a".into()], &["a".into()], "label"), "Done");
    assert_eq!(plain_preview("<!-- x --> **Hi** [docs](http://x) <details>y</details> `ok`"), "Hi docs ok");
    let now = crate::git_history::parse_iso("2026-11-20T10:05:00Z").unwrap();
    assert_eq!(relative_ago("2026-11-20T10:00:00Z", now), "5m ago");
    assert_eq!(relative_ago("2026-11-20T10:04:30Z", now), "just now");
    assert_eq!(relative_ago("bad", now), "earlier");
}

fn issue(number: u64) -> ItemRef {
    ItemRef { cwd: "/w/alpha".into(), repo: RepoSlot::Origin, kind: ItemKind::Issue, number }
}

#[test]
fn an_item_overlay_opens_for_its_own_tab_only() {
    let mut s = on_alpha();
    let (left, right) = (issue(5), issue(9));
    for overlay in [MERGE_CONFIRM, ITEM_MENU, STATE_BUTTON_MENU, MERGE_METHOD] {
        s.github_open_for(overlay, &left);
        assert!(s.github_is_open_for(overlay, &left), "{overlay} is open for #5");
        assert!(!s.github_is_open_for(overlay, &right), "#9's pane must not draw {overlay}");
        s.close(overlay);
    }
}

#[test]
fn closing_an_item_tab_closes_the_overlay_it_left_open() {
    let mut s = on_alpha();
    s.github_tick();
    answer_all(&mut s);
    s.github_tick();
    answer_all(&mut s);
    let row = s.session.github.cache.list("/w/alpha").data.unwrap().items[0].clone();
    for overlay in [ITEM_MENU, STATE_BUTTON_MENU, MERGE_METHOD, MERGE_CONFIRM] {
        s.github_open_item("/w/alpha", &row);
        s.github_open_for(overlay, &pr());
        assert!(s.overlays.is_open(overlay));
        assert!(!s.github_reap_owner(), "{overlay} stays while its tab is open");
        let (pane, tab) = model::workspace::leaves(s.session.workspace.root())
            .into_iter()
            .find_map(|leaf| {
                leaf.tabs
                    .iter()
                    .find(|t| matches!(t, model::workspace::Tab::GithubItem { .. }))
                    .map(|t| (leaf.id.clone(), t.id().to_owned()))
            })
            .expect("the item tab is open");
        s.session.workspace.step(model::workspace::Event::CloseTab(pane, tab));
        assert!(s.github_reap_owner(), "the overlay's tab is gone");
        assert!(!s.overlays.is_open(overlay), "{overlay} closes with its tab");
        assert!(!s.github_is_open_for(overlay, &pr()), "a reopened tab must not draw {overlay}");
    }
}

#[test]
fn a_created_label_joins_only_the_picker_it_was_created_in() {
    let mut s = on_alpha();
    s.github_open_picker(PickerFor::Labels(issue(1)), Vec::new());
    s.session.github.picker.as_mut().unwrap().create = Some((rune::TextEdit::new("foo"), "b60205", rune::TextEdit::default()));
    s.session.github.unsent.clear();
    s.github_create_label();
    let (task, _) = s.session.github.unsent.remove(0);
    s.github_close_picker();
    s.github_open_picker(PickerFor::Labels(issue(2)), vec!["bug".into()]);
    s.session.github.unsent.clear();
    s.github_replied(task, Ok(json!({ "label": { "name": "foo", "color": "b60205", "description": null } })));
    let picker = s.session.github.picker.as_ref().unwrap();
    assert_eq!(picker.selected, ["bug"]);
    assert_eq!(picker.of, PickerFor::Labels(issue(2)));
}

#[test]
fn an_older_pickers_refused_edit_leaves_the_open_picker_alone() {
    let mut s = on_alpha();
    s.github_open_picker(PickerFor::Assignees(issue(1)), Vec::new());
    s.github_toggle_pick("ann");
    s.session.github.unsent.clear();
    s.github_apply_picker();
    let (task, _) = s.session.github.unsent.remove(0);
    s.github_close_picker();
    s.github_open_picker(PickerFor::Assignees(issue(2)), Vec::new());
    s.session.github.picker.as_mut().unwrap().applying = true;
    s.session.github.unsent.clear();
    s.github_replied(task, Err(client::http::HttpError::Refused { code: "GH_FAILED".into(), message: "no".into(), status: 502 }));
    assert!(s.session.github.picker.as_ref().unwrap().applying, "the newer picker's own apply is still out");
}

#[test]
fn a_posted_comment_clears_only_the_text_that_was_sent() {
    let mut s = on_alpha();
    s.github_item_ui(&pr()).comment.body = rune::TextEdit::new("first");
    s.github_post_comment(&pr(), None);
    s.github_item_ui(&pr()).comment.body = rune::TextEdit::new("first and more");
    let (task, _) = s.session.github.unsent.remove(0);
    s.github_replied(task, Ok(host("/github/comment")));
    let draft = &s.github_item_ui(&pr()).comment;
    assert_eq!((draft.body.text.as_str(), draft.posting), ("first and more", false));
}

#[test]
fn picker_fields_survive_a_picker_closed_under_them() {
    let mut s = on_alpha();
    assert!(s.session.github.picker.is_none());
    *crate::github_view::picker_query(&mut s) = rune::TextEdit::new("x");
    crate::github_view::create_name(&mut s);
    crate::github_view::create_description(&mut s);
}

#[test]
fn a_branch_copy_tick_expires_after_one_and_a_half_seconds() {
    let mut s = on_alpha();
    s.now = 10.0;
    s.github_item_ui(&pr()).branch_copied_until = Some(11.5);
    assert!(!s.github_branch_copy_tick(), "the Check stays until 1.5 s");
    s.now = 11.5;
    assert!(s.github_branch_copy_tick());
    assert!(s.github_item_ui(&pr()).branch_copied_until.is_none());
}

#[test]
fn the_pr_header_copies_the_head_branch_name() {
    let mut s = on_alpha();
    s.github_tick();
    answer_all(&mut s);
    s.github_tick();
    answer_all(&mut s);
    let row = s.session.github.cache.list("/w/alpha").data.unwrap().items[0].clone();
    s.github_open_item("/w/alpha", &row);
    s.github_tick();
    answer_all(&mut s);
    let mut rt = crate::tests::runtime_with(s, (1280.0, 800.0));
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let button = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("github-copy-branch")).expect("Copy branch name");
    assert_eq!(button.label.as_deref(), Some("Copy branch name feature/x"));
    assert_eq!(button.help.as_deref(), Some("Copy branch name"));
    assert!((button.rect[2] - 24.0).abs() < 1.0, "desktop copy control is 24 px, width {}", button.rect[2]);
    crate::tests::tap(&mut rt, "github-copy-branch");
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some("feature/x"));
    let copied = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("github-copy-branch")).expect("copied");
    assert_eq!(copied.label.as_deref(), Some("Branch name copied"));
    assert_eq!(copied.help.as_deref(), Some("Copied"));
}

#[test]
fn retry_asks_the_host_again_after_the_remote_becomes_github() {
    let mut s = on_alpha();
    s.github_tick();
    let (task, request) = s.session.github.unsent.remove(0);
    assert_eq!(request.path, "/github/context");
    // No GitHub remote yet: the panel's status view.
    s.github_replied(
        task,
        Ok(json!({
            "auth": { "state": "connected", "host": "github.com", "account": "ann", "scopes": [], "tokenSource": "keyring", "missingScopes": [], "fixCommands": [] },
            "repo": { "kind": "not_github" },
        })),
    );
    assert!(s.session.github.unsent.is_empty());
    // The origin is a github.com remote now: Retry must read the context again rather than
    // keep the cached "not a GitHub repository".
    s.github_retry_context();
    let (task, request) = s.session.github.unsent.remove(0);
    assert_eq!(request.path, "/github/context", "Retry sends a fresh context read");
    s.github_replied(task, Ok(host("/github/context")));
    let context = s.session.github.cache.context("/w/alpha").data.expect("the context");
    assert_ne!(blocker(&context), Some(Blocker::NotGithub), "the remote resolves after Retry");
}

#[test]
fn the_apps_poll_closes_the_overlay_of_a_closed_item_tab() {
    let mut s = on_alpha();
    s.github_tick();
    answer_all(&mut s);
    s.github_tick();
    answer_all(&mut s);
    let row = s.session.github.cache.list("/w/alpha").data.unwrap().items[0].clone();
    s.github_open_item("/w/alpha", &row);
    s.github_open_for(ITEM_MENU, &pr());
    let mut rt = rune::Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    crate::tests::polled(&mut rt);
    assert!(rt.state.overlays.is_open(ITEM_MENU));
    rt.update_if(|s, _| {
        let found = model::workspace::leaves(s.session.workspace.root()).into_iter().find_map(|leaf| {
            leaf.tabs.iter().find(|t| matches!(t, model::workspace::Tab::GithubItem { .. })).map(|t| (leaf.id.clone(), t.id().to_owned()))
        });
        let (pane, tab) = found.expect("the item tab is open");
        s.session.workspace.step(model::workspace::Event::CloseTab(pane, tab));
        true
    });
    crate::tests::polled(&mut rt);
    assert!(!rt.state.overlays.is_open(ITEM_MENU));
}

/// A button can be reached by a key or stay on screen while the server turns read-only. Each action checks for itself, so
/// nothing is sent that the server would refuse, and nothing is left looking busy.
#[test]
fn a_read_only_server_refuses_every_github_write() {
    let picker = |s: &mut State, of: PickerFor| {
        s.github_open_picker(of, Vec::new());
        s.session.github.unsent.clear();
    };
    let writes: [(&str, &str, &dyn Fn(&mut State)); 8] = [
        ("merge", "/github/merge", &|s| s.github_merge(&pr(), MergeAction::Merge { method: MergeMethod::Squash })),
        ("comment", "/github/comment", &|s| {
            s.github_item_ui(&pr()).comment.body = rune::TextEdit::new("hi");
            s.github_post_comment(&pr(), None);
        }),
        ("reply", "/github/comment", &|s| {
            s.github_item_ui(&pr()).replies.entry("T1".into()).or_default().body = rune::TextEdit::new("hi");
            s.github_post_comment(&pr(), Some("T1".into()));
        }),
        ("reopen", "/github/item-state", &|s| s.github_set_state(&pr(), model::github::ItemStateAction::Reopen, "Reopen")),
        ("assign yourself", "/github/edit-item", &|s| s.github_toggle_self(&pr(), "ann", false)),
        ("labels", "/github/edit-item", &|s| {
            picker(s, PickerFor::Labels(pr()));
            s.github_toggle_pick("bug");
            s.github_apply_picker();
        }),
        ("assignees", "/github/edit-item", &|s| {
            picker(s, PickerFor::Assignees(pr()));
            s.github_toggle_pick("ann");
            s.github_apply_picker();
        }),
        ("new label", "/github/create-label", &|s| {
            picker(s, PickerFor::Labels(pr()));
            s.session.github.picker.as_mut().unwrap().create = Some((rune::TextEdit::new("foo"), "b60205", rune::TextEdit::default()));
            s.github_create_label();
        }),
    ];
    for (name, path, write) in writes {
        let sent = |read_only: bool| {
            let mut s = on_alpha();
            s.session.github.unsent.clear();
            if read_only {
                crate::git_gate_tests::read_only(&mut s);
            }
            write(&mut s);
            let busy = {
                let item = s.github_item_ui(&pr());
                item.acting || item.busy || item.comment.posting || item.replies.values().any(|r| r.posting)
            } || s.session.github.picker.as_ref().is_some_and(|p| p.applying || p.creating);
            (s.session.github.unsent.iter().map(|(_, r)| r.path.clone()).collect::<Vec<_>>(), busy)
        };
        assert_eq!(sent(false), (vec![path.to_owned()], true), "{name} goes out to a server that takes writes");
        assert_eq!(sent(true), (Vec::new(), false), "{name} stays here on a read-only server");
    }
}
