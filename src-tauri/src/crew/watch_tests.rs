#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A Crew change reaches every `crew` watcher as one delta with the view.

use serde_json::json;

use super::*;
use crate::web::ws::{outbound_channel, Outbound};

fn member(id: &str) -> CrewMember {
    serde_json::from_value(json!({
        "id": id,
        "name": "Ana",
        "brain": { "agentId": "claude-acp" },
    }))
    .expect("a member with only the required fields parses")
}

#[tokio::test]
async fn a_change_is_broadcast_to_every_crew_watcher() {
    let dir = tempfile::tempdir().unwrap();
    let relay = Arc::new(WsRelaySink::new());
    let store = CrewStore::open(dir.path());
    attach_watch(&store, Arc::clone(&relay));
    let (first, mut first_rx) = outbound_channel(16, 15);
    let (second, mut second_rx) = outbound_channel(16, 15);
    for out in [&first, &second] {
        relay
            .watches()
            .subscribe(WatchKind::Crew, "", out, || view_value(&store.view()))
            .expect("subscribe");
    }

    store
        .upsert_member(member("ana"), Some("Role".to_string()))
        .unwrap();

    for rx in [&mut first_rx, &mut second_rx] {
        let Ok(Outbound::Watch(state)) = rx.try_recv() else {
            panic!("the state frame comes first");
        };
        assert_eq!(state.state_value().unwrap()["members"], json!([]));
        let Ok(Outbound::Watch(delta)) = rx.try_recv() else {
            panic!("one delta per change");
        };
        let delta = delta.delta_value().unwrap();
        assert_eq!(delta["members"][0]["id"], "ana");
        assert_eq!(delta["members"][0]["initiative"], "suggest");
        assert_eq!(delta["members"][0]["notify"], "all");
        assert_eq!(delta["roles"]["ana"], "Role");
        assert_eq!(delta["version"], crate::crew::model::CREW_SCHEMA_VERSION);
        assert!(rx.try_recv().is_err(), "exactly one delta");
    }
}

#[test]
fn the_crew_watch_is_host_wide() {
    assert_eq!(WatchKind::parse("crew"), Some(WatchKind::Crew));
    assert_eq!(WatchKind::Crew.as_str(), "crew");
    assert!(WatchKind::Crew.accepts_scope(""));
    assert!(!WatchKind::Crew.accepts_scope("x"));
    assert!(WatchKind::Crew.accepts_scope("remembered"));
    assert!(WatchKind::Crew.accepts_scope("made"));
    assert!(WatchKind::Crew.accepts_scope("skills"));
    assert!(WatchKind::Crew.accepts_scope("groups"));
    assert!(WatchKind::Crew.accepts_scope("group:launch-2"));
    for scope in ["group:", "group:Not a slug", "group", "groups:launch"] {
        assert!(!WatchKind::Crew.accepts_scope(scope), "{scope}");
    }
}
