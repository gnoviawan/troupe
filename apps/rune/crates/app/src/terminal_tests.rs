use serde_json::json;

use super::preserved_entry;

#[test]
fn a_preserved_entry_needs_this_tab_id_and_a_claim() {
    let reply = json!({
        "projectId": "alpha",
        "terminals": [
            { "id": "pty-1", "shell": "/bin/bash", "cwd": "/w/alpha", "pid": 77, "cols": 100, "rows": 30, "claim": "c1", "hasLiveAttachment": false },
            { "id": "pty-2", "shell": "/bin/bash", "cwd": "/w/alpha", "pid": 78, "cols": 80, "rows": 24, "hasLiveAttachment": true }
        ]
    });
    let found = preserved_entry(&reply, "pty-1").expect("pty-1 has a claim");
    assert_eq!((found.pid, found.cols, found.rows, found.claim.as_str()), (77, 100, 30, "c1"));
    assert!(preserved_entry(&reply, "pty-2").is_none(), "no claim, nothing to attach with");
    assert!(preserved_entry(&reply, "pty-3").is_none(), "not preserved");
}

#[test]
fn the_screens_rows_reach_the_accessibility_tree_as_text_runs() {
    let mut rt = crate::term_select::tests::shown(b"hello rows\r\nsecond line");
    rt.update_if(|s, _| {
        s.session.terms.views.get_mut("pty-1").expect("the terminal").screen_reader = true;
        true
    });
    rt.frame(0.1);
    let tree = rt.accessibility_tree();
    let runs: Vec<String> = tree
        .nodes
        .iter()
        .filter(|(_, node)| format!("{:?}", node.role()) == "TextRun")
        .filter_map(|(_, node)| node.value().map(str::to_owned))
        .collect();
    assert_eq!(runs.get(..3), Some(&["hello rows\n".to_owned(), "second line\n".to_owned(), "\n".to_owned()][..]), "{runs:?}");
    assert_eq!(runs.len(), 24, "one run per screen row");
}

#[test]
fn a_terminal_without_screen_reader_mode_hides_its_rows() {
    let mut rt = crate::term_select::tests::shown(b"hello rows\r\nsecond line");
    rt.frame(0.1);
    let tree = format!("{:?}", rt.accessibility_tree());
    assert!(!tree.contains("hello rows"), "{tree}");
    assert!(!tree.contains("second line"), "{tree}");
}

#[test]
fn a_finished_commands_dot_shows_in_the_padding_outside_the_screens_clip() {
    let mut rt = crate::term_select::tests::shown(b"\x1b]133;A;termul\x07ls /nope\r\nno such file\r\n\x1b]133;D;2;termul\x07");
    rt.frame(0.1);
    let elements = rt.elements();
    let dot = elements
        .iter()
        .find(|e| e.label.as_deref() == Some("Command failed (exit code 2)") && !e.exiting)
        .expect("the failure dot");
    assert_eq!((dot.visible[2], dot.visible[3]), (6.0, 6.0), "drawn whole, not clipped: {:?}", dot.visible);
    let grid = elements.iter().find(|e| e.key.as_deref().is_some_and(|k| k.ends_with("-grid"))).expect("the grid").rect;
    assert_eq!(grid[0] - (dot.rect[0] + dot.rect[2]), 5.0, "5 px left of the text");
}

/// Spawn reply `call` makes `id` a live terminal tab of `p-a` in the active pane.
fn spawned(s: &mut crate::State, call: u64, id: &str) {
    let pane = s.session.workspace.tree().active_pane_id.clone();
    s.session.terms.sessions.spawn(call, "p-a", Some(pane));
    s.terminal_output(client::terminal::Output::Reply {
        call,
        result: Ok(json!({ "id": id, "shell": "bash", "cwd": "/a", "pid": 10, "cols": 40, "rows": 20, "claim": "c" })),
    });
}

/// The terminal layout calls sent since the hydration read (call 9), oldest first: (call,
/// written value or None for a read).
fn layout_calls(s: &crate::State) -> Vec<(u64, Option<serde_json::Value>)> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            client::ws::Command::Call { call, payload, .. } if *call > 9 && payload["key"].as_str().is_some_and(|k| k.ends_with("/terminals/p-a")) => {
                Some((*call, payload.get("value").map(|v| v["data"].clone())))
            }
            _ => None,
        })
        .collect()
}

fn layout_writes(s: &crate::State) -> Vec<serde_json::Value> {
    layout_calls(s).into_iter().filter_map(|(_, v)| v).collect()
}

/// Alpha on screen with its workspace record and terminal layout read (`saved` terminals).
fn alpha_with_layout(saved: serde_json::Value) -> crate::State {
    let mut s = crate::tests::showing_alpha();
    s.apply(crate::tests::read_reply(8, serde_json::Value::Null));
    s.apply(crate::tests::read_reply(9, saved));
    s.terminal_layout_tick();
    s
}

/// Lets the debounce run out and answers the re-read with `fresh`; returns the value written,
/// its write left unanswered.
fn save(s: &mut crate::State, fresh: serde_json::Value) -> Option<serde_json::Value> {
    let before = layout_calls(s).len();
    let due = s.terminal_layout_tick()?;
    s.now = due;
    s.terminal_layout_tick();
    let calls = layout_calls(s);
    let (read, value) = calls.get(before).cloned().expect("the key is read again first");
    assert!(value.is_none(), "a read, not a write");
    s.apply(crate::tests::read_reply(read, fresh));
    layout_calls(s).get(before + 1).and_then(|(_, v)| v.clone())
}

/// Answers the last layout write.
fn answer_write(s: &mut crate::State, result: Result<Option<serde_json::Value>, troupe_protocol::ws::WsError>) {
    let (call, _) = layout_calls(s).into_iter().rev().find(|(_, v)| v.is_some()).expect("a write");
    s.apply(client::ws::Output::Reply { call, result });
}

fn tab_of(s: &crate::State, id: &str) -> (String, String) {
    model::workspace::leaves(s.session.workspace.root())
        .into_iter()
        .find_map(|leaf| {
            let tab = leaf.tabs.iter().find(|t| matches!(t, model::workspace::Tab::Terminal { terminal_id, .. } if terminal_id == id))?;
            Some((leaf.id.clone(), tab.id().to_owned()))
        })
        .expect("the terminal's tab")
}

#[test]
fn terminal_names_are_saved_in_the_projects_terminal_layout() {
    let mut s = alpha_with_layout(serde_json::Value::Null);
    assert!(layout_calls(&s).is_empty(), "nothing changed since the read");
    spawned(&mut s, 41, "pty-1");
    // The attach names it; a test state has no terminal link to attach with.
    s.session.terms.names.insert("pty-1".into(), "Terminal 1".into());
    let due = s.terminal_layout_tick().expect("a debounced save");
    assert!(layout_calls(&s).is_empty(), "nothing goes before the debounce");
    assert!((due - s.now - 0.5).abs() < 1e-9);
    let written = save(&mut s, serde_json::Value::Null).expect("the new terminal is saved");
    assert_eq!(written["terminals"][0]["id"], "pty-1");
    assert_eq!(written["terminals"][0]["name"], "Terminal 1");
    assert_eq!(written["terminals"][0]["cwd"], "/a");
    assert_eq!(written["activeTerminalId"], "pty-1");
    answer_write(&mut s, Ok(None));
    assert_eq!(s.terminal_layout_tick(), None, "an unchanged layout is not saved again");
    s.phone.rename = Some(("pty-1".into(), rune::TextEdit::new("server")));
    s.drawer_end_rename(true);
    let written = save(&mut s, json!({ "terminals": [written["terminals"][0].clone()] })).expect("the rename is saved");
    assert_eq!(written["terminals"][0]["name"], "server");
}

#[test]
fn a_terminal_layout_is_still_saved_after_the_link_was_replaced() {
    for lost_write in [false, true] {
        let mut s = alpha_with_layout(serde_json::Value::Null);
        s.session.host = Some(crate::host::Host::quiet());
        spawned(&mut s, 41, "pty-1");
        if lost_write {
            save(&mut s, serde_json::Value::Null).expect("a write is out");
        } else {
            s.now = s.terminal_layout_tick().expect("a debounced save");
            s.terminal_layout_tick();
        }
        let before = layout_calls(&s).len();
        s.connect(crate::host::Host::quiet());
        s.apply(client::ws::Output::Status(client::link::Status::Live));
        s.now = s.terminal_layout_tick().expect("the save is tried again");
        s.terminal_layout_tick();
        assert_eq!(layout_calls(&s).len(), before + 1, "lost_write {lost_write}");
    }
}

#[test]
fn an_entry_react_added_after_runes_read_survives_runes_write() {
    let mut s = alpha_with_layout(serde_json::Value::Null);
    spawned(&mut s, 41, "pty-1");
    s.session.terms.names.insert("pty-1".into(), "Terminal 1".into());
    let react = json!({ "id": "react-9", "name": "dev server", "shell": "zsh", "transcript": "ready\n" });
    let fresh = json!({ "activeTerminalId": "react-9", "terminals": [react.clone()] });
    let written = save(&mut s, fresh).expect("a write");
    let ids: Vec<&str> = written["terminals"].as_array().unwrap().iter().filter_map(|t| t["id"].as_str()).collect();
    assert_eq!(ids, ["react-9", "pty-1"]);
    assert_eq!(written["terminals"][0], react, "React's entry and its transcript are kept");
    assert_eq!(written["activeTerminalId"], "pty-1", "Rune's active terminal is its change");
}

#[test]
fn a_closed_terminal_is_dropped_and_others_are_kept() {
    let saved = json!({ "terminals": [{ "id": "pty-1", "name": "a", "shell": "bash" }, { "id": "old", "name": "b", "shell": "bash" }] });
    let mut s = alpha_with_layout(saved.clone());
    spawned(&mut s, 41, "pty-1");
    let first = save(&mut s, saved.clone()).expect("the attach is saved");
    answer_write(&mut s, Ok(None));
    s.reap_closed_tabs();
    let (pane, tab) = tab_of(&s, "pty-1");
    s.session.workspace.step(model::workspace::Event::CloseTab(pane, tab));
    s.reap_closed_tabs();
    let written = save(&mut s, first).expect("the close is saved");
    let ids: Vec<&str> = written["terminals"].as_array().unwrap().iter().filter_map(|t| t["id"].as_str()).collect();
    assert_eq!(ids, ["old"], "only the terminal closed here goes");
}

#[test]
fn an_active_terminal_change_is_debounced_and_failures_retry_only_when_transient() {
    let mut s = alpha_with_layout(serde_json::Value::Null);
    spawned(&mut s, 41, "pty-1");
    spawned(&mut s, 42, "pty-2");
    let written = save(&mut s, serde_json::Value::Null).expect("saved");
    assert_eq!(written["activeTerminalId"], "pty-2");
    answer_write(&mut s, Ok(None));
    let (pane, tab) = tab_of(&s, "pty-1");
    s.session.workspace.step(model::workspace::Event::SetActiveTab(pane.clone(), tab));
    s.terminal_layout_tick();
    s.now += 0.2;
    let (_, back) = tab_of(&s, "pty-2");
    s.session.workspace.step(model::workspace::Event::SetActiveTab(pane, back));
    assert_eq!(s.terminal_layout_tick(), None, "clicking back before the debounce saves nothing");
    let before = layout_calls(&s).len();
    s.now += 1.0;
    s.terminal_layout_tick();
    assert_eq!(layout_calls(&s).len(), before);
    let err = |code: &str| troupe_protocol::ws::WsError { code: code.into(), message: String::new(), details: None };
    let (pane, tab) = tab_of(&s, "pty-1");
    s.session.workspace.step(model::workspace::Event::SetActiveTab(pane, tab));
    assert_eq!(save(&mut s, written.clone()).expect("saved")["activeTerminalId"], "pty-1");
    answer_write(&mut s, Err(err("STORE_UNAVAILABLE")));
    let due = s.terminal_layout_tick().expect("a transient failure is tried again");
    s.now = due;
    s.terminal_layout_tick();
    let read = layout_calls(&s).last().cloned().expect("read again");
    s.apply(crate::tests::read_reply(read.0, written.clone()));
    answer_write(&mut s, Err(err("STORE_VALUE_TOO_LARGE")));
    let writes = layout_writes(&s).len();
    s.now += 60.0;
    assert_eq!(s.terminal_layout_tick(), None, "a size refusal is not tried again");
    assert_eq!(layout_writes(&s).len(), writes);
}

#[test]
fn transient_failures_stop_after_the_cap() {
    let mut s = alpha_with_layout(serde_json::Value::Null);
    spawned(&mut s, 41, "pty-1");
    save(&mut s, serde_json::Value::Null).expect("saved");
    let err = troupe_protocol::ws::WsError { code: "closed".into(), message: String::new(), details: None };
    answer_write(&mut s, Err(err.clone()));
    for _ in 0..3 {
        let due = s.terminal_layout_tick().expect("tried again");
        s.now = due;
        s.terminal_layout_tick();
        let read = layout_calls(&s).last().cloned().expect("read again");
        s.apply(crate::tests::read_reply(read.0, serde_json::Value::Null));
        answer_write(&mut s, Err(err.clone()));
    }
    s.now += 600.0;
    assert_eq!(s.terminal_layout_tick(), None, "three retries, then it waits for the next change");
}

#[test]
fn a_restored_terminal_takes_its_saved_name() {
    let saved = json!({ "activeTerminalId": "pty-1", "terminals": [{ "id": "pty-1", "name": "server", "shell": "bash", "scrollback": ["x"] }] });
    let mut s = alpha_with_layout(saved);
    s.session.terms.sessions.restore(90, "p-a", "pty-1");
    let reply = json!({ "projectId": "p-a", "terminals": [{ "id": "pty-1", "shell": "bash", "cwd": "/a", "pid": 7, "cols": 80, "rows": 24, "claim": "c1" }] });
    s.terminal_restored(90, Ok(reply));
    assert_eq!(s.session.terms.names.get("pty-1").map(String::as_str), Some("server"), "the name it had before the restart");
}

#[test]
fn a_restore_reply_after_a_project_switch_names_from_its_own_project() {
    let mut s = alpha_with_layout(serde_json::Value::Null);
    s.session.terms.layouts.insert("p-b".into(), vec![json!({ "id": "pty-7", "name": "beta logs", "shell": "bash" })]);
    s.session.terms.sessions.restore(91, "p-b", "pty-7");
    let reply = json!({ "projectId": "p-b", "terminals": [{ "id": "pty-7", "shell": "bash", "cwd": "/b", "pid": 8, "cols": 80, "rows": 24, "claim": "c2" }] });
    s.terminal_restored(91, Ok(reply));
    assert_eq!(s.session.terms.names.get("pty-7").map(String::as_str), Some("beta logs"));
}

#[test]
fn a_new_terminal_in_a_project_with_no_path_uses_the_hosts_default_folder() {
    let mut s = alpha_with_layout(serde_json::Value::Null);
    let active = s.session.projects.store.active_project_id.clone();
    s.session.projects.store.projects.iter_mut().filter(|p| p.id == active).for_each(|p| p.path = None);
    s.new_terminal(None);
    let spawn = s
        .session.terms
        .sent
        .iter()
        .rev()
        .find_map(|c| match c {
            client::terminal::Command::Call { kind: troupe_protocol::terminal::WebTerminalRequestType::Spawn, payload, .. } => Some(payload.clone()),
            _ => None,
        })
        .expect("a terminal is still opened");
    assert!(spawn.get("cwd").is_none_or(serde_json::Value::is_null), "no cwd: the host picks: {spawn}");
}

#[test]
fn a_rename_survives_a_failed_write_and_its_retry() {
    let saved = json!({ "terminals": [{ "id": "pty-1", "name": "Terminal 1", "shell": "bash", "cwd": "/a" }] });
    let mut s = alpha_with_layout(saved.clone());
    spawned(&mut s, 41, "pty-1");
    s.session.terms.names.insert("pty-1".into(), "Terminal 1".into());
    s.terminal_layout_tick();
    s.phone.rename = Some(("pty-1".into(), rune::TextEdit::new("api")));
    s.drawer_end_rename(true);
    assert_eq!(save(&mut s, saved.clone()).expect("a write")["terminals"][0]["name"], "api");
    let err = troupe_protocol::ws::WsError { code: "STORE_UNAVAILABLE".into(), message: String::new(), details: None };
    answer_write(&mut s, Err(err));
    let due = s.terminal_layout_tick().expect("tried again");
    s.now = due;
    s.terminal_layout_tick();
    let read = layout_calls(&s).last().cloned().expect("read again");
    s.apply(crate::tests::read_reply(read.0, saved));
    assert_eq!(layout_writes(&s).last().expect("the retry writes")["terminals"][0]["name"], "api", "the key still has the old name: the rename is sent again");
}

#[test]
fn a_failed_layout_read_is_read_again_before_any_save() {
    let mut s = crate::tests::showing_alpha();
    s.apply(crate::tests::read_reply(8, serde_json::Value::Null));
    let err = troupe_protocol::ws::WsError { code: "closed".into(), message: String::new(), details: None };
    s.apply(client::ws::Output::Reply { call: 9, result: Err(err) });
    spawned(&mut s, 41, "pty-1");
    let due = s.terminal_layout_tick().expect("a read again is due");
    assert!(layout_calls(&s).is_empty(), "nothing is written over a layout not read");
    s.now = due;
    s.terminal_layout_tick();
    let (call, value) = layout_calls(&s).last().cloned().expect("the layout is read again");
    assert!(value.is_none());
    s.apply(crate::tests::read_reply(call, json!({ "terminals": [{ "id": "react-1", "name": "x", "shell": "" }] })));
    assert!(s.session.terms.layouts.contains_key("p-a"), "the layout is known now, so saves can run");
}

#[test]
fn a_layout_being_read_again_is_asked_for_after_the_link_was_replaced() {
    let mut s = crate::tests::showing_alpha();
    s.session.host = Some(crate::host::Host::quiet());
    s.apply(crate::tests::read_reply(8, serde_json::Value::Null));
    let err = troupe_protocol::ws::WsError { code: "closed".into(), message: String::new(), details: None };
    s.apply(client::ws::Output::Reply { call: 9, result: Err(err) });
    s.now = s.terminal_layout_tick().expect("a read again is due");
    s.terminal_layout_tick();
    assert_eq!(layout_calls(&s).len(), 1, "it is on the wire");

    s.connect(crate::host::Host::quiet());
    s.apply(client::ws::Output::Status(client::link::Status::Live));
    let due = s.terminal_layout_tick().expect("due again");
    assert!(due < s.now + 60.0, "soon, not at the end of time: {due}");
    s.now = due;
    s.terminal_layout_tick();
    assert_eq!(layout_calls(&s).len(), 2);
}

fn spawn_calls(s: &crate::State) -> Vec<(u64, serde_json::Value)> {
    s.session.terms
        .sent
        .iter()
        .filter_map(|c| match c {
            client::terminal::Command::Call { call, kind: troupe_protocol::terminal::WebTerminalRequestType::Spawn, payload, .. } => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_restored_tab_whose_pty_is_gone_gets_a_fresh_shell_in_the_same_tab() {
    let saved = json!({ "activeTerminalId": "pty-1", "terminals": [{ "id": "pty-1", "name": "server", "shell": "zsh", "cwd": "/saved/dir" }] });
    let mut s = alpha_with_layout(saved);
    let pane = s.session.workspace.tree().active_pane_id.clone();
    s.session.workspace.step(model::workspace::Event::AddTerminalTab("pty-1".into(), Some(pane)));
    s.session.terms.sessions.restore(90, "p-a", "pty-1");
    // The host answers `list_preserved` with nothing: the quit took its PTYs with it.
    s.terminal_restored(90, Ok(json!({ "projectId": "p-a", "terminals": [] })));
    let spawns = spawn_calls(&s);
    let (call, payload) = spawns.last().expect("a fresh shell is asked for");
    assert_eq!((payload["cwd"].as_str(), payload["shell"].as_str()), (Some("/saved/dir"), Some("zsh")), "the saved folder and shell");
    assert_eq!(s.session.terms.restarts.get(call).map(String::as_str), Some("pty-1"));
    s.terminal_output(client::terminal::Output::Reply {
        call: *call,
        result: Ok(json!({ "id": "pty-9", "shell": "zsh", "cwd": "/saved/dir", "pid": 11, "cols": 40, "rows": 20, "claim": "c9" })),
    });
    assert!(s.shows_terminal("pty-9"), "the tab moved to the new shell");
    assert!(!s.shows_terminal("pty-1"), "the dead id is gone");
    assert_eq!(s.session.terms.names.get("pty-9").map(String::as_str), Some("server"), "under its saved name, not a raw id");
}

#[test]
fn a_failed_list_preserved_also_respawns_the_restored_tab() {
    let mut s = alpha_with_layout(json!({ "terminals": [{ "id": "pty-1", "name": "x" }] }));
    let pane = s.session.workspace.tree().active_pane_id.clone();
    s.session.workspace.step(model::workspace::Event::AddTerminalTab("pty-1".into(), Some(pane)));
    s.session.terms.sessions.restore(91, "p-a", "pty-1");
    let err = client::terminal::TermError { code: "closed".into(), message: String::new() };
    s.terminal_restored(91, Err(err));
    assert_eq!(spawn_calls(&s).len(), 1);
}

#[test]
fn a_restore_reply_during_a_project_switch_does_not_respawn_in_the_new_project() {
    let mut s = alpha_with_layout(json!({ "terminals": [{ "id": "pty-1", "name": "x", "cwd": "/saved/dir" }] }));
    let pane = s.session.workspace.tree().active_pane_id.clone();
    s.session.workspace.step(model::workspace::Event::AddTerminalTab("pty-1".into(), Some(pane)));
    s.session.terms.sessions.restore(92, "p-a", "pty-1");
    // The switch to beta is picked but its workspace has not loaded: alpha is still shown.
    s.session.projects.store.active_project_id = "p-b".into();
    s.terminal_restored(92, Ok(json!({ "projectId": "p-a", "terminals": [] })));
    assert!(spawn_calls(&s).is_empty(), "no shell spawned under beta with alpha's saved folder");
    assert!(s.session.terms.sessions.should_restore("pty-1"), "asked again once alpha is shown and settled");
}

/// Answers every workspace and terminal layout read the last project pick sent, with nothing.
fn finish_switch(s: &mut crate::State) {
    for _ in 0..2 {
        let call = crate::composer_accounts_tests::calls(s, troupe_protocol::ws::WsRequestType::StoreRead).last().expect("a record read").0;
        s.apply(client::ws::Output::Reply { call, result: Ok(None) });
    }
}

#[test]
fn a_replacement_shell_released_by_a_switch_is_asked_for_again_on_return() {
    let mut s = alpha_with_layout(json!({ "terminals": [{ "id": "pty-1", "name": "server", "cwd": "/saved/dir" }] }));
    let pane = s.session.workspace.tree().active_pane_id.clone();
    s.session.workspace.step(model::workspace::Event::AddTerminalTab("pty-1".into(), Some(pane)));
    s.session.terms.sessions.restore(93, "p-a", "pty-1");
    s.terminal_restored(93, Ok(json!({ "projectId": "p-a", "terminals": [] })));
    let (call, _) = spawn_calls(&s).last().cloned().expect("a fresh shell is asked for");
    // The user moves to beta before the spawn reply lands: the new PTY is released.
    s.select_project("p-b");
    finish_switch(&mut s);
    assert_eq!(s.session.workspace.project(), Some("p-b"));
    s.terminal_output(client::terminal::Output::Reply {
        call,
        result: Ok(json!({ "id": "pty-9", "shell": "zsh", "cwd": "/saved/dir", "pid": 11, "cols": 40, "rows": 20, "claim": "c9" })),
    });
    assert!(!s.session.terms.sessions.sessions.contains_key("pty-9"), "released: nothing shows it");
    assert!(s.session.terms.sessions.should_restore("pty-1"), "alpha's dead tab is asked about again");
    // Back on alpha (its tree comes back from memory): the tab is asked about once, as
    // `reap_closed_tabs` does with a host, and gets exactly one fresh shell.
    s.select_project("p-a");
    assert!(s.workspace_settled() && s.shows_terminal("pty-1"));
    let before = spawn_calls(&s).len();
    s.session.terms.sessions.restore(94, "p-a", "pty-1");
    assert!(!s.session.terms.sessions.should_restore("pty-1"), "asked once");
    s.terminal_restored(94, Ok(json!({ "projectId": "p-a", "terminals": [] })));
    assert_eq!(spawn_calls(&s).len(), before + 1, "exactly one new shell for the tab");
}

fn focused_key(rt: &mut rune::Runtime<crate::State>) -> Option<String> {
    let mut key = None;
    rt.update(|_, tx| key = tx.focused().map(str::to_owned));
    key
}

#[test]
fn closing_a_terminal_pane_hands_keyboard_focus_to_the_remaining_terminal() {
    let mut rt = crate::term_select::tests::shown(b"one");
    rt.update_if(|s, _| {
        s.session.terms.views.insert("pty-2".into(), crate::terminal::TermView::new(std::sync::Arc::new(std::sync::Mutex::new(troupe_term::Term::new(80, 24)))));
        let pane = s.session.workspace.tree().active_pane_id.clone();
        s.session.workspace.step(model::workspace::Event::AddTerminalTab("pty-2".into(), Some(pane.clone())));
        let (_, tab) = tab_of(s, "pty-2");
        s.session.workspace.step(model::workspace::Event::MoveTabToNewSplit(
            tab,
            pane.clone(),
            pane,
            model::workspace::Position::Right,
        ));
        true
    });
    rt.frame(0.05);
    rt.update_if(|s, _| {
        s.reap_closed_tabs();
        true
    });
    rt.update_if(|_, tx| {
        tx.focus("terminal-surface-pty-2", false);
        true
    });
    rt.frame(0.05);
    assert_eq!(focused_key(&mut rt).as_deref(), Some("terminal-surface-pty-2"), "the second terminal has focus");
    rt.update_if(|s, tx| {
        s.refocus_after_close(tx);
        true
    });
    rt.update_if(|s, _| {
        let (pane, tab) = tab_of(s, "pty-2");
        s.session.workspace.step(model::workspace::Event::CloseTab(pane, tab));
        s.reap_closed_tabs();
        true
    });
    rt.frame(0.05);
    rt.update_if(|s, tx| {
        s.refocus_after_close(tx);
        true
    });
    rt.frame(0.05);
    assert_eq!(focused_key(&mut rt).as_deref(), Some("terminal-surface-pty-1"), "typing continues in the remaining terminal");
}

/// Whether the screen shows `line` (and it is not leaving).
fn shows(rt: &rune::Runtime<crate::State>, line: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(line))
}

/// #2363: when the shell exits on its own the host emits the PTY's exit event, and the native
/// (desktop) client shows React's exited line under the screen, as the web client does.
#[test]
fn the_hosts_exit_event_shows_the_exited_line_under_the_screen() {
    let mut rt = crate::term_select::tests::shown(b"$ sleep 8886 &\r\n$ exit\r\n");
    rt.update_if(|s, _| {
        s.session.terms.sessions.spawn(1, "p-a", None);
        let pty = model::terminal::Spawned {
            id: "pty-1".into(),
            shell: "bash".into(),
            cwd: "/a".into(),
            pid: 10,
            cols: 80,
            rows: 24,
            claim: "c".into(),
        };
        s.session.terms.sessions.spawned(1, pty);
        true
    });
    rt.frame(0.1);
    assert!(!shows(&rt, "Process exited with code 0"), "a live shell shows no exited line");

    rt.update_if(|s, _| {
        s.terminal_output(client::terminal::Output::Event(troupe_protocol::terminal::WebTerminalEventPayload::Exit {
            terminal_id: "pty-1".into(),
            exit_code: Some(0),
            signal: None,
        }));
        true
    });
    rt.frame(0.2);
    assert!(shows(&rt, "Process exited with code 0"));
    assert_eq!(rt.state.session.terms.sessions.get("pty-1").map(|s| &s.status), Some(&model::terminal::Status::Exited { code: Some(0) }));
}

/// The shell on the newest spawn, or None when that spawn leaves the shell to the host.
fn spawn_shell(s: &crate::State) -> Option<String> {
    let payload = s.session.terms.sent.iter().rev().find_map(|c| match c {
        client::terminal::Command::Call { kind: troupe_protocol::terminal::WebTerminalRequestType::Spawn, payload, .. } => Some(payload),
        _ => None,
    });
    payload.and_then(|payload| payload.get("shell").and_then(serde_json::Value::as_str).map(str::to_owned))
}

#[test]
fn a_new_terminal_uses_the_project_shell_then_the_app_shell() {
    let mut s = alpha_with_layout(serde_json::Value::Null);
    s.set_setting("defaultShell", json!("/bin/zsh"));
    s.spawn_terminal(None);
    assert_eq!(spawn_shell(&s).as_deref(), Some("/bin/zsh"));
    s.session.projects.store.projects.iter_mut().filter(|p| p.id == "p-a").for_each(|p| p.client.default_shell = Some("/bin/fish".into()));
    s.spawn_terminal(None);
    assert_eq!(spawn_shell(&s).as_deref(), Some("/bin/fish"), "the project shell wins");
    s.spawn_terminal_with(None, None, Some("/bin/bash".into()));
    assert_eq!(spawn_shell(&s).as_deref(), Some("/bin/bash"), "an explicit shell wins");
    s.session.projects.store.projects.iter_mut().filter(|p| p.id == "p-a").for_each(|p| p.client.default_shell = None);
    s.set_setting("defaultShell", json!(""));
    let sent = s.session.terms.sent.len();
    s.spawn_terminal(None);
    assert!(s.session.terms.sent.len() > sent, "a terminal still opens");
    assert_eq!(spawn_shell(&s), None, "an empty setting is the host's system shell");
}

#[test]
fn a_new_terminal_gets_the_project_env_and_not_an_unloaded_secret() {
    let mut s = alpha_with_layout(serde_json::Value::Null);
    s.session.projects.store.projects.iter_mut().filter(|p| p.id == "p-a").for_each(|p| {
        p.client.env_vars = Some(vec![
            model::prefs::EnvVar { key: "PATH".into(), value: "/opt/bin".into(), is_secret: None },
            model::prefs::EnvVar { key: "TOKEN".into(), value: "[REDACTED]".into(), is_secret: Some(true) },
        ]);
    });
    s.spawn_terminal(None);
    let payload = s.session.terms.sent.iter().rev().find_map(|c| match c {
        client::terminal::Command::Call { kind: troupe_protocol::terminal::WebTerminalRequestType::Spawn, payload, .. } => Some(payload),
        _ => None,
    }).expect("a spawn");
    assert_eq!(payload["env"]["PATH"], "/opt/bin");
    assert!(payload["env"].get("TOKEN").is_none(), "the placeholder is not the secret: {}", payload["env"]);
    s.project_secret_replied(
        crate::project_secrets::SecretCall::Load { project_id: "p-a".into(), key: "TOKEN".into() },
        Ok(json!("raw-secret")),
    );
    s.spawn_terminal(None);
    let payload = s.session.terms.sent.iter().rev().find_map(|c| match c {
        client::terminal::Command::Call { kind: troupe_protocol::terminal::WebTerminalRequestType::Spawn, payload, .. } => Some(payload),
        _ => None,
    }).expect("a second spawn");
    assert_eq!(payload["env"]["TOKEN"], "raw-secret");
    assert_eq!(payload["env"]["PATH"], "/opt/bin");
}

#[test]
fn scrollback_for_a_new_terminal_follows_the_setting() {
    let mut s = alpha_with_layout(serde_json::Value::Null);
    assert_eq!(super::terminal_scrollback(&s.settings), 10_000);
    s.set_setting("terminalBufferSize", json!(5000));
    assert_eq!(super::terminal_scrollback(&s.settings), 5000);
    s.set_setting("terminalBufferSize", json!(1));
    assert_eq!(super::terminal_scrollback(&s.settings), 1_000);
    s.set_setting("terminalBufferSize", json!(9_000_000));
    assert_eq!(super::terminal_scrollback(&s.settings), 50_000);
}

#[test]
fn a_new_view_keeps_the_screen_reader_mode_it_opened_with() {
    let mut s = alpha_with_layout(serde_json::Value::Null);
    s.set_setting("terminalScreenReaderMode", json!(true));
    let opened = s.terminal_view(std::sync::Arc::new(std::sync::Mutex::new(troupe_term::Term::new(4, 2))));
    assert!(opened.screen_reader);
    s.set_setting("terminalScreenReaderMode", json!(false));
    assert!(opened.screen_reader, "an open terminal keeps the mode it was created with");
    let later = s.terminal_view(std::sync::Arc::new(std::sync::Mutex::new(troupe_term::Term::new(4, 2))));
    assert!(!later.screen_reader);
}

fn resize_payloads(s: &crate::State) -> Vec<serde_json::Value> {
    s.session.terms
        .sent
        .iter()
        .filter_map(|c| match c {
            client::terminal::Command::Call { kind: troupe_protocol::terminal::WebTerminalRequestType::Resize, payload, .. } => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_font_size_change_refits_a_measured_live_terminal() {
    let mut s = alpha_with_layout(serde_json::Value::Null);
    spawned(&mut s, 41, "pty-1");
    let mut view = crate::terminal::TermView::new(std::sync::Arc::new(std::sync::Mutex::new(troupe_term::Term::new(40, 20))));
    view.content = Some((1200.0, 600.0));
    s.session.terms.views.insert("pty-1".into(), view);
    assert!(s.pump_terminals(0.0));
    assert_eq!(resize_payloads(&s).len(), 1, "the first layout uses the default font");
    s.set_setting("terminalFontSize", json!(22));
    assert!(s.pump_terminals(1.0));
    let resized = resize_payloads(&s);
    assert_eq!(resized.len(), 2);
    assert_ne!(resized[0]["cols"], resized[1]["cols"], "a larger font fits fewer columns");
    assert!((s.session.terms.metrics().style.size - 22.0).abs() < 0.01);
    s.pump_terminals(2.0);
    assert_eq!(resize_payloads(&s).len(), 2, "the same size does not resize again");
}

/// The `write` payloads sent to terminal `id`, joined.
fn written_to(s: &crate::State, id: &str) -> String {
    s.session.terms
        .sent
        .iter()
        .filter_map(|c| match c {
            client::terminal::Command::Call { kind: troupe_protocol::terminal::WebTerminalRequestType::Write, payload, .. }
                if payload["terminalId"] == id =>
            {
                payload["data"].as_str().map(str::to_owned)
            }
            _ => None,
        })
        .collect()
}

/// #2622: a new terminal takes the keys at once, as React's `ConnectedTerminal` focuses on
/// mount, so typing straight after New terminal reaches the shell with no click first.
#[test]
fn a_new_terminal_takes_keyboard_focus_and_the_next_keys() {
    let mut rt = crate::term_select::tests::shown(b"one");
    rt.update_if(|s, _| {
        // The test has no terminal link to open cells with, so the view stands in for them.
        s.session.terms.views.insert("pty-2".into(), crate::terminal::TermView::new(std::sync::Arc::new(std::sync::Mutex::new(troupe_term::Term::new(80, 24)))));
        spawned(s, 90, "pty-2");
        assert_eq!(s.session.terms.focus_new.as_deref(), Some("pty-2"), "the new tab is the active pane's active tab");
        true
    });
    rt.update_if(|s, tx| {
        s.focus_new_terminal(tx);
        true
    });
    rt.frame(0.05);
    assert_eq!(focused_key(&mut rt).as_deref(), Some("terminal-surface-pty-2"), "no click needed");
    assert_eq!(rt.state.session.terms.focused.as_deref(), Some("pty-2"));
    for ch in "ls".chars() {
        rt.key(rune::KeyEvent { key: rune::Key::Text(ch.to_string()), mods: rune::Mods::default() });
    }
    rt.invalidate();
    rt.frame(0.1);
    assert_eq!(written_to(&rt.state, "pty-2"), "ls", "the keys reach the new shell");
}

/// A spawn that lands behind another tab (its pane is not the active one) leaves focus alone.
#[test]
fn a_terminal_that_is_no_longer_the_active_tab_does_not_take_focus() {
    let mut rt = crate::term_select::tests::shown(b"one");
    rt.update_if(|s, tx| {
        s.session.terms.focus_new = Some("pty-gone".into());
        s.focus_new_terminal(tx);
        assert!(s.session.terms.focus_new.is_none(), "asked once");
        true
    });
    rt.frame(0.05);
    assert_ne!(focused_key(&mut rt).as_deref(), Some("terminal-surface-pty-gone"));
}

/// At the project's terminal cap the host refuses the spawn; New terminal shows the host's
/// words as the toast's title, bottom right, as `handleCreateTerminalInPane` does (#2700).
#[test]
fn a_new_terminal_refused_at_the_cap_toasts_the_hosts_limit_message() {
    let mut s = crate::tests::showing_alpha();
    s.session.terms.sent.clear();
    s.new_terminal(None);
    let call = s
        .session.terms
        .sent
        .iter()
        .find_map(|c| match c {
            client::terminal::Command::Call { call, kind: troupe_protocol::terminal::WebTerminalRequestType::Spawn, .. } => Some(*call),
            _ => None,
        })
        .expect("a spawn");
    let limit = "Terminal limit reached (10 per project, 30 total): this project is at its limit";
    s.terminal_output(client::terminal::Output::Reply {
        call,
        result: Err(client::terminal::TermError { code: "TERMINAL_LIMIT".into(), message: limit.into() }),
    });
    let toasts: Vec<(String, Option<String>)> = s.toasts.visible().iter().map(|t| (t.title.clone(), t.description.clone())).collect();
    assert_eq!(toasts, [(limit.to_owned(), None)]);
    let rt = crate::tests::runtime_with(s, (1280.0, 800.0));
    let [x, y, w, h] = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("toaster") && !e.exiting).expect("the toaster").rect;
    // Bottom right, inside the window and clear of the 44 pt tool strip.
    assert!(x + w > 1280.0 - 80.0 && x + w <= 1280.0 - 16.0 - 44.0 + 0.5, "bottom right: {:?}", [x, y, w, h]);
    assert!(y + h > 800.0 - 40.0 && y + h <= 800.0, "bottom right: {:?}", [x, y, w, h]);
    assert!(rt.elements().into_iter().any(|e| e.text.as_deref() == Some(limit)), "the message is drawn");
}

/// Any refused New terminal is titled by the host's error, or "Failed to create terminal"
/// without one (`toast.error(result.error || 'Failed to create terminal')`).
#[test]
fn a_refused_new_terminal_titles_its_toast_with_the_error_or_the_fallback() {
    for (message, title) in [("pty exhausted", "pty exhausted"), ("", "Failed to create terminal")] {
        let mut s = crate::tests::showing_alpha();
        s.session.terms.sent.clear();
        s.new_terminal(None);
        let call = s
            .session.terms
            .sent
            .iter()
            .find_map(|c| match c {
                client::terminal::Command::Call { call, kind: troupe_protocol::terminal::WebTerminalRequestType::Spawn, .. } => Some(*call),
                _ => None,
            })
            .expect("a spawn");
        s.terminal_output(client::terminal::Output::Reply {
            call,
            result: Err(client::terminal::TermError { code: "SPAWN_FAILED".into(), message: message.into() }),
        });
        let toasts: Vec<(String, Option<String>)> = s.toasts.visible().iter().map(|t| (t.title.clone(), t.description.clone())).collect();
        assert_eq!(toasts, [(title.to_owned(), None)], "{message:?}");
    }
}

/// The `+` menu's detected-shell pick goes through New terminal too (`handleAddTerminal(pane,
/// shell)` -> `handleCreateTerminalInPane`), so the cap shows the host's limit message (#2700).
#[test]
fn a_detected_shell_from_the_new_tab_menu_refused_at_the_cap_toasts_the_limit_message() {
    let mut s = crate::tests::showing_alpha();
    s.apply(crate::tests::read_reply(8, serde_json::Value::Null));
    s.apply(crate::tests::read_reply(9, serde_json::Value::Null));
    assert!(s.workspace_settled());
    s.session.terms.sent.clear();
    let pane = s.session.workspace.tree().active_pane_id.clone();
    s.session.workspace.new_tab(ui::workspace::Request::NewTerminalWith { pane, shell: "/bin/zsh".into() });
    s.run_workspace_requests();
    let (call, payload) = s
        .session.terms
        .sent
        .iter()
        .find_map(|c| match c {
            client::terminal::Command::Call { call, kind: troupe_protocol::terminal::WebTerminalRequestType::Spawn, payload, .. } => {
                Some((*call, payload.clone()))
            }
            _ => None,
        })
        .expect("a spawn");
    assert_eq!(payload["shell"], "/bin/zsh", "the picked shell");
    let limit = "Terminal limit reached (10 per project, 30 total): this project is at its limit";
    s.terminal_output(client::terminal::Output::Reply {
        call,
        result: Err(client::terminal::TermError { code: "TERMINAL_LIMIT".into(), message: limit.into() }),
    });
    let toasts: Vec<(String, Option<String>)> = s.toasts.visible().iter().map(|t| (t.title.clone(), t.description.clone())).collect();
    assert_eq!(toasts, [(limit.to_owned(), None)]);
}

/// Alpha shown, with live terminal `pty-1` in its active pane.
fn live_pty() -> crate::State {
    let mut s = crate::tests::showing_alpha();
    s.apply(crate::tests::read_reply(8, serde_json::Value::Null));
    s.apply(crate::tests::read_reply(9, serde_json::Value::Null));
    spawned(&mut s, 41, "pty-1");
    s
}

/// Types `data` into live `pty-1` and returns the write call it sent.
fn typed_write(s: &mut crate::State, data: &str) -> u64 {
    s.terminal_write("pty-1", data);
    s.session.terms
        .sent
        .iter()
        .rev()
        .find_map(|c| match c {
            client::terminal::Command::Call { call, kind: troupe_protocol::terminal::WebTerminalRequestType::Write, .. } => Some(*call),
            _ => None,
        })
        .expect("a write was sent")
}

fn write_failed(s: &mut crate::State, call: u64, code: &str, message: &str) {
    let error = client::terminal::TermError { code: code.into(), message: message.into() };
    s.terminal_output(client::terminal::Output::Reply { call, result: Err(error) });
}

fn toast_titles(s: &crate::State) -> Vec<String> {
    s.toasts.visible().iter().map(|t| t.title.clone()).collect()
}

#[test]
fn a_failed_write_toasts_once_per_error_code_until_a_write_lands() {
    let mut s = live_pty();
    let first = typed_write(&mut s, "a");
    write_failed(&mut s, first, "WRITE_FAILED", "Terminal is not connected");
    assert_eq!(toast_titles(&s), ["Terminal is not connected"], "the host's message is the toast, as `toast.error(message)`");

    // A held key: the same code again does not stack another toast.
    let held = typed_write(&mut s, "a");
    write_failed(&mut s, held, "WRITE_FAILED", "Terminal is not connected");
    assert_eq!(toast_titles(&s).len(), 1, "one toast per outage episode");

    // A different code is a new episode.
    let other = typed_write(&mut s, "a");
    write_failed(&mut s, other, "SESSION_NOT_FOUND", "Session expired");
    assert_eq!(toast_titles(&s), ["Terminal is not connected", "Session expired"]);

    // A delivered write ends the episode: the next failure toasts again.
    let ok = typed_write(&mut s, "a");
    s.terminal_output(client::terminal::Output::Reply { call: ok, result: Ok(serde_json::Value::Null) });
    let again = typed_write(&mut s, "a");
    write_failed(&mut s, again, "SESSION_NOT_FOUND", "Session expired");
    assert_eq!(toast_titles(&s).len(), 3, "a new episode toasts again");
}

#[test]
fn the_channel_coming_back_starts_a_new_write_failure_episode() {
    let mut s = live_pty();
    let first = typed_write(&mut s, "a");
    write_failed(&mut s, first, "WRITE_FAILED", "Terminal is not connected");
    s.terminal_output(client::terminal::Output::Status(client::link::Status::Live));
    let second = typed_write(&mut s, "a");
    write_failed(&mut s, second, "WRITE_FAILED", "Terminal is not connected");
    assert_eq!(toast_titles(&s).len(), 2, "recovery reset the dedupe");
}

#[test]
fn other_failed_requests_do_not_toast() {
    let mut s = live_pty();
    write_failed(&mut s, 999, "RESIZE_FAILED", "nope");
    assert!(toast_titles(&s).is_empty(), "only writes report to the user");
}

#[test]
fn each_terminal_keeps_its_own_write_failure_episode() {
    // React keeps `lastWriteFailureToastRef` per `ConnectedTerminal`, so one terminal's open
    // episode never hides another terminal's first failure with the same code.
    let mut s = live_pty();
    s.session.terms.writes.insert(900, "pty-1".into());
    write_failed(&mut s, 900, "WRITE_FAILED", "Terminal A is not connected");
    s.session.terms.writes.insert(901, "pty-2".into());
    write_failed(&mut s, 901, "WRITE_FAILED", "Terminal B is not connected");
    assert_eq!(
        toast_titles(&s),
        ["Terminal A is not connected", "Terminal B is not connected"],
        "the second terminal's first failure toasts"
    );

    // A delivered write to B ends only B's episode: A's next identical failure stays quiet.
    s.session.terms.writes.insert(902, "pty-2".into());
    s.terminal_output(client::terminal::Output::Reply { call: 902, result: Ok(serde_json::Value::Null) });
    s.session.terms.writes.insert(903, "pty-1".into());
    write_failed(&mut s, 903, "WRITE_FAILED", "Terminal A is not connected");
    assert_eq!(toast_titles(&s).len(), 2, "A's episode is still open");
}

#[test]
fn a_terminal_name_changed_right_before_quitting_is_saved_without_the_pause() {
    let mut s = alpha_with_layout(serde_json::Value::Null);
    spawned(&mut s, 41, "pty-1");
    s.session.terms.names.insert("pty-1".into(), "api".into());
    s.flush_saves();
    let (read, value) = layout_calls(&s).pop().expect("the key is read again first");
    assert!(value.is_none());
    s.apply(crate::tests::read_reply(read, serde_json::Value::Null));
    assert_eq!(layout_writes(&s).pop().expect("and written")["terminals"][0]["name"], "api");
}

/// The first write is on its way when the name changes again, on a computer in the background.
#[test]
fn a_terminal_name_changed_during_the_last_save_is_saved_after_it() {
    let mut s = alpha_with_layout(serde_json::Value::Null);
    spawned(&mut s, 41, "pty-1");
    s.session.terms.names.insert("pty-1".into(), "api".into());
    let mut window = crate::State::default();
    window.fleet.parked.insert("host-b".into(), Box::new(s));
    window.flush_saves();
    let parked = window.fleet.parked.get_mut("host-b").expect("a computer");
    parked.session.terms.names.insert("pty-1".into(), "web".into());
    for _ in 0..4 {
        window.now += 0.3;
        let now = window.now;
        window.continue_saves(now);
        let parked = window.fleet.parked.get_mut("host-b").expect("a computer");
        let calls: Vec<_> = parked.session.sync.pending.keys().copied().collect();
        for call in calls {
            parked.apply(crate::tests::read_reply(call, serde_json::Value::Null));
        }
    }
    let names: Vec<_> = layout_writes(&window.fleet.parked["host-b"]).iter().map(|w| w["terminals"][0]["name"].clone()).collect();
    assert_eq!(names, ["api", "web"]);
}

#[test]
fn a_new_terminal_behind_another_tab_leaves_focus_where_it_is() {
    let mut rt = crate::term_select::tests::shown(b"one");
    rt.update_if(|s, _| {
        s.session.terms.views.insert("pty-2".into(), crate::terminal::TermView::new(std::sync::Arc::new(std::sync::Mutex::new(troupe_term::Term::new(80, 24)))));
        let pane = s.session.workspace.tree().active_pane_id.clone();
        s.session.workspace.step(model::workspace::Event::AddTerminalTab("pty-2".into(), Some(pane)));
        let (pane, first) = tab_of(s, "pty-1");
        s.session.workspace.select(&pane, &first);
        s.session.terms.focused = Some("pty-1".into());
        s.session.terms.focus_new = Some("pty-2".into());
        true
    });
    crate::tests::polled(&mut rt);
    assert_eq!(rt.state.session.terms.focus_new, None, "asked once");
    assert_eq!(rt.state.session.terms.focused.as_deref(), Some("pty-1"));
}

#[test]
fn the_apps_poll_hands_focus_on_when_a_terminal_closes() {
    let mut rt = crate::term_select::tests::shown(b"one");
    rt.update_if(|s, _| {
        s.session.terms.views.insert("pty-2".into(), crate::terminal::TermView::new(std::sync::Arc::new(std::sync::Mutex::new(troupe_term::Term::new(80, 24)))));
        let pane = s.session.workspace.tree().active_pane_id.clone();
        s.session.workspace.step(model::workspace::Event::AddTerminalTab("pty-2".into(), Some(pane.clone())));
        let (_, tab) = tab_of(s, "pty-2");
        s.session.workspace.step(model::workspace::Event::MoveTabToNewSplit(tab, pane.clone(), pane, model::workspace::Position::Right));
        true
    });
    rt.update_if(|s, _| s.reap_closed_tabs());
    crate::tests::polled(&mut rt);
    rt.update_if(|_, tx| {
        tx.focus("terminal-surface-pty-2", false);
        true
    });
    rt.frame(rt.state.now + 0.05);
    crate::tests::polled(&mut rt);
    assert_eq!(focused_key(&mut rt).as_deref(), Some("terminal-surface-pty-2"));
    rt.update_if(|s, _| {
        let (pane, tab) = tab_of(s, "pty-2");
        s.session.workspace.step(model::workspace::Event::CloseTab(pane, tab));
        true
    });
    // The close's own frame moves focus off the surface that went, before the poll runs. The
    // poll finds closed tabs only with a terminal link, which a test has not.
    rt.frame(rt.state.now + 0.05);
    rt.update_if(|s, _| s.reap_closed_tabs());
    crate::tests::polled(&mut rt);
    assert_eq!(focused_key(&mut rt).as_deref(), Some("terminal-surface-pty-1"));
}

fn last_request(s: &crate::State, wanted: troupe_protocol::terminal::WebTerminalRequestType) -> Option<u64> {
    s.session.terms.sent.iter().rev().find_map(|c| match c {
        client::terminal::Command::Call { call, kind, .. } if *kind == wanted => Some(*call),
        _ => None,
    })
}

/// Closes the tab of `pty-1`, which the host refuses to kill. Returns the call that asks whether
/// it still runs.
fn refused_close(s: &mut crate::State) -> u64 {
    use troupe_protocol::terminal::WebTerminalRequestType::{Kill, ListPreserved};
    // Its tab came from a saved layout once, which is asked about only once.
    s.session.terms.sessions.restore(40, "p-a", "pty-1");
    s.session.terms.sessions.restored(40, None);
    spawned(s, 41, "pty-1");
    s.session.terms.names.insert("pty-1".into(), "api".into());
    s.reap_closed_tabs();
    let (pane, tab) = tab_of(s, "pty-1");
    s.session.workspace.step(model::workspace::Event::CloseTab(pane, tab));
    s.reap_closed_tabs();
    assert!(!s.shows_terminal("pty-1"), "it goes at once");
    let call = last_request(s, Kill).expect("a kill");
    let refused = client::terminal::TermError { code: "UNAUTHORIZED".into(), message: "Not authorized for terminal".into() };
    s.terminal_output(client::terminal::Output::Reply { call, result: Err(refused) });
    last_request(s, ListPreserved).expect("the host is asked for it")
}

#[test]
fn a_terminal_the_host_did_not_kill_comes_back_and_one_that_is_gone_does_not() {
    let mut s = alpha_with_layout(serde_json::Value::Null);
    let call = refused_close(&mut s);
    let running = json!({ "terminals": [{ "id": "pty-1", "shell": "bash", "cwd": "/a", "pid": 10, "cols": 40, "rows": 20, "claim": "c2" }] });
    s.terminal_output(client::terminal::Output::Reply { call, result: Ok(running.clone()) });
    assert!(s.shows_terminal("pty-1"));
    let toasts: Vec<_> = s.toasts.visible().iter().map(|t| t.title.clone()).collect();
    assert_eq!(toasts, ["Not authorized for terminal"]);
    assert_eq!(s.session.terms.names.get("pty-1").map(String::as_str), Some("api"));
    assert!(s.session.terms.layout_sync["p-a"].removed.is_empty(), "the saved layout keeps it");
    assert!(s.session.terms.sessions.sessions.contains_key("pty-1"), "it is this client's again");
    assert!(last_request(&s, troupe_protocol::terminal::WebTerminalRequestType::ListPreserved).is_none_or(|asked| asked == call), "with what the answer said");
    s.reap_closed_tabs();
    assert!(last_request(&s, troupe_protocol::terminal::WebTerminalRequestType::ListPreserved).is_none_or(|asked| asked == call), "nothing more is asked");
    let (pane, tab) = tab_of(&s, "pty-1");
    s.session.workspace.step(model::workspace::Event::CloseTab(pane, tab));
    s.reap_closed_tabs();
    assert_eq!(s.session.terms.closing.len(), 1, "and can be closed again");

    let mut s = alpha_with_layout(serde_json::Value::Null);
    let call = refused_close(&mut s);
    s.terminal_output(client::terminal::Output::Reply { call, result: Ok(json!({ "terminals": [] })) });
    assert!(!s.shows_terminal("pty-1"));
    assert!(s.toasts.visible().is_empty() && s.session.terms.closing.is_empty());

    let mut s = alpha_with_layout(serde_json::Value::Null);
    let call = refused_close(&mut s);
    let lost = client::terminal::TermError { code: "NETWORK_ERROR".into(), message: "closed".into() };
    s.terminal_output(client::terminal::Output::Reply { call, result: Err(lost) });
    assert!(!s.shows_terminal("pty-1"), "a tab could end up with a new shell");
    assert_eq!(s.toasts.visible()[0].title, "Not authorized for terminal", "it may run on");
}

#[test]
fn a_refused_close_attaches_the_terminal_again() {
    let mut s = alpha_with_layout(serde_json::Value::Null);
    let config = crate::host::Host::quiet().http().clone();
    // It waits for a route, so it dials nothing.
    s.session.terms.host = Some(crate::term_host::TermHost::connect(config, std::sync::Arc::new(|| {}), true));
    let call = refused_close(&mut s);
    assert!(!s.session.terms.views.contains_key("pty-1"));
    s.session.terms.sent.clear();
    let running = json!({ "terminals": [{ "id": "pty-1", "shell": "bash", "cwd": "/a", "pid": 10, "cols": 40, "rows": 20, "claim": "c2" }] });
    s.terminal_output(client::terminal::Output::Reply { call, result: Ok(running) });
    assert!(s.session.terms.views.contains_key("pty-1"), "its screen is back");
    assert!(s.session.terms.sent.iter().any(|c| matches!(c, client::terminal::Command::Attach { claim, .. } if claim == "c2")));
    assert_eq!(s.session.terms.names.get("pty-1").map(String::as_str), Some("api"));
}

#[test]
fn a_refused_close_says_so_without_a_claim_and_for_a_lost_terminal() {
    let mut s = alpha_with_layout(serde_json::Value::Null);
    let call = refused_close(&mut s);
    let unclaimed = json!({ "terminals": [{ "id": "pty-1", "shell": "bash", "cwd": "/a", "pid": 10 }] });
    s.terminal_output(client::terminal::Output::Reply { call, result: Ok(unclaimed) });
    assert_eq!(s.toasts.visible()[0].title, "Not authorized for terminal");
    assert!(!s.shows_terminal("pty-1"), "there is nothing to attach with");

    let mut s = alpha_with_layout(serde_json::Value::Null);
    spawned(&mut s, 41, "pty-1");
    s.session.terms.sessions.sessions.get_mut("pty-1").expect("a session").status = model::terminal::Status::Lost { reason: "gone".into() };
    s.reap_closed_tabs();
    let (pane, tab) = tab_of(&s, "pty-1");
    s.session.workspace.step(model::workspace::Event::CloseTab(pane, tab));
    s.reap_closed_tabs();
    assert_eq!(s.session.terms.closing.len(), 1, "only the host knows whether it runs");
}

#[test]
fn closing_a_terminal_that_ended_by_itself_asks_nothing_more() {
    let mut s = alpha_with_layout(serde_json::Value::Null);
    spawned(&mut s, 41, "pty-1");
    s.session.terms.sessions.exited("pty-1", Some(0));
    s.reap_closed_tabs();
    let (pane, tab) = tab_of(&s, "pty-1");
    s.session.workspace.step(model::workspace::Event::CloseTab(pane, tab));
    s.reap_closed_tabs();
    assert!(s.session.terms.closing.is_empty());
}

#[test]
fn a_pane_too_small_for_a_terminal_leaves_its_size_alone() {
    let mut s = alpha_with_layout(serde_json::Value::Null);
    spawned(&mut s, 41, "pty-1");
    let mut tx = rune::Tx::default();
    for (width, height) in [(600.0, 39.0), (39.0, 600.0), (0.0, 0.0)] {
        s.terminal_measured("pty-1", width, height, &mut tx);
    }
    assert!(resize_payloads(&s).is_empty(), "a program would redraw for one row");
    s.terminal_measured("pty-1", 600.0, 40.0, &mut tx);
    assert_eq!(resize_payloads(&s).len(), 1);
}

/// The lines a user scrolled up to stay on screen while a program goes on printing.
#[test]
fn output_does_not_move_the_lines_being_read() {
    let mut s = alpha_with_layout(serde_json::Value::Null);
    spawned(&mut s, 41, "pty-1");
    let cells = std::sync::Arc::new(std::sync::Mutex::new(troupe_term::Term::with_scrollback(40, 5, 50)));
    let print = |from: usize, to: usize| {
        let mut term = cells.lock().unwrap();
        for n in from..to {
            term.advance(format!("line {n}\r\n").as_bytes());
        }
    };
    print(0, 30);
    let mut view = crate::terminal::TermView::new(cells.clone());
    view.hold_lines();
    s.session.terms.views.insert("pty-1".into(), view);
    let top = |s: &crate::State| {
        let term = cells.lock().unwrap();
        let line = term.screen_start() - s.session.terms.views["pty-1"].scrolled;
        term.lines()[line].cells.iter().map(|c| c.text()).collect::<String>().trim().to_owned()
    };
    let output = |s: &mut crate::State| s.session.terms.views.get_mut("pty-1").expect("a view").hold_lines();
    print(30, 31);
    output(&mut s);
    assert_eq!(s.session.terms.views["pty-1"].scrolled, 0, "at the bottom it follows the output");
    s.session.terms.views.get_mut("pty-1").expect("a view").scrolled = 10;
    let read = top(&s);
    for (from, to) in [(31, 32), (32, 45)] {
        print(from, to);
        output(&mut s);
        assert_eq!(top(&s), read, "after line {to}");
    }
    print(45, 200);
    output(&mut s);
    let view = &s.session.terms.views["pty-1"];
    assert_eq!(view.scrolled, cells.lock().unwrap().screen_start(), "lines that are gone leave the oldest on top");
}

/// Terminal `id`'s view, showing `text`.
fn showing(s: &mut crate::State, id: &str, text: &str) {
    let mut term = troupe_term::Term::with_scrollback(40, 20, 100);
    term.advance(text.as_bytes());
    s.session.terms.views.insert(id.into(), super::TermView::new(std::sync::Arc::new(std::sync::Mutex::new(term))));
}

fn quiet_link(s: &mut crate::State) {
    let config = crate::host::Host::quiet().http().clone();
    s.session.terms.host = Some(crate::term_host::TermHost::connect(config, std::sync::Arc::new(|| {}), true));
}

/// The host restarted and took the shells along (90cdd0fe6): the tab's new shell stands under
/// what the old one printed.
#[test]
fn a_restored_tab_shows_what_its_old_shell_printed() {
    let saved = json!({ "terminals": [{ "id": "pty-1", "name": "server", "cwd": "/a", "scrollback": ["$ make", "ready"] }] });
    let mut s = alpha_with_layout(saved);
    quiet_link(&mut s);
    let pane = s.session.workspace.tree().active_pane_id.clone();
    s.session.workspace.step(model::workspace::Event::AddTerminalTab("pty-1".into(), Some(pane)));
    // As each frame does: it sees the tab.
    s.reap_closed_tabs();
    s.session.terms.sessions.restore(90, "p-a", "pty-1");
    s.terminal_restored(90, Ok(json!({ "projectId": "p-a", "terminals": [] })));
    let call = spawn_calls(&s).last().expect("a fresh shell").0;
    s.terminal_output(client::terminal::Output::Reply {
        call,
        result: Ok(json!({ "id": "pty-9", "shell": "zsh", "cwd": "/a", "pid": 11, "cols": 40, "rows": 20, "claim": "c9" })),
    });
    assert_eq!(s.terminal_texts()["pty-9"], ["$ make", "ready"]);
    // The next save has it under the new id, and the old entry is gone.
    s.reap_closed_tabs();
    let written = save(&mut s, json!({ "terminals": [{ "id": "pty-1", "name": "server", "scrollback": ["$ make", "ready"] }] })).expect("a save");
    let entries = written["terminals"].as_array().expect("terminals");
    assert_eq!(entries.len(), 1);
    assert_eq!((&entries[0]["id"], &entries[0]["scrollback"]), (&json!("pty-9"), &json!(["$ make", "ready"])));
}

/// Quitting takes the shells along on the desktop: what they printed since the last save goes
/// first. Unchanged text isn't written again.
#[test]
fn leaving_saves_what_the_terminals_show() {
    let mut s = alpha_with_layout(serde_json::Value::Null);
    spawned(&mut s, 41, "pty-1");
    s.session.terms.names.insert("pty-1".into(), "Terminal 1".into());
    showing(&mut s, "pty-1", "$ one");
    let written = save(&mut s, serde_json::Value::Null).expect("the new terminal");
    assert_eq!(written["terminals"][0]["scrollback"], json!(["$ one"]));
    answer_write(&mut s, Ok(None));
    let before = layout_calls(&s).len();
    s.flush_terminal_layout();
    assert_eq!(layout_calls(&s).len(), before, "nothing new");
    showing(&mut s, "pty-1", "$ one\r\ntwo\r\n$ ");
    s.terminal_layout_tick();
    assert_eq!(layout_calls(&s).len(), before, "output alone waits");
    s.flush_terminal_layout();
    let read = layout_calls(&s).last().expect("the re-read").0;
    // Another client saved a newer name and an older transcript.
    let mut entry = written["terminals"][0].clone();
    entry["name"] = json!("theirs");
    entry["transcript"] = json!("old");
    s.apply(crate::tests::read_reply(read, json!({ "terminals": [entry] })));
    let last = layout_writes(&s).pop().expect("a write");
    let entry = &last["terminals"][0];
    assert_eq!((&entry["scrollback"], &entry["name"], entry.get("transcript")), (&json!(["$ one", "two", "$"]), &json!("theirs"), None));
}

/// Another project is opened: the one being left is saved with its output.
#[test]
fn a_project_switch_saves_what_the_terminals_show() {
    let mut s = alpha_with_layout(serde_json::Value::Null);
    spawned(&mut s, 41, "pty-1");
    showing(&mut s, "pty-1", "$ one");
    save(&mut s, serde_json::Value::Null).expect("the new terminal");
    answer_write(&mut s, Ok(None));
    showing(&mut s, "pty-1", "$ one\r\ntwo");
    let before = layout_calls(&s).len();
    s.select_project("p-b");
    let calls = layout_calls(&s);
    assert_eq!(calls.len(), before + 1, "alpha's layout is read again to merge into");
    s.apply(crate::tests::read_reply(calls[before].0, serde_json::Value::Null));
    assert_eq!(layout_writes(&s).pop().expect("a write")["terminals"][0]["scrollback"], json!(["$ one", "two"]));
}

/// Alpha with a terminal that shows `$ one` and is saved, then beta on screen.
fn beta_shown_after_alpha() -> crate::State {
    let mut s = alpha_with_layout(serde_json::Value::Null);
    spawned(&mut s, 41, "pty-1");
    showing(&mut s, "pty-1", "$ one");
    save(&mut s, serde_json::Value::Null).expect("the new terminal");
    answer_write(&mut s, Ok(None));
    s.select_project("p-b");
    finish_switch(&mut s);
    assert_eq!(s.session.workspace.project(), Some("p-b"));
    s
}

/// The project is left, its program prints on, and the app quits with another project on screen.
#[test]
fn quitting_saves_what_a_hidden_projects_terminals_printed() {
    let mut s = beta_shown_after_alpha();
    let before = layout_calls(&s).len();
    s.flush_saves();
    assert_eq!(layout_calls(&s).len(), before, "nothing new");
    showing(&mut s, "pty-1", "$ one\r\nlater");
    s.terminal_layout_tick();
    assert_eq!(layout_calls(&s).len(), before, "output alone waits");
    s.flush_saves();
    let calls = layout_calls(&s);
    assert_eq!(calls.len(), before + 1);
    s.apply(crate::tests::read_reply(calls[before].0, serde_json::Value::Null));
    let written = layout_writes(&s).pop().expect("a write");
    assert_eq!((&written["terminals"][0]["id"], &written["terminals"][0]["scrollback"]), (&json!("pty-1"), &json!(["$ one", "later"])));
    assert_eq!(written["terminals"].as_array().map(Vec::len), Some(1), "alpha's terminals only");
    answer_write(&mut s, Ok(None));
    let after = layout_calls(&s).len();
    s.flush_saves();
    assert_eq!(layout_calls(&s).len(), after, "saved once");
}

/// The write that leaving a project started fails for the moment: it is tried again although
/// another project is on screen.
#[test]
fn a_failed_save_of_a_project_that_was_left_goes_again() {
    let mut s = alpha_with_layout(serde_json::Value::Null);
    spawned(&mut s, 41, "pty-1");
    showing(&mut s, "pty-1", "$ one");
    save(&mut s, serde_json::Value::Null).expect("a write is out when the project is left");
    showing(&mut s, "pty-1", "$ one\r\ntwo");
    s.select_project("p-b");
    finish_switch(&mut s);
    let failed = troupe_protocol::ws::WsError { code: "STORE_UNAVAILABLE".into(), message: String::new(), details: None };
    answer_write(&mut s, Err(failed));
    let before = layout_calls(&s).len();
    let due = s.terminal_layout_tick().expect("a retry");
    assert_eq!(layout_calls(&s).len(), before, "not at once");
    s.now = due;
    s.terminal_layout_tick();
    let calls = layout_calls(&s);
    assert_eq!(calls.len(), before + 1);
    s.apply(crate::tests::read_reply(calls[before].0, serde_json::Value::Null));
    assert_eq!(layout_writes(&s).pop().expect("a write")["terminals"][0]["scrollback"], json!(["$ one", "two"]));
}

/// The host refuses to close a restored terminal: it comes back with what it showed.
#[test]
fn a_terminal_attached_again_keeps_the_text_of_the_shell_before() {
    let mut s = alpha_with_layout(serde_json::Value::Null);
    quiet_link(&mut s);
    s.session.terms.starts_with.insert("pty-1".into(), vec!["ready".into()]);
    for _ in 0..2 {
        s.terminal_attach("pty-1", "c", 40, 20);
        assert_eq!(s.terminal_texts()["pty-1"], ["ready"]);
        s.session.terms.views.remove("pty-1");
        s.session.terms.host.as_mut().expect("a link").forget("pty-1");
    }
}

/// A terminal is closed and its project left before that is saved: one save, not one after the
/// other for as long as the project isn't shown.
#[test]
fn a_project_left_after_closing_a_terminal_is_saved_once() {
    let mut s = alpha_with_layout(serde_json::Value::Null);
    for (call, id) in [(41, "pty-1"), (42, "pty-2")] {
        spawned(&mut s, call, id);
        showing(&mut s, id, "$ one");
    }
    s.reap_closed_tabs();
    let written = save(&mut s, serde_json::Value::Null).expect("both terminals");
    answer_write(&mut s, Ok(None));
    let (pane, tab) = tab_of(&s, "pty-2");
    s.session.workspace.step(model::workspace::Event::CloseTab(pane, tab));
    s.reap_closed_tabs();
    let before = layout_calls(&s).len();
    s.select_project("p-b");
    let read = layout_calls(&s)[before].0;
    finish_switch(&mut s);
    s.apply(crate::tests::read_reply(read, written));
    let last = layout_writes(&s).pop().expect("a write");
    assert_eq!(last["terminals"].as_array().map(Vec::len), Some(1), "the closed one is gone");
    answer_write(&mut s, Ok(None));
    let after = layout_calls(&s).len();
    for _ in 0..3 {
        s.now += 60.0;
        assert_eq!(s.terminal_layout_tick(), None);
    }
    assert_eq!(layout_calls(&s).len(), after, "nothing is left to save");
}

/// The link was away while the branch changed and the shell ended: the attach says so, as the
/// events would have (61e0e356c).
#[test]
fn an_attach_brings_the_branch_the_folder_and_the_end_that_were_missed() {
    use troupe_protocol::terminal::TerminalStateSnapshot;
    let mut s = alpha_with_layout(serde_json::Value::Null);
    spawned(&mut s, 41, "pty-1");
    let state = TerminalStateSnapshot { cwd: Some("/a/src".into()), git_branch: Some("topic".into()), git_status: None, exit_code: None, exited: false };
    s.terminal_state("pty-1", state.clone());
    let branch = |s: &crate::State| s.session.terms.editor.branches.get("pty-1").cloned();
    assert_eq!(branch(&s).as_deref(), Some("topic"));
    let session = s.session.terms.sessions.get("pty-1").expect("a session");
    assert_eq!((session.cwd.as_str(), &session.status), ("/a/src", &model::terminal::Status::Live));

    let ended = TerminalStateSnapshot { cwd: None, git_branch: None, exit_code: Some(3), exited: true, ..state };
    s.terminal_state("pty-1", ended.clone());
    assert_eq!(branch(&s), None, "no branch any more");
    let session = s.session.terms.sessions.get("pty-1").expect("a session");
    assert_eq!((session.cwd.as_str(), &session.status), ("/a/src", &model::terminal::Status::Exited { code: Some(3) }));
    s.terminal_state("pty-1", ended);
    assert_eq!(s.notify.sent.len(), 1, "its end is told once");
}

/// The host files a terminal under its project: without the id it would not be listed, restored or stopped with it.
#[test]
fn every_terminal_a_project_opens_carries_the_projects_id() {
    let saved = json!({ "terminals": [{ "id": "pty-1", "name": "x", "cwd": "/saved/dir" }] });
    let mut s = alpha_with_layout(saved);
    s.new_terminal(None);
    s.open_terminal(None, Some("/bin/fish".into()));
    s.spawn_terminal_in(None, Some("/w/alpha/src".into()));
    let agent = troupe_protocol::terminal::TerminalSpawnOptions { program: Some("claude".into()), project_id: Some("other".into()), ..Default::default() };
    s.spawn_terminal_options(None, agent);
    let pane = s.session.workspace.tree().active_pane_id.clone();
    s.session.workspace.step(model::workspace::Event::AddTerminalTab("pty-1".into(), Some(pane)));
    s.session.terms.sessions.restore(90, "p-a", "pty-1");
    s.terminal_restored(90, Ok(json!({ "projectId": "p-a", "terminals": [] })));
    let of = |s: &crate::State| spawn_calls(s).into_iter().map(|(_, p)| p["projectId"].as_str().unwrap_or("none").to_owned()).collect::<Vec<_>>();
    assert_eq!(of(&s), ["p-a"; 5], "new, with a shell, in a folder, an agent's, restored");
    s.select_project("p-b");
    finish_switch(&mut s);
    s.new_terminal(None);
    assert_eq!(of(&s).last().map(String::as_str), Some("p-b"), "and the next project its own");
}

/// The app opens on the chat it was left on. The project's terminals come back behind it, whether their shells still run
/// or start again.
#[test]
fn restoring_a_projects_terminals_leaves_the_chat_in_front() {
    for still_runs in [true, false] {
        let mut s = alpha_with_layout(json!({ "terminals": [{ "id": "pty-1", "name": "server", "cwd": "/a" }] }));
        quiet_link(&mut s);
        let pane = s.session.workspace.tree().active_pane_id.clone();
        s.session.workspace.step(model::workspace::Event::AddTerminalTab("pty-1".into(), Some(pane.clone())));
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), Some(pane)));
        let front = |s: &crate::State| model::workspace::leaves(s.session.workspace.root())[0].active_tab_id.clone();
        assert_eq!(front(&s).as_deref(), Some("chat-chat-1"));
        s.session.terms.sessions.restore(90, "p-a", "pty-1");
        let running = json!({ "id": "pty-1", "shell": "bash", "cwd": "/a", "pid": 10, "cols": 40, "rows": 20, "claim": "c" });
        s.terminal_restored(90, Ok(json!({ "projectId": "p-a", "terminals": if still_runs { json!([running]) } else { json!([]) } })));
        if let Some((call, _)) = spawn_calls(&s).last().cloned() {
            let shell = json!({ "id": "pty-9", "shell": "bash", "cwd": "/a", "pid": 11, "cols": 40, "rows": 20, "claim": "c9" });
            s.terminal_output(client::terminal::Output::Reply { call, result: Ok(shell) });
        }
        let id = if still_runs { "pty-1" } else { "pty-9" };
        assert!(s.session.terms.views.contains_key(id) && s.shows_terminal(id), "still runs {still_runs}: the terminal is back");
        assert_eq!(front(&s).as_deref(), Some("chat-chat-1"), "still runs {still_runs}: the chat stays in front");
        assert_eq!(s.session.terms.focus_new, None, "still runs {still_runs}: and keeps the keyboard");
    }
}

/// Looking into another project must not cost the user what a terminal printed.
#[test]
fn a_terminals_output_is_still_there_after_a_visit_to_another_project() {
    let mut s = alpha_with_layout(serde_json::Value::Null);
    quiet_link(&mut s);
    spawned(&mut s, 41, "pty-1");
    let lines: Vec<String> = (1..=60).map(|n| format!("line {n}")).collect();
    s.session.terms.views["pty-1"].cells.lock().unwrap().advance(lines.join("\r\n").as_bytes());
    s.reap_closed_tabs();
    assert_eq!(s.terminal_texts()["pty-1"], lines);
    s.select_project("p-b");
    finish_switch(&mut s);
    s.reap_closed_tabs();
    assert!(!s.shows_terminal("pty-1"), "beta is on screen");
    s.session.terms.views["pty-1"].cells.lock().unwrap().advance(b"\r\nprinted meanwhile");
    s.select_project("p-a");
    s.reap_closed_tabs();
    assert!(s.shows_terminal("pty-1"));
    let mut all = lines;
    all.push("printed meanwhile".into());
    assert_eq!(s.terminal_texts()["pty-1"], all, "every line, the ones scrolled away too");
}

fn asks(s: &crate::State) -> Vec<u64> {
    let preserved = |c: &client::terminal::Command| match c {
        client::terminal::Command::Call { call, kind: troupe_protocol::terminal::WebTerminalRequestType::ListPreserved, .. } => Some(*call),
        _ => None,
    };
    s.session.terms.sent.iter().filter_map(preserved).collect()
}

/// The host refuses the claim of `pty-1`, whose output stands at chunk 7. Then the app polls.
fn refuse(rt: &mut rune::Runtime<crate::State>, code: &str) {
    let error = client::terminal::TermError { code: code.into(), message: "Unauthorized".into() };
    let lost = client::terminal::Output::Lost { terminal_id: "pty-1".into(), log_epoch: Some("e1".into()), last_seq: 7, error };
    rt.update_if(|s, _| {
        s.terminal_output(lost);
        true
    });
    crate::tests::polled(rt);
}

/// The host answers the last ask: `pty-1` still runs, with a fresh `claim`, or it is gone. Then the app polls.
fn answer_ask(rt: &mut rune::Runtime<crate::State>, claim: Option<&str>) {
    let running = claim.map(|claim| json!({ "id": "pty-1", "shell": "bash", "cwd": "/a", "pid": 10, "cols": 40, "rows": 20, "claim": claim }));
    let call = *asks(&rt.state).last().expect("an ask");
    let result = Ok(json!({ "projectId": "p-a", "terminals": running.into_iter().collect::<Vec<_>>() }));
    rt.update_if(|s, _| {
        s.terminal_output(client::terminal::Output::Reply { call, result });
        true
    });
    crate::tests::polled(rt);
}

fn says_disconnected(rt: &rune::Runtime<crate::State>) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.starts_with("Disconnected from this terminal")))
}

/// `pty-1` on screen, held by this window.
fn holding() -> rune::Runtime<crate::State> {
    let mut rt = crate::term_select::tests::shown(b"before");
    rt.update_if(|s, _| {
        spawned(s, 41, "pty-1");
        s.session.terms.sent.clear();
        true
    });
    rt
}

/// Another window with the same tabs took over the claims while this one was offline. The terminal still runs, so the window
/// gets it back when the user looks at it, and its output goes on where it stopped.
#[test]
fn a_terminal_whose_claim_another_window_replaced_comes_back_when_it_is_shown() {
    let mut rt = holding();
    refuse(&mut rt, "UNAUTHORIZED");
    crate::tests::polled(&mut rt);
    assert_eq!(asks(&rt.state).len(), 1, "the host is asked once");
    assert!(!says_disconnected(&rt), "it isn't known to be lost");
    answer_ask(&mut rt, Some("c2"));
    let attached = client::terminal::Command::Attach { terminal_id: "pty-1".into(), claim: "c2".into(), log_epoch: Some("e1".into()), last_seq: 7 };
    assert_eq!(rt.state.session.terms.sent.last(), Some(&attached));
    let live = |rt: &rune::Runtime<crate::State>| rt.state.session.terms.sessions.get("pty-1").map(|s| s.status.clone()) == Some(model::terminal::Status::Live);
    assert!(live(&rt), "it takes keys again");

    // The other window was faster: this one waits until the user types into the terminal.
    refuse(&mut rt, "UNAUTHORIZED");
    crate::tests::polled(&mut rt);
    assert_eq!(asks(&rt.state).len(), 1, "no loop");
    assert!(says_disconnected(&rt));
    rt.update_if(|_, tx| {
        tx.focus("terminal-surface-pty-1", false);
        true
    });
    rt.frame(rt.state.now + 0.05);
    rt.key(rune::KeyEvent { key: rune::Key::Text("l".into()), mods: rune::Mods::default() });
    rt.frame(rt.state.now + 0.1);
    crate::tests::polled(&mut rt);
    assert_eq!(asks(&rt.state).len(), 2, "the user wants it here");
    answer_ask(&mut rt, None);
    assert!(says_disconnected(&rt), "the host doesn't run it any more");
    crate::tests::polled(&mut rt);
    assert_eq!(asks(&rt.state).len(), 2, "and isn't asked again");
}

/// Asking can take the terminal from another window that is offline just now. So nothing is asked for a tab nobody looks at.
#[test]
fn a_refused_terminal_behind_another_tab_waits_until_it_is_shown() {
    let mut rt = holding();
    let (pane, tab) = tab_of(&rt.state, "pty-1");
    rt.update_if(|s, _| {
        s.session.workspace.step(model::workspace::Event::AddEditorTab("/a/x.rs".into(), None));
        true
    });
    refuse(&mut rt, "UNAUTHORIZED");
    assert!(asks(&rt.state).is_empty(), "another tab is in front");
    rt.update_if(|s, _| {
        s.session.workspace.select(&pane, &tab);
        s.notify.visible = false;
        true
    });
    crate::tests::polled(&mut rt);
    assert!(asks(&rt.state).is_empty(), "the window is hidden");
    rt.state.notify.visible = true;
    crate::tests::polled(&mut rt);
    assert_eq!(asks(&rt.state).len(), 1);

    // The link breaks before the answer: the question stays open.
    let call = asks(&rt.state)[0];
    let error = client::terminal::TermError { code: "NETWORK_ERROR".into(), message: "closed".into() };
    rt.update_if(|s, _| {
        s.terminal_output(client::terminal::Output::Reply { call, result: Err(error) });
        true
    });
    crate::tests::polled(&mut rt);
    assert_eq!(asks(&rt.state).len(), 2);
}

/// A press on the terminal is as good as a key.
#[test]
fn a_press_on_a_terminal_that_another_window_took_asks_for_it_again() {
    let mut rt = holding();
    refuse(&mut rt, "UNAUTHORIZED");
    answer_ask(&mut rt, Some("c2"));
    refuse(&mut rt, "UNAUTHORIZED");
    assert_eq!(asks(&rt.state).len(), 1);
    crate::tests::tap(&mut rt, "terminal-pty-1");
    crate::tests::polled(&mut rt);
    assert_eq!(asks(&rt.state).len(), 2);
}

/// A phone shows one pane of a split, and a fullscreen pane covers the others.
#[test]
fn a_refused_terminal_in_a_pane_out_of_sight_is_not_asked_for() {
    for (width, fullscreen, asked) in [(1280.0, false, 1), (1280.0, true, 0), (390.0, false, 0)] {
        let mut rt = crate::tests::runtime_with(holding().state, (width, 844.0));
        rt.update_if(|s, _| {
            let pane = tab_of(s, "pty-1").0;
            let file = model::workspace::Tab::Editor { id: "edit-/a/x.rs".into(), file_path: "/a/x.rs".into() };
            s.session.workspace.step(model::workspace::Event::SplitPane(pane, model::workspace::Direction::Horizontal, file, None, None));
            let active = s.session.workspace.tree().active_pane_id.clone();
            if fullscreen {
                s.session.workspace.toggle_fullscreen(&active);
            }
            true
        });
        rt.frame(0.2);
        refuse(&mut rt, "UNAUTHORIZED");
        assert_eq!(asks(&rt.state).len(), asked, "{width} wide, fullscreen {fullscreen}");
    }
}

/// The SSH workspace takes the place of the panes on the desktop.
#[test]
fn a_refused_terminal_behind_the_ssh_workspace_is_not_asked_for() {
    for (width, asked) in [(1280.0, 0), (390.0, 1)] {
        let mut rt = crate::tests::runtime_with(holding().state, (width, 844.0));
        open_ssh(&mut rt);
        rt.frame(0.2);
        refuse(&mut rt, "UNAUTHORIZED");
        assert_eq!(asks(&rt.state).len(), asked, "{width} wide: a phone shows the terminal");
        rt.update_if(|s, _| {
            s.ssh.model.workspace_open = false;
            true
        });
        crate::tests::polled(&mut rt);
        assert_eq!(asks(&rt.state).len(), 1);
    }
}

fn open_ssh(rt: &mut rune::Runtime<crate::State>) {
    rt.update_if(|s, _| {
        s.first_run.config = Some(client::Config {
            base_url: "http://localhost".into(),
            token: None,
            device_id: "device".into(),
            client_instance_id: "client".into(),
            seed: 0,
            expected_host_id: None,
            host_local: Some(client::HostLocalCredential::new(|| None)),
            device: None,
        });
        s.ssh.model.workspace_open = true;
        true
    });
}

/// At a prompt the keys go to the command editor, which is still there after a refusal.
#[test]
fn typing_in_the_command_editor_asks_for_a_terminal_another_window_took() {
    let press = |rt: &mut rune::Runtime<crate::State>, key, mods| {
        rt.key(rune::KeyEvent { key, mods });
        rt.frame(rt.state.now + 0.05);
        rt.frame(rt.state.now + 0.1);
    };
    for way in ["a key", "a paste", "an input method", "a press"] {
        let mut rt = crate::command_editor::paste_tests::at_prompt();
        rt.state.session.terms.sent.clear();
        refuse(&mut rt, "UNAUTHORIZED");
        answer_ask(&mut rt, Some("c2"));
        refuse(&mut rt, "UNAUTHORIZED");
        assert!(crate::tests::present(&rt, "command-editor-pty-1"), "the editor is still there");
        assert_eq!(asks(&rt.state).len(), 1);
        rt.update_if(|s, _| s.command_editor_ime("pty-1", &rune::Ime::Commit(String::new())));
        crate::tests::polled(&mut rt);
        assert_eq!(asks(&rt.state).len(), 1, "an input method that only ends is no use of it");
        match way {
            "a key" => press(&mut rt, rune::Key::Text("l".into()), rune::Mods::default()),
            "a paste" => {
                rt.update_if(|s, _| {
                    s.command_paste("pty-1", "ls");
                    true
                });
            }
            "an input method" => {
                rt.update_if(|s, _| s.command_editor_ime("pty-1", &rune::Ime::Commit("l".into())));
            }
            _ => crate::tests::tap(&mut rt, "command-editor-pty-1"),
        }
        crate::tests::polled(&mut rt);
        assert_eq!(asks(&rt.state).len(), 2, "{way}");
    }
}

/// A refusal for another reason, as for a device that may only look, is no replaced claim.
#[test]
fn a_terminal_refused_for_another_reason_is_lost_at_once() {
    let mut rt = holding();
    refuse(&mut rt, "FORBIDDEN");
    assert!(asks(&rt.state).is_empty());
    assert!(says_disconnected(&rt));
}
