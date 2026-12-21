//! Property for a default account change reaching the projects that follow it (#3012, P1.3k),
//! from 1ab97e542 (#2513): making another account the default restarted no project's chats, so
//! projects without their own account kept running on the old default.
//!
//! The oracle is React's `setDefaultAccount` (`ProviderSettings.tsx`):
//! `snapshot && accountId !== snapshot.defaultAccountId ? projects.filter((p) =>
//! !snapshot.projectAccounts[p.id]) : []`. The host stores `projectAccounts` as project id to a
//! known account id and removes the entry to follow the default, so the snapshots here hold only
//! account ids.

use std::collections::BTreeMap;

use model::settings::accounts::Provider;
use proptest::prelude::*;
use proptest::sample::select;
use serde_json::{Value, json};

use super::Target;
use crate::tests::loaded;

const PROJECTS: [&str; 3] = ["p-a", "p-b", "p-c"];
const ACCOUNTS: [&str; 3] = ["default", "work", "home"];
/// The Claude agent's config id, under which a project's credentials are renewed.
const CLAUDE: &str = "acp-registry:claude-acp";

fn snapshot(default: &str, overrides: &BTreeMap<String, String>) -> Value {
    let accounts: Vec<Value> = ACCOUNTS
        .iter()
        .map(|id| json!({ "id": id, "name": id, "builtin": *id == "default", "signedIn": true }))
        .collect();
    json!({ "accounts": accounts, "defaultAccountId": default, "projectAccounts": overrides, "chatAccounts": {}, "autoSwitch": false })
}

/// React's followers: none without a snapshot or when the default does not change, else every
/// project with no account of its own.
fn react_followers(snapshot: Option<&Value>, target: &str) -> Vec<String> {
    let Some(snapshot) = snapshot else {
        return Vec::new();
    };
    if snapshot["defaultAccountId"].as_str() == Some(target) {
        return Vec::new();
    }
    PROJECTS
        .iter()
        .filter(|p| snapshot["projectAccounts"].get(**p).is_none())
        .map(|p| (*p).to_owned())
        .collect()
}

proptest! {
    /// Making `target` the default renews the credentials of exactly the projects React
    /// restarts, and of no other project, by the time `accounts_make_default` returns. Whether
    /// that happens before the host request goes out is not observable here: the renewal sends
    /// nothing a test can order against the request.
    #[test]
    fn a_new_default_reaches_exactly_the_projects_that_follow_it(
        default in select(&ACCOUNTS[..]),
        target in select(&ACCOUNTS[..]),
        overrides in proptest::collection::btree_map(select(&PROJECTS[..]).prop_map(str::to_owned), select(&ACCOUNTS[..]).prop_map(str::to_owned), 0..=3),
        has_snapshot in prop_oneof![9 => Just(true), 1 => Just(false)],
    ) {
        let mut s = loaded();
        s.agents_loaded(Some(json!([{ "id": CLAUDE, "name": "Claude Code", "command": "claude-acp" }])));
        let snap = has_snapshot.then(|| snapshot(default, &overrides));
        s.account_group_mut(Provider::Claude).snapshot = snap.clone();
        let before: Vec<u64> = PROJECTS.iter().map(|p| s.session.chat.acp.credential_epoch(CLAUDE, p)).collect();
        s.accounts_make_default(Target { provider: Provider::Claude, id: target.to_owned(), name: target.to_owned() });
        let renewed: Vec<String> = PROJECTS
            .iter()
            .zip(before)
            .filter(|(p, was)| s.session.chat.acp.credential_epoch(CLAUDE, p) > *was)
            .map(|(p, _)| (*p).to_owned())
            .collect();
        prop_assert_eq!(renewed, react_followers(snap.as_ref(), target), "default {}, target {}, overrides {:?}", default, target, overrides);
    }
}
