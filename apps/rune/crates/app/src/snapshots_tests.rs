use client::terminal::Command as TermCommand;
use client::ws::{Command, Output};
use rune::{Env, Runtime};
use serde_json::{Value, json};
use troupe_protocol::terminal::WebTerminalRequestType;
use troupe_protocol::ws::WsRequestType;

use crate::snapshots::{CREATE, DELETE, RESTORE};
use crate::tests::{read_reply, showing_alpha};
use crate::{Route, State, view};

fn saved(id: &str, name: &str, cwds: &[&str]) -> Value {
    let terminals: Vec<Value> = cwds
        .iter()
        .enumerate()
        .map(|(i, cwd)| json!({ "id": format!("{id}-t{i}"), "name": format!("{name} {i}"), "shell": "bash", "cwd": cwd, "scrollback": [] }))
        .collect();
    json!({ "id": id, "projectId": "p-a", "name": name, "createdAt": "2026-11-19T08:30:00.000Z", "terminals": terminals, "activeTerminalId": null })
}

fn list() -> Value {
    json!({ "snapshots": [saved("a", "Alpha", &["/w/a"]), saved("b", "Beta", &["/w/b1", "/w/b2"]), saved("c", "Gamma", &[])], "updatedAt": "2026-11-19T09:00:00.000Z" })
}

fn last_store_call(s: &State, kind: WsRequestType) -> (u64, Value) {
    s.session.sync
        .sent
        .iter()
        .rev()
        .find_map(|c| match c {
            Command::Call { call, kind: k, payload, .. } if *k == kind => Some((*call, payload.clone())),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no {kind:?} sent"))
}

/// Alpha's snapshots page with the saved list read.
fn page() -> State {
    let mut s = showing_alpha();
    s.route = Route::Snapshots;
    s.load_snapshots();
    let (call, payload) = last_store_call(&s, WsRequestType::StoreRead);
    assert!(payload["key"].as_str().unwrap().ends_with("/snapshots/p-a"), "{payload}");
    s.apply(read_reply(call, list()));
    assert_eq!(s.snapshot_list().iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["Alpha", "Beta", "Gamma"]);
    s
}

fn pick(s: &State, id: &str) -> model::snapshots::Snapshot {
    s.session.snapshots.model.find(id).cloned().expect("listed")
}

#[test]
fn the_delete_confirm_removes_the_picked_snapshot_only() {
    let mut s = page();
    s.ask_delete(pick(&s, "b"));
    assert!(s.overlays.is_open(DELETE));
    s.confirm_delete();
    let (read, _) = last_store_call(&s, WsRequestType::StoreRead);
    s.apply(read_reply(read, list()));
    let (write, payload) = last_store_call(&s, WsRequestType::StoreWrite);
    let ids: Vec<&str> = payload["value"]["data"]["snapshots"].as_array().unwrap().iter().map(|x| x["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["a", "c"]);
    assert!(payload["value"]["data"]["updatedAt"].as_str().is_some_and(|at| at.len() == 24));
    assert!(s.overlays.is_open(DELETE), "open until the write lands");
    assert!(s.close_top(), "Escape is taken");
    assert!(s.overlays.is_open(DELETE), "and refused while the delete runs");
    s.apply(Output::Reply { call: write, result: Ok(Some(json!({ "revision": 4 }))) });
    assert!(!s.overlays.is_open(DELETE));
    assert_eq!(s.snapshot_list().iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["a", "c"]);
}

#[test]
fn restore_reads_the_picked_snapshot_spawns_its_terminals_and_returns_to_the_workspace() {
    let mut s = page();
    s.ask_restore(pick(&s, "b"));
    s.session.terms.sent.clear();
    s.confirm_restore();
    assert!(s.session.snapshots.restoring);
    let (read, _) = last_store_call(&s, WsRequestType::StoreRead);
    s.apply(read_reply(read, list()));
    let spawns: Vec<Value> = s
        .session.terms
        .sent
        .iter()
        .filter_map(|c| match c {
            TermCommand::Call { kind: WebTerminalRequestType::Spawn, payload, .. } => Some(payload.clone()),
            _ => None,
        })
        .collect();
    let cwds: Vec<&str> = spawns.iter().map(|p| p["cwd"].as_str().unwrap()).collect();
    assert_eq!(cwds, ["/w/b1", "/w/b2"]);
    assert!(spawns.iter().all(|p| p["shell"] == json!("bash") && p["projectId"] == json!("p-a")));
    assert_eq!(s.route, Route::Workspace);
    assert!(!s.overlays.is_open(RESTORE));
    assert_eq!(s.session.snapshots.names.values().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["Beta 0", "Beta 1"]);
}

#[test]
fn create_writes_the_new_snapshot_on_top_and_closes_once_saved() {
    let mut s = page();
    s.open_create_snapshot();
    s.create_snapshot();
    assert!(s.overlays.is_open(CREATE), "an empty name creates nothing");
    s.session.snapshots.name = rune::TextEdit::new("  Before deploy ");
    s.create_snapshot();
    let (read, _) = last_store_call(&s, WsRequestType::StoreRead);
    s.apply(read_reply(read, list()));
    let (write, payload) = last_store_call(&s, WsRequestType::StoreWrite);
    let first = &payload["value"]["data"]["snapshots"][0];
    assert_eq!((first["name"].as_str(), first["projectId"].as_str()), (Some("Before deploy"), Some("p-a")));
    assert!(first.get("description").is_none(), "an empty description is not saved: {first}");
    assert_eq!(payload["value"]["data"]["snapshots"].as_array().unwrap().len(), 4);
    s.apply(Output::Reply { call: write, result: Ok(Some(json!({ "revision": 4 }))) });
    assert!(!s.overlays.is_open(CREATE));
    assert_eq!(s.snapshot_list()[0].name, "Before deploy");
}

#[test]
fn the_page_lists_cards_and_a_card_delete_opens_the_confirm_naming_it() {
    for (size, phone) in [((1280.0, 800.0), false), ((390.0, 844.0), true)] {
        let mut rt = Runtime::new(page(), view, size, Env::new(true, 1.0));
        rt.frame(0.0);
        rt.frame(0.016);
        assert!(rt.find("snapshot-b").is_some(), "phone={phone}: the card draws");
        crate::tests::tap(&mut rt, "delete-b");
        assert!(rt.state.overlays.is_open(DELETE), "phone={phone}");
        assert_eq!(rt.state.session.snapshots.delete.as_ref().map(|x| x.id.as_str()), Some("b"));
        assert!(crate::tests::present(&rt, "delete-snapshot-dialog"), "phone={phone}");
    }
}

/// `MobileSnapshotCard`'s inline rename: the phone's Rename tap puts the keyboard in the field,
/// with the old name in it, as React's `autoFocus` does.
#[test]
fn the_phone_rename_tap_focuses_the_field_with_the_old_name() {
    let mut rt = Runtime::new(page(), view, (390.0, 844.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    crate::tests::tap(&mut rt, "rename-b");
    let mut focused = None;
    rt.update(|_, tx| focused = tx.focused().map(str::to_owned));
    assert_eq!(focused.as_deref(), Some("snapshot-rename"));
    assert_eq!(rt.state.session.snapshots.renaming.as_deref(), Some("b"));
    assert_eq!(rt.state.session.snapshots.rename.text, "Beta");
    // The keys land in the field, not the page.
    rt.key(rune::KeyEvent { key: rune::Key::Text("!".into()), mods: rune::Mods::default() });
    rt.frame(0.05);
    assert_eq!(rt.state.session.snapshots.rename.text, "Beta!");
}

#[test]
fn the_route_reads_from_the_hash() {
    assert_eq!(Route::from_hash("#/snapshots"), Route::Snapshots);
}

#[test]
fn a_restored_terminal_shows_its_saved_lines_before_the_shells_output() {
    let mut s = page();
    s.ask_restore(pick(&s, "a"));
    s.confirm_restore();
    let (read, _) = last_store_call(&s, WsRequestType::StoreRead);
    let mut saved = list();
    saved["snapshots"][0]["terminals"][0]["scrollback"] = json!(["$ make", "done"]);
    s.apply(read_reply(read, saved));
    let call = *s.session.snapshots.names.keys().next().expect("a spawn");
    s.session.terms.views.insert("pty-9".into(), crate::terminal::TermView::new(std::sync::Arc::new(std::sync::Mutex::new(troupe_term::Term::new(20, 4)))));
    s.snapshot_terminal_named(call, "pty-9");
    let term = s.session.terms.views["pty-9"].cells.lock().unwrap();
    let text: Vec<String> = term.lines().iter().map(|l| troupe_term::text::line_text(l, 0, l.cells.len(), true)).collect();
    assert_eq!(&text[..2], ["$ make", "done"]);
    assert_eq!(s.session.terms.names.get("pty-9").map(String::as_str), Some("Alpha 0"));
}

#[test]
fn a_snapshot_of_another_project_restores_nothing() {
    let mut s = page();
    let mut other = pick(&s, "b");
    other.project_id = "p-b".into();
    s.ask_restore(other);
    s.session.terms.sent.clear();
    let before = s.session.sync.sent.len();
    s.confirm_restore();
    assert_eq!(s.session.sync.sent.len(), before, "no read for a restore into the wrong project");
    assert!(!s.session.snapshots.restoring);
    assert!(!s.overlays.is_open(RESTORE));
}

#[test]
fn a_signed_socket_reads_device_keys_under_the_id_the_host_gave() {
    use client::ws::AuthenticatedReply;
    use troupe_protocol::ws::{AuthDevice, DeviceAccess, DeviceApproval};
    let mut s = showing_alpha();
    let claimed = s.session.device_id.clone();
    s.apply(Output::Authenticated(AuthenticatedReply {
        device: Some(AuthDevice { id: "host-given".into(), approval: DeviceApproval::Approved, access: DeviceAccess::FullControl }),
        ..Default::default()
    }));
    assert_ne!(claimed, "host-given");
    s.route = Route::Snapshots;
    s.load_snapshots();
    let (_, payload) = last_store_call(&s, WsRequestType::StoreRead);
    assert_eq!(payload["key"], "device/host-given/snapshots/p-a");
}

#[test]
fn an_unsigned_socket_keeps_the_claimed_device_id() {
    let mut s = showing_alpha();
    let claimed = s.session.device_id.clone();
    s.apply(Output::Authenticated(client::ws::AuthenticatedReply::default()));
    assert_eq!(s.session.device_id, claimed);
}

#[test]
fn the_first_device_reads_go_again_under_the_id_the_host_gave() {
    use client::ws::AuthenticatedReply;
    use troupe_protocol::ws::{AuthDevice, DeviceAccess, DeviceApproval};
    let mut s = State::default();
    s.session.device_id = "claimed".into();
    s.begin();
    let keys = |s: &State| -> Vec<(u64, String)> {
        s.session.sync
            .sent
            .iter()
            .filter_map(|c| match c {
                Command::Call { call, kind: WsRequestType::StoreRead, payload, .. } => {
                    payload["key"].as_str().filter(|k| k.starts_with("device/")).map(|k| (*call, k.to_owned()))
                }
                _ => None,
            })
            .collect()
    };
    let before = keys(&s);
    assert!(before.iter().all(|(_, k)| k.starts_with("device/claimed/")), "{before:?}");
    s.apply(Output::Authenticated(AuthenticatedReply {
        device: Some(AuthDevice { id: "host-given".into(), approval: DeviceApproval::Approved, access: DeviceAccess::FullControl }),
        ..Default::default()
    }));
    let again: Vec<_> = keys(&s).into_iter().skip(before.len()).collect();
    let rename = |k: &str| k.replacen("device/claimed/", "device/host-given/", 1);
    assert_eq!(again.iter().map(|(_, k)| k.clone()).collect::<Vec<_>>(), before.iter().map(|(_, k)| rename(k)).collect::<Vec<_>>());
    // The refused first reads land after: they are dropped, so nothing reads as missing.
    let (stale, _) = before[0].clone();
    s.apply(Output::Reply { call: stale, result: Err(troupe_protocol::ws::WsError { code: "STORE_KEY_SCOPE".into(), message: "refused".into(), details: None }) });
    assert!(s.session.sync.pending.contains_key(&again[0].0), "the read under the new id is still awaited");
}

/// #2788 item 1e: the snapshots page and its create dialog use React's sentence case.
#[test]
fn the_snapshots_page_and_create_dialog_are_sentence_case() {
    let mut rt = Runtime::new(page(), view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    let says = |rt: &Runtime<State>, words: &str| {
        rt.elements().iter().any(|e| e.text.as_deref() == Some(words) || e.label.as_deref() == Some(words))
    };
    assert!(says(&rt, "Create new snapshot"), "the header button");
    rt.update(|s, _| s.open_create_snapshot());
    rt.frame(0.016);
    rt.frame(0.05);
    assert!(says(&rt, "Create snapshot"), "the dialog title");
    assert!(says(&rt, "Snapshot name"), "the name field's label");
}

/// On the phone, Files and New terminal are reachable from the Snapshots page.
#[test]
fn a_file_or_a_terminal_opened_from_the_snapshots_page_is_on_screen() {
    let open: [fn(&mut State); 3] = [
        |s| {
            s.open_file("/w/alpha/a.md");
        },
        |s| {
            s.open_file("/w/alpha/plan.figcraft");
        },
        |s| s.new_terminal(None),
    ];
    for open in open {
        let mut s = crate::tests::showing_alpha();
        s.route = Route::Snapshots;
        s.new_chat.quick = Some(crate::new_chat::QuickView::Chat("q-1".into()));
        open(&mut s);
        assert_eq!(s.route, Route::Workspace);
        assert_eq!(s.new_chat.quick, None, "no quick chat lies over it");
    }
    let mut own = crate::tests::showing_alpha();
    own.route = Route::ThreadWindow("chat-1".into());
    own.open_file("/w/alpha/a.md");
    assert_eq!(own.route, Route::ThreadWindow("chat-1".into()), "a chat's own window stays what it is");
}
