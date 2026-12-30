//! What Dina wrote on her phone has its member ask in all later work, until a
//! person looked at it in Troupe.

use troupe_crew_words::talks::{Talk, UnseenTalk};

use super::*;
use crate::acp::work_turn::{More, Works};
use crate::crew::messenger::store::ReadUpTo;
use crate::crew::rooms::model::Via;
use crate::crew::rooms::{must_ask, unseen_in, Starting};
use crate::crew::skills::{Learned, Wish as SkillWish};

const HOST: TurnOrigin = TurnOrigin::Host;
const USER: TurnOrigin = TurnOrigin::User;

impl OnPhone {
    /// Dina writes, and the member does it.
    async fn writes(&mut self, text: &str) {
        self.begins(json!({ "text": text })).await;
        self.ends().await;
    }

    fn unseen(&self) -> Vec<UnseenTalk> {
        let store = self.room.host.engine.store();
        store.unseen(|_, _| true).unwrap()
    }

    fn own_talk(&self) -> Talk {
        Talk::Member(self.room.member.to_string())
    }
}

#[tokio::test]
async fn a_routine_that_worked_without_asking_asks_after_an_unseen_message_until_somebody_looks() {
    let mut phone = OnPhone::open("unseen-ana", "Anggraini", 9).await;
    assert_eq!(phone.room.mode_of("routine-1", HOST).await.as_deref(), OWN);
    phone.writes("Anggraini, tomorrow pay Rudi").await;

    // Whatever begins the work, and only as long as nobody looked.
    for (turn, origin) in [("routine-2", HOST), ("own-1", USER)] {
        let mode = phone.room.mode_of(turn, origin).await;
        assert_eq!(mode.as_deref(), ASKING, "{turn}");
        let talk = Some(Some(phone.own_talk()));
        assert_eq!((must_ask(turn), unseen_in(turn)), (true, talk), "{turn}");
        // It is not from the phone, and is not told there as if it were.
        assert_eq!(installed_work_for(turn), WorkFor::NoGroup, "{turn}");
        assert!(!asks_first(turn), "{turn}");
    }
    let (mode, _) = phone.room.mode_of_a_group_turn().await;
    assert_eq!(mode.as_deref(), ASKING);
    phone.room.set_group(SubagentApprovals::AllowAll);
    let (mode, group) = phone.room.mode_of_a_group_turn().await;
    assert_eq!(mode.as_deref(), ASKING, "in a group too");
    assert!(must_ask(&group));

    phone.looks();
    assert_eq!(phone.unseen(), []);
    assert!(!must_ask("own-1"), "also what began before that");
    assert_eq!(phone.room.mode_of("routine-3", HOST).await.as_deref(), OWN);
    assert!(!must_ask("routine-3"));

    // The next message is one that nobody has seen.
    phone.writes("Anggraini, and Sari").await;
    let mode = phone.room.mode_of("routine-4", HOST).await;
    assert_eq!(mode.as_deref(), ASKING);

    // A sub-agent inside the member's agent that may work for both asks.
    let (asks, does) = (Some("routine-4"), Some("routine-3"));
    assert_eq!(More::of(asks, does), More::Same);
    assert_eq!(More::of(does, asks), More::Replaces);
    let work = |turn: Option<&str>| WorkTurn::new(turn.map(str::to_string));
    for (first, second) in [(asks, does), (does, asks)] {
        let mut works = Works::from(work(first));
        works.add(&work(second));
        assert_eq!(works.first().asking().as_deref(), asks);
    }
}

/// Dina has read what stands there while a routine with many commands runs.
#[tokio::test]
async fn a_look_in_the_middle_of_a_routine_ends_its_asking_and_not_that_of_work_from_the_phone() {
    let mut phone = OnPhone::open("unseen-fay", "Fayola", 3).await;
    phone.writes("Fayola, one").await;
    let chat = phone.room.own_chat();
    let routine = phone.room.begins(&chat, "routine-1", HOST);
    let host = &phone.room.host;
    let sink = &host.engine.sink;
    let runs = || sink.running_turn(&chat).as_deref() == Some("routine-1");
    host.wait("the routine", runs).await;
    for command in 1..=2 {
        assert!(must_ask("routine-1"), "command {command}");
    }
    phone.looks();
    for command in 3..=5 {
        assert!(!must_ask("routine-1"), "command {command}");
    }
    release(&mut phone.room.ends);
    assert!(routine.await.unwrap());

    phone.begins(json!({ "text": "Fayola, two" })).await;
    let there = phone.room.host.engine.sink.works_for(&chat).unwrap();
    phone.looks();
    assert_eq!(phone.unseen(), []);
    assert_eq!(unseen_in(&there), None);
    assert!(must_ask(&there), "it began there, and asks to its end");
    phone.ends().await;
}

#[tokio::test]
async fn only_a_look_at_the_newest_words_counts_as_one() {
    let mut phone = OnPhone::open("unseen-ben", "Baskoro", 4).await;
    phone.writes("Baskoro, one").await;
    let first = phone.unseen();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].talk, phone.own_talk());
    phone.writes("Baskoro, two").await;
    assert_eq!(phone.unseen()[0].messages.len(), 2, "both are to be read");
    let engine = Arc::clone(&phone.room.host.engine);
    assert!(
        !engine.talk_seen(&first[0]).unwrap(),
        "the second came later"
    );

    // The mark that her phone sets, and the end of the connection.
    let chat = phone.room.own_chat();
    let head = phone.room.host.relay.log_head(&chat).unwrap();
    engine.read_on_phone(&ReadUpTo::Chat {
        chat,
        log_epoch: head.log_epoch.clone(),
        seq: head.head_seq,
    });
    phone.dina.messenger.disconnect().await.unwrap();
    let mode = phone.room.mode_of("routine-1", HOST).await;
    assert_eq!(mode.as_deref(), ASKING);

    let newest = phone.unseen();
    assert!(newest[0].rev > first[0].rev);
    assert!(engine.talk_seen(&newest[0]).unwrap());
    assert!(!engine.talk_seen(&newest[0]).unwrap(), "said twice");
    assert_eq!(phone.room.mode_of("routine-2", HOST).await.as_deref(), OWN);
}

#[tokio::test]
async fn whoever_works_in_a_group_knows_what_was_written_there() {
    let mut phone = OnPhone::open("unseen-cleo", "Citraningrum", 5).await;
    phone.room.set_group(SubagentApprovals::AllowAll);
    let (engine, group) = (Arc::clone(&phone.room.host.engine), phone.room.group());
    let via = Via {
        messenger: "telegram",
        written_at: 1,
    };
    let posted = engine.send_message(Wrote {
        group: &group,
        text: "Go",
        via: Some(via),
        ..Wrote::default()
    });
    let Some(Entry::Turn(turn)) = posted.unwrap().pop() else {
        panic!("nobody works on it");
    };
    phone.room.host.runs(&turn).await;
    release(&mut phone.room.ends);
    phone.room.host.ended(&turn.id).await;

    let talk = Talk::Group(group.clone());
    let mode = phone.room.mode_of("routine-1", HOST).await;
    assert_eq!(mode.as_deref(), ASKING);
    assert_eq!(unseen_in("routine-1"), Some(Some(talk.clone())));
    // The mark that the phone and an open window set.
    engine.mark_read(&group, i64::MAX).unwrap();
    assert_eq!(phone.unseen().len(), 1);
    phone.looks();
    assert_eq!(phone.room.mode_of("routine-2", HOST).await.as_deref(), OWN);

    // A message there that nobody worked on is told with the next turn.
    engine.store().wrote_for_test(&talk, "m-1");
    let mode = phone.room.mode_of("routine-3", HOST).await;
    assert_eq!(mode.as_deref(), OWN, "it does not know of it yet");
    let (mode, _) = phone.room.mode_of_a_group_turn().await;
    assert_eq!(mode.as_deref(), ASKING);
}

/// It was told nothing of the message as it began.
#[tokio::test]
async fn whoever_looks_back_into_a_group_asks_from_then_on() {
    let mut phone = OnPhone::open("unseen-back", "Rahmawati", 5).await;
    phone.room.set_group(SubagentApprovals::AllowAll);
    let engine = Arc::clone(&phone.room.host.engine);
    let turn = phone.room.posts();
    phone.room.host.runs(&turn).await;
    let talk = Talk::Group(phone.room.group());
    engine.store().wrote_for_test(&talk, "m-1");
    let id = chat_turn_id(&turn.id);
    assert_eq!(unseen_in(&id), None);
    let chat = phone.room.group_chat();
    let found = engine.look_back(&chat, LookBack::default()).await;
    assert!(found.is_ok(), "{found:?}");
    assert_eq!(unseen_in(&id), Some(Some(talk)));
    release(&mut phone.room.ends);
    phone.room.host.ended(&turn.id).await;
}

#[tokio::test]
async fn a_turn_that_never_began_leaves_nothing_behind() {
    let phone = OnPhone::open("unseen-dian", "Dewanti", 0).await;
    let chat = phone.room.own_chat();
    let begins = || Starting::of(&chat, Some("phone-1")).unwrap().unwrap();
    drop(begins());
    assert_eq!(phone.unseen(), []);
    begins().began();
    let was = phone.unseen();
    drop(begins());
    assert_eq!(phone.unseen(), was, "the first message is still not seen");
    assert!(Starting::of("nobody's chat", Some("phone-1"))
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn a_skill_from_the_phone_waits_and_is_in_no_prompt() {
    let mut phone = OnPhone::open("unseen-eka", "Ekawati", 3).await;
    let said = "Ekawati, from now on count the boxes every Friday";
    phone.begins(json!({ "text": said })).await;
    let wish = SkillWish {
        skill: None,
        base: None,
        fields: troupe_protocol::ws::CrewSkillFields {
            name: "Weekly stock".to_string(),
            when: "Friday comes".to_string(),
            steps: vec!["Count the boxes".to_string()],
            look_out: Vec::new(),
        },
        because: Some("from now on count the boxes every Friday".to_string()),
        other_work: false,
    };
    let crew = Arc::clone(&phone.room.host.crew);
    let learned = crew.learn_own_skill(&phone.room.own_chat(), &wish);
    assert_eq!(learned.unwrap(), Learned::Waits);
    phone.ends().await;
    phone.room.mode_of("own-1", USER).await;
    let read = phone.prompt();
    assert!(!read.contains("Weekly stock"), "{read}");
}
