use super::*;

fn sign_in(config: AgentConfig) -> (AntigravityAgentService, Arc<SignIn>) {
    let service = AntigravityAgentService::without_host_state();
    let id = AgentId("a1".to_string());
    service.add_sign_in(&id, "ab12", config, true, |_| true);
    let sign_in = service.sign_in(&id).unwrap();
    (service, sign_in)
}

fn cli() -> AgentConfig {
    runtime::cli_config("agy".to_string(), vec!["acp".to_string()])
}

#[test]
fn only_a_google_https_link_is_shown() {
    let link = "https://accounts.google.com/o/oauth2/auth?state=x";
    assert_eq!(sign_in_link(&format!("  {link}\n")).as_deref(), Some(link));
    for line in [
        "Open this link in a browser to log in with Google:",
        "http://accounts.google.com/a",
        "https://google.com.evil.test/a",
        "https://evilgoogle.com/a",
    ] {
        assert_eq!(sign_in_link(line), None, "{line}");
    }
}

#[test]
fn a_code_is_one_word_or_an_https_address() {
    assert_eq!(clean_code("  4/0AbC-d_e \n"), Ok("4/0AbC-d_e"));
    let landed = "https://antigravity.google/oauth-callback?state=x&code=4/0A";
    assert_eq!(clean_code(landed), Ok(landed));
    for bad in ["", "   ", "two words", "a\nb", "http://x.test/?code=1"] {
        assert!(clean_code(bad).is_err(), "{bad:?}");
    }
    assert!(clean_code(&"a".repeat(MAX_CODE_CHARS + 1)).is_err());
}

#[test]
fn the_old_server_has_no_code_flow() {
    let (_, old) = sign_in(runtime::cli_config("agy_acp_server".to_string(), vec![]));
    assert!(!old.link);
    assert!(sign_in(cli()).1.link);
}

#[test]
fn ending_a_sign_in_cancels_it() {
    let (service, sign_in) = sign_in(cli());
    assert!(sign_in.deliver("good").is_err());
    let id = AgentId("a1".to_string());
    service.end_sign_in(&id);
    assert!(sign_in.cancelled.is_cancelled());
    assert!(service.sign_in(&id).is_none());
}

#[cfg(unix)]
async fn flow(sign_in: &SignIn, code: &str) -> Result<(), String> {
    sign_in
        .run_code_flow(|link| {
            assert!(link.starts_with("https://accounts.google.com/"));
            assert!(sign_in.deliver(" ").is_err());
            sign_in.deliver(code).unwrap();
            assert!(sign_in.deliver(code).is_err(), "one code per sign-in");
        })
        .await
}

#[cfg(unix)]
#[tokio::test]
async fn the_code_flow_signs_in_the_home_of_the_account() {
    let root = tempfile::tempdir().unwrap();
    let Some(mut config) = runtime::tests::fake_cli(root.path()) else {
        return;
    };
    let home = root.path().join("home");
    config.args = runtime::with_gemini_dir(&config.args, home.to_str().unwrap());
    super::super::apply_managed_home_env(&mut config);
    let (_, sign_in) = sign_in(config);

    assert_eq!(flow(&sign_in, "bad").await, Err(REFUSED.to_string()));
    assert_eq!(flow(&sign_in, "good").await, Ok(()));
    assert!(home
        .join("antigravity-cli/antigravity-oauth-token")
        .is_file());

    runtime::tests::steer(root.path(), "nolink", "1");
    assert_eq!(flow(&sign_in, "good").await, Err(NO_LINK.to_string()));
}

#[test]
fn a_host_without_a_browser_points_to_the_code_flow() {
    let said = explain("No browser is available here (no display).".to_string());
    assert!(said.contains("Sign in with a code"), "{said}");
    assert_eq!(explain("other".to_string()), "other");
}
