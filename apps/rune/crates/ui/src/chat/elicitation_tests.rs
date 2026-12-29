use rune::TextEdit;
use serde_json::json;

use super::elicitation::{Field, Form, validate};

fn field(name: &str, kind: &str, required: bool) -> Field {
    Field { name: name.into(), kind: kind.into(), required, title: None, description: None, options: Vec::new() }
}

fn typed(pairs: &[(&str, &str)]) -> Form {
    let mut form = Form::default();
    for (k, v) in pairs {
        form.texts.insert((*k).into(), TextEdit::new(*v));
    }
    form
}

#[test]
fn typed_fields_are_checked_as_the_web_client_checks_them() {
    let count = [field("count", "integer", true)];
    assert_eq!(validate(&count, &typed(&[("count", "3")]), false), Ok(json!({ "count": 3 }).as_object().unwrap().clone()));
    assert_eq!(validate(&count, &typed(&[("count", "2.5")]), false), Err(("count".into(), "count must be a whole number.".into())));
    assert_eq!(validate(&count, &typed(&[]), false), Err(("count".into(), "count is required.".into())));
    let ratio = [Field { title: Some("Ratio".into()), ..field("ratio", "number", false) }];
    assert_eq!(validate(&ratio, &typed(&[("ratio", "abc")]), false), Err(("ratio".into(), "Ratio must be a finite number.".into())));
    assert_eq!(validate(&ratio, &typed(&[("ratio", "0.5")]), false), Ok(json!({ "ratio": 0.5 }).as_object().unwrap().clone()));
    assert_eq!(validate(&ratio, &typed(&[]), false), Ok(serde_json::Map::new()), "an empty optional field is left out");
}

#[test]
fn a_required_yes_no_and_picks() {
    let ok = [field("ok", "boolean", true)];
    assert_eq!(validate(&ok, &Form::default(), false), Err(("ok".into(), "ok is required.".into())));
    assert_eq!(validate(&ok, &Form::default(), true), Ok(json!({ "ok": false }).as_object().unwrap().clone()), "a phone's switch shows Off");
    let mut form = Form::default();
    form.pick("tags", "a", true);
    form.pick("tags", "b", true);
    form.pick("tags", "a", true);
    form.pick("branch", "main", false);
    form.pick("branch", "dev", false);
    let fields = [field("tags", "multi-enum", true), field("branch", "enum", true), field("note", "string", false)];
    assert_eq!(validate(&fields, &form, false), Ok(json!({ "tags": ["b"], "branch": "dev" }).as_object().unwrap().clone()));
}

#[test]
fn long_enum_and_multi_enum_options_wrap_within_narrow_width() {
    use model::acp;
    use model::acp::approvals::PendingElicitation;
    use rune::{Cx, El, Env, Runtime, col};

    use super::elicitation::{Hooks, prompt};
    use super::{Lenses, Reader};
    use crate::overlay::root;

    const LONG_LABEL: &str =
        "Use the incremental workspace-scoped migration pipeline with automatic rollback checkpoints";
    const LONG_DESC: &str =
        "Preserves live terminal sessions and validates every narrow viewport breakpoint before promoting changes";
    const LONG_QUESTION: &str =
        "For older posts, does a manual check mean pressing a button that fetches the history from the API, or typing the numbers from the platform dashboard?";

    #[derive(Default)]
    struct S {
        acp: acp::State,
        reader: Reader,
        form: Form,
    }

    fn pending() -> PendingElicitation {
        serde_json::from_value(json!({
            "requestId": "el-wrap",
            "agentId": "agent-1",
            "sessionId": "s1",
            "mode": "form",
            "message": "Choose how to proceed",
            "fields": [
                {
                    "name": "strategy",
                    "kind": "enum",
                    "required": true,
                    "options": [
                        { "value": "fast", "label": "Fast path" },
                        { "value": "safe", "label": LONG_LABEL, "description": LONG_DESC }
                    ]
                },
                {
                    "name": "checks",
                    "kind": "multi-enum",
                    "required": false,
                    "options": [
                        { "value": "migrate", "label": LONG_LABEL, "description": LONG_DESC }
                    ]
                },
                { "name": "manual", "kind": "string", "required": false, "title": LONG_QUESTION }
            ]
        }))
        .unwrap()
    }

    fn view(s: &S, _cx: &mut Cx<S>) -> El {
        let t = theme::tokens("termul", true);
        let mut layer = Vec::new();
        let lenses = Lenses {
            acp: |s: &S| &s.acp,
            reader: |s: &S| &s.reader,
            reader_mut: |s: &mut S| &mut s.reader,
            step: |_, _| {},
            stop_subagent: |_, _, _| {},
            open_file: |_, _, _, _| {},
            agent_glyph: |_, t, agent_id, _, name, size| {
                crate::agent_icon::fallback_view_or_bot(
                    t,
                    crate::agent_icon::AgentIconInput { agent_id: Some(agent_id), name, ..crate::agent_icon::AgentIconInput::default() },
                    size,
                )
            },
            session_glyph: |_, t, session_id, size| {
                crate::agent_icon::fallback_view(
                    t,
                    crate::agent_icon::AgentIconInput { agent_id: Some(session_id), ..crate::agent_icon::AgentIconInput::default() },
                    size,
                )
            },
            edit_message: |_, _, _, _| {},
            can_retry: |_, _| false,
            retry: |_, _| {},
            worktree_card: |_, _, _| None,
            select: |_, _, _| {},
            note_flash: |_, _| None,
            note_marks: |_, _| Default::default(),
            message_sheet: |_, _, _| {},
            keeps_notes: |_, _| false,
            has_selection: |_, _| false,
            save_selection: |_, _| false,
            chat_scope: |_, _| None,
            exit_select: |_| {},
        };
        let hooks = Hooks {
            toast: |_, _| {},
            request_link: |_, _| {},
            form: |s: &mut S, _| &mut s.form,
        };
        let card = prompt(t, &pending(), &s.form, false, lenses, hooks, &mut layer, None);
        root(col().w_full().padding(16.0).child(card), layer)
    }

    let mut rt = Runtime::new(S::default(), view, (360.0, 480.0), Env::new(true, 1.0));
    rt.frame(0.0);

    // Open the enum select by clicking its trigger.
    let (x, y) = rt.find("elicitation-field-strategy-trigger").expect("enum trigger");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);

    let rect_of = |rt: &Runtime<S>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
            .unwrap_or_else(|| panic!("missing element {key}"))
            .rect
    };

    let trigger = rect_of(&rt, "elicitation-field-strategy-trigger");
    let listbox = rect_of(&rt, "elicitation-field-strategy-listbox");
    // A required select lists its options alone (no "Select" row), so the long one is second.
    let long_option = rect_of(&rt, "option1");
    assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some("option2")), "no placeholder row in the list");
    let multi_row = rect_of(&rt, "elicitation-field-checks-0");
    let question = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some(LONG_QUESTION))
        .expect("the long field title")
        .rect;

    assert!(
        listbox[2] <= trigger[2] + 2.0 && listbox[0] >= 8.0 && listbox[0] + listbox[2] <= 352.0,
        "listbox must stay within trigger ({trigger:?}) and narrow 360px window, got {listbox:?}"
    );
    assert!(
        long_option[3] > 40.0,
        "long enum option should wrap onto multiple lines instead of truncating at 32px, got {long_option:?}"
    );
    assert!(
        multi_row[2] <= trigger[2] + 2.0 && multi_row[3] > 36.0,
        "long multi-enum option should wrap onto multiple lines inside card width, got {multi_row:?}"
    );
    assert!(
        question[0] + question[2] <= 352.0 && question[3] > 20.0,
        "a long field title should wrap inside the card instead of running past its edge, got {question:?}"
    );
}
