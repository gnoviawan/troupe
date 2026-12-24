#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;

fn refusal(asks_for: Option<AsksFor>, why: CannotAskWhy) -> CannotAsk {
    CannotAsk {
        member: "Ana".to_string(),
        asks_for,
        why,
    }
}

fn all_reasons() -> [CannotAskWhy; 8] {
    [
        CannotAskWhy::NoAskingMode,
        CannotAskWhy::UnclearModes,
        CannotAskWhy::OptionNeverAsks("auto_approve".to_string()),
        CannotAskWhy::SavedOptionNeverAsks("auto_approve".to_string()),
        CannotAskWhy::NotSet("default".to_string()),
        CannotAskWhy::Unreadable,
        CannotAskWhy::StillWorking,
        CannotAskWhy::NotReopened,
    ]
}

#[test]
fn a_refusal_names_who_asks_and_what_helps() {
    let own = refusal(None, CannotAskWhy::NoAskingMode).to_string();
    assert_eq!(
        own,
        "Ana has to ask first, so this was not sent: Ana's agent has no mode that asks before it \
         runs commands. To let it work without asking, set Ana to \"Just do it\"."
    );
    let group = || Some(AsksFor::Group("Launch".to_string()));
    let refused = refusal(group(), CannotAskWhy::NoAskingMode).to_string();
    assert_eq!(
        refused,
        "The group Launch has Ana ask first, so this was not sent: Ana's agent has no mode that \
         asks before it runs commands. Give Ana another agent, or set the group Launch to \
         \"Just do it\"."
    );
    let option = CannotAskWhy::OptionNeverAsks("auto_approve".to_string());
    let refused = refusal(group(), option).to_string();
    assert!(refused.contains("the option auto_approve"), "{refused}");
    assert!(
        refused.contains("Turn it off in Ana's chat, or set the group"),
        "{refused}"
    );
    let saved = CannotAskWhy::SavedOptionNeverAsks("auto_approve".to_string());
    let refused = refusal(None, saved).to_string();
    assert!(
        refused.contains("Turn it off in Ana's settings and in its chat, or set Ana to"),
        "{refused}"
    );
}

/// The member's own setting does not matter in the turns of a group, so a
/// refusal there does not send the user to it.
#[test]
fn only_the_members_own_rule_sends_the_user_to_the_members_setting() {
    let of_others = [
        AsksFor::Group("Launch".to_string()),
        AsksFor::Helper(Some("Launch".to_string())),
        AsksFor::Helper(None),
        AsksFor::Unknown,
    ];
    for asks_for in of_others {
        for why in all_reasons() {
            let refused = refusal(Some(asks_for.clone()), why).to_string();
            assert!(
                !refused.contains("set Ana to"),
                "{asks_for:?} says {refused}"
            );
        }
    }
}

#[test]
fn only_a_fault_of_the_moment_is_worth_another_try() {
    let may_pass = all_reasons().map(|why| refusal(None, why).may_pass());
    assert_eq!(
        may_pass,
        [false, false, false, false, true, true, true, true]
    );
    let late = refusal(None, CannotAskWhy::NotSet("default".to_string()));
    assert!(late.to_string().contains("Send it again."));
    assert!(late.tried_again().contains("Troupe tries again."));
    assert!(!late.tried_again().contains("Send it again."));
}
