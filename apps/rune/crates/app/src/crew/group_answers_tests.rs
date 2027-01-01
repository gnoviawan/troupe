//! Who answers in a group: what the settings, the panel beside the talk and the form offer, and what
//! the host is sent for it.

use rune::Runtime;
use serde_json::{Value, json};

use crate::crew;
use crate::crew_groups_tests::{about, filled, frame, live, says, shop, tells, update, view};
use crate::crew_routines_tests::{answer, calls};
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::State;

const DESKTOP: (f32, f32) = (1440.0, 900.0);
/// High enough for the whole page.
const PHONE: (f32, f32) = (390.0, 2000.0);
const UPSERT: &str = "crew_group_upsert";
const PICK: &str = "crew-group-answers-pick";
const LEAD: &str = "crew-group-lead-pick";

/// Shop team on a computer where everybody can answer.
fn with_answers(s: &mut State, changes: Value) {
    let mut group = json!({"answers": "everyone"});
    for (key, value) in changes.as_object().expect("fields") {
        group[key] = value.clone();
    }
    frame(s, &json!([shop(group)]));
}

/// The group as it was sent last. The host takes it, since the next change waits for that.
fn sent(rt: &mut Runtime<State>) -> Value {
    let group = calls(&rt.state, UPSERT).last().expect("a change").1["group"].clone();
    let saved = view(&rt.state, &json!([group]));
    update(rt, |s| answer(s, UPSERT, Ok(saved)));
    group
}

/// Who answers and who leads, as it was sent last.
fn sent_who(rt: &mut Runtime<State>) -> (Value, Value) {
    let group = sent(rt);
    (group["answers"].clone(), group["lead"].clone())
}

fn pick(rt: &mut Runtime<State>, picker: &str, item: usize) {
    tap_settled(rt, picker);
    let menu = picker.strip_suffix("-pick").unwrap_or("crew-group-answers");
    tap_settled(rt, &format!("{menu}-item{item}"));
}

#[test]
fn everyone_answers_by_their_role_and_the_lead_is_picked_on_its_own() {
    for size in [DESKTOP, PHONE] {
        let mut s = about();
        with_answers(&mut s, json!({}));
        let mut rt = runtime_with(s, size);
        assert!(says(&rt, "Everyone, by their role"), "{size:?}");
        assert!(tells(&rt, "Nina steps in when nobody does.") && tells(&rt, "uses more of your plan"), "{size:?}");
        tap_settled(&mut rt, PICK);
        assert!(says(&rt, "Only Nina") && says(&rt, "Only who I mention"), "{size:?}");
        tap_settled(&mut rt, "crew-group-answers-item1");
        assert!(tells(&rt, "Nina answers, or picks who does."), "{size:?}: at once");
        assert_eq!(sent_who(&mut rt), (json!("lead"), json!("nina")), "{size:?}");

        pick(&mut rt, LEAD, 1);
        assert_eq!(sent_who(&mut rt), (json!("lead"), json!("raka")), "{size:?}");

        pick(&mut rt, PICK, 2);
        assert_eq!(sent(&mut rt)["lead"], Value::Null, "{size:?}");
        assert!(!present(&rt, LEAD), "{size:?}: nobody leads there");

        pick(&mut rt, PICK, 0);
        assert_eq!(sent_who(&mut rt), (json!("everyone"), json!("nina")), "{size:?}: somebody has to step in");
    }
}

#[test]
fn an_older_computer_offers_only_what_it_can_do() {
    let mut rt = runtime_with(about(), DESKTOP);
    assert!(says(&rt, "Only Nina") && !tells(&rt, "Everyone, by their role"));
    tap_settled(&mut rt, PICK);
    assert!(present(&rt, "crew-group-answers-item1") && !present(&rt, "crew-group-answers-item2"));
    tap_settled(&mut rt, "crew-group-answers-item1");
    let group = sent(&mut rt);
    assert_eq!((&group["lead"], group.get("answers")), (&Value::Null, None));

    // The form there starts with the lead alone, and says nothing that the computer does not know.
    let mut s = filled();
    frame(&mut s, &json!([shop(json!({"id": "old-team", "name": "Old team"}))]));
    let mut rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Only Raka"));
    tap(&mut rt, "crew-group-create");
    let group = sent(&mut rt);
    assert_eq!((&group["lead"], group.get("answers")), (&json!("raka"), None));
}

#[test]
fn a_new_group_has_everyone_answer_until_it_is_said_otherwise() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(filled(), size);
        assert!(says(&rt, "Everyone, by their role") && tells(&rt, "Raka steps in when nobody does."), "{size:?}");
        pick(&mut rt, "crew-group-new-lead-pick", 1);
        assert!(tells(&rt, "Mia steps in when nobody does."), "{size:?}");
        pick(&mut rt, "crew-group-new-answers-pick", 1);
        assert!(says(&rt, "Only Mia"), "{size:?}");
        // Whoever was picked to lead and is taken out again leads nothing.
        update(&mut rt, |s| s.crew_ui.groups.draft.as_mut().expect("the form").toggle("mia"));
        assert!(says(&rt, "Only Raka"), "{size:?}");
        update(&mut rt, |s| s.crew_ui.groups.draft.as_mut().expect("the form").toggle("mia"));
        tap(&mut rt, "crew-group-create");
        assert_eq!(sent_who(&mut rt), (json!("lead"), json!("mia")), "{size:?}");
    }
}

#[test]
fn the_panel_beside_the_talk_has_the_same_choice() {
    let mut s = live(crew::group_chat_scene);
    with_answers(&mut s, json!({}));
    let mut rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Leads · steps in if nobody answers"));
    tap_settled(&mut rt, "crew-group-side-answers");
    tap_settled(&mut rt, "crew-group-answers-item1");
    assert_eq!(sent(&mut rt)["answers"], "lead");
    assert!(says(&rt, "Leads · picks who answers"));
    tap_settled(&mut rt, "crew-group-side-lead");
    tap_settled(&mut rt, "crew-group-lead-item2");
    assert_eq!(sent(&mut rt)["lead"], "mia");
}
