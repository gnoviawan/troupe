//! Crew's system notifications: a request that starts waiting pings once, and a click opens the
//! member it is about.

use model::crew::{CrewPage, WorkspaceMode};
use model::notify::Target;
use serde_json::{Value, json};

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
    s.settings.settings.insert("notifyOnAgentChatNeedsYou".into(), Value::Bool(false));
    s.apply(requests_frame(more));
    assert!(bodies(&s).is_empty(), "the switch is off");
}

#[test]
fn a_click_opens_the_member_from_code() {
    let mut s = waiting();
    s.switch_workspace(WorkspaceMode::Code);
    s.notification_clicked(&Target::Chat("crew-leo".into()).encode());
    assert!(s.in_crew());
    assert_eq!(s.crew.crew_page, CrewPage::Member { id: "leo".into() });
}
