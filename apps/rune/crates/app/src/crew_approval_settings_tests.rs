//! Crew Settings → Approvals: what the page reads and when, the commands its controls send,
//! and what is left on a host that does not know them.

use client::ws::{Command, Output};
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType, WsWatchName};

use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};
use model::crew::CrewPage;
use model::crew_requests::Act;
use model::crew_rules::Support;

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);

fn scene() -> State {
    let mut s = State::default();
    crew::approval_settings_scene(&mut s);
    s
}

/// Crew on Today, linked, with nothing about approvals read yet.
fn before_settings() -> State {
    let mut s = State::default();
    crew::members_scene(&mut s);
    s.first_run.remote_policy = Some("unrestricted".into());
    s.troupe_connect.notice_host_writes = Some(true);
    s
}

fn raw(s: &State, want: &str) -> Vec<(u64, Value, Option<String>)> {
    s.session
        .sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::RawCall { call, kind, payload, command_id } if kind == want => {
                Some((*call, payload.clone(), command_id.clone()))
            }
            _ => None,
        })
        .collect()
}

fn lists(s: &State) -> Vec<u64> {
    s.session
        .sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind: WsRequestType::DevicesList, .. } => Some(*call),
            _ => None,
        })
        .collect()
}

fn ok(s: &mut State, call: u64, value: Value) {
    s.apply(Output::Reply { call, result: Ok(Some(value)) });
}

fn refuse(s: &mut State, call: u64, code: &str) {
    s.apply(Output::Reply {
        call,
        result: Err(WsError { code: code.into(), message: String::new(), details: None }),
    });
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().iter().filter(|e| !e.exiting).filter_map(|e| e.text.clone()).collect()
}

/// The request ledger the approval cards watch, with nothing waiting.
fn ledger_frame(s: &mut State) {
    s.apply(Output::WatchDelta {
        watch: WsWatchName::Crew,
        scope: "requests".into(),
        delta: json!({"requests": []}),
    });
}

fn rect(rt: &Runtime<State>, what: &str, is: impl Fn(&rune::ElementInfo) -> bool) -> [f32; 4] {
    rt.elements().iter().find(|&e| !e.exiting && is(e)).unwrap_or_else(|| panic!("{what} shows")).rect
}

fn keyed(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rect(rt, key, |e| e.key.as_deref() == Some(key))
}

fn words(rt: &Runtime<State>, starts: &str) -> [f32; 4] {
    rect(rt, starts, |e| e.text.as_deref().is_some_and(|t| t.starts_with(starts)))
}

fn inside(inner: [f32; 4], outer: [f32; 4]) -> bool {
    inner[0] >= outer[0] && inner[0] + inner[2] <= outer[0] + outer[2]
}

fn device(id: &str, extra: Value) -> Value {
    let mut d = json!({"id": id, "name": id, "platform": "iOS", "firstSeen": 1, "lastSeen": 2,
        "access": "full-control", "approval": "approved", "revoked": false});
    for (k, v) in extra.as_object().expect("fields") {
        d[k] = v.clone();
    }
    d
}

#[test]
fn the_page_reads_when_it_opens_and_not_before() {
    let mut s = before_settings();
    s.crew_approval_settings_tick();
    assert!(raw(&s, "crew_rules").is_empty() && lists(&s).is_empty());
    s.open_crew_page(CrewPage::Settings);
    assert_eq!(raw(&s, "crew_rules").len(), 1);
    assert_eq!(raw(&s, "crew_always_asks").len(), 1);
    assert_eq!(lists(&s).len(), 1);
    assert!(s.settings_window().is_none(), "the app's Settings window stays closed");
    s.crew_approval_settings_tick();
    assert_eq!(raw(&s, "crew_rules").len(), 1, "the tick asks once");
    s.leave_crew_settings();
    assert_eq!(s.crew.crew_page, CrewPage::Today);
}

#[test]
fn devices_wait_for_the_remote_policy() {
    let mut s = before_settings();
    s.first_run.remote_policy = None;
    s.open_crew_page(CrewPage::Settings);
    assert!(lists(&s).is_empty());
    s.first_run.remote_policy = Some("unrestricted".into());
    s.crew_approval_settings_tick();
    assert_eq!(lists(&s).len(), 1);
}

#[test]
fn the_switch_sends_one_command_and_shows_the_change_at_once() {
    let mut rt = runtime_with(scene(), DESKTOP);
    tap(&mut rt, "crew-rule-switch-r-leo");
    tap(&mut rt, "crew-rule-switch-r-leo");
    let sent = raw(&rt.state, "crew_rule_set_enabled");
    assert_eq!(sent.len(), 1, "a second press waits for the host");
    assert_eq!(sent[0].1, json!({"ruleId": "r-leo", "enabled": false}));
    assert!(sent[0].2.as_ref().is_some_and(|id| !id.is_empty()), "a command id");
    let on = |s: &State| s.crew_ui.approval_settings.shown_rules().find(|(r, _)| r.id == "r-leo").map(|(_, on)| on);
    assert_eq!(on(&rt.state), Some(false));
    refuse(&mut rt.state, sent[0].0, "CREW_WRITE_FAILED");
    assert_eq!(on(&rt.state), Some(true), "a refusal puts it back");
    assert!(rt.state.crew_ui.approval_settings.rule_errors.contains_key("r-leo"));
}

#[test]
fn delete_sends_a_command_and_takes_the_hosts_list() {
    let mut s = scene();
    s.crew_rule_delete("r-mia");
    let sent = raw(&s, "crew_rule_delete");
    assert_eq!(sent[0].1, json!({"ruleId": "r-mia"}));
    assert!(sent[0].2.is_some());
    assert_eq!(s.crew_ui.approval_settings.shown_rules().count(), 3);
    ok(&mut s, sent[0].0, json!({"rules": []}));
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-rules-empty"));
}

#[test]
fn the_crew_view_keeps_the_rules_live() {
    let mut s = scene();
    s.crew_watched(json!({"members": [], "rules": [{"id":"new","memberId":"leo","label":"New one","enabled":true}]}));
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-rule-new") && !present(&rt, "crew-rule-r-leo"));
}

#[test]
fn an_older_host_keeps_the_page_without_controls() {
    let mut s = before_settings();
    s.open_crew_page(CrewPage::Settings);
    for kind in ["crew_rules", "crew_always_asks"] {
        let call = raw(&s, kind)[0].0;
        refuse(&mut s, call, "not_implemented");
    }
    let mut rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-rules-older") && present(&rt, "crew-always-older"));
    assert!(present(&rt, "crew-approver-host"));
    tap(&mut rt, "crew-rules-older-retry");
    assert_eq!((raw(&rt.state, "crew_rules").len(), raw(&rt.state, "crew_always_asks").len()), (2, 2), "Check again asks once more");
    assert!(!present(&rt, "crew-rules-older"));

    let mut s = scene();
    s.crew_rule_set_enabled("r-leo", false);
    let call = raw(&s, "crew_rule_set_enabled")[0].0;
    refuse(&mut s, call, "not_implemented");
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-rule-r-leo") && !present(&rt, "crew-rule-switch-r-leo"));
}

#[test]
fn this_computer_always_approves_and_has_no_control() {
    let rt = runtime_with(scene(), DESKTOP);
    assert!(present(&rt, "crew-approver-host") && !present(&rt, "crew-approver-host-choice"));
    let words = texts(&rt);
    assert!(words.iter().any(|w| w == "Your computer") && words.iter().any(|w| w == "Always"));
}

#[test]
fn a_device_choice_sends_can_approve_with_a_command_id() {
    let mut rt = runtime_with(scene(), DESKTOP);
    tap(&mut rt, "crew-approver-kasir-approve");
    let sent = raw(&rt.state, "device_set_can_approve");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1, json!({"deviceId": "kasir", "canApprove": true}));
    assert!(sent[0].2.is_some());
    ok(&mut rt.state, sent[0].0, device("kasir", json!({"canApprove": true})));
    assert!(rt.state.crew_ui.approval_settings.approvers.contains("kasir"));
    assert_eq!(lists(&rt.state).len(), 1, "the list is read again");
}

#[test]
fn this_device_cannot_change_itself() {
    let mut s = scene();
    s.device_trust.list.current_device_id = Some("kasir".into());
    let mut rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-approver-kasir-choice"));
    assert!(texts(&rt).iter().any(|w| w.starts_with("This is the device you're on")));
    tap(&mut rt, "crew-approver-kasir-approve");
    rt.state.device_set_can_approve("kasir", true);
    assert!(raw(&rt.state, "device_set_can_approve").is_empty());
}

#[test]
fn without_can_approve_an_older_host_shows_only_the_access() {
    let mut s = before_settings();
    s.open_crew_page(CrewPage::Settings);
    let call = lists(&s)[0];
    ok(&mut s, call, json!([device("dina", json!({})), device("tab", json!({"access": "view-only"}))]));
    let probe = raw(&s, "device_set_can_approve");
    assert_eq!(probe.len(), 1);
    assert_eq!(probe[0].1, json!({}), "it names no device, so it can change none");
    refuse(&mut s, probe[0].0, "not_implemented");
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-approver-dina-access") && !present(&rt, "crew-approver-dina-choice"));
    let words = texts(&rt);
    assert!(words.iter().any(|w| w == "Full control") && words.iter().any(|w| w == "Watch only"));
}

/// The host leaves `canApprove` out when it is false, so the last device turned off must not
/// lose the control that turns it back on.
#[test]
fn with_every_device_off_a_newer_host_still_offers_the_choice() {
    let mut s = before_settings();
    s.open_crew_page(CrewPage::Settings);
    let call = lists(&s)[0];
    ok(&mut s, call, json!([device("dina", json!({}))]));
    let probe = raw(&s, "device_set_can_approve")[0].0;
    refuse(&mut s, probe, "VALIDATION_ERROR");
    assert_eq!(s.crew_ui.approval_settings.approve_support, Support::Yes);
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-approver-dina-choice"));
}

#[test]
fn a_host_that_marks_a_device_is_not_asked() {
    let mut s = before_settings();
    s.open_crew_page(CrewPage::Settings);
    let call = lists(&s)[0];
    ok(&mut s, call, json!([device("dina", json!({"canApprove": true}))]));
    assert!(raw(&s, "device_set_can_approve").is_empty());
    assert_eq!(s.crew_ui.approval_settings.approve_support, Support::Yes);
}

#[test]
fn the_phone_page_has_every_section_and_control() {
    let rt = runtime_with(scene(), PHONE);
    for key in ["crew-rule-switch-r-leo", "crew-rule-open-r-leo", "crew-always-payments", "crew-approver-dina-choice"] {
        assert!(present(&rt, key), "{key}");
    }
}

#[test]
fn a_phone_wraps_the_empty_line_inside_its_card() {
    let mut s = scene();
    s.crew_ui.approval_settings.rules.clear();
    let rt = runtime_with(s, PHONE);
    let (line, card) = (words(&rt, "Nobody is set to act without asking."), keyed(&rt, "crew-rules-card"));
    assert!(inside(line, card), "{line:?} runs out of {card:?}");
    assert!(line[3] >= 40.0, "more than one 20 px line: {line:?}");
}

#[test]
fn a_phone_puts_the_choice_under_the_device_name() {
    let rt = runtime_with(scene(), PHONE);
    let (name, choice) = (words(&rt, "Dina's iPhone"), keyed(&rt, "crew-approver-dina-choice"));
    assert!(name[3] < 40.0, "the name keeps to one line: {name:?}");
    assert!(choice[1] >= name[1] + name[3], "{choice:?} is under {name:?}");
    assert!(inside(choice, keyed(&rt, "crew-approvers-card")));
}

/// The approval cards and this page read the same two lists.
#[test]
fn a_link_asks_once_for_the_cards_and_the_page() {
    for page_first in [true, false] {
        let mut s = before_settings();
        if page_first {
            s.open_crew_page(CrewPage::Settings);
            ledger_frame(&mut s);
        } else {
            ledger_frame(&mut s);
            s.open_crew_page(CrewPage::Settings);
        }
        let (rules, always) = (raw(&s, "crew_rules"), raw(&s, "crew_always_asks"));
        assert_eq!((rules.len(), always.len()), (1, 1), "page first: {page_first}");
        ok(&mut s, rules[0].0, json!({"rules": [{"id":"r","memberId":"leo","label":"Replies","match":{"toolName":"send"},"enabled":true}]}));
        ok(&mut s, always[0].0, json!([{"id":"payments","label":"Paying"}]));
        assert_eq!(s.crew_ui.approval_settings.rules.len(), 1);
        assert_eq!(s.crew_ui.approvals.saved_rules.len(), 1);
        assert_eq!(s.crew_ui.approval_settings.always.len(), 1);
        assert_eq!(s.crew_ui.approvals.always_asks.len(), 1);
        s.leave_crew_settings();
        s.open_crew_page(CrewPage::Settings);
        assert_eq!(raw(&s, "crew_rules").len(), 1, "opening it again reads nothing new");
    }
}

#[test]
fn try_again_reads_both_lists_again() {
    let mut s = before_settings();
    s.open_crew_page(CrewPage::Settings);
    for kind in ["crew_rules", "crew_always_asks"] {
        let call = raw(&s, kind)[0].0;
        refuse(&mut s, call, "INTERNAL");
    }
    s.crew_approval_settings_tick();
    assert_eq!(raw(&s, "crew_rules").len(), 1, "a failure is not asked again by itself");
    let mut rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-always-failed"));
    tap(&mut rt, "crew-rules-failed-retry");
    assert_eq!(raw(&rt.state, "crew_rules").len(), 2);
    assert_eq!(raw(&rt.state, "crew_always_asks").len(), 2);
    assert!(present(&rt, "crew-rules-loading"));
}

#[test]
fn a_rule_made_from_an_approval_card_shows_on_the_page() {
    let mut s = State::default();
    crew::approval_chat_scene(&mut s);
    s.open_crew_page(CrewPage::Settings);
    let call = raw(&s, "crew_rules")[0].0;
    ok(&mut s, call, json!({"rules": []}));
    s.crew_approval_rule_toggle("perm-mia");
    s.crew_approval_act("perm-mia", Act::AllowAndRule);
    let call = raw(&s, "crew_rule_from_request")[0].0;
    ok(&mut s, call, json!({"rule": {"id":"r-new","memberId":"mia","label":"Send the reply",
        "match":{"toolName":"mcp__gmail__send_reply"},"createdAt":1,"uses":0,"enabled":true}}));
    assert_eq!(s.crew_ui.approvals.saved_rules.len(), 1);
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-rule-r-new") && !present(&rt, "crew-rules-empty"));
}

#[test]
fn a_device_that_may_not_approve_is_told_why_it_cannot_let_another() {
    let mut s = scene();
    s.device_set_can_approve("kasir", true);
    let call = raw(&s, "device_set_can_approve")[0].0;
    refuse(&mut s, call, "APPROVE_NOT_ALLOWED");
    assert!(s.crew_ui.approvals.view_only, "the approval cards turn read-only too");
    let rt = runtime_with(s, DESKTOP);
    assert!(texts(&rt).iter().any(|w| w.starts_with("This device can't approve")));
}

#[test]
fn a_press_on_a_rule_opens_its_sheet_and_delete_is_only_there() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(scene(), size);
        assert!(!present(&rt, "crew-rule-delete-r-mia"), "no delete in the list at {size:?}");
        tap_settled(&mut rt, "crew-rule-open-r-mia");
        assert!(present(&rt, "crew-rule-sheet-dialog"));
        tap(&mut rt, "crew-rule-sheet-switch-r-mia");
        let sent = raw(&rt.state, "crew_rule_set_enabled");
        assert_eq!(sent[0].1, json!({"ruleId": "r-mia", "enabled": false}));
        let call = sent[0].0;
        refuse(&mut rt.state, call, "CREW_WRITE_FAILED");
        rt.settle_all();
        tap_settled(&mut rt, "crew-rule-delete-r-mia");
        assert_eq!(raw(&rt.state, "crew_rule_delete")[0].1, json!({"ruleId": "r-mia"}));
        assert!(!present(&rt, "crew-rule-sheet-dialog") && !present(&rt, "crew-rule-r-mia"));
    }
}

#[test]
fn the_switch_of_a_row_does_not_open_its_sheet() {
    let mut rt = runtime_with(scene(), DESKTOP);
    tap_settled(&mut rt, "crew-rule-switch-r-leo");
    assert!(!present(&rt, "crew-rule-sheet-dialog"));
}

#[test]
fn the_sheet_goes_with_the_page() {
    let mut rt = runtime_with(scene(), DESKTOP);
    tap_settled(&mut rt, "crew-rule-open-r-mia");
    rt.state.leave_crew_settings();
    rt.state.open_crew_approvals();
    assert_eq!(rt.state.crew_ui.approval_settings.sheet, None);
}

#[test]
fn a_device_has_a_name_its_owner_knows() {
    let mut s = scene();
    s.device_trust.list.current_device_id = Some("kasir".into());
    let devices = &mut s.device_trust.list.devices;
    devices[0].name = "Rune on Windows".into();
    devices[1].name = "Chrome on Linux".into();
    let shown = texts(&runtime_with(s, DESKTOP));
    let shows = |want: &str| shown.iter().any(|w| w == want);
    assert!(shows("This browser on Linux") && shows("Troupe on Windows"), "{shown:?}");
    assert!(!shown.iter().any(|w| w.contains("Rune")), "{shown:?}");
}

#[test]
fn the_rail_has_crews_pages_first_and_says_which_ones_leave() {
    let mut rt = runtime_with(scene(), DESKTOP);
    let top = |rt: &Runtime<State>, key: &str| keyed(rt, key)[1];
    let order = ["approvals", "initiative", "apps", "general", "accounts", "remote-access"];
    let tops: Vec<f32> = order.iter().map(|name| top(&rt, &format!("crew-settings-nav-{name}"))).collect();
    assert!(tops.is_sorted(), "{tops:?}");
    let line = top(&rt, "crew-settings-all");
    assert!(tops[2] < line && line < tops[3], "All of Troupe stands over the pages that leave");
    let shown = texts(&rt);
    assert!(!shown.iter().any(|w| w == "Crew mode" || w == "Notifications"), "{shown:?}");
    tap(&mut rt, "crew-settings-nav-general");
    assert!(rt.state.settings_window().is_some());
}

#[test]
fn everyone_on_without_asking_is_named_without_a_rule() {
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        crew::approval_settings_free_scene(&mut s);
        let mut rt = runtime_with(s, size);
        assert!(present(&rt, "crew-free-leo") && present(&rt, "crew-free-group-shop"));
        assert!(!present(&rt, "crew-rules-empty"), "somebody does act without asking");
        assert!(!present(&rt, "crew-free-mia"), "who asks first is not named");
        assert!(texts(&rt).iter().any(|w| w == "2"), "the count is of what the card shows");
        rt.update_if(|s, _| {
            s.crew.groups[0].archived = true;
            s.crew_ui.approval_settings.rules_support = Support::No;
            true
        });
        rt.frame(0.016);
        assert!(!present(&rt, "crew-free-group-shop"), "nobody works in this archived group");
        assert!(present(&rt, "crew-free-leo") && present(&rt, "crew-rules-older"), "known without the rules");
    }
}

/// Archive lets work under way finish, on "Without asking" too.
#[test]
fn an_archived_group_is_named_while_its_work_goes_on() {
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        crew::approval_settings_free_scene(&mut s);
        s.crew.groups[0].archived = true;
        let work = |running: u32| json!({"groups": [{"groupId": "shop", "running": running, "lastAt": 1}]});
        s.crew_rooms_activity(&work(1));
        let mut rt = runtime_with(s, size);
        assert!(present(&rt, "crew-free-group-shop"), "{size:?}");
        assert!(texts(&rt).iter().any(|w| w == "Archived. Its work under way still acts without asking, until it's done"));
        rt.update_if(|s, _| {
            s.crew_rooms_activity(&work(0));
            true
        });
        rt.frame(0.016);
        assert!(!present(&rt, "crew-free-group-shop"), "{size:?}: its work is done");
    }
}

#[test]
fn the_words_beside_the_icons_start_together() {
    for size in [DESKTOP, PHONE] {
        let rt = runtime_with(scene(), size);
        let (always, device) = (words(&rt, "Paying, refunding"), words(&rt, "Your computer"));
        assert_eq!(always[0], device[0], "{size:?}");
    }
}

#[test]
fn a_list_of_nothing_has_no_number() {
    let mut s = State::default();
    crew::approval_settings_empty_scene(&mut s);
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-rules-empty") && !present(&rt, "crew-approvals-count"));
    assert!(present(&runtime_with(scene(), DESKTOP), "crew-approvals-count"));
}

/// The host's word on how much some of the teammates who are set to ask do ask.
fn asks(members: Value) -> Option<model::crew_asks::AsksView> {
    model::crew_asks::AsksView::read(Some(&json!({"members": members, "agents": {}})))
}

#[test]
fn a_teammate_who_asks_sometimes_is_named_under_nobody() {
    let some = json!({"level": "some", "mode": "acceptEdits"});
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        crew::approval_settings_sometimes_scene(&mut s);
        let mut rt = runtime_with(s, size);
        let shown = texts(&rt);
        let says = |want: &str| shown.iter().any(|w| w == want);
        assert!(says("Leo's AI may still do some things unasked."), "{size:?}: {shown:?}");
        assert!(present(&rt, "crew-rules-empty") && !shown.iter().any(|w| w.contains("Nobody acts")), "{size:?}");
        let (line, card) = (words(&rt, "Leo's AI may"), keyed(&rt, "crew-rules-card"));
        assert!(inside(line, card) && inside(keyed(&rt, "crew-rules-sometimes-retry"), card), "{size:?}: {line:?}");
        tap(&mut rt, "crew-rules-sometimes-retry");
        assert_eq!(rt.state.about_member_id().as_deref(), Some("leo"));
        assert_eq!(rt.state.crew_ui.about_tab, crate::crew::about_state::AboutTab::Brain);
    }
    // Several have no single place to go to.
    let mut s = scene();
    s.crew.asks = asks(json!({"leo": some, "mia": some, "raka": {"level": "first", "mode": "default"}}));
    let rt = runtime_with(s, DESKTOP);
    assert!(texts(&rt).iter().any(|w| w == "The AIs of Leo and Mia may still do some things unasked."));
    assert!(!present(&rt, "crew-rules-sometimes-retry"));
    // On "Without asking" the row over it says more, and what the host did not say is not said here.
    let mut s = State::default();
    crew::approval_settings_free_scene(&mut s);
    s.crew.asks = asks(json!({"leo": some}));
    assert!(!present(&runtime_with(s, DESKTOP), "crew-rules-sometimes"));
    let mut s = scene();
    s.crew.asks = None;
    assert!(!present(&runtime_with(s, DESKTOP), "crew-rules-sometimes"));
}

#[test]
fn nobody_is_not_said_before_the_crew_is_read() {
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        crew::approval_settings_waiting_scene(&mut s);
        let mut rt = runtime_with(s, size);
        assert!(present(&rt, "crew-rules-loading") && !present(&rt, "crew-rules-empty"), "{size:?}");
        assert!(!present(&rt, "crew-approvals-count"), "{size:?}: no number either");
        rt.update_if(|s, _| {
            s.crew.watch_failed(model::crew::UNAVAILABLE);
            true
        });
        rt.frame(0.016);
        assert!(texts(&rt).iter().any(|w| w == model::crew::UNAVAILABLE), "{size:?}: the page does not wait for ever");
        assert!(!present(&rt, "crew-rules-empty"), "{size:?}");
    }
}

#[test]
fn a_teammate_on_without_asking_has_a_way_to_brain_and_a_group_to_its_page() {
    let mut s = State::default();
    crew::approval_settings_free_scene(&mut s);
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "crew-free-open-leo");
    assert_eq!(rt.state.about_member_id().as_deref(), Some("leo"));
    assert_eq!(rt.state.crew_ui.about_tab, crate::crew::about_state::AboutTab::Brain);
    let mut s = State::default();
    crew::approval_settings_free_scene(&mut s);
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "crew-free-group-open-shop");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Group { id: "shop".into() });
    assert_eq!(rt.state.crew_ui.groups.about.as_deref(), Some("shop"));
}

/// The host holds only what an AI sends a request for, so no place may promise more.
#[test]
fn what_always_asks_is_said_the_same_way_in_all_three_places() {
    let places: [fn(&mut State); 3] = [crew::approval_settings_scene, crew::apps_connect_scene, crew::about_brain_scene];
    for size in [DESKTOP, PHONE] {
        for place in places {
            let mut s = State::default();
            place(&mut s);
            let honest = crew::approval_settings::always_asks_words(&s);
            let words = texts(&runtime_with(s, size));
            assert!(words.iter().any(|w| w.contains(honest)), "{words:?}");
            assert!(!words.iter().any(|w| w.contains("always set to ask") || w.contains("ask you every time")));
        }
    }
}

#[test]
fn a_device_is_said_to_approve_or_not_and_never_to_only_watch() {
    let rt = runtime_with(scene(), DESKTOP);
    let words = texts(&rt);
    assert!(words.iter().any(|w| w == "Can't approve") && words.iter().any(|w| w == "Can approve"));
    assert!(!words.iter().any(|w| w == "Watch only" || w.contains("until you allow them")), "it still writes");
    assert!(words.iter().any(|w| w.starts_with("Every device with full control can approve until you turn that off here.")));
    let mut s = scene();
    s.crew_ui.approval_settings.approve_support = Support::No;
    let words = texts(&runtime_with(s, DESKTOP));
    assert!(!words.iter().any(|w| w.contains("turn that off here")), "an older computer has no such switch");
}
