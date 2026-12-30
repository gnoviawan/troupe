use super::*;
use crate::automations::types::{AutomationNode, Edge, NodeSpec, Port};

fn node(id: &str, spec: NodeSpec) -> AutomationNode {
    AutomationNode {
        id: id.into(),
        label: id.into(),
        spec,
    }
}

fn graph() -> Graph {
    Graph {
        nodes: vec![
            node(
                "fetch",
                NodeSpec::Http {
                    method: crate::automations::HttpMethod::Get,
                    url: "https://example.invalid".into(),
                    headers: vec![],
                    body: None,
                    allowed_hosts: vec![],
                },
            ),
            node(
                "extract",
                NodeSpec::Agent {
                    agent_id: "claude".into(),
                    model: None,
                    prompt: String::new(),
                    output_schema: serde_json::json!({
                        "type": "object",
                        "properties": { "summary": { "type": "string" } }
                    }),
                    timeout_ms: 1,
                    max_attempts: 1,
                    tools: vec![],
                    mcp_servers: None,
                },
            ),
        ],
        edges: vec![
            Edge {
                from: "trigger".into(),
                port: Port::Out,
                to: "fetch".into(),
            },
            Edge {
                from: "fetch".into(),
                port: Port::Out,
                to: "extract".into(),
            },
        ],
    }
}

#[test]
fn a_step_may_read_the_trigger_and_earlier_outputs() {
    let g = graph();
    let paths: Vec<_> = scope(&g, "extract").into_iter().map(|s| s.path).collect();
    assert!(paths.contains(&"trigger.kind".into()));
    assert!(paths.contains(&"nodes.fetch.output".into()));
    assert!(
        !paths
            .iter()
            .any(|path| path == "nodes.extract.output.summary")
    );
    assert!(paths.iter().any(|p| p == "nodes.fetch.output"));
    let own = scope(&g, "fetch");
    assert!(own.iter().all(|s| !s.path.contains("fetch")));
    assert_eq!(own[0].path, "trigger.kind");
}

#[test]
fn an_open_hole_fills_and_a_closed_one_does_not_offer() {
    assert_eq!(open_hole("see {{", 6), Some((4, String::new())));
    assert_eq!(
        open_hole("see {{ tri", 10).map(|(_, q)| q),
        Some("tri".into())
    );
    assert!(open_hole("see {{ nodes.fetch.output }}", 28).is_none());
    let (text, caret) = fill_hole("go {{", 5, 3, "trigger.kind");
    assert_eq!(text, "go {{ trigger.kind }}");
    assert_eq!(caret, text.len());
    let offers = scope(&graph(), "fetch");
    let matched = match_suggestions(&offers, "sched");
    assert_eq!(matched.len(), 1);
    assert_eq!(matched[0].path, "trigger.scheduled_for");
}
