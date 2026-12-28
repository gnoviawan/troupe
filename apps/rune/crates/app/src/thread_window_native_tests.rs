use std::cell::Cell;

use rune::{Env, Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::keys::Dispatch;
use crate::tests::connected;

fn config() -> client::Config {
    client::Config {
        base_url: "http://localhost".into(),
        token: None,
        device_id: "device".into(),
        client_instance_id: "main-client".into(),
        seed: 7,
        expected_host_id: None,
        host_local: None,
        device: None,
    }
}

fn main_state() -> State {
    let mut s = connected();
    s.first_run.config = Some(config());
    s
}

thread_local! {
    static OPENED: Cell<usize> = const { Cell::new(0) };
}

fn opener(window: ThreadWindow) -> WindowHandle {
    OPENED.set(OPENED.get() + 1);
    rune::open_window(rune::WindowSpec::from_app(window.key, window.app))
}

#[test]
fn a_thread_window_is_a_client_of_its_own_on_the_same_server() {
    let mut s = main_state();
    s.zoom = s.zoom.zoom_in();
    let fresh = state_for(&s, "s1").expect("a state");
    assert_eq!(fresh.route, Route::ThreadWindow("s1".into()));
    let own = fresh.first_run.config.as_ref().expect("its config");
    assert_eq!(own.base_url, "http://localhost");
    assert_eq!(own.device_id, "device");
    assert_ne!(own.client_instance_id, "main-client", "two clients must not share command ids");
    assert_ne!(own.seed, 7);
    assert_eq!(fresh.zoom, s.zoom, "it opens at the zoom of the window it came from");
    assert_eq!(s.first_run.config.as_ref().map(|c| c.client_instance_id.as_str()), Some("main-client"));
}

#[test]
fn a_second_pop_out_of_one_chat_does_not_open_a_second_window() {
    OPENED.set(0);
    let s = main_state();
    assert_eq!(open_with(opener, &s, "s1"), OpenKind::Opened);
    assert_eq!(open_with(opener, &s, "s1"), OpenKind::Focused);
    assert_eq!(OPENED.get(), 1);
    assert_eq!(open_with(opener, &s, "s2"), OpenKind::Opened);
    assert_eq!(OPENED.get(), 2);

    let mut popped = state_for(&s, "s1").expect("a state");
    popped.thread_window_closed();
    assert_eq!(open_with(opener, &s, "s1"), OpenKind::Opened, "a closed window opens anew");
    assert_eq!(OPENED.get(), 3);
}

#[test]
fn only_a_thread_window_in_front_counts_as_watched() {
    let s = main_state();
    let mut popped = state_for(&s, "s1").expect("a state");
    (popped.notify.focused, popped.notify.visible) = (true, true);
    let mut rt = Runtime::new(popped, |_: &State, _: &mut rune::Cx<State>| rune::el(), (400.0, 400.0), Env::default());
    rt.update(|s, tx| s.thread_window_tick(tx));
    assert_eq!(watched(&rt.state).as_deref(), Some("s1"));
    assert_eq!(watched(&on_host("another-host")), None, "the same id on another computer is another chat");
    // Focus leaves: the main window can look before this window polls again.
    rt.update(|s, tx| crate::notify::on_focus(s, false, tx));
    assert_eq!(watched(&rt.state), None);
}

#[test]
fn reload_keeps_the_chat() {
    let s = main_state();
    let popped = state_for(&s, "s1").expect("a state");
    let again = state_for(&popped, "s1").expect("a state from the thread window's own");
    assert_eq!(again.route, Route::ThreadWindow("s1".into()));
    assert_eq!(again.session.server, "http://localhost");
}

#[test]
fn shortcuts_of_the_shell_do_nothing_but_zoom_works() {
    let s = main_state();
    let popped = state_for(&s, "s1").expect("a state");
    let mut rt = Runtime::new(popped, |_: &State, _: &mut rune::Cx<State>| rune::el(), (400.0, 400.0), Env::default());
    let before = rt.state.zoom;
    rt.update(|s, tx| {
        assert_eq!(s.fire("sidebarToggle", tx), Dispatch::Handled);
        assert_eq!(s.fire("closeTab", tx), Dispatch::Handled);
        assert_eq!(s.fire("zoomIn", tx), Dispatch::Handled);
    });
    assert_eq!(rt.state.zoom, before.zoom_in());
    assert_eq!(rt.state.route, Route::ThreadWindow("s1".into()));
    assert!(super::super::closed_for_test(), "Close Tab closes the window");
    // Keys that reach the shell another way (project digits) leave the route alone too.
    rt.update(|s, tx| {
        crate::keys::on_key(s, &KeyEvent { key: Key::Command('1'), mods: Mods { cmd: true, ctrl: true, ..Mods::default() } }, tx);
    });
    assert_eq!(rt.state.route, Route::ThreadWindow("s1".into()));
}

fn on_host(host: &str) -> State {
    let mut s = main_state();
    s.host_switcher.active_host_id = host.into();
    s
}

#[test]
fn the_same_session_id_on_two_computers_is_two_windows() {
    OPENED.set(0);
    let (a, b) = (on_host("host-a"), on_host("host-b"));
    assert_eq!(open_with(opener, &a, "s1"), OpenKind::Opened);
    assert_eq!(open_with(opener, &b, "s1"), OpenKind::Opened);
    assert_eq!(open_with(opener, &a, "s1"), OpenKind::Focused);
    assert_eq!(OPENED.get(), 2);
}

#[test]
fn removing_a_computer_ends_its_windows_and_no_other() {
    let (a, b) = (on_host("host-a"), on_host("host-b"));
    open_with(opener, &a, "s1");
    open_with(opener, &b, "s1");
    let mut popped = state_for(&a, "s1").expect("a state");
    let other = state_for(&b, "s1").expect("a state");
    end_host("host-a");
    assert!(popped.thread_window_ended(), "it applies nothing more, so it writes nothing back");
    assert!(!other.thread_window_ended());
    assert!(!a.thread_window_ended(), "the main window goes on");
    popped.thread_window_closed();
    assert_eq!(open_with(opener, &a, "s1"), OpenKind::Opened, "paired again, the chat opens again");
    assert!(!popped.thread_window_ended());
}

/// The main window joined a server by a plain URL: the id stays the local one.
#[test]
fn a_server_joined_by_a_plain_url_is_not_this_computer() {
    let local = on_host(LOCAL_HOST_ID);
    let mut joined = on_host(LOCAL_HOST_ID);
    joined.first_run.config.as_mut().expect("a config").base_url = "http://192.168.1.20:8080".into();
    assert_eq!(open_with(opener, &local, "s1"), OpenKind::Opened);
    assert_eq!(open_with(opener, &joined, "s1"), OpenKind::Opened, "not this computer's window");
    let popped = state_for(&joined, "s1").expect("a state");
    assert_eq!(popped.session.server, "http://192.168.1.20:8080", "it links to the server shown");
    assert_eq!(open_with(opener, &popped, "s1"), OpenKind::Focused, "its own key is the same");
}

#[test]
fn deleting_a_chat_ends_its_window_and_no_other() {
    let s = on_host("host-a");
    open_with(opener, &s, "s1");
    open_with(opener, &s, "s2");
    let (gone, kept) = (state_for(&s, "s1").expect("a state"), state_for(&s, "s2").expect("a state"));
    end_chat(&s, "s1");
    assert!(gone.thread_window_ended());
    assert!(!kept.thread_window_ended());
    end_chat(&kept, "s2");
    assert!(!kept.thread_window_ended(), "a delete made in the window itself leaves it open");
}
