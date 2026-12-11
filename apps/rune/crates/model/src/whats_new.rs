//! The desktop What's New check (`use-whats-new.ts`, `tauri-release-notes.ts`): compare the
//! running version with the last version the popup recorded, and normalize release tags the
//! same way before fetching notes.

/// `normalizeVersion`: strip a leading `v` and any build/prerelease metadata, so versions
/// compare on their numeric release components only.
#[must_use]
pub fn normalize_version(version: &str) -> String {
    version.trim().trim_start_matches(['v', 'V']).split(['+', '-']).next().unwrap_or(version).to_owned()
}

fn parts(version: &str) -> Vec<i64> {
    normalize_version(version)
        .split('.')
        .map(|part| part.parse::<i64>().unwrap_or(0))
        .collect()
}

/// `compareVersions`: positive when `a` is newer, negative when older, zero when equal on
/// their numeric components. Missing components read as zero and at least three are compared.
#[must_use]
pub fn compare_versions(a: &str, b: &str) -> i64 {
    let (a, b) = (parts(a), parts(b));
    let len = a.len().max(b.len()).max(3);
    for n in 0..len {
        let diff = a.get(n).copied().unwrap_or(0) - b.get(n).copied().unwrap_or(0);
        if diff != 0 {
            return diff;
        }
    }
    0
}

/// What the boot check decided (`useWhatsNew`). A fresh install records the current version
/// silently; same-version and downgrade launches do nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    Fresh,
    SameOrOlder,
    Updated,
}

#[must_use]
pub fn start(current: &str, last_seen: Option<&str>) -> Start {
    let Some(last_seen) = last_seen.filter(|v| !v.trim().is_empty()) else {
        return Start::Fresh;
    };
    if compare_versions(current, last_seen) > 0 { Start::Updated } else { Start::SameOrOlder }
}


#[cfg(test)]
#[path = "whats_new_tests.rs"]
mod tests;
