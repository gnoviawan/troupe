//! Crew's system notifications: a request that starts waiting pings once, and a click opens the
//! member it is about.

use client::ws::Command;
use model::crew::{CrewPage, MemberChat, WorkspaceMode};
use model::notify::Target;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::crew_approvals_tests::{ledger, requests_frame};
use crate::tests::connected;
use crate::{State, crew};

/// Three requests waiting, with Schedule on screen.
fn waiting() -> State {
    let mut s = State::default();
    crew::today_waiting_scene(&mut s);
    s.push.hide_content = false;
    s.open_crew_page(CrewPage::Schedule);
    s
}

/// The ledger with one more request, from Leo.
fn one_more(s: &State) -> Value {
    let mut list = ledger(s);
    let requests = list.as_array_mut().expect("a list");
    let mut new = requests.iter().find(|r| r["memberId"] == "leo").expect("Leo waits").clone();
    new["requestId"] = json!("perm-new");
    requests.push(new);
    list
}

/// Leo's chat, loaded on this device.
fn load_leo(s: &mut State) {
    let session = json!({ "id": "crew-leo", "agentId": "assistant", "status": "active", "title": "Leo", "activeTurn": true, "openTurnId": null, "projectId": "p-a" });
    s.session.chat.acp.sessions.insert("crew-leo".into(), serde_json::from_value(session).expect("a session"));
}

/// Leo's loaded chat hears of a request.
fn leo_asks(s: &mut State, id: &str) {
    let permission = json!({ "requestId": id, "agentId": "assistant", "sessionId": "crew-leo", "options": [], "toolCall": null });
    s.session.chat.acp.pending_permissions.insert(id.into(), serde_json::from_value(permission).expect("a permission"));
}

const ASKS: &str = "Leo wants to send the reply to Pak Budi from Toko Rasa";

fn bodies(s: &State) -> Vec<&str> {
    s.notify.sent.iter().map(|n| n.body.as_str()).collect()
}

#[test]
fn a_new_request_pings_once_with_its_member() {
    let mut s = waiting();
    s.apply(requests_frame(ledger(&s)));
    assert!(bodies(&s).is_empty(), "nothing new waits");
    let more = one_more(&s);
    s.apply(requests_frame(more.clone()));
    s.apply(requests_frame(more));
    assert_eq!(bodies(&s), [ASKS]);
    assert_eq!(s.notify.sent[0].target, Some(Target::Chat("crew-leo".into())));
}

#[test]
fn a_chat_that_loads_later_does_not_ping_again() {
    let mut s = waiting();
    s.apply(requests_frame(ledger(&s)));
    let more = one_more(&s);
    s.apply(requests_frame(more));
    assert!(s.notify.ledger_pinged.iter().eq(["perm-new"]), "the ledger's notice was for the new request");
    load_leo(&mut s);
    s.notify_tick(1.0, true);
    for (at, id) in [(2.0, "perm-new"), (3.0, "perm-newer")] {
        leo_asks(&mut s, id);
        s.notify_tick(at, true);
    }
    assert_eq!(bodies(&s), [ASKS], "the list can still bring what the second is about");
    s.notify_tick(5.0, true);
    assert_eq!(bodies(&s), [ASKS, "Leo needs you."], "one for each request, and the list does not have the second");
}

#[test]
fn what_already_waited_at_startup_does_not_ping() {
    let mut s = connected();
    s.apply(requests_frame(ledger(&waiting())));
    assert!(bodies(&s).is_empty());
}

#[test]
fn nobody_is_told_what_they_look_at_or_turned_off() {
    let mut s = waiting();
    s.apply(requests_frame(ledger(&s)));
    s.open_crew_page(CrewPage::Today);
    let more = one_more(&s);
    s.apply(requests_frame(more.clone()));
    assert!(bodies(&s).is_empty(), "Today shows it");

    let mut s = waiting();
    s.apply(requests_frame(ledger(&s)));
    s.open_crew_page(CrewPage::Today);
    s.edit_crew_member(None);
    s.apply(requests_frame(more.clone()));
    assert_eq!(bodies(&s), [ASKS], "the hire page covers Today");

    let mut s = waiting();
    s.apply(requests_frame(ledger(&s)));
    s.switch_workspace(WorkspaceMode::Code);
    s.open_crew_home();
    s.apply(requests_frame(more.clone()));
    assert!(bodies(&s).is_empty(), "Crew's page in Code shows it too");

    let mut s = waiting();
    s.apply(requests_frame(ledger(&s)));
    s.switch_workspace(WorkspaceMode::Code);
    s.open_crew_home();
    s.crew.loaded = false;
    s.apply(requests_frame(more.clone()));
    assert_eq!(bodies(&s), [ASKS], "that page still says it is loading");

    let mut s = waiting();
    s.apply(requests_frame(ledger(&s)));
    s.settings.settings.insert("notifyOnAgentChatNeedsYou".into(), Value::Bool(false));
    s.apply(requests_frame(more));
    assert!(bodies(&s).is_empty(), "the switch is off");
}

#[test]
fn a_loaded_chat_does_not_tell_what_the_list_on_screen_shows() {
    let today: fn(&mut State) = |s| s.open_crew_page(CrewPage::Today);
    let code_home: fn(&mut State) = |s| {
        s.switch_workspace(WorkspaceMode::Code);
        s.open_crew_home();
    };
    // What the loaded chat tells with `show` on screen, before and after the ledger lists it.
    let told = |show: fn(&mut State), then: fn(&mut State)| {
        let mut s = waiting();
        s.apply(requests_frame(ledger(&s)));
        let more = one_more(&s);
        load_leo(&mut s);
        show(&mut s);
        then(&mut s);
        s.notify_tick(1.0, true);
        leo_asks(&mut s, "perm-new");
        s.notify_tick(2.0, true);
        s.apply(requests_frame(more));
        s.notify_tick(3.0, true);
        s.crew.enter(CrewPage::Schedule);
        s.notify_tick(4.0, true);
        s.notify.sent.len()
    };
    for (place, show) in [("Today", today), ("Crew's page in Code", code_home)] {
        assert_eq!(told(show, |_| {}), 0, "{place} shows it, and leaving does not tell it late");
        assert_eq!(told(show, |s| s.notify.focused = false), 1, "{place} in a window nobody looks at");
    }
    assert_eq!(told(today, |s| s.edit_crew_member(None)), 1, "the hire page covers Today");

    // A chat outside Crew is not on the list.
    let mut s = waiting();
    s.apply(requests_frame(ledger(&s)));
    load_leo(&mut s);
    s.crew.members.retain(|m| m.id != "leo");
    s.open_crew_page(CrewPage::Today);
    s.notify_tick(1.0, true);
    leo_asks(&mut s, "perm-other");
    s.notify_tick(2.0, true);
    assert_eq!(s.notify.sent.len(), 1);
}

#[test]
fn a_request_in_a_chat_the_user_watches_in_its_own_window_does_not_ping() {
    let mut s = waiting();
    s.apply(requests_frame(ledger(&s)));
    let mut popped = State::default();
    popped.route = crate::Route::ThreadWindow("crew-leo".into());
    (popped.notify.focused, popped.notify.visible) = (true, true);
    let mut popped = Runtime::new(popped, |_: &State, _: &mut rune::Cx<State>| rune::el(), (400.0, 400.0), rune::Env::default());
    popped.update(|s, tx| s.thread_window_tick(tx));
    // The user looks at that window, so not at this one.
    s.notify.focused = false;
    let more = one_more(&s);
    s.apply(requests_frame(more));
    assert!(bodies(&s).is_empty());
    popped.update(|s, _| s.thread_window_blurred());
}

#[test]
fn an_about_page_does_not_count_as_the_chat_it_covers() {
    let mut s = waiting();
    s.apply(requests_frame(ledger(&s)));
    s.open_crew_member("leo");
    s.crew.member_chat = MemberChat::Open { member_id: "leo".into(), chat_id: "crew-leo".into() };
    assert_eq!(s.crew_viewed_chat().as_deref(), Some("crew-leo"));
    s.open_crew_about("leo");
    let more = one_more(&s);
    s.apply(requests_frame(more));
    assert_eq!(bodies(&s), [ASKS]);
}

#[test]
fn a_click_in_code_opens_the_member_there() {
    let mut s = waiting();
    s.open_crew_member("raka");
    s.switch_workspace(WorkspaceMode::Code);
    s.crew.member_chat = MemberChat::Idle;
    let sent = s.session.sync.sent.len();
    s.notification_clicked(&Target::Chat("crew-leo".into()).encode());
    assert!(!s.in_crew());
    let opened: Vec<&Value> = s.session.sync.sent[sent..]
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: WsRequestType::CrewMemberOpenChat, payload, .. } => Some(payload),
            _ => None,
        })
        .collect();
    assert_eq!(opened, [&json!({ "memberId": "leo" })], "the member open before stays closed");
}

/// The notices of a new request that Raka's turn in Shop team made in his own chat, as an older
/// host runs it, with `show` on screen. `loaded`: his chat hears of it before the ledger does.
fn told_of_a_groups_request(loaded: bool, show: fn(&mut State)) -> usize {
    let mut s = State::default();
    crew::group_approval_scene(&mut s);
    show(&mut s);
    let mut list = ledger(&s);
    list[0]["turnId"] = json!("crew-t-raka");
    s.apply(requests_frame(list.clone()));
    if loaded {
        let session = json!({ "id": "crew-raka", "agentId": "assistant", "status": "active", "title": "Raka", "activeTurn": true, "openTurnId": null, "projectId": "p-a" });
        s.session.chat.acp.sessions.insert("crew-raka".into(), serde_json::from_value(session).expect("a session"));
        s.notify_tick(1.0, true);
        let permission = json!({ "requestId": "perm-new", "agentId": "assistant", "sessionId": "crew-raka", "options": [], "toolCall": null });
        s.session.chat.acp.pending_permissions.insert("perm-new".into(), serde_json::from_value(permission).expect("a permission"));
        s.notify_tick(2.0, true);
    }
    let mut new = list[0].clone();
    new["requestId"] = json!("perm-new");
    list.as_array_mut().expect("a list").push(new);
    s.apply(requests_frame(list));
    s.notify_tick(3.0, true);
    s.notify.sent.len()
}

#[test]
fn a_request_on_screen_in_its_group_does_not_ping() {
    fn in_code(s: &mut State) {
        s.crew.mode = WorkspaceMode::Code;
        s.open_group_here("shop-team");
    }
    for loaded in [false, true] {
        assert_eq!(told_of_a_groups_request(loaded, |_| {}), 0, "the group in Crew, loaded: {loaded}");
        assert_eq!(told_of_a_groups_request(loaded, in_code), 0, "the group in Code, loaded: {loaded}");

        let covered: fn(&mut State) = |s| {
            in_code(s);
            s.open_group_about("shop-team");
        };
        let elsewhere: fn(&mut State) = |s| s.open_crew_page(CrewPage::Schedule);
        let unwatched: fn(&mut State) = |s| s.notify.focused = false;
        for (place, show) in [("its settings", covered), ("Schedule", elsewhere), ("another window", unwatched)] {
            assert_eq!(told_of_a_groups_request(loaded, show), 1, "{place} in front, loaded: {loaded}");
        }
    }
}
