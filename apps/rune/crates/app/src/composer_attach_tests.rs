//! `use-composer-attachments.test.ts`, `AttachmentPreviewGroup.test.tsx` and the phone sheet's
//! tiles, against the app: picked paths, drops, pastes, chips, the viewer and Send.

use std::path::PathBuf;

use rune::{ClipboardContent, ClipboardImage};
use serde_json::{Value, json};
use ui::composer::Attachment;
use ui::composer::attach::{self, LINKED_INSTEAD, NO_EMBED, NO_IMAGES, TOO_LARGE, UNSUPPORTED};
use ui::composer::view::AttachAct;
use ui::composer::viewer::VIEWER;

use super::{Arrival, ReadFile};
use crate::State;
use crate::composer::Host;
use crate::tests::loaded;

#[test]
fn a_paste_of_files_does_not_also_type_the_text_beside_them() {
    assert!(super::paste_swallows_text(1));
    assert!(super::paste_swallows_text(2));
    assert!(!super::paste_swallows_text(0), "text alone still types");
}

fn chat(image: bool, embed: bool) -> (State, Host) {
    let mut s = loaded();
    // The desktop on its own server: picked files link by path and temp files are written.
    s.host_switcher.active_host_id = model::remote_cache::LOCAL_HOST_ID.to_owned();
    s.host_switcher.is_local_supervised = true;
    s.install_new_chat("chat-1", "agent-1");
    s.session.chat.acp.agents.insert(
        "agent-1".into(),
        json!({ "capabilities": { "promptCapabilities": { "image": image, "embeddedContext": embed } } }),
    );
    (s, Host::Chat("chat-1".into()))
}

fn toasts(s: &State) -> Vec<String> {
    s.toasts.visible().iter().map(|t| t.title.clone()).collect()
}

fn staged(s: &State, host: &Host) -> Vec<Attachment> {
    s.draft(host).map(|d| d.attachments.clone()).unwrap_or_default()
}

/// A scratch folder for one test, removed when it ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("troupe-attach-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch dir");
        Scratch(dir)
    }

    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).expect("scratch file");
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn png(len: usize) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x01\0\0\0\x01".to_vec();
    bytes.resize(len, 0);
    bytes
}

#[test]
fn a_picked_image_goes_inline_for_an_agent_that_takes_images() {
    let dir = Scratch::new("pick-inline");
    let (mut s, host) = chat(true, true);
    let path = dir.file("shot.png", &png(64));
    s.attach_paths(&host, &[path]);
    let all = staged(&s, &host);
    let [Attachment::Image { name, mime_type, base64, .. }] = all.as_slice() else {
        panic!("one inline image: {all:?}");
    };
    assert_eq!((name.as_str(), mime_type.as_str()), ("shot.png", "image/png"));
    assert_eq!(attach::base64_bytes(base64), 64);
    assert!(toasts(&s).is_empty());
}

#[test]
fn a_picked_image_links_by_path_with_a_thumbnail_for_an_agent_without_images() {
    let dir = Scratch::new("pick-link");
    let (mut s, host) = chat(false, false);
    let path = dir.file("shot.png", &png(64));
    let code = dir.file("main.rs", b"fn main() {}");
    s.attach_paths(&host, &[path.clone(), code.clone()]);
    let attachments = staged(&s, &host);
    match &attachments[..] {
        [Attachment::FileRef { path: p, preview_url: Some(preview), app_owned_temp: false, .. }, Attachment::FileRef { path: c, preview_url: None, mime_type, .. }] => {
            assert_eq!(p, &path.to_string_lossy());
            assert!(preview.starts_with("data:image/png;base64,"));
            assert_eq!(c, &code.to_string_lossy());
            assert_eq!(mime_type, "text/x-rust");
        }
        other => panic!("two links: {other:?}"),
    }
}

#[test]
fn an_unreadable_picked_image_is_linked_instead_and_unsupported_files_are_refused() {
    let dir = Scratch::new("pick-fell");
    let (mut s, host) = chat(true, true);
    let missing = dir.0.join("gone.png");
    let zip = dir.file("a.zip", b"PK");
    s.attach_paths(&host, &[missing, zip]);
    assert!(matches!(&staged(&s, &host)[..], [Attachment::FileRef { preview_url: None, .. }]));
    assert_eq!(toasts(&s), [LINKED_INSTEAD, UNSUPPORTED]);
}

#[test]
fn a_dropped_text_file_embeds_only_for_an_agent_that_embeds() {
    let dir = Scratch::new("drop-embed");
    let notes = dir.file("notes.md", b"# hi");
    let (mut s, host) = chat(true, true);
    s.composer_attachment(&host, AttachAct::DropHover(true));
    assert!(s.draft(&host).is_some_and(|d| d.drop_active));
    s.composer_attachment(&host, AttachAct::Drop(vec![notes.clone()]));
    assert!(!s.draft(&host).is_some_and(|d| d.drop_active), "the overlay hides on the drop");
    let all = staged(&s, &host);
    let [Attachment::FileEmbed { text, size, mime_type, .. }] = all.as_slice() else { panic!("an embed") };
    assert_eq!((text.as_str(), *size, mime_type.as_str()), ("# hi", 4, "text/markdown"));

    let (mut s, host) = chat(true, false);
    s.composer_attachment(&host, AttachAct::Drop(vec![notes]));
    assert!(staged(&s, &host).is_empty());
    assert_eq!(toasts(&s), [NO_EMBED]);
}

#[test]
fn a_dropped_image_for_an_agent_without_images_links_where_it_lies() {
    let dir = Scratch::new("drop-link");
    let shot = dir.file("shot.png", &png(64));
    let (mut s, host) = chat(false, true);
    s.composer_attachment(&host, AttachAct::Drop(vec![shot.clone(), dir.0.clone()]));
    let all = staged(&s, &host);
    let [Attachment::FileRef { path, app_owned_temp: false, preview_url: Some(preview), .. }] = all.as_slice() else {
        panic!("a link: {all:?}");
    };
    assert_eq!(preview, "", "the chip draws the file itself; no copy of it is held as text");
    assert_eq!(path, &shot.to_string_lossy());
    assert_eq!(toasts(&s), [UNSUPPORTED], "a folder is not a file");
}

#[test]
fn a_pasted_image_for_an_agent_without_images_is_a_temp_file_removal_deletes() {
    let (mut s, host) = chat(false, true);
    let paste = ClipboardContent::new("").with_image(ClipboardImage::from_png(png(64)).expect("a PNG"));
    assert!(s.composer_paste(&host, &paste));
    let all = staged(&s, &host);
    let [Attachment::FileRef { path, app_owned_temp: true, name, .. }] = all.as_slice() else {
        panic!("a temp link: {all:?}");
    };
    assert_eq!(name, "pasted-image.png");
    let file = std::path::Path::new(path).to_path_buf();
    assert!(file.exists(), "the agent reads it by path");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&file).expect("the temp file").permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "only its owner reads it");
    }
    assert!(file.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("faizui-") && n.ends_with("-pasted-image.png")));
    s.composer_attachment(&host, AttachAct::Remove(0));
    assert!(staged(&s, &host).is_empty());
    assert!(!file.exists(), "removing it deletes the temp file");
}

#[test]
fn removing_a_picked_file_never_deletes_it() {
    let dir = Scratch::new("pick-keep");
    let (mut s, host) = chat(false, false);
    let code = dir.file("main.rs", b"fn main() {}");
    s.attach_paths(&host, std::slice::from_ref(&code));
    s.composer_attachment(&host, AttachAct::Remove(0));
    assert!(staged(&s, &host).is_empty());
    assert!(code.exists());
}

#[test]
fn a_picker_answer_for_a_closed_chat_never_recreates_its_draft() {
    let dir = Scratch::new("closed-pick");
    let (mut s, host) = chat(true, true);
    // The native dialog held focus while the chat closed: its mounted draft is gone.
    s.draft_mut(&host).edit.insert("draft");
    s.session.composer.drafts.remove(&host);
    let path = dir.file("main.rs", b"fn main() {}");
    let mut tx = rune::Tx::default();
    s.picker_answered(&host, Ok(Some(path)), true, &mut tx);
    assert!(s.draft(&host).is_none(), "a late pick does not recreate the draft");
    assert!(!s.session.composer.drafts.contains_key(&host), "no stale entry is inserted");
    assert_eq!(tx.focused(), None, "and nothing takes focus");
}

/// The state after a picker answered for `host`, and the field that took focus: both chats'
/// fields are on screen to take it.
fn answered(s: State, host: &Host, path: std::path::PathBuf) -> (State, Option<String>) {
    fn fields(_: &State, _: &mut rune::Cx<State>) -> rune::El {
        rune::col().children(["composer-chat-chat-1-field", "composer-chat-chat-2-field"].map(|key| rune::el().key(key).size(20.0, 20.0).focusable(true)))
    }
    let mut rt = rune::Runtime::new(s, fields, (100.0, 100.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update(|s, tx| s.picker_answered(host, Ok(Some(path)), true, tx));
    rt.frame(0.1);
    let mut focused = None;
    rt.update(|_, tx| focused = tx.focused().map(str::to_owned));
    (rt.state, focused)
}

#[test]
fn a_picker_answer_for_a_closed_chat_with_a_retained_draft_is_dropped() {
    let dir = Scratch::new("closed-kept");
    let (mut s, host) = chat(true, true);
    // An ordinary chat's draft stays in memory when its tab closes; the pick must not use it.
    s.draft_mut(&host).edit.insert("kept");
    let path = dir.file("main.rs", b"fn main() {}");
    let (s, focused) = answered(s, &host, path);
    assert!(s.draft(&host).is_some_and(|d| d.attachments.is_empty()), "the retained draft takes nothing");
    assert_eq!(focused, None, "and is not asked to focus");
}

#[test]
fn a_picker_answer_reaches_a_shown_composer_with_no_draft_yet() {
    let dir = Scratch::new("fresh-pick");
    let (mut s, host) = chat(true, true);
    s.session.composer.attach.shown.borrow_mut().push(host.clone());
    let path = dir.file("main.rs", b"fn main() {}");
    s.picker_answered(&host, Ok(Some(path)), false, &mut rune::Tx::default());
    assert_eq!(staged(&s, &host).len(), 1, "an untouched composer on screen takes the pick");
}

#[test]
fn a_picker_answer_follows_the_chat_that_replaced_it() {
    let dir = Scratch::new("replaced-pick");
    let (mut s, old) = chat(true, true);
    s.install_new_chat("chat-2", "agent-1");
    let new = Host::Chat("chat-2".into());
    s.session.composer.replaced.insert("chat-1".into(), "chat-2".into());
    // The replacement's composer is mounted on screen; the closed chat's stale entry must not
    // take it.
    s.session.composer.attach.shown.borrow_mut().push(new.clone());
    s.draft_mut(&new);
    s.draft_mut(&old).edit.insert("stale");
    let path = dir.file("main.rs", b"fn main() {}");
    let (s, focused) = answered(s, &old, path);
    assert_eq!(staged(&s, &new).len(), 1, "the file lands in the chat that replaced it");
    assert!(s.draft(&old).is_some_and(|d| d.attachments.is_empty()), "the closed chat's draft takes nothing");
    assert_eq!(focused.as_deref(), Some("composer-chat-chat-2-field"), "focus follows the replacement, not the closed chat");
}

#[test]
fn files_read_by_bytes_follow_add_files_and_toast_each_refusal_once() {
    let (mut s, host) = chat(true, true);
    let file = |name: &str, mime: Option<&str>, size: usize| ReadFile { name: name.into(), mime: mime.map(str::to_owned), size, bytes: vec![b'a'; size.min(16)] };
    s.attach_files(
        &host,
        vec![
            file("a.png", Some("image/png"), 16),
            file("b.txt", Some("text/plain"), 16),
            file("big.png", Some("image/png"), attach::MAX_IMAGE_BYTES + 1),
            file("big.md", None, attach::MAX_EMBED_BYTES + 1),
            file("a.zip", Some("application/zip"), 4),
            file("b.zip", Some("application/zip"), 4),
        ],
    );
    let kinds: Vec<_> = staged(&s, &host)
        .iter()
        .map(|a| match a {
            Attachment::Image { .. } => "image",
            Attachment::FileRef { .. } => "ref",
            Attachment::FileEmbed { .. } => "embed",
            Attachment::FileBlob { .. } => "blob",
        })
        .collect();
    assert_eq!(kinds, ["image", "embed"]);
    assert_eq!(toasts(&s), [TOO_LARGE, UNSUPPORTED]);
}

#[test]
fn the_web_refuses_an_image_for_an_agent_without_images() {
    let (mut s, host) = chat(false, true);
    s.host_switcher.is_local_supervised = false;
    s.attach_files(&host, vec![ReadFile { name: "a.png".into(), mime: Some("image/png".into()), size: 4, bytes: vec![1; 4] }]);
    assert!(staged(&s, &host).is_empty());
    assert_eq!(toasts(&s), [NO_IMAGES]);
}

fn text_drop() -> Arrival {
    Arrival { host: None, epoch: 0, files: vec![text_file()], failed: 0, refocus: false }
}

/// A desktop-sized app showing the tabs of `chats`, the last one active.
fn showing_chats(chats: &[&str]) -> rune::Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    let mut rt = rune::Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    for id in chats {
        let id = (*id).to_owned();
        rt.update_if(move |s, _| {
            s.install_new_chat(&id, "agent-1");
            s.session.chat.acp.agents.insert("agent-1".into(), json!({ "capabilities": { "promptCapabilities": { "image": true, "embeddedContext": true } } }));
            s.session.workspace.step(model::workspace::Event::AddAgentChatTab(id.clone(), None));
            true
        });
        rt.frame(0.05);
    }
    rt
}

#[test]
fn a_page_drop_lands_in_the_composer_last_used_while_it_is_shown() {
    let mut rt = showing_chats(&["chat-1"]);
    let host = Host::Chat("chat-1".into());
    let s = &mut rt.state;
    assert!(s.session.composer.attach.shown.borrow().contains(&host), "the frame recorded the chat's composer");
    s.session.composer.attach.last_host = Some(host.clone());
    let mut arrival = text_drop();
    arrival.failed = 1;
    s.session.composer.attach.inbox.borrow_mut().push(arrival);
    assert!(s.drain_attachments());
    assert_eq!(staged(s, &host).len(), 1, "the files read still stage");
    assert_eq!(toasts(s), [attach::READ_FAILED], "the one the browser could not read is reported");
    assert!(!s.drain_attachments(), "the inbox is empty after");
}

#[test]
fn a_page_drop_never_lands_in_a_hidden_chats_draft() {
    let mut rt = showing_chats(&["chat-a", "chat-b"]);
    let (a, b) = (Host::Chat("chat-a".into()), Host::Chat("chat-b".into()));
    let s = &mut rt.state;
    assert!(!s.session.composer.attach.shown.borrow().contains(&a), "chat A's tab is behind chat B's");
    // Chat A was typed in before chat B's tab came up: its draft stays, hidden.
    s.draft_mut(&a).edit.insert("draft");
    s.session.composer.attach.last_host = Some(a.clone());
    s.session.composer.attach.inbox.borrow_mut().push(text_drop());
    s.drain_attachments();
    assert!(staged(s, &a).is_empty(), "the hidden draft takes nothing");
    assert_eq!(staged(s, &b).len(), 1, "the chat on screen takes the drop");
}

#[test]
fn focusing_a_shown_composer_makes_it_the_one_last_used() {
    let mut rt = showing_chats(&["chat-1"]);
    let host = Host::Chat("chat-1".into());
    let s = &mut rt.state;
    s.session.composer.attach.last_host = None;
    s.note_composer_focus(Some("composer-chat-elsewhere-field"));
    assert_eq!(s.session.composer.attach.last_host, None, "a composer not on screen is never recorded");
    s.note_composer_focus(Some("composer-chat-chat-1-field"));
    assert_eq!(s.session.composer.attach.last_host, Some(host));
}

#[test]
fn a_page_drop_with_no_composer_on_screen_says_so() {
    let (mut s, host) = chat(true, true);
    s.draft_mut(&host);
    s.session.composer.attach.last_host = Some(host.clone());
    s.session.composer.attach.inbox.borrow_mut().push(text_drop());
    s.drain_attachments();
    assert!(staged(&s, &host).is_empty());
    assert_eq!(toasts(&s), [attach::NO_COMPOSER]);
}

#[test]
fn a_pasted_image_past_10_mb_for_an_agent_that_takes_images_is_refused_as_react_says() {
    let (mut s, host) = chat(true, true);
    s.attach_pasted(&host, &png(attach::MAX_IMAGE_BYTES + 1));
    assert!(staged(&s, &host).is_empty());
    assert_eq!(toasts(&s), [attach::IMAGE_TOO_LARGE]);
}

#[test]
fn sent_temp_files_stay_for_the_turn_and_go_when_the_session_closes() {
    let (mut s, host) = chat(false, true);
    s.session.chat.loaded.insert("chat-1".into());
    s.attach_pasted(&host, &png(64));
    let path = staged(&s, &host)[0].owned_temp().map(PathBuf::from).expect("a temp link");
    s.composer_send(&host);
    assert!(staged(&s, &host).is_empty(), "sent");
    assert!(path.exists(), "the agent reads it during the turn");
    let close = |queued| model::acp::Effect::DeleteSessionTempFiles { session_id: "chat-1".into(), deleted: false, queued };
    let link = ui::composer::file_url(path.to_str().expect("utf-8"));
    assert!(s.run_agent_command(close(vec![link])).is_none());
    assert!(path.exists(), "a prompt that still waits links it");
    assert!(s.run_agent_command(close(Vec::new())).is_none());
    assert!(!path.exists(), "closing the session deletes it");
    assert!(s.session.composer.attach.session_temps.is_empty());
}

#[test]
fn a_locked_composer_drops_its_drop_target_and_a_gone_attachment_closes_the_viewer() {
    let (mut s, host) = chat(true, true);
    s.attach_files(&host, vec![ReadFile { name: "a.png".into(), mime: Some("image/png".into()), size: 4, bytes: vec![1; 4] }]);
    s.composer_attachment(&host, AttachAct::View(0));
    assert!(s.overlays.is_open(VIEWER));
    s.draft_mut(&host).attachments.clear();
    s.attach_tick();
    assert!(!s.overlays.is_open(VIEWER), "the viewer's attachment is gone");
    assert_eq!(s.session.composer.attach.viewer, None);
    let launcher = Host::Launcher("p-a".into());
    s.draft_mut(&launcher).drop_active = true;
    s.session.composer.launching = Some(crate::launch::Launch {
        project_id: "p-a".into(),
        pane: None, spawn: serde_json::Value::Null, worktree_progress: None, worktree: None, handoff: None, replaces: None,
        cwd: "/w/alpha".into(),
        config_id: "cfg".into(),
        send: ui::composer::Send::Text { text: "hi".into() },
        saved: None,
    });
    s.attach_tick();
    assert!(!s.draft(&launcher).is_some_and(|d| d.drop_active), "a launching composer shows no drop target");
}

#[test]
fn a_disabled_phone_tile_never_opens_the_picker() {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    let mut rt = rune::Runtime::new(s, crate::view, (390.0, 844.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    crate::tests::tap(&mut rt, "composer-launcher-p-a-add");
    assert!(crate::tests::present(&rt, "add-tile-files"));
    rt.update_if(|s, _| {
        s.session.composer.launching = Some(crate::launch::Launch {
            project_id: "p-a".into(),
            pane: None, spawn: serde_json::Value::Null, worktree_progress: None, worktree: None, handoff: None, replaces: None,
            cwd: "/w/alpha".into(),
            config_id: "cfg".into(),
            send: ui::composer::Send::Text { text: "hi".into() },
            saved: None,
        });
        true
    });
    rt.frame(0.05);
    crate::tests::tap(&mut rt, "add-tile-files");
    assert!(rt.state.overlays.is_open(crate::composer_sheet::ADD_SHEET), "the press did nothing, so the sheet stays");
}

#[test]
fn the_launcher_stages_attachments_and_its_launch_checks_the_agent() {
    let mut s = loaded();
    let host = Host::Launcher("p-a".into());
    s.attach_files(&host, vec![ReadFile { name: "a.md".into(), mime: None, size: 2, bytes: b"hi".to_vec() }]);
    assert_eq!(staged(&s, &host).len(), 1, "the launcher's agent is checked on Send");
}

#[test]
fn a_launch_with_an_embedded_file_for_an_agent_that_embeds_nothing_keeps_the_draft() {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    s.session.composer.launching = Some(crate::launch::Launch {
        project_id: "p-a".into(),
        pane: None, spawn: serde_json::Value::Null, worktree_progress: None, worktree: None, handoff: None, replaces: None,
        cwd: "/w/alpha".into(),
        config_id: "cfg".into(),
        send: ui::composer::Send::Blocks {
            wire: vec![json!({ "type": "resource", "resource": { "uri": "attachment:///a.md", "mimeType": "text/markdown", "text": "hi" } })],
            display: None,
        },
        saved: None,
    });
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-9", "capabilities": { "promptCapabilities": { "image": true } }, "authMethods": [], "hostAuthReady": false }))));
    assert!(s.session.composer.launching.is_none());
    assert_eq!(toasts(&s), [NO_EMBED]);
}

#[test]
fn a_tap_on_an_image_chip_opens_the_viewer_and_remove_closes_it() {
    let (mut s, host) = chat(true, true);
    s.attach_files(
        &host,
        vec![
            ReadFile { name: "a.txt".into(), mime: Some("text/plain".into()), size: 2, bytes: b"hi".to_vec() },
            ReadFile { name: "pasted-image.png".into(), mime: Some("image/png".into()), size: 4, bytes: vec![1; 4] },
        ],
    );
    s.composer_attachment(&host, AttachAct::View(0));
    assert!(!s.overlays.is_open(VIEWER), "a text file has no picture");
    s.composer_attachment(&host, AttachAct::View(1));
    assert!(s.overlays.is_open(VIEWER));
    assert_eq!(s.session.composer.attach.viewer, Some((host.clone(), 1)));
    s.remove_attachment(&host, 1);
    s.close_viewer();
    assert!(!s.overlays.is_open(VIEWER));
    assert_eq!(staged(&s, &host).len(), 1);
}

#[test]
fn the_hover_card_follows_the_pointer_on_its_chip() {
    let (mut s, host) = chat(true, true);
    s.attach_files(&host, vec![ReadFile { name: "a.png".into(), mime: Some("image/png".into()), size: 4, bytes: vec![1; 4] }]);
    s.composer_attachment(&host, AttachAct::Hover(0, true));
    assert_eq!(s.draft(&host).and_then(|d| d.attachment_hover), Some(0));
    s.composer_attachment(&host, AttachAct::Hover(0, false));
    assert_eq!(s.draft(&host).and_then(|d| d.attachment_hover), None);
}

#[test]
fn send_carries_the_attachments_as_react_blocks() {
    let (mut s, host) = chat(true, true);
    s.session.chat.loaded.insert("chat-1".into());
    s.draft_mut(&host).edit.insert("look");
    s.attach_files(
        &host,
        vec![
            ReadFile { name: "a.png".into(), mime: Some("image/png".into()), size: 3, bytes: vec![1, 2, 3] },
            ReadFile { name: "a.md".into(), mime: None, size: 2, bytes: b"hi".to_vec() },
        ],
    );
    let sent = s.session.sync.sent.len();
    s.composer_send(&host);
    let content: Vec<Value> = s.session.sync.sent[sent..]
        .iter()
        .find_map(|c| match c {
            client::ws::Command::Call { kind: troupe_protocol::ws::WsRequestType::SendPrompt, payload, .. } => payload["content"].as_array().cloned(),
            _ => None,
        })
        .expect("a prompt");
    assert_eq!(
        content,
        [
            json!({ "type": "text", "text": "look" }),
            json!({ "type": "image", "mimeType": "image/png", "data": "AQID" }),
            json!({ "type": "resource", "resource": { "uri": "attachment:///a.md", "mimeType": "text/markdown", "text": "hi" } }),
        ]
    );
    assert!(staged(&s, &host).is_empty());
}

#[test]
fn a_picked_image_past_10_mb_links_without_reading_it_whole() {
    let dir = Scratch::new("pick-big");
    let (mut s, host) = chat(true, true);
    let big = dir.file("big.bmp", &vec![0; attach::MAX_IMAGE_BYTES + 1]);
    s.attach_paths(&host, &[big]);
    assert!(matches!(&staged(&s, &host)[..], [Attachment::FileRef { preview_url: None, .. }]));
    assert_eq!(toasts(&s), [LINKED_INSTEAD]);
}

#[test]
fn a_desktop_launch_for_an_agent_without_images_links_the_images_by_path() {
    let mut s = crate::tests::showing_alpha();
    s.host_switcher.active_host_id = model::remote_cache::LOCAL_HOST_ID.to_owned();
    s.host_switcher.is_local_supervised = true;
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    let host = Host::Launcher("p-a".into());
    s.attach_files(&host, vec![ReadFile { name: "shot.png".into(), mime: Some("image/png".into()), size: 3, bytes: vec![1, 2, 3] }]);
    let send = ui::composer::compose(&Default::default(), &[], None, &staged(&s, &host)).ok().flatten().expect("a send");
    s.session.composer.launching =
        Some(crate::launch::Launch { project_id: "p-a".into(), pane: None, spawn: serde_json::Value::Null, worktree_progress: None, worktree: None, handoff: None, replaces: None, cwd: "/w/alpha".into(), config_id: "cfg".into(), send, saved: None });
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-9", "capabilities": { "promptCapabilities": { "image": false } }, "authMethods": [], "hostAuthReady": false }))));
    assert!(toasts(&s).is_empty(), "no refusal: {:?}", toasts(&s));
    let launch = s.session.composer.launching.clone().expect("the launch goes on");
    let ui::composer::Send::Blocks { wire, .. } = &launch.send else { panic!("blocks") };
    assert_eq!(wire[0]["type"], "resource_link");
    let all = staged(&s, &host);
    let [Attachment::FileRef { path, app_owned_temp: true, preview_url: Some(_), .. }] = all.as_slice() else {
        panic!("a temp link: {all:?}");
    };
    assert_eq!(std::fs::read(path).expect("the temp file"), [1, 2, 3]);
    s.session.composer.launching = None;
    s.remove_attachment(&host, 0);
    assert!(!std::path::Path::new(path).exists());
}

#[test]
fn a_transfer_file_seen_twice_attaches_once_like_data_transfer_files() {
    use super::{first_of_each, transfer_file_key};
    assert_eq!(transfer_file_key("a.png", 12.0, "image/png", 1_700_000_000_000.0), "a.png:12:image/png:1700000000000");
    let keys = [
        transfer_file_key("a.png", 12.0, "image/png", 1.0),
        transfer_file_key("b.txt", 3.0, "text/plain", 1.0),
        transfer_file_key("a.png", 12.0, "image/png", 1.0),
        transfer_file_key("a.png", 12.0, "image/png", 2.0),
    ];
    assert_eq!(first_of_each(&keys), [0, 1, 3], "the repeat drops; a different modification time stays");
}

#[test]
fn a_drop_on_the_composer_keeps_an_image_and_text_and_refuses_the_rest() {
    let dir = Scratch::new("drop-mix");
    let (mut s, host) = chat(true, true);
    let shot = dir.file("shot.png", &png(32));
    let notes = dir.file("notes.md", b"# hi");
    let pdf = dir.file("brief.pdf", b"%PDF-1.4");
    let big = dir.0.join("big.png");
    std::fs::File::create(&big).unwrap().set_len((attach::MAX_IMAGE_BYTES + 1) as u64).unwrap();
    s.composer_attachment(&host, AttachAct::Drop(vec![shot, notes, pdf, big, dir.0.clone()]));
    let kinds: Vec<_> = staged(&s, &host)
        .iter()
        .map(|a| match a {
            Attachment::Image { .. } => "image",
            Attachment::FileEmbed { text, .. } => {
                assert_eq!(text, "# hi");
                "embed"
            }
            Attachment::FileRef { .. } => "ref",
            Attachment::FileBlob { .. } => "blob",
        })
        .collect();
    assert_eq!(kinds, ["image", "embed"]);
    assert_eq!(toasts(&s), [TOO_LARGE, UNSUPPORTED]);
}

#[test]
fn a_large_dropped_image_is_not_read_on_the_calling_thread() {
    let dir = Scratch::new("drop-bg");
    let (mut s, host) = chat(true, true);
    s.waker = Some(std::sync::Arc::new(|| {}));
    let big = dir.file("big.png", &png(super::BACKGROUND_READ + 8));
    s.attach_dropped(&host, &[big]);
    assert!(staged(&s, &host).is_empty(), "the drop returns before the read finishes");
    let started = std::time::Instant::now();
    while staged(&s, &host).is_empty() && started.elapsed() < std::time::Duration::from_secs(5) {
        s.drain_attachments();
        if staged(&s, &host).is_empty() {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    let all = staged(&s, &host);
    let [Attachment::Image { base64, .. }] = all.as_slice() else { panic!("an image: {all:?}") };
    assert_eq!(attach::base64_bytes(base64), super::BACKGROUND_READ + 8);
}

#[test]
fn the_web_hit_test_picks_the_composer_under_the_pointer() {
    let chat = Host::Chat("chat-1".into());
    let launcher = Host::Launcher("p-a".into());
    let zones = [
        super::DropZone { host: launcher.clone(), epoch: 1, rect: [0.0, 0.0, 400.0, 200.0] },
        super::DropZone { host: chat.clone(), epoch: 2, rect: [100.0, 500.0, 600.0, 160.0] },
    ];
    assert_eq!(super::zone_at(&zones, 20.0, 20.0).map(|z| z.host.clone()), Some(launcher));
    assert_eq!(super::zone_at(&zones, 200.0, 560.0).map(|z| z.epoch), Some(2));
    assert!(super::zone_at(&zones, 900.0, 10.0).is_none(), "a drop outside every composer attaches nothing");
}

fn open_chat(size: (f32, f32)) -> rune::Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    s.session.host = Some(crate::host::Host::quiet());
    s.install_new_chat("chat-1", "agent-1");
    s.session.chat.acp.agents.insert(
        "agent-1".into(),
        json!({ "capabilities": { "promptCapabilities": { "image": true, "embeddedContext": true } } }),
    );
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
    let mut rt = rune::Runtime::new(s, crate::view, size, rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.05);
    rt
}

fn drop_on(rt: &mut rune::Runtime<State>, key: &str, paths: Vec<PathBuf>) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.drag_files(paths.clone(), Some((x, y)));
    rt.frame(0.016);
    rt.frame(0.016);
    rt.drop_files(paths, Some((x, y)));
    rt.frame(0.016);
    rt.frame(0.016);
}

fn text_file() -> ReadFile {
    ReadFile { name: "a.txt".into(), mime: Some("text/plain".into()), size: 2, bytes: b"hi".to_vec() }
}

#[test]
fn a_web_pick_from_the_attach_row_hands_focus_back_on_the_next_poll() {
    let (mut s, host) = chat(true, true);
    let mut picked = s.pick_answer(&host, true);
    picked.files = vec![text_file()];
    s.session.composer.attach.inbox.borrow_mut().push(picked);
    assert!(s.drain_attachments(), "the picker's answer is a poll change");
    assert_eq!(staged(&s, &host).len(), 1, "the picked file stages");
    assert_eq!(s.take_pick_refocus(), Some(host.clone()), "the poll focuses the prompt once");
    assert_eq!(s.take_pick_refocus(), None, "and only once");

    let cancelled = s.pick_answer(&host, true);
    s.session.composer.attach.inbox.borrow_mut().push(cancelled);
    assert!(s.drain_attachments(), "a cancel is a poll change too");
    assert_eq!(s.take_pick_refocus(), Some(host), "a cancel hands the prompt back as well");
}

#[test]
fn a_web_pick_from_the_phone_sheet_leaves_the_prompt_unfocused() {
    let (mut s, host) = chat(true, true);
    let mut picked = s.pick_answer(&host, false);
    picked.files = vec![text_file()];
    s.session.composer.attach.inbox.borrow_mut().push(picked);
    assert!(s.drain_attachments(), "the picker's answer is a poll change");
    assert_eq!(staged(&s, &host).len(), 1, "the picked file stages");
    assert_eq!(s.take_pick_refocus(), None, "no keyboard pops up after a pick");

    let cancelled = s.pick_answer(&host, false);
    s.session.composer.attach.inbox.borrow_mut().push(cancelled);
    assert!(s.drain_attachments(), "a cancel is a poll change too");
    assert_eq!(s.take_pick_refocus(), None, "no keyboard pops up after a cancel");
}

#[test]
fn the_attach_row_hands_focus_back_to_the_prompt() {
    let mut rt = open_chat((1280.0, 800.0));
    let host = Host::Chat("chat-1".into());
    rt.update_if(|s, tx| {
        s.composer_add(&host, "attach", tx);
        true
    });
    rt.frame(0.06);
    rt.frame(0.08);
    let mut focused = None;
    rt.update(|_, tx| focused = tx.focused().map(str::to_owned));
    assert_eq!(
        focused.as_deref(),
        Some("composer-chat-chat-1-field"),
        "the picker leaves the prompt focused, so Enter sends"
    );
}

#[test]
fn an_os_drop_on_the_chat_composer_shows_the_overlay_then_stages_the_file() {
    let dir = Scratch::new("os-chat");
    let notes = dir.file("notes.md", b"# hi");
    let mut rt = open_chat((1280.0, 800.0));
    let key = "composer-chat-chat-1-tray";
    let (x, y) = rt.find(key).expect("the chat composer");
    rt.drag_files(vec![notes.clone()], Some((x, y)));
    rt.frame(0.016);
    rt.frame(0.016);
    assert!(crate::tests::present(&rt, "composer-chat-chat-1-drop-overlay"), "Drop files to attach");
    assert_eq!(rt.drop_hovered().as_deref(), Some(key));
    rt.drop_files(vec![notes], Some((x, y)));
    rt.frame(0.016);
    rt.frame(0.016);
    assert!(!crate::tests::present(&rt, "composer-chat-chat-1-drop-overlay"), "the overlay hides on the drop");
    let host = Host::Chat("chat-1".into());
    assert!(matches!(staged(&rt.state, &host).as_slice(), [Attachment::FileEmbed { .. }]));
    rt.drop_files(vec![dir.file("other.md", b"x")], Some((4.0, 4.0)));
    rt.frame(0.016);
    assert_eq!(staged(&rt.state, &host).len(), 1, "a drop outside the composer attaches nothing");
}

#[test]
fn an_os_drop_on_the_phone_composer_stages_the_file() {
    let dir = Scratch::new("os-phone");
    let notes = dir.file("notes.md", b"phone");
    let mut rt = open_chat((390.0, 844.0));
    drop_on(&mut rt, "composer-chat-chat-1-tray", vec![notes]);
    let host = Host::Chat("chat-1".into());
    assert!(matches!(staged(&rt.state, &host).as_slice(), [Attachment::FileEmbed { .. }]));
}

#[test]
fn an_os_drop_on_the_launcher_stages_the_file_there() {
    let dir = Scratch::new("os-launch");
    let notes = dir.file("notes.md", b"launch");
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    s.session.host = Some(crate::host::Host::quiet());
    s.session.composer.picked_read = true;
    let mut rt = rune::Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.05);
    drop_on(&mut rt, "composer-launcher-p-a-tray", vec![notes]);
    let host = Host::Launcher("p-a".into());
    assert!(matches!(staged(&rt.state, &host).as_slice(), [Attachment::FileEmbed { .. }]), "the launcher takes the drop");
    assert!(staged(&rt.state, &Host::Chat("chat-1".into())).is_empty());
}

/// A desktop whose active host is a remote one: the paths and temp files of this machine mean
/// nothing to its server, so files stage as the web stages them.
fn remote_chat(image: bool, embed: bool) -> (State, Host) {
    let (mut s, host) = chat(image, embed);
    s.host_switcher.active_host_id = "host-remote".to_owned();
    s.host_switcher.is_local_supervised = false;
    (s, host)
}

#[test]
fn temp_files_are_written_only_for_a_server_on_this_machine() {
    let (s, host) = chat(false, true);
    assert!(s.attach_caps(&host).temp_files, "the desktop on its own server");
    let (s, host) = remote_chat(false, true);
    assert!(!s.attach_caps(&host).temp_files, "a remote host cannot read this machine's temp folder");
}

#[test]
fn a_picked_image_for_a_remote_host_goes_inline_or_is_refused_never_linked_by_path() {
    let dir = Scratch::new("pick-remote-image");
    let path = dir.file("shot.png", &png(64));
    let (mut s, host) = remote_chat(true, true);
    s.attach_paths(&host, std::slice::from_ref(&path));
    let all = staged(&s, &host);
    let [Attachment::Image { base64, .. }] = all.as_slice() else { panic!("inline bytes: {all:?}") };
    assert_eq!(attach::base64_bytes(base64), 64);
    let (mut s, host) = remote_chat(false, true);
    s.attach_paths(&host, &[path]);
    assert!(staged(&s, &host).is_empty(), "no path link, no temp file");
    assert_eq!(toasts(&s), [NO_IMAGES]);
}

#[test]
fn a_picked_text_file_for_a_remote_host_is_embedded_not_linked_by_path() {
    let dir = Scratch::new("pick-remote-text");
    let code = dir.file("main.rs", b"fn main() {}");
    let (mut s, host) = remote_chat(true, true);
    s.attach_paths(&host, &[code]);
    let all = staged(&s, &host);
    let [Attachment::FileEmbed { text, .. }] = all.as_slice() else { panic!("an embed: {all:?}") };
    assert_eq!(text, "fn main() {}");
    let (mut s, host) = remote_chat(true, false);
    s.attach_paths(&host, &[dir.0.join("main.rs")]);
    assert!(staged(&s, &host).is_empty());
    assert_eq!(toasts(&s), [attach::NO_EMBED_REMOTE], "an agent that embeds nothing gets no path either, and no advice to link one");
}

#[test]
fn a_dropped_image_for_a_remote_host_writes_no_temp_file() {
    let dir = Scratch::new("drop-remote");
    let shot = dir.file("shot.png", &png(64));
    let (mut s, host) = remote_chat(false, true);
    s.attach_dropped(&host, &[shot.clone()]);
    assert!(staged(&s, &host).is_empty());
    assert_eq!(toasts(&s), [NO_IMAGES]);
    let (mut s, host) = chat(false, true);
    s.attach_dropped(&host, &[shot.clone()]);
    let all = staged(&s, &host);
    let [Attachment::FileRef { path, app_owned_temp: false, .. }] = all.as_slice() else { panic!("a link: {all:?}") };
    assert_eq!(path, &shot.to_string_lossy(), "the local server reads the file where it lies");
}

#[test]
fn the_apps_poll_hands_focus_back_to_the_prompt_after_a_web_pick() {
    let mut rt = open_chat((1280.0, 800.0));
    let host = crate::composer::Host::Chat("chat-1".into());
    let focused = |rt: &mut rune::Runtime<State>| {
        let mut key = None;
        rt.update(|_, tx| key = tx.focused().map(str::to_owned));
        key
    };
    rt.update_if(|s, tx| {
        tx.blur();
        let cancelled = s.pick_answer(&host, true);
        s.session.composer.attach.inbox.borrow_mut().push(cancelled);
        true
    });
    rt.frame(0.1);
    let field = format!("{}-field", host.key());
    assert_ne!(focused(&mut rt).as_deref(), Some(field.as_str()));
    crate::tests::polled(&mut rt);
    assert_eq!(focused(&mut rt).as_deref(), Some(field.as_str()));
}

#[test]
fn where_two_composers_overlap_the_one_on_top_takes_the_drop() {
    let zone = |id: &str| super::DropZone { host: Host::Chat(id.into()), epoch: 1, rect: [0.0, 0.0, 400.0, 200.0] };
    let zones = [zone("below"), zone("above")];
    assert_eq!(super::zone_at(&zones, 20.0, 20.0).map(|z| z.host.clone()), Some(Host::Chat("above".into())));
}

#[test]
fn a_drop_whose_chat_closed_while_it_was_read_is_dropped() {
    let dir = Scratch::new("drop-closed");
    let (mut s, host) = chat(true, true);
    s.waker = Some(std::sync::Arc::new(|| {}));
    s.draft_mut(&host).edit.insert("kept");
    s.attach_dropped(&host, &[dir.file("big.png", &png(super::BACKGROUND_READ + 8))]);
    let mounted = s.host_mount_epoch(&host);
    s.invalidate_pending_attach_reads(&host);
    assert_ne!(s.host_mount_epoch(&host), mounted);
    let started = std::time::Instant::now();
    while s.session.composer.attach.reads.lock().expect("the reads").is_empty() {
        assert!(started.elapsed() < std::time::Duration::from_secs(10), "the file is read");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    s.drain_attachments();
    assert!(s.session.composer.attach.reads.lock().expect("the reads").is_empty(), "the read was taken");
    assert!(staged(&s, &host).is_empty(), "the kept draft takes nothing");
}

#[test]
fn a_tile_of_the_phones_sheet_leaves_the_keyboard_closed() {
    let mut rt = open_chat((390.0, 844.0));
    let host = Host::Chat("chat-1".into());
    rt.update_if(|s, tx| {
        tx.blur();
        s.open_add_sheet(&host);
        true
    });
    for n in 1..20 {
        rt.frame(0.1 * f64::from(n));
    }
    crate::tests::tap(&mut rt, "add-tile-files");
    rt.frame(2.5);
    let mut focused = None;
    rt.update(|_, tx| focused = tx.focused().map(str::to_owned));
    assert_ne!(focused, Some(format!("{}-field", host.key())));
}
