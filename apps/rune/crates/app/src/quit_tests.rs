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
