use serde_json::json;

use super::*;

#[test]
fn failures_split_the_reason_and_keep_reacts_copy() {
    let f = failure("invalid_params", "invalid_wildcard: host wildcard must lead");
    assert_eq!(describe_failure(&f), "Use * only as the first part of the host, as in https://*.example.com.");
    assert_eq!(describe_failure(&failure("NETWORK_ERROR", "offline")), "Could not reach the host. Check the connection.");
}

#[test]
fn the_clear_message_counts_exactly() {
    assert_eq!(clear_message(0, 0), "The agent signs out of every site. No tabs on the shared agent profile are open right now.");
    assert_eq!(clear_message(1, 2), "The agent signs out of every site and 1 chat in 2 projects lose their agent browser tabs.");
}

#[test]
fn preapproval_pairs_read_the_wire_shape() {
    let p = json!({ "preapprovals": [{ "action": "upload", "origin": "https://example.com" }] });
    assert_eq!(preapprovals(&p), [("upload".into(), "https://example.com".into())]);
    assert_eq!(action_label("tainted_exfil"), "Send page data to another site");
}
