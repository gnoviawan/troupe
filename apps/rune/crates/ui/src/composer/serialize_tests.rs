use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sha1::{Digest, Sha1};

use super::{Attachment, ChatContexts, Doc, Part, Pill, compose, create_context};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..")
}

fn vectors() -> Value {
    let path = repo_root().join("tools/parity/vectors/out/composer/composer.json");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).expect("composer vectors")
}

fn str_of(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_owned()
}

/// A recorded document part (`DocPart` in `composer.ts`).
fn part(v: &Value) -> Part {
    let has = |k: &str| v.get(k).is_some();
    let pill = if has("text") {
        return Part::Text(str_of(v, "text"));
    } else if has("skill") {
        Pill::Skill {
            name: str_of(v, "skill"),
            path: str_of(v, "path"),
        }
    } else if has("command") {
        Pill::Command {
            name: str_of(v, "command"),
        }
    } else if has("file") {
        Pill::File {
            display: str_of(v, "file"),
            abs_path: str_of(v, "path"),
        }
    } else if has("context") {
        Pill::Context {
            text: str_of(v, "context"),
            language: v["language"].as_str().map(str::to_owned),
        }
    } else if has("conversation") {
        Pill::Conversation {
            title: str_of(v, "conversation"),
            session_id: str_of(v, "sessionId"),
        }
    } else {
        Pill::Tool { id: str_of(v, "tool") }
    };
    Part::Pill(pill)
}

fn doc(v: &Value) -> Doc {
    Doc {
        parts: v.as_array().into_iter().flatten().map(part).collect(),
    }
}

fn send_json(vector: &Value) -> Value {
    let skills: Vec<(String, String)> = vector["skills"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| (str_of(s, "name"), str_of(s, "path")))
        .collect();
    let chats: Option<ChatContexts> = vector
        .get("contexts")
        .map(|c| serde_json::from_value(c.clone()).unwrap());
    let attachments: Vec<Attachment> = vector
        .get("attachments")
        .map(|a| serde_json::from_value(a.clone()).expect("attachments"))
        .unwrap_or_default();
    match compose(&doc(&vector["doc"]), &skills, chats.as_ref(), &attachments) {
        Ok(Some(send)) => serde_json::to_value(send).unwrap(),
        Ok(None) => Value::Null,
        Err(e) => json!({ "error": e.to_string() }),
    }
}

/// A document's pills as its display string carries them: a skill token has no path and a
/// chat token holds its title on one line.
fn pills(doc: &Doc) -> Vec<Pill> {
    doc.parts
        .iter()
        .filter_map(|part| match part {
            Part::Pill(Pill::Skill { name, .. }) => Some(Pill::Skill {
                name: name.clone(),
                path: String::new(),
            }),
            Part::Pill(Pill::Conversation { title, session_id }) => {
                let title = super::conversation_title_text(title);
                Some(Pill::Conversation {
                    title: if title.is_empty() { "Untitled chat".into() } else { title },
                    session_id: session_id.clone(),
                })
            }
            Part::Pill(pill) => Some(pill.clone()),
            Part::Text(_) => None,
        })
        .collect()
}

#[test]
fn every_recorded_document_serializes_and_sends_as_the_web_client_does() {
    let vectors = vectors();
    let mut failures = Vec::new();
    let documents = vectors["documents"].as_array().expect("documents");
    for vector in documents {
        let name = str_of(vector, "name");
        let display = doc(&vector["doc"]).display_text();
        if display != vector["display"] {
            failures.push(format!(
                "{name}: display\n  want {:?}\n  got  {display:?}",
                vector["display"]
            ));
        }
        let parsed = super::parse_display(&display);
        if parsed.display_text() != display {
            failures.push(format!("{name}: the display string does not parse back to itself"));
        }
        if pills(&parsed) != pills(&doc(&vector["doc"])) {
            failures.push(format!("{name}: the display string parses to other pills"));
        }
        let copy = super::wire::copy_text(&display);
        if copy != vector["copy"] {
            failures.push(format!("{name}: copy\n  want {:?}\n  got  {copy:?}", vector["copy"]));
        }
        let preview = super::wire::queue_preview(&display);
        if preview != vector["queuePreview"] {
            failures.push(format!("{name}: queue preview\n  want {:?}\n  got  {preview:?}", vector["queuePreview"]));
        }
        let send = send_json(vector);
        if send != vector["send"] {
            failures.push(format!("{name}: send\n  want {}\n  got  {send}", vector["send"]));
        }
    }
    assert!(documents.len() >= 18, "only {} documents recorded", documents.len());
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn one_pill_of_each_type_sends_the_exact_prompt() {
    let doc = Doc {
        parts: vec![
            Part::Text("Use ".into()),
            Part::Pill(Pill::Skill {
                name: "parity-skill".into(),
                path: "/w/.claude/skills/parity-skill/SKILL.md".into(),
            }),
            Part::Text(" on ".into()),
            Part::Pill(Pill::File {
                display: "README.md".into(),
                abs_path: "/w/README.md".into(),
            }),
            Part::Text(" and ".into()),
            Part::Pill(Pill::Command { name: "review".into() }),
            Part::Text(" with ".into()),
            Part::Pill(Pill::Conversation {
                title: "Scripted chat".into(),
                session_id: "sess-1".into(),
            }),
            Part::Text(", ".into()),
            Part::Pill(Pill::Tool { id: "browser".into() }),
            Part::Text("\nabout ".into()),
            Part::Pill(Pill::Context {
                text: "line one\n\nline three".into(),
                language: None,
            }),
        ],
    };
    let Ok(Some(super::Send::Blocks { wire, .. })) = compose(&doc, &[], None, &[]) else {
        panic!("a pill send goes as blocks");
    };
    assert_eq!(
        wire[0]["text"],
        "# Agent Skills\n\nparity-skill: /w/.claude/skills/parity-skill/SKILL.md\n\n---\n\n\
         Context 1 (selected from the conversation):\n> line one\n>\n> line three\n\n\
         Use (parity-skill) on (README.md) and /review with \
         (conversation: Scripted chat, transcript unavailable [termul-chat:sess-1]), \
         (Use the browser tool from the troupe MCP server)\nabout [Context 1]"
    );
    assert_eq!(
        wire[1],
        json!({ "type": "resource_link", "uri": "file:///w/README.md", "name": "README.md", "mimeType": "text/markdown" })
    );
}

#[test]
fn selected_text_becomes_the_same_context() {
    for case in vectors()["contexts"].as_array().expect("contexts") {
        let got = create_context(case["raw"].as_str().unwrap(), case["language"].as_str());
        assert_eq!(serde_json::to_value(&got).unwrap(), case["context"], "{case}");
    }
}

#[test]
fn vectors_are_not_older_than_lib_composer() {
    let stale: Vec<String> = vectors()["sources"]
        .as_object()
        .expect("sources")
        .iter()
        .filter(|(path, recorded)| {
            let text = std::fs::read_to_string(repo_root().join(path))
                .unwrap()
                .replace("\r\n", "\n");
            let hash: String = Sha1::digest(text.as_bytes())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            hash != recorded.as_str().unwrap_or_default()
        })
        .map(|(path, _)| path.clone())
        .collect();
    assert!(
        stale.is_empty(),
        "TypeScript changed after the composer vectors were recorded; rerun \
         `RECORD_VECTORS=1 bun run test tools/parity/vectors` and port the change:\n{}",
        stale.join("\n")
    );
}

#[test]
fn a_retry_rebuilds_the_wire_from_a_sent_message_with_pills() {
    let doc = Doc {
        parts: vec![
            Part::Text("Read ".into()),
            Part::Pill(Pill::File {
                display: "README.md".into(),
                abs_path: "/w/README.md".into(),
            }),
            Part::Text(" then ".into()),
            Part::Pill(Pill::Skill { name: "tidy".into(), path: "/w/SKILL.md".into() }),
        ],
    };
    let image = json!({ "type": "image", "mimeType": "image/png", "data": "AA==" });
    let display = vec![json!({ "type": "text", "text": doc.display_text() }), image.clone()];
    // A crashed chat's retry has no skill paths at hand: the pill reads `(tidy)`.
    let wire = super::retry_wire_blocks(&display, &[]);
    assert_eq!(
        wire,
        vec![
            json!({ "type": "text", "text": "Read (README.md) then (tidy)" }),
            image,
            json!({ "type": "resource_link", "uri": "file:///w/README.md", "name": "README.md", "mimeType": "text/markdown" }),
        ]
    );
    // What the block says of its words goes along.
    let mut noted = display.clone();
    noted[0]["_meta"] = json!({ "by": "somebody" });
    let again = super::retry_wire_blocks(&noted, &[]);
    assert_eq!((&again[0]["text"], &again[0]["_meta"]), (&wire[0]["text"], &noted[0]["_meta"]));
    // A message without pills goes again as it was, its blocks in their order.
    let plain = vec![json!({ "type": "text", "text": "Describe this:" }), image_block(), json!({ "type": "text", "text": "Answer briefly." })];
    assert_eq!(super::retry_wire_blocks(&plain, &[]), plain);
}

#[test]
fn a_live_retry_frames_its_skill_pills_from_the_agents_skills() {
    let doc = Doc {
        parts: vec![Part::Text("Please ".into()), Part::Pill(Pill::Skill { name: "tidy".into(), path: "/w/SKILL.md".into() })],
    };
    let display = vec![json!({ "type": "text", "text": doc.display_text() })];
    let skills = vec![("other".to_owned(), "/w/OTHER.md".to_owned()), ("tidy".to_owned(), "/w/SKILL.md".to_owned())];
    let framed = super::retry_skills(&display, &skills).expect("the skill resolves");
    assert_eq!(framed, vec![("tidy".to_owned(), "/w/SKILL.md".to_owned())]);
    let wire = super::retry_wire_blocks(&display, &framed);
    // The wire is the one a fresh send of the same draft builds.
    let Ok(Some(super::Send::Blocks { wire: sent, .. })) = super::compose(&doc, &skills, None, &[]) else {
        panic!("a skill send is blocks");
    };
    assert_eq!(wire, sent);
    assert!(wire[0]["text"].as_str().is_some_and(|t| t.contains("/w/SKILL.md")), "the skill path is on the wire: {wire:?}");
    // A skill no longer installed stops the retry, as the composer's send does.
    assert_eq!(super::retry_skills(&display, &skills[..1]), Err(super::MissingSkillPath("tidy".into())));
    assert_eq!(super::MissingSkillPath("tidy".into()).to_string(), "Skill 'tidy' is missing a path");
}

#[test]
fn note_pills_parse_label_and_send_the_react_wire_shape() {
    let token = super::doc::note_token("Retry backs off", "note-1");
    assert_eq!(token, "\u{e010}Retry backs off\u{1f}note-1\u{e011}");
    let doc = super::parse_display(&format!("see {token} "));
    assert_eq!(
        doc.parts,
        vec![
            Part::Text("see ".into()),
            Part::Pill(Pill::Note { title: "Retry backs off".into(), note_id: "note-1".into() }),
            Part::Text(" ".into()),
        ]
    );
    let note = model::notes::ThreadNote {
        id: "note-1".into(),
        chat_id: "chat".into(),
        kind: model::notes::NoteKind::Excerpt,
        color: model::notes::NoteColor::Amber,
        excerpt: Some("the excerpt".into()),
        comment: "mind the backoff".into(),
        source_author: Some("Agent".into()),
        ..model::notes::ThreadNote::default()
    };
    let display = vec![json!({ "type": "text", "text": doc.display_text() })];
    let wire = super::retry_wire_blocks_with_notes(&display, &[], &[note], None);
    // `formatPromptWithSkills` trims the wire text.
    assert_eq!(wire[0]["text"], "see (note: Retry backs off [troupe-note:note-1])");
    let envelope = wire[1]["text"].as_str().unwrap_or_default();
    assert!(envelope.starts_with("<troupe-note id=\"note-1\" label=\"Retry backs off\">"), "{envelope}");
    assert!(envelope.contains("Excerpt (from Agent):\n> the excerpt"), "{envelope}");
    assert!(envelope.contains("User note:\nmind the backoff"), "{envelope}");
    assert!(envelope.ends_with("</troupe-note>"), "{envelope}");
    // A deleted note's pill is dropped from a retry's wire, with no envelope.
    let wire = super::retry_wire_blocks_with_notes(&display, &[], &[], None);
    assert_eq!(wire.len(), 1, "{wire:?}");
    assert_eq!(wire[0]["text"].as_str().map(str::trim), Some("see"));
    // A prompt that was only that pill leaves nothing to send.
    let only = vec![json!({ "type": "text", "text": token.clone() })];
    assert!(super::retry_wire_blocks_with_notes(&only, &[], &[], None).is_empty());
}

#[test]
fn note_contexts_cap_in_utf16_units_like_react() {
    let note = |id: &str, kind, excerpt: Option<&str>, comment: &str| model::notes::ThreadNote {
        id: id.into(),
        chat_id: "chat".into(),
        kind,
        color: model::notes::NoteColor::Amber,
        excerpt: excerpt.map(Into::into),
        comment: comment.into(),
        ..model::notes::ThreadNote::default()
    };
    let emoji = "\u{1f600}".repeat(5_000);
    let js_len = |text: &str| text.encode_utf16().count();
    let pills = |a: &str, b: &str| format!("{} {}", super::doc::note_token(a, a), super::doc::note_token(b, b));
    // Two 5,000-emoji notes are 20,000 UTF-16 units: React shares the 16,000 budget and
    // sends 7,998 + 7,998 (`resolveNoteContexts` run on the same input).
    let freeform = model::notes::NoteKind::Freeform;
    let notes = [note("A", freeform, None, &emoji), note("B", freeform, None, &emoji)];
    let blocks = super::send::resolve_note_contexts(&pills("A", "B"), &notes);
    let lens: Vec<usize> = blocks.iter().map(|b| js_len(b["text"].as_str().unwrap_or_default())).collect();
    assert_eq!(lens, [7_998, 7_998]);
    assert_eq!(lens.iter().sum::<usize>(), 15_996);
    assert!(lens.iter().sum::<usize>() <= super::send::NOTE_CONTEXT_CHARS);
    let text = blocks[0]["text"].as_str().unwrap_or_default();
    assert!(text.ends_with("\u{1f600}…\n\n[This note was shortened to fit the message: 2187 characters left out.]\n</troupe-note>"), "{text}");
    // An excerpt note shares the same way: 7,997 + 7,998 in React.
    let excerpt = model::notes::NoteKind::Excerpt;
    let notes = [note("E", excerpt, Some(&emoji), ""), note("B", freeform, None, &emoji)];
    let blocks = super::send::resolve_note_contexts(&pills("E", "B"), &notes);
    let lens: Vec<usize> = blocks.iter().map(|b| js_len(b["text"].as_str().unwrap_or_default())).collect();
    assert_eq!(lens, [7_997, 7_998]);
    let text = blocks[0]["text"].as_str().unwrap_or_default();
    assert!(text.contains("2199 characters left out"), "{text}");
    // An odd budget never splits a surrogate pair: the cut lands on a char boundary.
    let body = super::send::note_envelope_body(&note("A", freeform, None, &emoji), 101);
    assert!(js_len(&body) <= 101, "{body}");
    assert!(body.starts_with("\u{1f600}"), "{body}");
}

#[test]
fn note_labels_are_capped_and_control_bytes_never_enter_a_token() {
    let token = super::doc::note_token("  one\u{e010}\n[two]  ".repeat(8).as_str(), "note_2-x");
    let inner = &token[3..token.len() - 3];
    let (label, _) = inner.rsplit_once('\u{1f}').unwrap_or_default();
    assert!(label.chars().count() <= 40, "{label}");
    assert!(!inner.contains(['\u{e000}', '\u{e001}', '\u{e010}', '\u{e011}', '[', ']']));
    assert!(token.ends_with("\u{1f}note_2-x\u{e011}"));
}

fn image_block() -> Value {
    json!({ "type": "image", "mimeType": "image/png", "data": "AA==" })
}
