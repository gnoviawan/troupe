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
    switches.begin("chat");
    switches.note("other", "auto");
    assert_eq!(switches.end("chat"), ModeReports::default());

    switches.begin("chat");
    switches.note("chat", "auto");
    switches.note("chat", "plan");
    assert_eq!(switches.end("chat"), by_mode("plan"));
    assert_eq!(switches.end("chat"), ModeReports::default());
}

#[test]
fn an_update_as_the_agent_sent_it_counts_too() {
    let mut switches = ModeSwitches::default();
    switches.begin("child");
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
    assert_eq!(switches.end("child").all(), ["auto", "plan"]);
}
