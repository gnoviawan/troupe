use super::*;

const OTHER: [ToolKind; 2] = [ToolKind::Other, ToolKind::Think];
const FILES: [ToolKind; 3] = [ToolKind::Edit, ToolKind::Delete, ToolKind::Move];

/// The agent, the kinds its step allows, and the rule, or a part of why it does
/// not run.
#[test]
fn each_agent_runs_only_where_the_list_of_tools_holds() {
    let asks = |has_to_act| Ok(Rule::Asks { has_to_act });
    let (none, execute): (&[ToolKind], &[ToolKind]) = (&[], &[ToolKind::Execute]);
    let rows: [(&str, &[ToolKind], Result<Rule, &str>); 14] = [
        ("acp-registry:cline", none, asks(false)),
        ("acp-registry:cline", execute, asks(true)),
        ("acp-registry:cline", &OTHER, Err("sub-agents")),
        ("cline", &[ToolKind::Think], Err("sub-agents")),
        ("acp-registry:goose", none, Err("Goose")),
        ("acp-registry:goose", execute, Err("Goose")),
        ("acp-registry:opencode", none, Err("full access")),
        ("acp-registry:opencode", &FILES, Err("full access")),
        ("acp-registry:opencode", &OTHER, Err("full access")),
        ("acp-registry:opencode", execute, Ok(Rule::Unasked)),
        ("acp-registry:claude-acp", none, asks(false)),
        ("acp-registry:claude-acp", &OTHER, asks(false)),
        ("acp-registry:claude-acp", &FILES, asks(true)),
        ("house-agent", &[ToolKind::Read], asks(false)),
    ];
    for (agent, kinds, wanted) in rows {
        let allowed = ToolAllowlist::new(kinds.iter().copied());
        match (rule(Some(agent), &allowed), wanted) {
            (Err(why), Err(part)) => assert!(why.contains(part), "{agent} {kinds:?}: {why}"),
            (rule, wanted) => assert_eq!(rule, wanted, "{agent} {kinds:?}"),
        }
    }
    let nothing = ToolAllowlist::default();
    assert_eq!(rule(None, &nothing), asks(false));
}
