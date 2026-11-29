use serde_json::json;

use super::*;

#[test]
fn failures_keep_reacts_copy() {
    assert_eq!(
        describe(&Failure::new("invalid_params", "invalid_app_id: Troupe itself can't be added")),
        "Troupe itself can't be added"
    );
    assert_eq!(describe(&Failure::new("invalid_params", "limit_exceeded: 64")), "Too many apps are already in this allow-list.");
    assert_eq!(
        describe(&Failure::new("x", "policy_read_only: newer")),
        "These rules were saved by a newer version of Troupe and cannot be edited here."
    );
    assert_eq!(describe(&Failure::new("x", "policy_store_unavailable: no")), "Computer Use rules aren't available on this host.");
    assert_eq!(describe(&Failure::new("NETWORK_ERROR", "")), "Could not update Computer Use rules.");
    assert_eq!(describe(&Failure::new("INTERNAL", "disk full")), "disk full");
    assert_eq!(describe(&Failure::new("x", "storage_failed: disk full")), "disk full");
    assert_eq!(reason(&Failure::new("x", "storage_failed: disk full")), "storage_failed");
    assert_eq!(reason(&Failure::new("x", "disk full")), "none");
}

#[test]
fn policies_read_the_wire_shape() {
    let app: AppPolicy = serde_json::from_value(json!({
        "revision": 3, "readOnly": false, "enabled": true, "cursorEnabled": false,
        "screenIndicatorEnabled": true, "askBeforeDrivingApps": true,
        "askBeforeForegroundDesktop": false, "askBeforeClipboardRead": true,
        "allowedApps": ["com.apple.Calculator"]
    }))
    .expect("app policy");
    assert_eq!(app.revision, 3);
    assert!(app.enabled && !app.cursor_enabled && app.screen_indicator_enabled);
    assert_eq!(app.allowed_apps, ["com.apple.Calculator"]);
    let project: ProjectPolicy = serde_json::from_value(json!({ "revision": 1, "readOnly": true, "allowedApps": [] })).expect("project");
    assert!(project.read_only);
}

#[test]
fn the_permissions_row_words() {
    let ready = Permissions { ready: true, summary: "All set".into(), ..Permissions::default() };
    assert_eq!(permissions_label(Some(&ready)), "System access ready");
    assert_eq!(permissions_label(Some(&Permissions::default())), "System access needed");
    assert_eq!(permissions_label(None), "System access status unavailable");
    assert_eq!(permissions_description(Some(&ready), None), "All set");
    assert_eq!(permissions_description(None, None), "Checking system permissions…");
    let f = Failure::new("x", "policy_store_unavailable: no");
    assert_eq!(permissions_description(None, Some(&f)), "Computer Use rules aren't available on this host.");
}
