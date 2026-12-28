use client::http::HttpError;
use client::ws::{Command, Output};
use model::prefs::{EnvVar, REDACTED};
use rune::{Runtime, TextEdit};
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use super::{LEAVE, PROJECT};
use crate::State;
use crate::project_secrets::SecretCall;
use crate::tests::{connected, present, projects_frame, read_reply, runtime_at, tap};

fn desktop() -> Runtime<State> {
    runtime_at((1280.0, 800.0))
}

fn frame(rt: &mut Runtime<State>) {
    rt.frame(0.016);
    rt.frame(0.032);
}

fn edit(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update_if(move |s, _| {
        f(s);
        true
    });
    frame(rt);
}

/// The `updateProject` payloads sent, oldest first.
fn prefs_records(rt: &Runtime<State>) -> Vec<Value> {
    rt.state
        .session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: WsRequestType::StoreWrite, payload, .. }
                if payload["key"].as_str().is_some_and(|k| k.ends_with("/project-prefs")) =>
            {
                Some(payload["value"]["data"].clone())
            }
            _ => None,
        })
        .collect()
}

fn updates(rt: &Runtime<State>) -> Vec<Value> {
    rt.state
        .session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: WsRequestType::UpdateProject, payload, .. } => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

fn ack_prefs(rt: &mut Runtime<State>) {
    edit(rt, |s| {
        let call = s
            .session.sync
            .sent
            .iter()
            .rev()
            .find_map(|c| match c {
                Command::Call {
                    call,
                    kind: WsRequestType::StoreWrite,
                    payload,
                    ..
                } if payload["key"]
                    .as_str()
                    .is_some_and(|k| k.ends_with("/project-prefs")) =>
                {
                    Some(*call)
                }
                _ => None,
            })
            .expect("a project-prefs write");
        s.apply(Output::Reply {
            call,
            result: Ok(None),
        });
    });
}

fn beta(rt: &Runtime<State>) -> &model::projects::Project {
    rt.state.session.projects.store.projects.iter().find(|p| p.id == "p-b").unwrap()
}

#[test]
fn the_rail_menu_opens_the_window_for_the_project_it_was_opened_on() {
    let mut rt = desktop();
    edit(&mut rt, |s| s.open_project_settings(Some("p-b"), None));
    assert_eq!(rt.state.overlays.top(), Some(PROJECT));
    assert!(present(&rt, "settings-page-general"));
    assert_eq!(rt.state.session.project_ui.name.text, "beta");
    assert_eq!(rt.state.session.project_ui.path.text, "/w/beta");
    assert!(!present(&rt, "settings-footer"), "no footer before an edit");
}

#[test]
fn an_edit_shows_the_footer_and_save_sends_one_update_with_the_draft() {
    let mut rt = desktop();
    edit(&mut rt, |s| s.open_project_settings(Some("p-b"), None));
    edit(&mut rt, |s| s.session.project_ui.name = TextEdit::new("beta 2"));
    tap(&mut rt, "swatch-red");
    assert!(present(&rt, "settings-footer"));
    tap(&mut rt, "page-env-vars");
    tap(&mut rt, "add-env");
    edit(&mut rt, |s| {
        s.session.project_ui.env[0].key = TextEdit::new(" API ");
        s.session.project_ui.env[0].value = TextEdit::new("x");
    });
    tap(&mut rt, "add-env");
    tap(&mut rt, "save");
    assert!(present(&rt, "settings-footer"), "the form stays dirty until the prefs write succeeds");
    ack_prefs(&mut rt);
    assert_eq!(updates(&rt), vec![json!({ "projectId": "p-b", "name": "beta 2", "color": "red" })]);
    let p = beta(&rt);
    assert_eq!(p.client.env_vars.as_ref().map(|v| (v.len(), v[0].key.as_str())), Some((1, "API")), "the blank key is dropped, the other trimmed");
    assert_eq!(p.client.default_shell.as_deref(), Some(""));
    assert!(!present(&rt, "settings-footer"), "saved");
    assert_eq!(rt.state.session.project_ui.env.len(), 1, "the form shows the normalized list");
}

#[test]
fn saving_a_plain_env_var_keeps_it_in_the_project_prefs_record() {
    let mut rt = desktop();
    edit(&mut rt, |s| s.open_project_settings(Some("p-b"), Some("env-vars")));
    tap(&mut rt, "add-env");
    edit(&mut rt, |s| {
        s.session.project_ui.env[0].key = TextEdit::new("PATH");
        s.session.project_ui.env[0].value = TextEdit::new("/opt/bin");
    });
    tap(&mut rt, "save");
    let records = prefs_records(&rt);
    let env = records.last().and_then(|r| r["projects"]["p-b"]["envVars"].as_array()).map(|v| {
        v.iter().map(|e| (e["key"].as_str().unwrap_or(""), e["value"].as_str().unwrap_or(""))).collect::<Vec<_>>()
    });
    assert_eq!(env, Some(vec![("PATH", "/opt/bin")]), "a non-secret project variable is written into project-prefs");
}

#[test]
fn saving_a_secret_writes_a_placeholder_only_after_the_keychain_accepts_it() {
    let mut rt = desktop();
    edit(&mut rt, |s| {
        s.session.secrets.hold = true;
        s.open_project_settings(Some("p-b"), Some("env-vars"));
    });
    tap(&mut rt, "add-env");
    edit(&mut rt, |s| {
        s.session.project_ui.env[0].key = TextEdit::new("TOKEN");
        s.session.project_ui.env[0].value = TextEdit::new("raw-secret");
        s.session.project_ui.env[0].is_secret = Some(true);
    });
    tap(&mut rt, "save");
    assert!(prefs_records(&rt).is_empty(), "the record waits for the keychain");
    assert!(present(&rt, "settings-footer"), "the form stays dirty until the secret is stored");
    let (call, request) = rt
        .state
        .session.secrets
        .sent
        .iter()
        .find(|(call, _)| matches!(call, SecretCall::Put { .. }))
        .expect("a keychain put")
        .clone();
    assert_eq!(request.body.as_ref().and_then(|body| body["value"].as_str()), Some("raw-secret"));
    edit(&mut rt, move |s| s.project_secret_replied(call, Ok(Value::Null)));
    assert!(present(&rt, "settings-footer"), "the form stays dirty until the prefs write succeeds");
    ack_prefs(&mut rt);
    let record = prefs_records(&rt).pop().expect("the record is written after the keychain accepts the secret");
    let stored = &record["projects"]["p-b"]["envVars"][0];
    assert_eq!(stored["key"], "TOKEN");
    assert_eq!(stored["value"], "[REDACTED]");
    assert_eq!(stored["isSecret"], true);
    assert!(!record.to_string().contains("raw-secret"), "the raw secret is not in the record");
    assert!(!present(&rt, "settings-footer"), "the form is clean once the prefs write succeeds");
}

#[test]
fn a_failed_secret_write_does_not_save_a_placeholder() {
    let mut rt = desktop();
    edit(&mut rt, |s| {
        s.session.secrets.hold = true;
        s.open_project_settings(Some("p-b"), Some("env-vars"));
    });
    tap(&mut rt, "add-env");
    edit(&mut rt, |s| {
        s.session.project_ui.env[0].key = TextEdit::new("TOKEN");
        s.session.project_ui.env[0].value = TextEdit::new("raw-secret");
        s.session.project_ui.env[0].is_secret = Some(true);
    });
    tap(&mut rt, "save");
    let call = rt
        .state
        .session.secrets
        .sent
        .iter()
        .find_map(|(call, _)| match call { SecretCall::Put { .. } => Some(call.clone()), _ => None })
        .expect("a keychain put");
    edit(&mut rt, move |s| {
        s.project_secret_replied(call, Err(HttpError::Refused {
            status: 503,
            code: "KEYRING_ERROR".into(),
            message: "OS keychain unavailable".into(),
        }));
    });
    assert!(prefs_records(&rt).is_empty(), "a failed secret write does not write [REDACTED] with nothing behind it");
    assert!(present(&rt, "settings-footer"), "the form stays dirty so the save can be tried again");
}

#[test]
fn a_restart_fills_a_placeholder_from_the_keychain() {
    let mut s = connected();
    s.session.secrets.hold = true;
    s.apply(read_reply(1, Value::Null));
    s.apply(read_reply(2, Value::Null));
    s.apply(read_reply(3, json!({
        "projects": {
            "p-b": {
                "envVars": [
                    { "key": "PATH", "value": "/opt/bin" },
                    { "key": "TOKEN", "value": "[REDACTED]", "isSecret": true }
                ]
            }
        },
        "groups": [],
        "order": ["p-b"]
    })));
    s.apply(projects_frame());
    let vars = s.session.projects.store.projects.iter().find(|p| p.id == "p-b").unwrap().client.env_vars.clone().unwrap();
    assert_eq!((vars[0].key.as_str(), vars[0].value.as_str()), ("PATH", "/opt/bin"));
    assert_eq!(vars[1].value, "[REDACTED]");
    let call = s.session.secrets.sent.iter().find_map(|(call, _)| match call {
        SecretCall::Load { .. } => Some(call.clone()),
        _ => None,
    }).expect("a keychain read");
    s.project_secret_replied(call, Ok(json!("raw-secret")));
    let vars = s.session.projects.store.projects.iter().find(|p| p.id == "p-b").unwrap().client.env_vars.clone().unwrap();
    assert_eq!(vars[1].value, "raw-secret");
}

fn secret(key: &str) -> EnvVar {
    EnvVar { key: key.to_owned(), value: REDACTED.to_owned(), is_secret: Some(true) }
}

#[test]
fn a_loaded_secret_does_not_fill_a_row_with_a_different_key() {
    let mut rt = desktop();
    edit(&mut rt, |s| {
        let project = s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-b").unwrap();
        project.client.env_vars = Some(vec![secret("TOKEN"), secret("OTHER")]);
        s.open_project_settings(Some("p-b"), Some("env-vars"));
    });
    edit(&mut rt, |s| {
        let at = s.session.project_ui.env.iter().position(|row| row.key.text == "TOKEN").unwrap();
        s.remove_env_var(at);
        s.merge_loaded_secret("p-b", "TOKEN", "secret-a");
    });
    let rows: Vec<(String, String)> = rt
        .state
        .session.project_ui
        .env
        .iter()
        .map(|row| (row.key.text.clone(), row.value.text.clone()))
        .collect();
    assert_eq!(rows, vec![("OTHER".into(), REDACTED.into())]);
}

#[test]
fn a_loaded_secret_fills_the_row_it_was_renamed_to() {
    let mut rt = desktop();
    edit(&mut rt, |s| {
        let project = s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-b").unwrap();
        project.client.env_vars = Some(vec![secret("TOKEN"), secret("OTHER")]);
        s.open_project_settings(Some("p-b"), Some("env-vars"));
    });
    edit(&mut rt, |s| {
        let row = s.session.project_ui.env.iter_mut().find(|row| row.key.text == "TOKEN").unwrap();
        row.key = TextEdit::new("TOKEN2");
        s.merge_loaded_secret("p-b", "TOKEN", "secret-a");
    });
    let rows: Vec<(String, String)> = rt
        .state
        .session.project_ui
        .env
        .iter()
        .map(|row| (row.key.text.clone(), row.value.text.clone()))
        .collect();
    assert_eq!(
        rows,
        vec![("TOKEN2".into(), "secret-a".into()), ("OTHER".into(), REDACTED.into())]
    );
}

#[test]
fn closing_a_dirty_draft_asks_and_leave_drops_the_edits() {
    let mut rt = desktop();
    edit(&mut rt, |s| s.open_project_settings(None, Some("symlinks")));
    tap(&mut rt, "add-dir");
    tap(&mut rt, "settings-back");
    assert!(rt.state.overlays.is_open(LEAVE), "the unsaved-changes confirm");
    assert!(rt.state.overlays.is_open(PROJECT));
    edit(&mut rt, |s| s.close(LEAVE));
    edit(&mut rt, |s| {
        s.close_top();
    });
    assert!(rt.state.overlays.is_open(LEAVE), "Escape (and the phone's Back) asks too");
    edit(&mut rt, |s| s.leave_project_settings());
    assert!(!rt.state.overlays.is_open(PROJECT));
    assert!(updates(&rt).is_empty());
    edit(&mut rt, |s| s.open_project_settings(None, Some("symlinks")));
    assert!(rt.state.session.project_ui.dirs.is_empty(), "the next open shows the saved list");
}

#[test]
fn discard_puts_the_saved_fields_back() {
    let mut rt = desktop();
    edit(&mut rt, |s| s.open_project_settings(Some("p-a"), None));
    edit(&mut rt, |s| s.session.project_ui.name = TextEdit::new("renamed"));
    tap(&mut rt, "discard");
    assert_eq!(rt.state.session.project_ui.name.text, "alpha");
    assert!(!present(&rt, "settings-footer"));
    tap(&mut rt, "settings-back");
    assert!(!rt.state.overlays.is_open(PROJECT), "a clean window closes at once");
}

#[test]
fn removing_a_variable_removes_exactly_that_row() {
    let mut rt = desktop();
    edit(&mut rt, |s| s.open_project_settings(Some("p-a"), Some("env-vars")));
    for key in ["A", "B", "C"] {
        tap(&mut rt, "add-env");
        let at = rt.state.session.project_ui.env.len() - 1;
        edit(&mut rt, move |s| s.session.project_ui.env[at].key = TextEdit::new(key));
    }
    let (x, y) = rt.find("env-1/remove").expect("B's remove button");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    frame(&mut rt);
    let keys: Vec<&str> = rt.state.session.project_ui.env.iter().map(|r| r.key.text.as_str()).collect();
    assert_eq!(keys, ["A", "C"]);
}

#[test]
fn an_env_import_merges_and_a_stale_read_is_dropped() {
    let mut rt = desktop();
    edit(&mut rt, |s| s.open_project_settings(Some("p-a"), Some("env-vars")));
    edit(&mut rt, |s| s.import_env());
    let first = rt.state.session.project_ui.import_request;
    edit(&mut rt, |s| s.import_env());
    let second = rt.state.session.project_ui.import_request;
    let tag = |request| (request, "p-a".to_owned(), "/w/alpha".to_owned());
    edit(&mut rt, |s| s.env_read(tag(first), Ok(json!({ "content": "OLD=1" }))));
    assert!(rt.state.session.project_ui.env.is_empty(), "the first read was overtaken");
    edit(&mut rt, |s| s.env_read(tag(second), Ok(json!({ "content": "A=1\nbad\nB=\"two\"" }))));
    let rows: Vec<(&str, &str)> = rt.state.session.project_ui.env.iter().map(|r| (r.key.text.as_str(), r.value.text.as_str())).collect();
    assert_eq!(rows, [("A", "1"), ("B", "two")]);
    assert_eq!(rt.state.session.project_ui.import_warning.as_deref(), Some("Imported 2 variables.\nSkipped 1 invalid line(s):\nLine 2: bad"));
    assert!(present(&rt, "import-warning"));
    assert!(present(&rt, "settings-footer"));
}

#[test]
fn an_import_with_no_root_says_so_without_a_read() {
    let mut rt = desktop();
    edit(&mut rt, |s| s.open_project_settings(Some("p-a"), Some("env-vars")));
    edit(&mut rt, |s| s.session.project_ui.path = TextEdit::new("  "));
    tap(&mut rt, "import-env");
    assert_eq!(rt.state.session.project_ui.import_error.as_deref(), Some("Project root is required to import .env."));
    assert!(present(&rt, "import-error"));
}

#[test]
fn sync_adds_only_the_new_existing_directories() {
    let mut rt = desktop();
    edit(&mut rt, |s| s.open_project_settings(Some("p-a"), Some("symlinks")));
    edit(&mut rt, |s| {
        s.add_symlink_dir();
        s.session.project_ui.dirs[0] = TextEdit::new("node_modules");
        s.add_symlink_dir();
    });
    let reply = json!([
        { "dirName": "node_modules", "exists": true },
        { "dirName": ".venv", "exists": true },
        { "dirName": "dist", "exists": false }
    ]);
    // A text field menu open on a row: the rebuilt list would move another row under it.
    let (x, y) = rt.find("dir-path-1").expect("the blank row");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    frame(&mut rt);
    assert!(ui::overlay::text_menu::is_open(), "the right-click opens the menu");
    edit(&mut rt, move |s| s.gitignore_parsed("p-a", super::GitignoreRead::Sync, Ok(reply)));
    let dirs: Vec<&str> = rt.state.session.project_ui.dirs.iter().map(|d| d.text.as_str()).collect();
    assert_eq!(dirs, ["node_modules", ".venv"], "the blank row goes, as React's merge drops it");
    assert!(!ui::overlay::text_menu::is_open(), "the rebuilt list closes the menu");
}

#[test]
fn a_removed_project_closes_its_window() {
    let mut rt = desktop();
    edit(&mut rt, |s| s.open_project_settings(Some("p-c"), None));
    edit(&mut rt, |s| s.session.project_ui.name = TextEdit::new("dirty"));
    edit(&mut rt, |s| {
        let kept = s.session.projects.store.projects.iter().filter(|p| p.id != "p-c").cloned().collect();
        s.projects_step(model::projects::Event::SetProjects(kept, None, None));
    });
    assert!(!rt.state.overlays.is_open(PROJECT));
    assert!(rt.state.toasts.visible().iter().any(|t| t.title == "Project was removed, settings closed."));
}

#[test]
fn the_phone_window_stacks_its_rows_and_titles_the_project() {
    let mut rt = runtime_at((390.0, 844.0));
    edit(&mut rt, |s| s.open_project_settings(Some("p-b"), None));
    assert!(present(&rt, "settings-phone-bar"));
    assert!(present(&rt, "settings-close"));
    let (_, name_y) = rt.find("project-name-row/control/project-name").expect("the name field");
    let (_, label_y) = rt.find("project-name-row/words").expect("the label");
    assert!(name_y > label_y + 10.0, "the field sits under its label: {label_y} {name_y}");
}


#[test]
fn a_switch_of_the_active_project_reloads_the_form_so_save_never_writes_one_into_another() {
    let mut rt = desktop();
    edit(&mut rt, |s| s.open_project_settings(None, None));
    edit(&mut rt, |s| s.session.project_ui.name = TextEdit::new("alpha renamed"));
    edit(&mut rt, |s| s.select_project("p-b"));
    assert_eq!(rt.state.session.project_ui.inited.as_deref(), Some("p-b"));
    assert_eq!(rt.state.session.project_ui.name.text, "beta", "the form follows the active project");
    assert!(!rt.state.project_dirty(), "alpha's edit is not carried over");
    edit(&mut rt, |s| s.session.project_ui.name = TextEdit::new("beta 2"));
    tap(&mut rt, "save");
    assert_eq!(updates(&rt), vec![json!({ "projectId": "p-b", "name": "beta 2" })]);
}

#[test]
fn save_goes_to_the_project_the_form_was_loaded_from() {
    let mut rt = desktop();
    edit(&mut rt, |s| s.open_project_settings(Some("p-c"), None));
    edit(&mut rt, |s| s.session.project_ui.name = TextEdit::new("gamma 2"));
    edit(&mut rt, |s| s.select_project("p-b"));
    edit(&mut rt, |s| s.save_project_settings());
    assert_eq!(updates(&rt), vec![json!({ "projectId": "p-c", "name": "gamma 2" })]);
}

/// The rect of the live element keyed `key`.
fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no element keyed {key}")).rect
}

#[test]
fn colour_swatches_take_a_44px_touch_target_on_the_phone_and_stay_24px_on_the_desktop() {
    let mut rt = runtime_at((390.0, 844.0));
    edit(&mut rt, |s| s.open_project_settings(Some("p-b"), None));
    let [x1, _, w, h] = rect(&rt, "swatch-red");
    assert_eq!((w, h), (44.0, 44.0), "the touch hit area");
    let [x2, ..] = rect(&rt, "swatch-orange");
    assert_eq!(x2 - x1, 44.0, "hit areas meet without overlapping, so the dots stand 20 px apart");
    tap(&mut rt, "swatch-orange");
    assert_eq!(rt.state.session.project_ui.color, "orange");

    let mut rt = desktop();
    edit(&mut rt, |s| s.open_project_settings(Some("p-b"), None));
    let [x1, _, w, h] = rect(&rt, "swatch-red");
    let [x2, ..] = rect(&rt, "swatch-orange");
    assert_eq!((w, h, x2 - x1), (24.0, 24.0, 32.0), "desktop keeps 24 px dots 8 px apart");
}

#[test]
fn on_the_phone_all_nine_swatches_fit_by_wrapping() {
    let mut rt = runtime_at((390.0, 844.0));
    edit(&mut rt, |s| s.open_project_settings(Some("p-b"), None));
    let [x1, y1, ..] = rect(&rt, "swatch-blue");
    let [x9, y9, w9, _] = rect(&rt, "swatch-gray");
    assert!(x9 + w9 <= 390.0, "the last swatch is on screen: {x9}");
    assert!(y9 > y1 && x9 <= x1 + 44.0 * 2.0, "it wrapped to a second line");
}

fn make_git_with_symlink_dirs(rt: &mut Runtime<State>, dirs: Vec<String>) {
    edit(rt, move |s| {
        let p = s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-a").expect("alpha");
        p.client.is_git_repo = Some(true);
        p.client.symlink_dirs = Some(dirs);
    });
}

#[test]
fn a_git_project_with_saved_symlink_dirs_opens_without_unsaved_changes() {
    let mut rt = desktop();
    make_git_with_symlink_dirs(&mut rt, vec!["node_modules".into()]);
    edit(&mut rt, |s| s.open_project_settings(Some("p-a"), Some("symlinks")));
    let dirs: Vec<&str> = rt.state.session.project_ui.dirs.iter().map(|d| d.text.as_str()).collect();
    assert_eq!(dirs, ["node_modules"]);
    assert!(!rt.state.project_dirty(), "the saved list is the baseline");
    assert!(!present(&rt, "settings-footer"), "no unsaved bar on open");
}

#[test]
fn the_gitignore_autofill_lists_found_dirs_and_marks_the_form_changed() {
    let mut rt = desktop();
    make_git_with_symlink_dirs(&mut rt, Vec::new());
    edit(&mut rt, |s| s.open_project_settings(Some("p-a"), Some("symlinks")));
    assert!(rt.state.session.project_ui.dirs.is_empty());
    edit(&mut rt, |s| {
        s.gitignore_parsed(
            "p-a",
            super::GitignoreRead::AutoFill,
            Ok(json!([
                { "dirName": "node_modules", "exists": true },
                { "dirName": "dist", "exists": false }
            ])),
        );
    });
    let dirs: Vec<&str> = rt.state.session.project_ui.dirs.iter().map(|d| d.text.as_str()).collect();
    assert_eq!(dirs, ["node_modules"], "only the directories that exist");
    assert!(rt.state.project_dirty(), "React's D5 prefill asks to be saved");
    assert!(present(&rt, "settings-footer"));
}

/// Gives beta a custom icon, so the Icon field shows Change… and Reset to default.
fn give_beta_a_custom_icon(rt: &mut Runtime<State>) {
    edit(rt, |s| {
        let beta = s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-b").unwrap();
        beta.client.icon = Some(json!({ "dataUri": "data:image/png;base64,QQ==", "mime": "image/png", "source": "custom" }));
    });
}

#[test]
fn reset_to_default_stays_inside_the_card_at_1280px() {
    let mut rt = desktop();
    give_beta_a_custom_icon(&mut rt);
    edit(&mut rt, |s| s.open_project_settings(Some("p-b"), None));
    let [cx, _, cw, _] = rect(&rt, "project-card");
    let [fx, _, fw, _] = rect(&rt, "project-icon-field");
    let [rx, ry, rw, _] = rect(&rt, "project-icon-reset");
    let [_, uy, ..] = rect(&rt, "project-icon-upload");
    assert!(rx + rw <= cx + cw, "Reset to default ({rx}+{rw}) ends inside the card ({cx}+{cw})");
    assert!(rx + rw <= fx + fw, "the field grows to hold it: reset {rx}+{rw}, field {fx}+{fw}");
    assert!(fw >= 240.0, "the field keeps the 240 px of the fields above: {fw}");
    assert_eq!(ry, uy, "with room, Reset stays on Change…'s line");
}

#[test]
fn the_icon_buttons_wrap_on_the_phone_instead_of_running_off_screen() {
    let mut rt = runtime_at((320.0, 700.0));
    give_beta_a_custom_icon(&mut rt);
    edit(&mut rt, |s| s.open_project_settings(Some("p-b"), None));
    let [cx, _, cw, _] = rect(&rt, "project-card");
    let [rx, ry, rw, _] = rect(&rt, "project-icon-reset");
    let [_, uy, ..] = rect(&rt, "project-icon-upload");
    assert!(rx + rw <= cx + cw, "Reset to default ({rx}+{rw}) ends inside the card ({cx}+{cw})");
    assert!(ry > uy, "Reset to default wrapped under Change…: {ry} vs {uy}");
}
