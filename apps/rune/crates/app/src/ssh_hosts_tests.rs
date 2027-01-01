use client::ws::{Command, Output};
use client::{Config, HostLocalCredential};
use rune::{Key, KeyEvent, Mods, Runtime, TextEdit};
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::ssh::{CLOSE_SESSION, DELETE_HOST, EDITOR, HOST_MENU};
use crate::tests::{present, read_reply, runtime_with, showing_alpha, tap};

fn profile(id: &str, group: Option<&str>, tags: &[&str], favorite: bool) -> model::ssh::Profile {
    model::ssh::Profile {
        id: id.into(),
        name: id.into(),
        host: format!("{id}.example"),
        port: 22,
        username: "deploy".into(),
        auth_method: "password".into(),
        group: group.map(str::to_owned),
        tags: (!tags.is_empty()).then(|| tags.iter().map(|tag| (*tag).to_owned()).collect()),
        favorite,
        ..model::ssh::Profile::default()
    }
}

fn library() -> Vec<model::ssh::Profile> {
    vec![
        profile("web", Some("Production"), &["nginx"], false),
        profile("db", Some("Production"), &[], false),
        profile("lab", None, &[], false),
        profile("bastion", Some("Production"), &[], true),
    ]
}

fn sent(s: &State, kind: WsRequestType) -> Vec<Value> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call {
                kind: k, payload, ..
            } if *k == kind => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

fn hosts_workspace(profiles: Vec<model::ssh::Profile>) -> Runtime<State> {
    let mut s = showing_alpha();
    let chat = json!({ "sessionId": "chat-1", "projectId": "p-a", "title": "How does the web client decide", "lastActivityAt": 0.0 });
    s.apply(Output::Reply {
        call: 6,
        result: Ok(Some(json!([chat]))),
    });
    s.apply(read_reply(8, Value::Null));
    s.apply(read_reply(9, Value::Null));
    s.install_new_chat("chat-0", "agent-1");
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab(
        "chat-0".into(),
        None,
    ));
    s.ssh.model.set_profiles(profiles);
    s.first_run.config = Some(Config {
        base_url: "http://localhost".into(),
        token: None,
        device_id: "device".into(),
        client_instance_id: "client".into(),
        seed: 0,
        expected_host_id: None,
        host_local: Some(HostLocalCredential::new(|| None)),
        device: None,
    });
    s.ssh.model.select_profile(Some("bastion"));
    let rt = runtime_with(s, (1280.0, 800.0));
    assert!(present(&rt, "ssh-hosts"), "the Hosts tab is showing");
    rt
}

fn headings(rt: &Runtime<State>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role == "heading")
        .filter_map(|e| e.label)
        .collect()
}

fn focused(rt: &mut Runtime<State>) -> Option<String> {
    let mut out = None;
    rt.update(|_, tx| out = tx.focused().map(str::to_owned));
    out
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.016);
    rt.frame(0.032);
}

/// The test runtime does not install the app key hook. The real app does (`spec`).
fn install_keys(rt: &mut Runtime<State>) {
    rt.on_key = Some(|s, ev, tx| crate::keys::on_key(s, ev, tx));
}

fn menu_labels(rt: &Runtime<State>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role == "menuitem")
        .filter_map(|e| e.label)
        .collect()
}

#[test]
fn hosts_are_grouped_and_a_search_hides_the_ones_that_do_not_match() {
    let mut rt = hosts_workspace(library());
    assert_eq!(
        headings(&rt),
        vec![
            "Favorites 1".to_owned(),
            "Production 2".to_owned(),
            "Other hosts 1".to_owned()
        ]
    );
    assert!(present(&rt, "ssh-host-search"));
    rt.update(|s, _| s.ssh.query = TextEdit::new("nginx"));
    rt.frame(0.016);
    assert!(present(&rt, "ssh-host-web"));
    assert!(!present(&rt, "ssh-host-db"));
    assert!(!present(&rt, "ssh-host-bastion"));
    rt.update(|s, _| s.ssh.query = TextEdit::new("zzz"));
    rt.frame(0.016);
    let words: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(
        words.iter().any(|w| w == "No hosts match “zzz”."),
        "{words:?}"
    );
    tap(&mut rt, "ssh-show-all-hosts");
    assert!(rt.state.ssh.query.text.is_empty());
    assert!(present(&rt, "ssh-host-lab"));
}

#[test]
fn slash_focuses_search_and_escape_clears_it() {
    let mut rt = hosts_workspace(library());
    install_keys(&mut rt);
    press(&mut rt, Key::Text("/".into()));
    assert_eq!(focused(&mut rt).as_deref(), Some("ssh-host-search"));
    assert!(
        rt.state.ssh.query.text.is_empty(),
        "the slash key is not typed into the field"
    );
    rt.update(|s, tx| {
        s.ssh.query = TextEdit::new("db");
        tx.focus("ssh-host-search", true);
    });
    rt.frame(0.016);
    press(&mut rt, Key::Escape);
    assert!(rt.state.ssh.query.text.is_empty());
}

#[test]
fn slash_does_not_steal_a_key_from_a_session_tab() {
    let mut rt = hosts_workspace(library());
    install_keys(&mut rt);
    rt.update(|s, _| s.ssh_connect("web"));
    rt.frame(0.016);
    press(&mut rt, Key::Text("/".into()));
    assert_ne!(focused(&mut rt).as_deref(), Some("ssh-host-search"));
    assert!(rt.state.ssh.query.text.is_empty());
}

#[test]
fn a_host_with_a_session_offers_another_one_from_the_row_and_the_menu() {
    let mut rt = hosts_workspace(library());
    rt.update(|s, _| s.ssh_connect("web"));
    rt.update(|s, _| s.ssh.model.set_active_tab(model::ssh::HOSTS_TAB));
    rt.frame(0.016);
    let label = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("ssh-connect-web"))
        .and_then(|e| e.label);
    assert_eq!(label.as_deref(), Some("Open another session"));
    let opens = sent(&rt.state, WsRequestType::SshSessionOpen).len();
    rt.update(|_, tx| {
        tx.focus("ssh-host-web", true);
    });
    rt.frame(0.1);
    rt.key(KeyEvent {
        key: Key::ContextMenu,
        mods: Mods::default(),
    });
    rt.frame(0.2);
    assert!(rt.state.overlays.is_open(HOST_MENU));
    assert_eq!(
        menu_labels(&rt),
        vec![
            "Open another session".to_owned(),
            "Edit".to_owned(),
            "Duplicate".to_owned(),
            "Add to favorites".to_owned(),
            "Delete".to_owned(),
        ]
    );
    let item = rt
        .elements()
        .into_iter()
        .find(|e| e.role == "menuitem" && e.label.as_deref() == Some("Open another session"))
        .and_then(|e| e.key)
        .expect("menu row");
    tap(&mut rt, &item);
    assert_eq!(
        sent(&rt.state, WsRequestType::SshSessionOpen).len(),
        opens + 1
    );
    assert!(!rt.state.overlays.is_open(HOST_MENU));
}

#[test]
fn the_rail_menu_connects_and_has_no_favorite_row() {
    let mut rt = hosts_workspace(library());
    rt.update(|_, tx| {
        tx.focus("rail-ssh-lab", true);
    });
    rt.frame(0.1);
    rt.key(KeyEvent {
        key: Key::ContextMenu,
        mods: Mods::default(),
    });
    rt.frame(0.2);
    assert_eq!(
        menu_labels(&rt),
        vec![
            "Connect".to_owned(),
            "Edit".to_owned(),
            "Duplicate".to_owned(),
            "Delete".to_owned()
        ]
    );
    let item = rt
        .elements()
        .into_iter()
        .find(|e| e.role == "menuitem" && e.label.as_deref() == Some("Delete"))
        .and_then(|e| e.key)
        .unwrap();
    tap(&mut rt, &item);
    assert!(rt.state.overlays.is_open(DELETE_HOST));
    assert_eq!(
        rt.state.ssh.delete_host.as_ref().map(|(id, _)| id.as_str()),
        Some("lab")
    );
}

#[test]
fn arrow_keys_move_between_the_visible_hosts() {
    let mut rt = hosts_workspace(library());
    rt.update(|_, tx| {
        tx.focus("ssh-connect-bastion", true);
    });
    rt.frame(0.016);
    press(&mut rt, Key::Down);
    assert_eq!(focused(&mut rt).as_deref(), Some("ssh-connect-db"));
    press(&mut rt, Key::Up);
    assert_eq!(focused(&mut rt).as_deref(), Some("ssh-connect-bastion"));
    press(&mut rt, Key::Up);
    assert_eq!(focused(&mut rt).as_deref(), Some("ssh-host-search"));
}

#[test]
fn delete_on_a_focused_session_tab_asks_to_close_it() {
    let mut rt = hosts_workspace(library());
    rt.update(|s, _| {
        s.ssh_connect("web");
        // A live shell asks before it ends. A tab that is still connecting closes at once.
        let tab = s.ssh.model.active_tab.clone();
        s.ssh.model.sessions.iter_mut().find(|session| session.id == tab).expect("session").status = model::ssh::Status::Connected;
    });
    rt.frame(0.016);
    let tab = rt.state.ssh.model.active_tab.clone();
    let key = format!("ssh-tab-{tab}");
    rt.update(move |_, tx| {
        tx.focus(key, true);
    });
    rt.frame(0.016);
    press(&mut rt, Key::Delete);
    assert!(rt.state.overlays.is_open(CLOSE_SESSION), "a connected tab asks before it closes");
    assert_eq!(rt.state.ssh.model.pending_close.as_deref(), Some(tab.as_str()));

    rt.update(|s, tx| {
        s.close(CLOSE_SESSION);
        s.ssh.model.pending_close = None;
        tx.focus("ssh-tab-hosts", true);
    });
    rt.frame(0.016);
    assert_eq!(focused(&mut rt).as_deref(), Some("ssh-tab-hosts"), "the Hosts tab stays in the tab order");
    press(&mut rt, Key::Delete);
    assert!(!rt.state.overlays.is_open(CLOSE_SESSION), "Delete on Hosts does not ask to close it");
}

#[test]
fn organize_saves_the_group_and_tags_and_can_clear_them() {
    let mut s = showing_alpha();
    let mut web = profile("web", Some("Old"), &["old"], true);
    web.auth_method = "agent".into();
    s.ssh.model.set_profiles(vec![web]);
    s.ssh_edit_host(Some("web"));
    assert!(s.overlays.is_open(EDITOR));
    assert_eq!(s.ssh.form.group.text, "Old");
    assert_eq!(s.ssh.form.tags.text, "old");
    s.ssh.form.group = TextEdit::new("Databases");
    s.ssh.form.tags = TextEdit::new(" prod, web, prod ");
    s.ssh_save_host(false);
    let payload = sent(&s, WsRequestType::SshSaveProfile).pop().expect("save");
    assert_eq!(payload["profile"]["group"], "Databases");
    assert_eq!(payload["profile"]["tags"], json!(["prod", "web"]));
    assert_eq!(payload["profile"]["favorite"], true);

    s.ssh.form.saving = false;
    s.ssh.form.group = TextEdit::new("  ");
    s.ssh.form.tags = TextEdit::new("");
    s.ssh_save_host(false);
    let cleared = sent(&s, WsRequestType::SshSaveProfile).pop().unwrap();
    assert!(cleared["profile"].get("group").is_none(), "{cleared}");
    assert!(cleared["profile"].get("tags").is_none(), "{cleared}");
}

/// The Add host dialog's fields centre their line as a web `<input>` does: the caret in Port
/// (with "22" typed) and in the empty Group and Tags fields (showing their placeholders) sits as
/// far under the field's top edge as over its bottom, not at the top of the 34 px box.
#[test]
fn the_add_host_fields_centre_their_text() {
    let mut rt = hosts_workspace(library());
    rt.update(|s, _| s.ssh_edit_host(None));
    rt.frame(0.016);
    rt.frame(0.5);
    for key in ["ssh-form-host", "ssh-form-port", "ssh-form-user", "ssh-form-key", "ssh-form-name", "ssh-form-group", "ssh-form-tags"] {
        rt.update(|_, tx| tx.focus(key.to_owned(), true));
        rt.frame(0.6);
        let e = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} is showing"));
        let (r, c) = (e.rect, e.caret.unwrap_or_else(|| panic!("{key} has a caret")));
        let (above, below) = (c[1] - r[1], r[1] + r[3] - (c[1] + c[3]));
        assert!(above > 0.0 && (above - below).abs() <= 0.5, "{key}: {above} above the line, {below} below: {r:?} {c:?}");
    }
}

#[test]
fn a_pasted_address_is_saved_in_its_parts() {
    // (typed host, typed user, typed port) and the saved (host, user, port)
    let cases = [
        ("[::1]", "ops", None, ("::1", "ops", 22)),
        ("[fe80::1]:2222", "ops", None, ("fe80::1", "ops", 2222)),
        ("fe80::1", "ops", None, ("fe80::1", "ops", 22)),
        (" admin@db.internal:2200 ", "", None, ("db.internal", "admin", 2200)),
        ("admin@db.internal", "ops", None, ("db.internal", "ops", 22)),
        ("db.internal:2200", "ops", Some("2022"), ("db.internal", "ops", 2022)),
    ];
    for (host, user, port, saved) in cases {
        let mut s = showing_alpha();
        s.ssh_edit_host(None);
        s.ssh.form.auth = "agent".into();
        s.ssh.form.host = TextEdit::new(host);
        s.ssh.form.username = TextEdit::new(user);
        if let Some(port) = port {
            s.ssh.form.port.clear();
            s.ssh.form.port.insert(port);
        }
        s.ssh_save_host(false);
        let payload = sent(&s, WsRequestType::SshSaveProfile).pop().unwrap_or_else(|| panic!("{host}: {:?}", s.ssh.form.error));
        let profile = &payload["profile"];
        assert_eq!((profile["host"].as_str(), profile["username"].as_str(), profile["port"].as_u64()), (Some(saved.0), Some(saved.1), Some(saved.2)), "{host}");
        assert_eq!(profile["name"], saved.0, "{host}: the address is its label");
    }
}

/// Only typing makes a port the user's own: neither its value nor a save that failed does.
#[test]
fn a_port_typed_on_purpose_wins_and_one_from_an_address_does_not_stay() {
    let mut rt = Runtime::new(showing_alpha(), crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.update_if(|s, _| {
        s.ssh_edit_host(None);
        s.ssh.form.auth = "agent".into();
        s.ssh.form.host = TextEdit::new("ops@db.internal:2200");
        true
    });
    rt.frame(0.1);
    rt.update(|_, tx| tx.focus("ssh-form-port", false));
    rt.frame(0.2);
    for k in [Key::End, Key::Backspace, Key::Backspace, Key::Text("22".into())] {
        press(&mut rt, k);
    }
    assert_eq!(rt.state.ssh.form.port.text, "22");
    rt.state.ssh_save_host(false);
    let port = |s: &State| sent(s, WsRequestType::SshSaveProfile).pop().map(|p| p["profile"]["port"].clone());
    assert_eq!(port(&rt.state), Some(json!(22)), "typed, although it is the usual one");

    let mut s = showing_alpha();
    s.ssh_edit_host(None);
    s.ssh.form.auth = "agent".into();
    s.ssh.form.host = TextEdit::new("db.internal:2200");
    s.ssh_save_host(false);
    assert_eq!((s.ssh.form.port.text.as_str(), port(&s)), ("2200", None), "a user name is missing");
    s.ssh.form.host = TextEdit::new("alice@other:3300");
    s.ssh_save_host(false);
    assert_eq!(port(&s), Some(json!(3300)));
}

#[test]
fn the_rail_section_with_no_hosts_is_its_header_alone() {
    let rt = hosts_workspace(Vec::new());
    assert!(present(&rt, "rail-section-toggle-ssh"));
    assert!(present(&rt, "rail-ssh-add"));
    assert!(!present(&rt, "rail-section-ssh-list"));
}

#[test]
fn the_rail_section_folds_its_hosts_on_a_chat_rows_measures() {
    let mut rt = hosts_workspace(library());
    let rect = |rt: &Runtime<State>, key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no {key}")).rect;
    let (ssh, quick) = (rect(&rt, "rail-section-ssh"), rect(&rt, "rail-section-quick-chats"));
    assert_eq!((ssh[0], ssh[2], ssh[3]), (quick[0], quick[2], quick[3]), "one header, one column");
    assert_eq!(rect(&rt, "rail-ssh-lab")[3], 30.0);

    tap(&mut rt, "rail-section-toggle-ssh");
    rt.frame(1.0);
    rt.frame(2.0);
    assert!(!present(&rt, "rail-ssh-lab"));
    assert!(present(&rt, "rail-section-count-ssh"), "folded, it says how many");
    assert!(present(&rt, "rail-ssh-add"));

    tap(&mut rt, "rail-section-toggle-ssh");
    rt.frame(3.0);
    assert!(present(&rt, "rail-ssh-lab"));
}

#[test]
fn the_folded_rail_section_says_how_many_hosts_are_connected() {
    let mut rt = hosts_workspace(library());
    tap(&mut rt, "rail-section-toggle-ssh");
    rt.frame(1.0);
    rt.frame(2.0);
    assert!(!present(&rt, "rail-section-connected-ssh"));
    rt.update(|s, _| {
        s.ssh_connect("lab");
        s.ssh.model.sessions.last_mut().expect("a session").status = model::ssh::Status::Connected;
    });
    rt.frame(3.0);
    rt.frame(4.0);
    let mark = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("rail-section-connected-ssh")).expect("the mark");
    assert_eq!(mark.label.as_deref(), Some("1 connected"));
}

#[test]
fn the_rail_marks_the_open_host_until_snapshots_covers_it() {
    let mut rt = hosts_workspace(library());
    let t = rt.state.tokens();
    let ink = |rt: &Runtime<State>, id: &str| {
        let row = format!("rail-ssh-{id}");
        rt.elements().into_iter().find(|e| e.path.contains(&row) && e.text.as_deref() == Some(id)).expect("its name").text_color
    };
    assert_eq!(ink(&rt, "bastion"), Some(ui::shell::row_ink(t, true)));
    assert_eq!(ink(&rt, "lab"), Some(ui::shell::row_ink(t, false)));
    rt.update_if(|s, _| {
        s.route = crate::Route::Snapshots;
        true
    });
    rt.frame(1.0);
    rt.frame(2.0);
    assert_eq!(ink(&rt, "bastion"), Some(ui::shell::row_ink(t, false)));
}
