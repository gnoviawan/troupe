//! Crew's system notifications: a request that starts waiting pings once, and a click opens the
//! member it is about.

use client::ws::Command;
use model::crew::{CrewPage, MemberChat, WorkspaceMode};
use model::notify::Target;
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
    assert_eq!(bodies(&s), ["Leo — needs approval"]);
    assert_eq!(s.notify.sent[0].target, Some(Target::Chat("crew-leo".into())));
}

#[test]
fn a_chat_that_loads_later_does_not_ping_again() {
    let mut s = waiting();
    s.apply(requests_frame(ledger(&s)));
    let more = one_more(&s);
    s.apply(requests_frame(more));
    assert!(s.notify.ledger_pinged.iter().eq(["perm-new"]), "the ledger's notice was for the new request");
    let session = json!({ "id": "crew-leo", "agentId": "assistant", "status": "active", "title": "Leo", "activeTurn": true, "openTurnId": null, "projectId": "p-a" });
    let acp = &mut s.session.chat.acp;
    acp.sessions.insert("crew-leo".into(), serde_json::from_value(session).expect("a session"));
    s.notify_tick(1.0, true);
    for (at, id) in [(2.0, "perm-new"), (3.0, "perm-newer")] {
        let permission = json!({ "requestId": id, "agentId": "assistant", "sessionId": "crew-leo", "options": [], "toolCall": null });
        s.session.chat.acp.pending_permissions.insert(id.into(), serde_json::from_value(permission).expect("a permission"));
        s.notify_tick(at, true);
    }
    assert_eq!(bodies(&s), ["Leo — needs approval"; 2], "one for each request");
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
    assert_eq!(bodies(&s), ["Leo — needs approval"], "the hire page covers Today");

    let mut s = waiting();
    s.apply(requests_frame(ledger(&s)));
    s.switch_workspace(WorkspaceMode::Code);
    s.open_crew_home();
    s.apply(requests_frame(more.clone()));
    assert!(bodies(&s).is_empty(), "Crew's page in Code shows it too");

    let mut s = waiting();
    s.apply(requests_frame(ledger(&s)));
    s.settings.settings.insert("notifyOnAgentChatNeedsYou".into(), Value::Bool(false));
    s.apply(requests_frame(more));
    assert!(bodies(&s).is_empty(), "the switch is off");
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
    assert_eq!(bodies(&s), ["Leo — needs approval"]);
}

#[test]
fn a_click_opens_the_member_from_code() {
    let mut s = waiting();
    s.open_crew_member("raka");
    s.switch_workspace(WorkspaceMode::Code);
    s.crew.member_chat = MemberChat::Idle;
    let sent = s.session.sync.sent.len();
    s.notification_clicked(&Target::Chat("crew-leo".into()).encode());
    assert!(s.in_crew());
    assert_eq!(s.crew.crew_page, CrewPage::Member { id: "leo".into() });
    let opened: Vec<&Value> = s.session.sync.sent[sent..]
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: WsRequestType::CrewMemberOpenChat, payload, .. } => Some(payload),
            _ => None,
        })
        .collect();
    assert_eq!(opened, [&json!({ "memberId": "leo" })], "the member open before stays closed");
}
