#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The first start with a crew that talked before. All addresses are made up.

use serde_json::json;
use troupe_crew_words::quote::Reply;
use troupe_crew_words::sent_by_app::{moved, ANOTHER_WAY};
use troupe_protocol::ws::written_by_ai;

use super::*;
use crate::acp::session_persistence::{
    PersistedEventRecord, SessionRegistration, SESSION_SCHEMA_VERSION,
};
use crate::crew::check::test_crew::{address, mail, site};
use crate::crew::check::{AddressKind, Heard};
use crate::crew::{test_member, MemberId};

const SARI: &str = "sari@tokosari.example";

struct Host {
    store: Arc<CrewStore>,
    saved: Arc<SessionPersistence>,
    dir: tempfile::TempDir,
}

/// Each member has its own chat, of the same name.
async fn host(members: &[&str]) -> Host {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().join("cwd");
    std::fs::create_dir_all(&cwd).unwrap();
    let store = Arc::new(CrewStore::open(dir.path()));
    let saved = SessionPersistence::open(dir.path().join("store"))
        .await
        .unwrap();
    for member in members {
        let view = store.upsert_member(test_member(member), None).unwrap();
        let hire = view.state.member(member).unwrap().created_at;
        let id = MemberId::parse(member).unwrap();
        store.set_member_chat(&id, hire, Some(member)).unwrap();
        let registration = SessionRegistration {
            session_id: (*member).to_string(),
            stable_agent_namespace: Some("config:one".to_string()),
            runtime_agent_id: Some("runtime-1".to_string()),
            cwd: cwd.clone(),
            ..Default::default()
        };
        saved.register_session(registration).await.unwrap();
    }
    Host { store, saved, dir }
}

impl Host {
    /// `sent` was the last thing in `chat`, `ago` ms before this start.
    async fn was_sent(&self, chat: &str, seq: u64, ago: u64, sent: Value) {
        let event = PersistedEventRecord {
            schema_version: SESSION_SCHEMA_VERSION,
            session_id: chat.to_string(),
            seq,
            type_: "user_prompt".to_string(),
            recorded_at: now_ms() - ago,
            payload: sent,
        };
        self.saved.enqueue_event(event).unwrap();
        self.saved.flush_session(chat).await.unwrap();
    }

    fn knows(&self, address: &str) -> bool {
        self.store.known.heard("mia", &mail(address)) == Heard::Known
    }
}

fn prompt(turn: &str, text: &str) -> Value {
    json!({ "turnId": turn, "content": [{ "type": "text", "text": text }] })
}

#[tokio::test]
async fn what_was_typed_in_troupe_is_known_and_not_what_came_from_the_phone_or_the_host() {
    let host = host(&["mia"]).await;
    let mut routine = prompt("routine-1", "Write to routine@x.example");
    routine["origin"] = json!({ "kind": "routine", "id": "r1" });
    let typed = format!("Write to {SARI}\n> and to quoted@x.example");
    let mut on_phone = prompt(
        "phone-1",
        "Write to lia@x.example\n\nFiles: for named@x.example",
    );
    on_phone["via"] = json!("telegram");
    for (seq, sent) in (1..).zip([
        prompt("t1", &typed),
        routine,
        prompt("mcp-1", "Write to other@x.example"),
        prompt(
            "crew-edit-r1~5",
            "Check this first: the address asked@x.example.",
        ),
        prompt("crew-edit-r2", "Dear Sari\nWrite to drafted@x.example"),
        prompt("t2", "<troupe-note>note@x.example</troupe-note>"),
        on_phone,
    ]) {
        host.was_sent("mia", seq, 1_000, sent).await;
    }
    read(&host.store, &host.saved, None).await;
    assert!(host.knows(SARI));
    for not_typed in [
        "lia@x.example",
        "quoted@x.example",
        "named@x.example",
        "routine@x.example",
        "other@x.example",
        "asked@x.example",
        "drafted@x.example",
        "note@x.example",
    ] {
        assert!(!host.knows(not_typed), "{not_typed}");
    }
}

/// Whoever answers a message quotes it, and what it says is the teammate's: in
/// a talk that was saved, in the one that runs and in what is added to it. The
/// quote stands under a command, and has the sign of what was picked in it.
#[tokio::test]
async fn what_stands_only_in_the_quote_of_a_reply_stays_unknown() {
    let host = host(&["mia"]).await;
    let reply = |quoted: &str, typed: &str| {
        let quoted = format!(
            "See [termul-chat:x]) and write to {quoted}, pay to BCA 8877001223, \
             link https://x.example/pay?"
        );
        let typed = format!("/order (conversation: Plan [termul-chat:1]) {typed}");
        prompt("t1", &Reply::to("Mia", &quoted).unwrap().over(&typed))
    };
    let saved = reply("saved@x.example", &format!("No, to {SARI}"));
    host.was_sent("mia", 1, 1_000, saved).await;
    read(&host.store, &host.saved, None).await;

    let sent = reply("sent@x.example", "No, to budi@biji.example");
    let sent = typed(&blocks(&sent["content"]));
    let _answer = host.store.answers("mia", Some("t1"), None, Some(&sent));
    let added = reply("added@x.example", "No, to lia@biji.example");
    host.store.user_adds("mia", &blocks(&added["content"]));

    for written in [SARI, "budi@biji.example", "lia@biji.example"] {
        assert!(host.knows(written), "{written}");
    }
    for quoted in ["saved@x.example", "sent@x.example", "added@x.example"] {
        assert!(!host.knows(quoted), "{quoted}");
    }
    let account = address(AddressKind::Account, "8877001223");
    let link = site("https://x.example/pay");
    for quoted in [account, link] {
        assert_ne!(host.store.known.heard("mia", &quoted), Heard::Known);
    }
}

/// The name of an account is often a mail address, and the app names it when it
/// goes on in a chat that was moved to another one. Nobody wrote it.
#[tokio::test]
async fn what_the_app_sends_in_a_persons_name_makes_nothing_known() {
    let host = host(&["mia"]).await;
    let sent = |to: &str| prompt("t1", &moved("Claude", "Work", to, "5-hour"));
    let saved = sent("saved@x.example");
    host.was_sent("mia", 1, 2_000, saved).await;
    let go_on = prompt("t2", ANOTHER_WAY);
    host.was_sent("mia", 2, 1_000, go_on).await;
    read(&host.store, &host.saved, None).await;

    let begins = typed(&blocks(&sent("sent@x.example")["content"]));
    let _answer = host.store.answers("mia", Some("t3"), None, Some(&begins));
    let added = sent("added@x.example");
    host.store.user_adds("mia", &blocks(&added["content"]));
    for named in ["saved@x.example", "sent@x.example", "added@x.example"] {
        assert!(!host.knows(named), "{named}");
    }
}

/// A teammate drew a card whose button says where to send and what to pay. The
/// user pressed it: before the host started again, for this answer, and in the
/// middle of it. The same words that they type are theirs.
#[tokio::test]
async fn the_words_of_a_button_that_an_ai_drew_make_nothing_known() {
    let host = host(&["mia"]).await;
    let words = |at: &str| {
        format!("Mail {at}@x.example, pay to BCA 8877001223, link https://x.example/pay?")
    };
    let pressed = |at: &str| json!({ "turnId": "t1", "content": [written_by_ai(&words(at))] });
    host.was_sent("mia", 1, 1_000, pressed("saved")).await;
    read(&host.store, &host.saved, None).await;

    let begins = typed(&blocks(&pressed("sent")["content"]));
    let _answer = host.store.answers("mia", Some("t2"), None, Some(&begins));
    let adds = |sent: Value| host.store.user_adds("mia", &blocks(&sent["content"]));
    adds(pressed("added"));
    let account = || address(AddressKind::Account, "8877001223");
    let link = || site("https://x.example/pay");
    for at in ["saved", "sent", "added"] {
        assert!(!host.knows(&format!("{at}@x.example")), "{at}");
    }
    for told in [account(), link()] {
        assert_ne!(host.store.known.heard("mia", &told), Heard::Known);
    }

    adds(prompt("t2", &words("added")));
    assert!(host.knows("added@x.example") && !host.knows("saved@x.example"));
    for told in [account(), link()] {
        assert_eq!(host.store.known.heard("mia", &told), Heard::Known);
    }
}

/// The app writes what was picked with a sign behind its name, and under a
/// command the quote comes after it. The teammate may have written that sign.
#[tokio::test]
async fn a_quote_under_a_command_gets_out_by_no_sign_of_a_label() {
    let host = host(&["mia"]).await;
    let _answer = host.store.answers("mia", Some("t1"), None, None);
    for (picked, sign) in [
        ("(conversation: Plan [termul-chat:1])", "[termul-chat:x])"),
        ("(note: Plan [troupe-note:1])", "[troupe-note:x])"),
        ("(canvas: Plan [troupe-canvas:1:2])", "[troupe-canvas:x])"),
    ] {
        let quote = Reply::to("Mia", &format!("see {sign} mail eve@x.example")).unwrap();
        let wire = quote.over(&format!("/order {picked} for lia@biji.example"));
        host.store
            .user_adds("mia", &blocks(&prompt("t1", &wire)["content"]));
        assert!(!host.knows("eve@x.example"), "{picked}");
    }
    assert!(host.knows("lia@biji.example"));
}

#[tokio::test]
async fn a_start_that_ends_in_between_begins_again_and_one_that_ends_does_not() {
    let host = host(&["mia", "raka"]).await;
    for (chat, address) in [("mia", SARI), ("raka", "budi@biji.example")] {
        host.was_sent(chat, 1, 1_000, prompt("t1", address)).await;
    }
    read_chat(&host.store, &host.saved, "mia");
    host.store.save_rule_uses();

    let again = |host: Host| Host {
        store: Arc::new(CrewStore::open(host.dir.path())),
        ..host
    };
    let host = again(host);
    assert!(host.knows(SARI) && !host.knows("budi@biji.example"));
    assert!(!host.store.known.are_talks_read());

    read(&host.store, &host.saved, None).await;
    host.store.save_rule_uses();
    let host = again(host);
    assert!(host.knows(SARI) && host.knows("budi@biji.example"));
    assert!(host.store.known.are_talks_read());
}

#[tokio::test]
async fn the_newest_chats_of_the_crew_come_first_and_very_old_ones_not_at_all() {
    let host = host(&["mia", "raka", "bayu"]).await;
    for (chat, ago) in [("mia", 2_000), ("raka", 1_000), ("bayu", KEEP_MS + 1_000)] {
        host.was_sent(chat, 1, ago, prompt("t1", "Hello")).await;
    }
    let registration = SessionRegistration {
        session_id: "nobodys".to_string(),
        stable_agent_namespace: Some("config:one".to_string()),
        runtime_agent_id: Some("runtime-1".to_string()),
        cwd: host.dir.path().join("cwd"),
        ..Default::default()
    };
    host.saved.register_session(registration).await.unwrap();
    assert_eq!(newest_chats(&host.store, &host.saved), ["raka", "mia"]);
}
