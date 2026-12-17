//! The copy table is React's (`remote-access-copy.ts`), the status function answers the shared
//! vectors (`src/shared/remote-access/status-vectors.json`), and the status card picks the
//! state the spec's table names.

use std::collections::BTreeMap;
use std::path::PathBuf;

use super::*;

fn repo_file(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../..").join(rel)
}

/// `'key': 'value'` pairs of the TS `REMOTE_ACCESS_COPY` object.
fn react_copy(text: &str) -> BTreeMap<String, String> {
    let body = text
        .split("export const REMOTE_ACCESS_COPY = {")
        .nth(1)
        .and_then(|rest| rest.split("} as const").next())
        .expect("the copy object");
    let mut out = BTreeMap::new();
    let mut rest = body;
    while let Some(start) = rest.find("\n  '") {
        rest = &rest[start + 4..];
        let Some(key_end) = rest.find("':") else { break };
        let key = rest[..key_end].to_owned();
        rest = rest[key_end + 2..].trim_start();
        let quote = rest.chars().next().expect("a string");
        let mut value = String::new();
        let mut chars = rest[1..].char_indices();
        let mut end = 0;
        while let Some((i, c)) = chars.next() {
            if c == '\\' {
                if let Some((_, escaped)) = chars.next() {
                    value.push(escaped);
                }
            } else if c == quote {
                end = i + 2;
                break;
            } else {
                value.push(c);
            }
        }
        out.insert(key, value);
        rest = &rest[end..];
    }
    out
}

#[test]
fn the_copy_table_is_reacts_string_for_string() {
    let path = repo_file("src/renderer/components/settings/remote-access/remote-access-copy.ts");
    let Ok(text) = std::fs::read_to_string(&path) else {
        // R1 publishes the TS table; until it is on this branch the Rust table stands alone.
        eprintln!("skipped: {} not on this branch yet", path.display());
        return;
    };
    let ours: BTreeMap<String, String> =
        REMOTE_ACCESS_COPY.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
    assert_eq!(ours, react_copy(&text));
}

#[test]
fn the_copy_table_has_unique_keys_and_no_empty_strings() {
    let mut seen = std::collections::BTreeSet::new();
    for (key, value) in REMOTE_ACCESS_COPY {
        assert!(seen.insert(*key), "duplicate key {key}");
        assert!(!value.is_empty(), "{key} is empty");
    }
    assert_eq!(copy("page.title"), "Remote access");
    assert_eq!(
        copy("devices.writes"),
        "Let my devices make changes",
        "the host-wide switch's one name (D3)"
    );
}

#[test]
fn fill_replaces_known_placeholders_and_keeps_unknown_ones() {
    assert_eq!(fill("status.online.title", &[("name", "HOME")]), "HOME is online");
    assert_eq!(
        fill("status.limit.body", &[("n", "3"), ("max", "3")]),
        "You've linked 3 of 3 computers. Disconnect one below or upgrade to Pro."
    );
    assert_eq!(fill_text("{a} and {b}", &[("a", "x")]), "x and {b}");
    assert_eq!(fill_text("no { brace", &[]), "no { brace");
}

#[test]
fn old_troupe_connect_anchors_resolve_to_the_new_rows() {
    assert_eq!(resolve_anchor("troupe-connect-allow-full-control"), anchor::DEVICE_WRITES);
    assert_eq!(resolve_anchor("troupe-connect-fleet"), anchor::COMPUTERS);
    assert_eq!(resolve_anchor(anchor::NAME), anchor::NAME);
}

fn bool_at(case: &serde_json::Value, key: &str) -> bool {
    case["input"][key].as_bool().unwrap_or_else(|| panic!("{key}"))
}

#[test]
fn the_status_function_answers_the_shared_vectors() {
    let path = repo_file("src/shared/remote-access/status-vectors.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        eprintln!("skipped: {} not on this branch yet", path.display());
        return;
    };
    let vectors: serde_json::Value = serde_json::from_str(&text).expect("vectors parse");
    let cases = vectors["cases"].as_array().expect("cases");
    assert_eq!(cases.len(), 128);
    for case in cases {
        let input = StatusInput {
            is_this_computer: bool_at(case, "isThisComputer"),
            admin_off: bool_at(case, "adminOff"),
            linked: bool_at(case, "linked"),
            online: bool_at(case, "online"),
            direct_route: bool_at(case, "directRoute"),
            needs_you: bool_at(case, "needsYou"),
            link_lost: bool_at(case, "linkLost"),
        };
        let status = remote_access_status(input);
        assert_eq!(status.wire(), case["status"], "{input:?}");
        assert_eq!(status.word(), case["word"], "{input:?}");
        assert_eq!(status.lamp().wire(), case["lamp"], "{input:?}");
    }
}

#[test]
fn the_status_function_without_the_shared_file() {
    let this = StatusInput { is_this_computer: true, ..StatusInput::default() };
    assert_eq!(remote_access_status(this), Status::NotSetUp);
    assert_eq!(remote_access_status(StatusInput { linked: true, ..this }), Status::Connecting);
    assert_eq!(remote_access_status(StatusInput { online: true, ..this }), Status::Online);
    assert_eq!(remote_access_status(StatusInput::default()), Status::Offline);
    assert_eq!(remote_access_status(StatusInput { needs_you: true, online: true, ..this }), Status::NeedsYou);
    assert_eq!(remote_access_status(StatusInput { admin_off: true, needs_you: true, ..this }), Status::Off);
    let lost = StatusInput { linked: true, link_lost: true, needs_you: true, ..this };
    assert_eq!(remote_access_status(lost), Status::LinkLost);
    assert_eq!(Status::LinkLost.word(), "Link lost");
    assert_eq!(Status::LinkLost.lamp(), Lamp::Warning);
    assert_eq!(remote_access_status(StatusInput { admin_off: true, ..lost }), Status::Off);
    assert_eq!(Status::NotSetUp.word(), "Not set up");
    assert_eq!(Status::Connecting.lamp(), Lamp::Spinner);
}

#[test]
fn the_status_card_picks_each_state_of_the_spec_table() {
    let base = CardInput { signed_in: true, ..CardInput::default() };
    assert_eq!(status_card(&CardInput::default()), Card::NotSetUp);
    assert_eq!(status_card(&CardInput { linked: true, ..base.clone() }), Card::Connecting);
    let online = CardInput { linked: true, relay_connected: true, ..base.clone() };
    assert_eq!(status_card(&online), Card::Online);
    assert_eq!(status_card(&CardInput { writes: Some(false), ..online.clone() }), Card::OnlineViewOnly);
    assert_eq!(status_card(&CardInput { writes: Some(true), ..online.clone() }), Card::OnlineChanges);
    let web = CardInput { web_url: Some("https://x.example".into()), ..CardInput::default() };
    assert_eq!(status_card(&web), Card::OnlineWebOnly { url: "https://x.example".into() });
    assert_eq!(status_card(&CardInput { signed_in: false, ..online.clone() }), Card::SignedOut);
    assert_eq!(status_card(&CardInput { limit: Some((3, 3)), ..base.clone() }), Card::Limit { n: 3, max: 3 });
    let lost = CardInput { linked: true, link_lost: true, ..base.clone() };
    assert_eq!(status_card(&lost), Card::LinkLost);
    assert_eq!(status_card(&CardInput { signed_in: false, ..lost }), Card::SignedOut);
    assert_eq!(status_card(&CardInput { admin_off: true, ..online }), Card::AdminOff);
}

#[test]
fn the_status_card_words() {
    assert_eq!(Card::NotSetUp.title("HOME"), "Remote access is off");
    assert_eq!(Card::Connecting.title("HOME"), "Connecting HOME…");
    assert_eq!(Card::OnlineViewOnly.title("HOME"), "HOME is online");
    assert_eq!(Card::OnlineViewOnly.body(), "Your devices can open it at app.usetroupe.dev. They can only view.");
    assert_eq!(Card::Online.title("HOME"), "HOME is online");
    assert_eq!(Card::Online.body(), "Your devices can open it at app.usetroupe.dev.");
    assert_eq!(Card::OnlineWebOnly { url: "https://a.b".into() }.body(), "Devices you pair can open it at https://a.b.");
    assert_eq!(Card::SignedOut.title("HOME"), "Sign in again to keep HOME online");
    assert_eq!(Card::Limit { n: 3, max: 3 }.title("HOME"), "HOME isn't linked");
    assert_eq!(Card::AdminOff.lamp(), Lamp::Muted);
    assert_eq!(Card::SignedOut.lamp(), Lamp::Warning);
    assert_eq!(Card::LinkLost.title("HOME"), "Troupe Connect lost HOME's link");
    assert_eq!(Card::LinkLost.body(), "Your devices cannot reach it through Troupe Connect until you link it again.");
    assert_eq!(Card::LinkLost.lamp(), Lamp::Warning);
}

#[test]
fn joined_and_order() {
    assert_eq!(joined_label(true, Some("ana")), "Signed in as @ana");
    assert_eq!(joined_label(false, Some("ana")), "Paired with a code");
    assert_eq!(joined_label(true, None), "Paired with a code");
    let hosts = [(false, false, "build-box"), (false, true, "studio-mac"), (true, true, "HOME"), (false, true, "alpha")];
    assert_eq!(computer_order(&hosts), vec![2, 3, 1, 0]);
}

#[test]
fn one_effective_writes_value_caps_the_host_setting_by_policy() {
    use crate::device_trust::RemotePolicy;
    assert_eq!(effective_writes(RemotePolicy::Unrestricted, Some(true)), Some(true));
    assert_eq!(effective_writes(RemotePolicy::Unrestricted, Some(false)), Some(false));
    assert_eq!(effective_writes(RemotePolicy::Unrestricted, None), None);
    assert_eq!(effective_writes(RemotePolicy::ViewOnly, Some(true)), Some(false));
    assert_eq!(effective_writes(RemotePolicy::Off, Some(true)), Some(false));
    assert_eq!(effective_writes(RemotePolicy::Unresolved, Some(true)), None);
}

#[test]
fn a_device_row_shows_make_changes_only_while_the_host_allows_it() {
    use troupe_protocol::ws::DeviceAccess;
    assert_eq!(shown_device_access(DeviceAccess::FullControl, Some(true)), DeviceAccess::FullControl);
    assert_eq!(shown_device_access(DeviceAccess::FullControl, Some(false)), DeviceAccess::ViewOnly);
    assert_eq!(shown_device_access(DeviceAccess::FullControl, None), DeviceAccess::ViewOnly);
    assert_eq!(shown_device_access(DeviceAccess::ViewOnly, Some(true)), DeviceAccess::ViewOnly);
}
