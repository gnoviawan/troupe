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
