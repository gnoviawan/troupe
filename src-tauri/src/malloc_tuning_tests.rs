use super::*;

fn with_env(vars: &[(&str, &str)]) -> Vec<Threshold> {
    thresholds_to_set(|name| {
        vars.iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| (*value).to_string())
    })
}

#[test]
fn a_plain_environment_sets_both_thresholds() {
    assert_eq!(with_env(&[]), [Threshold::Mmap, Threshold::Trim]);
}

#[test]
fn an_operator_tunable_wins_over_ours() {
    assert_eq!(
        with_env(&[(
            "GLIBC_TUNABLES",
            "glibc.malloc.arena_max=4:glibc.malloc.trim_threshold=4194304",
        )]),
        [Threshold::Mmap]
    );
    assert_eq!(
        with_env(&[("GLIBC_TUNABLES", "glibc.malloc.mmap_threshold=131072")]),
        [Threshold::Trim]
    );
}

#[test]
fn an_operator_legacy_variable_wins_over_ours() {
    assert_eq!(
        with_env(&[("MALLOC_MMAP_THRESHOLD_", "131072")]),
        [Threshold::Trim]
    );
    assert!(with_env(&[
        ("MALLOC_MMAP_THRESHOLD_", "131072"),
        ("GLIBC_TUNABLES", "glibc.malloc.trim_threshold=4194304"),
    ])
    .is_empty());
}

#[test]
fn unrelated_malloc_settings_change_nothing() {
    assert_eq!(
        with_env(&[
            ("MALLOC_ARENA_MAX", "2"),
            (
                "GLIBC_TUNABLES",
                "glibc.malloc.trim_threshold_x=1:glibc.malloc.tcache_count=0"
            ),
        ]),
        [Threshold::Mmap, Threshold::Trim]
    );
}
