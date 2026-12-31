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

/// A secret does not need a space before it: Japanese and Chinese have none, and a log may hold an escaped line
/// break (#3209).
#[test]
fn a_secret_is_masked_right_after_a_letter_digit_or_escaped_line_break() {
    let shapes = [
        "https://me:hunter2-secret@example.com",
        "Bearer hunter2-secret-0123",
        "sk-hunter2-secret-0123456789",
        "sk_live_hunter2secret0123456789",
        "ghp_hunter2secret0123456789",
        "Cookie: a=hunter2-secret",
        "curl -u me:hunter2-secret",
    ];
    for before in ["日", "é", "1", "_", "\\n"] {
        for shape in shapes {
            let masked = redact_line(&format!("{before}{shape}"));
            assert!(masked.starts_with(before) && masked.contains(MASK), "{before}{shape}: {masked}");
            assert!(!masked.contains("secret"), "{before}{shape}: {masked}");
        }
    }
    for before in ["日", "\\n", "(", "\""] {
        for flag in ["--password hunter2-secret", "-u me:hunter2-secret", "--user=me:hunter2-secret"] {
            let masked = redact_line(&format!("{before}{flag}"));
            assert!(masked.contains(MASK) && !masked.contains("secret"), "{before}{flag}: {masked}");
        }
    }
    // Right after an ordinary letter too, except for a flag. A short `sk-` needs a digit there.
    for shape in shapes {
        let masked = redact_line(&format!("a{shape}"));
        assert!(masked.contains(MASK), "a{shape}: {masked}");
        assert!(!masked.contains("hunter2-secret") && !masked.contains("hunter2secret"), "a{shape}: {masked}");
    }
    // Anywhere else a short `sk-` needs no digit.
    for before in ["", " ", "日", "é", "1", "_", "\\n"] {
        assert_eq!(redact_line(&format!("{before}sk-hiddenhiddenhiddenhidden")), format!("{before}[redacted]"));
    }
    // A word that ends like a prefix doesn't hide the key behind it.
    for key in ["sk-hiddenhiddenhiddenhidden", "ghp_hiddenhiddenhiddenhidden", "xoxb-hiddenhiddenhidden"] {
        assert_eq!(redact_line(&format!("task-{key}")), "task-[redacted]");
    }
    // A word that ends like a prefix is no secret.
    for plain in ["task-force-for-the-new-release", "the disk-usage-analysis-tool failed", "a 1-token limit", "non-user me:you"] {
        assert_eq!(redact_line(plain), plain);
    }
}

/// A password on a command line is one too.
#[test]
fn a_password_flag_and_a_user_flag_are_masked() {
    assert_eq!(redact_line("psql --password hunter2 -h db"), "psql --password [redacted] -h db");
    assert_eq!(redact_line("curl -u me:hunter2 https://x.test"), "curl -u me:[redacted] https://x.test");
    assert_eq!(redact_line("curl --user 'me:hunter 2' x"), "curl --user 'me:[redacted]' x");
    assert_eq!(redact_line("docker run -u 1000 image"), "docker run -u 1000 image");
}

/// A bug report is public, so it needs every mask the host has. The two copies once drifted apart, and passwords in
/// command lines went out unmasked: a change to one now has to reach the other.
#[test]
fn the_masks_are_the_hosts() {
    let patterns = |source: &str| -> Vec<(String, String)> {
        source
            .split("\nstatic ")
            .skip(1)
            .filter_map(|part| {
                let name = part.split(':').next()?.to_owned();
                let pattern = part.split_once("Regex::new(")?.1.split_once(".expect(")?.0;
                Some((name, pattern.split_whitespace().collect()))
            })
            .collect()
    };
    let host = patterns(include_str!("../../../../../../src-tauri/src/acp/manager/stderr_ring.rs"));
    let ours = patterns(include_str!("redact.rs"));
    assert!(host.len() >= 7, "the host's patterns are found: {host:?}");
    assert_eq!(ours, host);
}

/// JSON inside JSON, as in a logged request or a Debug print: its quotes are `\"`.
#[test]
fn a_secret_in_escaped_quotes_is_masked_whole() {
    for (line, masked) in [
        (r#"psql --password \"one two\" -h db"#, r"psql --password [redacted] -h db"),
        (r#"curl -u \"me:one two\" -v"#, r#"curl -u \"me:[redacted]\" -v"#),
        (r#"curl -u me:\"one two\" -v"#, r"curl -u me:[redacted] -v"),
        (r#"{\"password\": \"one two\", \"a\": 1}"#, r#"{\"password\": [redacted], \"a\": 1}"#),
        // The password is `one" two`.
        (r#"{\"password\": \"one\\\" two\", \"a\": 1}"#, r#"{\"password\": [redacted], \"a\": 1}"#),
        (r#"{\"api_key\":\"one\",\"a\":1}"#, r#"{\"api_key\":[redacted],\"a\":1}"#),
        (r#"{\"max_tokens\": 4096, \"a\": \"b c\"}"#, r#"{\"max_tokens\": 4096, \"a\": \"b c\"}"#),
        (r#"curl -u \"me:\" -v"#, r#"curl -u \"me:\" -v"#),
        // Text right behind the closing quote belongs to the password.
        (r#"tool --password=\"\"hunter2 -v"#, "tool --password=[redacted] -v"),
        (r#"tool --password=\"one\"two -v"#, "tool --password=[redacted] -v"),
        (r#"{\"Cookie\": \"id=one; id=two\"}"#, r#"{\"Cookie\": [redacted]"#),
    ] {
        assert_eq!(redact_line(line), masked);
    }
}

/// A password of quote characters alone is still a password; an empty one has nothing to mask.
#[test]
fn a_password_of_quotes_is_masked_and_an_empty_one_is_not() {
    for (line, masked) in [
        (r#"curl -u "bob:''" x"#, r#"curl -u "bob:[redacted]" x"#),
        (r#"curl -u 'bob:"' x"#, "curl -u 'bob:[redacted]' x"),
        ("curl -u bob: x", "curl -u bob: x"),
        (r#"curl -u "bob:" x"#, r#"curl -u "bob:" x"#),
        ("curl -u bob:'' x", "curl -u bob:'' x"),
    ] {
        assert_eq!(redact_line(line), masked);
    }
}

/// A password with a space or an escaped quote in it is masked to its end.
#[test]
fn a_quoted_password_is_masked_whole() {
    for (line, masked) in [
        (r#"psql --password "one\" two" -h db"#, "psql --password [redacted] -h db"),
        (r"psql --password one\ two -h db", "psql --password [redacted] -h db"),
        (r#"psql --password one" two" -h db"#, "psql --password [redacted] -h db"),
        (r#"{"password": "one\" two", "port": 1}"#, r#"{"password": [redacted], "port": 1}"#),
    ] {
        assert_eq!(redact_line(line), masked);
    }
}
