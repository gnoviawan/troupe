use super::*;

#[test]
fn opencode_v2_is_the_legacy_id_for_opencode() {
    assert_eq!(canonical_agent_id("opencode-v2"), "opencode");
    assert_eq!(canonical_agent_id("opencode"), "opencode");
    assert_eq!(canonical_agent_id("gemini"), "gemini");
    assert!(is_legacy_agent_id("opencode-v2"));
    assert!(!is_legacy_agent_id("opencode"));
    assert_eq!(legacy_ids_for("opencode"), vec!["opencode-v2"]);
    assert!(legacy_ids_for("gemini").is_empty());
}

#[test]
fn config_ids_of_one_agent_match() {
    let (current, legacy) = ("acp-registry:opencode", "acp-registry:opencode-v2");
    assert!(same_config(current, legacy));
    assert!(same_config(legacy, current));
    assert!(same_config("mine", "mine"));
    assert!(!same_config("opencode", legacy));
    assert!(!same_config("opencode-v2", current));
    assert!(!same_config(current, "acp-registry:gemini"));
    assert_eq!(config_ids(legacy), vec![current, legacy]);
    assert!(config_ids("acp-registry:gemini").is_empty());
    assert!(is_legacy_config(legacy));
    assert!(!is_legacy_config(current));
    assert_eq!(pick(&[legacy, current], legacy, |id| id), Some(&current));
    assert_eq!(pick(&[legacy], current, |id| id), Some(&legacy));
    assert_eq!(pick(&["a", "b"], "b", |id| id), Some(&"b"));
    assert_eq!(pick(&["a"], current, |id| id), None);
}

#[test]
fn a_launch_reports_the_alias_it_resolved_to() {
    let (current, legacy) = ("acp-registry:opencode", "acp-registry:opencode-v2");
    assert_eq!(resolved_id(legacy.into(), Some(current)), current);
    assert_eq!(resolved_id("a".into(), Some("b")), "a");
    assert_eq!(resolved_id(legacy.into(), None), legacy);
}
