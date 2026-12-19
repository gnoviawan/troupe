//! Property test for the env of an agent config derived from the catalog, from abcb6382a
//! (#2819) (#3012, P1.2m).

use std::collections::BTreeMap;

use proptest::prelude::*;
use proptest::sample::select;
use serde_json::{Map, Value, json};

use super::derive_host_config;

const PLATFORMS: [&str; 2] = ["linux-x86_64", "darwin-aarch64"];

/// An env object as the catalog may hold it: string values, and values that aren't strings.
fn env() -> impl Strategy<Value = Option<Value>> {
    proptest::option::of(proptest::collection::btree_map(
        select(&["A", "B", "PATH"][..]),
        prop_oneof![
            3 => select(&["1", "x", ""][..]).prop_map(|s| json!(s)),
            1 => Just(json!(7)),
            1 => Just(Value::Null),
        ],
        0..3,
    ))
    .prop_map(|m| m.map(|m| Value::Object(m.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())))
}

/// The string entries of an env object, as a stored config keeps them.
fn strings(env: Option<&Value>) -> BTreeMap<String, String> {
    env.and_then(Value::as_object)
        .map(|o| {
            o.iter()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Clone, Debug)]
struct Agent {
    id: &'static str,
    installed: Option<Option<Value>>,
    binary: Vec<(&'static str, Option<Value>)>,
    npx: Option<Option<Value>>,
    uvx: Option<Option<Value>>,
    platform: Option<&'static str>,
}

fn agent() -> impl Strategy<Value = Agent> {
    (
        select(&["claude-acp", "codex-acp", "gemini"][..]),
        proptest::option::of(env()),
        proptest::collection::vec((select(&PLATFORMS[..]), env()), 0..3),
        proptest::option::of(env()),
        proptest::option::of(env()),
        proptest::option::of(select(&PLATFORMS[..])),
    )
        .prop_map(|(id, installed, binary, npx, uvx, platform)| Agent {
            id,
            installed,
            binary,
            npx,
            uvx,
            platform,
        })
}

fn catalog_entry(a: &Agent) -> Value {
    let mut distribution = Map::new();
    if !a.binary.is_empty() {
        let mut binary = Map::new();
        for (plat, env) in &a.binary {
            binary.insert(
                (*plat).to_owned(),
                json!({ "archive": "x.tgz", "env": env }),
            );
        }
        distribution.insert("binary".into(), Value::Object(binary));
    }
    if let Some(env) = &a.npx {
        distribution.insert("npx".into(), json!({ "package": "pkg", "env": env }));
    }
    if let Some(env) = &a.uvx {
        distribution.insert("uvx".into(), json!({ "package": "pkg", "env": env }));
    }
    let mut agent = json!({ "distribution": distribution });
    if let Some(env) = &a.installed {
        agent["installed"] = json!({ "command": "/bin/agent", "env": env });
    }
    agent
}

proptest! {
    /// From abcb6382a (#2819): a config derived from the catalog keeps its distribution's env.
    /// An installed agent takes its installed env, or, when that is empty and the agent is not
    /// installed through the pinned npm flow, the env of its host platform's binary. An npx or
    /// uvx agent takes that distribution's env. Only string values are kept.
    #[test]
    fn a_derived_config_keeps_its_distributions_env(a in agent()) {
        let entry = catalog_entry(&a);
        let config = derive_host_config(a.id, "Agent", &entry, a.platform);
        let want = if let Some(installed) = &a.installed {
            let own = strings(installed.as_ref());
            if !own.is_empty() || a.id == "claude-acp" {
                own
            } else {
                let plat = a.platform.and_then(|p| a.binary.iter().rev().find(|(q, _)| *q == p));
                strings(plat.and_then(|(_, env)| env.as_ref()))
            }
        } else if let Some(env) = &a.npx {
            strings(env.as_ref())
        } else if let Some(env) = &a.uvx {
            strings(env.as_ref())
        } else {
            prop_assert!(config.is_none(), "{:?}", config);
            return Ok(());
        };
        let config = config.expect("a config");
        prop_assert_eq!(config.env, want, "{}", entry);
    }
}
