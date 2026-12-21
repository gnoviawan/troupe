use super::scrub::{message, scrub_with_home, MAX_CHARS};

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

#[test]
fn an_error_message_loses_paths_hosts_ids_and_secrets() {
    let cases = [
        (
            "failed to open /Users/alice/code/secret-repo/notes.md for alice@example.com",
            "failed to open <home> for <email>",
        ),
        (
            "open /srv/repos/secret-proj/src/main.rs failed",
            "open <path> failed",
        ),
        (r"D:\work\secret\main.rs missing", "<path> missing"),
        (
            "GET https://my.host.internal:8443/api/x failed",
            "GET https://<host>/api/x failed",
        ),
        ("connect 192.168.1.20:22 refused", "connect <ip>:22 refused"),
        (
            "session 6f1c2a52-6f2e-4e43-9d4b-3f1f0e6e2a11 gone",
            "session <id> gone",
        ),
        (
            "api_key=sk-abcdefghijklmnop1234 rejected",
            "api_key=[redacted] rejected",
        ),
        (
            "token abcd1234efgh5678ijkl9012mnop3456qrst",
            "token <token>",
        ),
        (
            "connect to devbox.corp.internal:22 failed",
            "connect to <host>:22 failed",
        ),
        ("peer [fe80::1ff:fe23:4567:890a]:22", "peer <ip>:22"),
        ("ssh alice@devbox: denied", "ssh <email>: denied"),
        ("read `/srv/repos/acme-secret/main.rs`", "read `<path>`"),
        ("cwd:/srv/acme-secret", "cwd:<path>"),
        (
            "load file:///srv/repos/acme-secret/x.js",
            "load file://<path>",
        ),
        ("D:/work/acme-secret/x.rs", "<path>"),
        ("open ~/code/acme-secret/x.rs", "open <home>"),
    ];
    for (input, expected) in cases {
        assert_eq!(message(input).as_str(), expected, "{input}");
    }
}

#[test]
fn source_names_and_relative_paths_survive_the_message_scrub() {
    for text in [
        "termul_manager_lib::acp::manager::driver::run_agent::{{closure}}",
        "src-tauri/src/acp/mod.rs",
        "tokio-1.47.1/src/runtime/task/harness.rs",
        "assets/index-abc.js",
        "index [0] out of range, panicked at src/lib.rs:12:5",
        "std::panicking::try::do_call",
        "called `Result::unwrap()` on an `Err` value: Os { code: 2, kind: NotFound }",
    ] {
        assert_eq!(message(text).as_str(), text);
    }
}

#[test]
fn an_error_message_is_cut_to_the_worker_string_limit() {
    let long = "x".repeat(MAX_CHARS + 100);
    assert_eq!(message(&long).as_str(), "x".repeat(MAX_CHARS));
}
