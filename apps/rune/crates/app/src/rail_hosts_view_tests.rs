use client::link::Status;
use model::remote_cache::{CachedChatMessage, CachedMessageRole, LOCAL_HOST_ID, OfflineCachedChat};

use crate::State;
use crate::rail_hosts_view::status_words;
use crate::tests::{loaded, present, runtime_with, tap};

const SIZE: (f32, f32) = (1280.0, 800.0);

/// This computer shown, with `host-b` parked and showing the same three projects.
fn two_computers() -> State {
    let mut s = loaded();
    s.host_switcher.active_host_id = LOCAL_HOST_ID.to_owned();
    s.waker = Some(std::sync::Arc::new(|| {}));
    let mut b = loaded();
    b.host_switcher.active_host_id = "host-b".to_owned();
    s.fleet.parked.insert("host-b".into(), Box::new(b));
    s
}

fn y_of(rt: &rune::Runtime<State>, key: &str) -> f32 {
    rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}")).1
}

#[test]
fn one_computer_keeps_the_plain_projects_list() {
    let mut s = loaded();
    s.host_switcher.active_host_id = LOCAL_HOST_ID.to_owned();
    let rt = runtime_with(s, SIZE);

    assert!(present(&rt, "project-item-p-a"));
    assert!(!present(&rt, &format!("rail-computer-{LOCAL_HOST_ID}")));
}

#[test]
fn each_computer_gets_a_section_this_computer_first() {
    let rt = runtime_with(two_computers(), SIZE);

    let local = y_of(&rt, &format!("rail-computer-{LOCAL_HOST_ID}"));
    let local_row = y_of(&rt, "project-item-p-a");
    let b = y_of(&rt, "rail-computer-host-b");
    let b_row = y_of(&rt, "computer-host-b-project-p-a");
    assert!(local < local_row && local_row < b && b < b_row, "{local} {local_row} {b} {b_row}");
}

#[test]
fn pressing_a_parked_computers_project_shows_that_computer_with_it_open() {
    let mut rt = runtime_with(two_computers(), SIZE);

    tap(&mut rt, "computer-host-b-project-p-b");

    assert_eq!(rt.state.host_switcher.active_host_id, "host-b");
    assert_eq!(rt.state.active_project().map(|p| p.id.as_str()), Some("p-b"));
    assert!(rt.state.fleet.parked.contains_key(LOCAL_HOST_ID));
    assert!(present(&rt, &format!("computer-{LOCAL_HOST_ID}-project-p-a")), "This computer is now the parked one");
}

#[test]
fn a_computers_header_folds_its_projects() {
    let mut rt = runtime_with(two_computers(), SIZE);
    assert!(present(&rt, "computer-host-b-project-p-a"));

    tap(&mut rt, "rail-computer-host-b");

    assert!(!present(&rt, "computer-host-b-project-p-a"));
    assert!(present(&rt, "project-item-p-a"), "the other computer stays open");
}

#[test]
fn a_computer_that_is_not_live_says_so() {
    let mut s = loaded();
    for (status, words) in [(Status::Live, None), (Status::Connecting, Some("connecting")), (Status::HostOffline, Some("offline"))] {
        s.session.status = status;
        assert_eq!(status_words(&s), words);
    }
}

/// Not a check: renders the rail with three computers (one offline) to
/// `rail-computers.png` in the temp dir, for a look against the mockup.
/// `cargo test -p troupe-app rail_with_three_computers_png -- --ignored`
#[test]
#[ignore]
fn rail_with_three_computers_png() {
    let mut s = two_computers();
    let host = troupe_protocol::ws::AuthHost { id: "host-b".into(), display_name: "Studio Mac".into(), public_spki: "k".into(), generation: 1 };
    let route = troupe_protocol::ws::Route { url: "https://b.example".into(), kind: troupe_protocol::ws::RouteKind::Tunnel, source: troupe_protocol::ws::RouteSource::Advertised };
    s.remote_hosts.upsert_host(&host, &[route], 1).unwrap();
    let mut c = loaded();
    c.host_switcher.active_host_id = "host-c".into();
    c.session.status = Status::HostOffline;
    s.fleet.parked.insert("host-c".into(), Box::new(c));
    let mut rt = runtime_with(s, SIZE);
    rt.frame(0.5);
    let px = rt.capture_subtree_pixels("shell-rail").unwrap();
    let (w, h) = px.size();
    let path = std::env::temp_dir().join("rail-computers.png");
    image::save_buffer(&path, &px.rgba(), w, h, image::ColorType::Rgba8).unwrap();
    println!("{}", path.display());
}

fn commit(rt: &mut rune::Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update_if(|s, _| {
        f(s);
        true
    });
    rt.frame(0.1);
    rt.frame(0.2);
}

fn label(rt: &rune::Runtime<State>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)?.label
}

#[test]
fn a_parked_computers_status_and_projects_show_on_the_cached_rail() {
    let mut rt = runtime_with(two_computers(), SIZE);
    assert_eq!(label(&rt, "rail-computer-host-b").as_deref(), Some("host-b"));

    // Reconnecting after its projects loaded, so its rows stay.
    commit(&mut rt, |s| {
        s.fleet.parked.get_mut("host-b").unwrap().session.status = Status::Reconnecting { tries: 1, delay_s: 1.0 };
    });
    assert_eq!(label(&rt, "rail-computer-host-b").as_deref(), Some("host-b, reconnecting"));

    commit(&mut rt, |s| {
        let b = s.fleet.parked.get_mut("host-b").unwrap();
        b.session.projects.store.projects.retain(|p| p.id != "p-c");
    });
    assert!(!present(&rt, "computer-host-b-project-p-c"));
    assert!(present(&rt, "project-item-p-c"), "the shown computer keeps its own");

    let stale: Vec<String> =
        rune::memo::region_warnings().into_iter().filter(|w| w.contains("\"rail-lists\"")).collect();
    assert!(stale.is_empty(), "{stale:?}");
}

fn saved_chat(id: &str, title: &str, updated_at: u64) -> OfflineCachedChat {
    OfflineCachedChat {
        chat_id: id.into(),
        title: title.into(),
        updated_at: Some(updated_at),
        preview: String::new(),
        messages: vec![CachedChatMessage { role: CachedMessageRole::User, content: format!("{title}?") }],
    }
}

/// `two_computers` with `host-b` offline and two of its chats saved on this device.
fn host_b_offline() -> State {
    let mut s = two_computers();
    s.fleet.parked.get_mut("host-b").unwrap().session.status = Status::HostOffline;
    s.offline_chats.upsert("host-b", saved_chat("c-old", "Old plan", 1));
    s.offline_chats.upsert("host-b", saved_chat("c-new", "New plan", 2));
    s
}

#[test]
fn an_offline_computer_folds_and_opens_on_its_saved_chats() {
    let mut rt = runtime_with(host_b_offline(), SIZE);
    assert_eq!(label(&rt, "rail-computer-host-b").as_deref(), Some("host-b, offline"));
    assert!(!present(&rt, "computer-host-b-saved-c-new"), "folded until opened");
    assert!(!present(&rt, "computer-host-b-project-p-a"));

    tap(&mut rt, "rail-computer-host-b");

    let new = y_of(&rt, "computer-host-b-saved-c-new");
    let old = y_of(&rt, "computer-host-b-saved-c-old");
    assert!(y_of(&rt, "computer-host-b-reconnect") < new && new < old, "Reconnect, then newest first");
    assert!(!present(&rt, "computer-host-b-project-p-a"), "no projects from the last load");
    assert!(present(&rt, "project-item-p-a"), "the shown computer keeps its rows");
}

#[test]
fn an_offline_computer_without_saved_chats_says_so() {
    let mut s = two_computers();
    s.fleet.parked.get_mut("host-b").unwrap().session.status = Status::Halted { code: "gone".into(), message: "Gone".into() };
    let mut rt = runtime_with(s, SIZE);

    tap(&mut rt, "rail-computer-host-b");

    assert!(present(&rt, "computer-host-b-no-saved"));
    assert!(present(&rt, "computer-host-b-reconnect"));
}

/// A retry has nothing to sign in with, so it would halt again at once.
#[test]
fn a_computer_this_device_has_no_key_for_offers_to_pair_again() {
    let mut s = two_computers();
    s.fleet.parked.get_mut("host-b").unwrap().session.status =
        Status::Halted { code: "AUTH_UNKNOWN_CREDENTIAL".into(), message: "no key".into() };
    let mut rt = runtime_with(s, SIZE);
    assert_eq!(label(&rt, "rail-computer-host-b").as_deref(), Some("host-b, needs you"));

    tap(&mut rt, "rail-computer-host-b");
    assert_eq!(label(&rt, "computer-host-b-reconnect").as_deref(), Some("Pair again"));
    tap(&mut rt, "computer-host-b-reconnect");

    let link = format!("{}-dialog", crate::remote_access_popover::ADD_COMPUTER);
    assert!(present(&rt, &link), "a computer off the account asks for its pairing link");
}

#[test]
fn pressing_reconnect_retries_the_parked_computer_and_keeps_this_one_shown() {
    let mut s = host_b_offline();
    let host = troupe_protocol::ws::AuthHost { id: "host-b".into(), display_name: "host-b".into(), public_spki: "k".into(), generation: 1 };
    let route = troupe_protocol::ws::Route { url: "https://b.example".into(), kind: troupe_protocol::ws::RouteKind::Tunnel, source: troupe_protocol::ws::RouteSource::Advertised };
    s.remote_hosts.upsert_host(&host, &[route], crate::ids::now_ms() as u64).unwrap();
    let mut rt = runtime_with(s, SIZE);
    tap(&mut rt, "rail-computer-host-b");

    tap(&mut rt, "computer-host-b-reconnect");

    let b = &rt.state.fleet.parked["host-b"];
    assert_eq!(b.host_switcher.reconnect_requests, vec!["host-b".to_owned()]);
    assert!(matches!(b.session.status, Status::Reconnecting { .. }));
    assert_eq!(rt.state.host_switcher.active_host_id, LOCAL_HOST_ID);
    rt.frame(0.3);
    assert_eq!(label(&rt, "computer-host-b-reconnect").as_deref(), Some("Reconnecting…"));
}

#[test]
fn a_saved_chat_opens_read_only_and_closes() {
    let mut rt = runtime_with(host_b_offline(), SIZE);
    tap(&mut rt, "rail-computer-host-b");

    tap(&mut rt, "computer-host-b-saved-c-old");

    assert_eq!(reading(&rt), Some(("host-b", "c-old")));
    assert!(present(&rt, "saved-chat-dialog"));
    assert!(present(&rt, "offline-msg-0"));
    assert_eq!(rt.state.host_switcher.active_host_id, LOCAL_HOST_ID, "reading does not show the computer");

    tap(&mut rt, "saved-chat-close");

    assert_eq!(reading(&rt), None);
    assert!(!present(&rt, "saved-chat-dialog"));
}

#[test]
fn a_saved_chat_from_a_computer_that_is_removed_closes() {
    let mut rt = runtime_with(host_b_offline(), SIZE);
    tap(&mut rt, "rail-computer-host-b");
    tap(&mut rt, "computer-host-b-saved-c-new");

    rt.update_if(|s, _| {
        s.drop_parked("host-b");
        true
    });
    rt.frame(0.5);

    assert_eq!(reading(&rt), None);
    assert!(!present(&rt, "saved-chat-dialog"));
}

#[test]
fn a_computer_back_online_lists_its_projects_again_on_the_cached_rail() {
    let mut rt = runtime_with(host_b_offline(), SIZE);
    tap(&mut rt, "rail-computer-host-b");
    assert!(present(&rt, "computer-host-b-saved-c-new"));

    commit(&mut rt, |s| {
        s.offline_chats.upsert("host-b", saved_chat("c-newest", "Newest plan", 3));
    });
    assert!(present(&rt, "computer-host-b-saved-c-newest"), "a chat saved meanwhile shows");

    commit(&mut rt, |s| s.fleet.parked.get_mut("host-b").unwrap().session.status = Status::Live);
    assert!(present(&rt, "computer-host-b-project-p-a"), "live, its section is open by its own fold");
    assert!(!present(&rt, "computer-host-b-saved-c-new"));

    let stale: Vec<String> =
        rune::memo::region_warnings().into_iter().filter(|w| w.contains("\"rail-lists\"")).collect();
    assert!(stale.is_empty(), "{stale:?}");
}

fn with_group(mut s: State) -> State {
    s.session.projects.store.groups.push(model::projects::Group {
        id: "g-1".into(),
        name: "Work".into(),
        project_ids: vec!["p-a".into()],
        is_collapsed: Some(false),
        color: None,
    });
    s
}

#[test]
fn the_shown_computers_groups_sit_in_its_section_and_fold_with_it() {
    let mut rt = runtime_with(with_group(two_computers()), SIZE);
    let local = y_of(&rt, &format!("rail-computer-{LOCAL_HOST_ID}"));
    let group = y_of(&rt, "rail-group-block-g-1");
    assert!(local < group && group < y_of(&rt, "rail-computer-host-b"), "{local} {group}");
    assert!(group < y_of(&rt, "project-item-p-b"), "groups first, as on one computer");
    assert!(!present(&rt, "rail-new-group"), "no Groups section of its own");

    tap(&mut rt, &format!("rail-computer-{LOCAL_HOST_ID}"));

    assert!(!present(&rt, "rail-group-block-g-1"));
}

#[test]
fn one_computer_keeps_its_groups_section() {
    let mut s = with_group(loaded());
    s.host_switcher.active_host_id = LOCAL_HOST_ID.to_owned();
    let rt = runtime_with(s, SIZE);

    assert!(present(&rt, "rail-new-group"));
    assert!(y_of(&rt, "rail-group-block-g-1") < y_of(&rt, "project-item-p-b"));
}

fn reading(rt: &rune::Runtime<State>) -> Option<(&str, &str)> {
    rt.state.fleet.reading.as_ref().map(|read| (read.host_id.as_str(), read.chat.chat_id.as_str()))
}

#[test]
fn a_saved_chat_stays_readable_when_the_cache_evicts_it() {
    let mut rt = runtime_with(host_b_offline(), SIZE);
    tap(&mut rt, "rail-computer-host-b");
    tap(&mut rt, "computer-host-b-saved-c-old");

    rt.update_if(|s, _| s.offline_chats.delete_host("host-b"));
    rt.frame(0.5);

    assert!(present(&rt, "offline-msg-0"), "the dialog keeps the copy it opened with");
    tap(&mut rt, "saved-chat-close");
    assert!(!present(&rt, "saved-chat-dialog"));
}

#[test]
fn reconnect_without_a_current_route_says_so_and_stays_pressable() {
    let mut rt = runtime_with(host_b_offline(), SIZE);
    tap(&mut rt, "rail-computer-host-b");

    tap(&mut rt, "computer-host-b-reconnect");

    let b = &rt.state.fleet.parked["host-b"];
    assert!(b.host_switcher.reconnect_requests.is_empty(), "no retry started");
    assert_eq!(b.session.status, Status::HostOffline);
    assert!(!b.host_switcher.offline_reconnecting);
    let titles: Vec<String> = rt.state.toasts.visible().iter().map(|t| t.title.clone()).collect();
    assert_eq!(titles, vec!["Could not reconnect to host-b: none of its saved routes is current".to_owned()]);
    rt.frame(0.3);
    assert_eq!(label(&rt, "computer-host-b-reconnect").as_deref(), Some("Reconnect"));
}

#[test]
fn a_computers_name_takes_the_full_ink_under_the_pointer() {
    let mut rt = runtime_with(two_computers(), (1280.0, 800.0));
    let t = rt.state.tokens();
    let ink = |rt: &rune::Runtime<State>| {
        rt.elements().into_iter().find(|e| e.path.contains("rail-computer-host-b") && e.text.as_deref() == Some("host-b")).expect("its name").text_color
    };
    assert_eq!(ink(&rt), Some(ui::shell::row_ink(t, false)));
    let (x, y) = rt.find("rail-computer-host-b").expect("the header");
    rt.pointer_move(x, y);
    rt.frame(1.0);
    rt.frame(2.0);
    assert_eq!(ink(&rt), Some(ui::shell::row_ink(t, true)));
}
