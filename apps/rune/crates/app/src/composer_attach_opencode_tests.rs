use std::path::PathBuf;

use serde_json::{Value, json};
use ui::composer::Attachment;
use ui::composer::attach_opencode as rules;

use super::ReadFile;
use crate::State;
use crate::composer::Host;

const PDF: &[u8] = b"%PDF-1.7\n%%EOF\n";
const MIB: usize = 1024 * 1024;

fn chat(local: bool, opencode: bool) -> (State, Host) {
    let mut s = crate::tests::loaded();
    s.host_switcher.active_host_id = if local { model::remote_cache::LOCAL_HOST_ID } else { "host-remote" }.to_owned();
    s.host_switcher.is_local_supervised = local;
    s.install_new_chat("chat-1", "agent-1");
    s.session.chat.loaded.insert("chat-1".into());
    mark(&mut s, opencode);
    s.session.composer.namespaces.insert("chat-1".into(), "config:acp-registry:opencode".into());
    (s, Host::Chat("chat-1".into()))
}

fn mark(s: &mut State, opencode: bool) {
    let mut caps = json!({ "promptCapabilities": { "image": true, "embeddedContext": true } });
    if opencode {
        caps["_meta"] = json!({ "troupe/opencode": { "version": "2.7.0" } });
    }
    s.session.chat.acp.agents.insert("agent-1".into(), json!({ "capabilities": caps }));
}

fn file(name: &str, mime: &str, bytes: &[u8]) -> ReadFile {
    ReadFile { name: name.into(), mime: Some(mime.into()), size: bytes.len(), bytes: bytes.to_vec() }
}

fn toasts(s: &State) -> Vec<String> {
    s.toasts.visible().iter().map(|t| t.title.clone()).collect()
}

fn staged(s: &State, host: &Host) -> Vec<Attachment> {
    s.draft(host).map(|d| d.attachments.clone()).unwrap_or_default()
}

fn sent(s: &mut State, host: &Host) -> Option<Vec<Value>> {
    let from = s.session.sync.sent.len();
    s.composer_send(host);
    s.session.sync.sent[from..].iter().find_map(|c| match c {
        client::ws::Command::Call { kind: troupe_protocol::ws::WsRequestType::SendPrompt, payload, .. } => payload["content"].as_array().cloned(),
        _ => None,
    })
}

fn pdf_block() -> Value {
    json!({ "type": "resource", "resource": { "uri": "attachment:///brief.pdf", "mimeType": "application/pdf", "blob": ui::composer::base64(PDF) } })
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("troupe-opencode-attach-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }

    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn opencode_takes_a_pdf_and_refuses_images_it_drops() {
    let (mut s, host) = chat(false, true);
    s.attach_files(&host, vec![file("brief.pdf", "application/pdf", PDF), file("e.bmp", "image/bmp", b"BM"), file("z.png", "image/png", b"")]);
    assert_eq!(toasts(&s), [rules::IMAGE_TYPE, rules::EMPTY_IMAGE]);
    assert_eq!(sent(&mut s, &host), Some(vec![pdf_block()]));
}

#[test]
fn picked_and_dropped_files_follow_the_same_rules() {
    let dir = Scratch::new("paths");
    let paths = [dir.file("brief.pdf", PDF), dir.file("e.bmp", b"BM"), dir.file("z.png", b"")];
    for pick in [true, false] {
        let (mut s, host) = chat(true, true);
        if pick { s.attach_paths(&host, &paths) } else { s.attach_dropped(&host, &paths) }
        assert_eq!(staged(&s, &host).iter().map(Attachment::block).collect::<Vec<_>>(), [pdf_block()], "picked: {pick}");
        assert_eq!(toasts(&s).len(), 2);
    }
}

#[test]
fn a_larger_local_pdf_is_linked_without_a_preview() {
    let dir = Scratch::new("large");
    let mut big = PDF.to_vec();
    big.resize(6 * MIB, b' ');
    let (mut s, host) = chat(true, true);
    s.attach_paths(&host, &[dir.file("big.pdf", &big)]);
    let held = staged(&s, &host);
    assert_eq!(held[0].block()["type"], "resource_link");
    assert!(!held[0].has_preview());
}

#[test]
fn attachments_of_one_message_share_a_cap() {
    let image = vec![7u8; 3 * MIB];
    let two = || vec![file("a.png", "image/png", &image), file("b.png", "image/png", &image)];
    let (mut s, host) = chat(false, true);
    s.attach_files(&host, two());
    assert_eq!(staged(&s, &host).len(), 1);
    assert_eq!(toasts(&s), [rules::TOO_MUCH]);

    let (mut s, host) = chat(true, true);
    s.attach_files(&host, two());
    let held = staged(&s, &host);
    assert_eq!(held[1].block()["type"], "resource_link");
    s.remove_attachment(&host, 1);
}

#[test]
fn a_send_stops_for_an_image_staged_earlier() {
    let (mut s, host) = chat(false, false);
    s.attach_files(&host, vec![file("e.bmp", "image/bmp", b"BM")]);
    assert_eq!(staged(&s, &host).len(), 1, "an agent without the adapter keeps the old rules");
    mark(&mut s, true);
    assert_eq!(sent(&mut s, &host), None);
    assert_eq!(toasts(&s), [rules::STAGED_IMAGE_TYPE]);
}

#[test]
fn the_launcher_takes_a_pdf_before_opencode_runs() {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    s.agents_loaded(Some(json!([{ "id": "acp-registry:opencode", "name": "OpenCode", "command": "opencode", "args": ["acp"] }])));
    s.session.composer.picked = Some("acp-registry:opencode".into());
    s.session.composer.picked_read = true;
    let host = Host::Launcher("p-a".into());
    s.attach_files(&host, vec![file("brief.pdf", "application/pdf", PDF)]);
    assert_eq!(staged(&s, &host)[0].block(), pdf_block());
    let send = ui::composer::Send::Blocks { wire: vec![pdf_block()], display: None };
    s.session.composer.launching = Some(crate::launch::Launch { project_id: "p-a".into(), pane: None, spawn: Value::Null, worktree_progress: None, worktree: None, handoff: None, replaces: None, cwd: "/w/alpha".into(), config_id: "acp-registry:opencode".into(), send, saved: None });
    let caps = json!({ "promptCapabilities": { "image": true, "embeddedContext": true }, "_meta": { "troupe/opencode": { "version": "2.7.0" } } });
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-9", "capabilities": caps, "authMethods": [], "hostAuthReady": false }))));
    assert!(toasts(&s).is_empty(), "no refusal: {:?}", toasts(&s));
    assert!(s.session.composer.launching.is_some());
}
