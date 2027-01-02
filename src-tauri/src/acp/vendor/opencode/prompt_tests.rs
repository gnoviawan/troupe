use std::sync::Arc;

use serde_json::{json, Value};

use super::super::tests::Rig;
use super::super::{Launch, Out, CONTEXT_META};
use super::{briefed, context, skills};
use crate::acp::host_mcp::contract::{note, Told};
use crate::acp::session_persistence::SessionPersistence;

const GUARD: &str = "<<<TERMUL_READ_ONLY_GUARD>>>\nRead only.\n<<<END_TERMUL_READ_ONLY_GUARD>>>";
const HANDOFF: &str = "# Conversation handoff\n\nYou are taking over.\n\nUser: hi";
const CREW: &str = "<troupe-role member=\"m1\">\nBe kind.\n</troupe-role>\n<troupe-memory>\nNotes.\n</troupe-memory>";
const CHAT: &str =
    "<termul-conversation id=\"c1\" title=\"Old\">\nUser: hi\n</termul-conversation>";
const KEPT: &str = "<troupe-note id=\"n1\" label=\"N\">\nBody\n</troupe-note>";
const CANVAS: &str = "<troupe-canvas ids=\"1\" label=\"L\">\nBody\n</troupe-canvas>";

fn t(words: &str) -> Value {
    json!({ "type": "text", "text": words })
}

fn h(words: &str) -> Value {
    json!({ "type": "text", "text": words.trim(), "annotations": { "audience": ["assistant"] } })
}

fn rig() -> Rig {
    let mut rig = Rig::new();
    list(&mut rig);
    rig
}

fn list(rig: &mut Rig) {
    let names = ["init", "review", "goal", "compact", "report", "folder-id"];
    let commands: Vec<Value> = names
        .iter()
        .map(|n| json!({ "name": n, "description": "" }))
        .collect();
    rig.update(
        json!({ "sessionUpdate": "available_commands_update", "availableCommands": commands }),
    );
}

fn sent(out: &Out) -> Value {
    let frame = out
        .agent
        .iter()
        .find(|f| f["params"].get("prompt").is_some())
        .expect("a prompt");
    frame["params"]["prompt"].clone()
}

fn send(rig: &mut Rig, blocks: Value) -> Value {
    let out = rig.host(
        10,
        "session/prompt",
        json!({ "sessionId": "ses_1", "prompt": blocks }),
    );
    rig.reply(10, json!({ "stopReason": "end_turn" }));
    sent(&out)
}

fn steer(rig: &mut Rig, blocks: Value) -> Out {
    rig.host(
        11,
        "_session/steering",
        json!({ "sessionId": "ses_1", "prompt": blocks }),
    )
}

#[test]
fn known_context_goes_apart_from_the_message() {
    let mut rig = rig();
    for lead in [GUARD, HANDOFF] {
        assert_eq!(
            send(&mut rig, json!([t(lead), t("/review main")])),
            json!([t("/review main"), h(lead)])
        );
    }
    for after in [CREW, CHAT, KEPT, CANVAS] {
        assert_eq!(
            send(&mut rig, json!([t("/goal pause"), t(after)])),
            json!([t("/goal pause"), h(after)])
        );
        assert_eq!(
            send(&mut rig, json!([t("hello"), t(after)])),
            json!([t("hello"), h(after)])
        );
    }
}

#[test]
fn marked_context_goes_apart_without_its_mark() {
    let mut rig = rig();
    let marked = json!({ "type": "text", "text": "ctx", "_meta": { CONTEXT_META: true } });
    assert_eq!(
        send(&mut rig, json!([marked, t("/init")])),
        json!([t("/init"), h("ctx")])
    );
    let off = json!({ "type": "text", "text": "mine", "_meta": { CONTEXT_META: false } });
    assert_eq!(send(&mut rig, json!([off])), json!([t("mine")]));
}

#[test]
fn ordinary_text_stays_as_it_is() {
    let mut rig = rig();
    let file =
        json!({ "type": "resource", "resource": { "uri": "attachment:///n.txt", "text": "body" } });
    for blocks in [
        json!([t("hello"), t("more"), file]),
        json!([t("<troupe-memory> is a tag I read about")]),
        json!([t("/etc/hosts"), t("explain")]),
        json!([h("theirs"), t("hello")]),
    ] {
        assert_eq!(send(&mut rig, blocks.clone()), blocks);
    }
}

#[test]
fn context_inside_one_block_is_split_off() {
    let mut rig = rig();
    let joined = format!("{HANDOFF}\n\n---\n\n/review");
    assert_eq!(
        send(&mut rig, json!([t(&joined)])),
        json!([t("/review"), h(HANDOFF)])
    );
}

#[test]
fn a_prompt_of_context_alone_keeps_something_visible() {
    let mut rig = rig();
    assert_eq!(send(&mut rig, json!([t(HANDOFF)])), json!([t(HANDOFF)]));
    assert_eq!(
        send(&mut rig, json!([t(GUARD), t(HANDOFF), t(CREW)])),
        json!([t(HANDOFF), h(GUARD), h(CREW)])
    );
}

#[test]
fn files_and_quotes_stay_out_of_a_commands_arguments() {
    let mut rig = rig();
    let file =
        json!({ "type": "resource", "resource": { "uri": "attachment:///n.txt", "text": "body" } });
    let image = json!({ "type": "image", "mimeType": "image/png", "data": "AA==" });
    assert_eq!(
        send(&mut rig, json!([t("/review hi"), image, file])),
        json!([t("/review hi"), image, h("[attachment:///n.txt]\nbody")])
    );
    let quote = "Context 1 (selected from the conversation):\n> one\n>\n> two";
    let want = json!([t("/review [Context 1]"), h(quote)]);
    assert_eq!(
        send(
            &mut rig,
            json!([t(&format!("{quote}\n\n/review [Context 1]"))])
        ),
        want
    );
    assert_eq!(
        send(
            &mut rig,
            json!([t(&format!("/review\n\n{quote}\n\n[Context 1]"))])
        ),
        want
    );
    let plain = json!([t(&format!("{quote}\n\nwhy [Context 1]"))]);
    assert_eq!(send(&mut rig, plain.clone()), plain);
}

#[test]
fn context_sent_with_compact_waits_for_the_next_prompt() {
    let mut rig = rig();
    let image = json!({ "type": "image", "mimeType": "image/png", "data": "AA==" });
    let out = rig.host(
        10,
        "session/prompt",
        json!({ "sessionId": "ses_1", "prompt": [t(HANDOFF), t("/compact"), image] }),
    );
    assert_eq!(sent(&out), json!([t("/compact")]));
    assert!(out
        .host
        .iter()
        .any(|f| f.to_string().contains("does not take attachments")));
    rig.reply(10, json!({ "stopReason": "end_turn" }));
    assert_eq!(
        send(&mut rig, json!([t("go on")])),
        json!([t("go on"), h(HANDOFF)])
    );
    assert_eq!(send(&mut rig, json!([t("again")])), json!([t("again")]));
}

#[test]
fn a_steered_command_needs_its_own_turn() {
    let mut rig = rig();
    for blocks in [
        json!([t("/compact")]),
        json!([t("/review main")]),
        json!([t(GUARD), t("/goal pause")]),
    ] {
        let out = steer(&mut rig, blocks);
        assert!(out.agent.is_empty());
        assert_eq!(out.host[0]["id"], 11);
        assert_eq!(
            out.host[0]["result"],
            json!({ "outcome": "promptRequired", "reason": "commandNeedsTurn" })
        );
    }
    assert_eq!(
        sent(&steer(&mut rig, json!([t(GUARD), t("/report now")]))),
        json!([t("/report now"), h(GUARD)])
    );
    assert_eq!(
        sent(&steer(&mut rig, json!([t("/etc/hosts")]))),
        json!([t("/etc/hosts")])
    );
}

#[test]
fn skills_go_by_their_folder_id() {
    let mut rig = rig();
    let framed = "# Agent Skills\n\nother-name: /w/.agents/skills/folder-id/SKILL.md\n\n---\n\n(other-name) do it";
    assert_eq!(
        send(&mut rig, json!([t(framed)])),
        json!([t("/folder-id do it")])
    );
    assert_eq!(
        sent(&steer(&mut rig, json!([t(framed)]))),
        json!([t("/folder-id do it")])
    );
    let own = "# Agent Skills\n\nreport: opencode-skill:report\n\n---\n\n(report)";
    assert_eq!(
        send(&mut rig, json!([t(GUARD), t(own)])),
        json!([t("/report"), h(GUARD)])
    );
    assert_eq!(
        skills::skill_id(r"C:\u\.claude\skills\win\SKILL.md").as_deref(),
        Some("win")
    );
    assert_eq!(
        skills::skill_id("/w/.opencode/skills/one.md").as_deref(),
        Some("one")
    );
    assert_eq!(
        skills::skill_id("/u/.claude/plugins/p/skills/report/SKILL.md"),
        None
    );
}

#[test]
fn further_skills_go_as_context() {
    let mut rig = rig();
    let two = "# Agent Skills\n\nreport: opencode-skill:report\nother: /w/.agents/skills/folder-id/SKILL.md\nplug: /p/skills/plug/SKILL.md\n\n---\n\n(report) (other) (plug) go";
    let out = send(&mut rig, json!([t(two)]));
    assert_eq!(out[0], t("/report (other) (plug) go"));
    assert!(out[1]["text"].as_str().unwrap().contains("`folder-id`"));
    assert_eq!(out[2], h("# Agent Skills\n\nplug: /p/skills/plug/SKILL.md"));

    let unknown = "# Agent Skills\n\nplug: /p/skills/plug/SKILL.md\n\n---\n\n(plug) go";
    assert_eq!(send(&mut rig, json!([t(unknown)])), json!([t(unknown)]));
    let with_command = "# Agent Skills\n\nplug: /p/skills/plug/SKILL.md\n\n---\n\n/review (plug)";
    assert_eq!(
        send(&mut rig, json!([t(with_command)])),
        json!([
            t("/review (plug)"),
            h("# Agent Skills\n\nplug: /p/skills/plug/SKILL.md")
        ])
    );
}

#[test]
fn replay_leaves_context_out() {
    let mut rig = rig();
    let chunk = |content: Value| json!({ "sessionUpdate": "user_message_chunk", "messageId": "m1", "content": content });
    assert!(rig.update(chunk(h("secret"))).host.is_empty());
    let out = rig.update(chunk(t(&format!("hello\n{CHAT}\n{CREW}"))));
    assert_eq!(out.host[0]["params"]["update"]["content"], t("hello"));
    let group = "<troupe-group name=\"g\">\nHi\n</troupe-group>\n<troupe-hand-offs>\nx\n</troupe-hand-offs>\nGroup · g";
    assert_eq!(context::without_context(group), "Group · g");
    let kept = format!("{GUARD}\nhello  ");
    assert_eq!(context::without_context(&kept), kept);
}

fn store() -> (tempfile::TempDir, Arc<SessionPersistence>) {
    let dir = tempfile::tempdir().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let store = runtime
        .block_on(SessionPersistence::open(dir.path().join("sessions")))
        .unwrap();
    (dir, store)
}

#[test]
fn the_note_goes_once_per_session_until_it_changes() {
    let (_dir, store) = store();
    let open = || {
        Rig::with(Launch {
            store: Some(store.clone()),
            ..Default::default()
        })
    };
    let first = note(Told::Nothing, false).unwrap();
    let changed = note(Told::Nothing, true).unwrap();

    let mut rig = open();
    assert_eq!(
        send(&mut rig, json!([t("hi"), t(&first)])),
        json!([t("hi"), h(&first)])
    );
    let mut again = open();
    assert_eq!(
        send(&mut again, json!([t("hi"), t(&first)])),
        json!([t("hi")])
    );
    let mut later = open();
    assert_eq!(
        send(&mut later, json!([t("hi"), t(&changed)])),
        json!([t("hi"), h(&changed)])
    );
    assert!(briefed::knows(
        store.root(),
        "ses_1",
        &briefed::digest(&changed)
    ));
    assert!(!briefed::knows(
        store.root(),
        "ses_2",
        &briefed::digest(&changed)
    ));
}

#[test]
fn a_note_that_did_not_arrive_goes_again() {
    let (_dir, store) = store();
    let mut rig = Rig::with(Launch {
        store: Some(store.clone()),
        ..Default::default()
    });
    let first = note(Told::Nothing, false).unwrap();
    rig.host(
        10,
        "session/prompt",
        json!({ "sessionId": "ses_1", "prompt": [t("hi"), t(&first)] }),
    );
    rig.agent(json!({ "jsonrpc": "2.0", "id": 10, "error": { "code": -32603, "message": "no" } }));
    assert!(!briefed::knows(
        store.root(),
        "ses_1",
        &briefed::digest(&first)
    ));
    assert_eq!(
        send(&mut rig, json!([t("hi"), t(&first)])),
        json!([t("hi"), h(&first)])
    );
}

#[test]
fn a_note_behind_a_command_waits() {
    let mut rig = rig();
    let first = note(Told::Nothing, false).unwrap();
    let framed = "# Agent Skills\n\nplug: /p/skills/plug/SKILL.md\n\n---\n\n/review (plug)";
    let out = send(&mut rig, json!([t(framed), t(&first)]));
    assert_eq!(out.as_array().unwrap().len(), 2);
    assert_eq!(
        send(&mut rig, json!([t("next")])),
        json!([t("next"), h(&first)])
    );
}

/// What stands before a text of another AI for a crew member
/// (`acp::chat_turn`) keeps the frames on it, and with them the command.
#[test]
fn a_command_behind_a_frame_is_known_and_runs_no_more_behind_a_line() {
    let handoff = format!("{HANDOFF}\n\n---\n\n/review");
    let skills = "# Agent Skills\n\nplug: /p/skills/plug/SKILL.md\n\n---\n\n/review";
    let quote = "Context 1 (selected from the conversation):\n> words\n\n/review";
    let guard = format!("{GUARD}\n/review");
    for framed in [guard.as_str(), handoff.as_str(), skills, quote] {
        assert!(context::may_hide_a_command(framed), "{framed}");
        assert!(context::may_hide_a_command(&format!("\n {framed}")));
        let mut rig = rig();
        let out = send(&mut rig, json!([t(framed)]));
        let said = |out: &Value| {
            let blocks = out.as_array().unwrap().iter();
            let shown = blocks.filter(|block| block["annotations"].is_null());
            shown.map(|block| block["text"].as_str().unwrap().to_string()).collect::<Vec<_>>()
        };
        assert_eq!(said(&out), ["/review"], "{framed}");
        let told = format!("Another chat sent this:\n{framed}");
        let out = send(&mut rig, json!([t(&told)]));
        assert_eq!(said(&out), [told], "{framed}");
    }
    for words in ["Fix a/b", "# Agent notes\n\n/review", "<troupe-group name=\"x\">"] {
        assert!(!context::may_hide_a_command(words), "{words}");
    }
}
