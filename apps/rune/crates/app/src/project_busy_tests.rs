use client::ws::{Command, Output};
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{ProjectBusyDetails, WsError, WsRequestType};

use super::PROJECT_BUSY;
use crate::State;
use crate::tests::{loaded, present, runtime_with, tap};

fn desktop() -> Runtime<State> {
    runtime_with(loaded(), (1280.0, 800.0))
}

fn frame(rt: &mut Runtime<State>) {
    rt.frame(0.016);
    rt.frame(0.032);
}

fn last_payload(rt: &Runtime<State>, kind: WsRequestType) -> Option<Value> {
    rt.state.sync.sent.iter().rev().find_map(|c| match c {
        Command::Call {
            kind: k, payload, ..
        } if *k == kind => Some(payload.clone()),
        _ => None,
    })
}

fn busy(sessions: usize, terminals: usize) -> WsError {
    WsError {
        code: "project_busy".into(),
        message: "project has live sessions or terminals".into(),
        details: Some(ProjectBusyDetails {
            sessions: (0..sessions).map(|i| format!("s{i}")).collect(),
            terminals: (0..terminals).map(|i| format!("t{i}")).collect(),
        }),
    }
}

fn answer(rt: &mut Runtime<State>, result: Result<Option<Value>, WsError>) {
    let call = rt.state.sync.last_call();
    rt.update_if(move |s, _| {
        s.apply(Output::Reply {
            call,
            result: result.clone(),
        });
        true
    });
    frame(rt);
}

#[test]
fn a_busy_delete_asks_then_resends_with_cascade() {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        s.delete_project("p-b");
        true
    });
    frame(&mut rt);
    assert_eq!(
        last_payload(&rt, WsRequestType::RemoveProject),
        Some(json!({ "projectId": "p-b" }))
    );
    answer(&mut rt, Err(busy(2, 1)));
    assert!(rt.state.overlays.is_open(PROJECT_BUSY));
    assert!(present(&rt, "confirm"), "the dialog's confirm is on screen");
    let request = rt
        .state
        .busy
        .requests
        .front()
        .cloned()
        .expect("a waiting request");
    assert_eq!((request.sessions, request.terminals), (2, 1));
    assert_eq!(request.project_name, "beta");

    tap(&mut rt, "confirm");
    assert!(rt.state.busy.resending);
    assert_eq!(
        last_payload(&rt, WsRequestType::RemoveProject),
        Some(json!({ "projectId": "p-b", "cascade": true }))
    );
    answer(&mut rt, Ok(None));
    assert!(rt.state.busy.requests.is_empty());
    assert!(!rt.state.busy.resending);
    assert!(!rt.state.overlays.is_open(PROJECT_BUSY));
}

#[test]
fn keep_project_drops_the_request_and_sends_nothing() {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        s.archive_project("p-c");
        true
    });
    frame(&mut rt);
    assert_eq!(
        last_payload(&rt, WsRequestType::UpdateProject),
        Some(json!({ "projectId": "p-c", "isArchived": true }))
    );
    answer(&mut rt, Err(busy(0, 1)));
    let sent = rt.state.sync.sent.len();
    tap(&mut rt, "cancel");
    assert!(rt.state.busy.requests.is_empty());
    assert!(!rt.state.overlays.is_open(PROJECT_BUSY));
    assert_eq!(rt.state.sync.sent.len(), sent, "Keep project sends nothing");
}

#[test]
fn another_refusal_toasts_and_a_resend_refused_again_asks_again() {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        s.delete_project("p-b");
        true
    });
    frame(&mut rt);
    answer(
        &mut rt,
        Err(WsError {
            code: "internal".into(),
            message: "disk full".into(),
            details: None,
        }),
    );
    assert!(rt.state.busy.requests.is_empty());
    assert_eq!(rt.state.toasts.visible().len(), 1);

    rt.update_if(|s, _| {
        s.delete_project("p-b");
        true
    });
    frame(&mut rt);
    answer(&mut rt, Err(busy(1, 0)));
    rt.update_if(|s, _| {
        s.confirm_project_busy();
        true
    });
    answer(&mut rt, Err(busy(1, 0)));
    assert_eq!(
        rt.state.busy.requests.len(),
        1,
        "a fresh request for the same project"
    );
    assert!(!rt.state.busy.resending);
}

#[test]
fn moving_a_busy_projects_folder_asks_first() {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        s.projects_step(model::projects::Event::UpdateProject(
            "p-a".into(),
            model::projects::ProjectUpdates {
                path: Some("/w/moved".into()),
                ..Default::default()
            },
        ));
        true
    });
    frame(&mut rt);
    let payload =
        last_payload(&rt, WsRequestType::UpdateProject).expect("the move went to the host");
    assert_eq!(payload["path"], json!("/w/moved"));
    answer(&mut rt, Err(busy(1, 0)));
    let request = rt
        .state
        .busy
        .requests
        .front()
        .cloned()
        .expect("a waiting request");
    assert_eq!(request.command.kind, model::working_copies::BusyKind::Move);
}

#[test]
fn make_default_sets_the_host_default_once() {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        s.set_default_project("p-b");
        s.set_default_project("p-c");
        true
    });
    frame(&mut rt);
    let sent: Vec<_> = rt
        .state
        .sync
        .sent
        .iter()
        .filter(|c| {
            matches!(
                c,
                Command::Call {
                    kind: WsRequestType::SetDefaultProject,
                    ..
                }
            )
        })
        .collect();
    assert_eq!(sent.len(), 1, "one at a time");
    assert_eq!(
        last_payload(&rt, WsRequestType::SetDefaultProject),
        Some(json!({ "projectId": "p-b" }))
    );
    answer(&mut rt, Ok(None));
    assert!(rt.state.sync.defaulting.is_none());
    assert_eq!(rt.state.toasts.visible().len(), 1);
}

#[test]
fn back_on_the_busy_dialog_keeps_the_project() {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        s.delete_project("p-b");
        true
    });
    frame(&mut rt);
    answer(&mut rt, Err(busy(1, 0)));
    let sent = rt.state.sync.sent.len();
    rt.update_if(|s, _| s.close_top());
    frame(&mut rt);
    assert!(rt.state.busy.requests.is_empty());
    assert!(!rt.state.overlays.is_open(PROJECT_BUSY));
    assert!(!present(&rt, "confirm"));
    assert_eq!(rt.state.sync.sent.len(), sent);
}

#[test]
fn a_resends_reply_drops_only_the_request_it_answered() {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        s.delete_project("p-b");
        true
    });
    frame(&mut rt);
    answer(&mut rt, Err(busy(1, 0)));
    rt.update_if(|s, _| {
        s.confirm_project_busy();
        true
    });
    let resend = rt.state.sync.last_call();
    // While the cascade delete runs, an archive of the same project is refused too.
    rt.update_if(|s, _| {
        s.archive_project("p-b");
        true
    });
    frame(&mut rt);
    answer(&mut rt, Err(busy(1, 0)));
    rt.update_if(move |s, _| {
        s.apply(Output::Reply {
            call: resend,
            result: Ok(None),
        });
        true
    });
    frame(&mut rt);
    let kinds: Vec<_> = rt
        .state
        .busy
        .requests
        .iter()
        .map(|r| r.command.kind)
        .collect();
    assert_eq!(
        kinds,
        [model::working_copies::BusyKind::Archive],
        "the newer refusal still waits"
    );
    assert!(rt.state.overlays.is_open(PROJECT_BUSY));
}

#[test]
fn the_busy_dialog_draws_only_while_its_overlay_is_open() {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        s.delete_project("p-b");
        true
    });
    frame(&mut rt);
    answer(&mut rt, Err(busy(1, 0)));
    assert!(present(&rt, "confirm"));
    rt.update_if(|s, _| {
        s.overlays.close(PROJECT_BUSY);
        true
    });
    frame(&mut rt);
    assert!(!rt.state.busy.requests.is_empty());
    assert!(
        !present(&rt, "confirm"),
        "a request alone does not draw the dialog"
    );
}
