use std::time::{Duration, UNIX_EPOCH};

use super::*;

const GEMINI: Option<ModelGroup> = Some(ModelGroup::Gemini);
const OTHER: Option<ModelGroup> = Some(ModelGroup::ThirdParty);

fn at(secs: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(secs)
}

#[test]
fn models_fall_into_their_group() {
    for (model, group) in [
        ("gemini-4-neon-high", GEMINI),
        ("Gemini 3.1 Pro (High)", GEMINI),
        ("claude-sonnet-4-6", OTHER),
        ("gpt-oss-120b-medium", OTHER),
        ("Claude Opus 4.6 (Thinking)", OTHER),
        ("orchestrator", None),
        ("", None),
    ] {
        assert_eq!(ModelGroup::of_model(model), group, "{model}");
    }
    for (model, group) in [
        ("gemini-3.8-flash-high", GEMINI),
        ("claude-opus-4-6-thinking", OTHER),
        ("gpt-oss-120b-medium", OTHER),
        ("default", None),
        ("something-else", None),
    ] {
        assert_eq!(
            ModelGroup::of_kind(ModelKind::of_model_id(model)),
            group,
            "{model}"
        );
    }
    for group in [ModelGroup::Gemini, ModelGroup::ThirdParty] {
        assert_eq!(ModelGroup::parse(group.as_str()), Some(group));
    }
}

#[test]
fn a_limit_holds_only_for_its_group() {
    let limits = GroupLimits::default();
    limits.mark("a", GEMINI, at(100));
    assert_eq!(limits.snapshot(GEMINI).get("a").copied(), Some(at(100)));
    assert_eq!(limits.snapshot(OTHER).get("a").copied(), None);
    assert_eq!(limits.snapshot(None).get("a").copied(), Some(at(100)));
    assert_eq!(limits.snapshot(GEMINI).get("b").copied(), None);
}

#[test]
fn a_limit_of_an_unknown_model_holds_for_every_group() {
    let limits = GroupLimits::default();
    limits.mark("a", None, at(100));
    limits.mark("a", GEMINI, at(200));
    assert_eq!(limits.snapshot(OTHER).get("a").copied(), Some(at(100)));
    assert_eq!(limits.snapshot(GEMINI).get("a").copied(), Some(at(200)));
}

#[test]
fn the_later_time_stays() {
    let limits = GroupLimits::default();
    limits.mark("a", GEMINI, at(200));
    limits.mark("a", GEMINI, at(100));
    assert_eq!(limits.snapshot(GEMINI).get("a").copied(), Some(at(200)));
    limits.mark("a", GEMINI, at(300));
    assert_eq!(limits.snapshot(GEMINI).get("a").copied(), Some(at(300)));
}

#[test]
fn active_limits_are_the_latest_per_account() {
    let limits = GroupLimits::default();
    limits.mark("a", GEMINI, at(100));
    limits.mark("a", OTHER, at(300));
    limits.mark("b", None, at(150));
    assert_eq!(
        limits.active(at(50)),
        HashMap::from([("a".to_string(), at(300)), ("b".to_string(), at(150))])
    );
    assert_eq!(
        limits.active(at(150)),
        HashMap::from([("a".to_string(), at(300))])
    );
}

#[test]
fn forgetting_an_account_drops_all_its_limits() {
    let limits = GroupLimits::default();
    limits.mark("a", GEMINI, at(100));
    limits.mark("a", None, at(200));
    limits.mark("b", OTHER, at(300));
    assert!(limits.forget("a"));
    assert!(!limits.forget("a"));
    assert_eq!(
        limits.snapshot(None),
        HashMap::from([("b".to_string(), at(300))])
    );
}

#[test]
fn a_saved_model_falls_back_to_its_name() {
    assert_eq!(group_of_saved(Some("m-17"), Some("Claude Opus")), OTHER);
    assert_eq!(group_of_saved(Some("gemini-9-new"), None), GEMINI);
    assert_eq!(group_of_saved(None, None), None);
}
