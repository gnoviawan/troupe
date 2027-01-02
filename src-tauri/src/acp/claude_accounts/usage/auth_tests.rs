use super::*;
use crate::acp::claude_accounts::usage::parse_probe_output;

#[test]
fn credentials_of_every_kind_count_as_a_login() {
    for output in [
        r#"{"loggedIn":true,"authMethod":"oauth_token","apiProvider":"firstParty"}"#,
        r#"{"loggedIn":true,"authMethod":"api_key","apiProvider":"firstParty","apiKeySource":"ANTHROPIC_API_KEY"}"#,
        r#"{"loggedIn":true,"authMethod":"third_party","apiProvider":"bedrock"}"#,
        r#"{"loggedIn":false,"apiProvider":"vertex"}"#,
        r#"{"loggedIn":false,"apiProvider":"firstParty","apiKeySource":"apiKeyHelper"}"#,
        "{\n  \"loggedIn\": true,\n  \"email\": \"me@example.com\"\n}\n",
    ] {
        assert_eq!(parse_login_state(output), Some(true), "{output}");
    }
}

#[test]
fn no_login_and_unreadable_output_differ() {
    assert_eq!(
        parse_login_state(r#"{"loggedIn":false,"authMethod":"none","apiProvider":"firstParty"}"#),
        Some(false)
    );
    for output in ["", "Not logged in", "[]", r#"{"loggedIn":"yes"}"#] {
        assert_eq!(parse_login_state(output), None, "{output}");
    }
}

#[test]
fn only_a_confirmed_login_turns_signed_out_into_unavailable() {
    let read = parse_probe_output(
        "a1",
        r#"{"subscription_type":null,"rate_limits_available":false,"rate_limits":null}"#,
        7,
    );
    let confirmed = confirm_signed_out(read.clone(), Some(true));
    assert_eq!(confirmed.status, ClaudeUsageStatus::Unavailable);
    assert_eq!(confirmed.account_id, "a1");
    assert_eq!(confirmed.checked_at, 7);
    assert_eq!(confirm_signed_out(read.clone(), Some(false)), read);
    assert_eq!(confirm_signed_out(read.clone(), None), read);

    let failed = ClaudeAccountUsage::error("a1", "nope", 7);
    assert_eq!(confirm_signed_out(failed.clone(), Some(true)), failed);
}
