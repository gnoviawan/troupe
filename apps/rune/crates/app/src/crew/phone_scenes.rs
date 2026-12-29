//! Snapshot scenes of Settings → Your phone, and of Today's line about it. Each is its own answer: the
//! names are made up, the key looks made up, and the QR codes lead to a contact that is not there.

use model::crew::CrewPage;
use model::crew_messenger::Trouble;
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::CrewMessengerCode;

use super::apps::SettingsPage;
use super::scenes::approval_settings_scene;
use crate::State;
use crate::ids::now_ms;

const KEY: &str = "123456789:not-a-real-key-not-a-real-key-xxx";
const MIN: u64 = 60_000;

/// The connection as the computer tells it. `more` is what this state adds.
pub(super) fn told(rev: u64, state: &str, more: &Value) -> Value {
    let mut out = json!({"rev": rev, "state": state, "tells": true});
    if state != "none" {
        out["kind"] = json!("telegram");
        out["contact"] = json!({"name": "Kopi Arunika crew", "username": "kopi_arunika_crew_bot"});
    }
    for (name, value) in more.as_object().into_iter().flatten() {
        out[name.as_str()] = value.clone();
    }
    json!({ "messenger": out })
}

pub(super) fn dina() -> Value {
    json!({"person": {"name": "Dina", "username": "dina_kopi"}, "since": now_ms() as u64 - 300 * MIN})
}

/// The page is open and the computer has told this.
fn page(s: &mut State, state: &str, more: &Value) {
    approval_settings_scene(s);
    s.crew_apps.page = SettingsPage::Phone;
    s.crew.enter(CrewPage::Settings);
    s.troupe_connect.model.host_status = Some(serde_json::from_value(json!({
        "linked": true, "relayConnected": true, "hostId": "host-kopi", "displayName": "Kopi Arunika",
        "connectUrl": "https://connect.usetroupe.dev", "e2eeOnly": false, "workspaceRoot": "/home/dina"
    }))
    .expect("scene host"));
    s.crew_phone_watched(&told(1, state, more), false);
    s.phone_pictures();
}

/// The three steps, with nothing done yet.
pub fn phone_steps_scene(s: &mut State) {
    page(s, "none", &json!({}));
}

pub fn phone_steps_light_scene(s: &mut State) {
    phone_steps_scene(s);
    s.dark = false;
}

/// Disconnected, while somebody still works on what was begun from the phone.
pub fn phone_goes_on_scene(s: &mut State) {
    phone_steps_scene(s);
    s.crew_ui.phone.goes_on = true;
}

/// Telegram does not know the key, which is still in the field.
pub fn phone_key_refused_scene(s: &mut State) {
    phone_steps_scene(s);
    s.crew_ui.phone.key = TextEdit::new(KEY);
    s.crew_ui.phone.trouble = Some(Trouble::KeyRefused);
}

/// The key is good, and the code waits for a hello.
pub fn phone_hello_scene(s: &mut State) {
    page(s, "hello", &json!({}));
    s.crew_ui.phone.waits_for_hello(CrewMessengerCode {
        link: "https://t.me/kopi_arunika_crew_bot?start=K7QM3XPD".into(),
        typed: "K7QM3XPD".into(),
        until: now_ms() as u64 + 10 * MIN,
    });
}

pub fn phone_on_scene(s: &mut State) {
    page(s, "on", &dina());
}

pub fn phone_on_light_scene(s: &mut State) {
    phone_on_scene(s);
    s.dark = false;
}

pub fn phone_elsewhere_scene(s: &mut State) {
    page(s, "elsewhere", &dina());
}

pub fn phone_blocked_scene(s: &mut State) {
    page(s, "blocked", &dina());
}

pub fn phone_no_line_scene(s: &mut State) {
    page(s, "no_line", &dina());
}

/// A device that may not approve, before anything is connected.
pub fn phone_not_allowed_scene(s: &mut State) {
    phone_steps_scene(s);
    s.crew_ui.approvals.view_only = true;
}

pub fn phone_turned_off_scene(s: &mut State) {
    page(s, "turned_off", &dina());
}

/// What Disconnect asks first.
pub fn phone_disconnect_scene(s: &mut State) {
    phone_on_scene(s);
    s.crew_ui.phone.asking = true;
}

/// Today says that the key does not work any more.
pub fn today_phone_broken_scene(s: &mut State) {
    super::today_quiet_scene(s);
    s.crew_phone_watched(&told(1, "refused", &dina()), false);
}

pub fn today_phone_broken_light_scene(s: &mut State) {
    today_phone_broken_scene(s);
    s.dark = false;
}
