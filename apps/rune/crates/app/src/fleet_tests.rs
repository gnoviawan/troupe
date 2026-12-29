use model::remote_cache::LOCAL_HOST_ID;
use troupe_protocol::ws::{AuthHost, GithubAccessibleRepo, Route, RouteKind, RouteSource};
use ui::composer::view::Workspace;

use crate::State;
use crate::settings_troupe_connect_tests::{sample_repo, with_remote_fleet_target};
use crate::tests::loaded;
use crate::settings_troupe_connect::ConnectFetch;
use crate::settings_troupe_connect_api::{ConnectControlAsk, push_inbox};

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
    save_host_at(s, id, &format!("https://{id}.example"));
}

fn save_host_at(s: &mut State, id: &str, url: &str) {
    save_host_as(s, id, id, url);
}

fn save_host_as(s: &mut State, id: &str, name: &str, url: &str) {
    let host = AuthHost {
        id: id.into(),
        display_name: name.into(),
        public_spki: format!("spki-{id}"),
        generation: 1,
    };
    let route = Route {
        url: url.into(),
        kind: RouteKind::Tunnel,
        source: RouteSource::Advertised,
    };
    s.remote_hosts.upsert_host(&host, &[route], NOW).unwrap();
}

/// A route on the discard port: the link threads start, are refused at once and
/// end when the test drops the state.
const REFUSED: &str = "http://127.0.0.1:9";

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
    assert_eq!(parked.session.chats.list().len(), 1);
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
    s.troupe_connect.oauth_continue_url = Some("https://connect.example/continue".into());
    s.troupe_connect.notice_host_writes = Some(true);
    s.troupe_connect.model.linking_host = true;
    s.troupe_connect.recovery_toasts.insert(1, "ship it".into());
    let mut b = fresh("host-b");
    b.troupe_connect.notice_host_writes = Some(false);

    s.focus(b);

    // The account, with a sign-in still in flight, follows the window.
    assert_eq!(s.troupe_connect.model.connect_url, "https://connect.example");
    assert_eq!(s.troupe_connect.oauth_continue_url.as_deref(), Some("https://connect.example/continue"));
    // Each computer keeps its own Remote access state.
    assert_eq!(s.troupe_connect.notice_host_writes, Some(false));
    assert!(!s.troupe_connect.model.linking_host);
    assert!(s.troupe_connect.recovery_toasts.is_empty(), "toasts count from one on each computer");
    s.tick_parked(1.0);
    assert_eq!(s.troupe_connect.notice_host_writes, Some(false));
    let local = &s.fleet.parked[LOCAL_HOST_ID].troupe_connect;
    assert_eq!(local.notice_host_writes, Some(true));
    assert!(local.model.linking_host);
    assert_eq!(local.oauth_continue_url, None, "the parked computer holds no account copy");
}

/// The strip under the launcher of the computer shown.
fn launcher_strip(s: &State) -> Workspace {
    s.launch_workspace("p-a", None).expect("Troupe Connect has a picker to show")
}

#[test]
fn the_composer_names_the_computer_shown() {
    let mut s = shown(LOCAL_HOST_ID);
    with_remote_fleet_target(&mut s);
    save_host_as(&mut s, "host-remote-3", "Cloud Box", "https://cloud.example");
    assert_eq!(launcher_strip(&s).current_computer_label, "This computer");

    s.focus(fresh("host-remote-3"));
    let strip = launcher_strip(&s);
    assert_eq!(strip.current_computer_label, "Cloud Box");
    assert_eq!(strip.current_computer.as_deref(), Some("host-remote-3"), "its fleet row is the Current one");

    assert!(s.focus_parked(LOCAL_HOST_ID));
    assert_eq!(launcher_strip(&s).current_computer_label, "This computer");
}

#[test]
fn the_composer_names_a_computer_the_web_client_opened_in_place() {
    let mut s = shown("host-a");
    s.host_switcher.is_desktop = false;
    with_remote_fleet_target(&mut s);
    for (id, name) in [("host-a", "Laptop"), ("host-remote-3", "Cloud Box")] {
        let host = AuthHost { id: id.into(), display_name: name.into(), public_spki: format!("spki-{id}"), generation: 1 };
        let route = Route { url: REFUSED.into(), kind: RouteKind::Tunnel, source: RouteSource::Advertised };
        s.remote_hosts.upsert_host(&host, &[route], crate::ids::now_ms() as u64).unwrap();
    }
    let keys = client::DeviceAuth::new(std::sync::Arc::new(client::device::MemoryDeviceStore::new()));

    s.troupe_connect_finish_host_switch("host-remote-3", keys);

    assert_eq!(launcher_strip(&s).current_computer_label, "Cloud Box");
}

/// `s` on This computer, with a computer and a repository of the account picked to launch on.
fn with_launch_target() -> State {
    let mut s = shown(LOCAL_HOST_ID);
    with_remote_fleet_target(&mut s);
    let repo = sample_repo("acme/new-service");
    s.troupe_connect.remote_connect_repos = vec![repo.clone()];
    s.troupe_connect.model.composer_target_repo = Some(repo);
    s
}

#[test]
fn a_launch_target_stays_with_the_computer_it_was_picked_on() {
    let mut s = with_launch_target();

    s.focus(fresh("host-b"));
    let strip = launcher_strip(&s);
    assert_eq!((strip.computer, strip.repo), (None, None));

    assert!(s.focus_parked(LOCAL_HOST_ID));
    let strip = launcher_strip(&s);
    assert_eq!((strip.computer.as_deref(), strip.repo.as_deref()), (Some("host-remote-3"), Some("acme/new-service")));
}

#[test]
fn a_launch_target_that_left_the_account_while_its_computer_was_parked_is_dropped() {
    let mut s = with_launch_target();
    s.focus(fresh("host-b"));

    s.troupe_connect.model.fleet_hosts.clear();
    s.troupe_connect.remote_connect_repos.clear();
    assert!(s.focus_parked(LOCAL_HOST_ID));

    assert_eq!(s.launch_workspace("p-a", None), None, "no computer or repository left to pick");
}

#[test]
fn signing_out_forgets_a_launch_target_picked_on_a_parked_computer() {
    let mut s = with_launch_target();
    let hosts = s.troupe_connect.model.fleet_hosts.clone();
    let repos = s.troupe_connect.remote_connect_repos.clone();
    s.focus(fresh("host-b"));

    s.troupe_connect_clear_session_state();
    // Signing in again lists the same computer and repository.
    s.troupe_connect.model.fleet_hosts = hosts;
    s.troupe_connect.remote_connect_repos = repos;
    assert!(s.focus_parked(LOCAL_HOST_ID));

    let strip = launcher_strip(&s);
    assert_eq!((strip.computer, strip.repo), (None, None));
}

#[test]
fn a_launch_on_a_shown_computer_that_has_not_signed_in_yet_stays_there() {
    let mut s = shown("host-remote-3");
    with_remote_fleet_target(&mut s);
    assert_eq!(s.resolve_different_target_host_id(), None);
}

#[test]
fn the_composer_offers_the_accounts_repositories_and_the_shown_computers() {
    let on_host = |full_name: &str| GithubAccessibleRepo {
        full_name: full_name.into(),
        owner: "acme".into(),
        name: full_name.trim_start_matches("acme/").into(),
        default_branch: "main".into(),
        is_private: false,
        description: None,
        local_project_id: None,
        local_path: None,
    };
    let names = |s: &State| -> Vec<String> { launcher_strip(s).repos.into_iter().map(|r| r.full_name).collect() };
    let mut s = shown(LOCAL_HOST_ID);
    let account = vec![sample_repo("acme/account")];
    let laptop = vec![on_host("acme/laptop")];
    s.troupe_connect.model.merge_github_repos(account.clone(), &laptop);
    s.troupe_connect.remote_connect_repos = account;
    s.troupe_connect.local_host_repos = laptop;
    let mut b = fresh("host-b");
    b.troupe_connect.local_host_repos = vec![on_host("acme/server")];

    s.focus(b);
    assert_eq!(names(&s), ["acme/account", "acme/server"]);

    // The parked laptop's own list arrives late.
    let mut laptop = s.fleet.parked.remove(LOCAL_HOST_ID).unwrap();
    s.trade_window(&mut laptop);
    let reply = serde_json::json!({ "repos": [on_host("acme/laptop"), on_host("acme/laptop-2")] });
    laptop.troupe_connect_fetched(crate::settings_troupe_connect::ConnectFetch::HostGithubRepos, Ok(reply));
    s.trade_window(&mut laptop);
    s.fleet.parked.insert(LOCAL_HOST_ID.into(), laptop);
    assert_eq!(names(&s), ["acme/account", "acme/server"]);

    assert!(s.focus_parked(LOCAL_HOST_ID));
    assert_eq!(names(&s), ["acme/account", "acme/laptop", "acme/laptop-2"]);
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

#[test]
fn a_sign_out_while_another_host_is_shown_leaves_no_account_cache_to_come_back() {
    let mut s = shown(LOCAL_HOST_ID);
    let host: model::connect::FleetHostRecord = serde_json::from_value(serde_json::json!({
        "hostId": "host-b", "displayName": "Studio Mac", "publicSpki": "k"
    }))
    .unwrap();
    s.troupe_connect.model.fleet_hosts = vec![host];
    s.focus(fresh("host-b"));
    assert_eq!(s.troupe_connect.model.fleet_hosts.len(), 1, "the account's fleet follows the window");

    // A sign-out on host-b clears the account's caches.
    s.troupe_connect.model.session = None;
    s.troupe_connect.model.fleet_hosts.clear();
    assert!(s.focus_parked(LOCAL_HOST_ID));

    assert!(s.troupe_connect.model.fleet_hosts.is_empty());
    assert!(s.fleet.parked["host-b"].troupe_connect.model.fleet_hosts.is_empty());
}

#[test]
fn a_parked_relay_host_drops_its_connect_header_after_a_sign_out_elsewhere() {
    let mut s = shown("host-remote-3");
    crate::settings_troupe_connect_tests::on_relay_of(&mut s, false);
    s.connect(crate::host::Host::quiet());
    assert!(s.session.host.as_ref().unwrap().relay_auth().is_some());
    s.focus(fresh(LOCAL_HOST_ID));

    // A sign-out while This computer is shown.
    s.troupe_connect.model.session = None;
    s.tick_parked(1.0);
    let parked = &s.fleet.parked["host-remote-3"];
    assert_eq!(parked.session.host.as_ref().unwrap().relay_auth(), None, "a parked tick refreshes it");

    assert!(s.focus_parked("host-remote-3"));
    assert_eq!(s.session.host.as_ref().unwrap().relay_auth(), None);
}

/// The computer `host_id`, ready to launch, with a Send to `acme/new-service` waiting for
/// its repository token.
fn launching_repo_prep(host_id: &str) -> (State, u64) {
    let mut s = crate::launch_claim_tests::ready();
    s.host_switcher.active_host_id = host_id.to_owned();
    s.troupe_connect.model.session = Some(crate::settings_troupe_connect_tests::sample_session());
    s.troupe_connect.model.composer_target_repo =
        Some(crate::settings_troupe_connect_tests::sample_repo("acme/new-service"));
    let launcher = crate::composer::Host::Launcher("p-a".into());
    s.draft_mut(&launcher).edit.insert("scaffold the API endpoint");
    s.composer_send(&launcher);
    assert!(s.session.composer.launching.is_some() && s.troupe_connect.pending_repo_prep.is_some());
    let seq = s.session.composer.launch_seq;
    (s, seq)
}

#[test]
fn a_repository_launch_stays_with_the_computer_that_started_it() {
    let (mut s, seq) = launching_repo_prep(LOCAL_HOST_ID);

    s.focus(fresh("host-b"));

    assert!(s.troupe_connect.pending_repo_prep.is_none(), "host-b has no launch");
    let local = &s.fleet.parked[LOCAL_HOST_ID].troupe_connect;
    assert_eq!(local.pending_repo_prep.as_ref().map(|p| p.seq), Some(seq));
}

fn token_ask(s: &State) -> ConnectControlAsk {
    s.troupe_connect.sent_control.last().expect("a token request").ask.clone()
}

/// One frame in which tokens arrive after the parked computers had their turn.
fn tokens_arrive(s: &mut State, replies: &[(ConnectControlAsk, &str)]) {
    s.tick_parked(1.0);
    for (ask, token) in replies {
        push_inbox(&s.troupe_connect.inbox, None, (ask.clone(), Ok(serde_json::json!({ "token": token }))));
    }
    s.troupe_connect_tick(1.0, &mut rune::Tx::default());
}

/// The tokens of the ensure-repo requests sent so far.
fn ensured_with(s: &State) -> Vec<&str> {
    let ensured = s.troupe_connect.sent.iter().filter(|(tag, _)| matches!(tag, ConnectFetch::EnsureRepoLaunch { .. }));
    ensured.filter_map(|(_, request)| request.body.as_ref()?["ephemeralCloneToken"].as_str()).collect()
}

#[test]
fn a_repository_token_reaches_the_parked_computer_whose_launch_asked_for_it() {
    let (mut s, _) = launching_repo_prep(LOCAL_HOST_ID);
    let asked = token_ask(&s);
    s.focus(fresh("host-b"));

    tokens_arrive(&mut s, &[(asked, "ghs_ephemeral_clone_1")]);

    assert_eq!(ensured_with(&s), ["ghs_ephemeral_clone_1"]);
}

/// Launch numbers count per computer, so two computers can launch one repository under the same.
#[test]
fn a_repository_token_goes_to_the_computer_that_asked_for_it() {
    let (mut s, _) = launching_repo_prep(LOCAL_HOST_ID);
    let (mut there, _) = launching_repo_prep("host-b");
    let (here_asked, there_asked) = (token_ask(&s), token_ask(&there));
    there.launch_ended();
    s.focus(there);

    tokens_arrive(&mut s, &[(there_asked, "for host-b"), (here_asked, "for this computer")]);

    assert_eq!(ensured_with(&s), ["for this computer"], "host-b's launch was called off");
}

/// A computer that is linked again counts its launches from the start, so two launches of one
/// repository can have the same number.
#[test]
fn a_late_repository_token_never_goes_to_the_next_launch() {
    let (replaced, _) = launching_repo_prep(LOCAL_HOST_ID);
    let late = token_ask(&replaced);
    let (mut s, _) = launching_repo_prep(LOCAL_HOST_ID);
    s.focus(fresh("host-b"));

    tokens_arrive(&mut s, &[(late, "ghs_ephemeral_clone_1")]);

    assert!(ensured_with(&s).is_empty(), "the second launch still waits for its own token");
}

/// One frame can bring a new sign-in and then the token of a parked computer's launch.
#[test]
fn a_parked_launch_asks_its_relay_with_a_session_that_arrived_in_the_same_frame() {
    let (mut s, _) = launching_repo_prep("host-remote-3");
    crate::settings_troupe_connect_tests::on_relay_of(&mut s, false);
    s.session.host = Some(crate::host::Host::quiet());
    let asked = token_ask(&s);
    s.focus(fresh(LOCAL_HOST_ID));
    s.troupe_connect_start_token_login(serde_json::json!({ "githubToken": "ghp_x" }));
    let login = token_ask(&s);

    tokens_arrive(&mut s, &[(login, "tok_2"), (asked, "ghs_ephemeral_clone_1")]);

    assert_eq!(ensured_with(&s), ["ghs_ephemeral_clone_1"]);
    let parked = &s.fleet.parked["host-remote-3"];
    let (_, bearer) = parked.session.host.as_ref().unwrap().relay_auth().expect("a relay header");
    assert_eq!(bearer, "Bearer tok_2");
}

#[test]
fn saved_hosts_connect_parked_without_being_shown() {
    let mut s = shown(LOCAL_HOST_ID);
    s.waker = Some(std::sync::Arc::new(|| {}));
    s.host_switcher.now_override = Some(NOW);
    save_host_at(&mut s, "host-b", REFUSED);
    save_host_at(&mut s, "host-c", REFUSED);
    let local_projects = project_ids(&s);

    s.connect_saved_hosts();

    assert_eq!(s.host_switcher.active_host_id, LOCAL_HOST_ID);
    assert_eq!(project_ids(&s), local_projects);
    assert_eq!(s.fleet.parked.keys().collect::<Vec<_>>(), vec!["host-b", "host-c"]);
    let b = &s.fleet.parked["host-b"];
    assert_eq!(b.host_switcher.active_host_id, "host-b");
    assert_eq!(b.session.server, REFUSED);
    assert!(b.session.host.is_some() && b.session.terms.host.is_some(), "both links start");
    assert_eq!(s.remote_hosts.hosts().len(), 2, "the window keeps the saved hosts");
    assert!(b.remote_hosts.hosts().is_empty(), "the parked state lent them back");
}

#[test]
fn connecting_saved_hosts_skips_archived_shown_and_parked_ones() {
    let mut s = shown("host-b");
    s.waker = Some(std::sync::Arc::new(|| {}));
    s.host_switcher.now_override = Some(NOW);
    save_host_at(&mut s, "host-b", REFUSED);
    save_host_at(&mut s, "host-c", REFUSED);
    save_host_at(&mut s, "host-d", REFUSED);
    s.remote_hosts.set_archived("host-d", true, NOW);
    let mut c = fresh("host-c");
    c.session.server = "kept".into();
    s.fleet.parked.insert("host-c".into(), Box::new(c));

    s.connect_saved_hosts();

    assert_eq!(s.fleet.parked.keys().collect::<Vec<_>>(), vec!["host-c"]);
    assert_eq!(s.fleet.parked["host-c"].session.server, "kept");
}

#[test]
fn a_parked_host_holds_no_copy_of_the_windows_caches() {
    let mut s = shown(LOCAL_HOST_ID);
    s.waker = Some(std::sync::Arc::new(|| {}));
    s.host_switcher.now_override = Some(NOW);
    save_host_at(&mut s, "host-b", REFUSED);
    let mut incoming = fresh("host-c");
    save_host_at(&mut incoming, "host-stale", REFUSED);

    s.connect_saved_hosts();
    s.focus(incoming);

    for (id, parked) in &s.fleet.parked {
        assert!(parked.remote_hosts.hosts().is_empty(), "{id} keeps saved hosts");
        assert!(parked.offline_chats == Default::default(), "{id} keeps an offline cache");
    }
    let saved: Vec<String> = s.remote_hosts.hosts().into_iter().map(|h| h.id).collect();
    assert_eq!(saved, vec!["host-b"], "the window keeps its own copy");
}

/// This computer shown, with `host-a` and `host-b` saved at the same addresses, both
/// with a credential.
fn two_hosts_sharing_routes() -> State {
    use client::device::DeviceCredentialStore;
    let mut s = shown(LOCAL_HOST_ID);
    s.waker = Some(std::sync::Arc::new(|| {}));
    s.host_switcher.now_override = Some(NOW);
    let store = std::sync::Arc::new(client::device::MemoryDeviceStore::new());
    s.host_switcher.device_auth = Some(client::DeviceAuth::new(store.clone()));
    let routes = [REFUSED, "http://127.0.0.2:9"].map(|url| Route {
        url: url.into(),
        kind: RouteKind::Tunnel,
        source: RouteSource::Advertised,
    });
    for id in ["host-a", "host-b"] {
        let host = AuthHost { id: id.into(), display_name: id.into(), public_spki: format!("spki-{id}"), generation: 1 };
        s.remote_hosts.upsert_host(&host, &routes, crate::ids::now_ms() as u64).unwrap();
        let mut record = client::device::generate_device_key().unwrap();
        record.host_public_spki = Some(format!("spki-{id}"));
        record.credential = Some("credential".into());
        record.device_id = Some(format!("device-{id}"));
        store.save(id, &record);
    }
    s
}

#[test]
fn a_parked_host_races_the_routes_of_the_host_it_was_asked_for() {
    let mut s = two_hosts_sharing_routes();

    s.connect_parked("host-b");

    assert_eq!(s.fleet.parked["host-b"].session.race_host.as_deref(), Some("host-b"));
}

#[test]
fn reconnecting_a_parked_host_races_its_own_routes() {
    let mut s = two_hosts_sharing_routes();
    s.connect_parked("host-b");
    let b = s.fleet.parked.get_mut("host-b").unwrap();
    b.session.status = client::link::Status::HostOffline;
    b.session.race_host = None;

    s.reconnect_parked("host-b");

    assert_eq!(s.fleet.parked["host-b"].session.race_host.as_deref(), Some("host-b"));
}

/// `two_hosts_sharing_routes` with `host-b` live in the background.
fn with_host_b_live() -> State {
    let mut s = two_hosts_sharing_routes();
    s.troupe_connect.remote_device_auth = s.host_switcher.device_auth.clone();
    s.connect_parked("host-b");
    s.fleet.parked.get_mut("host-b").unwrap().session.status = client::link::Status::Live;
    s
}

/// Opens `host_id` through Troupe Connect, as Remote access and a Send to it do, then runs the
/// next tick.
fn open(s: &mut State, host_id: &str) {
    s.troupe_connect_switch_to_host(host_id);
    s.tick_parked(1.0);
}

#[test]
fn opening_another_computer_shows_its_own_state_and_keeps_this_one() {
    let mut s = with_host_b_live();
    let local_projects = project_ids(&s);

    open(&mut s, "host-b");

    assert_eq!(s.host_switcher.active_host_id, "host-b");
    assert!(s.host_switcher.reconnect_requests.is_empty(), "its live link goes on");
    assert_eq!(s.fleet.parked.keys().collect::<Vec<_>>(), vec![LOCAL_HOST_ID]);
    assert_eq!(project_ids(&s.fleet.parked[LOCAL_HOST_ID]), local_projects);
}

#[test]
fn opening_a_computer_whose_link_gave_up_connects_it_again() {
    let mut s = with_host_b_live();
    let host_b = s.fleet.parked.get_mut("host-b").unwrap();
    host_b.session.status = client::link::Status::HostOffline;
    host_b.device_trust_rejected();

    open(&mut s, "host-b");

    assert_eq!(s.host_switcher.active_host_id, "host-b");
    assert_eq!(s.host_switcher.reconnect_requests, vec!["host-b"]);
    assert_eq!(s.device_trust.gate, Default::default(), "\"not approved\" answered the last attempt");
}

#[test]
fn opening_a_computer_for_the_first_time_connects_it_once() {
    let mut s = two_hosts_sharing_routes();
    s.troupe_connect.remote_device_auth = s.host_switcher.device_auth.clone();

    open(&mut s, "host-b");

    assert_eq!(s.host_switcher.active_host_id, "host-b");
    assert_eq!(s.session.race_host.as_deref(), Some("host-b"));
    assert!(s.host_switcher.reconnect_requests.is_empty());
    assert!(!s.is_offline_host_screen());
}

fn no_keys() -> Option<client::DeviceAuth> {
    Some(client::DeviceAuth::new(std::sync::Arc::new(client::device::MemoryDeviceStore::new())))
}

/// A computer that lets this device in gives the key to the account's copy.
#[test]
fn opening_a_computer_signs_in_with_a_key_only_the_account_holds() {
    let mut s = two_hosts_sharing_routes();
    s.troupe_connect.remote_device_auth = std::mem::replace(&mut s.host_switcher.device_auth, no_keys());

    open(&mut s, "host-b");

    assert_eq!(s.host_switcher.active_host_id, "host-b");
    assert_eq!(s.session.race_host.as_deref(), Some("host-b"), "a link with no key races no route");
}

/// The account's copy of a key can outlive the computer's refusal of that key.
#[test]
fn a_computer_signs_in_with_its_own_key_before_the_accounts() {
    let mut s = two_hosts_sharing_routes();
    let own = s.host_switcher.device_auth.clone();
    s.troupe_connect.remote_device_auth = two_hosts_sharing_routes().host_switcher.device_auth;

    assert_eq!(s.config_for_host("host-b").unwrap().device, own);
}

#[test]
fn opening_the_computer_shown_keeps_it_and_closes_settings() {
    let mut s = with_host_b_live();
    s.switch_host("host-b");
    s.session.projects.store.is_loaded = true;
    s.open_settings(Some(crate::settings_remote_access::PAGE));

    open(&mut s, "host-b");

    assert!(s.session.projects.store.is_loaded);
    assert!(!s.overlays.is_open(crate::settings_view::APP));
}

#[test]
fn a_computer_this_device_was_just_allowed_on_connects_with_the_grant_and_keeps_its_drafts() {
    use crate::new_chat::QUICK;
    use crate::settings_troupe_connect_tests::{launcher_text, sample_session};
    let mut s = two_hosts_sharing_routes();
    s.host_switcher.device_auth = no_keys();
    s.troupe_connect.remote_device_auth = no_keys();
    s.troupe_connect.model.session = Some(sample_session());
    s.connect_parked("host-b");
    let host_b = s.fleet.parked.get_mut("host-b").unwrap();
    host_b.session.status =
        client::link::Status::Halted { code: "DEVICE_AUTH_UNAVAILABLE".into(), message: String::new() };
    host_b.draft_mut(&crate::composer::Host::Launcher(QUICK.into())).edit.insert("not sent yet");

    open(&mut s, "host-b");
    assert_eq!(s.host_switcher.active_host_id, LOCAL_HOST_ID, "this computer stays until the grant is here");
    let (seq, generation) = (s.troupe_connect.switch_seq, s.troupe_connect.model.sign_in_generation);
    s.troupe_connect_control_replied(
        ConnectControlAsk::MintHostGrant { seq, host_id: "host-b".into(), generation },
        Ok(serde_json::json!({ "grant": "connect_grant_jwt" })),
    );
    s.tick_parked(2.0);

    assert_eq!(s.host_switcher.active_host_id, "host-b");
    assert_eq!(s.session.race_host.as_deref(), Some("host-b"), "a new link, which the grant can sign in");
    assert!(!s.is_offline_host_screen(), "a first sign-in, not a computer that was lost");
    assert_eq!(launcher_text(&s, QUICK), "not sent yet");
}

#[test]
fn opening_this_computer_from_another_shows_it_again() {
    let mut s = with_host_b_live();
    let local_projects = project_ids(&s);
    s.troupe_connect.orig_local_host_id = Some("host-self".into());
    s.session.status = client::link::Status::Live;
    s.switch_host("host-b");

    open(&mut s, "host-self");

    assert_eq!(s.host_switcher.active_host_id, LOCAL_HOST_ID);
    assert_eq!(project_ids(&s), local_projects);
    assert_eq!(s.fleet.parked.keys().collect::<Vec<_>>(), vec!["host-b"]);
}

#[test]
fn cancelling_a_computers_approval_shows_this_computer_again() {
    let mut s = with_host_b_live();
    let local_projects = project_ids(&s);
    s.switch_host("host-b");
    s.session.status = client::link::Status::Connecting;
    s.apply(client::ws::Output::DeviceWaiting { approval_code: Some("904217".into()) });

    s.cancel_pending_device();

    assert_eq!(s.host_switcher.active_host_id, LOCAL_HOST_ID);
    assert_eq!(project_ids(&s), local_projects);
}

#[test]
fn cancelling_an_approval_goes_back_to_the_computer_shown_before() {
    let mut s = with_host_b_live();
    s.connect_parked("host-a");
    s.switch_host("host-a");
    open(&mut s, "host-b");

    s.cancel_pending_device();
    assert_eq!(s.host_switcher.active_host_id, "host-a");

    s.cancel_pending_device();
    assert_eq!(s.host_switcher.active_host_id, LOCAL_HOST_ID, "never back to an approval that was cancelled");
}

/// An Open waits for the next tick. The Projects list can show its computer before that.
#[test]
fn cancelling_an_approval_calls_off_an_open_of_that_computer_only() {
    for (asked, shown) in [("host-b", LOCAL_HOST_ID), ("host-a", "host-a")] {
        let mut s = with_host_b_live();
        s.troupe_connect_switch_to_host(asked);
        s.switch_host("host-b");

        s.cancel_pending_device();
        s.tick_parked(1.0);

        assert_eq!(s.host_switcher.active_host_id, shown);
    }
}

/// The press on Sign out comes between an Open and the tick that shows its computer.
#[test]
fn signing_out_calls_off_an_open_that_waits_for_the_next_tick() {
    let mut s = with_host_b_live();
    s.troupe_connect_switch_to_host("host-b");

    s.troupe_connect_sign_out();
    s.tick_parked(1.0);

    assert_eq!(s.host_switcher.active_host_id, LOCAL_HOST_ID);
}

/// Settings, where Open is, shows This computer over the computer it was opened on.
#[test]
fn cancelling_an_approval_asked_for_in_settings_goes_back_to_the_computer_behind_it() {
    for (opened, back) in [("host-b", "host-a"), ("host-a", LOCAL_HOST_ID)] {
        let mut s = with_host_b_live();
        s.connect_parked("host-a");
        s.switch_host("host-a");
        s.open_settings(None);
        assert_eq!(s.host_switcher.active_host_id, LOCAL_HOST_ID);
        open(&mut s, opened);
        assert_eq!(s.host_switcher.active_host_id, opened);

        s.cancel_pending_device();

        assert_eq!(s.host_switcher.active_host_id, back);
    }
}

#[test]
fn a_parked_host_starts_with_the_windows_notification_preference() {
    let mut s = shown(LOCAL_HOST_ID);
    s.waker = Some(std::sync::Arc::new(|| {}));
    s.host_switcher.now_override = Some(NOW);
    let memory = std::sync::Arc::new(crate::push_tests::MemoryStore::default());
    crate::push_storage::save_hide_content_for_host(memory.as_ref(), None, false).unwrap();
    s.push.store = memory;
    save_host_at(&mut s, "host-b", REFUSED);

    s.connect_saved_hosts();

    assert!(!s.fleet.parked["host-b"].push.hide_content);
}


#[test]
fn a_parked_host_shown_again_takes_the_notification_preference_changed_meanwhile() {
    let mut s = shown(LOCAL_HOST_ID);
    s.waker = Some(std::sync::Arc::new(|| {}));
    s.host_switcher.now_override = Some(NOW);
    let memory = std::sync::Arc::new(crate::push_tests::MemoryStore::default());
    crate::push_storage::save_hide_content_for_host(memory.as_ref(), None, false).unwrap();
    s.push.store = memory.clone();
    save_host_at(&mut s, "host-b", REFUSED);
    s.connect_saved_hosts();

    // Hiding turned on while This computer is shown.
    crate::push_storage::save_hide_content_for_host(memory.as_ref(), None, true).unwrap();
    assert!(s.focus_parked("host-b"));

    assert!(s.push.hide_content);
}

#[test]
fn a_parked_computer_is_offline_once_its_link_gives_up_or_retries_before_loading() {
    use client::link::Status;
    let mut b = loaded();
    let offline = |b: &State| crate::fleet::parked_offline(b);

    b.session.status = Status::Connecting;
    assert!(!offline(&b), "a first attempt is not offline yet");
    b.session.status = Status::Reconnecting { tries: 2, delay_s: 1.0 };
    assert!(!offline(&b), "a link that dropped after loading keeps its projects");
    b.host_switcher.offline_reconnecting = true;
    assert!(offline(&b), "retrying after Reconnect stays offline until it is live");
    b.session.status = Status::Connecting;
    assert!(offline(&b), "so does the attempt Reconnect starts");
    b.session.status = Status::Reconnecting { tries: 2, delay_s: 1.0 };
    b.host_switcher.offline_reconnecting = false;
    b.session.projects.store.is_loaded = false;
    assert!(offline(&b), "retrying with nothing loaded");
    for status in [Status::HostOffline, Status::Stopped, Status::Halted { code: "x".into(), message: "x".into() }] {
        b.session.status = status;
        assert!(offline(&b));
    }
}

#[test]
fn an_offline_computers_fold_is_kept_apart_from_its_live_fold() {
    use client::link::Status;
    let mut s = shown(LOCAL_HOST_ID);
    let mut b = loaded();
    b.session.status = Status::HostOffline;
    s.fleet.parked.insert("host-b".into(), Box::new(b));
    assert!(s.computer_folded("host-b"), "offline folds by default");

    s.toggle_computer_fold("host-b");
    assert!(!s.computer_folded("host-b"));
    assert!(s.fleet.folded.is_empty(), "opening it offline leaves its live fold alone");

    s.fleet.parked.get_mut("host-b").unwrap().session.status = Status::Live;
    assert!(!s.computer_folded("host-b"));
    s.toggle_computer_fold("host-b");
    assert!(s.computer_folded("host-b"));

    s.drop_parked("host-b");
    assert!(s.fleet.opened.is_empty(), "a removed computer's opened section is forgotten");
}

/// This desktop with Connect id `host-self`, and its own record saved beside `host-b`.
fn desktop_with_own_record() -> State {
    let mut s = shown(LOCAL_HOST_ID);
    s.waker = Some(std::sync::Arc::new(|| {}));
    s.host_switcher.now_override = Some(NOW);
    s.host_switcher.is_desktop = true;
    save_host_at(&mut s, "host-self", REFUSED);
    save_host_at(&mut s, "host-b", REFUSED);
    s
}

fn know_own_id(s: &mut State) {
    let mut status = crate::settings_troupe_connect_tests::sample_host_status("https://connect.usetroupe.dev");
    status.host_id = "host-self".into();
    s.troupe_connect.model.host_status = Some(status);
}

#[test]
fn a_desktops_startup_health_identity_skips_its_own_saved_record() {
    let mut s = desktop_with_own_record();

    s.start_saved_hosts(Some("host-self".into()));

    assert!(s.troupe_connect.model.host_status.is_none());
    assert_eq!(s.fleet.parked.keys().collect::<Vec<_>>(), vec!["host-b"]);
    let (hosts, _) = s.host_switcher_display_hosts();
    assert_eq!(hosts.iter().map(|host| host.id.as_str()).collect::<Vec<_>>(), vec![LOCAL_HOST_ID, "host-b"]);
}

#[test]
fn a_shown_remotes_status_never_replaces_this_desktops_seeded_id() {
    let mut s = desktop_with_own_record();
    s.start_saved_hosts(Some("host-self".into()));
    s.switch_host("host-b");
    let mut status = crate::settings_troupe_connect_tests::sample_host_status("https://connect.usetroupe.dev");
    status.host_id = "host-b".into();
    s.troupe_connect.model.host_status = Some(status);

    assert_eq!(s.this_desktop_host_id().as_deref(), Some("host-self"));
}

#[test]
fn a_browser_switching_away_keeps_its_hosts_live_id_to_come_back_to() {
    let mut s = shown(LOCAL_HOST_ID);
    s.waker = Some(std::sync::Arc::new(|| {}));
    s.host_switcher.is_desktop = false;
    know_own_id(&mut s);
    s.first_run.config = Some(client::Config {
        base_url: "http://localhost".into(),
        token: None,
        device_id: "device".into(),
        client_instance_id: "client".into(),
        seed: 0,
        expected_host_id: None,
        host_local: Some(client::HostLocalCredential::new(|| None)),
        device: None,
    });

    s.troupe_connect_switch_to_host("host-b");

    assert_eq!(s.troupe_connect.orig_local_host_id.as_deref(), Some("host-self"));
}

#[test]
fn a_parked_copy_of_this_desktop_goes_once_its_own_id_is_known() {
    let mut s = desktop_with_own_record();
    s.connect_saved_hosts();
    assert!(s.fleet.parked.contains_key("host-self"), "its id is not known at startup");

    know_own_id(&mut s);
    let (changed, _) = s.tick_parked(1.0);

    assert!(changed);
    assert_eq!(s.fleet.parked.keys().collect::<Vec<_>>(), vec!["host-b"]);
}

/// This computer shown, with `host-b` saved at the refused route as of now: the parked state
/// reads routes by the real clock once shown.
fn light_window(light: bool) -> State {
    let mut s = shown(LOCAL_HOST_ID);
    s.waker = Some(std::sync::Arc::new(|| {}));
    let host = AuthHost { id: "host-b".into(), display_name: "host-b".into(), public_spki: "spki-host-b".into(), generation: 1 };
    let route = Route { url: REFUSED.into(), kind: RouteKind::Tunnel, source: RouteSource::Advertised };
    s.remote_hosts.upsert_host(&host, &[route], crate::ids::now_ms() as u64).unwrap();
    s.push.store = std::sync::Arc::new(crate::push_tests::MemoryStore::default());
    s.set_background_sync(light);
    s
}

#[test]
fn light_sync_connects_a_saved_host_without_its_terminals() {
    let mut s = light_window(true);

    s.connect_saved_hosts();

    let b = &s.fleet.parked["host-b"];
    assert!(b.session.host.is_some(), "its main link starts");
    assert!(b.session.terms.host.is_none(), "its terminal link waits");
}

#[test]
fn full_sync_connects_a_saved_hosts_terminals_too() {
    let mut s = light_window(false);

    s.connect_saved_hosts();

    assert!(s.fleet.parked["host-b"].session.terms.host.is_some());
}

#[test]
fn a_host_connected_under_light_sync_starts_its_terminals_when_shown() {
    let mut s = light_window(true);
    s.connect_saved_hosts();

    assert!(s.focus_parked("host-b"));

    assert_eq!(s.host_switcher.active_host_id, "host-b");
    assert!(s.session.terms.host.is_some());
}

#[test]
fn switching_to_full_sync_starts_the_terminals_light_left_out() {
    let mut s = light_window(true);
    s.connect_saved_hosts();

    s.set_background_sync(false);

    assert!(s.fleet.parked["host-b"].session.terms.host.is_some());
    assert!(s.fleet.parked["host-b"].remote_hosts.hosts().is_empty(), "the saved hosts went back to the window");
}

#[test]
fn the_background_sync_setting_is_kept_on_this_device() {
    let s = light_window(true);
    assert_eq!(s.push.store.get_item("troupe.rune.backgroundSync").as_deref(), Some("light"));

    let mut next = fresh(LOCAL_HOST_ID);
    next.push.store = s.push.store.clone();
    next.load_background_sync();
    assert!(next.fleet.light_sync);

    let mut first = fresh(LOCAL_HOST_ID);
    first.push.store = std::sync::Arc::new(crate::push_tests::MemoryStore::default());
    first.load_background_sync();
    assert!(!first.fleet.light_sync, "Full by default");
}

#[test]
fn preferences_offer_background_sync_on_the_desktop() {
    let mut rt = crate::tests::runtime_with(shown(LOCAL_HOST_ID), (1280.0, 800.0));
    rt.update_if(|s, _| {
        s.open_settings(Some("preferences"));
        true
    });
    rt.frame(0.1);
    rt.frame(0.2);

    assert!(crate::tests::present(&rt, "select-background-sync-trigger"));
}

/// The permission changed while another computer was on screen.
#[test]
fn the_notification_permission_follows_the_window() {
    let mut s = shown(LOCAL_HOST_ID);
    s.notify.permission = Some(crate::NotificationPermission::Denied);
    s.focus(fresh("host-b"));
    assert_eq!(s.notify.permission, Some(crate::NotificationPermission::Denied));
    s.notify.permission = Some(crate::NotificationPermission::Allowed);
    assert!(s.focus_parked(LOCAL_HOST_ID));
    assert_eq!(s.notify.permission, Some(crate::NotificationPermission::Allowed));
}

#[test]
fn a_desktop_switching_away_keeps_the_id_it_knew_from_the_start() {
    let mut s = desktop_with_own_record();
    s.start_saved_hosts(Some("host-self".into()));
    // The status on screen can be another computer's.
    know_own_id(&mut s);
    s.troupe_connect.model.host_status.as_mut().expect("a status").host_id = "host-b".into();
    s.first_run.config = Some(client::Config {
        base_url: "http://localhost".into(),
        token: None,
        device_id: "device".into(),
        client_instance_id: "client".into(),
        seed: 0,
        expected_host_id: None,
        host_local: Some(client::HostLocalCredential::new(|| None)),
        device: None,
    });
    s.troupe_connect_switch_to_host("host-b");
    assert_eq!(s.troupe_connect.orig_local_host_id.as_deref(), Some("host-self"));
}
