use model::remote_cache::LOCAL_HOST_ID;
use troupe_protocol::ws::{AuthHost, Route, RouteKind, RouteSource};

use crate::State;
use crate::tests::loaded;

const NOW: u64 = 1_700_000_000_000;

fn shown(host_id: &str) -> State {
    let mut s = loaded();
    s.host_switcher.active_host_id = host_id.to_owned();
    s
}

fn fresh(host_id: &str) -> State {
    let mut s = State::default();
    s.host_switcher.active_host_id = host_id.to_owned();
    s
}

fn save_host(s: &mut State, id: &str) {
    let host = AuthHost {
        id: id.into(),
        display_name: id.into(),
        public_spki: format!("spki-{id}"),
        generation: 1,
    };
    let route = Route {
        url: format!("https://{id}.example"),
        kind: RouteKind::Tunnel,
        source: RouteSource::Advertised,
    };
    s.remote_hosts.upsert_host(&host, &[route], NOW).unwrap();
}

fn project_ids(s: &State) -> Vec<String> {
    s.session.projects.store.projects.iter().map(|p| p.id.clone()).collect()
}

#[test]
fn showing_another_host_parks_the_one_shown_with_its_projects() {
    let mut s = shown(LOCAL_HOST_ID);
    let local_projects = project_ids(&s);
    assert!(!local_projects.is_empty());

    s.focus(fresh("host-b"));

    assert_eq!(s.host_switcher.active_host_id, "host-b");
    assert!(project_ids(&s).is_empty());
    let parked = &s.fleet.parked[LOCAL_HOST_ID];
    assert_eq!(project_ids(parked), local_projects);
    assert_eq!(parked.session.chats.list.len(), 1);
}

#[test]
fn showing_a_parked_host_again_brings_it_back_and_parks_the_other() {
    let mut s = shown(LOCAL_HOST_ID);
    let local_projects = project_ids(&s);
    s.focus(fresh("host-b"));

    assert!(s.focus_parked(LOCAL_HOST_ID));

    assert_eq!(s.host_switcher.active_host_id, LOCAL_HOST_ID);
    assert_eq!(project_ids(&s), local_projects);
    assert_eq!(s.fleet.parked.keys().collect::<Vec<_>>(), vec!["host-b"]);
    assert!(!s.focus_parked("host-c"), "nothing parked under host-c");
}

#[test]
fn the_saved_hosts_follow_the_window_not_the_parked_host() {
    let mut s = shown(LOCAL_HOST_ID);
    save_host(&mut s, "host-b");
    let mut incoming = fresh("host-b");
    incoming.remote_hosts = Default::default();

    s.focus(incoming);
    save_host(&mut s, "host-c");
    assert!(s.focus_parked(LOCAL_HOST_ID));

    let ids: Vec<String> = s.remote_hosts.hosts().into_iter().map(|h| h.id).collect();
    assert_eq!(ids, vec!["host-b", "host-c"]);
    assert!(s.fleet.parked["host-b"].remote_hosts.hosts().is_empty());
}

#[test]
fn a_new_link_to_the_host_shown_replaces_it_instead_of_parking_a_second() {
    let mut s = shown("host-b");

    s.focus(fresh("host-b"));

    assert!(s.fleet.parked.is_empty());
    assert!(project_ids(&s).is_empty());
}

#[test]
fn parked_hosts_tick_without_taking_the_window_fields() {
    let mut s = shown(LOCAL_HOST_ID);
    save_host(&mut s, "host-b");
    s.focus(fresh("host-b"));
    let before: Vec<String> = s.remote_hosts.hosts().into_iter().map(|h| h.id).collect();

    s.tick_parked(1.0);

    let after: Vec<String> = s.remote_hosts.hosts().into_iter().map(|h| h.id).collect();
    assert_eq!(after, before);
    assert!(s.fleet.parked.contains_key(LOCAL_HOST_ID));
    assert_eq!(s.fleet.parked[LOCAL_HOST_ID].now, 1.0);
}

#[test]
fn dropping_a_parked_host_forgets_only_that_host() {
    let mut s = shown("host-b");
    s.focus(fresh("host-c"));
    s.focus(fresh(LOCAL_HOST_ID));
    assert_eq!(s.fleet.parked.keys().collect::<Vec<_>>(), vec!["host-b", "host-c"]);

    s.drop_parked("host-b");

    assert_eq!(s.fleet.parked.keys().collect::<Vec<_>>(), vec!["host-c"]);
}

#[test]
fn switching_to_a_parked_host_shows_it_without_a_new_link() {
    let mut s = shown(LOCAL_HOST_ID);
    s.waker = Some(std::sync::Arc::new(|| {}));
    let local_projects = project_ids(&s);
    let mut b = fresh("host-b");
    b.session.server = "https://host-b.example".into();
    s.fleet.parked.insert("host-b".into(), Box::new(b));

    s.switch_host("host-b");

    assert_eq!(s.host_switcher.active_host_id, "host-b");
    assert_eq!(s.session.server, "https://host-b.example");
    assert!(s.session.host.is_none(), "a parked host keeps its own link; none is opened");
    assert_eq!(project_ids(&s.fleet.parked[LOCAL_HOST_ID]), local_projects);
}

#[test]
fn the_connect_account_follows_the_window_and_remote_access_status_stays_with_its_host() {
    let mut s = shown(LOCAL_HOST_ID);
    s.troupe_connect.model.connect_url = "https://connect.example".into();
    s.troupe_connect.model.sign_in_generation = 3;
    s.troupe_connect.model.error = Some("local status".into());
    let mut b = fresh("host-b");
    b.troupe_connect.model.error = Some("host-b status".into());

    s.focus(b);

    assert_eq!(s.troupe_connect.model.connect_url, "https://connect.example");
    assert_eq!(s.troupe_connect.model.sign_in_generation, 3);
    assert_eq!(s.troupe_connect.model.error.as_deref(), Some("host-b status"));
    s.tick_parked(1.0);
    assert_eq!(s.troupe_connect.model.error.as_deref(), Some("host-b status"));
    assert_eq!(s.fleet.parked[LOCAL_HOST_ID].troupe_connect.model.error.as_deref(), Some("local status"));
}

#[test]
fn a_parked_host_runs_the_turn_ends_its_pump_deferred() {
    let mut s = shown(LOCAL_HOST_ID);
    let mut b = fresh("host-b");
    b.session.chat.deferred.push(model::acp::Event::TurnEnd(model::acp::turn::TurnEnd {
        session_id: "chat-1".into(),
        stop_reason: None,
        turn_id: None,
    }));
    s.fleet.parked.insert("host-b".into(), Box::new(b));

    s.tick_parked(1.0);

    assert!(s.fleet.parked["host-b"].session.chat.deferred.is_empty());
}

#[test]
fn removing_the_shown_host_drops_it_instead_of_parking_it() {
    let mut s = shown("host-b");
    s.waker = Some(std::sync::Arc::new(|| {}));
    s.host_switcher.is_desktop = true;
    s.fleet.parked.insert(LOCAL_HOST_ID.into(), Box::new(fresh(LOCAL_HOST_ID)));

    s.finish_host_removal("host-b");

    assert_eq!(s.host_switcher.active_host_id, LOCAL_HOST_ID);
    assert!(s.fleet.parked.is_empty(), "{:?}", s.fleet.parked.keys().collect::<Vec<_>>());
}
