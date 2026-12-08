use super::*;

fn names(groups: &[(Group, Vec<NodeKind>)]) -> Vec<(&'static str, Vec<&'static str>)> {
    groups
        .iter()
        .map(|(g, kinds)| (g.label(), kinds.iter().map(|k| label(*k)).collect()))
        .collect()
}

#[test]
fn an_empty_search_lists_every_kind_by_group() {
    let all = groups_matching("  ", &[]);
    assert_eq!(all.len(), 3);
    assert_eq!(
        all.iter().map(|(_, k)| k.len()).sum::<usize>(),
        NodeKind::ALL.len()
    );
}

#[test]
fn the_search_matches_labels_case_blind_and_drops_empty_groups() {
    // `groupsMatching`: a trimmed, lower-cased substring of the label.
    assert_eq!(
        names(&groups_matching(" mcp ", &[])),
        [("Actions", vec!["MCP tool"])]
    );
    assert_eq!(
        names(&groups_matching("a", &[])),
        [
            ("Actions", vec!["Agent"]),
            ("Logic", vec!["For each", "Wait", "Fail", "Approval"]),
            ("Data", vec!["Transform"]),
        ]
    );
    assert!(groups_matching("zzz", &[]).is_empty(), "No step matches.");
}

#[test]
fn a_split_offers_only_kinds_that_pass_the_run_on() {
    assert_eq!(no_chain(), [NodeKind::Fail]);
    let names = names(&groups_matching("", &no_chain()));
    assert!(!names.iter().any(|(_, k)| k.contains(&"Fail")), "{names:?}");
}
