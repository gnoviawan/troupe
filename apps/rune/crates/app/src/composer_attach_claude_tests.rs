use std::path::PathBuf;

use serde_json::{Value, json};
use ui::composer::Attachment;

use super::ReadFile;
use crate::State;
use crate::composer::Host;

const CLAUDE: &str = "acp-registry:claude-acp";
const CODEX: &str = "acp-registry:codex-acp";
const PDF: &[u8] = b"%PDF-1.7\n%%EOF\n";
const SVG: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>";
const MIB: usize = 1024 * 1024;

fn agents() -> Value {
    json!([{ "id": CLAUDE, "name": "Claude Agent", "command": "claude-agent-acp" }, { "id": CODEX, "name": "Codex", "command": "codex-acp" }])
}

fn chat(config: &str, local: bool) -> (State, Host) {
    let mut s = crate::tests::loaded();
    s.host_switcher.active_host_id = if local { model::remote_cache::LOCAL_HOST_ID } else { "host-remote" }.to_owned();
    s.host_switcher.is_local_supervised = local;
    s.install_new_chat("chat-1", "agent-1");
    s.session.chat.loaded.insert("chat-1".into());
    s.session.chat.acp.agents.insert("agent-1".into(), json!({ "capabilities": { "promptCapabilities": { "image": true, "embeddedContext": true } } }));
    s.session.composer.namespaces.insert("chat-1".into(), format!("config:{config}"));
    (s, Host::Chat("chat-1".into()))
}

fn file(name: &str, mime: Option<&str>, bytes: &[u8]) -> ReadFile {
    ReadFile { name: name.into(), mime: mime.map(str::to_owned), size: bytes.len(), bytes: bytes.to_vec() }
}

fn toasts(s: &State) -> Vec<String> {
    s.toasts.visible().iter().map(|t| t.title.clone()).collect()
}

fn staged(s: &State, host: &Host) -> Vec<Attachment> {
    s.draft(host).map(|d| d.attachments.clone()).unwrap_or_default()
}

fn blocks(s: &State, host: &Host) -> Vec<Value> {
    staged(s, host).iter().map(Attachment::block).collect()
}

fn sent(s: &mut State, host: &Host) -> Option<Vec<Value>> {
    let from = s.session.sync.sent.len();
    s.composer_send(host);
    s.session.sync.sent[from..].iter().find_map(|c| match c {
        client::ws::Command::Call { kind: troupe_protocol::ws::WsRequestType::SendPrompt, payload, .. } => payload["content"].as_array().cloned(),
        _ => None,
    })
}

fn pdf_block(name: &str) -> Value {
    json!({ "type": "resource", "resource": { "uri": format!("attachment:///{name}"), "mimeType": "application/pdf", "blob": ui::composer::base64(PDF) } })
}

fn svg_block() -> Value {
    json!({ "type": "resource", "resource": { "uri": "attachment:///logo.svg", "mimeType": "image/svg+xml", "text": String::from_utf8_lossy(SVG) } })
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("troupe-claude-attach-{name}-{}", std::process::id()));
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

#[test]
fn claude_inlines_only_the_images_it_reads() {
    let (mut s, host) = chat(CLAUDE, false);
    let files = [("a.png", "image/png"), ("b.jpg", "image/jpg"), ("c.gif", "image/gif"), ("d.webp", "image/webp")];
    s.attach_files(&host, files.iter().map(|(n, m)| file(n, Some(m), b"abc")).collect());
    let mimes: Vec<Value> = blocks(&s, &host).iter().map(|b| b["mimeType"].clone()).collect();
    assert_eq!(mimes, ["image/png", "image/jpeg", "image/gif", "image/webp"]);
    assert!(blocks(&s, &host).iter().all(|b| b["type"] == "image"));

    for local in [true, false] {
        let (mut s, host) = chat(CLAUDE, local);
        s.attach_files(&host, vec![file("e.bmp", Some("image/bmp"), b"BM"), file("f.heic", Some("image/heic"), b"x")]);
        assert!(staged(&s, &host).is_empty());
        assert_eq!(toasts(&s), ["Claude can't read this image type. Use PNG, JPEG, GIF or WebP."]);
    }
}

#[test]
fn claude_gets_an_svg_as_text_and_a_pdf_as_a_blob() {
    let (mut s, host) = chat(CLAUDE, false);
    s.attach_files(&host, vec![file("logo.svg", Some("image/svg+xml"), SVG), file("my brief.pdf", Some("application/pdf"), PDF)]);
    assert!(staged(&s, &host).iter().all(|a| !a.has_preview()));
    assert_eq!(staged(&s, &host).get(1).and_then(Attachment::size), Some(PDF.len()));
    assert_eq!(sent(&mut s, &host), Some(vec![svg_block(), pdf_block("my%20brief.pdf")]));
    let shown = model::chat_media::attachments(&s.session.chat.acp.messages["chat-1"][0].blocks);
    assert_eq!(shown[1], model::chat_media::Attachment::File { name: "my brief.pdf".into(), mime: Some("application/pdf".into()) });
}

#[test]
fn picked_and_dropped_files_follow_the_same_rules() {
    let dir = Scratch::new("paths");
    let paths = [dir.file("logo.svg", SVG), dir.file("brief.pdf", PDF), dir.file("e.bmp", b"BM")];
    for pick in [true, false] {
        let (mut s, host) = chat(CLAUDE, true);
        if pick { s.attach_paths(&host, &paths) } else { s.attach_dropped(&host, &paths) }
        assert_eq!(blocks(&s, &host), [svg_block(), pdf_block("brief.pdf")], "picked: {pick}");
        assert_eq!(toasts(&s).len(), 1);
    }
}

#[test]
fn pdfs_of_one_message_share_a_5_mb_cap() {
    let mut big = PDF.to_vec();
    big.resize(3 * MIB, b' ');
    let (mut s, host) = chat(CLAUDE, false);
    s.attach_files(&host, vec![file("a.pdf", None, &big), file("b.pdf", None, &big)]);
    assert_eq!(staged(&s, &host).len(), 1, "the second of one batch is over");
    assert_eq!(toasts(&s), ["PDF too large (max 5 MB per message)"]);
    s.attach_files(&host, vec![file("c.pdf", None, &big)]);
    assert_eq!(staged(&s, &host).len(), 1, "and so is a later one");

    let (mut s, host) = chat(CLAUDE, false);
    s.attach_files(&host, vec![file("fake.pdf", Some("application/pdf"), b"not a pdf")]);
    assert!(staged(&s, &host).is_empty());
    assert_eq!(toasts(&s), ["This file is not a valid PDF"]);
}

#[test]
fn other_agents_keep_their_rules() {
    let (mut s, host) = chat(CODEX, false);
    s.attach_files(&host, vec![file("logo.svg", Some("image/svg+xml"), SVG), file("brief.pdf", Some("application/pdf"), PDF)]);
    assert_eq!(blocks(&s, &host)[0]["type"], "image");
    assert_eq!(toasts(&s), [ui::composer::attach::UNSUPPORTED]);
}

#[test]
fn a_custom_config_that_runs_the_adapter_counts_as_claude() {
    let (mut s, host) = chat("mine", false);
    s.agents_loaded(Some(json!([{ "id": "mine", "name": "Mine", "command": "npx", "args": ["-y", "@agentclientprotocol/claude-agent-acp"] }])));
    s.attach_files(&host, vec![file("brief.pdf", None, PDF)]);
    assert_eq!(blocks(&s, &host), [pdf_block("brief.pdf")]);
}

fn arm(s: &mut State, config: &str) {
    s.session.chat.acp.sessions.get_mut("chat-1").expect("chat").rest.insert("switching".into(), json!({ "toConfigId": config }));
}

#[test]
fn send_checks_what_was_staged_for_another_agent() {
    let (mut s, host) = chat(CLAUDE, false);
    s.attach_files(&host, vec![file("brief.pdf", None, PDF)]);
    arm(&mut s, CODEX);
    assert_eq!(sent(&mut s, &host), None);
    assert_eq!(staged(&s, &host).len(), 1, "the draft stays");
    assert_eq!(toasts(&s), ["Only Claude reads attached PDFs. Remove the PDF or switch to Claude."]);

    let (mut s, host) = chat(CODEX, false);
    s.attach_files(&host, vec![file("logo.svg", Some("image/svg+xml"), SVG)]);
    s.session.composer.namespaces.insert("chat-1".into(), format!("config:{CLAUDE}"));
    assert_eq!(sent(&mut s, &host), Some(vec![svg_block()]), "an SVG staged inline goes as text");

    let (mut s, host) = chat(CODEX, false);
    s.attach_files(&host, vec![file("e.bmp", Some("image/bmp"), b"BM")]);
    s.session.composer.namespaces.insert("chat-1".into(), format!("config:{CLAUDE}"));
    assert_eq!(sent(&mut s, &host), None);
    assert_eq!(staged(&s, &host).len(), 1);
}

#[test]
fn the_launcher_follows_its_picked_agent() {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    s.agents_loaded(Some(agents()));
    s.session.composer.picked = Some(CLAUDE.into());
    s.session.composer.picked_read = true;
    let host = Host::Launcher("p-a".into());
    s.attach_files(&host, vec![file("brief.pdf", None, PDF)]);
    assert_eq!(blocks(&s, &host), [pdf_block("brief.pdf")]);
    s.session.composer.picked = Some(CODEX.into());
    s.launch_from(&host);
    assert!(s.session.composer.launching.is_none());
    assert_eq!(toasts(&s), ["Only Claude reads attached PDFs. Remove the PDF or switch to Claude."]);
}
