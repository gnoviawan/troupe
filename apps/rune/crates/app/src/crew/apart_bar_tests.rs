//! The ways into and out of a chat a teammate has apart from their own: they fit beside a long name,
//! lead back the way the person came, and the row that comes over a talk moves nothing in it.

use model::crew::{CrewPage, WorkspaceMode};
use model::workspace::CrewTab;
use rune::Runtime;
use serde_json::{Value, json};

use crate::crew::apart_scenes::{ASKED, IDEAS, chats, hand_offs};
use crate::crew::code_tab_scenes::in_code;
use crate::crew::room_scenes::turn;
use crate::new_chat::QuickView;
use crate::tests::{present, runtime_with, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
/// The smallest phone, a phone, and the smallest window that has its own buttons over the bar.
const NARROW: [(f32, f32); 3] = [(320.0, 640.0), PHONE, (1024.0, 768.0)];
const OWN: &str = "crew-bima";
const LINE: &str = "crew-apart-bima-teammates";
const IDEA_LINE: &str = "crew-apart-bima-ideas";
const ROW: &str = "crew-other-work";
const BACK: &str = "crew-apart-back-bima-teammates";
/// The arrow of such a chat in Code, for everybody.
const ARROW: &str = "code-crew-apart-leave";
/// 40 letters and 80, as many as a name can have.
const NAMES: [&str; 2] =
    ["Bima Adiwangsa Kusumadewa Prawirodirdjoe", "Bima Adiwangsa Kusumadewa Prawirodirdjoe Bima Adiwangsa Kusumadewa Prawirodirdjo"];

fn scene(scene: fn(&mut State)) -> State {
    let mut s = State::default();
    scene(&mut s);
    s
}

/// `scene` in a narrow window, with Bima called `name`.
fn named(open: fn(&mut State), name: &str, size: (f32, f32)) -> Runtime<State> {
    let mut s = scene(open);
    s.crew.members.iter_mut().find(|m| m.id == "bima").expect("Bima").name = name.to_owned();
    s.draws_caption = size.0 > 1000.0;
    runtime_with(s, size)
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    let found = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting);
    found.unwrap_or_else(|| panic!("no element keyed {key}")).rect
}

fn label(rt: &Runtime<State>, key: &str) -> String {
    let found = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting);
    found.unwrap_or_else(|| panic!("no element keyed {key}")).label.unwrap_or_default()
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)))
}

/// The words that show between the edges of the element with this key, with where each stands. A
/// talk that is longer than its place has more of them above it, which nobody sees.
fn words_in(rt: &Runtime<State>, key: &str) -> Vec<(String, [f32; 4])> {
    let [x, y, w, h] = rect(rt, key);
    let inside = |r: &[f32; 4]| r[0] + r[2] / 2.0 >= x && r[0] + r[2] / 2.0 <= x + w && r[1] >= y - 0.5 && r[1] + r[3] <= y + h + 0.5;
    let shows = |r: &[f32; 4]| r[2] > 0.0 && r[3] > 0.0;
    let all = rt.elements().into_iter().filter(|e| !e.exiting && shows(&e.visible) && inside(&e.rect));
    all.filter_map(|e| Some((e.text.as_deref()?.to_owned(), e.rect))).collect()
}

fn update(rt: &mut Runtime<State>, change: impl FnOnce(&mut State)) {
    rt.update_if(|s, _| {
        change(s);
        true
    });
    rt.settle_all();
    rt.frame(0.1);
}

#[test]
fn a_long_name_leaves_the_way_back_whole_in_crew_and_in_code() {
    for name in NAMES {
        for size in NARROW {
            for (open, bar) in [
                (crew::apart_open_scene as fn(&mut State), "crew-chat-head"),
                (crew::apart_open_code_scene, "code-crew-apart-bar"),
            ] {
                let rt = named(open, name, size);
                let (bar, back) = (rect(&rt, bar), rect(&rt, BACK));
                assert!(bar[0] >= 0.0 && bar[0] + bar[2] <= size.0 + 0.5, "{bar:?} at {size:?}");
                assert!(back[0] >= bar[0] && back[0] + back[2] <= bar[0] + bar[2] + 0.5, "{back:?} in {bar:?} at {size:?}");
                let words = words_in(&rt, BACK);
                let [(words, at)] = words.as_slice() else { panic!("{words:?} at {size:?}") };
                assert!(words == "Open chat" && at[2] <= back[2] && at[3] < 30.0, "{words} {at:?} in {back:?}");
            }
        }
    }
}

#[test]
fn a_long_name_runs_into_nothing_in_the_bar_and_the_row() {
    for name in NAMES {
        for size in NARROW {
            let rt = named(crew::apart_open_scene, name, size);
            let back = rect(&rt, BACK);
            let drawn = rt.elements();
            let is_title = |text: &str| text.starts_with("Bima Adiwangsa");
            let title = drawn.iter().find(|e| !e.exiting && e.text.as_deref().is_some_and(is_title) && e.rect[1] < back[1] + back[3]);
            let title = title.expect("whose chat it is").rect;
            assert!(title[0] >= 0.0 && title[0] + title[2] <= back[0] + 0.5, "{title:?} {back:?} at {size:?}");

            let rt = named(crew::apart_scene, name, size);
            let (row, asked, ideas) = (rect(&rt, ROW), rect(&rt, LINE), rect(&rt, IDEA_LINE));
            assert!(row[0] >= 0.0 && row[0] + row[2] <= size.0 + 0.5 && row[3] <= 44.5, "{row:?} at {size:?}");
            assert!(asked[0] + asked[2] <= ideas[0] && asked[1] == ideas[1], "{asked:?} {ideas:?}");
        }
    }
}

/// From Bima's chat to what Nina asked for and back with "Open chat": the arrow leads where it did.
#[test]
fn open_chat_goes_back_when_the_teammates_chat_is_the_step_before() {
    for size in [DESKTOP, PHONE] {
        let mut s = scene(crew::apart_scene);
        s.crew_ui.place_loaded = true;
        s.crew_address_sync();
        let mut rt = runtime_with(s, size);
        let out = rt.state.leave_crew_page_words();
        for _ in 0..2 {
            tap_settled(&mut rt, LINE);
            update(&mut rt, State::crew_address_sync);
            tap_settled(&mut rt, BACK);
            update(&mut rt, State::crew_address_sync);
            assert_eq!(rt.state.crew.crew_page, CrewPage::Member { id: "bima".into() });
            assert_eq!(rt.state.leave_crew_page_words(), out, "{size:?}");
        }
    }
    // From another page it is a step on.
    let mut s = scene(crew::apart_scene);
    s.crew_ui.place_loaded = true;
    s.crew.enter(CrewPage::Activity);
    s.crew_address_sync();
    s.open_chat_in_place(ASKED);
    s.crew_address_sync();
    let mut rt = runtime_with(s, PHONE);
    tap_settled(&mut rt, BACK);
    assert_eq!(rt.state.crew.crew_page, CrewPage::Member { id: "bima".into() });
}

/// Bima was let go, and Code has a project open, or none.
fn left_in_code(project: bool) -> State {
    let mut s = State::default();
    if project {
        in_code(&mut s, crew::apart_left_scene);
    } else {
        crew::apart_left_scene(&mut s);
        s.crew.mode = WorkspaceMode::Code;
        s.crew_ui.place_loaded = true;
    }
    s
}

#[test]
fn back_from_the_work_of_somebody_who_left_shows_what_was_under_it_in_code() {
    for size in [DESKTOP, PHONE] {
        for project in [true, false] {
            // Opened over a group.
            let mut s = left_in_code(project);
            s.open_group_here("shop-team");
            s.open_chat_in_place(ASKED);
            let mut rt = runtime_with(s, size);
            assert!(says(&rt, "14 kg are roasted") && !says(&rt, "Open chat"));
            assert_eq!(label(&rt, ARROW), "Back to the group", "{size:?}, a project: {project}");
            tap_settled(&mut rt, ARROW);
            assert_eq!(rt.state.groups_on_screen(), ["shop-team"], "{size:?}, a project: {project}");
            assert!(!says(&rt, "14 kg are roasted") && rt.state.crew.mode == WorkspaceMode::Code);

            // Over nothing: the panes of the project are there, and without one Crew's page is.
            let mut s = left_in_code(project);
            s.open_chat_in_place(ASKED);
            let mut rt = runtime_with(s, size);
            if !project {
                assert_eq!(label(&rt, ARROW), "Back to Crew", "{size:?}");
            }
            tap_settled(&mut rt, ARROW);
            let shows = rt.state.new_chat.quick.clone();
            assert_eq!(shows, (!project).then_some(QuickView::Crew(CrewTab::Home)), "{size:?}");
            assert!(!says(&rt, "14 kg are roasted"));
        }
    }
}

#[test]
fn a_chat_apart_has_one_bar_in_code_with_the_arrow_first() {
    const OWN_CHAT: &str = "Open Bima's chat";
    for size in [DESKTOP, (1024.0, 768.0), (1024.0, 600.0)] {
        let rt = named(crew::apart_open_code_scene, "Bima", size);
        let bar = rect(&rt, "code-crew-apart-bar");
        assert_eq!((bar[1], bar[3]), (0.0, 44.0), "it stands in the row the tabs had at {size:?}");
        let [arrow, title, own, buttons] =
            [ARROW, "code-crew-apart-title", BACK, crate::window_caption::DRAWN].map(|key| rect(&rt, key));
        assert!(arrow[0] - bar[0] <= 16.0 && arrow[0] + arrow[2] <= title[0], "{arrow:?} {title:?} at {size:?}");
        assert!(title[0] + title[2] <= own[0], "{title:?} {own:?} at {size:?}");
        assert!(own[0] + own[2] <= buttons[0], "{own:?} is clear of {buttons:?} at {size:?}");
        assert_eq!(label(&rt, ARROW), "Back to the chat");
        let shows = words_in(&rt, "code-crew-apart-bar").into_iter().map(|(words, _)| words).filter(|words| words.len() > 2);
        assert_eq!(shows.collect::<Vec<_>>(), ["Bima's work for teammates", OWN_CHAT], "{size:?}");
        let named = rt.elements().into_iter().filter(|e| !e.exiting && e.label.as_deref() == Some(OWN_CHAT));
        assert_eq!(named.count(), 1, "no other bar at {size:?}");
    }
    for size in [(320.0, 640.0), PHONE] {
        let rt = named(crew::apart_open_code_scene, "Bima", size);
        assert!(!present(&rt, "phone-menu"), "the arrow stands where the menu was");
        let (arrow, title) = (rect(&rt, ARROW), rect(&rt, "code-crew-apart-title"));
        assert!(arrow[0] <= 8.0 && arrow[2] >= 44.0 && arrow[3] >= 44.0, "{arrow:?} at {size:?}");
        assert!(present(&rt, "phone-more-button"), "with what the header had in its menu");
        assert!(title[3] <= 36.5 && title[0] + title[2] <= rect(&rt, BACK)[0], "{title:?} at {size:?}");
        assert_eq!(label(&rt, ARROW), "Back to the chat");
    }
}

#[test]
fn the_arrow_and_escape_lead_back_to_the_chat_under_it_and_the_rail_keeps_the_teammate() {
    let marked = |rt: &Runtime<State>| {
        let row = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("crew-member-bima") && !e.exiting);
        row.expect("Bima in the rail").fill.a > 0.0
    };
    for size in [DESKTOP, PHONE] {
        for escape in [false, true] {
            let mut rt = runtime_with(scene(crew::apart_open_code_scene), size);
            rt.on_key = Some(|s, key, tx| crate::keys::on_key(s, key, tx));
            assert_eq!(rt.state.routed_chat().as_deref(), Some(ASKED));
            assert!(size == PHONE || marked(&rt), "Bima is marked while a chat of theirs is open");
            if escape {
                rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
                rt.settle_all();
                rt.frame(0.1);
            } else {
                tap_settled(&mut rt, ARROW);
            }
            assert_eq!(rt.state.routed_chat().as_deref(), Some(OWN), "{size:?}, by Escape: {escape}");
            assert!(!present(&rt, ARROW) && (size == PHONE || marked(&rt)));
        }
    }
}

/// Bima and the person talked for long, and nobody asked Bima for anything yet.
fn long_talk(open: fn(&mut State)) -> State {
    let mut s = scene(open);
    chats(&mut s, &[]);
    hand_offs(&mut s, Vec::new());
    s.crew_initiative_watched(&json!({"members": [], "ideas": []}));
    let words = "A line about the packaging.\n\n".repeat(4);
    let messages = (0..30).map(|n| {
        let role = if n % 2 == 0 { "user" } else { "agent" };
        let blocks = json!([{"type": "text", "text": words}]);
        let message = json!({"id": format!("n{n}"), "role": role, "blocks": blocks, "streaming": false, "timestamp": f64::from(n) * 1000.0});
        serde_json::from_value(message).expect("a message")
    });
    s.session.chat.acp.messages.insert(OWN.into(), messages.collect());
    s
}

/// The long talk is read further up while `over` puts something over it (true) and takes it away.
/// What is read keeps its place both times. `key` is what comes.
fn stays_where_it_is_read(open: fn(&mut State), rows: &str, size: (f32, f32), key: &str, over: impl Fn(&mut State, bool)) {
    let mut rt = runtime_with(long_talk(open), size);
    let tick = |rt: &mut Runtime<State>, on: bool| {
        rt.update_if(|s, tx| {
            over(s, on);
            s.crew_apart_tick(tx);
            true
        });
        for _ in 0..30 {
            rt.frame(0.1);
        }
    };
    tick(&mut rt, false);
    for _ in 0..8 {
        rt.wheel(size.0 / 2.0 + 60.0, 400.0, 120.0);
        rt.frame(0.016);
    }
    tick(&mut rt, false);
    let scroller = ui::chat::scroll_key(OWN);
    assert_eq!(rt.scroll_at_bottom(&scroller), Some(false), "it is read further up at {size:?}");
    let before = rect(&rt, rows)[1];
    for on in [true, false] {
        tick(&mut rt, on);
        assert_eq!(present(&rt, key), on, "{key} at {size:?}");
        let after = rect(&rt, rows)[1];
        assert!((after - before).abs() <= 1.0, "{before} then {after} in {rows} at {size:?}, {key}: {on}");
    }
}

#[test]
fn the_row_that_comes_over_a_talk_leaves_it_where_it_is_read() {
    for size in [DESKTOP, PHONE] {
        for (open, rows) in [
            (crew::apart_scene as fn(&mut State), crate::crew::transcript::rows_key(OWN)),
            (crew::apart_code_scene, ui::chat::rows_key(OWN)),
        ] {
            stays_where_it_is_read(open, &rows, size, ROW, |s, on| {
                let apart: &[(&str, &str, bool)] = if on { &[(ASKED, "teammates", false), (IDEAS, "initiative", false)] } else { &[] };
                chats(s, apart);
            });
        }
    }
}

#[test]
fn the_line_of_a_pause_or_of_a_computer_that_is_off_leaves_the_talk_where_it_is_read() {
    let rows = crate::crew::transcript::rows_key(OWN);
    for size in [DESKTOP, PHONE] {
        stays_where_it_is_read(crew::apart_scene, &rows, size, "crew-record-banner", |s, on| {
            s.crew.paused_until = on.then(|| crate::ids::now_ms() as u64 + 3_600_000);
        });
        stays_where_it_is_read(crew::apart_scene, &rows, size, "crew-computer-off", |s, on| {
            use client::link::Status;
            s.session.status = if on { Status::Reconnecting { tries: 3, delay_s: 1.0 } } else { Status::Live };
        });
    }
}

/// Raka works for a teammate and needs an answer there, which holds up the turn in the group.
#[test]
fn a_waiting_row_leads_to_the_chat_that_is_in_no_list() {
    for size in [DESKTOP, PHONE] {
        let mut s = scene(crew::group_waiting_answer_scene);
        let mut members = json!(s.crew.members);
        let raka = members.as_array_mut().expect("members").iter_mut().find(|m| m["id"] == "raka").expect("Raka");
        raka["chats"] = json!([{"chatId": "raka-teammates", "place": {"kind": "teammates"}, "ended": false}]);
        let groups = crate::crew::group_scenes::groups();
        s.crew.apply_watch(json!({"members": members, "groups": groups})).expect("the crew");
        let waits = json!({
            "state": "queued", "waiting": "busy", "startedAt": null, "finishedAt": null, "waitsFor": {"place": {"kind": "teammates"}},
        });
        let entries: [Value; 1] = [turn(7, "t-raka", "Raka", &waits)];
        s.crew_room_watched("group:shop-team", &json!({"groupId": "shop-team", "entries": entries}), true);
        let needs = json!({"busy": true, "needsYou": true, "unread": false});
        s.rail.live.activity.replace(json!({"sessions": {"raka-teammates": needs}})).expect("the activity");
        let mut rt = runtime_with(s, size);
        if !present(&rt, "crew-group-waits-in-t-raka") {
            crate::crew_rooms_tests::open_at_work(&mut rt);
        }
        assert!(crate::crew_rooms_tests::at_work(&rt, "Waiting, Raka needs your answer in another chat first."), "{size:?}");
        tap_settled(&mut rt, "crew-group-waits-in-t-raka");
        assert_eq!(rt.state.crew.crew_page, CrewPage::Chat { session_id: "raka-teammates".into() });
    }
}
