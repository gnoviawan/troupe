use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use super::error::GithubError;
use super::fake_gh::{fail, fake_gh, ok};
use super::runner::{
    build_gh_search_path, exhausted_reset, resolve_gh_in_path, GhCall, GhRunner, SpawnFailure,
    SystemGh,
};

fn call(host: &str) -> GhCall {
    GhCall::new(Some(host), ["api", "graphql"])
}

#[test]
fn missing_binary_and_timeout_map_to_contract_codes() {
    let (process, _) = fake_gh(|args| {
        if args[0] == "missing" {
            Err(SpawnFailure::Missing)
        } else {
            Err(SpawnFailure::TimedOut)
        }
    });
    let runner = GhRunner::new(process);
    assert_eq!(
        runner.stdout(&GhCall::new(None, ["missing"])).unwrap_err(),
        GithubError::CliMissing
    );
    assert_eq!(
        runner.stdout(&GhCall::new(None, ["slow"])).unwrap_err(),
        GithubError::Timeout
    );
}

#[test]
fn rate_limit_opens_a_backoff_window_until_the_reported_reset() {
    let reset = SystemTime::now() + Duration::from_secs(600);
    let reset_secs = reset
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let (process, log) = fake_gh(move |args| {
        if args[1] == "rate_limit" {
            ok(&format!(
                r#"{{"resources":{{"core":{{"limit":5000,"remaining":4000,"reset":1}},"graphql":{{"limit":5000,"remaining":0,"reset":{reset_secs}}}}}}}"#
            ))
        } else {
            fail("gh: API rate limit already exceeded for user ID 1. (HTTP 403)")
        }
    });
    let runner = GhRunner::new(process);
    let first = runner.stdout(&call("github.com")).unwrap_err();
    let second = runner.stdout(&call("github.com")).unwrap_err();
    let until = chrono::DateTime::<chrono::Utc>::from(
        SystemTime::UNIX_EPOCH + Duration::from_secs(reset_secs),
    )
    .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    assert_eq!(
        first,
        GithubError::RateLimited {
            until: until.clone()
        }
    );
    assert_eq!(second, GithubError::RateLimited { until });
    assert_eq!(
        log.calls(),
        vec!["github.com api graphql", "github.com api rate_limit"],
        "the second call fails fast without spawning gh"
    );
    let other_host = runner.stdout(&call("ghe.corp")).unwrap_err();
    assert_eq!(other_host.code(), "GH_RATE_LIMITED");
    assert_eq!(
        log.count_containing("ghe.corp api graphql"),
        1,
        "backoff is per host"
    );
}

#[test]
fn secondary_limit_without_an_exhausted_resource_backs_off_a_minute() {
    let (process, _) = fake_gh(|args| {
        if args[1] == "rate_limit" {
            ok(r#"{"resources":{"core":{"remaining":10,"reset":1}}}"#)
        } else {
            fail("gh: You have exceeded a secondary rate limit. (HTTP 403)")
        }
    });
    let runner = GhRunner::new(process);
    let GithubError::RateLimited { until } = runner.stdout(&call("github.com")).unwrap_err() else {
        panic!("expected rate limit");
    };
    let until = chrono::DateTime::parse_from_rfc3339(&until).unwrap();
    let wait = until
        .signed_duration_since(chrono::Utc::now())
        .num_seconds();
    assert!((55..=60).contains(&wait), "backoff is ~60s, got {wait}s");
}

#[test]
fn exhausted_reset_picks_the_latest_exhausted_resource() {
    let stdout = br#"{"resources":{"core":{"remaining":0,"reset":100},"graphql":{"remaining":0,"reset":200},"search":{"remaining":5,"reset":900}}}"#;
    assert_eq!(
        exhausted_reset(stdout),
        Some(SystemTime::UNIX_EPOCH + Duration::from_secs(200))
    );
    assert_eq!(
        exhausted_reset(br#"{"resources":{"core":{"remaining":1,"reset":100}}}"#),
        None
    );
}

#[test]
fn at_most_four_gh_processes_run_at_once() {
    let running = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let (process, _) = {
        let running = running.clone();
        let peak = peak.clone();
        fake_gh(move |_| {
            let now = running.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(now, Ordering::SeqCst);
            // Hold the slot until four calls have overlapped, so a slow
            // machine cannot serialise them; then linger so a fifth would show.
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            while peak.load(Ordering::SeqCst) < 4 && std::time::Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
            }
            std::thread::sleep(Duration::from_millis(50));
            running.fetch_sub(1, Ordering::SeqCst);
            ok("{}")
        })
    };
    let runner = Arc::new(GhRunner::new(process));
    let threads: Vec<_> = (0..10)
        .map(|_| {
            let runner = runner.clone();
            std::thread::spawn(move || runner.stdout(&call("github.com")).map(|_| ()))
        })
        .collect();
    for thread in threads {
        assert_eq!(thread.join().unwrap(), Ok(()));
    }
    assert_eq!(peak.load(Ordering::SeqCst), 4);
}

#[test]
fn build_gh_search_path_keeps_base_precedence_and_deduplicates() {
    let sep = if cfg!(target_os = "windows") {
        ";"
    } else {
        ":"
    };
    let base = format!("{sep}/custom/bin{sep}/usr/bin{sep}");
    let merged = build_gh_search_path(&base, &["/opt/homebrew/bin", "/usr/bin", "/usr/local/bin"]);
    assert_eq!(
        merged,
        format!("/custom/bin{sep}/usr/bin{sep}/opt/homebrew/bin{sep}/usr/local/bin")
    );
}

#[test]
fn resolve_gh_in_path_ignores_empty_segments_and_finds_executable() {
    let sep = if cfg!(target_os = "windows") {
        ";"
    } else {
        ":"
    };
    assert_eq!(resolve_gh_in_path(""), None);
    assert_eq!(resolve_gh_in_path(&format!("{sep}{sep}")), None);

    let root = tempfile::tempdir().expect("tempdir");
    let first = root.path().join("first");
    let second = root.path().join("second");
    std::fs::create_dir_all(&first).unwrap();
    std::fs::create_dir_all(&second).unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::{symlink, PermissionsExt};

        let non_exec = first.join("gh");
        std::fs::write(&non_exec, b"#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&non_exec, std::fs::Permissions::from_mode(0o644)).unwrap();

        let cellar_dir = root.path().join("cellar");
        std::fs::create_dir_all(&cellar_dir).unwrap();
        let target = cellar_dir.join("gh");
        std::fs::write(&target, b"#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755)).unwrap();

        let linked = second.join("gh");
        symlink(&target, &linked).unwrap();

        let search_path = format!("{sep}{}{sep}{}", first.display(), second.display());
        assert_eq!(resolve_gh_in_path(&search_path), Some(linked));
    }

    #[cfg(windows)]
    {
        let exe = second.join("gh.exe");
        std::fs::write(&exe, b"MZ").unwrap();
        let search_path = format!("{sep}{}{sep}{}", first.display(), second.display());
        assert_eq!(resolve_gh_in_path(&search_path), Some(exe));
    }
}

#[cfg(unix)]
#[test]
fn system_gh_runs_binary_from_search_path_and_propagates_path() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("tempdir");
    let gh = dir.path().join("gh");
    std::fs::write(
        &gh,
        "#!/bin/sh\nprintf 'args=%s\\npath=%s\\n' \"$*\" \"$PATH\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();

    let search_path = format!(
        "{}:/termul-gh-test-sentinel:/usr/bin:/bin",
        dir.path().display()
    );
    let output = SystemGh
        .run_with_search_path(&GhCall::new(None, ["auth", "status"]), &search_path)
        .expect("stub gh runs");
    assert!(output.success);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("args=auth status"),
        "expected forwarded args, got: {stdout}"
    );
    assert!(
        stdout.contains("/termul-gh-test-sentinel"),
        "expected refreshed PATH in child env, got: {stdout}"
    );
}

#[test]
fn system_gh_returns_missing_when_gh_absent_from_search_path() {
    let empty = tempfile::tempdir().expect("tempdir");
    let err = SystemGh
        .run_with_search_path(
            &GhCall::new(None, ["--version"]),
            &empty.path().to_string_lossy(),
        )
        .expect_err("missing gh must fail");
    assert!(
        matches!(err, SpawnFailure::Missing),
        "expected SpawnFailure::Missing, got: {err:?}"
    );
}
