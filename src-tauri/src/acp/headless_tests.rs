use super::*;

const OTHER: [ToolKind; 2] = [ToolKind::Other, ToolKind::Think];
const FILES: [ToolKind; 3] = [ToolKind::Edit, ToolKind::Delete, ToolKind::Move];

/// The agent, the kinds its step allows, and the rule, or a part of why it does
/// not run.
#[test]
fn each_agent_runs_only_where_the_list_of_tools_holds() {
    let asks = |acts| Ok(Rule::Asks { acts });
    let (edits, runs) = (asks(Some("editing files")), asks(Some("running commands")));
    let both = asks(Some("editing files and running commands"));
    let (none, execute): (&[ToolKind], &[ToolKind]) = (&[], &[ToolKind::Execute]);
    let rows: [(&str, &[ToolKind], Result<Rule, &str>); 27] = [
        ("acp-registry:cline", none, asks(None)),
        ("acp-registry:cline", execute, runs),
        ("acp-registry:cline", &OTHER, Err("sub-agents")),
        ("cline", &[ToolKind::Think], Err("sub-agents")),
        ("acp-registry:goose", none, Err("Goose")),
        ("acp-registry:goose", execute, Err("Goose")),
        ("acp-registry:opencode", none, Ok(Rule::Confined)),
        ("acp-registry:opencode", &FILES, Ok(Rule::Confined)),
        ("acp-registry:opencode", &OTHER, Ok(Rule::Confined)),
        ("acp-registry:opencode", execute, Ok(Rule::Confined)),
        ("acp-registry:codex-acp", none, asks(None)),
        ("acp-registry:codex-acp", &[ToolKind::Read], asks(None)),
        ("acp-registry:codex-acp", &FILES, edits),
        ("acp-registry:codex-acp", execute, runs),
        ("acp-registry:codex-acp", &OTHER, Err("Codex reads")),
        ("codex-acp", &[ToolKind::Fetch], Err("Codex reads")),
        (
            "acp-registry:codex-acp",
            &[ToolKind::Execute, ToolKind::Other, ToolKind::Fetch],
            runs,
        ),
        ("acp-registry:kilo", none, Err("Kilo reads")),
        ("acp-registry:kilo", &[ToolKind::Read], Err("Kilo reads")),
        ("acp-registry:kilo", &FILES, Err("Kilo reads")),
        ("acp-registry:kilo", execute, asks(None)),
        (
            "acp-registry:kilo",
            &[ToolKind::Execute, ToolKind::Edit],
            edits,
        ),
        ("acp-registry:claude-acp", none, asks(None)),
        ("acp-registry:claude-acp", &OTHER, asks(None)),
        ("acp-registry:claude-acp", &FILES, edits),
        (
            "acp-registry:claude-acp",
            &[ToolKind::Edit, ToolKind::Execute],
            both,
        ),
        ("house-agent", &[ToolKind::Read], asks(None)),
    ];
    for (agent, kinds, wanted) in rows {
        let allowed = ToolAllowlist::new(kinds.iter().copied());
        match (rule(Some(agent), &allowed), wanted) {
            (Err(why), Err(part)) => assert!(why.contains(part), "{agent} {kinds:?}: {why}"),
            (rule, wanted) => assert_eq!(rule, wanted, "{agent} {kinds:?}"),
        }
    }
    let nothing = ToolAllowlist::default();
    assert_eq!(rule(None, &nothing), asks(None));
}
