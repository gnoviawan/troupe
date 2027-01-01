//! What comes of a look at a page when it takes long: the form was closed or its link went, the person
//! moved on, another device saved meanwhile, or the page has another currency.

use model::crew::CrewPage;
use rune::{Runtime, TextEdit};
use serde_json::{Value, json};

use crate::State;
use crate::crew::routines::{RunsOf, Then, page_scenes};
use crate::crew_page_routines_tests::{
    DESKTOP, HOUR, ONE, PHONE, SMALL_PHONE, TICKET, draft, draw, filled, found, looked, looks, now, on_sale, over, pages, refuse, saves, says,
    show, stopped, toasted, type_address, watching, words,
};
use crate::crew_routines_tests::{answer, calls, dialog, proposal};
use crate::tests::{runtime_with, tap, tap_settled};

/// Where `key` begins, and how high it is.
fn place(rt: &Runtime<State>, key: &str) -> (f32, f32) {
    let [_, y, _, h] = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).expect(key).rect;
    (y, h)
}

fn set_limit(s: &mut State, typed: &str) {
    draft(s).page.under = TextEdit::new(typed);
    draft(s).page.limit_changed();
}

#[test]
fn a_try_of_one_that_is_on_shows_the_new_page_before_it_is_saved() {
    let mut s = pages(&[looked("a")]);
    s.edit_routine("a");
    type_address(&mut s, "https://ticket.example/jakarta-medan");
    s.submit_routine(Then::Try);
    answer(&mut s, "crew_page_try", Ok(found(ONE)));
    assert_eq!((looks(&s), saves(&s)), (1, 0), "it would go on with a page nobody saw");
    s.submit_routine(Then::Try);
    assert_eq!((looks(&s), saves(&s)), (1, 1));
}

#[test]
fn a_suggestion_that_is_closed_while_troupe_looks_waits_too() {
    let mut s = pages(&[watching(proposal("p"))]);
    s.open_routine("p");
    let mut rt = runtime_with(s, DESKTOP);
    draw(&mut rt);
    tap(&mut rt, "crew-routine-save");
    tap(&mut rt, "crew-routine-cancel");
    assert_eq!(toasted(&rt.state).as_deref(), Some("Troupe goes on looking at the page"));
    answer(&mut rt.state, "crew_page_try", Ok(found(ONE)));
    assert_eq!(toasted(&rt.state).as_deref(), Some("Troupe looked at the page"));
    rt.state.open_routine("p");
    draw(&mut rt);
    assert!(says(&rt, "Now Rp 1.150.000"));
    assert_eq!(looks(&rt.state), 1);
}

#[test]
fn a_look_that_failed_for_a_closed_form_says_so() {
    let closed = || {
        let mut rt = runtime_with(filled(), DESKTOP);
        tap(&mut rt, "crew-routine-look");
        tap(&mut rt, "crew-routine-cancel");
        rt
    };
    let mut rt = closed();
    refuse(&mut rt.state, "crew_page_try", "page_no_answer");
    assert_eq!(toasted(&rt.state).as_deref(), Some("Troupe couldn't look at the page"));
    let mut rt = closed();
    rt.state.crew.host = Some(rt.state.host_switcher.active_host_id.clone());
    rt.state.begin();
    assert_eq!(toasted(&rt.state).as_deref(), Some("Troupe couldn't look at the page"), "its answer went with the link");
}

/// One that waits for a price in dollars, on a page that has only rupiah now.
fn in_dollars() -> Value {
    let mut out = stopped("page_other_currency");
    out["when"]["under"] = json!(50);
    out["when"]["currency"] = json!("USD");
    out
}

#[test]
fn another_currency_empties_the_limit_and_asks_again() {
    for size in [DESKTOP, PHONE, SMALL_PHONE] {
        let mut rt = runtime_with(pages(&[in_dollars()]), size);
        draw(&mut rt);
        tap_settled(&mut rt, "crew-routine-failing-a-fix");
        answer(&mut rt.state, "crew_page_try", Ok(found(ONE)));
        draw(&mut rt);
        assert!(says(&rt, "The price is in Rp now. Enter your limit again."), "{size:?}: {:?}", words(&rt));
        assert_eq!(dialog(&rt.state).page.under.text, "");
        rt.state.submit_routine(Then::Close);
        assert!(saves(&rt.state) == 0 && calls(&rt.state, "crew_routine_approve").is_empty(), "50 dollars are not 50 rupiah");
        set_limit(&mut rt.state, "800.000");
        draft(&mut rt.state).error = None;
        draw(&mut rt);
        assert!(!says(&rt, "Enter your limit again."));
        rt.state.submit_routine(Then::Close);
        let when = &calls(&rt.state, "crew_routine_save")[0].1["when"];
        assert_eq!((&when["under"], &when["currency"]), (&json!(800_000), &json!("IDR")));
    }
}

#[test]
fn a_suggested_limit_in_another_currency_is_asked_for_where_it_can_be_typed() {
    let mut idea = watching(proposal("p"));
    idea["when"]["currency"] = json!("USD");
    let mut s = pages(&[idea]);
    s.open_routine("p");
    s.look_at_page(None);
    answer(&mut s, "crew_page_try", Ok(found(ONE)));
    let mut rt = runtime_with(s, PHONE);
    draw(&mut rt);
    assert!(dialog(&rt.state).when_open && says(&rt, "The price is in Rp now. Enter your limit again."));
}

#[test]
fn a_limit_typed_in_another_currency_than_the_page_is_not_taken() {
    let mut s = filled();
    s.look_at_page(None);
    answer(&mut s, "crew_page_try", Ok(found(ONE)));
    set_limit(&mut s, "$50");
    s.submit_routine(Then::Close);
    assert_eq!(dialog(&s).error.as_ref().map(|error| error.1.as_str()), Some("The price is in Rp. Enter your limit in Rp too."));
    assert_eq!(saves(&s), 0);
}

#[test]
fn a_limit_typed_short_is_shown_whole_on_every_screen() {
    for size in [DESKTOP, PHONE, SMALL_PHONE] {
        let mut s = filled();
        set_limit(&mut s, "900rb");
        let mut rt = runtime_with(s, (size.0, 1400.0));
        draw(&mut rt);
        assert!(words(&rt).iter().any(|words| words == "900.000"), "before Troupe knows the currency, at {size:?}");
        let before = place(&rt, "crew-routine-what-row").0;
        rt.state.look_at_page(None);
        answer(&mut rt.state, "crew_page_try", Ok(found(ONE)));
        draw(&mut rt);
        let read = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("crew-routine-limit-read")).expect("the whole amount");
        assert_eq!(read.text.map(|words| words.replace('\u{a0}', " ")).as_deref(), Some("Rp 900.000"), "{size:?}");
        let field = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("crew-routine-under")).expect("the field").rect;
        assert!(read.rect[0] + read.rect[2] <= field[0] + 0.5, "{size:?}: {:?} and the field at {field:?}", read.rect);
        assert_eq!(place(&rt, "crew-routine-what-row").0, before, "{size:?}");
        rt.state.submit_routine(Then::Close);
        assert_eq!(calls(&rt.state, "crew_routine_save")[0].1["when"]["under"], 900_000);
    }
}

#[test]
fn letters_nobody_can_read_are_refused_in_plain_words() {
    let mut s = filled();
    set_limit(&mut s, "900rbu");
    s.submit_routine(Then::Close);
    assert_eq!(dialog(&s).error.as_ref().map(|error| error.1.as_str()), Some("Enter the amount in numbers, like 900.000."));
    assert_eq!((looks(&s), saves(&s)), (0, 0));
}

#[test]
fn what_a_person_types_in_stays_where_it_is_when_a_look_ends() {
    let several: &[(i64, &str, Option<&str>)] = &[(1_150_000, "Rp 1.150.000", Some("Morning")), (985_000, "Rp 985.000", Some("Night"))];
    for size in [PHONE, SMALL_PHONE, DESKTOP] {
        for n in 0..4 {
            // On a desktop a form that grows stays in the middle of the window, as every dialog does.
            if size == DESKTOP && n > 0 {
                continue;
            }
            let mut rt = runtime_with(filled(), (size.0, 1400.0));
            draw(&mut rt);
            tap(&mut rt, "crew-routine-look");
            draw(&mut rt);
            let fields = ["crew-routine-address-row", "crew-routine-limit-row", "crew-routine-what-row", "crew-routine-often-row"];
            let before = fields.map(|key| place(&rt, key).0);
            let room = place(&rt, "crew-routine-found-row").1;
            match n {
                0 => answer(&mut rt.state, "crew_page_try", Ok(found(ONE))),
                1 => answer(&mut rt.state, "crew_page_try", Ok(found(several))),
                2 => {
                    let mut there = found(ONE);
                    there["foundAt"] = json!("https://ticket.example/a/longer/address/than/the/one/that/was/typed?seats=1");
                    answer(&mut rt.state, "crew_page_try", Ok(there));
                }
                _ => refuse(&mut rt.state, "crew_page_try", "page_gone"),
            }
            draw(&mut rt);
            assert_eq!(fields.map(|key| place(&rt, key).0), before, "answer {n} at {size:?}");
            // A form that gets shorter moves too, when it was scrolled to its end.
            assert!(place(&rt, "crew-routine-found-row").1 >= room - 0.5, "answer {n} at {size:?}");
        }
    }
}

#[test]
fn a_button_keeps_the_focus_while_troupe_looks() {
    let focused = |rt: &mut Runtime<State>| {
        let mut out = None;
        rt.update(|_, tx| out = tx.focused().map(str::to_owned));
        out
    };
    let mut panel = pages(&[looked("a")]);
    panel.open_routine("a");
    let cases: [(State, &str, fn(&mut State)); 3] = [
        (filled(), "crew-routine-look", |s| s.look_at_page(None)),
        (panel, "crew-routine-panel-look", |s| s.look_at_routine("a")),
        (pages(&[over("a", None)]), "crew-routine-a-again", |s| s.set_routine_enabled("a", true)),
    ];
    for (s, key, press) in cases {
        let mut rt = runtime_with(s, DESKTOP);
        draw(&mut rt);
        rt.update(|_, tx| tx.focus(key.to_owned(), true));
        draw(&mut rt);
        rt.update(|s, _| press(s));
        draw(&mut rt);
        assert_eq!(focused(&mut rt).as_deref(), Some(key));
        let sent = rt.state.session.sync.sent.len();
        tap(&mut rt, key);
        assert_eq!(rt.state.session.sync.sent.len(), sent, "a second press on {key} does nothing");
    }
}

#[test]
fn a_no_that_comes_after_the_person_moved_on_opens_nothing() {
    for (code, why) in [("page_already_under", "It is under your limit already."), ("page_moved", "The page moved.")] {
        let mut s = pages(&[over("a", None)]);
        s.set_routine_enabled("a", true);
        s.crew_ui.about = false;
        refuse(&mut s, "crew_routine_approve", code);
        assert!(s.crew_ui.routines.dialog.is_none() && looks(&s) == 0, "{code}");
        let toast = s.toasts.visible().last().expect("a word about it");
        assert_eq!((toast.title.as_str(), toast.description.as_deref()), ("Morning sweep is still off", Some(why)));
    }
    let mut s = pages(&[over("a", None)]);
    s.open_routine("a");
    s.set_routine_enabled("a", true);
    refuse(&mut s, "crew_routine_approve", "page_already_under");
    assert!(dialog(&s).when_open, "its panel is still open, so the form opens there");
}

#[test]
fn how_often_that_was_changed_elsewhere_stays() {
    let mut s = pages(&[looked("a")]);
    s.edit_routine("a");
    set_limit(&mut s, "800.000");
    let mut newer = looked("a");
    newer["revision"] = json!(5);
    newer["when"]["every_ms"] = json!(3 * HOUR);
    show(&mut s, &[newer]);
    s.submit_routine(Then::Close);
    let when = &calls(&s, "crew_routine_save")[0].1["when"];
    assert_eq!((&when["every_ms"], &when["under"], &when["url"]), (&json!(3 * HOUR), &json!(800_000), &json!(TICKET)));
}

#[test]
fn a_failure_long_ago_does_not_hide_the_price_in_code() {
    let mut s = State::default();
    page_scenes::code_scene(&mut s);
    s.session.status = client::link::Status::Live;
    let mut healthy = looked("a");
    healthy["memberId"] = json!("leo");
    healthy["lastRun"] = json!({"runId": "old", "status": "failed", "finishedAt": now() - 400 * HOUR});
    show(&mut s, &[healthy]);
    s.crew_routines_tick();
    answer(&mut s, "crew_routine_runs", Ok(json!({"runs": []})));
    s.crew_routines_tick();
    let run = json!({"runId": "old", "routineId": "a", "memberId": "leo", "routineName": "Morning sweep", "trigger": "event",
        "scheduledFor": 1, "startedAt": 1, "finishedAt": 1, "status": "failed", "stopReason": "page_no_answer"});
    answer(&mut s, "crew_routine_runs", Ok(json!({ "runs": [run] })));
    assert!(s.crew_ui.routines.runs(&RunsOf::Routine("a".into())).is_some(), "its own runs were asked for");
    let mut rt = runtime_with(s, DESKTOP);
    draw(&mut rt);
    assert!(says(&rt, "Rp 1.150.000 now"), "{:?}", words(&rt));
}

/// The teammate asks in the chat which price it is, so its run is done and nothing says that it failed.
#[test]
fn a_question_about_the_price_is_told_as_no_failure() {
    // Where it stands, whose crew that is, and what is said there.
    let places: [(&str, &str, fn(&mut State), &[&str]); 6] = [
        ("tab", "mia", page_scenes::rows_scene, &["There are two prices now. Pick the one to watch.", "Pick again"]),
        ("week", "leo", page_scenes::schedule_scene, &["Check the price", "Pick again"]),
        ("all", "leo", page_scenes::schedule_all_scene, &["There are two prices now. Pick the one to watch.", "Pick again"]),
        ("code", "leo", page_scenes::code_scene, &["Check the price"]),
        ("today", "leo", |s| in_the_crew(s, CrewPage::Today), &["Morning sweep"]),
        ("activity", "leo", |s| in_the_crew(s, CrewPage::Activity), &["The price may be Rp 850.000 now"]),
    ];
    for (name, member, place, says_there) in places {
        for size in [(1440.0, 1600.0), (390.0, 1600.0)] {
            let mut s = State::default();
            place(&mut s);
            s.session.status = client::link::Status::Live;
            let mut asks = on_sale(Some("Before"), Some("Today only"));
            asks["memberId"] = json!(member);
            asks["lastRun"] = json!({"runId": "asked", "status": "succeeded", "finishedAt": now()});
            show(&mut s, &[asks]);
            let run = json!({"runId": "asked", "routineId": "a", "memberId": member, "routineName": "Morning sweep", "trigger": "event",
                "scheduledFor": now(), "startedAt": now(), "finishedAt": now(), "status": "succeeded",
                "summary": "The price may be Rp 850.000 now", "chatId": "c"});
            for of in [RunsOf::Week, RunsOf::Today, RunsOf::Member(member.into()), RunsOf::Routine("a".into())] {
                s.crew_ui.routines.fill(of, &json!({ "runs": [run] }));
            }
            let mut rt = runtime_with(s, size);
            draw(&mut rt);
            for said in says_there {
                assert!(says(&rt, said), "{name} at {size:?}: {:?}", words(&rt));
            }
            // Activity has a filter of that name.
            let failed = words(&rt).into_iter().filter(|said| name != "activity" || said != "Failed");
            let failed: Vec<String> = failed.filter(|said| said.to_lowercase().contains("failed") || said.contains("didn't finish")).collect();
            assert!(failed.is_empty(), "{name} at {size:?}: {failed:?}");
        }
    }
}

fn in_the_crew(s: &mut State, page: CrewPage) {
    page_scenes::schedule_scene(s);
    s.crew.enter(page);
}
