//! What a person notices around the rounds of a job: one push and one unread
//! mark, and that it goes on, or says why not, after a restart of the host,
//! the limit of its AI and a pause.

use std::path::Path;

use super::*;
use crate::acp::codex_limit::CodexLimitHandle;
use crate::crew::requests::ApprovalRequest;
use crate::crew::rooms::store::Works;
use crate::crew::rooms::works::tests::{part, seen};
use crate::crew::rooms::works::TurnEnd;
use crate::web::push::events::{register, Event, Kind, Listener};
use crate::web::push::test_phone;
use crate::web::sink::{AcpEvent, EventSink};

/// What a person's devices are sent of one host. Other tests push too.
struct Pushes {
    of: std::path::PathBuf,
    heard: Mutex<Vec<Event>>,
}

impl Listener for Pushes {
    fn event(&self, event: Event) {
        if event.state_dir.as_ref() == Some(&self.of) {
            self.heard.lock().push(event);
        }
    }
}

impl Pushes {
    fn of(host: &Host) -> Arc<Self> {
        let of = host.dir.path().to_path_buf();
        host.relay.set_push_state_dir(of.clone());
        let pushes = Arc::new(Self {
            of,
            heard: Mutex::default(),
        });
        let listener: Arc<dyn Listener> = pushes.clone();
        register(&listener);
        pushes
    }

    fn kinds(&self) -> Vec<Kind> {
        self.heard.lock().iter().map(|event| event.kind).collect()
    }

    /// The ids of the notices that a phone of the person shows.
    async fn on_a_phone(&self) -> Vec<String> {
        let heard = self.heard.lock().clone();
        test_phone::shows(heard).await
    }
}

/// A host that keeps what is said, on which ana goes on with a job.
struct Room {
    host: Host,
    history: Arc<SessionPersistence>,
    ana: Prompts,
    ends: Ends,
    pushes: Arc<Pushes>,
    _installed: test_install::Installed,
}

impl Room {
    async fn new(turns: Vec<FakeTurn>, ends: Ends) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let history = history(dir.path(), &["ana"]).await;
        let crew = crew(dir.path(), &["ana"], Some("ana"));
        Self::on(dir, crew, history, turns, ends)
    }

    /// Ana has one of three, and her first round reached the limit of her AI.
    /// One more turn is left.
    async fn at_limit() -> Self {
        let (mut turns, mut ends) = holds(1);
        turns.push(FakeTurn::AtLimit);
        let (turn, end, _) = hold();
        turns.push(turn);
        ends.push_back(end);
        let mut room = Self::new(turns, ends).await;
        room.host.begins_job("ana", &mut room.ends).await;
        let (sink, chat) = (&room.host.engine.sink, chat_of("ana"));
        let reached = || room.ana.lock().len() == 2 && sink.has_unheard(&chat);
        room.host.wait("the limit", reached).await;
        room
    }

    /// Ana has one of three, and `rounds` turns are left.
    async fn begun(rounds: usize) -> Self {
        let (turns, ends) = holds(rounds + 1);
        let mut room = Self::new(turns, ends).await;
        room.host.begins_job("ana", &mut room.ends).await;
        room
    }

    fn on(
        dir: tempfile::TempDir,
        crew: Arc<CrewStore>,
        history: Arc<SessionPersistence>,
        turns: Vec<FakeTurn>,
        ends: Ends,
    ) -> Self {
        let kept = Some(Arc::clone(&history));
        let host = with_closed_queue(dir, crew, kept, Box::new(|_| None));
        let ana = host.agent("ana", turns);
        let pushes = Pushes::of(&host);
        let installed = test_install::install(Arc::clone(&host.engine));
        host.engine.start_queue(&tokio::runtime::Handle::current());
        Self {
            host,
            history,
            ana,
            ends,
            pushes,
            _installed: installed,
        }
    }

    /// What the disk has when the host is killed now.
    async fn killed(self) -> tempfile::TempDir {
        self.history.flush_all().await.unwrap();
        self.disk()
    }

    /// What the disk has when the host closes in order.
    async fn closed(self) -> tempfile::TempDir {
        self.history.begin_process_shutdown();
        self.history.shutdown().await.unwrap();
        // The next host begins later.
        tokio::time::sleep(Duration::from_millis(5)).await;
        self.disk()
    }

    fn disk(&self) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let from = self.host.dir.path();
        copy(from, dir.path());
        let db = rusqlite::Connection::open(from.join(DB_FILE_NAME)).unwrap();
        let to = dir.path().join(DB_FILE_NAME);
        db.execute("VACUUM INTO ?1", [to.to_str().unwrap()])
            .unwrap();
        dir
    }

    /// The next host on that disk, whose agent takes `turns` more turns.
    async fn again(dir: tempfile::TempDir, turns: usize) -> Self {
        let history = SessionPersistence::open(dir.path().join("sessions"))
            .await
            .unwrap();
        for chat in chats_of("ana") {
            // A chat that is gone has no writer.
            let _ = history.reopen_writer_for(&chat, None).await;
        }
        let crew = Arc::new(CrewStore::open(dir.path()));
        let (turns, ends) = holds(turns);
        Self::on(dir, crew, history, turns, ends)
    }

    async fn restarted(self, turns: usize) -> Self {
        Self::again(self.closed().await, turns).await
    }

    fn job(&self) -> Work {
        self.host.job("ana")
    }

    /// Ana calls the first `done` of `of` parts done, in the turn that `chat`
    /// runs.
    fn tells(&self, chat: &str, by: TurnBy, (done, of): (usize, usize), next: Wish) {
        let running = self.host.engine.sink.running(chat).unwrap();
        let mut told = told(chat, &running.root.unwrap(), by);
        told.began_at = running.began_at;
        let parts = (0..of).map(|at| {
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

    /// Ana used a tool of `kind` in the turn that her own chat runs.
    fn uses(&self, title: &str, kind: &str) {
        let call = json!({
            "toolCallId": title, "title": title, "kind": kind, "status": "completed"
        });
        let payload = json!({
            "agentId": "ana-agent", "sessionId": chat_of("ana"), "toolCall": call
        });
        self.host.chat_event(events::EVENT_TOOL_CALL, payload);
    }

    /// Ana asked for the call `title`, and somebody chose `option`.
    fn asked(&self, title: &str, option: &str) {
        let request: ApprovalRequest = serde_json::from_value(json!({
            "requestId": title, "agentId": "ana-agent", "sessionId": chat_of("ana"),
            "memberId": "ana", "createdAt": now_ms(), "toolCallId": title,
            "kind": "execute", "title": "Work", "toolName": null, "mcpServer": null,
            "options": [
                { "kind": "allow_once", "optionId": "yes" },
                { "kind": "reject_once", "optionId": "no" }
            ],
            "preview": "", "state": "answered",
            "answer": {
                "optionId": option, "at": now_ms(), "deviceId": null, "deviceName": null,
                "edited": false
            }
        }))
        .unwrap();
        self.host.crew.requests.insert(request).unwrap();
    }

    /// The host says that ana's chat goes on by itself at `at`.
    fn resumes_at(&self, at: u64) {
        let chat = chat_of("ana");
        let action = json!({
            "sessionId": chat, "projectId": "", "action": "resume_scheduled", "at": at
        });
        events::fan_out(
            self.host.acp.sinks(),
            Some(&chat),
            events::EVENT_CLAUDE_LIMIT_ACTION,
            &action,
        );
    }

    fn is_unread(&self) -> bool {
        let activity = self.host.relay.chat_activity();
        activity.get(&chat_of("ana")).unread
    }

    async fn until(&self, what: &str, wanted: impl Fn(&Work) -> bool) -> Work {
        self.host.until_job("ana", what, wanted).await
    }

    async fn halts(&self, why: CrewWorkWhy) -> Work {
        let halted = |job: &Work| job.state == CrewWorkState::Halted && job.why == Some(why);
        self.until("the halt", halted).await
    }

    /// The round that runs finds the rest, and the job ends.
    async fn ends_well(&mut self) -> Work {
        self.host
            .reports(&chat_of("ana"), TurnBy::Round, 3, Wish::Done);
        release(&mut self.ends);
        let is_over = |job: &Work| job.state == CrewWorkState::Ended;
        let job = self.until("the end", is_over).await;
        assert_eq!(job.why, Some(CrewWorkWhy::Done));
        self.host
            .wait("the push", || !self.pushes.kinds().is_empty())
            .await;
        job
    }
}

fn copy(from: &Path, to: &Path) {
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let (name, to) = (entry.file_name(), to.join(entry.file_name()));
        if entry.file_type().unwrap().is_dir() {
            std::fs::create_dir(&to).unwrap();
            copy(&entry.path(), &to);
        } else if !name.to_string_lossy().starts_with(DB_FILE_NAME) {
            std::fs::copy(entry.path(), &to).unwrap();
        }
    }
}

const CUT_OFF_TEXT: &str = "Troupe stopped in the middle of the last round.";

#[tokio::test]
async fn ten_rounds_are_one_push_and_one_unread_mark() {
    let (turns, ends) = holds(11);
    let mut room = Room::new(turns, ends).await;
    let chat = chat_of("ana");
    let first = room.host.writes("ana").await;
    room.tells(&chat, by_words(), (1, 11), Wish::GoOn);
    release(&mut room.ends);
    first.await.unwrap();
    for round in 1..=10 {
        room.host.in_round("ana", round).await;
        assert!(room.pushes.kinds().is_empty(), "before round {round}");
        assert!(!room.is_unread(), "before round {round}");
        let next = if round == 10 { Wish::Done } else { Wish::GoOn };
        room.tells(&chat, TurnBy::Round, (round + 1, 11), next);
        release(&mut room.ends);
    }
    let is_over = |job: &Work| job.state == CrewWorkState::Ended;
    let job = room.until("the end", is_over).await;
    assert_eq!((job.why, job.rounds), (Some(CrewWorkWhy::Done), 10));
    room.host
        .wait("the push", || !room.pushes.kinds().is_empty())
        .await;
    room.host.quiet().await;
    assert_eq!(room.pushes.kinds(), [Kind::TurnFinished]);
    let id = room.pushes.heard.lock()[0].id.clone();
    assert_eq!(id, format!("{}:{}", job.id, job.rev));
    assert!(room.is_unread());
}

/// A turn that ends in a group sends no push. The end of a job does: the person
/// left on purpose.
#[tokio::test]
async fn the_rounds_in_a_group_are_one_push_with_its_name_and_one_unread_mark() {
    let (turns, ends) = holds(3);
    let mut room = Room::new(turns, ends).await;
    let chat = group_chat_of("ana");
    let is_unread = |room: &Room| {
        let mark = room.host.engine.store.read_mark(GROUP);
        mark.unwrap().is_unread()
    };
    let asked = room.host.send("Three suppliers", &[]).remove(0);
    room.host.runs(&asked).await;
    room.host.say_in(&chat, "ana", "The first one");
    room.tells(&chat, by_words(), (1, 3), Wish::GoOn);
    release(&mut room.ends);
    for round in 1..=2 {
        room.host.in_round("ana", round).await;
        assert!(room.pushes.kinds().is_empty(), "before round {round}");
        assert!(!is_unread(&room), "before round {round}");
        room.host.say_in(&chat, "ana", "One more");
        let next = if round == 2 { Wish::Done } else { Wish::GoOn };
        room.tells(&chat, TurnBy::Round, (round + 1, 3), next);
        release(&mut room.ends);
    }
    room.host
        .wait("the push", || !room.pushes.kinds().is_empty())
        .await;
    room.host.quiet().await;
    assert_eq!(room.pushes.kinds(), [Kind::TurnFinished]);
    let title = room.pushes.heard.lock()[0].chat_title.clone();
    assert_eq!(title.as_deref(), Some("Member ana in Launch"));
    assert!(is_unread(&room));
}

/// Each halt is told once. An answer is, too, unless a round follows it.
#[tokio::test]
async fn a_job_that_needs_the_person_is_told_and_what_a_round_follows_is_not() {
    let mut room = Room::begun(4).await;
    let chat = chat_of("ana");
    room.host.in_round("ana", 1).await;
    room.host.reports(&chat, TurnBy::Round, 1, Wish::AskUser);
    release(&mut room.ends);
    room.halts(CrewWorkWhy::Asks).await;
    let heard = |count: usize| move |room: &Room| room.pushes.kinds().len() == count;
    room.host.wait("the push", || heard(1)(&room)).await;
    assert_eq!(room.pushes.kinds(), [Kind::QuestionWaiting]);

    let answer = room.host.writes("ana").await;
    release(&mut room.ends);
    answer.await.unwrap();
    room.host.in_round("ana", 2).await;
    assert_eq!(room.pushes.kinds().len(), 1, "a round follows the answer");
    room.host.reports(&chat, TurnBy::Round, 2, Wish::Wait);
    release(&mut room.ends);
    let waits = |job: &Work| job.state == CrewWorkState::Waiting;
    room.until("the wait", waits).await;
    assert_eq!(room.pushes.kinds().len(), 1);

    // Nothing of the job follows this answer for a while.
    let message = room.host.writes("ana").await;
    release(&mut room.ends);
    message.await.unwrap();
    room.host.wait("the push", || heard(2)(&room)).await;
    assert_eq!(room.pushes.kinds()[1], Kind::TurnFinished);
    assert_eq!(room.job().state, CrewWorkState::Waiting);
}

/// The round's own turn is over by then. Only its helper is still at it.
#[tokio::test]
async fn the_persons_own_stop_is_no_news_while_a_helper_works() {
    let mut room = Room::begun(1).await;
    let round = room.host.in_round("ana", 1).await;
    let (sink, chat) = (&room.host.engine.sink, chat_of("ana"));
    let helper = Arc::new(WorkTurn::new(round.chat_turn_id));
    sink.helper_works(&chat, &helper);
    release(&mut room.ends);
    let ended = || sink.has_unheard(&chat);
    room.host.wait("the end of the reply", ended).await;

    room.host.press(&room.job(), CrewWorkAnswer::Stop);
    assert_eq!(room.job().why, Some(CrewWorkWhy::Stopped));
    drop(helper);
    room.host.engine.wake();
    room.host.wait("the end", || !sink.has_unheard(&chat)).await;
    room.host.quiet().await;
    assert!(room.pushes.kinds().is_empty());
    assert!(room.is_unread());
}

#[tokio::test]
async fn a_job_whose_round_is_gone_is_not_told_as_finished() {
    let (turns, ends) = holds(1);
    let mut room = Room::new(turns, ends).await;
    room.host.set_paused("ana", true);
    room.host.begins_job("ana", &mut room.ends).await;
    let heard = |job: &Work| job.ended_turn.is_some();
    room.until("the end of the answer", heard).await;
    let store = &room.host.engine.store;
    let gone = store.change_works(Works::Chat(&chat_of("ana")), now_ms(), |works| {
        works[0].round_turns.push("crew-gone".to_string());
        Ok::<_, rusqlite::Error>(Some(0))
    });
    gone.unwrap();

    room.host.set_paused("ana", false);
    let is_over = |job: &Work| job.state == CrewWorkState::Ended;
    let job = room.until("the end", is_over).await;
    assert_eq!(job.why, Some(CrewWorkWhy::ChatGone));
    let told = || room.pushes.kinds() == [Kind::QuestionWaiting];
    room.host.wait("the push", told).await;
}

#[tokio::test]
async fn a_paused_job_stands_also_over_a_restart_and_goes_on_after_the_pause() {
    let (turns, ends) = holds(1);
    let mut room = Room::new(turns, ends).await;
    room.host.set_paused("ana", true);
    room.host.begins_job("ana", &mut room.ends).await;
    let heard = |job: &Work| job.ended_turn.is_some();
    room.until("the end of the answer", heard).await;

    let mut room = room.restarted(1).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let job = room.job();
    assert_eq!((job.state, job.rounds), (CrewWorkState::Working, 0));
    assert!(room.ana.lock().is_empty());

    room.host.set_paused("ana", false);
    room.host.in_round("ana", 1).await;
    assert_eq!(times(&room.ana, CUT_OFF_TEXT), 0, "it stopped between two");
    room.ends_well().await;
    assert_eq!(room.pushes.kinds(), [Kind::TurnFinished]);
}

#[tokio::test]
async fn a_job_goes_on_after_a_restart_in_a_round_that_only_read() {
    let room = Room::begun(1).await;
    room.host.in_round("ana", 1).await;
    room.uses("Read the list", "read");
    room.uses("mcp__troupe__crew_until_done", "other");
    // It wanted more, and was not let.
    room.uses("Send the mail", "execute");
    room.asked("Send the mail", "no");

    let mut room = room.restarted(1).await;
    room.host.in_round("ana", 2).await;
    assert_eq!(
        room.ana.lock().len(),
        1,
        "the first round is not sent again"
    );
    assert_eq!(times(&room.ana, CUT_OFF_TEXT), 1);
    assert!(room.pushes.kinds().is_empty());
    room.ends_well().await;
    assert_eq!(room.pushes.kinds(), [Kind::TurnFinished]);
}

/// What it did last may not be on the disk.
#[tokio::test]
async fn a_job_asks_when_the_host_was_killed_in_a_round() {
    let room = Room::begun(1).await;
    room.host.in_round("ana", 1).await;
    room.uses("Read the list", "read");

    let room = Room::again(room.killed().await, 1).await;
    room.halts(CrewWorkWhy::Restarted).await;
    assert!(room.ana.lock().is_empty());
}

/// The next host may stop before the job knows it.
#[tokio::test]
async fn a_job_asks_when_the_host_was_killed_in_a_round_and_started_twice() {
    let room = Room::begun(1).await;
    room.host.in_round("ana", 1).await;
    room.uses("Read the list", "read");
    let dir = room.killed().await;
    let sessions = dir.path().join("sessions");
    drop(SessionPersistence::open(sessions).await.unwrap());
    // That start is over before the next one begins.
    tokio::time::sleep(Duration::from_millis(5)).await;

    let room = Room::again(dir, 1).await;
    room.halts(CrewWorkWhy::Restarted).await;
    assert!(room.ana.lock().is_empty());
}

#[tokio::test]
async fn a_job_asks_after_a_restart_in_a_round_that_may_have_sent_something() {
    for was_asked in [false, true] {
        let mut room = Room::begun(1).await;
        room.host.in_round("ana", 1).await;
        if was_asked {
            room.uses("Send the mail", "read");
            room.asked("Send the mail", "yes");
        } else {
            room.uses("Send the mail", "execute");
        }

        room = room.restarted(1).await;
        let job = room.halts(CrewWorkWhy::Restarted).await;
        room.host
            .wait("the push", || !room.pushes.kinds().is_empty())
            .await;
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(room.ana.lock().is_empty(), "nothing goes out by itself");
        assert_eq!(room.pushes.kinds(), [Kind::QuestionWaiting]);
        assert!(room.is_unread());

        room.host.press(&job, CrewWorkAnswer::GoOn);
        room.host.in_round("ana", 2).await;
        assert_eq!(times(&room.ana, CUT_OFF_TEXT), 1);
    }
}

/// The host stops in the first answer, or in one to a message in between.
#[tokio::test]
async fn a_job_asks_after_a_restart_in_an_answer_that_may_have_sent_something() {
    for is_first in [true, false] {
        let (turns, ends) = holds(2);
        let mut room = Room::new(turns, ends).await;
        if is_first {
            let _answer = room.host.writes("ana").await;
            room.host
                .reports(&chat_of("ana"), by_words(), 1, Wish::GoOn);
        } else {
            room.host.set_paused("ana", true);
            room.host.begins_job("ana", &mut room.ends).await;
            let heard = |job: &Work| job.ended_turn.is_some();
            room.until("the end of the answer", heard).await;
            let _answer = room.host.writes("ana").await;
        }
        room.uses("Send the mail", "execute");

        let room = room.restarted(1).await;
        room.halts(CrewWorkWhy::Restarted).await;
        assert!(room.ana.lock().is_empty());
    }
}

#[tokio::test]
async fn a_job_asks_after_a_restart_when_its_chat_cannot_be_read() {
    let (turns, ends) = holds(1);
    let mut room = Room::new(turns, ends).await;
    room.host.set_paused("ana", true);
    room.host.begins_job("ana", &mut room.ends).await;
    let heard = |job: &Work| job.ended_turn.is_some();
    room.until("the end of the answer", heard).await;
    let dir = room.killed().await;
    std::fs::remove_dir_all(dir.path().join("sessions")).unwrap();

    let room = Room::again(dir, 1).await;
    room.halts(CrewWorkWhy::Restarted).await;
    assert!(room.ana.lock().is_empty());
}

fn waits_until(at: u64) -> impl Fn(&Work) -> bool {
    move |job| {
        let waits = job.state == CrewWorkState::Waiting && job.why == Some(CrewWorkWhy::AiLimit);
        waits && job.next_at == Some(at)
    }
}

/// Some agents end the turn at the limit, and others hold it open.
#[tokio::test]
async fn a_limit_with_a_known_time_is_waited_for_and_the_round_goes_on() {
    for is_held_open in [false, true] {
        let (mut turns, mut ends) = holds(1);
        if is_held_open {
            let (turn, end, _) = hold();
            turns.push(turn);
            ends.push_back(end);
        } else {
            turns.push(FakeTurn::AtLimit);
        }
        let (turn, end, _) = hold();
        turns.push(turn);
        ends.push_back(end);
        let mut room = Room::new(turns, ends).await;
        let (host, chat) = (&room.host, chat_of("ana"));
        host.begins_job("ana", &mut room.ends).await;
        if is_held_open {
            room.host.in_round("ana", 1).await;
        } else {
            let reached = || room.ana.lock().len() == 2 && host.engine.sink.has_unheard(&chat);
            host.wait("the limit", reached).await;
        }

        let at = now_ms() + 60 * 1000;
        room.resumes_at(at);
        room.until("the wait", waits_until(at)).await;
        room.resumes_at(at + 1000);
        room.until("the new time", waits_until(at + 1000)).await;
        assert_eq!(room.ana.lock().len(), 2, "no round of its own");
        assert!(room.pushes.kinds().is_empty());

        let session = SessionId(chat.clone());
        let moving = room.host.acp.begin_host_move(&session).await;
        if is_held_open {
            let agent = agent_of("ana");
            room.host.acp.cancel_prompt(&agent, session).await.unwrap();
            let cut_off = || room.host.engine.sink.running_turn(&chat).is_none();
            room.host.wait("the cut", cut_off).await;
            // It was cut off, not released.
            drop(room.ends.pop_front());
        }
        room.host.goes_on_in(&chat, "ana", "claude-limit-1").await;
        drop(moving);
        room.until("the round", is_in(CrewWorkPhase::Round)).await;
        let job = room.ends_well().await;
        assert_eq!((job.rounds, job.round_turns.len()), (1, 1));
        assert_eq!(room.pushes.kinds(), [Kind::TurnFinished]);
    }
}

/// The chat does not go on by itself any more then, so the job does.
#[tokio::test]
async fn a_limit_with_a_known_time_is_waited_for_over_a_restart() {
    let room = Room::begun(1).await;
    room.host.in_round("ana", 1).await;
    room.uses("Send the mail", "execute");
    let at = now_ms() + 2000;
    room.resumes_at(at);
    room.until("the wait", waits_until(at)).await;

    let mut room = room.restarted(1).await;
    assert!(waits_until(at)(&room.job()));
    room.host.in_round("ana", 2).await;
    assert!(now_ms() >= at);
    assert_eq!(room.ana.lock().len(), 1);
    room.ends_well().await;
    assert_eq!(room.pushes.kinds(), [Kind::TurnFinished]);
}

#[tokio::test]
async fn a_limit_nobody_knows_the_end_of_asks_and_the_job_goes_on_with_its_chat() {
    let mut room = Room::at_limit().await;
    let job = room.halts(CrewWorkWhy::AiLimit).await;
    assert_eq!(job.answers(), [CrewWorkAnswer::GoOn, CrewWorkAnswer::Stop]);
    room.host
        .wait("the push", || !room.pushes.kinds().is_empty())
        .await;
    assert_eq!(room.pushes.kinds(), [Kind::QuestionWaiting]);
    assert_eq!(room.ana.lock().len(), 2, "it does not try again by itself");

    let chat = chat_of("ana");
    room.host.goes_on_in(&chat, "ana", "claude-limit-1").await;
    room.until("the round", is_in(CrewWorkPhase::Round)).await;
    let job = room.ends_well().await;
    assert_eq!(job.rounds, 1);
    // The same turn halted the job and ended it, and both are heard.
    let pushes = Arc::clone(&room.pushes);
    let both = || pushes.kinds().len() == 2;
    room.host.wait("the push of the end", both).await;
    assert_eq!(pushes.kinds(), [Kind::QuestionWaiting, Kind::TurnFinished]);
    let shown = pushes.on_a_phone().await;
    assert_eq!(shown.len(), 2);
    assert_ne!(shown[0], shown[1], "a phone replaces one of the same id");
}

/// Longer than a job waits when nothing of the host works on its limit.
const TOO_LONG: Duration = Duration::from_millis(800);

/// The host reads the accounts for that, which can take a while.
#[tokio::test]
async fn nothing_is_told_while_the_host_decides_what_follows_a_limit() {
    for decides in [true, false] {
        let room = Room::at_limit().await;
        let (limits, inbox) = CodexLimitHandle::channel();
        limits.sink().emit(&AcpEvent {
            sid: Some(chat_of("ana")),
            type_: events::EVENT_AGENT_ERROR,
            payload: json!({
                "agentId": "ana-agent", "sessionId": chat_of("ana"),
                "data": { "errorKind": "rate_limited" }
            }),
        });
        room.host.acp.set_codex_limit(limits);
        tokio::time::sleep(TOO_LONG).await;
        assert!(room.pushes.kinds().is_empty());
        assert_eq!(room.job().state, CrewWorkState::Working);

        // It leaves the chat as it is, or never comes back to it.
        let _stuck = (!decides).then_some(inbox);
        room.halts(CrewWorkWhy::AiLimit).await;
        let told = || room.pushes.kinds() == [Kind::QuestionWaiting];
        room.host.wait("the push", told).await;
    }
}

#[tokio::test]
async fn nothing_is_told_while_the_chat_moves_after_a_limit() {
    let mut room = Room::at_limit().await;
    let chat = chat_of("ana");
    let moving = room
        .host
        .acp
        .begin_host_move(&SessionId(chat.clone()))
        .await;
    tokio::time::sleep(TOO_LONG).await;
    assert!(room.pushes.kinds().is_empty());
    assert_eq!(room.job().state, CrewWorkState::Working);

    room.host.goes_on_in(&chat, "ana", "claude-limit-1").await;
    drop(moving);
    room.until("the round", is_in(CrewWorkPhase::Round)).await;
    let job = room.ends_well().await;
    assert_eq!(job.rounds, 1);
    assert_eq!(room.pushes.kinds(), [Kind::TurnFinished]);
}

/// The limit was of the AI that the member had before.
#[tokio::test]
async fn a_member_with_another_ai_does_not_wait_for_the_limit_of_the_old_one() {
    let host = host(&["ana"], None);
    let (turns, mut ends) = holds(2);
    let (old, new) = (group_chat_of("ana"), "ana-on-another-ai");
    let chats = vec![chat_of("ana"), old.clone(), new.to_string()];
    let acp = &host.acp;
    acp.install_scripted_agent_with_chats(agent_of("ana"), chats, turns);
    let first = host.send("All three, please", &[]).remove(0);
    host.runs(&first).await;
    host.set_paused("ana", true);
    host.reports(&old, by_words(), 1, Wish::GoOn);
    release(&mut ends);
    let heard = |job: &Work| job.ended_turn.is_some();
    let job = host.until_job("ana", "the end of the answer", heard).await;
    let at = now_ms() + 60 * 60 * 1000;
    let limit = TurnEnd::AiLimit { until: Some(at) };
    host.engine.work_hears(&job.id, limit).unwrap();
    assert!(waits_until(at)(&host.job("ana")));

    host.crew.chat_in_group("ana", GROUP, new);
    host.set_paused("ana", false);
    host.in_round("ana", 1).await;
}
