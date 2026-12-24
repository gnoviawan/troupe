use super::*;

#[test]
fn only_a_report_during_the_switch_counts() {
    let mut switches = ModeSwitches::default();
    switches.note("chat", "auto");
    switches.begin("chat");
    switches.note("other", "auto");
    assert_eq!(switches.end("chat"), None);

    switches.begin("chat");
    switches.note("chat", "auto");
    switches.note("chat", "plan");
    assert_eq!(switches.end("chat").as_deref(), Some("plan"));
    assert_eq!(switches.end("chat"), None);
}
