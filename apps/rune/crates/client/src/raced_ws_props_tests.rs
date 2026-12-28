//! Differential property for a route-race refusal (#3012, P1.3j), from 838ea319a (#2992): a
//! signed `/ws` challenge refuses a revoked key with `AUTH_*` codes, and each one used to read
//! as an unreachable route, so the race ran again every minute, forever.
//!
//! The oracle is React's `isRouteRaceRefusal` (`src/renderer/lib/device-auth.ts`):
//! `ROUTE_RACE_REFUSALS.includes(code)`, an exact, case-sensitive match. Its list, as Bun
//! printed it, holds the device and pairing codes in upper case and the WebSocket error codes
//! in lower case.

use proptest::prelude::*;
use proptest::sample::select;

use super::is_route_refusal;

/// React's `ROUTE_RACE_REFUSALS`.
const REACT_REFUSALS: [&str; 14] = [
    "DEVICE_REVOKED",
    "DEVICE_REJECTED",
    "DEVICE_PENDING",
    "AUTH_REVOKED",
    "AUTH_NOT_APPROVED",
    "AUTH_WRONG_KEY",
    "AUTH_UNKNOWN_CREDENTIAL",
    "AUTH_INVALID_SECRET",
    "PAIRING_EXPIRED",
    "PAIRING_INVALID",
    "PAIRING_CONSUMED",
    "unauthorized",
    "protocol_version_mismatch",
    "invalid_client_identity",
];

fn react(code: &str) -> bool {
    REACT_REFUSALS.contains(&code)
}

/// Codes a route probe fails with that are not refusals: an unreachable route or a timeout,
/// near-misses of the listed codes, and an empty code.
const DECOYS: [&str; 10] = [
    "NOT_FOUND",
    "TIMEOUT",
    "ECONNREFUSED",
    "",
    "AUTH",
    "DEVICE_",
    "AUTH_REVOKED ",
    " unauthorized",
    "PAIRING_EXPIRED_",
    "auth_failed",
];

/// `code` with its letters' case changed: all upper, all lower, or the first letter flipped.
fn recased(code: &str, how: u8) -> String {
    match how {
        0 => code.to_uppercase(),
        1 => code.to_lowercase(),
        _ => {
            let mut chars = code.chars();
            chars.next().map_or_else(String::new, |first| {
                let flipped = if first.is_uppercase() {
                    first.to_lowercase().collect::<String>()
                } else {
                    first.to_uppercase().collect()
                };
                flipped + chars.as_str()
            })
        }
    }
}

proptest! {
    /// Each code exactly as the host sends it, and each decoy, is a refusal in Rune exactly when
    /// it is one in React.
    #[test]
    fn a_code_as_the_host_sends_it_is_a_refusal_as_in_react(
        code in prop_oneof![select(&REACT_REFUSALS[..]), select(&DECOYS[..])],
    ) {
        prop_assert_eq!(is_route_refusal(code), react(code), "{:?}", code);
    }

    /// A listed code in another letter case: React's exact match refuses none of them.
    #[test]
    #[ignore = "#3253: Rune matches four codes in any case; React only as listed"]
    fn a_code_in_another_case_is_a_refusal_as_in_react(
        code in select(&REACT_REFUSALS[..]),
        how in 0..3u8,
    ) {
        let code = recased(code, how);
        prop_assert_eq!(is_route_refusal(&code), react(&code), "{:?}", code);
    }
}
