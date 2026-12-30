use serde_json::json;

use super::{Limit, Source, TimeLimits};
use crate::settings::Timeout;

fn reply() -> serde_json::Value {
    json!({
        "turn": { "secs": null, "source": "default" },
        "turnIdle": { "secs": 90, "source": "env" },
        "sessionNew": { "secs": 120, "source": "setting" },
        "sessionReopen": { "secs": 60, "source": "default" },
    })
}

#[test]
fn the_hosts_answer_reads_into_four_limits() {
    let limits = TimeLimits::parse(&reply()).expect("parse");
    assert_eq!(limits.turn, Limit { secs: None, source: Source::Default });
    assert_eq!(limits.get(Timeout::TurnIdleTimeout), Limit { secs: Some(90), source: Source::Env });
    assert_eq!(limits.get(Timeout::SessionNewTimeout), Limit { secs: Some(120), source: Source::Setting });
    assert_eq!(limits.get(Timeout::SessionReopenTimeout).secs, Some(60));
}

#[test]
fn an_answer_missing_a_limit_or_naming_an_unknown_source_is_refused() {
    let mut missing = reply();
    missing.as_object_mut().expect("object").remove("sessionNew");
    assert_eq!(
        TimeLimits::parse(&missing),
        Err("ACP time limits response had no sessionNew".to_owned())
    );
    let mut unknown = reply();
    unknown["turn"]["source"] = json!("operator");
    assert!(TimeLimits::parse(&unknown).is_err());
    let mut text = reply();
    text["turn"]["secs"] = json!("soon");
    assert!(TimeLimits::parse(&text).is_err());
}

#[test]
fn only_a_limit_the_environment_pins_gets_a_notice() {
    let limits = TimeLimits::parse(&reply()).expect("parse");
    assert_eq!(
        limits.pinned_notes(),
        vec![(
            Timeout::TurnIdleTimeout,
            "If an answer goes quiet: using 90 seconds from server setup. This menu applies after a restart without that setup."
                .to_owned()
        )]
    );
    let mut calm = reply();
    calm["turnIdle"] = json!({ "secs": null, "source": "default" });
    assert!(TimeLimits::parse(&calm).expect("parse").pinned_notes().is_empty());
}

#[test]
fn each_timeout_names_its_host_limit() {
    let names: Vec<_> = Timeout::ALL.iter().map(|t| t.limit_name()).collect();
    assert_eq!(names, ["turn", "turnIdle", "sessionNew", "sessionReopen"]);
}
