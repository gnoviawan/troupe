//! Properties for sweeping browser-shim host dirs (#3012, P1.3x), from 2eec145a3 (#1206): a
//! host that was killed leaves its shim dir behind, and the next host must remove it without
//! touching a live host's dir, a dir still being claimed, or a dir from the older layout.
//!
//! A shim root is generated with host dirs of four kinds: live (its lock held by an open file
//! in this process), dead (a lock file nobody holds), staging (`.staging-*`, live or dead)
//! and legacy (no lock file). The rule: a sweep removes exactly the dead, non-staging dirs.
//!
//! Another test thread that forks can hold a dead host's lock until its child execs, so a
//! sweep may skip a dead dir for a moment. The properties sweep until every dead dir is gone
//! (or a deadline passes) and require that nothing else is ever removed.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use proptest::prelude::*;

use super::{claim_host_dir, sweep_stale_host_dirs, HOST_LOCK_FILE_NAME};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Live,
    Dead,
    LiveStaging,
    DeadStaging,
    Legacy,
}

fn kind() -> impl Strategy<Value = Kind> {
    prop_oneof![
        Just(Kind::Live),
        Just(Kind::Dead),
        Just(Kind::LiveStaging),
        Just(Kind::DeadStaging),
        Just(Kind::Legacy),
    ]
}

/// Lays out one host dir of `kind`; a held lock is returned so it stays held.
fn lay_out(root: &Path, i: usize, kind: Kind) -> (PathBuf, Option<std::fs::File>) {
    let name = match kind {
        Kind::LiveStaging | Kind::DeadStaging => format!(".staging-host-{i}"),
        _ => format!("host-{i}"),
    };
    let dir = root.join(name);
    std::fs::create_dir_all(dir.join("agent")).expect("a host dir");
    std::fs::write(dir.join("agent").join("xdg-open"), b"#!/bin/sh\n").expect("a shim");
    let lock = match kind {
        Kind::Legacy => None,
        Kind::Live | Kind::LiveStaging => {
            let file = std::fs::File::create(dir.join(HOST_LOCK_FILE_NAME)).expect("a lock file");
            file.try_lock().expect("the lock");
            Some(file)
        }
        Kind::Dead | Kind::DeadStaging => {
            std::fs::File::create(dir.join(HOST_LOCK_FILE_NAME)).expect("a lock file");
            None
        }
    };
    (dir, lock)
}

/// Sweeps until every dir in `gone` is removed or the deadline passes, checking after each
/// sweep that every dir in `kept` is still there.
fn sweep_until(root: &Path, gone: &[PathBuf], kept: &[PathBuf]) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        sweep_stale_host_dirs(root);
        if let Some(lost) = kept.iter().find(|dir| !dir.exists()) {
            return Err(format!("{} was removed", lost.display()));
        }
        if gone.iter().all(|dir| !dir.exists()) {
            return Ok(());
        }
        if Instant::now() > deadline {
            return Err(format!(
                "still there: {:?}",
                gone.iter().filter(|d| d.exists()).collect::<Vec<_>>()
            ));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// A sweep removes exactly the dead hosts' dirs.
    #[test]
    fn a_sweep_removes_exactly_the_dead_hosts_dirs(kinds in proptest::collection::vec(kind(), 0..8)) {
        let root = tempfile::tempdir().expect("a shim root");
        let laid: Vec<(Kind, PathBuf, Option<std::fs::File>)> = kinds
            .iter()
            .enumerate()
            .map(|(i, kind)| {
                let (dir, lock) = lay_out(root.path(), i, *kind);
                (*kind, dir, lock)
            })
            .collect();
        let gone: Vec<PathBuf> = laid.iter().filter(|(k, _, _)| *k == Kind::Dead).map(|(_, d, _)| d.clone()).collect();
        let kept: Vec<PathBuf> = laid.iter().filter(|(k, _, _)| *k != Kind::Dead).map(|(_, d, _)| d.clone()).collect();
        sweep_until(root.path(), &gone, &kept).map_err(TestCaseError::fail)?;
        // A legacy or live dir keeps its contents too.
        for dir in &kept {
            prop_assert!(dir.join("agent").join("xdg-open").exists(), "{} lost its shim", dir.display());
        }
    }

    /// A claimed host dir survives sweeps while its claim is held, and is swept once dropped.
    #[test]
    fn a_claimed_dir_is_swept_only_after_its_host_is_gone(others in 0usize..3) {
        let root = tempfile::tempdir().expect("a shim root");
        let claims: Vec<_> = (0..=others).map(|_| claim_host_dir(root.path()).expect("a claim")).collect();
        let paths: Vec<PathBuf> = claims.iter().map(|c| c.path.clone()).collect();
        sweep_stale_host_dirs(root.path());
        for path in &paths {
            prop_assert!(path.exists(), "a held claim {} was swept", path.display());
        }
        let mut claims = claims;
        let released = claims.remove(0);
        let released_path = released.path.clone();
        drop(released);
        sweep_until(root.path(), std::slice::from_ref(&released_path), &paths[1..]).map_err(TestCaseError::fail)?;
    }
}
