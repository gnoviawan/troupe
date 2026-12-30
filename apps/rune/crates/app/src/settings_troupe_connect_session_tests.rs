//! The issuer kept across a web OAuth redirect never outlives a failed write
//! (mirrors the stale-issuer tests in `src/renderer/lib/troupe-connect/client.test.ts`).

use std::cell::RefCell;

use model::connect::{DEFAULT_CONNECT_URL, normalize_connect_url};

use crate::settings_troupe_connect_api::{
    OAuthIssuerSlot, encode_component, oauth_callback_trusts, remember_oauth_issuer_in,
};

const SELF_HOSTED: &str = "https://connect.example.test";

/// Tab storage holding a stale issuer whose writes fail; `removable` lets it be dropped.
struct StaleIssuerSlot {
    value: RefCell<Option<String>>,
    removable: bool,
}

impl StaleIssuerSlot {
    fn new(stale: &str, removable: bool) -> Self {
        Self {
            value: RefCell::new(Some(stale.to_owned())),
            removable,
        }
    }
}

impl OAuthIssuerSlot for StaleIssuerSlot {
    fn read(&self) -> Option<String> {
        self.value.borrow().clone()
    }

    fn write(&self, _issuer: &str) -> bool {
        false
    }

    fn remove(&self) -> bool {
        if self.removable {
            *self.value.borrow_mut() = None;
        }
        self.removable
    }
}

#[test]
fn a_stale_pending_issuer_is_dropped_so_the_default_issuer_callback_is_kept() {
    let tmp = std::env::temp_dir().join(format!(
        "troupe-connect-test-{}-{}",
        std::process::id(),
        crate::ids::uuid()
    ));
    crate::remote_hosts::override_test_file(Some(tmp.join("remote").join("client.json")));

    let base = normalize_connect_url(DEFAULT_CONNECT_URL);
    let slot = StaleIssuerSlot::new(SELF_HOSTED, true);
    let remembered = remember_oauth_issuer_in(&slot, &base);
    assert_eq!(remembered, None, "the stale issuer is gone");
    assert!(oauth_callback_trusts(&base, remembered.as_deref(), None), "the redirect proceeds");

    // The callback reads what is left and accepts the default issuer's session.
    let mut s = crate::State::default();
    s.troupe_connect_boot_with(
        &format!("#connect_session=tcs_new&connect_url={}", encode_component(&base)),
        slot.read().as_deref(),
    );
    let session = s.troupe_connect.model.session.as_ref().expect("signed in");
    assert_eq!(session.session_token, "tcs_new");
    assert!(s.troupe_connect.model.error.is_none());

    crate::remote_hosts::override_test_file(None);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn a_stale_pending_issuer_that_cannot_be_removed_stops_before_the_redirect() {
    let base = normalize_connect_url(DEFAULT_CONNECT_URL);
    let slot = StaleIssuerSlot::new(SELF_HOSTED, false);
    let remembered = remember_oauth_issuer_in(&slot, &base);
    assert_eq!(remembered.as_deref(), Some(SELF_HOSTED), "the callback would read the stale issuer");
    assert!(
        !oauth_callback_trusts(&base, remembered.as_deref(), None),
        "the sign-in stops with OAUTH_ORIGIN_UNAVAILABLE instead of redirecting"
    );
}
