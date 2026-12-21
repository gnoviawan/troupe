use super::*;
use std::collections::HashMap;
use std::fs;

use crate::acp::manager::npx_selfheal::{heal_npx_cache, NpxCorruptionReason};

const CODEX_SPEC: &str = "@agentclientprotocol/codex-acp@2.13.0";

/// The stderr a Windows user reported: `cmd.exe` (npx's script shell there)
/// could not find the cached package's `.bin` shim.
const WINDOWS_REPORT: &str = "agent initialize failed: Incoming transport closed: {\n  \"reason\": \"incoming_transport_closed\",\n  \"method\": \"initialize\"\n}\nagent stderr:\n'codex-acp' is not recognized as an internal or external command,\noperable program or batch file.";

fn codex_config(cache_dir: &Path) -> AgentConfig {
    let mut env = HashMap::new();
    env.insert(
        "npm_config_cache".to_string(),
        cache_dir.to_string_lossy().into_owned(),
    );
    AgentConfig {
        config_id: Some("acp-registry:codex-acp".to_string()),
        name: "Codex".to_string(),
        command: "npx".to_string(),
        args: vec!["-y".to_string(), CODEX_SPEC.to_string()],
        env,
        allow_terminal: false,
    }
}

fn shim_name(bin: &str) -> String {
    if cfg!(target_os = "windows") {
        format!("{bin}.cmd")
    } else {
        bin.to_string()
    }
}

/// An `_npx/<hash>` entry for the Codex launch, with or without its shim.
fn codex_entry(cache_dir: &Path, with_shim: bool) -> PathBuf {
    let hash = npx_entry_hash(&[CODEX_SPEC.to_string()]).expect("hash");
    let entry = cache_dir.join("_npx").join(hash);
    let bin_dir = entry.join("node_modules").join(".bin");
    fs::create_dir_all(&bin_dir).expect("create entry");
    fs::write(entry.join("package.json"), "{}").expect("package.json");
    // The package's own manifest, with the `bin` field npm publishes for
    // @agentclientprotocol/codex-acp@2.13.0 (`npm view … bin`).
    let package_dir = entry.join("node_modules/@agentclientprotocol/codex-acp");
    fs::create_dir_all(&package_dir).expect("package dir");
    fs::write(
        package_dir.join("package.json"),
        r#"{"name":"@agentclientprotocol/codex-acp","bin":{"codex-acp":"dist/index.js"}}"#,
    )
    .expect("package manifest");
    if with_shim {
        fs::write(bin_dir.join(shim_name("codex-acp")), "").expect("shim");
    }
    entry
}

#[test]
fn reads_the_missing_bin_from_every_shell_npx_uses() {
    // Windows cmd.exe, as reported.
    assert_eq!(
        missing_bin_name(WINDOWS_REPORT).as_deref(),
        Some("codex-acp")
    );
    // dash as /bin/sh (Debian, Ubuntu), captured from a real npx run.
    assert_eq!(
        missing_bin_name("agent stderr:\nsh: 1: codex-acp: not found").as_deref(),
        Some("codex-acp")
    );
    // bash 4+ as /bin/sh (Fedora, Arch), captured with `exec -a sh bash -c`.
    assert_eq!(
        missing_bin_name("sh: line 1: codex-acp: command not found").as_deref(),
        Some("codex-acp")
    );
    // A tab after `line`, as the TS regex (`line\s+`) accepts.
    assert_eq!(
        missing_bin_name("sh: line\t1: codex-acp: command not found").as_deref(),
        Some("codex-acp")
    );
    // bash 3.2 as /bin/sh (macOS).
    assert_eq!(
        missing_bin_name("sh: codex-acp: command not found").as_deref(),
        Some("codex-acp")
    );
    // The SDK's exit wording puts the shell mid-line.
    assert_eq!(
        missing_bin_name("Process exited with exit status: 127: sh: codex-acp: command not found")
            .as_deref(),
        Some("codex-acp")
    );
    // An explicit script-shell path, captured from a real npx run.
    assert_eq!(
        missing_bin_name("/bin/bash: line 1: codex-acp: command not found").as_deref(),
        Some("codex-acp")
    );
}

#[test]
fn ignores_lines_that_do_not_name_a_missing_bin() {
    for text in [
        "",
        "agent initialize failed: Incoming transport closed",
        "sh: unrelated tool failed",
        "sh: 1: codex-acp: permission denied",
        "fish: Unknown command: codex-acp",
        "'a b' is not recognized as an internal or external command,",
        "'..' is not recognized as an internal or external command,",
        "error: codex-acp: command not found",
    ] {
        assert_eq!(missing_bin_name(text), None, "unexpected bin from {text:?}");
    }
}

#[test]
fn entry_hash_matches_real_npm() {
    // Both values are the `_npx` directory names npm 10.9.9 created for these
    // specs (`npm_config_cache=… npx -y cowsay@1.6.0`), and what libnpmexec's
    // sha512 slice gives for the Codex spec.
    assert_eq!(
        npx_entry_hash(&["cowsay@1.6.0".to_string()]).as_deref(),
        Some("e3e1d528ee105f80")
    );
    assert_eq!(
        npx_entry_hash(&[CODEX_SPEC.to_string()]).as_deref(),
        Some("3ffa4a2c1859bbfd")
    );
    assert_eq!(npx_entry_hash(&[]), None);
    // npm orders several specs with English collation; no name beats a wrong one.
    assert_eq!(
        npx_entry_hash(&["a-b@1".to_string(), "a_b@1".to_string()]),
        None
    );
}

#[test]
fn package_specs_follow_npx_argument_rules() {
    let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        npx_package_specs(&args(&["-y", CODEX_SPEC, "--login"])),
        vec![CODEX_SPEC.to_string()]
    );
    assert_eq!(
        npx_package_specs(&args(&["--yes", "--package=a@1", "-p", "b@2", "run-it"])),
        vec!["a@1".to_string(), "b@2".to_string()]
    );
    assert_eq!(
        npx_package_specs(&args(&["--", "tool@3", "--flag"])),
        vec!["tool@3".to_string()]
    );
    // A value-taking option's value is never read as the package.
    assert_eq!(
        npx_package_specs(&args(&[
            "--registry",
            "https://registry.npmjs.org",
            "-y",
            "pkg@1"
        ])),
        vec!["pkg@1".to_string()]
    );
    assert_eq!(
        npx_package_specs(&args(&[
            "--registry=https://registry.npmjs.org",
            "-y",
            "pkg@1"
        ])),
        vec!["pkg@1".to_string()]
    );
    // An option whose value handling is unknown may consume the next
    // argument (`--fetch-retries 5`), so inference is declined.
    assert!(npx_package_specs(&args(&["--fetch-retries", "5", "-y", "pkg@1"])).is_empty());
    assert_eq!(
        npx_package_specs(&args(&["--fetch-retries=5", "--no-audit", "-y", "pkg@1"])),
        vec!["pkg@1".to_string()]
    );
    // `--call` runs a shell line, not a package bin.
    assert!(npx_package_specs(&args(&["-p", "pkg@1", "-c", "pkg --x"])).is_empty());
    // A set with any local spec is never reduced to its registry specs.
    assert!(npx_package_specs(&args(&[
        "--package",
        "./local-agent",
        "--package",
        "pkg@1",
        "pkg"
    ]))
    .is_empty());
    // Local specs are hashed by npm after resolving them; skip rather than guess.
    assert!(npx_package_specs(&args(&["-y", "./local-agent"])).is_empty());
    assert!(npx_package_specs(&args(&["-y", r"C:\agents\x"])).is_empty());
}

#[test]
fn heals_the_reported_windows_failure_when_the_shim_is_gone() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let cache_dir = tmp.path().join("npm-cache");
    let entry = codex_entry(&cache_dir, false);

    let outcome = heal_npx_cache(&codex_config(&cache_dir), WINDOWS_REPORT).expect("healed");
    assert_eq!(outcome.reason, NpxCorruptionReason::MissingBin);
    assert!(!entry.exists(), "the damaged entry is removed");
}

#[test]
fn heals_posix_shell_failures_when_the_shim_is_gone() {
    for stderr in [
        "agent initialize failed: Incoming transport closed\nagent stderr:\nsh: 1: codex-acp: not found",
        "agent initialize failed: Incoming transport closed\nagent stderr:\nsh: line 1: codex-acp: command not found",
        "Process exited with exit status: 127: sh: codex-acp: command not found",
    ] {
        let tmp = tempfile::tempdir().expect("tempdir");
        let cache_dir = tmp.path().join("npm-cache");
        let entry = codex_entry(&cache_dir, false);
        let outcome = heal_npx_cache(&codex_config(&cache_dir), stderr);
        assert_eq!(
            outcome.map(|o| o.reason),
            Some(NpxCorruptionReason::MissingBin),
            "{stderr}"
        );
        assert!(!entry.exists(), "{stderr}");
    }
}

#[test]
fn keeps_an_entry_whose_shim_exists() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let cache_dir = tmp.path().join("npm-cache");
    let entry = codex_entry(&cache_dir, true);

    assert_eq!(
        heal_npx_cache(&codex_config(&cache_dir), WINDOWS_REPORT),
        None
    );
    assert!(entry.exists(), "a healthy entry is never deleted");
}

#[test]
fn keeps_entries_for_other_launches_and_non_npx_commands() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let cache_dir = tmp.path().join("npm-cache");
    let entry = codex_entry(&cache_dir, false);

    // A different package version hashes to a different entry.
    let mut other = codex_config(&cache_dir);
    other.args = vec![
        "-y".to_string(),
        "@agentclientprotocol/codex-acp@9.9.9".to_string(),
    ];
    assert_eq!(heal_npx_cache(&other, WINDOWS_REPORT), None);

    // A launcher that is not npx is never repaired.
    let mut direct = codex_config(&cache_dir);
    direct.command = "codex-acp".to_string();
    assert_eq!(heal_npx_cache(&direct, WINDOWS_REPORT), None);

    // A failure that names no missing bin is not this damage.
    assert_eq!(
        heal_npx_cache(
            &codex_config(&cache_dir),
            "agent initialize failed: Incoming transport closed"
        ),
        None
    );
    assert!(entry.exists());
}

#[test]
fn keeps_a_healthy_entry_when_an_unrelated_tool_is_not_found() {
    // Review finding: a tool the agent runs itself (`rg`, `git`) is never a
    // shim of the launched package, so its "not found" proves nothing.
    let tmp = tempfile::tempdir().expect("tempdir");
    let cache_dir = tmp.path().join("npm-cache");
    let entry = codex_entry(&cache_dir, true);
    for stderr in [
        "agent initialize failed: Incoming transport closed\nagent stderr:\nsh: 1: rg: not found",
        "agent initialize failed: Incoming transport closed\nagent stderr:\n'git' is not recognized as an internal or external command,",
    ] {
        assert_eq!(heal_npx_cache(&codex_config(&cache_dir), stderr), None, "{stderr}");
        assert!(entry.exists(), "{stderr}");
    }
}

#[test]
fn heals_an_entry_whose_package_manifest_is_gone() {
    // A partial install without the package itself is damaged whatever the
    // shell named.
    let tmp = tempfile::tempdir().expect("tempdir");
    let cache_dir = tmp.path().join("npm-cache");
    let entry = codex_entry(&cache_dir, false);
    fs::remove_dir_all(entry.join("node_modules/@agentclientprotocol")).expect("remove package");
    assert!(heal_npx_cache(&codex_config(&cache_dir), WINDOWS_REPORT).is_some());
    assert!(!entry.exists());
}

#[test]
fn reads_a_cache_setting_from_an_npmrc() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let file = tmp.path().join("npmrc");
    for (text, sets) in [
        ("cache=/x\n", true),
        ("  CACHE = C:\\npm\n", true),
        ("registry=https://r/\n", false),
        ("; cache=/x\n# cache=/y\n", false),
        ("cache-min=10\n", false),
    ] {
        fs::write(&file, text).expect("write");
        assert_eq!(npmrc_sets_cache(&file), sets, "{text:?}");
    }
    assert!(!npmrc_sets_cache(&tmp.path().join("missing")));
}

/// Review case: npx runs in the host's working directory, and npm reads the
/// `.npmrc` at the local prefix found from there. When that project npmrc
/// sets `cache`, no entry is inferred, whichever cache holds a damaged one.
#[cfg(unix)]
#[test]
fn a_project_npmrc_cache_setting_declines_the_default() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let home = tmp.path().join("home");
    let project = tmp.path().join("project");
    let nested = project.join("src").join("deep");
    fs::create_dir_all(&nested).expect("project");
    fs::write(project.join("package.json"), "{}").expect("package.json");
    let default_entry = codex_entry(&home.join(".npm"), false);
    let configured_entry = codex_entry(&tmp.path().join("configured"), false);

    let mut config = codex_config(&home.join(".npm"));
    config.env.remove("npm_config_cache");
    config
        .env
        .insert("HOME".to_string(), home.to_string_lossy().into_owned());
    for (key, file) in [
        ("npm_config_userconfig", tmp.path().join("user-npmrc")),
        ("npm_config_globalconfig", tmp.path().join("global-npmrc")),
    ] {
        config
            .env
            .insert(key.to_string(), file.to_string_lossy().into_owned());
    }
    let roots = vec![
        fs::canonicalize(home.join(".npm").join("_npx")).expect("default root"),
        fs::canonicalize(tmp.path().join("configured").join("_npx")).expect("configured root"),
    ];
    let process_cache_set = ["npm_config_cache", "NPM_CONFIG_CACHE"]
        .iter()
        .any(|var| std::env::var_os(var).is_some());
    if process_cache_set {
        return;
    }

    assert_eq!(local_prefix(&nested), project);
    // No project npmrc: npm uses the default cache.
    assert_eq!(
        effective_npx_root(&config, &roots, Some(&nested)),
        Some(roots[0].clone())
    );
    // The project npmrc sets `cache`: the cache is not inferred at all.
    fs::write(
        project.join(".npmrc"),
        format!("cache={}\n", tmp.path().join("configured").display()),
    )
    .expect("npmrc");
    assert_eq!(effective_npx_root(&config, &roots, Some(&nested)), None);
    assert!(default_entry.exists() && configured_entry.exists());

    // Review case: config files or the cache chosen on the command line are
    // not resolved here, so each of these declines too.
    fs::remove_file(project.join(".npmrc")).expect("remove npmrc");
    assert!(effective_npx_root(&config, &roots, Some(&nested)).is_some());
    let other = tmp.path().join("other").to_string_lossy().into_owned();
    for option in ["--cache", "--userconfig", "--globalconfig", "--prefix"] {
        for args in [
            vec![
                option.to_string(),
                other.clone(),
                "-y".to_string(),
                CODEX_SPEC.to_string(),
            ],
            vec![
                format!("{option}={other}"),
                "-y".to_string(),
                CODEX_SPEC.to_string(),
            ],
        ] {
            let mut launch = config.clone();
            launch.args = args;
            assert_eq!(
                effective_npx_root(&launch, &roots, Some(&nested)),
                None,
                "{:?}",
                launch.args
            );
        }
    }
}

#[test]
fn reads_package_names_and_declared_bins() {
    assert_eq!(
        package_name(CODEX_SPEC),
        Some("@agentclientprotocol/codex-acp")
    );
    assert_eq!(package_name("@scope/tool"), Some("@scope/tool"));
    assert_eq!(package_name("cowsay@1.6.0"), Some("cowsay"));
    assert_eq!(package_name("cowsay"), Some("cowsay"));
    assert_eq!(package_name("alias@npm:real@1"), None);
    assert_eq!(package_name("github:o/r"), None);
    assert_eq!(package_name("@scope"), None);
    assert_eq!(
        declared_bins(
            r#"{"bin":{"cowsay":"cli.js","cowthink":"cli.js"}}"#,
            "cowsay"
        ),
        vec!["cowsay".to_string(), "cowthink".to_string()]
    );
    assert_eq!(
        declared_bins(r#"{"bin":"cli.js"}"#, "@scope/tool"),
        vec!["tool".to_string()]
    );
    assert!(declared_bins(r#"{"name":"x"}"#, "x").is_empty());
    assert!(declared_bins("not json", "x").is_empty());
}

/// Review case: npm reads one cache. A damaged entry for the same launch in
/// a cache npm is not using is never a target; `--cache` declines.
#[cfg(unix)]
#[test]
fn repairs_only_in_the_cache_npm_uses_for_the_launch() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let cache_a = tmp.path().join("cache-a");
    let home = tmp.path().join("home");
    let healthy = codex_entry(&cache_a, true);
    let elsewhere = codex_entry(&home.join(".npm"), false);
    let mut config = codex_config(&cache_a);
    config
        .env
        .insert("HOME".to_string(), home.to_string_lossy().into_owned());
    // Keep the machine's own npmrc files out of the test.
    for (key, file) in [
        ("npm_config_userconfig", home.join(".npmrc")),
        ("npm_config_globalconfig", tmp.path().join("global-npmrc")),
    ] {
        config
            .env
            .insert(key.to_string(), file.to_string_lossy().into_owned());
    }

    // npm_config_cache=A: A's healthy entry is kept, and $HOME/.npm is not npm's cache.
    assert_eq!(heal_npx_cache(&config, WINDOWS_REPORT), None);
    assert!(healthy.exists() && elsewhere.exists());

    // With no npm_config_cache, $HOME/.npm is npm's cache and is repaired.
    config.env.remove("npm_config_cache");
    let saved = ["npm_config_cache", "NPM_CONFIG_CACHE"].map(|var| (var, std::env::var_os(var)));
    if saved.iter().all(|(_, value)| value.is_none()) {
        assert!(heal_npx_cache(&config, WINDOWS_REPORT).is_some());
        assert!(!elsewhere.exists());
    }

    // A user .npmrc that sets `cache` makes the default unknown: a damaged
    // entry in $HOME/.npm and one in the configured cache are both kept.
    let elsewhere = codex_entry(&home.join(".npm"), false);
    let configured = codex_entry(&tmp.path().join("cache-c"), false);
    fs::write(
        home.join(".npmrc"),
        format!(
            "registry=https://registry.npmjs.org/\ncache = {}\n",
            tmp.path().join("cache-c").display()
        ),
    )
    .expect("npmrc");
    if saved.iter().all(|(_, value)| value.is_none()) {
        assert_eq!(heal_npx_cache(&config, WINDOWS_REPORT), None);
        assert!(elsewhere.exists() && configured.exists());
    }

    // An explicit `--cache` makes the cache unknown here: nothing is inferred.
    let entry = codex_entry(&cache_a, false);
    let mut explicit = codex_config(&cache_a);
    explicit.args = vec![
        "--cache".to_string(),
        tmp.path().join("cache-b").to_string_lossy().into_owned(),
        "-y".to_string(),
        CODEX_SPEC.to_string(),
    ];
    assert_eq!(heal_npx_cache(&explicit, WINDOWS_REPORT), None);
    assert!(entry.exists());
}

/// #2935: npm's cache was moved off the OS default by an `.npmrc`, so no
/// default cache exists. The location npm reports is where the damaged entry
/// is found and repaired; without that answer nothing is touched.
#[cfg(unix)]
#[test]
fn repairs_in_the_cache_npm_reports_when_an_npmrc_moved_it() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let home = tmp.path().join("home");
    let moved = tmp.path().join("moved-cache");
    fs::create_dir_all(&home).expect("home");
    fs::write(home.join(".npmrc"), format!("cache={}\n", moved.display())).expect("npmrc");
    let entry = codex_entry(&moved, false);
    let mut config = codex_config(&moved);
    config.env.remove("npm_config_cache");
    config
        .env
        .insert("HOME".to_string(), home.to_string_lossy().into_owned());
    for (key, file) in [
        ("npm_config_userconfig", home.join(".npmrc")),
        ("npm_config_globalconfig", tmp.path().join("global-npmrc")),
    ] {
        config
            .env
            .insert(key.to_string(), file.to_string_lossy().into_owned());
    }
    let process_cache_set = ["npm_config_cache", "NPM_CONFIG_CACHE"]
        .iter()
        .any(|var| std::env::var_os(var).is_some());
    if process_cache_set {
        return;
    }

    NPM_CACHE_FOR_TEST.with(|cell| *cell.borrow_mut() = None);
    assert_eq!(heal_npx_cache(&config, WINDOWS_REPORT), None);
    assert!(entry.exists());

    NPM_CACHE_FOR_TEST.with(|cell| *cell.borrow_mut() = Some(moved.clone()));
    let healed = heal_npx_cache(&config, WINDOWS_REPORT);
    NPM_CACHE_FOR_TEST.with(|cell| *cell.borrow_mut() = None);
    let outcome = healed.expect("the entry in npm's reported cache is repaired");
    assert_eq!(outcome.reason, NpxCorruptionReason::MissingBin);
    assert!(!entry.exists());
}

/// A spawn that failed before another spawn removed the entry still finds
/// that repair once the entry is gone, and retries instead of giving up.
#[test]
fn a_concurrent_failure_sees_the_repair_after_the_entry_is_gone() {
    use crate::acp::manager::npx_selfheal::{heal_npx_cache_for_attempt, NpxHealDisposition};
    use std::time::Instant;

    let tmp = tempfile::tempdir().expect("tempdir");
    let cache_dir = tmp.path().join("npm-cache");
    let entry = codex_entry(&cache_dir, false);
    let config = codex_config(&cache_dir);
    let spawn_b_started = Instant::now();

    let first = heal_npx_cache_for_attempt(&config, WINDOWS_REPORT, Instant::now(), None);
    assert!(matches!(first, Some(NpxHealDisposition::Removed(_))));
    assert!(!entry.exists());

    let second = heal_npx_cache_for_attempt(&config, WINDOWS_REPORT, spawn_b_started, None);
    assert!(
        matches!(second, Some(NpxHealDisposition::AlreadyRepaired(_))),
        "{second:?}"
    );
}

/// Review case: spawn A removes the entry and spawn B probes in the instant
/// right after the removal, before A returns. B takes its gate through the
/// production probe and must see A's repair.
#[test]
fn a_failure_right_after_another_spawns_removal_sees_that_repair() {
    use crate::acp::manager::npx_selfheal::{
        find_valid_candidate_path, heal_npx_cache_for_attempt, NpxHealDisposition,
        AFTER_REMOVE_HOOK,
    };
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::Instant;

    let tmp = tempfile::tempdir().expect("tempdir");
    let cache_dir = tmp.path().join("npm-cache");
    let damaged = codex_entry(&cache_dir, false);
    let config = codex_config(&cache_dir);
    let spawn_b_started = Instant::now();

    let seen_by_b: Rc<RefCell<Option<Option<NpxHealDisposition>>>> = Rc::default();
    let hook_config = config.clone();
    let hook_seen = Rc::clone(&seen_by_b);
    AFTER_REMOVE_HOOK.with(|cell| {
        *cell.borrow_mut() = Some(Box::new(move || {
            let gate_b = find_valid_candidate_path(&hook_config, WINDOWS_REPORT).expect("gate b");
            let outcome = heal_npx_cache_for_attempt(
                &hook_config,
                WINDOWS_REPORT,
                spawn_b_started,
                Some(&gate_b),
            );
            *hook_seen.borrow_mut() = Some(outcome);
        }));
    });

    let gate_a = find_valid_candidate_path(&config, WINDOWS_REPORT).expect("gate a");
    assert_eq!(gate_a, fs::canonicalize(&damaged).expect("canonical"));
    let first = heal_npx_cache_for_attempt(&config, WINDOWS_REPORT, Instant::now(), Some(&gate_a));
    assert!(matches!(first, Some(NpxHealDisposition::Removed(_))));

    let seen = seen_by_b
        .borrow_mut()
        .take()
        .expect("B ran inside A's heal");
    assert!(
        matches!(seen, Some(NpxHealDisposition::AlreadyRepaired(_))),
        "B must see A's in-progress repair: {seen:?}"
    );
}

/// Review case: an ENOENT names two entries and only the second lost its
/// `package.json`. The probe gates the damaged one, so the heal under that
/// gate removes it instead of stopping at the healthy first entry.
#[test]
fn a_healthy_first_path_candidate_does_not_hide_a_damaged_second() {
    use crate::acp::manager::npx_selfheal::{
        find_valid_candidate_path, heal_npx_cache_for_attempt, NpxHealDisposition,
    };
    use std::time::Instant;

    let tmp = tempfile::tempdir().expect("tempdir");
    let cache_dir = tmp.path().join("npm-cache");
    let healthy = cache_dir.join("_npx").join("aaaaaaaaaaaaaaaa");
    let damaged = cache_dir.join("_npx").join("bbbbbbbbbbbbbbbb");
    fs::create_dir_all(&healthy).expect("healthy");
    fs::write(healthy.join("package.json"), "{}").expect("package.json");
    fs::create_dir_all(&damaged).expect("damaged");
    let config = codex_config(&cache_dir);
    let diagnostic = format!(
        "npm error code ENOENT\nnpm error path {}\nnpm error path {}",
        healthy.join("package.json").display(),
        damaged.join("package.json").display()
    );

    let gate = find_valid_candidate_path(&config, &diagnostic).expect("gate");
    assert_eq!(gate, fs::canonicalize(&damaged).expect("canonical"));
    let outcome = heal_npx_cache_for_attempt(&config, &diagnostic, Instant::now(), Some(&gate));
    assert!(
        matches!(outcome, Some(NpxHealDisposition::Removed(_))),
        "{outcome:?}"
    );
    assert!(healthy.exists() && !damaged.exists());
}

#[cfg(unix)]
fn write_fake_npx(bin_dir: &Path, python: &str, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;

    fs::create_dir_all(bin_dir).expect("create fake bin dir");
    let path = bin_dir.join("npx");
    fs::write(&path, format!("#!/usr/bin/env {python}\n{body}")).expect("write fake npx");
    let mut perms = fs::metadata(&path).expect("metadata").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&path, perms).expect("chmod +x");
    path
}

/// The full spawn path: the first attempt fails the way npx does when the
/// shim is gone (no `_npx` path in stderr, transport closed before
/// `initialize`), the host removes the entry, and the retry succeeds.
#[cfg(unix)]
#[tokio::test]
async fn e2e_spawn_selfheals_a_missing_bin_shim_and_succeeds_on_retry() {
    let Some(python) = super::super::real_loop_tests::find_python() else {
        return;
    };
    for message in [
        "'codex-acp' is not recognized as an internal or external command,\\noperable program or batch file.",
        "sh: 1: codex-acp: not found",
        "sh: line 1: codex-acp: command not found",
    ] {
        let tmp = tempfile::tempdir().expect("tempdir");
        let cache_dir = tmp.path().join("npm-cache");
        let entry = codex_entry(&cache_dir, false);
        let attempts_file = tmp.path().join("attempts.log");

        let script = format!(
            r#"
import json, os, pathlib, sys

entry = pathlib.Path(os.environ["TEST_ENTRY"])
with open(os.environ["TEST_ATTEMPTS_FILE"], "a", encoding="utf-8") as fh:
    fh.write("attempt\n")

shim = entry / "node_modules" / ".bin" / "codex-acp"
if entry.exists() and not shim.exists():
    sys.stderr.write("{message}\n")
    sys.stderr.flush()
    sys.exit(1)

shim.parent.mkdir(parents=True, exist_ok=True)
(entry / "package.json").write_text("{{}}", encoding="utf-8")
shim.write_text("", encoding="utf-8")

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    if msg.get("method") == "initialize":
        sys.stdout.write(json.dumps({{
            "jsonrpc": "2.0",
            "id": msg.get("id"),
            "result": {{"protocolVersion": 1, "agentCapabilities": {{}}, "authMethods": []}}
        }}) + "\n")
        sys.stdout.flush()
"#
        );
        let fake_npx = write_fake_npx(&tmp.path().join("bin"), python, &script);

        let mut config = codex_config(&cache_dir);
        config.command = fake_npx.to_string_lossy().into_owned();
        config.env.insert(
            "TEST_ATTEMPTS_FILE".to_string(),
            attempts_file.to_string_lossy().into_owned(),
        );
        config.env.insert(
            "TEST_ENTRY".to_string(),
            entry.to_string_lossy().into_owned(),
        );

        let manager = super::super::AcpManager::new(vec![]);
        let outcome = manager
            .spawn(config)
            .await
            .unwrap_or_else(|error| panic!("spawn should self-heal for {message}: {error}"));
        assert!(manager.list_agents().contains(&outcome.agent_id));
        let attempts = fs::read_to_string(&attempts_file).expect("attempts");
        assert_eq!(attempts.lines().count(), 2, "one failure and one retry: {message}");
        assert!(entry.join("node_modules/.bin/codex-acp").exists());
        manager.kill_all().await;
    }
}

/// Review case: two spawns of the same launch fail at once on the missing
/// shim. Both take the one gate for the launch's entry, which is held across
/// heal and retry, so the second spawn's retry starts only after the first
/// spawn's retry has finished: the two successful runs never overlap.
#[cfg(unix)]
#[tokio::test]
async fn e2e_concurrent_spawns_serialize_their_retries() {
    let Some(python) = super::super::real_loop_tests::find_python() else {
        return;
    };
    let tmp = tempfile::tempdir().expect("tempdir");
    let cache_dir = tmp.path().join("npm-cache");
    let entry = codex_entry(&cache_dir, false);
    let log_file = tmp.path().join("runs.log");

    let script = r#"
import json, os, pathlib, sys, time

entry = pathlib.Path(os.environ["TEST_ENTRY"])
log = open(os.environ["TEST_LOG"], "a", encoding="utf-8", buffering=1)
shim = entry / "node_modules" / ".bin" / "codex-acp"
if entry.exists() and not shim.exists():
    log.write("fail\n")
    time.sleep(0.3)
    sys.stderr.write("sh: 1: codex-acp: not found\n")
    sys.stderr.flush()
    sys.exit(1)

log.write("ok-start\n")
shim.parent.mkdir(parents=True, exist_ok=True)
shim.write_text("", encoding="utf-8")
time.sleep(0.5)
log.write("ok-end\n")

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    if msg.get("method") == "initialize":
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "id": msg.get("id"),
            "result": {"protocolVersion": 1, "agentCapabilities": {}, "authMethods": []}
        }) + "\n")
        sys.stdout.flush()
"#;
    let fake_npx = write_fake_npx(&tmp.path().join("bin"), python, script);
    let mut config = codex_config(&cache_dir);
    config.command = fake_npx.to_string_lossy().into_owned();
    for (key, value) in [("TEST_ENTRY", &entry), ("TEST_LOG", &log_file)] {
        config
            .env
            .insert(key.to_string(), value.to_string_lossy().into_owned());
    }

    let manager = super::super::AcpManager::new(vec![]);
    let (a, b) = tokio::join!(manager.spawn(config.clone()), manager.spawn(config));
    a.expect("spawn A recovers");
    b.expect("spawn B recovers");

    let runs = fs::read_to_string(&log_file).expect("log");
    let lines: Vec<&str> = runs.lines().collect();
    assert_eq!(
        lines.iter().filter(|l| **l == "fail").count(),
        2,
        "{lines:?}"
    );
    let successes: Vec<&str> = lines.iter().copied().filter(|l| *l != "fail").collect();
    assert_eq!(
        successes,
        ["ok-start", "ok-end", "ok-start", "ok-end"],
        "the two retries overlapped: {lines:?}"
    );
    manager.kill_all().await;
}
