//! What a person wrote in the routine dialog or the sentence box outlives a wrong press and the page
//! it was written on, and a schedule says when it runs, and when not, before it is saved.

use model::crew::{CrewPage, WorkspaceMode};
use model::crew_routines::Whose;
use rune::{Key, KeyEvent, Mods, Runtime, TextEdit};
use serde_json::json;

use crate::chat_strips::{device_timezone, user_timezone};
use crate::crew::about_state::AboutTab;
use crate::crew::routine_ask::AskNote;
use crate::crew::routines::Then;
use crate::crew_routines_tests::{answer, calls, dialog, frame, proposal, routine, set_message, with};
use crate::sync::CLOSED;
use crate::tests::{present, runtime_with, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const WORDS: &str = "Total this week's sales.";
const QUESTION: &str = "crew-routine-throw-away-dialog";

fn settle(rt: &mut Runtime<State>) {
    rt.settle_all();
    rt.frame(0.016);
}

fn escape(rt: &mut Runtime<State>) {
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
}

fn beside(rt: &mut Runtime<State>) {
    rt.pointer_down(8.0, 450.0);
    rt.pointer_up(8.0, 450.0);
}

fn cross(rt: &mut Runtime<State>) {
    tap_settled(rt, "close");
}

fn back(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| s.close_crew_sheet());
}

type Way = fn(&mut Runtime<State>);

/// Every way out that a person can press by mistake, on the window that has it.
const WAYS: [(&str, Way, (f32, f32)); 5] = [
    ("Escape", escape, DESKTOP),
    ("a press beside it", beside, DESKTOP),
    ("Escape on a phone", escape, PHONE),
    ("the ✕", cross, PHONE),
    ("Back", back, PHONE),
];

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn line(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).and_then(|e| e.text)
}

/// A new routine for Mia with something to do in it.
fn filled() -> State {
    let mut s = with(&[routine("a")]);
    s.new_routine("mia");
    set_message(&mut s, WORDS);
    s
}

#[test]
fn a_filled_routine_asks_before_a_wrong_press_throws_it_away() {
    for (way, leave, size) in WAYS {
        let mut rt = runtime_with(filled(), size);
        settle(&mut rt);
        leave(&mut rt);
        settle(&mut rt);
        assert!(present(&rt, QUESTION) && says(&rt, "Throw this away?"), "{way}");
        assert_eq!(dialog(&rt.state).message.text, WORDS, "{way}");

        tap_settled(&mut rt, "cancel");
        assert!(!present(&rt, QUESTION) && present(&rt, "crew-routine-message"), "{way}: they keep writing");
        assert_eq!(dialog(&rt.state).message.text, WORDS, "{way}");

        leave(&mut rt);
        settle(&mut rt);
        tap_settled(&mut rt, "confirm");
        assert!(rt.state.crew_ui.routines.dialog.is_none() && !present(&rt, QUESTION), "{way}");
        rt.state.new_routine("mia");
        assert!(dialog(&rt.state).message.text.is_empty(), "{way}: a yes means gone");
    }
}

#[test]
fn cancel_means_it_and_close_after_a_try_asks() {
    let mut rt = runtime_with(filled(), DESKTOP);
    settle(&mut rt);
    tap_settled(&mut rt, "crew-routine-cancel");
    assert!(rt.state.crew_ui.routines.dialog.is_none() && !present(&rt, QUESTION));

    let mut s = filled();
    s.submit_routine(Then::Try);
    answer(&mut s, "crew_routine_save", Ok(json!({ "routine": routine("new") })));
    answer(&mut s, "crew_routine_run_now", Ok(json!({})));
    set_message(&mut s, "Words typed after the try.");
    let mut rt = runtime_with(s, DESKTOP);
    settle(&mut rt);
    tap_settled(&mut rt, "crew-routine-cancel");
    assert!(present(&rt, QUESTION), "it says Close, and the new words are not saved");
}

#[test]
fn a_dialog_with_nothing_new_in_it_closes_at_once() {
    let opens: [fn(&mut State); 2] = [|s| s.new_routine("mia"), |s| s.edit_routine("a")];
    for (way, leave, size) in WAYS {
        for open in opens {
            let mut s = with(&[routine("a")]);
            open(&mut s);
            let mut rt = runtime_with(s, size);
            settle(&mut rt);
            leave(&mut rt);
            settle(&mut rt);
            assert!(rt.state.crew_ui.routines.dialog.is_none() && !present(&rt, QUESTION), "{way}");
        }
    }
}

#[test]
fn the_question_says_what_stays_of_a_routine_the_host_has() {
    let cases: [(fn(&str) -> serde_json::Value, &str); 2] =
        [(routine, "The routine stays as it was."), (proposal, "Mia's proposal stays.")];
    for (stored, stays) in cases {
        for (way, leave, size) in WAYS {
            let mut s = with(&[stored("a")]);
            s.edit_routine("a");
            set_message(&mut s, WORDS);
            let mut rt = runtime_with(s, size);
            settle(&mut rt);
            leave(&mut rt);
            settle(&mut rt);
            assert!(present(&rt, QUESTION) && says(&rt, "Throw your changes away?") && says(&rt, stays), "{way}");
            assert!(!says(&rt, "It isn't saved yet, and what you filled in is lost."), "{way}");
        }
    }
    let mut rt = runtime_with(filled(), DESKTOP);
    escape(&mut rt);
    settle(&mut rt);
    assert!(says(&rt, "It isn't saved yet, and what you filled in is lost."), "a new one is not anywhere yet");
}

#[test]
fn back_closes_the_question_and_not_the_form() {
    let mut rt = runtime_with(filled(), PHONE);
    back(&mut rt);
    settle(&mut rt);
    assert!(present(&rt, QUESTION));
    back(&mut rt);
    settle(&mut rt);
    assert!(!present(&rt, QUESTION));
    assert_eq!(dialog(&rt.state).message.text, WORDS);
}

#[test]
fn a_change_to_a_stored_routine_waits_while_the_other_workspace_is_open() {
    let mut s = with(&[routine("a")]);
    s.crew.mode = WorkspaceMode::Code;
    s.edit_routine("a");
    set_message(&mut s, WORDS);
    s.switch_workspace(WorkspaceMode::Crew);
    assert!(s.crew_ui.routines.dialog.is_none(), "its page is gone");
    let toast = s.toasts.visible().last().and_then(|t| t.description.clone());
    assert_eq!(toast.as_deref(), Some("Open the routine again to go on where you were."));
    s.edit_routine("a");
    assert_eq!(dialog(&s).message.text, WORDS);
}

#[test]
fn a_refusal_after_the_dialog_was_closed_keeps_the_words() {
    let closed = || {
        let mut s = filled();
        s.submit_routine(Then::Close);
        let mut rt = runtime_with(s, DESKTOP);
        settle(&mut rt);
        tap_settled(&mut rt, "crew-routine-cancel");
        assert!(!present(&rt, QUESTION) && rt.state.crew_ui.routines.dialog.is_none(), "the save is on its way");
        rt.state
    };
    let mut s = closed();
    answer(&mut s, "crew_routine_save", Err(("VALIDATION_ERROR", "a member can have at most 50 routines")));
    let toast = s.toasts.visible().last().map(|t| t.title.clone());
    assert_eq!(toast.as_deref(), Some("The routine isn't saved. What you wrote is kept"));
    s.new_routine("mia");
    assert_eq!(dialog(&s).message.text, WORDS);
    assert!(dialog(&s).saving.is_none(), "and it can be sent again");

    let mut s = closed();
    answer(&mut s, "crew_routine_save", Ok(json!({ "routine": routine("new") })));
    s.new_routine("mia");
    assert!(dialog(&s).message.text.is_empty(), "a saved one is not brought back");
}

/// A new routine for Mia whose save went out on a link that dropped before the answer.
fn unanswered(aside: bool) -> State {
    let mut s = filled();
    s.submit_routine(Then::Close);
    if aside {
        let mut rt = runtime_with(s, DESKTOP);
        settle(&mut rt);
        tap_settled(&mut rt, "crew-routine-cancel");
        s = rt.state;
    }
    answer(&mut s, "crew_routine_save", Err((CLOSED, "")));
    s
}

/// The routine the host made of the last save.
fn landed(s: &State) -> serde_json::Value {
    let sent = calls(s, "crew_routine_save").pop().expect("a save").1;
    let mut out = routine("new");
    for part in ["memberId", "name", "message", "when"] {
        out[part] = sent[part].clone();
    }
    out
}

#[test]
fn a_save_the_link_dropped_says_it_may_be_saved_already() {
    const MAY_BE: &str = "The connection dropped. This routine may be saved already.";
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(unanswered(false), size);
        settle(&mut rt);
        assert!(says(&rt, MAY_BE), "{size:?}");
        rt.update_if(|s, _| s.close_crew_sheet());
        settle(&mut rt);
        assert!(says(&rt, "It may be saved already. What is in this form is lost."), "{size:?}");
    }
    let s = unanswered(true);
    let toast = s.toasts.visible().last().map(|t| (t.title.clone(), t.description.clone()));
    assert_eq!(toast, Some(("What you wrote is kept".to_owned(), Some(MAY_BE.to_owned()))));
}

#[test]
fn a_form_whose_routine_was_saved_after_all_goes_with_the_next_list() {
    for aside in [false, true] {
        let mut s = unanswered(aside);
        let saved = landed(&s);
        frame(&mut s, &[routine("a"), saved]);
        assert!(s.crew_ui.routines.dialog.is_none() && s.crew_ui.routines.parked.is_empty(), "aside: {aside}");
        let toast = s.toasts.visible().last().map(|t| t.title.clone());
        assert_eq!(toast.as_deref(), Some("Total this week's sales is on"), "aside: {aside}");

        s.new_routine("mia");
        assert!(dialog(&s).message.text.is_empty(), "aside: {aside}: it is not brought back to be saved twice");
        set_message(&mut s, WORDS);
        s.submit_routine(Then::Close);
        let sent = calls(&s, "crew_routine_save");
        assert_ne!(sent[0].2, sent[1].2, "aside: {aside}: a second one like it is a new one");
    }
}

/// The crew without Mia, as a frame of the host has it.
fn without_mia(s: &mut State) {
    let members: Vec<_> = s.crew.members.iter().filter(|m| m.id != "mia").cloned().collect();
    s.crew_watched(json!({ "members": members }));
}

fn last_toast(s: &State) -> (String, Option<String>) {
    let toast = s.toasts.visible().last().expect("a notice");
    (toast.title.clone(), toast.description.clone())
}

#[test]
fn what_was_written_for_somebody_who_left_goes_on_for_another() {
    let kept = "What you wrote is kept. Start a new routine for someone else to go on where you were.";
    for aside in [false, true] {
        let mut s = filled();
        if aside {
            s.crew.mode = WorkspaceMode::Code;
            s.switch_workspace(WorkspaceMode::Crew);
        }
        without_mia(&mut s);
        assert!(s.crew_ui.routines.dialog.is_none(), "aside: {aside}");
        assert_eq!(last_toast(&s), ("Mia isn't on the crew any more".to_owned(), Some(kept.to_owned())));
        let said = s.toasts.visible().len();
        without_mia(&mut s);
        assert_eq!(s.toasts.visible().len(), said, "it is said once");
        s.new_routine("leo");
        assert_eq!((dialog(&s).message.text.as_str(), dialog(&s).whose.member()), (WORDS, Some("leo")));
        s.crew_ui.routines.dialog = None;
        s.new_routine("leo");
        assert!(dialog(&s).message.text.is_empty(), "thrown away is thrown away");
    }
}

#[test]
fn a_form_that_waits_outlives_its_deleted_routine() {
    let mut s = with(&[routine("a")]);
    s.crew.mode = WorkspaceMode::Code;
    s.edit_routine("a");
    set_message(&mut s, WORDS);
    s.switch_workspace(WorkspaceMode::Crew);
    frame(&mut s, &[routine("a")]);
    frame(&mut s, &[]);
    let how = "Start a new routine for Mia to go on where you were.";
    assert_eq!(last_toast(&s), ("The routine was deleted. What you wrote is kept".to_owned(), Some(how.to_owned())));
    s.new_routine("mia");
    assert_eq!(dialog(&s).message.text, WORDS);
    s.submit_routine(Then::Close);
    assert!(calls(&s, "crew_routine_save")[0].1.get("routineId").is_none(), "it is a new one");
}

#[test]
fn a_form_that_did_not_reach_the_host_or_says_something_else_waits() {
    let mut s = unanswered(true);
    let mut other = landed(&s);
    other["when"]["expr"] = json!("0 9 * * *");
    frame(&mut s, &[routine("a"), other]);
    s.new_routine("mia");
    assert_eq!(dialog(&s).message.text, WORDS, "at another time it is another routine");

    let mut s = unanswered(false);
    let saved = landed(&s);
    set_message(&mut s, "Words typed after the link dropped.");
    frame(&mut s, &[routine("a"), saved]);
    assert_eq!(dialog(&s).message.text, "Words typed after the link dropped.");

    // Only a form that was sent is about a routine in the list.
    let mut s = filled();
    s.submit_routine(Then::Close);
    let same = landed(&s);
    answer(&mut s, "crew_routine_save", Err(("CREW_ROUTINES_UNAVAILABLE", "")));
    frame(&mut s, &[routine("a"), same]);
    assert_eq!(dialog(&s).message.text, WORDS);
}

#[test]
fn a_date_that_short_months_do_not_have_is_said_in_the_form_and_in_the_saved_routine() {
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        crew::dialog_late_date_scene(&mut s);
        let mut rt = runtime_with(s, size);
        settle(&mut rt);
        assert_eq!(line(&rt, "crew-routine-skipped").as_deref(), Some("Skipped in months without a 31st."), "{size:?}");
        rt.state.crew_ui.routines.dialog.as_mut().expect("the dialog").dates = TextEdit::new("28");
        let rt = runtime_with(rt.state, size);
        assert!(!present(&rt, "crew-routine-skipped"), "every month has a 28th");

        let mut s = State::default();
        crew::panel_late_date_scene(&mut s);
        let mut rt = runtime_with(s, size);
        settle(&mut rt);
        let saved = |words: &str| words.starts_with("The 31st at 08:00") && words.contains("Skipped in months without a 31st");
        assert!(rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(saved)), "{size:?}");
    }
}

#[test]
fn a_schedule_says_its_next_runs_before_it_is_saved() {
    const HOUR: i64 = 3_600_000;
    let now = crate::ids::now_ms() as i64;
    let tomorrow = now + 20 * HOUR;
    let mut stored = routine("a");
    stored["upcoming"] = json!([tomorrow]);
    let mut s = with(&[stored]);
    s.edit_routine("a");
    assert_eq!(dialog(&s).next(now), Some(vec![tomorrow]), "the host's own, while nothing is changed");

    s.crew_ui.routines.dialog.as_mut().expect("the dialog").time = TextEdit::new("09:30");
    let changed = dialog(&s).next(now);
    s.crew_ui.routines.dialog = None;
    s.new_routine("mia");
    let new = dialog(&s).next(now);
    // Without a zone the host runs them in another one than this device's.
    if device_timezone().is_none() {
        assert_eq!((changed, new), (None, None));
        return;
    }
    for (which, slots) in [("changed", changed), ("new", new)] {
        let slots = slots.unwrap_or_else(|| panic!("{which}: no next run"));
        assert_eq!(slots.len(), 2, "{which}");
        assert!(slots[0] > now && slots[0] <= now + 25 * HOUR, "{which}: {slots:?} after {now}");
        assert!((23 * HOUR..=25 * HOUR).contains(&(slots[1] - slots[0])), "{which}: a day apart");
    }
    let rt = runtime_with(s, DESKTOP);
    assert!(line(&rt, "crew-routine-next").is_some_and(|words| words.starts_with("Next: ")));
}

#[test]
fn a_time_in_another_zone_is_not_counted_on_this_devices_clock() {
    let elsewhere = if user_timezone() == "Asia/Jakarta" { "Europe/Paris" } else { "Asia/Jakarta" };
    let mut far = routine("a");
    far["when"]["timezone"] = json!(elsewhere);
    let mut s = with(&[far]);
    s.edit_routine("a");
    s.crew_ui.routines.dialog.as_mut().expect("the dialog").time = TextEdit::new("09:30");
    assert_eq!(dialog(&s).next(crate::ids::now_ms() as i64), None);
}

/// Schedule, with a sentence in its box for the member who was not used last.
fn sentence_for_mia() -> State {
    let mut s = State::default();
    crew::members_scene(&mut s);
    s.session.status = client::link::Status::Live;
    s.crew.last_member = Some("leo".into());
    s.open_crew_page(CrewPage::Schedule);
    s.ask_someone_else(Whose::Member("mia".into()));
    s.crew_ui.routines.ask = TextEdit::new("Every Friday, send me the sales");
    s
}

/// Leo's Routines tab, from any page.
fn leos_routines(s: &mut State) {
    s.crew.open_page(CrewPage::Member { id: "leo".into() });
    s.open_crew_about("leo");
    s.select_about_tab(AboutTab::Routines);
}

fn box_says(s: &State) -> (Option<&str>, &str) {
    (s.schedule_ask().map(|to| to.by.id.as_str()), s.crew_ui.routines.ask.text.as_str())
}

#[test]
fn schedules_sentence_is_there_after_other_pages() {
    let mut s = sentence_for_mia();
    s.open_crew_page(CrewPage::Today);
    s.open_crew_page(CrewPage::Schedule);
    assert_eq!(box_says(&s), (Some("mia"), "Every Friday, send me the sales"));

    leos_routines(&mut s);
    assert_eq!(s.crew_ui.routines.ask.text, "", "a tab has a box of its own");
    s.crew_ui.routines.ask = TextEdit::new("Every Monday, plan the week");
    s.open_crew_page(CrewPage::Schedule);
    assert_eq!(box_says(&s), (Some("mia"), "Every Friday, send me the sales"));
    leos_routines(&mut s);
    assert_eq!(s.crew_ui.routines.ask.text, "Every Monday, plan the week");
}

#[test]
fn an_answer_finds_the_sentence_it_is_about_when_another_page_is_open() {
    let sent = || {
        let mut s = sentence_for_mia();
        s.send_ask("mia", model::crew_routines::Whose::Member("mia".into()));
        leos_routines(&mut s);
        s
    };
    let mut s = sent();
    answer(&mut s, "crew_routine_ask", Err(("CREW_MEMBER_BUSY", "busy")));
    assert_eq!(s.crew_ui.routines.ask_note, None, "Leo's box has nothing to say about it");
    s.open_crew_page(CrewPage::Schedule);
    assert_eq!(box_says(&s), (Some("mia"), "Every Friday, send me the sales"));
    assert_eq!(s.crew_ui.routines.ask_note, Some(AskNote::Failed("Mia is busy. Try again in a moment.".into())));

    let mut s = sent();
    answer(&mut s, "crew_routine_ask", Ok(json!({"chatId": "crew-mia"})));
    s.open_crew_page(CrewPage::Schedule);
    assert_eq!(s.crew_ui.routines.ask.text, "", "what was sent is not there to send twice");
    assert_eq!(calls(&s, "crew_routine_ask").len(), 1);
}
