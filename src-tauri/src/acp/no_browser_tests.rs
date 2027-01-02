use super::*;

fn env_for(server: bool, desktop: bool, preset: &[(&str, &str)]) -> HashMap<String, String> {
    let mut env = preset
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    apply_for(&mut env, server, desktop);
    env
}

#[test]
fn a_headless_server_hides_browser_sign_in() {
    assert_eq!(env_for(true, false, &[])["NO_BROWSER"], "1");
}

#[test]
fn the_desktop_apps_server_keeps_browser_sign_in() {
    assert!(env_for(true, true, &[]).is_empty());
    assert!(env_for(false, false, &[]).is_empty());
}

#[test]
fn a_user_setting_wins() {
    let env = env_for(true, false, &[("no_browser", "")]);
    assert_eq!(env.len(), 1);
    assert_eq!(env["no_browser"], "");
}
