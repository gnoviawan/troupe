//! What Code has in front has an address: the browser's Back, a reload and a link find a group, a
//! file and a chat again, and nobody is sent to the Crew workspace or behind it.

use client::ws::{Command, Output};
use model::chat_route::Write;
use model::crew::{CrewPage, WorkspaceMode};
use model::notify::Target;
use model::workspace::Event;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsRequestType, WsWatchName};

use crate::chat_route::Arrival;
use crate::tests::{present, read_reply, runtime_with, showing_alpha, tap};
use crate::{State, crew};

/// Room for the whole rail and a whole settings page.
const DESKTOP: (f32, f32) = (1440.0, 1800.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const GROUP: &str = "#/g/shop-team";
const SETTINGS: &str = "#/g/shop-team/about";
const CHAT: &str = "#/c/chat-1";

/// One handler, then the app's real poll, as a frame runs them.
fn set(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    let now = rt.state.now + 0.1;
    let mut f = Some(f);
    rt.update_if(|s, tx| {
        if let Some(f) = f.take() {
            f(s);
        }
        crate::poll(s, now, tx);
        true
    });
    rt.frame(now);
}

/// A press, then the poll.
fn press(rt: &mut Runtime<State>, key: &str) {
    tap(rt, key);
    set(rt, |_| {});
}

/// The browser's own Back or Forward, or an address typed by hand.
fn moved(rt: &mut Runtime<State>, hash: &str) {
    set(rt, |s| s.session.chat_route.incoming.borrow_mut().push_back(Arrival::user(hash)));
}

/// Alpha in Code with one chat open and the shop's crew in the rail.
fn code(size: (f32, f32)) -> Runtime<State> {
    let mut s = showing_alpha();
    for call in [8, 9] {
        s.apply(read_reply(call, Value::Null));
    }
    crew::group_chat_scene(&mut s);
    s.crew.mode = WorkspaceMode::Code;
    s.crew.crew_page = CrewPage::Today;
    s.crew.last_crew_page = CrewPage::Today;
    s.crew.code_rail_collapsed = false;
    s.crew_ui.place_loaded = true;
    s.chats_listed(Ok(None));
    s.install_chat("chat-1", json!({"agentId": "agent-1", "turnActive": false, "projectId": "p-a"}));
    s.session.workspace.step(Event::AddAgentChatTab("chat-1".into(), None));
    let mut rt = runtime_with(s, size);
    set(&mut rt, |_| {});
    assert_eq!(hash(&rt), CHAT);
    rt
}

/// The page read again on `hash`. This device's store has what it had, with `place` changed; the
/// browser has the address and what this app keeps with the entry.
fn opened_on(rt: &Runtime<State>, hash: &str, load: &str, place: impl FnOnce(&mut Value)) -> Runtime<State> {
    let old = &rt.state;
    let mut kept_place = serde_json::to_value(old.crew.record()).expect("a place");
    place(&mut kept_place);
    let panes = serde_json::to_value(old.session.workspace.record().expect("a record")).expect("a record");
    let mut s = showing_alpha();
    s.crew_address.reopened(load, (load != "navigate").then(|| old.crew_address.kept()).as_deref());
    s.chat_route_start(hash);
    let mut rt = runtime_with(s, DESKTOP);
    // One poll after each answer, as they come one by one.
    set(&mut rt, |s| {
        s.apply(read_reply(8, panes));
        s.apply(read_reply(9, Value::Null));
    });
    set(&mut rt, |s| s.chats_listed(Ok(None)));
    let scope = rt.state.device_key(model::crew::KEY);
    set(&mut rt, |s| {
        s.apply(Output::WatchState {
            watch: WsWatchName::Store,
            scope,
            state: json!({"exists": true, "value": model::persistence::stored(kept_place)}),
        });
    });
    let crew = json!({"members": old.crew.members, "groups": old.crew.groups});
    set(&mut rt, |s| s.apply(Output::WatchState { watch: WsWatchName::Crew, scope: String::new(), state: crew }));
    set(&mut rt, |_| {});
    rt
}

fn reload(rt: &Runtime<State>) -> Runtime<State> {
    opened_on(rt, &hash(rt), "reload", |_| {})
}

fn hash(rt: &Runtime<State>) -> String {
    rt.state.session.chat_route.hash.clone()
}

fn last(rt: &Runtime<State>) -> Option<&Write> {
    rt.state.session.chat_route.writes.last()
}

fn chat(rt: &Runtime<State>) -> Option<String> {
    (!rt.state.in_crew()).then(|| rt.state.routed_chat()).flatten()
}

fn label(rt: &Runtime<State>, key: &str) -> String {
    let found = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting);
    found.unwrap_or_else(|| panic!("no {key}")).label.unwrap_or_default()
}

#[test]
fn a_group_its_settings_back_a_reload_and_back_all_stay_in_code() {
    let mut rt = code(DESKTOP);
    press(&mut rt, "crew-rail-group-shop-team");
    assert_eq!(last(&rt), Some(&Write::Push(GROUP.into())));

    set(&mut rt, |s| s.open_group_about("shop-team"));
    assert_eq!(last(&rt), Some(&Write::Push(SETTINGS.into())));
    press(&mut rt, "crew-group-about-back");
    assert_eq!(last(&rt), Some(&Write::Back(GROUP.into())), "Back must not lead to the settings again");
    assert!(!rt.state.in_crew() && present(&rt, "crew-group-page"));

    let mut rt = reload(&rt);
    assert!(!rt.state.in_crew() && rt.state.code_shows_group("shop-team"), "the group and not the last chat");
    assert_eq!((hash(&rt).as_str(), last(&rt)), (GROUP, None), "its address stays as it was");

    moved(&mut rt, CHAT);
    assert_eq!((chat(&rt).as_deref(), hash(&rt).as_str()), (Some("chat-1"), CHAT), "the chat before the group");
    assert!(!rt.state.in_crew());
}

#[test]
fn a_reload_on_a_groups_settings_shows_them_and_back_closes_them() {
    let mut rt = code(DESKTOP);
    set(&mut rt, |s| s.open_group_here("shop-team"));
    set(&mut rt, |s| s.open_group_about("shop-team"));
    let mut rt = reload(&rt);
    assert!(!rt.state.in_crew() && present(&rt, "crew-group-about-bar"));
    moved(&mut rt, GROUP);
    assert!(!present(&rt, "crew-group-about-bar") && rt.state.code_shows_group("shop-team"));
    assert_eq!(last(&rt), None, "the browser has these entries already");
    moved(&mut rt, SETTINGS);
    assert!(present(&rt, "crew-group-about-bar"), "Forward");
}

#[test]
fn a_file_in_front_stays_there_after_a_reload_and_back_leads_to_the_chat() {
    const FILE: &str = "/w/alpha/a.md";
    let mut rt = code(DESKTOP);
    set(&mut rt, |s| {
        s.session.workspace.step(Event::AddEditorTab(FILE.into(), None));
    });
    assert_eq!(last(&rt), Some(&Write::Push("#/".into())));
    assert_eq!((chat(&reload(&rt)), hash(&reload(&rt)).as_str()), (None, "#/"));

    moved(&mut rt, CHAT);
    assert_eq!(chat(&rt).as_deref(), Some("chat-1"));
    moved(&mut rt, "#/");
    assert_eq!(chat(&rt), None, "Forward shows the file again");

    // A group opened over the file goes back to it.
    set(&mut rt, |s| s.open_group_here("shop-team"));
    moved(&mut rt, "#/");
    assert!(!rt.state.code_shows_group("shop-team") && chat(&rt).is_none());
    assert_eq!(hash(&rt), "#/");
}

#[test]
fn closing_a_group_leaves_no_entry_that_opens_it_again() {
    // Its tab.
    let mut rt = code(DESKTOP);
    set(&mut rt, |s| s.open_group_here("shop-team"));
    set(&mut rt, |s| {
        s.session.workspace.step(Event::RemoveTab("crew-group-shop-team".into()));
    });
    assert_eq!((chat(&rt).as_deref(), last(&rt)), (Some("chat-1"), Some(&Write::Back(CHAT.into()))));

    // A phone's arrow, which says where it goes.
    let mut rt = code(PHONE);
    set(&mut rt, |s| s.open_group_here("shop-team"));
    assert_eq!(label(&rt, "crew-group-back"), "Back to the chat");
    press(&mut rt, "crew-group-back");
    assert_eq!((chat(&rt).as_deref(), last(&rt)), (Some("chat-1"), Some(&Write::Back(CHAT.into()))));
}

#[test]
fn a_link_to_a_group_opens_it_in_code_wherever_the_app_was_left() {
    let rt = code(DESKTOP);
    let in_crew = |place: &mut Value| place["mode"] = json!("crew");
    let linked = opened_on(&rt, "#/g/month-end", "navigate", in_crew);
    assert!(!linked.state.in_crew() && linked.state.code_shows_group("month-end"));
    assert_eq!(hash(&linked), "#/g/month-end");

    // One that is gone leaves what is there.
    let gone = opened_on(&rt, "#/g/nobody", "navigate", |_| {});
    assert_eq!((chat(&gone).as_deref(), last(&gone)), (Some("chat-1"), Some(&Write::Replace(CHAT.into()))));
}

#[test]
fn the_way_back_from_crew_ends_at_the_group_it_was_left_for() {
    let mut rt = code(DESKTOP);
    set(&mut rt, |s| s.open_group_here("shop-team"));
    set(&mut rt, |s| s.leave_code_for(CrewPage::Settings));
    set(&mut rt, State::open_crew_initiative);
    assert_eq!(hash(&rt), "#/crew/settings/initiative");
    assert_eq!(label(&rt, "crew-settings-back"), "Back to Code");
    press(&mut rt, "crew-settings-back");
    assert!(!rt.state.in_crew() && rt.state.code_shows_group("shop-team"));
    assert_eq!(last(&rt), Some(&Write::Back(GROUP.into())), "Back does not lead into Crew again");
}

#[test]
fn a_notification_of_a_chat_in_code_comes_out_from_behind_crew() {
    let mut rt = code(DESKTOP);
    set(&mut rt, |s| s.switch_workspace(WorkspaceMode::Crew));
    assert!(rt.state.in_crew());
    set(&mut rt, |s| s.notification_clicked(&Target::Chat("chat-1".into()).encode()));
    assert_eq!((chat(&rt).as_deref(), hash(&rt).as_str()), (Some("chat-1"), CHAT));
    assert_eq!(last(&rt), Some(&Write::Push(CHAT.into())), "and Back leads to Crew");

    // One that comes on screen by itself takes nobody out of Crew.
    set(&mut rt, |s| s.switch_workspace(WorkspaceMode::Crew));
    set(&mut rt, |s| s.show_chat("chat-1"));
    assert!(rt.state.in_crew());
}

#[test]
fn a_link_to_a_chat_in_code_is_not_lost_behind_crew() {
    let rt = code(DESKTOP);
    let crew = |place: &mut Value| place["mode"] = json!("crew");
    let linked = opened_on(&rt, CHAT, "navigate", crew);
    assert_eq!((chat(&linked).as_deref(), hash(&linked).as_str()), (Some("chat-1"), CHAT));
    assert_eq!(last(&linked), None, "the link stays in the address");

    // A push while Crew is on screen, with the chat in front behind it.
    let mut rt = rt;
    set(&mut rt, |s| s.switch_workspace(WorkspaceMode::Crew));
    set(&mut rt, |s| s.push_deep_link_start("?chat=chat-1"));
    assert_eq!((chat(&rt).as_deref(), hash(&rt).as_str()), (Some("chat-1"), CHAT));
}

#[test]
fn a_link_to_a_teammates_chat_opens_the_teammate() {
    // In Crew their page, and Crew stays on screen.
    let mut rt = code(DESKTOP);
    set(&mut rt, |s| s.switch_workspace(WorkspaceMode::Crew));
    set(&mut rt, |s| s.push_deep_link_start("?chat=crew-raka"));
    assert!(rt.state.in_crew());
    assert_eq!(rt.state.crew.crew_page, CrewPage::Member { id: "raka".into() });

    // In Code their chat as a tab, as a press on them in the rail does.
    let mut rt = code(DESKTOP);
    set(&mut rt, |s| s.push_deep_link_start("?chat=crew-raka"));
    assert!(!rt.state.in_crew() && rt.state.new_chat.quick.is_none());
    let asked = rt.state.session.sync.sent.iter().rev().find_map(|c| match c {
        Command::Call { kind: WsRequestType::CrewMemberOpenChat, payload, .. } => Some(payload),
        _ => None,
    });
    assert_eq!(asked, Some(&json!({"memberId": "raka"})));
}
