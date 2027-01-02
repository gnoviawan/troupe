use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;

use serde_json::json;

use super::*;

struct Homes {
    _root: tempfile::TempDir,
    shared: PathBuf,
    account: PathBuf,
}

fn homes() -> Homes {
    let root = tempfile::tempdir().unwrap();
    let shared = root.path().join("shared");
    let account = root.path().join("account");
    fs::create_dir_all(&shared).unwrap();
    fs::create_dir_all(&account).unwrap();
    for name in HOOK_FILES {
        fs::write(shared.join(name), "").unwrap();
        symlink(shared.join(name), account.join(name)).unwrap();
    }
    Homes {
        _root: root,
        shared,
        account,
    }
}

fn key(dir: &Path, rest: &str) -> String {
    format!("{}/{rest}", dir.display())
}

fn config(entries: &[(String, Value)]) -> Value {
    let state: Map<String, Value> = entries.iter().cloned().collect();
    json!({
        "config": {},
        "layers": [
            { "name": { "type": "user", "file": "/x/config.toml", "profile": null },
              "config": { "hooks": { "state": state } } },
            { "name": { "type": "system", "file": "/etc/codex/config.toml" }, "config": {} }
        ]
    })
}

fn list(keys: &[&str]) -> Value {
    let hooks: Vec<Value> = keys
        .iter()
        .map(|key| json!({ "key": key, "source": "user", "command": "echo hi" }))
        .collect();
    json!({ "data": [{ "hooks": hooks }] })
}

const HOOK: &str = "hooks.json:session_start:0:0";

#[test]
fn shared_trust_moves_to_the_account_key() {
    let h = homes();
    let toml_hook = "config.toml:stop:1:2";
    let read = config(&[
        (key(&h.shared, HOOK), json!({ "trusted_hash": "sha256:ab" })),
        (
            key(&h.shared, toml_hook),
            json!({ "enabled": false, "other": 1 }),
        ),
    ]);
    let (a, b) = (key(&h.account, HOOK), key(&h.account, toml_hook));
    let carried = carried_state(&h.shared, &h.account, &read, &list(&[&a, &b]));
    assert_eq!(
        Value::Object(carried),
        json!({ a: { "trusted_hash": "sha256:ab" }, b: { "enabled": false } })
    );
}

#[test]
fn a_shared_home_named_through_a_link_matches() {
    let h = homes();
    let alias = h.shared.with_file_name("alias");
    symlink(&h.shared, &alias).unwrap();
    let read = config(&[(key(&alias, HOOK), json!({ "trusted_hash": "sha256:ab" }))]);
    let a = key(&h.account, HOOK);
    assert_eq!(
        carried_state(&h.shared, &h.account, &read, &list(&[&a])).len(),
        1
    );
}

#[test]
fn the_accounts_own_entry_wins() {
    let h = homes();
    let a = key(&h.account, HOOK);
    let read = config(&[
        (key(&h.shared, HOOK), json!({ "trusted_hash": "sha256:ab" })),
        (a.clone(), json!({ "enabled": false })),
    ]);
    assert!(carried_state(&h.shared, &h.account, &read, &list(&[&a])).is_empty());
}

#[test]
fn private_files_get_no_trust() {
    for name in HOOK_FILES {
        let h = homes();
        fs::remove_file(h.account.join(name)).unwrap();
        fs::write(h.account.join(name), "").unwrap();
        let read = config(&[(key(&h.shared, HOOK), json!({ "trusted_hash": "sha256:ab" }))]);
        let a = key(&h.account, HOOK);
        assert!(
            carried_state(&h.shared, &h.account, &read, &list(&[&a])).is_empty(),
            "{name}"
        );
    }
}

#[test]
fn entries_of_other_places_and_hooks_are_ignored() {
    let h = homes();
    let other = h.shared.join("nested");
    fs::create_dir_all(&other).unwrap();
    let trust = json!({ "trusted_hash": "sha256:ab" });
    let read = config(&[
        (key(&other, HOOK), trust.clone()),
        (
            key(&h.shared, "hooks.json:session_start:0:1"),
            trust.clone(),
        ),
        (
            key(&h.shared, "config.toml:session_start:0:0"),
            trust.clone(),
        ),
        (format!("relative/{HOOK}"), trust.clone()),
        (format!("plugin@market:{HOOK}"), trust),
    ]);
    let a = key(&h.account, HOOK);
    assert!(carried_state(&h.shared, &h.account, &read, &list(&[&a])).is_empty());
}

#[test]
fn only_user_hooks_and_well_formed_entries_count() {
    let h = homes();
    let a = key(&h.account, HOOK);
    let read = config(&[(key(&h.shared, HOOK), json!({ "trusted_hash": "sha256:ab" }))]);
    let project = json!({ "data": [{ "hooks": [{ "key": a, "source": "project" }] }] });
    assert!(carried_state(&h.shared, &h.account, &read, &project).is_empty());
    for bad in [
        json!("x"),
        json!({ "enabled": "no" }),
        json!({ "trusted_hash": "$HOME" }),
    ] {
        let read = config(&[(key(&h.shared, HOOK), bad)]);
        assert!(carried_state(&h.shared, &h.account, &read, &list(&[&a])).is_empty());
    }
}

#[test]
fn a_command_that_uses_codex_home_gets_no_trust() {
    let h = homes();
    let a = key(&h.account, HOOK);
    let read = config(&[(
        key(&h.shared, HOOK),
        json!({ "trusted_hash": "sha256:ab", "enabled": true }),
    )]);
    let hooks = json!({ "data": [{ "hooks": [
        { "key": a, "source": "user", "command": "sh $CODEX_HOME/hook.sh" }
    ] }] });
    let carried = carried_state(&h.shared, &h.account, &read, &hooks);
    assert_eq!(carried[&a], json!({ "enabled": true }));
}

#[test]
fn keys_split_from_the_right() {
    assert_eq!(
        split_key(r"C:\Users\me\.codex\hooks.json:stop:0:1"),
        Some((r"C:\Users\me\.codex\hooks.json", ":stop:0:1"))
    );
    assert_eq!(parent_of(r"C:\a\hooks.json", "hooks.json"), Some(r"C:\a"));
    assert_eq!(parent_of("/a/myhooks.json", "hooks.json"), None);
    assert_eq!(split_key("/a/hooks.json:stop:x:1"), None);
    assert_eq!(split_key("stop"), None);
}

#[test]
fn merging_keeps_the_users_config() {
    let carried = || Map::from_iter([("k".to_string(), json!({ "enabled": true }))]);
    let mut config = json!({ "model": "m", "hooks": { "state": { "k": { "enabled": false } } } })
        .as_object()
        .unwrap()
        .clone();
    assert!(merge_into_config(&mut config, carried()));
    assert_eq!(config["model"], "m");
    assert_eq!(config["hooks"]["state"]["k"], json!({ "enabled": false }));

    let mut empty = Map::new();
    assert!(merge_into_config(&mut empty, carried()));
    assert_eq!(empty["hooks"]["state"]["k"], json!({ "enabled": true }));

    for odd in [json!({ "hooks": 1 }), json!({ "hooks.state": {} })] {
        assert!(!merge_into_config(
            &mut odd.as_object().unwrap().clone(),
            carried()
        ));
    }
}

#[test]
fn the_precheck_needs_hook_state() {
    let h = homes();
    assert!(!may_have_state(&h.shared));
    fs::write(h.shared.join(CONFIG_FILE), "[hooks.state.\"k\"]\n").unwrap();
    assert!(may_have_state(&h.shared));
}
