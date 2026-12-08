use client::ws::{Command, Output};
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType, WsWatchName};

use crate::State;
use crate::rail::{DELETE_PROJECT, PROJECT_MENU};
use crate::tests::{connected, present, read_reply, runtime_with, tap};

fn project(id: &str, name: &str, archived: bool) -> Value {
    json!({
        "id": id,
        "name": name,
        "color": "blue",
        "path": format!("/w/{name}"),
        "isArchived": archived,
        "isDefault": id == "p-a"
    })
}

fn registry(projects: Vec<Value>) -> Output {
    Output::WatchState {
        watch: WsWatchName::Projects,
        scope: String::new(),
        state: json!({ "projects": projects, "defaultProjectId": "p-a" }),
    }
}

fn desktop_with(projects: Vec<Value>) -> Runtime<State> {
    let mut s = connected();
    for call in 1..=5 {
        s.apply(read_reply(call, Value::Null));
    }
    s.apply(registry(projects));
    s.apply(Output::Reply {
        call: 6,
        result: Ok(Some(json!([]))),
    });
    runtime_with(s, (1280.0, 800.0))
}

fn archived_desktop() -> Runtime<State> {
    desktop_with(vec![
        project("p-a", "alpha", false),
        project("p-x", "old", true),
    ])
}

fn secondary(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.016);
    rt.frame(0.032);
}

fn calls(rt: &Runtime<State>, kind: WsRequestType) -> Vec<Value> {
    rt.state
        .sync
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

fn answer_last(rt: &mut Runtime<State>, result: Result<Option<Value>, WsError>) {
    let call = rt.state.sync.last_call();
    rt.update_if(move |s, _| {
        s.apply(Output::Reply {
            call,
            result: result.clone(),
        });
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);
}

fn text_shown(rt: &Runtime<State>, text: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(text))
}

#[test]
fn the_empty_guidance_waits_for_the_projects_load() {
    let rt = runtime_with(crate::tests::connected(), (1280.0, 800.0));
    assert!(!present(&rt, "rail-empty-projects"));
}

#[test]
fn the_empty_rail_guides_the_first_project() {
    let rt = desktop_with(vec![]);
    assert!(present(&rt, "rail-empty-projects"));
    assert!(text_shown(&rt, "No projects yet"));
    assert!(text_shown(&rt, "Create your first project to get started"));
    assert!(!present(&rt, "rail-archived-toggle"));
}

#[test]
fn the_archived_section_opens_and_its_row_selects_the_project() {
    let mut rt = archived_desktop();
    assert!(present(&rt, "rail-archived-toggle"));
    assert!(text_shown(&rt, "Archived (1)"));
    assert!(
        !present(&rt, "archived-project-item-p-x"),
        "the rows start closed"
    );

    tap(&mut rt, "rail-archived-toggle");
    assert!(rt.state.rail.show_archived);
    assert!(present(&rt, "archived-project-item-p-x"));
    tap(&mut rt, "archived-project-item-p-x");
    assert_eq!(
        rt.state.active_project().map(|p| p.id.as_str()),
        Some("p-x")
    );

    tap(&mut rt, "rail-archived-toggle");
    assert!(!rt.state.rail.show_archived);
    assert!(!present(&rt, "archived-project-item-p-x"));
}

#[test]
fn the_collapsed_rail_hides_the_archived_section_and_empty_guidance() {
    let mut rt = archived_desktop();
    rt.state.layout.record.rail_expanded = false;
    rt.invalidate();
    rt.frame(0.016);
    rt.frame(0.032);
    assert!(!present(&rt, "rail-archived-toggle"));

    let mut rt = desktop_with(vec![]);
    rt.state.layout.record.rail_expanded = false;
    rt.invalidate();
    rt.frame(0.016);
    rt.frame(0.032);
    assert!(!present(&rt, "rail-empty-projects"));
}

#[test]
fn the_archived_menu_restores_with_is_archived_false_and_reports_a_refusal() {
    let mut rt = archived_desktop();
    tap(&mut rt, "rail-archived-toggle");
    secondary(&mut rt, "archived-project-item-p-x");
    assert_eq!(rt.state.overlays.top(), Some(PROJECT_MENU));
    assert!(present(&rt, "project-menu-item0"));
    assert!(present(&rt, "project-menu-item1"));
    assert!(
        !present(&rt, "project-menu-item2"),
        "Restore and Delete are the whole menu"
    );

    tap(&mut rt, "project-menu-item0");
    assert!(!rt.state.overlays.is_open(PROJECT_MENU));
    assert_eq!(
        calls(&rt, WsRequestType::UpdateProject),
        [json!({ "projectId": "p-x", "isArchived": false })]
    );
    answer_last(
        &mut rt,
        Err(WsError {
            code: "project_busy".into(),
            message: "terminals are open".into(),
            details: None,
        }),
    );
    assert_eq!(rt.state.toasts.visible().len(), 1);
    let toast = &rt.state.toasts.visible()[0];
    assert_eq!(toast.kind, ui::overlay::toast::ToastKind::Error);
    assert_eq!(
        toast.title,
        "Could not restore the project: terminals are open"
    );
    assert!(
        !rt.state.overlays.is_open(crate::project_busy::PROJECT_BUSY),
        "restore has no busy cascade"
    );
}

#[test]
fn the_archived_menu_deletes_through_the_existing_confirm() {
    let mut rt = archived_desktop();
    tap(&mut rt, "rail-archived-toggle");
    secondary(&mut rt, "archived-project-item-p-x");
    tap(&mut rt, "project-menu-item1");
    assert_eq!(rt.state.overlays.top(), Some(DELETE_PROJECT));
    tap(&mut rt, "confirm");
    assert_eq!(
        calls(&rt, WsRequestType::RemoveProject),
        [json!({ "projectId": "p-x" })]
    );
}
