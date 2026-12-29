//! Mia acts without asking. An answer to her question would then be a yes that
//! nobody asks about again, so on the phone it counts only in work that asks
//! anyway.

use troupe_protocol::ws::CrewWorkState;

use super::*;
use crate::crew::rooms::works::Wish;
use crate::web::sink::EventSink;

const ONLY_IN_TROUPE: &str = "Basic\nPro\n\nTo answer, open Troupe.\n[Open Troupe]";
const TWO: [&str; 2] = ["Basic", "Pro"];

impl Asking {
    async fn where_mia_just_does_it() -> Self {
        let mia = Self::open().await;
        mia.has_her(SubagentApprovals::AllowAll);
        let all = |group: &mut CrewGroup| group.approvals = SubagentApprovals::AllowAll;
        mia.shop.change_group(all);
        mia
    }

    fn has_her(&self, approvals: SubagentApprovals) {
        let crew = &self.shop.host.crew;
        let mut mia = crew.state().member("mia").cloned().unwrap();
        mia.approvals = approvals;
        crew.upsert_member(mia, None).unwrap();
    }

    /// Mia's own chat runs `turn` from here on.
    fn runs(&self, turn: &str, origin: TurnOrigin) {
        let sink = &self.shop.host.engine.sink;
        sink.note_prompt_accepted(&chat_of("mia"), Some(turn), origin);
    }
}

fn from_phone_turn() -> String {
    from_phone::turn_id(Kind::Telegram, "1", 5)
}

#[tokio::test]
async fn in_her_own_chat_nothing_from_the_phone_answers_her() {
    let mia = Asking::where_mia_just_does_it().await;
    mia.runs("typed-1", TurnOrigin::User);
    mia.asks("q-1", &chat_of("mia"), "Send it to all?", &TWO, true);
    mia.shows(
        1,
        &format!("Mia asks:\nSend it to all?\n\n{ONLY_IN_TROUPE}"),
    )
    .await;
    // Her words are a message, which comes after the question.
    mia.hears("Mia, pro").await;
    let waits = "Mia waits for your answer above. This comes after it.";
    mia.shows(2, waits).await;
    a_moment().await;
    assert!(mia.got.lock().is_empty());

    // That she asks from now on does not change what stands there.
    mia.has_her(SubagentApprovals::Ask);
    mia.hears("Mia, basic").await;
    a_moment().await;
    assert!(mia.got.lock().is_empty());
}

#[tokio::test]
async fn in_a_group_that_just_does_it_there_is_no_button() {
    let mia = Asking::where_mia_just_does_it().await;
    mia.shop.host.send("Are we ready?", &[]);
    gets(&mia.shop.mia, 1).await;
    mia.asks("q-1", &group_chat_of("mia"), "Send it to all?", &TWO, false);
    let words = format!("Mia in Launch asks:\nSend it to all?\n\n{ONLY_IN_TROUPE}");
    mia.shows(1, &words).await;
}

#[tokio::test]
async fn in_a_job_that_was_typed_in_troupe_there_is_no_button() {
    const WISH: &str = "Go on until all suppliers have answered";
    let mia = Asking::where_mia_just_does_it().await;
    let (host, chat) = (&mia.shop.host, chat_of("mia"));
    host.engine.works_are_shown();
    mia.runs("typed-1", TurnOrigin::User);
    let answering = host.crew.answers(&chat, Some("typed-1"), None, Some(WISH));
    let call = UntilDone {
        goal: "Ask all suppliers".to_string(),
        total: None,
        parts: vec![UntilDonePart {
            text: "Ask Bu Sari".to_string(),
            done: false,
            proof: None,
        }],
        next: Wish::GoOn,
        why: None,
        look_again_in: None,
        user_said: Some(WISH.to_string()),
    };
    let job = host.engine.until_done(&chat, call).unwrap().work;
    assert_eq!(job.state, CrewWorkState::Working);
    mia.asks("q-1", &chat, "Send it to all?", &TWO, true);
    mia.shows(
        1,
        &format!("Mia asks:\nSend it to all?\n\n{ONLY_IN_TROUPE}"),
    )
    .await;
    drop(answering);
}

/// Then every step she takes is asked about too.
#[tokio::test]
async fn in_work_from_the_phone_her_question_has_its_buttons() {
    let mia = Asking::where_mia_just_does_it().await;
    mia.runs(&from_phone_turn(), TurnOrigin::Host);
    mia.asks("q-1", &chat_of("mia"), "Which plan?", &TWO, false);
    mia.shows(1, &format!("Mia asks:\nWhich plan?\n[Basic]\n[Pro]{OPEN}"))
        .await;
    mia.presses(&mia.phone.button(0, "Pro"));
    mia.shows(1, "Mia asks:\nWhich plan?\n\nYou answered: Pro")
        .await;
}

/// The message is from before, and what counts is how she works now.
#[tokio::test]
async fn a_press_and_words_do_not_count_once_she_just_does_it() {
    let mia = Asking::open().await;
    mia.asks("q-1", &chat_of("mia"), "Which plan?", &TWO, true);
    mia.phone
        .shows(&mia.shop.dina, |talk| talk.len() == 1)
        .await;
    let pro = mia.phone.button(0, "Pro");
    mia.has_her(SubagentApprovals::AllowAll);
    mia.presses(&pro);
    assert_eq!(mia.notices(1).await, ["To answer, open Troupe."]);
    mia.hears("Mia, pro").await;
    a_moment().await;
    assert!(mia.got.lock().is_empty());
}

#[tokio::test]
async fn a_question_with_signs_nobody_sees_has_no_buttons() {
    let mia = Asking::open().await;
    let chat = chat_of("mia");
    let hidden = "Which plan\u{202e}?";
    mia.asks("q-1", &chat, hidden, &TWO, true);
    let words = format!("Mia asks:\n{hidden}\n\n{ONLY_IN_TROUPE}");
    mia.shows(1, &words).await;
    let gone = json!({ "agentId": ASKS, "sessionId": chat, "questionId": "q-1" });
    let host = &mia.shop.host;
    host.chat_event(events::EVENT_QUESTION_CANCELLED, gone);
    // A line of its own could look like one of ours.
    mia.asks(
        "q-2",
        &chat,
        "Which plan?",
        &["Basic\nYou answered: Pro"],
        true,
    );
    let is_there = |talk: &[String]| talk.len() == 2 && talk[1].contains("To answer, open Troupe.");
    mia.phone.shows(&mia.shop.dina, is_there).await;
}
