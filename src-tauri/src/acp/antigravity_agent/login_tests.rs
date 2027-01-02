use std::fs;

use super::*;

fn write_token(home: &Path, file: &str, body: &str) {
    let dir = home.join(AGENT_DIR);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(file), body).unwrap();
}

#[test]
fn a_home_without_token_files_is_signed_out() {
    let root = tempfile::tempdir().unwrap();
    assert_eq!(token_file_login(root.path()), Some(false));
}

#[test]
fn the_consumer_or_the_business_token_file_signs_a_home_in() {
    let root = tempfile::tempdir().unwrap();
    write_token(root.path(), TOKEN_FILE, "login");
    assert_eq!(token_file_login(root.path()), Some(true));

    let root = tempfile::tempdir().unwrap();
    write_token(root.path(), TOKEN_FILE, "");
    write_token(root.path(), BUSINESS_TOKEN_FILE, "login");
    assert_eq!(token_file_login(root.path()), Some(true));
}

#[test]
fn an_empty_token_file_is_signed_out() {
    let root = tempfile::tempdir().unwrap();
    write_token(root.path(), TOKEN_FILE, "");
    assert_eq!(token_file_login(root.path()), Some(false));
}

#[test]
fn a_token_path_that_is_not_a_file_is_unknown() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir_all(root.path().join(AGENT_DIR).join(TOKEN_FILE)).unwrap();
    assert_eq!(token_file_login(root.path()), None);
    // A confirmed login in the other file still wins.
    write_token(root.path(), BUSINESS_TOKEN_FILE, "login");
    assert_eq!(token_file_login(root.path()), Some(true));
}

#[tokio::test]
async fn logout_deletes_only_the_token_files_of_an_account_home() {
    let root = tempfile::tempdir().unwrap();
    write_token(root.path(), TOKEN_FILE, "login");
    write_token(root.path(), BUSINESS_TOKEN_FILE, "login");
    write_token(root.path(), "settings.json", "{}");
    let probe = SystemAntigravityLoginProbe::default();
    assert_eq!(probe.login_status(Some(root.path())).await, Ok(Some(true)));
    probe.logout(Some(root.path())).await.unwrap();
    assert_eq!(probe.login_status(Some(root.path())).await, Ok(Some(false)));
    assert!(root.path().join(AGENT_DIR).join("settings.json").is_file());
    // A second sign-out has nothing to delete and still succeeds.
    probe.logout(Some(root.path())).await.unwrap();
    // The host home is never signed out here.
    probe.logout(None).await.unwrap();
}

fn write_cli_token(home: &Path, file: &str) {
    let dir = home.join(links::CLI_DIR);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(file), "login").unwrap();
}

#[test]
fn each_token_file_of_the_cli_signs_a_home_in() {
    for file in [
        "antigravity-oauth-token",
        "antigravity-oauth-token-unified",
        "antigravity-oauth-token-unified-session",
    ] {
        let root = tempfile::tempdir().unwrap();
        write_cli_token(root.path(), "settings.json");
        assert_eq!(cli_token_login(root.path()), Some(false));
        write_cli_token(root.path(), file);
        assert_eq!(cli_token_login(root.path()), Some(true), "{file}");
    }
}

#[test]
fn a_status_that_could_not_be_verified_is_unknown() {
    let said = |ok, stderr: &str| {
        status_login(&runtime::Output {
            ok,
            stdout: String::new(),
            stderr: stderr.to_string(),
        })
    };
    assert_eq!(said(true, ""), Some(true));
    assert_eq!(
        said(false, "Error: not signed in; run 'agy login' to sign in"),
        Some(false)
    );
    assert_eq!(
        said(false, "Error: could not verify saved credentials: dial tcp"),
        None
    );
    assert_eq!(said(false, "unknown command"), None);
}

#[tokio::test]
async fn a_launch_reads_only_the_files_of_its_own_agent() {
    let root = tempfile::tempdir().unwrap();
    write_token(root.path(), TOKEN_FILE, "old");
    let probe = SystemAntigravityLoginProbe::default();
    let cli = runtime::cli_config("agy".to_string(), vec!["acp".to_string()]);
    let old = runtime::cli_config("agy_acp_server".to_string(), Vec::new());
    assert_eq!(
        probe.launch_login_status(root.path(), &cli).await,
        Ok(Some(false))
    );
    assert_eq!(
        probe.launch_login_status(root.path(), &old).await,
        Ok(Some(true))
    );
    write_cli_token(root.path(), "antigravity-oauth-token");
    write_cli_token(root.path(), "settings.json");
    assert_eq!(
        probe.launch_login_status(root.path(), &cli).await,
        Ok(Some(true))
    );
    probe.logout(Some(root.path())).await.unwrap();
    assert_eq!(cli_token_login(root.path()), Some(false));
    assert!(root.path().join("antigravity-cli/settings.json").is_file());
}

#[cfg(unix)]
#[tokio::test]
async fn an_old_whole_folder_link_neither_signs_in_nor_loses_the_host_login() {
    let root = tempfile::tempdir().unwrap();
    let (host, account) = (root.path().join("host"), root.path().join("account"));
    write_cli_token(&host, "antigravity-oauth-token");
    fs::create_dir_all(&account).unwrap();
    std::os::unix::fs::symlink(host.join(links::CLI_DIR), account.join(links::CLI_DIR)).unwrap();
    assert_eq!(account_cli_login(&account), Some(false));
    SystemAntigravityLoginProbe::default()
        .logout(Some(&account))
        .await
        .unwrap();
    assert_eq!(cli_token_login(&host), Some(true));
}

#[cfg(unix)]
#[tokio::test]
async fn the_host_login_comes_from_the_cli_and_is_remembered_until_forgotten() {
    use runtime::tests::{calls, fake_cli, steer};
    let root = tempfile::tempdir().unwrap();
    if fake_cli(root.path()).is_none() {
        return;
    }
    let runtime = Arc::new(Runtime::new(root.path().join("install"), || None));
    let probe = SystemAntigravityLoginProbe::new(runtime);
    let dir = root.path().join("host");
    let agent = probe.agent().await.unwrap();
    steer(root.path(), "status", "in");
    assert_eq!(probe.host_cli_login(&agent, &dir).await, Some(true));
    steer(root.path(), "status", "out");
    assert_eq!(probe.login_status(None).await, Ok(Some(true)));
    assert_eq!(calls(root.path()).matches("login --status").count(), 1);
    probe.forget();
    assert_eq!(probe.host_cli_login(&agent, &dir).await, Some(false));
    probe.forget();
    steer(root.path(), "status", "offline");
    assert_eq!(probe.host_cli_login(&agent, &dir).await, None);
    probe.forget();
    write_cli_token(&dir, "antigravity-oauth-token");
    assert_eq!(probe.host_cli_login(&agent, &dir).await, Some(true));
}
