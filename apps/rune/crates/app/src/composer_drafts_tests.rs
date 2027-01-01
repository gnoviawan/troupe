//! `use-composer-draft.test.ts`, `AgentLauncher`'s launch draft and `handlePaste`'s files,
//! against the app: a draft read once on screen, written after a pause, deleted when emptied,
//! not saved after a message Edit, and copied files attached as a drop.

use std::path::PathBuf;

use client::ws::{Command, Output};
use rune::ClipboardContent;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::composer::Attachment;
use ui::composer::field;

use crate::State;
use crate::composer::Host;
use crate::composer_attach::{Arrival, ReadFile, capture_paste_host};
use crate::composer_drafts::{DEBOUNCE, READ_RETRY, chat_draft_key, launch_draft_key};
use crate::tests::loaded;

fn chat() -> (State, Host) {
    let mut s = loaded();
    s.install_new_chat("chat-1", "agent-1");
    s.session.chat.acp.agents.insert(
        "agent-1".into(),
        json!({ "capabilities": { "promptCapabilities": { "image": true, "embeddedContext": true } } }),
    );
    (s, Host::Chat("chat-1".into()))
}

/// `host`'s composer drawn on screen this frame.
fn show(s: &State, host: &Host) {
    s.session.composer.attach.shown.borrow_mut().push(host.clone());
}

/// The draft store calls of `kind` sent so far: (call number, device key, value). Other
/// store keys (the shell layout) are left out.
fn calls(s: &State, kind: WsRequestType) -> Vec<(u64, String, Value)> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind: got, payload, .. } if *got == kind => Some((
                *call,
                payload.get("key").and_then(Value::as_str).unwrap_or_default().to_owned(),
                payload.get("value").cloned().map(model::persistence::unwrap_stored).unwrap_or(Value::Null),
            )),
            _ => None,
        })
        .filter(|(_, key, _)| key.contains("chat-draft/") || key.contains("last-launch-draft/"))
        .collect()
}

fn text(s: &State, host: &Host) -> String {
    s.draft(host).map(|d| field::doc_of(&d.edit).display_text()).unwrap_or_default()
}

fn type_text(s: &mut State, host: &Host, typed: &str) {
    s.draft_mut(host).edit.insert(typed);
    s.composer_changed(host);
}

/// Answers the one draft read with `value` (`None`: nothing stored).
fn answer_read(s: &mut State, value: Option<&str>) {
    let reads = calls(s, WsRequestType::StoreRead);
    let (call, _, _) = reads.last().cloned().expect("a draft read");
    let result = value.map(|v| json!({ "revision": 3, "value": model::persistence::stored(json!(v)) }));
    s.apply(Output::Reply { call, result: Ok(result) });
}

fn chat_key(s: &State, host: &Host) -> String {
    let project = s.project_of(host).expect("chat-1 has a project");
    s.device_key(&chat_draft_key(&project, "chat-1"))
}

#[test]
fn keys_match_react_persistence_keys() {
    assert_eq!(chat_draft_key("p1", "s1"), "chat-draft/p1/s1");
    assert_eq!(launch_draft_key("p1"), "last-launch-draft/p1");
    assert_eq!(
        launch_draft_key(crate::new_chat::QUICK),
        "last-launch-draft/__unassigned__",
        "the quick launcher's place files under the unassigned project"
    );
}

/// A quick chat right after its launch: no project yet, from the host's list or the launch.
fn quick_chat() -> (State, Host) {
    let mut s = loaded();
    let launch = crate::launch::Launch {
        project_id: crate::new_chat::QUICK.into(),
        config_id: "cfg".into(),
        cwd: String::new(),
        send: ui::composer::Send::Text { text: String::new() },
        pane: None,
        spawn: Value::Null,
        worktree_progress: None,
        worktree: None,
        handoff: None,
        replaces: None,
        saved: None,
    };
    assert!(launch.quick());
    s.install_launched_chat("quick-1", "agent-1", &launch);
    (s, Host::Chat("quick-1".into()))
}

#[test]
fn a_quick_chat_saves_its_draft_under_the_unassigned_project_at_once() {
    let (mut s, host) = quick_chat();
    assert_eq!(s.project_of(&host), None, "a quick launch installs no project");
    show(&s, &host);
    s.composer_drafts_tick();
    let key = s.device_key("chat-draft/__unassigned__/quick-1");
    let reads: Vec<String> = calls(&s, WsRequestType::StoreRead).into_iter().map(|(_, k, _)| k).collect();
    assert_eq!(reads, [key.clone()], "read under React's `chat-draft/__unassigned__/<session>`");
    answer_read(&mut s, None);
    type_text(&mut s, &host, "quick draft");
    s.composer_drafts_tick();
    s.now = DEBOUNCE + 1.0;
    s.composer_drafts_tick();
    let writes: Vec<(String, Value)> = calls(&s, WsRequestType::StoreWrite).into_iter().map(|(_, k, v)| (k, v)).collect();
    assert_eq!(writes, [(key, json!("quick draft"))], "the quick chat's draft is saved");
}

#[test]
fn a_shown_chat_reads_its_saved_draft_once_and_restores_it_with_its_pills() {
    let (mut s, host) = chat();
    s.composer_drafts_tick();
    assert!(calls(&s, WsRequestType::StoreRead).iter().all(|(_, k, _)| !k.contains("chat-draft/")), "a hidden composer reads nothing");
    show(&s, &host);
    s.composer_drafts_tick();
    s.composer_drafts_tick();
    let reads: Vec<String> = calls(&s, WsRequestType::StoreRead).into_iter().map(|(_, k, _)| k).filter(|k| k.contains("chat-draft/")).collect();
    assert_eq!(reads, [chat_key(&s, &host)], "one read, of this device's chat-draft key");

    let saved = "fix @README.md please";
    answer_read(&mut s, Some(saved));
    assert_eq!(text(&s, &host), saved, "the saved draft is back after a reload");
    let end = s.draft(&host).expect("draft").edit.text.len();
    assert_eq!(s.draft(&host).expect("draft").edit.range(), (end, end), "the caret sits at its end");
    s.now = 5.0;
    assert_eq!(s.composer_drafts_tick(), None, "a restored draft is not written back");
    assert!(calls(&s, WsRequestType::StoreWrite).is_empty());
}

#[test]
fn a_change_is_written_after_a_pause_and_an_emptied_draft_is_deleted_at_once() {
    let (mut s, host) = chat();
    show(&s, &host);
    s.composer_drafts_tick();
    answer_read(&mut s, None);
    let key = chat_key(&s, &host);

    type_text(&mut s, &host, "hel");
    assert_eq!(s.composer_drafts_tick(), Some(DEBOUNCE), "the write waits 400 ms");
    s.now = 0.3;
    type_text(&mut s, &host, "lo");
    assert_eq!(s.composer_drafts_tick(), Some(0.3 + DEBOUNCE), "typing again restarts the pause");
    s.now = 0.6;
    s.composer_drafts_tick();
    assert!(calls(&s, WsRequestType::StoreWrite).is_empty(), "nothing while typing continues");
    s.now = 0.7;
    assert_eq!(s.composer_drafts_tick(), None);
    let writes: Vec<(String, Value)> = calls(&s, WsRequestType::StoreWrite).into_iter().map(|(_, k, v)| (k, v)).collect();
    assert_eq!(writes, [(key.clone(), json!("hello"))]);
    answer_write(&mut s, WsRequestType::StoreWrite, Ok(None));

    s.draft_mut(&host).edit.clear();
    s.composer_changed(&host);
    s.composer_drafts_tick();
    let deletes: Vec<String> = calls(&s, WsRequestType::StoreDelete).into_iter().map(|(_, k, _)| k).collect();
    assert_eq!(deletes, [key], "a cleared or sent draft deletes its key without waiting");
    s.now = 9.0;
    s.composer_drafts_tick();
    assert_eq!(calls(&s, WsRequestType::StoreDelete).len(), 1, "and only once");
}

#[test]
fn nothing_is_written_before_the_read_lands_and_text_typed_meanwhile_stays() {
    let (mut s, host) = chat();
    show(&s, &host);
    s.composer_drafts_tick();
    type_text(&mut s, &host, "typed first");
    s.now = 2.0;
    s.composer_drafts_tick();
    assert!(calls(&s, WsRequestType::StoreWrite).is_empty(), "the read gates every write");
    answer_read(&mut s, Some("older draft"));
    assert_eq!(text(&s, &host), "typed first", "the stored copy never replaces typed text");
    s.composer_drafts_tick();
    s.now = 3.0;
    s.composer_drafts_tick();
    let writes: Vec<Value> = calls(&s, WsRequestType::StoreWrite).into_iter().map(|(_, _, v)| v).collect();
    assert_eq!(writes, [json!("typed first")], "the typed text replaces the stored copy");
}

#[test]
fn words_added_to_a_draft_that_was_never_read_go_under_the_saved_one() {
    let (mut s, host) = chat();
    s.composer_words_add(&host, "my version");
    s.composer_drafts_tick();
    assert_eq!(calls(&s, WsRequestType::StoreRead).len(), 1, "it is read, on screen or not");
    answer_read(&mut s, Some("older draft"));
    assert_eq!(text(&s, &host), "older draft\n\nmy version");
    s.composer_words_add(&host, "one more");
    assert_eq!(text(&s, &host), "older draft\n\nmy version\n\none more");
}

#[test]
fn a_failed_read_is_asked_again_after_a_pause_and_gates_writes_meanwhile() {
    for code in [crate::sync::CLOSED, "STORE_READ_FAILED"] {
        let (mut s, host) = chat();
        show(&s, &host);
        s.composer_drafts_tick();
        let (call, _, _) = calls(&s, WsRequestType::StoreRead).last().cloned().expect("a read");
        s.apply(Output::Reply { call, result: Err(WsError { code: code.into(), message: String::new(), details: None }) });
        type_text(&mut s, &host, "typed");
        assert_eq!(s.composer_drafts_tick(), Some(READ_RETRY), "{code}: the retry waits");
        s.now = 1.0;
        s.composer_drafts_tick();
        assert_eq!(calls(&s, WsRequestType::StoreRead).len(), 1, "{code}: not before the pause");
        assert!(calls(&s, WsRequestType::StoreWrite).is_empty(), "{code}: an unread key is never written over");
        s.now = READ_RETRY;
        s.composer_drafts_tick();
        assert_eq!(calls(&s, WsRequestType::StoreRead).len(), 2, "{code}: the read is asked again");
    }
}

#[test]
fn the_launcher_saves_under_its_projects_last_launch_draft() {
    let mut s = loaded();
    let host = Host::Launcher("alpha".into());
    show(&s, &host);
    s.composer_drafts_tick();
    let key = s.device_key("last-launch-draft/alpha");
    assert!(calls(&s, WsRequestType::StoreRead).iter().any(|(_, k, _)| *k == key));
    answer_read(&mut s, Some("draft the plan"));
    assert_eq!(text(&s, &host), "draft the plan", "the launcher's prompt survives a reload");
    s.draft_mut(&host).edit.insert(" now");
    s.composer_drafts_tick();
    s.now = 1.0;
    s.composer_drafts_tick();
    let writes: Vec<(String, Value)> = calls(&s, WsRequestType::StoreWrite).into_iter().map(|(_, k, v)| (k, v)).collect();
    assert_eq!(writes, [(key, json!("draft the plan now"))]);
}

#[test]
fn a_message_edit_stops_saving_that_chats_draft() {
    let (mut s, host) = chat();
    show(&s, &host);
    s.composer_drafts_tick();
    s.composer_draft_seeded(&host);
    answer_read(&mut s, Some("stale draft"));
    assert_eq!(text(&s, &host), "", "the seed wins over a stale draft");
    type_text(&mut s, &host, "the edited message");
    s.composer_drafts_tick();
    s.now = 2.0;
    s.composer_drafts_tick();
    assert!(calls(&s, WsRequestType::StoreWrite).is_empty(), "the edited message never comes back as a draft");
}

#[test]
fn closing_and_reopening_a_chat_after_a_message_edit_resumes_draft_saving() {
    let (mut s, host) = chat();
    let key = chat_key(&s, &host);
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
    s.sync_chats();
    show(&s, &host);
    s.composer_drafts_tick();
    answer_read(&mut s, None);

    s.composer_draft_seeded(&host);
    type_text(&mut s, &host, "the edited message");
    let temp_file = std::env::temp_dir().join(format!("faizui-seeded-unmount-{}.png", std::process::id()));
    std::fs::write(&temp_file, [137_u8, 80, 78, 71]).expect("write temp file");
    let temp_path = temp_file.to_string_lossy().into_owned();
    s.draft_mut(&host).attachments.push(Attachment::FileRef {
        id: "att-seeded-1".into(),
        name: "shot.png".into(),
        mime_type: "image/png".into(),
        path: temp_path.clone(),
        preview_url: None,
        app_owned_temp: true,
    });
    assert!(std::path::Path::new(&temp_path).exists(), "owned temp file exists while staged");

    // While the tab stays open (even behind another tab when not drawn), suppression holds.
    s.session.composer.attach.shown.borrow_mut().clear();
    s.now = 1.0;
    s.composer_drafts_tick();
    assert!(
        calls(&s, WsRequestType::StoreWrite).is_empty(),
        "backgrounding an open tab keeps edit-seed suppression"
    );

    // Closing the chat tab unmounts the panel: the unsent edit seed and temp files are cleaned up.
    let tab_id = model::workspace::leaves(s.session.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.iter())
        .find_map(|tab| match tab {
            model::workspace::Tab::AgentChat { id, session_id, .. } if session_id == "chat-1" => {
                Some(id.clone())
            }
            _ => None,
        })
        .expect("chat-1 tab is open");
    s.session.workspace.close(&tab_id);
    s.sync_chats();
    s.now = 2.0;
    s.composer_drafts_tick();
    assert!(
        calls(&s, WsRequestType::StoreWrite).is_empty(),
        "closing a seeded chat never writes the edited message"
    );
    assert_eq!(text(&s, &host), "", "unmounting discards the edit seed");
    assert!(!std::path::Path::new(&temp_path).exists(), "unmounting unlinks owned temp attachments");
    assert!(s.session.composer.attach.thumbs.is_empty(), "unmounting clears cached attachment thumbnails");

    // Reopening the same chat starts a fresh mount that reads once and saves new drafts again.
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
    s.sync_chats();
    show(&s, &host);
    s.composer_drafts_tick();
    assert_eq!(
        calls(&s, WsRequestType::StoreRead).len(),
        2,
        "remounting reads the chat's persisted draft again"
    );
    answer_read(&mut s, None);
    type_text(&mut s, &host, "new draft after reopen");
    s.now = 2.1;
    s.composer_drafts_tick();
    s.now = 2.6;
    s.composer_drafts_tick();
    let writes: Vec<(String, Value)> = calls(&s, WsRequestType::StoreWrite)
        .into_iter()
        .map(|(_, k, v)| (k, v))
        .collect();
    assert_eq!(writes, [(key, json!("new draft after reopen"))]);
}

/// A scratch folder for one test, removed when it ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("troupe-drafts-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch dir");
        Scratch(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn pasted_files_attach_as_a_drop_and_win_over_the_clipboard_text() {
    let dir = Scratch::new("paste");
    let notes = dir.0.join("notes.md");
    std::fs::write(&notes, b"# hi").expect("scratch file");
    let (mut s, host) = chat();
    let paste = ClipboardContent::new("notes.md").with_files([notes]);
    assert!(s.composer_paste(&host, &paste), "the paste is taken: its file-name text is not typed");
    let staged = s.draft(&host).map(|d| d.attachments.clone()).unwrap_or_default();
    let [Attachment::FileEmbed { name, text: body, .. }] = staged.as_slice() else { panic!("an embed, got {staged:?}") };
    assert_eq!((name.as_str(), body.as_str()), ("notes.md", "# hi"));
    assert_eq!(text(&s, &host), "");

    assert!(!s.composer_paste(&host, &ClipboardContent::new("plain")), "text alone pastes as text");
}

#[test]
fn files_pasted_on_the_web_land_only_in_the_focused_composer() {
    let (mut s, host) = chat();
    let arrival = || Arrival { host: None, epoch: 0, files: vec![ReadFile { name: "a.txt".into(), mime: Some("text/plain".into()), size: 2, bytes: b"hi".to_vec() }], failed: 0, refocus: false };
    s.session.composer.attach.focused = None;
    assert!(s.pasted_arrivals(vec![arrival()]).is_empty(), "a paste into another field attaches nothing");
    show(&s, &host);
    s.note_composer_focus(Some("composer-chat-chat-1-field"));
    assert_eq!(s.session.composer.attach.focused, Some(host.clone()));
    let routed = s.pasted_arrivals(vec![arrival()]);
    assert_eq!(routed.iter().map(|a| a.host.clone()).collect::<Vec<_>>(), [Some(host)]);
    s.note_composer_focus(None);
    assert_eq!(s.session.composer.attach.focused, None, "focus leaving the composer clears it");
}

#[test]
fn pasted_web_files_attach_to_paste_target_even_when_focus_moves_during_read() {
    let (mut s, host_a) = chat();
    s.install_new_chat("chat-2", "agent-1");
    let host_b = Host::Chat("chat-2".into());
    show(&s, &host_a);
    show(&s, &host_b);

    // Non-composer paste at paste time captures None even if focus moves into B afterward.
    s.note_composer_focus(None);
    assert_eq!(capture_paste_host(&s.session.composer.attach.paste_target), None);

    // Focus composer A when paste fires, then move focus to composer B during async read.
    s.note_composer_focus(Some("composer-chat-chat-1-field"));
    let (target_at_paste, epoch_at_paste) = capture_paste_host(&s.session.composer.attach.paste_target).expect("target A");
    assert_eq!(target_at_paste, host_a);

    s.note_composer_focus(Some("composer-chat-chat-2-field"));
    assert_eq!(s.session.composer.attach.focused, Some(host_b.clone()));

    let routed = s.pasted_arrivals(vec![Arrival {
        host: Some(target_at_paste),
        epoch: epoch_at_paste,
        files: vec![ReadFile {
            name: "spec.md".into(),
            mime: Some("text/markdown".into()),
            size: 6,
            bytes: b"# spec".to_vec(),
        }],
        failed: 0,
        refocus: false,
    }]);
    assert_eq!(routed.len(), 1);
    assert_eq!(routed[0].host, Some(host_a.clone()));
    for arrival in routed {
        let target = arrival.host.expect("captured target");
        s.attach_files(&target, arrival.files);
    }
    assert_eq!(
        s.draft(&host_a).map(|d| d.attachments.len()),
        Some(1),
        "pasted file attaches to composer A"
    );
    assert!(
        s.draft(&host_b).is_none_or(|d| d.attachments.is_empty()),
        "composer B receives nothing"
    );
}

#[test]
fn stale_draft_read_from_prior_mount_does_not_settle_reopened_chat() {
    let (mut s, host) = chat();
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
    s.sync_chats();
    show(&s, &host);
    s.composer_drafts_tick();
    let first_call = calls(&s, WsRequestType::StoreRead)[0].0;

    // Seed an edit and close the chat before the first StoreRead reply arrives.
    s.composer_draft_seeded(&host);
    let tab_id = model::workspace::leaves(s.session.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.iter())
        .find_map(|tab| match tab {
            model::workspace::Tab::AgentChat { id, session_id, .. } if session_id == "chat-1" => Some(id.clone()),
            _ => None,
        })
        .expect("chat-1 tab");
    s.session.workspace.close(&tab_id);
    s.sync_chats();

    // Reopen the chat: a fresh StoreRead goes out.
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
    s.sync_chats();
    show(&s, &host);
    s.composer_drafts_tick();
    let read_calls = calls(&s, WsRequestType::StoreRead);
    assert_eq!(read_calls.len(), 2);
    let second_call = read_calls[1].0;

    // Stale first reply arrives with outdated text and must be ignored.
    s.apply(Output::Reply {
        call: first_call,
        result: Ok(Some(json!({ "revision": 1, "value": model::persistence::stored(json!("stale prior mount")) }))),
    });
    assert!(
        s.session.composer.saved.by_host.get(&host).is_some_and(|saved| saved.reading),
        "reopened mount still waits for its own read"
    );
    assert_eq!(text(&s, &host), "");

    // Current mount's reply arrives and settles normally.
    s.apply(Output::Reply {
        call: second_call,
        result: Ok(Some(json!({ "revision": 2, "value": model::persistence::stored(json!("fresh draft")) }))),
    });
    assert_eq!(text(&s, &host), "fresh draft");
}

#[test]
fn late_attachment_read_for_unmounted_chat_is_dropped_while_backgrounded_chat_stays() {
    let (mut s, host) = chat();
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
    s.sync_chats();
    show(&s, &host);
    s.note_composer_focus(Some("composer-chat-chat-1-field"));
    let (captured_host, captured_epoch) = capture_paste_host(&s.session.composer.attach.paste_target).expect("captured");

    // Backgrounding the tab (not drawn) keeps the same mount epoch so pending reads still attach.
    s.session.composer.attach.shown.borrow_mut().clear();
    s.composer_drafts_tick();
    s.session.composer.attach.inbox.borrow_mut().push(Arrival {
        host: Some(captured_host.clone()),
        epoch: captured_epoch,
        files: vec![ReadFile {
            name: "bg.md".into(),
            mime: Some("text/markdown".into()),
            size: 4,
            bytes: b"# bg".to_vec(),
        }],
        failed: 0,
        refocus: false,
    });
    s.drain_attachments();
    assert_eq!(s.draft(&host).map(|d| d.attachments.len()), Some(1), "backgrounded chat keeps pending read");

    // Closing the chat tab unmounts it and invalidates any still-pending reads from that mount.
    s.composer_draft_seeded(&host);
    let tab_id = model::workspace::leaves(s.session.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.iter())
        .find_map(|tab| match tab {
            model::workspace::Tab::AgentChat { id, session_id, .. } if session_id == "chat-1" => Some(id.clone()),
            _ => None,
        })
        .expect("chat-1 tab");
    s.session.workspace.close(&tab_id);
    s.sync_chats();

    let late_pasted = s.pasted_arrivals(vec![Arrival {
        host: Some(captured_host.clone()),
        epoch: captured_epoch,
        files: vec![ReadFile {
            name: "late.md".into(),
            mime: Some("text/markdown".into()),
            size: 6,
            bytes: b"# late".to_vec(),
        }],
        failed: 0,
        refocus: false,
    }]);
    assert!(late_pasted.is_empty(), "unmounted chat drops late paste read");

    s.session.composer.attach.inbox.borrow_mut().push(Arrival {
        host: Some(captured_host),
        epoch: captured_epoch,
        files: vec![ReadFile {
            name: "late-pick.md".into(),
            mime: Some("text/markdown".into()),
            size: 6,
            bytes: b"# pick".to_vec(),
        }],
        failed: 0,
        refocus: false,
    });
    s.drain_attachments();
    assert!(s.draft(&host).is_none(), "late picker read does not recreate closed draft");
}

/// Answers the draft write or delete sent last with `result`.
fn answer_write(s: &mut State, kind: WsRequestType, result: Result<Option<Value>, WsError>) {
    let (call, _, _) = calls(s, kind).last().cloned().expect("a draft write");
    s.apply(Output::Reply { call, result });
}

fn closed() -> WsError {
    WsError { code: crate::sync::CLOSED.into(), message: String::new(), details: None }
}

#[test]
fn a_write_the_dropped_link_failed_is_sent_again_and_one_write_is_out_at_a_time() {
    let (mut s, host) = chat();
    show(&s, &host);
    s.composer_drafts_tick();
    answer_read(&mut s, None);
    type_text(&mut s, &host, "keep me");
    s.composer_drafts_tick();
    s.now = 1.0;
    s.composer_drafts_tick();
    assert_eq!(calls(&s, WsRequestType::StoreWrite).len(), 1);
    type_text(&mut s, &host, "!");
    s.composer_drafts_tick();
    s.now = 2.0;
    s.composer_drafts_tick();
    assert_eq!(calls(&s, WsRequestType::StoreWrite).len(), 1, "no second write while the first is out");

    answer_write(&mut s, WsRequestType::StoreWrite, Err(closed()));
    s.composer_drafts_tick();
    s.now = 3.0;
    s.composer_drafts_tick();
    let writes: Vec<Value> = calls(&s, WsRequestType::StoreWrite).into_iter().map(|(_, _, v)| v).collect();
    assert_eq!(writes, [json!("keep me"), json!("keep me!")], "the failed write is retried with the latest text");
}

#[test]
fn a_delete_that_failed_is_sent_again() {
    let (mut s, host) = chat();
    show(&s, &host);
    s.composer_drafts_tick();
    answer_read(&mut s, Some("old"));
    s.draft_mut(&host).edit.clear();
    s.composer_changed(&host);
    s.composer_drafts_tick();
    assert_eq!(calls(&s, WsRequestType::StoreDelete).len(), 1);
    answer_write(&mut s, WsRequestType::StoreDelete, Err(closed()));
    s.composer_drafts_tick();
    s.now = 1.0;
    s.composer_drafts_tick();
    assert_eq!(calls(&s, WsRequestType::StoreDelete).len(), 2, "the key is deleted again after the failure");
}

#[test]
fn a_retried_read_keeps_a_message_edits_suppression() {
    let (mut s, host) = chat();
    show(&s, &host);
    s.composer_drafts_tick();
    s.composer_draft_seeded(&host);
    let (call, _, _) = calls(&s, WsRequestType::StoreRead).last().cloned().expect("a read");
    s.apply(Output::Reply { call, result: Err(closed()) });
    type_text(&mut s, &host, "the edited message");
    s.now = READ_RETRY;
    s.composer_drafts_tick();
    assert_eq!(calls(&s, WsRequestType::StoreRead).len(), 2, "the read is asked again");
    answer_read(&mut s, Some("stale"));
    s.now = 3.0;
    s.composer_drafts_tick();
    s.now = 4.0;
    s.composer_drafts_tick();
    assert_eq!(text(&s, &host), "the edited message");
    assert!(calls(&s, WsRequestType::StoreWrite).is_empty(), "the edited message is still not saved");
}

#[test]
fn a_draft_sent_while_the_read_was_out_is_not_brought_back() {
    let (mut s, host) = chat();
    show(&s, &host);
    s.composer_drafts_tick();
    type_text(&mut s, &host, "sent quickly");
    s.composer_drafts_tick();
    s.draft_mut(&host).edit.clear();
    s.composer_changed(&host);
    s.composer_drafts_tick();
    answer_read(&mut s, Some("older draft"));
    assert_eq!(text(&s, &host), "", "the stale draft does not come back after a send");
    s.composer_drafts_tick();
    assert_eq!(calls(&s, WsRequestType::StoreDelete).len(), 1, "and its stored copy is deleted");
}

#[test]
fn a_draft_typed_and_sent_between_polls_before_a_dropped_read_is_retried_is_not_brought_back() {
    let (mut s, host) = chat();
    show(&s, &host);
    s.composer_drafts_tick();
    // Typed and sent within one frame: no draft poll in between (a send clears the field
    // without `composer_changed`).
    type_text(&mut s, &host, "sent quickly");
    s.draft_mut(&host).edit.clear();
    let (call, _, _) = calls(&s, WsRequestType::StoreRead).last().cloned().expect("a read");
    s.apply(Output::Reply { call, result: Err(closed()) });
    s.now = READ_RETRY;
    s.composer_drafts_tick();
    assert_eq!(calls(&s, WsRequestType::StoreRead).len(), 2, "the read is asked again");
    answer_read(&mut s, Some("older draft"));
    assert_eq!(text(&s, &host), "", "the send before the retry still counts");
    s.composer_drafts_tick();
    assert_eq!(calls(&s, WsRequestType::StoreDelete).len(), 1, "and the stale copy is deleted");
}

#[test]
fn typing_while_a_write_is_out_is_saved_as_soon_as_the_reply_lands_once_its_pause_is_over() {
    let (mut s, host) = chat();
    show(&s, &host);
    s.composer_drafts_tick();
    answer_read(&mut s, None);
    type_text(&mut s, &host, "one");
    s.composer_drafts_tick();
    s.now = 0.5;
    s.composer_drafts_tick();
    assert_eq!(calls(&s, WsRequestType::StoreWrite).len(), 1);
    s.now = 0.6;
    type_text(&mut s, &host, " two");
    assert_eq!(s.composer_drafts_tick(), Some(0.6 + DEBOUNCE), "the pause runs while the write is out");
    s.now = 2.0;
    assert_eq!(s.composer_drafts_tick(), None, "a slow reply: a past deadline wakes no poll");
    s.now = 3.0;
    assert_eq!(s.composer_drafts_tick(), None);
    assert_eq!(calls(&s, WsRequestType::StoreWrite).len(), 1, "still one write out at a time");
    answer_write(&mut s, WsRequestType::StoreWrite, Ok(None));
    s.composer_drafts_tick();
    let writes: Vec<Value> = calls(&s, WsRequestType::StoreWrite).into_iter().map(|(_, _, v)| v).collect();
    assert_eq!(writes, [json!("one"), json!("one two")], "sent on the first poll after the reply, not 400 ms later");
}

#[test]
fn a_restored_skill_pill_lists_the_skills_and_send_waits_for_them() {
    let (mut s, host) = chat();
    show(&s, &host);
    s.composer_drafts_tick();
    let token = ui::composer::Pill::Skill { name: "tidy".into(), path: String::new() }.token();
    answer_read(&mut s, Some(&format!("{token} please")));
    let root = s.root_of(&host).unwrap_or_default();
    assert!(s.session.composer.skills_loading.contains(&root), "the restore lists the project's skills");

    let prompts = |s: &State| s.session.sync.sent.iter().filter(|c| matches!(c, Command::Call { kind: WsRequestType::SendPrompt, .. })).count();
    s.composer_send(&host);
    assert_eq!(prompts(&s), 0, "no send while the skills list is out");
    assert!(s.toasts.visible().iter().any(|t| t.title == "Skills are still loading"));
    assert_eq!(text(&s, &host), format!("{token} please"), "the draft stays");

    s.skills_listed(root, Ok(json!([{ "name": "tidy", "description": "", "path": "/skills/tidy/SKILL.md" }])));
    s.composer_send(&host);
    assert_eq!(prompts(&s), 1, "the restored draft sends once its skill's path is known");
    assert!(!s.toasts.visible().iter().any(|t| t.title.contains("missing a path")));
}

#[test]
fn a_launcher_send_resolves_a_skill_pill_from_the_skills_list() {
    let mut s = crate::tests::loaded();
    s.new_chat.quick = Some(crate::new_chat::QuickView::Launcher);
    let mut rt = crate::tests::runtime_with(s, (1280.0, 800.0));
    let s = &mut rt.state;
    // No agent configs: a Send that gets past composing stops at "No agent to start".
    s.session.composer.picked_read = true;
    let host = Host::Launcher(crate::new_chat::QUICK.into());
    let token = ui::composer::Pill::Skill { name: "tidy".into(), path: String::new() }.token();
    s.draft_mut(&host).edit = field::edit_of(&ui::composer::parse_display(&format!("{token} please")));
    let titles = |s: &State| s.toasts.visible().iter().map(|t| t.title.clone()).collect::<Vec<_>>();

    s.composer_send(&host);
    assert!(titles(s).iter().any(|t| t == "Skills are still loading"), "the launcher waits for the list");
    let root = s.root_of(&host).unwrap_or_default();
    s.skills_listed(root, Ok(json!([{ "name": "tidy", "path": "/skills/tidy/SKILL.md" }])));
    s.composer_send(&host);
    let titles = titles(s);
    assert!(!titles.iter().any(|t| t.contains("missing a path")), "the listed path frames the pill: {titles:?}");
    assert!(titles.iter().any(|t| t == "No agent to start"), "the send got past composing: {titles:?}");
}

#[test]
fn an_unreadable_skills_list_is_asked_again_on_send() {
    let (mut s, host) = chat();
    let root = s.root_of(&host).unwrap_or_default();
    s.fetch_skills_for(root.clone());
    s.skills_listed(root.clone(), Ok(json!({ "not": "a list" })));
    assert!(!s.session.composer.skills.contains_key(&root), "an undecodable list is forgotten");
    let token = ui::composer::Pill::Skill { name: "tidy".into(), path: String::new() }.token();
    s.draft_mut(&host).edit = field::edit_of(&ui::composer::parse_display(&format!("{token} go")));
    s.composer_send(&host);
    assert!(s.session.composer.skills_loading.contains(&root), "the send asks for the list again");
}

#[test]
fn a_saved_draft_that_arrives_in_a_focused_composer_keeps_the_keyboard() {
    use crate::composer_accounts_tests::{claude_chat, settle};
    let mut rt = claude_chat();
    let host = Host::Chat("chat-1".into());
    // Without a host the field is disabled, and a disabled field takes no focus.
    rt.update_if(|s, _| {
        s.session.host = Some(crate::host::Host::quiet());
        true
    });
    settle(&mut rt);
    let field = format!("{}-field", host.key());
    crate::tests::tap(&mut rt, &field);
    let mut focused = None;
    rt.update(|_, tx| focused = tx.focused().map(str::to_owned));
    assert_eq!(focused.as_deref(), Some(field.as_str()), "the composer has the keyboard before the draft arrives");
    rt.update_if(|s, _| s.restore_saved_text(&host, "saved"));
    settle(&mut rt);
    for ch in ["!", "?"] {
        rt.key(rune::KeyEvent { key: rune::Key::Text(ch.into()), mods: rune::Mods::default() });
    }
    settle(&mut rt);
    assert_eq!(text(&rt.state, &host), "saved!?");
}

#[test]
fn which_message_a_draft_answers_and_whether_it_begins_a_topic_is_there_after_a_restart() {
    let reply = model::crew_via::Reply::to("Mia", "The mail is ready.");
    for (typed, new_topic) in [("Send it.", false), ("Send it.", true), ("", true)] {
        let (mut s, host) = chat();
        show(&s, &host);
        s.composer_drafts_tick();
        answer_read(&mut s, None);
        type_text(&mut s, &host, typed);
        let draft = s.draft_mut(&host);
        (draft.reply, draft.new_topic) = (reply.clone(), new_topic);
        s.composer_drafts_tick();
        s.now += DEBOUNCE + 0.1;
        s.composer_drafts_tick();
        let (_, _, saved) = calls(&s, WsRequestType::StoreWrite).pop().expect("one write");
        // An older app sends it as it is, and the sign of the quote counts only where a line begins.
        assert!(saved.as_str().is_some_and(|saved| saved.starts_with("> Mia: ")));

        let (mut s, host) = chat();
        show(&s, &host);
        s.composer_drafts_tick();
        answer_read(&mut s, saved.as_str());
        let draft = s.draft(&host).expect("a draft");
        assert_eq!((text(&s, &host).as_str(), &draft.reply, draft.new_topic), (typed, &reply, new_topic));
    }
}

#[test]
fn a_quote_that_somebody_typed_themselves_stays_as_they_typed_it() {
    let (mut s, host) = chat();
    show(&s, &host);
    s.composer_drafts_tick();
    answer_read(&mut s, Some("> Mia: The mail is ready.\n\nSend it."));
    assert_eq!(text(&s, &host), "> Mia: The mail is ready.\n\nSend it.");
    assert!(s.draft(&host).expect("a draft").reply.is_none());
}

/// A prompt typed for one project must not follow the user into another one, neither on screen nor in what is saved.
#[test]
fn a_launcher_prompt_stays_with_its_project_when_the_project_switches() {
    let answer_reads = |s: &mut State| {
        for (call, _, _) in calls(s, WsRequestType::StoreRead) {
            if s.session.sync.pending.contains_key(&call) {
                s.apply(Output::Reply { call, result: Ok(None) });
            }
        }
    };
    let mut s = crate::tests::showing_alpha();
    s.open_new_chat(None, None, "test");
    let mut rt = crate::tests::runtime_with(s, (1280.0, 800.0));
    let (alpha, beta) = (Host::Launcher("p-a".into()), Host::Launcher("p-b".into()));
    rt.update_if(|s, _| {
        s.composer_drafts_tick();
        answer_reads(s);
        type_text(s, &alpha, "only for alpha");
        s.composer_drafts_tick();
        s.select_project("p-b");
        s.open_new_chat(None, None, "test");
        true
    });
    rt.frame(0.1);
    assert!(rt.state.session.composer.attach.shown.borrow().contains(&beta), "beta's launcher is on screen");
    rt.update_if(|s, _| {
        s.composer_drafts_tick();
        answer_reads(s);
        s.now += 1.0;
        s.composer_drafts_tick();
        s.now += 1.0;
        s.composer_drafts_tick();
        true
    });
    rt.frame(0.1);
    assert!(!rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains("only for alpha"))), "beta's composer is empty");
    assert_eq!((text(&rt.state, &alpha).as_str(), text(&rt.state, &beta).as_str()), ("only for alpha", ""));
    let writes: Vec<(String, Value)> = calls(&rt.state, WsRequestType::StoreWrite).into_iter().map(|(_, k, v)| (k, v)).collect();
    assert_eq!(writes, [(rt.state.device_key("last-launch-draft/p-a"), json!("only for alpha"))], "saved for alpha alone");
}
