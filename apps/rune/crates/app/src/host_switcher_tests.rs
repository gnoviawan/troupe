use std::sync::Arc;

use client::device::{DeviceAuth, DeviceCredentialStore, MemoryDeviceStore, generate_device_key};
use client::link::Status;
use client::ws::Command;
use model::remote_cache::{
    CachedChatMessage, CachedMessageRole, LOCAL_HOST_ID, LOCAL_HOST_LABEL,
    OFFLINE_SAVED_CHATS_LABEL, OfflineCachedChat,
};
use rune::Runtime;
use troupe_protocol::ws::{AuthHost, Route, RouteKind, RouteSource, WsRequestType};

use crate::State;
use crate::add_computer::Tab;
use crate::host_switcher::{DRAWER_TRIGGER_KEY, HostReachability};
use crate::host_switcher_writes::HostWriteKind;
use crate::remote_access_popover::ADD_COMPUTER;
use crate::tests::{loaded, present, runtime_with, tap};

const NOW: u64 = 1_700_000_000_000;

fn auth_host(id: &str, name: &str, spki: &str) -> AuthHost {
    AuthHost {
        id: id.into(),
        display_name: name.into(),
        public_spki: spki.into(),
        generation: 1,
    }
}

fn tunnel_route(url: &str) -> Route {
    Route {
        url: url.into(),
        kind: RouteKind::Tunnel,
        source: RouteSource::Advertised,
    }
}

fn seeded_state(desktop: bool, active_host_id: &str) -> (State, Arc<MemoryDeviceStore>) {
    let mut s = loaded();
    s.host_switcher.is_desktop = desktop;
    s.host_switcher.active_host_id = active_host_id.to_owned();
    s.host_switcher.now_override = Some(NOW);

    s.remote_hosts
        .upsert_host(
            &auth_host("host-alpha", "Home Studio", "spki-alpha"),
            &[tunnel_route("https://alpha.example.com")],
            NOW - 120_000,
        )
        .unwrap();
    s.remote_hosts
        .upsert_host(
            &auth_host("host-beta", "Cloud Box", "spki-beta"),
            &[tunnel_route("https://beta.example.com")],
            NOW - 300_000,
        )
        .unwrap();

    let store = Arc::new(MemoryDeviceStore::new());
    let mut alpha_cred = generate_device_key().unwrap();
    alpha_cred.credential = Some("cred-alpha".into());
    alpha_cred.host_public_spki = Some("spki-alpha".into());
    let mut beta_cred = generate_device_key().unwrap();
    beta_cred.credential = Some("cred-beta".into());
    beta_cred.host_public_spki = Some("spki-beta".into());
    store.save("host-alpha", &alpha_cred);
    store.save("host-beta", &beta_cred);
    let device_auth = DeviceAuth::new(store.clone());
    assert!(device_auth.restore("host-alpha"));
    assert!(device_auth.restore("host-beta"));
    s.host_switcher.device_auth = Some(device_auth);

    s.offline_chats.upsert(
        "host-alpha",
        OfflineCachedChat {
            chat_id: "chat-1".into(),
            title: "Deploy pipeline".into(),
            updated_at: Some(NOW - 180_000),
            preview: "Done.".into(),
            messages: vec![
                CachedChatMessage {
                    role: CachedMessageRole::User,
                    content: "Ship it".into(),
                },
                CachedChatMessage {
                    role: CachedMessageRole::Assistant,
                    content: "Done.".into(),
                },
            ],
        },
    );
    s.offline_chats.upsert(
        "host-beta",
        OfflineCachedChat {
            chat_id: "chat-1".into(),
            title: "Cloud Box maintenance".into(),
            updated_at: Some(NOW - 60_000),
            preview: "Ready.".into(),
            messages: vec![CachedChatMessage {
                role: CachedMessageRole::Assistant,
                content: "Ready.".into(),
            }],
        },
    );

    (s, store)
}

/// The phone window the picker opens in: its drawer carries the picker's row. The desktop
/// strip lists the computers in the Remote popover instead (`remote_access_popover_tests`).
const PHONE: (f32, f32) = (390.0, 844.0);

/// Opens the drawer, then the picker from its row.
fn open_picker(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| {
        s.overlays.open(crate::DRAWER);
        true
    });
    rt.frame(0.016);
    rt.frame(0.5);
    tap(rt, DRAWER_TRIGGER_KEY);
    rt.frame(0.5);
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .collect()
}

fn rect_y(rt: &Runtime<State>, key: &str) -> f32 {
    rt.elements()
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
        .rect[1]
}

#[test]
fn two_hosts_render_with_active_marked_and_statuses() {
    let (s, _store) = seeded_state(false, "host-alpha");
    let mut rt = runtime_with(s, PHONE);

    open_picker(&mut rt);

    let painted = texts(&rt);
    assert!(painted.iter().any(|t| t == "Computers"));
    assert!(painted.iter().any(|t| t == "Home Studio"));
    assert!(painted.iter().any(|t| t == "Cloud Box"));
    // #2840 spec 6: the picked row is neutral, with no "Active" tag.
    assert!(!painted.iter().any(|t| t == "Active"));
    assert!(painted.iter().any(|t| t == "Online"));
    assert!(painted.iter().any(|t| t == "Last seen 5m"));
    assert!(painted.iter().any(|t| t == "Add a computer"));
    assert!(painted.iter().any(|t| t == "Remote access settings"));
    assert!(!present(&rt, "host-row-local"), "web hides desktop local row when saved hosts exist");
}

#[test]
fn desktop_shows_this_computer_first_above_saved_hosts() {
    let (s, _store) = seeded_state(true, LOCAL_HOST_ID);
    let mut rt = runtime_with(s, PHONE);

    open_picker(&mut rt);

    let painted = texts(&rt);
    assert!(painted.iter().any(|t| t == LOCAL_HOST_LABEL));
    assert!(present(&rt, "host-row-local"));
    assert!(present(&rt, "host-row-host-alpha"));
    assert!(present(&rt, "host-row-host-beta"));

    let local_y = rect_y(&rt, "host-row-local");
    let alpha_y = rect_y(&rt, "host-row-host-alpha");
    let beta_y = rect_y(&rt, "host-row-host-beta");
    // #2840 spec 6: this computer, then A–Z within the same status.
    assert!(local_y < beta_y, "This computer must render before Cloud Box");
    assert!(beta_y < alpha_y, "Cloud Box must render before Home Studio");

    let (visible, _) = rt.state.host_switcher_display_hosts();
    let names: Vec<&str> = visible.iter().map(|h| h.display_name.as_str()).collect();
    assert_eq!(names, vec!["This computer", "Cloud Box", "Home Studio"]);
}

/// #2840: this PC's own Connect record saved as a remote host is not listed a second time.
#[test]
fn desktop_lists_this_computer_once_even_when_saved_as_a_remote_host() {
    let (mut s, _store) = seeded_state(true, LOCAL_HOST_ID);
    let mut status = crate::settings_troupe_connect_tests::sample_host_status("https://connect.usetroupe.dev");
    status.host_id = "host-alpha".into();
    s.troupe_connect.model.host_status = Some(status);
    let (visible, archived) = s.host_switcher_display_hosts();
    let ids: Vec<&str> = visible.iter().chain(archived.iter()).map(|h| h.id.as_str()).collect();
    assert_eq!(ids, vec![LOCAL_HOST_ID, "host-beta"]);

    // A browser on the host serving the page lists it once, as "This window".
    s.host_switcher.is_desktop = false;
    let (visible, _) = s.host_switcher_display_hosts();
    let ids: Vec<&str> = visible.iter().map(|h| h.id.as_str()).collect();
    assert_eq!(ids, vec![LOCAL_HOST_ID, "host-beta"]);
    assert_eq!(visible[0].tag, Some(crate::host_switcher::HostTag::ThisWindow));
    // On another computer the browser keeps every saved host.
    s.host_switcher.active_host_id = "host-beta".into();
    let (visible, _) = s.host_switcher_display_hosts();
    assert!(visible.iter().any(|h| h.id == "host-alpha"));
}

#[test]
fn selecting_the_other_host_switches_exactly_once_without_killing_ptys() {
    let (mut s, _store) = seeded_state(false, "host-alpha");
    s.session.sync.sent.clear();
    let mut rt = runtime_with(s, PHONE);

    open_picker(&mut rt);
    tap(&mut rt, "host-select-host-beta");

    assert_eq!(rt.state.host_switcher.switched_hosts, vec!["host-beta"]);
    assert_eq!(rt.state.host_switcher.active_host_id, "host-beta");
    assert!(!present(&rt, "host-switcher-content"), "popover closes after switching");

    let killed_any_pty = rt.state.session.sync.sent.iter().any(|cmd| {
        matches!(
            cmd,
            Command::Call { kind: WsRequestType::CloseSession, .. }
        )
    });
    assert!(!killed_any_pty, "host switch must never kill host sessions or PTYs");
}

#[test]
fn the_offline_screen_shows_toasts() {
    let (mut s, _store) = seeded_state(false, "host-alpha");
    s.session.projects.store.is_loaded = false;
    s.session.status = Status::Stopped;
    s.toast_error("The chat launch timed out and was not started.", "");
    let rt = runtime_with(s, (1280.0, 800.0));

    assert!(present(&rt, "offline-host-screen"));
    assert!(texts(&rt).iter().any(|t| t == "The chat launch timed out and was not started."));
}

#[test]
fn offline_host_shows_literal_banner_reconnect_state_and_cached_chats() {
    let (mut s, _store) = seeded_state(false, "host-alpha");
    s.session.projects.store.is_loaded = false;
    s.session.status = Status::Stopped;
    s.host_switcher
        .host_statuses
        .insert("host-alpha".into(), HostReachability::Offline);
    let mut rt = runtime_with(s, (1280.0, 800.0));

    assert!(present(&rt, "offline-host-screen"));
    let painted = texts(&rt);
    assert!(painted.iter().any(|t| t == OFFLINE_SAVED_CHATS_LABEL));
    assert!(painted.iter().any(|t| t == "Home Studio is currently unreachable."));
    assert!(painted.iter().any(|t| t == "Deploy pipeline"));
    assert!(painted.iter().any(|t| t == "Reconnect"));

    tap(&mut rt, "offline-chat-chat-1");
    let reader = texts(&rt);
    assert!(reader.iter().any(|t| t == "Ship it"));
    assert!(reader.iter().any(|t| t == "Done."));
    assert!(reader.iter().any(|t| t == "Back"));

    tap(&mut rt, "offline-chat-back");
    assert!(texts(&rt).iter().any(|t| t == "Deploy pipeline"));

    tap(&mut rt, "offline-reconnect");
    assert_eq!(rt.state.host_switcher.reconnect_requests, vec!["host-alpha"]);
    assert!(texts(&rt).iter().any(|t| t == "Reconnecting…"));

    // Failed retry returns to Offline so the user can retry again.
    rt.update_if(|s, _| {
        s.apply(client::ws::Output::Status(Status::Stopped));
        true
    });
    rt.frame(0.016);
    assert!(!rt.state.offline_host_reconnecting());
    assert!(texts(&rt).iter().any(|t| t == "Reconnect"));

    // Native pre-hydration automatic retry also exposes the offline screen with cached chats.
    rt.update_if(|s, _| {
        s.host_switcher.offline_reconnecting = false;
        s.apply(client::ws::Output::Status(Status::Reconnecting { tries: 1, delay_s: 1.0 }));
        true
    });
    rt.frame(0.016);
    assert!(rt.state.is_offline_host_screen());
    assert!(present(&rt, "offline-host-screen"));
    assert!(texts(&rt).iter().any(|t| t == "Deploy pipeline"));

    // Opening the switcher on the offline page then becoming Live closes the offline-anchored popover.
    tap(&mut rt, crate::host_switcher::OFFLINE_TRIGGER_KEY);
    assert!(present(&rt, "host-switcher-content"));

    // Successful reconnect clears the offline reconnect latch, closes the offline-anchored
    // switcher, and reports Online even if the boot probe earlier reported NetworkError.
    rt.update_if(|s, _| {
        s.first_run.auth = model::setup::AuthGate::NetworkError;
        s.apply(client::ws::Output::Status(Status::Live));
        true
    });
    rt.frame(0.016);
    assert!(!rt.state.offline_host_reconnecting());
    assert!(!rt.state.is_offline_host_screen());
    assert!(!present(&rt, "host-switcher-content"));
    assert_eq!(
        rt.state.resolve_host_reachability("host-alpha", false),
        HostReachability::Online
    );
}

/// #2983: a computer that revoked this device's key showed "Connecting" for a day. Once the
/// link halts on the refusal, the computer reads Needs you and offers Pair again.
#[test]
fn a_revoked_key_halt_shows_needs_you_and_pair_again() {
    let (s, _store) = seeded_state(false, "host-alpha");
    let mut rt = runtime_with(s, (1280.0, 800.0));
    rt.update_if(|s, _| {
        s.apply(client::ws::Output::Status(Status::Halted {
            code: "AUTH_REVOKED".into(),
            message: "AUTH_REVOKED".into(),
        }));
        true
    });
    rt.frame(0.016);

    assert_eq!(rt.state.resolve_host_reachability("host-alpha", false), HostReachability::NeedsPairing);
    assert_eq!(HostReachability::NeedsPairing.status_label(Some(NOW - 60_000), NOW), "Needs you");
    assert_eq!(HostReachability::NeedsPairing.lamp(), model::remote_access::Lamp::Warning);
    assert!(rt.state.is_offline_host_screen(), "the workspace was loaded, but nothing works without a key");
    let painted = texts(&rt);
    assert!(
        painted.iter().any(|t| t == "Home Studio no longer accepts this device's key. Pair again to connect with a new one."),
        "{painted:?}"
    );
    assert!(painted.iter().any(|t| t == "Pair again"), "{painted:?}");

    // Not on a Connect account: reconnecting has nothing to sign with, so Add a computer asks
    // for a pairing link.
    tap(&mut rt, "offline-reconnect");
    assert!(rt.state.host_switcher.reconnect_requests.is_empty());
    assert!(present(&rt, &format!("{ADD_COMPUTER}-dialog")), "Add a computer opens over the offline screen");
    assert_eq!(rt.state.add_computer.tab, Tab::Link);
    let painted = texts(&rt);
    assert!(
        painted.iter().any(|t| t == "Someone gave you a pairing link, or a computer runs without Troupe Connect? Paste its link."),
        "{painted:?}"
    );
}

/// #2983 review: a computer with one route has no race to halt. Once a carrier dropped the
/// refused key, `/ws` halts with `DEVICE_AUTH_UNAVAILABLE`, which must still read as Pair again.
#[test]
fn a_single_route_host_with_no_key_left_needs_pairing() {
    let (s, store) = seeded_state(false, "host-alpha");
    s.host_switcher.device_auth.as_ref().unwrap().refused("host-alpha", "AUTH_REVOKED");
    assert!(store.load("host-alpha").is_none());
    let mut rt = runtime_with(s, (1280.0, 800.0));
    rt.update_if(|s, _| {
        s.apply(client::ws::Output::Status(Status::Halted {
            code: "DEVICE_AUTH_UNAVAILABLE".into(),
            message: "the device credential could not sign this challenge".into(),
        }));
        true
    });
    rt.frame(0.016);

    assert_eq!(rt.state.resolve_host_reachability("host-alpha", false), HostReachability::NeedsPairing);
    assert!(rt.state.active_host_needs_pairing());
    assert_eq!(rt.state.device_trust.gate, model::device_trust::ThisDeviceGate::None, "not the access-token screen");
    let painted = texts(&rt);
    assert!(
        painted.iter().any(|t| t == "Home Studio no longer accepts this device's key. Pair again to connect with a new one."),
        "{painted:?}"
    );
    assert!(painted.iter().any(|t| t == "Pair again"), "{painted:?}");
}

#[test]
fn device_auth_unavailable_with_a_key_still_saved_is_not_a_pairing_state() {
    let (mut s, _store) = seeded_state(false, "host-alpha");
    s.apply(client::ws::Output::Status(Status::Halted {
        code: "DEVICE_AUTH_UNAVAILABLE".into(),
        message: "the device credential could not sign this challenge".into(),
    }));
    assert_eq!(s.resolve_host_reachability("host-alpha", false), HostReachability::Offline);
    assert!(!s.active_host_needs_pairing());
}

#[test]
fn a_network_halt_is_not_a_pairing_state() {
    let (mut s, _store) = seeded_state(false, "host-alpha");
    s.session.status = Status::Halted { code: "PROTOCOL_VERSION_MISMATCH".into(), message: "old".into() };
    assert_eq!(s.resolve_host_reachability("host-alpha", false), HostReachability::Offline);
    assert!(!s.active_host_needs_pairing());
}

#[test]
fn remove_requires_confirmation_and_leaves_other_host_record_cache_and_credential_untouched() {
    let root = std::env::temp_dir().join(format!("troupe-r6-remove-{}", std::process::id()));
    let file = root.join("remote").join("client.json");
    crate::remote_hosts::store::override_file(Some(file.clone()));

    let (s, store) = seeded_state(false, "host-alpha");
    crate::remote_hosts::save(&s.remote_hosts);
    crate::remote_hosts::save_offline_chats(&s.offline_chats);
    client::device::native_file::save_credential(&file, "host-alpha", &store.load("host-alpha").unwrap());
    client::device::native_file::save_credential(&file, "host-beta", &store.load("host-beta").unwrap());

    let mut rt = runtime_with(s, PHONE);
    open_picker(&mut rt);
    tap(&mut rt, "host-remove-host-beta");

    assert!(present(&rt, "host-remove-dialog"));
    let dialog_texts = texts(&rt);
    assert!(dialog_texts.iter().any(|t| t == "Remove this host?"));
    assert!(dialog_texts.iter().any(|t| t.contains("Other hosts are not affected.")));

    tap(&mut rt, "cancel");
    assert!(!present(&rt, "host-remove-dialog"));
    assert!(rt.state.remote_hosts.get("host-beta", NOW).is_some(), "cancel leaves host intact");

    tap(&mut rt, "host-remove-host-beta");
    tap(&mut rt, "confirm");

    assert!(rt.state.remote_hosts.get("host-beta", NOW).is_none());
    assert!(rt.state.offline_chats.list_host("host-beta").is_empty());
    assert_eq!(store.load("host-beta"), None);
    assert_eq!(client::device::native_file::load_credential(&file, "host-beta"), None);

    let alpha_disk = crate::remote_hosts::load().get("host-alpha", NOW).expect("alpha record preserved on disk");
    assert_eq!(alpha_disk.display_name, "Home Studio");
    assert_eq!(rt.state.offline_chats.list_host("host-alpha").len(), 1);
    assert_eq!(rt.state.offline_chats.list_host("host-alpha")[0].title, "Deploy pipeline");
    assert_eq!(store.load("host-alpha").and_then(|r| r.credential), Some("cred-alpha".into()));
    assert_eq!(
        client::device::native_file::load_credential(&file, "host-alpha").and_then(|r| r.credential),
        Some("cred-alpha".into())
    );

    crate::remote_hosts::store::override_file(None);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn rename_validates_persists_to_disk_and_survives_reconnect() {
    let root = std::env::temp_dir().join(format!("troupe-r6-rename-{}", std::process::id()));
    let file = root.join("remote").join("client.json");
    crate::remote_hosts::store::override_file(Some(file.clone()));

    let (s, _store) = seeded_state(false, "host-alpha");
    crate::remote_hosts::save(&s.remote_hosts);
    let mut rt = runtime_with(s, PHONE);

    open_picker(&mut rt);
    tap(&mut rt, "host-rename-host-alpha");
    assert!(present(&rt, "host-rename-input"));

    rt.update_if(|s, _| {
        s.host_switcher.rename_input = rune::TextEdit::new("   ");
        true
    });
    rt.frame(0.016);
    tap(&mut rt, "host-rename-save");
    assert!(texts(&rt).iter().any(|t| t == "Enter a host name."));

    rt.update_if(|s, _| {
        s.host_switcher.rename_input = rune::TextEdit::new("Studio Rack");
        true
    });
    rt.frame(0.016);
    tap(&mut rt, "host-rename-save");

    assert_eq!(
        rt.state.remote_hosts.get("host-alpha", NOW).unwrap().display_name,
        "Studio Rack"
    );
    assert_eq!(
        crate::remote_hosts::load().get("host-alpha", NOW).unwrap().display_name,
        "Studio Rack"
    );
    assert!(texts(&rt).iter().any(|t| t == "Studio Rack"));

    rt.state.remote_authenticated(&client::ws::AuthenticatedReply {
        host: Some(auth_host("host-alpha", "Home Studio", "spki-alpha")),
        routes: Some(vec![tunnel_route("https://alpha.example.com")]),
        ..Default::default()
    });
    assert_eq!(
        rt.state.remote_hosts.get("host-alpha", NOW).unwrap().display_name,
        "Studio Rack",
        "local custom host name survives reconnect"
    );

    crate::remote_hosts::store::override_file(None);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn add_a_computer_opens_its_steps_and_archive_is_local_only() {
    let (s, _store) = seeded_state(false, "host-alpha");
    let mut rt = runtime_with(s, PHONE);

    open_picker(&mut rt);
    tap(&mut rt, "host-archive-host-beta");
    assert!(texts(&rt).iter().any(|t| t == "Archived (local only)"));
    assert!(rt.state.remote_hosts.get("host-beta", NOW).unwrap().archived);

    tap(&mut rt, "host-add-button");
    rt.frame(0.5);
    assert!(!rt.state.overlays.is_open(crate::host_switcher::KEY), "the picker closes");
    assert!(present(&rt, &format!("{ADD_COMPUTER}-dialog")), "the steps open in their sheet");
    assert_eq!(rt.state.add_computer.tab, Tab::Screen);
    let painted = texts(&rt);
    for words in ["Add a computer", "It has a screen", "It's a server", "I have a link"] {
        assert!(painted.iter().any(|t| t == words), "{words} in {painted:?}");
    }
}

#[test]
fn remove_keeps_saved_host_and_does_not_switch_when_credential_clear_fails() {
    struct FailingClearStore {
        inner: MemoryDeviceStore,
    }
    impl DeviceCredentialStore for FailingClearStore {
        fn load(&self, host_id: &str) -> Option<client::device::DeviceKeyRecord> {
            self.inner.load(host_id)
        }
        fn save(&self, host_id: &str, record: &client::device::DeviceKeyRecord) {
            self.inner.save(host_id, record);
        }
        fn clear(&self, host_id: &str) {
            self.inner.clear(host_id);
        }
        fn try_clear(&self, _host_id: &str) -> Result<(), String> {
            Err("credential store locked".into())
        }
    }

    let root = std::env::temp_dir().join(format!("troupe-r6-remove-fail-cred-{}", std::process::id()));
    let file = root.join("remote").join("client.json");
    crate::remote_hosts::store::override_file(Some(file.clone()));

    let (mut s, seed_store) = seeded_state(false, "host-alpha");
    let failing = Arc::new(FailingClearStore {
        inner: MemoryDeviceStore::new(),
    });
    failing.save("host-alpha", &seed_store.load("host-alpha").unwrap());
    failing.save("host-beta", &seed_store.load("host-beta").unwrap());
    let auth = DeviceAuth::new(failing.clone());
    assert!(auth.restore("host-alpha"));
    assert!(auth.restore("host-beta"));
    s.host_switcher.device_auth = Some(auth);

    crate::remote_hosts::save(&s.remote_hosts);
    crate::remote_hosts::save_offline_chats(&s.offline_chats);
    client::device::native_file::save_credential(&file, "host-alpha", &seed_store.load("host-alpha").unwrap());

    let mut rt = runtime_with(s, PHONE);
    open_picker(&mut rt);
    tap(&mut rt, "host-remove-host-alpha");
    tap(&mut rt, "confirm");

    // Host record stays intact on memory and disk, dialog remains open with error alert, and no switch happens.
    assert!(present(&rt, "host-remove-dialog"));
    assert!(present(&rt, "host-remove-error"));
    assert!(texts(&rt).iter().any(|t| {
        t == "Could not remove the device credential for this host. The host was kept so you can try again."
    }));
    assert!(rt.state.remote_hosts.get("host-alpha", NOW).is_some());
    assert!(crate::remote_hosts::load().get("host-alpha", NOW).is_some());
    assert!(rt.state.host_switcher.switched_hosts.is_empty());
    assert_eq!(rt.state.host_switcher.active_host_id, "host-alpha");
    assert!(
        client::device::native_file::load_credential(&file, "host-alpha").is_some(),
        "host-alpha credential remains retryable"
    );

    crate::remote_hosts::store::override_file(None);
    let _ = std::fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn remove_keeps_saved_host_and_credential_when_offline_chat_delete_fails() {
    use std::os::unix::fs::symlink;

    let root = std::env::temp_dir().join(format!("troupe-r6-remove-fail-chat-{}", std::process::id()));
    let remote_dir = root.join("remote");
    std::fs::create_dir_all(&remote_dir).unwrap();
    let file = remote_dir.join("client.json");
    let victim = root.join("victim");
    std::fs::write(&victim, b"{}").unwrap();
    symlink(&victim, remote_dir.join("offline-chats.json")).unwrap();
    crate::remote_hosts::store::override_file(Some(file.clone()));

    let (s, store) = seeded_state(false, "host-alpha");
    crate::remote_hosts::save(&s.remote_hosts);
    client::device::native_file::save_credential(&file, "host-alpha", &store.load("host-alpha").unwrap());

    let mut rt = runtime_with(s, PHONE);
    open_picker(&mut rt);
    tap(&mut rt, "host-remove-host-alpha");
    tap(&mut rt, "confirm");

    assert!(present(&rt, "host-remove-dialog"));
    assert!(texts(&rt).iter().any(|t| {
        t == "Could not remove cached chats for this host. The host was kept so you can try again."
    }));
    assert!(rt.state.remote_hosts.get("host-alpha", NOW).is_some());
    assert!(crate::remote_hosts::load().get("host-alpha", NOW).is_some());
    assert!(store.load("host-alpha").is_some(), "credential untouched when step 1 fails");
    assert!(
        client::device::native_file::load_credential(&file, "host-alpha").is_some(),
        "disk credential untouched when step 1 fails"
    );
    assert!(rt.state.host_switcher.switched_hosts.is_empty());

    crate::remote_hosts::store::override_file(None);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn remove_deletes_cache_and_credential_before_removing_saved_host_record() {
    struct OrderCheckingStore {
        inner: MemoryDeviceStore,
        file: std::path::PathBuf,
        saw_host_still_present_during_cred_clear: std::sync::atomic::AtomicBool,
    }
    impl DeviceCredentialStore for OrderCheckingStore {
        fn load(&self, host_id: &str) -> Option<client::device::DeviceKeyRecord> {
            self.inner.load(host_id)
        }
        fn save(&self, host_id: &str, record: &client::device::DeviceKeyRecord) {
            self.inner.save(host_id, record);
        }
        fn clear(&self, host_id: &str) {
            self.inner.clear(host_id);
        }
        fn try_clear(&self, host_id: &str) -> Result<(), String> {
            let disk_hosts = client::device::native_file::load_hosts(&self.file);
            if disk_hosts.get(host_id, NOW).is_some() {
                self.saw_host_still_present_during_cred_clear
                    .store(true, std::sync::atomic::Ordering::SeqCst);
            }
            self.inner.clear(host_id);
            Ok(())
        }
    }

    let root = std::env::temp_dir().join(format!("troupe-r6-remove-order-{}", std::process::id()));
    let file = root.join("remote").join("client.json");
    crate::remote_hosts::store::override_file(Some(file.clone()));

    let (mut s, seed_store) = seeded_state(false, "host-alpha");
    let checker = Arc::new(OrderCheckingStore {
        inner: MemoryDeviceStore::new(),
        file: file.clone(),
        saw_host_still_present_during_cred_clear: std::sync::atomic::AtomicBool::new(false),
    });
    checker.save("host-alpha", &seed_store.load("host-alpha").unwrap());
    let auth = DeviceAuth::new(checker.clone());
    assert!(auth.restore("host-alpha"));
    s.host_switcher.device_auth = Some(auth);

    crate::remote_hosts::save(&s.remote_hosts);
    crate::remote_hosts::save_offline_chats(&s.offline_chats);
    client::device::native_file::save_credential(&file, "host-alpha", &seed_store.load("host-alpha").unwrap());

    let mut rt = runtime_with(s, PHONE);
    open_picker(&mut rt);
    tap(&mut rt, "host-remove-host-alpha");
    tap(&mut rt, "confirm");

    assert!(
        checker
            .saw_host_still_present_during_cred_clear
            .load(std::sync::atomic::Ordering::SeqCst),
        "saved-host record must still exist on disk while device credential is being deleted"
    );
    assert!(rt.state.remote_hosts.get("host-alpha", NOW).is_none());
    assert!(crate::remote_hosts::load().get("host-alpha", NOW).is_none());
    assert_eq!(rt.state.host_switcher.switched_hosts, vec!["host-beta"]);

    crate::remote_hosts::store::override_file(None);
    let _ = std::fs::remove_dir_all(root);
}

/// The account and the state of every computer keep their own copy of the keys in memory.
#[test]
fn remove_forgets_the_key_in_every_copy() {
    let (mut s, store) = seeded_state(true, LOCAL_HOST_ID);
    let copy = || {
        let keys = DeviceAuth::new(store.clone());
        assert!(keys.restore("host-beta"));
        Some(keys)
    };
    let mut parked = loaded();
    parked.host_switcher.device_auth = copy();
    s.fleet.parked.insert("host-alpha".into(), Box::new(parked));
    s.troupe_connect.remote_device_auth = copy();
    let mut first = s.config_for_host("host-alpha").expect("alpha config");
    first.device = copy();
    s.first_run.config = Some(first);

    s.request_remove_host("host-beta");
    s.confirm_remove_host();

    let parked = &s.fleet.parked["host-alpha"].host_switcher.device_auth;
    let first = &s.first_run.config.as_ref().unwrap().device;
    for keys in [&s.host_switcher.device_auth, &s.troupe_connect.remote_device_auth, parked, first] {
        let keys = keys.as_ref().unwrap();
        assert!(!keys.can_authenticate_route("host-beta"), "Open has to ask that computer again");
        assert!(keys.can_authenticate_route("host-alpha"));
    }
}

#[test]
fn mixed_content_blocked_host_shows_secure_address_guidance_and_cached_chats() {
    let (mut s, _store) = seeded_state(false, "host-lan");
    s.remote_hosts
        .upsert_host(
            &auth_host("host-lan", "Studio LAN", "spki-lan"),
            &[Route {
                url: "http://192.168.1.40:8190".into(),
                kind: RouteKind::Lan,
                source: RouteSource::Advertised,
            }],
            NOW - 60_000,
        )
        .unwrap();
    s.offline_chats.upsert(
        "host-lan",
        OfflineCachedChat {
            chat_id: "chat-lan".into(),
            title: "LAN cached chat".into(),
            updated_at: Some(NOW - 30_000),
            preview: "Saved locally".into(),
            messages: vec![CachedChatMessage {
                role: CachedMessageRole::Assistant,
                content: "Saved locally".into(),
            }],
        },
    );
    s.session.projects.store.is_loaded = false;
    s.session.status = Status::Stopped;
    s.host_switcher.blocked_route_reason = Some(model::remote::MIXED_CONTENT_ROUTE_REASON.to_owned());

    let mut rt = runtime_with(s, (1280.0, 800.0));
    assert!(rt.state.is_offline_host_screen());
    assert!(present(&rt, "offline-host-screen"));
    let painted = texts(&rt);
    assert!(painted.iter().any(|t| t == OFFLINE_SAVED_CHATS_LABEL));
    assert!(
        painted
            .iter()
            .any(|t| t.contains(model::remote::MIXED_CONTENT_ROUTE_REASON)),
        "expected mixed-content guidance in {:?}",
        painted
    );
    assert!(painted.iter().any(|t| t == "LAN cached chat"));

    // Pressing Reconnect must not spin Reconnecting or attempt an insecure connection.
    tap(&mut rt, "offline-reconnect");
    assert!(!rt.state.offline_host_reconnecting());
    assert!(rt.state.host_switcher.reconnect_requests.is_empty());
    assert_eq!(
        rt.state.resolve_host_reachability("host-lan", false),
        HostReachability::Offline
    );
}

#[test]
fn offline_reader_labels_user_and_agent_turns() {
    let (mut s, _store) = seeded_state(false, "host-alpha");
    s.session.projects.store.is_loaded = false;
    s.session.status = Status::Stopped;
    s.host_switcher
        .host_statuses
        .insert("host-alpha".into(), HostReachability::Offline);
    let mut rt = runtime_with(s, (1280.0, 800.0));

    tap(&mut rt, "offline-chat-chat-1");
    let painted = texts(&rt);
    assert!(
        painted.iter().any(|t| t == "You"),
        "expected user label in {painted:?}"
    );
    assert!(
        painted.iter().any(|t| t == "Agent"),
        "expected agent label in {painted:?}"
    );
    assert!(
        !painted.iter().any(|t| t == "Assistant"),
        "offline reader must match React's 'Agent' label, got {painted:?}"
    );
}

#[test]
fn rename_and_archive_fail_closed_when_the_saved_host_write_fails() {
    // Unreadable client.json -> every `try_save` fails, like an IndexedDB
    // quota write failure on web. The action must surface its React error
    // string and leave the stored record untouched.
    let root = std::env::temp_dir().join(format!("troupe-v1b-write-fail-{}", std::process::id()));
    let remote_dir = root.join("remote");
    std::fs::create_dir_all(&remote_dir).unwrap();
    let file = remote_dir.join("client.json");
    std::fs::write(&file, b"not json").unwrap();
    crate::remote_hosts::store::override_file(Some(file.clone()));

    let (s, _store) = seeded_state(false, "host-alpha");
    let mut rt = runtime_with(s, PHONE);

    open_picker(&mut rt);
    tap(&mut rt, "host-archive-host-beta");
    assert_eq!(
        rt.state.host_switcher.action_error.as_deref(),
        Some("Could not update archive state for this host.")
    );
    assert!(
        !rt.state
            .remote_hosts
            .get("host-beta", NOW)
            .unwrap()
            .archived,
        "failed archive write must not adopt the flag"
    );
    assert!(
        texts(&rt)
            .iter()
            .any(|t| t == "Could not update archive state for this host.")
    );

    tap(&mut rt, "host-rename-host-alpha");
    rt.update_if(|s, _| {
        s.host_switcher.rename_input = rune::TextEdit::new("Studio Rack");
        true
    });
    rt.frame(0.016);
    tap(&mut rt, "host-rename-save");
    assert_eq!(
        rt.state.host_switcher.rename_error.as_deref(),
        Some("Could not rename this host.")
    );
    assert_eq!(
        rt.state.host_switcher.renaming_id.as_deref(),
        Some("host-alpha"),
        "failed rename keeps the input open for retry like React"
    );
    assert_eq!(
        rt.state
            .remote_hosts
            .get("host-alpha", NOW)
            .unwrap()
            .display_name,
        "Home Studio",
        "failed rename write must not adopt the new name"
    );

    crate::remote_hosts::store::override_file(None);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn remove_deletes_chat_payload_dir_and_push_prefs_before_the_saved_host_record() {
    let root = std::env::temp_dir().join(format!("troupe-v1b-remove-cache-{}", std::process::id()));
    let file = root.join("remote").join("client.json");
    crate::remote_hosts::store::override_file(Some(file.clone()));
    let cache_root = root.join("chat-cache");

    let (mut s, store) = seeded_state(false, "host-alpha");
    s.push.chat_cache = Arc::new(crate::offline_chat_cache::NativeChatCacheStore::for_dir(
        cache_root.clone(),
    ));
    let memory = Arc::new(crate::push_tests::MemoryStore::default());
    s.push.store = memory.clone();

    // Seed push prefs for both hosts plus payload files for the removal target.
    for host_id in ["host-alpha", "host-beta"] {
        crate::push_storage::write_subscription(
            &*memory,
            &crate::push_storage::StoredPushSubscription {
                host_id: host_id.into(),
                id: format!("sub-{host_id}"),
                endpoint: format!("https://push.example.com/{host_id}"),
                hide_content: false,
                public_key: None,
                host_name: None,
                superseded_by_host_id: None,
                superseded_by_host_name: None,
            },
        )
        .unwrap();
        crate::push_storage::save_hide_content_for_host(&*memory, Some(host_id), true).unwrap();
        s.push.chat_cache.put_json(host_id, "chat-9", "{}").unwrap();
    }
    crate::push_storage::save_last_host_id(&*memory, "host-beta").unwrap();
    let enc = |id: &str| crate::push_storage::encode_uri_component(id);
    assert!(cache_root.join(enc("host-beta")).is_dir());
    assert!(cache_root.join(enc("host-alpha")).is_dir());

    crate::remote_hosts::save(&s.remote_hosts);
    crate::remote_hosts::save_offline_chats(&s.offline_chats);
    client::device::native_file::save_credential(
        &file,
        "host-alpha",
        &store.load("host-alpha").unwrap(),
    );
    client::device::native_file::save_credential(
        &file,
        "host-beta",
        &store.load("host-beta").unwrap(),
    );

    let mut rt = runtime_with(s, PHONE);
    open_picker(&mut rt);
    tap(&mut rt, "host-remove-host-beta");
    tap(&mut rt, "confirm");

    assert!(rt.state.remote_hosts.get("host-beta", NOW).is_none());
    assert!(!present(&rt, "host-remove-dialog"));
    assert!(
        !cache_root.join(enc("host-beta")).exists(),
        "remote/chat-cache/<host>/ payload dir must be deleted on removal"
    );
    assert!(
        cache_root.join(enc("host-alpha")).is_dir(),
        "another host's payload dir is untouched"
    );
    assert!(
        crate::push_storage::read_subscription_for_host(&*memory, "host-beta").is_none(),
        "push subscription entry for the removed host must be cleared"
    );
    assert!(crate::push_storage::read_subscription_for_host(&*memory, "host-alpha").is_some());
    let beta_hide = crate::push_storage::hide_content_storage_key(Some("host-beta"));
    let alpha_hide = crate::push_storage::hide_content_storage_key(Some("host-alpha"));
    assert_eq!(
        memory.get_raw(&beta_hide),
        None,
        "host-scoped hide-content pref cleared"
    );
    assert_eq!(memory.get_raw(&alpha_hide).as_deref(), Some("true"));
    assert_eq!(
        memory.get_raw(crate::push_storage::LAST_HOST_ID_STORAGE_KEY),
        None,
        "lastHostId pointing at the removed host must be cleared"
    );
    assert!(crate::remote_hosts::load().get("host-beta", NOW).is_none());
    assert!(crate::remote_hosts::load().get("host-alpha", NOW).is_some());

    crate::remote_hosts::store::override_file(None);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn remove_keeps_the_saved_host_when_the_chat_payload_dir_delete_fails() {
    struct FailingChatCache;
    impl crate::offline_chat_cache::ChatCacheStore for FailingChatCache {
        fn get_json(&self, _host_id: &str, _chat_id: &str) -> Option<String> {
            None
        }
        fn put_json(&self, _host_id: &str, _chat_id: &str, _payload_json: &str) -> Result<(), String> {
            Ok(())
        }
        fn remove(&self, _host_id: &str, _chat_id: &str) -> Result<(), String> {
            Ok(())
        }
        fn delete_host(&self, _host_id: &str) -> Result<(), String> {
            Err("chat cache dir locked".into())
        }
    }

    let root = std::env::temp_dir().join(format!("troupe-v1b-remove-cache-fail-{}", std::process::id()));
    let file = root.join("remote").join("client.json");
    crate::remote_hosts::store::override_file(Some(file.clone()));

    let (mut s, _store) = seeded_state(false, "host-alpha");
    s.push.chat_cache = Arc::new(FailingChatCache);
    crate::remote_hosts::save(&s.remote_hosts);
    crate::remote_hosts::save_offline_chats(&s.offline_chats);

    let mut rt = runtime_with(s, PHONE);
    open_picker(&mut rt);
    tap(&mut rt, "host-remove-host-beta");
    tap(&mut rt, "confirm");

    // The payload-dir delete fails before the saved record is touched, so the
    // host survives for retry and the exact React error string is shown.
    assert!(present(&rt, "host-remove-dialog"));
    assert_eq!(
        rt.state.host_switcher.remove_error.as_deref(),
        Some("Could not remove cached chats for this host. The host was kept so you can try again.")
    );
    assert!(rt.state.remote_hosts.get("host-beta", NOW).is_some());
    assert!(crate::remote_hosts::load().get("host-beta", NOW).is_some());
    assert!(rt.state.host_switcher.switched_hosts.is_empty());

    crate::remote_hosts::store::override_file(None);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn remove_keeps_the_saved_host_when_push_prefs_clear_fails() {
    let root = std::env::temp_dir().join(format!("troupe-v1b-remove-push-fail-{}", std::process::id()));
    let file = root.join("remote").join("client.json");
    crate::remote_hosts::store::override_file(Some(file.clone()));
    let cache_root = root.join("chat-cache");

    let (mut s, store) = seeded_state(false, "host-alpha");
    s.push.chat_cache = Arc::new(crate::offline_chat_cache::NativeChatCacheStore::for_dir(
        cache_root.clone(),
    ));
    let memory = Arc::new(crate::push_tests::MemoryStore::default());
    s.push.store = memory.clone();

    // Seed the push prefs removal must clear, plus a payload dir that deletes
    // successfully first, so the failure lands exactly on the prefs step.
    crate::push_storage::write_subscription(
        &*memory,
        &crate::push_storage::StoredPushSubscription {
            host_id: "host-beta".into(),
            id: "sub-host-beta".into(),
            endpoint: "https://push.example.com/host-beta".into(),
            hide_content: false,
            public_key: None,
            host_name: None,
            superseded_by_host_id: None,
            superseded_by_host_name: None,
        },
    )
    .unwrap();
    s.push.chat_cache.put_json("host-beta", "chat-9", "{}").unwrap();
    crate::remote_hosts::save(&s.remote_hosts);
    crate::remote_hosts::save_offline_chats(&s.offline_chats);
    client::device::native_file::save_credential(&file, "host-beta", &store.load("host-beta").unwrap());

    let mut rt = runtime_with(s, PHONE);
    memory.set_fail_writes(true);
    open_picker(&mut rt);
    tap(&mut rt, "host-remove-host-beta");
    tap(&mut rt, "confirm");

    assert!(present(&rt, "host-remove-dialog"));
    assert_eq!(
        rt.state.host_switcher.remove_error.as_deref(),
        Some("Could not clear local data for this host. The host was kept so you can try again.")
    );
    assert!(rt.state.remote_hosts.get("host-beta", NOW).is_some());
    assert!(crate::remote_hosts::load().get("host-beta", NOW).is_some());
    assert!(rt.state.host_switcher.switched_hosts.is_empty());

    crate::remote_hosts::store::override_file(None);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn adopted_host_write_is_saved_again_when_the_live_record_moved_on() {
    let root = std::env::temp_dir().join(format!("troupe-v1b-adopt-resave-{}", std::process::id()));
    let file = root.join("remote").join("client.json");
    crate::remote_hosts::store::override_file(Some(file.clone()));

    let (mut s, _store) = seeded_state(false, "host-alpha");
    crate::remote_hosts::save(&s.remote_hosts);

    // The durable write saved the renamed record; while it was in flight the
    // live record moved on (a concurrent archive toggle on the same host), so
    // adoption must persist again or a queued stale save wins on web.
    let mut pending = s.remote_hosts.clone();
    let persisted = pending.rename_host("host-alpha", "Studio Rack", NOW).unwrap();
    let _ = s.remote_hosts.set_archived("host-alpha", true, NOW);

    s.adopt_host_write(HostWriteKind::Rename, "host-alpha", &persisted);

    let live = s.remote_hosts.get("host-alpha", NOW).unwrap();
    assert_eq!(live.display_name, "Studio Rack");
    assert!(live.archived);
    assert_eq!(
        crate::remote_hosts::load().get("host-alpha", NOW).as_ref(),
        Some(&live),
        "the diverged live record must be persisted again so a stale queued save cannot win"
    );

    crate::remote_hosts::store::override_file(None);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn archive_error_renders_above_the_host_list_and_clears_when_an_archive_starts() {
    let root = std::env::temp_dir().join(format!("troupe-v1b-archive-err-{}", std::process::id()));
    let file = root.join("remote").join("client.json");
    crate::remote_hosts::store::override_file(Some(file.clone()));

    let (s, _store) = seeded_state(false, "host-alpha");
    crate::remote_hosts::save(&s.remote_hosts);
    let mut rt = runtime_with(s, PHONE);

    rt.update_if(|s, _| {
        s.host_switcher.action_error = Some("Could not update archive state for this host.".into());
        true
    });
    rt.frame(0.016);
    open_picker(&mut rt);

    assert!(present(&rt, "host-action-error"));
    assert!(
        rect_y(&rt, "host-action-error") < rect_y(&rt, "host-switcher-list"),
        "the action error must render above the saved-host list like React"
    );

    // Starting an archive clears the stale alert (React's handleToggleArchive
    // clears actionError first), so it never lingers over a pending write.
    tap(&mut rt, "host-archive-host-beta");
    assert_eq!(rt.state.host_switcher.action_error, None);
    assert!(!present(&rt, "host-action-error"));

    crate::remote_hosts::store::override_file(None);
    let _ = std::fs::remove_dir_all(root);
}

/// #2840 spec 6: this computer once under its one name with a tag and a lock, then online A–Z,
/// then offline A–Z, with the status words of the shared vocabulary.
#[test]
fn picker_rows_use_the_one_name_tag_order_and_status_words() {
    use crate::host_switcher::HostTag;
    let (mut s, _store) = seeded_state(true, LOCAL_HOST_ID);
    let mut status = crate::settings_troupe_connect_tests::sample_host_status("https://connect.usetroupe.dev");
    status.display_name = "HOME".into();
    status.e2ee_only = true;
    s.troupe_connect.model.host_status = Some(status);
    let mut alpha = crate::settings_troupe_connect_tests::fleet_host("host-alpha");
    alpha.online = false;
    alpha.last_seen_at_ms = NOW - 60_000;
    let mut beta = crate::settings_troupe_connect_tests::fleet_host("host-beta");
    beta.e2ee_only = true;
    s.troupe_connect.model.fleet_hosts = vec![alpha, beta];

    let (visible, _) = s.host_switcher_display_hosts();
    let rows: Vec<(&str, Option<HostTag>, bool)> = visible.iter().map(|h| (h.display_name.as_str(), h.tag, h.e2ee_only)).collect();
    assert_eq!(
        rows,
        vec![("HOME", Some(HostTag::ThisComputer), true), ("Cloud Box", None, true), ("Home Studio", None, false)],
        "the local row, then online, then offline"
    );
    assert_eq!(visible[1].status, HostReachability::Online);
    assert_eq!(visible[2].status, HostReachability::Offline);
    assert_eq!(visible[2].status.status_label(visible[2].last_seen_at, NOW), "Offline · Last seen 1m", "the fleet's newer last seen wins");
    assert_eq!(HostReachability::Reconnecting.status_label(None, NOW), "Connecting");
    assert_eq!(HostReachability::Unknown.status_label(None, NOW), "Saved");

    let mut rt = runtime_with(s, PHONE);
    open_picker(&mut rt);
    let painted = texts(&rt);
    assert!(painted.iter().any(|t| t == "HOME"));
    assert!(painted.iter().any(|t| t == "This computer"), "the tag");
    assert!(present(&rt, "host-tag-local"));
    assert!(present(&rt, "host-lock-local"));
    assert!(present(&rt, "host-lock-host-beta"));
    assert!(!present(&rt, "host-lock-host-alpha"));
    assert!(painted.iter().any(|t| t == "Offline · Last seen 1m"));
}

/// #2840 D11: a saved copy of this computer is deleted from saved hosts when the picker opens.
#[test]
fn opening_the_picker_deletes_a_saved_copy_of_this_computer() {
    let root = std::env::temp_dir().join(format!("troupe-2840-drop-self-{}", std::process::id()));
    crate::remote_hosts::store::override_file(Some(root.join("remote").join("client.json")));
    let (mut s, _store) = seeded_state(true, LOCAL_HOST_ID);
    let mut status = crate::settings_troupe_connect_tests::sample_host_status("https://connect.usetroupe.dev");
    status.host_id = "host-alpha".into();
    s.troupe_connect.model.host_status = Some(status);
    let mut rt = runtime_with(s, PHONE);

    open_picker(&mut rt);
    let ids: Vec<String> = rt.state.remote_hosts.hosts().into_iter().map(|h| h.id).collect();
    assert_eq!(ids, vec!["host-beta".to_owned()]);
    let saved: Vec<String> = crate::remote_hosts::load().hosts().into_iter().map(|h| h.id).collect();
    assert_eq!(saved, vec!["host-beta".to_owned()], "the deletion is saved");
    assert!(rt.state.host_switcher.fleet_refresh_at.is_some(), "the open picker reads the fleet on its clock");

    crate::remote_hosts::store::override_file(None);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn remote_access_settings_row_opens_the_page() {
    let (s, _store) = seeded_state(true, LOCAL_HOST_ID);
    let mut rt = runtime_with(s, PHONE);
    open_picker(&mut rt);
    tap(&mut rt, "host-remote-access-settings");
    assert!(!rt.state.overlays.is_open(crate::host_switcher::KEY));
    assert!(rt.state.overlays.is_open(crate::settings_view::APP));
    assert_eq!(rt.state.settings_ui.page, Some(crate::settings_remote_access::PAGE));
}

/// What one saved host advertises never changes which host another config signs device
/// challenges for (`client::host_pin`): host alpha listing beta's origin as its own route does
/// not lock the launch config for that origin out of beta.
#[test]
fn a_host_advertising_another_hosts_origin_does_not_repin_other_configs() {
    let (mut s, _) = seeded_state(true, "host-alpha");
    s.remote_hosts
        .upsert_host(
            &auth_host("host-alpha", "Home Studio", "spki-alpha"),
            &[tunnel_route("https://alpha.example.com"), tunnel_route("https://beta.example.com")],
            NOW - 60_000,
        )
        .unwrap();
    let alpha = s.config_for_host("host-alpha").expect("alpha config");
    assert_eq!(alpha.expected_host_id.as_deref(), Some("host-alpha"));
    // The launch or first-run config for beta's origin was not built for a saved host.
    let launch = client::Config {
        base_url: "https://beta.example.com".into(),
        token: None,
        device_id: "install".into(),
        client_instance_id: "win".into(),
        seed: 1,
        expected_host_id: None,
        host_local: None,
        device: s.host_switcher.device_auth.clone(),
    };
    assert!(client::host_pin::admits(&launch, "host-beta", "test"), "beta's own origin still signs for beta");
    let beta = s.config_for_host("host-beta").expect("beta config");
    assert_eq!(beta.expected_host_id.as_deref(), Some("host-beta"));
    assert!(client::host_pin::admits(&beta, "host-beta", "test"));
    assert!(!client::host_pin::admits(&beta, "host-alpha", "test"), "beta's config refuses alpha");
}

/// Saves host gamma with a Troupe Connect relay as its first route, then `more`.
fn save_gamma_behind_a_relay(s: &mut State, more: &[Route]) {
    let mut routes = vec![Route {
        url: "https://connect.example.com".into(),
        kind: RouteKind::Relay,
        source: RouteSource::Advertised,
    }];
    routes.extend_from_slice(more);
    s.remote_hosts
        .upsert_host(&auth_host("host-gamma", "Relay Box", "spki-gamma"), &routes, NOW - 60_000)
        .unwrap();
}

#[test]
fn a_computer_saved_with_its_relay_first_is_dialed_at_its_tunnel() {
    let (mut s, _store) = seeded_state(true, LOCAL_HOST_ID);
    save_gamma_behind_a_relay(&mut s, &[tunnel_route("https://gamma.example.com")]);

    let config = s.config_for_host("host-gamma").expect("gamma config");

    assert_eq!(config.base_url, "https://gamma.example.com");
}

#[test]
fn a_computer_with_only_a_relay_is_dialed_at_its_relay_path() {
    let (mut s, _store) = seeded_state(true, LOCAL_HOST_ID);
    save_gamma_behind_a_relay(&mut s, &[]);

    let config = s.config_for_host("host-gamma").expect("gamma config");

    assert_eq!(config.base_url, "https://connect.example.com/v1/relay/host-gamma");
}

/// Host gamma's link moved to its relay. A new one starts at its other route.
fn gamma_moved_to_its_relay() -> State {
    let (mut s, _store) = seeded_state(true, "host-gamma");
    s.remote_hosts
        .upsert_host(
            &auth_host("host-gamma", "Relay Box", "spki-gamma"),
            &[tunnel_route("http://127.0.0.1:9")],
            NOW - 60_000,
        )
        .unwrap();
    s.troupe_connect.model.session = Some(crate::settings_troupe_connect_tests::sample_session());
    s.session.server = "https://connect.usetroupe.dev/v1/relay/host-gamma".into();
    s.waker = Some(Arc::new(|| {}));
    s
}

fn assert_left_the_relay(s: &State) {
    assert_eq!(s.session.server, "http://127.0.0.1:9");
    let host = s.session.host.as_ref().expect("host");
    assert_eq!(host.relay_auth(), None, "the Connect bearer stays off the tunnel");
}

#[test]
fn a_reconnect_leaves_the_relay_address_of_the_old_link_behind() {
    let mut s = gamma_moved_to_its_relay();
    s.reconnect_host("host-gamma");
    assert_left_the_relay(&s);
}

#[test]
fn a_reconnect_of_the_web_app_leaves_the_relay_address_of_the_old_link_behind() {
    let mut s = gamma_moved_to_its_relay();
    let config = s.config_for_host("host-gamma").expect("gamma config");
    s.first_run_start(config, Arc::new(|| {}));
    s.first_run_connect();
    assert_left_the_relay(&s);
}

const RELAY: &str = "http://127.0.0.1:9";

/// Hosts alpha and beta, each with this device's key, saved with one relay and no other route.
/// The page starts at `base_url`.
fn page_with_two_computers_on_one_relay(active_host_id: &str, base_url: &str) -> State {
    let (mut s, _store) = seeded_state(false, active_host_id);
    let relay = Route { url: RELAY.into(), kind: RouteKind::Relay, source: RouteSource::Advertised };
    for name in ["alpha", "beta"] {
        let host = auth_host(&format!("host-{name}"), name, &format!("spki-{name}"));
        s.remote_hosts.upsert_host(&host, std::slice::from_ref(&relay), crate::ids::now_ms() as u64).unwrap();
    }
    let mut config = s.config_for_host("host-alpha").expect("alpha config");
    config.base_url = base_url.into();
    config.expected_host_id = None;
    s.first_run_start(config, Arc::new(|| {}));
    s
}

/// Every computer on a relay has the relay's address, so it does not say which one is meant.
#[test]
fn a_page_opened_for_a_computer_races_the_routes_of_that_computer() {
    let mut picked = page_with_two_computers_on_one_relay("host-beta", RELAY);
    picked.first_run_connect();
    assert_eq!(picked.session.race_host.as_deref(), Some("host-beta"), "picked in the computer picker");

    let mut opened = page_with_two_computers_on_one_relay("host-alpha", RELAY);
    opened.first_run.config.as_mut().unwrap().expected_host_id = Some("host-beta".into());
    opened.first_run_connect();
    assert_eq!(opened.session.race_host.as_deref(), Some("host-beta"), "opened from Settings");
}

#[test]
fn a_page_that_its_computer_serves_does_not_go_over_the_relay() {
    const ORIGIN: &str = "http://127.0.0.2:9";
    let mut s = page_with_two_computers_on_one_relay("host-beta", ORIGIN);
    s.first_run.page_origin = Some(ORIGIN.into());
    s.first_run_connect();
    assert_eq!(s.session.race_host, None);
}
