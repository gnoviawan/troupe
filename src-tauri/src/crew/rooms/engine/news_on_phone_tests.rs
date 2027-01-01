//! What Dina hears on her phone without having asked for it there: that a job is
//! over and what a routine brought. Once, on one thing that rings, and not at
//! all when she has read it at the computer.

use troupe_protocol::ws::CrewWorkState;

use super::*;
use crate::crew::circles::{FAILED_STEPS, WORKED_STEPS};
use crate::crew::rooms::model::ByRoutine;
use crate::crew::rooms::works::tests::{by_words, part, seen, told};
use crate::crew::rooms::works::{TurnBy, Wish};
use crate::web::push::events::{register, Event, Listener};
use crate::web::push::test_phone;

const PATIENCE_MS: i64 = 30_000;
const MINUTE_MS: i64 = 60_000;

/// The ids of what the devices of Dina are sent. Other tests push too.
struct Pushes {
    of: std::path::PathBuf,
    ids: Mutex<Vec<String>>,
}

impl Listener for Pushes {
    fn event(&self, event: Event) {
        if event.state_dir.as_ref() == Some(&self.of) {
            self.ids.lock().push(event.id);
        }
    }
}

impl Pushes {
    fn count(&self) -> usize {
        self.ids.lock().len()
    }
}

impl Shop {
    fn pushes(&self) -> Arc<Pushes> {
        let of = self.host.dir.path().to_path_buf();
        self.host.relay.set_push_state_dir(of.clone());
        let ids = Mutex::default();
        let pushes = Arc::new(Pushes { of, ids });
        let listener: Arc<dyn Listener> = pushes.clone();
        register(&listener);
        pushes
    }

    /// Dina's iPhone gets the pushes of Troupe too.
    fn pairs_phone(&self) {
        test_phone::pairs(self.host.dir.path(), "iPhone");
    }

    /// Mia's own chat runs `turn` for `text`.
    async fn runs(&self, turn: &str, text: &str, origin: TurnOrigin) {
        until(|| self.host.is_free("mia")).await;
        let blocks = vec![ContentBlock::Text(TextContent::new(text))];
        let request = PromptTurnRequest {
            agent_id: agent_of("mia"),
            session_id: SessionId(chat_of("mia")),
            content: blocks.clone(),
            record_content: blocks,
            turn_id: Some(turn.to_string()),
            origin,
        };
        let (acp, relay) = (Arc::clone(&self.host.acp), Arc::clone(&self.host.relay));
        tokio::spawn(async move { run_prompt_turn(&acp, &relay, request).await.is_ok() });
    }

    /// Mia's routine Prices runs as `run`, and brings `text`.
    async fn routine(&self, run: usize, held: &mut VecDeque<Held>, text: &str) {
        let asked = "Routine · Prices\n\nLook at the prices";
        let turn = format!("routine-{run}");
        self.runs(&turn, asked, TurnOrigin::Host).await;
        self.answers(held, text).await;
        until(|| self.host.is_free("mia")).await;
    }

    /// Mia calls the first `done` of eleven parts done, in the turn that runs.
    fn tells_of_job(&self, by: TurnBy, done: usize, next: Wish) {
        let chat = chat_of("mia");
        let running = self.host.engine.sink.running(&chat).unwrap();
        let mut told = told(&chat, &running.root.unwrap(), by);
        told.began_at = running.began_at;
        let parts = (0..11).map(|at| {
            let text = format!("Supplier {at}");
            if at < done {
                seen(&text)
            } else {
                part(&text, false)
            }
        });
        told.parts = parts.collect();
        told.next = next;
        self.host.engine.tell_work(told).unwrap();
    }

    /// The first answer of a job, in the turn that begins next.
    async fn begins_job(&self, held: &mut VecDeque<Held>) {
        let (release, runs) = held.pop_front().unwrap();
        runs.await.unwrap();
        until(|| self.host.engine.sink.is_busy(&chat_of("mia"))).await;
        self.host.say_in(&chat_of("mia"), "mia", "I begin.");
        self.tells_of_job(by_words(), 1, Wish::GoOn);
        release.send(()).unwrap();
    }

    /// Round `count` of the job, in which Mia says so.
    async fn round(&self, held: &mut VecDeque<Held>, count: usize, next: Wish) {
        let done = if next == Wish::Done { 11 } else { count + 1 };
        let (engine, chat) = (&self.host.engine, chat_of("mia"));
        let is_there = || {
            let job = engine.store.works().unwrap().pop().unwrap();
            let running = engine.sink.running_turn(&chat);
            job.round_turns.len() == count && running.as_ref() == job.round_turns.last()
        };
        until(is_there).await;
        let (release, runs) = held.pop_front().unwrap();
        runs.await.unwrap();
        self.host
            .say_in(&chat, "mia", &format!("This was round {count}."));
        self.tells_of_job(TurnBy::Round, done, next);
        release.send(()).unwrap();
    }

    /// Dina opens Mia's chat in Troupe.
    async fn reads(&self) {
        let chat = chat_of("mia");
        until(|| self.is_unread(&chat)).await;
        let head = self.host.relay.log_head(&chat).unwrap();
        let reads = self.host.relay.chat_reads();
        reads.mark(&chat, &head, Some(&head.log_epoch), head.head_seq);
    }

    /// Nothing comes in the next while, whatever is due.
    async fn is_quiet(&self) {
        a_moment().await;
        let said = self.dina.says();
        assert!(said.is_empty(), "{said:?}");
    }
}

#[tokio::test]
async fn what_a_routine_brings_comes_after_half_a_minute_and_stays_unread_until_she_answers() {
    let (shop, mut held) = Shop::talks(2).await;
    let pushes = shop.pushes();
    shop.dina.is_patient();
    shop.routine(1, &mut held, "Gayo is 90 now.").await;
    shop.is_quiet().await;
    shop.dina.later(PATIENCE_MS);
    let shown = shop.dina.sees().await;
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].who.as_deref(), Some("Mia"));
    assert_eq!(shown[0].text, "Routine · Prices\n\nGayo is 90 now.");
    // No phone of hers has a push, only a computer may.
    assert!(!shown[0].silent);
    assert_eq!(*pushes.ids.lock(), ["routine-1"]);
    assert!(shop.is_unread(&chat_of("mia")), "it arrived, and no more");

    let mut reply = shop.telegram.message(DINA);
    reply["text"] = json!("Then order 20 kg");
    reply["reply_to_message"] = json!({
        "message_id": shown[0].id, "date": 0, "chat": { "id": DINA, "type": "private" }
    });
    shop.telegram.comes(json!({ "message": reply }));
    until(|| shop.mia.lock().len() == 2).await;
    assert!(!shop.is_unread(&chat_of("mia")));
}

#[tokio::test]
async fn a_message_to_her_answers_the_news_that_came_last_from_her() {
    let (shop, mut held) = Shop::talks(2).await;
    shop.routine(1, &mut held, "Gayo is 90 now.").await;
    shop.dina.hears().await;
    assert!(shop.is_unread(&chat_of("mia")));
    let fields = json!({ "text": "Mia, then order 20 kg", "date": now() / 1000 + 1 });
    shop.telegram.writes_with(DINA, fields);
    gets(&shop.mia, 2).await;
    assert!(!shop.is_unread(&chat_of("mia")));
}

#[tokio::test]
async fn what_she_read_or_typed_in_troupe_does_not_come() {
    let (shop, mut held) = Shop::talks(2).await;
    shop.dina.is_patient();
    shop.runs("typed-1", "And the bags?", TurnOrigin::User)
        .await;
    shop.answers(&mut held, "They are here.").await;
    shop.routine(1, &mut held, "Gayo is 90 now.").await;
    a_moment().await;
    shop.reads().await;
    shop.dina.later(PATIENCE_MS);
    shop.is_quiet().await;
}

#[tokio::test]
async fn what_waits_is_dropped_when_she_switches_it_off_or_lets_her_go() {
    let (shop, mut held) = Shop::talks(2).await;
    shop.dina.is_patient();
    shop.routine(1, &mut held, "Gayo is 90 now.").await;
    a_moment().await;
    shop.dina.messenger.set_tells(false).unwrap();
    shop.dina.later(PATIENCE_MS);
    shop.is_quiet().await;
    shop.dina.messenger.set_tells(true).unwrap();
    shop.dina.later(PATIENCE_MS);
    shop.is_quiet().await;

    shop.routine(2, &mut held, "Gayo is 95 now.").await;
    a_moment().await;
    shop.host.crew.let_go("mia").unwrap();
    shop.dina.later(PATIENCE_MS);
    shop.is_quiet().await;
}

/// The computer slept with it. It may be opened to read that very thing.
#[tokio::test]
async fn news_that_are_late_wait_once_more_and_say_from_when_they_are() {
    let (shop, mut held) = Shop::talks(2).await;
    shop.dina.is_patient();
    shop.routine(1, &mut held, "Gayo is 90 now.").await;
    a_moment().await;
    shop.dina.later(50 * MINUTE_MS);
    shop.is_quiet().await;
    shop.dina.later(PATIENCE_MS);
    let told = shop.dina.hears().await;
    assert_eq!(told.len(), 1);
    assert!(told[0].starts_with("Mia: From "), "{told:?}");
    assert!(
        told[0].ends_with(".\n\nRoutine · Prices\n\nGayo is 90 now."),
        "{told:?}"
    );

    shop.routine(2, &mut held, "Gayo is 95 now.").await;
    a_moment().await;
    shop.dina.later(12 * HOUR_MS);
    shop.is_quiet().await;
    shop.dina.later(PATIENCE_MS);
    shop.is_quiet().await;
}

#[tokio::test]
async fn news_wait_through_a_restart() {
    let (shop, mut held) = Shop::talks(1).await;
    shop.dina.is_patient();
    shop.routine(1, &mut held, "Gayo is 90 now.").await;
    a_moment().await;
    let shop = shop.starts_again(RemotePolicy::Unrestricted).await;
    shop.is_quiet().await;
    shop.dina.later(PATIENCE_MS);
    let news = ["Mia: Routine · Prices\n\nGayo is 90 now."];
    assert_eq!(shop.dina.hears().await, news);
}

/// The administrator allows only looking: she hears of it and cannot answer.
#[tokio::test]
async fn news_come_also_when_nothing_may_be_written() {
    let (shop, mut held) = Shop::talks(1).await;
    let shop = shop.starts_again(RemotePolicy::ViewOnly).await;
    shop.routine(1, &mut held, "Gayo is 90 now.").await;
    let news = ["Mia: Routine · Prices\n\nGayo is 90 now."];
    assert_eq!(shop.dina.hears().await, news);
}

#[tokio::test]
async fn of_many_routines_one_rings_every_ten_minutes() {
    let (shop, mut held) = Shop::talks(4).await;
    let mut rang = Vec::new();
    for run in 1..=4 {
        shop.routine(run, &mut held, "Gayo is 90 now.").await;
        rang.push(!shop.dina.sees().await[0].silent);
        if run == 3 {
            shop.dina.later(10 * MINUTE_MS);
        }
    }
    assert_eq!(rang, [true, false, false, true]);
}

/// The answer stands in the group, so an answer to it goes there.
#[tokio::test]
async fn what_a_routine_brings_in_a_group_comes_once_from_there() {
    let (shop, mut held) = Shop::talks(2).await;
    let pushes = shop.pushes();
    let chat = group_chat_of("mia");
    for (run, text) in [("run-1", "Monday: the window."), ("run-2", "Nothing new.")] {
        let by = ByRoutine {
            id: "plan".to_string(),
            name: "Plan for the week".to_string(),
            run_id: run.to_string(),
        };
        let engine = &shop.host.engine;
        until(|| engine.is_open()).await;
        engine
            .post_routine(GROUP, None, "Post the plan.", &by)
            .unwrap();
        shop.answers_in(&chat, &mut held, text).await;
        let shown = shop.dina.sees().await;
        assert_eq!(shown.len(), 1, "{shown:?}");
        assert_eq!(shown[0].who.as_deref(), Some("Mia in Launch"));
        let told = format!("Routine · Plan for the week\n\n{text}");
        assert_eq!(shown[0].text, told);
    }
    shop.is_quiet().await;
    // The ends of the turns are pushes too where no crew is installed.
    let ids = pushes.ids.lock();
    let runs: Vec<_> = ids.iter().filter(|id| id.starts_with("routine-")).collect();
    assert_eq!(runs, ["routine-run-1", "routine-run-2"]);
}

#[tokio::test]
async fn a_routine_that_failed_says_so() {
    let shop = Shop::made(vec![FakeTurn::Fail("no".to_string())], true).await;
    shop.opens();
    let asked = "Routine · Prices\n\nLook at the prices";
    shop.runs("routine-1", asked, TurnOrigin::Host).await;
    let told = shop.dina.hears().await;
    assert_eq!(told.len(), 1);
    assert!(told[0].starts_with("Mia: Routine · Prices\n\n"), "{told:?}");
}

#[tokio::test]
async fn what_went_in_circles_says_so_and_not_that_it_went_wrong() {
    let stopped = |times| format!("Mia stopped. The same step gave the same answer {times} times.");
    let (shop, _held) = Shop::talks(2).await;
    let chat = chat_of("mia");
    let begins = || shop.host.engine.sink.is_busy(&chat);
    let asked = "Routine · Prices\n\nLook at the prices";
    shop.runs("routine-1", asked, TurnOrigin::Host).await;
    until(begins).await;
    shop.host.repeats_a_step(&chat, "mia", FAILED_STEPS);
    let told = shop.dina.hears().await;
    assert_eq!(told.len(), 1);
    assert!(told[0].starts_with("Mia: Routine · Prices\n\n"), "{told:?}");
    assert!(told[0].ends_with(&stopped(5)), "{told:?}");

    until(|| shop.host.is_free("mia")).await;
    shop.asks("Mia, did the roaster answer?");
    until(begins).await;
    shop.host.looks_again(&chat, "mia", WORKED_STEPS);
    assert_eq!(shop.dina.hears().await, [stopped(10)]);
}

#[tokio::test]
async fn where_her_phone_has_a_push_that_rings_and_the_messenger_does_not() {
    let (shop, mut held) = Shop::talks(1).await;
    shop.pairs_phone();
    let pushes = shop.pushes();
    shop.dina.is_patient();
    shop.routine(1, &mut held, "Gayo is 90 now.").await;
    until(|| pushes.count() == 1).await;
    shop.dina.later(PATIENCE_MS);
    let shown = shop.dina.sees().await;
    assert!(shown[0].silent);
    a_moment().await;
    assert_eq!(pushes.count(), 1);
}

#[tokio::test]
async fn an_answer_to_what_she_wrote_there_rings_there_and_sends_no_push() {
    let (shop, mut held) = Shop::talks(1).await;
    shop.pairs_phone();
    let pushes = shop.pushes();
    shop.asks("Mia, did the roaster answer?");
    shop.answers(&mut held, "Yes.").await;
    let shown = shop.dina.sees().await;
    assert!(!shown[0].silent);
    a_moment().await;
    shop.dina.later(PATIENCE_MS);
    a_moment().await;
    assert_eq!(pushes.count(), 0);
}

#[tokio::test]
async fn an_answer_that_the_messenger_cannot_have_is_pushed_and_comes_silently_later() {
    let (shop, mut held) = Shop::talks(1).await;
    shop.pairs_phone();
    let pushes = shop.pushes();
    let blocked = Fault::Refuse(403, "Forbidden: bot was blocked by the user");
    shop.telegram.fail_next("sendMessage", blocked);
    shop.asks("Mia, did the roaster answer?");
    shop.answers(&mut held, "Yes.").await;
    until(|| pushes.count() == 1).await;
    shop.is_quiet().await;
    shop.becomes("member");
    let shown = shop.dina.sees().await;
    assert_eq!((shown[0].text.as_str(), shown[0].silent), ("Yes.", true));
    a_moment().await;
    assert_eq!(pushes.count(), 1);
}

#[tokio::test]
async fn an_answer_that_is_not_out_after_half_a_minute_is_pushed() {
    let (shop, mut held) = Shop::talks(1).await;
    let pushes = shop.pushes();
    shop.telegram
        .fail_next("sendMessage", Fault::TooMany(20 * 60));
    shop.asks("Mia, did the roaster answer?");
    shop.answers(&mut held, "Yes.").await;
    a_moment().await;
    assert_eq!(pushes.count(), 0);
    shop.dina.later(PATIENCE_MS);
    until(|| pushes.count() == 1).await;
}

#[tokio::test]
async fn ten_rounds_of_a_job_are_one_message_that_says_how_it_ended() {
    let (shop, mut held) = Shop::talks(11).await;
    let pushes = shop.pushes();
    shop.runs("typed-1", "Go on until you have all", TurnOrigin::User)
        .await;
    shop.begins_job(&mut held).await;
    for count in 1..=10 {
        let next = if count == 10 { Wish::Done } else { Wish::GoOn };
        shop.round(&mut held, count, next).await;
    }
    let told = shop.dina.hears().await;
    let end = "Mia: Three suppliers\n\nDone, 11 of 11 · 10 rounds\n\nThis was round 10.";
    assert_eq!(told, [end]);
    shop.is_quiet().await;
    assert_eq!(pushes.count(), 1);
}

/// She began it there, so it is an answer to her: whatever the switch says.
#[tokio::test]
async fn a_job_that_she_began_there_answers_her_at_once_and_sends_no_push() {
    let (shop, mut held) = Shop::talks(3).await;
    shop.pairs_phone();
    let pushes = shop.pushes();
    shop.dina.is_patient();
    shop.dina.messenger.set_tells(false).unwrap();
    let asked = shop.asks("Mia, go on until you have all");
    shop.begins_job(&mut held).await;
    assert_eq!(shop.dina.hears().await, ["Mia: I begin."]);
    shop.round(&mut held, 1, Wish::GoOn).await;
    shop.round(&mut held, 2, Wish::Done).await;
    let shown = shop.dina.sees().await;
    let job = shop.host.engine.store.works().unwrap().pop().unwrap();
    assert_eq!(job.state, CrewWorkState::Ended);
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert!(
        shown[0].text.ends_with("\n\nThis was round 2."),
        "{shown:?}"
    );
    assert_eq!((shown[0].answers, shown[0].silent), (Some(asked), false));
    a_moment().await;
    shop.dina.later(PATIENCE_MS);
    a_moment().await;
    assert_eq!(pushes.count(), 0);
}
