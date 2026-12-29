//! The rules Today offers and what was done under the ones there are: what each button sends, what
//! the row says after each answer, when the counts are read, and a rule turned off in one place.

use client::ws::Output;
use model::crew::CrewPage;
use model::crew_activity::Filter;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsWatchName};

use crate::crew::about_state::AboutTab;
use crate::crew::done_alone::EVERY;
use crate::crew::initiative::NOT_ANSWERED;
use crate::crew::offers::{Answer, Stand};
use crate::crew_initiative_tests::{DESKTOP, PHONE, idea, open, text_of, update, wait, with};
use crate::crew_routines_tests::{answer, calls};
use crate::sync::CLOSED;
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

/// Tall enough for every part of Today to be in reach of a tap.
const TALL: [(f32, f32); 2] = [(1440.0, 1800.0), (390.0, 2600.0)];
const ANSWER: &str = "crew_rule_offer_answer";
const DONE: &str = "crew_done_alone";
const ENABLE: &str = "crew_rule_set_enabled";

fn offer(id: &str, last_at: i64) -> Value {
    json!({"id": id, "memberId": "leo", "label": "Label mail", "toolName": "mcp__gmail__label_mail",
        "mcpServer": "gmail", "yeses": 5, "lastAt": last_at})
}

fn rule(enabled: bool) -> Value {
    json!({"id": "r", "memberId": "leo", "label": "Label mail", "enabled": enabled, "offered": true, "uses": 8,
        "createdAt": 1, "lastUsedAt": 2, "match": {"toolName": "mcp__gmail__label_mail", "mcpServer": "gmail", "kind": "other"}})
}

fn offers(s: &mut State, offers: &[Value]) {
    s.apply(Output::WatchDelta {
        watch: WsWatchName::Crew,
        scope: "initiative".into(),
        delta: json!({"members": [{"memberId": "leo", "level": "suggest"}], "ideas": [], "offers": offers}),
    });
}

/// Today with `offers` from the host.
fn today(list: &[Value]) -> State {
    let mut s = with(&[]);
    offers(&mut s, list);
    s
}

fn stand(s: &State, id: &str) -> Option<Stand> {
    s.crew_ui.offers.rows.iter().find(|row| row.offer.id == id).map(|row| row.stand.clone())
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)))
}

/// Leo is on "Just do it".
fn just_does_it(s: &mut State) {
    let leo = s.crew.members.iter_mut().find(|m| m.id == "leo").expect("Leo");
    leo.rest.insert("approvals".into(), json!("allowAll"));
}

fn title(rt: &Runtime<State>, id: &str) -> String {
    text_of(rt, &format!("crew-offer-title-{id}")).unwrap_or_default()
}

/// What became of the question.
fn outcome(rt: &Runtime<State>, id: &str) -> String {
    text_of(rt, &format!("crew-offer-said-{id}")).unwrap_or_default()
}

fn done(rule_id: Option<&str>) -> Value {
    json!({"total": 9, "groups": [
        {"memberId": "leo", "ruleId": rule_id, "label": "Label mail", "count": 8, "lastAt": 2},
        {"memberId": "left", "label": "Read", "count": 1, "lastAt": 1},
    ]})
}

/// Today after the host said what was done alone, with the rule that let it.
fn done_today() -> State {
    let mut s = today(&[]);
    s.crew_rules_learned(&json!({"rules": [rule(true)]}));
    s.crew_initiative_tick();
    answer(&mut s, DONE, Ok(done(Some("r"))));
    s
}

fn requests_frame(s: &mut State) {
    s.apply(Output::WatchDelta {
        watch: WsWatchName::Crew,
        scope: "requests".into(),
        delta: json!({"requests": []}),
    });
}

/// A card alone under the box says nothing of what it is.
#[test]
fn an_offer_without_an_idea_has_the_heading_of_the_ideas() {
    for size in TALL {
        let headings = |rt: &Runtime<State>| {
            let all = rt.elements();
            all.iter().filter(|e| !e.exiting && e.text.as_deref() == Some("Ideas from your crew")).map(|e| e.rect[1]).collect::<Vec<_>>()
        };
        let rt = open(today(&[offer("a", 9)]), size);
        let title = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("crew-offer-title-a")).expect("the offer").rect;
        assert!(matches!(headings(&rt)[..], [y] if *y < title[1]), "at {size:?}");
        assert!(headings(&open(today(&[]), size)).is_empty(), "nothing is offered at {size:?}");
        let mut s = with(&[]);
        let delta = json!({"members": [{"memberId": "leo", "level": "suggest"}], "ideas": [idea("i")], "offers": [offer("a", 9)]});
        s.apply(Output::WatchDelta { watch: WsWatchName::Crew, scope: "initiative".into(), delta });
        assert_eq!(headings(&open(s, size)).len(), 1, "one heading for both at {size:?}");
    }
}

#[test]
fn an_offer_says_what_a_yes_covers_and_a_yes_makes_the_rule() {
    for size in TALL {
        let mut rt = open(today(&[offer("a", 9)]), size);
        assert_eq!(title(&rt, "a"), "You said yes 5 times to \"Label mail\" in Gmail. Should Leo do it without asking from now on?");
        let covers = text_of(&rt, "crew-offer-covers-a").expect("what a yes covers");
        assert!(covers.starts_with("Every time Leo uses \"Label mail\" in Gmail"), "{covers}");
        tap(&mut rt, "crew-offer-yes-a");
        tap(&mut rt, "crew-offer-yes-a");
        let sent = calls(&rt.state, ANSWER);
        assert_eq!(sent.len(), 1, "a second press sends nothing");
        assert_eq!(sent[0].1, json!({"offerId": "a", "answer": "accept"}));
        // The view that no longer has it can come before the reply.
        update(&mut rt, |s| offers(s, &[]));
        assert!(present(&rt, "crew-offer-yes-a"), "the answer is still on its way");
        update(&mut rt, |s| answer(s, ANSWER, Ok(json!({"rule": rule(true)}))));
        assert_eq!(outcome(&rt, "a"), "Done. You can stop this in About Leo.");
        assert!(title(&rt, "a").starts_with("You said yes 5 times"), "the question stays over it");
        assert!(!present(&rt, "crew-offer-yes-a") && !present(&rt, "crew-offer-covers-a"));
        tap(&mut rt, "crew-offer-about-a");
        assert_eq!(rt.state.crew_ui.about_tab, AboutTab::Initiative);
    }
}

#[test]
fn an_offer_for_files_names_the_folder() {
    let mut files = offer("f", 9);
    for (key, value) in [("label", json!("Edit")), ("toolName", json!("Edit")), ("mcpServer", Value::Null), ("allFilesInFolder", json!(true))] {
        files[key] = value;
    }
    let rt = open(today(&[files]), DESKTOP);
    let covers = text_of(&rt, "crew-offer-covers-f").expect("what a yes covers");
    assert!(covers.contains("every file in the folder of Leo's chat") && covers.contains("still ask"), "{covers}");
}

#[test]
fn keep_asking_makes_no_rule_and_comes_back_only_after_more_yeses() {
    let mut rt = open(today(&[offer("a", 9)]), TALL[0]);
    tap(&mut rt, "crew-offer-keep-a");
    assert_eq!(calls(&rt.state, ANSWER)[0].1["answer"], "keep_asking");
    update(&mut rt, |s| answer(s, ANSWER, Ok(json!({}))));
    assert_eq!(outcome(&rt, "a"), "Leo goes on asking.");
    update(&mut rt, |s| offers(s, &[offer("a", 9)]));
    assert_eq!(outcome(&rt, "a"), "Leo goes on asking.", "a view from before the answer");
    update(&mut rt, |s| offers(s, &[offer("a", 20)]));
    assert!(present(&rt, "crew-offer-yes-a"), "ten yeses later");
}

#[test]
fn a_device_that_may_not_approve_reads_why_and_has_no_yes() {
    let mut s = today(&[offer("a", 9)]);
    s.crew_ui.approvals.view_only = true;
    s.answer_offer("a", Answer::Accept);
    assert!(calls(&s, ANSWER).is_empty());
    let mut rt = open(s, TALL[0]);
    assert!(!present(&rt, "crew-offer-yes-a"));
    assert_eq!(text_of(&rt, "crew-offer-readonly-a").as_deref(), Some(model::crew_requests::READ_ONLY_COPY));
    tap(&mut rt, "crew-offer-keep-a");
    assert_eq!(calls(&rt.state, ANSWER).len(), 1, "keeping things as they are needs no right to approve");

    // The host is the first to say so.
    let mut rt = open(today(&[offer("a", 9)]), TALL[0]);
    tap(&mut rt, "crew-offer-yes-a");
    update(&mut rt, |s| answer(s, ANSWER, Err(("APPROVE_NOT_ALLOWED", ""))));
    assert!(!present(&rt, "crew-offer-yes-a") && present(&rt, "crew-offer-readonly-a"));

    let mut s = today(&[offer("a", 9)]);
    s.crew.read_only = true;
    let rt = open(s, TALL[0]);
    assert!(present(&rt, "crew-offer-a") && !present(&rt, "crew-offer-keep-a"));
}

#[test]
fn an_offer_that_went_away_keeps_its_place_and_says_so() {
    let mut rt = open(today(&[offer("a", 9), offer("b", 8)]), TALL[0]);
    update(&mut rt, |s| offers(s, &[offer("b", 8)]));
    assert_eq!(outcome(&rt, "a"), "This question isn't open any more.");
    update(&mut rt, |s| {
        s.crew_rules_learned(&json!({"rules": [rule(true)]}));
    });
    assert_eq!(outcome(&rt, "a"), "Leo does this without asking now. You can stop it in About Leo.", "someone else said yes");
    // One the host refuses before its view arrives.
    wait(&mut rt, 1.0);
    tap(&mut rt, "crew-offer-keep-b");
    update(&mut rt, |s| answer(s, ANSWER, Err(("not_found", ""))));
    assert_eq!(stand(&rt.state, "b"), Some(Stand::Gone));
    update(&mut rt, |s| s.open_crew_page(CrewPage::Schedule));
    update(&mut rt, |s| s.open_crew_page(CrewPage::Today));
    assert!(!present(&rt, "crew-offers"), "the next visit has only what is open");
}

#[test]
fn an_answer_the_link_lost_is_tried_again_as_the_same_one() {
    let mut rt = open(today(&[offer("a", 9)]), TALL[0]);
    tap(&mut rt, "crew-offer-yes-a");
    update(&mut rt, |s| answer(s, ANSWER, Err((CLOSED, ""))));
    assert!(present(&rt, "crew-offer-error-a"));
    tap(&mut rt, "crew-offer-yes-a");
    let sent = calls(&rt.state, ANSWER);
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].2, sent[1].2, "one yes");
    update(&mut rt, |s| answer(s, ANSWER, Err((CLOSED, ""))));
    tap(&mut rt, "crew-offer-keep-a");
    let sent = calls(&rt.state, ANSWER);
    assert_ne!(sent[1].2, sent[2].2, "another answer is another command");
}

#[test]
fn an_answer_refused_after_today_was_left_says_so_in_a_toast() {
    let mut s = today(&[offer("a", 9)]);
    s.answer_offer("a", Answer::Accept);
    s.open_crew_page(CrewPage::Schedule);
    s.crew_initiative_tick();
    answer(&mut s, ANSWER, Err(("CREW_FAILED", "The disk is full")));
    let titles: Vec<_> = s.toasts.visible().iter().map(|toast| toast.title.clone()).collect();
    assert_eq!(titles, ["Could not save your answer about Leo"]);
}

#[test]
fn a_press_on_a_row_that_just_moved_is_not_an_answer() {
    let mut rt = runtime_with(today(&[offer("a", 9)]), TALL[0]);
    tap(&mut rt, "crew-offer-yes-a");
    assert!(calls(&rt.state, ANSWER).is_empty(), "it has only just come there");
    wait(&mut rt, 1.0);
    tap(&mut rt, "crew-offer-yes-a");
    assert_eq!(calls(&rt.state, ANSWER).len(), 1);
}

#[test]
fn offers_stand_under_the_ideas_in_the_order_they_came() {
    let mut s = with(&[idea("i")]);
    s.apply(Output::WatchDelta {
        watch: WsWatchName::Crew,
        scope: "initiative".into(),
        delta: json!({"members": [], "ideas": [idea("i")], "offers": [offer("a", 9)]}),
    });
    offers(&mut s, &[offer("b", 10), offer("a", 9)]);
    let ids: Vec<_> = s.crew_ui.offers.rows.iter().map(|row| row.offer.id.clone()).collect();
    assert_eq!(ids, ["a", "b"], "a new one does not push the first down");
}

#[test]
fn what_was_done_alone_is_read_with_today_and_at_most_every_five_seconds() {
    let mut s = today(&[]);
    s.crew_initiative_tick();
    s.crew_initiative_tick();
    assert_eq!(calls(&s, DONE).len(), 1);
    let since = calls(&s, DONE)[0].1["since"].as_i64().expect("since");
    assert_eq!(since, crate::ids::day_start(crate::ids::now_ms()) as i64);
    answer(&mut s, DONE, Ok(done(None)));
    requests_frame(&mut s);
    s.crew_initiative_tick();
    assert_eq!(calls(&s, DONE).len(), 1, "too soon after the last one");
    s.now += EVERY;
    s.crew_initiative_tick();
    s.crew_initiative_tick();
    assert_eq!(calls(&s, DONE).len(), 2);
    answer(&mut s, DONE, Err((CLOSED, "")));
    s.now += EVERY;
    s.crew_initiative_tick();
    assert_eq!(calls(&s, DONE).len(), 3, "the link lost that one");
    answer(&mut s, DONE, Err(("not_implemented", "")));
    requests_frame(&mut s);
    s.now += EVERY;
    s.crew_initiative_tick();
    assert_eq!(calls(&s, DONE).len(), 3, "an older host is asked once");
}

#[test]
fn boot_reads_nothing_of_what_was_done_alone() {
    let mut s = State::default();
    crew::today_waiting_scene(&mut s);
    s.session.status = client::link::Status::Live;
    s.crew_initiative_tick();
    assert!(calls(&s, DONE).is_empty(), "not before the host sent the crew's initiative");
}

#[test]
fn today_lists_who_did_what_and_its_menu_turns_the_rule_off_everywhere() {
    for size in TALL {
        let mut rt = open(done_today(), size);
        assert!(present(&rt, "crew-done-r"), "Leo's");
        assert!(!present(&rt, "crew-done-left-Read"), "someone who left has no row");
        assert!(["Label mail", "8 times"].iter().all(|words| rt.elements().iter().any(|e| e.text.as_deref() == Some(words))));
        assert!(!rt.elements().iter().any(|e| e.text.as_deref() == Some("Undo")), "nothing here can be undone");
        tap_settled(&mut rt, "crew-done-more-r");
        assert!(says(&rt, "Covers every \"Label mail\" in Gmail"), "what the label can hide");
        assert!(says(&rt, "Ask me again"));
        tap_settled(&mut rt, "crew-done-menu-item3");
        assert_eq!(calls(&rt.state, ENABLE)[0].1, json!({"ruleId": "r", "enabled": false}));
        update(&mut rt, |s| answer(s, ENABLE, Ok(json!({"rules": [rule(false)]}))));
        assert_eq!(rt.state.toasts.visible().len(), 1, "no switch shows it here");
        let on = |s: &State| s.crew_ui.approval_settings.shown_rules().any(|(rule, on)| rule.id == "r" && on);
        assert!(!on(&rt.state));
        update(&mut rt, |s| s.open_member_initiative("leo"));
        assert!(present(&rt, "crew-rule-switch-r"), "the same rule in About");
    }
}

#[test]
fn the_times_of_every_block_on_today_end_alike() {
    let rt = open(done_today(), DESKTOP);
    let all = rt.elements();
    let rect = |key: &str| all.iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no {key}")).rect;
    let (block, line, more) = (rect("crew-today-alone"), rect("crew-done-r"), rect("crew-done-more-r"));
    let ends = line[0] + line[2];
    assert!((ends - block[0] - block[2]).abs() < 0.5, "the row is as wide as its block: {line:?} in {block:?}");
    // The button takes a press from 8 pt around what is drawn.
    // Edges land on whole pixels, each for itself, so the two can be 1 pt apart.
    assert!(more[0] + 9.0 >= ends && more[0] + more[2] <= DESKTOP.0, "its menu stands beside it: {more:?}");
}

#[test]
fn a_rule_that_could_not_be_turned_off_from_today_says_so() {
    let mut s = done_today();
    s.stop_allowing("r");
    answer(&mut s, ENABLE, Err(("CREW_FAILED", "")));
    assert_eq!(s.toasts.visible().len(), 1);
    assert!(s.crew_ui.approval_settings.shown_rules().all(|(_, on)| on));
}

#[test]
fn show_all_is_activity_and_on_a_phone_a_page_first() {
    let mut rt = open(done_today(), DESKTOP);
    tap(&mut rt, "crew-done-all");
    assert_eq!((&rt.state.crew.crew_page, rt.state.crew_ui.feeds.filter), (&CrewPage::Activity, Filter::Sent));

    let mut rt = open(done_today(), PHONE);
    update(&mut rt, |s| s.show_done_page(true));
    assert!(present(&rt, "crew-done-page") && !present(&rt, "crew-today"));
    assert_eq!(text_of(&rt, "crew-done-total").as_deref(), Some("Today · 8"));
    tap(&mut rt, "crew-done-back");
    assert!(present(&rt, "crew-today") && !present(&rt, "crew-done-page"));
    update(&mut rt, |s| s.show_done_page(true));
    tap(&mut rt, "crew-done-activity");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Activity);
    update(&mut rt, |s| s.open_crew_page(CrewPage::Today));
    assert!(present(&rt, "crew-today"), "Today opens as itself");
}

#[test]
fn a_members_own_rules_say_what_they_cover_and_share_their_switch_with_settings() {
    for size in TALL {
        let mut s = State::default();
        crew::own_rules_scene(&mut s);
        s.session.status = client::link::Status::Live;
        let mut rt = runtime_with(s, size);
        assert!(says(&rt, "What Leo does without asking"));
        assert!(says(&rt, "Covers every command"), "the label names one command");
        assert!(says(&rt, "Covers changing files in the folder of the chat"));
        assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Changing files")), "as Today names it");
        assert!(says(&rt, "These count in your chat and in every group. Turn one off"));
        assert!(!present(&rt, "crew-rule-rows"), "that is Bima's");
        tap(&mut rt, "crew-rule-switch-label");
        assert_eq!(calls(&rt.state, ENABLE)[0].1, json!({"ruleId": "label", "enabled": false}));
        assert!(rt.state.toasts.visible().is_empty());
        tap(&mut rt, "crew-own-all");
        assert!(present(&rt, "crew-rule-rows"), "everyone's");
        let off = rt.state.crew_ui.approval_settings.shown_rules().any(|(rule, on)| rule.id == "label" && !on);
        assert!(off, "off in both places");
    }
}

#[test]
fn a_members_tab_reads_the_counts_of_this_moment() {
    let mut s = done_today();
    let before = calls(&s, "crew_rules").len();
    s.open_member_initiative("leo");
    s.crew_initiative_tick();
    s.crew_initiative_tick();
    assert_eq!(calls(&s, "crew_rules").len(), before + 1);
    let mut used = rule(true);
    used["uses"] = json!(9);
    answer(&mut s, "crew_rules", Ok(json!({"rules": [used]})));
    assert_eq!(s.crew_ui.approval_settings.rules[0].uses, Some(9));
}

#[test]
fn a_phones_tab_strip_shows_the_tab_a_page_opened_on() {
    let mut s = State::default();
    crew::own_rules_scene(&mut s);
    let mut rt = runtime_with(s, PHONE);
    rt.update_if(|s, tx| {
        s.about_tab_poll(tx);
        true
    });
    rt.settle_all();
    rt.frame(0.1);
    let all = rt.elements();
    let tab = all.iter().find(|e| e.key.as_deref() == Some("crew-about-tab-initiative")).expect("the tab").rect;
    assert!(tab[0] >= 0.0 && tab[0] + tab[2] <= PHONE.0, "{tab:?}");
}

#[test]
fn a_member_on_just_do_it_is_never_said_to_ask_again() {
    for size in TALL {
        let mut s = done_today();
        just_does_it(&mut s);
        let mut rt = open(s, size);
        update(&mut rt, |s| s.stop_allowing("r"));
        update(&mut rt, |s| answer(s, ENABLE, Ok(json!({"rules": [rule(false)]}))));
        let toast = rt.state.toasts.visible()[0].clone();
        assert_eq!(toast.title, "Leo may still act without asking");
        assert!(toast.description.is_some_and(|words| words.contains("under Brain. Leo now asks only in groups that ask first")));
        tap_settled(&mut rt, "crew-done-more-r");
        assert!(says(&rt, "Stopped. Leo asks only in groups that ask first.") && !says(&rt, "asks again"));
        tap_settled(&mut rt, "crew-done-menu-item3");
        assert_eq!(rt.state.crew_ui.about_tab, AboutTab::Brain);

        update(&mut rt, |s| s.open_member_initiative("leo"));
        assert!(says(&rt, "Leo asks again in groups that ask first"));
        update(&mut rt, |s| {
            s.crew_rules_learned(&json!({"rules": []}));
        });
        assert!(present(&rt, "crew-own-just-do-it") && !present(&rt, "crew-own-empty"));
        tap(&mut rt, "crew-own-brain");
        assert_eq!(rt.state.crew_ui.about_tab, AboutTab::Brain);
    }
}

#[test]
fn a_stop_the_link_lost_is_not_called_refused_and_settles_with_the_next_view() {
    let mut s = done_today();
    s.stop_allowing("r");
    answer(&mut s, ENABLE, Err((CLOSED, "")));
    let toast = s.toasts.visible()[0].clone();
    assert_eq!((toast.title.as_str(), toast.description.as_deref()), ("This may not have changed", Some(NOT_ANSWERED)));
    assert_eq!(s.crew_ui.approval_settings.rule_errors["r"].why, NOT_ANSWERED);
    s.crew_rules_learned(&json!({"rules": [rule(true)]}));
    assert!(s.crew_ui.approval_settings.rule_errors.contains_key("r"), "still on");
    s.crew_rules_learned(&json!({"rules": [rule(false)]}));
    assert!(s.crew_ui.approval_settings.rule_errors.is_empty(), "it was turned off after all");
}

#[test]
fn the_same_computer_keeps_an_answer_on_its_way_and_another_one_starts_empty() {
    let sent = || {
        let mut s = done_today();
        offers(&mut s, &[offer("a", 9)]);
        s.answer_offer("a", Answer::Accept);
        let command = calls(&s, ANSWER)[0].2.clone();
        (s, command)
    };
    let (mut s, command) = sent();
    s.crew.host = Some(s.crew_computer());
    s.begin();
    assert!(matches!(stand(&s, "a"), Some(Stand::Sending(Answer::Accept, _))));
    s.crew_offer_reply("a", Err(WsError { code: CLOSED.into(), message: String::new(), details: None }));
    offers(&mut s, &[offer("a", 9)]);
    s.answer_offer("a", Answer::Accept);
    assert_eq!(calls(&s, ANSWER).last().expect("the second try").2, command, "one yes");
    assert_eq!(s.crew_ui.done.groups.len(), 2, "what was read stays until it is read again");

    let (mut s, _) = sent();
    s.crew.host = Some("another-computer".into());
    s.begin();
    assert!(s.crew_ui.offers.rows.is_empty() && s.crew_ui.done.groups.is_empty());
}

#[test]
fn keep_asking_and_settings_say_where_a_member_on_just_do_it_still_asks() {
    let mut s = today(&[offer("a", 9)]);
    just_does_it(&mut s);
    s.crew_rules_learned(&json!({"rules": [rule(true)]}));
    let mut rt = open(s, TALL[0]);
    tap(&mut rt, "crew-offer-keep-a");
    update(&mut rt, |s| answer(s, ANSWER, Ok(json!({}))));
    assert_eq!(outcome(&rt, "a"), "Leo asks only in groups that ask first.");
    let words = "A teammate on \"Without asking\" then asks only in groups that ask first.";
    update(&mut rt, State::open_crew_approvals);
    assert!(says(&rt, words) && says(&rt, "Acts without asking, except in groups that ask first"));
    update(&mut rt, |s| s.crew.members.iter_mut().for_each(|m| drop(m.rest.remove("approvals"))));
    assert!(!says(&rt, words) && says(&rt, "that teammate asks again next time"));
}

#[test]
fn another_computer_is_not_opened_over_a_yes_without_a_word() {
    let mut s = today(&[offer("a", 9)]);
    assert!(!s.crew_has_unanswered());
    s.answer_offer("a", Answer::Accept);
    assert!(s.crew_has_unanswered(), "on its way");
    answer(&mut s, ANSWER, Err((CLOSED, "")));
    assert!(s.crew_has_unanswered(), "lost, so it may have arrived");
    s.answer_offer("a", Answer::Accept);
    answer(&mut s, ANSWER, Ok(json!({"rule": rule(true)})));
    assert!(!s.crew_has_unanswered());
}
