//! The live host-wide remote-writes setting (#2840).

use std::net::SocketAddr;

use super::*;
use crate::web::capabilities::{write_decision_with_policy, WriteDecision, WriteFlags};
use crate::web::host_policy::RemotePolicy;

fn remote_peer() -> SocketAddr {
    SocketAddr::from(([203, 0, 113, 1], 443))
}

fn flags(allow_remote_writes: bool) -> WriteFlags {
    WriteFlags { allow_remote_writes, shared_live_writes_denied: false }
}

#[test]
fn unset_follows_the_startup_flag() {
    reset_for_test();
    assert!(!effective(false));
    assert!(effective(true));
}

#[test]
fn turning_it_on_admits_a_remote_peer_without_a_restart() {
    reset_for_test();
    let dir = tempfile::tempdir().expect("temp dir");
    assert_eq!(
        write_decision_with_policy(remote_peer(), flags(false), RemotePolicy::Unrestricted, false),
        WriteDecision::DeniedRemotePeer
    );
    set(dir.path(), true).expect("save");
    assert_eq!(
        write_decision_with_policy(remote_peer(), flags(false), RemotePolicy::Unrestricted, false),
        WriteDecision::AdmittedByOptIn
    );
    set(dir.path(), false).expect("save");
    assert_eq!(
        write_decision_with_policy(remote_peer(), flags(true), RemotePolicy::Unrestricted, false),
        WriteDecision::DeniedRemotePeer
    );
    reset_for_test();
}

#[test]
fn administrator_view_only_still_wins() {
    reset_for_test();
    let dir = tempfile::tempdir().expect("temp dir");
    set(dir.path(), true).expect("save");
    assert_eq!(
        write_decision_with_policy(remote_peer(), flags(false), RemotePolicy::ViewOnly, false),
        WriteDecision::DeniedAdminPolicy
    );
    reset_for_test();
}

#[test]
fn the_saved_choice_is_loaded_at_the_next_start() {
    reset_for_test();
    let dir = tempfile::tempdir().expect("temp dir");
    assert_eq!(load(dir.path()), None);
    set(dir.path(), true).expect("save");
    reset_for_test();
    assert_eq!(load(dir.path()), Some(true));
    assert!(effective(false));
    reset_for_test();
}
