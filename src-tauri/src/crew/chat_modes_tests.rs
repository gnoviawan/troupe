#![allow(clippy::unwrap_used, clippy::expect_used)]
use serde_json::json;

use super::*;

const ASK: Needs = Needs::Own { asks: true };
const JUST_DO_IT: Needs = Needs::Own { asks: false };
const CLAUDE: [&str; 6] = [
    "auto",
    "default",
    "acceptEdits",
    "plan",
    "dontAsk",
    "bypassPermissions",
];

/// The modes `agent` offers, with the one its chat is in.
fn modes(agent: &str, current: &str, offered: &[&str]) -> Modes {
    let list: Vec<Value> = offered.iter().map(|id| json!({ "id": id })).collect();
    let modes = json!({ "currentModeId": current, "availableModes": list });
    Modes::read(agent, Some(&modes), None)
}

/// What a new chat of an unset member that asks is put in.
fn first_mode(agent: &str, offered: &[&str]) -> Result<Option<String>, NoAskingMode> {
    let modes = modes(agent, offered[0], offered);
    decide(&modes, None, None, ASK, true).map(|decision| decision.mode)
}

fn some(mode: &str) -> Option<String> {
    Some(mode.to_string())
}

/// A chat of a Claude member over its turns: `is` is the mode it is in.
struct Chat {
    is: String,
    memory: Option<ChatMode>,
    began: Option<String>,
}

impl Chat {
    fn open(start: &str, chosen: Option<&str>, needs: Needs) -> Self {
        let mut chat = Self {
            is: chosen.unwrap_or(start).to_string(),
            memory: None,
            began: some(start),
        };
        chat.step(chosen, needs, true);
        chat
    }

    fn step(&mut self, chosen: Option<&str>, needs: Needs, opened: bool) {
        let mut modes = modes("claude-acp", &self.is, &CLAUDE);
        modes.began = self.began.take();
        let decision = decide(&modes, chosen, self.memory.as_ref(), needs, opened).unwrap();
        self.is = decision.mode.unwrap_or_else(|| self.is.clone());
        self.memory = Some(decision.after);
    }

    fn turn(&mut self, chosen: Option<&str>, needs: Needs) -> &str {
        self.step(chosen, needs, false);
        &self.is
    }
}

/// The modes each agent offers, with the one its new chats start in first.
#[test]
fn each_agent_gets_its_best_asking_mode() {
    let agents: [(&str, &[&str], &str); 10] = [
        ("claude-acp", &CLAUDE, "default"),
        (
            "codex-acp",
            &["agent", "read-only", "agent-full-access"],
            "read-only",
        ),
        ("cursor", &["agent", "plan", "ask"], "ask"),
        (
            "devin",
            &["accept-edits", "smart", "ask", "plan", "bypass"],
            "ask",
        ),
        (
            "antigravity-acp",
            &["default", "accept-edits", "plan"],
            "default",
        ),
        (
            "antigravity-acp",
            &["auto", "default", "accept-edits", "plan"],
            "default",
        ),
        (
            "goose",
            &["auto", "approve", "smart_approve", "chat"],
            "approve",
        ),
        ("kilo", &["code", "plan", "ask"], "ask"),
        ("cline", &["act", "plan"], "act"),
        (
            "nca",
            &["ask", "plan", "accept-edits", "dont-ask", "bypass"],
            "plan",
        ),
    ];
    for (agent, offered, asking) in agents {
        assert_eq!(first_mode(agent, offered), Ok(some(asking)), "{agent}");
    }
}

/// OpenCode runs commands unasked in its own modes and in one the user made,
/// whichever is chosen for the member.
#[test]
fn a_member_on_an_agent_that_never_asks_is_refused_whatever_is_chosen() {
    let offered = ["build", "plan", "review"];
    for now in offered {
        let chat = modes("opencode", now, &offered);
        for chosen in [None, Some("build"), Some("plan"), Some("review")] {
            for (needs, opened) in [(ASK, true), (ASK, false), (Needs::AskingGroup, false)] {
                let refused = decide(&chat, chosen, None, needs, opened);
                assert_eq!(refused, Err(NoAskingMode), "{chosen:?} in {now}");
            }
        }
        assert!(!chat.offers_unknown());
        let memory = ChatMode::default();
        let free = decide(&chat, Some("plan"), Some(&memory), JUST_DO_IT, false);
        assert_eq!(free.unwrap().mode, some("plan"));
    }
}

/// "Ask me first" wins over a chosen mode that never asks. The choice stays
/// with the member and counts again on "Just do it".
#[test]
fn a_chosen_mode_that_never_asks_waits_for_just_do_it() {
    let chosen = Some("bypassPermissions");
    for start in ["default", "auto", "bypassPermissions"] {
        let mut chat = Chat::open(start, chosen, ASK);
        assert_eq!(chat.is, "default");
        for needs in [ASK, Needs::AskingGroup, ASK] {
            assert_eq!(chat.turn(chosen, needs), "default");
        }
        assert_eq!(chat.turn(chosen, JUST_DO_IT), "bypassPermissions");
        assert_eq!(chat.turn(chosen, JUST_DO_IT), "bypassPermissions");
        assert_eq!(chat.turn(chosen, ASK), "default");
        assert_eq!(chat.turn(None, JUST_DO_IT), start);
    }
    // A stricter mode picked in the chat stays here too.
    let mut chat = Chat::open("default", chosen, ASK);
    chat.is = "dontAsk".into();
    assert_eq!(chat.turn(chosen, ASK), "dontAsk");

    let goose = modes("goose", "auto", &["auto", "approve", "chat"]);
    let asking = decide(&goose, Some("auto"), None, ASK, true).unwrap();
    assert_eq!(asking.mode, some("approve"));
}

/// A chat from before the host set modes, which is in the chosen mode already.
/// What it had before is not known, so the choice does not count as that.
#[test]
fn an_older_chat_does_not_keep_a_choice_that_never_asks() {
    let chosen = Some("bypassPermissions");
    let in_choice = modes("claude-acp", "bypassPermissions", &CLAUDE);
    let cut_off = decide(&in_choice, chosen, None, ASK, false).unwrap().during;
    assert!(cut_off.is_some());
    for memory in [None, cut_off] {
        let chat = || Chat {
            is: "bypassPermissions".into(),
            memory: memory.clone(),
            began: None,
        };
        let mut kept = chat();
        assert_eq!(kept.turn(chosen, ASK), "default");
        assert_eq!(kept.turn(chosen, JUST_DO_IT), "bypassPermissions");
        let mut gone = chat();
        assert_eq!(gone.turn(chosen, ASK), "default");
        assert_eq!(gone.turn(None, JUST_DO_IT), "default");
    }
}

/// The agent refused the chosen mode when the chat was opened, so the chat is
/// still in the mode it started in.
#[test]
fn a_choice_that_was_refused_at_the_start_is_still_new() {
    for (chosen, needs) in [("auto", ASK), ("bypassPermissions", JUST_DO_IT)] {
        let mut start = modes("claude-acp", "default", &CLAUDE);
        start.began = some("default");
        let opened = decide(&start, Some(chosen), None, needs, true).unwrap();
        assert_eq!(opened.mode, some(chosen));
        // It is refused once more, so only what was kept before it counts.
        let mut chat = Chat {
            is: "default".into(),
            memory: opened.during,
            began: None,
        };
        assert_eq!(chat.turn(Some(chosen), needs), chosen);
        assert_eq!(chat.turn(None, JUST_DO_IT), "default");
    }
}

/// The host knows no mode of Copilot that asks and says so, but does not move
/// it to one that never asks.
#[test]
fn an_agent_whose_modes_are_not_known_keeps_its_own() {
    let offered = [
        "https://a.example/modes#agent",
        "https://a.example/modes#plan",
    ];
    for now in offered {
        let chat = modes("github-copilot-cli", now, &offered);
        let decision = decide(&chat, None, None, ASK, false).unwrap();
        assert_eq!(decision.mode, some(now));
    }
    let autopilot = "https://a.example/modes#autopilot";
    // The host does not guess that another one asks; the user can pick it.
    let acting = modes("github-copilot-cli", autopilot, &[offered[0], autopilot]);
    assert_eq!(decide(&acting, None, None, ASK, false), Err(NoAskingMode));
    assert!(acting.offers_unknown());
    assert_eq!(
        first_mode("github-copilot-cli", &[autopilot]),
        Err(NoAskingMode)
    );
}

/// What the chat is in, or had before the choice, may be missing in what it
/// offers. No turn that must ask goes out in a mode that never asks.
#[test]
fn a_chat_that_stays_as_it_is_may_not_be_in_a_mode_that_never_asks() {
    let refused = |now: &str, offered: &[&str], memory: Option<&ChatMode>| {
        let chat = modes("github-copilot-cli", now, offered);
        for needs in [ASK, Needs::AskingGroup] {
            let turn = decide(&chat, None, memory, needs, false);
            assert_eq!(turn, Err(NoAskingMode), "{now} of {offered:?}");
        }
        assert!(chat.offers_unknown());
    };
    refused("autopilot", &["agent"], None);
    let memory = ChatMode {
        set: some("autopilot"),
        chosen: some("autopilot"),
        start: some("retired"),
        ..ChatMode::default()
    };
    refused("autopilot", &["agent", "autopilot"], Some(&memory));
}

#[test]
fn a_mode_that_asks_is_never_left_for_one_that_acts() {
    let goose = ["auto", "approve", "smart_approve", "chat"];
    let mut chat = modes("goose", "approve", &goose);
    let turn = |chat: &Modes, memory| decide(chat, None, memory, ASK, false).unwrap();
    assert_eq!(turn(&chat, None).mode, some("approve"));
    chat.current = vec!["chat".into()];
    assert_eq!(turn(&chat, None).mode, some("chat"));

    // `auto` and `agent` say nothing in an agent the host does not know, and
    // neither does a mode of a name it never saw.
    for (now, offered) in [
        ("careful", ["careful", "auto"]),
        ("careful", ["careful", "accept-edits"]),
        ("auto", ["auto", "agent"]),
    ] {
        assert_eq!(
            first_mode("someone", &offered),
            Ok(some(now)),
            "{offered:?}"
        );
    }
    assert_eq!(first_mode("someone", &["build", "plan"]), Ok(some("plan")));
}

#[test]
fn without_an_asking_mode_the_one_that_acts_least_runs_if_any() {
    let least = |offered: &[&str]| first_mode("someone", offered);
    assert_eq!(least(&["bypass", "accept-edits"]), Ok(some("accept-edits")));
    assert_eq!(least(&["accept-edits", "bypass"]), Ok(some("accept-edits")));
    assert_eq!(least(&["bypass", "yolo"]), Err(NoAskingMode));
    assert_eq!(least(&["bypass", "architect"]), Err(NoAskingMode));
    // Without a word on the current mode, only an agent known to act is
    // refused.
    let unsaid = |offered: &[&str]| {
        decide(&modes("someone", "", offered), None, None, ASK, false).map(|d| d.mode)
    };
    assert_eq!(unsaid(&["yolo"]), Err(NoAskingMode));
    assert_eq!(unsaid(&["yolo", "architect"]), Ok(None));
    assert_eq!(unsaid(&[]), Ok(None));
}

#[test]
fn just_do_it_gives_the_earlier_mode_back() {
    for start in ["bypassPermissions", "auto", "acceptEdits"] {
        let mut chat = Chat::open(start, None, ASK);
        assert_eq!(chat.is, "default");
        assert_eq!(chat.turn(None, ASK), "default");
        assert_eq!(chat.turn(None, JUST_DO_IT), start);
        assert_eq!(chat.turn(None, JUST_DO_IT), start);
        assert_eq!(chat.turn(None, ASK), "default");
        assert_eq!(chat.turn(None, JUST_DO_IT), start);
    }
    // A chat that nobody made stricter is left alone.
    let mut chat = Chat::open("bypassPermissions", None, JUST_DO_IT);
    assert_eq!(chat.turn(None, JUST_DO_IT), "bypassPermissions");
    chat.is = "plan".into();
    assert_eq!(chat.turn(None, JUST_DO_IT), "plan");
}

#[test]
fn a_mode_chosen_for_the_member_applies_from_the_next_turn() {
    let mut chat = Chat::open("bypassPermissions", None, ASK);
    for chosen in ["acceptEdits", "plan", "default", "auto"] {
        assert_eq!(chat.turn(Some(chosen), ASK), chosen);
        assert_eq!(chat.turn(Some(chosen), ASK), chosen, "it stays");
        assert_eq!(chat.turn(Some(chosen), JUST_DO_IT), chosen);
    }
    assert_eq!(chat.turn(None, ASK), "default");

    let mut chat = Chat::open("default", None, JUST_DO_IT);
    assert_eq!(
        chat.turn(Some("bypassPermissions"), JUST_DO_IT),
        "bypassPermissions"
    );
    // A mode the agent does not offer cannot be set: the member asks.
    assert_eq!(chat.turn(Some("gone"), ASK), "default");

    // A mode the host does not know is the user's choice too.
    let code = modes("kilo", "plan", &["code", "plan"]);
    let memory = ChatMode {
        set: some("plan"),
        before: some("code"),
        ..ChatMode::default()
    };
    let chosen = decide(&code, Some("code"), Some(&memory), ASK, false).unwrap();
    assert_eq!(chosen.mode, some("code"));
    let code = modes("kilo", "code", &["code", "plan"]);
    let kept = decide(&code, Some("code"), Some(&chosen.after), ASK, false).unwrap();
    assert_eq!(kept.mode, some("code"));
}

#[test]
fn a_stricter_mode_picked_in_the_chat_stays_and_a_looser_one_does_not() {
    let mut chat = Chat::open("bypassPermissions", Some("acceptEdits"), ASK);
    for picked in ["dontAsk", "default"] {
        chat.is = picked.into();
        assert_eq!(chat.turn(Some("acceptEdits"), ASK), picked);
        assert_eq!(chat.turn(Some("acceptEdits"), ASK), picked, "still");
        assert_eq!(chat.turn(Some("acceptEdits"), JUST_DO_IT), picked);
    }
    chat.is = "auto".into();
    assert_eq!(chat.turn(Some("acceptEdits"), ASK), "acceptEdits");
    // The chosen mode is what the member goes back to.
    assert_eq!(chat.turn(Some("acceptEdits"), JUST_DO_IT), "acceptEdits");
}

/// Nobody picked the mode an agent starts in, so a member that may act after a
/// yes does not only plan because the user's own settings say so.
#[test]
fn a_start_mode_is_nobodys_pick() {
    let mut chat = Chat::open("plan", None, ASK);
    assert_eq!(chat.is, "default");
    assert_eq!(chat.turn(None, ASK), "default");
}

#[test]
fn a_group_that_asks_leaves_the_members_own_mode_to_come_back() {
    // (start, chosen, own setting): the mode of the member's own turns.
    for (start, chosen, needs, own) in [
        ("bypassPermissions", None, JUST_DO_IT, "bypassPermissions"),
        ("bypassPermissions", None, ASK, "default"),
        ("default", Some("acceptEdits"), ASK, "acceptEdits"),
        (
            "default",
            Some("bypassPermissions"),
            JUST_DO_IT,
            "bypassPermissions",
        ),
        ("default", Some("dontAsk"), ASK, "dontAsk"),
    ] {
        let mut chat = Chat::open(start, chosen, needs);
        assert_eq!(chat.turn(chosen, needs), own);
        for _ in 0..2 {
            let asked = if own == "dontAsk" { own } else { "default" };
            assert_eq!(chat.turn(chosen, Needs::AskingGroup), asked);
        }
        assert_eq!(chat.turn(chosen, needs), own);
    }
    // What a person picked in the chat comes back as well.
    let mut chat = Chat::open("default", Some("auto"), ASK);
    chat.is = "acceptEdits".into();
    assert_eq!(chat.turn(Some("auto"), Needs::AskingGroup), "default");
    assert_eq!(chat.turn(Some("auto"), ASK), "acceptEdits");
    // A mode chosen meanwhile is still new to the member's next own turn.
    assert_eq!(chat.turn(Some("plan"), Needs::AskingGroup), "default");
    assert_eq!(chat.turn(Some("plan"), ASK), "plan");
}

/// "Just do it" gives back the mode the chat had before a choice, never the
/// choice itself once it is gone, whatever ran in between.
#[test]
fn a_choice_that_is_gone_does_not_come_back() {
    let between: [&[Needs]; 6] = [
        &[],
        &[ASK],
        &[JUST_DO_IT],
        &[Needs::AskingGroup],
        &[Needs::AskingGroup, ASK],
        &[ASK, Needs::AskingGroup],
    ];
    for start in ["default", "acceptEdits"] {
        for before in between {
            for after in between {
                let mut chat = Chat::open(start, None, ASK);
                for (chosen, needs) in [("auto", ASK), ("bypassPermissions", JUST_DO_IT)] {
                    assert_eq!(chat.turn(Some(chosen), needs), chosen);
                }
                for needs in before {
                    chat.turn(Some("bypassPermissions"), *needs);
                }
                for needs in after {
                    chat.turn(None, *needs);
                }
                assert_eq!(chat.turn(None, JUST_DO_IT), start, "{before:?} {after:?}");
            }
        }
    }
}

#[test]
fn a_choice_made_before_the_chat_opened_does_not_come_back_either() {
    for (chosen, needs) in [("auto", ASK), ("bypassPermissions", JUST_DO_IT)] {
        let mut chat = Chat::open("default", Some(chosen), needs);
        assert_eq!(chat.turn(Some(chosen), needs), chosen);
        assert_eq!(chat.turn(None, JUST_DO_IT), "default");
    }
    // The switch to the choice was cut off, but the agent took it.
    let start = modes("claude-acp", "default", &CLAUDE);
    let memory = ChatMode::default();
    for needs in [ASK, JUST_DO_IT] {
        let decision = decide(&start, Some("auto"), Some(&memory), needs, false).unwrap();
        let mut chat = Chat {
            is: "auto".into(),
            memory: decision.during,
            began: None,
        };
        assert_eq!(chat.turn(None, JUST_DO_IT), "default");
    }
}

/// Its first turn was refused, and the mode it opened with is still only the
/// one that was chosen for the member.
#[test]
fn a_chat_refused_as_it_opened_still_goes_back_to_its_start_mode() {
    let just_opened = Modes {
        began: some("build"),
        ..modes("opencode", "plan", &["build", "plan"])
    };
    let refused = decide(&just_opened, Some("plan"), None, ASK, true);
    assert_eq!(refused, Err(NoAskingMode));
    let memory = just_opened.as_opened();
    assert_eq!(memory.owed(None), some("build"));
    assert_eq!(memory.owed(Some("plan")), None);

    let later = modes("opencode", "plan", &["build", "plan"]);
    let without = decide(&later, None, Some(&memory), JUST_DO_IT, false).unwrap();
    assert_eq!(without.mode, some("build"));

    let with = decide(&later, Some("plan"), Some(&memory), JUST_DO_IT, false).unwrap();
    assert_eq!(with.mode, some("plan"));
    let removed = decide(&later, None, Some(&with.after), JUST_DO_IT, false).unwrap();
    assert_eq!(removed.mode, some("build"));
}

/// The host remembers what it is about to do, so a switch that is cut off, by
/// a Stop or a timeout, does not cost the way back, whether the agent switched
/// or not.
#[test]
fn a_switch_that_is_cut_off_keeps_the_way_back() {
    let start = modes("claude-acp", "bypassPermissions", &CLAUDE);
    let during = decide(&start, None, None, ASK, false)
        .unwrap()
        .during
        .unwrap();
    for is in ["bypassPermissions", "default"] {
        let mut chat = Chat {
            is: is.into(),
            memory: Some(during.clone()),
            began: None,
        };
        assert_eq!(chat.turn(None, ASK), "default");
        assert_eq!(chat.turn(None, JUST_DO_IT), "bypassPermissions");
    }
}

#[test]
fn the_memory_outlives_a_restart_for_the_chats_of_members() {
    let dir = tempfile::tempdir().unwrap();
    let both = HashSet::from(["ana-chat", "ben-chat"]);
    let mode = ChatMode {
        set: some("default"),
        before: some("auto"),
        ..ChatMode::default()
    };
    let store = ChatModes::open(dir.path(), &both);
    store.put("ana-chat", mode.clone());
    store.put("ben-chat", ChatMode::default());

    let store = ChatModes::open(dir.path(), &HashSet::from(["ana-chat"]));
    assert_eq!(store.get("ana-chat"), Some(mode.clone()));
    assert_eq!(store.get("ben-chat"), None);

    std::fs::write(dir.path().join(FILE_NAME), b"{ not json").unwrap();
    let store = ChatModes::open(dir.path(), &both);
    assert_eq!(store.get("ana-chat"), None);
    store.put("ana-chat", mode.clone());
    let store = ChatModes::open(dir.path(), &both);
    assert_eq!(store.get("ana-chat"), Some(mode));
}

#[test]
fn a_chat_is_owed_a_new_choice_or_the_mode_it_had() {
    let memory = |set, before, chosen, start| ChatMode {
        set: some(set),
        before,
        chosen,
        start,
    };
    let after_a_group = memory("default", some("auto"), some("auto"), None);
    assert_eq!(after_a_group.owed(Some("auto")), some("auto"));
    assert_eq!(after_a_group.owed(Some("plan")), some("plan"));
    let settled = memory("auto", None, some("auto"), some("plan"));
    assert_eq!(settled.owed(Some("auto")), None);
    assert_eq!(settled.owed(None), some("plan"));
}

#[test]
fn a_member_on_opencode_gets_the_asking_mode_troupe_adds() {
    let chat = modes("opencode", "build", &["build", "plan", "troupe-ask"]);
    for chosen in [None, Some("build"), Some("plan")] {
        for needs in [ASK, Needs::AskingGroup] {
            let decision = decide(&chat, chosen, None, needs, true).unwrap();
            assert_eq!(decision.mode.as_deref(), Some("troupe-ask"), "{chosen:?}");
        }
    }
}

/// A permission profile of Codex may ask about nothing.
#[test]
fn a_codex_member_that_asks_leaves_a_permission_profile() {
    let profile = "permission-profile:team";
    let chat = modes("codex-acp", profile, &[profile, "agent", "read-only"]);
    for chosen in [None, Some(profile)] {
        for needs in [ASK, Needs::AskingGroup] {
            let decision = decide(&chat, chosen, None, needs, true).unwrap();
            assert_eq!(decision.mode, some("read-only"), "{chosen:?}");
        }
    }
    let alone = modes("codex-acp", profile, &[profile]);
    assert_eq!(decide(&alone, None, None, ASK, true), Err(NoAskingMode));
    let free = decide(&chat, Some(profile), Some(&ChatMode::default()), JUST_DO_IT, false);
    assert_eq!(free.unwrap().mode, some(profile));
}
