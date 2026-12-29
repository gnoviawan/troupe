//! Work outside a group runs in chats of its own: which one, who has the member
//! ask first there, and what its own chat hears of it.

use troupe_crew_words::talks::{Talk, UnseenTalk};

use super::*;
use crate::acp::orchestrator::SubagentApprovals::{self, AllowAll, Ask as AsksFirst};
use crate::acp::session::DriverState;
use crate::crew::rooms::model::turn_of_chat_turn;
use crate::crew::rooms::store::Written;
use crate::crew::rooms::{must_ask, test_install, unseen_in};

const IDEA: &str = "idea-1-self";

impl Host {
    pub(super) fn set_approvals(&self, member: &str, approvals: SubagentApprovals) {
        let mut member = self.crew.state().member(member).cloned().unwrap();
        member.approvals = approvals;
        self.crew.upsert_member(member, None).unwrap();
    }

    /// `from` asks `to` in the turn `chat` runs.
    fn asked_in(&self, chat: &str, to: &str) -> Turn {
        let handed = self.engine.hand_off(chat, to, TITLE, "Please").unwrap();
        assert_eq!(handed.refused, None);
        handed.turn.unwrap()
    }

    async fn runs_in(&self, turn: &Turn, chat: &str) {
        let wanted = Some(chat_turn_id(&turn.id));
        self.wait("the turn in its chat", || {
            self.engine.sink.running_turn(chat) == wanted
        })
        .await;
    }

    /// The turn `chat` did last, when the queue sent it.
    fn last_in(&self, chat: &str) -> Option<Turn> {
        let last = self.engine.sink.works_for(chat)?;
        Some(self.turn(turn_of_chat_turn(&last)?))
    }

    /// Who has the member ask in `turn`.
    fn why(&self, turn: &Turn) -> Option<AsksFor> {
        let chat = teammates_chat_of(&turn.member_id);
        turn_asks_for(&chat, Some(&chat_turn_id(&turn.id)), TurnOrigin::Host)
    }
}

/// Nina, who may ask Raka, who may ask Bima.
fn chain() -> Host {
    let host = host(&["nina", "raka", "bima"], None);
    host.let_ask("nina", &["raka"]);
    host.let_ask("raka", &["bima"]);
    host
}

fn teammate(id: &str) -> Option<AsksFor> {
    Some(AsksFor::Teammate(format!("Member {id}")))
}

/// Twice the same chain: each teammate has one chat for all of it, and nobody's
/// own chat sees what the person did not ask there.
#[tokio::test]
async fn work_for_a_teammate_runs_in_one_chat_of_its_own_and_the_answer_comes_back() {
    let host = chain();
    let nina = chat_of("nina");
    let (turns, mut nina_ends) = holds(4);
    let nina_prompts = host.agent("nina", turns);
    let (turns, mut raka_ends) = holds(4);
    host.agent("raka", turns);
    host.agent("bima", vec![]);
    for round in 1..=2 {
        let own = host.own_turn("nina");
        host.wait("nina's own turn", || {
            host.engine.sink.running_turn(&nina).is_some()
        })
        .await;
        let to_raka = host.asked_in(&nina, "raka");
        host.runs_in(&to_raka, &teammates_chat_of("raka")).await;
        let to_bima = host.asked_in(&teammates_chat_of("raka"), "bima");
        release(&mut raka_ends);
        let done = host.ended(&to_bima.id).await;
        assert_eq!(done.chat_id, Some(teammates_chat_of("bima")));

        // What came back goes on where the asking was done.
        host.wait("raka's answers", || {
            let last = host.last_in(&teammates_chat_of("raka"));
            last.is_some_and(|last| last.cause == Cause::Replies)
        })
        .await;
        release(&mut raka_ends);
        release(&mut nina_ends);
        assert!(own.await.unwrap());
        host.wait("nina's answers", || {
            let last = host.last_in(&nina);
            last.is_some_and(|last| last.cause == Cause::Replies)
        })
        .await;
        release(&mut nina_ends);
        host.quiet().await;
        assert_eq!(times(&nina_prompts, "Replies · Member raka"), round);
    }
    for idle in ["raka", "bima"] {
        assert_eq!(host.engine.sink.works_for(&chat_of(idle)), None, "{idle}");
    }
    assert_eq!(host.engine.sink.works_for(&teammates_chat_of("nina")), None);
}

/// Each on the way counts, as it is set now.
#[tokio::test]
async fn work_asks_as_the_strictest_teammate_it_came_through() {
    let host = chain();
    let _installed = test_install::install(Arc::clone(&host.engine));
    for member in ["nina", "raka", "bima"] {
        host.set_approvals(member, AllowAll);
    }
    let (turns, _nina_ends) = holds(1);
    host.agent("nina", turns);
    let (turns, _raka_ends) = holds(1);
    host.agent("raka", turns);
    let (turns, _bima_ends) = holds(1);
    host.agent("bima", turns);
    host.own_turn("nina");
    let nina = chat_of("nina");
    host.wait("nina's own turn", || {
        host.engine.sink.running_turn(&nina).is_some()
    })
    .await;
    let to_raka = host.asked_in(&nina, "raka");
    host.runs_in(&to_raka, &teammates_chat_of("raka")).await;
    let to_bima = host.asked_in(&teammates_chat_of("raka"), "bima");
    host.runs_in(&to_bima, &teammates_chat_of("bima")).await;
    assert_eq!((host.why(&to_raka), host.why(&to_bima)), (None, None));

    host.set_approvals("nina", AsksFirst);
    assert_eq!(host.why(&to_raka), teammate("nina"));
    assert_eq!(host.why(&to_bima), teammate("nina"));
    // Raka's own setting is not a teammate's in his own work.
    host.set_approvals("nina", AllowAll);
    host.set_approvals("raka", AsksFirst);
    assert_eq!(host.why(&to_raka), None);
    assert_eq!(host.why(&to_bima), teammate("raka"));

    // What asked for it is gone, and with it what it would have allowed.
    host.set_approvals("raka", AllowAll);
    host.crew.let_go("nina").unwrap();
    assert_eq!(host.why(&to_bima), Some(AsksFor::Unknown));
    // A person's own work in the same chats is nobody else's.
    let own = turn_asks_for(&nina, Some("own-1"), TurnOrigin::User);
    assert_eq!(own, None);
}

/// Raka has one chat for both, and what runs inside his agent shares its mode
/// and its tools with the turn.
#[tokio::test]
async fn a_sub_agent_for_a_strict_teammate_has_the_next_teammates_turn_ask_too() {
    let host = host(&["nina", "cleo", "raka", "bima"], None);
    let _installed = test_install::install(Arc::clone(&host.engine));
    for (member, may_ask) in [("nina", "raka"), ("cleo", "raka"), ("raka", "bima")] {
        host.let_ask(member, &[may_ask]);
        host.set_approvals(member, AllowAll);
    }
    host.set_approvals("nina", AsksFirst);
    host.agent("bima", vec![]);
    let (turns, mut raka_ends) = holds(2);
    host.agent("raka", turns);
    let raka = teammates_chat_of("raka");
    let mut agent = DriverState::new();
    let mut held = Vec::new();
    let mut last = None;
    for from in ["nina", "cleo"] {
        let (turns, ends) = holds(1);
        host.agent(from, turns);
        held.push(ends);
        host.own_turn(from);
        let own = chat_of(from);
        host.wait("the own turn", || {
            host.engine.sink.running_turn(&own).is_some()
        })
        .await;
        let turn = host.asked_in(&own, "raka");
        host.runs_in(&turn, &raka).await;
        assert_eq!(host.why(&turn), teammate("nina"), "for {from}");
        if from == "nina" {
            agent.register_subagent(&raka, "helper").unwrap();
            release(&mut raka_ends);
            host.ended(&turn.id).await;
        }
        last = Some(turn);
    }
    let handed = host.engine.hand_off(&raka, "bima", TITLE, "Please");
    assert_eq!(handed.unwrap_err().code(), "group_work");

    agent.end_subagent("helper").unwrap();
    assert_eq!(host.why(&last.unwrap()), None);
    host.asked_in(&raka, "bima");
}

/// Before the update an idea ran in the member's own chat.
#[tokio::test]
async fn work_a_member_begins_by_itself_stays_apart_also_when_it_is_handed_on() {
    for began_in in [ideas_chat_of("nina"), chat_of("nina")] {
        let host = chain();
        let _installed = test_install::install(Arc::clone(&host.engine));
        for member in ["nina", "raka", "bima"] {
            host.set_approvals(member, AllowAll);
        }
        let (turns, _nina_ends) = holds(1);
        host.agent("nina", turns);
        let (turns, _raka_ends) = holds(1);
        host.agent("raka", turns);
        host.agent("bima", vec![]);
        host.goes_on_in(&began_in, "nina", IDEA).await;
        let to_raka = host.asked_in(&began_in, "raka");
        host.runs_in(&to_raka, &ideas_chat_of("raka")).await;
        let to_bima = host.asked_in(&ideas_chat_of("raka"), "bima");
        let done = host.ended(&to_bima.id).await;
        assert_eq!(done.chat_id, Some(ideas_chat_of("bima")), "{began_in}");
        for turn in [&to_raka, &to_bima] {
            let turn = chat_turn_id(&turn.id);
            assert!(asks_first(&turn) && began_alone(&turn), "{began_in}");
        }
    }
}

#[tokio::test]
async fn a_member_hears_in_its_own_chat_what_came_of_its_own_idea() {
    let host = host_with_history(&["nina", "raka"], "nina").await;
    let _installed = test_install::install(Arc::clone(&host.engine));
    host.let_ask("nina", &["raka"]);
    // An idea, two turns of the person, and the other idea.
    let (mut turns, mut ends) = holds(2);
    let ends_at_once = || FakeTurn::Stop(StopReason::EndTurn);
    turns.splice(1..1, [ends_at_once(), ends_at_once()]);
    let nina = host.agent("nina", turns);
    host.agent("raka", vec![]);
    let ideas = ideas_chat_of("nina");
    for (idea, hands_off, said) in [
        (IDEA, false, "The lamp is broken"),
        ("idea-2-self", true, "The door is open"),
    ] {
        host.goes_on_in(&ideas, "nina", idea).await;
        let over = own_work_in(&ideas, idea);
        if hands_off {
            host.asked_in(&ideas, "raka");
        }
        host.say_in(&ideas, "nina", said);
        release(&mut ends);
        let over = tokio::time::timeout(ROUND, over).await;
        assert_eq!(over.expect("it ends"), Some(false), "{idea}");
        host.quiet().await;
        assert!(host.own_turn("nina").await.unwrap());
        assert!(host.own_turn("nina").await.unwrap());
        let told = format!("you began this by yourself. You said: \"{said}\"");
        assert_eq!(times(&nina, &told), 1, "{idea}");
    }
}

/// The user wrote to `member` on the phone, and nobody looked at it.
fn knows_unseen(host: &Host, member: &str) -> i64 {
    let words = Written {
        talk: Talk::Member(member.to_string()),
        chat: Some(chat_of(member)),
        message: "turn:phone-1".to_string(),
    };
    let store = host.engine.store();
    store
        .note_unseen(member, None, Some(&words))
        .unwrap()
        .unwrap()
}

/// Raka asks Nina, who was told on the phone what to answer. What she says is
/// read by Raka's next turn, and by whoever is in a group with her.
#[tokio::test]
async fn a_routine_asks_after_the_answer_of_a_teammate_that_knows_unseen_words() {
    let host = host(&["nina", "raka"], Some("nina"));
    let _installed = test_install::install(Arc::clone(&host.engine));
    host.let_ask("raka", &["nina"]);
    host.set_approvals("raka", AllowAll);
    let mut group = host.crew.state().group(GROUP).cloned().unwrap();
    group.approvals = AllowAll;
    host.crew.upsert_group(group).unwrap();
    let words = knows_unseen(&host, "nina");
    let (turns, mut raka_ends) = holds(1);
    host.agent("raka", turns);
    host.agent("nina", vec![]);
    let raka = chat_of("raka");
    let routine = host.own_turn("raka");
    host.wait("the routine", || {
        host.engine.sink.running_turn(&raka).is_some()
    })
    .await;
    let began = host.engine.sink.works_for(&raka).unwrap();
    host.asked_in(&raka, "nina");
    assert!(!must_ask(&began), "nobody told Raka anything yet");
    release(&mut raka_ends);
    assert!(routine.await.unwrap());
    let answered = || {
        let last = host.last_in(&raka);
        last.filter(|last| last.cause == Cause::Replies)
    };
    host.wait("the answer", || answered().is_some()).await;
    let reads = chat_turn_id(&answered().unwrap().id);
    let talk = Talk::Member("nina".to_string());
    assert_eq!(unseen_in(&reads), Some(Some(talk.clone())));
    host.quiet().await;

    // In the group too, once she has posted there.
    let there = |host: &Host, who: &str| host.send("How are we?", &[who]).remove(0);
    let first = there(&host, "nina");
    host.ended(&first.id).await;
    let looks = || {
        let seen = UnseenTalk::up_to(talk.clone(), words);
        host.engine.talk_seen(&seen).unwrap()
    };
    let second = there(&host, "raka");
    host.ended(&second.id).await;
    assert!(must_ask(&chat_turn_id(&second.id)));
    assert!(looks(), "one look where the words stand");
    for turn in [reads, chat_turn_id(&second.id)] {
        assert!(!must_ask(&turn), "frees everybody they came to");
    }
}

/// Nina knows of what the user wrote on the phone and has not seen. Raka does
/// what she began in Troupe, and knows of it from then on.
#[tokio::test]
async fn work_from_a_teammate_that_knows_unseen_words_asks_too() {
    let host = chain();
    let _installed = test_install::install(Arc::clone(&host.engine));
    for member in ["nina", "raka"] {
        host.set_approvals(member, AllowAll);
    }
    let talk = Talk::Member("nina".to_string());
    let store = host.engine.store();
    let words = knows_unseen(&host, "nina");
    let nina = chat_of("nina");
    let (turns, mut nina_ends) = holds(1);
    host.agent("nina", turns);
    let (turns, mut raka_ends) = holds(1);
    host.agent("raka", turns);
    let own = host.own_turn("nina");
    host.wait("nina's own turn", || {
        host.engine.sink.running_turn(&nina).is_some()
    })
    .await;
    assert_eq!(store.unseen_by("raka", None).unwrap(), []);
    let to_raka = host.asked_in(&nina, "raka");
    host.runs_in(&to_raka, &teammates_chat_of("raka")).await;
    let unseen = AsksFor::Unseen(Some(talk.clone()));
    assert_eq!(host.why(&to_raka), Some(unseen));
    assert_eq!(store.unseen_by("raka", None).unwrap(), [(talk, words)]);
    release(&mut raka_ends);
    release(&mut nina_ends);
    assert!(own.await.unwrap());
}
