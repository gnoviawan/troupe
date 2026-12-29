use client::http::HttpError;
use model::file_links::Probe;
use model::workspace::Tab;
use serde_json::json;

use crate::State;
use crate::tests::loaded;

const ONE: &str = "/w/alpha/.termul/worktrees/one";

/// `loaded()` with a worktree chat in alpha, a folderless chat in beta, and a quick chat.
fn state() -> State {
    let mut s = loaded();
    let chats = [
        json!({ "sessionId": "chat-w", "projectId": "p-a", "title": "w", "lastActivityAt": 0.0, "cwd": ONE }),
        json!({ "sessionId": "chat-b", "projectId": "p-b", "title": "b", "lastActivityAt": 0.0 }),
        json!({ "sessionId": "chat-a", "projectId": "p-a", "title": "a", "lastActivityAt": 0.0 }),
        json!({ "sessionId": "chat-q", "projectId": "__unassigned__", "title": "q", "lastActivityAt": 0.0, "cwd": "/home/u", "kind": "quick" }),
    ];
    s.session.chats.replace(chats.into_iter().map(|c| serde_json::from_value(c).expect("a chat")).collect());
    s
}

fn editor_tabs(s: &State) -> Vec<String> {
    model::workspace::leaves(s.session.workspace.root())
        .iter()
        .flat_map(|l| l.tabs.iter())
        .filter_map(|t| match t {
            Tab::Editor { file_path, .. } => Some(file_path.clone()),
            _ => None,
        })
        .collect()
}

fn toasts(s: &State) -> Vec<String> {
    s.toasts.visible().iter().map(|t| t.title.clone()).collect()
}

/// A link whose candidates are waiting on the host, as `open_file_link` leaves it.
fn pending(s: &mut State, session: &str, raw: &str) -> u64 {
    let (cwd, root) = s.file_link_roots(Some(session));
    let paths = model::file_links::candidates(raw, cwd.as_deref(), root.as_deref()).expect("candidates");
    let (probe, _) = Probe::start(paths);
    let request = s.session.chat.next_file_link;
    s.session.chat.next_file_link += 1;
    s.session.chat.file_links.insert(request, (raw.to_owned(), probe));
    request
}

#[test]
fn a_chat_resolves_under_its_folder_then_its_projects_root() {
    let s = state();
    assert_eq!(s.file_link_roots(Some("chat-w")), (Some(ONE.to_owned()), Some("/w/alpha".to_owned())));
}

#[test]
fn a_chat_with_no_folder_uses_its_own_project_not_the_active_one() {
    let s = state();
    assert_eq!(s.active_project().map(|p| p.id.as_str()), Some("p-a"));
    assert_eq!(s.file_link_roots(Some("chat-b")), (None, Some("/w/beta".to_owned())));
}

#[test]
fn a_quick_chat_or_no_chat_has_no_folder() {
    let mut s = state();
    assert_eq!(s.file_link_roots(Some("chat-q")), (None, None));
    assert_eq!(s.file_link_roots(None), (None, None));
    s.open_file_link(None, "src/a.rs");
    assert!(editor_tabs(&s).is_empty());
    assert_eq!(toasts(&s), ["No project or working directory found; set a project/cwd to open paths: src/a.rs"]);
}

#[test]
fn a_dotdot_escape_opens_nothing() {
    let mut s = state();
    s.open_file_link(Some("chat-w"), "../../../.ssh/config");
    assert!(editor_tabs(&s).is_empty());
    assert!(s.session.chat.file_links.is_empty(), "nothing asked of the host");
    assert_eq!(toasts(&s), ["File not found: ../../../.ssh/config"]);
}

#[test]
fn an_absolute_link_outside_the_chats_folders_opens_nothing() {
    let mut s = state();
    s.open_file_link(Some("chat-w"), "/etc/shadow");
    assert!(editor_tabs(&s).is_empty());
    assert!(s.session.chat.file_links.is_empty());
    assert_eq!(toasts(&s), ["File not found: /etc/shadow"]);
}

#[test]
fn a_link_opens_once_the_host_calls_it_a_file() {
    let mut rt = crate::tests::runtime_with(state(), (1280.0, 800.0));
    rt.update_if(|s, _| {
        let request = pending(s, "chat-a", "src/a.rs:4");
        assert!(editor_tabs(s).is_empty(), "nothing opens before the host answers");
        s.file_link_answered(request, Ok(json!({ "type": "file" })));
        assert!(s.session.chat.file_links.is_empty());
        true
    });
    rt.frame(0.016);
    assert_eq!(editor_tabs(&rt.state), ["/w/alpha/src/a.rs"]);
}

#[test]
fn a_link_with_no_server_toasts_and_opens_nothing() {
    let mut s = state();
    s.open_file_link(Some("chat-w"), "./src/a.rs");
    assert!(editor_tabs(&s).is_empty());
    assert!(s.session.chat.file_links.is_empty());
    assert_eq!(toasts(&s), ["Failed to open file from chat."]);
}

#[test]
fn a_missing_file_shows_reacts_toast() {
    let mut s = state();
    let request = pending(&mut s, "chat-b", "src/gone.rs");
    s.file_link_answered(request, Err(HttpError::Refused { status: 404, code: "NOT_FOUND".into(), message: "no such file".into() }));
    assert!(editor_tabs(&s).is_empty());
    assert_eq!(toasts(&s), ["File not found: src/gone.rs"]);
}

#[test]
fn a_folder_shows_the_folder_toast() {
    let mut s = state();
    let request = pending(&mut s, "chat-b", "src");
    s.file_link_answered(request, Ok(json!({ "type": "directory" })));
    assert!(editor_tabs(&s).is_empty());
    assert_eq!(toasts(&s), ["Path is a directory, not a file: src"]);
}

#[test]
fn a_refused_info_leaves_the_link_waiting_on_a_read() {
    let mut s = state();
    let request = pending(&mut s, "chat-b", "src/a.rs");
    s.file_link_answered(request, Err(HttpError::Refused { status: 403, code: "FORBIDDEN".into(), message: "local only".into() }));
    // With no server the read cannot go out: the toast says so, and nothing opened.
    assert!(editor_tabs(&s).is_empty());
    assert_eq!(toasts(&s), ["Failed to open file from chat."]);
}

/// A sub-agent that ran in its own checkout resolves its links there
/// (`useRecordFilePathContext`): a path in that checkout is looked up, while the parent chat's
/// folders would refuse it as outside.
#[test]
fn a_subagent_link_resolves_in_its_own_checkout() {
    let mut s = state();
    s.open_file_link(Some("chat-a"), "/w/troupe-sub/src/router.rs");
    assert_eq!(toasts(&s), ["File not found: /w/troupe-sub/src/router.rs"], "outside the chat's folders: refused");
    s.toasts = Default::default();
    s.open_file_link_in(Some("chat-a"), Some("/w/troupe-sub"), "/w/troupe-sub/src/router.rs");
    // The test has no server: a link that got as far as asking the host says so.
    assert_eq!(toasts(&s), ["Failed to open file from chat."], "inside the subagent's checkout: asked of the host");
    let tool: model::acp::types::Object = serde_json::from_value(json!({ "subagent": { "workspace": { "mode": "worktree", "path": "/w/troupe-sub" } } })).expect("a tool");
    assert_eq!(crate::subagent_panel_view::subagent_workspace(&tool), Some("/w/troupe-sub"));
    let none: model::acp::types::Object = serde_json::from_value(json!({ "subagent": { "workspace": { "mode": "shared" } } })).expect("a tool");
    assert_eq!(crate::subagent_panel_view::subagent_workspace(&none), None, "no path: the chat's folders");
}

/// Tool cards in a subagent's panel open files through the chat lens with the panel's
/// workspace (`ChatMedia::workspace`), so a path in the subagent's checkout is looked up too.
#[test]
fn a_subagent_tool_card_link_resolves_in_its_own_checkout() {
    let mut s = state();
    let hooks = crate::chat_view::hooks_in(&s, Some("chat-a"), Some("/w/troupe-sub"));
    assert_eq!(hooks.chat_media.as_ref().and_then(|m| m.workspace.as_deref()), Some("/w/troupe-sub"), "the panel's hooks carry its checkout");
    let open = crate::chat_view::lenses().open_file;
    open(&mut s, "chat-a", None, "/w/troupe-sub/src/router.rs".into());
    assert_eq!(toasts(&s), ["File not found: /w/troupe-sub/src/router.rs"], "the chat's folders refuse it");
    s.toasts = Default::default();
    open(&mut s, "chat-a", Some("/w/troupe-sub"), "/w/troupe-sub/src/router.rs".into());
    assert_eq!(toasts(&s), ["Failed to open file from chat."], "the subagent's checkout looks it up");
}

/// A relative tool-card path resolves first in the subagent's checkout when the panel has one,
/// and in the chat's own folder (then its project root) when it has none.
#[test]
fn a_relative_link_resolves_in_the_subagent_checkout_else_the_chats_folders() {
    let s = state();
    let first = |roots: (Option<String>, Option<String>)| {
        model::file_links::candidates("src/router.rs", roots.0.as_deref(), roots.1.as_deref()).expect("candidates").first().cloned()
    };
    assert_eq!(first(s.link_roots(Some("chat-w"), Some("/w/troupe-sub"))).as_deref(), Some("/w/troupe-sub/src/router.rs"));
    assert_eq!(first(s.link_roots(Some("chat-w"), None)).as_deref(), Some(format!("{ONE}/src/router.rs").as_str()), "no workspace: the chat's folder");
}

/// A link to `raw` in a reply that the host calls a file, and what the editor then waits to show.
fn waiting_line(s: &mut State, raw: &str) -> Option<usize> {
    let request = pending(s, "chat-a", raw);
    s.file_link_answered(request, Ok(json!({ "type": "file" })));
    let path = format!("/w/alpha/{}", model::file_links::extract_candidate(raw));
    s.session.editors.lines.get(&path).copied()
}

#[test]
fn a_link_that_cites_a_line_opens_there() {
    let mut s = state();
    s.session.host = Some(crate::host::Host::quiet());
    s.session.workspace.ready = true;
    assert_eq!(waiting_line(&mut s, "src/a.rs:4"), Some(4));
    assert_eq!(waiting_line(&mut s, "src/b.rs#L12-L20"), Some(12));
    assert_eq!(waiting_line(&mut s, "src/c.rs"), None, "it opens where it was left");
    assert_eq!(waiting_line(&mut s, "logo.png:4"), None, "a picture has no lines");
    for (raw, path) in [("README.md:9", "/w/alpha/README.md"), ("logo.svg:9", "/w/alpha/logo.svg")] {
        assert_eq!(waiting_line(&mut s, raw), Some(9));
        assert!(!s.session.editors.previewing(path), "the source has the line");
        let file = s.session.workspace.files.get(path).expect("a file");
        assert_eq!(file.view_mode, model::persistence::ViewMode::Code, "after a restart too");
    }
}

#[test]
fn a_file_link_that_is_answered_late_does_not_close_a_newer_quick_chat() {
    let mut s = state();
    s.session.workspace.ready = true;
    let request = pending(&mut s, "chat-a", "src/a.rs:4");
    s.open_chat("chat-q");
    let quick = s.new_chat.quick.clone();
    assert!(quick.is_some());
    s.file_link_answered(request, Ok(json!({ "type": "file" })));
    assert_eq!(s.new_chat.quick, quick);
    assert!(editor_tabs(&s).is_empty());
}
