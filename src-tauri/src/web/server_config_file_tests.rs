use super::{telemetry_config, TelemetryConfig, SERVER_CONFIG_FILE_NAME};

fn telemetry_from(text: &str) -> Option<TelemetryConfig> {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(SERVER_CONFIG_FILE_NAME), text).unwrap();
    telemetry_config(dir.path())
}

#[test]
fn a_malformed_telemetry_value_turns_telemetry_off() {
    let off = Some(TelemetryConfig { enabled: false });
    for text in [
        r#"{"port":9090,"telemetry":false}"#,
        r#"{"port":9090,"telemetry":{"enabled":"false"}}"#,
        r#"{"port":9090,"telemetry":{}}"#,
        "{\"port\":9090,\"telemetry\":{\"enabled\":false},}",
    ] {
        assert_eq!(telemetry_from(text), off, "{text}");
    }
}

#[test]
fn a_well_formed_or_absent_telemetry_value_is_read_as_written() {
    assert_eq!(
        telemetry_from(r#"{"telemetry":{"enabled":true}}"#),
        Some(TelemetryConfig { enabled: true })
    );
    assert_eq!(
        telemetry_from(r#"{"telemetry":{"enabled":false}}"#),
        Some(TelemetryConfig { enabled: false })
    );
    assert_eq!(telemetry_from(r#"{"port":9090}"#), None);
    assert_eq!(telemetry_from(r#"{"port":9090,"telemetry":null}"#), None);
    assert_eq!(telemetry_from("{not json"), None);
}
