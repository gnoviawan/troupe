use super::*;

#[test]
fn ring_keeps_only_the_newest_lines() {
    let ring = StderrRing::new(true);
    for n in 0..(MAX_LINES + 5) {
        ring.push(&format!("line {n}"));
    }
    let tail = ring.tail();
    let lines: Vec<&str> = tail.lines().collect();
    assert_eq!(lines.len(), MAX_LINES);
    assert_eq!(lines.first().copied(), Some("line 5"));
    assert_eq!(
        lines.last().copied(),
        Some(format!("line {}", MAX_LINES + 4).as_str())
    );
}

#[test]
fn ring_stays_inside_the_byte_bound() {
    let ring = StderrRing::new(true);
    let line = "x".repeat(MAX_LINE_BYTES);
    for _ in 0..MAX_LINES {
        ring.push(&line);
    }
    assert!(ring.tail().len() <= MAX_BYTES + MAX_LINES);
    assert!(ring.lines.lock().bytes <= MAX_BYTES);
}

#[test]
fn one_long_line_is_cut_on_a_character_boundary() {
    let ring = StderrRing::new(true);
    ring.push(&"é".repeat(MAX_LINE_BYTES));
    let tail = ring.tail();
    assert!(tail.len() <= MAX_LINE_BYTES);
    assert!(tail.chars().all(|c| c == 'é'));
}

#[test]
fn blank_lines_are_skipped() {
    let ring = StderrRing::new(true);
    ring.push("");
    ring.push("   \r");
    assert_eq!(ring.tail(), "");
}

#[test]
fn a_cleared_ring_keeps_only_what_comes_after() {
    let ring = StderrRing::new(true);
    ring.push("the first process");
    ring.clear();
    assert_eq!(with_stderr_tail("failed".to_string(), &ring), "failed");
    ring.push("the second process");
    assert_eq!(ring.tail(), "the second process");
    assert_eq!(ring.lines.lock().bytes, "the second process".len());
}

#[test]
fn ring_that_does_not_capture_stores_nothing() {
    let ring = StderrRing::new(false);
    ring.push("ANTHROPIC_API_KEY=sk-ant-0123456789abcdef0123");
    ring.push("plain line");
    assert_eq!(ring.tail(), "");
    assert_eq!(ring.tail_within(DETAIL_TAIL_BYTES), "");
}

#[test]
fn secret_looking_text_is_masked_before_storage() {
    let ring = StderrRing::new(true);
    for line in [
        "Authorization: Bearer abcdef1234567890abcdef",
        "ANTHROPIC_API_KEY=sk-ant-api03-0123456789abcdef0123",
        r#"{"access_token": "abc.def.ghi-123456"}"#,
        "password = hunter2hunter2",
        "using ghp_0123456789abcdefghij0123456789abcdef now",
        "Set-Cookie: session=7c1e0a9b2d4f; HttpOnly",
        "jwt eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U",
    ] {
        ring.push(line);
    }
    let tail = ring.tail();
    for fragment in [
        "abcdef1234567890abcdef",
        "sk-ant-api03",
        "abc.def.ghi-123456",
        "hunter2hunter2",
        "ghp_0123456789",
        "7c1e0a9b2d4f",
        "eyJhbGciOi",
    ] {
        assert!(!tail.contains(fragment), "masked text kept {fragment}");
    }
    assert!(tail.contains(MASK));
}

#[test]
fn ordinary_diagnostics_survive_redaction() {
    let line = "Error: Cannot find module '/opt/agent/dist/index.js' (code MODULE_NOT_FOUND)";
    assert_eq!(redact_line(line), line);
    let line = "token budget exceeded for this request";
    assert_eq!(redact_line(line), line);
}

#[test]
fn tail_within_keeps_whole_newest_lines() {
    let ring = StderrRing::new(true);
    ring.push("first line");
    ring.push("second line");
    ring.push("third line");
    assert_eq!(
        ring.tail_within(1024),
        "first line\nsecond line\nthird line"
    );
    assert_eq!(ring.tail_within(23), "second line\nthird line");
    assert_eq!(ring.tail_within(10), "third line");
    assert_eq!(ring.tail_within(9), "hird line");
}

#[test]
fn basename_drops_directories_on_both_separators() {
    assert_eq!(
        command_basename("/usr/local/bin/claude-agent-acp"),
        "claude-agent-acp"
    );
    assert_eq!(
        command_basename(r"C:\Program Files\agent\agent.exe"),
        "agent.exe"
    );
    assert_eq!(command_basename("npx"), "npx");
    assert_eq!(command_basename("  /opt/agent/  "), "agent");
}

#[test]
fn failure_message_embeds_the_tail_only_when_there_is_one() {
    let ring = StderrRing::new(true);
    assert_eq!(
        with_stderr_tail("agent failed to start".into(), &ring),
        "agent failed to start"
    );
    ring.push("node: command not found");
    assert_eq!(
        with_stderr_tail("agent failed to start".into(), &ring),
        "agent failed to start\nagent stderr:\nnode: command not found"
    );
}

#[test]
fn failure_message_masks_stderr_the_sdk_folded_into_it() {
    let ring = StderrRing::new(false);
    let message = with_stderr_tail(
        "agent failed to start: exit 1: ANTHROPIC_API_KEY=sk-ant-0123456789abcdef0123".into(),
        &ring,
    );
    assert!(!message.contains("sk-ant-0123456789"), "{message}");
    assert!(message.starts_with("agent failed to start: exit 1:"));
}

#[test]
fn credential_straddling_the_line_cut_is_masked_whole() {
    let ring = StderrRing::new(true);
    // The token starts at byte 511: a cut at 512 would leave one character,
    // too short for the bearer pattern, unless the whole line is masked first.
    let padding = "x ".repeat(252);
    ring.push(&format!("{padding}Bearer abcdef1234567890abcdef"));
    let tail = ring.tail();
    assert!(!tail.contains("Bearer a"), "bearer prefix kept in the tail");
}

#[test]
fn url_credentials_are_masked() {
    assert_eq!(
        redact_line("fetch https://alice:hunter2pass@api.example.com/v1 failed"),
        "fetch https://alice:[redacted]@api.example.com/v1 failed"
    );
}

#[test]
fn stripe_keys_are_masked() {
    assert_eq!(
        redact_line("key sk_live_51H8abcdefghijklmnop rejected"),
        "key [redacted] rejected"
    );
    assert_eq!(
        redact_line("restricted rk_live_51H8abcdefghijklmnop rejected"),
        "restricted [redacted] rejected"
    );
}

#[test]
fn google_access_tokens_are_masked() {
    assert_eq!(
        redact_line("google ya29.a0AfH6SMBxyzxyzxyzxyzxyz12345 expired"),
        "google [redacted] expired"
    );
}

#[test]
fn token_counts_are_not_secrets() {
    assert_eq!(
        redact_line(r#"{"max_tokens": 4096, "access_token": "abc123def"}"#),
        r#"{"max_tokens": 4096, "access_token": [redacted]}"#
    );
    assert_eq!(redact_line("maxTokens=4096"), "maxTokens=4096");
    assert_eq!(redact_line("auth_tokens=abc123def"), "auth_tokens=[redacted]");
    assert_eq!(redact_line("run --max-tokens 4096"), "run --max-tokens 4096");
}

#[test]
fn the_whole_password_of_a_user_flag_is_masked() {
    for (line, masked) in [
        ("curl -u 'bob:hello world' x", "curl -u 'bob:[redacted]' x"),
        (r#"curl --user="bob:a \"b\" c" x"#, r#"curl --user="bob:[redacted]" x"#),
        ("curl -u bob:'hello world' x", "curl -u bob:[redacted] x"),
        (r"curl -u bob:hello\ world x", "curl -u bob:[redacted] x"),
        ("curl -u bob:123456 x", "curl -u bob:[redacted] x"),
        ("curl -u 1000:123456 https://docker.com", "curl -u 1000:[redacted] https://docker.com"),
        ("docker run -u 1000:1000 x", "docker run -u 1000:[redacted] x"),
        ("docker login -u bob:123456 x", "docker login -u bob:[redacted] x"),
        ("curl -u 'bob:cut off", "curl -u 'bob:[redacted] off"),
        ("git push -u origin main", "git push -u origin main"),
        ("curl -u bob: x", "curl -u bob: x"),
    ] {
        assert_eq!(redact_line(line), masked);
    }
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
            assert!(masked.starts_with(before) && masked.contains("[redacted]"), "{before}{shape}: {masked}");
            assert!(!masked.contains("secret"), "{before}{shape}: {masked}");
        }
    }
    for before in ["日", "\\n", "(", "\""] {
        for flag in ["--password hunter2-secret", "-u me:hunter2-secret", "--user=me:hunter2-secret"] {
            let masked = redact_line(&format!("{before}{flag}"));
            assert!(masked.contains("[redacted]") && !masked.contains("secret"), "{before}{flag}: {masked}");
        }
    }
    // Right after an ordinary letter too, except for a flag. A short `sk-` needs a digit there.
    for shape in shapes {
        let masked = redact_line(&format!("a{shape}"));
        assert!(masked.contains("[redacted]"), "a{shape}: {masked}");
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
