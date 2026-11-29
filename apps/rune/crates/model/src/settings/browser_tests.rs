use super::*;
use crate::browser::{BrowserActionClass, PROJECT_PREAPPROVABLE_ACTIONS};

#[test]
fn failures_keep_reacts_copy() {
    let f = Failure::new("invalid_params", "invalid_wildcard: host wildcard must lead");
    assert_eq!(describe(&f), "Use * only as the first part of the host, as in https://*.example.com.");
    assert_eq!(reason(&f), "invalid_wildcard");
    assert_eq!(describe(&Failure::new("NETWORK_ERROR", "offline")), "Could not reach the host. Check the connection.");
    assert_eq!(describe(&Failure::kept_conflicting("invalid_params")), "The rules kept changing. Reload and try again.");
}

#[test]
fn the_clear_message_counts_exactly() {
    assert_eq!(clear_message(0, 0), "The agent signs out of every site. No tabs on the shared agent profile are open right now.");
    assert_eq!(clear_message(1, 1), "The agent signs out of every site and 1 chat in 1 project lose their agent browser tabs.");
    assert_eq!(clear_message(3, 2), "The agent signs out of every site and 3 chats in 2 projects lose their agent browser tabs.");
}

#[test]
fn a_project_may_preapprove_payment_forms() {
    // `PROJECT_PREAPPROVABLE_ACTIONS` in `browser-policy.types.ts`.
    assert_eq!(
        PROJECT_PREAPPROVABLE_ACTIONS,
        [
            BrowserActionClass::PasswordSubmit,
            BrowserActionClass::PaymentSubmit,
            BrowserActionClass::Upload,
            BrowserActionClass::Download,
            BrowserActionClass::TaintedExfil,
        ]
    );
}
