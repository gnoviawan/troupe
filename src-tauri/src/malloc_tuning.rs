//! Let glibc give back the free memory at the top of each malloc arena.
//!
//! glibc raises its own thresholds when a large block is freed: the mmap
//! threshold up to 32 MiB and the trim threshold up to twice that. A thread
//! arena is built from 64 MiB heaps, so after one large history read a freed
//! arena top almost never reaches the trim threshold. `malloc_trim` does not
//! shrink those tops either, so `heap_trim.rs` cannot release them.
//!
//! Setting a threshold turns that adjustment off. Both are set, because they
//! pull apart:
//! - The trim threshold is low, so each arena keeps at most about 1 MiB.
//! - The mmap threshold stays at glibc's maximum. A low one moves large blocks
//!   out of the arenas, which then grow one small `mprotect` at a time, and
//!   parallel history reads queue on the process memory-map lock.
//!
//! `mallopt` applies to this process only. Agents and terminals keep the
//! defaults. On targets without glibc this does nothing.

#![cfg_attr(not(all(target_os = "linux", target_env = "gnu")), allow(dead_code))]

const MIB: i32 = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Threshold {
    Mmap,
    Trim,
}

impl Threshold {
    const ALL: [Self; 2] = [Self::Mmap, Self::Trim];

    fn bytes(self) -> i32 {
        match self {
            Self::Mmap => 32 * MIB,
            Self::Trim => MIB,
        }
    }

    /// The name inside `GLIBC_TUNABLES`.
    fn tunable(self) -> &'static str {
        match self {
            Self::Mmap => "glibc.malloc.mmap_threshold",
            Self::Trim => "glibc.malloc.trim_threshold",
        }
    }

    /// The older variable for the same setting. The trailing underscore is
    /// part of glibc's name.
    fn env_alias(self) -> &'static str {
        match self {
            Self::Mmap => "MALLOC_MMAP_THRESHOLD_",
            Self::Trim => "MALLOC_TRIM_THRESHOLD_",
        }
    }

    fn set_by_operator(self, env: &impl Fn(&str) -> Option<String>) -> bool {
        env(self.env_alias()).is_some()
            || env("GLIBC_TUNABLES").is_some_and(|tunables| {
                tunables
                    .split(':')
                    .filter_map(|entry| entry.split_once('='))
                    .any(|(name, _)| name == self.tunable())
            })
    }
}

/// The thresholds this process should set. One the operator already set
/// through the environment is left alone.
pub(crate) fn thresholds_to_set(env: impl Fn(&str) -> Option<String>) -> Vec<Threshold> {
    Threshold::ALL
        .into_iter()
        .filter(|threshold| !threshold.set_by_operator(&env))
        .collect()
}

/// What [`apply`] did, kept until logging is up.
#[must_use = "log the outcome once logging is up"]
#[derive(Debug, Default)]
pub struct MallocTuning {
    applied: Vec<Threshold>,
    failed: Vec<Threshold>,
}

impl MallocTuning {
    pub fn log(&self) {
        for threshold in &self.applied {
            log::info!("[malloc] set {}={}", threshold.tunable(), threshold.bytes());
        }
        for threshold in &self.failed {
            log::warn!(
                "[malloc] glibc refused {}={}",
                threshold.tunable(),
                threshold.bytes()
            );
        }
    }
}

/// Set the thresholds. Call it before the process starts a second thread, so
/// no arena is used under the old ones.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub fn apply() -> MallocTuning {
    let env = |name: &str| std::env::var_os(name).map(|value| value.to_string_lossy().into_owned());
    let (applied, failed) = thresholds_to_set(env).into_iter().partition(|threshold| {
        let param = match threshold {
            Threshold::Mmap => libc::M_MMAP_THRESHOLD,
            Threshold::Trim => libc::M_TRIM_THRESHOLD,
        };
        // SAFETY: `mallopt` takes the main arena's lock and only stores the
        // value. Both parameters accept any `int`.
        unsafe { libc::mallopt(param, threshold.bytes()) == 1 }
    });
    MallocTuning { applied, failed }
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub fn apply() -> MallocTuning {
    MallocTuning::default()
}

#[cfg(test)]
#[path = "malloc_tuning_tests.rs"]
mod tests;
