//! Quitting with unsaved files, and with saves that still wait for a pause in the changes.

use client::ws::{Command, Output};
use rune::{Env, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use super::{FLUSH_SECS, Quit, QuitStep};
use crate::State;
use crate::composer::Host;
use crate::host::Fetch;
use crate::tests::{polled, present, tap};

const CHAT: &str = "chat-1";
const FILE: &str = "/w/alpha/a.md";

/// Alpha with a chat on screen, and a window that polls.
fn window() -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    for call in [8, 9] {
        s.apply(Output::Reply { call, result: Ok(None) });
    }
    s.session.host = Some(crate::host::Host::quiet());
    s.install_new_chat(CHAT, "agent-1");
    let launched = crate::composer::Launched { project_id: "p-a".into(), cwd: "/w/alpha".into() };
    s.session.composer.launched.insert(CHAT.into(), launched);
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab(CHAT.into(), None));
    let mut rt = Runtime::new(s, crate::view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    for _ in 0..3 {
        polled(&mut rt);
        answer_all(&mut rt);
    }
    rt
}

fn saves(s: &State, key: &str) -> Vec<(u64, Value)> {
    let sent = s.session.sync.sent.iter().filter_map(|c| match c {
        Command::Call { call, kind: WsRequestType::StoreWrite, payload, .. } if payload["key"].as_str().is_some_and(|k| k.contains(key)) => {
            Some((*call, payload["value"]["data"].clone()))
        }
        _ => None,
    });
    sent.collect()
}

/// Answers every call that is out with nothing: reads find no record, writes land.
fn answer_all(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| {
        let calls: Vec<_> = s.session.sync.pending.keys().copied().collect();
        for call in calls {
            s.apply(Output::Reply { call, result: Ok(None) });
        }
        true
    });
}

/// Answers every call but the ones `kept` names, and what those answers ask for in turn.
fn answer_all_but(rt: &mut Runtime<State>, kept: fn(&crate::sync::Pending) -> bool) {
    for _ in 0..4 {
        rt.update_if(|s, _| {
            let calls: Vec<_> = s.session.sync.pending.iter().filter(|(_, pending)| !kept(pending)).map(|(call, _)| *call).collect();
            for call in calls {
                s.apply(Output::Reply { call, result: Ok(None) });
            }
            true
        });
        polled(rt);
    }
}

fn quit(rt: &mut Runtime<State>) -> QuitStep {
    let mut step = None;
    rt.update_if(|s, tx| {
        step = Some(s.quit_requested(tx));
        true
    });
    rt.frame(rt.state.now + 0.02);
    step.expect("asked")
}

/// A file with unsaved text in a tab.
fn with_a_dirty_file() -> Runtime<State> {
    let mut rt = window();
    rt.update_if(|s, _| {
        s.session.workspace.step(model::workspace::Event::AddEditorTab(FILE.into(), None));
        s.sync_editors();
        s.editor_fetched(Fetch::FileRead(FILE.into()), Ok(json!({ "content": "a", "modifiedAt": 1.0 })));
        let key = rune::KeyEvent { key: rune::Key::Text("x".into()), mods: rune::Mods::default() };
        s.session.editors.key(FILE, &key);
        true
    });
    assert!(rt.state.session.editors.docs.docs[FILE].is_dirty());
    rt
}

fn written(rt: &mut Runtime<State>, result: Result<Value, client::http::HttpError>) {
    let content = rt.state.session.editors.docs.docs[FILE].saving.clone().expect("a save is out");
    rt.update_if(|s, _| {
        s.editor_fetched(Fetch::FileWrite { path: FILE.into(), content }, result);
        true
    });
    polled(rt);
}

/// Whether the app ended since this was last asked.
fn ended(rt: &mut Runtime<State>) -> bool {
    rt.quitted() || rt.take_shell_request().is_some()
}

fn leaving(rt: &Runtime<State>) -> bool {
    matches!(rt.state.quit, Quit::Leaving { .. })
}

#[test]
fn a_draft_typed_right_before_quitting_is_saved_and_the_app_waits_for_it() {
    let mut rt = window();
    rt.update_if(|s, _| {
        s.draft_mut(&Host::Chat(CHAT.into())).edit.insert("not lost");
        true
    });
    assert_eq!(quit(&mut rt), QuitStep::Leaving);
    let sent = saves(&rt.state, "chat-draft/");
    assert_eq!(sent.last().map(|(_, text)| text.clone()), Some(json!("not lost")), "without the pause of a draft");
    polled(&mut rt);
    assert!(!ended(&mut rt), "the host has not answered");
    answer_all(&mut rt);
    polled(&mut rt);
    assert!(ended(&mut rt));
}

#[test]
fn a_host_that_does_not_answer_holds_the_quit_for_a_second_at_most() {
    let mut rt = window();
    rt.update_if(|s, _| {
        s.draft_mut(&Host::Chat(CHAT.into())).edit.insert("x");
        true
    });
    quit(&mut rt);
    let start = rt.state.now;
    while rt.state.now < start + FLUSH_SECS - 0.15 {
        polled(&mut rt);
        assert!(!ended(&mut rt), "{} s", rt.state.now - start);
    }
    for _ in 0..3 {
        polled(&mut rt);
    }
    assert!(ended(&mut rt));
}

/// A project's shell changes, and its save fails.
fn a_save_that_failed(s: &mut State) {
    let project = s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-b").expect("a project");
    project.client.default_shell = Some("bash".into());
    s.projects_step(model::projects::Event::PersistProjectPrefs);
    let (call, _) = saves(s, crate::sync::PREFS_KEY).pop().expect("a save");
    s.apply(Output::Reply { call, result: Err(WsError { code: "closed".into(), message: "closed".into(), details: None }) });
}

#[test]
fn a_computer_in_the_background_saves_too_before_the_app_quits() {
    let mut rt = window();
    let mut other = crate::tests::showing_alpha();
    a_save_that_failed(&mut other);
    let before = saves(&other, crate::sync::PREFS_KEY).len();
    rt.state.fleet.parked.insert("host-b".into(), Box::new(other));
    quit(&mut rt);
    answer_all(&mut rt);
    let parked = &rt.state.fleet.parked["host-b"];
    assert_eq!(saves(parked, crate::sync::PREFS_KEY).len(), before + 1);
    rt.frame(rt.state.now + 0.1);
    assert!(rt.state.saves_out() > 0, "its answer is waited for");
}

#[test]
fn a_project_setting_whose_save_failed_is_saved_before_the_app_quits() {
    let mut rt = window();
    rt.update_if(|s, _| {
        a_save_that_failed(s);
        true
    });
    let key = crate::sync::PREFS_KEY;
    let before = saves(&rt.state, key).len();
    quit(&mut rt);
    let sent = saves(&rt.state, key);
    assert_eq!(sent.len(), before + 1);
    assert_eq!(sent.last().expect("sent").1["projects"]["p-b"]["defaultShell"], "bash");
}

#[test]
fn unsaved_files_are_asked_about_and_cancel_keeps_the_app() {
    let mut rt = with_a_dirty_file();
    assert_eq!(quit(&mut rt), QuitStep::Asking);
    assert!(present(&rt, "quit-unsaved-dialog"), "the dialog shows");
    let said = rt.elements().into_iter().any(|e| e.text.as_deref() == Some("You have 1 unsaved file. Save changes before closing?"));
    assert!(said);
    assert_eq!(quit(&mut rt), QuitStep::Asking, "asked again, it still asks");
    tap(&mut rt, "cancel");
    polled(&mut rt);
    assert_eq!(rt.state.quit, Quit::No);
    assert!(!ended(&mut rt) && rt.state.session.editors.docs.docs[FILE].is_dirty());
}

#[test]
fn save_all_quits_once_the_files_are_written() {
    let mut rt = with_a_dirty_file();
    quit(&mut rt);
    tap(&mut rt, "confirm");
    polled(&mut rt);
    assert!(!leaving(&rt), "the file is not written yet");
    written(&mut rt, Ok(Value::Null));
    assert!(leaving(&rt));
    answer_all(&mut rt);
    polled(&mut rt);
    assert!(ended(&mut rt));
}

#[test]
fn a_file_that_cannot_be_saved_keeps_the_app_and_the_question() {
    let mut rt = with_a_dirty_file();
    quit(&mut rt);
    tap(&mut rt, "confirm");
    polled(&mut rt);
    let refused = client::http::HttpError::Refused { status: 403, code: "FORBIDDEN".into(), message: "read only".into() };
    written(&mut rt, Err(refused));
    assert_eq!(rt.state.quit, Quit::Asking(1));
    assert!(!ended(&mut rt));
    let toasts: Vec<_> = rt.state.toasts.visible().iter().map(|t| t.title.clone()).collect();
    assert_eq!(toasts, ["Some files failed to save. Please try again or discard changes."], "one message, not one per file");
}

#[test]
fn dont_save_leaves_the_file_alone_but_keeps_its_draft() {
    let mut rt = with_a_dirty_file();
    quit(&mut rt);
    tap(&mut rt, "secondary");
    polled(&mut rt);
    assert!(leaving(&rt));
    assert!(rt.state.session.editors.docs.docs[FILE].saving.is_none(), "nothing is written to the file");
    let record = saves(&rt.state, "p-a").pop().expect("the workspace record").1.to_string();
    assert!(record.contains(FILE) && record.contains("draftContent"), "{record}");
    answer_all(&mut rt);
    polled(&mut rt);
    assert!(ended(&mut rt));
}

#[test]
fn cancel_works_while_the_files_are_being_written() {
    let mut rt = with_a_dirty_file();
    quit(&mut rt);
    tap(&mut rt, "confirm");
    tap(&mut rt, "cancel");
    assert_eq!(rt.state.quit, Quit::No);
    written(&mut rt, Ok(Value::Null));
    assert!(!leaving(&rt) && !ended(&mut rt), "the save lands and the app stays");
}

#[test]
fn the_save_of_a_file_whose_tab_just_closed_is_waited_for() {
    let mut rt = with_a_dirty_file();
    rt.update_if(|s, _| {
        s.session.editors.save(FILE);
        s.run_editor_effects();
        s.session.editors.close(FILE);
        true
    });
    assert_eq!(quit(&mut rt), QuitStep::Leaving);
    answer_all(&mut rt);
    polled(&mut rt);
    assert!(!ended(&mut rt));
    rt.update_if(|s, _| {
        s.editor_fetched(Fetch::FileWrite { path: FILE.into(), content: "xa".into() }, Ok(Value::Null));
        true
    });
    polled(&mut rt);
    assert!(ended(&mut rt));
}

/// The stored draft is read first: until then nothing may be written over it.
#[test]
fn a_draft_typed_before_its_stored_copy_was_read_is_saved_once_it_is() {
    let mut rt = window();
    let host = Host::Chat(CHAT.into());
    rt.update_if(|s, _| {
        s.session.composer.saved.by_host.clear();
        s.composer_drafts_tick();
        s.draft_mut(&host).edit.insert("early");
        s.composer_draft_edited(&host);
        true
    });
    quit(&mut rt);
    polled(&mut rt);
    assert!(saves(&rt.state, "chat-draft/").is_empty(), "the stored copy is unknown");
    assert!(!ended(&mut rt));
    answer_all(&mut rt);
    polled(&mut rt);
    assert_eq!(saves(&rt.state, "chat-draft/").pop().map(|(_, text)| text), Some(json!("early")));
    assert!(!ended(&mut rt), "now the write is waited for");
    answer_all(&mut rt);
    polled(&mut rt);
    assert!(ended(&mut rt));
}

#[test]
fn a_draft_of_a_computer_in_the_background_is_saved_too() {
    let mut rt = window();
    let mut other = std::mem::take(&mut window().state);
    other.draft_mut(&Host::Chat(CHAT.into())).edit.insert("over there");
    rt.state.fleet.parked.insert("host-b".into(), Box::new(other));
    quit(&mut rt);
    let parked = &rt.state.fleet.parked["host-b"];
    assert_eq!(saves(parked, "chat-draft/").pop().map(|(_, text)| text), Some(json!("over there")));
}

#[test]
fn a_project_save_that_still_stores_its_secret_is_waited_for() {
    let mut rt = window();
    rt.state.session.secrets.hold = true;
    rt.update_if(|s, _| {
        let project = s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-b").expect("a project");
        project.client.env_vars = serde_json::from_value(json!([{ "key": "KEY", "value": "hush", "isSecret": true }])).expect("a variable");
        s.projects_step(model::projects::Event::PersistProjectPrefs);
        true
    });
    assert!(rt.state.session.secrets.committing());
    quit(&mut rt);
    answer_all(&mut rt);
    polled(&mut rt);
    assert!(!ended(&mut rt));
}

#[test]
fn after_cancel_a_file_that_cannot_be_saved_says_so_again() {
    let mut rt = with_a_dirty_file();
    quit(&mut rt);
    tap(&mut rt, "confirm");
    tap(&mut rt, "cancel");
    let refused = client::http::HttpError::Refused { status: 403, code: "FORBIDDEN".into(), message: "read only".into() };
    written(&mut rt, Err(refused));
    let toasts: Vec<_> = rt.state.toasts.visible().iter().map(|t| t.title.clone()).collect();
    assert_eq!(toasts, ["Failed to save a.md"]);
}

#[test]
fn save_all_waits_for_a_rename_that_holds_the_save() {
    let mut rt = with_a_dirty_file();
    rt.update_if(|s, _| {
        let rename = model::explorer::Op::Rename { from: FILE.into(), to: "/w/alpha/b.md".into() };
        s.session.explorer.effects.push(model::explorer::Effect::Run(rename));
        s.run_explorer_effects();
        true
    });
    quit(&mut rt);
    tap(&mut rt, "confirm");
    polled(&mut rt);
    assert!(rt.state.session.editors.docs.docs[FILE].saving.is_none(), "the rename holds it");
    assert!(matches!(rt.state.quit, Quit::Saving { .. }), "{:?}", rt.state.quit);
}

/// [`with_a_dirty_file`], whose rename to `b.md` is on its way and holds what is saved.
fn with_a_rename() -> Runtime<State> {
    let mut rt = with_a_dirty_file();
    rt.update_if(|s, _| {
        let rename = model::explorer::Op::Rename { from: FILE.into(), to: "/w/alpha/b.md".into() };
        s.session.explorer.effects.push(model::explorer::Effect::Run(rename));
        s.run_explorer_effects();
        true
    });
    rt
}

fn rename_answered(rt: &mut Runtime<State>) {
    let rename = model::explorer::Op::Rename { from: FILE.into(), to: "/w/alpha/b.md".into() };
    rt.update_if(|s, _| {
        s.explorer_fetched(Fetch::ExplorerOp(rename.clone()), Ok(json!({})));
        true
    });
}

fn refuse_the_save(rt: &mut Runtime<State>) -> Vec<String> {
    let refused = client::http::HttpError::Refused { status: 403, code: "FORBIDDEN".into(), message: "read only".into() };
    rt.update_if(|s, _| {
        let (path, content, _) = s.session.editor_host.writes.last().cloned().expect("a write");
        s.editor_fetched(Fetch::FileWrite { path, content }, Err(refused.clone()));
        true
    });
    polled(rt);
    rt.state.toasts.visible().iter().map(|t| t.title.clone()).collect()
}

#[test]
fn a_save_that_a_rename_held_fails_once_not_twice() {
    let mut rt = with_a_rename();
    quit(&mut rt);
    tap(&mut rt, "confirm");
    rename_answered(&mut rt);
    assert_eq!(refuse_the_save(&mut rt), [super::SAVE_FAILED], "the dialog speaks for it");

    let mut rt = with_a_rename();
    quit(&mut rt);
    tap(&mut rt, "confirm");
    rename_answered(&mut rt);
    tap(&mut rt, "cancel");
    assert_eq!(refuse_the_save(&mut rt), ["Failed to save b.md"], "after Cancel nobody else does");
}

#[test]
fn a_save_that_a_rename_holds_in_a_project_that_was_left_is_waited_for() {
    let mut rt = with_a_rename();
    rt.update_if(|s, _| {
        s.session.editors.save(FILE);
        s.run_editor_effects();
        s.select_project("p-b");
        true
    });
    answer_all_but(&mut rt, |_| false);
    assert_eq!(rt.state.session.editor_host.held_saves(), 1);
    quit(&mut rt);
    answer_all_but(&mut rt, |_| false);
    assert!(leaving(&rt) && !ended(&mut rt), "only the rename is out");
}

#[test]
fn a_message_that_is_edited_does_not_hold_the_quit() {
    let mut rt = window();
    rt.update_if(|s, _| {
        let host = Host::Chat(CHAT.into());
        s.draft_mut(&host).edit.insert("an old message");
        s.session.composer.saved.by_host.get_mut(&host).expect("a saved draft").seeded = true;
        true
    });
    quit(&mut rt);
    answer_all(&mut rt);
    polled(&mut rt);
    assert!(ended(&mut rt));
}

/// Settings that can't be saved before the ones on the host are read.
#[test]
fn settings_that_wait_for_the_stored_ones_are_waited_for() {
    let mut rt = window();
    rt.update_if(|s, _| {
        s.session.sidebar.prefs_unread = true;
        s.projects_step(model::projects::Event::PersistProjectPrefs);
        true
    });
    assert!(rt.state.prefs_save_held());
    quit(&mut rt);
    assert!(rt.state.session.sync.pending.values().any(|p| matches!(p, crate::sync::Pending::RereadPrefs)), "read now, not after the pause");
    answer_all_but(&mut rt, |pending| matches!(pending, crate::sync::Pending::RereadPrefs));
    assert!(!ended(&mut rt), "only the read is out");
    let before = saves(&rt.state, "project-prefs").len();
    answer_all(&mut rt);
    polled(&mut rt);
    assert_eq!(saves(&rt.state, "project-prefs").len(), before + 1, "read, and then saved");
    assert!(!ended(&mut rt));
    answer_all(&mut rt);
    polled(&mut rt);
    assert!(ended(&mut rt));
}

fn answer_parked(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| {
        let parked = s.fleet.parked.get_mut("host-b").expect("a computer");
        let calls: Vec<_> = parked.session.sync.pending.keys().copied().collect();
        for call in calls {
            parked.apply(Output::Reply { call, result: Ok(None) });
        }
        true
    });
    polled(rt);
}

/// Nothing but the quit itself moves the saves of a computer in the background on.
#[test]
fn saves_of_a_computer_in_the_background_go_on_when_what_they_waited_for_is_there() {
    let mut rt = window();
    let mut other = std::mem::take(&mut window().state);
    let host = Host::Chat(CHAT.into());
    other.session.composer.saved.by_host.clear();
    other.composer_drafts_tick();
    other.draft_mut(&host).edit.insert("early");
    other.composer_draft_edited(&host);
    rt.state.fleet.parked.insert("host-b".into(), Box::new(other));
    let sent = |rt: &Runtime<State>| saves(&rt.state.fleet.parked["host-b"], "chat-draft/").pop().map(|(_, text)| text);
    quit(&mut rt);
    answer_all(&mut rt);
    polled(&mut rt);
    assert_eq!(sent(&rt), None, "the stored copy is unknown");
    assert!(!ended(&mut rt));
    answer_parked(&mut rt);
    assert_eq!(sent(&rt), Some(json!("early")));
    assert!(!ended(&mut rt), "the write is waited for");
    answer_parked(&mut rt);
    assert!(ended(&mut rt));
}

/// The stored copy couldn't be read just now. Quitting doesn't sit out the pause before the next
/// read, which is longer than the app waits.
#[test]
fn a_draft_whose_stored_copy_could_not_be_read_is_saved() {
    let mut rt = window();
    let host = Host::Chat(CHAT.into());
    let failed = || WsError { code: "timeout".into(), message: String::new(), details: None };
    rt.update_if(|s, _| {
        s.session.composer.saved.by_host.clear();
        s.composer_drafts_tick();
        s.draft_mut(&host).edit.insert("early");
        s.composer_draft_edited(&host);
        s.saved_draft_read(host.clone(), Err(failed()));
        true
    });
    quit(&mut rt);
    polled(&mut rt);
    answer_all(&mut rt);
    polled(&mut rt);
    assert_eq!(saves(&rt.state, "chat-draft/").pop().map(|(_, text)| text), Some(json!("early")));
}

/// Save All while a changed file is read again: its save waits for the read, so nothing failed.
#[test]
fn save_all_waits_for_a_file_that_is_being_read() {
    let mut rt = with_a_dirty_file();
    rt.update_if(|s, _| {
        model::editor::step(&mut s.session.editors.docs, model::editor::Event::Reload { path: FILE.into() }, 0.0);
        true
    });
    quit(&mut rt);
    tap(&mut rt, "confirm");
    polled(&mut rt);
    assert!(matches!(rt.state.quit, Quit::Saving { .. }), "{:?}", rt.state.quit);
    assert!(rt.state.toasts.visible().is_empty());
    let lost = client::http::HttpError::Refused { status: 500, code: "IO".into(), message: "busy".into() };
    rt.update_if(|s, _| {
        s.editor_fetched(Fetch::FileRead(FILE.into()), Err(lost));
        true
    });
    polled(&mut rt);
    written(&mut rt, Ok(Value::Null));
    assert!(leaving(&rt), "{:?}", rt.state.quit);
}

#[test]
fn the_computer_on_screen_stays_while_the_app_quits() {
    let mut rt = window();
    rt.update_if(|s, _| {
        s.quit = Quit::Leaving { until: s.now + 1.0 };
        s.switch_host("other");
        true
    });
    assert!(rt.state.host_switcher.switched_hosts.is_empty());
    rt.update_if(|s, _| {
        s.quit = Quit::No;
        s.switch_host("other");
        true
    });
    assert_eq!(rt.state.host_switcher.switched_hosts, ["other"], "else it would");
}

/// A switch asked for just before the app ends isn't made: it would replace the link that the last
/// saves go over.
#[test]
fn a_waiting_switch_of_computer_is_not_made_while_the_app_quits() {
    for (leaving, made) in [(true, false), (false, true)] {
        let mut rt = window();
        rt.update_if(|s, _| {
            s.troupe_connect.show_next = Some("other".into());
            if leaving {
                s.quit = Quit::Leaving { until: s.now + 1.0 };
            }
            let now = s.now;
            assert_eq!(s.tick_parked(now).0, made);
            assert_eq!(s.troupe_connect.show_next.is_none(), made);
            true
        });
    }
}
