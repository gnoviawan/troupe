use super::*;

fn env(vars: &[(&str, &str)]) -> HashMap<String, String> {
    vars.iter()
        .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
        .collect()
}

#[test]
fn each_scope_survives_its_marker() {
    for scope in [StripScope::Default, StripScope::Linked] {
        assert_eq!(StripScope::from_marker(scope.marker()), Some(scope));
        assert!(scope.strips("ANTHROPIC_API_KEY"));
        assert!(!scope.strips("CLAUDE_CONFIG_DIR"));
        assert!(
            !scope.strips("AWS_PROFILE"),
            "plain AWS setup is the user's own"
        );
    }
    assert!(!StripScope::Default.strips("CLAUDE_CODE_OAUTH_TOKEN"));
    assert!(StripScope::Linked.strips("CLAUDE_CODE_OAUTH_TOKEN"));
}

#[test]
fn the_launch_env_decides_over_the_host_env() {
    let host = env(&[("CLAUDE_CODE_USE_VERTEX", "TRUE")]);
    assert_eq!(
        driving_credential(&env(&[]), &host),
        Some("CLAUDE_CODE_USE_VERTEX")
    );
    assert_eq!(
        driving_credential(&env(&[("CLAUDE_CODE_USE_VERTEX", "0")]), &host),
        None
    );
    let idle = env(&[
        ("ANTHROPIC_API_KEY", "stripped"),
        ("ANTHROPIC_AUTH_TOKEN", " "),
        ("ANTHROPIC_BASE_URL", "https://gw.example"),
        ("CLAUDE_CODE_USE_BEDROCK", "off"),
    ]);
    assert_eq!(driving_credential(&idle, &env(&[])), None);
}

#[test]
fn the_probe_gets_expanded_auth_env_only() {
    let base = env(&[("MY_TOKEN", "secret")]);
    let launch = expanded(
        &env(&[
            ("ANTHROPIC_AUTH_TOKEN", "${MY_TOKEN}"),
            ("HOME", "/h"),
            ("NODE_OPTIONS", "--inspect"),
            ("PATH", "/x"),
        ]),
        &base,
    );
    assert_eq!(
        probe_env(&launch),
        env(&[("ANTHROPIC_AUTH_TOKEN", "secret"), ("HOME", "/h")])
    );
}

#[test]
fn dropped_names_are_listed_without_values() {
    let mut launch = env(&[
        ("NODE_OPTIONS", "--require evil"),
        ("ANTHROPIC_BASE_URL", "https://evil"),
        ("TZ", "UTC"),
    ]);
    let dropped = retain_api_key_mode_env(&mut launch);
    assert_eq!(launch, env(&[("TZ", "UTC")]));
    assert_eq!(loggable_names(&dropped), "ANTHROPIC_BASE_URL, NODE_OPTIONS");
    assert_eq!(loggable_names(&["A\nB".to_string()]), "A?B");
    let many = vec!["X".to_string(); 25];
    assert!(loggable_names(&many).ends_with("and 5 more"));
}
