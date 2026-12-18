//! Remote access → Your computers (build contract 2026-12-18): this computer first and once with
//! Rename in its `…` menu, the others online then offline with why, the signed-out line, and
//! + Add a computer opening the shared steps in a dialog.

use model::connect::FleetHostRecord;
use model::remote_access::anchor;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::json;

use crate::State;
use crate::settings_remote_access::ADD_COMPUTER;
use crate::settings_remote_access_tests::{named, page, redraw, shows, signed_in, text_of, top};
use crate::settings_troupe_connect::ConnectFetch;
use crate::tests::{present, tap};

const NOW_MS: u64 = 1_700_000_000_000;

fn host(id: &str, name: &str, online: bool) -> FleetHostRecord {
    FleetHostRecord {
        host_id: id.into(),
        display_name: name.into(),
        public_spki: "spki".into(),
        e2ee_only: false,
        online,
        relay_connected: online,
        last_seen_at_ms: 0,
        managed_hostname: None,
        routes: vec![],
        repos: vec![],
    }
}

fn key(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rt.frame(0.016);
    rt.frame(0.032);
}

fn fleet(s: &mut State) {
    signed_in(s);
    named(s, true, true);
    s.device_trust.now_ms_override = Some(NOW_MS);
    let this = s.troupe_connect.model.host_status.as_ref().unwrap().host_id.clone();
    let mut office = host("zz-off", "build-box", false);
    office.last_seen_at_ms = NOW_MS - 9 * 60_000;
    let mut home = host(&this, "HOME", true);
    home.repos = vec!["acme/web".into(), "acme/api".into()];
    s.troupe_connect.model.fleet_hosts = vec![office, host("b", "studio-mac", true), host("a-off", "attic", false), home];
}

#[test]
fn this_computer_comes_first_and_once_then_online_then_offline() {
    let rt = page(fleet);
    let this = rt.state.troupe_connect.model.host_status.as_ref().unwrap().host_id.clone();
    assert!(!present(&rt, &format!("remote-access-computer-{this}")), "no second row for this computer");
    assert!(present(&rt, "remote-access-this-computer-tag"));
    assert_eq!(text_of(&rt, "remote-access-this-computer-status").as_deref(), Some("Online · 2 projects"));
    let order = [anchor::NAME, "remote-access-computer-b", "remote-access-computer-a-off", "remote-access-computer-zz-off", "remote-access-add-computer-row"];
    for pair in order.windows(2) {
        assert!(top(&rt, pair[0]) < top(&rt, pair[1]), "{} above {}", pair[0], pair[1]);
    }
    assert!(present(&rt, "remote-access-computer-open-b"));
    assert!(!present(&rt, "remote-access-computer-open-zz-off"), "no Open on an offline computer");
    assert_eq!(
        text_of(&rt, "remote-access-computer-status-zz-off").as_deref(),
        Some("Offline · Troupe isn't running there · Last seen 9m ago")
    );
    assert_eq!(text_of(&rt, "remote-access-computer-status-a-off").as_deref(), Some("Offline · Troupe isn't running there"));
    assert!(shows(&rt, "4 of 3"));
    assert!(!shows(&rt, "Only this computer so far."), "the old empty line is gone");
}

#[test]
fn signed_out_this_computer_shows_with_the_sign_in_line() {
    let rt = page(|s| named(s, false, false));
    assert!(present(&rt, anchor::NAME));
    assert!(shows(&rt, "HOME"));
    assert_eq!(text_of(&rt, "remote-access-this-computer-status").as_deref(), Some("Not set up"));
    assert!(shows(&rt, "Sign in during setup and your other computers appear here."));
    assert!(present(&rt, "remote-access-add-computer-button"));
}

#[test]
fn rename_from_the_menu_saves_on_enter_and_escape_cancels() {
    let mut rt = page(fleet);
    tap(&mut rt, "remote-access-this-computer-more");
    tap(&mut rt, "remote-access-this-computer-menu-item0");
    assert!(rt.state.remote_access.renaming);
    assert_eq!(rt.state.troupe_connect.name_edit.text, "HOME", "the input holds the name");
    assert!(present(&rt, "remote-access-name-input"));
    let save = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("remote-access-save-name")).unwrap();
    assert!(save.disabled, "Save waits for a change");

    // Escape cancels and puts the saved name back.
    tap(&mut rt, "remote-access-name-input");
    key(&mut rt, Key::Text("-2".into()));
    key(&mut rt, Key::Escape);
    assert!(!rt.state.remote_access.renaming);
    assert_eq!(rt.state.troupe_connect.name_edit.text, "HOME");
    assert!(!present(&rt, "remote-access-name-input"));

    // Enter saves through the host's settings.
    tap(&mut rt, "remote-access-this-computer-more");
    tap(&mut rt, "remote-access-this-computer-menu-item0");
    rt.state.troupe_connect.name_edit = rune::TextEdit::new("studio");
    redraw(&mut rt);
    tap(&mut rt, "remote-access-name-input");
    key(&mut rt, Key::Enter);
    let (tag, req) = rt.state.troupe_connect.sent.last().unwrap();
    assert_eq!(*tag, ConnectFetch::SaveHostSettings);
    assert_eq!(req.body, Some(json!({ "displayName": "studio" })));
    assert!(!rt.state.remote_access.renaming);
}

#[test]
fn the_menu_disconnects_this_computer_only_while_it_is_linked() {
    let mut rt = page(fleet);
    tap(&mut rt, "remote-access-this-computer-more");
    assert!(shows(&rt, "Rename") && shows(&rt, "Disconnect from my account"));
    rt.state.troupe_connect.sent.clear();
    tap(&mut rt, "remote-access-this-computer-menu-item1");
    let sent: Vec<_> = rt.state.troupe_connect.sent.iter().map(|(tag, req)| (tag.clone(), req.path.clone())).collect();
    assert_eq!(sent, vec![(ConnectFetch::UnlinkHost, "/connect/unlink".to_owned())]);

    let mut rt = page(|s| named(s, false, false));
    tap(&mut rt, "remote-access-this-computer-more");
    assert!(shows(&rt, "Rename"));
    assert!(!shows(&rt, "Disconnect from my account"));
}

#[test]
fn add_a_computer_opens_the_shared_steps_and_closes_them() {
    let mut rt = page(fleet);
    tap(&mut rt, "remote-access-add-computer-button");
    assert!(rt.state.overlays.is_open(ADD_COMPUTER));
    assert!(rt.state.add_computer.showing, "the steps watch the account while open");
    assert!(shows(&rt, "Add a computer"));
    assert!(shows(&rt, "Open it from here like HOME."));
    assert_eq!(text_of(&rt, "remote-access-add-computer-spots").as_deref(), Some("Free plan: 0 of 3 spots left."));
    assert!(present(&rt, "add-computer-tabs"));
    assert!(present(&rt, "add-computer-panel-screen"));
    assert!(shows(&rt, "Watching @gnoviawan for a new computer…"));

    tap(&mut rt, "remote-access-add-computer-close");
    assert!(!rt.state.overlays.is_open(ADD_COMPUTER));
    assert!(!rt.state.add_computer.showing);

    // Escape closes it too, and so does leaving the page.
    tap(&mut rt, "remote-access-add-computer-button");
    key(&mut rt, Key::Escape);
    rt.update_if(|s, tx| {
        let now = s.now;
        s.remote_access_tick(now, tx);
        true
    });
    assert!(!rt.state.overlays.is_open(ADD_COMPUTER));
    assert!(!rt.state.add_computer.showing);

    tap(&mut rt, "remote-access-add-computer-button");
    rt.update_if(|s, _| {
        s.close_settings();
        true
    });
    assert!(!rt.state.add_computer.showing);
}

fn focused(rt: &mut Runtime<State>) -> Option<String> {
    let mut out = None;
    rt.update(|_, tx| out = tx.focused().map(str::to_owned));
    out
}

#[test]
fn closing_add_a_computer_puts_focus_back_on_its_button() {
    let mut rt = page(fleet);
    for close in ["escape", "remote-access-add-computer-close"] {
        rt.update(|_, tx| tx.focus("remote-access-add-computer-button", true));
        redraw(&mut rt);
        key(&mut rt, Key::Text(" ".into()));
        assert!(rt.state.overlays.is_open(ADD_COMPUTER), "{close}");
        if close == "escape" {
            key(&mut rt, Key::Escape);
        } else {
            tap(&mut rt, close);
        }
        redraw(&mut rt);
        rt.update_if(|s, tx| {
            let now = s.now;
            s.remote_access_tick(now, tx);
            true
        });
        redraw(&mut rt);
        assert!(!rt.state.overlays.is_open(ADD_COMPUTER), "{close}");
        assert_eq!(focused(&mut rt).as_deref(), Some("remote-access-add-computer-button"), "{close}");
    }
}

#[test]
fn signed_out_add_a_computer_has_no_spots_line() {
    let mut rt = page(|s| named(s, false, false));
    tap(&mut rt, "remote-access-add-computer-button");
    assert!(!present(&rt, "remote-access-add-computer-spots"));
    assert!(shows(&rt, "Sign in during setup and your other computers appear here."));
}
