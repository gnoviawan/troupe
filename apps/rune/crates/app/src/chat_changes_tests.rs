//! A chat's Changes segment and its transcript selection, wired: the segment lists what the
//! chat's tool calls changed and git still holds, the panel discards through the git driver,
//! and "Add to context" (or Ctrl+L) puts the selection into the chat's composer.

use rune::Runtime;
use serde_json::json;

use crate::State;
use crate::composer::Host;
use crate::composer_accounts_tests::{claude_chat, settle};
use crate::tests::{present, tap};
use model::git::{DiffStat, FileDiffStat, StatusDetail};
use ui::composer::{Context, Pill};

const CHAT: &str = "chat-1";
const KEY: &str = "chat-changes-chat-1";

fn tool(id: &str, path: &str) -> model::acp::types::Object {
    json!({ "toolCallId": id, "kind": "edit", "status": "completed", "locations": [{ "path": path }],
        "content": [{ "type": "diff", "path": path, "oldText": "a\n", "newText": "b\nc\n" }] })
    .as_object()
    .cloned()
    .unwrap()
}

/// The chat in `/work` edited `src/a.rs` and `b.rs`; git holds both and one the user changed.
fn changed_chat() -> Runtime<State> {
    let mut rt = claude_chat();
    rt.update_if(|s, _| {
        let session = s.session.chat.acp.sessions.get_mut(CHAT).expect("the chat");
        session.rest.insert("cwd".into(), json!("/work"));
        session.rest.insert("projectId".into(), json!("p-a"));
        s.session.chat.acp.tool_calls.insert(CHAT.into(), vec![tool("t1", "src/a.rs"), tool("t2", "/work/b.rs")]);
        let message = json!({ "id": "m1", "role": "agent", "streaming": false, "timestamp": 1.0, "seq": 1.0,
            "blocks": [{ "type": "text", "text": "I changed two files for you." }] });
        s.session.chat.acp.messages.insert(CHAT.into(), vec![serde_json::from_value(message).unwrap()]);
        s.session.chat.loaded.insert(CHAT.into());
        let key = model::workspace::normalize_path("/work");
        let detail = |path: &str| StatusDetail { path: path.into(), status: "modified".into(), staged: false };
        s.session.git.cache.statuses.insert(key.clone(), vec![detail("src/a.rs"), detail("b.rs"), detail("mine.rs")]);
        let file = |path: &str, added| FileDiffStat { path: path.into(), added, removed: 1 };
        let files = Some(vec![file("src/a.rs", 3), file("b.rs", 1), file("mine.rs", 9)]);
        s.session.git.cache.diff_stats.insert(key, DiffStat { added: 13, removed: 3, files, root: Some("/work".into()) });
        s.session.git.cache.bump_status_revision();
        true
    });
    settle(&mut rt);
    rt
}

fn segment_label(rt: &Runtime<State>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(&format!("{KEY}-segment"))).and_then(|e| e.label)
}

#[test]
fn the_segment_lists_only_the_files_the_chat_changed() {
    let mut rt = changed_chat();
    assert_eq!(segment_label(&rt).as_deref(), Some("Changes: 2 changed files, new changes"));
    tap(&mut rt, &format!("{KEY}-segment"));
    assert_eq!(rt.state.session.chat.changes.open.as_deref(), Some(CHAT));
    assert!(present(&rt, &format!("{KEY}-row-/work/src/a.rs")));
    assert!(present(&rt, &format!("{KEY}-row-/work/b.rs")));
    assert!(!present(&rt, &format!("{KEY}-row-/work/mine.rs")), "the user's own change is not the chat's");
    assert_eq!(segment_label(&rt).as_deref(), Some("Changes: 2 changed files"), "opening the list counts as seen");
    tap(&mut rt, &format!("{KEY}-row-/work/src/a.rs"));
    assert_eq!(rt.state.session.chat.changes.open, None, "a row closes the panel to open its file");
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements().iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no {key}")).rect
}

#[test]
fn the_rail_sits_at_the_chats_top_right_and_opens_its_panel_to_the_left() {
    let mut rt = changed_chat();
    let [cx, cy, cw, _] = rect(&rt, &format!("chat-status-{CHAT}"));
    let [rx, ry, rw, _] = rect(&rt, &format!("chat-status-rail-{CHAT}"));
    assert_eq!((cx + cw - (rx + rw), ry - cy), (12.0, 12.0), "12 points in from the chat's top right (`right-3 top-3`)");
    tap(&mut rt, &format!("{KEY}-segment"));
    let [sx, sy, _, _] = rect(&rt, &format!("{KEY}-popover-trigger"));
    let [px, py, pw, _] = rect(&rt, &format!("{KEY}-popover-content"));
    assert!(px + pw <= sx, "the panel opens to the segment's left");
    assert_eq!(py, sy, "aligned to the segment's top");
}

#[test]
fn discard_all_runs_on_the_git_driver_with_repository_paths() {
    let mut rt = changed_chat();
    tap(&mut rt, &format!("{KEY}-segment"));
    rt.state.session.git.unsent.clear();
    tap(&mut rt, &format!("{KEY}-discard-all"));
    tap(&mut rt, &format!("{KEY}-discard-confirm"));
    assert_eq!(rt.state.session.chat.changes.phase(CHAT), ui::chat::changes::Phase::Running);
    let bodies: Vec<serde_json::Value> =
        rt.state.session.git.unsent.iter().filter(|(_, r)| r.path == "/git/discard").filter_map(|(_, r)| r.body.clone()).collect();
    let paths: Vec<&str> = bodies.iter().filter_map(|b| b["filePath"].as_str().or(b["path"].as_str())).collect();
    assert!(!bodies.is_empty(), "a discard write goes out");
    assert!(paths.iter().all(|p| !p.starts_with('/')), "relative to the repository root: {paths:?}");
    while let Some((task, _)) = rt.state.session.git.unsent.first().cloned() {
        rt.state.session.git.unsent.remove(0);
        rt.state.git_replied(task, Ok(serde_json::Value::Null));
    }
    assert_eq!(rt.state.session.chat.changes.phase(CHAT), ui::chat::changes::Phase::Idle);
}

#[test]
fn the_visible_chat_reads_its_folder_and_again_after_its_tools_change() {
    let mut rt = changed_chat();
    rt.state.session.status = client::link::Status::Live;
    rt.state.session.git.unsent.clear();
    rt.state.chat_changes_tick();
    let routes: Vec<String> = rt.state.session.git.unsent.drain(..).map(|(_, r)| r.path).collect();
    assert!(routes.iter().any(|p| p == "/git/status"), "{routes:?}");
    rt.state.chat_changes_tick();
    assert!(rt.state.session.git.unsent.is_empty(), "nothing changed: no second read");
    rt.state.session.chat.acp.tool_calls.get_mut(CHAT).unwrap().push(tool("t3", "c.rs"));
    let (_, due) = rt.state.chat_changes_tick();
    let due = due.expect("a debounced read");
    assert!(rt.state.session.git.unsent.is_empty());
    rt.state.now = due;
    rt.state.chat_changes_tick();
    assert!(rt.state.session.git.unsent.iter().any(|(_, r)| r.path == "/git/status"));
}

fn select(rt: &mut Runtime<State>, text: &str) {
    let context = Context { text: text.into(), language: Some("rust".into()) };
    rt.update_if(|s, _| {
        s.transcript_selected(CHAT, Some(ui::chat::Selected { context: context.clone(), dragging: false, source: None }));
        true
    });
    settle(rt);
}

fn contexts(s: &State) -> Vec<Pill> {
    let Some(draft) = s.draft(&Host::Chat(CHAT.into())) else { return Vec::new() };
    ui::composer::field::doc_of(&draft.edit).pills().filter(|p| matches!(p, Pill::Context { .. })).cloned().collect()
}

#[test]
fn ctrl_l_adds_the_selection_to_the_chats_composer() {
    let mut rt = changed_chat();
    select(&mut rt, "fn main() {}");
    assert!(rt.state.can_add_selection(None));
    let mac = rt.state.shortcuts.platform.mac;
    let mods = if mac { rune::Mods { cmd: true, ..rune::Mods::default() } } else { rune::Mods { ctrl: true, cmd: true, ..rune::Mods::default() } };
    rt.update_if(|s, tx| crate::keys::on_key(s, &rune::KeyEvent { key: rune::Key::Command('l'), mods }, tx));
    assert_eq!(contexts(&rt.state), [Pill::Context { text: "fn main() {}".into(), language: Some("rust".into()) }]);
    assert!(rt.state.session.chat.selection.held.is_none());
}

#[test]
fn a_cleared_selection_is_dropped_unless_the_pointer_is_on_the_button() {
    let mut rt = changed_chat();
    select(&mut rt, "one");
    rt.state.transcript_selected(CHAT, None);
    assert!(rt.state.session.chat.selection.held.is_none());
    select(&mut rt, "two");
    rt.state.selection_button_hover(true);
    rt.state.transcript_selected(CHAT, None);
    assert!(rt.state.session.chat.selection.held.as_ref().is_some_and(|h| h.cleared), "the press on the button keeps it");
    assert!(!rt.state.can_add_selection(None), "the shortcut needs a live selection");
    rt.state.selection_button_hover(false);
    assert!(rt.state.session.chat.selection.held.is_none(), "leaving the button lets it go");
}

fn ctrl_l(rt: &mut Runtime<State>) -> bool {
    let mac = rt.state.shortcuts.platform.mac;
    let mods = if mac { rune::Mods { cmd: true, ..rune::Mods::default() } } else { rune::Mods { ctrl: true, cmd: true, ..rune::Mods::default() } };
    let mut handled = false;
    rt.update_if(|s, tx| {
        handled = crate::keys::on_key(s, &rune::KeyEvent { key: rune::Key::Command('l'), mods }, tx);
        handled
    });
    handled
}

#[test]
fn switching_to_another_chat_lets_the_selection_go() {
    let mut rt = changed_chat();
    select(&mut rt, "from chat one");
    assert!(rt.state.session.chat.selection.held.is_some());
    rt.update_if(|s, _| {
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-2".into(), None));
        true
    });
    settle(&mut rt);
    assert_ne!(crate::view::active_chat_session(&rt.state).as_deref(), Some(CHAT), "chat-2 shows now");
    rt.state.chat_changes_tick();
    assert!(rt.state.session.chat.selection.held.is_none(), "the hidden chat's selection is let go");
    assert!(!ctrl_l(&mut rt), "Ctrl+L passes on: nothing is swallowed");
    assert!(contexts(&rt.state).is_empty(), "nothing lands in the hidden chat's draft");
}

#[test]
fn the_shortcut_only_reads_the_transcript_or_its_composer_focus() {
    let mut rt = changed_chat();
    select(&mut rt, "quoted");
    let field = format!("{}-field", Host::Chat(CHAT.into()).key());
    assert!(rt.state.can_add_selection(None));
    assert!(rt.state.can_add_selection(Some(&field)), "the chat's own composer");
    assert!(rt.state.can_add_selection(Some("chat-scroll-chat-1")), "its transcript");
    assert!(!rt.state.can_add_selection(Some("editor-pane-1")), "an editor keeps its Ctrl+L");
    assert!(!rt.state.can_add_selection(Some("composer-chat-other-field")), "another chat's composer");
    assert!(!rt.state.can_add_selection(Some("tool-strip-changes")), "the tool strip is not the transcript");
}

#[test]
fn open_in_git_opens_the_git_tab_of_the_chats_own_folder() {
    let mut rt = changed_chat();
    rt.state.open_git_changes(CHAT, false);
    assert_eq!(rt.state.git_tab_cwds(), ["/work"]);
    // The Git tab on the chat's folder is its pane's active tab now: that counts as looking.
    assert!(rt.state.git_view_shows("/work"));
    assert!(!rt.state.git_view_shows("/elsewhere"));
    rt.state.open_git_changes(CHAT, false);
    assert_eq!(rt.state.git_tab_cwds(), ["/work"], "a second press reuses the tab");
}

#[test]
fn the_view_is_rebuilt_only_when_its_inputs_change() {
    let mut rt = changed_chat();
    let first = rt.state.chat_changes(CHAT).expect("a view");
    let again = rt.state.chat_changes(CHAT).expect("a view");
    assert!(std::rc::Rc::ptr_eq(&first, &again), "a frame with nothing new reuses it");
    rt.state.session.git.cache.bump_status_revision();
    let after = rt.state.chat_changes(CHAT).expect("a view");
    assert!(!std::rc::Rc::ptr_eq(&first, &after), "a git store change rebuilds it");
    assert_eq!(*first, *after);
}

#[test]
fn a_closed_chat_gives_back_its_diff_stat_watch() {
    let mut rt = changed_chat();
    rt.state.session.status = client::link::Status::Live;
    rt.state.chat_changes_tick();
    assert_eq!(rt.state.session.chat.changes.watched.get(CHAT).map(String::as_str), Some("/work"));
    rt.state.session.chat.acp.sessions.get_mut(CHAT).unwrap().status = model::acp::types::SessionStatus::Closed;
    rt.state.chat_changes_tick();
    assert!(rt.state.session.chat.changes.watched.is_empty());
}

#[test]
fn discard_is_for_git_folders_only_and_ends_its_own_chats_phase() {
    let mut rt = changed_chat();
    // Outside git (status failed before any read) the rows are session edits: no discard.
    rt.update_if(|s, _| {
        s.session.git.cache.statuses.clear();
        s.session.git.cache.diff_stats.clear();
        let errors = model::git::Errors { status: Some("not a git repository".into()), ..model::git::Errors::default() };
        s.session.git.cache.errors.insert(model::workspace::normalize_path("/work"), errors);
        s.session.git.cache.bump_status_revision();
        true
    });
    let view = rt.state.chat_changes(CHAT).expect("a view");
    assert_eq!(view.changes.source, model::acp::changed_files::Source::Session);
    assert!(!view.changes.files.is_empty());
    rt.state.session.git.unsent.clear();
    rt.state.discard_chat_changes(CHAT);
    assert!(rt.state.session.git.unsent.is_empty(), "session rows are not discarded");
    // A late result for another chat leaves this chat's panel alone.
    rt.state.session.chat.changes.phases.insert(CHAT.into(), ui::chat::changes::Phase::Confirm);
    rt.state.chat_discard_settled("chat-2".into(), "/w2".into(), "/w2".into(), Some("boom".into()));
    assert_eq!(rt.state.session.chat.changes.phase(CHAT), ui::chat::changes::Phase::Confirm);
    assert!(!rt.state.session.chat.changes.errors.contains_key(CHAT));
}

#[test]
fn open_in_git_on_the_phone_shows_the_chats_own_folder() {
    let mut rt = changed_chat();
    rt.state.open_git_changes(CHAT, true);
    assert!(rt.state.overlays.is_open(crate::git::GIT_SHEET));
    assert_eq!(rt.state.git_sheet_cwd().as_deref(), Some("/work"), "the sheet is on the chat's folder");
    assert!(rt.state.git_other_cwds().contains(&"/work".to_owned()) || rt.state.git_cwd().as_deref() == Some("/work"), "the sheet's folder is read");
    assert!(rt.state.git_view_shows("/work"), "the open sheet counts as looking");
    assert!(!rt.state.git_view_shows("/elsewhere"));
    rt.state.close(crate::git::GIT_SHEET);
    rt.state.session.status = client::link::Status::Live;
    rt.state.git_tick();
    assert!(rt.state.session.git.sheet.is_none(), "a closed sheet forgets its folder");
}

#[test]
fn the_changes_skeleton_waits_400_ms_into_the_first_read() {
    let mut rt = changed_chat();
    rt.state.session.status = client::link::Status::Live;
    let key = model::workspace::normalize_path("/work");
    rt.state.session.git.cache.statuses.remove(&key);
    rt.state.session.git.cache.diff_stats.remove(&key);
    rt.state.session.git.cache.bump_status_revision();
    assert!(rt.state.chat_changes(CHAT).expect("a view").first_read);
    rt.state.now = 10.0;
    let (_, due) = rt.state.chat_changes_tick();
    let due = due.expect("a wake for the skeleton");
    assert!((due - 10.4).abs() < 1e-9, "due {due}");
    assert!(!rt.state.changes_skeleton_shown(CHAT), "no skeleton before 400 ms");
    rt.state.now = 10.39;
    rt.state.chat_changes_tick();
    assert!(!rt.state.changes_skeleton_shown(CHAT));
    rt.state.now = 10.4;
    rt.state.chat_changes_tick();
    assert!(rt.state.changes_skeleton_shown(CHAT), "the skeleton shows after 400 ms");
}

#[test]
fn save_to_notes_keeps_the_excerpt_and_its_source_and_shows_the_notes_panel() {
    let mut rt = changed_chat();
    let source = ui::chat::SelectionSource { message_id: "m1".into(), sender: "agent".into(), label: "Agent".into(), turn_id: None };
    let context = Context { text: "two files".into(), language: None };
    rt.update_if(|s, _| {
        // The layout record has loaded, so the panel switch is kept.
        s.layout.status = model::shell_layout::Status::Ready;
        s.transcript_selected(CHAT, Some(ui::chat::Selected { context: context.clone(), dragging: false, source: Some(source.clone()) }));
        true
    });
    settle(&mut rt);
    assert!(rt.update_if(|s, tx| s.save_selection_note(tx)));
    let notes = rt.state.notes_of(CHAT).to_vec();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].excerpt.as_deref(), Some("two files"));
    assert_eq!(notes[0].source_message_id.as_deref(), Some("m1"));
    assert_eq!(notes[0].source_author.as_deref(), Some("Agent"));
    assert!(rt.state.session.chat.selection.held.is_none());
    let layout = &rt.state.layout.record;
    assert_eq!(layout.last_column_tab_by_project.get("p-a"), Some(&model::shell_layout::Tab::Notes));
    assert!(layout.side_panel_visible, "the desktop shell opens the Notes panel");
    settle(&mut rt);
    assert!(present(&rt, &format!("note-rail-dot-{}", notes[0].id)), "a live excerpt gets a minimap dot");
}

#[test]
fn a_checklist_item_toggles_in_the_note_body() {
    let mut rt = changed_chat();
    rt.update_if(|s, _| {
        *s.session.chat.notes.draft_mut(CHAT) = rune::TextEdit::new("todo\n- [ ] ship it");
        s.submit_note(CHAT);
        true
    });
    let id = rt.state.notes_of(CHAT)[0].id.clone();
    rt.update_if(|s, _| {
        s.note_toggle_item(CHAT, &id, 1);
        true
    });
    assert_eq!(rt.state.notes_of(CHAT)[0].comment, "todo\n- [x] ship it");
    rt.update_if(|s, _| {
        s.note_toggle_item(CHAT, &id, 0);
        true
    });
    assert_eq!(rt.state.notes_of(CHAT)[0].comment, "todo\n- [x] ship it", "a prose line is left alone");
}

/// The reads sent since the last call; writes stay queued.
fn reads(s: &mut State) -> Vec<String> {
    let (writes, reads) = std::mem::take(&mut s.session.git.unsent).into_iter().partition(|(_, r)| r.path == "/git/discard");
    s.session.git.unsent = writes;
    reads.into_iter().map(|(_, r)| r.path).collect()
}

/// `useGitChangedFiles` reads through the git status store, which holds reads while a write
/// runs: a turn ending during Unstage all reads the chat's folder once the write settles.
#[test]
fn the_chats_folder_read_waits_for_a_git_write_to_settle() {
    let mut rt = changed_chat();
    rt.state.session.status = client::link::Status::Live;
    rt.state.session.git.unsent.clear();
    rt.state.session.git.mutating = true;
    rt.state.chat_changes_tick();
    assert_eq!(reads(&mut rt.state), Vec::<String>::new(), "no first read during the write");
    rt.state.session.git.mutating = false;
    rt.state.chat_changes_tick();
    assert!(reads(&mut rt.state).iter().any(|p| p == "/git/status"));
    // The debounced read after the turn's tools change waits as well.
    rt.state.session.chat.acp.tool_calls.get_mut(CHAT).unwrap().push(tool("t3", "c.rs"));
    let (_, due) = rt.state.chat_changes_tick();
    rt.state.now = due.expect("a debounced read");
    rt.state.session.git.mutating = true;
    rt.state.chat_changes_tick();
    assert_eq!(reads(&mut rt.state), Vec::<String>::new(), "no debounced read during the write");
    rt.state.session.git.mutating = false;
    rt.state.chat_changes_tick();
    assert!(reads(&mut rt.state).iter().any(|p| p == "/git/status"));
}

/// Discard all is a git write like the panel's: it marks one running until it settles, so
/// no read slips in between its files, and it waits for another write to end first.
#[test]
fn discard_all_marks_a_git_write_until_it_settles() {
    let mut rt = changed_chat();
    rt.state.session.status = client::link::Status::Live;
    rt.state.chat_changes_tick();
    rt.state.session.git.unsent.clear();
    // A write on the chat's own repository holds it.
    rt.state.session.git.mutating = true;
    rt.state.session.git.busy_roots.insert(model::workspace::normalize_path("/work"));
    rt.state.discard_chat_changes(CHAT);
    assert!(rt.state.session.git.unsent.is_empty(), "no discard while another write runs");
    rt.state.session.git.mutating = false;
    rt.state.session.git.busy_roots.clear();
    rt.state.discard_chat_changes(CHAT);
    assert!(rt.state.session.git.mutating, "the discard marks a write as running");
    rt.state.session.chat.acp.tool_calls.get_mut(CHAT).unwrap().push(tool("t3", "c.rs"));
    let (_, due) = rt.state.chat_changes_tick();
    rt.state.now = due.expect("a debounced read");
    rt.state.chat_changes_tick();
    assert_eq!(reads(&mut rt.state), Vec::<String>::new(), "no read during the discard");
    let discards: Vec<_> = rt.state.session.git.unsent.drain(..).collect();
    assert!(!discards.is_empty(), "a discard write goes out");
    for (task, _) in discards {
        rt.state.git_replied(task, Ok(serde_json::Value::Null));
    }
    while let Some((task, _)) = rt.state.session.git.unsent.first().cloned() {
        rt.state.session.git.unsent.remove(0);
        rt.state.git_replied(task, Ok(serde_json::Value::Null));
    }
    assert!(!rt.state.session.git.mutating, "the settle clears it");
    assert_eq!(rt.state.session.chat.changes.phase(CHAT), ui::chat::changes::Phase::Idle);
}

/// A git write in flight holds the rail's Discard all with the reason (issue #2728): the click
/// cannot land on the driver's silent refusal, and the ask opens once the write settles.
#[test]
fn a_git_write_holds_the_chats_discard_all_with_a_reason() {
    let mut rt = changed_chat();
    tap(&mut rt, &format!("{KEY}-segment"));
    let all = format!("{KEY}-discard-all");
    assert!(present(&rt, &all), "the panel offers Discard all");
    rt.update_if(|s, _| {
        s.session.git.mutating = true;
        s.session.git.busy_roots.insert(model::workspace::normalize_path("/work"));
        true
    });
    rt.frame(0.016);
    rt.frame(0.016);
    let button = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(all.as_str()) && !e.exiting)
        .expect("the discard button");
    assert_eq!(button.help.as_deref(), Some("Wait for the Git write to finish"));
    tap(&mut rt, &all);
    assert_eq!(rt.state.session.chat.changes.phase(CHAT), ui::chat::changes::Phase::Idle, "the click opens no confirm");
    rt.update_if(|s, _| {
        s.session.git.mutating = false;
        s.session.git.busy_roots.clear();
        true
    });
    rt.frame(0.016);
    rt.frame(0.016);
    tap(&mut rt, &all);
    assert_eq!(rt.state.session.chat.changes.phase(CHAT), ui::chat::changes::Phase::Confirm, "the write settles and the ask opens");
}

/// A write in another project's folder is another repository's business: Rune's "Wait for the
/// Git write to finish" reason must not appear for this chat (#2751).
#[test]
fn a_git_write_in_another_repo_leaves_the_chats_discard_alone() {
    let mut rt = changed_chat();
    tap(&mut rt, &format!("{KEY}-segment"));
    let all = format!("{KEY}-discard-all");
    rt.update_if(|s, _| {
        s.session.git.mutating = true;
        s.session.git.busy_roots.insert(model::workspace::normalize_path("/elsewhere"));
        true
    });
    rt.frame(0.016);
    rt.frame(0.016);
    let button = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(all.as_str()) && !e.exiting)
        .expect("the discard button");
    assert_eq!(button.help, None, "no Rune-only reason for another repository's write");
    tap(&mut rt, &all);
    assert_eq!(
        rt.state.session.chat.changes.phase(CHAT),
        ui::chat::changes::Phase::Confirm,
        "the ask opens although another repository is writing"
    );
}
