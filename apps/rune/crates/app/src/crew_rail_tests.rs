//! The rail's rows: who is there, who works, who needs you and what is unread, open and folded,
//! on a computer and in a phone's list.
use client::link::Status;
use client::ws::{Command, Output};
use model::crew::{CrewPage, MemberChat, WorkspaceMode};
use rune::{ElementInfo, Runtime};
use serde_json::{json, Value};
use troupe_protocol::ws::{WsRequestType, WsWatchName};

use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{crew, State};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);

fn drawn(scene: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    let mut s = State::default();
    scene(&mut s);
    let mut rt = runtime_with(s, size);
    rt.settle_all();
    rt.frame(0.048);
    rt
}

fn of(rt: &Runtime<State>, key: &str) -> ElementInfo {
    let found = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting);
    found.unwrap_or_else(|| panic!("no {key}"))
}

fn label(rt: &Runtime<State>, key: &str) -> String {
    of(rt, key).label.unwrap_or_default()
}

fn words(rt: &Runtime<State>, key: &str) -> String {
    of(rt, key).text.unwrap_or_default()
}

fn right(rect: [f32; 4]) -> f32 {
    rect[0] + rect[2]
}

fn middle(rect: [f32; 4]) -> [f32; 2] {
    [rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0]
}

/// The weight of a row's name.
fn weight(rt: &Runtime<State>, row: &str, name: &str) -> f32 {
    let [_, top, _, tall] = of(rt, row).rect;
    let all = rt.elements();
    let named = |e: &&ElementInfo| {
        !e.exiting && e.text.as_deref() == Some(name) && e.rect[1] >= top && e.rect[1] < top + tall
    };
    let found = all
        .iter()
        .find(named)
        .unwrap_or_else(|| panic!("no {name} in {row}"));
    found.text_style.as_ref().expect("a text style").weight
}

/// Every mark a row can have at its right side.
const MARKS: [&str; 5] = ["count", "busy", "unread", "new", "time"];

fn mark(rt: &Runtime<State>, row: &str) -> Vec<&'static str> {
    MARKS
        .into_iter()
        .filter(|mark| present(rt, &format!("{row}-{mark}")))
        .collect()
}

#[test]
fn a_row_shows_one_mark_the_one_that_matters_most() {
    for (scene, size) in [
        (crew::rail_scene as fn(&mut State), DESKTOP),
        (crew::rail_phone_scene, PHONE),
        (crew::code_rail_scene, DESKTOP),
    ] {
        let rt = drawn(scene, size);
        for (row, shown) in [
            ("crew-member-nina", "unread"),
            ("crew-member-raka", "count"),
            ("crew-member-mia", "busy"),
            ("crew-member-bima", "time"),
            ("crew-member-leo", "time"),
            ("crew-member-sari", "new"),
            ("crew-rail-group-shop-team", "count"),
            ("crew-rail-group-month-end", "busy"),
            ("crew-rail-group-suppliers", "time"),
            ("crew-rail-group-market", "unread"),
        ] {
            assert_eq!(mark(&rt, row), [shown], "{row} at {size:?}");
            let (row, mark) = (of(&rt, row).rect, of(&rt, &format!("{row}-{shown}")).rect);
            assert!(
                right(mark) <= right(row),
                "{shown} is inside {row:?}: {mark:?}"
            );
            assert!(
                (middle(mark)[1] - middle(row)[1]).abs() <= 1.0,
                "{shown} is in the middle of the row's height"
            );
        }
        assert_eq!(words(&rt, "crew-member-bima-time"), "10:10");
        let day = words(&rt, "crew-member-leo-time");
        assert!(
            ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].contains(&day.as_str()),
            "{day}"
        );
    }
}

#[test]
fn a_long_name_makes_room_for_the_mark() {
    for (scene, size) in [
        (crew::rail_scene as fn(&mut State), DESKTOP),
        (crew::rail_phone_scene, (320.0, 640.0)),
    ] {
        let rt = drawn(scene, size);
        let all = rt.elements();
        let name = all
            .iter()
            .find(|e| {
                e.text
                    .as_deref()
                    .is_some_and(|t| t.starts_with("Suppliers"))
            })
            .expect("the group's name");
        let time = of(&rt, "crew-rail-group-suppliers-time");
        assert!(
            right(name.rect) < time.rect[0],
            "{:?} against {:?}",
            name.rect,
            time.rect
        );
        assert!(right(time.rect) <= size.0);
    }
}

#[test]
fn an_unread_name_is_heavier_and_the_row_says_so() {
    let rt = drawn(crew::rail_scene, DESKTOP);
    assert_eq!(weight(&rt, "crew-member-nina", "Nina"), 600.0);
    assert_eq!(weight(&rt, "crew-member-bima", "Bima"), 500.0);
    assert_eq!(label(&rt, "crew-member-nina"), "Nina, unread");
    assert_eq!(label(&rt, "crew-member-bima"), "Bima");
    assert_eq!(label(&rt, "crew-member-raka"), "Raka, 1 needs you, working");
    // A group says it as a teammate does.
    assert_eq!(weight(&rt, "crew-rail-group-market", "Market stall"), 600.0);
    assert_eq!(weight(&rt, "crew-rail-group-suppliers", "Suppliers and deliveries in December"), 500.0);
    assert_eq!(label(&rt, "crew-rail-group-market"), "Market stall, unread");
    assert_eq!(label(&rt, "crew-rail-group-month-end"), "Month-end, working, unread");
}

#[test]
fn a_paused_member_keeps_the_right_side_for_what_waits() {
    let mut rt = drawn(crew::rail_scene, DESKTOP);
    let (moon, row) = (
        of(&rt, "crew-member-leo-paused").rect,
        of(&rt, "crew-member-leo").rect,
    );
    assert!(
        moon[0] < middle(row)[0],
        "the moon is beside the name: {moon:?} in {row:?}"
    );
    assert_eq!(label(&rt, "crew-member-leo-paused"), "Paused");
    rt.update(|s, _| {
        s.rail
            .live
            .activity
            .apply(json!({"sessionId": "crew-leo", "needsYou": true}))
            .expect("a frame")
    });
    rt.frame(0.1);
    assert!(present(&rt, "crew-member-leo-paused"));
    assert_eq!(mark(&rt, "crew-member-leo"), ["count"]);
    assert_eq!(label(&rt, "crew-member-leo"), "Leo, paused, 1 needs you");
}

#[test]
fn a_chat_nobody_wrote_in_has_no_time() {
    let mut rt = drawn(crew::rail_scene, DESKTOP);
    rt.update(|s, _| {
        let chats = s.session.chats.list_mut();
        chats
            .iter_mut()
            .filter(|c| c.session_id == "crew-bima")
            .for_each(|c| c.last_activity_at = c.created_at);
        // An older host sends no time for a group.
        s.crew_rooms_activity(&json!({"groups": [{"groupId": "suppliers", "running": 0}]}));
    });
    rt.frame(0.1);
    assert!(mark(&rt, "crew-member-bima").is_empty());
    assert!(mark(&rt, "crew-rail-group-suppliers").is_empty());
}

#[test]
fn a_teammate_is_new_only_until_somebody_wrote() {
    // The host forgets that a turn ended once it was read, so only the chat's own times are left.
    for (wrote, shown) in [(false, "new"), (true, "time")] {
        let mut s = State::default();
        crew::rail_scene(&mut s);
        let hired = crate::ids::now_ms() - 60_000.0;
        let chat = json!({"sessionId": "crew-sari", "title": "sari", "kind": "crew", "createdAt": hired,
            "lastActivityAt": if wrote { hired + 30_000.0 } else { hired }});
        s.session.chats.list_mut().push(serde_json::from_value(chat).expect("a chat"));
        s.crew.open_page(CrewPage::Member { id: "sari".into() });
        s.crew.member_chat = MemberChat::Open { member_id: "sari".into(), chat_id: "crew-sari".into() };
        s.session.chat.loaded.insert("crew-sari".into());
        let rt = runtime_with(s, DESKTOP);
        assert_eq!(mark(&rt, "crew-member-sari"), [shown]);
        let job = if wrote { "Product photos" } else { "Product photos · new" };
        assert_eq!(words(&rt, "crew-member-job"), job);
    }
}

#[test]
fn the_rail_says_that_nobody_is_there_only_once_the_crew_was_read() {
    let empty = |rt: &Runtime<State>| (present(rt, "crew-zero-No groups yet"), present(rt, "crew-zero-Hire someone"));
    for scene in [crew::shell_scene, crew::computer_off_light_scene, crew::unavailable_scene] {
        let rt = drawn(scene, DESKTOP);
        assert_eq!(empty(&rt), (false, false));
        assert!(present(&rt, "crew-group-new") && present(&rt, "crew-hire-add"), "the parts keep their names");
    }
    let mut s = State::default();
    crew::shell_scene(&mut s);
    s.crew.apply_watch(json!({"members": []})).expect("an empty crew");
    assert_eq!(empty(&runtime_with(s, DESKTOP)), (true, true));
    // The link went away after the crew was read: who was there stays.
    let rt = drawn(crew::computer_off_scene, DESKTOP);
    assert!(present(&rt, "crew-member-mia"));
}

#[test]
fn the_folded_rail_has_a_line_and_a_whole_plus_for_each_part() {
    let mut rt = drawn(crew::rail_folded_scene, DESKTOP);
    for (key, name) in [("crew-group-new", "New group"), ("crew-hire-add", "Hire someone")] {
        let plus = of(&rt, key);
        assert_eq!((middle(plus.rect)[0], plus.rect[2]), (28.0, 28.0), "{key} in line with the icons");
        assert_eq!((plus.label.as_deref(), plus.help.as_deref()), (Some(name), Some(name)));
    }
    let lines = rt.elements().into_iter().filter(|e| e.key.as_deref() == Some("rail-section-divider-line") && e.rect[0] < 56.0);
    assert_eq!(lines.count(), 2);
    let titles = rt.elements().into_iter().filter(|e| e.rect[0] < 56.0 && matches!(e.text.as_deref(), Some("Groups" | "Crew")));
    assert_eq!(titles.count(), 0, "no room for the words");
    tap(&mut rt, "crew-group-new");
    assert!(rt.state.crew_ui.groups.draft.is_some());
}

#[test]
fn codes_folded_rail_shows_that_there_is_more_and_that_a_hidden_row_waits() {
    let folded = |size: (f32, f32), change: fn(&mut State)| {
        let mut s = State::default();
        crew::code_rail_folded_scene(&mut s);
        change(&mut s);
        runtime_with(s, size)
    };
    // There is room for everybody in a window of this height.
    let rt = folded(DESKTOP, |_| {});
    let tops = ["rail-automations", "rail-section-crew", "code-crew-home", "code-crew-toggle", "code-crew-add"].map(|key| of(&rt, key).rect[1]);
    assert!(tops.is_sorted(), "a line, then who it is, then what one can do: {tops:?}");
    let band = of(&rt, "code-crew-rows").rect;
    let last = of(&rt, "crew-rail-group-month-end").rect;
    assert!(last[1] + last[3] <= band[1] + band[3] + 0.5, "nobody is cut: {last:?} in {band:?}");
    assert_eq!(label(&rt, "code-crew-home"), "Crew", "every row says it itself");

    const LOW: (f32, f32) = (1440.0, 480.0);
    let rt = folded(LOW, |_| {});
    let band = of(&rt, "code-crew-rows").rect;
    let sixth = of(&rt, "crew-member-sari").rect;
    assert_eq!(band[1] + band[3], middle(sixth)[1], "the sixth face is cut in half");
    assert_eq!(label(&rt, "code-crew-home"), "Crew, 1 thing needs you", "Shop team waits under the cut");

    let rt = folded(LOW, |s| s.crew.groups.clear());
    assert!(present(&rt, "crew-member-raka-dot"));
    assert_eq!(label(&rt, "code-crew-home"), "Crew", "Raka is on screen and says it");

    // Groups are lower than people, and one of them is cut as well.
    let rt = folded(LOW, |s| s.crew.members.retain(|m| ["nina", "raka", "mia", "bima"].contains(&m.id.as_str())));
    let band = of(&rt, "code-crew-rows").rect;
    assert_eq!(band[1] + band[3], middle(of(&rt, "crew-rail-group-month-end").rect)[1]);
}

#[test]
fn the_folded_rail_still_says_who_needs_you() {
    for scene in [
        crew::rail_folded_scene as fn(&mut State),
        crew::code_rail_folded_scene,
    ] {
        let rt = drawn(scene, DESKTOP);
        for row in [
            "crew-member-nina",
            "crew-member-raka",
            "crew-rail-group-shop-team",
            "crew-rail-group-market",
        ] {
            let (dot, row) = (of(&rt, &format!("{row}-dot")).rect, of(&rt, row).rect);
            assert!(
                middle(dot)[0] > middle(row)[0] && middle(dot)[1] < middle(row)[1],
                "top right: {dot:?} in {row:?}"
            );
        }
        assert_ne!(
            of(&rt, "crew-member-raka-dot").fill,
            of(&rt, "crew-member-nina-dot").fill,
            "needs you is not unread"
        );
        assert_eq!(
            of(&rt, "crew-rail-group-market-dot").fill,
            of(&rt, "crew-member-nina-dot").fill,
        );
        assert_eq!(
            of(&rt, "crew-rail-group-market").help.as_deref(),
            Some("Market stall · unread")
        );
        for busy in ["crew-member-mia-busy", "crew-rail-group-month-end-busy"] {
            assert!(present(&rt, busy), "{busy}");
        }
        assert!(!present(&rt, "crew-member-bima-dot") && !present(&rt, "crew-member-bima-time"));
        for row in ["crew-member-raka", "crew-rail-group-shop-team"] {
            let row = of(&rt, row).rect;
            assert!(
                (middle(row)[0] - 28.0).abs() <= 0.5,
                "in line with the icons: {row:?}"
            );
        }
        assert_eq!(
            of(&rt, "crew-member-raka").help.as_deref(),
            Some("Raka · 1 needs you · working")
        );
        assert_eq!(
            of(&rt, "crew-member-leo").help.as_deref(),
            Some("Leo · paused")
        );
    }
    let rt = drawn(crew::rail_folded_scene, DESKTOP);
    let (dot, today) = (
        of(&rt, "crew-nav-Today-dot").rect,
        of(&rt, "crew-nav-Today"),
    );
    assert!(middle(dot)[0] > middle(today.rect)[0] && middle(dot)[1] < middle(today.rect)[1]);
    assert_eq!(today.help.as_deref(), Some("Today · 1 needs you"));
}

#[test]
fn a_group_with_one_member_left_still_has_two_circles() {
    let rt = drawn(crew::rail_scene, DESKTOP);
    let row = of(&rt, "crew-rail-group-suppliers").rect;
    let all = rt.elements();
    let inside = |key: &str| {
        let found = all.iter().find(|e| {
            let at = middle(e.rect);
            e.key.as_deref() == Some(key)
                && at[1] > row[1]
                && at[1] < row[1] + row[3]
                && at[0] > row[0]
                && at[0] < right(row)
        });
        found.unwrap_or_else(|| panic!("no {key}")).rect
    };
    let (leo, empty) = (inside("face0"), inside("place1"));
    assert_eq!(leo[2], empty[2], "the same size");
    assert!(
        empty[0] > leo[0] && empty[1] > leo[1],
        "overlapped as two faces are"
    );
}

#[test]
fn the_foot_of_the_rail_is_settings_and_nothing_else() {
    let mut rt = drawn(crew::rail_scene, DESKTOP);
    let row = of(&rt, "crew-settings").rect;
    assert_eq!(row[3], 32.0);
    let all = rt.elements();
    let below: Vec<_> = all
        .iter()
        .filter(|e| {
            !e.exiting
                && e.rect[0] < right(row)
                && middle(e.rect)[1] >= row[1]
                && middle(e.rect)[0] < right(row)
        })
        .filter_map(|e| e.text.clone())
        .filter(|words| ["Settings", "Workspace", "Help"].contains(&words.as_str()))
        .collect();
    assert_eq!(below, ["Settings"]);
    assert!(!all
        .iter()
        .any(|e| !e.exiting && e.label.as_deref() == Some("Help")));
    tap(&mut rt, "crew-settings");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Settings);
}

#[test]
fn the_switch_menu_marks_the_workspace_with_a_fill() {
    for (size, tall) in [(DESKTOP, 32.0), (PHONE, 44.0)] {
        let mut s = State::default();
        crew::rail_scene(&mut s);
        let mut rt = runtime_with(s, size);
        tap_settled(&mut rt, "workspace-switch-mark");
        let (code, crew) = (
            of(&rt, "workspace-switch-item0"),
            of(&rt, "workspace-switch-item1"),
        );
        assert_eq!(
            (code.label.as_deref(), crew.label.as_deref()),
            (Some("Code"), Some("Crew"))
        );
        assert!(crew.fill.a > 0.0 && code.fill.a == 0.0, "Crew is on");
        assert!(code.rect[3] >= tall);
        let all = rt.elements();
        let shows = |words: &str| {
            all.iter()
                .any(|e| !e.exiting && e.text.as_deref() == Some(words))
        };
        assert!(shows("Projects and terminals") && shows("People who work for you"));
        assert!(!present(&rt, "indicator"), "no tick");
        assert_eq!(
            present(&rt, "shortcut"),
            size == DESKTOP,
            "a phone has no keys to press"
        );
        tap(&mut rt, "workspace-switch-item0");
        assert_eq!(rt.state.crew.mode, WorkspaceMode::Code);
    }
}

fn marks_read(s: &State) -> Vec<Value> {
    let sent = s.session.sync.sent.iter();
    sent.filter_map(|c| match c {
        Command::Call {
            kind: WsRequestType::MarkChatRead,
            payload,
            ..
        } => Some(payload["sessionId"].clone()),
        _ => None,
    })
    .collect()
}

#[test]
fn opening_a_members_chat_marks_it_read_and_not_a_tab_behind_crew() {
    let mut s = State::default();
    crew::rail_scene(&mut s);
    s.session.status = Status::Live;
    (s.notify.focused, s.notify.visible) = (true, true);
    s.rail_read_marker();
    assert!(marks_read(&s).is_empty(), "nobody opened it yet");
    s.crew.open_page(CrewPage::Member { id: "nina".into() });
    s.crew.member_chat = MemberChat::Open {
        member_id: "nina".into(),
        chat_id: "crew-nina".into(),
    };
    s.rail_read_marker();
    assert_eq!(marks_read(&s), ["crew-nina"]);
    let rt = runtime_with(s, DESKTOP);
    assert!(!present(&rt, "crew-member-nina-unread"), "it is on screen");
    assert_eq!(weight(&rt, "crew-member-nina", "Nina"), 500.0);
}

#[test]
fn a_chat_open_in_code_stays_unread_while_crew_covers_it() {
    let mut s = State::default();
    crew::code_first_chat_scene(&mut s);
    (s.notify.focused, s.notify.visible) = (true, true);
    let unread = json!({"sessions": {"crew-sari": {"unread": true, "turnEnd": {"seq": 4, "logEpoch": "a"}}}});
    s.apply(Output::WatchState {
        watch: WsWatchName::ChatActivity,
        scope: String::new(),
        state: unread,
    });
    assert!(s.viewing().contains("crew-sari"), "it shows in Code");
    s.crew.mode = WorkspaceMode::Crew;
    s.crew.open_page(CrewPage::Today);
    s.rail_read_marker();
    assert!(marks_read(&s).is_empty());
}

/// The chat list is told of a chat when a turn begins, and Code's list keeps its order.
#[test]
fn the_time_is_that_of_the_answer_and_the_chat_list_stays_as_it_is() {
    let mut rt = drawn(crew::rail_scene, DESKTOP);
    let day = 86_400_000.0;
    rt.update(|s, _| {
        let bima = s.session.chats.list_mut().iter_mut().find(|c| c.session_id == "crew-bima");
        let bima = bima.expect("Bima's chat");
        (bima.created_at, bima.last_activity_at) = (crate::ids::now_ms() - 9.0 * day, crate::ids::now_ms() - 3.0 * day);
    });
    let tells = |rt: &mut Runtime<State>, record: Value| {
        rt.update(|s, _| s.chat_activity_watched(None, Some(record)));
        rt.frame(0.1);
    };
    // Read elsewhere, which is no answer.
    tells(&mut rt, json!({"sessionId": "crew-bima", "unread": true}));
    tells(&mut rt, json!({"sessionId": "crew-bima"}));
    let began = words(&rt, "crew-member-bima-time");
    assert!(!began.contains(':'), "a day of the week: {began}");
    let order = |rt: &Runtime<State>| -> Vec<f64> { rt.state.session.chats.list().iter().map(|c| c.last_activity_at).collect() };
    let before = order(&rt);

    tells(&mut rt, json!({"sessionId": "crew-bima", "busy": true}));
    tells(&mut rt, json!({"sessionId": "crew-bima", "turnEnd": {"seq": 9, "logEpoch": "a"}}));
    assert!(words(&rt, "crew-member-bima-time").contains(':'), "the time of day");
    assert_eq!(order(&rt), before);
}
