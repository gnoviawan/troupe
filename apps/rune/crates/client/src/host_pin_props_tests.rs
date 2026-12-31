//! A signature leaves only for the computer that the config is for. The rule: where the relay
//! address or the expected host names a computer, only that one's challenge is signed, and where
//! they name two, none is. If it broke, a server the user once added could pass on another
//! computer's challenge, and sign in there as this device.
//!
//! The space is small, so the tests of each carrier go through all of [`cases`]: `/ws`
//! (`ws_device_tests.rs`), HTTP (`session_tests.rs`), and the terminal directly and over the relay
//! (`terminal_tests.rs`). In each the device is enrolled with both computers, so that only the pin
//! can hold the signature back.

pub(crate) const A: &str = "host-1";
pub(crate) const B: &str = "host-2";

/// One way to meet a challenge.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Case {
    /// The computer in the relay address, or a direct address.
    pub relay: Option<&'static str>,
    pub expected: Option<&'static str>,
    /// The computer that the challenge names.
    pub challenge: &'static str,
}

impl Case {
    /// Written out here, not asked of `host_pin`.
    pub fn allowed(self) -> bool {
        self.relay.is_none_or(|host| host == self.challenge) && self.expected.is_none_or(|host| host == self.challenge)
    }

    pub fn base_url(self) -> String {
        self.relay.map_or_else(|| "http://host.test:8080".into(), |host| format!("https://connect.example.com/v1/relay/{host}"))
    }
}

pub(crate) fn cases() -> Vec<Case> {
    let hosts = [None, Some(A), Some(B)];
    let of = |relay| hosts.into_iter().flat_map(move |expected| [A, B].map(|challenge| Case { relay, expected, challenge }));
    hosts.into_iter().flat_map(of).collect()
}

#[test]
fn some_cases_are_allowed_and_most_are_not() {
    let allowed = cases().into_iter().filter(|case| case.allowed()).count();
    assert_eq!((cases().len(), allowed), (18, 8));
}
