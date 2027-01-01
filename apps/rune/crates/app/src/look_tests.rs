use std::sync::Arc;

use model::remote_cache::LOCAL_HOST_ID;
use serde_json::{Value, json};

use super::{Look, STORE_KEY};
use crate::State;
use crate::push_storage::KeyValueStore;
use crate::push_tests::MemoryStore;

const VPS: &str = "host-vps";

fn on(host: &str, store: &Arc<MemoryStore>) -> State {
    let mut s = crate::tests::booted();
    s.host_switcher.active_host_id = host.into();
    s.look = Look::with_store(store.clone());
    s.read_look();
    s
}

fn kept(store: &MemoryStore) -> Value {
    store.get_item(STORE_KEY).map_or(Value::Null, |text| serde_json::from_str(&text).unwrap())
}

/// The reported bug: Glass was on for This computer and off after opening a VPS.
#[test]
fn another_computer_is_shown_in_this_apps_look() {
    let store = Arc::new(MemoryStore::default());
    let mut s = on(LOCAL_HOST_ID, &store);
    s.set_setting("glass", json!(true));
    s.apply_theme("nord");

    let mut vps = State::default();
    vps.host_switcher.active_host_id = VPS.into();
    s.focus(vps);
    s.settings_loaded(Ok(Some(json!({ "colorTheme": "dracula", "appearanceMode": "light", "glass": false }))));
    assert!(s.glass_setting());
    assert_eq!((s.theme, s.dark), ("nord", true));

    s.set_setting("glass", json!(false));
    assert!(s.focus_parked(LOCAL_HOST_ID));
    assert!(!s.glass_setting(), "a pick made while the VPS was shown holds here too");
    assert!(s.session.sync.sent.is_empty(), "no host was told");
}

#[test]
fn a_restart_opens_with_the_saved_look() {
    let store = Arc::new(MemoryStore::default());
    on(LOCAL_HOST_ID, &store).apply_theme("nord-light");
    let s = on(VPS, &store);
    assert_eq!((s.theme, s.dark), ("nord", false), "before any host has answered");
}

/// The upgrade: what This computer's record holds becomes the app's, a remote one's does not.
#[test]
fn the_first_record_of_this_computer_becomes_the_apps_look() {
    let store = Arc::new(MemoryStore::default());
    let mut vps = on(VPS, &store);
    vps.settings_loaded(Ok(Some(json!({ "colorTheme": "dracula", "appearanceMode": "dark" }))));
    assert_eq!(vps.theme, "dracula", "nothing saved yet: as before");
    assert_eq!(kept(&store), Value::Null);

    let mut s = on(LOCAL_HOST_ID, &store);
    s.settings_loaded(Err("internal".into()));
    assert_eq!(kept(&store), Value::Null, "a failed read holds defaults that are not the user's");
    s.settings_loaded(Ok(Some(json!({ "colorTheme": "nord", "appearanceMode": "dark", "glass": true, "glassOpacity": 40 }))));
    assert_eq!(kept(&store)["colorTheme"], json!("nord"));
    assert!(s.glass_setting());

    s.settings_loaded(Ok(Some(json!({ "colorTheme": "dracula", "appearanceMode": "dark" }))));
    assert_eq!((s.theme, s.glass_opacity()), ("nord", 40.0), "later records change nothing");
}

#[test]
fn a_pick_made_before_the_record_is_read_keeps_the_rest_of_it() {
    let store = Arc::new(MemoryStore::default());
    let mut s = on(LOCAL_HOST_ID, &store);
    s.set_setting("glass", json!(true));
    s.settings_loaded(Ok(Some(json!({ "colorTheme": "nord", "appearanceMode": "dark", "glass": false }))));
    assert!(s.glass_setting());
    assert_eq!(s.theme, "nord");
}

#[test]
fn every_window_follows_a_change_and_another_tabs() {
    let store = Arc::new(MemoryStore::default());
    let mut s = on(LOCAL_HOST_ID, &store);
    let mut other = State::default();
    other.share_look(&s);
    let woken = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = woken.clone();
    other.waker = Some(Arc::new(move || {
        count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }));
    assert!(!other.look_tick());

    s.apply_theme("nord");
    assert_eq!(woken.load(std::sync::atomic::Ordering::Relaxed), 1);
    assert!(other.look_tick());
    assert_eq!(other.theme, "nord");
    assert!(!other.look_tick(), "once");

    store.set_item(STORE_KEY, r#"{"colorTheme":"dracula"}"#).unwrap();
    s.look.reread();
    assert!(s.look_tick());
    assert_eq!(s.theme, "dracula");
}

#[test]
fn a_reset_returns_the_look_and_an_unreadable_one_is_ignored() {
    let store = Arc::new(MemoryStore::default());
    let mut s = on(LOCAL_HOST_ID, &store);
    s.set_setting("glass", json!(true));
    s.apply_theme("nord-light");
    s.reset_all_settings_for_test();
    assert_eq!((s.theme, s.dark, s.glass_setting()), ("termul", true, false));

    store.set_item(STORE_KEY, "not json").unwrap();
    assert_eq!(on(LOCAL_HOST_ID, &store).theme, "termul");
}

#[test]
fn a_save_keeps_what_another_tab_stored_meanwhile() {
    let store = Arc::new(MemoryStore::default());
    let mut a = on(LOCAL_HOST_ID, &store);
    let mut b = on(LOCAL_HOST_ID, &store);
    a.apply_theme("nord");
    b.set_setting("glass", json!(true));
    assert_eq!(kept(&store)["colorTheme"], json!("nord"));
    assert_eq!(kept(&store)["glass"], json!(true));
    assert_eq!(b.theme, "nord");
}

#[test]
fn a_pick_that_could_not_be_stored_outlives_an_unrelated_storage_event() {
    let store = Arc::new(MemoryStore::default());
    let mut s = on(LOCAL_HOST_ID, &store);
    s.apply_theme("dracula");
    store.set_fail_writes(true);
    s.apply_theme("nord");
    s.look.reread();
    s.look_tick();
    assert_eq!(s.theme, "nord");
    store.set_fail_writes(false);
    s.set_setting("glass", json!(true));
    assert_eq!(kept(&store)["colorTheme"], json!("nord"), "the next save stores it");
}
