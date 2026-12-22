use super::scrub::{message, scrub_with_roots, Roots, MAX_UTF16_UNITS};

fn scrub_with_home(text: &str, home: Option<&str>) -> String {
    scrub_with_roots(text, &Roots::new(home, &[]))
}

fn scrubbed(text: &str) -> String {
    message(text, &Roots::default()).as_str().to_string()
}

#[test]
fn home_paths_become_the_home_placeholder() {
    let cases = [
        (
            "panicked at /Users/alice/code/secret-repo/src/main.rs:12:5",
            "panicked at <home>:12:5",
        ),
        ("open /home/bob/.ssh/id_rsa failed", "open <home>"),
        ("cwd=/root/work/app", "cwd=<home>"),
        (
            r"C:\Users\carol\AppData\Local\Troupe\log.txt: missing",
            "<home>: missing",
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
        "state at <home>"
    );
}

#[test]
fn a_home_or_project_folder_with_spaces_is_masked_whole() {
    let windows = Roots::new(Some(r"C:\Users\Alice Smith"), &[]);
    let linux = Roots::new(Some("/home/al ice"), &["/home/al ice/My Project"]);
    let mac = Roots::new(Some("/Users/a b"), &[]);
    let cases = [
        (
            &windows,
            r"cannot read C:\Users\Alice Smith\Documents\Acme\plan.docx",
            "cannot read <home>",
        ),
        (
            &windows,
            r"cannot read c:/users/alice smith/Documents/plan.docx: denied",
            "cannot read <home>: denied",
        ),
        (
            &linux,
            "panicked at /home/al ice/My Project/x.rs:12:5",
            "panicked at <project>:12:5",
        ),
        (
            &linux,
            "open /home/al ice/notes/q3 plan.md failed",
            "open <home>",
        ),
        (&linux, "user /home/al icecream stays a path", "user <home>"),
        (
            &mac,
            "open '/Users/a b/Library/Application Support/x.db'",
            "open '<home>'",
        ),
    ];
    for (roots, input, expected) in cases {
        assert_eq!(message(input, roots).as_str(), expected, "{input}");
    }
}

#[test]
fn a_path_with_spaces_is_masked_up_to_its_end_without_a_known_root() {
    let cases = [
        (
            "failed to open /home/alice/My Projects/acme roadmap/plan.md",
            "failed to open <home>",
        ),
        (
            "failed to open /srv/work/Acme Corp/Q3 layoffs.xlsx: denied",
            "failed to open <path>: denied",
        ),
        (
            r"cannot read C:\Users\Alice Smith\Documents\Acme\plan.docx",
            "cannot read <home>",
        ),
        ("load (/Users/a b/x.js)", "load (<home>)"),
        ("cd ~/My Documents/acme", "cd <home>"),
    ];
    for (input, expected) in cases {
        assert_eq!(scrubbed(input), expected, "{input}");
    }
}

#[test]
fn a_path_does_not_end_at_a_bracket_comma_apostrophe_or_earlier_mask() {
    let cases = [
        (
            r"open \\192.168.1.5\Team Share\Acme Corp\plan.docx",
            "open <path>",
        ),
        (
            r"open \\nas.local\Team Share\Acme Corp\plan.docx",
            "open <path>",
        ),
        (
            r"open \\nas.corp\Team Share\Acme Corp\plan.docx",
            "open <path>",
        ),
        (
            "open /home/alice/Downloads/deal (1)/Acme plan.docx",
            "open <home>",
        ),
        (
            r"open C:\Program Files (x86)\Acme Corp\plan.docx",
            "open <path>",
        ),
        (
            "open /Users/alice/Alice's Stuff/Acme plan.docx",
            "open <home>",
        ),
        ("open /srv/Acme, Inc/plan.docx", "open <path>"),
        ("open //192.168.1.5/Team Share/plan.docx", "open <path>"),
        ("open //nas.local/Team Share/plan.docx", "open <path>"),
        ("load file://nas.local/Team Share/Acme.js", "load file:<path>"),
        ("open /srv/10.0.0.5/Acme/al@example.com/plan.docx", "open <path>"),
        ("open /srv/Acme, 10.0.0.5 old/plan.docx", "open <path>"),
        ("open /home/alice/deal (1) Acme.docx: denied", "open <home>: denied"),
        ("cd /home/alice/Alice's Stuff", "cd <home>"),
        ("open /Проекты/Acme/plan.docx", "open <path>"),
        ("open ~alice/Acme plan.docx", "open <home>"),
        ("open $HOME/Acme plan.docx", "open <home>"),
        (r"open %USERPROFILE%\Acme plan.docx", "open <home>"),
        ("open '/srv/Acme Corp/x.js' (os error 2)", "open '<path>' (os error 2)"),
    ];
    for (input, expected) in cases {
        assert_eq!(scrubbed(input), expected, "{input}");
    }
}

#[test]
fn a_sibling_whose_name_extends_a_known_root_is_masked_whole() {
    let plain = Roots::new(Some("/home/al"), &["/srv/proj"]);
    let cases = [
        (&plain, "open /srv/proj copy/Acme.rs", "open <project>"),
        (&plain, "open /srv/proj (old)/Acme.rs: denied", "open <project>: denied"),
        (&plain, "open /srv/proj Acme notes.docx", "open <project>"),
        (&plain, "open /srv/proj@2/Acme.rs", "open <project>"),
        (&plain, "open /srv/proj+wip/Acme.rs: denied", "open <project>: denied"),
        (&plain, "open /home/al (2)/Acme/x.rs", "open <home>"),
        (&plain, "cwd /srv/proj is gone", "cwd <project> is gone"),
        (&plain, "open '/srv/proj' (os error 2)", "open '<project>' (os error 2)"),
    ];
    for (roots, input, expected) in cases {
        assert_eq!(message(input, roots).as_str(), expected, "{input}");
    }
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
            "failed to open <home> <email>",
        ),
        ("open /srv/repos/secret-proj/src/main.rs: denied", "open <path>: denied"),
        (r"D:\work\secret\main.rs: missing", "<path>: missing"),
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
        assert_eq!(scrubbed(input), expected, "{input}");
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
        assert_eq!(scrubbed(text), text);
    }
}

#[test]
fn an_error_message_is_cut_to_the_worker_string_limit_in_utf16_units() {
    let long = "x".repeat(MAX_UTF16_UNITS + 100);
    assert_eq!(scrubbed(&long), "x".repeat(MAX_UTF16_UNITS));

    let emoji = scrubbed(&"\u{1F600}".repeat(MAX_UTF16_UNITS));
    assert_eq!(emoji.encode_utf16().count(), MAX_UTF16_UNITS);
    assert_eq!(emoji, "\u{1F600}".repeat(MAX_UTF16_UNITS / 2));
}
