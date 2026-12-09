use model::automations::{ConditionOp, NamedTemplate, NodeSpec};
use rune::{Runtime, TextEdit};

use crate::State;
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

fn spec_of(rt: &Runtime<State>, id: &str) -> NodeSpec {
    rt.state
        .automations
        .editor
        .as_ref()
        .and_then(|e| e.draft.doc.graph.node(id))
        .expect("inspected node exists")
        .spec
        .clone()
}

#[test]
fn transform_step_edits_adds_validates_and_removes_output_fields() {
    let mut rt = inspecting("shape");
    let painted = texts(&rt);
    assert!(
        !painted.iter().any(|t| t.contains("Not in the Rune client yet") || t.contains("not in the Rune client yet")),
        "Transform inspector renders real field controls instead of placeholder copy: {painted:?}"
    );
    assert!(painted.iter().any(|t| t == "Fields"));
    assert!(painted.iter().any(|t| t == "Each field becomes a key of this step's output."));
    assert!(painted.iter().any(|t| t == "No issues on Shape."));
    assert!(present(&rt, "automation-transform-0-name"));
    assert!(present(&rt, "automation-transform-0-value"));

    tap(&mut rt, "automation-transform-add");
    assert!(present(&rt, "automation-transform-1-name"));
    assert!(
        texts(&rt).iter().any(|t| t == "Needs a name"),
        "an empty added field shows React's Needs a name validation"
    );

    rt.update_if(|s, _| {
        let pairs = &mut s.automations.editor.as_mut().unwrap().fields.pairs;
        pairs[1].0 = TextEdit::new("text");
        true
    });
    rt.frame(0.05);
    assert!(
        texts(&rt).iter().any(|t| t == "text is already used"),
        "a duplicate field name shows React's duplicate validation"
    );

    rt.update_if(|s, _| {
        let pairs = &mut s.automations.editor.as_mut().unwrap().fields.pairs;
        pairs[1].0 = TextEdit::new("count");
        pairs[1].1 = TextEdit::new("1");
        true
    });
    rt.frame(0.05);
    tap(&mut rt, "automation-inspector-apply");
    assert_eq!(
        spec_of(&rt, "shape"),
        NodeSpec::Transform {
            fields: vec![
                NamedTemplate {
                    name: "text".into(),
                    value: "{{nodes.extract.output.summary}}".into(),
                },
                NamedTemplate {
                    name: "count".into(),
                    value: "1".into(),
                },
            ],
        },
    );

    tap(&mut rt, "automation-transform-0-remove");
    assert_eq!(
        spec_of(&rt, "shape"),
        NodeSpec::Transform {
            fields: vec![NamedTemplate {
                name: "count".into(),
                value: "1".into(),
            }],
        },
    );
}

#[test]
fn condition_step_shows_human_labels_and_hides_compared_with_on_exists() {
    let mut rt = inspecting("check");
    let painted = texts(&rt);
    for expected in [
        "Value",
        "Check",
        "Compared with",
        "equals",
        "does not equal",
        "contains",
        "is greater than",
        "is less than",
        "exists",
    ] {
        assert!(painted.iter().any(|t| t == expected), "missing {expected} in {painted:?}");
    }
    for raw in ["Left", "Right", "eq", "ne", "gt", "lt"] {
        assert!(!painted.iter().any(|t| t == raw), "raw label {raw} leaked into Condition inspector");
    }
    assert!(present(&rt, "automation-field-b"));

    tap(&mut rt, "automation-op-exists");
    assert!(!present(&rt, "automation-field-b"), "Compared with hides when op is exists");
    assert!(
        !texts(&rt).iter().any(|t| t == "Compared with"),
        "Compared with label hides when op is exists"
    );
    assert!(matches!(
        spec_of(&rt, "check"),
        NodeSpec::Condition {
            op: ConditionOp::Exists,
            right: None,
            ..
        }
    ));

    tap(&mut rt, "automation-op-does not equal");
    assert!(present(&rt, "automation-field-b"), "Compared with returns for binary operators");
    assert!(matches!(
        spec_of(&rt, "check"),
        NodeSpec::Condition {
            op: ConditionOp::Ne,
            right: Some(ref r),
            ..
        } if r.is_empty()
    ));
}

#[test]
fn http_step_edits_adds_and_removes_headers() {
    let mut rt = inspecting("fetch");
    let painted = texts(&rt);
    assert!(painted.iter().any(|t| t == "Headers"));
    assert!(painted.iter().any(|t| t == "No issues on Fetch items."));
    assert!(present(&rt, "automation-headers-0-name"));

    tap(&mut rt, "automation-headers-add");
    rt.update_if(|s, _| {
        let pairs = &mut s.automations.editor.as_mut().unwrap().fields.pairs;
        pairs[1].0 = TextEdit::new("Accept");
        pairs[1].1 = TextEdit::new("application/json");
        true
    });
    rt.frame(0.05);
    let (sx, sy) = rt
        .find("automation-inspector-scroll")
        .expect("inspector scroll area");
    rt.wheel(sx, sy, -400.0);
    rt.frame(0.05);
    tap(&mut rt, "automation-inspector-apply");
    match spec_of(&rt, "fetch") {
        NodeSpec::Http { headers, .. } => {
            assert_eq!(
                headers,
                vec![
                    NamedTemplate {
                        name: "Authorization".into(),
                        value: "Bearer {{secrets.API_KEY}}".into(),
                    },
                    NamedTemplate {
                        name: "Accept".into(),
                        value: "application/json".into(),
                    },
                ],
            );
        }
        other => panic!("expected Http spec, got {other:?}"),
    }

    rt.wheel(sx, sy, 400.0);
    rt.frame(0.05);
    tap(&mut rt, "automation-headers-0-remove");
    match spec_of(&rt, "fetch") {
        NodeSpec::Http { headers, .. } => {
            assert_eq!(
                headers,
                vec![NamedTemplate {
                    name: "Accept".into(),
                    value: "application/json".into(),
                }],
            );
        }
        other => panic!("expected Http spec, got {other:?}"),
    }
}
