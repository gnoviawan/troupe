use super::scrub::scrub_with_home;

#[test]
fn home_paths_become_the_home_placeholder() {
    let cases = [
        (
            "panicked at /Users/alice/code/secret-repo/src/main.rs:12:5",
            "panicked at <home>:12:5",
        ),
        ("open /home/bob/.ssh/id_rsa failed", "open <home> failed"),
        ("cwd=/root/work/app", "cwd=<home>"),
        (
            r"C:\Users\carol\AppData\Local\Troupe\log.txt missing",
            "<home> missing",
        ),
    ];
    for (input, expected) in cases {
        assert_eq!(scrub_with_home(input, None), expected, "{input}");
    }
}

#[test]
fn the_process_home_is_scrubbed_even_outside_the_usual_roots() {
    assert_eq!(
        scrub_with_home(
            "state at /var/lib/troupe/state.json",
            Some("/var/lib/troupe")
        ),
        "state at <home>/state.json"
    );
}

#[test]
fn emails_become_the_email_placeholder() {
    assert_eq!(
        scrub_with_home("author jane.doe+ci@example.co.uk pushed", None),
        "author <email> pushed"
    );
}

#[test]
fn bearer_and_github_tokens_become_fixed_placeholders() {
    let cases = [
        (
            "Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.payload.sig",
            "Authorization: Bearer <token>",
        ),
        (
            "authorization: bearer abc123",
            "authorization: Bearer <token>",
        ),
        (
            "token ghp_aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789 leaked",
            "token <github-token> leaked",
        ),
        (
            "github_pat_11ABCDEFG0123456789_abcdefghijklmnop",
            "<github-token>",
        ),
        ("gho_abcdefghij1234567890", "<github-token>"),
    ];
    for (input, expected) in cases {
        assert_eq!(scrub_with_home(input, None), expected, "{input}");
    }
}

#[test]
fn text_without_secrets_is_unchanged() {
    let text = "thread 'tokio-runtime-worker' panicked at src/telemetry/mod.rs:40:9";
    assert_eq!(scrub_with_home(text, None), text);
}
