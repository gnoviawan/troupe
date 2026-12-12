//! The host's redaction rules, ported: the same masks over the same shapes, so a crash report
//! carries exactly what the collected diagnostics would.

use super::{
    redact_line, redact_text_with_home, replace_path_with_tilde, scrub_home, MASK,
};

#[test]
fn a_named_secret_is_masked_and_a_token_count_is_not() {
    assert_eq!(redact_line("db password=hunter2 ok"), "db password=[redacted] ok");
    assert_eq!(redact_line("token: abc123"), "token: [redacted]");
    assert_eq!(redact_line(r#"{"access_token": "abc.def.ghi-123456"}"#), r#"{"access_token": [redacted]}"#);
    assert_eq!(
        redact_line("ANTHROPIC_API_KEY=sk-ant-api03-0123456789abcdef0123"),
        "ANTHROPIC_API_KEY=[redacted]"
    );
    assert_eq!(redact_line("max_tokens=4096"), "max_tokens=4096");
}

#[test]
fn a_bearer_value_cookie_url_password_and_key_shape_are_masked() {
    assert_eq!(redact_line("auth: Bearer abcdef0123456789"), "auth: Bearer [redacted]");
    assert_eq!(redact_line("Basic dXNlcjpwYXNzd29yZA=="), "Basic [redacted]");
    assert_eq!(
        redact_line("Set-Cookie: session=7c1e0a9b2d4f; HttpOnly"),
        "Set-Cookie: [redacted]"
    );
    assert_eq!(
        redact_line("postgres://user:secret@db.internal:5432/troupe"),
        "postgres://user:[redacted]@db.internal:5432/troupe"
    );
    let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";
    assert_eq!(redact_line(&format!("jwt {jwt}")), "jwt [redacted]");
    assert!(redact_line("using ghp_0123456789abcdefghij0123456789abcdef now").contains(MASK));
}

#[test]
fn ordinary_diagnostics_survive_redaction() {
    let line = "Error: Cannot find module '/opt/agent/dist/index.js' (code MODULE_NOT_FOUND)";
    assert_eq!(redact_line(line), line);
    let line = "token budget exceeded for this request";
    assert_eq!(redact_line(line), line);
}

#[test]
fn home_scrub_respects_path_boundaries() {
    assert_eq!(
        scrub_home("a /home/tester/x b /home/tester2/y c /home/tester.", Some("/home/tester")),
        "a ~/x b /home/tester2/y c /home/tester."
    );
    // `/var/home/tester` is a longer path, not the home dir.
    assert_eq!(
        scrub_home(
            "see /var/home/tester/x and /home/tester/y or x/home/tester/z",
            Some("/home/tester")
        ),
        "see /var/home/tester/x and ~/y or x/home/tester/z"
    );
    assert_eq!(
        replace_path_with_tilde("a/home/u b /home/u c /home/u2 d home/u", "/home/u"),
        "a/home/u b ~ c /home/u2 d home/u"
    );
    assert_eq!(replace_path_with_tilde("x", ""), "x");
}

#[test]
fn home_scrub_handles_windows_separators() {
    assert_eq!(
        scrub_home(
            "x C:\\Users\\tester\\docs y C:/Users/tester/docs",
            Some("C:\\Users\\tester")
        ),
        "x ~\\docs y ~/docs"
    );
}

#[test]
fn the_home_aliases_become_tilde() {
    assert_eq!(
        scrub_home("cd /home/tester/projects/x && ls $HOME ${HOME}/y %USERPROFILE%\\z", Some("/home/tester")),
        "cd ~/projects/x && ls ~ ~/y ~\\z"
    );
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn home_scrub_covers_case_variants_on_case_insensitive_filesystems() {
    assert_eq!(
        scrub_home(
            "a C:\\Users\\Tester\\x b c:\\users\\tester\\y C:/USERS/TESTER/z",
            Some("C:\\Users\\Tester")
        ),
        "a ~\\x b ~\\y ~/z"
    );
    assert_eq!(scrub_home("/VAR/HOME/TESTER/x /home/tester/y", Some("/home/tester")), "/VAR/HOME/TESTER/x ~/y");
    // Env-var aliases stay case-sensitive — shells are.
    assert_eq!(scrub_home("x $home ${home} y", Some("/home/tester")), "x $home ${home} y");
}

#[test]
fn a_whole_text_takes_both_masks_line_by_line() {
    let text = concat!(
        "Troupe closed unexpectedly\n",
        "db password=hunter2 ok\n",
        "auth: Bearer abcdef0123456789\n",
        "cd /home/tester/projects/x && ls $HOME ${HOME}/y %USERPROFILE%\\z\n",
    );
    let out = redact_text_with_home(text, Some("/home/tester"));
    assert!(out.contains("password=[redacted]"), "{out}");
    assert!(out.contains("Bearer [redacted]"), "{out}");
    assert!(out.contains("~/projects/x"), "{out}");
    assert!(out.contains("ls ~ ~/y ~\\z"), "{out}");
    for secret in [
        "hunter2",
        "abcdef0123456789",
        "/home/tester",
        "$HOME",
        "%USERPROFILE%",
    ] {
        assert!(!out.contains(secret), "redaction left {secret} in:\n{out}");
    }
    assert_eq!(
        out.lines().count(),
        4,
        "every line is kept, including the last"
    );
}

#[test]
fn a_null_home_still_masks_secrets_and_aliases() {
    let out = redact_text_with_home("password=hunter2 $HOME/x", None);
    assert_eq!(out, "password=[redacted] ~/x");
}
