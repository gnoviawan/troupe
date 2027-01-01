use client::ws::Output;
use troupe_protocol::ws::WsError;

use crate::State;
use crate::crew;
use crate::crew::first_run::Hire;
use crate::tests::{present, runtime_with};

const SIZES: [(f32, f32); 2] = [(1280.0, 800.0), (390.0, 844.0)];

/// What the host answers, and what a person reads about Mia.
const LASTING: [(&str, &str, &str); 5] = [
    ("APPROVE_NOT_ALLOWED", "this device may not approve", "This device can't approve, so hire Mia from one that can."),
    (
        "CREW_WRITE_FAILED",
        "writing crew.json failed: No space left on device (os error 28)",
        "Your computer can't save your crew: its disk is full, or the crew's file is read-only.",
    ),
    ("CREW_READ_ONLY", "the crew is read-only: it could not be read", "Your crew can't be changed right now."),
    (
        "CREW_READ_ONLY",
        "the crew is read-only: it was saved by a newer Troupe (version 9, this build understands 1)",
        "Your computer has an older Troupe. Update it to use Crew.",
    ),
    (
        "VALIDATION_ERROR",
        "the crew (members) is over the limit of 100",
        "Your crew is full, so let someone go before you hire Mia.",
    ),
];

fn refuse(s: &mut State, code: &str, message: &str) {
    let call = s.session.sync.last_call();
    let error = WsError { code: code.into(), message: message.into(), details: None };
    s.apply(Output::Reply { call, result: Err(error) });
}

fn hiring() -> State {
    let mut s = State::default();
    crew::hire_scene(&mut s);
    s.crew.members.retain(|m| m.id != "mia");
    s.crew_ui.editor.as_mut().expect("the form").name = rune::TextEdit::new("Mia");
    s
}

#[test]
fn a_refusal_no_second_try_can_cure_says_the_same_in_first_run_and_in_the_form() {
    for (code, message, words) in LASTING {
        let mut s = hiring();
        s.save_crew_member(false);
        refuse(&mut s, code, message);
        assert_eq!(s.crew_ui.editor.as_ref().and_then(|e| e.error.as_deref()), Some(words));

        let mut s = State::default();
        crew::suggested_scene(&mut s);
        s.hire_people();
        for _ in 0..s.first_run.crew.people.len() {
            refuse(&mut s, code, message);
        }
        let run = &s.first_run.crew;
        let mia = run.people.iter().find(|p| p.name.text == "Mia").expect("Mia");
        assert_eq!(mia.hire, Hire::Refused(words.into()));
        assert!(!run.running && run.to_hire() == 0 && run.refused() == run.people.len());
    }
}

#[test]
fn with_everybody_refused_there_is_no_try_again() {
    for size in SIZES {
        let mut s = State::default();
        crew::refused_all_scene(&mut s);
        let rt = runtime_with(s, size);
        assert!(!rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|words| words.contains("ry again"))), "{size:?}");
        assert!(!present(&rt, "crew-meet-hire") && present(&rt, "crew-meet-add") && present(&rt, "onboarding-back"));
    }
}

#[test]
fn a_hire_without_asking_can_be_cured_in_the_form() {
    let mut s = hiring();
    s.crew_ui.editor.as_mut().expect("the form").allow = true;
    s.save_crew_member(false);
    refuse(&mut s, "APPROVE_NOT_ALLOWED", "");
    let words = "This device can't approve, so pick Ask me first, or hire Mia from one that can.";
    assert_eq!(s.crew_ui.editor.as_ref().and_then(|e| e.error.as_deref()), Some(words));
}

#[test]
fn a_change_that_cannot_be_saved_does_not_say_try_again() {
    let mut s = State::default();
    crew::edit_name_scene(&mut s);
    s.save_crew_member(false);
    refuse(&mut s, "CREW_WRITE_FAILED", "disk full");
    let error = s.crew_ui.editor.as_ref().and_then(|e| e.error.clone()).expect("an error");
    assert!(error.contains("disk is full") && !error.contains("Try again"), "{error}");

    // A pause goes out without a form, and ends in a toast.
    s.crew_ui.editor = None;
    s.pause_crew_member("mia");
    refuse(&mut s, "CREW_WRITE_FAILED", "disk full");
    let toasts = s.toasts.visible();
    let toast = toasts.iter().find(|t| t.title == "Mia wasn't changed").expect("a toast");
    assert_eq!(toast.description.as_deref(), Some(error.as_str()));
}
