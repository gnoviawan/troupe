//! The cards that wait on the user, in the states the chat shows them in: permission requests,
//! questions, an agent's form or link, the consent cards and the automation suggestion.

use std::collections::BTreeMap;

use model::acp;
use model::acp::approvals::{PendingElicitation, PendingPermission, PendingQuestion};
use model::acp::asking::AskingChild;
use rune::{El, TextEdit, col, row};
use serde_json::{Value, json};
use theme::Tokens;
use ui::agent_icon::{AgentIconInput, AgentIcons};
use ui::chat::approvals::{Asking, permission_prompt, question_card};
use ui::chat::elicitation::{Form, Hooks, prompt};
use ui::chat::suggestion::Answers;
use ui::chat::{Lenses, Reader, comu_consent, consent, suggestion};

use super::cell;
use crate::{Ctx, State};

/// Each state with the width it is drawn at.
pub const STATES: &[(&str, f32)] = &[
    ("permission", 768.0),
    ("permission plain", 768.0),
    ("permission subagent", 768.0),
    ("permission many options", 768.0),
    ("permission no choices", 768.0),
    ("permission narrow", 300.0),
    ("permission phone", 361.0),
    ("batch", 768.0),
    ("batch last", 768.0),
    ("batch folded", 768.0),
    ("batch narrow", 300.0),
    ("batch phone", 361.0),
    ("question", 768.0),
    ("question multi", 768.0),
    ("form", 768.0),
    ("link", 768.0),
    ("form multi", 768.0),
    ("form select", 768.0),
    ("form phone", 361.0),
    ("browser consent", 768.0),
    ("computer use consent", 768.0),
    ("clipboard consent", 384.0),
    ("suggestion", 768.0),
    ("suggestion read-only", 361.0),
];

/// What the reader did with the cards, and the bundled agent logos.
pub struct Demo {
    acp: acp::State,
    reader: Reader,
    pub forms: BTreeMap<String, Form>,
    pub icons: AgentIcons,
}

impl Default for Demo {
    fn default() -> Demo {
        let mut reader = Reader::default();
        reader.picks.toggle("question", "dev", false);
        reader.picks.toggle("question multi", "test", true);
        reader.picks.toggle("question multi", "clippy", true);
        let pick = |fields: &[(&str, &[&str])]| fields.iter().map(|(f, v)| ((*f).to_owned(), v.iter().map(|v| (*v).to_owned()).collect())).collect();
        let batch = || Form { picks: pick(&[("scope", &["both"]), ("fold", &["content"])]), step: 1, ..Form::default() };
        let forms = [
            ("batch", batch()),
            ("batch narrow", batch()),
            ("batch phone", batch()),
            ("batch folded", Form { minimized: true, ..batch() }),
            ("batch last", Form { picks: pick(&[("scope", &["both"]), ("notes", &["yes"])]), skipped: ["fold".to_owned()].into(), step: 2, ..Form::default() }),
            ("form", form()),
            ("form phone", Form { error: Some(("build".into(), "Build number must be a whole number.".into())), ..form() }),
            ("form multi", Form { picks: pick(&[("Platforms", &["mac", "windows"])]), ..Form::default() }),
        ];
        Demo { acp: acp::State::default(), reader, forms: forms.map(|(k, f)| (k.to_owned(), f)).into(), icons: AgentIcons::default() }
    }
}

fn form() -> Form {
    let texts = [("version", "0.8.0"), ("build", "12.5")].map(|(k, v)| (k.to_owned(), TextEdit::new(v)));
    Form { texts: texts.into(), flags: [("breaking".to_owned(), true)].into(), ..Form::default() }
}

fn lenses() -> Lenses<State> {
    Lenses {
        acp: |s: &State| &s.prompts.acp,
        reader: |s: &State| &s.prompts.reader,
        reader_mut: |s: &mut State| &mut s.prompts.reader,
        step: |_, _| {},
        stop_subagent: |_, _, _| {},
        open_file: |_, _, _, _| {},
        agent_glyph: |s, t, id, _, name, size| glyph(s, t, id, name, size),
        session_glyph: |_, t, _, size| ui::agent_icon::bot(t, size),
        edit_message: |_, _, _, _| {},
        can_retry: |_, _| false,
        retry: |_, _| {},
        worktree_card: |_, _, _| None,
        select: |_, _, _| {},
        note_flash: |_, _| None,
        note_marks: |_, _| Default::default(),
        message_sheet: |_, _, _| {},
        keeps_notes: |_, _| false,
        has_selection: |_, _| false,
        save_selection: |_, _| false,
        chat_scope: |_, _| None,
        exit_select: |_| {},
    }
}

fn glyph(s: &State, t: &Tokens, id: &str, name: Option<&str>, size: f32) -> El {
    let input = AgentIconInput { agent_id: Some(id), name, ..AgentIconInput::default() };
    s.prompts.icons.view_or_bot(t, input, size, 2.0, t.colors.foreground, t.dark)
}

fn permission(s: &State, t: &'static Tokens, name: &str) -> El {
    let allow = |name: &str| json!({ "optionId": name, "name": name, "kind": "allow_once" });
    let always = |name: &str| json!({ "optionId": name, "name": name, "kind": "allow_always" });
    let reject = |name: &str| json!({ "optionId": name, "name": name, "kind": "reject_once" });
    let (call, options) = match name {
        "permission plain" => (json!({ "title": "Write src/tray/mod.rs" }), json!([allow("Allow"), reject("Reject")])),
        "permission subagent" => (
            json!({ "title": "cargo test -p rune-ui", "rawInput": { "command": "cargo test -p rune-ui" } }),
            json!([allow("Approve"), always("Approve for this session"), reject("Decline")]),
        ),
        "permission many options" => (
            json!({ "title": "git push origin dev" }),
            json!([
                allow("Yes, proceed"),
                always("Yes, for this session"),
                always("Yes, and don\u{2019}t ask again for git push commands"),
                reject("No, tell the agent what to do differently"),
            ]),
        ),
        "permission no choices" => (json!({ "title": "rm -rf target" }), json!([])),
        "permission narrow" => {
            let command = format!("git -C /workspaces/{}app status --short --branch", "a-very-long-path-segment/".repeat(4));
            (json!({ "title": command, "rawInput": { "command": command } }), json!([allow("Yes, proceed"), always("Yes, and don\u{2019}t ask again for git status commands"), reject("Reject")]))
        }
        _ => (
            json!({ "title": "Run composer tests", "rawInput": { "command": "bun run test src/renderer/components/chat/composer" } }),
            json!([allow("Allow once"), always("Always allow"), reject("Reject")]),
        ),
    };
    let request = json!({ "requestId": name, "agentId": "claude-acp", "sessionId": "chat", "options": options, "toolCall": call });
    let request: PendingPermission = serde_json::from_value(request).expect("a permission request");
    let child = AskingChild { name: "Codex".into(), agent_id: "codex-acp".into(), config_id: None, title: "Port composer fold to Rune".into(), worktree: true };
    let asking = (name == "permission subagent").then(|| Asking { child: &child, glyph: glyph(s, t, &child.agent_id, Some(&child.name), 14.0) });
    permission_prompt(t, &request, asking, name.ends_with("phone"), lenses())
}

fn question(s: &State, t: &'static Tokens, name: &str) -> El {
    let picks = &s.prompts.reader.picks;
    let option = |value: &str, label: &str, about: &str| json!({ "value": value, "label": label, "description": about });
    let multi = name == "question multi";
    let (words, options) = if multi {
        (
            "Which checks should run before the commit?",
            json!([
                option("test", "cargo test", "Unit tests for the changed crates"),
                option("clippy", "cargo clippy", "Lints with warnings denied"),
                option("shots", "Screenshot compare", "Composer states only"),
            ]),
        )
    } else {
        (
            "Which branch should the fold port start from?",
            json!([option("dev", "dev (Recommended)", "Matches the chat's current checkout"), option("main", "main", "Last released state")]),
        )
    };
    let q = json!({
        "questionId": name, "agentId": "claude-acp", "sessionId": "chat", "question": words, "options": options, "allowFreeText": true, "multiSelect": multi,
    });
    let q: PendingQuestion = serde_json::from_value(q).expect("a question");
    question_card(t, &q, picks.of(name), picks.other_of(name), picks.is_minimized(name), false, lenses())
}

/// An agent's request: a batch of questions, a form, or a link.
fn request(s: &State, t: &'static Tokens, name: &str, layer: &mut Vec<El>) -> El {
    let option = |value: &str, label: &str, about: Option<&str>| json!({ "value": value, "label": label, "description": about });
    let ask = |name: &str, title: &str, words: &str, options: Value| json!({ "name": name, "kind": "enum", "title": title, "description": words, "options": options });
    let channel = json!({ "name": "channel", "title": "Channel", "kind": "enum", "options": [option("stable", "Stable", Some("Ships to every user")), option("beta", "Beta", Some("Opt-in testers"))] });
    let mut other = false;
    let (mode, message, fields) = if name.starts_with("batch") {
        other = name != "batch last";
        let fold = json!([
            option("content", "When it has content (Recommended)", Some("Empty stays one line, text moves the toolbar down")),
            option("focus", "On focus", Some("Current behavior behind termul.composerOpensOnFocus")),
            option("always", "Always two rows", Some("No fold at all")),
        ]);
        let fields = json!([
            ask("scope", "Scope", "Which clients does this touch?", json!([option("both", "Both", None), option("rune", "Rune", None)])),
            ask("fold", "Fold behavior", "When should the composer grow to two rows?", fold),
            ask("notes", "Release notes", "Should the changelog mention the tray rename?", json!([option("yes", "Yes, under Changed", None), option("no", "No, internal only", None)])),
        ]);
        ("form", "", fields)
    } else {
        match name {
            "link" => ("url", "Authorize access to your Linear workspace, then come back here.", json!([])),
            "form multi" => (
                "form",
                "Pick the platforms for this release.",
                json!([{ "name": "Platforms", "kind": "multi-enum", "options": [
                    option("mac", "macOS", Some("Apple silicon and Intel")),
                    option("windows", "Windows", Some("x64 installer")),
                    option("linux", "Linux", Some("AppImage and deb")),
                ] }]),
            ),
            "form select" => {
                let mut channel = channel;
                channel["name"] = channel["title"].take();
                ("form", "Pick the channel for this release.", json!([channel]))
            }
            _ => {
                let mut channel = channel;
                channel["required"] = json!(true);
                (
                    "form",
                    "Fill in the release details so I can draft the changelog.",
                    json!([
                        { "name": "version", "title": "Version", "kind": "string", "required": true },
                        channel,
                        { "name": "build", "title": "Build number", "kind": "integer" },
                        { "name": "breaking", "title": "Include breaking changes", "kind": "boolean" },
                    ]),
                )
            }
        }
    };
    let p = json!({
        "requestId": name, "agentId": "claude-acp", "sessionId": "chat", "mode": mode, "message": message, "fields": fields, "allowOther": other,
        "url": (mode == "url").then_some("https://linear.app/oauth"),
    });
    let p: PendingElicitation = serde_json::from_value(p).expect("an agent's request");
    let empty = Form::default();
    let hooks = Hooks { toast: |_: &mut State, _: &str| {}, request_link: |_: &mut State, _: &str| {}, form: |s: &mut State, id: &str| s.prompts.forms.entry(id.to_owned()).or_default() };
    prompt(t, &p, s.prompts.forms.get(name).unwrap_or(&empty), name.ends_with("phone"), lenses(), hooks, layer)
}

/// The card in one of [`STATES`]; an open list goes to `layer`.
pub fn state(s: &State, t: &'static Tokens, name: &str, layer: &mut Vec<El>) -> El {
    let nothing: fn(&mut State, String, String) = |_, _, _| {};
    match name {
        "browser consent" => {
            let ticket = json!({
                "requestId": name, "action": "local_network", "origin": "http://localhost:5173", "targetUrl": "http://localhost:5173/settings",
                "options": ["allow_session", "allow_project", "deny"],
            });
            consent::card(t, &ticket, "Claude Code", false, true, nothing)
        }
        "computer use consent" | "clipboard consent" => {
            let clipboard = name == "clipboard consent";
            let options = if clipboard { json!(["allow_session", "deny"]) } else { json!(["allow_session", "allow_project", "deny"]) };
            let ticket = json!({
                "requestId": name, "action": if clipboard { "clipboard_read" } else { "app" }, "appName": "Figma", "appId": "com.figma.Desktop",
                "toolName": if clipboard { "clipboard_read" } else { "get_window_state" }, "options": options,
            });
            comu_consent::card(t, &ticket, Some("Claude Code"), false, comu_consent::Place::Chat, true, nothing)
        }
        "suggestion" | "suggestion read-only" => {
            let copy = "You\u{2019}ve asked something like \u{201c}run the tray tests and summarise failures\u{201d} on 4 days (usually weekdays at 09:00). Make it a background automation?";
            let gated = name == "suggestion read-only";
            let answers = Answers { create: |_: &mut State, _| {}, later: |_, _| {}, dismiss: |_, _| {} };
            suggestion::card(t, name, copy, false, gated, gated, answers)
        }
        _ if name.starts_with("permission") => permission(s, t, name),
        _ if name.starts_with("question") => question(s, t, name),
        _ => request(s, t, name, layer),
    }
}

pub fn section(c: &Ctx, layer: &mut Vec<El>) -> El {
    let room = c.window.0.min(1240.0) - 64.0;
    let mut cells = Vec::new();
    for &(name, width) in STATES {
        cells.push(cell(c.t, name, col().w(width.min(room)).child(state(c.s, c.t, name, layer))));
    }
    row().w_full().flex_wrap().gap(32.0).items_start().children(cells)
}
