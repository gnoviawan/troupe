use serde_json::{Value, json};

use super::{ACQUISITION_OPTIONS, Answers, Change, Choice, Field, Known, LastWords, StepOutcome, View, copy, never_sent};

fn view(patch: Value) -> View {
    let mut body = json!({
        "install_id": "3f9c2e71-8a4d-4b0e-9d6a-1c5f7e0ba21b",
        "anonymous": true,
        "usage": "granted",
        "errors": "undecided",
        "noticed_at_ms": null,
        "disabled_by": null,
        "disabled_by_var": null
    });
    for (key, value) in patch.as_object().expect("a patch object") {
        body[key] = value.clone();
    }
    serde_json::from_value(body).expect("a host view")
}

#[test]
fn a_fresh_host_answers_usage_on_errors_off_and_waits_for_the_notice() {
    let fresh = view(json!({}));
    assert_eq!(fresh.answers(), Answers { usage: true, errors: false });
    assert!(fresh.needs_notice());
    assert!(!fresh.usage_on(), "usage stats wait for the notice");
    let noticed = view(json!({ "noticed_at_ms": 1 }));
    assert!(!noticed.needs_notice());
    assert!(noticed.usage_on());
    assert!(!view(json!({ "noticed_at_ms": 1, "usage": "denied" })).usage_on());
}

#[test]
fn a_change_carries_only_the_fields_it_sets() {
    let body = |change: Change| serde_json::to_value(change).unwrap();
    assert_eq!(body(Change { anonymous: Some(false), ..Change::default() }), json!({ "anonymous": false }));
    assert_eq!(body(Change { reset_install_id: Some(true), ..Change::default() }), json!({ "reset_install_id": true }));
    assert_eq!(body(Answers::DEFAULT.change()), json!({ "noticed": true, "usage": "granted", "errors": "denied" }));
    assert_eq!(Choice::answered(true), Choice::Granted);
}

#[test]
fn an_off_switch_names_its_variable_and_needs_no_notice() {
    let code = |by: &str, var: Value| {
        let view = view(json!({ "disabled_by": by, "disabled_by_var": var }));
        assert!(!view.needs_notice());
        view.off_reason().expect("a reason").code
    };
    assert_eq!(code("env", json!("DO_NOT_TRACK")), "DO_NOT_TRACK");
    assert_eq!(code("env", json!("TROUPE_TELEMETRY")), "TROUPE_TELEMETRY=off");
    assert_eq!(code("ci", json!("GITHUB_ACTIONS")), "GITHUB_ACTIONS");
    assert_eq!(code("ci", Value::Null), "CI");
    assert_eq!(code("config", Value::Null), "telemetry.enabled");
    assert_eq!(view(json!({})).off_reason(), None);
}

#[test]
fn the_copy_and_the_outcomes_read_as_reacts() {
    assert_eq!(copy("notice.title"), "Troupe now shares usage stats");
    assert_eq!(never_sent().collect::<Vec<_>>(), ["Code", "Prompts", "File paths", "Project names", "Your name or email"]);
    assert_eq!(serde_json::to_value(StepOutcome::picked(true)).unwrap(), json!("completed"));
    assert_eq!(serde_json::to_value(StepOutcome::picked(false)).unwrap(), json!("skipped"));
}

#[test]
fn what_usage_stats_hold_reads_word_for_word_as_reacts() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../src/renderer/components/settings/privacy/privacy-copy.ts");
    let react = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let react = react.split_whitespace().collect::<Vec<_>>().join(" ");
    for (key, names) in [
        ("usage.description", "features, agents and models you use, how many turns and tokens"),
        ("answers.usage.description", "features, agents and models you use, how much"),
    ] {
        assert!(copy(key).contains(names), "{key}");
        assert!(react.contains(&format!("'{key}': '{}'", copy(key))), "{key}");
    }
}

#[test]
fn the_acquisition_options_send_the_hosts_source_names() {
    let sent = ACQUISITION_OPTIONS.map(|(heard_from, _)| serde_json::to_value(Change { heard_from, ..Change::default() }).unwrap());
    assert_eq!(
        sent,
        [
            json!({ "heard_from": "github" }),
            json!({ "heard_from": "x" }),
            json!({ "heard_from": "youtube" }),
            json!({ "heard_from": "friend" }),
            json!({ "heard_from": "search" }),
            json!({ "heard_from": "newsletter" }),
            json!({ "heard_from": "other" }),
            json!({}),
        ]
    );
}

#[test]
fn answers_saved_without_a_user_action_grant_nothing() {
    let body = |usage, errors| serde_json::to_value(Answers { usage, errors }.refusals()).unwrap();
    assert_eq!(body(true, true), json!({ "noticed": true }));
    assert_eq!(body(false, true), json!({ "noticed": true, "usage": "denied" }));
    assert_eq!(body(false, false), json!({ "noticed": true, "usage": "denied", "errors": "denied" }));
}

#[test]
fn the_newest_word_on_a_field_wins() {
    let usage = |usage| Change { usage: Some(usage), ..Change::default() };
    let mut words = LastWords::default();
    words.hear_change(2, &usage(Choice::Denied));
    assert!(words.refused_after(1, Field::Usage));
    assert!(!words.refused_after(2, Field::Usage), "a grant asked for later stands");
    assert!(!words.refused_after(1, Field::Errors));
    words.hear_change(3, &usage(Choice::Granted));
    assert!(!words.refused_after(1, Field::Usage));

    let on = view(json!({}));
    let off = view(json!({ "usage": "denied" }));
    words.hear_view(4, Some(&off), &off);
    assert!(!words.refused_after(1, Field::Usage), "it was off before, so this is no new refusal");
    words.hear_view(4, Some(&on), &off);
    assert!(words.refused_after(3, Field::Usage));
}

#[test]
fn only_a_grant_carries_the_count_and_the_one_the_user_saw_once_another_device_answered() {
    let sent = |change: Change, elsewhere| {
        let acted_on = Known { count: Some(4), elsewhere: 0 };
        change.with_count(acted_on, Known { count: Some(6), elsewhere }).consent_count
    };
    let usage = |usage| Change { usage: Some(usage), ..Change::default() };
    assert_eq!(sent(usage(Choice::Granted), 0), Some(6));
    assert_eq!(sent(usage(Choice::Granted), 1), Some(4));
    assert_eq!(sent(usage(Choice::Denied), 0), None);
    assert_eq!(sent(Change { reset_install_id: Some(true), ..Change::default() }, 0), None);
    assert_eq!(usage(Choice::Granted).with_count(Known::default(), Known::default()), usage(Choice::Granted));
}

#[test]
fn the_count_moved_elsewhere_when_it_grew_by_more_than_this_clients_change() {
    let at = |count: Value| view(json!({ "consent_count": count }));
    let refusal = Change::refusing(&[Field::Usage]);
    let before = at(json!(4));
    assert!(!at(json!(4)).moved_elsewhere(Some(&before), None));
    assert!(!at(json!(5)).moved_elsewhere(Some(&before), Some(&refusal)));
    assert!(at(json!(5)).moved_elsewhere(Some(&before), None));
    assert!(at(json!(6)).moved_elsewhere(Some(&before), Some(&refusal)));
    assert!(at(json!(0)).moved_elsewhere(None, None));
    assert!(!view(json!({})).moved_elsewhere(Some(&view(json!({}))), Some(&refusal)), "an older host has no count");
}
