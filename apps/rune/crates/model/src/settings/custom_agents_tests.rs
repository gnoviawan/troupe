use serde_json::json;

use super::*;

#[test]
fn a_flat_config_parses_with_defaults() {
    let parsed = parse_pasted_agent_config(r#"{"name":"Internal Helper","command":"node","args":["agent.js"],"env":{"API_KEY":"$INTERNAL_API_KEY"}}"#).expect("valid");
    assert_eq!(parsed.name, "Internal Helper");
    assert_eq!(parsed.command, "node");
    assert_eq!(parsed.args, ["agent.js"]);
    assert_eq!(parsed.env["API_KEY"], "$INTERNAL_API_KEY");
    assert!(!parsed.allow_terminal);
    assert_eq!(parsed.config_id, None);
}

#[test]
fn zed_wrappers_unwrap_one_entry_and_drop_session_preferences() {
    for raw in [
        r#"{"agent_servers":{"Mine":{"command":"mine","type":"custom","default_mode":"yolo"}}}"#,
        r#"{"acp.agents":{"Mine":{"command":"mine"}}}"#,
        r#"{"acp":{"agents":{"Mine":{"command":"mine"}}},"theme":"dark"}"#,
    ] {
        let parsed = parse_pasted_agent_config(raw).expect("valid");
        assert_eq!(parsed.name, "Mine");
        assert_eq!(parsed.command, "mine");
    }
    assert_eq!(
        parse_pasted_agent_config(r#"{"agents":{"a":{"command":"a"},"b":{"command":"b"}}}"#),
        Err("Found 2 agent entries; paste one at a time.".into())
    );
    assert_eq!(parse_pasted_agent_config(r#"{"agents":{}}"#), Err("The agent map is empty.".into()));
}

#[test]
fn unknown_and_badly_typed_fields_are_rejected() {
    assert_eq!(
        parse_pasted_agent_config(r#"{"name":"x","command":"x","id":"custom-old"}"#),
        Err("Unknown field \"id\". Only configId, name, command, args, env, allowTerminal, icon are allowed.".into())
    );
    for (raw, error) in [
        (r#"{"configId":1}"#, "configId must be a string."),
        (r#"{"configId":"  "}"#, "configId cannot be empty or whitespace."),
        (r#"{"name":"x","command":"x","args":{}}"#, "args must be an array."),
        (r#"{"name":"x","command":"x","args":[1]}"#, "args must be an array of strings."),
        (r#"{"name":"x","command":"x","env":[]}"#, "env must be an object."),
        (r#"{"name":"x","command":"x","env":{"A":1}}"#, "env values must be strings."),
        (r#"{"name":"x","command":"x","allowTerminal":"yes"}"#, "allowTerminal must be a boolean."),
        (r#"{"name":"x","command":"x","icon":1}"#, "icon must be a string."),
    ] {
        assert_eq!(parse_pasted_agent_config(raw), Err(error.into()), "{raw}");
    }
}

#[test]
fn registry_entries_empty_shapes_and_raw_secrets_are_refused() {
    assert!(parse_pasted_agent_config(r#"{"type":"registry","name":"x","command":"x"}"#).unwrap_err().contains("registry/extension"));
    assert_eq!(parse_pasted_agent_config(""), Err("Paste an agent config JSON first.".into()));
    assert_eq!(parse_pasted_agent_config("[]"), Err("Agent config must be a JSON object.".into()));
    assert_eq!(parse_pasted_agent_config(r#"{"command":"x"}"#), Err("Name is required.".into()));
    assert_eq!(parse_pasted_agent_config(r#"{"name":"x"}"#), Err("Command is required.".into()));
    assert_eq!(
        parse_pasted_agent_config(r#"{"name":"n","command":"c","env":{"TOKEN":"123456789012"}}"#),
        Err("refusing to persist a raw secret for env \"TOKEN\" on agent \"n\"; store it in secure storage and reference it as $TOKEN".into())
    );
    assert!(!looks_like_secret_value("$TOKEN"));
    assert!(!looks_like_secret_value("short"));
    assert!(looks_like_secret_value("123456789012"));
}

#[test]
fn the_save_value_round_trips_the_export_shape() {
    let parsed = parse_pasted_agent_config(r#"{"configId":"mine","name":"Mine","command":"cmd","allowTerminal":true,"icon":"<svg viewBox=\"0 0 1 1\"/>"}"#).expect("valid");
    let value = parsed.save_value("custom-12345678", "mine", parsed.icon.as_deref());
    assert_eq!(
        value,
        json!({
            "id":"custom-12345678","configId":"mine","name":"Mine","command":"cmd","args":[],"env":{},"allowTerminal":true,
            "icon":"<svg viewBox=\"0 0 1 1\"/>"
        })
    );
    let no_icon = parsed.save_value("id", "mine", Some(""));
    assert!(no_icon.get("icon").is_none(), "clearing the picker removes the icon");
    assert!(confirm_prompt(false).contains("arbitrary command"));
    assert!(confirm_prompt(true).contains("terminal capability"));
}
