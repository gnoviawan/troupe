//! Which host a config signs device challenges for ([`crate::host_pin`]).

use crate::host_pin::{Pin, admits, pin, relay_host_id};
use crate::machine::Config;

fn config(base_url: &str, expected: Option<&str>) -> Config {
    Config {
        base_url: base_url.into(),
        token: None,
        device_id: "install".into(),
        client_instance_id: "win".into(),
        seed: 1,
        expected_host_id: expected.map(str::to_owned),
        host_local: None,
        device: None,
    }
}

#[test]
fn the_relay_host_comes_from_the_url_path_only() {
    assert_eq!(relay_host_id("https://connect.usetroupe.dev/v1/relay/B"), Some("B".into()));
    assert_eq!(relay_host_id("https://connect.usetroupe.dev/v1/relay/B/"), Some("B".into()));
    assert_eq!(relay_host_id("https://connect.usetroupe.dev/v1/relay/B?x=1#f"), Some("B".into()));
    assert_eq!(relay_host_id("https://evil/?a=/v1/relay/B"), None);
    assert_eq!(relay_host_id("https://evil/#/v1/relay/B"), None);
    assert_eq!(relay_host_id("https://evil?a=/v1/relay/B"), None);
    assert_eq!(relay_host_id("https://evil/x?a=/v1/relay/B"), None);
    assert_eq!(relay_host_id("https://connect.usetroupe.dev/v1/relay/"), None);
    assert_eq!(relay_host_id("http://127.0.0.1:8190"), None);
}

#[test]
fn a_config_without_an_expected_host_signs_for_any_host() {
    let launch = config("http://127.0.0.1:8190", None);
    assert_eq!(pin(&launch), Pin::Any);
    assert!(admits(&launch, "host-b", "test"));
    assert!(admits(&launch, "host-reinstalled", "test"));
}

#[test]
fn a_config_built_for_a_host_refuses_a_challenge_for_another() {
    let saved = config("https://box.example.com", Some("host-h"));
    assert!(admits(&saved, "host-h", "test"));
    assert!(!admits(&saved, "host-g", "test"));
}

#[test]
fn an_expected_host_that_disagrees_with_the_relay_path_signs_for_no_host() {
    let relay = config("https://connect.usetroupe.dev/v1/relay/host-b", Some("host-a"));
    assert!(matches!(pin(&relay), Pin::Conflict { .. }));
    assert!(!admits(&relay, "host-a", "test"));
    assert!(!admits(&relay, "host-b", "test"));
    let agreeing = config("https://connect.usetroupe.dev/v1/relay/host-b", Some("host-b"));
    assert!(admits(&agreeing, "host-b", "test"));
    let relay_only = config("https://connect.usetroupe.dev/v1/relay/host-b", None);
    assert!(admits(&relay_only, "host-b", "test"));
    assert!(!admits(&relay_only, "host-a", "test"));
}
