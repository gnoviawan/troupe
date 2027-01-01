use serde_json::json;

use super::*;

fn by_mode(mode: &str) -> ModeReports {
    ModeReports {
        by_mode: Some(mode.to_string()),
        by_option: None,
    }
}

#[test]
fn only_a_report_during_the_switch_counts() {
    let mut switches = ModeSwitches::default();
    switches.note("chat", "auto");
    let first = switches.begin("chat");
    switches.note("other", "auto");
    assert_eq!(switches.end(first), ModeReports::default());

    let second = switches.begin("chat");
    switches.note("chat", "auto");
    switches.note("chat", "plan");
    assert_eq!(switches.end(second), by_mode("plan"));
    assert_eq!(switches.end(second), ModeReports::default());
}

/// Someone sets an option of the chat while the host switches its mode.
#[test]
fn two_switches_at_once_both_get_the_report() {
    let mut switches = ModeSwitches::default();
    let mode = switches.begin("chat");
    let option = switches.begin("chat");
    switches.note("chat", "auto");
    assert_eq!(switches.end(option), by_mode("auto"));
    switches.note("chat", "plan");
    assert_eq!(switches.end(mode), by_mode("plan"));
}

#[test]
fn an_update_as_the_agent_sent_it_counts_too() {
    let mut switches = ModeSwitches::default();
    let switch = switches.begin("child");
    let updates = [
        ("current_mode_update", json!({ "currentModeId": "auto" })),
        (
            "config_option_update",
            json!({ "configOptions": [{ "id": "mode", "currentValue": "plan" }] }),
        ),
        ("agent_message_chunk", json!({ "currentModeId": "other" })),
    ];
    for (kind, update) in updates {
        switches.note_update("child", kind, update.as_object().unwrap());
    }
    assert_eq!(switches.end(switch).all(), ["auto", "plan"]);
}

/// The answer to one switch tells the mode to those asked for before it: the
/// agent did it after them. A later one is still to come.
#[test]
fn an_answer_counts_as_a_report_for_the_switches_before_it() {
    let by_option = |mode: &str| ModeReports {
        by_mode: None,
        by_option: Some(mode.to_string()),
    };
    let options = |mode: &str| json!([{ "id": "mode", "currentValue": mode }]);
    let mut switches = ModeSwitches::default();
    let (host, picked, later) = (
        switches.begin("chat"),
        switches.begin("chat"),
        switches.begin("chat"),
    );
    let other = switches.begin("other");
    let none = ModeReports::default();
    assert_eq!(
        switches.took_options(picked, "chat", &options("auto")),
        none
    );
    assert_eq!(switches.end(host), by_option("auto"));
    assert_eq!(switches.end(later), none);
    assert_eq!(switches.end(other), none);

    let (host, picked) = (switches.begin("chat"), switches.begin("chat"));
    assert_eq!(switches.took_mode(picked, "chat", "auto"), none);
    assert_eq!(switches.end(host), by_mode("auto"));

    // Taken, but it says that it is in another one.
    let (host, picked) = (switches.begin("chat"), switches.begin("chat"));
    switches.note("chat", "plan");
    assert_eq!(switches.took_mode(picked, "chat", "auto"), by_mode("plan"));
    assert_eq!(switches.end(host), by_mode("plan"));

    // An agent that answers an option without its options.
    let (host, picked) = (switches.begin("chat"), switches.begin("chat"));
    let model = switches.begin("chat");
    switches.took_option(model, "chat", "model", &json!("auto"));
    switches.took_option(picked, "chat", "mode", &json!("auto"));
    assert_eq!(switches.end(host), by_option("auto"));
}

#[test]
fn a_followed_session_has_what_its_agent_reports_last() {
    let option = |value: &str| json!([{ "id": "auto_approve", "currentValue": value }]);
    let modes = json!({ "currentModeId": "default", "availableModes": [{ "id": "default" }] });
    let mut switches = ModeSwitches::default();
    let opened = ReportedControls {
        modes: Some(modes),
        options: Some(option("false")),
    };
    switches.follow("child", opened);
    let now = |switches: &ModeSwitches| {
        let controls = switches.controls_of("child").unwrap();
        let mode = controls.modes.unwrap()["currentModeId"].clone();
        (mode, controls.options.unwrap()[0]["currentValue"].clone())
    };
    assert_eq!(now(&switches), (json!("default"), json!("false")));

    // It refuses one switch and takes the others.
    let refused = switches.begin("child");
    switches.end(refused);
    assert_eq!(now(&switches), (json!("default"), json!("false")));
    let mode = switches.begin("child");
    switches.took_mode(mode, "child", "plan");
    let approve = switches.begin("child");
    switches.took_options(approve, "child", &option("true"));
    assert_eq!(now(&switches), (json!("plan"), json!("true")));
    let approve = switches.begin("child");
    switches.took_option(approve, "child", "auto_approve", &json!(false));
    assert_eq!(now(&switches), (json!("plan"), json!(false)));

    // It answers without its options and says in an update that it stayed.
    let approve = switches.begin("child");
    switches.note_options("child", &option("true"));
    switches.took_option(approve, "child", "auto_approve", &json!("false"));
    switches.note("child", "default");
    assert_eq!(now(&switches), (json!("default"), json!("true")));

    // One that named neither has only what it took since.
    switches.follow("bare", ReportedControls::default());
    let mode = switches.begin("bare");
    switches.took_mode(mode, "bare", "plan");
    let approve = switches.begin("bare");
    switches.took_option(approve, "bare", "auto_approve", &json!("true"));
    let bare = switches.controls_of("bare").unwrap();
    assert_eq!(bare.modes, Some(json!({ "currentModeId": "plan" })));
    assert_eq!(bare.options, Some(option("true")));
    assert_eq!(switches.controls_of("chat"), None);

    // It takes the switch and says by its option that it stayed.
    switches.follow("child", ReportedControls::default());
    let mode = switches.begin("child");
    let stays = json!([{ "id": "mode", "currentValue": "auto" }]);
    switches.note_options("child", &stays);
    switches.took_mode(mode, "child", "default");
    let child = switches.controls_of("child").unwrap();
    assert_eq!(child.modes, Some(json!({ "currentModeId": "auto" })));
    switches.forget("child");
    assert_eq!(switches.controls_of("child"), None);
}
