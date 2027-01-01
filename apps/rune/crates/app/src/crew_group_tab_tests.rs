//! A group in Code: it opens as a tab where the user is, behaves as a tab does, and nothing about
//! it leads to the Crew workspace.

use client::ws::{Command, Output};
use model::crew::{CrewPage, WorkspaceMode};
use model::notify::Target;
use model::workspace::{group_places, leaves, CrewTab, Event, Position};
use rune::{Key, KeyEvent, Mods, Runtime, TextEdit};
use serde_json::{json, Value};
use troupe_protocol::ws::WsWatchName;

use crate::crew::code_tabs::Shown;
use crate::crew_routines_tests::{answer, calls};
use crate::new_chat::QuickView;
use crate::tests::{present, read_reply, runtime_with, showing_alpha, tap, tap_settled};
use crate::{crew, State};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
/// Room for a whole settings page, so nothing a test presses is under the fold.
const TALL: (f32, f32) = (1440.0, 1800.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const TALL_PHONE: (f32, f32) = (390.0, 1800.0);
const SHOP: &str = "crew-group-shop-team";
const MONTH: &str = "crew-group-month-end";

/// `scene`'s crew in Code, over alpha's workspace with one chat open in it.
fn code(scene: fn(&mut State)) -> State {
    let mut s = showing_alpha();
    for call in [8, 9] {
        s.apply(read_reply(call, Value::Null));
    }
    in_code(&mut s, scene);
    s.install_new_chat("chat-1", "agent-1");
    s.session
        .workspace
        .step(Event::AddAgentChatTab("chat-1".into(), None));
    s.persist_workspace();
    s.session.sync.sent.clear();
    s
}

fn in_code(s: &mut State, scene: fn(&mut State)) {
    scene(s);
    s.crew.mode = WorkspaceMode::Code;
    s.crew.crew_page = CrewPage::Today;
    s.crew.last_crew_page = CrewPage::Today;
    s.crew.code_rail_collapsed = false;
    s.crew_ui.place_loaded = true;
}

fn update(rt: &mut Runtime<State>, change: impl FnOnce(&mut State)) {
    rt.update_if(|s, _| {
        change(s);
        true
    });
    rt.settle_all();
    rt.frame(0.1);
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.016);
    rt.frame(0.032);
}

/// The ids of the open tabs, pane by pane.
fn tabs(s: &State) -> Vec<Vec<String>> {
    leaves(s.session.workspace.root())
        .into_iter()
        .map(|leaf| leaf.tabs.iter().map(|tab| tab.id().to_owned()).collect())
        .collect()
}

/// The tab the active pane shows.
fn shown(s: &State) -> Option<String> {
    let pane = &s.session.workspace.tree().active_pane_id;
    leaves(s.session.workspace.root())
        .into_iter()
        .find(|leaf| leaf.id == *pane)?
        .active_tab_id
        .clone()
}

fn label(rt: &Runtime<State>, key: &str) -> String {
    let element = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting);
    element
        .unwrap_or_else(|| panic!("no element keyed {key}"))
        .label
        .unwrap_or_default()
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.text.as_deref().is_some_and(|text| text.contains(words)) && !e.exiting)
}

/// The host's whole view with these groups.
fn view(s: &State, groups: &Value) -> Value {
    json!({ "members": s.crew.members, "groups": groups })
}

fn groups_without(s: &State, gone: &str) -> Value {
    let kept: Vec<_> = s
        .crew
        .groups
        .iter()
        .filter(|group| group.id != gone)
        .collect();
    json!(kept)
}

fn frame(s: &mut State, groups: &Value) {
    let delta = view(s, groups);
    s.apply(Output::WatchDelta {
        watch: WsWatchName::Crew,
        scope: String::new(),
        delta,
    });
}

/// The group conversations watched and left, in order.
fn watches(s: &State) -> Vec<String> {
    let sent = s.session.sync.sent.iter();
    sent.filter_map(|c| match c {
        Command::Watch {
            watch: WsWatchName::Crew,
            scope,
        } if scope.starts_with("group:") => Some(format!("+{scope}")),
        Command::Unwatch {
            watch: WsWatchName::Crew,
            scope,
        } if scope.starts_with("group:") => Some(format!("-{scope}")),
        _ => None,
    })
    .collect()
}

#[test]
fn a_group_in_code_opens_as_one_tab_from_the_rail_and_from_crews_page() {
    for key in ["code-crew-group-shop-team", "crew-rail-group-shop-team"] {
        let mut s = code(crew::group_chat_scene);
        s.open_crew_home();
        let mut rt = runtime_with(s, TALL);
        assert!(
            !present(&rt, "crew-rail-group-launch"),
            "an archived group is not in the rail"
        );
        for _ in 0..2 {
            tap(&mut rt, key);
            assert_eq!(rt.state.crew.mode, WorkspaceMode::Code, "{key}");
            assert_eq!(
                tabs(&rt.state),
                [vec!["chat-chat-1".to_owned(), "crew-home".to_owned(), SHOP.to_owned()]],
                "{key}: one tab"
            );
            assert_eq!(shown(&rt.state).as_deref(), Some(SHOP));
            assert!(
                rt.state.code_shows_group("shop-team") && !rt.state.code_shows_group("month-end"),
                "its row is marked"
            );
            assert!(label(&rt, &format!("tab-{SHOP}")).starts_with("Shop team"));
            // The second press comes from the same place, with another tab in front.
            update(&mut rt, |s| {
                s.session
                    .workspace
                    .step(Event::AddAgentChatTab("chat-1".into(), None));
                s.open_crew_home();
            });
            assert!(
                !rt.state.code_shows_group("shop-team"),
                "Crew's page is in front now"
            );
        }
    }
}

#[test]
fn the_tab_has_the_whole_page_and_a_message_goes_out_from_it() {
    let mut s = code(crew::group_chat_scene);
    s.open_group_here("shop-team");
    let mut rt = runtime_with(s, DESKTOP);
    for key in [
        "crew-group-page",
        "crew-group-head",
        "crew-group-turn-t-raka",
        "crew-group-about",
    ] {
        assert!(present(&rt, key), "{key}");
    }
    tap(&mut rt, "crew-group-field-shop-team");
    press(&mut rt, Key::Text("Any beans left?".into()));
    press(&mut rt, Key::Enter);
    let sent = calls(&rt.state, "crew_group_send");
    assert_eq!(
        sent[0].1,
        json!({"groupId": "shop-team", "text": "Any beans left?", "mentions": []})
    );
    let delta = json!({"groupId": "shop-team", "entries": [
        {"kind": "message", "id": "m9", "seq": 40, "rev": 40, "at": 9, "text": "Fourteen kilos are left", "mentions": []}
    ]});
    update(&mut rt, |s| {
        s.apply(Output::WatchDelta {
            watch: WsWatchName::Crew,
            scope: "group:shop-team".into(),
            delta,
        })
    });
    assert!(
        says(&rt, "Fourteen kilos are left"),
        "the conversation is live"
    );
    assert_eq!(
        (rt.state.crew.mode, shown(&rt.state).as_deref()),
        (WorkspaceMode::Code, Some(SHOP))
    );
}

#[test]
fn every_open_group_is_followed_and_its_tab_says_what_it_does() {
    let mut s = code(crew::group_approval_scene);
    s.open_group_here("shop-team");
    s.open_group_here("month-end");
    s.crew_rooms_tick();
    s.crew_rooms_tick();
    assert_eq!(
        watches(&s),
        ["+group:month-end", "+group:shop-team"],
        "the one behind too, once"
    );
    let mut rt = runtime_with(s, DESKTOP);
    assert_eq!(label(&rt, &format!("tab-{SHOP}")), "Shop team, Needs you");
    assert_eq!(label(&rt, &format!("tab-{MONTH}")), "Month-end");
    assert!(
        present(&rt, "crew-rail-group-shop-team-count")
            && !present(&rt, "crew-rail-group-month-end-count")
    );

    update(&mut rt, |s| {
        s.crew_ui.approvals = model::crew_requests::Approvals::default();
        let state = json!({"groups": [{"groupId": "shop-team", "running": 1, "lastAt": 1}], "handoffsRev": 1});
        s.apply(Output::WatchState {
            watch: WsWatchName::Crew,
            scope: "groups".into(),
            state,
        });
    });
    assert_eq!(label(&rt, &format!("tab-{SHOP}")), "Shop team, Working");
    // Something unread shows on the tab behind, and not on the one that is read right now.
    update(&mut rt, |s| {
        let unread = |id: &str| json!({"groupId": id, "running": 0, "lastAt": 1, "unread": true, "readRev": 1, "saidRev": 2});
        let state = json!({"groups": [unread("shop-team"), unread("month-end")], "handoffsRev": 1});
        s.apply(Output::WatchState {
            watch: WsWatchName::Crew,
            scope: "groups".into(),
            state,
        });
    });
    assert_eq!(label(&rt, &format!("tab-{SHOP}")), "Shop team, New activity");
    assert_eq!(label(&rt, &format!("tab-{MONTH}")), "Month-end");
    tap(&mut rt, &format!("tab-close-{MONTH}"));
    update(&mut rt, |s| {
        s.crew_rooms_tick();
    });
    assert_eq!(
        watches(&rt.state).last().map(String::as_str),
        Some("-group:month-end"),
        "a closed tab is let go"
    );
}

#[test]
fn two_groups_stand_side_by_side_with_a_field_each() {
    let mut s = code(crew::group_chat_scene);
    s.open_group_here("shop-team");
    s.open_group_here("month-end");
    let pane = s.session.workspace.tree().active_pane_id.clone();
    s.session.workspace.step(Event::MoveTabToNewSplit(
        MONTH.into(),
        pane.clone(),
        pane.clone(),
        Position::Right,
    ));
    s.session
        .workspace
        .step(Event::SetActiveTab(pane, SHOP.into()));
    s.crew_rooms_tick();
    assert_eq!(s.groups_on_screen(), ["shop-team", "month-end"]);
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "crew-group-field-month-end");
    press(&mut rt, Key::Text("Close the books".into()));
    let draft = |s: &State, id: &str| {
        s.crew_ui
            .rooms
            .group(id)
            .map(|room| room.draft.text.clone())
            .unwrap_or_default()
    };
    assert_eq!(
        (
            draft(&rt.state, "month-end").as_str(),
            draft(&rt.state, "shop-team").as_str()
        ),
        ("Close the books", "")
    );
    // One group's settings, and the other keeps its conversation.
    update(&mut rt, |s| s.open_group_about("month-end"));
    assert!(present(&rt, "crew-group-about-bar") && present(&rt, "crew-group-field-shop-team"));
    assert!(!present(&rt, "crew-group-field-month-end"));
}

#[test]
fn a_new_group_from_code_is_made_in_code_and_opens_its_tab() {
    let mut rt = runtime_with(code(crew::group_empty_rail_scene), DESKTOP);
    tap_settled(&mut rt, "code-crew-add");
    tap_settled(&mut rt, "code-crew-add-menu-item1");
    assert_eq!(rt.state.crew.mode, WorkspaceMode::Code);
    assert!(present(&rt, "crew-group-form-dialog"));
    tap(&mut rt, "crew-group-pick-raka");
    tap(&mut rt, "crew-group-pick-mia");
    update(&mut rt, |s| {
        s.crew_ui.groups.draft.as_mut().expect("the form").name = TextEdit::new("Shop team")
    });
    tap(&mut rt, "crew-group-create");
    let group = calls(&rt.state, "crew_group_upsert")[0].1["group"].clone();
    let saved = view(&rt.state, &json!([group]));
    update(&mut rt, |s| answer(s, "crew_group_upsert", Ok(saved)));
    assert!(!present(&rt, "crew-group-form-dialog"));
    assert_eq!(
        (rt.state.crew.mode, shown(&rt.state).as_deref()),
        (WorkspaceMode::Code, Some(SHOP))
    );
    assert!(present(&rt, "crew-group-page"));
}

#[test]
fn a_groups_settings_are_in_its_tab_and_archiving_closes_it() {
    let mut s = code(crew::group_chat_scene);
    s.open_group_here("shop-team");
    s.open_group_about("shop-team");
    let mut rt = runtime_with(s, TALL);
    assert!(present(&rt, "crew-group-about-bar") && present(&rt, &format!("tab-{SHOP}")));
    // A press on its row shows the conversation again.
    tap(&mut rt, "crew-rail-group-shop-team");
    assert!(!present(&rt, "crew-group-about-bar") && present(&rt, "crew-group-field-shop-team"));
    update(&mut rt, |s| s.open_group_about("shop-team"));
    tap(&mut rt, "crew-group-archive");
    assert_eq!(
        calls(&rt.state, "crew_group_upsert")[0].1["group"]["archived"],
        true
    );
    assert_eq!(
        (rt.state.crew.mode, tabs(&rt.state)),
        (WorkspaceMode::Code, vec![vec!["chat-chat-1".to_owned()]])
    );
}

#[test]
fn a_deleted_group_takes_its_tabs_with_it() {
    let mut s = code(crew::group_chat_scene);
    s.open_group_here("shop-team");
    s.open_group_here("month-end");
    let mut rt = runtime_with(s, DESKTOP);
    // Behind Month-end, and changed there first.
    let mut renamed = json!(rt.state.crew.groups);
    renamed[0]["name"] = json!("Front shop");
    update(&mut rt, |s| frame(s, &renamed));
    assert!(label(&rt, &format!("tab-{SHOP}")).starts_with("Front shop"));
    let left = groups_without(&rt.state, "shop-team");
    update(&mut rt, |s| frame(s, &left));
    assert_eq!(
        tabs(&rt.state),
        [vec!["chat-chat-1".to_owned(), MONTH.to_owned()]]
    );
    // In front.
    let left = groups_without(&rt.state, "month-end");
    update(&mut rt, |s| frame(s, &left));
    assert_eq!(tabs(&rt.state), [vec!["chat-chat-1".to_owned()]]);
    assert_eq!(
        (rt.state.crew.mode, shown(&rt.state).as_deref()),
        (WorkspaceMode::Code, Some("chat-chat-1"))
    );

    // In a project that is not on screen.
    let mut s = code(crew::group_chat_scene);
    s.open_group_here("shop-team");
    s.activate_workspace("p-b", None);
    let left = groups_without(&s, "shop-team");
    frame(&mut s, &left);
    s.activate_workspace("p-a", None);
    assert_eq!(tabs(&s), [vec!["chat-chat-1".to_owned()]]);
}

#[test]
fn group_tabs_are_there_after_a_restart_whatever_is_read_first() {
    let mut s = code(crew::group_chat_scene);
    s.open_group_here("month-end");
    s.open_group_here("shop-team");
    let pane = s.session.workspace.tree().active_pane_id.clone();
    s.session.workspace.step(Event::MoveTabToNewSplit(
        SHOP.into(),
        pane.clone(),
        pane,
        Position::Right,
    ));
    s.persist_workspace();
    let record =
        serde_json::to_value(s.session.workspace.record().expect("a record")).expect("a record");
    assert!(
        !record.to_string().contains("shop-team") && !record.to_string().contains("month-end"),
        "React shares this record"
    );
    let place = serde_json::to_value(s.crew.record()).expect("a place");
    let (crew, places, open) = (
        view(&s, &json!(s.crew.groups)),
        group_places(s.session.workspace.root()),
        tabs(&s),
    );
    assert_eq!(
        open,
        [
            vec!["chat-chat-1".to_owned(), MONTH.to_owned()],
            vec![SHOP.to_owned()]
        ]
    );

    for order in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ] {
        let mut s = showing_alpha();
        for part in order {
            match part {
                0 => {
                    s.apply(read_reply(8, record.clone()));
                    s.apply(read_reply(9, Value::Null));
                }
                1 => s.apply(Output::WatchState {
                    watch: WsWatchName::Store,
                    scope: s.device_key(model::crew::KEY),
                    state: json!({"exists": true, "value": model::persistence::stored(place.clone())}),
                }),
                _ => s.apply(Output::WatchState { watch: WsWatchName::Crew, scope: String::new(), state: crew.clone() }),
            }
            s.persist_workspace();
        }
        assert_eq!(tabs(&s), open, "{order:?}");
        assert_eq!(
            group_places(s.session.workspace.root()),
            places,
            "{order:?}"
        );
        assert_eq!(
            s.crew.group_tabs.get("p-a"),
            Some(&places),
            "{order:?}: still kept"
        );
        assert_eq!(s.crew.mode, WorkspaceMode::Code);
    }
}

#[test]
fn a_group_deleted_while_the_app_was_closed_does_not_come_back() {
    let mut s = code(crew::group_chat_scene);
    s.open_group_here("shop-team");
    s.persist_workspace();
    let place = serde_json::to_value(s.crew.record()).expect("a place");
    let left = view(&s, &groups_without(&s, "shop-team"));
    let mut s = showing_alpha();
    s.apply(read_reply(8, Value::Null));
    s.apply(read_reply(9, Value::Null));
    s.apply(Output::WatchState {
        watch: WsWatchName::Store,
        scope: s.device_key(model::crew::KEY),
        state: json!({"exists": true, "value": model::persistence::stored(place)}),
    });
    assert_eq!(
        tabs(&s),
        [vec![SHOP.to_owned()]],
        "the crew is not here yet"
    );
    // Until the crew is listed the tab draws without its name.
    let mut rt = runtime_with(s, DESKTOP);
    assert_eq!(label(&rt, &format!("tab-{SHOP}")), "Group");
    update(&mut rt, |s| {
        s.apply(Output::WatchState {
            watch: WsWatchName::Crew,
            scope: String::new(),
            state: left,
        })
    });
    assert_eq!(tabs(&rt.state), [Vec::<String>::new()]);
}

#[test]
fn a_phones_group_goes_back_to_where_it_was_opened_in_code() {
    for home in [true, false] {
        let mut s = code(crew::group_chat_scene);
        if home {
            s.open_crew_home();
        }
        let mut rt = runtime_with(s, TALL_PHONE);
        if home {
            tap_settled(&mut rt, "code-crew-group-shop-team");
        } else {
            rt.update(|s, _| s.open_drawer());
            rt.settle_all();
            rt.frame(0.016);
            // The members fill the drawer's band, so the groups start below its edge.
            let (x, y) = rt.find("code-crew-rows").expect("the drawer lists the crew");
            for _ in 0..12 {
                rt.wheel(x, y, -120.0);
                rt.frame(0.016);
            }
            rt.settle_all();
            rt.frame(0.1);
            tap_settled(&mut rt, "crew-rail-group-shop-team");
        }
        assert_eq!(rt.state.crew.mode, WorkspaceMode::Code);
        assert!(!rt.state.overlays.is_open(crate::DRAWER));
        assert!(
            present(&rt, "crew-group-head") && !present(&rt, "phone-header"),
            "one header"
        );
        let goes = if home { "Back to Crew" } else { "Back to the chat" };
        assert_eq!(label(&rt, "crew-group-back"), goes, "it says where it goes");
        tap(&mut rt, "crew-group-back");
        assert_eq!(rt.state.crew.mode, WorkspaceMode::Code);
        assert_eq!(
            rt.state.code_crew_in_front(),
            home.then_some(Shown::Page(&CrewTab::Home)),
            "where the group was opened from"
        );
        let mut left = vec!["chat-chat-1".to_owned()];
        left.extend(home.then(|| "crew-home".to_owned()));
        assert_eq!(tabs(&rt.state), [left]);
    }
}

#[test]
fn a_group_without_a_project_shows_over_the_panes() {
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        in_code(&mut s, crew::group_chat_scene);
        s.open_group_here("shop-team");
        assert_eq!(s.new_chat.quick, Some(QuickView::Group("shop-team".into())));
        assert_eq!(s.groups_on_screen(), ["shop-team"]);
        let mut rt = runtime_with(s, size);
        assert!(
            present(&rt, "crew-group-page") && present(&rt, "crew-group-field-shop-team"),
            "{size:?}"
        );
        let left = groups_without(&rt.state, "shop-team");
        update(&mut rt, |s| frame(s, &left));
        assert!(
            rt.state.new_chat.quick.is_none(),
            "it goes when the group does"
        );
    }
}

#[test]
fn the_crew_workspace_still_shows_the_same_page() {
    let mut s = code(crew::group_chat_scene);
    s.open_group_here("shop-team");
    s.switch_workspace(WorkspaceMode::Crew);
    s.open_group_here("shop-team");
    assert_eq!(
        s.crew.crew_page,
        CrewPage::Group {
            id: "shop-team".into()
        }
    );
    let mut rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-group-page") && present(&rt, "crew-group-field"));
    assert!(!present(&rt, &format!("tab-{SHOP}")));
    update(&mut rt, |s| s.switch_workspace(WorkspaceMode::Code));
    assert_eq!(
        shown(&rt.state).as_deref(),
        Some(SHOP),
        "Code is as it was left"
    );
}

#[test]
fn a_notice_about_a_group_opens_it_in_the_workspace_on_screen() {
    let target = Target::Chat("crew-raka".into()).encode();
    let mut s = code(crew::group_approval_scene);
    s.notification_clicked(&target);
    assert_eq!(
        (s.crew.mode, shown(&s).as_deref()),
        (WorkspaceMode::Code, Some(SHOP))
    );

    let mut s = code(crew::group_approval_scene);
    s.switch_workspace(WorkspaceMode::Crew);
    s.notification_clicked(&target);
    assert!(s.in_crew());
    assert_eq!(
        s.crew.crew_page,
        CrewPage::Group {
            id: "shop-team".into()
        }
    );
}

#[test]
fn the_scenes_draw_on_a_desktop_and_a_phone() {
    let scenes: [(fn(&mut State), &str); 3] = [
        (crew::code_group_scene, "crew-group-field-shop-team"),
        (crew::code_group_settings_scene, "crew-group-about-bar"),
        (crew::code_new_group_scene, "crew-group-name"),
    ];
    for size in [DESKTOP, PHONE] {
        for (scene, key) in scenes {
            let mut s = State::default();
            scene(&mut s);
            assert!(!s.in_crew());
            assert!(present(&runtime_with(s, size), key), "{key} at {size:?}");
        }
    }
}
