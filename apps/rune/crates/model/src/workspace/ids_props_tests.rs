//! Property test for path normalization, from 5db51c17e (#2133) (#3012, P1.2e).

use proptest::prelude::*;
use proptest::sample::select;

use super::ids::normalize_path;

/// POSIX-style paths built from parts that move a path (`.`, `..`, empty) and plain names.
fn parts() -> impl Strategy<Value = Vec<&'static str>> {
    proptest::collection::vec(select(&["src", "a", "b.rs", ".", "..", ""][..]), 1..6)
}

proptest! {
    /// From 5db51c17e (#2133): resolving `.` and `..` gave a relative path a leading slash,
    /// turning `src/../a` into `/a`, an absolute path somewhere else. A relative path stays
    /// relative, and an absolute one stays absolute.
    #[test]
    fn normalizing_keeps_a_path_relative_or_absolute(parts in parts(), absolute in any::<bool>()) {
        let joined = parts.join("/");
        let path = if absolute { format!("/{joined}") } else { joined };
        prop_assume!(!path.is_empty());
        let normalized = normalize_path(&path);
        // An empty first part also makes the path start with `/`.
        if path.starts_with('/') {
            prop_assert!(normalized.starts_with('/'), "{:?} became {:?}", path, normalized);
        } else {
            // A relative path that resolves to its own folder still becomes "/" (#3051),
            // in both clients; that case is pinned by the ignored test below.
            prop_assert!(
                !normalized.starts_with('/') || normalized == "/",
                "{:?} became {:?}", path, normalized
            );
        }
    }

    /// Normalizing twice gives what normalizing once gives.
    #[test]
    fn normalizing_is_idempotent(parts in parts(), absolute in any::<bool>()) {
        let joined = parts.join("/");
        let path = if absolute { format!("/{joined}") } else { joined };
        let once = normalize_path(&path);
        prop_assert_eq!(normalize_path(&once), once);
    }
}

/// #3051: `.`, `./` and `a/..` resolve to their own folder and come back as `/`, the root.
/// React's `normalizePath` does the same, so the fix changes both clients together.
#[test]
#[ignore = "#3051: a relative path resolving to its own folder becomes /"]
fn a_path_resolving_to_its_own_folder_stays_relative() {
    for path in [".", "./", "a/.."] {
        assert!(
            !normalize_path(path).starts_with('/'),
            "{path:?} became {:?}",
            normalize_path(path)
        );
    }
}
