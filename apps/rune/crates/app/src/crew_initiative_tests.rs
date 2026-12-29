//! The crew's ideas against the host: the lazy watch, what each control sends, and what the row
//! says after each answer.

use client::ws::{Command, Output};
use model::crew::CrewPage;
use model::crew_initiative::{IdeaState, MAX_TEXT_BYTES, Status};
use rune::{Runtime, TextEdit};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsWatchName};

use crate::crew::initiative::{Answer, NOT_ANSWERED, Said};
use crate::crew_routines_tests::{answer, calls};
use crate::sync::CLOSED;
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

pub(crate) const DESKTOP: (f32, f32) = (1440.0, 900.0);
pub(crate) const PHONE: (f32, f32) = (390.0, 844.0);
pub(crate) const TEXT: &str = "Write Pak Budi a reply about the late order.";

pub(crate) fn idea(id: &str) -> Value {
    json!({
        "id": id, "memberId": "leo", "title": format!("Idea {id}"), "text": TEXT, "why": "He wrote twice",
        "topic": "late orders", "source": "Mail · list_messages", "createdAt": 1, "expiresAt": 9, "state": "new",
    })
}

pub(crate) fn in_state(id: &str, state: &str) -> Value {
    let mut value = idea(id);
    value["state"] = json!(state);
    value
}

pub(crate) fn frame(s: &mut State, ideas: &[Value]) {
    s.apply(Output::WatchDelta {
        watch: WsWatchName::Crew,
        scope: "initiative".into(),
        delta: json!({"members": [], "ideas": ideas}),
    });
}

/// Today on a live link, before the host has sent anything about ideas.
fn today() -> State {
    let mut s = State::default();
    crew::today_waiting_scene(&mut s);
    s.session.status = client::link::Status::Live;
    s.crew_initiative_tick();
    s
}

pub(crate) fn with(ideas: &[Value]) -> State {
    let mut s = today();
    frame(&mut s, ideas);
    s
}

fn watches(s: &State) -> usize {
    let asks = |c: &&Command| matches!(c, Command::Watch { watch: WsWatchName::Crew, scope } if scope == "initiative");
    s.session.sync.sent.iter().filter(asks).count()
}

pub(crate) fn starts(s: &State) -> Vec<(u64, Value, Option<String>)> {
    calls(s, "crew_idea_start")
}

fn rows(s: &State) -> Vec<String> {
    s.crew_ui.initiative.rows().into_iter().map(|(id, _)| id.to_owned()).collect()
}

/// The words of one element. A space that keeps words together reads as any other.
pub(crate) fn text_of(rt: &Runtime<State>, key: &str) -> Option<String> {
    let info = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)?;
    info.text.map(|text| text.replace('\u{a0}', " "))
}

pub(crate) fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    let all = rt.elements();
    all.iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no {key}")).rect
}

fn shows(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

/// The app's poll, as far as the ideas need it: the test runtime has none of its own.
fn poll(rt: &mut Runtime<State>) {
    rt.update_if(|s, tx| {
        s.now = tx.clock();
        s.crew_initiative_poll(tx)
    });
    rt.frame(0.016);
}

pub(crate) fn wait(rt: &mut Runtime<State>, seconds: f64) {
    rt.frame(seconds);
    poll(rt);
}

/// Today as a person finds it a moment after it opened, when Start takes a press.
pub(crate) fn open(state: State, size: (f32, f32)) -> Runtime<State> {
    let mut rt = runtime_with(state, size);
    wait(&mut rt, 1.0);
    rt
}

/// Change the state as a frame from the host does, then draw.
pub(crate) fn update(rt: &mut Runtime<State>, change: impl FnOnce(&mut State)) {
    rt.update_if(|s, tx| {
        s.now = tx.clock();
        change(s);
        true
    });
    rt.settle_all();
    rt.frame(0.1);
    poll(rt);
}

#[test]
fn ideas_are_watched_once_and_not_in_a_chat() {
    let mut s = State::default();
    crew::simple_scene(&mut s);
    s.session.status = client::link::Status::Live;
    s.crew_initiative_tick();
    assert_eq!(watches(&s), 0, "a chat needs no ideas");
    s.open_crew_page(CrewPage::Today);
    s.crew_initiative_tick();
    s.crew_initiative_tick();
    assert_eq!(watches(&s), 1);
    s.crew_ui.initiative.relink();
    s.crew_initiative_tick();
    assert_eq!(watches(&s), 2, "a new link is asked again");
}

#[test]
fn boot_asks_nothing_about_ideas() {
    let s = crate::tests::connected();
    assert_eq!(watches(&s), 0);
    assert!(calls(&s, "crew_initiative").is_empty());
}

#[test]
fn start_sends_the_words_on_screen_and_a_second_press_sends_nothing() {
    let mut rt = open(with(&[idea("a")]), DESKTOP);
    assert_eq!(text_of(&rt, "crew-idea-text-a").as_deref(), Some(TEXT));
    assert!(shows(&rt, "Idea a"));
    tap(&mut rt, "crew-idea-start-a");
    assert!(shows(&rt, "Starting…"));
    tap(&mut rt, "crew-idea-start-a");
    rt.state.start_idea("a", TEXT);
    let sent = starts(&rt.state);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1, json!({"ideaId": "a", "text": TEXT}));
    update(&mut rt, |s| answer(s, "crew_idea_start", Ok(json!({"chatId": "crew-leo"}))));
    assert_eq!(text_of(&rt, "crew-idea-note-a").as_deref(), Some("Leo is on it"));
    assert!(!present(&rt, "crew-idea-start-a"));
    assert_eq!(text_of(&rt, "crew-idea-title-a").as_deref(), Some("Idea a"), "which idea it was");
    update(&mut rt, |s| frame(s, &[in_state("a", "started")]));
    assert!(present(&rt, "crew-idea-note-a"), "the frame that follows does not take the line away");
    tap(&mut rt, "crew-idea-open-a");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Member { id: "leo".into() });
}

#[test]
fn an_unanswered_start_is_tried_again_under_the_same_id() {
    let mut s = with(&[idea("a")]);
    s.start_idea("a", TEXT);
    answer(&mut s, "crew_idea_start", Err((CLOSED, "")));
    assert_eq!(s.crew_ui.initiative.errors.get("a").map(String::as_str), Some(NOT_ANSWERED));
    s.start_idea("a", TEXT);
    let sent = starts(&s);
    assert_eq!(sent.len(), 2);
    assert!(sent[0].2.is_some());
    assert_eq!(sent[0].2, sent[1].2, "the host runs it once");
    answer(&mut s, "crew_idea_start", Err((CLOSED, "")));
    s.start_idea("a", "Something else");
    assert_ne!(starts(&s)[2].2, sent[0].2, "other words are another command");
}

#[test]
fn a_start_the_link_lost_shows_once_the_host_says_it_happened() {
    let mut s = with(&[idea("a")]);
    s.start_idea("a", TEXT);
    answer(&mut s, "crew_idea_start", Err((CLOSED, "")));
    frame(&mut s, &[in_state("a", "started")]);
    assert_eq!(s.crew_ui.initiative.note("a"), Some(Said::OnIt));
    assert!(s.crew_ui.initiative.errors.is_empty());
}

#[test]
fn a_busy_member_keeps_the_idea() {
    let mut rt = open(with(&[idea("a")]), DESKTOP);
    tap(&mut rt, "crew-idea-start-a");
    update(&mut rt, |s| {
        frame(s, &[in_state("a", "starting")]);
        answer(s, "crew_idea_start", Err(("CREW_MEMBER_BUSY", "busy")));
    });
    assert_eq!(text_of(&rt, "crew-idea-error-a").as_deref(), Some("Leo is busy. Try again in a moment."));
    tap(&mut rt, "crew-idea-start-a");
    let sent = starts(&rt.state);
    assert_eq!(sent.len(), 2);
    assert_ne!(sent[0].2, sent[1].2, "a refused start is over; this is a new one");
}

#[test]
fn an_idea_answered_elsewhere_says_so_and_goes() {
    let mut s = with(&[idea("a"), idea("b"), idea("c")]);
    s.start_idea("a", TEXT);
    answer(&mut s, "crew_idea_start", Err(("CREW_IDEA_CLOSED", "this idea was already answered")));
    frame(&mut s, &[in_state("a", "dismissed"), in_state("b", "started"), in_state("c", "expired")]);
    assert_eq!(s.crew_ui.initiative.note("a"), Some(Said::Elsewhere));
    assert_eq!(s.crew_ui.initiative.note("b"), Some(Said::Elsewhere));
    assert_eq!(rows(&s), ["a", "b"], "an idea that ran out just goes");
    s.now += 11.0;
    assert!(s.crew_initiative_tick());
    assert!(rows(&s).is_empty());
}

#[test]
fn an_idea_of_a_member_who_left_goes() {
    let mut s = with(&[idea("a")]);
    s.start_idea("a", TEXT);
    answer(&mut s, "crew_idea_start", Err(("not_found", "no crew member is named leo")));
    assert!(rows(&s).is_empty());
    let mut s = with(&[idea("a")]);
    s.crew.members.retain(|m| m.id != "leo");
    let rt = runtime_with(s, DESKTOP);
    assert!(!present(&rt, "crew-ideas"), "no row without its member");
}

#[test]
fn an_edited_idea_starts_with_the_new_words() {
    let mut rt = open(with(&[idea("a")]), DESKTOP);
    tap_settled(&mut rt, "crew-idea-more-a");
    tap_settled(&mut rt, "crew-idea-menu-item2");
    assert!(present(&rt, "crew-idea-edit-field"));
    let first = text_of(&rt, "crew-idea-edit-title");
    assert_eq!(first.as_deref(), Some("Idea · Idea a"), "the host sends the title too");
    update(&mut rt, |s| {
        s.crew_ui.initiative.edit.as_mut().expect("the dialog").text = TextEdit::new("  Call Pak Budi instead.\n");
    });
    tap_settled(&mut rt, "crew-idea-edit-start");
    assert_eq!(starts(&rt.state)[0].1, json!({"ideaId": "a", "text": "Call Pak Budi instead."}));
    assert!(present(&rt, "crew-idea-edit-field"), "it stays until the host answers");
    update(&mut rt, |s| answer(s, "crew_idea_start", Ok(json!({"chatId": "crew-leo"}))));
    assert!(!present(&rt, "crew-idea-edit-field"));
}

#[test]
fn words_over_the_hosts_limit_are_not_sent() {
    let mut s = with(&[idea("a")]);
    s.edit_idea("a");
    s.crew_ui.initiative.edit.as_mut().expect("the dialog").text = TextEdit::new(&"é".repeat(MAX_TEXT_BYTES));
    s.submit_idea_edit();
    s.crew_ui.initiative.edit.as_mut().expect("the dialog").text = TextEdit::new("  ");
    s.submit_idea_edit();
    assert!(starts(&s).is_empty());
}

#[test]
fn putting_an_idea_away_can_be_undone_for_ten_seconds() {
    let mut rt = open(with(&[idea("a"), idea("b")]), DESKTOP);
    tap(&mut rt, "crew-idea-dismiss-a");
    assert_eq!(calls(&rt.state, "crew_idea_answer")[0].1, json!({"ideaId": "a", "answer": "dismiss"}));
    update(&mut rt, |s| answer(s, "crew_idea_answer", Ok(json!({"idea": in_state("a", "dismissed")}))));
    assert_eq!(rows(&rt.state), ["a", "b"], "the line stands where the row was");
    tap(&mut rt, "crew-idea-undo-a");
    assert_eq!(calls(&rt.state, "crew_idea_answer")[1].1, json!({"ideaId": "a", "answer": "restore"}));
    update(&mut rt, |s| answer(s, "crew_idea_answer", Ok(json!({"idea": idea("a")}))));
    assert!(present(&rt, "crew-idea-start-a"));

    tap(&mut rt, "crew-idea-dismiss-a");
    update(&mut rt, |s| {
        answer(s, "crew_idea_answer", Ok(json!({"idea": in_state("a", "dismissed")})));
    });
    rt.pointer_move(5.0, 5.0);
    wait(&mut rt, 9.0);
    assert!(present(&rt, "crew-idea-undo-a"));
    wait(&mut rt, 2.0);
    assert!(!present(&rt, "crew-idea-a"));
}

#[test]
fn the_menu_says_why_and_mutes_the_kind() {
    let mut rt = open(with(&[idea("a")]), DESKTOP);
    tap_settled(&mut rt, "crew-idea-more-a");
    assert!(shows(&rt, "He wrote twice"));
    assert!(shows(&rt, "Open About Leo"));
    tap_settled(&mut rt, "crew-idea-menu-item3");
    assert!(rt.state.crew_ui.initiative.menu.is_none());
    assert_eq!(calls(&rt.state, "crew_idea_answer")[0].1, json!({"ideaId": "a", "answer": "mute"}));
    update(&mut rt, |s| answer(s, "crew_idea_answer", Ok(json!({"idea": in_state("a", "muted")}))));
    let said = text_of(&rt, "crew-idea-note-a");
    assert_eq!(said.as_deref(), Some("Leo won't suggest this kind again"));
}

#[test]
fn hard_words_are_drawn_whole_and_as_they_are() {
    let mut s = State::default();
    crew::ideas_hard_scene(&mut s);
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        crew::ideas_hard_scene(&mut s);
        let rt = runtime_with(s, size);
        let title = "**Open** [the invoice](https://example.com/a)";
        assert_eq!(text_of(&rt, "crew-idea-title-link").as_deref(), Some(title), "no Markdown, no link");
        let [page, _, width, _] = rect(&rt, "crew-ideas");
        for id in ["link", "word", "rtl"] {
            let [x, _, w, h] = rect(&rt, &format!("crew-idea-text-{id}"));
            assert!(x >= page && x + w <= page + width + 0.5, "{id} stays in its card at {size:?}");
            assert!(h >= 16.0, "{id} is drawn");
        }
        for part in ["title", "text"] {
            let [_, _, _, h] = rect(&rt, &format!("crew-idea-{part}-word"));
            assert!(h >= 32.0, "a {part} of one word longer than the row breaks over lines at {size:?}: {h}");
        }
    }
    let rtl = s.crew_ui.initiative.list.idea("rtl").expect("the idea").text.clone();
    s.start_idea("rtl", &rtl);
    assert_eq!(starts(&s)[0].1["text"], json!(rtl));
}

#[test]
fn a_new_idea_does_not_move_the_row_under_the_pointer() {
    let mut rt = runtime_with(with(&[idea("b"), idea("a")]), DESKTOP);
    let before = rect(&rt, "crew-idea-start-a");
    // The host lists the newest first.
    update(&mut rt, |s| frame(s, &[idea("c"), idea("b"), idea("a")]));
    assert_eq!(rect(&rt, "crew-idea-start-a"), before);
    assert_eq!(rows(&rt.state), ["b", "a", "c"]);
}

#[test]
fn a_view_only_device_reads_ideas_without_buttons() {
    let mut s = with(&[idea("a")]);
    s.crew.read_only = true;
    s.start_idea("a", TEXT);
    s.answer_idea("a", Answer::Dismiss);
    s.edit_idea("a");
    assert!(starts(&s).is_empty() && calls(&s, "crew_idea_answer").is_empty());
    assert!(s.crew_ui.initiative.edit.is_none());
    let rt = runtime_with(s, DESKTOP);
    assert_eq!(text_of(&rt, "crew-idea-text-a").as_deref(), Some(TEXT));
    for button in ["start", "dismiss", "more"] {
        assert!(!present(&rt, &format!("crew-idea-{button}-a")), "{button}");
    }
}

#[test]
fn an_older_host_shows_no_section() {
    let mut s = today();
    s.crew_initiative_refused(&WsError { code: "VALIDATION_ERROR".into(), message: "unknown scope".into(), details: None });
    assert_eq!(calls(&s, "crew_initiative").len(), 1, "the plain read says why");
    answer(&mut s, "crew_initiative", Err(("not_implemented", "unknown request type")));
    assert_eq!(s.crew_ui.initiative.list.status, Status::Unsupported);
    let rt = runtime_with(s, DESKTOP);
    assert!(!present(&rt, "crew-ideas") && !present(&rt, "crew-looking"));
}

#[test]
fn ideas_go_when_the_computer_comes_back_with_an_older_build() {
    let mut rt = open(with(&[idea("a")]), DESKTOP);
    let error = WsError { code: "VALIDATION_ERROR".into(), message: "unknown scope".into(), details: None };
    update(&mut rt, |s| {
        s.crew_ui.initiative.relink();
        s.crew_initiative_refused(&error);
        answer(s, "crew_initiative", Err(("not_implemented", "unknown request type")));
    });
    assert!(!present(&rt, "crew-ideas"));
    rt.state.start_idea("a", TEXT);
    assert!(starts(&rt.state).is_empty());
}

#[test]
fn a_lost_undo_says_so_and_clears_once_the_host_did_it() {
    let mut rt = open(with(&[idea("a")]), DESKTOP);
    tap(&mut rt, "crew-idea-dismiss-a");
    update(&mut rt, |s| answer(s, "crew_idea_answer", Ok(json!({"idea": in_state("a", "dismissed")}))));
    tap(&mut rt, "crew-idea-undo-a");
    update(&mut rt, |s| answer(s, "crew_idea_answer", Err((CLOSED, ""))));
    assert_eq!(text_of(&rt, "crew-idea-error-a").as_deref(), Some(NOT_ANSWERED));
    assert!(present(&rt, "crew-idea-undo-a"), "it can be pressed again");
    update(&mut rt, |s| frame(s, &[idea("a")]));
    assert!(present(&rt, "crew-idea-start-a"));
    assert!(!present(&rt, "crew-idea-error-a"), "the Undo did go through");
}

#[test]
fn a_lost_dismiss_shows_once_the_host_says_it_happened() {
    let mut s = with(&[idea("a")]);
    s.answer_idea("a", Answer::Dismiss);
    answer(&mut s, "crew_idea_answer", Err((CLOSED, "")));
    assert_eq!(s.crew_ui.initiative.errors.get("a").map(String::as_str), Some(NOT_ANSWERED));
    frame(&mut s, &[in_state("a", "dismissed")]);
    assert_eq!(s.crew_ui.initiative.note("a"), Some(Said::Away { muted: false }));
    assert!(s.crew_ui.initiative.errors.is_empty());
}

#[test]
fn a_lost_start_the_host_still_works_on_has_no_error() {
    let mut s = with(&[idea("a")]);
    s.start_idea("a", TEXT);
    answer(&mut s, "crew_idea_start", Err((CLOSED, "")));
    frame(&mut s, &[in_state("a", "starting")]);
    assert!(s.crew_ui.initiative.errors.is_empty());
    frame(&mut s, &[in_state("a", "started")]);
    assert_eq!(s.crew_ui.initiative.note("a"), Some(Said::OnIt));
}

#[test]
fn a_refused_start_says_why() {
    let ask = "Leo has to ask first, so this was not sent: Leo's agent has no mode that asks before it runs commands.";
    let stopped = "This start was stopped before Leo got it.";
    let host = "This was stopped before it was sent.";
    for (code, message, said) in [
        ("CREW_CANNOT_ASK_FIRST", ask, ask),
        ("TURN_STOPPED_BEFORE_SENT", host, stopped),
        ("STOPPED", host, stopped),
        ("CREW_CHAT_FAILED", "the member could not take the idea now", "Leo didn't get this idea. You can start it again."),
    ] {
        let mut rt = open(with(&[idea("a")]), DESKTOP);
        update(&mut rt, |s| {
            s.start_idea("a", TEXT);
            answer(s, "crew_idea_start", Err((code, message)));
        });
        assert_eq!(text_of(&rt, "crew-idea-error-a").as_deref(), Some(said), "{code}");
        assert!(present(&rt, "crew-idea-start-a"), "{code}: it can start again");
    }
}

/// The host's refusal of an idea that is closed, with the state it is in and words nobody reads.
fn closed(s: &mut State, kind: &str, state: &str) {
    let call = calls(s, kind).last().expect("a request on the wire").0;
    let error = WsError {
        code: "CREW_IDEA_CLOSED".into(),
        message: "geschlossen".into(),
        details: Some(json!({ "state": state })),
    };
    s.apply(Output::Reply { call, result: Err(error) });
}

#[test]
fn a_start_the_link_lost_is_not_blamed_on_another_device() {
    let lost = || {
        let mut s = with(&[idea("a")]);
        s.start_idea("a", TEXT);
        answer(&mut s, "crew_idea_start", Err((CLOSED, "")));
        s
    };
    let said = |s: &State| s.crew_ui.initiative.note("a");
    let toast = |s: &State| s.toasts.visible().iter().map(|t| t.title.clone()).next();

    // The same words, still on their way: the row says "Starting…" until it is done.
    let mut s = lost();
    s.start_idea("a", TEXT);
    closed(&mut s, "crew_idea_start", "starting");
    assert_eq!((said(&s), toast(&s)), (None, None));
    assert_eq!(s.crew_ui.initiative.list.idea("a").map(|idea| idea.state), Some(IdeaState::Starting));
    assert!(s.crew_ui.initiative.errors.is_empty());
    frame(&mut s, &[in_state("a", "started")]);
    assert_eq!(said(&s), Some(Said::OnIt));

    // Other words: what is said holds whoever started it.
    let mut s = lost();
    s.start_idea("a", "Call him instead");
    closed(&mut s, "crew_idea_start", "started");
    assert_eq!(said(&s), Some(Said::OnIt));
    let words = "Leo had already started on this idea. This Start did nothing";
    assert_eq!(toast(&s).as_deref(), Some(words));

    let mut s = lost();
    s.answer_idea("a", Answer::Dismiss);
    closed(&mut s, "crew_idea_answer", "started");
    assert_eq!(said(&s), Some(Said::OnIt));

    // The lost start never arrived, and someone else put it away.
    let mut s = lost();
    s.start_idea("a", TEXT);
    closed(&mut s, "crew_idea_start", "dismissed");
    assert_eq!((said(&s), toast(&s)), (Some(Said::Elsewhere), None));
}

#[test]
fn a_start_that_failed_after_all_is_tried_as_a_new_one() {
    let mut s = with(&[idea("a")]);
    s.start_idea("a", TEXT);
    answer(&mut s, "crew_idea_start", Err((CLOSED, "")));
    s.start_idea("a", TEXT);
    closed(&mut s, "crew_idea_start", "starting");
    frame(&mut s, &[idea("a")]);
    s.start_idea("a", TEXT);
    let sent = starts(&s);
    assert_eq!(sent.len(), 3);
    assert_ne!(sent[2].2, sent[1].2, "the host would only repeat its refusal");
}

#[test]
fn the_host_says_why_an_idea_is_closed() {
    let refused = |state: &str| {
        let mut s = with(&[idea("a")]);
        s.start_idea("a", TEXT);
        closed(&mut s, "crew_idea_start", state);
        s
    };
    assert_eq!(refused("started").crew_ui.initiative.note("a"), Some(Said::Elsewhere));
    assert_eq!(refused("a_newer_state").crew_ui.initiative.note("a"), Some(Said::Elsewhere));
    let old = refused("expired");
    assert!(rows(&old).is_empty());
    let toast = old.toasts.visible().iter().map(|t| t.title.clone()).next();
    assert_eq!(toast.as_deref(), Some("That idea is too old to start now"));
}

#[test]
fn an_idea_another_device_starts_cannot_be_started_from_the_dialog() {
    let mut rt = open(with(&[idea("a")]), DESKTOP);
    update(&mut rt, |s| s.edit_idea("a"));
    update(&mut rt, |s| frame(s, &[in_state("a", "starting")]));
    assert_eq!(text_of(&rt, "crew-idea-edit-title").as_deref(), Some("Idea · Idea a"));
    let dialog = rt.elements().iter().filter(|e| !e.exiting && e.text.as_deref() == Some("Starting…")).count();
    assert_eq!(dialog, 2, "the row and the dialog both say so");
    tap_settled(&mut rt, "crew-idea-edit-start");
    assert!(starts(&rt.state).is_empty());
}

#[test]
fn a_host_that_fails_is_asked_again() {
    let mut s = today();
    let error = WsError { code: "CREW_INITIATIVE_FAILED".into(), message: "no".into(), details: None };
    s.crew_initiative_refused(&error);
    answer(&mut s, "crew_initiative", Err(("CREW_INITIATIVE_FAILED", "no")));
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "crew-looking-retry");
    assert_eq!(watches(&rt.state), 2);
}

#[test]
fn a_watch_refused_for_long_says_so_until_the_ideas_come() {
    let mut s = today();
    let error = WsError { code: "CREW_INITIATIVE_FAILED".into(), message: "no".into(), details: None };
    let failed = Status::Error("no".into());
    for asked in 1..=6 {
        s.crew_initiative_refused(&error);
        assert_eq!(calls(&s, "crew_initiative").len(), asked, "one read for each refusal");
        assert!(asked == 1 || s.crew_ui.initiative.list.status == failed, "no flicker while it is read");
        answer(&mut s, "crew_initiative", Err(("CREW_INITIATIVE_FAILED", "no")));
        assert_eq!(s.crew_ui.initiative.list.status, failed);
    }
    assert_eq!(watches(&s), 1, "the client asks again, not the page");
    frame(&mut s, &[idea("a")]);
    assert_eq!(rows(&s), ["a"]);
    // The watch is refused again, and the link goes while the host is asked why.
    s.crew_initiative_refused(&error);
    answer(&mut s, "crew_initiative", Err((CLOSED, "")));
    assert_eq!(rows(&s), ["a"], "what is known stays");
    assert_eq!(s.crew_ui.initiative.list.status, Status::Ready);
}

#[test]
fn looking_around_leaves_quiet_members_out_and_opens_about() {
    let mut s = State::default();
    crew::looking_around_scene(&mut s);
    let mut rt = runtime_with(s, DESKTOP);
    assert!(!present(&rt, "crew-looking-quin"), "a quiet member does not look");
    for words in ["Leo checked Mail", "Mia checked Chat · Nothing new", "Nina stopped looking: your AI plan is past 80%"] {
        assert!(shows(&rt, words), "{words}");
    }
    for id in ["raka", "bima", "sari", "dodi", "tara", "edo"] {
        assert!(!present(&rt, &format!("crew-looking-{id}")), "{id} did not look, and that is nobody's news");
    }
    assert!(present(&rt, "crew-looking-change-nina"), "the way to the limit");
    tap(&mut rt, "crew-looking-leo");
    assert_eq!(rt.state.initiative_tab_member().as_deref(), Some("leo"), "where his looks are set");
}

#[test]
fn a_phone_has_one_line_for_everyone_who_looked() {
    let mut s = State::default();
    crew::looking_around_scene(&mut s);
    let mut rt = runtime_with(s, (390.0, 1400.0));
    assert!(shows(&rt, "Leo and Mia looked around today"));
    tap(&mut rt, "crew-looking");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Settings);
}

#[test]
fn a_phone_lists_three_ideas_and_their_menu_is_a_sheet() {
    let mut rt = open(with(&["a", "b", "c", "d", "e"].map(idea)), (390.0, 2600.0));
    assert!(present(&rt, "crew-idea-c") && !present(&rt, "crew-idea-d"));
    assert!(shows(&rt, "5 new"));
    tap(&mut rt, "crew-ideas-more");
    assert!(present(&rt, "crew-idea-e") && !present(&rt, "crew-ideas-more"));
    tap_settled(&mut rt, "crew-idea-more-a");
    assert!(present(&rt, "crew-idea-menu-sheet") && shows(&rt, "He wrote twice"));
    tap_settled(&mut rt, "crew-idea-menu-row1");
    assert_eq!(calls(&rt.state, "crew_idea_answer")[0].1, json!({"ideaId": "a", "answer": "mute"}));
    assert!(!present(&rt, "crew-idea-menu-sheet"));
}

#[test]
fn phone_buttons_are_large_enough_for_a_finger() {
    let mut s = State::default();
    crew::ideas_scene(&mut s);
    let rt = runtime_with(s, PHONE);
    for button in ["start", "more", "dismiss"] {
        let [_, _, w, h] = rect(&rt, &format!("crew-idea-{button}-gayo"));
        assert!(w >= 44.0 && h >= 44.0, "{button} is {w} x {h}");
    }
    let [_, ideas, _, height] = rect(&rt, "crew-ideas");
    let [_, looking, _, _] = rect(&rt, "crew-looking");
    assert!(looking >= ideas + height, "Looking around is under the ideas");
}

#[test]
fn a_started_idea_is_a_marker_only_under_the_hosts_turn_id() {
    let mut s = State::default();
    crew::idea_marker_scene(&mut s);
    let rt = runtime_with(s, DESKTOP);
    let body = "Look up Pak Budi's order and draft a reply that says when it arrives.";
    assert_eq!(text_of(&rt, "crew-idea-marker-body-turn:idea-scene").as_deref(), Some(body), "in Simple too");
    let title = |e: &rune::ElementInfo| e.text.as_deref().is_some_and(|x| x.starts_with("Idea · Answer Pak Budi about the late order · "));
    assert!(rt.elements().iter().any(title));
    let mut s = State::default();
    crew::idea_marker_scene(&mut s);
    s.session.chat.acp.messages.get_mut("crew-mia").expect("the chat")[0].id = "typed".into();
    let rt = runtime_with(s, DESKTOP);
    assert!(!present(&rt, "crew-idea-marker-typed"), "a person can type the same words");
}
