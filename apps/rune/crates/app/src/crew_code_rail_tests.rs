//! Code rail visibility, device persistence and the existing member open transport.
use crate::tests::{connected, present, runtime_with, showing_alpha, tap, tap_settled};
use crate::{State, crew};
use client::ws::{Command, Output};
use model::crew::{MemberChat, WorkspaceMode};
use serde_json::json;
use troupe_protocol::ws::{WsError, WsWatchName};

fn set(rt: &mut rune::Runtime<State>, change: impl FnOnce(&mut State)) {
    rt.update(|s, _| change(s));
    rt.frame(0.016);
}

fn code() -> State {
    let mut s = showing_alpha();
    crew::code_expanded_scene(&mut s);
    s
}

#[test]
fn code_crew_requires_a_successful_host_watch_including_on_phone() {
    for size in [(1280.0, 800.0), (390.0, 844.0)] {
        let mut s = showing_alpha();
        s.apply(Output::WatchRefused {
            watch: WsWatchName::Crew,
            scope: String::new(),
            error: WsError {
                code: "unsupported".into(),
                message: "Unknown watch".into(),
                details: None,
            },
        });
        let mut rt = runtime_with(s, size);
        if size.0 < 400.0 {
            set(&mut rt, |s| s.open_drawer());
        }
        assert!(!present(&rt, "code-crew-section"));
        set(&mut rt, |s| s.crew_watched(json!({"members":[]})));
        assert!(
            present(&rt, "code-crew-section"),
            "supported empty host is discoverable"
        );
    }
}

#[test]
fn code_crew_collapses_and_persists_in_the_device_crew_record() {
    let mut rt = runtime_with(code(), (1280.0, 800.0));
    assert!(present(&rt, "crew-member-mia"));
    tap(&mut rt, "code-crew-toggle");
    assert!(present(&rt, "code-crew-section"));
    assert!(!present(&rt, "crew-member-mia"));
    assert!(rt.state.session.sync.sent.iter().any(|c| matches!(c,
        Command::Call { payload, .. } if payload["key"].as_str().is_some_and(|key| key.ends_with("/crew/workspace"))
    )), "collapse writes the device crew record");
    let saved = serde_json::to_value(rt.state.crew.record()).unwrap();
    let mut restored = model::crew::State::default();
    restored.hydrate(serde_json::from_value(saved).unwrap());
    assert!(restored.code_rail_collapsed);
    let call = rt.state.session.sync.last_call();
    set(&mut rt, |s| {
        s.apply(Output::Reply {
            call,
            result: Ok(None),
        })
    });
    tap(&mut rt, "code-crew-toggle");
    assert!(present(&rt, "crew-member-mia"));
}

/// The footer's Collapse all folds Crew with the other sections, and brings it back only when it
/// was the one that folded it.
#[test]
fn collapse_all_folds_crew_with_the_other_sections() {
    let saved = |rt: &mut rune::Runtime<State>, call: u64| {
        set(rt, move |s| s.apply(Output::Reply { call, result: Ok(None) }));
    };
    let crew_call = |rt: &rune::Runtime<State>| {
        let calls = rt.state.session.sync.sent.iter().rev();
        calls
            .filter_map(|c| match c {
                Command::Call { call, payload, .. } if payload["key"].as_str().is_some_and(|key| key.ends_with("/crew/workspace")) => Some(*call),
                _ => None,
            })
            .next()
            .expect("Crew's fold is saved")
    };
    let mut rt = runtime_with(code(), (1280.0, 800.0));
    tap(&mut rt, "rail-collapse-sections");
    assert!(!present(&rt, "crew-member-mia"));
    assert!(rt.state.rail_section_folded("projects"));

    // A second press before the save is answered would leave Crew behind.
    tap(&mut rt, "rail-collapse-sections");
    assert!(rt.state.rail_section_folded("projects"));
    let call = crew_call(&rt);
    saved(&mut rt, call);
    tap(&mut rt, "rail-collapse-sections");
    assert!(present(&rt, "crew-member-mia"));
    assert!(!rt.state.rail_section_folded("projects"));
    let call = crew_call(&rt);
    saved(&mut rt, call);

    tap(&mut rt, "code-crew-toggle");
    let call = crew_call(&rt);
    saved(&mut rt, call);
    for _ in 0..2 {
        tap(&mut rt, "rail-collapse-sections");
    }
    assert!(!present(&rt, "crew-member-mia"), "folded by hand before");
    assert!(!rt.state.rail_section_folded("projects"));
}

#[test]
fn code_member_open_uses_the_home_request_and_a_detailed_code_tab() {
    let mut s = code();
    s.crew.detailed = false;
    s.open_code_crew_member("mia");
    let call = s.session.sync.last_call();
    assert!(matches!(s.crew.member_chat, MemberChat::Opening { .. }));
    assert_eq!(s.crew.mode, WorkspaceMode::Code);
    s.apply(Output::Reply {
        call,
        result: Ok(Some(json!({"memberId":"mia","chatId":"crew-mia"}))),
    });
    assert_eq!(s.crew.mode, WorkspaceMode::Code);
    assert!(s.open_chat_tabs().contains(&"crew-mia".into()));
    assert!(s.new_chat.quick.is_none());
    assert!(!s.in_crew(), "Simple filtering is only enabled inside Crew");
    assert!(!s.crew.detailed, "Code does not change the Crew preference");
    s.open_code_crew_member("mia");
    let call = s.session.sync.last_call();
    s.apply(Output::Reply {
        call,
        result: Ok(Some(json!({"memberId":"mia","chatId":"crew-mia"}))),
    });
    let count = model::workspace::leaves(s.session.workspace.root()).into_iter().flat_map(|l| &l.tabs).filter(|tab| matches!(tab, model::workspace::Tab::AgentChat { session_id, .. } if session_id == "crew-mia")).count();
    assert_eq!(count, 1, "opening again selects the existing tab");
}

#[test]
fn code_open_error_can_retry_and_a_late_reply_cannot_switch_workspaces() {
    let mut s = code();
    s.open_code_crew_member("mia");
    let call = s.session.sync.last_call();
    s.apply(Output::Reply {
        call,
        result: Err(WsError {
            code: "failed".into(),
            message: "Try later".into(),
            details: None,
        }),
    });
    let mut rt = runtime_with(s, (1280.0, 800.0));
    assert!(present(&rt, "code-crew-error"));
    tap(&mut rt, "code-crew-retry");
    assert!(present(&rt, "code-crew-opening"));
    let call = rt.state.session.sync.last_call();
    set(&mut rt, |s| s.switch_workspace(WorkspaceMode::Crew));
    set(&mut rt, |s| {
        s.apply(Output::Reply {
            call,
            result: Ok(Some(json!({"memberId":"mia","chatId":"crew-mia"}))),
        })
    });
    assert_eq!(rt.state.crew.mode, WorkspaceMode::Crew);
    assert!(!model::workspace::leaves(rt.state.session.workspace.root()).into_iter().flat_map(|l| &l.tabs).any(|tab| matches!(tab, model::workspace::Tab::AgentChat { session_id, .. } if session_id == "crew-mia")));
}

#[test]
fn code_crew_header_opens_crew_and_phone_member_closes_the_drawer_on_success() {
    let mut rt = runtime_with(code(), (390.0, 844.0));
    set(&mut rt, |s| s.open_drawer());
    assert!(present(&rt, "code-crew-section"));
    tap(&mut rt, "crew-member-mia");
    let call = rt.state.session.sync.last_call();
    set(&mut rt, |s| {
        s.apply(Output::Reply {
            call,
            result: Ok(Some(json!({"memberId":"mia","chatId":"crew-mia"}))),
        })
    });
    assert!(!rt.state.overlays.is_open(crate::DRAWER));
    assert_eq!(rt.state.crew.mode, WorkspaceMode::Code);
    set(&mut rt, |s| s.open_drawer());
    rt.settle_all();
    rt.frame(0.016);
    tap_settled(&mut rt, "code-crew-add");
    tap(&mut rt, "code-crew-add-menu-item4");
    assert!(rt.state.in_crew());
}

#[test]
fn code_crew_snapshot_scenes_render_expanded_and_collapsed() {
    for (scene, expanded) in [
        (crew::code_expanded_scene as fn(&mut State), true),
        (crew::code_collapsed_scene, false),
    ] {
        let mut s = connected();
        scene(&mut s);
        let rt = runtime_with(s, (1280.0, 800.0));
        assert!(present(&rt, "code-crew-section"));
        assert_eq!(present(&rt, "crew-member-mia"), expanded);
    }
}

#[test]
fn collapse_waits_for_the_device_place_and_keeps_its_other_fields() {
    let mut s = connected();
    s.crew_watched(json!({"members":[]}));
    let before = s.session.sync.last_call();
    s.toggle_code_crew();
    assert_eq!(s.session.sync.last_call(), before);
    assert!(!s.crew_ui.place_loaded);
    s.apply(Output::WatchState {
        watch: WsWatchName::Store,
        scope: s.device_key(model::crew::KEY),
        state: json!({"exists":true,"value":model::persistence::stored(json!({
            "mode":"code", "crewPage":{"member":{"id":"mia"}},
            "lastCodeTab":"chat-old", "detailed":true
        }))}),
    });
    assert!(s.crew_ui.place_loaded);
    let before = s.crew.record();
    s.toggle_code_crew();
    let mut expected = before;
    expected.code_rail_collapsed = true;
    assert_eq!(s.crew.record(), expected);
    let payload = s
        .session
        .sync
        .sent
        .iter()
        .rev()
        .find_map(|c| match c {
            Command::Call {
                kind: troupe_protocol::ws::WsRequestType::StoreWrite,
                payload,
                ..
            } => Some(payload),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        model::persistence::unwrap_stored(payload["value"].clone()),
        serde_json::to_value(expected).unwrap()
    );
}

#[test]
fn collapse_write_waits_for_acknowledgement_and_rolls_back_on_refusal() {
    let mut s = code();
    s.toggle_code_crew();
    let call = s.session.sync.last_call();
    assert!(s.crew_ui.collapse_pending);
    s.toggle_code_crew();
    assert_eq!(s.session.sync.last_call(), call);
    s.apply(Output::Reply {
        call,
        result: Err(WsError {
            code: "denied".into(),
            message: "Read only".into(),
            details: None,
        }),
    });
    assert!(!s.crew_ui.collapse_pending);
    assert!(!s.crew.code_rail_collapsed);
    assert!(
        s.toasts
            .visible()
            .iter()
            .any(|t| t.title == "Could not save Crew section")
    );
    s.toggle_code_crew();
    let call = s.session.sync.last_call();
    s.apply(Output::Reply {
        call,
        result: Ok(None),
    });
    assert!(!s.crew_ui.collapse_pending);
    assert!(s.crew.code_rail_collapsed);
}

#[test]
fn the_phone_drawer_says_that_its_crew_row_leaves_code() {
    let mut rt = runtime_with(code(), (390.0, 844.0));
    set(&mut rt, |s| s.open_drawer());
    let row = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("phone-open-crew")).expect("the row");
    assert_eq!(row.label.as_deref(), Some("Open the Crew workspace"));
    assert!(row.rect[3] >= 44.0);
    rt.settle_all();
    rt.frame(0.016);
    tap(&mut rt, "phone-open-crew");
    assert!(rt.state.in_crew());
}
