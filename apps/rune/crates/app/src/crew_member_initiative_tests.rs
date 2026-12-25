//! How a member looks around, against the host: what each control on About → Initiative and
//! Settings → Initiative sends, one change at a time, and what the page says after each answer.

use client::ws::{Command, Output};
use model::crew::CrewPage;
use model::crew_initiative::Level;
use model::crew_initiative_settings::{Field, Setting};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsWatchName};

use crate::crew::about_state::AboutTab;
use crate::crew::apps::SettingsPage;
use crate::crew::initiative::NOT_ANSWERED;
use crate::crew::initiative_settings::{CHANGED, FROM, Spot, TO};
use crate::crew_initiative_tests::text_of;
use crate::crew_routines_tests::{answer, calls};
use crate::sync::CLOSED;
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

/// Tall enough for every part of the tab to be in reach of a tap.
const DESKTOP: (f32, f32) = (1440.0, 2000.0);
const PHONE: (f32, f32) = (390.0, 2600.0);

const SET: &str = "crew_initiative_set";
const SAVE: &str = "crew_look_save";

fn source() -> Value {
    json!({
        "kind": "app_items", "server_id": "gmail", "tool": "search_mail", "arguments": [],
        "items": "{{result.messages}}", "key": "{{item.id}}",
    })
}

fn look(id: &str) -> Value {
    json!({"id": id, "memberId": "leo", "revision": 7, "enabled": true, "label": "Gmail · search_mail", "source": source()})
}

fn member(id: &str, extra: &Value) -> Value {
    let mut out = json!({
        "memberId": id, "revision": 3, "level": "quiet", "everyMs": 1_800_000, "stopAtPercent": 80,
        "maxLooksPerDay": 12, "maxActsPerDay": 10, "looksToday": 0, "lastLooks": [], "mutedTopics": [], "looks": [],
        "hours": {"days": ["mon", "tue", "wed", "thu", "fri", "sat"], "from": "08:00", "to": "20:00", "timezone": "Asia/Jakarta"},
    });
    out.as_object_mut().expect("a member").extend(extra.as_object().expect("fields").clone());
    out
}

fn frame(s: &mut State, members: &[Value]) {
    let delta = json!({"members": members, "ideas": []});
    s.apply(Output::WatchDelta { watch: WsWatchName::Crew, scope: "initiative".into(), delta });
}

/// Leo's Initiative tab with `extra` in what the host has of him.
fn on_tab(extra: &Value) -> State {
    let mut s = State::default();
    crew::initiative_quiet_scene(&mut s);
    s.session.status = client::link::Status::Live;
    frame(&mut s, &[member("leo", extra)]);
    s
}

fn looking() -> State {
    on_tab(&json!({"level": "suggest", "looks": [look("a")]}))
}

/// The host's yes to the last change: Leo as he is now, one revision on.
fn saved(s: &mut State, revision: i64, extra: &Value) {
    let mut now = member("leo", extra);
    now["revision"] = json!(revision);
    answer(s, SET, Ok(json!({ "member": now })));
}

fn sent(s: &State, kind: &str) -> Vec<Value> {
    calls(s, kind).into_iter().map(|(_, payload, _)| payload).collect()
}

fn fault(s: &State, spot: &Spot) -> Option<String> {
    s.crew_ui.initiative.settings.error("leo", spot).map(str::to_owned)
}

fn level(s: &State) -> Level {
    s.member_initiative("leo").expect("Leo").level
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)))
}

fn disabled(rt: &Runtime<State>, key: &str) -> bool {
    let all = rt.elements();
    all.iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no {key}")).disabled
}

/// The card of the level a member has is the one with the foreground's edge.
fn picked(rt: &Runtime<State>, level: &str) -> bool {
    let (key, all) = (format!("crew-initiative-level-{level}"), rt.elements());
    let card = all.iter().find(|e| e.key.as_deref() == Some(key.as_str()) && !e.exiting).unwrap_or_else(|| panic!("no {key}"));
    card.border_color == Some(rt.state.tokens().colors.foreground)
}

/// With a dialog that has come to rest.
fn settled(s: State) -> Runtime<State> {
    let mut rt = runtime_with(s, (1440.0, 1200.0));
    rt.settle_all();
    rt.frame(0.016);
    rt
}

/// Open a picker and press one of what it offers.
fn pick(rt: &mut Runtime<State>, picker: &str, item: &str) {
    tap_settled(rt, picker);
    tap_settled(rt, item);
}

/// Where the level cards and their words are.
fn level_cards(rt: &Runtime<State>) -> Vec<[f32; 4]> {
    let all = rt.elements();
    let one = |found: &dyn Fn(&rune::ElementInfo) -> bool| all.iter().find(|e| !e.exiting && found(e)).expect("a level card").rect;
    let cards = ["quiet", "suggest"].map(|level| format!("crew-initiative-level-{level}"));
    let words = ["Only routines and what you ask", "Looks around, you press Start"];
    let cards = cards.iter().map(|key| one(&|e| e.key.as_deref() == Some(key.as_str())));
    cards.chain(words.iter().map(|words| one(&|e| e.text.as_deref() == Some(*words)))).collect()
}

/// Type over the first of the two times.
fn type_from(s: &mut State, from: &str) {
    s.crew_ui.initiative.settings.hours.as_mut().expect("unfolded").from = rune::TextEdit::new(from);
}

fn from_time(s: &State) -> &str {
    &s.crew_ui.initiative.settings.hours.as_ref().expect("unfolded").from.text
}

fn later() -> Value {
    json!({"level": "suggest", "looks": [look("a")], "revision": 4,
        "hours": {"days": ["mon", "tue"], "from": "10:00", "to": "18:00", "timezone": "Asia/Jakarta"}})
}

fn watches(s: &State) -> usize {
    let asks = |c: &&Command| matches!(c, Command::Watch { watch: WsWatchName::Crew, scope } if scope == "initiative");
    s.session.sync.sent.iter().filter(asks).count()
}

#[test]
fn the_tab_is_whole_on_both_sizes_and_reads_the_view_the_page_already_watches() {
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        crew::about_scene(&mut s);
        s.session.status = client::link::Status::Live;
        s.crew_initiative_tick();
        assert_eq!(watches(&s), 1, "About a member reads it before the tab opens");
        frame(&mut s, &[member("mia", &json!({"looks": []}))]);
        let mut rt = runtime_with(s, size);
        assert!(!disabled(&rt, "crew-about-tab-initiative"));
        if size == DESKTOP {
            tap(&mut rt, "crew-about-tab-initiative");
        } else {
            // The strip scrolls sideways on a phone, and the tab starts off its end.
            rt.update(|s, _| s.select_about_tab(AboutTab::Initiative));
            rt.frame(0.016);
        }
        assert_eq!(rt.state.crew_ui.about_tab, AboutTab::Initiative);
        for part in ["crew-initiative-levels", "crew-initiative-looks", "crew-initiative-when", "crew-initiative-limits"] {
            assert!(present(&rt, part), "{part} at {size:?}");
        }
        for help in rt.elements().iter().filter(|e| e.key.as_deref() == Some("description")) {
            assert!(help.rect[0] + help.rect[2] <= size.0, "{:?} runs out of the page at {size:?}", help.text);
        }
        assert!(!present(&rt, "crew-initiative-level-act"), "the host does not offer Act");
        assert!(!present(&rt, "crew-initiative-muted"), "nothing is muted");
    }
}

#[test]
fn the_level_is_the_hosts_and_not_the_members_record() {
    let mut s = on_tab(&json!({}));
    let leo = s.crew.members.iter_mut().find(|m| m.id == "leo").expect("Leo");
    leo.rest.insert("initiative".into(), json!("suggest"));
    let rt = runtime_with(s, DESKTOP);
    assert!(picked(&rt, "quiet"));
    assert!(!picked(&rt, "suggest"));
}

#[test]
fn each_control_sends_its_own_setting_on_the_hosts_revision() {
    type Press = fn(&mut Runtime<State>);
    let cases: [(Press, Value); 6] = [
        (|rt| tap(rt, "crew-initiative-level-quiet"), json!({"level": "quiet"})),
        (|rt| pick(rt, "crew-initiative-every-pick", "crew-initiative-every-item0"), json!({"everyMs": 900_000})),
        (
            |rt| {
                tap_settled(rt, "crew-initiative-hours");
                tap(rt, "crew-initiative-day-sat");
            },
            json!({"hours": {"days": ["mon", "tue", "wed", "thu", "fri"], "from": "08:00", "to": "20:00", "timezone": "Asia/Jakarta"}}),
        ),
        (|rt| pick(rt, "crew-initiative-stop-pick", "crew-initiative-stop-item2"), json!({"stopAtPercent": 70})),
        (|rt| tap(rt, "crew-initiative-per-day-inc"), json!({"maxLooksPerDay": 13})),
        // The agent's default comes before the models it offers.
        (|rt| pick(rt, "crew-initiative-model-pick", "crew-initiative-model-item2"), json!({"model": "opus"})),
    ];
    for (press, setting) in cases {
        let mut s = looking();
        let models = json!([{"modelId": "sonnet", "name": "Sonnet"}, {"modelId": "opus", "name": "Opus"}]);
        let saved = json!({"models": {"currentModelId": "sonnet", "availableModels": models}});
        s.session.composer.selector.catalogs.on_read("assistant", Some(saved));
        let mut rt = runtime_with(s, DESKTOP);
        press(&mut rt);
        let mut want = json!({"memberId": "leo", "baseRevision": 3});
        want.as_object_mut().expect("a payload").extend(setting.as_object().expect("a field").clone());
        assert_eq!(sent(&rt.state, SET), [want]);
    }
}

#[test]
fn a_second_change_waits_for_the_revision_the_first_brings() {
    let mut s = looking();
    s.set_initiative("leo", Setting::LooksPerDay(13));
    s.set_initiative("leo", Setting::LooksPerDay(14));
    s.set_initiative("leo", Setting::StopAt(70));
    s.set_initiative("leo", Setting::LooksPerDay(15));
    assert_eq!(sent(&s, SET).len(), 1, "one at a time");
    let shown = s.member_initiative("leo").expect("Leo");
    assert_eq!((shown.max_looks_per_day, shown.stop_at_percent), (15, 70), "what is picked shows at once");
    saved(&mut s, 4, &json!({"maxLooksPerDay": 13}));
    saved(&mut s, 5, &json!({"maxLooksPerDay": 13, "stopAtPercent": 70}));
    saved(&mut s, 6, &json!({"maxLooksPerDay": 15, "stopAtPercent": 70}));
    let sent = sent(&s, SET);
    assert_eq!(sent.len(), 3, "the value in between never goes");
    assert_eq!(sent[1], json!({"memberId": "leo", "baseRevision": 4, "stopAtPercent": 70}));
    assert_eq!(sent[2], json!({"memberId": "leo", "baseRevision": 5, "maxLooksPerDay": 15}));
}

#[test]
fn a_change_made_elsewhere_wins_and_says_so_at_its_field() {
    let mut s = looking();
    s.set_initiative("leo", Setting::StopAt(70));
    s.set_initiative("leo", Setting::LooksPerDay(20));
    answer(&mut s, SET, Err(("REVISION_CONFLICT", "it is at revision 9")));
    assert_eq!(sent(&s, SET).len(), 1, "what waited was picked over old values");
    answer(&mut s, "crew_initiative", Ok(json!({"members": [member("leo", &json!({"stopAtPercent": 60}))], "ideas": []})));
    assert_eq!(s.member_initiative("leo").expect("Leo").stop_at_percent, 60);
    for field in [Field::StopAt, Field::LooksPerDay] {
        assert_eq!(fault(&s, &Spot::Field(field)).as_deref(), Some(CHANGED));
    }
    let rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, CHANGED));
}

#[test]
fn a_change_the_link_lost_is_tried_again_as_the_same_one_or_seen_to_have_landed() {
    let mut s = looking();
    s.set_initiative("leo", Setting::StopAt(70));
    answer(&mut s, SET, Err((CLOSED, "")));
    assert_eq!(fault(&s, &Spot::Field(Field::StopAt)).as_deref(), Some(NOT_ANSWERED));
    assert_eq!(s.member_initiative("leo").expect("Leo").stop_at_percent, 80, "only what the host has shows");
    s.set_initiative("leo", Setting::StopAt(70));
    let commands: Vec<_> = calls(&s, SET).into_iter().map(|(_, _, command)| command).collect();
    assert!(commands[0].is_some());
    assert_eq!(commands[0], commands[1], "the host does it once");
    answer(&mut s, SET, Err((CLOSED, "")));
    frame(&mut s, &[member("leo", &json!({"stopAtPercent": 70}))]);
    assert_eq!(fault(&s, &Spot::Field(Field::StopAt)), None);
}

#[test]
fn the_hours_save_when_the_times_are_left_and_not_while_they_are_typed() {
    let mut s = looking();
    s.toggle_hours("leo");
    s.crew_about_tick(Some(FROM));
    type_from(&mut s, "9:30");
    s.crew_about_tick(Some(FROM));
    s.crew_about_tick(Some(TO));
    assert!(sent(&s, SET).is_empty(), "the other time is still to come");
    s.crew_about_tick(None);
    assert_eq!(sent(&s, SET)[0]["hours"]["from"], "09:30");
    s.crew_about_tick(Some(FROM));
    type_from(&mut s, "soon");
    s.crew_about_tick(None);
    assert_eq!(fault(&s, &Spot::Times).as_deref(), Some("Enter times like 08:00."));
    assert_eq!(sent(&s, SET).len(), 1);
    type_from(&mut s, "20:00");
    s.select_about_tab(AboutTab::Job);
    s.crew_about_tick(None);
    assert!(s.crew_ui.initiative.settings.hours.is_none(), "leaving the tab folds them away");
    assert_eq!(sent(&s, SET).len(), 1, "from and to are the same");
}

#[test]
fn hours_nobody_typed_over_follow_another_device_and_send_nothing() {
    let mut s = looking();
    s.toggle_hours("leo");
    s.crew_about_tick(Some(FROM));
    frame(&mut s, &[member("leo", &later())]);
    assert_eq!(from_time(&s), "10:00");
    s.crew_about_tick(None);
    assert!(sent(&s, SET).is_empty());
    assert_eq!(fault(&s, &Spot::Field(Field::Hours)), None);
}

#[test]
fn hours_typed_over_ones_another_device_changed_give_way_and_say_so() {
    let mut s = looking();
    s.toggle_hours("leo");
    s.crew_about_tick(Some(FROM));
    type_from(&mut s, "09:30");
    frame(&mut s, &[member("leo", &later())]);
    assert_eq!(from_time(&s), "09:30", "not under the keyboard");
    s.crew_about_tick(None);
    assert!(sent(&s, SET).is_empty());
    assert_eq!(from_time(&s), "10:00");
    assert_eq!(fault(&s, &Spot::Times).as_deref(), Some(CHANGED));
}

#[test]
fn hours_the_host_refused_as_old_are_not_sent_again_when_the_field_is_left() {
    let mut s = looking();
    s.toggle_hours("leo");
    s.crew_about_tick(Some(FROM));
    type_from(&mut s, "09:30");
    s.save_hours();
    answer(&mut s, SET, Err(("REVISION_CONFLICT", "it is at revision 4")));
    answer(&mut s, "crew_initiative", Ok(json!({"members": [member("leo", &later())], "ideas": []})));
    assert_eq!(from_time(&s), "10:00");
    s.crew_about_tick(None);
    assert_eq!(sent(&s, SET).len(), 1);
    assert_eq!(fault(&s, &Spot::Field(Field::Hours)).as_deref(), Some(CHANGED));
}

#[test]
fn hours_a_lost_link_kept_from_the_host_stay_to_be_tried_again() {
    let mut s = looking();
    s.toggle_hours("leo");
    let leave_with = |s: &mut State, from: &str| {
        s.crew_about_tick(Some(FROM));
        type_from(s, from);
        s.crew_about_tick(None);
    };
    leave_with(&mut s, "09:30");
    answer(&mut s, SET, Err((CLOSED, "")));
    frame(&mut s, &[member("leo", &json!({"level": "suggest", "looks": [look("a")]}))]);
    assert_eq!(from_time(&s), "09:30");
    assert_eq!(fault(&s, &Spot::Field(Field::Hours)).as_deref(), Some(NOT_ANSWERED));
    s.crew_about_tick(Some(FROM));
    s.crew_about_tick(None);
    let commands: Vec<_> = calls(&s, SET).into_iter().map(|(_, _, command)| command).collect();
    assert_eq!(commands.len(), 2);
    assert_eq!(commands[0], commands[1], "the host does it once");
    answer(&mut s, SET, Err((CLOSED, "")));
    frame(&mut s, &[member("leo", &later())]);
    assert_eq!(from_time(&s), "10:00");
    assert_eq!(fault(&s, &Spot::Times).as_deref(), Some(CHANGED));
    assert_eq!(fault(&s, &Spot::Field(Field::Hours)), None, "nothing is left to try again");
}

#[test]
fn saving_and_another_device_leave_the_keyboard_in_the_times() {
    let press = |rt: &mut Runtime<State>, key: Key| {
        rt.key(KeyEvent { key, mods: Mods::default() });
        rt.frame(0.016);
    };
    let types = |rt: &Runtime<State>| rt.elements().iter().any(|e| e.key.as_deref() == Some(FROM) && e.focused);
    let mut s = looking();
    s.toggle_hours("leo");
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, FROM);
    press(&mut rt, Key::End);
    for _ in 0.."08:00".len() {
        press(&mut rt, Key::Backspace);
    }
    press(&mut rt, Key::Text("9:30".into()));
    press(&mut rt, Key::Enter);
    assert_eq!(sent(&rt.state, SET)[0]["hours"]["from"], "09:30");
    assert_eq!(from_time(&rt.state), "09:30");
    assert!(types(&rt), "Enter saves and stays");
    let mut elsewhere = later();
    elsewhere["revision"] = json!(5);
    rt.update(|s, _| {
        let mut hours = member("leo", &json!({}))["hours"].clone();
        hours["from"] = json!("09:30");
        saved(s, 4, &json!({"level": "suggest", "looks": [look("a")], "hours": hours}));
        frame(s, &[member("leo", &elsewhere)]);
    });
    rt.frame(0.016);
    rt.frame(0.016);
    assert_eq!(from_time(&rt.state), "10:00");
    assert!(types(&rt), "another device changes the words and not the focus");
    press(&mut rt, Key::Backspace);
    assert_eq!(from_time(&rt.state), "10:0");
}

#[test]
fn hours_lost_twice_never_go_over_another_devices() {
    let typing = || {
        let mut s = looking();
        s.toggle_hours("leo");
        s.crew_about_tick(Some(FROM));
        type_from(&mut s, "09:30");
        s.save_hours();
        s
    };
    let gives_way = |mut s: State| {
        let before = sent(&s, SET).len();
        s.crew_about_tick(None);
        assert_eq!(sent(&s, SET).len(), before);
        assert_eq!(from_time(&s), "10:00");
        assert_eq!(fault(&s, &Spot::Times).as_deref(), Some(CHANGED));
    };
    // The other device was first, and then the answer was lost.
    let mut s = typing();
    frame(&mut s, &[member("leo", &later())]);
    answer(&mut s, SET, Err((CLOSED, "")));
    gives_way(s);
    // The second loss is of a change with no hours in it.
    let mut s = typing();
    answer(&mut s, SET, Err((CLOSED, "")));
    frame(&mut s, &[member("leo", &later())]);
    s.set_initiative("leo", Setting::StopAt(70));
    answer(&mut s, SET, Err((CLOSED, "")));
    gives_way(s);
}

#[test]
fn hours_typed_while_the_host_refuses_older_ones_still_go() {
    let mut s = looking();
    s.toggle_hours("leo");
    s.crew_about_tick(Some(FROM));
    type_from(&mut s, "09:30");
    s.save_hours();
    type_from(&mut s, "10:30");
    answer(&mut s, SET, Err(("CREW_INITIATIVE_FAILED", "The disk is full")));
    assert_eq!(from_time(&s), "10:30");
    s.crew_about_tick(None);
    let sent = sent(&s, SET);
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1]["hours"]["from"], "10:30");
    assert_eq!(fault(&s, &Spot::Field(Field::Hours)), None);
}

#[test]
fn an_answer_older_than_the_view_is_ignored() {
    let mut s = looking();
    s.set_initiative("leo", Setting::StopAt(70));
    frame(&mut s, &[member("leo", &json!({"revision": 5, "stopAtPercent": 60}))]);
    saved(&mut s, 4, &json!({"stopAtPercent": 70}));
    assert_eq!(s.member_initiative("leo").expect("Leo").stop_at_percent, 60);
}

/// Every other setting, picked while the first change is on its way.
fn waiting_settings() -> [Setting; 5] {
    let hours = looking().member_initiative("leo").expect("Leo").hours.toggled("sat").expect("days are left");
    [
        Setting::Level(Level::Quiet),
        Setting::Every(900_000),
        Setting::Hours(hours),
        Setting::LooksPerDay(20),
        Setting::Model(Some("opus".into())),
    ]
}

#[test]
fn what_waited_never_goes_over_a_change_nobody_here_saw() {
    type Answer = fn(&mut State);
    let answers: [Answer; 2] = [
        |s| saved(s, 4, &json!({"stopAtPercent": 70})),
        |s| answer(s, SET, Err(("CREW_INITIATIVE_FAILED", "The disk is full"))),
    ];
    for answered in answers {
        for waits in waiting_settings() {
            let field = waits.field();
            let mut s = looking();
            s.set_initiative("leo", Setting::StopAt(70));
            s.set_initiative("leo", waits);
            frame(&mut s, &[member("leo", &json!({"revision": 5, "maxLooksPerDay": 30}))]);
            answered(&mut s);
            assert_eq!(sent(&s, SET).len(), 1, "{field:?}");
            assert_eq!(fault(&s, &Spot::Field(field)).as_deref(), Some(CHANGED));
            assert_eq!(s.member_initiative("leo").expect("Leo").max_looks_per_day, 30);
        }
    }
}

#[test]
fn what_waits_goes_when_it_was_picked_over_the_newest_view() {
    for waits in waiting_settings() {
        let field = waits.field();
        let mut s = looking();
        s.set_initiative("leo", Setting::StopAt(70));
        frame(&mut s, &[member("leo", &json!({"revision": 5, "level": "suggest"}))]);
        s.set_initiative("leo", waits);
        saved(&mut s, 4, &json!({"stopAtPercent": 70}));
        let sent = sent(&s, SET);
        assert_eq!(sent.len(), 2, "{field:?}");
        assert_eq!(sent[1]["baseRevision"], 5);
        assert_eq!(fault(&s, &Spot::Field(field)), None);
    }
}

#[test]
fn a_value_picked_while_ones_own_hides_another_devices_gives_way_to_it() {
    let mut s = looking();
    s.set_initiative("leo", Setting::LooksPerDay(13));
    answer(&mut s, SET, Err((CLOSED, "")));
    s.set_initiative("leo", Setting::LooksPerDay(13));
    frame(&mut s, &[member("leo", &json!({"revision": 5, "maxLooksPerDay": 30}))]);
    let looks = |s: &State| s.member_initiative("leo").expect("Leo").max_looks_per_day;
    assert_eq!(looks(&s), 13, "30 is not on the page");
    s.set_initiative("leo", Setting::LooksPerDay(14));
    s.set_initiative("leo", Setting::LooksPerDay(15));
    saved(&mut s, 4, &json!({"maxLooksPerDay": 13}));
    assert_eq!(sent(&s, SET).len(), 2);
    assert_eq!(looks(&s), 30);
    assert_eq!(fault(&s, &Spot::Field(Field::LooksPerDay)).as_deref(), Some(CHANGED));
}

#[test]
fn a_day_and_the_times_keep_what_the_other_says() {
    let mut s = looking();
    s.toggle_hours("leo");
    s.crew_about_tick(Some(FROM));
    type_from(&mut s, "09:30");
    frame(&mut s, &[member("leo", &later())]);
    s.crew_about_tick(None);
    s.toggle_look_day("leo", "tue");
    assert_eq!(sent(&s, SET).len(), 1);
    assert_eq!(fault(&s, &Spot::Times).as_deref(), Some(CHANGED));

    let hours = json!({"days": ["mon"], "from": "08:00", "to": "20:00", "timezone": "Asia/Jakarta"});
    let mut s = on_tab(&json!({"level": "suggest", "looks": [look("a")], "hours": hours}));
    s.toggle_hours("leo");
    s.crew_about_tick(Some(FROM));
    type_from(&mut s, "09:30");
    s.toggle_look_day("leo", "mon");
    s.crew_about_tick(None);
    assert_eq!(fault(&s, &Spot::Field(Field::Hours)).as_deref(), Some("Pick at least one day."));
    assert!(says(&runtime_with(s, DESKTOP), "Pick at least one day."));
}

#[test]
fn a_day_goes_after_the_times_that_are_typed() {
    let mut s = looking();
    s.toggle_hours("leo");
    s.crew_about_tick(Some(FROM));
    type_from(&mut s, "soon");
    s.toggle_look_day("leo", "sat");
    assert!(sent(&s, SET).is_empty(), "the times are wrong");
    type_from(&mut s, "09:30");
    s.toggle_look_day("leo", "sat");
    assert_eq!(sent(&s, SET)[0]["hours"]["from"], "09:30");
    let shown = s.member_initiative("leo").expect("Leo").hours;
    assert_eq!((shown.from.as_str(), shown.has("sat")), ("09:30", false));
}

#[test]
fn a_look_and_a_kind_that_fail_after_the_tab_was_left_say_so_in_a_toast() {
    type Change = fn(&mut State);
    let cases: [(Change, &str); 3] = [
        (|s| s.switch_look("a", false), SAVE),
        (|s| s.delete_look("a"), "crew_look_delete"),
        (|s| s.allow_topic("leo", "newsletters"), "crew_topic_unmute"),
    ];
    for (change, kind) in cases {
        let mut s = on_tab(&json!({"level": "suggest", "looks": [look("a")], "mutedTopics": ["newsletters"]}));
        change(&mut s);
        s.select_about_tab(AboutTab::Job);
        answer(&mut s, kind, Err(("CREW_INITIATIVE_FAILED", "The disk is full")));
        assert_eq!(s.toasts.visible().len(), 1, "{kind}");
    }
}

#[test]
fn hours_refused_after_the_tab_was_left_say_so_in_a_toast() {
    let mut s = looking();
    s.toggle_hours("leo");
    s.crew_about_tick(Some(FROM));
    type_from(&mut s, "09:30");
    s.select_about_tab(AboutTab::Job);
    s.crew_about_tick(None);
    assert_eq!(sent(&s, SET).len(), 1);
    assert!(s.toasts.visible().is_empty());
    answer(&mut s, SET, Err(("CREW_INITIATIVE_FAILED", "The disk is full")));
    let titles: Vec<_> = s.toasts.visible().iter().map(|toast| toast.title.clone()).collect();
    assert_eq!(titles, ["Could not save how Leo looks around"]);
}

#[test]
fn picking_a_level_moves_nothing() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(looking(), size);
        let before = level_cards(&rt);
        tap_settled(&mut rt, "crew-initiative-level-quiet");
        assert!(picked(&rt, "quiet"));
        assert_eq!(level_cards(&rt), before, "at {size:?}");
    }
}

#[test]
fn settings_say_why_a_member_does_not_look_before_where_they_would() {
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        crew::initiative_settings_scene(&mut s);
        let held = json!({"reason": "agent_not_supported"});
        let leo = member("leo", &json!({"level": "suggest", "looks": [look("a")], "holding": held}));
        frame(&mut s, &[leo, member("bima", &json!({"holding": held}))]);
        let rt = runtime_with(s, size);
        assert!(says(&rt, "Can't look around with this AI"));
        assert!(!says(&rt, "Looks at Gmail"));
        assert!(says(&rt, "Routines only"), "nothing holds a quiet member");
    }
}

#[test]
fn suggest_with_nothing_to_look_at_picks_the_first_look_and_then_starts() {
    let mut s = on_tab(&json!({}));
    s.choose_level("leo", Level::Suggest);
    assert!(s.crew_ui.initiative.settings.dialog.is_some());
    assert_eq!(level(&s), Level::Quiet, "nothing starts before there is a look");
    crew::initiative_look_scene(&mut s);
    frame(&mut s, &[member("leo", &json!({}))]);
    let mut rt = settled(s);
    assert!(says(&rt, "New items from Gmail are read by Leo's agent and use your plan."));
    tap_settled(&mut rt, "crew-look-save");
    let saves = sent(&rt.state, SAVE);
    assert_eq!(saves.len(), 1);
    assert_eq!(saves[0]["memberId"], "leo");
    let asked = &saves[0]["source"];
    assert_eq!((&asked["kind"], &asked["server_id"], &asked["tool"]), (&json!("app_items"), &json!("gmail"), &json!("search_mail")));
    assert!(asked.get("every_ms").is_none() && asked.get("active_hours").is_none(), "those are the member's settings");
    assert!(sent(&rt.state, SET).is_empty());
    rt.update(|s, _| answer(s, SAVE, Ok(json!({ "look": look("new") }))));
    assert_eq!(sent(&rt.state, SET), [json!({"memberId": "leo", "baseRevision": 3, "level": "suggest"})]);
    assert!(rt.state.crew_ui.initiative.settings.dialog.is_none());
}

#[test]
fn the_first_look_leaves_a_level_another_device_picked_meanwhile() {
    let mut s = State::default();
    crew::initiative_look_scene(&mut s);
    frame(&mut s, &[member("leo", &json!({}))]);
    let mut rt = settled(s);
    tap_settled(&mut rt, "crew-look-save");
    rt.update(|s, _| {
        frame(s, &[member("leo", &json!({"revision": 4, "level": "act"}))]);
        answer(s, SAVE, Ok(json!({ "look": look("new") })));
    });
    assert!(sent(&rt.state, SET).is_empty());
    assert_eq!(level(&rt.state), Level::Act);
}

#[test]
fn a_cancelled_first_look_leaves_them_quiet() {
    let mut s = on_tab(&json!({}));
    s.choose_level("leo", Level::Suggest);
    let mut rt = settled(s);
    tap_settled(&mut rt, "crew-look-cancel");
    assert!(rt.state.crew_ui.initiative.settings.dialog.is_none());
    assert!(sent(&rt.state, SET).is_empty() && sent(&rt.state, SAVE).is_empty());
}

#[test]
fn a_member_without_apps_is_sent_to_abilities() {
    let mut s = on_tab(&json!({}));
    let leo = s.crew.members.iter_mut().find(|m| m.id == "leo").expect("Leo");
    leo.rest.insert("mcpServers".into(), json!([]));
    s.choose_level("leo", Level::Suggest);
    assert_eq!(fault(&s, &Spot::Field(Field::Level)).as_deref(), Some("Give Leo an app first"));
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "crew-look-abilities");
    assert_eq!(rt.state.crew_ui.about_tab, AboutTab::Abilities);
}

#[test]
fn a_look_is_switched_on_its_own_revision_and_removed_from_its_menu() {
    let mut rt = runtime_with(looking(), DESKTOP);
    tap(&mut rt, "crew-look-switch-a");
    let off = json!({"memberId": "leo", "lookId": "a", "baseRevision": 7, "enabled": false, "source": source()});
    assert_eq!(sent(&rt.state, SAVE), [off]);
    tap(&mut rt, "crew-look-switch-a");
    assert_eq!(sent(&rt.state, SAVE).len(), 1, "one at a time");
    rt.update(|s, _| answer(s, SAVE, Err(("mcp_server_unavailable", "Gmail did not answer"))));
    rt.frame(0.016);
    assert!(says(&rt, "Gmail did not answer"));
    rt.update(|s, _| s.delete_look("a"));
    assert_eq!(sent(&rt.state, "crew_look_delete"), [json!({"lookId": "a", "revision": 7})]);
    rt.update(|s, _| answer(s, "crew_look_delete", Ok(json!({}))));
    rt.settle_all();
    rt.frame(0.016);
    assert!(!present(&rt, "crew-look-a"));
}

#[test]
fn four_looks_are_the_most() {
    let four: Vec<Value> = ["a", "b", "c", "d"].map(look).to_vec();
    let rt = runtime_with(on_tab(&json!({"level": "suggest", "looks": four})), DESKTOP);
    assert!(!present(&rt, "crew-look-add"));
    assert!(present(&rt, "crew-look-full"));
}

#[test]
fn a_muted_kind_is_allowed_again() {
    let mut rt = runtime_with(on_tab(&json!({"mutedTopics": ["newsletters"]})), DESKTOP);
    assert!(says(&rt, "newsletters"));
    tap(&mut rt, "crew-initiative-allow-0");
    assert_eq!(sent(&rt.state, "crew_topic_unmute"), [json!({"memberId": "leo", "topic": "newsletters"})]);
    rt.update(|s, _| answer(s, "crew_topic_unmute", Ok(json!({ "member": member("leo", &json!({})) }))));
    rt.settle_all();
    rt.frame(0.016);
    assert!(!present(&rt, "crew-initiative-muted"));
}

#[test]
fn an_older_host_a_failed_read_and_the_wait_for_it_each_say_so() {
    let mut s = on_tab(&json!({}));
    s.apply(Output::WatchDelta { watch: WsWatchName::Crew, scope: "initiative".into(), delta: Value::Null });
    let rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Initiative needs a newer Troupe server"));
    assert!(!present(&rt, "crew-initiative-levels"));

    let mut s = State::default();
    crew::about_scene(&mut s);
    s.session.status = client::link::Status::Live;
    s.select_about_tab(AboutTab::Initiative);
    s.crew_initiative_tick();
    let mut rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-initiative-loading"));
    rt.update(|s, _| {
        s.crew_initiative_refused(&WsError { code: "CREW_INITIATIVE_FAILED".into(), message: "no".into(), details: None });
        answer(s, "crew_initiative", Err(("CREW_INITIATIVE_FAILED", "no")));
    });
    rt.frame(0.016);
    tap(&mut rt, "crew-initiative-retry");
    assert_eq!(watches(&rt.state), 2);
}

#[test]
fn a_device_that_may_only_look_sees_all_of_it_and_changes_nothing() {
    let extra = json!({"level": "suggest", "looks": [look("a")], "mutedTopics": ["newsletters"]});
    let mut s = on_tab(&extra);
    s.crew.read_only = true;
    s.toggle_hours("leo");
    let mut rt = runtime_with(s, DESKTOP);
    for control in [
        "crew-initiative-level-quiet", "crew-look-switch-a", "crew-look-more-a", "crew-look-add", "crew-initiative-every-pick",
        "crew-initiative-day-mon", FROM, "crew-initiative-stop-pick", "crew-initiative-per-day-inc",
        "crew-initiative-model-pick", "crew-initiative-allow-0",
    ] {
        assert!(disabled(&rt, control), "{control}");
    }
    tap(&mut rt, "crew-initiative-level-quiet");
    rt.update(|s, _| {
        s.set_initiative("leo", Setting::StopAt(70));
        s.switch_look("a", false);
        s.allow_topic("leo", "newsletters");
    });
    for kind in [SET, SAVE, "crew_topic_unmute"] {
        assert!(sent(&rt.state, kind).is_empty(), "{kind}");
    }
}

#[test]
fn a_paused_member_says_so_and_keeps_the_settings() {
    let mut s = looking();
    s.crew.members.iter_mut().find(|m| m.id == "leo").expect("Leo").paused = true;
    let mut rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-initiative-paused"));
    tap(&mut rt, "crew-initiative-per-day-dec");
    assert_eq!(sent(&rt.state, SET)[0]["maxLooksPerDay"], 11);
}

#[test]
fn the_page_says_why_nothing_looks_and_when_the_plan_cannot_be_read() {
    let mut s = State::default();
    crew::initiative_limit_scene(&mut s);
    let rt = runtime_with(s, DESKTOP);
    assert_eq!(text_of(&rt, "crew-initiative-holding").as_deref(), Some("Plan is above 80%"));
    let mut s = State::default();
    crew::initiative_unknown_scene(&mut s);
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-initiative-plan-unknown"));
}

#[test]
fn settings_list_the_crew_and_send_a_member_without_a_look_to_their_page() {
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        crew::initiative_settings_scene(&mut s);
        let mut rt = runtime_with(s, size);
        for (id, hint) in [
            ("leo", "Looks at Gmail and Google Calendar, 1 idea this week"),
            ("raka", "Looks at Instagram, 2 ideas this week"),
            ("bima", "Routines only"),
        ] {
            assert!(present(&rt, &format!("crew-initiative-row-{id}")));
            assert!(says(&rt, hint), "{hint} at {size:?}");
        }
        pick(&mut rt, "crew-initiative-of-leo", "crew-initiative-level-item0");
        assert_eq!(sent(&rt.state, SET), [json!({"memberId": "leo", "baseRevision": 1, "level": "quiet"})]);
        assert_eq!(rt.state.crew.crew_page, CrewPage::Settings);
        pick(&mut rt, "crew-initiative-of-bima", "crew-initiative-level-item1");
        assert_eq!(rt.state.initiative_tab_member().as_deref(), Some("bima"));
        assert!(rt.state.crew_ui.initiative.settings.dialog.is_some(), "the first look is picked there");
        assert_eq!(sent(&rt.state, SET).len(), 1);
    }
}

#[test]
fn the_settings_rail_opens_the_page() {
    let mut s = State::default();
    crew::approval_settings_scene(&mut s);
    let mut rt = runtime_with(s, (1440.0, 900.0));
    tap(&mut rt, "crew-settings-nav-initiative");
    assert_eq!(rt.state.crew_apps.page, SettingsPage::Initiative);
    assert!(present(&rt, "crew-initiative-page"));
}
