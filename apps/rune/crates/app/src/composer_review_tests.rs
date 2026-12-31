//! The independent review's findings on the composer: pasted image limits and the agent's
//! image support, the chat's own folder and agent, Explorer without a folder, and the
//! launcher's draft while its chat starts.

use rune::{ClipboardContent, ClipboardImage};
use serde_json::json;
use ui::composer::menu;

use crate::composer::Host;
use crate::composer_agents::{MAX_IMAGE_BYTES, NO_IMAGES};
use crate::tests::loaded;

/// A PNG of `len` bytes: a 1 by 1 header, then padding.
fn png(len: usize) -> ClipboardContent {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x01\0\0\0\x01".to_vec();
    bytes.resize(len, 0);
    ClipboardContent::new("").with_image(ClipboardImage::from_png(bytes).expect("a PNG"))
}

fn chat() -> (crate::State, Host) {
    let mut s = loaded();
    s.install_new_chat("chat-1", "agent-1");
    (s, Host::Chat("chat-1".into()))
}

fn toasts(s: &crate::State) -> Vec<String> {
    s.toasts.visible().iter().map(|t| t.title.clone()).collect()
}

fn mention_labels(s: &mut crate::State, host: &Host) -> Vec<String> {
    s.draft_mut(host).edit.insert("@");
    let view = s.menu_view(host).expect("the mention menu is open");
    menu::flat(&view.sections).into_iter().map(|i| i.label.clone()).collect()
}

#[test]
fn a_pasted_image_over_10_mb_is_refused_as_an_image_too_large() {
    let (mut s, host) = chat();
    assert!(s.composer_paste(&host, &png(MAX_IMAGE_BYTES + 1)));
    assert!(s.draft(&host).is_none_or(|d| d.attachments.is_empty()));
    assert_eq!(toasts(&s), ["Image too large (max 10 MB)"], "`handlePaste`'s own toast");
    assert!(s.composer_paste(&host, &png(MAX_IMAGE_BYTES)));
    assert_eq!(s.draft(&host).map(|d| d.attachments.len()), Some(1), "10 MB itself is allowed");
}

#[test]
fn an_agent_without_image_prompts_refuses_a_pasted_image_on_the_web() {
    let (mut s, host) = chat();
    // The web, and a desktop on a remote host, have no temp file to link the image by path
    // (the desktop's own server is in composer_attach_tests).
    s.session.chat.acp.agents.insert("agent-1".into(), json!({ "capabilities": { "promptCapabilities": { "image": false } } }));
    assert!(s.composer_paste(&host, &png(64)));
    assert!(s.draft(&host).is_none_or(|d| d.attachments.is_empty()));
    assert_eq!(toasts(&s), [NO_IMAGES]);
    s.session.chat.acp.agents.insert("agent-1".into(), json!({ "capabilities": { "promptCapabilities": { "image": true } } }));
    assert!(s.composer_paste(&host, &png(64)));
    assert_eq!(s.draft(&host).map(|d| d.attachments.len()), Some(1));
}

#[test]
fn a_launch_with_an_image_for_an_agent_without_images_keeps_the_draft() {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    s.session.composer.launching = Some(crate::launch::Launch {
        project_id: "p-a".into(),
        pane: None,
        spawn: serde_json::Value::Null,
        worktree_progress: None, worktree: None, handoff: None, replaces: None,
        cwd: "/w/alpha".into(),
        config_id: "cfg".into(),
        send: ui::composer::Send::Blocks {
            wire: vec![json!({ "type": "image", "mimeType": "image/png", "data": "AA==" })],
            display: None,
        },
        saved: None,
    });
    let sent = s.session.sync.sent.len();
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-9", "capabilities": { "promptCapabilities": { "image": false } }, "authMethods": [], "hostAuthReady": false }))));
    assert!(s.session.composer.launching.is_none());
    let kinds: Vec<_> = s.session.sync.sent[sent..]
        .iter()
        .filter_map(|c| match c {
            client::ws::Command::Call { kind, payload, .. } => Some((*kind, payload["agentId"].clone())),
            _ => None,
        })
        .collect();
    assert_eq!(kinds, [(troupe_protocol::ws::WsRequestType::KillAgent, json!("agent-9"))], "no session is created, and the agent is killed");
    assert_eq!(toasts(&s), [NO_IMAGES]);
    assert!(s.session.chat.acp.agents.contains_key("agent-9"), "the spawn reply registers the agent");
}

#[test]
fn a_worktree_chat_reads_mentions_from_its_own_folder_and_skills_from_the_projects() {
    let (mut s, host) = chat();
    let mut list = s.session.chats.list().to_vec();
    list[0].cwd = Some("/w/alpha-wt".into());
    s.session.chats.replace(list);
    assert_eq!(s.root_of(&host).as_deref(), Some("/w/alpha-wt"));
    let view_root = mention_labels(&mut s, &host);
    assert!(view_root.contains(&"Explorer".to_owned()));
    let view = s.menu_view(&host).expect("menu");
    let explorer = menu::flat(&view.sections).into_iter().find(|i| i.label == "Explorer").expect("row").clone();
    assert_eq!(explorer.description.as_deref(), Some("Files and folders in alpha-wt/"));

    // `.agents` is in no worktree.
    s.draft_mut(&host).edit = rune::TextEdit::new("/");
    s.composer_changed(&host);
    assert!(s.session.composer.skills_loading.contains("/w/alpha"), "{:?}", s.session.composer.skills_loading);
    let skill: ui::composer::menu::Skill = serde_json::from_value(json!({ "name": "tidy", "description": "", "path": "/w/alpha/.agents/skills/tidy/SKILL.md" })).expect("a skill");
    s.session.composer.skills.insert("/w/alpha".into(), vec![skill]);
    let view = s.menu_view(&host).expect("menu");
    assert!(menu::flat(&view.sections).iter().any(|item| item.label.contains("tidy")));
    assert_eq!(s.skill_paths(&host).first().map(|(name, _)| name.as_str()), Some("tidy"), "a send finds its file");
}

#[test]
fn a_chat_with_no_folder_offers_no_explorer() {
    let mut s = loaded();
    s.install_new_chat("chat-q", "agent-1");
    let host = Host::Chat("chat-q".into());
    assert_eq!(s.root_of(&host), None);
    assert_eq!(mention_labels(&mut s, &host), ["Conversations"]);
}

#[test]
fn a_chat_chip_names_the_chats_own_agent_not_the_launcher_pick() {
    let (mut s, host) = chat();
    s.agents_loaded(Some(json!([{ "id": "cfg-a", "name": "A" }, { "id": "cfg-b", "name": "B" }])));
    s.last_agent_loaded(Some(json!({ "agentId": "cfg-a", "mode": "acp" })));
    s.session.composer.namespaces.insert("chat-1".into(), "f3a9c2".into());
    assert_eq!(s.agent_label(&host), None, "a namespace that names no config shows no agent");
    s.session.chat.acp.config_to_live_agent.insert("cfg-b\0/w/alpha\0p-a".into(), json!("agent-1"));
    assert_eq!(s.agent_label(&host).as_deref(), Some("B"), "the live agent's config");
}

#[test]
fn the_launcher_draft_takes_no_edits_while_its_chat_starts() {
    let mut s = loaded();
    let host = Host::Launcher("p-a".into());
    s.draft_mut(&host).edit.insert("go");
    s.session.composer.launching = Some(crate::launch::Launch {
        project_id: "p-a".into(),
        pane: None,
        spawn: serde_json::Value::Null,
        worktree_progress: None, worktree: None, handoff: None, replaces: None,
        cwd: "/w/alpha".into(),
        config_id: "cfg".into(),
        send: ui::composer::Send::Text { text: "go".into() },
        saved: None,
    });
    let mut tx = rune::Tx::default();
    s.composer_add(&host, "@", &mut tx);
    s.composer_add(&host, "browser", &mut tx);
    assert!(s.composer_paste(&host, &png(64)));
    s.open_add_sheet(&host);
    let draft = s.draft(&host).expect("draft");
    assert_eq!(draft.edit.text, "go");
    assert!(draft.attachments.is_empty());
    assert!(!s.overlays.is_open(crate::composer_sheet::ADD_SHEET));
}
