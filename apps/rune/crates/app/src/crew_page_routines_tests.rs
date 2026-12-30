//! A routine that watches a page, from the form to the rows that show it: what is looked at and when,
//! what a person sees before it is turned on, and how it reads everywhere else.

use client::ws::Output;
use model::crew_routine_page::problem_words;
use rune::{Runtime, TextEdit};
use serde_json::{Value, json};
use troupe_protocol::ws::{CrewPageProblem, DeviceAccess, WsError, WsWatchName};

use crate::State;
use crate::crew::routine_draft::{Draft, Field, PagePart, Start};
use crate::crew::routines::{RunsOf, Then, page_scenes};
use crate::crew_routines_tests::{answer, calls, dialog, proposal, routine, with};
use crate::sync::CLOSED;
use crate::tests::{present, runtime_with, tap, tap_settled};

pub(crate) const DESKTOP: (f32, f32) = (1440.0, 900.0);
pub(crate) const PHONE: (f32, f32) = (390.0, 844.0);
pub(crate) const SMALL_PHONE: (f32, f32) = (320.0, 640.0);
pub(crate) const TICKET: &str = "https://ticket.example/jakarta-bali?seats=1";
pub(crate) const HOUR: i64 = 3_600_000;

pub(crate) fn now() -> i64 {
    crate::ids::now_ms() as i64
}

/// A frame of a host that watches pages.
pub(crate) fn show(s: &mut State, routines: &[Value]) {
    s.apply(Output::WatchDelta {
        watch: WsWatchName::Crew,
        scope: "routines".into(),
        delta: json!({"watchesPages": true, "routines": routines}),
    });
}

pub(crate) fn watching(mut stored: Value) -> Value {
    stored["when"] = json!({"kind": "page", "url": TICKET, "tell": "price_under", "under": 900_000, "currency": "IDR", "every_ms": HOUR});
    stored["whenLabel"] = json!("When the price at ticket.example is under Rp 900.000, looked at every hour");
    stored
}

/// One that is on, and found Rp 1.150.000 a minute ago.
pub(crate) fn looked(id: &str) -> Value {
    let mut out = watching(routine(id));
    out["page"] = json!({"lookedAt": now() - 60_000, "nextLookAt": now() + HOUR,
        "price": {"amount": 1_150_000, "currency": "IDR", "shown": "Rp 1.150.000"}});
    out
}

/// One that reached its price an hour ago, or gave up over `problem`.
pub(crate) fn over(id: &str, problem: Option<&str>) -> Value {
    let mut out = looked(id);
    out["enabled"] = json!(false);
    out["armed"] = json!(false);
    out["page"]["over"] = json!(if problem.is_some() { "gave_up" } else { "reached" });
    out["page"]["overAt"] = json!(now());
    out["page"]["problem"] = json!(problem);
    out
}

pub(crate) fn pages(routines: &[Value]) -> State {
    let mut s = with(&[]);
    show(&mut s, routines);
    s.crew_routines_tick();
    s
}

pub(crate) fn draft(s: &mut State) -> &mut Draft {
    s.crew_ui.routines.dialog.as_mut().expect("the dialog")
}

pub(crate) fn type_address(s: &mut State, url: &str) {
    let draft = draft(s);
    draft.page.url = TextEdit::new(url);
    draft.page.url_changed();
}

/// A new routine of Mia's that waits for the ticket to be under Rp 900.000.
pub(crate) fn filled() -> State {
    let mut s = pages(&[]);
    s.new_routine("mia");
    draft(&mut s).set_start(Start::Page);
    type_address(&mut s, TICKET);
    let draft = draft(&mut s);
    draft.page.set_price(true);
    draft.page.under = TextEdit::new("900.000");
    draft.message = TextEdit::new("Tell me what the ticket costs.");
    draft.message_changed();
    s
}

pub(crate) fn found(prices: &[(i64, &str, Option<&str>)]) -> Value {
    let prices: Vec<Value> = prices
        .iter()
        .map(|(amount, shown, beside)| json!({"amount": amount, "currency": "IDR", "shown": shown, "beside": beside}))
        .collect();
    json!({"changes": true, "preview": ["Jakarta to Bali"], "prices": prices})
}

pub(crate) const ONE: &[(i64, &str, Option<&str>)] = &[(1_150_000, "Rp 1.150.000", None)];

/// The host's no, with the reason in its details as it sends it.
pub(crate) fn refuse(s: &mut State, kind: &str, code: &str) {
    let call = calls(s, kind).last().expect("a request on the wire").0;
    let details = json!({"issues": [{"code": code, "message": format!("{code}: words of the host")}]});
    let error = WsError {
        code: "VALIDATION_ERROR".into(),
        message: format!("{code}: words of the host"),
        details: serde_json::from_value(details).ok(),
    };
    s.apply(Output::Reply { call, result: Err(error) });
}

pub(crate) fn looks(s: &State) -> usize {
    calls(s, "crew_page_try").len()
}

pub(crate) fn saves(s: &State) -> usize {
    calls(s, "crew_routine_save").len()
}

pub(crate) fn draw(rt: &mut Runtime<State>) {
    rt.settle_all();
    rt.frame(0.016);
    rt.frame(0.016);
}

pub(crate) fn words(rt: &Runtime<State>) -> Vec<String> {
    let words = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text);
    // An amount does not break at the end of a line.
    words.map(|words| words.replace('\u{a0}', " ")).collect()
}

pub(crate) fn says(rt: &Runtime<State>, said: &str) -> bool {
    words(rt).iter().any(|words| words.contains(said))
}

pub(crate) fn toasted(s: &State) -> Option<String> {
    s.toasts.visible().last().map(|toast| toast.title.clone())
}

#[test]
fn a_page_is_offered_only_where_the_host_can_watch_one() {
    for size in [DESKTOP, PHONE, SMALL_PHONE] {
        let mut s = with(&[]);
        s.new_routine("mia");
        let rt = runtime_with(s, size);
        assert!(present(&rt, "crew-routine-start/1") && !present(&rt, "crew-routine-start/2"), "an older host at {size:?}");

        let mut s = pages(&[]);
        s.new_routine("mia");
        let mut rt = runtime_with(s, size);
        tap_settled(&mut rt, "crew-routine-start/2");
        assert_eq!(dialog(&rt.state).start, Start::Page);
        assert!(present(&rt, "crew-routine-address") && present(&rt, "crew-routine-look"));
    }
}

#[test]
fn nothing_is_looked_at_before_a_press_and_the_form_stays_usable() {
    let mut rt = runtime_with(filled(), DESKTOP);
    rt.state.crew_routines_tick();
    rt.state.crew_source_tick();
    assert_eq!(looks(&rt.state), 0);
    tap(&mut rt, "crew-routine-look");
    assert_eq!(calls(&rt.state, "crew_page_try")[0].1, json!({"url": TICKET}));
    assert!(says(&rt, "This can take a minute. You can close this."));
    tap(&mut rt, "crew-routine-look");
    assert_eq!(looks(&rt.state), 1, "one look at a time");
    draft(&mut rt.state).message = TextEdit::new("Other words.");
    answer(&mut rt.state, "crew_page_try", Ok(found(ONE)));
    draw(&mut rt);
    assert!(says(&rt, "Now Rp 1.150.000"));
    assert_eq!(dialog(&rt.state).message.text, "Other words.");
    assert_eq!(saves(&rt.state), 0);
}

#[test]
fn a_page_nobody_saw_is_shown_before_it_is_turned_on() {
    let mut rt = runtime_with(filled(), DESKTOP);
    tap(&mut rt, "crew-routine-save");
    assert_eq!((looks(&rt.state), saves(&rt.state)), (1, 0));
    answer(&mut rt.state, "crew_page_try", Ok(found(ONE)));
    draw(&mut rt);
    assert_eq!(saves(&rt.state), 0, "a person sees it first");
    assert!(says(&rt, "Now Rp 1.150.000") && says(&rt, "Look at what Troupe found, then turn it on."));
    tap(&mut rt, "crew-routine-save");
    let sent = &calls(&rt.state, "crew_routine_save")[0].1;
    assert_eq!(sent["when"], watching(routine("a"))["when"]);
    assert_eq!(sent["enabled"], true);
    draw(&mut rt);
    assert!(says(&rt, "Looking once more. You can close this."), "turning it on looks once more");
}

#[test]
fn a_try_goes_on_by_itself_once_the_page_was_seen() {
    let mut s = filled();
    s.submit_routine(Then::Try);
    answer(&mut s, "crew_page_try", Ok(found(ONE)));
    assert_eq!(calls(&s, "crew_routine_save")[0].1["enabled"], false);
    let mut stored = watching(routine("a"));
    (stored["enabled"], stored["armed"]) = (json!(false), json!(false));
    answer(&mut s, "crew_routine_save", Ok(json!({ "routine": stored })));
    assert_eq!(calls(&s, "crew_routine_run_now").len(), 1);
    let mut rt = runtime_with(s, DESKTOP);
    draw(&mut rt);
    assert!(says(&rt, "Now Rp 1.150.000"), "what is turned on next is still on screen");

    let mut s = filled();
    s.submit_routine(Then::Try);
    draft(&mut s).set_start(Start::Clock);
    answer(&mut s, "crew_page_try", Ok(found(ONE)));
    assert_eq!(saves(&s), 0, "it starts at a time now, which nobody tried");
}

#[test]
fn of_several_prices_a_person_picks_one() {
    let several = &[(1_150_000, "Rp 1.150.000", Some("Morning flight")), (985_000, "Rp 985.000", Some("Night flight"))];
    for size in [DESKTOP, PHONE] {
        let mut s = filled();
        s.submit_routine(Then::Close);
        answer(&mut s, "crew_page_try", Ok(found(several)));
        // High enough that no price is under the fold.
        let mut rt = runtime_with(s, (size.0, 1400.0));
        draw(&mut rt);
        assert!(says(&rt, "Pick the price to watch."), "{size:?}");
        rt.state.submit_routine(Then::Close);
        assert_eq!((looks(&rt.state), saves(&rt.state)), (1, 0));
        draw(&mut rt);
        tap(&mut rt, "crew-routine-price-1");
        assert!(!says(&rt, "Pick the price to watch."));
        rt.state.submit_routine(Then::Close);
        assert_eq!(calls(&rt.state, "crew_routine_save")[0].1["when"]["beside"], "Night flight");
    }
}

#[test]
fn a_price_that_reads_in_two_ways_says_how_troupe_read_it() {
    let export = |amount: i64, shown: &str, read: &str, beside: &str| {
        json!({"amount": amount, "currency": "USD", "shown": shown, "readAs": read, "beside": beside})
    };
    let several = [export(3_500, "$3.500", "$3,500", "200 kg"), export(6_200, "$6.200", "$6,200", "400 kg")];
    for (prices, said) in [(&several[..1], "Now $3.500, read as $3,500"), (&several[..], "read as $6,200 · 400 kg")] {
        let mut s = filled();
        s.look_at_page(None);
        answer(&mut s, "crew_page_try", Ok(json!({"changes": true, "preview": [], "prices": prices})));
        let mut rt = runtime_with(s, SMALL_PHONE);
        draw(&mut rt);
        assert!(says(&rt, said), "{said}");
    }
}

/// On a phone the buttons stay in reach and what came of a press on them may not.
#[test]
fn what_came_of_a_press_scrolls_into_sight() {
    for size in [PHONE, SMALL_PHONE] {
        let several = &[(1_150_000, "Rp 1.150.000", Some("Morning flight")), (985_000, "Rp 985.000", Some("Night flight"))];
        let mut rt = runtime_with(filled(), size);
        draw(&mut rt);
        rt.state.submit_routine(Then::Close);
        answer(&mut rt.state, "crew_page_try", Ok(found(several)));
        draw(&mut rt);
        rt.update_if(|s, tx| {
            s.page_shown_tick(tx);
            true
        });
        draw(&mut rt);
        let rect = |key: &str| rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).expect(key).rect;
        let ([_, y, _, h], foot) = (rect("crew-routine-price-0"), rect("crew-routine-foot"));
        assert!(y > 0.0 && y + h <= foot[1] + 0.5, "at {size:?} it is at {y}, and the buttons at {foot:?}");
    }
}

#[test]
fn where_a_short_address_leads_is_seen_before_it_is_turned_on() {
    let mut s = filled();
    type_address(&mut s, "ticket.example/s/7fk2");
    s.submit_routine(Then::Close);
    let mut there = found(ONE);
    there["foundAt"] = json!(TICKET);
    answer(&mut s, "crew_page_try", Ok(there));
    let mut rt = runtime_with(s, DESKTOP);
    draw(&mut rt);
    assert!(says(&rt, &format!("That address leads to {TICKET}, so Troupe watches that page.")));
    assert_eq!((dialog(&rt.state).page.url.text.as_str(), saves(&rt.state)), (TICKET, 0));
    rt.state.submit_routine(Then::Close);
    assert_eq!(calls(&rt.state, "crew_routine_save")[0].1["when"]["url"], TICKET);
}

#[test]
fn a_suggestion_shows_the_whole_address_and_looks_only_when_pressed() {
    for (leads, kind) in [(None, "crew_routine_approve"), (Some("https://ticket.example/other"), "crew_routine_save")] {
        let mut s = pages(&[watching(proposal("p"))]);
        s.open_routine("p");
        let mut rt = runtime_with(s, DESKTOP);
        rt.state.crew_routines_tick();
        draw(&mut rt);
        assert!(says(&rt, TICKET), "the whole address");
        assert_eq!(looks(&rt.state), 0);
        tap(&mut rt, "crew-routine-save");
        assert_eq!((looks(&rt.state), calls(&rt.state, "crew_routine_approve").len()), (1, 0));
        let mut there = found(ONE);
        there["foundAt"] = json!(leads);
        answer(&mut rt.state, "crew_page_try", Ok(there));
        draw(&mut rt);
        assert!(says(&rt, "Now Rp 1.150.000") && says(&rt, leads.unwrap_or(TICKET)));
        tap(&mut rt, "crew-routine-save");
        let sent = &calls(&rt.state, kind)[0].1;
        assert_eq!((&sent["routineId"], &sent["enabled"]), (&json!("p"), &json!(true)));
        assert_eq!(looks(&rt.state), 1);
    }
}

#[test]
fn a_form_that_is_closed_while_troupe_looks_waits_with_what_it_found() {
    let mut rt = runtime_with(filled(), DESKTOP);
    tap(&mut rt, "crew-routine-look");
    tap(&mut rt, "crew-routine-cancel");
    assert!(rt.state.crew_ui.routines.dialog.is_none());
    assert_eq!(toasted(&rt.state).as_deref(), Some("Troupe goes on looking at the page"));
    answer(&mut rt.state, "crew_page_try", Ok(found(ONE)));
    assert_eq!(toasted(&rt.state).as_deref(), Some("Troupe looked at the page"));
    assert!(rt.state.crew_ui.routines.dialog.is_none(), "it does not open by itself");
    rt.state.new_routine("mia");
    draw(&mut rt);
    assert!(says(&rt, "Now Rp 1.150.000"));
    assert_eq!(dialog(&rt.state).page.under.text, "900.000");
}

#[test]
fn an_answer_about_another_address_is_not_shown() {
    let mut s = filled();
    s.look_at_page(None);
    type_address(&mut s, "ticket.example/jakarta-medan");
    answer(&mut s, "crew_page_try", Ok(found(ONE)));
    assert!(dialog(&s).page.tried().is_none());
    s.submit_routine(Then::Close);
    assert_eq!(calls(&s, "crew_page_try")[1].1["url"], "https://ticket.example/jakarta-medan");
}

#[test]
fn a_lost_link_says_so_and_keeps_the_words() {
    let mut s = filled();
    s.submit_routine(Then::Close);
    answer(&mut s, "crew_page_try", Err((CLOSED, "closed")));
    let mut rt = runtime_with(s, DESKTOP);
    draw(&mut rt);
    assert!(says(&rt, "The connection dropped before the page answered. Try again."));
    assert_eq!(dialog(&rt.state).page.url.text, TICKET);
    tap(&mut rt, "crew-routine-look");
    assert_eq!(looks(&rt.state), 2);
    rt.state.crew_ui.routines.relink();
    draw(&mut rt);
    assert!(says(&rt, "The connection dropped before the page answered. Try again."), "a new link has no answer to the old question");
}

#[test]
fn each_reason_of_the_host_is_a_sentence_on_the_form() {
    use CrewPageProblem as P;
    let reasons = [
        ("page_address_refused", P::AddressRefused),
        ("page_gone", P::Gone),
        ("page_refuses", P::Refuses),
        ("page_sign_in_needed", P::SignInNeeded),
        ("page_needs_browser", P::NeedsBrowser),
        ("page_unreadable", P::Unreadable),
        ("page_no_answer", P::NoAnswer),
        ("page_of_a_newer_host", P::Unknown),
    ];
    for (code, problem) in reasons {
        for size in [DESKTOP, SMALL_PHONE] {
            let mut s = filled();
            s.submit_routine(Then::Close);
            refuse(&mut s, "crew_page_try", code);
            let mut rt = runtime_with(s, size);
            draw(&mut rt);
            assert!(says(&rt, &format!("{}.", problem_words(problem))), "{code} at {size:?}");
            assert!(!says(&rt, "words of the host") && !says(&rt, code));
            assert!(saves(&rt.state) == 0 && present(&rt, "crew-routine-look"));
        }
    }
}

#[test]
fn a_price_that_moved_before_it_was_turned_on_is_asked_for_again() {
    let mut s = filled();
    s.look_at_page(None);
    answer(&mut s, "crew_page_try", Ok(found(ONE)));
    s.submit_routine(Then::Close);
    refuse(&mut s, "crew_routine_save", "page_price_unclear");
    assert_eq!(looks(&s), 2, "the prices there are now");

    let mut s = filled();
    s.look_at_page(None);
    answer(&mut s, "crew_page_try", Ok(found(ONE)));
    s.submit_routine(Then::Close);
    refuse(&mut s, "crew_routine_save", "page_already_under");
    assert_eq!(dialog(&s).error.as_ref().map(|(field, _)| *field), Some(Field::Page(PagePart::Tell)));
    assert_eq!(looks(&s), 1);
}

/// A routine that is on, whose page has a problem since the last look.
pub(crate) fn stopped(problem: &str) -> Value {
    let mut out = looked("a");
    out["failing"] = json!(true);
    out["page"]["problem"] = json!(problem);
    out["page"].as_object_mut().expect("a page").remove("price");
    out
}

#[test]
fn a_page_that_moved_leads_to_the_new_address_with_one_press() {
    let there = "https://seats.example/jakarta-bali";
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(pages(&[stopped("page_moved")]), size);
        draw(&mut rt);
        assert!(says(&rt, "The page moved") && says(&rt, "See where"), "{size:?}");
        tap_settled(&mut rt, "crew-routine-failing-a-fix");
        assert_eq!(calls(&rt.state, "crew_page_try")[0].1, json!({"url": TICKET}));
        let mut found = found(ONE);
        found["foundAt"] = json!(there);
        answer(&mut rt.state, "crew_page_try", Ok(found));
        draw(&mut rt);
        assert!(says(&rt, &format!("That address leads to {there}, so Troupe watches that page.")));
        rt.state.submit_routine(Then::Close);
        assert_eq!(calls(&rt.state, "crew_routine_save")[0].1["when"]["url"], there);
    }
}

#[test]
fn a_price_that_went_from_its_place_is_picked_again() {
    let several = &[(1_150_000, "Rp 1.150.000", Some("Morning")), (985_000, "Rp 985.000", Some("Night"))];
    for problem in ["page_no_price", "page_price_unclear"] {
        let mut rt = runtime_with(pages(&[stopped(problem)]), DESKTOP);
        draw(&mut rt);
        assert!(says(&rt, "Pick again"), "{problem}");
        tap_settled(&mut rt, "crew-routine-failing-a-fix");
        answer(&mut rt.state, "crew_page_try", Ok(found(several)));
        draw(&mut rt);
        assert!(says(&rt, "Which price?"));
        tap(&mut rt, "crew-routine-price-0");
        rt.state.submit_routine(Then::Close);
        assert_eq!(calls(&rt.state, "crew_routine_save")[0].1["when"]["beside"], "Morning");
    }
}

/// One whose price got a second amount beside it, both with the same words or each with its own.
pub(crate) fn on_sale(old: Option<&str>, new: Option<&str>) -> Value {
    let mut out = stopped("page_price_unclear");
    out["page"]["prices"] = found(&[(1_150_000, "Rp 1.150.000", old), (850_000, "Rp 850.000", new)])["prices"].clone();
    out
}

#[test]
fn two_prices_are_both_named_and_one_press_leads_to_the_choice() {
    let named = "There are two prices now. Pick the one to watch.";
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(pages(&[on_sale(Some("Before"), Some("Today only"))]), size);
        draw(&mut rt);
        assert!(says(&rt, named) && says(&rt, "Rp 1.150.000 · Before") && says(&rt, "Rp 850.000 · Today only"), "{size:?}");
        tap_settled(&mut rt, "crew-routine-failing-a-fix");
        let both = &[(1_150_000, "Rp 1.150.000", Some("Before")), (850_000, "Rp 850.000", Some("Today only"))];
        answer(&mut rt.state, "crew_page_try", Ok(found(both)));
        draw(&mut rt);
        assert!(says(&rt, "Which price?"));
    }
    let mut s = State::default();
    page_scenes::panel_unclear_scene(&mut s);
    let mut rt = runtime_with(s, SMALL_PHONE);
    draw(&mut rt);
    let panel = rt.elements().into_iter().filter(|e| !e.exiting && e.path.contains("crew-routine-panel"));
    let panel: Vec<String> = panel.filter_map(|e| e.text).map(|words| words.replace('\u{a0}', " ")).collect();
    assert!(panel.iter().any(|words| words == "Done") && panel.iter().any(|words| words == named), "{panel:?}");
    assert!(!panel.iter().any(|words| words.contains("Failed") || words.contains("not clear")), "{panel:?}");
}

#[test]
fn a_row_of_a_page_that_is_gone_says_why_once() {
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        page_scenes::rows_scene(&mut s);
        let mut rt = runtime_with(s, size);
        draw(&mut rt);
        let line = "Changes at cafe.example, looked at every 3 hours, 08:00 to 20:00";
        assert!(words(&rt).iter().any(|words| words == line), "{:?}", words(&rt));
        assert!(says(&rt, "The page is gone") && !says(&rt, "Failed today"));
    }
}

#[test]
fn of_two_prices_with_the_same_words_the_form_shows_the_lower_one_and_save_begins_anew() {
    let mut rt = runtime_with(pages(&[on_sale(None, None)]), PHONE);
    draw(&mut rt);
    assert!(says(&rt, "Troupe can watch the lowest one."));
    tap_settled(&mut rt, "crew-routine-failing-a-fix");
    let both = &[(1_150_000, "Rp 1.150.000", None), (950_000, "Rp 950.000", None)];
    answer(&mut rt.state, "crew_page_try", Ok(found(both)));
    draw(&mut rt);
    assert!(says(&rt, "Now Rp 950.000") && says(&rt, "Rp 1.150.000 stands beside it. Troupe watches the lowest price."));
    rt.state.submit_routine(Then::Close);
    // The trigger is the same, and still the host has to hear that somebody chose.
    let approve = calls(&rt.state, "crew_routine_approve").pop().expect("a yes").1;
    assert_eq!(approve["enabled"], true);
    assert_eq!(saves(&rt.state), 0);
}

#[test]
fn two_prices_are_not_accepted_unseen_or_under_the_limit() {
    let mut s = pages(&[on_sale(None, None)]);
    s.edit_routine("a");
    s.submit_routine(Then::Close);
    assert_eq!(looks(&s), 1);
    // The lower one is under the limit of Rp 900.000, so a yes would end the watch at once.
    let both = &[(1_150_000, "Rp 1.150.000", None), (850_000, "Rp 850.000", None)];
    answer(&mut s, "crew_page_try", Ok(found(both)));
    s.submit_routine(Then::Close);
    assert_eq!(dialog(&s).error.as_ref().map(|error| error.1.as_str()), Some("It is under your limit already. Enter a lower one."));
    assert!(calls(&s, "crew_routine_approve").is_empty());
}

#[test]
fn one_that_cannot_be_turned_on_from_its_row_opens_where_the_way_on_is() {
    for problem in ["page_moved", "page_no_price", "page_price_unclear", "page_other_currency"] {
        let mut s = pages(&[over("a", Some("page_gone"))]);
        s.set_routine_enabled("a", true);
        refuse(&mut s, "crew_routine_approve", problem);
        assert!(dialog(&s).when_open && dialog(&s).turns_on, "{problem}");
        assert_eq!(looks(&s), 1, "{problem}");
    }
}

#[test]
fn a_price_under_the_limit_already_is_not_turned_on() {
    let mut rt = runtime_with(filled(), PHONE);
    draft(&mut rt.state).page.under = TextEdit::new("1.200.000");
    rt.state.submit_routine(Then::Close);
    answer(&mut rt.state, "crew_page_try", Ok(found(ONE)));
    draw(&mut rt);
    assert!(says(&rt, "It is under your limit already. Enter a lower one."));
    rt.state.submit_routine(Then::Close);
    assert_eq!(saves(&rt.state), 0);
}

#[test]
fn one_that_reached_its_price_says_so_and_is_watched_again_at_another() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(pages(&[over("a", None)]), size);
        draw(&mut rt);
        assert!(says(&rt, "Reached today") && !says(&rt, "Paused"), "{size:?}");
        tap(&mut rt, "crew-routine-a-again");
        assert_eq!(calls(&rt.state, "crew_routine_approve")[0].1, json!({"routineId": "a", "revision": 4, "enabled": true}));
        refuse(&mut rt.state, "crew_routine_approve", "page_already_under");
        draw(&mut rt);
        assert!(says(&rt, "It is under your limit already. Enter a lower one."), "the form is open there");
        draft(&mut rt.state).page.under = TextEdit::new("800.000");
        rt.state.submit_routine(Then::Close);
        let sent = &calls(&rt.state, "crew_routine_save")[0].1;
        assert_eq!((&sent["when"]["under"], &sent["enabled"]), (&json!(800_000), &json!(true)));
    }
}

#[test]
fn one_that_gave_up_says_since_when_and_why() {
    let mut s = pages(&[over("a", Some("page_gone"))]);
    s.open_routine("a");
    let mut rt = runtime_with(s, DESKTOP);
    draw(&mut rt);
    assert!(says(&rt, "Stopped looking today. The page is gone"));
    assert!(present(&rt, "crew-routine-panel-again") && !present(&rt, "crew-routine-panel-look"));
}

#[test]
fn look_now_asks_the_host_once_and_shows_its_answer() {
    for size in [DESKTOP, PHONE] {
        let mut s = pages(&[looked("a")]);
        s.open_routine("a");
        let mut rt = runtime_with(s, size);
        draw(&mut rt);
        assert!(says(&rt, TICKET) && says(&rt, "Rp 1.150.000 now"), "{size:?}");
        tap(&mut rt, "crew-routine-panel-look");
        rt.state.look_at_routine("a");
        assert_eq!(calls(&rt.state, "crew_page_look").len(), 1);
        assert_eq!(calls(&rt.state, "crew_page_look")[0].1, json!({"routineId": "a"}));
        let mut later = looked("a");
        later["page"]["price"] = json!({"amount": 990_000, "currency": "IDR", "shown": "Rp 990.000"});
        answer(&mut rt.state, "crew_page_look", Ok(json!({ "routine": later })));
        draw(&mut rt);
        assert!(says(&rt, "Rp 990.000 now"));
        rt.state.look_at_routine("a");
        assert_eq!(calls(&rt.state, "crew_page_look").len(), 2, "and it can be asked again");
        rt.state.crew_ui.routines.relink();
        rt.state.look_at_routine("a");
        assert_eq!(calls(&rt.state, "crew_page_look").len(), 3, "a new link has nothing on the wire");
    }
}

#[test]
fn a_device_that_may_only_look_sees_it_and_changes_nothing() {
    let mut s = pages(&[looked("a"), over("b", None)]);
    s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly);
    s.open_routine("a");
    let mut rt = runtime_with(s, DESKTOP);
    draw(&mut rt);
    assert!(says(&rt, TICKET) && says(&rt, "Rp 1.150.000 now"));
    rt.state.look_at_routine("a");
    rt.state.set_routine_enabled("b", true);
    rt.state.edit_routine("a");
    draw(&mut rt);
    rt.state.look_at_page(None);
    rt.state.submit_routine(Then::Close);
    for kind in ["crew_page_look", "crew_page_try", "crew_routine_approve", "crew_routine_save"] {
        assert!(calls(&rt.state, kind).is_empty(), "{kind}");
    }
}

#[test]
fn an_edit_of_the_words_looks_at_nothing_and_leaves_the_page_as_it_is() {
    let mut stored = looked("a");
    stored["when"]["later"] = json!({"kept": 1});
    let when = stored["when"].clone();
    let mut s = pages(&[stored]);
    s.edit_routine("a");
    assert!(dialog(&s).untouched());
    draft(&mut s).message = TextEdit::new("Other words.");
    s.submit_routine(Then::Close);
    assert_eq!(calls(&s, "crew_routine_save")[0].1["when"], when);
    assert_eq!(looks(&s), 0);
}

#[test]
fn a_kind_this_app_does_not_know_leaves_the_list_whole() {
    let mut odd = routine("odd");
    odd["name"] = json!("From later");
    odd["when"] = json!({"kind": "weather", "over": 30});
    odd["whenLabel"] = json!("When it rains");
    odd["page"] = json!("not what it was");
    let mut later = watching(routine("later"));
    later["name"] = json!("Another way to tell");
    later["when"]["tell"] = json!("stock_over");
    later["whenLabel"] = json!("When there are more than 3");
    later["page"] = json!({"lookedAt": "yesterday"});
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(pages(&[odd.clone(), looked("a"), later.clone()]), size);
        draw(&mut rt);
        for said in ["From later", "When it rains", "Rp 1.150.000 now", "Another way to tell", "When there are more than 3"] {
            assert!(says(&rt, said), "{said} at {size:?}");
        }
        rt.state.edit_routine("later");
        draw(&mut rt);
        assert!(dialog(&rt.state).untouched() && dialog(&rt.state).page.unread());
        rt.state.submit_routine(Then::Close);
        assert_eq!(saves(&rt.state), 0);
    }
}

#[test]
fn a_run_of_a_page_counts_no_things() {
    let mut s = pages(&[looked("a")]);
    let at = now() - 60_000;
    let run = json!({"runId": "r", "routineId": "a", "memberId": "mia", "routineName": "Ticket", "trigger": "event", "eventCount": 3,
        "scheduledFor": at, "startedAt": at, "finishedAt": at, "status": "succeeded", "summary": "The ticket is cheaper"});
    s.crew_ui.routines.fill(RunsOf::Member("mia".into()), &json!({ "runs": [run] }));
    let mut rt = runtime_with(s, DESKTOP);
    draw(&mut rt);
    assert!(says(&rt, "The ticket is cheaper") && !says(&rt, "3 new"));
}

/// The AI does not run when Troupe looks, so nothing may read as if it did.
#[test]
fn no_place_says_that_it_runs_every_hour() {
    let places: [fn(&mut State); 5] = [
        page_scenes::rows_scene,
        page_scenes::panel_scene,
        page_scenes::schedule_scene,
        page_scenes::schedule_all_scene,
        page_scenes::code_scene,
    ];
    for (n, place) in places.into_iter().enumerate() {
        for size in [(1440.0, 1600.0), (390.0, 1600.0)] {
            let mut s = State::default();
            place(&mut s);
            let mut rt = runtime_with(s, size);
            draw(&mut rt);
            assert!(says(&rt, "Ticket to Bali"), "place {n} at {size:?}");
            for said in words(&rt).iter().filter(|said| said.contains("very hour") || said.contains("very 3 hours")) {
                assert!(said.contains("looked at"), "place {n} at {size:?}: {said}");
            }
        }
    }
}

#[test]
fn the_form_fits_a_small_phone_and_a_finger() {
    let scenes: [fn(&mut State); 5] = [
        page_scenes::new_scene,
        page_scenes::prices_scene,
        page_scenes::changes_scene,
        page_scenes::failed_scene,
        page_scenes::suggested_found_scene,
    ];
    for (n, scene) in scenes.into_iter().enumerate() {
        for size in [SMALL_PHONE, PHONE] {
            let mut s = State::default();
            scene(&mut s);
            let mut rt = runtime_with(s, size);
            draw(&mut rt);
            let sheet = rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|key| key.starts_with("crew-routine-")));
            for e in sheet {
                let ([x, _, w, h], key) = (e.rect, e.key.unwrap_or_default());
                assert!(x >= -0.5 && x + w <= size.0 + 0.5, "scene {n}: {key} is at {x} and {w} wide at {size:?}");
                let pressed = ["crew-routine-look", "crew-routine-address", "crew-routine-under"].contains(&key.as_str());
                if pressed || key.starts_with("crew-routine-price-") {
                    assert!(h >= 43.5, "scene {n}: {key} is {h} high at {size:?}");
                }
            }
        }
    }
}
