use client::ws::Command;
use model::new_project::Call;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::new_project::{PICKER, PickFor};
use crate::rail::NEW_PROJECT;
use crate::tests::{present, runtime_at, tap};

fn opened(size: (f32, f32)) -> Runtime<State> {
    let mut rt = runtime_at(size);
    rt.state.overlays.open(NEW_PROJECT);
    settle(&mut rt);
    rt
}

thread_local!(static CLOCK: std::cell::Cell<f64> = const { std::cell::Cell::new(1.0) });

/// The next frame's time: later each call, so the modal's layout animations finish.
fn later() -> f64 {
    CLOCK.with(|c| {
        c.set(c.get() + 0.5);
        c.get()
    })
}

/// The app's poll step for the form, then a redraw with what changed.
fn settle(rt: &mut Runtime<State>) {
    rt.frame(later());
    rt.state.new_project_tick();
    rt.invalidate();
    rt.frame(later());
    rt.frame(later());
}

fn typed(rt: &mut Runtime<State>, text: &str) {
    for ch in text.chars() {
        rt.key(KeyEvent { key: Key::Text(ch.to_string()), mods: Mods::default() });
    }
    settle(rt);
}

fn calls(rt: &Runtime<State>, kind: WsRequestType) -> Vec<Value> {
    rt.state
        .session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: k, payload, .. } if *k == kind => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

fn height(rt: &Runtime<State>, key: &str) -> f32 {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no {key}")).rect[3].round()
}

/// The call the only run waits on.
fn waiting(rt: &Runtime<State>) -> Option<Call> {
    rt.state.new_project.runs.first().and_then(|r| r.waiting.clone())
}

#[test]
fn a_run_made_before_the_link_holds_its_call_until_one_exists() {
    let mut rt = opened((1280.0, 800.0));
    typed(&mut rt, "/w/late");
    tap(&mut rt, "create");
    assert!(rt.state.new_project.runs[0].held.is_some(), "no link: the mkdir is held, not dropped");
    rt.state.new_project_flush();
    assert!(rt.state.new_project.runs[0].held.is_some(), "still no link");
}

fn answer(rt: &mut Runtime<State>, value: Result<Value, &str>) {
    let id = rt.state.new_project.runs[0].id;
    rt.state.answer_run(id, value.map_err(str::to_owned));
    settle(rt);
}

#[test]
fn the_folder_names_the_project_and_create_runs_then_registers() {
    let mut rt = opened((1280.0, 800.0));
    typed(&mut rt, "/w/omega/");
    assert_eq!(rt.state.rail.project_name.text, "omega");
    tap(&mut rt, "create");
    assert!(!rt.state.overlays.is_open(NEW_PROJECT));
    assert_eq!(waiting(&rt), Some(Call::Post("/fs/mkdir", json!({ "path": "/w/omega/" }))));
    assert!(calls(&rt, WsRequestType::AddProject).is_empty(), "registered only once the folder exists");
    answer(&mut rt, Ok(Value::Null));
    let added = calls(&rt, WsRequestType::AddProject);
    assert_eq!(added.len(), 1);
    assert_eq!((&added[0]["name"], &added[0]["path"], &added[0]["color"]), (&json!("omega"), &json!("/w/omega/"), &json!("blue")));
    let id = added[0]["id"].as_str().unwrap().to_owned();
    assert!(rt.state.new_project_registered(&id, Ok(())));
    assert_eq!(waiting(&rt), Some(Call::Get("/fs/ls?path=%2Fw%2Fomega%2F%2F.git".into())));
    answer(&mut rt, Ok(json!([])));
    assert!(rt.state.new_project.runs.is_empty());
    assert!(rt.state.toasts.visible().iter().any(|t| t.title == "Empty Project template scaffolded successfully!"));
}

#[test]
fn a_typed_name_wins_until_the_folder_changes_and_names_warn() {
    let mut rt = opened((1280.0, 800.0));
    typed(&mut rt, "/w/app");
    tap(&mut rt, "project-name");
    rt.state.rail.project_name = rune::TextEdit::new("alpha");
    settle(&mut rt);
    assert!(present(&rt, "name-warning"), "alpha is an existing project");
    rt.state.rail.project_name = rune::TextEdit::new("demodemo");
    settle(&mut rt);
    assert!(present(&rt, "name-warning"));
    rt.state.rail.project_name = rune::TextEdit::new("mine");
    settle(&mut rt);
    assert!(!present(&rt, "name-warning"));
    rt.state.rail.project_path = rune::TextEdit::new("/w/other");
    settle(&mut rt);
    assert_eq!(rt.state.rail.project_name.text, "other");
    rt.state.rail.project_path = rune::TextEdit::new("/");
    settle(&mut rt);
    assert_eq!(rt.state.rail.project_name.text, "", "a root names nothing");
}

#[test]
fn advanced_options_scaffold_a_template_with_git_and_its_env_vars() {
    let mut rt = opened((1280.0, 800.0));
    typed(&mut rt, "/w/web");
    assert!(!present(&rt, "advanced-options"));
    tap(&mut rt, "advanced");
    assert!(present(&rt, "advanced-options"));
    assert!(!present(&rt, "init-git"), "only an empty folder offers git init");
    rt.state.folder_emptiness("/w/web".into(), Ok(json!([])));
    settle(&mut rt);
    tap(&mut rt, "init-git");
    assert!(rt.state.new_project.init_git);
    rt.state.pick_template(1);
    rt.state.rail.project_colour = Some("green");
    settle(&mut rt);
    assert!(present(&rt, "template-env"), "the Node template lists its env vars");
    tap(&mut rt, "create");
    let toast = rt.state.toasts.visible().iter().any(|t| t.title == "Initializing git and scaffolding Node.js Project...");
    assert!(toast);
    answer(&mut rt, Ok(Value::Null));
    assert_eq!(waiting(&rt), Some(Call::Get("/fs/ls?path=%2Fw%2Fweb".into())));
    answer(&mut rt, Ok(json!([])));
    assert_eq!(waiting(&rt), Some(Call::Post("/git/init", json!({ "cwd": "/w/web" }))));
    answer(&mut rt, Ok(Value::Null));
    for _ in 0..6 {
        assert!(matches!(waiting(&rt), Some(Call::Post(_, _))));
        answer(&mut rt, Ok(Value::Null));
    }
    let added = calls(&rt, WsRequestType::AddProject);
    assert_eq!(added[0]["color"], "green");
    let id = added[0]["id"].as_str().unwrap().to_owned();
    let known = rt.state.session.projects.prefs.known.iter().find(|(p, _)| *p == id).map(|(_, f)| f.clone()).expect("remembered before the reply");
    assert_eq!(known.default_shell.as_deref(), Some(if cfg!(windows) { "powershell" } else { "bash" }));
    assert_eq!(known.env_vars.as_ref().map(Vec::len), Some(2));
    assert!(rt.state.new_project_registered(&id, Ok(())));
    assert!(rt.state.new_project.runs.is_empty(), "git init done: no probe");
    assert!(rt.state.toasts.visible().iter().any(|t| t.title == "Git repository initialized and Node.js Project template scaffolded successfully!"));
}

#[test]
fn a_failed_step_says_setup_failed_and_registers_nothing() {
    let mut rt = opened((1280.0, 800.0));
    typed(&mut rt, "/root/x");
    tap(&mut rt, "create");
    answer(&mut rt, Err("Path is outside the allowed roots"));
    assert!(rt.state.new_project.runs.is_empty());
    assert!(calls(&rt, WsRequestType::AddProject).is_empty());
    assert!(rt.state.toasts.visible().iter().any(|t| t.title == "Setup failed: Path is outside the allowed roots"));
}

fn listed(rt: &mut Runtime<State>, path: &str, entries: Value) {
    let session = rt.state.new_project.picker.session;
    rt.state.folder_picker_listed(session, path, Ok(entries));
    settle(rt);
}

#[test]
fn the_picker_browses_the_server_and_fills_the_root() {
    let mut rt = opened((1280.0, 800.0));
    rt.state.session.composer.selector.acp_catalog = Some(json!({ "host": { "os": "linux" } }));
    rt.state.open_picker(PickFor::NewProject);
    settle(&mut rt);
    assert_eq!(rt.state.overlays.top(), Some(PICKER));
    assert_eq!(rt.state.new_project.picker.current, "/");
    listed(&mut rt, "/", json!([
        { "name": "srv", "path": "/srv", "type": "directory" },
        { "name": "notes.txt", "path": "/notes.txt", "type": "file" },
    ]));
    assert!(present(&rt, "picker-entry0") && !present(&rt, "picker-entry1"), "folders only");
    tap(&mut rt, "picker-entry0");
    assert_eq!(rt.state.new_project.picker.current, "/srv");
    listed(&mut rt, "/srv", json!([]));
    assert!(present(&rt, "picker-empty"));
    tap(&mut rt, "picker-up");
    assert_eq!(rt.state.new_project.picker.current, "/");
    listed(&mut rt, "/", json!([{ "name": "srv", "path": "/srv", "type": "directory" }]));
    tap(&mut rt, "picker-entry0");
    listed(&mut rt, "/srv", json!([{ "name": "site", "path": "/srv/site", "type": "directory" }]));
    tap(&mut rt, "picker-select");
    settle(&mut rt);
    assert!(!rt.state.overlays.is_open(PICKER));
    assert!(rt.state.overlays.is_open(NEW_PROJECT));
    assert_eq!(rt.state.rail.project_path.text, "/srv");
    assert_eq!(rt.state.rail.project_name.text, "srv");
}

#[test]
fn escape_closes_the_picker_before_the_modal_and_a_late_listing_is_dropped() {
    let mut rt = opened((1280.0, 800.0));
    rt.state.session.composer.selector.acp_catalog = Some(json!({ "host": { "os": "windows" } }));
    rt.state.open_picker(PickFor::NewProject);
    assert_eq!(rt.state.new_project.picker.current, "C:\\");
    let stale = rt.state.new_project.picker.session;
    assert!(rt.update_if(|s, _| s.close_top()));
    assert!(rt.state.overlays.is_open(NEW_PROJECT));
    rt.state.folder_picker_listed(stale, "C:\\", Ok(json!([{ "name": "Users", "path": "C:\\Users", "type": "directory" }])));
    assert!(rt.state.new_project.picker.entries.is_empty());
}

#[test]
fn the_picker_waits_for_the_catalog_then_falls_back() {
    let mut rt = opened((1280.0, 800.0));
    rt.state.overlays.open(PICKER);
    rt.state.new_project.picker.awaiting_root = true;
    rt.state.new_project.catalog_deadline = Some(10.0);
    assert_eq!(rt.state.folder_picker_tick(9.0), Some(10.0));
    assert_eq!(rt.state.folder_picker_tick(10.5), None);
    let root = if cfg!(windows) { "C:\\" } else { "/" };
    assert_eq!(rt.state.new_project.picker.current, root);
    assert!(!rt.state.new_project.picker.awaiting_root);
}

#[test]
fn project_settings_browse_fills_its_root_directory() {
    let mut rt = runtime_at((1280.0, 800.0));
    rt.state.overlays.open(crate::project_settings::PROJECT);
    rt.state.session.composer.selector.acp_catalog = Some(json!({ "host": { "os": "linux" } }));
    rt.state.open_picker(PickFor::ProjectSettings);
    listed(&mut rt, "/", json!([{ "name": "w", "path": "/w", "type": "directory" }]));
    tap(&mut rt, "picker-entry0");
    listed(&mut rt, "/w", json!([]));
    rt.state.folder_picker_select();
    assert_eq!(rt.state.session.project_ui.path.text, "/w");
}

#[test]
fn the_phone_form_has_44_point_fields_and_buttons() {
    let mut rt = opened((390.0, 844.0));
    assert_eq!(height(&rt, "project-path"), 44.0);
    assert_eq!(height(&rt, "browse"), 44.0);
    assert_eq!(height(&rt, "create"), 44.0);
    assert_eq!(height(&rt, "advanced"), 44.0);
    rt.state.session.composer.selector.acp_catalog = Some(json!({ "host": { "os": "linux" } }));
    rt.state.open_picker(PickFor::NewProject);
    listed(&mut rt, "/", json!([{ "name": "srv", "path": "/srv", "type": "directory" }]));
    assert_eq!(height(&rt, "picker-entry0"), 44.0);
    assert_eq!(height(&rt, "picker-up"), 44.0);
    assert_eq!(height(&rt, "picker-select"), 44.0);
}


#[test]
fn a_server_switch_fails_the_runs_and_listing_the_old_server_owed() {
    let mut rt = opened((1280.0, 800.0));
    typed(&mut rt, "/w/one");
    tap(&mut rt, "create");
    // The test has no link, so pretend the mkdir went out to the old server.
    rt.state.new_project.runs[0].held = None;
    rt.state.overlays.open(NEW_PROJECT);
    settle(&mut rt);
    typed(&mut rt, "/w/two");
    tap(&mut rt, "create");
    assert!(rt.state.new_project.runs[1].held.is_some(), "this one never left");
    // A listing out to the old server (with no link the picker would fail it at once).
    rt.state.overlays.open(PICKER);
    rt.state.new_project.picker.load("/srv");

    rt.state.new_project_link_replaced();
    settle(&mut rt);
    assert_eq!(rt.state.new_project.runs.len(), 1, "the in-flight run failed");
    assert!(rt.state.new_project.runs[0].held.is_some(), "the held run goes to the new server");
    assert!(rt.state.toasts.visible().iter().any(|t| t.title == "Setup failed: The server connection changed"));
    let picker = &rt.state.new_project.picker;
    assert!(!picker.loading, "the listing stops waiting");
    assert_eq!(picker.error.as_deref(), Some("The server connection changed"));
}

#[test]
fn the_browser_platform_names_windows_as_navigator_platform_does() {
    assert!(crate::new_project::is_windows_platform("Win32"));
    assert!(!crate::new_project::is_windows_platform("MacIntel"));
    assert!(!crate::new_project::is_windows_platform("Linux x86_64"));
    assert_eq!(crate::new_project::client_windows(), cfg!(windows), "the desktop build uses its own OS");
}

/// #2788 item 1b: the advanced options use the same sentence case as React's NewProjectModal.
#[test]
fn the_advanced_options_captions_are_sentence_case() {
    let mut rt = opened((1280.0, 800.0));
    tap(&mut rt, "advanced");
    let labels: Vec<String> = rt.elements().iter().filter_map(|e| e.text.clone()).collect();
    assert!(labels.iter().any(|t| t == "Project template"), "{labels:?}");
    assert!(labels.iter().any(|t| t == "Default terminal"), "{labels:?}");
}

/// A project with no name or no folder cannot be found again. Spaces alone are neither.
#[test]
fn create_needs_a_name_and_a_folder_and_trims_both() {
    for (path, name) in [("", ""), ("   ", "Site"), ("/w/site", ""), ("/w/site", "   ")] {
        let mut rt = opened((1280.0, 800.0));
        rt.state.rail.project_path = rune::TextEdit::new(path);
        settle(&mut rt);
        rt.state.rail.project_name = rune::TextEdit::new(name);
        settle(&mut rt);
        let create = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("create") && !e.exiting).expect("Create");
        assert!(create.disabled, "Create is off for {path:?} and {name:?}");
        tap(&mut rt, "create");
        rt.update(|_, tx| tx.focus("project-name", false));
        rt.frame(later());
        rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
        settle(&mut rt);
        assert!(rt.state.new_project.runs.is_empty(), "nothing is created for {path:?} and {name:?}");
        assert!(rt.state.overlays.is_open(NEW_PROJECT), "the form stays open for {path:?} and {name:?}");
    }
    let mut rt = opened((1280.0, 800.0));
    rt.state.rail.project_path = rune::TextEdit::new("  /w/site ");
    settle(&mut rt);
    rt.state.rail.project_name = rune::TextEdit::new("  My site ");
    settle(&mut rt);
    tap(&mut rt, "create");
    assert_eq!(waiting(&rt), Some(Call::Post("/fs/mkdir", json!({ "path": "/w/site" }))));
    answer(&mut rt, Ok(Value::Null));
    let added = calls(&rt, WsRequestType::AddProject);
    assert_eq!((&added[0]["name"], &added[0]["path"]), (&json!("My site"), &json!("/w/site")));
}
