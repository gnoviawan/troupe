use model::automations::format::format_date_time;
use model::automations::{NamedTemplate, NodeSpec, Schedule, Trigger};
use rune::{Runtime, TextEdit};
use serde_json::json;

use crate::State;
use crate::automation_fields::trigger_at;
use crate::automation_step_fields::{attempts_problem, timeout_problem};
use crate::automations::AutoFetch;
use crate::automations_tests::{answer_all, host, on_alpha};
use crate::tests::{present, runtime_with, tap};

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .collect()
}

fn inspecting(card: &str) -> Runtime<State> {
    let mut s = on_alpha();
    answer_all(&mut s, &host);
    s.automation_edit();
    s.automation_inspect(Some(card.to_owned()));
    runtime_with(s, (1280.0, 800.0))
}

fn trigger_of(rt: &Runtime<State>) -> Trigger {
    rt.state
        .session.automations
        .editor
        .as_ref()
        .expect("editor")
        .draft
        .doc
        .trigger
        .clone()
}

fn spec_of(rt: &Runtime<State>, id: &str) -> NodeSpec {
    rt.state
        .session.automations
        .editor
        .as_ref()
        .and_then(|editor| editor.draft.doc.graph.node(id))
        .expect("node")
        .spec
        .clone()
}

fn has(rt: &Runtime<State>, text: &str) -> bool {
    texts(rt).iter().any(|t| t == text)
}

#[test]
fn once_is_an_hour_after_the_current_minute() {
    let now = 1_793_350_800_123.0;
    assert_eq!(
        trigger_at(now),
        Trigger::Schedule {
            schedule: Schedule::At {
                at: 1_793_350_800_000 + 3_600_000
            }
        }
    );
}

#[test]
fn timeout_and_attempts_use_the_react_limits() {
    assert_eq!(timeout_problem(""), Some("Enter a number of seconds"));
    assert_eq!(timeout_problem("0"), Some("Between 1 and 21600 seconds (6 h)"));
    assert_eq!(timeout_problem("21601"), Some("Between 1 and 21600 seconds (6 h)"));
    assert_eq!(timeout_problem("21600"), None);
    assert_eq!(timeout_problem("120"), None);
    assert_eq!(attempts_problem("1.5"), Some("Enter a whole number"));
    assert_eq!(attempts_problem("0"), Some("Between 1 and 3"));
    assert_eq!(attempts_problem("4"), Some("Between 1 and 3"));
    assert_eq!(attempts_problem("3"), None);
}

#[test]
fn the_trigger_offers_once_and_previews_the_next_runs() {
    let mut rt = inspecting("trigger");
    for label in [
        "Runs",
        "On a schedule",
        "Schedule",
        "Cron",
        "Next runs",
        "Checking…",
    ] {
        assert!(has(&rt, label), "missing {label}");
    }
    tap(&mut rt, "automation-runs-trigger");
    assert!(has(&rt, "When you run it"));
    tap(&mut rt, "option1");
    let before = trigger_of(&rt);

    rt.update_if(|s, _| {
        s.now = 10.0;
        assert!(s.schedule_preview_tick(s.now).is_some());
        assert!(
            s.session.automations
                .unsent
                .iter()
                .all(|(_, request)| request.path != "/api/automations/preview-schedule"),
            "the preview waits 300 ms"
        );
        s.schedule_preview_tick(s.now + 0.3);
        let index = s
            .session.automations
            .unsent
            .iter()
            .position(|(_, request)| request.path == "/api/automations/preview-schedule")
            .expect("preview request");
        let (tag, request) = s.session.automations.unsent.remove(index);
        let body = request.body.expect("body");
        assert_eq!(body["schedule"]["kind"], "cron");
        assert_eq!(body["schedule"]["expr"], "0 5 * * 1-5");
        assert_eq!(body["schedule"]["timezone"], "America/New_York");
        assert!(matches!(tag, AutoFetch::SchedulePreview { .. }));
        s.automation_replied(
            tag,
            Ok(json!({ "next_runs": [1_793_350_800_000i64], "error": null })),
        );
        true
    });
    rt.frame(0.05);
    let want = format_date_time(1_793_350_800_000.0, crate::editor_host::epoch_ms(), 0);
    assert!(has(&rt, &want), "painted next run {want}");
    assert!(!has(&rt, "Checking…"));

    rt.update_if(|s, _| {
        let editor = s.session.automations.editor.as_mut().unwrap();
        editor.fields.b = TextEdit::new("Nope");
        true
    });
    rt.frame(0.05);
    rt.update_if(|s, _| {
        s.now = 11.0;
        s.schedule_preview_tick(s.now);
        s.schedule_preview_tick(s.now + 0.3);
        let index = s
            .session.automations
            .unsent
            .iter()
            .position(|(_, request)| request.path == "/api/automations/preview-schedule")
            .expect("second preview");
        let (tag, request) = s.session.automations.unsent.remove(index);
        assert_eq!(request.body.expect("body")["schedule"]["timezone"], "Nope");
        s.automation_replied(
            tag,
            Ok(json!({ "next_runs": [], "error": "unknown IANA timezone \"Nope\"" })),
        );
        true
    });
    rt.frame(0.05);
    assert!(has(&rt, "unknown IANA timezone \"Nope\""));

    tap(&mut rt, "automation-runs-trigger");
    tap(&mut rt, "option1");
    assert_eq!(trigger_of(&rt), before, "the current schedule stays");

    let at_before = crate::editor_host::epoch_ms();
    tap(&mut rt, "automation-schedule-trigger");
    assert!(has(&rt, "Once"));
    tap(&mut rt, "option2");
    let at_after = crate::editor_host::epoch_ms();
    match trigger_of(&rt) {
        Trigger::Schedule {
            schedule: Schedule::At { at },
        } => {
            let low = (at_before as i64).div_euclid(60_000) * 60_000 + 3_600_000;
            let high = (at_after as i64).div_euclid(60_000) * 60_000 + 3_600_000;
            assert!(at == low || at == high, "at {at} not {low} or {high}");
        }
        other => panic!("expected Once, got {other:?}"),
    }
    assert!(present(&rt, "automation-run-at"));
    assert!(has(&rt, "Run at"));
    assert!(has(&rt, "Next runs"));

    tap(&mut rt, "automation-runs-trigger");
    tap(&mut rt, "option0");
    assert_eq!(trigger_of(&rt), Trigger::Manual);
    assert!(has(&rt, "Runs when you press Run now."));
    assert!(!has(&rt, "Once"));

    tap(&mut rt, "automation-runs-trigger");
    tap(&mut rt, "option1");
    assert_eq!(
        trigger_of(&rt),
        Trigger::Schedule {
            schedule: Schedule::Cron {
                expr: "0 9 * * 1-5".into(),
                timezone: "UTC".into(),
            }
        }
    );
}

#[test]
fn an_agent_step_edits_timeout_and_max_attempts() {
    let mut rt = inspecting("extract");
    assert!(has(&rt, "Output schema"));
    assert!(has(&rt, "kind: object"));
    assert!(has(&rt, crate::automation_templates::PROMPT_HELP));
    assert!(has(&rt, "Timeout"));
    assert!(has(&rt, "seconds"));
    assert!(has(&rt, "Max attempts"));
    assert!(present(&rt, "automation-agent-timeout"));
    assert!(present(&rt, "automation-agent-attempts"));
    assert_eq!(
        rt.state
            .session.automations
            .editor
            .as_ref()
            .unwrap()
            .step
            .timeout
            .text,
        "120"
    );
    assert_eq!(
        rt.state
            .session.automations
            .editor
            .as_ref()
            .unwrap()
            .step
            .attempts
            .text,
        "2"
    );

    rt.update_if(|s, _| {
        s.session.automations.editor.as_mut().unwrap().step.timeout = TextEdit::new("21601");
        s.session.automations.editor.as_mut().unwrap().step.attempts = TextEdit::new("4");
        true
    });
    rt.frame(0.05);
    assert!(has(&rt, "Between 1 and 21600 seconds (6 h)"));
    assert!(has(&rt, "Between 1 and 3"));
    tap(&mut rt, "automation-inspector-apply");
    match spec_of(&rt, "extract") {
        NodeSpec::Agent {
            timeout_ms,
            max_attempts,
            ..
        } => {
            assert_eq!(timeout_ms, 120_000);
            assert_eq!(max_attempts, 2);
        }
        other => panic!("expected agent, got {other:?}"),
    }

    rt.update_if(|s, _| {
        let step = &mut s.session.automations.editor.as_mut().unwrap().step;
        step.timeout = TextEdit::new("30");
        step.attempts = TextEdit::new("3");
        true
    });
    rt.frame(0.05);
    assert!(!has(&rt, "Between 1 and 21600 seconds (6 h)"));
    assert!(!has(&rt, "Between 1 and 3"));
    tap(&mut rt, "automation-inspector-apply");
    match spec_of(&rt, "extract") {
        NodeSpec::Agent {
            timeout_ms,
            max_attempts,
            ..
        } => {
            assert_eq!(timeout_ms, 30_000);
            assert_eq!(max_attempts, 3);
        }
        other => panic!("expected agent, got {other:?}"),
    }
}

#[test]
fn an_mcp_step_edits_adds_and_removes_arguments() {
    let mut rt = inspecting("alert");
    rt.update_if(|s, _| {
        s.automation_set_spec("alert", |spec| {
            *spec = NodeSpec::McpTool {
                server_id: "srv-github".into(),
                tool: "search".into(),
                arguments: vec![NamedTemplate {
                    name: "q".into(),
                    value: "open".into(),
                }],
                timeout_ms: 60_000,
            };
        });
        s.automation_inspect(Some("alert".into()));
        true
    });
    rt.frame(0.05);
    assert!(has(&rt, "Arguments"));
    assert!(present(&rt, "automation-mcp-timeout"));
    assert_eq!(
        rt.state
            .session.automations
            .editor
            .as_ref()
            .unwrap()
            .step
            .timeout
            .text,
        "60"
    );
    assert!(has(
        &rt,
        "The tool's input, one key per argument. A value that is a single {{ }} keeps its type."
    ));
    assert!(present(&rt, "automation-mcp-arg-0-name"));
    assert!(present(&rt, "automation-mcp-arg-0-value"));

    tap(&mut rt, "automation-mcp-arg-add");
    assert!(present(&rt, "automation-mcp-arg-1-name"));
    assert!(has(&rt, "Needs a name"));

    rt.update_if(|s, _| {
        let args = &mut s.session.automations.editor.as_mut().unwrap().step.args;
        args[1].0 = TextEdit::new("q");
        true
    });
    rt.frame(0.05);
    assert!(has(&rt, "q is already used"));

    rt.update_if(|s, _| {
        let args = &mut s.session.automations.editor.as_mut().unwrap().step.args;
        args[1].0 = TextEdit::new("limit");
        args[1].1 = TextEdit::new("10");
        true
    });
    rt.frame(0.05);
    // The longer MCP form puts Apply under the header's Close in this runtime,
    // so the commit goes through the same handler the button calls.
    rt.update_if(|s, _| {
        s.automation_commit_fields();
        true
    });
    rt.frame(0.05);
    match spec_of(&rt, "alert") {
        NodeSpec::McpTool { arguments, .. } => {
            assert_eq!(
                arguments,
                vec![
                    NamedTemplate {
                        name: "q".into(),
                        value: "open".into(),
                    },
                    NamedTemplate {
                        name: "limit".into(),
                        value: "10".into(),
                    },
                ]
            );
        }
        other => panic!("expected mcp tool, got {other:?}"),
    }

    tap(&mut rt, "automation-mcp-arg-0-remove");
    match spec_of(&rt, "alert") {
        NodeSpec::McpTool { arguments, .. } => {
            assert_eq!(
                arguments,
                vec![NamedTemplate {
                    name: "limit".into(),
                    value: "10".into(),
                }]
            );
        }
        other => panic!("expected mcp tool, got {other:?}"),
    }
}

#[test]
fn an_open_template_hole_lists_trigger_and_a_schema_field_is_labeled() {
    let mut rt = inspecting("extract");
    rt.update_if(|s, _| {
        let prompt = &mut s.session.automations.editor.as_mut().unwrap().fields.b;
        prompt.text = "Do {{".into();
        prompt.focus = prompt.text.len();
        prompt.anchor = prompt.focus;
        true
    });
    rt.frame(0.05);
    assert!(has(&rt, "trigger.kind  manual, scheduled or catch_up"));

    rt.update_if(|s, _| {
        s.session.chat.acp.mcp_tools.insert(
            "srv-github".into(),
            json!([{
                "name": "search",
                "inputSchema": {
                    "type": "object",
                    "properties": { "title": { "type": "string", "description": "The name" } },
                    "required": ["title"]
                }
            }]),
        );
        s.automation_set_spec("alert", |spec| {
            *spec = NodeSpec::McpTool {
                server_id: "srv-github".into(),
                tool: "search".into(),
                arguments: vec![],
                timeout_ms: 60_000,
            };
        });
        s.automation_inspect(Some("alert".into()));
        true
    });
    rt.frame(0.05);
    assert!(present(&rt, "automation-mcp-schema-title"));
    assert!(has(&rt, "title"));
    assert!(has(&rt, "The name"));
    rt.update_if(|s, _| {
        s.automation_commit_fields();
        true
    });
    match spec_of(&rt, "alert") {
        NodeSpec::McpTool { arguments, .. } => assert!(
            arguments.iter().all(|arg| !arg.value.is_empty()),
            "empty schema rows are not stored: {arguments:?}"
        ),
        other => panic!("expected mcp tool, got {other:?}"),
    }
}

#[test]
fn a_named_argument_with_an_empty_value_survives_add() {
    let mut rt = inspecting("alert");
    rt.update_if(|s, _| {
        s.automation_set_spec("alert", |spec| {
            *spec = NodeSpec::McpTool {
                server_id: "srv".into(),
                tool: "search".into(),
                arguments: vec![NamedTemplate {
                    name: "q".into(),
                    value: String::new(),
                }],
                timeout_ms: 60_000,
            };
        });
        s.automation_inspect(Some("alert".into()));
        true
    });
    rt.update_if(|s, _| {
        s.automation_set_spec("alert", crate::automation_step_fields::add_argument);
        true
    });
    match spec_of(&rt, "alert") {
        NodeSpec::McpTool { arguments, .. } => {
            assert_eq!(arguments.len(), 2, "{arguments:?}");
            assert_eq!(arguments[0].name, "q");
            assert!(arguments[0].value.is_empty());
        }
        other => panic!("expected mcp tool, got {other:?}"),
    }
}

#[test]
fn a_tool_list_that_arrives_later_shows_schema_fields() {
    let mut rt = inspecting("alert");
    rt.update_if(|s, _| {
        s.automation_set_spec("alert", |spec| {
            *spec = NodeSpec::McpTool {
                server_id: "srv".into(),
                tool: "label".into(),
                arguments: vec![],
                timeout_ms: 60_000,
            };
        });
        s.automation_inspect(Some("alert".into()));
        true
    });
    rt.frame(0.05);
    assert!(present(&rt, "automation-mcp-arg-add"));
    assert!(!present(&rt, "automation-mcp-schema-title"));
    rt.update_if(|s, _| {
        s.session.chat.acp.mcp_tools.insert(
            "srv".into(),
            json!([{
                "name": "label",
                "inputSchema": {
                    "type": "object",
                    "properties": { "title": { "type": "string", "description": "The name" } }
                }
            }]),
        );
        // The test runtime does not run `poll`. The app calls this there.
        assert!(s.seed_open_mcp_schema());
        true
    });
    rt.frame(0.05);
    assert!(present(&rt, "automation-mcp-schema-title"));
    assert!(!present(&rt, "automation-mcp-arg-add"));
    match spec_of(&rt, "alert") {
        NodeSpec::McpTool { arguments, .. } => {
            assert!(arguments.is_empty(), "{arguments:?}");
        }
        other => panic!("expected mcp tool, got {other:?}"),
    }
}

#[test]
fn changing_the_tool_shows_the_new_schema_fields() {
    let mut rt = inspecting("alert");
    rt.update_if(|s, _| {
        s.automation_set_spec("alert", |spec| {
            *spec = NodeSpec::McpTool {
                server_id: "srv".into(),
                tool: "search".into(),
                arguments: vec![],
                timeout_ms: 60_000,
            };
        });
        s.automation_inspect(Some("alert".into()));
        s.session.chat.acp.mcp_tools.insert(
            "srv".into(),
            json!([{
                "name": "label",
                "inputSchema": {
                    "type": "object",
                    "properties": { "title": { "type": "string", "description": "The name" } }
                }
            }]),
        );
        s.session.automations.editor.as_mut().unwrap().fields.b = TextEdit::new("label");
        s.automation_commit_fields();
        true
    });
    rt.frame(0.05);
    assert!(present(&rt, "automation-mcp-schema-title"));
    match spec_of(&rt, "alert") {
        NodeSpec::McpTool { tool, arguments, .. } => {
            assert_eq!(tool, "label");
            assert!(arguments.is_empty(), "{arguments:?}");
        }
        other => panic!("expected mcp tool, got {other:?}"),
    }
}

#[test]
fn a_schema_kind_change_survives_the_next_commit_and_undo() {
    let mut rt = inspecting("extract");
    rt.update_if(|s, _| {
        s.automation_set_spec("extract", |spec| {
            if let NodeSpec::Agent { output_schema, .. } = spec {
                *output_schema = json!({ "type": "array" });
            }
        });
        true
    });
    match spec_of(&rt, "extract") {
        NodeSpec::Agent { output_schema, .. } => assert_eq!(output_schema["type"], "array"),
        other => panic!("expected agent, got {other:?}"),
    }
    assert!(rt
        .state
        .session.automations
        .editor
        .as_ref()
        .unwrap()
        .step
        .schema_json
        .text
        .contains("array"));
    rt.update_if(|s, _| {
        s.automation_commit_fields();
        true
    });
    match spec_of(&rt, "extract") {
        NodeSpec::Agent { output_schema, .. } => assert_eq!(output_schema["type"], "array"),
        other => panic!("expected agent, got {other:?}"),
    }
    rt.update_if(|s, _| {
        s.automation_undo();
        true
    });
    match spec_of(&rt, "extract") {
        NodeSpec::Agent { output_schema, .. } => assert_eq!(output_schema["type"], "object"),
        other => panic!("expected agent, got {other:?}"),
    }
    assert!(rt
        .state
        .session.automations
        .editor
        .as_ref()
        .unwrap()
        .step
        .schema_json
        .text
        .contains("object"));
    rt.update_if(|s, _| {
        s.automation_commit_fields();
        true
    });
    match spec_of(&rt, "extract") {
        NodeSpec::Agent { output_schema, .. } => assert_eq!(output_schema["type"], "object"),
        other => panic!("expected agent, got {other:?}"),
    }
}
