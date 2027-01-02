use super::*;

const CLAUDE: &str = "acp-registry:claude-acp";

#[test]
fn a_claude_mode_that_asks_more_is_stricter() {
    let order = ["default", "acceptEdits", "auto", "bypassPermissions"];
    for (at, saved) in order.iter().enumerate() {
        for (other, now) in order.iter().enumerate() {
            assert_eq!(
                mode_surely_stricter(CLAUDE, saved, now),
                at < other,
                "{saved} over {now}"
            );
        }
    }
}

#[test]
fn claudes_plan_comes_back_only_over_modes_that_surely_ask_less() {
    assert!(mode_surely_stricter(CLAUDE, "plan", "auto"));
    assert!(mode_surely_stricter(CLAUDE, "plan", "bypassPermissions"));
    assert!(!mode_surely_stricter(CLAUDE, "plan", "default"));
    assert!(!mode_surely_stricter(CLAUDE, "plan", "acceptEdits"));
    for saved in ["default", "acceptEdits", "auto", "bypassPermissions"] {
        assert!(!mode_surely_stricter(CLAUDE, saved, "plan"), "{saved}");
    }
}

#[test]
fn a_mode_nobody_can_judge_is_never_stricter() {
    assert!(!mode_surely_stricter(CLAUDE, "custom", "bypassPermissions"));
    assert!(!mode_surely_stricter(CLAUDE, "default", "custom"));
    assert!(!mode_surely_stricter("someone", "default", "auto"));
    assert!(!mode_surely_stricter("someone", "plan", "yolo"));
    assert!(!mode_surely_stricter("opencode", "plan", "build"));
}

#[test]
fn other_agents_go_by_their_own_list() {
    assert!(mode_surely_stricter("codex-acp", "read-only", "agent"));
    assert!(!mode_surely_stricter(
        "codex-acp",
        "agent-full-access",
        "agent"
    ));
    assert!(mode_surely_stricter("goose", "chat", "approve"));
    assert!(!mode_surely_stricter("goose", "approve", "chat"));
    assert!(mode_surely_stricter("someone", "default", "yolo"));
}

#[test]
fn the_spans_for_clients_agree() {
    let spans = mode_spans(CLAUDE).expect("Claude has a list");
    let spans = spans.as_object().unwrap();
    assert!(spans.contains_key("plan"));
    for (saved, a) in spans {
        for (now, b) in spans {
            assert_eq!(
                a[1].as_u64() < b[0].as_u64(),
                mode_surely_stricter(CLAUDE, saved, now)
            );
        }
    }
    assert_eq!(mode_spans("someone"), None);
}
