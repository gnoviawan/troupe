#![allow(clippy::unwrap_used, clippy::expect_used)]
use troupe_crew_words::talks::Talk;

use super::*;

fn refusal(asks_for: Option<AsksFor>, why: CannotAskWhy) -> CannotAsk {
    CannotAsk {
        member: "Ana".to_string(),
        member_asks: asks_for.is_none(),
        asks_for,
        why,
    }
}

fn all_reasons() -> [CannotAskWhy; 11] {
    [
        CannotAskWhy::NoAskingMode,
        CannotAskWhy::UnclearModes,
        CannotAskWhy::NotKnownToAsk,
        CannotAskWhy::OptionNeverAsks("auto_approve".to_string()),
        CannotAskWhy::SavedOptionNeverAsks("auto_approve".to_string()),
        CannotAskWhy::ActsUnasked(Refusal::Policy("always-proceed")),
        CannotAskWhy::NotSet("default".to_string()),
        CannotAskWhy::Unreadable,
        CannotAskWhy::StillWorking(BackgroundWork::default()),
        CannotAskWhy::Reopening,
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
    let both = CannotAsk {
        member_asks: true,
        ..refusal(group(), CannotAskWhy::NoAskingMode)
    };
    let refused = both.to_string();
    assert!(
        refused.ends_with("or set both the group Launch and Ana to \"Just do it\"."),
        "{refused}"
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

#[test]
fn a_refusal_because_of_unseen_words_says_to_read_them() {
    let ana = Talk::Member("ana".to_string());
    let unseen = refusal(Some(AsksFor::Unseen(Some(ana))), CannotAskWhy::NoAskingMode);
    assert_eq!(
        unseen.to_string(),
        "You haven't seen what was written in Telegram, so Ana has to ask first, and this was not \
         sent: Ana's agent has no mode that asks before it runs commands. Give Ana another agent, \
         or read that in Troupe first."
    );
    let unreadable = refusal(Some(AsksFor::Unseen(None)), CannotAskWhy::NoAskingMode);
    let says = unreadable.to_string();
    assert!(
        says.starts_with("Troupe cannot tell whether you have seen what was written in Telegram"),
        "{says}"
    );
    assert!(says.ends_with("or restart Troupe."), "{says}");
}

#[test]
fn a_refusal_says_what_runs_and_how_to_stop_it() {
    let says = |commands: &[&str], sub_agent| {
        let work = BackgroundWork {
            commands: commands.iter().map(|name| (*name).to_string()).collect(),
            sub_agent,
            unprompted: true,
        };
        refusal(None, CannotAskWhy::StillWorking(work)).to_string()
    };
    assert_eq!(
        says(&["Start the server"], false),
        "Ana has to ask first, so this was not sent: Ana still runs \"Start the server\" from \
         before, and its chat has to open again first, which would stop that. Wait until it is \
         done, or stop it with \"Reload this chat\" in Ana's chat. Send it again."
    );
    let runs = |commands: &[&str], sub_agent, what: &str| {
        let told = says(commands, sub_agent);
        assert!(
            told.contains(&format!("still runs {what} from before")),
            "{told}"
        );
    };
    runs(&[], false, "something in the background");
    runs(&[], true, "a helper");
    runs(&["a\nb", " "], true, "\"a\", a command and a helper");
    let four = ["a", "b", "c", "d"];
    runs(&four, false, "\"a\", \"b\", \"c\" and 1 more command");
    let long = "é".repeat(61);
    let short = format!("\"{}…\"", "é".repeat(60));
    runs(&[&long], false, &short);
}

/// It is over in a moment, so nobody is told to change a setting.
#[test]
fn a_chat_that_is_being_opened_or_closed_only_needs_another_try() {
    assert_eq!(
        refusal(None, CannotAskWhy::Reopening).to_string(),
        "Ana has to ask first, so this was not sent: Ana's chat is just being opened or \
         closed. Send it again."
    );
}

/// A member on "Just do it" asks there only because of the work, so a refusal
/// does not send the user to the member's own setting.
#[test]
fn only_the_members_own_rule_sends_the_user_to_the_members_setting() {
    let of_others = [
        AsksFor::Group("Launch".to_string()),
        AsksFor::Helper(Some("Launch".to_string())),
        AsksFor::Helper(None),
        AsksFor::Teammate("Nina".to_string()),
        AsksFor::Alone,
        AsksFor::Phone,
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
fn saved_settings_that_skip_questions_name_the_fix() {
    let why = CannotAskWhy::ActsUnasked(Refusal::Policy("always-proceed"));
    assert_eq!(
        refusal(None, why).to_string(),
        "Ana has to ask first, so this was not sent: the Antigravity CLI setting \
         toolPermission is \"always-proceed\", so Antigravity runs tools without asking. Set \
         toolPermission to \"request-review\" in the Antigravity CLI settings, or set Ana to \
         \"Just do it\"."
    );
}

#[test]
fn only_a_fault_of_the_moment_is_worth_another_try() {
    let may_pass = all_reasons().map(|why| refusal(None, why).may_pass());
    assert_eq!(
        may_pass,
        [
            false, false, false, false, false, false, true, true, true, true, true
        ]
    );
    let late = refusal(None, CannotAskWhy::NotSet("default".to_string()));
    assert!(late.to_string().contains("Send it again."));
    assert!(late.tried_again().contains("Troupe tries again."));
    assert!(!late.tried_again().contains("Send it again."));
}
