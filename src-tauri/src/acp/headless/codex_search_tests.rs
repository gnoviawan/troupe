use super::*;

fn read(value: Option<String>) -> Option<Value> {
    value.map(|value| serde_json::from_str(&value).unwrap())
}

#[test]
fn the_search_goes_off_and_all_else_stays() {
    let off = json!({ "web_search": "disabled" });
    assert_eq!(read(without_search("")), Some(off.clone()));
    assert_eq!(read(without_search("{}")), Some(off));
    let filled =
        r#"{"web_search": "live", "model": "m", "mcp_servers": {"a": {"env": {"K": "$5 50%"}}}}"#;
    let value = without_search(filled).unwrap();
    assert!(!value.contains(['$', '%']), "the spawn would expand it");
    assert_eq!(
        read(Some(value)),
        Some(json!({
            "web_search": "disabled",
            "model": "m",
            "mcp_servers": { "a": { "env": { "K": "$5 50%" } } },
        }))
    );
    for broken in ["{", " ", "null", "[]", "\"live\"", "web_search = \"live\""] {
        assert_eq!(without_search(broken), None, "{broken}");
    }
}

#[test]
fn the_value_of_the_agent_comes_before_the_one_of_the_host() {
    let host = || Some(OsString::from(r#"{"model":"$HOME"}"#));
    let none = HashMap::new();
    assert_eq!(set(&none, None).as_deref(), Some(""));
    // The host's own value is not expanded at the spawn either.
    assert_eq!(set(&none, host()).as_deref(), Some(r#"{"model":"$HOME"}"#));
    let own = HashMap::from([(CODEX_CONFIG.to_string(), "{}".to_string())]);
    assert_eq!(set(&own, host()).as_deref(), Some("{}"));
    let named = HashMap::from([(CODEX_CONFIG.to_string(), "$TROUPE_NOT_SET_1".to_string())]);
    assert_eq!(set(&named, host()).as_deref(), Some(""));
}

#[cfg(unix)]
#[test]
fn a_value_of_the_host_that_is_not_text_is_broken() {
    use std::os::unix::ffi::OsStringExt;
    let bytes = OsString::from_vec(vec![b'{', 0xff, b'}']);
    assert_eq!(set(&HashMap::new(), Some(bytes)), None);
}
