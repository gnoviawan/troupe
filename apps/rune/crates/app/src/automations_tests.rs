//! The automations driver and its screens, against the fixture automation.

use serde_json::{Value, json};

use crate::State;
use crate::automations::*;
use crate::tests::{connected, projects_frame, read_reply};

fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../../../src/shared/types/__fixtures__/automation.json"
    ))
    .expect("automation.json")
}

/// A live state on project alpha with its Automations tab open and nothing yet answered.
pub(crate) fn on_alpha() -> State {
    let mut s = connected();
    s.apply(read_reply(2, Value::Null));
    s.apply(read_reply(3, Value::Null));
    s.apply(projects_frame());
    for call in 4..=10 {
        s.apply(read_reply(call, Value::Null));
    }
    s.open_automations();
    s.now = 1.0;
    s.automations_tick(1.0);
    s
}

fn automation(id: &str, name: &str) -> Value {
    let mut a = fixture()["automation"].clone();
    a["id"] = json!(id);
    a["name"] = json!(name);
    a
}

fn detail(a: &Value) -> Value {
    json!({ "automation": a, "issues": [], "policy": fixture()["run_policy"] })
}

/// Answers every call in flight with `answer(method, path)`, until none is left.
pub(crate) fn answer_all(s: &mut State, answer: &dyn Fn(&str, &str) -> Value) -> Vec<String> {
    let mut seen = Vec::new();
    for _ in 0..8 {
        let calls = std::mem::take(&mut s.session.automations.unsent);
        if calls.is_empty() {
            break;
        }
        for (tag, request) in calls {
            let method = request.method.as_str();
            seen.push(format!("{method} {}", request.path));
            s.automation_replied(tag, Ok(answer(method, &request.path)));
        }
        s.automations_tick(s.now);
    }
    seen
}

pub(crate) fn host(method: &str, path: &str) -> Value {
    let a = automation("a1", "Digest");
    match (method, path) {
        ("GET", p) if p.starts_with("/api/automations?project_id=") => {
            json!([a, automation("a2", "Second")])
        }
        ("GET", "/api/automations/a1") => detail(&a),
        ("GET", "/api/automations/a2") => detail(&automation("a2", "Second")),
        ("GET", p) if p.ends_with("/runs?limit=25") => fixture()["runs"].clone(),
        ("GET", p) if p.ends_with("/steps") => fixture()["steps"].clone(),
        ("POST", "/api/automations/a1/run") => fixture()["runs"][1].clone(),
        _ => Value::Null,
    }
}

#[test]
fn the_tab_reads_the_list_then_the_first_automation_and_its_runs() {
    let mut s = on_alpha();
    let calls = answer_all(&mut s, &host);
    assert_eq!(calls[0], "GET /api/automations?project_id=p-a");
    assert!(
        calls.contains(&"GET /api/automations/a1".to_owned()),
        "{calls:?}"
    );
    assert!(
        calls.contains(&"GET /api/automations/a1/runs?limit=25".to_owned()),
        "{calls:?}"
    );
    assert_eq!(s.session.automations.selected(), Some("a1"));
    assert_eq!(
        s.session.automations
            .detail
            .of("a1")
            .map(|d| d.automation.name.as_str()),
        Some("Digest")
    );
    assert_eq!(s.session.automations.runs.of("a1").map(Vec::len), Some(3));
}

#[test]
fn picking_another_automation_reads_its_detail() {
    let mut s = on_alpha();
    answer_all(&mut s, &host);
    s.automation_select(Some("a2".into()));
    s.automations_tick(2.0);
    let calls = answer_all(&mut s, &host);
    assert!(
        calls.contains(&"GET /api/automations/a2".to_owned()),
        "{calls:?}"
    );
    assert_eq!(
        s.session.automations
            .detail
            .of("a2")
            .map(|d| d.automation.name.as_str()),
        Some("Second")
    );
}

#[test]
fn delete_asks_first_and_only_the_confirm_deletes() {
    let mut s = on_alpha();
    answer_all(&mut s, &host);
    s.automation_ask_delete();
    assert!(s.overlays.is_open(DELETE_CONFIRM));
    assert!(
        s.session.automations.unsent.is_empty(),
        "nothing is deleted before the confirm"
    );
    s.automation_confirm_delete();
    assert!(!s.overlays.is_open(DELETE_CONFIRM));
    let calls = answer_all(&mut s, &host);
    assert_eq!(calls[0], "DELETE /api/automations/a1");
    assert!(
        calls.contains(&"GET /api/automations?project_id=p-a".to_owned()),
        "the list is read again: {calls:?}"
    );
}

#[test]
fn run_now_opens_the_new_run_and_polls_its_steps_while_it_works() {
    let mut s = on_alpha();
    answer_all(&mut s, &host);
    s.automation_run_now();
    let calls = answer_all(&mut s, &host);
    assert_eq!(calls[0], "POST /api/automations/a1/run");
    assert_eq!(s.session.automations.run_id.as_deref(), Some("run-2"));
    assert!(
        calls.contains(&"GET /api/automation-runs/run-2/steps".to_owned()),
        "{calls:?}"
    );
    // run-2 is parked on a wait: it changes only through change events, so no poll.
    assert_eq!(s.automations_tick(10.0), None);
}

#[test]
fn cancel_run_posts_without_a_confirm_as_react_does() {
    let mut s = on_alpha();
    answer_all(&mut s, &host);
    s.automation_open_run("run-3".into());
    s.automations_tick(2.0);
    answer_all(&mut s, &host);
    s.automation_cancel_run();
    assert!(s.session.automations.cancelling);
    let calls = answer_all(&mut s, &host);
    assert_eq!(calls[0], "POST /api/automation-runs/run-3/cancel");
    assert!(!s.session.automations.cancelling);
}

#[test]
fn a_change_for_the_project_rereads_the_list_and_the_shown_automation() {
    let mut s = on_alpha();
    answer_all(&mut s, &host);
    s.automation_changed(Some(
        serde_json::from_value(json!({ "project_id": "p-a", "automation_id": "a1" })).unwrap(),
    ));
    let calls = answer_all(&mut s, &host);
    assert!(calls.contains(&"GET /api/automations?project_id=p-a".to_owned()));
    assert!(calls.contains(&"GET /api/automations/a1".to_owned()));
}

#[test]
fn the_screens_draw_the_list_the_detail_and_a_run() {
    let mut s = on_alpha();
    answer_all(&mut s, &host);
    let mut rt = rune::Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    for key in [
        "automation-row-a1",
        "automation-row-a2",
        "automation-run-policy",
        "automation-diagram",
        "automation-runs",
    ] {
        assert!(crate::tests::present(&rt, key), "{key} draws");
    }
    // The runs list sits below the diagram, past the fold at 800 px.
    assert!(crate::tests::present(&rt, "automation-run-row-run-1"));
    rt.state.automation_open_run("run-1".into());
    rt.state.automations_tick(3.0);
    let calls = answer_all(&mut rt.state, &host);
    assert!(
        calls.contains(&"GET /api/automation-runs/run-1/steps".to_owned()),
        "{calls:?}"
    );
    rt.invalidate();
    rt.frame(0.1);
    rt.frame(0.116);
    for key in [
        "automation-run",
        "automation-run-canvas",
        "automation-steps",
        "automation-step-trigger",
        "automation-step-each",
    ] {
        assert!(crate::tests::present(&rt, key), "{key} draws");
    }
}

/// The host for the editor: `apply_ops` and `set_layout` answer with the automation they made.
fn editor_host(method: &str, path: &str) -> Value {
    match (method, path) {
        ("POST", "/api/automations/a1/ops") => {
            let mut a = automation("a1", "Digest");
            a["revision"] = json!(a["revision"].as_u64().unwrap_or(0) + 1);
            json!({ "automation": a, "issues": [] })
        }
        ("POST", "/api/automations/a1/ops/preview") => detail(&automation("a1", "Digest")),
        ("POST", "/api/automations/a1/layout") => automation("a1", "Digest"),
        _ => host(method, path),
    }
}

#[test]
fn the_editor_adds_two_steps_connects_them_and_saves_one_batch() {
    let mut s = on_alpha();
    answer_all(&mut s, &host);
    s.automation_edit();
    // Add a wait from the toolbar, then a fail from the wait's own "+".
    s.automation_add(model::automations::NodeKind::Wait);
    s.automation_request_add_after("wait", model::automations::Port::Out, [0.0, 0.0]);
    s.automation_add(model::automations::NodeKind::Fail);
    let editor = s.session.automations.editor.as_ref().expect("editor");
    let ids: Vec<&str> = editor
        .draft
        .doc
        .graph
        .nodes
        .iter()
        .map(|n| n.id.as_str())
        .collect();
    assert!(ids.ends_with(&["wait", "fail"]), "{ids:?}");
    assert!(
        editor
            .draft
            .doc
            .graph
            .edges
            .iter()
            .any(|e| e.from == "wait" && e.to == "fail"),
        "the second step chains after the first one's \"+\""
    );
    // A connect the host would flag is refused at the gesture.
    s.automation_flow_event(troupe_flow::canvas::FlowEvent::Connect {
        from: "fail".into(),
        port: "out".into(),
        to: "wait".into(),
    });
    assert_eq!(
        s.session.automations.editor.as_ref().unwrap().draft.pending.len(),
        2
    );
    s.automation_flow_event(troupe_flow::canvas::FlowEvent::Connect {
        from: "post".into(),
        port: "out".into(),
        to: "wait".into(),
    });
    assert_eq!(
        s.session.automations.editor.as_ref().unwrap().draft.pending.len(),
        3
    );
    s.automation_save();
    let calls = answer_all(&mut s, &editor_host);
    assert_eq!(calls[0], "POST /api/automations/a1/ops");
    assert!(
        calls.contains(&"POST /api/automations/a1/layout".to_owned()),
        "{calls:?}"
    );
    let editor = s.session.automations.editor.as_ref().expect("editor");
    assert!(!editor.draft.dirty() && !editor.saving);
}

#[test]
fn closing_a_dirty_editor_asks_first() {
    let mut s = on_alpha();
    answer_all(&mut s, &host);
    s.automation_edit();
    s.automation_add(model::automations::NodeKind::Merge);
    s.automation_close_editor();
    assert!(
        s.overlays
            .is_open(crate::automation_editor::DISCARD_CONFIRM)
    );
    assert!(s.session.automations.editor.is_some());
    s.automation_discard_and_close();
    assert!(s.session.automations.editor.is_none());
}

#[test]
fn deleting_a_step_needs_no_confirm_and_undo_brings_it_back() {
    let mut s = on_alpha();
    answer_all(&mut s, &host);
    s.automation_edit();
    s.automation_flow_event(troupe_flow::canvas::FlowEvent::Select(Some(
        troupe_flow::canvas::Selection::Card("check".into()),
    )));
    s.session.automations.editor.as_mut().unwrap().flow.selection =
        Some(troupe_flow::canvas::Selection::Card("check".into()));
    s.automation_delete_selected();
    assert!(
        s.session.automations
            .editor
            .as_ref()
            .unwrap()
            .draft
            .doc
            .graph
            .node("check")
            .is_none()
    );
    s.automation_undo();
    let editor = s.session.automations.editor.as_ref().unwrap();
    assert!(editor.draft.doc.graph.node("check").is_some());
    assert!(
        !editor.draft.dirty(),
        "undoing the only gesture leaves a clean draft"
    );
}

#[test]
fn the_inspector_writes_a_steps_fields_as_one_update() {
    let mut s = on_alpha();
    answer_all(&mut s, &host);
    s.automation_edit();
    s.automation_inspect(Some("alert".into()));
    let editor = s.session.automations.editor.as_mut().unwrap();
    editor.fields.a = rune::TextEdit::new("Something broke");
    editor.fields.label = rune::TextEdit::new("Alarm");
    s.automation_commit_fields();
    let draft = &s.session.automations.editor.as_ref().unwrap().draft;
    let node = draft.doc.graph.node("alert").unwrap();
    assert_eq!(node.label, "Alarm");
    assert!(
        matches!(&node.spec, model::automations::NodeSpec::Fail { message } if message == "Something broke")
    );
    assert_eq!(draft.pending_ops().len(), 1);
}
#[test]
fn delete_removes_the_automation_the_confirm_named_even_after_the_selection_moved() {
    let mut s = on_alpha();
    answer_all(&mut s, &host);
    s.automation_ask_delete();
    // a1 is deleted elsewhere: the list now holds only a2, which the pane falls back to.
    let only_a2 = |method: &str, path: &str| match (method, path) {
        ("GET", p) if p.starts_with("/api/automations?project_id=") => {
            json!([automation("a2", "Second")])
        }
        _ => host(method, path),
    };
    s.automation_changed(None);
    answer_all(&mut s, &only_a2);
    assert_eq!(s.session.automations.selected(), Some("a2"));
    s.automation_confirm_delete();
    let calls = answer_all(&mut s, &only_a2);
    assert_eq!(calls[0], "DELETE /api/automations/a1", "{calls:?}");
    assert!(!calls.contains(&"DELETE /api/automations/a2".to_owned()));
}

#[test]
fn a_cancelled_delete_forgets_its_automation() {
    let mut s = on_alpha();
    answer_all(&mut s, &host);
    s.automation_ask_delete();
    s.automation_cancel_delete();
    s.automation_confirm_delete();
    assert!(
        s.session.automations.unsent.is_empty(),
        "nothing is deleted after a cancel"
    );
}

/// The detail the editor opens on: a condition with no right operand and an HTTP step with an
/// empty body, the shapes an untouched inspector must keep.
fn tricky_host(method: &str, path: &str) -> Value {
    match (method, path) {
        ("GET", "/api/automations/a1") => {
            let mut a = automation("a1", "Digest");
            let nodes = a["graph"]["nodes"].as_array_mut().expect("nodes");
            for node in nodes {
                match node["id"].as_str() {
                    Some("check") => node["spec"]["right"] = Value::Null,
                    Some("post") => node["spec"]["body"] = json!(""),
                    _ => {}
                }
            }
            detail(&a)
        }
        _ => editor_host(method, path),
    }
}

#[test]
fn inspecting_every_card_without_typing_makes_no_edit() {
    let mut s = on_alpha();
    answer_all(&mut s, &tricky_host);
    s.automation_edit();
    let ids: Vec<String> = std::iter::once("trigger".to_owned())
        .chain(
            s.session.automations
                .editor
                .as_ref()
                .unwrap()
                .draft
                .doc
                .graph
                .nodes
                .iter()
                .map(|n| n.id.clone()),
        )
        .collect();
    for id in ids {
        s.automation_inspect(Some(id.clone()));
        s.automation_commit_fields();
        assert!(
            !s.session.automations.editor.as_ref().unwrap().draft.dirty(),
            "inspecting {id} made an edit"
        );
    }
}

#[test]
fn exists_drops_the_right_operand_as_react_does() {
    use model::automations::{ConditionOp, NodeSpec};
    let mut s = on_alpha();
    answer_all(&mut s, &host);
    s.automation_edit();
    s.automation_inspect(Some("check".into()));
    s.automation_set_spec("check", |spec| {
        crate::automation_fields::set_op(spec, ConditionOp::Exists)
    });
    let node = s
        .session.automations
        .editor
        .as_ref()
        .unwrap()
        .draft
        .doc
        .graph
        .node("check")
        .unwrap()
        .clone();
    assert!(
        matches!(
            node.spec,
            NodeSpec::Condition {
                op: ConditionOp::Exists,
                right: None,
                ..
            }
        ),
        "{:?}",
        node.spec
    );
    s.automation_set_spec("check", |spec| {
        crate::automation_fields::set_op(spec, ConditionOp::Eq)
    });
    let node = s
        .session.automations
        .editor
        .as_ref()
        .unwrap()
        .draft
        .doc
        .graph
        .node("check")
        .unwrap()
        .clone();
    assert!(matches!(node.spec, NodeSpec::Condition { right: Some(ref r), .. } if r.is_empty()));
}

#[test]
fn a_refused_position_write_keeps_the_saved_revision() {
    let mut s = on_alpha();
    answer_all(&mut s, &host);
    s.automation_edit();
    let base = s.session.automations.editor.as_ref().unwrap().draft.base.revision;
    s.automation_add(model::automations::NodeKind::Wait);
    s.automation_save();
    let refusing = |method: &str, path: &str| match (method, path) {
        ("POST", "/api/automations/a1/layout") => Value::Null,
        _ => editor_host(method, path),
    };
    answer_all(&mut s, &refusing);
    let editor = s.session.automations.editor.as_ref().unwrap();
    assert_eq!(
        editor.draft.base.revision,
        base + 1,
        "the draft sits on the saved head"
    );
    assert_eq!(
        editor.draft.pending.len(),
        1,
        "the positions wait for the next Save"
    );
    assert!(editor.draft.pending[0].ops.is_empty());
}

#[test]
fn a_late_reply_for_another_automations_editor_is_dropped() {
    let mut s = on_alpha();
    answer_all(&mut s, &host);
    s.automation_edit();
    s.automation_add(model::automations::NodeKind::Wait);
    s.automation_save();
    let late = std::mem::take(&mut s.session.automations.unsent);
    // The user leaves A's editor and opens B's before A's Save answers.
    s.session.automations.editor = None;
    s.session.automations.editing = None;
    s.automation_select(Some("a2".into()));
    s.automations_tick(2.0);
    answer_all(&mut s, &host);
    s.automation_edit();
    let before = s.session.automations.editor.as_ref().unwrap().draft.base.clone();
    for (tag, _) in late {
        s.automation_replied(tag, Ok(editor_host("POST", "/api/automations/a1/ops")));
    }
    let editor = s.session.automations.editor.as_ref().unwrap();
    assert_eq!(
        editor.draft.base, before,
        "A's reply did not touch B's draft"
    );
    assert!(
        s.session.automations.unsent.is_empty(),
        "nothing was written on B's behalf"
    );
}

// The run inspector, its approval card and the Secrets dialog.

/// On alpha with run-3 open: it is parked on the approval step `gate`, iteration 1.
fn on_parked_run() -> State {
    let mut s = on_alpha();
    answer_all(&mut s, &host);
    s.automation_open_run("run-3".into());
    s.automations_tick(2.0);
    s
}

fn calls(s: &State) -> Vec<String> {
    s.session.automations
        .unsent
        .iter()
        .map(|(_, r)| format!("{} {}", r.method.as_str(), r.path))
        .collect()
}

#[test]
fn a_parked_run_opens_on_its_approval_step_and_approve_waits_for_the_message() {
    let mut s = on_parked_run();
    assert_eq!(s.session.automations.inspected.as_deref(), Some("gate"));
    // The steps are still loading: Approve is refused, Reject is not.
    s.session.automations.unsent.retain(|(_, r)| !r.path.ends_with("/steps"));
    s.automation_decide(true);
    assert!(calls(&s).iter().all(|c| !c.ends_with("/approval")), "{:?}", calls(&s));
    s.session.automations.unsent.clear();
    s.session.automations.steps = Default::default();
    s.automations_tick(3.0);
    answer_all(&mut s, &host);
    s.automation_decide(true);
    let sent: Vec<_> = s.session.automations.unsent.iter().map(|(_, r)| r.clone()).collect();
    assert_eq!(sent.len(), 1, "{:?}", calls(&s));
    assert_eq!(sent[0].path, "/api/automation-runs/run-3/approval");
    assert_eq!(sent[0].body, Some(json!({ "node_id": "gate", "approved": true })));
    assert_eq!(s.session.automations.deciding, Some(("run-3".to_owned(), true)));
    // A second press while the first is in flight sends nothing.
    s.automation_decide(false);
    assert_eq!(s.session.automations.unsent.len(), 1);
}

#[test]
fn a_decision_the_run_had_moved_past_says_so_and_rereads_the_steps() {
    let mut s = on_parked_run();
    answer_all(&mut s, &host);
    s.automation_decide(false);
    let (tag, request) = s.session.automations.unsent.pop().expect("decide call");
    assert_eq!(request.body, Some(json!({ "node_id": "gate", "approved": false })));
    s.automation_replied(tag, Ok(json!(false)));
    assert_eq!(s.session.automations.deciding, None);
    assert!(
        s.toasts
            .visible()
            .iter()
            .any(|t| t.title == "This run is no longer waiting for approval."),
        "info toast"
    );
    assert!(
        calls(&s).contains(&"GET /api/automation-runs/run-3/steps".to_owned()),
        "{:?}",
        calls(&s)
    );
}

#[test]
fn a_failed_decision_toasts_and_keeps_the_card() {
    let mut s = on_parked_run();
    answer_all(&mut s, &host);
    s.automation_decide(true);
    let (tag, _) = s.session.automations.unsent.pop().expect("decide call");
    s.automation_replied(
        tag,
        Err(client::http::HttpError::Network("offline".into())),
    );
    assert_eq!(s.session.automations.deciding, None);
    assert!(
        s.toasts
            .visible()
            .iter()
            .any(|t| t.title == "Could not record the decision: offline")
    );
    assert!(s.session.automations.unsent.is_empty(), "no reload after a failure");
}

#[test]
fn a_read_only_server_refuses_decisions_and_secret_writes() {
    let mut s = on_parked_run();
    answer_all(&mut s, &host);
    s.first_run.gate = crate::first_run::Gate::Ok;
    s.first_run.writes = model::setup::Writes::Refused;
    s.automation_decide(false);
    s.automation_decide(true);
    s.automation_open_secrets();
    s.session.automations.unsent.clear();
    s.automation_edit_secret("API_KEY".into());
    s.automation_delete_secret("API_KEY".into());
    assert!(s.session.automations.secrets.editing.is_none());
    assert!(s.session.automations.unsent.is_empty(), "{:?}", calls(&s));
}

#[test]
fn the_inspector_draws_the_approval_card_and_the_steps_output() {
    let mut s = on_parked_run();
    answer_all(&mut s, &host);
    let mut rt = rune::Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    for key in [
        "automation-run-inspector",
        "inspector-status",
        "automation-approval",
        "automation-approval-message",
        "automation-approval-approve",
        "automation-approval-reject",
    ] {
        assert!(crate::tests::present(&rt, key), "{key} draws");
    }
    // A step that ran shows its output, which folds away.
    rt.state.automation_inspect_step(Some("body".into()));
    rt.invalidate();
    rt.frame(0.1);
    rt.frame(0.116);
    assert!(!crate::tests::present(&rt, "automation-approval"));
    assert!(crate::tests::present(&rt, "automation-output-text"));
    crate::tests::tap(&mut rt, "automation-output-toggle");
    assert!(!crate::tests::present(&rt, "automation-output-text"));
    crate::tests::tap(&mut rt, "automation-run-inspector-close");
    assert_eq!(rt.state.session.automations.inspected, None);
}

#[test]
fn secrets_list_set_and_delete_without_keeping_or_showing_a_value() {
    let mut s = on_alpha();
    answer_all(&mut s, &host);
    // The automation's own project, as React passes `automation.project_id`.
    s.automation_open_secrets();
    assert_eq!(
        calls(&s),
        ["GET /api/automation-secrets?project_id=project-1".to_owned()]
    );
    let (tag, _) = s.session.automations.unsent.pop().expect("list");
    s.automation_replied(tag, Ok(json!(["API_KEY", "OLD"])));
    assert_eq!(
        model::automations::inspect::secret_names(
            &s.referenced_secrets(),
            s.session.automations.secrets.stored.as_ref()
        ),
        ["API_KEY", "HOOK_KEY", "OLD"]
    );
    s.automation_edit_secret("HOOK_KEY".into());
    s.session.automations.secrets.draft = rune::TextEdit::new("hunter2").secure();
    let mut rt = rune::Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    assert!(crate::tests::present(&rt, "automation-secret-value"));
    assert!(
        !rt.elements()
            .iter()
            .any(|e| e.text.as_deref().is_some_and(|t| t.contains("hunter2"))
                || e.label.as_deref().is_some_and(|t| t.contains("hunter2"))),
        "the typed value is masked"
    );
    let mut s = rt.state;
    s.automation_save_secret();
    assert!(s.session.automations.secrets.draft.text.is_empty(), "the value leaves the field");
    let (tag, request) = s.session.automations.unsent.pop().expect("set");
    assert_eq!(request.path, "/api/automation-secrets");
    assert_eq!(request.method.as_str(), "PUT");
    assert_eq!(
        request.body,
        Some(json!({ "project_id": "project-1", "name": "HOOK_KEY", "value": "hunter2" }))
    );
    s.automation_replied(tag, Ok(Value::Null));
    assert_eq!(s.session.automations.secrets.editing, None);
    assert_eq!(
        calls(&s),
        ["GET /api/automation-secrets?project_id=project-1".to_owned()]
    );
    s.session.automations.unsent.clear();
    s.automation_delete_secret("OLD".into());
    assert_eq!(
        calls(&s),
        ["DELETE /api/automation-secrets?project_id=project-1&name=OLD".to_owned()]
    );
    let (tag, _) = s.session.automations.unsent.pop().expect("delete");
    s.automation_replied(
        tag,
        Err(client::http::HttpError::Network("keyring locked".into())),
    );
    assert_eq!(s.session.automations.secrets.error.as_deref(), Some("keyring locked"));
    assert!(!s.session.automations.secrets.busy);
}

#[test]
fn a_late_reply_frees_only_its_own_decision_and_secret_write() {
    let mut s = on_parked_run();
    answer_all(&mut s, &host);
    s.automation_decide(false);
    let (old, _) = s.session.automations.unsent.pop().expect("decide");
    // Another decision is in flight when the first one's reply lands.
    s.session.automations.deciding = Some(("run-3".into(), true));
    s.automation_replied(old, Ok(json!(true)));
    assert_eq!(s.session.automations.deciding, Some(("run-3".to_owned(), true)));
    // A write sent for another project leaves this project's dialog as it is.
    s.automation_open_secrets();
    s.session.automations.unsent.clear();
    s.session.automations.secrets.busy = true;
    s.automation_replied(
        AutoFetch::Vault(crate::automation_secrets::VaultFetch::Delete("elsewhere".into())),
        Err(client::http::HttpError::Network("gone".into())),
    );
    assert!(s.session.automations.secrets.busy);
    assert_eq!(s.session.automations.secrets.error, None);
}

#[test]
fn a_large_output_is_bounded_scrolls_and_copies_whole() {
    let big: Vec<Value> = (0..4000).map(|i| json!({ "title": format!("item {i}") })).collect();
    let big_host = move |method: &str, path: &str| -> Value {
        if method == "GET" && path.ends_with("/steps") {
            let mut steps = fixture()["steps"].clone();
            for step in steps.as_array_mut().expect("steps") {
                if step["node_id"] == "body" {
                    step["output"] = json!({ "items": big.clone() });
                }
            }
            return steps;
        }
        host(method, path)
    };
    let mut s = on_parked_run();
    answer_all(&mut s, &big_host);
    s.automation_inspect_step(Some("body".into()));
    // Tall enough that the whole output box sits inside the inspector, above the step list.
    let mut rt = rune::Runtime::new(s, crate::view, (1280.0, 1400.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    let find = |rt: &rune::Runtime<State>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
            .unwrap_or_else(|| panic!("{key} draws"))
    };
    let shown = find(&rt, "automation-output-text");
    let len = shown.text.as_deref().map_or(0, str::len);
    assert!(
        len > 0 && len <= model::automations::inspect::OUTPUT_PREVIEW_BYTES,
        "laid out {len} bytes"
    );
    assert!(crate::tests::present(&rt, "automation-output-cut"));
    let viewport = find(&rt, "automation-output-scroll");
    assert!(viewport.rect[3] <= 320.0 + 0.5, "box height {}", viewport.rect[3]);
    let before = shown.rect[1];
    let (x, y) = (
        viewport.rect[0] + viewport.rect[2] / 2.0,
        viewport.rect[1] + 40.0,
    );
    // A negative delta scrolls the content up, as in Rune's own wheel tests.
    rt.wheel(x, y, -400.0);
    for _ in 0..30 {
        rt.frame(0.016);
    }
    let after = find(&rt, "automation-output-text").rect[1];
    assert!(after < before, "the output scrolls: {before} -> {after}");
    crate::tests::tap(&mut rt, "automation-output-copy");
    assert!(rt.state.toasts.visible().iter().any(|t| t.title == "Output copied"));
}

/// Leaving the Automations tab drops what it was still loading. A slow answer to that old read must not show later, not
/// even when the tab is open again and waits for a fresh one.
#[test]
fn an_answer_to_a_read_of_a_tab_that_was_closed_is_dropped() {
    let mut s = on_alpha();
    let old = std::mem::take(&mut s.session.automations.unsent);
    let is_list = |tag: &AutoFetch| matches!(tag, AutoFetch::List { .. });
    let list = |calls: &[(AutoFetch, client::http::HttpRequest)]| calls.iter().map(|(tag, _)| tag.clone()).find(|t| is_list(t)).expect("a list read");
    let old = list(&old);
    let tab = model::workspace::leaves(s.session.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.iter())
        .find(|tab| matches!(tab, model::workspace::Tab::Automations { .. }))
        .map(|tab| tab.id().to_owned())
        .expect("the Automations tab");
    s.session.workspace.close(&tab);
    s.automations_tick(2.0);
    let stale = || Ok(json!([automation("a9", "Stale")]));
    s.automation_replied(old.clone(), stale());
    assert!(s.session.automations.list.data.is_none(), "closed: nothing is kept");

    s.open_automations();
    s.automations_tick(3.0);
    let fresh = list(&std::mem::take(&mut s.session.automations.unsent));
    s.automation_replied(old.clone(), stale());
    assert!(s.session.automations.list.data.is_none(), "open again: the old answer is not the one it waits for");
    s.automation_replied(fresh, Ok(json!([automation("a1", "Digest")])));
    s.automation_replied(old, stale());
    assert_eq!(s.session.automations.selected(), Some("a1"), "nor does it replace the fresh one");
}
