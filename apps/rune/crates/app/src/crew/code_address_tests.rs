//! What Code has in front has an address: the browser's Back, a reload and a link find a group, a
//! file and a chat again, and nobody is sent to the Crew workspace or behind it.

use client::ws::{Command, Output};
use model::chat_route::Write;
use model::crew::{CrewPage, WorkspaceMode};
use model::notify::Target;
use model::workspace::{CrewTab, Event};
use rune::{Runtime, TextEdit};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsRequestType, WsWatchName};

use crate::chat_route::Arrival;
use crate::crew::about_state::AboutTab;
use crate::crew::apart_scenes;
use crate::crew::code_tabs::Shown;
use crate::crew_routines_tests::{frame, routine};
use crate::tests::{present, read_reply, runtime_with, showing_alpha, tap};
use crate::{State, crew};

/// Room for the whole rail and a whole settings page.
const DESKTOP: (f32, f32) = (1440.0, 1800.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const GROUP: &str = "#/g/shop-team";
const SETTINGS: &str = "#/g/shop-team/about";
const CHAT: &str = "#/c/chat-1";
const HOME: &str = "#/t";
const ACTIVITY: &str = "#/t/activity";
const HIRE: &str = "#/t/hire";
const ABOUT: &str = "#/t/m/raka";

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
    opened_while(rt, hash, load, place, |_| {})
}

/// The same, with what the person does before the crew is read.
fn opened_while(
    rt: &Runtime<State>,
    hash: &str,
    load: &str,
    place: impl FnOnce(&mut Value),
    meanwhile: impl FnOnce(&mut State),
) -> Runtime<State> {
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
    set(&mut rt, meanwhile);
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
fn a_link_that_waits_for_the_crew_gives_way_to_a_chat_that_was_opened_meanwhile() {
    let rt = code(DESKTOP);
    let opens = |s: &mut State| drop(s.session.workspace.step(Event::AddAgentChatTab("chat-1".into(), None)));
    let linked = opened_while(&rt, GROUP, "navigate", |_| {}, opens);
    assert!(!linked.state.code_shows_group("shop-team"), "it does not jump in front of the chat");
    assert_eq!((chat(&linked).as_deref(), hash(&linked).as_str()), (Some("chat-1"), CHAT));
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

/// The page of Crew that Code has in front.
fn page(rt: &Runtime<State>) -> Option<CrewTab> {
    match rt.state.code_crew_in_front()? {
        Shown::Page(page) => Some(page.clone()),
        Shown::Group(_) => None,
    }
}

fn raka() -> CrewTab {
    CrewTab::About { member: "raka".into() }
}

#[test]
fn every_page_of_crew_in_code_is_a_step_for_back_and_there_after_a_reload() {
    for size in [DESKTOP, PHONE] {
        for (tab, address) in [(CrewTab::Activity, ACTIVITY), (CrewTab::Hire, HIRE), (raka(), ABOUT)] {
            let mut rt = code(size);
            set(&mut rt, State::open_crew_home);
            assert_eq!(last(&rt), Some(&Write::Push(HOME.into())), "{size:?}");
            set(&mut rt, |s| s.show_code_page(&tab));
            assert_eq!((page(&rt).as_ref(), last(&rt)), (Some(&tab), Some(&Write::Push(address.into()))), "{size:?}");

            let again = reload(&rt);
            assert!(!again.state.in_crew());
            assert_eq!((page(&again), hash(&again).as_str()), (Some(tab.clone()), address), "after a reload");

            moved(&mut rt, HOME);
            assert_eq!((page(&rt), hash(&rt).as_str()), (Some(CrewTab::Home), HOME), "{address} at {size:?}");
            moved(&mut rt, CHAT);
            assert_eq!((page(&rt), chat(&rt).as_deref()), (None, Some("chat-1")), "{address} at {size:?}");
        }
    }
}

#[test]
fn the_arrow_after_back_leads_where_it_led_before() {
    let mut rt = code(PHONE);
    set(&mut rt, State::open_crew_home);
    set(&mut rt, |s| s.open_about_here("raka"));
    set(&mut rt, |s| s.select_about_tab(AboutTab::Abilities));
    moved(&mut rt, HOME);
    moved(&mut rt, ABOUT);
    assert_eq!(rt.state.crew_ui.about_tab, AboutTab::Abilities, "Forward finds the tab that was picked");
    moved(&mut rt, HOME);
    press(&mut rt, "code-crew-close");
    assert_eq!(chat(&rt).as_deref(), Some("chat-1"), "not to About, which was opened from here");
    assert_eq!(last(&rt), Some(&Write::Back(CHAT.into())));
}

#[test]
fn the_arrow_escape_and_back_all_leave_a_chat_apart_for_what_it_was_opened_over() {
    const APART: &str = "#/c/bima-teammates";
    fn arrow(rt: &mut Runtime<State>, _: &str) {
        press(rt, "code-crew-apart-leave");
    }
    fn escape(rt: &mut Runtime<State>, _: &str) {
        rt.on_key = Some(|s, key, tx| crate::keys::on_key(s, key, tx));
        rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
        // The key comes with the next frame, and the poll after that writes the address.
        set(rt, |_| {});
        set(rt, |_| {});
    }
    let unders: [(&str, fn(&mut State)); 3] = [
        (CHAT, |_| {}),
        (GROUP, |s| s.open_group_here("shop-team")),
        (ACTIVITY, |s| s.show_code_page(&CrewTab::Activity)),
    ];
    for size in [DESKTOP, PHONE] {
        for (way, leave) in [("the arrow", arrow as fn(&mut Runtime<State>, &str)), ("Escape", escape), ("Back", moved)] {
            for (under, open) in unders {
                let mut rt = code(size);
                set(&mut rt, |s| apart_scenes::chats(s, &[("bima-teammates", "teammates", false)]));
                set(&mut rt, open);
                assert_eq!(hash(&rt), under);
                set(&mut rt, |s| assert!(s.open_chat_in_place("bima-teammates")));
                assert_eq!((hash(&rt).as_str(), last(&rt)), (APART, Some(&Write::Push(APART.into()))));
                leave(&mut rt, under);
                let shows = (hash(&rt), present(&rt, "code-crew-apart-leave"));
                assert_eq!(shows, (under.to_owned(), false), "{way} over {under} at {size:?}");
                if way != "Back" {
                    assert_eq!(last(&rt), Some(&Write::Back(under.into())), "{way} over {under} at {size:?}");
                }
            }
        }
    }
}

#[test]
fn a_link_to_a_teammate_who_left_changes_nothing() {
    let rt = code(DESKTOP);
    let gone = opened_on(&rt, "#/t/m/nobody", "navigate", |_| {});
    assert_eq!((chat(&gone).as_deref(), last(&gone)), (Some("chat-1"), Some(&Write::Replace(CHAT.into()))));
}

#[test]
fn a_hire_that_is_over_leaves_no_entry_to_an_empty_form() {
    let mut rt = code(PHONE);
    set(&mut rt, |s| s.show_code_page(&CrewTab::Hire));
    assert_eq!(hash(&rt), HIRE);
    set(&mut rt, |s| {
        // As a hire that landed does, before the first chat shows.
        crate::crew::editor::close_editor(s);
        s.chat_route_navigate("chat-2", None);
    });
    let pushed = rt.state.session.chat_route.writes.contains(&Write::Push("#/c/chat-2".into()));
    assert!(!pushed, "Back would open the form again, empty");
}

#[test]
fn back_on_a_phone_closes_what_is_open_over_a_page_in_code_before_the_page() {
    type Case = (&'static str, fn(&mut State), fn(&State) -> bool);
    let cases: [Case; 6] = [
        (
            "a routine",
            |s| {
                frame(s, &[routine("a")]);
                s.open_routine("a");
            },
            |s| s.crew_ui.routines.panel.is_some(),
        ),
        ("New group", State::new_group, |s| s.crew_ui.groups.draft.is_some()),
        ("the archived groups", |s| s.crew_ui.groups.archived_open = true, |s| s.crew_ui.groups.archived_open),
        ("the name sheet", |s| s.edit_crew_member(Some("raka")), |s| s.crew_ui.editor.is_some()),
        ("Let go", |s| s.crew_ui.let_go = Some("raka".into()), |s| s.crew_ui.let_go.is_some()),
        ("Pause everyone", |s| s.crew_ui.pause_all = true, |s| s.crew_ui.pause_all),
    ];
    for (name, open, is_open) in cases {
        let mut rt = code(PHONE);
        set(&mut rt, State::open_crew_home);
        set(&mut rt, |s| s.open_about_here("raka"));
        set(&mut rt, open);
        assert!(is_open(&rt.state), "{name} opens");
        moved(&mut rt, HOME);
        assert!(!is_open(&rt.state), "Back closes {name}");
        assert_eq!((page(&rt), hash(&rt).as_str()), (Some(raka()), ABOUT), "{name}: the page stays");
        moved(&mut rt, HOME);
        assert_eq!(page(&rt), Some(CrewTab::Home), "{name}: the next Back leaves the page");
    }
}

#[test]
fn back_over_throw_this_away_keeps_the_form_in_code() {
    let mut rt = code(PHONE);
    set(&mut rt, State::open_crew_home);
    set(&mut rt, State::new_group);
    set(&mut rt, |s| s.crew_ui.groups.draft.as_mut().expect("the form").name = TextEdit::new("Front shop"));
    let open = |rt: &Runtime<State>| (rt.state.crew_ui.groups.draft.is_some(), rt.state.crew_ui.throw_away.is_some());
    moved(&mut rt, CHAT);
    assert_eq!(open(&rt), (true, true), "Back asks first");
    moved(&mut rt, CHAT);
    assert_eq!(open(&rt), (true, false), "and Back over the question keeps the words");
    assert_eq!(page(&rt), Some(CrewTab::Home));
}

#[test]
fn what_crew_has_open_takes_no_back_in_code() {
    let mut rt = code(PHONE);
    set(&mut rt, State::open_crew_home);
    set(&mut rt, |s| s.crew_apps.sheet = Some("mail".into()));
    moved(&mut rt, CHAT);
    assert_eq!((chat(&rt).as_deref(), rt.state.crew_apps.sheet.as_deref()), (Some("chat-1"), Some("mail")));
}
