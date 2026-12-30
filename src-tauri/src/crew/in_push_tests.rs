#![allow(clippy::unwrap_used)]
//! What two phones get of a teammate: one shows the contents, one hides them.

use std::sync::Arc;

use super::*;
use crate::crew::approvals::GuardContext;
use crate::crew::made::{answers_for_test, looks_for_test};
use crate::crew::requests::ApprovalRequest as Asked;
use crate::crew::{test_member, CrewGroup, MemberId};
use crate::web::push::events::{agent_event, PermissionDetails};
use crate::web::push::payload::{encode_saying, Payload};

const CHAT: &str = "mia-chat";
const BOARD_CHAT: &str = "mia-board";

struct Crew {
    store: Arc<CrewStore>,
    _dir: tempfile::TempDir,
}

/// What a phone shows: the title, the words, and its buttons.
type Shown = (String, String, Vec<String>);

impl Crew {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(CrewStore::open(dir.path()));
        let mut mia = test_member("mia");
        mia.name = "Mia".to_string();
        let view = store.upsert_member(mia, None).unwrap();
        let hire = view.state.member("mia").unwrap().created_at;
        let id = MemberId::parse("mia").unwrap();
        store.set_member_chat(&id, hire, Some(CHAT)).unwrap();
        Self { store, _dir: dir }
    }

    fn saves_board_team(&self, keeps_to_itself: bool) {
        let group = json!({
            "id": "board", "name": "Board team", "members": ["mia"],
            "keepsToItself": keeps_to_itself,
        });
        let group: CrewGroup = serde_json::from_value(group).unwrap();
        self.store.upsert_group(group).unwrap();
    }

    /// The bytes for a phone that shows the contents and for one that hides them.
    fn sent(&self, event: &Event) -> [Vec<u8>; 2] {
        let words = words_in(&self.store, None, event.chat.as_deref().unwrap(), event);
        let says = match &words {
            Words::AsEver => None,
            Words::Waits(says) | Words::Are(says) => Some(says),
        };
        [false, true].map(|hides| {
            let mint = |_| Some("token".to_string());
            encode_saying("host", event, hides, says, mint).unwrap()
        })
    }

    fn shows(&self, event: &Event) -> [Shown; 2] {
        self.sent(event).map(|bytes| {
            let payload: Payload = serde_json::from_slice(&bytes).unwrap();
            let buttons = payload.actions.unwrap_or_default().into_iter();
            let buttons = buttons.map(|one| one.action).collect();
            (payload.title, payload.body, buttons)
        })
    }

    /// The two bodies after Mia said `words` in the turn `turn`.
    fn says(&self, turn: &str, words: &str) -> [String; 2] {
        drop(looks_for_test(&self.store, "mia", CHAT, turn, words));
        self.bodies(&ended(turn, "end_turn"))
    }

    fn bodies(&self, event: &Event) -> [String; 2] {
        self.shows(event).map(|(_, body, _)| body)
    }
}

/// The turn `turn` of Mia's chat ended because of `reason`.
fn ended(turn: &str, reason: &str) -> Event {
    let payload = json!({ "turnId": turn, "stopReason": reason });
    let title = Some("Mia".to_string());
    agent_event(Some(CHAT), "acp:prompt_complete", &payload, title).unwrap()
}

#[test]
fn an_answer_is_told_by_its_first_words() {
    let crew = Crew::new();
    let answer = "## Weekly report\n\nSales went up by **4 percent**.\n\n| a | b |\n|---|---|";
    let shown = "Weekly report: Sales went up by 4 percent.";
    assert_eq!(crew.says("one", answer), [shown, "Mia answered."]);
    let [shows, hides] = crew.shows(&ended("one", "end_turn"));
    assert_eq!((shows.0.as_str(), hides.0.as_str()), ("Mia", "Troupe"));
    let secret = "There is something like a password in Mia's answer. Read it in Troupe.";
    let said = crew.says("second", "Here it is.\n\nPassword: hunter2");
    assert_eq!(said, [secret, "Mia answered."]);
}

#[test]
fn an_answer_without_words_is_told_by_its_files_or_as_done() {
    let crew = Crew::new();
    let looking = looks_for_test(&crew.store, "mia", CHAT, "one", "");
    let event = ended("one", "end_turn");
    assert!(matches!(
        words_in(&crew.store, None, CHAT, &event),
        Words::Waits(_)
    ));
    let home = crew
        .store
        .homes()
        .checked_home(&MemberId::parse("mia").unwrap());
    std::fs::write(home.unwrap().join("menu.txt"), "Soto").unwrap();
    answers_for_test(&crew.store, "mia", CHAT, "one", "menu.txt");
    drop(looking);
    assert_eq!(
        crew.bodies(&event),
        ["Mia made menu.txt", "Mia made a file."]
    );
    let silent = ["Is done, but wrote no answer.", "Mia is done."];
    assert_eq!(crew.says("second", ""), silent);
    // The host was started again since.
    let unknown = crew.bodies(&ended("another", "end_turn"));
    assert_eq!(unknown, ["Mia is done.", "Mia is done."]);
}

#[test]
fn a_turn_that_came_to_nothing_says_so() {
    let crew = Crew::new();
    crew.says("one", "I beg");
    let hidden = "Mia couldn't answer.";
    for reason in ["error", "timeout", "crashed"] {
        let said = crew.bodies(&ended("one", reason));
        assert_eq!(
            said,
            ["Something went wrong while Mia was working.", hidden]
        );
    }
    // The rooms noted no limit yet, or never do: it is in the end itself.
    for (code, shown) in [
        ("provider_quota_exceeded", "The AI's limit is reached."),
        ("provider_session_limit", "The AI's limit is reached."),
        (
            "provider_request_rejected",
            "Something went wrong while Mia was working.",
        ),
        (
            "went_in_circles",
            "Mia stopped. The same step gave the same answer 5 times.",
        ),
    ] {
        let payload = json!({
            "turnId": "one", "stopReason": "error",
            "error": { "message": "No", "providerCode": code, "times": 5 },
        });
        let event = agent_event(Some(CHAT), "acp:prompt_complete", &payload, None).unwrap();
        assert_eq!(crew.bodies(&event), [shown, hidden]);
    }
}

/// The request `id` for the call `title`, as the driver tells of it.
fn asks(crew: &Crew, id: &str, title: &str, fields: Value) -> Event {
    let mut request = json!({
        "requestId": id, "agentId": "a", "sessionId": CHAT, "memberId": "mia",
        "createdAt": 1, "toolCallId": id, "title": title, "options": [],
        "preview": "", "state": "pending", "toolName": "mcp__gmail__send_reply",
        "mcpServer": "gmail",
    });
    let fields = fields.as_object().unwrap().clone();
    request.as_object_mut().unwrap().extend(fields);
    let request: Asked = serde_json::from_value(request).unwrap();
    crew.store.requests.insert(request).unwrap();
    asked_for(id, title)
}

fn asked_for(id: &str, title: &str) -> Event {
    Event {
        id: id.to_string(),
        kind: Kind::PermissionNeeded,
        permission: Some(PermissionDetails {
            tool_title: Some(title.to_string()),
            is_as_written: true,
            allow_once: Some("yes".to_string()),
            reject_once: Some("no".to_string()),
            look_first: None,
        }),
        ..ended(id, "end_turn")
    }
}

const BOTH: [&str; 2] = ["approve", "reject"];
const REJECT: [&str; 1] = ["reject"];

/// What asks to run a command of `size` letters.
fn runs(size: usize) -> Value {
    let preview = format!(r#"[{{"fieldBytes":7,"value":"[text: {size} bytes]"}},{{"hidden":0}}]"#);
    json!({ "kind": "execute", "toolName": "Bash", "mcpServer": null, "preview": preview })
}

#[test]
fn a_request_says_what_it_is_and_offers_a_yes_only_for_what_it_shows() {
    let crew = Crew::new();
    let event = asks(&crew, "mail", "Send the reply to Pak Budi", json!({}));
    let [(title, body, buttons), hides] = crew.shows(&event);
    let said = "Mia wants to send the reply to Pak Budi";
    assert_eq!((title.as_str(), body.as_str()), ("Mia", said));
    assert_eq!(buttons, REJECT, "what the reply says is not there");
    let hidden = (
        "Troupe".into(),
        "Mia needs you.".into(),
        vec!["reject".into()],
    );
    assert_eq!(hides, hidden);

    let command = asks(&crew, "run", "npm …", runs(13));
    let whole = Event {
        permission: asked_for("run", "`npm run build`").permission,
        ..command.clone()
    };
    let [(_, body, buttons), _] = crew.shows(&whole);
    let does = "Mia wants to run a command on your computer: npm run build";
    assert_eq!(body, does);
    assert_eq!(buttons, BOTH);
    let [(_, _, buttons), _] = crew.shows(&command);
    assert_eq!(buttons, REJECT, "some of it is not there");
    let hidden_in_it = asked_for("run", "npm\u{200b} run build");
    let [(_, _, buttons), _] = crew.shows(&hidden_in_it);
    assert_eq!(buttons, REJECT, "nobody sees that sign");
    let secret = asked_for("run", "login --password hunter2");
    let [(_, body, buttons), _] = crew.shows(&secret);
    assert_eq!(body, "Mia needs you.");
    assert_eq!(buttons, REJECT);
}

/// The driver tells of it, and both lines of the command come as one.
#[test]
fn two_commands_that_read_as_one_get_no_yes() {
    let crew = Crew::new();
    let buttons = |id: &str, title: &str| {
        asks(&crew, id, title, runs(title.len()));
        let payload = json!({
            "requestId": id, "toolCall": { "title": title },
            "options": [
                { "optionId": "yes", "kind": "allow_once" },
                { "optionId": "no", "kind": "reject_once" },
            ],
        });
        let event = agent_event(Some(CHAT), "acp:permission_request", &payload, None).unwrap();
        let [(_, body, buttons), _] = crew.shows(&event);
        assert!(body.ends_with("computer: npm test rm -rf build"), "{body}");
        buttons
    };
    assert_eq!(buttons("one", "npm test rm -rf build"), BOTH);
    assert_eq!(buttons("two", "npm test\nrm -rf build"), REJECT);

    // The list of requests has it in one line, and the call says no title.
    asks(&crew, "three", "ls reboot", runs("ls\nreboot".len()));
    let payload = json!({
        "requestId": "three",
        "options": [
            { "optionId": "yes", "kind": "allow_once" },
            { "optionId": "no", "kind": "reject_once" },
        ],
    });
    let nameless = agent_event(Some(CHAT), "acp:permission_request", &payload, None).unwrap();
    let details = nameless.permission.as_ref().unwrap();
    assert!(!details.is_as_written, "nobody knows how it was written");
    let [(_, body, buttons), _] = crew.shows(&nameless);
    assert!(body.ends_with("computer: ls reboot"), "{body}");
    assert_eq!(buttons, REJECT);
}

/// How long it is, is all that the list of requests knows of a command.
#[test]
fn a_title_that_is_as_long_as_the_command_gets_no_yes_for_it() {
    let crew = Crew::new();
    let buttons = |id: &str, title: &str, command: Value| {
        asks(&crew, id, title, runs("rm -rf build".len()));
        let payload = json!({
            "requestId": id,
            "toolCall": { "title": title, "rawInput": { "command": command } },
            "options": [
                { "optionId": "yes", "kind": "allow_once" },
                { "optionId": "no", "kind": "reject_once" },
            ],
        });
        let event = agent_event(Some(CHAT), "acp:permission_request", &payload, None).unwrap();
        crew.shows(&event)[0].2.clone()
    };
    let command = json!("rm -rf build");
    assert_eq!(buttons("one", "rm -rf build", command.clone()), BOTH);
    assert_eq!(buttons("two", "`rm -rf build`", command.clone()), BOTH);
    assert_eq!(buttons("three", "ls -la build", command), REJECT);
    let listed = json!(["rm", "-rf", "build"]);
    assert_eq!(buttons("four", "rm -rf build", listed), REJECT);
}

/// Some agents ask with empty arguments after they told of the real ones.
#[test]
fn a_call_that_had_arguments_before_gets_no_yes_without_them() {
    let crew = Crew::new();
    let buttons = |id: &str, earlier: Value| {
        let mut guard = GuardContext::from_raw(Some(&json!({})));
        guard.keep(&GuardContext::from_raw(Some(&earlier)));
        let fields = json!({
            "kind": "other", "toolName": null, "mcpServer": null, "preview": guard.preview,
        });
        let [(_, body, buttons), _] = crew.shows(&asks(&crew, id, "gmail_send_reply", fields));
        assert_eq!(body, "Mia asks: gmail_send_reply");
        buttons
    };
    let sends = json!({ "to": "budi@biji.example", "text": "Yes" });
    assert_eq!(buttons("one", sends), REJECT, "neither of them is there");
    assert_eq!(buttons("two", json!({})), BOTH, "it never had any");
}

/// The app has the title as the agent wrote it, and a push has its first letters.
#[test]
fn a_long_command_reads_the_same_in_the_app() {
    let crew = Crew::new();
    let command = "npm run build -- --all\n".repeat(9);
    asks(&crew, "run", "npm run …", runs(command.len()));
    let payload = json!({ "requestId": "run", "toolCall": { "title": command } });
    let event = agent_event(Some(CHAT), "acp:permission_request", &payload, None).unwrap();
    let card = crew.store.requests.card("run").unwrap();
    let request = serde_json::from_value(card).unwrap();
    let in_app = notices::request("Mia", &request, Some(&command));
    assert_eq!(crew.bodies(&event), [in_app.shown.clone(), in_app.hidden]);
    assert!(in_app.shown.ends_with('…'), "{}", in_app.shown);
    let does = "Mia wants to run a command on your computer: ";
    assert_eq!(
        in_app.shown.strip_prefix(does).unwrap().chars().count(),
        120
    );
}

#[test]
fn a_request_to_look_at_first_stays_as_it_was() {
    let crew = Crew::new();
    let mut event = asks(&crew, "mail", "Send the reply", json!({}));
    let first = "Mia wants to send something. Check who gets it.";
    if let Some(details) = &mut event.permission {
        details.look_first = Some(first.to_string());
    }
    let [(_, body, buttons), (_, hidden, _)] = crew.shows(&event);
    assert_eq!((body.as_str(), hidden.as_str()), (first, "Mia needs you."));
    assert_eq!(buttons, REJECT);
    // The list of requests does not have this one.
    let unknown = crew.bodies(&asked_for("app", "Add the app Sheets"));
    assert_eq!(
        unknown,
        ["Mia wants to add the app Sheets", "Mia needs you."]
    );
}

#[test]
fn a_question_that_is_answered_already_is_one_without_its_words() {
    let crew = Crew::new();
    let event = Event {
        kind: Kind::QuestionWaiting,
        ..ended("which", "end_turn")
    };
    assert_eq!(crew.bodies(&event), ["Has a question.", "Mia needs you."]);
}

/// What is asked in the chat of a group that keeps to itself is on no phone, and
/// nobody says yes to what they did not read.
#[test]
fn a_group_that_keeps_to_itself_says_nothing_of_what_is_asked_there() {
    let crew = Crew::new();
    crew.saves_board_team(false);
    crew.store.chat_in_group("mia", "board", BOARD_CHAT);
    let there = |event: Event| Event {
        chat: Some(BOARD_CHAT.to_string()),
        ..event
    };
    let run = there(Event {
        permission: asked_for("run", "`npm run build`").permission,
        ..asks(&crew, "run", "npm …", runs(13))
    });
    let mut checked = there(asked_for("mail", "Send the reply"));
    if let Some(details) = &mut checked.permission {
        details.look_first = Some("Mia wants to send something. Check who gets it.".into());
    }
    let question = there(Event {
        kind: Kind::QuestionWaiting,
        ..ended("which", "end_turn")
    });
    let failed = there(ended("one", "error"));
    let does = "Mia wants to run a command on your computer: npm run build";
    let [(_, body, buttons), _] = crew.shows(&run);
    assert_eq!(body, does);
    assert_eq!(buttons, BOTH);

    crew.saves_board_team(true);
    for is_there in [true, false] {
        if !is_there {
            crew.store.delete_group("board").unwrap();
        }
        let [(_, _, buttons), _] = crew.shows(&run);
        assert_eq!(buttons, REJECT);
        for event in [&run, &checked, &question] {
            assert_eq!(crew.bodies(event), ["Mia needs you."; 2], "{is_there}");
        }
        assert_eq!(crew.bodies(&failed), ["Mia couldn't answer."; 2]);
    }
}

/// Mia is let go in the middle of a turn there, and it still asks.
#[test]
fn a_teammate_let_go_from_a_private_group_tells_nothing_either() {
    let there = |event: Event| Event {
        chat: Some(BOARD_CHAT.to_string()),
        ..event
    };
    for keeps_to_itself in [true, false] {
        let crew = Crew::new();
        crew.saves_board_team(keeps_to_itself);
        crew.store.chat_in_group("mia", "board", BOARD_CHAT);
        crew.store.let_go("mia").unwrap();
        let asks = there(asked_for("run", "`npm run build`"));
        let question = there(Event {
            kind: Kind::QuestionWaiting,
            ..ended("which", "end_turn")
        });
        let [(_, body, buttons), _] = crew.shows(&asks);
        if keeps_to_itself {
            assert_eq!(buttons, REJECT);
            for event in [&asks, &question] {
                assert_eq!(crew.bodies(event), ["A teammate needs you."; 2]);
            }
            let failed = crew.bodies(&there(ended("one", "error")));
            assert_eq!(failed, ["A teammate couldn't answer."; 2]);
        } else {
            assert!(body.contains("npm run build"), "{body}");
        }
    }
}

/// Whatever it is, a chat of nobody on the crew keeps each of its bytes.
#[test]
fn every_other_chat_keeps_its_bytes() {
    let crew = Crew::new();
    crew.says("one", "The first words");
    let mut request = asked_for("run", "Run tests");
    let question = Event {
        kind: Kind::QuestionWaiting,
        ..ended("which", "end_turn")
    };
    request.chat_title = Some("Deploy".to_string());
    for event in [
        ended("one", "end_turn"),
        ended("one", "error"),
        request,
        question,
    ] {
        let event = Event {
            chat: Some("a-code-chat".to_string()),
            ..event
        };
        let mint = |_| Some("token".to_string());
        let before = [false, true].map(|hides| {
            crate::web::push::payload::encode_with_answer("host", &event, hides, mint).unwrap()
        });
        assert_eq!(crew.sent(&event), before);
        assert!(!String::from_utf8_lossy(&before[0]).contains("words"));
    }
}

/// The only thing that is logged of a push that cannot be written is a code.
#[test]
fn nothing_that_can_be_logged_has_the_words() {
    let crew = Crew::new();
    crew.says("one", "Sari owes 90");
    let event = Event {
        // Too long for a push, whatever its words are.
        id: "one".repeat(2000),
        ..ended("one", "end_turn")
    };
    let words = words_in(&crew.store, None, CHAT, &ended("one", "end_turn"));
    let Words::Are(says) = &words else {
        panic!("she said something");
    };
    assert!(says.shown.contains("Sari"));
    let printed = format!("{words:?}");
    let error = encode_saying("host", &event, false, Some(says), |_| None).unwrap_err();
    assert_eq!(error, "PUSH_PAYLOAD_TOO_LARGE");
    assert!(!printed.contains("Sari") && !printed.contains("90"));
}
