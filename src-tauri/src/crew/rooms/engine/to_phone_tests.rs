//! What the crew says comes back to the phone: whose answer it is and what it
//! answers, what stays on the computer, and what Dina sees while somebody works
//! and when it goes wrong.

use super::*;
use crate::crew::another_ai::GoOn;
use crate::crew::messenger::test_host::Shown;

#[path = "made_on_phone_tests.rs"]
mod made_on_phone_tests;
#[path = "news_on_phone_tests.rs"]
mod news_on_phone_tests;

const HOUR_MS: i64 = 60 * 60 * 1000;

/// A member's turn, which a test ends.
type Held = (oneshot::Sender<()>, oneshot::Receiver<()>);

fn held(count: usize) -> (Vec<FakeTurn>, VecDeque<Held>) {
    let all = (0..count).map(|_| {
        let (turn, release, runs) = hold();
        (turn, (release, runs))
    });
    all.unzip()
}

impl Shop {
    /// The shop knows what the members say, and Mia's next `count` turns end
    /// when the test says so.
    async fn talks(count: usize) -> (Self, VecDeque<Held>) {
        let (turns, held) = held(count);
        let shop = Self::made(turns, true).await;
        shop.opens();
        (shop, held)
    }

    /// Dina writes `text`. Answers the number of her message.
    fn asks(&self, text: &str) -> i64 {
        let mut message = self.telegram.message(DINA);
        message["text"] = json!(text);
        let id = message["message_id"].as_i64().unwrap();
        self.telegram.comes(json!({ "message": message }));
        id
    }

    /// In her next turn Mia says `text` in `chat`.
    async fn answers_in(&self, chat: &str, held: &mut VecDeque<Held>, text: &str) {
        let (release, runs) = held.pop_front().unwrap();
        runs.await.unwrap();
        if !text.is_empty() {
            self.host.say_in(chat, "mia", text);
        }
        release.send(()).unwrap();
    }

    async fn answers(&self, held: &mut VecDeque<Held>, text: &str) {
        self.answers_in(&chat_of("mia"), held, text).await;
    }

    /// What Dina sees when Mia answers `text`.
    async fn sees(text: &str) -> Vec<Shown> {
        let (shop, mut held) = Self::talks(1).await;
        shop.asks("Mia, did the roaster answer?");
        shop.answers(&mut held, text).await;
        shop.dina.sees().await
    }

    fn home(&self) -> std::path::PathBuf {
        let mia = MemberId::parse("mia").unwrap();
        self.host.crew.homes().checked_home(&mia).unwrap()
    }

    fn is_unread(&self, chat: &str) -> bool {
        self.host.relay.chat_activity().get(chat).unread
    }

    /// Mia's chat reached the limit of her AI, until `at`.
    fn is_at_limit(&self, at: i64) {
        let chat = chat_of("mia");
        let limit = json!({
            "sessionId": chat, "projectId": "", "action": "resume_scheduled", "at": at
        });
        let kind = events::EVENT_CLAUDE_LIMIT_ACTION;
        events::fan_out(self.host.acp.sinks(), Some(&chat), kind, &limit);
    }

    /// Dina blocks the contact, or takes that back.
    fn becomes(&self, status: &str) {
        let mut change = self.telegram.message(DINA);
        change["new_chat_member"] = json!({ "status": status });
        self.telegram.comes(json!({ "my_chat_member": change }));
    }
}

#[tokio::test]
async fn an_answer_stands_under_her_name_and_answers_what_dina_wrote() {
    let (shop, mut held) = Shop::talks(1).await;
    let asked = shop.asks("Mia, did the roaster answer?");
    shop.answers(&mut held, "Yes, at **10:10**.").await;
    let shown = shop.dina.sees().await;
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].who.as_deref(), Some("Mia"));
    assert_eq!(shown[0].text, "Yes, at 10:10.");
    assert_eq!((shown[0].answers, shown[0].silent), (Some(asked), false));
    let read = || !shop.is_unread(&chat_of("mia"));
    shop.host.wait("the read mark", read).await;
    a_moment().await;
    assert!(shop.dina.says().is_empty(), "it is said once");

    // An answer to hers is for her.
    let mut reply = shop.telegram.message(DINA);
    reply["text"] = json!("And the price?");
    reply["reply_to_message"] = json!({
        "message_id": shown[0].id, "date": 0, "chat": { "id": DINA, "type": "private" }
    });
    shop.telegram.comes(json!({ "message": reply }));
    gets(&shop.mia, 2).await;
}

/// 4,096 with the name and its line fit into one message.
#[tokio::test]
async fn how_an_answer_goes_out_depends_on_how_long_it_is() {
    let (shop, mut held) = Shop::talks(4).await;
    let price = "\n\n| Bean | Rp |\n|---|---|\n| Gayo | 90 |";
    let linked = format!("{} https://shop.example", "a".repeat(5000));
    for (text, plain, rich, files) in [
        ("a".repeat(4096 - 4), 1, 0, 0),
        ("a".repeat(4096 - 3), 0, 1, 0),
        (format!("Prices:{price}"), 0, 1, 0),
        // Only a plain message can say that it wants no preview.
        (linked.clone(), 1, 0, 1),
    ] {
        // Without the line that she still works: that one has a button.
        let count = |method: &str| {
            let calls = shop.telegram.calls_of(method).into_iter();
            calls.filter(|sent| sent["reply_markup"].is_null()).count()
        };
        let counts = || ["sendMessage", "sendRichMessage", "sendDocument"].map(count);
        let before = counts();
        shop.asks("Mia, tell me all");
        shop.answers(&mut held, &text).await;
        let shown = shop.dina.sees().await;
        let after = counts();
        let new = [0, 1, 2].map(|at| after[at] - before[at]);
        assert_eq!(new, [plain, rich, files], "{}", text.len());
        if files == 0 {
            continue;
        }
        assert!(shown[0].text.ends_with("\n\nThe rest is in Troupe."));
        assert_eq!(shown[1].text, "answer.md");
        assert_eq!(shown[1].file.as_ref(), Some(&linked));
    }
}

#[tokio::test]
async fn something_like_a_password_stays_in_troupe() {
    let shown = Shop::sees("The wifi password: kopi-susu-7").await;
    assert_eq!(shown.len(), 1);
    let instead = "There is something like a password in Mia's answer. Read it in Troupe.";
    assert_eq!(shown[0].text, instead);
}

#[tokio::test]
async fn a_picture_from_the_internet_is_only_its_address() {
    let (shop, mut held) = Shop::talks(1).await;
    shop.asks("Mia, how does it look?");
    let picture = "```\ncode\n```\n![the menu](https://pictures.example/m.png?q=1)";
    shop.answers(&mut held, picture).await;
    let shown = shop.dina.sees().await;
    let said = "code\n\nthe menu (https://pictures.example/m.png?q=1)";
    assert_eq!(shown[0].text, said);
    assert_eq!(shown.len(), 1);
    let sent = shop.telegram.calls_of("sendMessage");
    let sent = sent.last().unwrap();
    assert_eq!(sent["link_preview_options"]["is_disabled"], true);
}

#[tokio::test]
async fn only_files_of_her_home_come_along_and_none_through_a_link_out_of_it() {
    let (shop, mut held) = Shop::talks(1).await;
    let home = shop.home();
    std::fs::write(home.join("menu.txt"), "Gayo 90").unwrap();
    let outside = shop.host.dir.path().join("books.txt");
    std::fs::write(&outside, "secret books").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, home.join("books.txt")).unwrap();
    #[cfg(not(unix))]
    std::fs::write(home.join(".books.txt"), "hidden").unwrap();
    let books = if cfg!(unix) {
        "books.txt"
    } else {
        ".books.txt"
    };

    shop.asks("Mia, send me the menu");
    let answer = format!("Here is [the menu](menu.txt) and [the books]({books}).");
    shop.answers(&mut held, &answer).await;
    let shown = shop.dina.sees().await;
    let words = "Here is the menu and the books.\n\nOne file of this is only on your computer.";
    assert_eq!(shown[0].text, words);
    let files: Vec<_> = shown[1..].iter().map(|one| one.file.as_deref()).collect();
    assert_eq!(files, [Some("Gayo 90")]);
    assert_eq!(shown[1].text, "menu.txt");
    assert!(shown[1].silent, "the answer rang");
}

#[tokio::test]
async fn an_answer_that_is_only_a_file_and_one_without_words_are_told() {
    let (shop, mut held) = Shop::talks(2).await;
    std::fs::write(shop.home().join("menu.txt"), "Gayo 90").unwrap();
    shop.asks("Mia, the menu");
    shop.answers(&mut held, "[](menu.txt)").await;
    let shown = shop.dina.sees().await;
    assert_eq!(shown[0].text, "menu.txt");
    assert_eq!(shown[1].file.as_deref(), Some("Gayo 90"));

    shop.asks("Mia, thank you");
    shop.answers(&mut held, "").await;
    let nothing = ["Mia is done, but wrote no answer. Look at Mia's chat in Troupe."];
    assert_eq!(shop.dina.hears().await, nothing);
}

#[tokio::test]
async fn a_messenger_that_wants_a_pause_gets_it_and_nothing_is_lost() {
    let (shop, mut held) = Shop::talks(1).await;
    let too_many = Fault::TooMany(1);
    shop.telegram.fail_next("sendMessage", too_many);
    shop.asks("Mia, did the roaster answer?");
    let asked = std::time::Instant::now();
    shop.answers(&mut held, "Yes.").await;
    assert_eq!(shop.dina.hears().await, ["Mia: Yes."]);
    assert!(asked.elapsed() >= Duration::from_secs(1));
    a_moment().await;
    assert!(shop.dina.says().is_empty());
}

/// Nobody can say whether it arrived. Twice is better than never.
#[tokio::test]
async fn an_answer_that_may_have_arrived_comes_again() {
    let (shop, mut held) = Shop::talks(1).await;
    let broken = Fault::LineBreaksAfter;
    shop.telegram.fail_next("sendMessage", broken);
    shop.asks("Mia, did the roaster answer?");
    shop.answers(&mut held, "Yes.").await;
    assert_eq!(shop.dina.hears().await, ["Mia: Yes.", "Mia: Yes."]);
}

#[tokio::test]
async fn after_a_night_there_is_one_line_and_one_turn_in_order() {
    let (shop, mut held) = Shop::talks(1).await;
    shop.dina.messenger.stop().await;
    shop.asks("Mia, order 20 kg");
    shop.asks("Mia, and ten bags");
    let shop = shop
        .was_off_for(9 * HOUR_MS, RemotePolicy::Unrestricted)
        .await;
    shop.answers(&mut held, "Both are ordered.").await;
    let mut told = shop.dina.hears().await;
    if told.len() == 1 {
        told.extend(shop.dina.hears().await);
    }
    assert_eq!(told.len(), 2, "{told:?}");
    assert!(
        told[0].starts_with("Your computer was off from "),
        "{told:?}"
    );
    assert!(
        told[0].ends_with(" Mia has your 2 messages now."),
        "{told:?}"
    );
    assert_eq!(told[1], "Mia: Both are ordered.");
    assert_eq!(texts(&shop.mia).len(), 1);
    assert!(texts(&shop.mia)[0].contains("Mia, order 20 kg\n\nMia, and ten bags"));

    let shop = shop.starts_again(RemotePolicy::Unrestricted).await;
    a_moment().await;
    assert!(shop.dina.says().is_empty(), "it is told once");
}

#[tokio::test]
async fn what_waits_for_a_blocked_contact_comes_when_that_is_over() {
    let (shop, mut held) = Shop::talks(1).await;
    let blocked = Fault::Refuse(403, "Forbidden: bot was blocked by the user");
    shop.telegram.fail_next("sendMessage", blocked);
    shop.asks("Mia, did the roaster answer?");
    shop.answers(&mut held, "Yes.").await;
    let state = troupe_protocol::ws::CrewMessengerState::Blocked;
    shop.dina.becomes(state).await;
    a_moment().await;
    assert!(shop.dina.says().is_empty());
    shop.becomes("member");
    assert_eq!(shop.dina.hears().await, ["Mia: Yes."]);
}

#[tokio::test]
async fn nothing_goes_out_when_the_administrator_turned_it_off() {
    let (shop, mut held) = Shop::talks(1).await;
    shop.asks("Mia, did the roaster answer?");
    let (release, runs) = held.pop_front().unwrap();
    runs.await.unwrap();
    let shop = shop.starts_again(RemotePolicy::Off).await;
    let sent = shop.telegram.calls().len();
    shop.host.say_in(&chat_of("mia"), "mia", "Yes.");
    release.send(()).unwrap();
    a_moment().await;
    assert_eq!(shop.telegram.calls().len(), sent);
}

/// Mia works for longer than the messenger shows that somebody writes.
#[tokio::test]
async fn a_long_turn_has_a_line_with_a_stop_that_becomes_done() {
    let (shop, mut held) = Shop::talks(2).await;
    shop.asks("Mia, did the roaster answer?");
    let line = shop.dina.line().await;
    assert_eq!(line.text, "Mia is still working on it.");
    assert!(line.silent);
    let writes = shop.telegram.calls_of("sendChatAction").len();
    assert!((1..=10).contains(&writes), "{writes}");
    a_moment().await;
    assert_eq!(shop.telegram.calls_of("sendChatAction").len(), writes);
    shop.answers(&mut held, "Yes.").await;
    assert_eq!(shop.dina.hears().await, ["Mia: Yes."]);
    let done = shop.dina.turns_into(line.id).await;
    assert_eq!(done.text, "Mia is done with this.");
    assert!(done.buttons.is_empty());

    shop.asks("Mia, and the price?");
    until(|| shop.mia.lock().len() == 2).await;
    let newer = loop {
        let newest = shop.dina.line().await;
        if newest.id != line.id {
            break newest;
        }
        a_moment().await;
    };
    shop.telegram.presses(&newer.buttons[0].1, newer.id);
    let stopped = shop.dina.turns_into(newer.id).await;
    assert_eq!(stopped.text, "Mia stopped.");
    shop.host
        .wait("the stop", || shop.host.is_free("mia"))
        .await;
    a_moment().await;
    assert!(shop.dina.says().is_empty(), "a stop is no failure");
    // The old one does nothing any more.
    shop.telegram.presses(&line.buttons[0].1, line.id);
    let notices = || shop.telegram.calls_of("answerCallbackQuery");
    until(|| notices().len() == 2).await;
    assert_eq!(notices()[0]["text"], "Mia stopped.");
    assert_eq!(notices()[1]["text"], "No longer waiting");
}

#[tokio::test]
async fn nobody_seems_to_write_while_a_message_waits_its_turn() {
    let (shop, _held) = Shop::talks(1).await;
    let _typed = shop.host.own_turn("mia");
    gets(&shop.mia, 1).await;
    shop.hears("Mia, did the roaster answer?").await;
    shop.waits_for_mia(1).await;
    a_moment().await;
    a_moment().await;
    assert!(shop.telegram.calls_of("sendChatAction").is_empty());
    assert!(shop.dina.says().is_empty());
}

#[tokio::test]
async fn a_limit_is_told_with_its_time_and_what_she_says_after_it_comes_too() {
    let (mut turns, mut held) = held(1);
    turns.insert(0, FakeTurn::AtLimit);
    let shop = Shop::made(turns, true).await;
    shop.opens();
    let asked = shop.asks("Mia, did the roaster answer?");
    gets(&shop.mia, 1).await;
    shop.is_at_limit(now() + HOUR_MS);
    let told = shop.dina.hears().await;
    assert_eq!(told.len(), 1);
    assert!(told[0].starts_with("Mia can go on at "), "{told:?}");

    let chat = chat_of("mia");
    shop.host.goes_on_in(&chat, "mia", "claude-limit-1").await;
    shop.answers(&mut held, "Yes, he did.").await;
    let shown = shop.dina.sees().await;
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].text, "Yes, he did.");
    assert_eq!(shown[0].answers, Some(asked));
}

#[tokio::test]
async fn a_limit_that_nobody_knows_the_end_of_is_told_too() {
    let shop = Shop::made(vec![FakeTurn::AtLimit], true).await;
    shop.opens();
    shop.asks("Mia, did the roaster answer?");
    let told = ["Mia's AI reached its limit. Ask again later, or give Mia another AI in Troupe."];
    assert_eq!(shop.dina.hears().await, told);
}

/// Dina picks another AI at the computer. That one gets her last message.
#[tokio::test]
async fn the_answer_of_the_ai_that_was_picked_instead_is_the_answer() {
    let (shop, asked) = mia_goes_on_at_the_computer(false).await;
    let shown = shop.dina.sees().await;
    assert_eq!(shown[0].text, "Yes, he did.");
    assert_eq!(shown[0].answers, Some(asked));
}

/// She begins a new topic there with the words she sent from the phone.
#[tokio::test]
async fn a_new_topic_at_the_computer_answers_nothing_from_the_phone() {
    let (shop, _) = mia_goes_on_at_the_computer(true).await;
    a_moment().await;
    assert!(shop.dina.says().is_empty());
}

/// Dina's last message from the phone got no answer. She sends it again at the
/// computer, in the chat that took over, and Mia answers there.
async fn mia_goes_on_at_the_computer(new_topic: bool) -> (Shop, i64) {
    const NEW: &str = "mia-goes-on";
    let shop = Shop::made(vec![FakeTurn::AtLimit], true).await;
    shop.opens();
    let question = "Mia, did the roaster answer?";
    let asked = shop.asks(question);
    shop.dina.hears().await;

    let history = shop.host.acp.persistence().unwrap();
    let chat = SessionRegistration {
        session_id: NEW.to_string(),
        cwd: shop.host.dir.path().to_path_buf(),
        ..Default::default()
    };
    history.register_session(chat).await.unwrap();
    let (turns, mut held) = held(1);
    let agent = AgentId("another-agent".to_string());
    let acp = &shop.host.acp;
    acp.install_scripted_agent_with_chats(agent.clone(), vec![NEW.to_string()], turns);
    let mia = shop.host.crew.state().member("mia").cloned().unwrap();
    let picked = GoOn {
        agent: "another-ai",
        instead_of: &chat_of("mia"),
        may_approve: true,
        new_topic,
    };
    shop.host.crew.goes_on_in(&mia, &picked, NEW, true).unwrap();
    let blocks = vec![ContentBlock::Text(TextContent::new(question))];
    let request = PromptTurnRequest {
        agent_id: agent,
        session_id: SessionId(NEW.to_string()),
        content: blocks.clone(),
        record_content: blocks,
        turn_id: Some("typed-1".to_string()),
        origin: TurnOrigin::User,
    };
    let (acp, relay) = (Arc::clone(acp), Arc::clone(&shop.host.relay));
    tokio::spawn(async move { run_prompt_turn(&acp, &relay, request).await.is_ok() });
    shop.answers_in(NEW, &mut held, "Yes, he did.").await;
    (shop, asked)
}

#[tokio::test]
async fn what_a_sub_agent_brings_later_comes_too() {
    let (shop, mut held) = Shop::talks(2).await;
    let asked = shop.asks("Mia, ask all roasters");
    shop.answers(&mut held, "My helper asks them.").await;
    assert_eq!(shop.dina.hears().await, ["Mia: My helper asks them."]);
    let chat = chat_of("mia");
    shop.host.goes_on_in(&chat, "mia", "subagent-wake-1").await;
    shop.answers(&mut held, "All have answered.").await;
    let shown = shop.dina.sees().await;
    assert_eq!(shown[0].text, "All have answered.");
    assert_eq!(shown[0].answers, Some(asked));

    // What Dina types in Troupe stays there.
    shop.host.own_turn("mia");
    gets(&shop.mia, 3).await;
    a_moment().await;
    assert!(shop.dina.says().is_empty());
}

#[tokio::test]
async fn an_answer_from_a_group_says_where_and_counts_as_read_there() {
    let (shop, mut held) = Shop::talks(2).await;
    let asked = shop.asks("Launch, are we ready?");
    let chat = group_chat_of("mia");
    shop.answers_in(&chat, &mut held, "Almost.").await;
    let shown = shop.dina.sees().await;
    assert_eq!(shown[0].who.as_deref(), Some("Mia in Launch"));
    assert_eq!(shown[0].text, "Almost.");
    assert_eq!(shown[0].answers, Some(asked));
    let store = &shop.host.engine.store;
    let read = || {
        let mark = store.read_mark(GROUP).unwrap();
        mark.said_rev > 0 && mark.read_rev >= mark.said_rev
    };
    shop.host.wait("the read mark", read).await;

    shop.host.goes_on_in(&chat, "mia", "subagent-wake-1").await;
    shop.answers_in(&chat, &mut held, "Now we are.").await;
    assert_eq!(shop.dina.hears().await, ["Mia in Launch: Now we are."]);
    a_moment().await;
    assert!(shop.dina.says().is_empty());
}

#[tokio::test]
async fn a_group_that_keeps_to_itself_by_now_says_nothing_there() {
    let (shop, mut held) = Shop::talks(1).await;
    shop.asks("Launch, are we ready?");
    let line = shop.dina.line().await;
    assert_eq!(line.text, "Launch is still working on it.");
    shop.change_group(|group| group.keeps_to_itself = true);
    let chat = group_chat_of("mia");
    shop.answers_in(&chat, &mut held, "Almost.").await;
    let over = shop.dina.turns_into(line.id).await;
    assert_eq!(over.text, "Your crew is done with this.");
    a_moment().await;
    assert!(shop.dina.says().is_empty());
}

#[tokio::test]
async fn the_stop_under_the_line_of_a_group_ends_that_message() {
    let (shop, _held) = Shop::talks(1).await;
    shop.asks("Launch, are we ready?");
    let line = shop.dina.line().await;
    shop.telegram.presses(&line.buttons[0].1, line.id);
    shop.host
        .wait("the stop", || shop.host.is_free("mia"))
        .await;
    let over = shop.dina.turns_into(line.id).await;
    assert_eq!(over.text, "Launch is not working on it any more.");
    a_moment().await;
    assert!(shop.dina.says().is_empty());
}

/// A group keeps its turns itself, so nothing is lost here.
#[tokio::test]
async fn an_answer_from_a_group_comes_after_a_restart_of_the_messenger() {
    let (shop, mut held) = Shop::talks(1).await;
    shop.asks("Launch, are we ready?");
    gets(&shop.mia, 1).await;
    until(|| shop.dina.store().begun().unwrap()[0].messages.is_empty()).await;
    let shop = shop.starts_again(RemotePolicy::Unrestricted).await;
    let chat = group_chat_of("mia");
    shop.answers_in(&chat, &mut held, "Almost.").await;
    assert_eq!(shop.dina.hears().await, ["Mia in Launch: Almost."]);
}
