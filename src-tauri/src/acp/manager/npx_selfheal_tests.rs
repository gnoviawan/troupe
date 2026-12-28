use super::*;
use std::collections::HashMap;
use std::fs;

fn npx_config_with_cache(command: &str, cache_dir: &Path) -> AgentConfig {
    let mut env = HashMap::new();
    env.insert(
        "npm_config_cache".to_string(),
        cache_dir.to_string_lossy().into_owned(),
    );
    AgentConfig {
        config_id: Some("acp-registry:codex-acp".to_string()),
        name: "Codex".to_string(),
        command: command.to_string(),
        args: vec![
            "-y".to_string(),
            "@agentclientprotocol/codex-acp".to_string(),
        ],
        env,
        allow_terminal: false,
    }
}

#[test]
fn is_npx_command_matches_npx_variants_only() {
    for valid in [
        "npx",
        "NPX",
        "/usr/local/bin/npx",
        r"C:\Program Files\nodejs\npx.cmd",
        r"C:\nodejs\NPX.EXE",
        "C:/tools/npx.cmd",
    ] {
        assert!(is_npx_command(valid), "expected npx command: {valid}");
    }

    for invalid in ["", "node", "uvx", "npx-wrapper", "my-npx", "/usr/bin/npm"] {
        assert!(!is_npx_command(invalid), "unexpected npx match: {invalid}");
    }
}

#[test]
fn extract_candidates_handles_npm_enoent_package_json_posix_and_windows() {
    let issue_log = "\
npm error code ENOENT
npm error syscall open
npm error path /Users/dev/.npm/_npx/2226a678236ff29a/package.json
npm error errno -2";
    assert_eq!(
        extract_candidates(issue_log),
        vec![NpxCandidate {
            entry_dir: PathBuf::from("/Users/dev/.npm/_npx/2226a678236ff29a"),
            reason: NpxCorruptionReason::MissingPackageJson,
            missing_bin: None,
        }]
    );

    let sdk_json = r#"agent failed to start: Internal error: {
  "data": "Process exited with exit status: 254: npm error code ENOENT\nnpm error syscall open\nnpm error path /Users/dev/.npm/_npx/2226a678236ff29a/package.json\nnpm error errno -2\n"
}"#;
    assert_eq!(
        extract_candidates(sdk_json),
        vec![NpxCandidate {
            entry_dir: PathBuf::from("/Users/dev/.npm/_npx/2226a678236ff29a"),
            reason: NpxCorruptionReason::MissingPackageJson,
            missing_bin: None,
        }]
    );

    let quoted_with_spaces_and_apostrophe =
        "npm error enoent Could not read package.json: Error: ENOENT: no such file or directory, open '/Users/Jane O'Brien/.npm/_npx/4a4ca55c38a52b9f/package.json'";
    assert_eq!(
        extract_candidates(quoted_with_spaces_and_apostrophe),
        vec![NpxCandidate {
            entry_dir: PathBuf::from("/Users/Jane O'Brien/.npm/_npx/4a4ca55c38a52b9f"),
            reason: NpxCorruptionReason::MissingPackageJson,
            missing_bin: None,
        }]
    );

    let bare_entry =
        "npm error code ENOENT\nnpm error path /home/ubuntu/.npm/_npx/4a4ca55c38a52b9f";
    assert_eq!(
        extract_candidates(bare_entry),
        vec![NpxCandidate {
            entry_dir: PathBuf::from("/home/ubuntu/.npm/_npx/4a4ca55c38a52b9f"),
            reason: NpxCorruptionReason::MissingPackageJson,
            missing_bin: None,
        }]
    );

    let win_raw = "npm error code ENOENT\nnpm error path C:\\Users\\Jane Doe\\AppData\\Local\\npm-cache\\_npx\\4a4ca55c38a52b9f\\package.json";
    let win_candidates = extract_candidates(win_raw);
    assert_eq!(win_candidates.len(), 1);
    assert_eq!(
        win_candidates[0].reason,
        NpxCorruptionReason::MissingPackageJson
    );
    assert!(
        win_candidates[0]
            .entry_dir
            .to_string_lossy()
            .contains("AppData\\Local\\npm-cache")
            && win_candidates[0]
                .entry_dir
                .to_string_lossy()
                .ends_with("4a4ca55c38a52b9f")
    );

    let win_json = r#"  "data": "npm error code ENOENT\nnpm error path C:\\Users\\dev\\AppData\\Local\\npm-cache\\_npx\\4a4ca55c38a52b9f\\package.json\n""#;
    let win_json_candidates = extract_candidates(win_json);
    assert_eq!(win_json_candidates.len(), 1);
    assert_eq!(
        win_json_candidates[0].reason,
        NpxCorruptionReason::MissingPackageJson
    );

    // Negative cases: backup suffix, non-_npx project path, short hash, non-hex hash.
    assert!(extract_candidates(
        "npm error code ENOENT\nnpm error path /Users/dev/.npm/_npx/2226a678236ff29a/package.json.bak"
    )
    .is_empty());
    assert!(
        extract_candidates("npm error code ENOENT\nnpm error path /work/app/package.json")
            .is_empty()
    );
    assert!(extract_candidates(
        "npm error code ENOENT\nnpm error path /Users/dev/.npm/_npx/1234/package.json"
    )
    .is_empty());
    assert!(extract_candidates(
        "npm error code ENOENT\nnpm error path /Users/dev/.npm/_npx/not-a-hex-hash/package.json"
    )
    .is_empty());
}

#[test]
fn extract_candidates_handles_broken_node_modules_and_ignores_unrelated_errors() {
    let missing_optional_dep = "\
agent initialize failed: Codex process has exited with code 1:
file:///root/.npm/_npx/c51fd8e4d04c136d/node_modules/@openai/codex/bin/codex.js:60
Error: Missing optional dependency @openai/codex-linux-x64. Reinstall Codex: npm install -g @openai/codex@latest";
    assert_eq!(
        extract_candidates(missing_optional_dep),
        vec![NpxCandidate {
            entry_dir: PathBuf::from("/root/.npm/_npx/c51fd8e4d04c136d"),
            reason: NpxCorruptionReason::BrokenNodeModules,
            missing_bin: None,
        }]
    );

    let percent_encoded_url = "\
file:///Users/Jane%20Doe/.npm/_npx/c51fd8e4d04c136d/node_modules/pkg/index.js:12
Error: Cannot find module 'foo/dist/index.js'";
    assert_eq!(
        extract_candidates(percent_encoded_url),
        vec![NpxCandidate {
            entry_dir: PathBuf::from("/Users/Jane Doe/.npm/_npx/c51fd8e4d04c136d"),
            reason: NpxCorruptionReason::BrokenNodeModules,
            missing_bin: None,
        }]
    );

    let esm_err = "Error [ERR_MODULE_NOT_FOUND]: Cannot find package 'foo' imported from /home/u/.npm/_npx/abcdef1234567890/node_modules/pkg/cli.js";
    assert_eq!(
        extract_candidates(esm_err),
        vec![NpxCandidate {
            entry_dir: PathBuf::from("/home/u/.npm/_npx/abcdef1234567890"),
            reason: NpxCorruptionReason::BrokenNodeModules,
            missing_bin: None,
        }]
    );

    // Unrelated runtime crash stack trace inside _npx/node_modules must NOT match.
    let unrelated = "\
Error: Invalid API key
    at main (/home/u/.npm/_npx/abcdef1234567890/node_modules/pkg/cli.js:42:11)";
    assert!(extract_candidates(unrelated).is_empty());
}

#[test]
fn heal_npx_cache_removes_missing_package_json_entry_under_allowed_root() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let cache_dir = tmp.path().join("npm-cache");
    let entry_dir = cache_dir.join("_npx").join("2226a678236ff29a");
    fs::create_dir_all(entry_dir.join("node_modules")).expect("create corrupt entry");

    let config = npx_config_with_cache("npx", &cache_dir);
    let diagnostic = format!(
        "npm error code ENOENT\nnpm error path {}/package.json",
        entry_dir.display()
    );

    let outcome = heal_npx_cache(&config, &diagnostic).expect("corrupt entry should be healed");
    assert_eq!(outcome.reason, NpxCorruptionReason::MissingPackageJson);
    assert!(!entry_dir.exists(), "corrupt entry must be deleted");
    assert!(
        cache_dir.join("_npx").exists(),
        "sibling _npx root must remain"
    );
}

#[test]
fn heal_npx_cache_refuses_when_package_json_exists_on_disk() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let cache_dir = tmp.path().join("npm-cache");
    let entry_dir = cache_dir.join("_npx").join("2226a678236ff29a");
    fs::create_dir_all(&entry_dir).expect("create entry");
    fs::write(entry_dir.join("package.json"), "{}").expect("write package.json");

    let config = npx_config_with_cache("npx", &cache_dir);
    let diagnostic = format!(
        "npm error code ENOENT\nnpm error path {}/package.json",
        entry_dir.display()
    );

    assert_eq!(heal_npx_cache(&config, &diagnostic), None);
    assert!(
        entry_dir.exists(),
        "healthy entry with package.json must not be deleted"
    );
}

#[test]
fn heal_npx_cache_removes_broken_node_modules_entry_even_with_package_json() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let cache_dir = tmp.path().join("npm-cache");
    let entry_dir = cache_dir.join("_npx").join("c51fd8e4d04c136d");
    fs::create_dir_all(entry_dir.join("node_modules")).expect("create entry");
    fs::write(entry_dir.join("package.json"), "{}").expect("write package.json");

    let config = npx_config_with_cache("/usr/local/bin/npx", &cache_dir);
    let diagnostic = format!(
        "file://{}/node_modules/@openai/codex/bin/codex.js:60\nError: Missing optional dependency @openai/codex-linux-x64",
        entry_dir.display()
    );

    let outcome = heal_npx_cache(&config, &diagnostic).expect("broken node_modules should heal");
    assert_eq!(outcome.reason, NpxCorruptionReason::BrokenNodeModules);
    assert!(!entry_dir.exists());
}

#[test]
fn heal_npx_cache_refuses_outside_allowed_cache_root_and_non_npx_command() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let allowed_cache = tmp.path().join("allowed-cache");
    let foreign_cache = tmp.path().join("foreign-cache");
    fs::create_dir_all(allowed_cache.join("_npx")).expect("create allowed _npx");
    let foreign_entry = foreign_cache.join("_npx").join("2226a678236ff29a");
    fs::create_dir_all(&foreign_entry).expect("create foreign entry");

    let config = npx_config_with_cache("npx", &allowed_cache);
    let diagnostic = format!(
        "npm error code ENOENT\nnpm error path {}/package.json",
        foreign_entry.display()
    );
    assert_eq!(heal_npx_cache(&config, &diagnostic), None);
    assert!(
        foreign_entry.exists(),
        "entry outside allowed npm cache root must never be deleted"
    );

    // Non-npx command must never trigger deletion even inside allowed cache.
    let allowed_entry = allowed_cache.join("_npx").join("2226a678236ff29a");
    fs::create_dir_all(&allowed_entry).expect("create allowed entry");
    let node_config = npx_config_with_cache("node", &allowed_cache);
    let allowed_diag = format!(
        "npm error code ENOENT\nnpm error path {}/package.json",
        allowed_entry.display()
    );
    assert_eq!(heal_npx_cache(&node_config, &allowed_diag), None);
    assert!(allowed_entry.exists());
}

#[test]
fn heal_npx_cache_refuses_parent_dir_traversal() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let cache_dir = tmp.path().join("npm-cache");
    let entry_dir = cache_dir.join("_npx").join("2226a678236ff29a");
    fs::create_dir_all(&entry_dir).expect("create entry");

    let config = npx_config_with_cache("npx", &cache_dir);
    let traversal = format!(
        "npm error code ENOENT\nnpm error path {}/sub/../_npx/2226a678236ff29a/package.json",
        cache_dir.display()
    );
    assert_eq!(heal_npx_cache(&config, &traversal), None);
    assert!(entry_dir.exists());
}

#[cfg(unix)]
#[test]
fn heal_npx_cache_refuses_symlinks_on_entry_and_npx_parent() {
    use std::os::unix::fs::symlink;

    let tmp = tempfile::tempdir().expect("tempdir");

    // Case 1: `_npx/<hash>` itself is a symlink to another directory.
    let cache_a = tmp.path().join("cache-a");
    fs::create_dir_all(cache_a.join("_npx")).expect("create _npx");
    let victim_a = tmp.path().join("victim-a");
    fs::create_dir_all(&victim_a).expect("create victim");
    let symlink_entry = cache_a.join("_npx").join("2226a678236ff29a");
    symlink(&victim_a, &symlink_entry).expect("create entry symlink");

    let config_a = npx_config_with_cache("npx", &cache_a);
    let diag_a = format!(
        "npm error code ENOENT\nnpm error path {}/package.json",
        symlink_entry.display()
    );
    assert_eq!(heal_npx_cache(&config_a, &diag_a), None);
    assert!(victim_a.exists());
    assert!(fs::symlink_metadata(&symlink_entry).is_ok());

    // Case 2: `_npx` parent itself is a symlink.
    let cache_b = tmp.path().join("cache-b");
    fs::create_dir_all(&cache_b).expect("create cache-b");
    let real_parent = tmp.path().join("victim-parent");
    let real_entry = real_parent.join("2226a678236ff29a");
    fs::create_dir_all(&real_entry).expect("create real entry");
    symlink(&real_parent, cache_b.join("_npx")).expect("create _npx symlink");

    let config_b = npx_config_with_cache("npx", &cache_b);
    let diag_b = format!(
        "npm error code ENOENT\nnpm error path {}/_npx/2226a678236ff29a/package.json",
        cache_b.display()
    );
    assert_eq!(heal_npx_cache(&config_b, &diag_b), None);
    assert!(real_entry.exists());
}

#[test]
fn preserve_first_stderr_tail_appends_only_when_retry_lacks_stderr() {
    assert_eq!(
        preserve_first_stderr_tail(
            "agent failed to start".to_string(),
            "",
            "npm error code ENOENT"
        ),
        "agent failed to start\nagent stderr:\nnpm error code ENOENT"
    );
    assert_eq!(
        preserve_first_stderr_tail(
            "agent failed to start\nagent stderr:\nretry detail".to_string(),
            "retry detail",
            "npm error code ENOENT"
        ),
        "agent failed to start\nagent stderr:\nretry detail"
    );
    assert_eq!(
        preserve_first_stderr_tail("agent failed to start".to_string(), "", ""),
        "agent failed to start"
    );
}

#[cfg(unix)]
fn agent_failures_reported() -> usize {
    use crate::telemetry::catalog::TelemetryEvent;
    crate::telemetry::RECORDED.with_borrow(|events| {
        events
            .iter()
            .filter(|event| matches!(event, TelemetryEvent::AgentFailed(_)))
            .count()
    })
}

#[cfg(unix)]
fn write_fake_npx_script(bin_dir: &Path, python: &str, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;

    fs::create_dir_all(bin_dir).expect("create fake bin dir");
    let script_path = bin_dir.join("npx");
    let full = format!("#!/usr/bin/env {python}\n{body}");
    fs::write(&script_path, full).expect("write fake npx");
    let mut perms = fs::metadata(&script_path).expect("metadata").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&script_path, perms).expect("chmod +x");
    script_path
}

#[cfg(unix)]
#[tokio::test]
async fn e2e_spawn_selfheals_missing_package_json_and_succeeds_on_retry() {
    let Some(python) = super::super::real_loop_tests::find_python() else {
        return;
    };

    let tmp = tempfile::tempdir().expect("tempdir");
    let cache_dir = tmp.path().join("npm-cache");
    let entry_dir = cache_dir.join("_npx").join("2226a678236ff29a");
    fs::create_dir_all(entry_dir.join("node_modules")).expect("create corrupt entry");
    let attempts_file = tmp.path().join("attempts.log");

    let script = r#"
import json, os, pathlib, sys

cache = pathlib.Path(os.environ["npm_config_cache"])
entry = cache / "_npx" / "2226a678236ff29a"
attempts = pathlib.Path(os.environ["TEST_ATTEMPTS_FILE"])
with attempts.open("a", encoding="utf-8") as fh:
    fh.write("attempt\n")

if entry.exists() and not (entry / "package.json").exists():
    sys.stderr.write("npm error code ENOENT\n")
    sys.stderr.write("npm error syscall open\n")
    sys.stderr.write(f"npm error path {entry / 'package.json'}\n")
    sys.stderr.write("npm error errno -2\n")
    sys.stderr.flush()
    sys.exit(254)

entry.mkdir(parents=True, exist_ok=True)
(entry / "package.json").write_text('{"name":"fake"}', encoding="utf-8")

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    if msg.get("method") == "initialize":
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "id": msg.get("id"),
            "result": {
                "protocolVersion": 1,
                "agentCapabilities": {},
                "authMethods": []
            }
        }) + "\n")
        sys.stdout.flush()
"#;
    let fake_npx = write_fake_npx_script(&tmp.path().join("bin"), python, script);

    let mut config = npx_config_with_cache(fake_npx.to_str().expect("utf8 path"), &cache_dir);
    config.env.insert(
        "TEST_ATTEMPTS_FILE".to_string(),
        attempts_file.to_string_lossy().into_owned(),
    );

    let manager = super::super::AcpManager::new(vec![]);
    let outcome = manager
        .spawn(config)
        .await
        .expect("spawn should self-heal corrupt _npx entry and succeed on retry");

    assert!(manager.list_agents().contains(&outcome.agent_id));
    let attempts = fs::read_to_string(&attempts_file).expect("read attempts");
    assert_eq!(
        attempts.lines().count(),
        2,
        "expected 1 failed attempt + 1 retry"
    );
    assert!(
        entry_dir.join("package.json").exists(),
        "retry should have repopulated package.json"
    );
    assert_eq!(agent_failures_reported(), 0, "a healed spawn is no failure");

    manager.kill_all().await;
}

#[cfg(unix)]
#[tokio::test]
async fn e2e_spawn_retries_at_most_once_and_preserves_first_stderr_tail() {
    let Some(python) = super::super::real_loop_tests::find_python() else {
        return;
    };

    let tmp = tempfile::tempdir().expect("tempdir");
    let cache_dir = tmp.path().join("npm-cache");
    let entry_dir = cache_dir.join("_npx").join("2226a678236ff29a");
    fs::create_dir_all(&entry_dir).expect("create corrupt entry");
    let attempts_file = tmp.path().join("attempts.log");

    let script = r#"
import os, pathlib, sys

cache = pathlib.Path(os.environ["npm_config_cache"])
entry = cache / "_npx" / "2226a678236ff29a"
attempts = pathlib.Path(os.environ["TEST_ATTEMPTS_FILE"])
with attempts.open("a", encoding="utf-8") as fh:
    fh.write("attempt\n")

if entry.exists() and not (entry / "package.json").exists():
    sys.stderr.write("npm error code ENOENT\n")
    sys.stderr.write(f"npm error path {entry / 'package.json'}\n")
    sys.stderr.flush()
    sys.exit(254)

# Second attempt fails silently with no stderr.
sys.exit(1)
"#;
    let fake_npx = write_fake_npx_script(&tmp.path().join("bin"), python, script);

    let mut config = npx_config_with_cache(fake_npx.to_str().expect("utf8 path"), &cache_dir);
    config.env.insert(
        "TEST_ATTEMPTS_FILE".to_string(),
        attempts_file.to_string_lossy().into_owned(),
    );

    let manager = super::super::AcpManager::new(vec![]);
    let err = manager
        .spawn(config)
        .await
        .expect_err("spawn must fail when retry fails");

    let attempts = fs::read_to_string(&attempts_file).expect("read attempts");
    assert_eq!(attempts.lines().count(), 2, "must retry at most once");
    assert!(
        !entry_dir.exists(),
        "corrupt entry should have been removed"
    );
    assert!(
        err.contains("_npx/2226a678236ff29a/package.json"),
        "expected first-attempt stderr tail to be preserved, got: {err}"
    );
    assert_eq!(
        agent_failures_reported(),
        1,
        "one failed spawn reports once, after its retry"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn e2e_spawn_selfheals_broken_node_modules_and_succeeds_on_retry() {
    let Some(python) = super::super::real_loop_tests::find_python() else {
        return;
    };

    let tmp = tempfile::tempdir().expect("tempdir");
    let cache_dir = tmp.path().join("npm-cache");
    let entry_dir = cache_dir.join("_npx").join("c51fd8e4d04c136d");
    fs::create_dir_all(entry_dir.join("node_modules")).expect("create broken entry");
    fs::write(entry_dir.join("package.json"), "{}").expect("write package.json");
    let attempts_file = tmp.path().join("attempts.log");

    let script = r#"
import json, os, pathlib, sys

cache = pathlib.Path(os.environ["npm_config_cache"])
entry = cache / "_npx" / "c51fd8e4d04c136d"
attempts = pathlib.Path(os.environ["TEST_ATTEMPTS_FILE"])
with attempts.open("a", encoding="utf-8") as fh:
    fh.write("attempt\n")

if entry.exists() and not (entry / "repaired").exists():
    sys.stderr.write(f"file://{entry}/node_modules/@openai/codex/bin/codex.js:60\n")
    sys.stderr.write("Error: Missing optional dependency @openai/codex-linux-x64\n")
    sys.stderr.flush()
    sys.exit(1)

entry.mkdir(parents=True, exist_ok=True)
(entry / "repaired").write_text("ok", encoding="utf-8")

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    if msg.get("method") == "initialize":
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "id": msg.get("id"),
            "result": {
                "protocolVersion": 1,
                "agentCapabilities": {},
                "authMethods": []
            }
        }) + "\n")
        sys.stdout.flush()
"#;
    let fake_npx = write_fake_npx_script(&tmp.path().join("bin"), python, script);

    let mut config = npx_config_with_cache(fake_npx.to_str().expect("utf8 path"), &cache_dir);
    config.env.insert(
        "TEST_ATTEMPTS_FILE".to_string(),
        attempts_file.to_string_lossy().into_owned(),
    );

    let manager = super::super::AcpManager::new(vec![]);
    let outcome = manager
        .spawn(config)
        .await
        .expect("spawn should self-heal broken node_modules entry and succeed on retry");

    assert!(manager.list_agents().contains(&outcome.agent_id));
    let attempts = fs::read_to_string(&attempts_file).expect("read attempts");
    assert_eq!(attempts.lines().count(), 2);

    manager.kill_all().await;
}

#[test]
fn stale_broken_node_modules_failure_does_not_delete_repaired_entry() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let cache_dir = tmp.path().join("npm-cache");
    let entry_dir = cache_dir.join("_npx").join("c51fd8e4d04c136d");
    fs::create_dir_all(entry_dir.join("node_modules")).expect("create broken entry");
    fs::write(entry_dir.join("package.json"), "{}").expect("write package.json");

    let config = npx_config_with_cache("npx", &cache_dir);
    let diag = format!(
        "file://{}/node_modules/@openai/codex/bin/codex.js:60\nError: Missing optional dependency @openai/codex-linux-x64",
        entry_dir.display()
    );

    // Two spawns both started before any repair occurred.
    let spawn_a_started = std::time::Instant::now();
    let spawn_b_started = std::time::Instant::now();

    // Spawn A repairs the corrupt entry and repopulates it cleanly.
    let first = heal_npx_cache_for_attempt(&config, &diag, spawn_a_started, None);
    assert!(matches!(first, Some(NpxHealDisposition::Removed(_))));
    assert!(!entry_dir.exists());

    fs::create_dir_all(entry_dir.join("node_modules")).expect("repopulate repaired entry");
    fs::write(entry_dir.join("repaired.marker"), "healthy").expect("write marker");

    // Spawn B arrives with its stale diagnostic from before Spawn A's repair:
    // it must NOT delete the freshly repaired entry, yet still signal a retry.
    let second = heal_npx_cache_for_attempt(&config, &diag, spawn_b_started, None);
    assert!(matches!(
        second,
        Some(NpxHealDisposition::AlreadyRepaired(_))
    ));
    assert!(
        entry_dir.join("repaired.marker").exists(),
        "stale failure must not delete the repaired cache entry"
    );
}
