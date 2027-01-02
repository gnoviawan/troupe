//! A member puts an emoji on the message it hears, instead of an answer or
//! before one. As in `hearing_tests`, the agents are scripted.

use super::*;
use crate::acp::client::emit_session_update;

const REACTS: &str = "<react 👍/>";

impl Host {
    /// The agent of `member` uses a tool in the turn it runs.
    fn reads_a_file(&self, member: &str) {
        self.uses_tool(member, "orders.csv");
    }

    /// The same with a tool that is called `title`.
    fn uses_tool(&self, member: &str, title: &str) {
        let updates = [
            json!({
                "sessionUpdate": "tool_call", "toolCallId": title, "title": title,
                "kind": "read", "status": "pending"
            }),
            json!({
                "sessionUpdate": "tool_call_update", "toolCallId": title, "status": "completed"
            }),
        ];
        for update in updates {
            let update = json!({ "sessionId": self.works_in(member), "update": update });
            let update = serde_json::from_value(update).unwrap();
            emit_session_update(self.acp.sinks(), &agent_of(member), update);
        }
    }
}

fn emoji(turn: &Turn) -> Option<&str> {
    turn.reaction.as_deref()
}

/// Ana, who leads, and Ben hear `message` and answer it with these.
async fn hears(message: &str, ana: &str, ben: &str) -> (Host, Turn, Turn) {
    let host = talk_on(8, &["ana", "ben"]).await;
    let (_, mut ana_ends) = host.holding("ana", 2);
    let (_, mut ben_ends) = host.holding("ben", 1);
    let command = Some("from-the-phone");
    host.engine.send(GROUP, message, &[], command).unwrap();
    let turns = host.because(Cause::Message);
    let ana = host.replies(&turns[0], &mut ana_ends, ana).await;
    let ben = host.replies(&turns[1], &mut ben_ends, ben).await;
    (host, ana, ben)
}

#[tokio::test]
async fn the_leads_reaction_alone_ends_a_thank_you() {
    let (host, ana, ben) = hears("Thanks, all!", REACTS, PASS).await;
    assert_eq!(emoji(&ana), Some("👍"));
    assert_eq!((ana.state, ana.quiet), (TurnState::Done, true));
    assert_eq!((&ana.text, ana.said_rev), (&None, None));
    assert_eq!(emoji(&ben), None);
    host.settled(&ana.request_id).await;
    assert!(host.ordinary().is_empty(), "nobody is asked again");

    let on_phone = host.engine.in_group(GROUP, "from-the-phone").unwrap();
    assert!(!on_phone.is_open);
    let said: Vec<_> = on_phone.said.iter().map(|said| said.text.clone()).collect();
    assert_eq!(said, [Some("👍".to_string())]);

    // Who was not there for it reads it once, and nobody asks Ana after a start.
    let Host { dir, crew, .. } = host;
    let host = start(dir, crew, None);
    host.wait("an open queue", || host.engine.is_open()).await;
    let prompts = host.agent("ben", vec![]);
    for text in ["And now?", "And then?"] {
        let next = host.send(text, &["ben"]).remove(0);
        host.ended(&next.id).await;
    }
    let told = "Member ana reacted 👍 to \"Thanks, all!\"";
    assert_eq!(times(&prompts, told), 1);
    assert_eq!(emoji(&host.turn(&ana.id)), Some("👍"));
    assert!(host.ordinary().iter().all(|turn| turn.member_id == "ben"));
}

/// The others are not told that a reaction ends it, and a question is never
/// answered with an emoji alone.
#[tokio::test]
async fn nothing_else_than_the_leads_reaction_settles_a_message() {
    for (message, ana, ben) in [
        ("Thanks, all!", PASS, REACTS),
        ("Thanks! Who has the keys?", REACTS, PASS),
    ] {
        let (host, ana, ben) = hears(message, ana, ben).await;
        assert!(ana.quiet && ben.quiet);
        assert!(emoji(&ana).or(emoji(&ben)).is_some());
        let due = host.lead_has_to_answer().await;
        assert_eq!(due.member_id, "ana", "{message}");
    }
}

/// Nobody sees that it failed or was let go, and the message may be for him.
#[tokio::test]
async fn the_leads_reaction_ends_nothing_when_somebody_did_not_get_to_it() {
    for is_paused in [false, true] {
        let host = talk_on(8, &["ana", "ben"]).await;
        let (_, mut ana_ends) = host.holding("ana", 2);
        host.agent("ben", vec![FakeTurn::Fail("no".to_string())]);
        host.set_paused("ben", is_paused);
        let turns = host.send("Ben, the order is wrong.", &[]);
        let ben = host.ended(&turns[1].id).await;
        assert!(ben.quiet && ben.state != TurnState::Done);
        let ana = host.replies(&turns[0], &mut ana_ends, REACTS).await;
        assert_eq!(emoji(&ana), Some("👍"));
        let due = host.lead_has_to_answer().await;
        assert_eq!(due.member_id, "ana", "paused: {is_paused}");
    }
}

/// Another one leads by the time the last one is done.
#[tokio::test]
async fn only_who_was_told_so_ends_it_with_a_reaction() {
    for (ana_says, ben_says, is_ended) in [(REACTS, PASS, true), (PASS, REACTS, false)] {
        let host = talk_on(8, &["ana", "ben", "cleo"]).await;
        let (_, mut ana_ends) = host.holding("ana", 1);
        let (_, mut ben_ends) = host.holding("ben", 2);
        let (_, mut cleo_ends) = host.holding("cleo", 1);
        let turns = host.send("Thanks, all!", &[]);
        host.replies(&turns[0], &mut ana_ends, ana_says).await;
        host.replies(&turns[1], &mut ben_ends, ben_says).await;
        host.runs(&turns[2]).await;
        let mut group = host.crew.state().group(GROUP).cloned().unwrap();
        group.lead = Some("ben".to_string());
        host.crew.upsert_group(group).unwrap();
        host.replies(&turns[2], &mut cleo_ends, PASS).await;
        if is_ended {
            host.settled(&turns[0].request_id).await;
            assert!(host.ordinary().is_empty(), "Ana ended it");
        } else {
            assert_eq!(host.lead_has_to_answer().await.member_id, "ben");
        }
    }
}

/// What was there before their Stop is no answer to them.
#[tokio::test]
async fn after_a_stop_from_the_phone_a_reaction_is_not_told_as_the_answer() {
    let host = talk_on(8, &["ana", "ben"]).await;
    let (_, mut ana_ends) = host.holding("ana", 1);
    let (_, _ben_ends) = host.holding("ben", 1);
    let command = "from-the-phone";
    let sent = host.engine.send(GROUP, "Thanks, all!", &[], Some(command));
    sent.unwrap();
    let turns = host.because(Cause::Message);
    let ana = host.replies(&turns[0], &mut ana_ends, REACTS).await;
    assert_eq!((emoji(&ana), ana.quiet), (Some("👍"), true));
    host.runs(&turns[1]).await;
    assert!(host.engine.stop_sent(GROUP, command).unwrap());
    assert_eq!(host.ended(&turns[1].id).await.state, TurnState::Stopped);
    let on_phone = host.engine.in_group(GROUP, command).unwrap();
    assert!(!on_phone.is_open);
    assert!(on_phone.said.is_empty() && on_phone.failed.is_empty());
}

/// Ben passed before the start, or was cut off by it.
#[tokio::test]
async fn a_start_leaves_a_message_settled_only_when_nobody_was_cut_off() {
    for has_passed in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let crew = talking_crew(dir.path(), 8, &["ana", "ben"]);
        let message = {
            let store = RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap();
            let targets = ["ana", "ben"].map(|id| target(&crew.state(), id).unwrap());
            let sent = Sent {
                group: GROUP,
                text: "Thanks, all!",
                mentions: &[],
                files: &[],
                only_files: false,
                command: None,
                via: None,
                routine: None,
                new_topic: false,
                of_ai: false,
                is_for_all: true,
            };
            let sent = store.post_message(sent, targets.to_vec(), now()).unwrap();
            for turn in &sent[1..] {
                store.claim(turn.id(), now()).unwrap().unwrap();
            }
            let ana = sent[1].id();
            store.set_ends_it(ana, true).unwrap();
            store.reacted(ana, "👍").unwrap().unwrap();
            let passes = |turn: &str| {
                let ended = store.finish(turn, TurnState::Running, End::Passed, now());
                assert!(ended.unwrap().unwrap().quiet);
            };
            passes(ana);
            if has_passed {
                passes(sent[2].id());
            }
            sent[0].id().to_string()
        };
        let host = start(dir, crew, None);
        host.wait("an open queue", || host.engine.is_open()).await;
        if has_passed {
            host.settled(&message).await;
            assert!(host.ordinary().is_empty());
        } else {
            assert_eq!(host.lead_has_to_answer().await.member_id, "ana");
        }
    }
}

/// Who watches gets the emoji before the words behind it, and nothing of the
/// sign, wherever the agent cuts it.
#[tokio::test]
async fn a_reaction_comes_before_the_words_and_the_sign_never_shows() {
    let host = talk_on(8, &["ana", "ben"]).await;
    let (_, _ana_ends) = host.holding("ana", 1);
    let (_, mut ben_ends) = host.holding("ben", 1);
    let (out, mut frames) = outbound_channel(64, 15);
    let scope = watch::group_scope(GROUP);
    let watches = host.relay.watches();
    watches
        .subscribe(WatchKind::Crew, &scope, &out, || Value::Null)
        .unwrap();
    let ben = host.send("Two are left.", &[]).remove(1);
    host.runs(&ben).await;
    let live = || host.engine.group_state(GROUP)["live"].clone();
    for part in ["<re", "act ", "👍", "/", ">", "\n\n"] {
        host.say("ben", part);
        tokio::time::sleep(EVERY / 4).await;
        assert_eq!(live(), json!([]), "after {part:?}");
    }
    let reacted = host.until(&ben.id, |turn| turn.reaction.is_some()).await;
    assert_eq!(reacted.state, TurnState::Running);
    for part in ["I order ", "two ", "more."] {
        host.say("ben", part);
    }
    host.wait("his words", || {
        live() == json!([{ "turnId": ben.id, "text": "I order two " }])
    })
    .await;
    release(&mut ben_ends);
    let ben = host.ended(&ben.id).await;
    assert_eq!((emoji(&ben), ben.quiet), (Some("👍"), false));
    assert_eq!(ben.text.as_deref(), Some("I order two more."));

    let mut seen = Vec::new();
    while !seen.iter().any(|frame: &String| frame.contains("more.")) {
        let frame = tokio::time::timeout(ROUND, frames.recv()).await.unwrap();
        if let Some(Outbound::Watch(frame)) = frame {
            seen.extend(frame.delta_value().map(Value::to_string));
        }
    }
    let first = |what: &str| seen.iter().position(|frame| frame.contains(what));
    assert!(first("👍").unwrap() < first("I order").unwrap());
    assert_eq!(first("<re").or(first("/>")), None);
}

/// Who needs time reacts when it takes the message up. What it says then is another
/// piece of text, behind the work, and that is its answer.
#[tokio::test]
async fn a_reaction_before_the_work_is_there_while_the_member_works() {
    let answer = Some("I ordered them.");
    for names in [vec![], vec!["ben"]] {
        for (last, text) in [
            ("\n\nI ordered them.", answer),
            ("\n\n<react 👍/>\n\nI ordered them.", answer),
            (PASS, None),
            ("", None),
        ] {
            let host = talk_on(8, &["ana", "ben"]).await;
            let (_, _ana_ends) = host.holding("ana", 1);
            let (_, mut ben_ends) = host.holding("ben", 1);
            let ben = host.send("Two are left.", &names).pop().unwrap();
            host.runs(&ben).await;
            host.say("ben", REACTS);
            host.reads_a_file("ben");
            host.until(&ben.id, |turn| turn.reaction.is_some()).await;
            tokio::time::sleep(EVERY * 3).await;
            let works = host.turn(&ben.id);
            assert_eq!((works.state, works.quiet), (TurnState::Running, false));
            assert_eq!(emoji(&works), Some("👍"));
            assert_eq!(host.engine.group_state(GROUP)["live"], json!([]));

            let over = host.replies(&ben, &mut ben_ends, last).await;
            assert_eq!(over.state, TurnState::Done);
            assert_eq!((emoji(&over), over.text.as_deref()), (Some("👍"), text));
            let has_passed = text.is_none() && names.is_empty();
            assert_eq!(over.quiet, has_passed, "{last:?}");
            assert!(over.worked, "{last:?}: it did more than react");
            let state = host.engine.group_state(GROUP).to_string();
            assert!(!state.contains("<react"), "{state}");
        }
    }
}

#[tokio::test]
async fn a_member_asked_by_name_may_react_and_is_told_to_answer() {
    let host = talk_on(8, &["ana", "ben"]).await;
    let (ben, mut ben_ends) = host.holding("ben", 3);
    for (reply, text) in [
        ("<react 🙏/>\nI order them.", Some("I order them.")),
        ("I order them.\n\n<react 🙏/>", Some("I order them.")),
        ("<react 🙏/>", None),
    ] {
        let turn = host.send("Two are left", &["ben"]).remove(0);
        host.runs(&turn).await;
        // Every chat is told to do this first, and it is no work.
        host.uses_tool("ben", "mcp__troupe__set_session_title");
        let turn = host.replies(&turn, &mut ben_ends, reply).await;
        assert_eq!((turn.state, turn.quiet), (TurnState::Done, false));
        assert!(!turn.worked, "{reply:?}");
        assert_eq!((emoji(&turn), turn.text.as_deref()), (Some("🙏"), text));
    }
    assert_eq!(times(&ben, "You still have to answer in words."), 3);
    assert_eq!(times(&ben, PASS), 0, "he cannot pass");
}

#[tokio::test]
async fn who_breaks_off_before_a_word_leaves_no_reaction() {
    let host = talk_on(8, &["ana", "ben", "cleo"]).await;
    let (_, _ana_ends) = host.holding("ana", 1);
    let (_, _ben_ends) = host.holding("ben", 1);
    let (_, _cleo_ends) = host.holding("cleo", 1);
    let turns = host.send("Two are left.", &[]);
    for (turn, says) in [
        (&turns[1], REACTS),
        (&turns[2], "<react 👍/> I will look. "),
    ] {
        host.runs(turn).await;
        host.say(&turn.member_id, says);
        host.until(&turn.id, |turn| turn.reaction.is_some()).await;
    }
    host.wait("her words", || {
        let state = host.engine.group_state(GROUP).to_string();
        state.contains("I will look.")
    })
    .await;
    tokio::time::sleep(EVERY).await;
    host.breaks_off("ben").await;
    host.breaks_off("cleo").await;
    let ben = host.ended(&turns[1].id).await;
    assert_eq!((emoji(&ben), ben.quiet), (None, true));
    let cleo = host.ended(&turns[2].id).await;
    assert_eq!((emoji(&cleo), cleo.quiet), (Some("👍"), false));
}

#[tokio::test]
async fn work_handed_on_and_late_work_get_no_reaction() {
    let host = talk_on(8, &["ana", "ben"]).await;
    let (_, mut ana_ends) = host.holding("ana", 2);
    let (ben, mut ben_ends) = host.holding("ben", 1);
    let turn = host.send("Is all in stock?", &["ana"]).remove(0);
    host.runs(&turn).await;
    let handed = host.asked("ana", "ben");
    let handed = host
        .replies(&handed, &mut ben_ends, "<react 👍/> All but tea.")
        .await;
    assert_eq!(emoji(&handed), None);
    assert_eq!(handed.text.as_deref(), Some("All but tea."));
    assert_eq!(times(&ben, "You can react"), 0);
    host.replies(&turn, &mut ana_ends, "I asked Ben.").await;
    let last = host.first(Cause::Replies).await;
    host.replies(&last, &mut ana_ends, "<react 👍/> Tea is missing.")
        .await;
    let last = host.turn(&last.id);
    assert_eq!(emoji(&last), None);
    assert_eq!(last.text.as_deref(), Some("Tea is missing."));
}

/// The agent writes on behind its answer, without a turn that the host began.
#[tokio::test]
async fn what_is_added_later_comes_without_the_answer_that_had_a_reaction() {
    let host = talk_on(8, &["ana", "ben"]).await;
    let (_, mut ana_ends) = host.holding("ana", 1);
    let turn = host.send("The build is yours", &["ana"]).remove(0);
    let turn = host
        .replies(&turn, &mut ana_ends, "<react 👍/>\n\nIt runs.")
        .await;
    assert_eq!(turn.text.as_deref(), Some("It runs."));

    host.agent_works("ana", true);
    host.say("ana", " It is green.");
    host.agent_works("ana", false);
    host.wait("the entry", || !host.late().is_empty()).await;
    let late = host.ended(&host.late()[0].id).await;
    assert_eq!(late.text.as_deref(), Some("It is green."));
    assert_eq!(emoji(&late), None);
}

#[tokio::test]
async fn eight_react_at_once_and_each_end_has_its_own_time() {
    let members = ["ana", "ben", "cleo", "dan", "eve", "fay", "gus", "hana"];
    let host = talk_on(16, &members).await;
    let mut ends: Vec<Ends> = members.map(|id| host.holding(id, 1).1).into();
    let turns = host.send("We did it!", &[]);
    assert_eq!(turns.len(), 8);
    for turn in &turns {
        host.runs(turn).await;
        host.say(&turn.member_id, REACTS);
    }
    ends.iter_mut().for_each(release);
    let mut ended = Vec::new();
    for turn in &turns {
        ended.push(host.ended(&turn.id).await);
    }
    assert!(ended.iter().all(|turn| emoji(turn) == Some("👍")));
    let times: std::collections::BTreeSet<_> =
        ended.iter().filter_map(|turn| turn.finished_at).collect();
    assert_eq!(times.len(), 8);
    host.settled(&turns[0].request_id).await;
    assert!(host.ordinary().is_empty());
}
