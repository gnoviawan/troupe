//! Property test for env vars on a project-prefs write, from 59c4e82ce (#2584) (#3012, P1.2e).

use proptest::prelude::*;

use super::{ClientFields, EnvVar, REDACTED, Record};

fn env_var() -> impl Strategy<Value = EnvVar> {
    (
        "[A-Z_]{1,6}",
        "[a-z0-9]{0,8}",
        proptest::option::of(any::<bool>()),
        any::<bool>(),
    )
        .prop_map(|(key, value, is_secret, already_redacted)| {
            // A secret the client never loaded arrives as the placeholder itself.
            let value = if is_secret == Some(true) && already_redacted {
                REDACTED.to_string()
            } else {
                value
            };
            EnvVar {
                key,
                value,
                is_secret,
            }
        })
}

proptest! {
    /// From 59c4e82ce (#2584): a project-prefs write dropped every project env var. Plain
    /// values must stay as they are. A secret's raw value must never reach the record: it
    /// becomes `[REDACTED]`, and only a newly typed secret goes to the keychain.
    #[test]
    fn a_prefs_write_keeps_plain_vars_and_never_stores_a_secret(
        vars in proptest::collection::vec(env_var(), 1..8),
    ) {
        let mut record = Record::default();
        record.projects.insert("p1".to_string(), ClientFields::default());
        let known = vec![(
            "p1".to_string(),
            ClientFields { env_vars: Some(vars.clone()), ..ClientFields::default() },
        )];
        let puts = record.apply_env(&known);
        let stored = record.projects["p1"].env_vars.clone().unwrap_or_default();
        prop_assert_eq!(stored.len(), vars.len(), "every var is kept");
        for (var, kept) in vars.iter().zip(&stored) {
            prop_assert_eq!(&kept.key, &var.key);
            if var.is_secret == Some(true) {
                prop_assert_eq!(kept.value.as_str(), REDACTED, "secret {} stored raw", var.key);
            } else {
                prop_assert_eq!(kept, var, "plain var changed");
            }
        }
        let typed: Vec<(&str, &str)> = vars
            .iter()
            .filter(|v| v.is_secret == Some(true) && v.value != REDACTED)
            .map(|v| (v.key.as_str(), v.value.as_str()))
            .collect();
        let sent: Vec<(&str, &str)> = puts.iter().map(|p| (p.key.as_str(), p.value.as_str())).collect();
        prop_assert_eq!(sent, typed, "only newly typed secrets go to the keychain");
    }
}
