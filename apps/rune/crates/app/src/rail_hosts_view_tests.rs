use client::link::Status;
use model::remote_cache::LOCAL_HOST_ID;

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
    assert_eq!(status_words(&Status::Live), None);
    assert_eq!(status_words(&Status::Connecting), Some("connecting"));
    assert_eq!(status_words(&Status::HostOffline), Some("offline"));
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

    commit(&mut rt, |s| s.fleet.parked.get_mut("host-b").unwrap().session.status = Status::HostOffline);
    assert_eq!(label(&rt, "rail-computer-host-b").as_deref(), Some("host-b, offline"));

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
