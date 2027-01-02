use std::collections::HashMap;

use crate::acp::config::AgentConfig;
use crate::automation::agents::{AgentRegistry, EnvSplit};

const CURRENT: &str = "acp-registry:opencode";
const LEGACY: &str = "acp-registry:opencode-v2";

fn config(id: &str, command: &str) -> AgentConfig {
    AgentConfig {
        config_id: Some(id.to_string()),
        name: "OpenCode".to_string(),
        command: command.to_string(),
        args: vec!["acp".to_string()],
        env: HashMap::new(),
        allow_terminal: false,
    }
}

#[test]
fn either_id_finds_the_record_and_keeps_the_id_asked_for() {
    for (recorded, asked) in [(CURRENT, LEGACY), (LEGACY, CURRENT)] {
        let registry = AgentRegistry::in_memory();
        let mut spawned = config(recorded, "/bin/opencode");
        spawned.env.insert("TOKEN".to_string(), "a".to_string());
        let split = EnvSplit {
            agent: Some(Default::default()),
            project: Some([("TOKEN".to_string(), "a".to_string())].into()),
        };
        registry.record_spawn(&spawned, Some("p"), split);
        assert!(registry.contains(asked));
        assert_eq!(registry.resolve(asked).unwrap().command, "/bin/opencode");
        let found = registry.resolve_for(asked, Some("p")).unwrap();
        assert_eq!(found.config_id.as_deref(), Some(asked));
        assert_eq!(found.command, "/bin/opencode");
        assert_eq!(found.env["TOKEN"], "a");
        assert!(registry.resolve_for(asked, None).unwrap().env.is_empty());
        assert!(!registry.contains("opencode-v2"));
    }
}

#[test]
fn the_canonical_record_wins_unless_the_legacy_config_is_saved() {
    let registry = AgentRegistry::in_memory();
    registry.record(&config(LEGACY, "/legacy"));
    registry.record(&config(CURRENT, "/current"));
    assert_eq!(
        registry.resolve_for(LEGACY, None).unwrap().command,
        "/current"
    );
    assert_eq!(registry.list().len(), 2, "both ids stay listed");

    let saved = config(LEGACY, "/updated");
    let found = registry.resolve_saved(LEGACY, None, Some(&saved)).unwrap();
    assert_eq!(found.command, "/updated");
}

#[test]
fn other_agents_keep_their_recorded_command() {
    let registry = AgentRegistry::in_memory();
    registry.record(&config("acp-registry:gemini", "/old"));
    let saved = config("acp-registry:gemini", "/new");
    let found = registry
        .resolve_saved("acp-registry:gemini", None, Some(&saved))
        .unwrap();
    assert_eq!(found.command, "/old");
    assert!(!registry.contains("acp-registry:cursor"));
}
