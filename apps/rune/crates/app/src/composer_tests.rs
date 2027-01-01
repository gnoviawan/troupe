use client::ws::Command;
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;
use ui::composer::field::{put_pill, trigger};
use ui::composer::menu::{self, Item, Row, Skill};
use ui::composer::{Pill, view::MenuView};

use super::Host;
use crate::tests::loaded;

fn prompts(s: &crate::State) -> Vec<Value> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call {
                kind: WsRequestType::SendPrompt,
                payload,
                ..
            } => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

fn chat() -> (crate::State, Host) {
    let mut s = loaded();
    s.install_new_chat("chat-1", "agent-1");
    (s, Host::Chat("chat-1".into()))
}

#[test]
fn send_dispatches_the_composed_prompt_through_the_model() {
    let (mut s, host) = chat();
    let draft = s.draft_mut(&host);
    draft.edit.insert("Run /mat");
    let t = trigger(&draft.edit, false).expect("slash");
    put_pill(
        &mut draft.edit,
        t.range,
        &Pill::Skill {
            name: "matrix-review".into(),
            path: "/s/SKILL.md".into(),
        },
    );
    draft.edit.insert("now");
    s.composer_send(&host);
    let sent = prompts(&s);
    assert_eq!(sent.len(), 1, "one send_prompt");
    assert_eq!(sent[0]["agentId"], "agent-1");
    assert_eq!(
        sent[0]["content"],
        json!([{ "type": "text", "text": "# Agent Skills\n\nmatrix-review: /s/SKILL.md\n\n---\n\nRun (matrix-review) now" }])
    );
    assert_eq!(
        sent[0]["displayContent"],
        Value::Null,
        "only a send-now passes display blocks"
    );
    assert_eq!(
        s.draft(&host).map(|d| d.edit.text.as_str()),
        Some(""),
        "the draft clears"
    );
    let messages = &s.session.chat.acp.messages["chat-1"];
    assert_eq!(
        messages[0].blocks,
        [json!({ "type": "text", "text": "Run \u{E000}matrix-review\u{E001}\u{E002}\u{2007}\u{E003} now" })],
        "the optimistic user message keeps the pills"
    );
}

#[test]
fn a_blank_draft_sends_nothing() {
    let (mut s, host) = chat();
    s.draft_mut(&host).edit.insert("   ");
    s.composer_send(&host);
    assert!(prompts(&s).is_empty());
}

#[test]
fn the_slash_menu_lists_skills_and_a_pick_becomes_a_pill() {
    let (mut s, host) = chat();
    s.session.composer.skills.insert(String::new(), vec![]);
    let root = s
        .session.projects
        .store
        .projects
        .iter()
        .find(|p| p.id == "p-a")
        .and_then(|p| p.path.clone())
        .unwrap_or_default();
    let skill = Skill {
        name: "matrix-review".into(),
        description: "Review".into(),
        scope: "global".into(),
        path: "/s".into(),
    };
    s.session.composer.skills.insert(root, vec![skill.clone()]);
    s.draft_mut(&host).edit.insert("/ma");
    let Some(MenuView { sections, .. }) = s.menu_view(&host) else {
        panic!("the slash menu opens")
    };
    assert_eq!(sections[0].heading.as_deref(), Some("Skills"));
    assert_eq!(sections[0].items[0].label, "/matrix-review");
    let mut tx = rune::Tx::default();
    s.composer_pick(
        &host,
        &Item {
            label: "/matrix-review".into(),
            description: None,
            row: Row::Skill(skill),
        },
        &mut tx,
    );
    let doc = ui::composer::field::doc_of(&s.draft(&host).expect("draft").edit);
    assert_eq!(
        doc.display_text(),
        "\u{E000}matrix-review\u{E001}\u{E002}\u{2007}\u{E003} "
    );
    assert!(s.menu_view(&host).is_none(), "the menu closes");
}

#[test]
fn a_second_command_is_refused() {
    let (mut s, host) = chat();
    s.draft_mut(&host).edit.insert("/a");
    let command = Item {
        label: "/a".into(),
        description: None,
        row: Row::Command {
            name: "a".into(),
            description: None,
            hint: None,
        },
    };
    let mut tx = rune::Tx::default();
    s.composer_pick(&host, &command, &mut tx);
    s.draft_mut(&host).edit.insert("/b");
    s.composer_pick(&host, &command, &mut tx);
    let doc = ui::composer::field::doc_of(&s.draft(&host).expect("draft").edit);
    assert_eq!(doc.pills().count(), 1, "one command per draft");
}

#[test]
fn return_in_the_launcher_starts_a_chat() {
    use rune::{Key, KeyEvent, Mods};
    let mut s = crate::tests::showing_alpha();
    // The field stays disabled, and so unfocusable, until a host is set. A quiet host starts no
    // socket thread.
    s.session.host = Some(crate::host::Host::quiet());
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    let mut rt = rune::Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    // Through an update, as the app loads them: the field draws again, now editable.
    rt.update_if(|s, _| {
        s.agents_loaded(Some(json!([{ "id": "cfg", "name": "Chat Scenario Agent" }])));
        s.last_agent_loaded(Some(json!({ "agentId": "cli-tool", "mode": "cli" })));
        true
    });
    rt.frame(0.05);
    let root = rt
        .state
        .session.projects
        .store
        .projects
        .iter()
        .find(|p| p.id == "p-a")
        .and_then(|p| p.path.clone())
        .unwrap_or_default();
    let skill = Skill {
        name: "matrix-review".into(),
        description: "Review".into(),
        scope: "global".into(),
        path: "/s/SKILL.md".into(),
    };
    rt.state.session.composer.skills.insert(root, vec![skill]);
    let key = "composer-launcher-p-a-field";
    crate::tests::tap(&mut rt, key);
    let typed = |rt: &mut rune::Runtime<crate::State>, text: &str| {
        for c in text.chars() {
            rt.key(KeyEvent {
                key: Key::Text(c.to_string()),
                mods: Mods::default(),
            });
        }
        rt.frame(0.1);
    };
    typed(&mut rt, "Use /matrix");
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(0.12);
    typed(&mut rt, "on it");
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(0.15);
    let spawn = rt.state.session.sync.sent.iter().find_map(|c| match c {
        Command::Call {
            kind: WsRequestType::SpawnAgent,
            payload,
            ..
        } => Some(payload.clone()),
        _ => None,
    });
    let spawn = spawn.expect("Return sends the launcher's draft");
    assert_eq!(
        spawn["config"],
        json!({ "configId": "cfg", "name": "Chat Scenario Agent" }),
        "the host takes configId, not the stored id"
    );
}

#[test]
fn a_refused_prompt_shows_the_host_error_once_prefixed() {
    let (mut s, host) = chat();
    s.draft_mut(&host).edit.insert("hello");
    s.composer_send(&host);
    let turn = prompts(&s)[0]["turnId"].as_str().expect("turn id").to_owned();
    let error = troupe_protocol::ws::WsError {
        code: "agent_error".into(),
        message: "agent busy elsewhere".into(),
        details: None,
    };
    s.prompt_settled("chat-1".into(), turn, Err(error));
    let session = &s.session.chat.acp.sessions["chat-1"];
    assert_eq!(session.last_error, Some(Some("Error: agent busy elsewhere".to_owned())));
}

#[test]
fn send_waits_for_the_chat_to_load_and_keeps_the_draft() {
    let mut s = loaded();
    let host = Host::Chat("chat-9".into());
    s.draft_mut(&host).edit.insert("early");
    s.composer_send(&host);
    assert!(prompts(&s).is_empty());
    assert_eq!(s.draft(&host).map(|d| d.edit.text.as_str()), Some("early"));
}

#[test]
fn a_phone_shows_the_chat_the_launcher_started() {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply {
        call: 8,
        result: Ok(None),
    });
    s.apply(client::ws::Output::Reply {
        call: 9,
        result: Ok(None),
    });
    assert!(s.session.workspace.record().is_some(), "alpha's workspace shows");
    let mut rt = rune::Runtime::new(s, crate::view, (390.0, 844.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(
        crate::tests::present(&rt, "launcher-p-a"),
        "the phone starts on the launcher"
    );
    rt.update_if(|s, _| {
        s.install_new_chat("chat-1", "agent-1");
        s.session.workspace
            .step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
        true
    });
    rt.frame(0.05);
    rt.frame(0.1);
    assert!(
        crate::tests::present(&rt, "composer-dock-chat-1"),
        "the new chat's composer shows"
    );
}

#[test]
fn a_phones_draft_sends_once_a_host_is_connected() {
    let host = Host::Chat("chat-1".into());
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    s.install_new_chat("chat-1", "agent-1");
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
    s.draft_mut(&host).edit.insert("hello");
    let mut rt = rune::Runtime::new(s, crate::view, (390.0, 844.0), rune::Env::new(true, 1.0));
    let send = format!("{}-send", host.key());
    let shown = |rt: &mut rune::Runtime<crate::State>| {
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(send.as_str())).expect("Send")
    };
    assert!(shown(&mut rt).disabled, "nothing to send to");
    rt.update_if(|s, _| {
        s.session.host = Some(crate::host::Host::quiet());
        true
    });
    assert!(!shown(&mut rt).disabled);
    crate::tests::tap(&mut rt, &send);
    assert_eq!(prompts(&rt.state).len(), 1);
}

#[test]
fn a_prompt_goes_out_ledgered_so_a_reconnect_resends_it() {
    let (mut s, host) = chat();
    s.draft_mut(&host).edit.insert("hello");
    s.composer_send(&host);
    let ledgered: Vec<bool> = s
        .session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call {
                kind: WsRequestType::SendPrompt,
                ledgered,
                ..
            } => Some(*ledgered),
            _ => None,
        })
        .collect();
    assert_eq!(ledgered, [true]);
}

#[test]
fn a_busy_host_queues_the_prompt_and_the_retry_sends_it() {
    let (mut s, host) = chat();
    s.draft_mut(&host).edit.insert("hello");
    s.composer_send(&host);
    let turn = prompts(&s)[0]["turnId"].as_str().expect("turn id").to_owned();
    let busy = troupe_protocol::ws::WsError {
        code: "rate_limited".into(),
        message: "a prompt turn is already in progress".into(),
        details: None,
    };
    s.prompt_settled("chat-1".into(), turn, Err(busy));
    assert_eq!(s.session.chat.acp.sessions["chat-1"].last_error.clone().flatten(), None, "busy is not a failure");
    assert!(s.toasts.visible().is_empty(), "no failure toast");

    let (fired, next) = s.fire_retries(s.now + 1.0);
    assert!(!fired, "the first retry waits two seconds");
    assert_eq!(next, Some(s.now + 2.0));
    let (fired, _) = s.fire_retries(s.now + 2.0);
    assert!(fired);
    let sent = prompts(&s);
    assert_eq!(sent.len(), 2, "the retry sends the queued prompt");
    assert_eq!(sent[1]["content"], json!([{ "type": "text", "text": "hello" }]));
}

#[test]
fn the_chip_names_the_agent_of_the_chat_config_exactly() {
    let (mut s, host) = chat();
    let agent = |id: &str, name: &str| crate::composer::AgentConfig { id: id.into(), name: name.into(), raw: Value::Null };
    s.session.composer.agents = vec![agent("claude", "Claude"), agent("claude-code", "Claude Code")];
    s.session.composer.namespaces.insert("chat-1".into(), "config:claude-code".into());
    assert_eq!(s.agent_label(&host).as_deref(), Some("Claude Code"));
}

#[test]
fn the_launcher_chip_switches_the_agent_and_remembers_it() {
    let mut rt = crate::tests::runtime_at((1280.0, 800.0));
    rt.update_if(|s, _| {
        s.agents_loaded(Some(json!([
            { "id": "cfg-a", "name": "Chat Scenario Agent" },
            { "id": "cfg-b", "name": "Second Agent" }
        ])));
        true
    });
    rt.frame(0.05);
    // The chip glides to its new place as its label grows.
    rt.settle_all();
    rt.frame(0.1);
    crate::tests::tap(&mut rt, "composer-launcher-p-a-agent");
    assert!(
        crate::tests::present(&rt, "composer-launcher-p-a-tab-cfg-b"),
        "the chip opens the selector with a tab per agent"
    );
    crate::tests::tap(&mut rt, "composer-launcher-p-a-tab-cfg-b");
    let host = Host::Launcher("p-a".into());
    assert_eq!(rt.state.agent_label(&host).as_deref(), Some("Second Agent"));
    let saved: Vec<Value> = rt
        .state
        .session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call {
                kind: WsRequestType::StoreWrite,
                payload,
                ..
            } if payload["key"].as_str().is_some_and(|k| k.ends_with("/agents/last-selected")) => {
                Some(payload["value"]["data"].clone())
            }
            _ => None,
        })
        .collect();
    assert_eq!(saved, [json!({ "agentId": "cfg-b", "mode": "acp" })]);
    assert_eq!(rt.state.session.chat.acp.selected_agent_config_id.as_deref(), Some("cfg-b"), "the selector's pick is the selected agent");
    // `openAgent` with `selectAgent`: the panel stays open on the picked agent's models.
    assert!(rt.state.draft(&host).is_some_and(|d| d.agent_open && d.selector.view.is_none()));
}

#[test]
fn the_explorer_lists_a_folder_and_a_file_pick_sends_a_resource_link() {
    let (mut s, host) = chat();
    let root = s.root_of(&host).expect("chat-1 is in alpha");
    let mut tx = rune::Tx::default();
    let pick = |s: &mut crate::State, label: &str, tx: &mut rune::Tx| {
        let view = s.menu_view(&host).expect("the mention menu is open");
        let item = menu::flat(&view.sections)
            .into_iter()
            .find(|i| i.label == label)
            .unwrap_or_else(|| panic!("no row {label}"))
            .clone();
        s.composer_pick(&host, &item, tx);
    };
    s.draft_mut(&host).edit.insert("Read @");
    pick(&mut s, "Explorer", &mut tx);
    let view = s.menu_view(&host).expect("explorer");
    assert_eq!(view.title.as_deref(), Some("Explorer"));
    assert_eq!(view.sections[0].notice.as_deref(), Some("Loading…"));
    s.listing_read(
        root.clone(),
        &root,
        Ok(json!([
            { "name": "src", "path": "/x", "type": "directory", "extension": null, "size": 0, "modifiedAt": 0 },
            { "name": "README.md", "path": "/x", "type": "file", "extension": "md", "size": 1, "modifiedAt": 0 }
        ])),
    );
    pick(&mut s, "src", &mut tx);
    let view = s.menu_view(&host).expect("src");
    assert_eq!(view.crumb, "src/");
    assert_eq!(menu::flat(&view.sections)[0].label, "Use this folder");
    s.listing_read(
        format!("{root}/src"),
        &root,
        Ok(json!([{ "name": "main.rs", "path": "/x", "type": "file", "extension": "rs", "size": 1, "modifiedAt": 0 }])),
    );
    pick(&mut s, "main.rs", &mut tx);
    assert!(s.menu_view(&host).is_none(), "the menu closes");
    s.composer_send(&host);
    let sent = prompts(&s);
    let path = format!("{root}/src/main.rs");
    assert_eq!(
        sent[0]["content"],
        json!([
            { "type": "text", "text": "Read (main.rs)" },
            { "type": "resource_link", "uri": ui::composer::file_url(&path), "name": "main.rs", "mimeType": "text/x-rust" }
        ])
    );
}

#[test]
fn mention_menu_right_drills_and_backspace_backs_out() {
    use rune::{Key, KeyEvent, Mods};
    let (mut s, host) = chat();
    let root = s.root_of(&host).expect("chat-1 is in alpha");
    let dir = menu::Entry {
        name: "src".into(),
        rel_path: "src".into(),
        abs_path: format!("{root}/src/"),
        dir: true,
        ignored: false,
    };
    s.session.composer.listings.insert(root.clone(), menu::Listing::Ready(vec![dir]));
    s.draft_mut(&host).edit.insert("@");
    s.draft_mut(&host).panel = menu::Panel::Explorer(root.clone());
    let view = s.menu_view(&host).expect("the mention menu is open");
    let row = menu::flat(&view.sections).iter().position(|item| item.label == "src").expect("the folder row");
    s.draft_mut(&host).highlight = row;
    let mut tx = rune::Tx::default();
    let plain = Mods::default();
    assert!(s.composer_key(&host, &KeyEvent { key: Key::Right, mods: plain }, &mut tx));
    assert_eq!(s.draft(&host).map(|d| &d.panel), Some(&menu::Panel::Explorer(format!("{root}/src"))));
    assert!(s.composer_key(&host, &KeyEvent { key: Key::Backspace, mods: plain }, &mut tx));
    assert_eq!(s.draft(&host).map(|d| &d.panel), Some(&menu::Panel::Explorer(root)));
    assert!(s.composer_key(&host, &KeyEvent { key: Key::Backspace, mods: plain }, &mut tx));
    assert_eq!(s.draft(&host).map(|d| &d.panel), Some(&menu::Panel::Root));
}

#[test]
fn mention_menu_right_rejects_files_and_backspace_yields_to_a_typed_query() {
    use rune::{Key, KeyEvent, Mods};
    let (mut s, host) = chat();
    let root = s.root_of(&host).expect("chat-1 is in alpha");
    let file = menu::Entry {
        name: "main.rs".into(),
        rel_path: "src/main.rs".into(),
        abs_path: format!("{root}/src/main.rs"),
        dir: false,
        ignored: false,
    };
    s.session.composer.listings.insert(root.clone(), menu::Listing::Ready(vec![file.clone()]));
    s.draft_mut(&host).edit.insert("@mai");
    s.draft_mut(&host).panel = menu::Panel::Explorer(root.clone());
    s.draft_mut(&host).mention_search.matches = vec![file];
    let view = s.menu_view(&host).expect("the mention menu is open");
    let row = menu::flat(&view.sections).iter().position(|item| item.label == "main.rs").expect("the file row");
    s.draft_mut(&host).highlight = row;
    let mut tx = rune::Tx::default();
    let plain = Mods::default();
    assert!(!s.composer_key(&host, &KeyEvent { key: Key::Right, mods: plain }, &mut tx), "a file has nowhere to drill");
    assert_eq!(s.draft(&host).map(|d| &d.panel), Some(&menu::Panel::Explorer(root.clone())));
    assert!(!s.composer_key(&host, &KeyEvent { key: Key::Backspace, mods: plain }, &mut tx), "Backspace edits a non-empty query");
    assert_eq!(s.draft(&host).map(|d| &d.panel), Some(&menu::Panel::Explorer(root)));
}

#[test]
fn the_phone_plus_opens_the_add_sheet_and_mention_puts_an_at_sign() {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    let mut rt = rune::Runtime::new(s, crate::view, (390.0, 844.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    crate::tests::tap_settled(&mut rt, "composer-launcher-p-a-add");
    assert!(crate::tests::present(&rt, "add-tile-camera"), "the sheet shows its tiles");
    crate::tests::tap_settled(&mut rt, "add-tools");
    assert!(crate::tests::present(&rt, "add-tool-browser"), "Troupe tools is a sub-view");
    crate::tests::tap(&mut rt, "back");
    crate::tests::tap(&mut rt, "add-mention");
    assert!(!crate::tests::present(&rt, "add-tile-camera"), "the sheet closes");
    let host = Host::Launcher("p-a".into());
    assert_eq!(rt.state.draft(&host).map(|d| d.edit.text.as_str()), Some("@"));
    assert!(rt.state.menu_view(&host).is_some(), "the mention menu opens");
}

#[test]
fn a_refused_send_puts_the_draft_back() {
    let (mut s, host) = chat();
    // A failed resume: a clean stop would resume on the send and queue it instead.
    let session = s.session.chat.acp.sessions.get_mut("chat-1").expect("session");
    session.status = model::acp::types::SessionStatus::Closed;
    session.last_error = Some(Some(format!("Resume failed: {}", crate::chat_lifecycle::RESUME_FAILED_REASON)));
    s.draft_mut(&host).edit.insert("keep me");
    s.composer_send(&host);
    assert!(prompts(&s).is_empty());
    assert_eq!(s.draft(&host).map(|d| d.edit.text.as_str()), Some("keep me"));
}

#[test]
fn the_launcher_waits_for_the_saved_agent_before_it_starts() {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    assert_eq!(s.session.workspace.project(), Some("p-a"));
    s.agents_loaded(Some(json!([{ "id": "cfg", "name": "A" }])));
    let host = Host::Launcher("p-a".into());
    s.draft_mut(&host).edit.insert("go");
    s.composer_send(&host);
    assert!(s.session.composer.launching.is_none(), "no launch before agents/last-selected is read");
    s.last_agent_loaded(None);
    s.composer_send(&host);
    assert!(s.session.composer.launching.is_some(), "the launch starts once the read is in");
}

#[test]
fn a_send_during_a_turn_shows_in_the_queue_and_edit_takes_it_back() {
    use ui::composer::view::QueueAct;
    let (mut s, host) = chat();
    s.draft_mut(&host).edit.insert("first");
    s.composer_send(&host);
    s.draft_mut(&host).edit.insert("Use /mat");
    let t = trigger(&s.draft(&host).expect("draft").edit, false).expect("slash");
    put_pill(
        &mut s.draft_mut(&host).edit,
        t.range,
        &Pill::Skill { name: "matrix-review".into(), path: "/s/SKILL.md".into() },
    );
    s.composer_send(&host);
    assert_eq!(prompts(&s).len(), 1, "the second send waits for the running turn");
    let rows = s.queue_rows(&host);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].summary, "Use (matrix-review)");
    assert!(rows[0].editable);

    let mut tx = rune::Tx::default();
    s.draft_mut(&host).edit.insert("draft");
    s.composer_queue(&host, QueueAct::Edit(rows[0].id.clone()), &mut tx);
    assert!(s.queue_rows(&host).is_empty(), "Edit takes it out of the queue");
    let doc = ui::composer::field::doc_of(&s.draft(&host).expect("draft").edit);
    assert_eq!(doc.display_text(), "draft\nUse \u{E000}matrix-review\u{E001}\u{E002}\u{2007}\u{E003} ");
}

#[test]
fn a_pick_made_while_the_saved_agent_read_is_out_stays() {
    let mut s = loaded();
    s.agents_loaded(Some(json!([{ "id": "cfg-a", "name": "A" }, { "id": "cfg-b", "name": "B" }])));
    let host = Host::Launcher("p-a".into());
    s.composer_pick_agent(&host, "cfg-b", &mut rune::Tx::default());
    s.last_agent_loaded(Some(json!({ "agentId": "cfg-a", "mode": "acp" })));
    assert_eq!(s.agent_label(&host).as_deref(), Some("B"));
    assert_eq!(s.session.chat.acp.selected_agent_config_id.as_deref(), Some("cfg-b"), "the pick is the selected agent");
    assert!(s.session.composer.picked_read, "the launch may start");
}

#[test]
fn a_launched_chat_keeps_naming_its_own_agent() {
    let mut s = crate::tests::showing_alpha();
    s.agents_loaded(Some(json!([{ "id": "cfg-a", "name": "A" }, { "id": "cfg-b", "name": "B" }])));
    s.last_agent_loaded(Some(json!({ "agentId": "cfg-b", "mode": "acp" })));
    s.session.composer.launching = Some(crate::launch::Launch {
        project_id: "p-a".into(),
        pane: None,
        spawn: serde_json::Value::Null,
        worktree_progress: None, worktree: None, handoff: None, replaces: None,
        cwd: "/w".into(),
        config_id: "cfg-b".into(),
        send: ui::composer::Send::Text { text: "go".into() },
        saved: None,
    });
    s.launch_created("agent-9".into(), Vec::new(), Ok(Some(json!({ "sessionId": "chat-9" }))));
    let launcher = Host::Launcher("p-a".into());
    s.composer_pick_agent(&launcher, "cfg-a", &mut rune::Tx::default());
    assert_eq!(s.agent_label(&Host::Chat("chat-9".into())).as_deref(), Some("B"));
}

/// Sends `pending`'s read and returns its call id.
fn read_call(s: &mut crate::State, pending: crate::sync::Pending) -> u64 {
    s.call(WsRequestType::StoreRead, json!({}), pending);
    match s.session.sync.sent.last() {
        Some(Command::Call { call, .. }) => *call,
        _ => panic!("the read went out"),
    }
}

#[test]
fn agent_reads_a_dropped_socket_lost_are_asked_again() {
    use crate::sync::Pending;
    let error = |code: &str| troupe_protocol::ws::WsError { code: code.into(), message: String::new(), details: None };
    let mut s = loaded();
    s.session.composer.agents_asked = true;
    let agents = read_call(&mut s, Pending::ReadAgents(None));
    let last = read_call(&mut s, Pending::ReadLastAgent);
    s.apply(client::ws::Output::Reply { call: agents, result: Err(error("closed")) });
    s.apply(client::ws::Output::Reply { call: last, result: Err(error("closed")) });
    assert!(!s.session.composer.agents_asked, "the next live poll reads them again");
    assert!(!s.session.composer.picked_read, "the launch waits for the reread");

    s.session.composer.agents_asked = true;
    let last = read_call(&mut s, Pending::ReadLastAgent);
    s.apply(client::ws::Output::Reply { call: last, result: Err(error("store_error")) });
    assert!(s.session.composer.agents_asked, "a refused read is not retried");
    assert!(s.session.composer.picked_read, "it settles to no saved agent");
}

#[test]
fn a_phone_chat_opens_the_add_sheet() {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    let mut rt = rune::Runtime::new(s, crate::view, (390.0, 844.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update_if(|s, _| {
        s.install_new_chat("chat-1", "agent-1");
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
        true
    });
    rt.frame(0.05);
    crate::tests::tap(&mut rt, "composer-chat-chat-1-add");
    assert!(crate::tests::present(&rt, "add-tile-camera"), "a phone chat's + opens the sheet");
}

#[test]
fn a_composer_foot_names_its_project_branch_only_when_read() {
    use ui::composer::view::Foot;
    let (mut s, host) = chat();
    let launcher = Host::Launcher("p-a".into());
    assert_eq!(s.foot(&host), Foot::Chat { worktree: None, branch: None });
    let project = s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-a").expect("alpha");
    project.client.git_branch = Some("feature/login".into());
    assert_eq!(s.foot(&host), Foot::Chat { worktree: None, branch: Some("feature/login".into()) });
    assert_eq!(s.foot(&launcher), Foot::Launcher { branch: Some("feature/login".into()), workspace: None }, "not a git repo: no strip");
    let project = s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-a").expect("alpha");
    project.client.is_git_repo = Some(true);
    let Foot::Launcher { workspace: Some(w), .. } = s.foot(&launcher) else { panic!("a git project's strip") };
    assert_eq!(w.mode, ui::composer::view::Mode::Current);
    assert_eq!(w.existing_reason.as_deref(), Some("No worktrees yet"));
}

#[test]
fn the_phone_launcher_shows_the_worktree_strip_and_a_phone_chat_does_not() {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    let project = s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-a").expect("alpha");
    project.client.git_branch = Some("main".into());
    project.client.is_git_repo = Some(true);
    let mut rt = rune::Runtime::new(s, crate::view, (390.0, 844.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(crate::tests::present(&rt, "composer-launcher-p-a-strip-workspace"));
    assert!(crate::tests::present(&rt, "composer-launcher-p-a-strip-branch"));
    rt.update_if(|s, _| {
        s.install_new_chat("chat-1", "agent-1");
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
        true
    });
    rt.frame(0.05);
    assert!(crate::tests::present(&rt, "composer-chat-chat-1-tray"));
    assert!(!crate::tests::present(&rt, "composer-chat-chat-1-strip"), "a working chat has no strip");
}

fn launching_in_alpha(s: &mut crate::State) {
    s.agents_loaded(Some(json!([{ "id": "cfg", "name": "A" }])));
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
}

fn chat_tabs(s: &crate::State) -> Vec<String> {
    model::workspace::leaves(s.session.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.iter())
        .filter_map(|tab| match tab {
            model::workspace::Tab::AgentChat { session_id, .. } => Some(session_id.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_launch_opens_its_chat_in_its_own_project_after_a_switch() {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    s.select_project("p-b");
    for _ in 0..2 {
        let read = s.session.sync.sent.iter().rev().find_map(|c| match c {
            Command::Call { call, payload, .. } if payload["key"].as_str().is_some_and(|k| k.ends_with("p-b")) => Some(*call),
            _ => None,
        });
        s.apply(client::ws::Output::Reply { call: read.expect("beta's reads"), result: Ok(None) });
    }
    assert_eq!(s.session.workspace.project(), Some("p-b"), "beta is open this session");
    s.select_project("p-a");
    launching_in_alpha(&mut s);
    s.select_project("p-b");
    assert_eq!(s.session.workspace.project(), Some("p-b"));
    s.launch_created("agent-9".into(), Vec::new(), Ok(Some(json!({ "sessionId": "chat-9" }))));
    assert_eq!(s.session.workspace.project(), Some("p-a"), "the chat's project comes back on screen");
    assert_eq!(chat_tabs(&s), ["chat-9"]);
}

#[test]
fn a_launched_chat_reads_its_project_before_the_chat_list_names_it() {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    launching_in_alpha(&mut s);
    s.launch_created("agent-9".into(), Vec::new(), Ok(Some(json!({ "sessionId": "chat-9" }))));
    let chat = Host::Chat("chat-9".into());
    assert_eq!(s.root_of(&chat), s.root_of(&Host::Launcher("p-a".into())));
    assert!(s.root_of(&chat).is_some());
}

#[test]
fn edit_resets_the_menu_as_if_the_text_were_typed() {
    let (mut s, host) = chat();
    let draft = s.draft_mut(&host);
    draft.edit.insert("@");
    draft.highlight = 3;
    draft.panel = ui::composer::menu::Panel::Explorer("/w/src".into());
    draft.dismissed = Some(0);
    let mut tx = rune::Tx::default();
    s.seed_composer("chat-1", "rewrite this", &mut tx);
    let draft = s.draft(&host).expect("the draft");
    assert_eq!(draft.edit.text, "rewrite this");
    assert_eq!(draft.highlight, 0);
    assert_eq!(draft.panel, ui::composer::menu::Panel::Root, "the drilled panel closes");
    assert_eq!(draft.dismissed, None, "an earlier Escape does not keep a new @ closed");
}

#[test]
fn the_launcher_composer_flies_down_into_the_new_chat() {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    let mut rt = rune::Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.5);
    let (launcher, _) = rt.presented("composer-launcher-p-a-tray").expect("the launcher's composer shows");
    rt.update_if(|s, _| {
        s.install_new_chat("chat-1", "agent-1");
        // A launched chat carries its first prompt, so it opens on its transcript.
        crate::tests::with_history(s, "chat-1");
        s.session.composer.morphed.insert("chat-1".into(), "p-a".into());
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
        true
    });
    rt.frame(1.0 / 120.0);
    let (start, _) = rt.presented("composer-chat-chat-1-tray").expect("the chat's composer shows");
    let moving = rt.elements().iter().any(|e| e.key.as_deref() == Some("composer-chat-chat-1-tray") && e.moving);
    assert!(moving, "the chat's composer is in flight");
    rt.frame(2.0);
    let (rest, _) = rt.presented("composer-chat-chat-1-tray").expect("the chat's composer rests");
    assert!(rest[1] > launcher[1] + 100.0, "the chat's composer rests below the launcher's: {rest:?} vs {launcher:?}");
    assert!((start[1] - launcher[1]).abs() < (rest[1] - launcher[1]).abs() / 2.0, "it starts from the launcher's place: start {start:?}, launcher {launcher:?}, rest {rest:?}");
}

#[test]
fn a_send_while_another_launch_runs_says_so_and_keeps_that_launch() {
    let mut s = crate::tests::showing_alpha();
    launching_in_alpha(&mut s);
    let sent = s.session.sync.sent.len();
    s.launch_from(&Host::Launcher("p-b".into()));
    let titles: Vec<String> = s.toasts.visible().iter().map(|t| t.title.clone()).collect();
    assert!(titles.contains(&"A chat is still starting".to_owned()), "{titles:?}");
    assert_eq!(s.session.composer.launching.as_ref().map(|l| l.project_id.as_str()), Some("p-a"), "alpha's launch goes on");
    assert_eq!(s.session.sync.sent.len(), sent, "nothing is spawned");
}

/// The desktop composer's raised card sits flush with the tray's top and sides, so the two
/// read as one rounded shape with the foot row under it (`COMPOSER_TRAY_CLASS`).
#[test]
fn the_raised_card_is_flush_with_the_tray() {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    let mut rt = rune::Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let (tray, _) = rt.presented("composer-launcher-p-a-tray").expect("the tray");
    let (card, _) = rt.presented("composer-launcher-p-a-card").expect("the raised card");
    // Presented rects are [x, y, width, height].
    assert!((card[0] - tray[0]).abs() <= 1.0 && (card[1] - tray[1]).abs() <= 1.0, "no inset: tray {tray:?}, card {card:?}");
    assert!((card[2] - tray[2]).abs() <= 2.0, "as wide as the tray: tray {tray:?}, card {card:?}");
    assert!(card[3] < tray[3] - 30.0, "the foot row stays under the card");
}

/// `ComposerWorktreeLabel`: a worktree chat names its worktree folder and branch, never the
/// project's checkout.
#[test]
fn a_worktree_chat_foot_names_its_worktree_and_branch() {
    use ui::composer::view::Foot;
    let (mut s, host) = chat();
    let project = s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-a").expect("alpha");
    project.client.git_branch = Some("main".into());
    let session = s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat's session");
    session.rest.insert("projectId".into(), json!("p-a"));
    session.rest.insert("worktreePath".into(), json!("/w/alpha/.termul/worktrees/3c913d1e"));
    session.rest.insert("worktreeBranch".into(), json!("chat/3c913d1e"));
    assert_eq!(s.foot(&host), Foot::Chat { worktree: Some("3c913d1e".into()), branch: Some("chat/3c913d1e".into()) });
    let project = s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-a").expect("alpha");
    project.client.worktrees = Some(vec![serde_json::from_value(json!({ "id": "3c913d1e", "name": "3c913d1e", "branch": "renamed", "path": "/w/alpha/.termul/worktrees/3c913d1e", "createdAt": "" })).unwrap()]);
    assert_eq!(s.foot(&host), Foot::Chat { worktree: Some("3c913d1e".into()), branch: Some("renamed".into()) }, "the listed worktree's branch wins");
}

/// `ComposerWorktreeLabel` reads the session the launch created, before the chat list lists it.
#[test]
fn a_launched_worktree_chat_foot_names_its_worktree_before_the_chat_list() {
    use ui::composer::view::Foot;
    const WT: &str = "/w/alpha/.termul/worktrees/3c913d1e";
    let mut s = loaded();
    let project = s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-a").expect("alpha");
    project.client.git_branch = Some("main".into());
    let launch = crate::launch::Launch {
        project_id: "p-a".into(),
        pane: None,
        spawn: Value::Null,
        worktree_progress: None,
        worktree: Some(crate::launch::LaunchWorktree { path: WT.into(), branch: "chat/3c913d1e".into() }),
        handoff: None,
        replaces: None,
        config_id: "claude".into(),
        cwd: WT.into(),
        send: ui::composer::Send::Text { text: String::new() },
        saved: None,
    };
    s.install_launched_chat("chat-w", "agent-1", &launch);
    assert_eq!(s.foot(&Host::Chat("chat-w".into())), Foot::Chat { worktree: Some("3c913d1e".into()), branch: Some("chat/3c913d1e".into()) });
}

/// `deleteAgentConfig` leaves `selectedAgentConfigId` alone: the removed agent stays selected
/// (so Generate message asks for an agent) until `useAcpAgents` runs again on a project switch.
#[test]
fn a_removed_selected_agent_stays_selected_until_the_project_switches() {
    let mut s = loaded();
    s.agents_loaded(Some(json!([{ "id": "cfg-a", "name": "A" }, { "id": "cfg-b", "name": "B" }])));
    s.last_agent_loaded(Some(json!({ "agentId": "cfg-b", "mode": "acp" })));
    assert_eq!(s.session.chat.acp.selected_agent_config_id.as_deref(), Some("cfg-b"));
    s.agents_loaded(Some(json!([{ "id": "cfg-a", "name": "A" }])));
    assert_eq!(s.session.chat.acp.selected_agent_config_id.as_deref(), Some("cfg-b"), "the removed agent stays selected");
    assert!(!s.git_has_usable_agent(), "but it is not usable");
    s.select_project("p-b");
    assert_eq!(s.session.chat.acp.selected_agent_config_id.as_deref(), Some("cfg-a"), "a project switch selects the first agent");
}

/// `useAcpAgents`: a project with no folder selects no agent; one with a folder selects again.
/// A quick chat's launcher pick selects its agent all the same (`useLauncherPlace`'s warm).
#[test]
fn a_project_with_no_folder_selects_no_agent() {
    let mut s = loaded();
    s.agents_loaded(Some(json!([{ "id": "cfg-a", "name": "A" }, { "id": "cfg-b", "name": "B" }])));
    s.last_agent_loaded(Some(json!({ "agentId": "cfg-b", "mode": "acp" })));
    s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-b").expect("beta").path = None;
    s.select_project("p-b");
    assert_eq!(s.session.chat.acp.selected_agent_config_id, None, "no folder, no agent");
    s.composer_pick_agent(&Host::Launcher("p-b".into()), "cfg-a", &mut rune::Tx::default());
    assert_eq!(s.session.chat.acp.selected_agent_config_id, None, "a folderless project's launcher does not warm");
    s.composer_pick_agent(&Host::Launcher(crate::new_chat::QUICK.into()), "cfg-b", &mut rune::Tx::default());
    assert_eq!(s.session.chat.acp.selected_agent_config_id.as_deref(), Some("cfg-b"), "a quick chat's pick selects");
    s.select_project("p-a");
    assert_eq!(s.session.chat.acp.selected_agent_config_id.as_deref(), Some("cfg-b"), "a project with a folder selects the pick");
}

/// `landOnboarding`'s `rememberNewChatAgent`: the onboarding pick, once saved, is the agent new
/// chats start on and the selected one, even after a later agent list change.
#[test]
fn the_onboarding_pick_is_remembered_and_selected_once_saved() {
    let mut s = loaded();
    s.agents_loaded(Some(json!([{ "id": "cfg-a", "name": "A" }])));
    s.last_agent_loaded(None);
    assert_eq!(s.session.chat.acp.selected_agent_config_id.as_deref(), Some("cfg-a"));
    s.first_run.agents_step.remember_after_save = Some("cfg-b".into());
    s.onboarding_saved(&Ok(()));
    s.agents_loaded(Some(json!([{ "id": "cfg-a", "name": "A" }, { "id": "cfg-b", "name": "B" }])));
    assert_eq!(s.session.composer.picked.as_deref(), Some("cfg-b"));
    assert_eq!(s.session.chat.acp.selected_agent_config_id.as_deref(), Some("cfg-b"), "the pick is selected");
    let saved = s.session.sync.sent.iter().any(|c| matches!(c, Command::Call { kind: WsRequestType::StoreWrite, payload, .. }
        if payload["key"].as_str().is_some_and(|k| k.ends_with("/agents/last-selected")) && payload["value"]["data"] == json!({ "agentId": "cfg-b", "mode": "acp" })));
    assert!(saved, "and saved");
}

/// `useAcpAgents` clears the selection of a folderless project once the configs load, without
/// reading the saved pick: a quick chat's pick made before that read stays selected.
#[test]
fn a_quick_chat_pick_in_a_folderless_project_outlives_the_saved_pick_read() {
    let mut s = loaded();
    s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-a").expect("alpha").path = None;
    s.agents_loaded(Some(json!([{ "id": "cfg-a", "name": "A" }, { "id": "cfg-b", "name": "B" }])));
    s.composer_pick_agent(&Host::Launcher(crate::new_chat::QUICK.into()), "cfg-b", &mut rune::Tx::default());
    assert_eq!(s.session.chat.acp.selected_agent_config_id.as_deref(), Some("cfg-b"));
    s.last_agent_loaded(Some(json!({ "agentId": "cfg-a", "mode": "acp" })));
    assert_eq!(s.session.chat.acp.selected_agent_config_id.as_deref(), Some("cfg-b"), "the saved pick read keeps the quick chat's pick");
}

/// React's `CHAT_GUTTER_X` is `px-3` below the 400-point pane breakpoint and `px-5` at or above
/// it. Rune lays the composer out inside those gutters, so the measured width is the pane's
/// minus them, and the pane width is what the breakpoint reads.
#[test]
fn a_narrow_pane_tightens_the_chat_gutter_to_reacts_12_points() {
    assert_eq!(crate::composer::chat_gutter(false), 20.0);
    assert_eq!(crate::composer::chat_gutter(true), 12.0);

    let (mut s, host) = chat();
    // A 520-point pane, laid out with the 20-point gutters: 480 points of composer.
    assert!(!s.composer_measured(&host, 480.0), "the first measure is wide");
    assert_eq!(s.session.composer.widths.get(&host), Some(&520.0), "the pane, gutters included");
    assert!(!s.composer_narrow(&host));
    // Narrowed to a 392-point pane while still laid out with the wide gutters: 352 inside.
    assert!(s.composer_measured(&host, 352.0), "crossing React's breakpoint rebuilds");
    assert_eq!(s.session.composer.widths.get(&host), Some(&392.0));
    assert!(s.composer_narrow(&host));
    // Its 12-point gutters keep it narrow: 368 points inside is still a 392-point pane.
    assert!(!s.composer_measured(&host, 368.0), "a narrow pane stays narrow");
    assert!(s.composer_narrow(&host));
}

/// The drawn dock uses that gutter: on a narrow pane it insets 12 points each side instead of
/// 20, so the composer starts 8 points further left and runs 16 points wider.
#[test]
fn the_chat_dock_draws_reacts_12_point_gutter_on_a_narrow_pane() {
    let wide = tray_rect(520.0);
    let narrow = tray_rect(380.0);
    assert_eq!(narrow[0], wide[0] - 8.0, "the left gutter drops to 12 points: {narrow:?} vs {wide:?}");
    assert_eq!(narrow[2], wide[2] + 16.0, "and the composer gains 8 points on each side");
}

/// The chat composer tray's presented `[x, y, width, height]` for a pane measured `pane` points
/// wide, in an 800-point window (a desktop shell whose chat pane is under React's 400-point
/// neighbour, `COLUMN_MAX_W`).
fn tray_rect(pane: f32) -> [f32; 4] {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    let mut rt = rune::Runtime::new(s, crate::view, (800.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update_if(|s, _| {
        s.install_new_chat("chat-1", "agent-1");
        // A docked composer, not the empty chat's start block.
        crate::tests::with_history(s, "chat-1");
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
        true
    });
    rt.frame(0.05);
    rt.frame(0.5);
    rt.update_if(|s, _| {
        s.session.composer.widths.insert(Host::Chat("chat-1".into()), pane);
        true
    });
    rt.frame(0.6);
    let (rect, _) = rt.presented("composer-chat-chat-1-tray").expect("the chat's composer tray");
    rect
}

/// React's phone text floor lifts `text-sm` to 15/24 on a phone, and
/// `PHONE_CONTEXT_ROW_CLASS` makes the workspace strip regular weight: the launcher's agent
/// chip and its "Current checkout" read exactly that, not the desktop's 12/16 medium.
#[test]
fn the_phone_launcher_text_sits_on_the_phone_text_floor() {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    s.agents_loaded(Some(json!([{ "id": "cfg", "name": "Agent" }])));
    let project = s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-a").expect("alpha");
    project.client.git_branch = Some("main".into());
    project.client.is_git_repo = Some(true);
    let mut rt = rune::Runtime::new(s, crate::view, (390.0, 844.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let elements = rt.elements();
    let text_style_of = |key: &str, words: &str| -> Option<(f32, f32, f32)> {
        let parent = elements.iter().find(|e| e.key.as_deref() == Some(key))?;
        elements
            .iter()
            .filter(|e| e.path.starts_with(&parent.path) && e.path != parent.path)
            .find(|e| e.text.as_deref() == Some(words))
            .and_then(|e| e.text_style.as_ref())
            .map(|style| (style.size, style.line_height, style.weight))
    };
    assert_eq!(
        text_style_of("composer-launcher-p-a-agent", "Agent"),
        Some((15.0, 24.0, 400.0)),
        "the agent pill"
    );
    assert_eq!(
        text_style_of("composer-launcher-p-a-strip-workspace", "Current checkout"),
        Some((15.0, 24.0, 400.0)),
        "Current checkout: 15 px regular"
    );
}

#[test]
fn the_desktop_troupe_tools_submenu_lists_every_tool_and_a_pick_puts_its_pill() {
    let mut rt = crate::tests::runtime_with(crate::tests::showing_alpha(), (1280.0, 800.0));
    rt.frame(0.0);
    let host = Host::Launcher("p-a".into());
    rt.update_if(|s, _| {
        let draft = s.draft_mut(&host);
        draft.add_open = true;
        draft.tools_open = true;
        true
    });
    rt.frame(0.016);
    rt.frame(1.0);
    let labels: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role == "menuitem")
        .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("composer-launcher-p-a-tools-item")))
        .filter_map(|e| e.label)
        .collect();
    assert_eq!(labels, ["Browser", "Canvas", "Computer Use", "Automations", "Orchestrate"]);
    let texts: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(texts.iter().any(|t| t == "Operate desktop apps in the background"), "each tool shows its line");
    // The label at 0, then Browser, Canvas, Computer Use.
    crate::tests::tap(&mut rt, "composer-launcher-p-a-tools-item3");
    let doc = ui::composer::field::doc_of(&rt.state.draft(&host).expect("draft").edit);
    let pills: Vec<&Pill> = doc.pills().collect();
    assert_eq!(pills, [&Pill::Tool { id: "comu".into() }], "the pick puts a Computer Use pill");
    assert!(
        ui::composer::wire::replace_tools(&doc.display_text()).contains("(Use the computer use tools from the troupe MCP server)"),
        "the agent reads the computer use request"
    );
}
