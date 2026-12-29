//! What the person writes in the messenger on their phone, as the crew gets it:
//! who works on it and when, what stops it, and what the person is told. The
//! messenger is the stand-in, and the members run on scripted agents.

#[path = "to_phone_tests.rs"]
mod to_phone_tests;

use super::*;
use crate::acp::orchestrator::SubagentApprovals;
use crate::crew::messenger::test_host::{until, TestHost};
use crate::crew::messenger::test_install as messenger_install;
use crate::crew::messenger::test_server::{Fault, StandIn, DINA};
use crate::crew::rooms::{test_install, turn_asks_for, AsksFor};
use crate::web::host_policy::RemotePolicy;
use crate::web::permissions::QuestionRendezvous;

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// The smallest thing that is a picture.
const PICTURE: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

#[path = "asks_on_phone_tests.rs"]
mod asks_on_phone_tests;
#[path = "quiet_week_on_phone_tests.rs"]
mod quiet_week_on_phone_tests;

/// Mia and Leo in the group Launch, and Dina with her phone.
struct Shop {
    host: Host,
    dina: TestHost,
    telegram: StandIn,
    mia: Prompts,
    leo: Prompts,
    _installed: test_install::Installed,
    phone_is_on: messenger_install::Installed,
}

impl Shop {
    /// Mia's next turns go like `turns`, and all others are done at once.
    async fn open(turns: Vec<FakeTurn>) -> Self {
        let shop = Self::closed(turns).await;
        shop.opens();
        shop
    }

    /// The crew is not ready yet, as right after a start.
    async fn closed(turns: Vec<FakeTurn>) -> Self {
        Self::made(turns, false).await
    }

    /// One that `keeps` its chats knows what the members say.
    async fn made(turns: Vec<FakeTurn>, keeps: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let history = if keeps {
            Some(history(dir.path(), &["mia", "leo"]).await)
        } else {
            None
        };
        let crew = crew(dir.path(), &["mia", "leo"], Some("mia"));
        for (id, name) in [("mia", "Mia"), ("leo", "Leo")] {
            let mut member = crew.state().member(id).cloned().unwrap();
            member.name = name.to_string();
            crew.upsert_member(member, None).unwrap();
        }
        let host = with_closed_queue(dir, crew, history, Box::new(|_| None));
        let installed = test_install::install(Arc::clone(&host.engine));
        let (mia, leo) = (host.agent("mia", turns), host.agent("leo", vec![]));
        let telegram = StandIn::start().await;
        let dina = TestHost::with_dina(&telegram).await;
        let phone_is_on = messenger_install::install(Arc::clone(&dina.messenger));
        Self {
            host,
            dina,
            telegram,
            mia,
            leo,
            _installed: installed,
            phone_is_on,
        }
    }

    fn opens(&self) {
        let runtime = tokio::runtime::Handle::current();
        self.host.engine.start_queue(&runtime);
    }

    /// The computer with the messenger starts again.
    async fn starts_again(self, policy: RemotePolicy) -> Self {
        self.was_off_for(0, policy).await
    }

    /// [`Self::starts_again`] after `ms`.
    async fn was_off_for(self, ms: i64, policy: RemotePolicy) -> Self {
        drop(self.phone_is_on);
        let dina = self.dina.was_off_for(ms, &self.telegram, policy).await;
        let phone_is_on = messenger_install::install(Arc::clone(&dina.messenger));
        Self {
            dina,
            phone_is_on,
            ..self
        }
    }

    /// Dina writes `text`, and it is saved here.
    async fn hears(&self, text: &str) {
        self.telegram.writes(text);
        self.has_read().await;
    }

    async fn has_read(&self) {
        self.dina.has_read(&self.telegram).await;
    }

    /// Waits until `count` messages wait for Mia.
    async fn waits_for_mia(&self, count: usize) {
        let store = self.dina.store();
        until(|| store.waiting_for("mia").unwrap().len() == count).await;
    }

    fn change_group(&self, change: impl FnOnce(&mut CrewGroup)) {
        let mut group = self.host.crew.state().group(GROUP).cloned().unwrap();
        change(&mut group);
        self.host.crew.upsert_group(group).unwrap();
    }

    fn posted(&self) -> Vec<Entry> {
        self.host
            .engine
            .store
            .page(GROUP, None, 10)
            .unwrap()
            .entries
    }
}

/// The words of each prompt.
fn texts(prompts: &Prompts) -> Vec<String> {
    let text = |block: &ContentBlock| match block {
        ContentBlock::Text(block) => Some(block.text.clone()),
        _ => None,
    };
    let prompts = prompts.lock();
    let all = prompts.iter();
    all.map(|blocks| blocks.iter().filter_map(text).collect())
        .collect()
}

async fn gets(prompts: &Prompts, count: usize) {
    until(|| prompts.lock().len() >= count).await;
}

/// Long enough for whatever wrongly begins.
async fn a_moment() {
    tokio::time::sleep(Duration::from_millis(200)).await;
}

#[tokio::test]
async fn a_message_that_comes_twice_is_one_turn_of_the_one_it_names() {
    let shop = Shop::open(vec![]).await;
    shop.telegram.fail_next("getUpdates", Fault::Twice);
    shop.hears("Mia, did the roaster answer?").await;
    gets(&shop.mia, 1).await;
    shop.hears("Leo, and the bags?").await;
    gets(&shop.leo, 1).await;
    a_moment().await;
    assert_eq!(texts(&shop.mia), ["Mia, did the roaster answer?"]);
    assert_eq!(texts(&shop.leo), ["Leo, and the bags?"]);
    assert!(shop.dina.says().is_empty());
}

#[tokio::test]
async fn a_message_that_was_saved_before_a_stop_is_one_turn_after_it() {
    let shop = Shop::closed(vec![]).await;
    shop.hears("Mia, did the roaster answer?").await;
    let shop = shop.starts_again(RemotePolicy::Unrestricted).await;
    assert!(shop.mia.lock().is_empty());
    shop.opens();
    gets(&shop.mia, 1).await;
    until(|| shop.dina.store().begun().unwrap().is_empty()).await;
    let shop = shop.starts_again(RemotePolicy::Unrestricted).await;
    a_moment().await;
    assert_eq!(texts(&shop.mia), ["Mia, did the roaster answer?"]);
    assert!(shop.dina.says().is_empty());
}

#[tokio::test]
async fn a_turn_that_a_stop_cut_off_is_told_and_not_begun_again() {
    let (turn, release, runs) = hold();
    let shop = Shop::open(vec![turn]).await;
    shop.hears("Mia, did the roaster answer?").await;
    runs.await.unwrap();
    let shop = shop.starts_again(RemotePolicy::Unrestricted).await;
    let cut_off = ["Troupe was started again while Mia worked. Ask again if you still need it."];
    assert_eq!(shop.dina.hears().await, cut_off);
    release.send(()).unwrap();
    a_moment().await;
    assert_eq!(shop.mia.lock().len(), 1);
    assert!(shop.dina.says().is_empty(), "it is told once");
}

#[tokio::test]
async fn what_comes_while_she_works_is_one_turn_after_that() {
    let (turn, release, runs) = hold();
    let shop = Shop::open(vec![turn]).await;
    shop.hears("Mia, did the roaster answer?").await;
    runs.await.unwrap();
    // Nobody else wrote since, so these are for her too.
    shop.hears("And what is the price?").await;
    shop.hears("20 kg, not 10").await;
    shop.waits_for_mia(2).await;
    assert_eq!(shop.mia.lock().len(), 1);
    release.send(()).unwrap();
    gets(&shop.mia, 2).await;
    a_moment().await;
    assert_eq!(
        texts(&shop.mia)[1..],
        ["And what is the price?\n\n20 kg, not 10"]
    );
}

#[tokio::test]
async fn two_teammates_work_at_the_same_time() {
    let (mias, _mia_ends, mia_runs) = hold();
    let shop = Shop::open(vec![mias]).await;
    let (leos, _leo_ends, leo_runs) = hold();
    shop.host.agent("leo", vec![leos]);
    shop.telegram.writes("Mia, did the roaster answer?");
    shop.telegram.writes("Leo, and the bags?");
    mia_runs.await.unwrap();
    leo_runs.await.unwrap();
}

#[tokio::test]
async fn pictures_sent_as_one_are_one_turn_and_lie_in_her_folder() {
    let shop = Shop::open(vec![]).await;
    for (id, words) in [("bag-1", "Mia, which one?"), ("bag-2", "")] {
        shop.telegram.has_file(id, PICTURE, Some(16));
        let mut picture = json!({
            "media_group_id": "bags", "photo": [{ "file_id": id, "width": 90, "file_size": 16 }]
        });
        if !words.is_empty() {
            picture["caption"] = json!(words);
        }
        shop.telegram.writes_with(DINA, picture);
        shop.has_read().await;
    }
    gets(&shop.mia, 1).await;
    a_moment().await;
    let got = texts(&shop.mia);
    assert_eq!(got.len(), 1);
    assert!(got[0].starts_with("Mia, which one?"), "{got:?}");
    let home = shop.host.crew.homes();
    let folder = home
        .home_dir(&MemberId::parse("mia").unwrap())
        .join("phone");
    let files: Vec<_> = std::fs::read_dir(folder).unwrap().flatten().collect();
    assert_eq!(files.len(), 2);
    for file in files {
        let name = file.file_name().into_string().unwrap();
        assert!(got[0].contains(&format!("phone/{name}")), "{got:?}");
        assert_eq!(std::fs::read(file.path()).unwrap(), PICTURE);
    }
}

#[tokio::test]
async fn a_file_that_is_too_big_is_told_and_costs_no_turn() {
    let shop = Shop::open(vec![]).await;
    let file = json!({ "caption": "", "document": {
        "file_id": "film", "file_name": "film.zip", "file_size": 11 * 1024 * 1024
    } });
    shop.hears("Mia, look at this").await;
    shop.telegram.writes_with(DINA, file);
    let too_big = ["This file is too big. Up to 10 MB works."];
    assert_eq!(shop.dina.hears().await, too_big);
    a_moment().await;
    assert_eq!(texts(&shop.mia), ["Mia, look at this"]);
}

#[tokio::test]
async fn a_voice_message_is_answered_and_costs_no_turn() {
    let shop = Shop::open(vec![]).await;
    shop.hears("Mia, one moment").await;
    gets(&shop.mia, 1).await;
    shop.telegram
        .writes_with(DINA, json!({ "voice": { "file_id": "v", "duration": 3 } }));
    let please = ["Mia can't listen to this yet. Please write it."];
    assert_eq!(shop.dina.hears().await, please);
    a_moment().await;
    assert_eq!(shop.mia.lock().len(), 1);
}

#[tokio::test]
async fn a_message_nobody_is_named_in_is_asked_about_once() {
    let shop = Shop::open(vec![]).await;
    shop.hears("What came in today?").await;
    let question = shop.dina.sees().await.remove(0);
    let buttons = &question.buttons;
    let names: Vec<&str> = buttons.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["Mia", "Leo"]);
    a_moment().await;
    assert!(shop.dina.says().is_empty() && shop.mia.lock().is_empty());

    shop.telegram.presses(&buttons[1].1, question.id);
    // Twice, as with a slow line.
    shop.telegram.presses(&buttons[1].1, question.id);
    gets(&shop.leo, 1).await;
    shop.has_read().await;
    a_moment().await;
    assert_eq!(shop.dina.says(), ["This is for Leo."]);
    assert_eq!(texts(&shop.leo), ["What came in today?"]);
    assert!(shop.mia.lock().is_empty());
}

#[tokio::test]
async fn a_name_alone_answers_for_whom_a_message_is() {
    let shop = Shop::open(vec![]).await;
    shop.hears("What came in today?").await;
    shop.dina.hears().await;
    shop.hears("Leo").await;
    gets(&shop.leo, 1).await;
    a_moment().await;
    assert_eq!(texts(&shop.leo), ["What came in today?"]);
}

#[tokio::test]
async fn a_changed_message_counts_until_somebody_has_it() {
    let (turn, release, runs) = hold();
    let shop = Shop::open(vec![turn]).await;
    let write = |text: &str| {
        let mut message = shop.telegram.message(DINA);
        message["text"] = json!(text);
        shop.telegram.comes(json!({ "message": message }));
        message
    };
    let change = |mut message: Value, text: &str| {
        message["text"] = json!(text);
        message["edit_date"] = json!(1_800_000_060);
        shop.telegram.comes(json!({ "edited_message": message }));
    };
    let first = write("Mia, order 20 kg");
    runs.await.unwrap();
    let second = write("Mia, and ten bags");
    shop.waits_for_mia(1).await;
    change(second, "Mia, and twelve bags");
    shop.has_read().await;
    change(first, "Mia, order 30 kg");
    let late = ["Mia already read the first version. Write the change as a new message."];
    assert_eq!(shop.dina.hears().await, late);
    release.send(()).unwrap();
    gets(&shop.mia, 2).await;
    a_moment().await;
    assert_eq!(
        texts(&shop.mia),
        ["Mia, order 20 kg", "Mia, and twelve bags"]
    );
}

#[tokio::test]
async fn a_message_for_somebody_who_was_let_go_is_answered() {
    let (turn, release, runs) = hold();
    let shop = Shop::open(vec![turn]).await;
    shop.hears("Mia, did the roaster answer?").await;
    runs.await.unwrap();
    shop.hears("Mia, and the price?").await;
    shop.waits_for_mia(1).await;
    shop.host.crew.let_go("mia").unwrap();
    // The let-go may have ended the turn already.
    let _ = release.send(());
    let left = ["Mia is not on your crew any more."];
    assert_eq!(shop.dina.hears().await, left);
    a_moment().await;
    assert_eq!(shop.mia.lock().len(), 1);
}

#[tokio::test]
async fn a_pause_and_a_new_name_do_not_hold_a_message_up() {
    let (turn, release, runs) = hold();
    let shop = Shop::open(vec![turn]).await;
    shop.hears("Mia, did the roaster answer?").await;
    runs.await.unwrap();
    shop.hears("Mia, and the price?").await;
    shop.waits_for_mia(1).await;
    let mut mia = shop.host.crew.state().member("mia").cloned().unwrap();
    (mia.paused, mia.name) = (true, "Maya".to_string());
    shop.host.crew.upsert_member(mia, None).unwrap();
    release.send(()).unwrap();
    gets(&shop.mia, 2).await;
}

#[tokio::test]
async fn a_stop_ends_her_turn_and_drops_what_waited() {
    let (turn, _release, runs) = hold();
    let shop = Shop::open(vec![turn]).await;
    shop.hears("Mia, did the roaster answer?").await;
    runs.await.unwrap();
    shop.hears("And the price?").await;
    shop.waits_for_mia(1).await;
    shop.telegram.writes("/stop");
    let stopped = ["Mia stopped. One message that waited will not be read."];
    assert_eq!(shop.dina.hears().await, stopped);
    shop.host
        .wait("the stop", || shop.host.is_free("mia"))
        .await;
    a_moment().await;
    assert_eq!(shop.mia.lock().len(), 1);
    assert!(shop.dina.says().is_empty(), "a stop is no failure");
}

#[tokio::test]
async fn a_stop_leaves_alone_what_was_typed_in_troupe() {
    let (turn, release, runs) = hold();
    let shop = Shop::open(vec![turn]).await;
    let typed = shop.host.own_turn("mia");
    runs.await.unwrap();
    shop.telegram.writes("/stop");
    let nobody = ["Nobody does anything for you here right now."];
    assert_eq!(shop.dina.hears().await, nobody);
    assert!(!shop.host.is_free("mia"));
    release.send(()).unwrap();
    assert!(typed.await.unwrap());
}

#[tokio::test]
async fn the_crew_is_told_without_a_group_that_keeps_to_itself() {
    let (turn, _release, runs) = hold();
    let shop = Shop::open(vec![turn]).await;
    shop.hears("Mia, did the roaster answer?").await;
    runs.await.unwrap();
    shop.telegram.writes("/crew");
    let crew = ["Mia: at work\nLeo: free\nGroups: Launch"];
    assert_eq!(shop.dina.hears().await, crew);
    shop.change_group(|group| group.keeps_to_itself = true);
    shop.telegram.writes("/crew");
    assert_eq!(shop.dina.hears().await, ["Mia: at work\nLeo: free"]);
    assert_eq!(shop.mia.lock().len(), 1, "it asks no AI");
}

#[tokio::test]
async fn a_message_to_a_group_is_one_there_and_its_turns_ask_first() {
    let shop = Shop::open(vec![]).await;
    shop.change_group(|group| group.approvals = SubagentApprovals::AllowAll);
    shop.telegram.fail_next("getUpdates", Fault::Twice);
    shop.hears("Launch, are we ready?").await;
    gets(&shop.mia, 1).await;
    a_moment().await;
    let posted = shop.posted();
    let via: Vec<Option<&str>> = posted
        .iter()
        .filter_map(|entry| match entry {
            Entry::Message(message) => Some(message.via.as_deref()),
            Entry::Turn(_) => None,
        })
        .collect();
    assert_eq!(via, [Some("telegram")]);
    let asks = |turn: &Turn| {
        let turn = chat_turn_id(&turn.id);
        turn_asks_for(&group_chat_of("mia"), Some(&turn), TurnOrigin::Host)
    };
    let turn = posted.iter().find_map(|entry| match entry {
        Entry::Turn(turn) => Some(turn),
        Entry::Message(_) => None,
    });
    assert_eq!(asks(turn.unwrap()), Some(AsksFor::Phone));
    let typed = shop.host.send("And now?", &[]).remove(0);
    assert_eq!(asks(&typed), None);
}

#[tokio::test]
async fn a_group_that_keeps_to_itself_gets_nothing() {
    let shop = Shop::closed(vec![]).await;
    shop.hears("Launch, are we ready?").await;
    shop.change_group(|group| group.keeps_to_itself = true);
    shop.opens();
    let alone = ["Launch keeps to itself. Write there in Troupe."];
    assert_eq!(shop.dina.hears().await, alone);
    a_moment().await;
    assert!(shop.posted().is_empty());
}

#[tokio::test]
async fn nothing_begins_while_the_administrator_allows_only_looking() {
    let shop = Shop::closed(vec![]).await;
    shop.hears("Mia, did the roaster answer?").await;
    let shop = shop.starts_again(RemotePolicy::ViewOnly).await;
    shop.opens();
    a_moment().await;
    assert!(shop.mia.lock().is_empty());
    let shop = shop.starts_again(RemotePolicy::Unrestricted).await;
    gets(&shop.mia, 1).await;
}

#[tokio::test]
async fn nothing_begins_after_the_connection_was_ended() {
    let (turn, release, runs) = hold();
    let shop = Shop::open(vec![turn]).await;
    shop.hears("Mia, did the roaster answer?").await;
    runs.await.unwrap();
    shop.hears("And the price?").await;
    shop.waits_for_mia(1).await;
    shop.dina.messenger.disconnect().await.unwrap();
    // The farewell.
    shop.dina.hears().await;
    release.send(()).unwrap();
    a_moment().await;
    assert_eq!(shop.mia.lock().len(), 1);
    assert!(shop.dina.says().is_empty());
}

#[tokio::test]
async fn what_waited_for_a_day_is_given_up_and_told() {
    let (turn, release, runs) = hold();
    let shop = Shop::open(vec![turn]).await;
    let typed = shop.host.own_turn("mia");
    runs.await.unwrap();
    shop.hears("Mia, did the roaster answer?").await;
    shop.hears("Mia, and the price?").await;
    shop.waits_for_mia(2).await;
    shop.dina.has_waited(DAY_MS + 1000);
    let gave_up = ["Mia did not get to 2 messages of yours for a day. \
                    Write them again if you still need them."];
    assert_eq!(shop.dina.hears().await, gave_up);
    release.send(()).unwrap();
    assert!(typed.await.unwrap());
    a_moment().await;
    assert_eq!(shop.mia.lock().len(), 1);
}

#[tokio::test]
async fn a_message_waits_behind_her_question_and_dina_is_told_once() {
    let shop = Shop::open(vec![]).await;
    let questions = QuestionRendezvous::new(Arc::clone(&shop.host.acp));
    shop.host.relay.set_question_rendezvous(Arc::new(questions));
    let chat = chat_of("mia");
    // It takes no words of her own, so her message is no answer to it.
    let question = json!({
        "agentId": "helper", "sessionId": chat, "questionId": "q-1",
        "question": "Which plan?", "allowFreeText": false, "multiSelect": false,
        "options": [{ "value": "basic", "label": "Basic" }, { "value": "pro", "label": "Pro" }]
    });
    shop.host
        .chat_event(events::EVENT_QUESTION_REQUEST, question);
    shop.hears("Mia, did the roaster answer?").await;
    let told = [
        "Mia asks:: Which plan?",
        "Mia waits for your answer above. This comes after it.",
    ];
    let mut says = shop.dina.hears().await;
    while says.len() < told.len() {
        says.extend(shop.dina.hears().await);
    }
    assert_eq!(says, told);
    a_moment().await;
    assert!(shop.dina.says().is_empty() && shop.mia.lock().is_empty());
    let gone = json!({ "agentId": "helper", "sessionId": chat, "questionId": "q-1" });
    shop.host.chat_event(events::EVENT_QUESTION_CANCELLED, gone);
    gets(&shop.mia, 1).await;
}

#[tokio::test]
async fn a_message_waits_until_the_ai_can_go_on() {
    let shop = Shop::open(vec![]).await;
    let chat = chat_of("mia");
    let at = now() + 60 * 60 * 1000;
    let limit = json!({
        "sessionId": chat, "projectId": "", "action": "resume_scheduled", "at": at
    });
    events::fan_out(
        shop.host.acp.sinks(),
        Some(&chat),
        events::EVENT_CLAUDE_LIMIT_ACTION,
        &limit,
    );
    shop.hears("Mia, did the roaster answer?").await;
    let told = shop.dina.hears().await;
    assert!(told[0].starts_with("Mia can go on at "), "{told:?}");
    a_moment().await;
    assert!(shop.dina.says().is_empty() && shop.mia.lock().is_empty());
}

#[tokio::test]
async fn a_turn_that_fails_is_told() {
    let shop = Shop::open(vec![FakeTurn::Fail("no".to_string())]).await;
    shop.hears("Mia, did the roaster answer?").await;
    let failed = ["That didn't work. Look at Mia's chat in Troupe."];
    assert_eq!(shop.dina.hears().await, failed);
    a_moment().await;
    assert_eq!(shop.mia.lock().len(), 1);
}
