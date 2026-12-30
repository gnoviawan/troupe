//! `host_is_local`: the one question desktop-native features ask before handing the server a
//! path on this machine.

use model::remote_cache::LOCAL_HOST_ID;

use crate::State;
use crate::tests::loaded;

fn local_supervised() -> State {
    let mut s = loaded();
    s.host_switcher.active_host_id = LOCAL_HOST_ID.to_owned();
    s.host_switcher.is_local_supervised = true;
    s
}

#[test]
fn the_local_supervised_server_is_local() {
    assert!(local_supervised().host_is_local());
}

#[test]
fn a_window_that_did_not_launch_its_own_server_is_not_local() {
    let mut s = loaded();
    s.host_switcher.active_host_id = LOCAL_HOST_ID.to_owned();
    s.host_switcher.is_local_supervised = false;
    assert!(!s.host_is_local(), "an attached or remote server may be on another machine");
}

#[test]
fn a_remote_active_host_is_not_local_even_with_a_stale_supervised_flag() {
    let mut s = local_supervised();
    s.host_switcher.active_host_id = "host-remote".to_owned();
    assert!(!s.host_is_local());
}

#[test]
fn switching_hosts_moves_the_answer_with_the_active_host() {
    let mut s = local_supervised();
    let wake: rune::Waker = std::sync::Arc::new(|| {});
    crate::reload_for_host(&mut s, wake.clone(), "host-remote".to_owned(), false, None);
    assert!(!s.host_is_local(), "after a switch to a remote host");
    crate::reload_for_host(&mut s, wake, LOCAL_HOST_ID.to_owned(), true, None);
    assert!(s.host_is_local(), "and back to the local server");
}
