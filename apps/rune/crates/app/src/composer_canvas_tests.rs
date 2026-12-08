//! Canvas mentions in the composer (`use-mention-canvas.ts`, `canvas-mention.ts`): with the
//! project's canvas open, the `@` menu lists a Canvas category whose panel reads the page and
//! the selection from the editor; a send with a canvas pill reads the mentioned layers first and
//! carries their summary, and a pill the canvas cannot read says why on the wire.

use client::ws::Command;
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;
use ui::canvas::{Effect, Phase, Then};
use ui::composer::Pill;
use ui::composer::field::{put_pill, trigger};

use crate::State;
use crate::composer::{Host, Launched};

const PROJECT: &str = "p-a";
const BIG_ID: &str = "18446744073709551615";
const DOCUMENT: &str = r#"{"currentPage":1,"selection":[18446744073709551615,12],"pages":[{"id":1,"name":"ds4a","children":[
  {"id":18446744073709551615,"name":"ds4a / Foundation","type":"FRAME","width":265,"height":700},
  {"id":20,"name":"ds4a / Components","type":"SECTION","width":80.4,"height":400.6}
]}]}"#;

/// The editor messages `canvases` sent, by method: (id, params).
fn to_editor(s: &mut State) -> Vec<(String, u64, String)> {
    s.canvases
        .take_effects()
        .into_iter()
        .flat_map(|e| match e {
            Effect::ToEditor { messages, .. } => messages,
            _ => Vec::new(),
        })
        .filter_map(|m| {
            Some((
                m["method"].as_str()?.to_owned(),
                m["id"].as_u64()?,
                m["params"].as_str().unwrap_or_default().to_owned(),
            ))
        })
        .collect()
}

fn reply(s: &mut State, id: u64, result: &str) {
    s.canvases.editor_messages(
        PROJECT,
        &[json!({ "id": id, "ok": true, "result": result, "mountSeq": 4 })],
        2_000.0,
    );
    s.drain_canvas_mentions(crate::editor_host::epoch_ms());
}

fn fail(s: &mut State, id: u64, code: &str) {
    s.canvases.editor_messages(PROJECT, &[json!({ "id": id, "ok": false, "error": { "code": code, "message": "x" }, "mountSeq": 4 })], 2_000.0);
    s.drain_canvas_mentions(crate::editor_host::epoch_ms());
}

/// Opens the project's canvas through its whole mount (`open` to `document-loaded`).
fn open_canvas(s: &mut State) {
    let c = &mut s.canvases;
    c.facts.client_instance_id = "win-1".into();
    c.facts.in_process = true;
    c.open(PROJECT, "/w/alpha/design.figcraft", true, 1_000.0);
    let generation = c.take_effects().iter().find_map(|e| match e {
        Effect::Post {
            then: Then::Open { generation },
            ..
        } => Some(*generation),
        _ => None,
    });
    let info = json!({ "canvasId": "cv1", "baseUrl": "", "canvasToken": "tok", "pinTag": "termul-v0.6.0", "docKey": "/w/alpha/design.figcraft", "mountSeq": 4, "evicted": [], "fallbackFonts": [] });
    c.replied(
        PROJECT,
        Then::Open {
            generation: generation.expect("open posted"),
        },
        Ok(info),
        1_010.0,
    );
    let _ = c.take_effects();
    c.editor_messages(
        PROJECT,
        &[json!({ "method": "event.ready", "params": "{}", "mountSeq": 4 })],
        1_020.0,
    );
    finish_mount(s);
}

/// The editor's mount after its `event.ready`: describe, read and open the document.
fn finish_mount(s: &mut State) {
    let describe = to_editor(s)
        .into_iter()
        .find(|(m, ..)| m == "host.describe")
        .expect("describe")
        .1;
    let c = &mut s.canvases;
    c.editor_messages(PROJECT, &[json!({ "id": describe, "ok": true, "result": r#"{"tag":"termul-v0.6.0"}"#, "mountSeq": 4 })], 1_030.0);
    let _ = c.take_effects();
    c.replied(
        PROJECT,
        Then::ReadDocument { mount_seq: 4 },
        Ok(json!({ "bytes": "UEsDBA==" })),
        1_040.0,
    );
    let open = to_editor(s)
        .into_iter()
        .find(|(m, ..)| m == "host.openDocument")
        .expect("openDocument")
        .1;
    let c = &mut s.canvases;
    c.editor_messages(
        PROJECT,
        &[json!({ "id": open, "ok": true, "result": r#"{"contentVersion":1}"#, "mountSeq": 4 })],
        1_050.0,
    );
    let _ = c.take_effects();
    let loaded = json!({ "dirty": false, "contentVersion": "1", "savedVersion": "1", "saveError": null, "conflict": null });
    c.replied(
        PROJECT,
        Then::DocumentLoaded { mount_seq: 4 },
        Ok(loaded),
        1_060.0,
    );
    let _ = c.take_effects();
    assert!(matches!(
        s.canvases.session(PROJECT).map(|x| &x.phase),
        Some(Phase::Ready { .. })
    ));
}

/// A chat of project `p-a` with an `@` typed in its composer.
fn chat(canvas: bool) -> (State, Host) {
    let mut s = crate::tests::loaded();
    s.install_new_chat("chat-1", "agent-1");
    s.composer.launched.insert(
        "chat-1".into(),
        Launched {
            project_id: PROJECT.into(),
            cwd: "/w/alpha".into(),
        },
    );
    if canvas {
        open_canvas(&mut s);
    }
    let host = Host::Chat("chat-1".into());
    s.draft_mut(&host).edit.insert("tweak @");
    (s, host)
}

fn labels(s: &State, host: &Host) -> Vec<String> {
    s.menu_view(host)
        .map(|m| {
            m.sections
                .iter()
                .flat_map(|x| x.items.iter().map(|i| i.label.clone()))
                .collect()
        })
        .unwrap_or_default()
}

fn pick(s: &mut State, host: &Host, label: &str) {
    let item = s
        .menu_view(host)
        .and_then(|m| {
            m.sections
                .iter()
                .flat_map(|x| x.items.clone())
                .find(|i| i.label == label)
        })
        .expect(label);
    let mut tx = rune::Tx::default();
    s.composer_pick(host, &item, &mut tx);
}

fn prompts(s: &State) -> Vec<Value> {
    s.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call {
                kind: WsRequestType::SendPrompt,
                payload,
                ..
            } => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

fn texts(prompt: &Value) -> Vec<String> {
    prompt["content"]
        .as_array()
        .expect("blocks")
        .iter()
        .filter_map(|b| b["text"].as_str().map(str::to_owned))
        .collect()
}

#[test]
fn the_canvas_panel_lists_the_selection_and_page_layers_and_picks_a_pill() {
    let (closed, closed_host) = chat(false);
    assert!(
        !labels(&closed, &closed_host).contains(&"Canvas".to_owned()),
        "no canvas open: no Canvas category"
    );
    let (mut s, host) = chat(true);
    assert_eq!(
        labels(&s, &host).last().map(String::as_str),
        Some("Canvas"),
        "{:?}",
        labels(&s, &host)
    );
    pick(&mut s, &host, "Canvas");
    assert_eq!(
        s.menu_view(&host).and_then(|m| m.title),
        Some("Canvas".to_owned())
    );
    assert_eq!(
        s.menu_view(&host).map(|m| m.sections[0].notice.clone()),
        Some(Some("Loading…".to_owned()))
    );
    let calls = to_editor(&mut s);
    let (method, inspect, params) = calls.first().cloned().expect("a read");
    assert_eq!(
        (method.as_str(), params.as_str()),
        (
            "document.inspect",
            r#"{"depth":1,"fields":["name","type","width","height"]}"#
        )
    );
    reply(&mut s, inspect, DOCUMENT);
    let lookup = to_editor(&mut s);
    assert_eq!(
        lookup.len(),
        1,
        "only the nested selected layer is looked up: {lookup:?}"
    );
    assert_eq!(
        lookup[0].2,
        r#"{"id":12,"depth":0,"fields":["name","type","width","height"]}"#
    );
    reply(
        &mut s,
        lookup[0].1,
        r#"{"id":12,"name":"Button","type":"INSTANCE","width":64,"height":24}"#,
    );
    assert_eq!(
        labels(&s, &host),
        [
            "ds4a / Foundation +1",
            "ds4a / Foundation",
            "ds4a / Components"
        ]
    );
    let headings: Vec<Option<String>> = s
        .menu_view(&host)
        .expect("menu")
        .sections
        .iter()
        .map(|x| x.heading.clone())
        .collect();
    assert_eq!(
        headings,
        [Some("Selection".to_owned()), Some("ds4a".to_owned())]
    );
    pick(&mut s, &host, "ds4a / Components");
    let doc = ui::composer::field::doc_of(&s.draft(&host).expect("draft").edit);
    assert!(
        doc.pills().any(|p| *p
            == Pill::Canvas {
                label: "ds4a / Components".into(),
                ids: vec!["20".into()]
            }),
        "{doc:?}"
    );
}

#[test]
fn a_failed_read_says_so_in_the_panel() {
    let (mut s, host) = chat(true);
    pick(&mut s, &host, "Canvas");
    let inspect = to_editor(&mut s)[0].1;
    fail(&mut s, inspect, "ENGINE_ERROR");
    assert_eq!(
        s.menu_view(&host).map(|m| m.sections[0].notice.clone()),
        Some(Some("Couldn't read the canvas".to_owned()))
    );
}

fn with_pill(s: &mut State, host: &Host, ids: &[&str]) {
    let draft = s.draft_mut(host);
    let t = trigger(&draft.edit).expect("mention");
    put_pill(
        &mut draft.edit,
        t.range,
        &Pill::Canvas {
            label: "Foundation".into(),
            ids: ids.iter().map(|id| (*id).to_owned()).collect(),
        },
    );
    draft.edit.insert("darker");
}

#[test]
fn a_send_reads_the_mentioned_layers_and_carries_their_summary() {
    let (mut s, host) = chat(true);
    with_pill(&mut s, &host, &[BIG_ID]);
    s.composer_send(&host);
    assert!(prompts(&s).is_empty(), "Send waits for the layer");
    let calls = to_editor(&mut s);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "node.get");
    assert!(
        calls[0]
            .2
            .starts_with(&format!(r#"{{"id":{BIG_ID},"depth":2,"#)),
        "{}",
        calls[0].2
    );
    reply(
        &mut s,
        calls[0].1,
        &format!(
            r#"{{"id":{BIG_ID},"name":"ds4a / Foundation","type":"FRAME","width":265,"height":700,"absoluteBounds":{{"x":920,"y":248}}}}"#
        ),
    );
    let sent = prompts(&s);
    assert_eq!(sent.len(), 1, "the send goes once the layer is read");
    let blocks = texts(&sent[0]);
    assert_eq!(
        blocks[0],
        format!("tweak (canvas: Foundation [troupe-canvas:{BIG_ID}]) darker")
    );
    assert!(
        blocks[1].starts_with(&format!(
            "<troupe-canvas ids=\"{BIG_ID}\" label=\"Foundation\">\n"
        )),
        "{:?}",
        blocks[1]
    );
    assert!(
        blocks[1].contains(&format!(
            "- FRAME \"ds4a / Foundation\" (id {BIG_ID}) · 265×700 at 920,248"
        )),
        "{:?}",
        blocks[1]
    );
    assert_eq!(
        s.draft(&host).map(|d| d.edit.text.as_str()),
        Some(""),
        "the draft clears"
    );
}

#[test]
fn a_missing_layer_or_a_closed_canvas_is_named_on_the_wire() {
    let (mut s, host) = chat(true);
    with_pill(&mut s, &host, &["999"]);
    s.composer_send(&host);
    let call = to_editor(&mut s)[0].1;
    fail(&mut s, call, "ENGINE_ERROR");
    let sent = prompts(&s);
    assert_eq!(
        texts(&sent[0]),
        [
            "tweak (canvas: Foundation, details unavailable: layer not found [troupe-canvas:999]) darker"
        ]
    );

    let (mut s, host) = chat(false);
    with_pill(&mut s, &host, &["7"]);
    s.composer_send(&host);
    let sent = prompts(&s);
    assert_eq!(sent.len(), 1, "no canvas open: the send goes at once");
    assert_eq!(
        texts(&sent[0]),
        [
            "tweak (canvas: Foundation, details unavailable: the canvas is not open [troupe-canvas:7]) darker"
        ]
    );
}

/// Closes the project's canvas: the host's unmount and its reply.
fn close_canvas(s: &mut State) {
    s.canvases.unmount(PROJECT, true);
    let _ = s.canvases.take_effects();
    s.canvases.replied(
        PROJECT,
        Then::Close {
            mount_seq: 4,
            discard: true,
        },
        Ok(json!({})),
        3_000.0,
    );
    let _ = s.canvases.take_effects();
    assert!(!s.canvases.is_ready(PROJECT), "the canvas is closed");
}

fn notice(s: &State, host: &Host) -> Option<String> {
    s.menu_view(host)
        .and_then(|m| m.sections.first().and_then(|x| x.notice.clone()))
}

/// The panel read again before its first read came back: the older reply is dropped, so it
/// never replaces the newer page.
#[test]
fn a_reply_for_a_superseded_listing_is_dropped() {
    let (mut s, host) = chat(true);
    pick(&mut s, &host, "Canvas");
    let first = to_editor(&mut s)[0].1;
    s.read_canvas_listing(&host);
    let second = to_editor(&mut s)[0].1;
    reply(
        &mut s,
        second,
        r#"{"currentPage":1,"selection":[],"pages":[{"id":1,"name":"p","children":[{"id":30,"name":"Newer","type":"FRAME","width":1,"height":1}]}]}"#,
    );
    assert_eq!(labels(&s, &host), ["Newer"]);
    reply(&mut s, first, DOCUMENT);
    assert_eq!(
        labels(&s, &host),
        ["Newer"],
        "the superseded read changes nothing"
    );
    assert!(to_editor(&mut s).is_empty(), "and looks nothing up");
}

/// The canvas closed while its panel is open: the panel says the read failed instead of
/// loading for ever.
#[test]
fn a_canvas_closed_under_its_open_panel_is_not_loading() {
    let (mut s, host) = chat(true);
    pick(&mut s, &host, "Canvas");
    assert_eq!(notice(&s, &host).as_deref(), Some("Loading…"));
    close_canvas(&mut s);
    assert_eq!(
        notice(&s, &host).as_deref(),
        Some("Couldn't read the canvas")
    );
}

/// The inspect came back after the canvas closed, with a selected layer to look up: the
/// listing fails at once, so no deadline is left expired with nothing to answer it.
#[test]
fn a_listing_whose_lookups_cannot_start_fails() {
    let (mut s, host) = chat(true);
    pick(&mut s, &host, "Canvas");
    let inspect = to_editor(&mut s)[0].1;
    s.canvases.editor_messages(
        PROJECT,
        &[json!({ "id": inspect, "ok": true, "result": DOCUMENT, "mountSeq": 4 })],
        2_000.0,
    );
    close_canvas(&mut s);
    s.drain_canvas_mentions(crate::editor_host::epoch_ms());
    assert_eq!(s.canvas_mention_due(), None, "nothing waits");
    s.read_canvas_listing(&host);
    assert_eq!(
        notice(&s, &host).as_deref(),
        Some("Couldn't read the canvas")
    );
}

/// The draft changed while the layer was read: nothing goes, and the read is not kept for a
/// later Send of the same text, which reads the canvas again.
#[test]
fn a_draft_changed_during_the_read_drops_it() {
    let (mut s, host) = chat(true);
    with_pill(&mut s, &host, &["20"]);
    s.composer_send(&host);
    let call = to_editor(&mut s)[0].1;
    let before = s.draft(&host).expect("draft").edit.clone();
    s.draft_mut(&host).edit.insert("!");
    reply(
        &mut s,
        call,
        r#"{"id":20,"name":"Old","type":"FRAME","width":1,"height":1}"#,
    );
    assert!(prompts(&s).is_empty(), "the edited draft is not sent");
    s.draft_mut(&host).edit = before;
    s.composer_send(&host);
    assert_eq!(
        to_editor(&mut s).len(),
        1,
        "the same text reads the canvas again"
    );
    assert!(prompts(&s).is_empty());
}

/// A file attached while the layer was read: no Send goes by itself; another Send takes it.
#[test]
fn an_attachment_added_during_the_read_stops_the_resume() {
    let (mut s, host) = chat(true);
    with_pill(&mut s, &host, &["20"]);
    s.composer_send(&host);
    let call = to_editor(&mut s)[0].1;
    s.attach_files(
        &host,
        vec![crate::composer_attach::ReadFile {
            name: "a.md".into(),
            mime: None,
            size: 2,
            bytes: b"hi".to_vec(),
        }],
    );
    let attached = s.draft(&host).map_or(0, |d| d.attachments.len());
    reply(
        &mut s,
        call,
        r#"{"id":20,"name":"Old","type":"FRAME","width":1,"height":1}"#,
    );
    assert!(prompts(&s).is_empty(), "nothing goes without another Send");
    assert_eq!(
        s.draft(&host).map(|d| d.attachments.len()),
        Some(attached),
        "the draft keeps it"
    );
}

/// Retry reads the mentioned layers again, as `retryWireBlocks` does, and sends their outline.
#[test]
fn retry_reads_the_mentioned_layers_again() {
    let (mut s, _) = chat(true);
    let pill = Pill::Canvas {
        label: "Foundation".into(),
        ids: vec!["20".into()],
    }
    .token();
    let message = serde_json::from_value(json!({
        "id": "turn:t0", "role": "user", "blocks": [{ "type": "text", "text": format!("tweak {pill}") }], "streaming": false, "timestamp": 1.0
    }))
    .expect("a message");
    s.chat
        .acp
        .messages
        .entry("chat-1".into())
        .or_default()
        .push(message);
    assert!(s.can_offer_retry("chat-1"));
    s.retry_last_turn("chat-1");
    assert!(prompts(&s).is_empty(), "Retry waits for the layer");
    let call = to_editor(&mut s);
    assert_eq!(call.len(), 1);
    reply(
        &mut s,
        call[0].1,
        r#"{"id":20,"name":"ds4a / Components","type":"SECTION","width":80,"height":400}"#,
    );
    let sent = prompts(&s);
    assert_eq!(sent.len(), 1, "Retry goes once the layer is read");
    let blocks = texts(&sent[0]);
    assert_eq!(
        blocks[0], "tweak (canvas: Foundation [troupe-canvas:20])",
        "an open canvas is not called closed"
    );
    assert!(
        blocks
            .iter()
            .any(|b| b.starts_with("<troupe-canvas ids=\"20\"")),
        "{blocks:?}"
    );
}

/// An earlier read (a mentioned chat's) that comes back and runs Send again by itself is not
/// the user's Send: it does not make the canvas read take attachments added since.
#[test]
fn an_automatic_resume_keeps_the_attachments_of_the_users_send() {
    let (mut s, host) = chat(true);
    with_pill(&mut s, &host, &["20"]);
    s.composer_send(&host);
    let call = to_editor(&mut s)[0].1;
    s.attach_files(
        &host,
        vec![crate::composer_attach::ReadFile {
            name: "a.md".into(),
            mime: None,
            size: 2,
            bytes: b"hi".to_vec(),
        }],
    );
    s.resume_send(&host);
    reply(
        &mut s,
        call,
        r#"{"id":20,"name":"Old","type":"FRAME","width":1,"height":1}"#,
    );
    assert!(
        prompts(&s).is_empty(),
        "the attachment the user never sent with does not go"
    );
}

/// A stopped chat's Retry that waits for its layers does not restart a chat the user resumed
/// meanwhile (from the stopped dock): the read's reply is dropped.
#[test]
fn a_stopped_retry_is_dropped_when_the_chat_was_resumed_meanwhile() {
    for resumed in [false, true] {
        let (mut s, _) = chat(true);
        let pill = Pill::Canvas {
            label: "Foundation".into(),
            ids: vec!["20".into()],
        }
        .token();
        let message = serde_json::from_value(json!({
            "id": "turn:t0", "role": "user", "blocks": [{ "type": "text", "text": format!("tweak {pill}") }], "streaming": false, "timestamp": 1.0
        }))
        .expect("a message");
        s.chat
            .acp
            .messages
            .entry("chat-1".into())
            .or_default()
            .push(message);
        let session = s.chat.acp.sessions.get_mut("chat-1").expect("the chat");
        session.status = model::acp::types::SessionStatus::Error;
        session.last_error = Some(Some("the agent crashed".into()));
        assert!(s.can_retry_stopped("chat-1"));
        s.retry_stopped("chat-1");
        let call = to_editor(&mut s);
        assert_eq!(call.len(), 1, "the Retry reads the layer first");
        if resumed {
            s.chat
                .acp
                .sessions
                .get_mut("chat-1")
                .expect("the chat")
                .status = model::acp::types::SessionStatus::Active;
        }
        let before = s.sync.sent.len();
        reply(
            &mut s,
            call[0].1,
            r#"{"id":20,"name":"ds4a / Components","type":"SECTION","width":80,"height":400}"#,
        );
        assert_eq!(
            s.sync.sent.len() == before,
            resumed,
            "a resumed chat is not restarted; a stopped one is ({resumed})"
        );
    }
}

fn file(name: &str) -> ui::composer::Attachment {
    ui::composer::Attachment::FileRef {
        id: format!("/w/{name}"),
        name: name.into(),
        mime_type: "text/plain".into(),
        path: format!("/w/{name}"),
        preview_url: None,
        app_owned_temp: false,
    }
}

/// Adds a mention of `chat-2`, whose transcript a Send reads first.
fn with_chat_mention(s: &mut State, host: &Host) {
    let draft = s.draft_mut(host);
    draft.edit.insert(" see @");
    let t = trigger(&draft.edit).expect("mention");
    put_pill(
        &mut draft.edit,
        t.range,
        &Pill::Conversation {
            title: "Build fix".into(),
            session_id: "chat-2".into(),
        },
    );
}

fn transcript_reads(s: &State) -> Vec<u64> {
    s.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call {
                call,
                kind: WsRequestType::GetSessionPayloadTail,
                ..
            } => Some(*call),
            _ => None,
        })
        .collect()
}

fn transcript() -> Value {
    json!({ "messages": [{ "id": "u", "role": "user", "blocks": [{ "type": "text", "text": "Fix the build" }], "streaming": false, "timestamp": 1.0, "seq": 1 }], "toolCalls": [] })
}

const LAYER: &str =
    r#"{"id":20,"name":"ds4a / Components","type":"SECTION","width":80,"height":400}"#;

/// Each explicit Send supersedes the earlier ones across both reads: a transcript read the
/// first Send started does not resume, and starts no canvas read, once a later Send is under
/// way, even if the draft looks like the first Send again by then.
#[test]
fn an_older_sends_transcript_read_does_not_resume_a_newer_send() {
    let (mut s, host) = chat(false);
    with_pill(&mut s, &host, &["20"]);
    with_chat_mention(&mut s, &host);
    s.draft_mut(&host).attachments = vec![file("a.txt")];
    s.composer_send(&host);
    let tail = *transcript_reads(&s)
        .first()
        .expect("the first Send reads the mentioned chat");
    open_canvas(&mut s);
    s.draft_mut(&host).attachments = vec![file("b.txt")];
    s.composer_send(&host);
    let layer = to_editor(&mut s);
    assert_eq!(layer.len(), 1, "the second Send reads the now-open canvas");
    s.draft_mut(&host).attachments = vec![file("a.txt")];
    reply(&mut s, layer[0].1, LAYER);
    s.apply(client::ws::Output::Reply {
        call: tail,
        result: Ok(Some(transcript())),
    });
    assert!(
        to_editor(&mut s).is_empty(),
        "the first Send's reply starts no canvas read"
    );
    assert!(prompts(&s).is_empty(), "nothing is sent without a new Send");
}

/// A Send dropped while its mentioned chat is read (the draft changed) takes the canvas
/// result it kept with it: a later Send reads the canvas again.
#[test]
fn a_dropped_send_discards_its_canvas_result() {
    let (mut s, host) = chat(true);
    with_pill(&mut s, &host, &["20"]);
    with_chat_mention(&mut s, &host);
    s.composer_send(&host);
    let layer = to_editor(&mut s);
    reply(&mut s, layer[0].1, LAYER);
    let tail = *transcript_reads(&s)
        .first()
        .expect("then the mentioned chat is read");
    let sent = s.draft(&host).expect("draft").edit.clone();
    s.draft_mut(&host).edit.insert("!");
    s.apply(client::ws::Output::Reply {
        call: tail,
        result: Ok(Some(transcript())),
    });
    s.draft_mut(&host).edit = sent;
    s.composer_send(&host);
    assert_eq!(
        to_editor(&mut s).len(),
        1,
        "a later Send reads the current canvas"
    );
}

/// A launcher dismissed while its Send waits for the canvas does not send when it opens
/// again before the read comes back; one that stays open does.
#[test]
fn a_reopened_launcher_does_not_run_the_send_it_left_waiting() {
    for reopened in [false, true] {
        let mut s = crate::tests::showing_alpha();
        // The shown project's tree and chats read back: alpha is on screen.
        s.apply(client::ws::Output::Reply {
            call: 7,
            result: Ok(None),
        });
        s.apply(client::ws::Output::Reply {
            call: 8,
            result: Ok(None),
        });
        open_canvas(&mut s);
        s.composer.picked_read = true;
        let host = Host::Launcher(PROJECT.into());
        s.draft_mut(&host).edit.insert("tweak @");
        with_pill(&mut s, &host, &["20"]);
        s.composer.attach.shown.borrow_mut().push(host.clone());
        s.composer_send(&host);
        let layer = to_editor(&mut s);
        assert_eq!(layer.len(), 1, "the launcher's Send reads the layer first");
        if reopened {
            s.composer.attach.shown.borrow_mut().clear();
            s.drop_unshown_launcher_reads();
            s.composer.attach.shown.borrow_mut().push(host.clone());
        }
        s.drop_unshown_launcher_reads();
        reply(&mut s, layer[0].1, LAYER);
        let started = s
            .toasts
            .visible()
            .iter()
            .any(|t| t.title == "No agent to start");
        assert_eq!(
            started, !reopened,
            "only the launcher that stayed open resumes its Send ({reopened})"
        );
    }
}

/// A layer read the editor never answers gives up after its timeout, and the editor call goes
/// with it: retries leave no waiters behind.
#[test]
fn a_timed_out_read_releases_its_editor_call() {
    let (mut s, host) = chat(true);
    with_pill(&mut s, &host, &["20"]);
    s.composer_send(&host);
    assert_eq!(to_editor(&mut s).len(), 1);
    assert_eq!(s.canvases.local_calls_waiting(), 1);
    s.drain_canvas_mentions(crate::editor_host::epoch_ms() + 15_001.0);
    assert_eq!(
        s.canvases.local_calls_waiting(),
        0,
        "the timed-out call is released"
    );
    assert_eq!(
        prompts(&s).len(),
        1,
        "the send goes with the layer named as unreadable"
    );
}

/// The editor reloads while the Canvas panel is open: the panel does not keep the old
/// editor's listing, it reads the reloaded one.
#[test]
fn an_open_canvas_panel_reads_the_editor_again_after_a_reload() {
    let (mut s, host) = chat(true);
    pick(&mut s, &host, "Canvas");
    let inspect = to_editor(&mut s)[0].1;
    reply(
        &mut s,
        inspect,
        r#"{"currentPage":1,"selection":[],"pages":[{"id":1,"name":"ds4a","children":[{"id":20,"name":"Old","type":"FRAME","width":1,"height":1}]}]}"#,
    );
    assert_eq!(labels(&s, &host), ["Old"]);
    s.canvases.editor_messages(
        PROJECT,
        &[json!({ "method": "event.ready", "params": "{}", "mountSeq": 4 })],
        3_000.0,
    );
    s.drain_canvas_mentions(crate::editor_host::epoch_ms());
    assert!(!s.canvases.is_ready(PROJECT), "the editor is reloading");
    finish_mount(&mut s);
    s.drain_canvas_mentions(crate::editor_host::epoch_ms());
    let again = to_editor(&mut s);
    assert!(
        again.iter().any(|(m, ..)| m == "document.inspect"),
        "the panel reads the reloaded editor: {again:?}"
    );
    assert_eq!(
        s.menu_view(&host).map(|m| m.sections[0].notice.clone()),
        Some(Some("Loading…".to_owned())),
        "not the old listing"
    );
}

/// A second Send of the same draft while the mentioned chat is still read does not reuse the
/// canvas result the first Send finished: it reads the canvas as it is now.
#[test]
fn a_second_send_reads_the_canvas_again() {
    let (mut s, host) = chat(true);
    with_pill(&mut s, &host, &["20"]);
    with_chat_mention(&mut s, &host);
    s.composer_send(&host);
    let layer = to_editor(&mut s);
    reply(&mut s, layer[0].1, LAYER);
    assert!(
        !transcript_reads(&s).is_empty(),
        "the first Send waits for the mentioned chat"
    );
    s.composer_send(&host);
    assert_eq!(
        to_editor(&mut s).len(),
        1,
        "the second Send reads the layer again"
    );
}

/// The launcher is dismissed and opened again within one frame, before any tick sees it
/// hidden: the Send it left waiting still never runs.
#[test]
fn a_launcher_dismissed_and_reopened_in_one_frame_does_not_send() {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply {
        call: 7,
        result: Ok(None),
    });
    s.apply(client::ws::Output::Reply {
        call: 8,
        result: Ok(None),
    });
    open_canvas(&mut s);
    s.composer.picked_read = true;
    s.workspace.step(model::workspace::Event::AddAgentChatTab(
        "chat-1".into(),
        None,
    ));
    s.open_new_chat(Some(PROJECT), None, "test");
    assert!(
        s.workspace.launcher_pane().is_some(),
        "the launcher is open"
    );
    let host = Host::Launcher(PROJECT.into());
    s.draft_mut(&host).edit.insert("tweak @");
    with_pill(&mut s, &host, &["20"]);
    s.composer.attach.shown.borrow_mut().push(host.clone());
    s.composer_send(&host);
    let layer = to_editor(&mut s);
    assert_eq!(layer.len(), 1, "the launcher's Send reads the layer first");
    assert!(s.close_launcher_overlay(), "Escape dismisses the launcher");
    s.open_new_chat(Some(PROJECT), None, "test");
    s.drop_unshown_launcher_reads();
    reply(&mut s, layer[0].1, LAYER);
    assert!(
        !s.toasts
            .visible()
            .iter()
            .any(|t| t.title == "No agent to start"),
        "the dismissed launcher's Send does not run"
    );
}

/// Typing in the Canvas panel filters the editor's layers only: it starts no project file
/// search.
#[test]
fn the_canvas_panel_starts_no_file_search() {
    let (mut s, host) = chat(true);
    pick(&mut s, &host, "Canvas");
    s.draft_mut(&host).edit.insert("her");
    assert_eq!(s.mention_search_scope(&host), None);
}

/// A chat whose last turn mentions layer 20, so Retry reads it first.
fn with_canvas_turn(s: &mut State, id: &str) {
    let pill = Pill::Canvas {
        label: "Foundation".into(),
        ids: vec!["20".into()],
    }
    .token();
    let message = serde_json::from_value(json!({
        "id": id, "role": "user", "blocks": [{ "type": "text", "text": format!("tweak {pill}") }], "streaming": false, "timestamp": 1.0
    }))
    .expect("a message");
    s.chat
        .acp
        .messages
        .entry("chat-1".into())
        .or_default()
        .push(message);
}

/// Retry is bound to the turn it was pressed on: a later turn with the same text is not it,
/// so the read's reply starts nothing.
#[test]
fn a_retry_read_is_bound_to_its_turn() {
    let (mut s, _) = chat(true);
    with_canvas_turn(&mut s, "turn:t0");
    s.retry_last_turn("chat-1");
    let layer = to_editor(&mut s);
    assert_eq!(layer.len(), 1, "Retry reads the layer first");
    with_canvas_turn(&mut s, "turn:t1");
    reply(&mut s, layer[0].1, LAYER);
    assert!(prompts(&s).is_empty(), "nothing is sent for the newer turn");
    assert!(to_editor(&mut s).is_empty(), "and no read starts for it");
}

/// The launcher's agent changes while its Send waits for the canvas: the Send does not go
/// with the agent picked after it.
#[test]
fn a_launcher_send_keeps_the_agent_it_was_pressed_with() {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply {
        call: 7,
        result: Ok(None),
    });
    s.apply(client::ws::Output::Reply {
        call: 8,
        result: Ok(None),
    });
    open_canvas(&mut s);
    s.composer.picked_read = true;
    let host = Host::Launcher(PROJECT.into());
    s.draft_mut(&host).edit.insert("tweak @");
    with_pill(&mut s, &host, &["20"]);
    s.composer.attach.shown.borrow_mut().push(host.clone());
    s.composer_send(&host);
    let layer = to_editor(&mut s);
    assert_eq!(layer.len(), 1);
    s.composer.picked = Some("another-agent".into());
    reply(&mut s, layer[0].1, LAYER);
    assert!(
        !s.toasts
            .visible()
            .iter()
            .any(|t| t.title == "No agent to start"),
        "no launch with the later pick"
    );
}

/// A closed Canvas panel drops its listing: an editor reload reads nothing for it.
#[test]
fn a_closed_canvas_panel_is_not_read_again_on_reload() {
    let (mut s, host) = chat(true);
    pick(&mut s, &host, "Canvas");
    let inspect = to_editor(&mut s)[0].1;
    reply(&mut s, inspect, DOCUMENT);
    let _ = to_editor(&mut s);
    s.draft_mut(&host).panel = ui::composer::menu::Panel::Root;
    s.canvases.editor_messages(
        PROJECT,
        &[json!({ "method": "event.ready", "params": "{}", "mountSeq": 4 })],
        3_000.0,
    );
    s.drain_canvas_mentions(crate::editor_host::epoch_ms());
    finish_mount(&mut s);
    s.drain_canvas_mentions(crate::editor_host::epoch_ms());
    assert!(
        !to_editor(&mut s)
            .iter()
            .any(|(m, ..)| m == "document.inspect"),
        "no read for the closed panel"
    );
}

/// Reading the panel again replaces the listing's unanswered calls instead of leaving them
/// waiting in the editor.
#[test]
fn a_replaced_listing_releases_its_calls() {
    let (mut s, host) = chat(true);
    pick(&mut s, &host, "Canvas");
    assert_eq!(
        s.canvases.local_calls_waiting(),
        1,
        "the first inspect waits"
    );
    s.read_canvas_listing(&host);
    assert_eq!(
        s.canvases.local_calls_waiting(),
        1,
        "only the new inspect waits"
    );
}

/// A new explicit Send while a two-layer read is half answered reads both layers again: the
/// answered one may have changed since.
#[test]
fn a_new_send_does_not_reuse_a_half_answered_read() {
    let (mut s, host) = chat(true);
    with_pill(&mut s, &host, &["20", "12"]);
    s.composer_send(&host);
    let calls = to_editor(&mut s);
    assert_eq!(calls.len(), 2);
    reply(&mut s, calls[0].1, LAYER);
    s.composer_send(&host);
    assert_eq!(to_editor(&mut s).len(), 2, "both layers are read again");
    assert_eq!(
        s.canvases.local_calls_waiting(),
        2,
        "the old read's unanswered call is released"
    );
}

/// A live Retry left waiting when the chat stopped is dropped by the stopped Retry that sends
/// the same turn, so its late reply cannot send it twice.
#[test]
fn a_stopped_retry_drops_the_live_retry_left_waiting() {
    let (mut s, _) = chat(true);
    with_canvas_turn(&mut s, "turn:t0");
    s.retry_last_turn("chat-1");
    let live = to_editor(&mut s);
    assert_eq!(live.len(), 1);
    let session = s.chat.acp.sessions.get_mut("chat-1").expect("the chat");
    session.status = model::acp::types::SessionStatus::Error;
    session.last_error = Some(Some("the agent crashed".into()));
    s.retry_stopped("chat-1");
    let stopped = to_editor(&mut s);
    reply(&mut s, stopped[0].1, LAYER);
    assert_eq!(
        s.canvases.local_calls_waiting(),
        0,
        "the live Retry's read is dropped with its call"
    );
    // The restarted chat is idle again when the live Retry's reply lands.
    let session = s.chat.acp.sessions.get_mut("chat-1").expect("the chat");
    session.status = model::acp::types::SessionStatus::Active;
    session.last_error = None;
    let sent = s.sync.sent.len();
    reply(&mut s, live[0].1, LAYER);
    assert_eq!(
        s.sync.sent.len(),
        sent,
        "the live Retry's late reply sends nothing"
    );
    assert!(to_editor(&mut s).is_empty());
}

/// A project launcher, on screen in a runtime of `size`, whose Send waits for layer 20: the
/// runtime and the editor call's id.
fn launcher_waiting(size: (f32, f32)) -> (rune::Runtime<State>, u64) {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply {
        call: 7,
        result: Ok(None),
    });
    s.apply(client::ws::Output::Reply {
        call: 8,
        result: Ok(None),
    });
    open_canvas(&mut s);
    s.composer.picked_read = true;
    s.workspace.step(model::workspace::Event::AddAgentChatTab(
        "chat-1".into(),
        None,
    ));
    s.open_new_chat(Some(PROJECT), None, "test");
    let host = Host::Launcher(PROJECT.into());
    s.draft_mut(&host).edit.insert("tweak @");
    with_pill(&mut s, &host, &["20"]);
    let mut rt = crate::tests::runtime_with(s, size);
    rt.frame(0.0);
    assert!(
        rt.state.composer.attach.shown.borrow().contains(&host),
        "the launcher is drawn"
    );
    rt.state.composer_send(&host);
    let layer = to_editor(&mut rt.state);
    assert_eq!(layer.len(), 1, "the launcher's Send reads the layer first");
    (rt, layer[0].1)
}

fn reopen_and_answer(rt: &mut rune::Runtime<State>, call: u64) {
    rt.update_if(|s, _| {
        s.open_new_chat(Some(PROJECT), None, "test");
        true
    });
    assert!(
        rt.state.workspace.launcher_pane().is_some(),
        "the launcher is open again"
    );
    reply(&mut rt.state, call, LAYER);
    assert!(
        !rt.state
            .toasts
            .visible()
            .iter()
            .any(|t| t.title == "No agent to start"),
        "the dismissed launcher's Send does not run"
    );
}

/// Escape (the app's key handler) dismisses the launcher and the launcher opens again within the
/// same runtime update, before any poll: the Send it left waiting still does not run.
#[test]
fn escape_and_reopen_before_a_poll_drop_the_launchers_send() {
    let (mut rt, call) = launcher_waiting((1280.0, 800.0));
    rt.update_if(|s, tx| {
        let escape = rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        };
        assert!(crate::keys::on_key(s, &escape, tx), "Escape is handled");
        assert!(
            s.workspace.launcher_pane().is_none(),
            "Escape closed the launcher"
        );
        s.open_new_chat(Some(PROJECT), None, "test");
        true
    });
    assert!(
        rt.state.workspace.launcher_pane().is_some(),
        "the launcher is open again"
    );
    reply(&mut rt.state, call, LAYER);
    assert!(
        !rt.state
            .toasts
            .visible()
            .iter()
            .any(|t| t.title == "No agent to start"),
        "the dismissed launcher's Send does not run"
    );
}

/// The phone launcher's close button drops its Send the same way.
#[test]
fn the_phone_close_button_drops_the_launchers_send() {
    let (mut rt, call) = launcher_waiting((390.0, 844.0));
    let pane = rt.state.workspace.tree().active_pane_id.clone();
    crate::tests::tap(&mut rt, &format!("agent-launcher-close-{pane}"));
    assert!(
        rt.state.workspace.launcher_pane().is_none(),
        "the close button closed the launcher"
    );
    reopen_and_answer(&mut rt, call);
}

/// The launcher's agent changes while its Send waits for a mentioned chat's transcript (the
/// canvas already answered): the Send does not launch with the later agent, nor read the
/// canvas again for it.
#[test]
fn a_launcher_send_waiting_on_a_transcript_keeps_its_agent() {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply {
        call: 7,
        result: Ok(None),
    });
    s.apply(client::ws::Output::Reply {
        call: 8,
        result: Ok(None),
    });
    open_canvas(&mut s);
    s.composer.picked_read = true;
    let host = Host::Launcher(PROJECT.into());
    s.draft_mut(&host).edit.insert("tweak @");
    with_pill(&mut s, &host, &["20"]);
    with_chat_mention(&mut s, &host);
    s.composer.attach.shown.borrow_mut().push(host.clone());
    s.composer_send(&host);
    let layer = to_editor(&mut s);
    reply(&mut s, layer[0].1, LAYER);
    let tail = *transcript_reads(&s)
        .first()
        .expect("then the mentioned chat is read");
    s.composer.picked = Some("another-agent".into());
    s.apply(client::ws::Output::Reply {
        call: tail,
        result: Ok(Some(transcript())),
    });
    assert!(
        to_editor(&mut s).is_empty(),
        "no canvas read for the later agent"
    );
    assert!(
        !s.toasts
            .visible()
            .iter()
            .any(|t| t.title == "No agent to start"),
        "no launch with the later agent"
    );
}

/// A Retry is bound to the blocks its turn showed when pressed: if that turn's blocks change
/// while the layer is read, the reply sends nothing.
#[test]
fn a_retry_read_is_bound_to_its_turns_blocks() {
    let (mut s, _) = chat(true);
    with_canvas_turn(&mut s, "turn:t0");
    s.retry_last_turn("chat-1");
    let layer = to_editor(&mut s);
    assert_eq!(layer.len(), 1);
    let turn = s
        .chat
        .acp
        .messages
        .get_mut("chat-1")
        .and_then(|m| m.last_mut())
        .expect("the turn");
    turn.blocks
        .push(json!({ "type": "resource_link", "uri": "file:///w/b.txt", "name": "b.txt" }));
    reply(&mut s, layer[0].1, LAYER);
    assert!(
        prompts(&s).is_empty(),
        "nothing is sent for the changed turn"
    );
}
