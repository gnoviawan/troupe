use super::*;

fn read(value: Option<String>) -> Option<Value> {
    value.map(|value| serde_json::from_str(&value).unwrap())
}

#[test]
fn the_search_and_the_apps_go_off_and_all_else_stays() {
    let off = json!({
        "web_search": "disabled",
        "features": { "apps": false, "connectors": false },
    });
    assert_eq!(read(closed("")), Some(off.clone()));
    assert_eq!(read(closed("{}")), Some(off.clone()));
    assert_eq!(read(closed(r#"{"features": {}}"#)), Some(off));
    let filled = r#"{
        "web_search": "live",
        "features": {"apps": true, "connectors": true, "plugins": true},
        "features.apps": true,
        "features.connectors": true,
        "features.memories": true,
        "mcp_servers": {"a": {"env": {"K": "$5 50%"}}}
    }"#;
    let value = closed(filled).unwrap();
    assert!(!value.contains(['$', '%']), "the spawn would expand it");
    assert_eq!(
        read(Some(value)),
        Some(json!({
            "web_search": "disabled",
            "features": { "apps": false, "connectors": false, "plugins": true },
            "features.memories": true,
            "mcp_servers": { "a": { "env": { "K": "$5 50%" } } },
        }))
    );
    for broken in [
        "{",
        " ",
        "null",
        "[]",
        "\"live\"",
        "web_search = \"live\"",
        r#"{"features": null}"#,
        r#"{"features": true}"#,
        r#"{"features": ["apps"]}"#,
    ] {
        assert_eq!(closed(broken), None, "{broken}");
    }
}

#[test]
fn the_value_of_the_agent_comes_before_the_one_of_the_host() {
    let host = || Some(OsString::from(r#"{"model":"$HOME"}"#));
    assert_eq!(set(None, None).as_deref(), Some(""));
    // The host's own value is not expanded at the spawn either.
    assert_eq!(set(None, host()).as_deref(), Some(r#"{"model":"$HOME"}"#));
    let own = |value: &str| set(Some(value.to_string()), host());
    assert_eq!(own("{}").as_deref(), Some("{}"));
    assert_eq!(own("$TROUPE_NOT_SET_1").as_deref(), Some(""));
}

#[cfg(unix)]
#[test]
fn a_value_of_the_host_that_is_not_text_is_broken() {
    use std::os::unix::ffi::OsStringExt;
    let bytes = OsString::from_vec(vec![b'{', 0xff, b'}']);
    assert_eq!(set(None, Some(bytes)), None);
}

#[test]
fn a_name_in_other_letter_case_is_taken_too_where_that_is_one_variable() {
    let env = |names: &[&str]| -> HashMap<String, String> {
        let entry = |name: &&str| (name.to_string(), format!("of {name}"));
        names.iter().map(entry).collect()
    };
    let other = env(&["PATH"]);
    let rows: [(&[&str], Option<&str>); 4] = [
        (&["PATH"], None),
        (&["PATH", "Codex_Config"], Some("of Codex_Config")),
        (
            &["PATH", "codex_config", "Codex_Config"],
            Some("of Codex_Config"),
        ),
        (
            &["PATH", "CODEX_CONFIG", "Codex_Config"],
            Some("of CODEX_CONFIG"),
        ),
    ];
    for (names, value) in rows {
        let mut set = env(names);
        assert_eq!(take_own(&mut set, true).as_deref(), value, "{names:?}");
        assert_eq!(set, other, "{names:?}");
    }
    // Elsewhere it is another variable.
    let mut set = env(&["CODEX_CONFIG", "Codex_Config"]);
    assert_eq!(
        take_own(&mut set, false).as_deref(),
        Some("of CODEX_CONFIG")
    );
    assert_eq!(set, env(&["Codex_Config"]));
}
