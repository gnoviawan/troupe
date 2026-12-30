use client::http::HttpError;
use model::editor::{Event, Read, sha256_hex};
use rune::{Key, KeyEvent, Mods};
use serde_json::{Value, json};

use crate::State;
use crate::host::Fetch;

const PATH: &str = "/w/alpha/src/main.rs";

fn typed(s: &mut State, text: &str) {
    s.session.editors.key(PATH, &KeyEvent { key: Key::End, mods: Mods { ctrl: true, cmd: true, ..Mods::default() } });
    s.session.editors.key(PATH, &KeyEvent { key: Key::Text(text.into()), mods: Mods::default() });
}

/// `main.rs` loaded as "a", with auto save set to `delay_ms` (`None`: off).
fn opened(delay_ms: Option<u64>) -> State {
    let mut s = crate::tests::booted();
    if let Some(delay) = delay_ms {
        s.set_setting("editorAutoSaveDelayMs", json!(delay));
        s.set_setting("editorAutoSave", json!(true));
    }
    s.session.editors.open(PATH, None);
    let read = Read { content: "a".into(), modified_at: 1.0, content_hash: Some(sha256_hex("a")) };
    s.session.editors.step(Event::Loaded { path: PATH.into(), result: Ok(read) });
    s.session.editors.effects.clear();
    s
}

fn tick(s: &mut State, now: f64) {
    s.now = now;
    s.auto_save_tick(now);
}

fn writing(s: &State) -> Option<&str> {
    s.session.editors.docs.docs[PATH].saving.as_deref()
}

fn answered(s: &mut State, content: &str, result: Result<Value, HttpError>) {
    s.editor_fetched(Fetch::FileWrite { path: PATH.into(), content: content.into() }, result);
}

fn refused(code: &str) -> Result<Value, HttpError> {
    Err(HttpError::Refused { status: 409, code: code.into(), message: "refused".into() })
}

fn titles(s: &State) -> Vec<String> {
    s.toasts.visible().iter().map(|t| t.title.clone()).collect()
}

#[test]
fn a_dirty_file_saves_silently_once_its_buffer_rests_for_the_delay() {
    let mut s = opened(Some(1000));
    typed(&mut s, "b");
    tick(&mut s, 10.0);
    tick(&mut s, 10.9);
    assert_eq!(writing(&s), None, "the delay has not passed");
    tick(&mut s, 11.0);
    assert_eq!(writing(&s), Some("ab"));
    answered(&mut s, "ab", Ok(Value::Null));
    assert!(!s.session.editors.docs.docs[PATH].is_dirty());
    assert!(titles(&s).is_empty(), "auto save writes without a toast: {:?}", titles(&s));
}

#[test]
fn every_edit_restarts_the_wait() {
    let mut s = opened(Some(500));
    typed(&mut s, "b");
    tick(&mut s, 10.0);
    typed(&mut s, "c");
    tick(&mut s, 10.4);
    tick(&mut s, 10.6);
    assert_eq!(writing(&s), None, "the second edit pushed the timer to 10.9");
    tick(&mut s, 10.9);
    assert_eq!(writing(&s), Some("abc"));
}

#[test]
fn auto_save_off_never_writes() {
    let mut s = opened(None);
    typed(&mut s, "b");
    tick(&mut s, 10.0);
    tick(&mut s, 100.0);
    assert_eq!(writing(&s), None);
    assert_eq!(s.next_auto_save(), None);
}

#[test]
fn turning_auto_save_on_saves_buffers_already_dirty_after_the_delay() {
    let mut s = opened(None);
    typed(&mut s, "b");
    tick(&mut s, 10.0);
    s.set_setting("editorAutoSaveDelayMs", json!(2000));
    s.set_setting("editorAutoSave", json!(true));
    tick(&mut s, 50.0);
    assert_eq!(writing(&s), None);
    assert_eq!(s.next_auto_save(), Some(52.0));
    tick(&mut s, 52.0);
    assert_eq!(writing(&s), Some("ab"));
}

#[test]
fn a_save_refused_because_the_disk_changed_waits_for_reload_or_overwrite() {
    let mut s = opened(Some(1000));
    typed(&mut s, "b");
    tick(&mut s, 10.0);
    tick(&mut s, 11.0);
    answered(&mut s, "ab", refused("PRECONDITION_FAILED"));
    assert!(s.session.editors.docs.docs[PATH].external_conflict);
    assert_eq!(titles(&s), ["File changed externally"], "no failure toast, only the conflict notice");
    tick(&mut s, 12.0);
    tick(&mut s, 20.0);
    assert_eq!(writing(&s), None, "auto save does not retry a refused save");
}

#[test]
fn a_failed_auto_save_toasts_once_and_retries_after_the_delay() {
    let mut s = opened(Some(1000));
    typed(&mut s, "b");
    tick(&mut s, 10.0);
    tick(&mut s, 11.0);
    answered(&mut s, "ab", refused("WRITE_FAILED"));
    assert_eq!(titles(&s), ["Auto save failed"]);
    assert_eq!(s.toasts.visible()[0].description.as_deref(), Some("main.rs"));
    tick(&mut s, 11.5);
    assert_eq!(writing(&s), None);
    tick(&mut s, 12.0);
    assert_eq!(writing(&s), Some("ab"), "the retry");
    answered(&mut s, "ab", refused("WRITE_FAILED"));
    assert_eq!(titles(&s), ["Auto save failed"], "one toast per failure episode");
}

#[test]
fn a_file_mid_write_waits_another_window() {
    let mut s = opened(Some(1000));
    typed(&mut s, "b");
    s.session.editors.save(PATH);
    s.run_editor_effects();
    typed(&mut s, "c");
    tick(&mut s, 10.0);
    tick(&mut s, 11.0);
    assert_eq!(writing(&s), Some("ab"), "the manual write is still in flight");
    assert_eq!(s.next_auto_save(), Some(12.0));
}

#[test]
fn pending_auto_saves_write_before_the_project_is_left() {
    let mut s = opened(Some(5000));
    typed(&mut s, "b");
    tick(&mut s, 10.0);
    s.flush_auto_saves();
    assert_eq!(writing(&s), Some("ab"));
}

fn ctrl_s(s: &mut State) {
    s.session.editors.key(PATH, &KeyEvent { key: Key::Text("s".into()), mods: Mods { ctrl: true, ..Mods::default() } });
    s.run_editor_effects();
}

#[test]
fn ctrl_s_in_the_buffer_behind_an_auto_save_in_flight_toasts_once_its_write_lands() {
    let mut s = opened(Some(1000));
    typed(&mut s, "b");
    tick(&mut s, 10.0);
    tick(&mut s, 11.0);
    assert_eq!(writing(&s), Some("ab"));
    typed(&mut s, "c");
    ctrl_s(&mut s);
    answered(&mut s, "ab", Ok(Value::Null));
    assert_eq!(writing(&s), Some("abc"), "the queued Ctrl+S writes the newer text");
    answered(&mut s, "abc", Ok(Value::Null));
    assert_eq!(titles(&s), ["main.rs saved"]);
}

#[test]
fn the_save_shortcut_takes_over_an_auto_save_in_flight() {
    let mut s = opened(Some(1000));
    typed(&mut s, "b");
    tick(&mut s, 10.0);
    tick(&mut s, 11.0);
    s.session.editors.focused = Some(PATH.into());
    s.save_file_shortcut();
    answered(&mut s, "ab", Ok(Value::Null));
    assert_eq!(titles(&s), ["main.rs saved"]);
}

#[test]
fn the_dialogs_save_behind_an_auto_save_in_flight_writes_the_later_edits_without_a_toast() {
    let mut s = opened(Some(1000));
    typed(&mut s, "b");
    tick(&mut s, 10.0);
    tick(&mut s, 11.0);
    typed(&mut s, "c");
    s.save_and_close(PATH.into());
    answered(&mut s, "ab", Ok(Value::Null));
    assert_eq!(writing(&s), Some("abc"));
    answered(&mut s, "abc", Ok(Value::Null));
    assert!(!s.session.editor_host.closing.contains(PATH), "the tab closed");
    assert_eq!(titles(&s), Vec::<String>::new(), "React's dialog Save toasts nothing");
}

#[test]
fn a_failed_dialog_save_behind_a_failed_auto_save_still_says_so() {
    let mut s = opened(Some(1000));
    typed(&mut s, "b");
    tick(&mut s, 10.0);
    tick(&mut s, 11.0);
    answered(&mut s, "ab", refused("WRITE_FAILED"));
    assert_eq!(titles(&s), ["Auto save failed"]);
    tick(&mut s, 12.0);
    assert_eq!(writing(&s), Some("ab"), "the retry");
    s.save_and_close(PATH.into());
    answered(&mut s, "ab", refused("WRITE_FAILED"));
    assert!(!s.session.editor_host.closing.contains(PATH));
    assert_eq!(titles(&s), ["Auto save failed", "Failed to save file. Changes were not discarded."], "the close does not fail silently");
}

#[test]
fn bulk_save_and_close_behind_an_auto_save_in_flight_resolves_without_a_toast() {
    let mut s = opened(Some(1000));
    typed(&mut s, "b");
    tick(&mut s, 10.0);
    tick(&mut s, 11.0);
    let tab = model::workspace::Tab::Editor { id: model::workspace::editor_tab_id(PATH), file_path: PATH.into() };
    s.save_and_close_bulk(1, vec![tab]);
    assert!(s.session.editor_host.bulk.is_some());
    answered(&mut s, "ab", Ok(Value::Null));
    assert!(s.session.editor_host.bulk.is_none(), "the bulk close saw its save land");
    assert_eq!(titles(&s), Vec::<String>::new(), "React's Save & Close toasts nothing");
}

#[test]
fn a_file_edited_in_the_frame_the_project_is_left_saves_its_latest_text() {
    let mut s = opened(Some(5000));
    typed(&mut s, "b");
    tick(&mut s, 10.0);
    typed(&mut s, "c");
    s.flush_auto_saves();
    assert_eq!(writing(&s), Some("abc"));
}

/// Alpha on screen (`/w/alpha`) with `main.rs` open in a tab, loaded as "a", auto save on.
fn on_alpha_editing() -> State {
    let mut s = crate::tests::connected();
    s.apply(crate::tests::read_reply(2, Value::Null));
    s.apply(crate::tests::read_reply(3, Value::Null));
    s.apply(crate::tests::projects_frame());
    for call in 4..=10 {
        s.apply(crate::tests::read_reply(call, Value::Null));
    }
    assert!(s.session.workspace.record().is_some(), "alpha's tree is on screen");
    s.set_setting("editorAutoSaveDelayMs", json!(5000));
    s.set_setting("editorAutoSave", json!(true));
    s.open_file(PATH);
    let read = Read { content: "a".into(), modified_at: 1.0, content_hash: Some(sha256_hex("a")) };
    s.session.editors.step(Event::Loaded { path: PATH.into(), result: Ok(read) });
    s.session.editors.effects.clear();
    s
}

#[test]
fn switching_projects_writes_the_pending_auto_saves_of_the_project_left() {
    let mut s = on_alpha_editing();
    typed(&mut s, "b");
    tick(&mut s, 10.0);
    s.select_project("p-b");
    assert_eq!(s.session.editor_host.writes, [(PATH.to_owned(), "ab".to_owned(), Some(sha256_hex("a")))]);
}

#[test]
fn an_edit_in_the_frame_of_a_project_switch_is_written_before_the_project_is_left() {
    let mut s = on_alpha_editing();
    tick(&mut s, 10.0);
    typed(&mut s, "b");
    s.select_project("p-b");
    assert_eq!(s.session.editor_host.writes, [(PATH.to_owned(), "ab".to_owned(), Some(sha256_hex("a")))]);
}

#[test]
fn a_save_held_by_a_rename_still_writes_after_the_project_is_left() {
    const MOVED: &str = "/w/alpha/src/lib.rs";
    let mut s = on_alpha_editing();
    s.session.host = Some(crate::host::Host::quiet());
    let rename = model::explorer::Op::Rename { from: PATH.into(), to: MOVED.into() };
    s.session.explorer.effects.push(model::explorer::Effect::Run(rename.clone()));
    s.run_explorer_effects();
    assert!(s.session.editor_host.renames.iter().any(|h| h.sent), "the rename is on the wire");
    typed(&mut s, "b");
    s.session.editors.save(PATH);
    s.run_editor_effects();
    s.select_project("p-b");
    let mut answered = Vec::new();
    while s.session.workspace.project() != Some("p-b") || s.session.workspace.record().is_none() {
        let read = s.session.sync.sent.iter().find_map(|c| match c {
            client::ws::Command::Call { call, payload, .. }
                if !answered.contains(call) && payload["key"].as_str().is_some_and(|k| k.ends_with("p-b")) =>
            {
                Some(*call)
            }
            _ => None,
        });
        let call = read.expect("beta's reads");
        answered.push(call);
        s.apply(client::ws::Output::Reply { call, result: Ok(None) });
    }
    s.sync_editors();
    assert!(!s.session.editors.docs.docs.contains_key(PATH), "the tab closed with its project");
    assert!(s.session.editor_host.writes.is_empty(), "the save waits for the rename");
    s.explorer_fetched(Fetch::ExplorerOp(rename), Ok(Value::Null));
    assert_eq!(s.session.editor_host.writes, [(MOVED.to_owned(), "ab".to_owned(), Some(sha256_hex("a")))]);
}

#[test]
fn discarding_a_file_in_the_frame_its_auto_save_comes_due_never_writes_the_discarded_text() {
    let mut s = on_alpha_editing();
    typed(&mut s, "b");
    tick(&mut s, 10.0);
    s.sync_drafts(10.0);
    s.session.workspace.close(&model::workspace::editor_tab_id(PATH));
    assert_eq!(s.session.workspace.confirm_close.as_deref(), Some(PATH), "the unsaved-changes dialog asks");
    let mut rt = rune::Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.update_if(|s, tx| {
        s.session.workspace.discard_and_close();
        crate::poll(s, 15.0, tx)
    });
    assert!(!rt.state.session.editors.docs.docs.contains_key(PATH), "the discarded file closed");
    assert!(rt.state.session.editor_host.writes.is_empty(), "{:?}", rt.state.session.editor_host.writes);
}

#[test]
fn auto_save_retries_a_failed_write_the_user_asked_for_too() {
    let mut s = opened(Some(1000));
    typed(&mut s, "b");
    tick(&mut s, 10.0);
    tick(&mut s, 11.0);
    assert_eq!(writing(&s), Some("ab"));
    s.session.editors.save(PATH);
    s.run_editor_effects();
    answered(&mut s, "ab", refused("WRITE_FAILED"));
    assert_eq!(titles(&s), ["Failed to save main.rs"], "the user hears about the save they asked for");
    tick(&mut s, 12.0);
    assert_eq!(writing(&s), Some("ab"), "and auto save tries again");
}
