use serde_json::json;

use crate::host::{self, Fetch};
use crate::settings_server::AboutFetch;

const HEALTH: &[u8] = br#"{"status":"ok","allowRemoteWrites":true,"standaloneServer":true,"remotePolicy":"unrestricted"}"#;

#[test]
fn a_host_offline_probe_reads_bare_health_json() {
    let envelope = client::http::parse_body(200, HEALTH);
    let detail = envelope.expect_err("a bare /health body is not a Troupe envelope").to_string();
    assert!(detail.contains("not a Troupe body"), "{detail}");

    assert!(host::bare_health(&Fetch::HostHealth));
    assert!(host::bare_health(&Fetch::About(AboutFetch::TunnelHealth)));
    assert!(!host::bare_health(&Fetch::Shells));

    let body = host::decode_bare_health(HEALTH).expect("the probe accepts bare /health JSON");
    assert_eq!(body, json!({"status":"ok","allowRemoteWrites":true,"standaloneServer":true,"remotePolicy":"unrestricted"}));
}
