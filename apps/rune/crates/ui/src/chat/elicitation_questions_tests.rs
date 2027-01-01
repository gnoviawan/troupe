use serde_json::json;

use super::elicitation::{Field, Form, focus_key, number_chars, number_step};
use super::elicitation_questions::{Step, answers, question_shape, steps, submit_label};

fn question(name: &str, kind: &str, title: Option<&str>) -> Field {
    let options = ["a", "b", "c"].iter().map(|v| ((*v).to_owned(), v.to_uppercase(), None)).collect();
    Field { name: name.into(), kind: kind.into(), required: false, title: title.map(Into::into), description: None, options }
}

fn text(name: &str, required: bool) -> Field {
    Field { name: name.into(), kind: "string".into(), required, title: None, description: None, options: Vec::new() }
}

#[test]
fn titled_questions_with_custom_companions_are_a_question_batch() {
    let fields = [question("scope", "enum", Some("Scope")), text("scope_custom", false), question("tags", "multi-enum", Some("Tags"))];
    let shape = question_shape(&fields).expect("a question batch");
    assert_eq!(shape.questions.iter().map(|q| q.name.as_str()).collect::<Vec<_>>(), ["scope", "tags"]);
    assert_eq!(shape.custom_for.get("scope").map(String::as_str), Some("scope_custom"));

    assert_eq!(question_shape(&[question("scope", "enum", None)]), None, "an untitled pick stays on the form");
    assert_eq!(question_shape(&[question("scope", "enum", Some("  "))]), None, "a blank title too");
    assert_eq!(question_shape(&[question("scope", "enum", Some("Scope")), text("scope_custom", true)]), None, "a required companion is a real field");
    assert_eq!(question_shape(&[question("scope", "enum", Some("Scope")), text("other_custom", false)]), None, "a companion of no question");
    assert_eq!(question_shape(&[question("scope", "enum", Some("Scope")), text("note", false)]), None, "any other field");
    assert_eq!(question_shape(&[]), None);
}

#[test]
fn a_single_pick_moves_on_and_pressing_it_again_clears_it() {
    let (q1, q2) = (question("scope", "enum", Some("Scope")), question("tags", "multi-enum", Some("Tags")));
    let mut form = Form::default();
    form.question_pick(&q1, "a", 2);
    assert_eq!(form.step, 1, "a decisive pick moves to the next question");
    form.step = 0;
    form.question_pick(&q1, "a", 2);
    assert!(!form.has_answer(&q1), "pressing the pick again clears it");
    assert_eq!(form.step, 0, "and stays");
    form.step = 1;
    form.question_pick(&q2, "a", 2);
    form.question_pick(&q2, "b", 2);
    assert_eq!(form.step, 1, "a multi pick never moves on, nor past the last step");
    assert_eq!(form.picks["tags"], ["a", "b"]);
}

#[test]
fn other_text_and_a_single_pick_replace_each_other() {
    let q = question("scope", "enum", Some("Scope"));
    let mut form = Form::default();
    form.question_pick(&q, "a", 1);
    form.text("scope").text = "   ".into();
    form.question_other_changed(&q);
    assert_eq!(form.picks["scope"], ["a"], "blank text keeps the pick");
    form.text("scope").text = "mine".into();
    form.question_other_changed(&q);
    assert!(!form.picks.contains_key("scope"), "typed text drops the pick");
    form.question_pick(&q, "b", 1);
    assert_eq!(form.texts["scope"].text, "", "a pick drops the text");
}

#[test]
fn answers_hold_only_answered_questions_and_split_custom_text() {
    let fields = [question("scope", "enum", Some("Scope")), text("scope_custom", false), question("tags", "multi-enum", Some("Tags")), question("mode", "enum", Some("Mode"))];
    let shape = question_shape(&fields).unwrap();
    let mut form = Form::default();
    form.question_pick(&shape.questions[0], "a", 3);
    form.text("scope").text = " also this ".into();
    form.question_pick(&shape.questions[1], "b", 3);
    form.text("tags").text = "x".into();
    let sent = answers(&shape, &form, None);
    assert_eq!(serde_json::Value::Object(sent), json!({ "scope": "a", "scope_custom": "also this", "tags": ["b", "x"] }), "mode is left out");
    form.text("mode").text = " own ".into();
    assert_eq!(answers(&shape, &form, Some("tags")).get("mode"), Some(&json!("own")), "Other text is a single answer");
    assert!(!answers(&shape, &form, Some("tags")).contains_key("tags"), "a skipped question is left out");
}

#[test]
fn skip_next_and_submit_walk_the_batch() {
    let fields = [question("scope", "enum", Some("Scope")), question("tags", "multi-enum", Some("Tags"))];
    let shape = question_shape(&fields).unwrap();
    let mut form = Form::default();
    assert_eq!(form.question_primary(&shape), None, "Next waits for an answer");
    assert_eq!(form.step, 0);
    form.picks.insert("scope".into(), vec!["c".into()]);
    assert_eq!(form.question_primary(&shape), None);
    assert_eq!(form.step, 1, "Next moves on");
    form.step = 0;
    assert_eq!(form.question_skip(&shape), None);
    assert_eq!((form.step, form.picks.contains_key("scope")), (1, false), "Skip clears the answer and moves on");
    assert_eq!(steps(&shape, &form), [Step::Skipped, Step::Pending]);
    form.question_pick(&shape.questions[1], "a", 2);
    assert_eq!(steps(&shape, &form), [Step::Skipped, Step::Answered]);
    assert_eq!(submit_label(&steps(&shape, &form), None), "Submit 1 answer");
    let sent = form.question_skip(&shape).expect("Skip on the last step submits");
    assert!(sent.is_empty(), "without the skipped question");
    let sent = form.question_primary(&shape).expect("Submit on the last step");
    assert_eq!(serde_json::Value::Object(sent), json!({ "tags": ["a"] }));
}

#[test]
fn submit_counts_answers_only_for_a_batch() {
    assert_eq!(submit_label(&[Step::Answered], None), "Submit");
    assert_eq!(submit_label(&[Step::Pending, Step::Skipped], None), "Submit");
    assert_eq!(submit_label(&[Step::Answered, Step::Answered, Step::Pending], None), "Submit 2 answers");
    assert_eq!(submit_label(&[Step::Answered], Some("Leo")), "Answer", "a teammate asks");
    assert_eq!(submit_label(&[Step::Answered, Step::Answered], Some("Leo")), "Send 2 answers");
}

#[test]
fn a_single_choice_select_goes_back_to_empty() {
    let mut form = Form { select_open: Some("branch".into()), error: Some(("branch".into(), "Branch is required.".into())), ..Form::default() };
    form.select("branch", Some("dev"));
    assert_eq!(form.picks["branch"], ["dev"]);
    assert_eq!((form.select_open.clone(), form.error.clone()), (None, None), "a pick closes the list and clears the error");
    form.select("branch", None);
    assert!(!form.picks.contains_key("branch"), "the Select row clears the field");
}

#[test]
fn number_fields_keep_numbers_and_step_with_arrows() {
    assert_eq!(number_chars("12a.5"), Some("12.5".into()));
    assert_eq!(number_chars("-1e3"), None, "already a number");
    assert_eq!(number_step("", true), Some("1".into()));
    assert_eq!(number_step("", false), Some("-1".into()));
    assert_eq!(number_step("-1", false), Some("-2".into()));
    assert_eq!(number_step("3", true), Some("4".into()));
    assert_eq!(number_step("abc", true), Some("1".into()), "unconvertible text steps from 0");
}

/// The browser snaps an off-grid value to the `step=1` grid (base 0) in the arrow's direction,
/// so a stepped integer field passes Submit's whole-number check.
#[test]
fn arrows_snap_an_off_grid_number_to_the_step_grid() {
    assert_eq!(number_step("2.5", false), Some("2".into()), "Down snaps 2.5 to 2, not 1.5");
    assert_eq!(number_step("2.5", true), Some("3".into()), "Up snaps 2.5 to 3, not 3.5");
    assert_eq!(number_step("-2.5", false), Some("-3".into()));
    assert_eq!(number_step("-2.5", true), Some("-2".into()));
    assert_eq!(number_step(" 0.1 ", false), Some("0".into()));
    assert_eq!(number_step("1e-3", true), Some("1".into()));
    assert_eq!(number_step("-", true), Some("1".into()), "a lone minus steps from 0");
    assert_eq!(number_step("1e", false), Some("-1".into()), "an unfinished exponent steps from 0");
}

#[test]
fn a_failed_check_focuses_the_fields_own_control() {
    assert_eq!(focus_key(&question("branch", "enum", None)), "elicitation-field-branch-trigger");
    assert_eq!(focus_key(&question("tags", "multi-enum", None)), "elicitation-field-tags-0");
    assert_eq!(focus_key(&text("note", true)), "elicitation-field-note");
}

#[test]
fn long_field_title_wraps_within_narrow_width() {
    use model::acp;
    use rune::{Cx, El, Env, Runtime, col};

    use super::elicitation::Hooks;
    use super::elicitation_questions::stepper;
    use super::{Lenses, Reader};
    use crate::overlay::root;

    const LONG_TITLE: &str =
        "Use the incremental workspace-scoped migration pipeline with automatic rollback checkpoints across sessions";

    #[derive(Default)]
    struct S {
        acp: acp::State,
        reader: Reader,
        form: Form,
    }

    fn view(s: &S, _cx: &mut Cx<S>) -> El {
        let t = theme::tokens("termul", true);
        let layer = Vec::new();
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
        let mut q = question("scope", "enum", Some(LONG_TITLE));
        q.description = Some("Choose a scope".into());
        let shape = question_shape(&[q]).expect("question batch");
        let card = stepper(t, "q-wrap", shape, None, false, &s.form, false, lenses, hooks, None);
        root(col().w_full().padding(16.0).child(card), layer)
    }

    let mut rt = Runtime::new(S::default(), view, (360.0, 480.0), Env::new(true, 1.0));
    rt.frame(0.0);

    let title_rect = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some(LONG_TITLE))
        .expect("the long field title")
        .rect;

    assert!(
        title_rect[0] + title_rect[2] <= 352.0 && title_rect[3] > 16.0,
        "a long field title should wrap inside the stepper instead of running past its edge, got {title_rect:?}"
    );
}
