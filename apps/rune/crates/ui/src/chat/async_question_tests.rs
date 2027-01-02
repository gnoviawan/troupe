use serde_json::json;

use super::async_question::shape;
use super::elicitation::{Field, Form};
use super::elicitation_questions::answers;

fn field(name: &str, kind: &str, options: &[&str]) -> Field {
    Field {
        name: name.into(),
        kind: kind.into(),
        required: false,
        title: Some(format!("About {name}")),
        description: None,
        options: options.iter().map(|o| ((*o).to_owned(), (*o).to_owned(), Some((*o).to_owned()))).collect(),
    }
}

#[test]
fn picks_and_text_questions_mix_in_their_order() {
    for suffix in ["_custom", "_note"] {
        let own = format!("question_2{suffix}");
        let all = [field("question_10", "string", &[]), field("question_2", "enum", &["Staging", "None of the above"]), field(&own, "string", &[])];
        let shape = shape(&all, "About question_2 (+1 more)").expect("questions");
        let names: Vec<&str> = shape.questions.iter().map(|q| q.name.as_str()).collect();
        assert_eq!(names, ["question_2", "question_10"]);
        assert_eq!(shape.questions[0].options, [("Staging".to_owned(), "Staging".to_owned(), None)]);

        let mut form = Form::default();
        form.text("question_2").replace_text("Local");
        form.text("question_10").replace_text("Soon");
        assert_eq!(serde_json::Value::Object(answers(&shape, &form, None)), json!({ own.as_str(): "Local", "question_10": "Soon" }));
    }
}

#[test]
fn an_untitled_question_reads_the_message_and_other_fields_are_left_to_the_form() {
    let bare = Field { title: None, ..field("q", "string", &[]) };
    assert_eq!(shape(&[bare], "Ready?").expect("a question").questions[0].label(), "Ready?");
    let kept = shape(&[field("q", "enum", &["None of the above"])], "").expect("a question");
    assert_eq!(kept.questions[0].options.len(), 1, "without an own answer it is an option");
    assert!(shape(&[field("n", "integer", &[])], "").is_none());
    assert!(shape(&[], "").is_none());
}
