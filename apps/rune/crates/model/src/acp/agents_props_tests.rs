//! Property tests for the plan-limit rule of an agent error, from 7713a20ee (#2040)
//! (#3012, P1.2r).
//!
//! A plan or rate limit turns a chat's error into the usage-limit banner. 7713a20ee ported
//! React's Antigravity rule: an Antigravity limit counts only for an Antigravity chat, an
//! Antigravity chat counts only that limit, and the banner's reset time comes from the
//! error's `resetsAt`.

use proptest::prelude::*;
use proptest::sample::select;
use serde_json::{Map, Value, json};

use super::{ErrorDetail, rejected_rate_limit};

const ANTIGRAVITY_CHAT: &str = "acp-registry:antigravity-acp";

#[derive(Clone, Debug)]
struct Data {
    agent: Option<&'static str>,
    kind: Option<&'static str>,
    info: Option<&'static str>,
    resets_at: Option<Value>,
}

fn data() -> impl Strategy<Value = Data> {
    (
        proptest::option::of(select(&["antigravity", "claude", "codex"][..])),
        proptest::option::of(select(
            &[
                "rate_limited",
                "quota_exhausted",
                "auth_required",
                "QUOTA_EXHAUSTED",
            ][..],
        )),
        proptest::option::of(select(
            &["usageLimitExceeded", "rateLimitExceeded", "other"][..],
        )),
        proptest::option::of(prop_oneof![
            (1u64..4_000_000_000_000).prop_map(|ms| json!(ms)),
            (1.0f64..4.0e12).prop_map(|ms| json!(ms)),
            Just(json!(0)),
            Just(json!(-5_000)),
            Just(json!("1700000000000")),
        ]),
    )
        .prop_map(|(agent, kind, info, resets_at)| Data {
            agent,
            kind,
            info,
            resets_at,
        })
}

fn value(d: &Data) -> Value {
    let mut o = Map::new();
    if let Some(a) = d.agent {
        o.insert("agent".into(), json!(a));
    }
    if let Some(k) = d.kind {
        o.insert("errorKind".into(), json!(k));
    }
    if let Some(i) = d.info {
        o.insert("codexErrorInfo".into(), json!(i));
    }
    if let Some(r) = &d.resets_at {
        o.insert("resetsAt".into(), r.clone());
    }
    Value::Object(o)
}

fn detail(data: Option<Value>) -> ErrorDetail {
    ErrorDetail {
        code: None,
        data,
        provider: None,
    }
}

/// The Antigravity plan limit: an `antigravity` error whose kind is `quota_exhausted`.
fn antigravity_limit(d: &Data) -> bool {
    d.agent == Some("antigravity") && d.kind == Some("quota_exhausted")
}

proptest! {
    /// From 7713a20ee (#2040): for an Antigravity chat, only Antigravity's own plan limit
    /// counts. For any other chat an Antigravity error never counts, and a `rate_limited` or
    /// `quota_exhausted` kind or a Codex usage or rate limit does. Data that isn't an object
    /// never counts.
    #[test]
    fn a_plan_limit_counts_only_for_its_own_agent(
        d in data(),
        chat in proptest::option::of(select(&[ANTIGRAVITY_CHAT, "acp-registry:codex-acp", "claude", ""][..])),
        not_an_object in proptest::option::of(prop_oneof![Just(Value::Null), Just(json!("quota_exhausted")), Just(json!([1]))]),
    ) {
        if let Some(other) = not_an_object {
            prop_assert!(!detail(Some(other)).plan_limit(chat));
            prop_assert!(!detail(None).plan_limit(chat));
            return Ok(());
        }
        let got = detail(Some(value(&d))).plan_limit(chat);
        let want = if chat == Some(ANTIGRAVITY_CHAT) {
            antigravity_limit(&d)
        } else if d.agent == Some("antigravity") {
            false
        } else {
            matches!(d.kind, Some("rate_limited" | "quota_exhausted"))
                || matches!(d.info, Some("usageLimitExceeded" | "rateLimitExceeded"))
        };
        prop_assert_eq!(got, want, "{:?} for {:?}", d, chat);
    }

    /// From 7713a20ee (#2040): the rejected rate limit's `resetsAt` is the error's
    /// `resetsAt` (epoch ms) in whole seconds, only for an Antigravity plan limit with a
    /// positive number there, and null otherwise. Its kind comes from the message: `5-hour`
    /// is the five-hour window and `weekly` the seven-day one, in any case.
    #[test]
    fn a_rejected_rate_limit_resets_when_the_antigravity_limit_does(
        d in data(),
        message in select(&["You hit the 5-HOUR limit", "weekly limit reached", "Rate limited", "5-hour and weekly"][..]),
    ) {
        let v = value(&d);
        let got = rejected_rate_limit(message, Some(&v));
        let reset = match (&d.resets_at, antigravity_limit(&d)) {
            (Some(Value::Number(n)), true) => n.as_f64().filter(|ms| *ms > 0.0).map(|ms| json!((ms / 1000.0).floor())),
            _ => None,
        };
        prop_assert_eq!(&got["resetsAt"], &reset.unwrap_or(Value::Null), "{:?}", d);
        let lower = message.to_lowercase();
        let kind = if lower.contains("5-hour") { json!("five_hour") } else if lower.contains("weekly") { json!("seven_day") } else { Value::Null };
        prop_assert_eq!(&got["kind"], &kind);
        prop_assert_eq!(&got["status"], &json!("rejected"));
    }

    /// The same reset rule on the one branch that sets it: an Antigravity plan limit with a
    /// positive `resetsAt`, as an integer or a float, always resets at its whole second.
    /// The mixed property above reaches this branch only about once in 240 cases.
    #[test]
    fn an_antigravity_limit_resets_at_its_whole_second(
        ms in prop_oneof![
            (1u64..4_000_000_000_000).prop_map(|ms| json!(ms)),
            (0.5f64..4.0e12).prop_map(|ms| json!(ms)),
        ],
        message in select(&["You hit the 5-HOUR limit", "weekly limit reached", "Rate limited"][..]),
    ) {
        let data = json!({ "agent": "antigravity", "errorKind": "quota_exhausted", "resetsAt": ms });
        let got = rejected_rate_limit(message, Some(&data));
        let seconds = (ms.as_f64().expect("a number") / 1000.0).floor();
        prop_assert_eq!(&got["resetsAt"], &json!(seconds), "{}", ms);
    }
}
