//! Prompt content and slash commands.
//!
//! The context Troupe adds goes to OpenCode as assistant-only text, so a
//! slash command still starts the user's message and its arguments stay
//! clean. Skills the composer framed become OpenCode's own `/<skill>`. A
//! command cannot be steered into a running turn. Only the wire changes: the
//! host records the prompt as it was sent.

use std::collections::HashMap;

use serde_json::{json, Value};

use super::commands::{self, for_model, Slash};
use super::{list, notice, object, reply, text, Asked, Chat, Ctx, Kind, Out, Stage, CONTEXT_META};

#[path = "prompt_briefed.rs"]
mod briefed;
#[path = "prompt_context.rs"]
mod context;
#[path = "prompt_skills.rs"]
mod skills;

pub(crate) use context::{leads_with_command, may_hide_a_command};
use context::{hidden, words, Context};

const STEER: &str = "_session/steering";
/// Why a steered command has to wait for a turn of its own.
const NEEDS_TURN: &str = "commandNeedsTurn";
/// The most context kept for a later prompt.
const MAX_LATER: usize = 16;

#[derive(Default)]
pub(super) struct Prompt {
    chats: HashMap<String, Kept>,
}

#[derive(Default)]
struct Kept {
    /// Context that goes with the next prompt.
    later: Vec<String>,
    /// Troupe's note, held back from a command.
    note_later: Option<String>,
    /// The note the open prompt carries.
    note_sent: Option<String>,
    /// The digest of the note this session read.
    note_read: Option<String>,
}

impl Stage for Prompt {
    fn host(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        method: &str,
        mut frame: Value,
    ) -> Option<Value> {
        let session = text(&frame["params"], "sessionId")
            .unwrap_or_default()
            .to_string();
        match method {
            "session/prompt" => {
                borrow_list(ctx, &session);
                self.prompt(ctx, out, &session, &mut frame);
                Some(frame)
            }
            STEER => {
                borrow_list(ctx, &session);
                let chat = ctx.chat(&session);
                let shaped = shape(chat, blocks_of(&frame));
                if matches!(shaped.slash, Some(Slash::Command(_) | Slash::Compact)) {
                    log::info!(
                        "[acp-opencode] session {}: a steered command waits for its own turn",
                        crate::logging::redact_session_id(&session)
                    );
                    out.host.push(reply(
                        frame["id"].clone(),
                        json!({ "outcome": "promptRequired", "reason": NEEDS_TURN }),
                    ));
                    return None;
                }
                frame["params"]["prompt"] = Value::Array(shaped.finish());
                Some(frame)
            }
            "session/close" => {
                self.chats.remove(&session);
                Some(frame)
            }
            _ => Some(frame),
        }
    }

    fn replied(
        &mut self,
        ctx: &mut Ctx,
        _out: &mut Out,
        asked: &Asked,
        frame: Value,
    ) -> Option<Value> {
        if asked.method != "session/prompt" {
            return Some(frame);
        }
        let Some(kept) = self.chats.get_mut(&asked.session) else {
            return Some(frame);
        };
        if let Some(note) = kept.note_sent.take() {
            let chat = crate::logging::redact_session_id(&asked.session);
            match text(&frame["result"], "stopReason") {
                // As the driver counts it: a stopped turn may not have begun.
                Some(reason) if !matches!(reason, "cancelled" | "refusal") => {
                    let digest = briefed::digest(&note);
                    if let Some(store) = &ctx.launch.store {
                        let id = super::relink::session_of(store, &asked.session);
                        briefed::remember(store.root(), &id, &digest);
                    }
                    kept.note_read = Some(digest);
                }
                _ => {
                    log::info!("[acp-opencode] session {chat}: the turn did not finish; Troupe's note goes again");
                    kept.note_later = Some(note);
                }
            }
        }
        Some(frame)
    }

    fn update(
        &mut self,
        _ctx: &mut Ctx,
        _out: &mut Out,
        _session: &str,
        mut frame: Value,
    ) -> Option<Value> {
        if text(&frame["params"]["update"], "sessionUpdate") != Some("user_message_chunk") {
            return Some(frame);
        }
        let content = &mut frame["params"]["update"]["content"];
        if for_model(content) {
            return None;
        }
        if let Some(said) = words(content) {
            let kept = context::without_context(said);
            if kept != said {
                content["text"] = json!(kept);
            }
        }
        Some(frame)
    }
}

impl Prompt {
    fn prompt(&mut self, ctx: &mut Ctx, out: &mut Out, session: &str, frame: &mut Value) {
        let chat_id = crate::logging::redact_session_id(session);
        let mut shaped = shape(ctx.chat(session), blocks_of(frame));
        let kept = self.chats.entry(session.to_string()).or_default();
        if let Some(id) = &shaped.native {
            log::info!("[acp-opencode] session {chat_id}: OpenCode loads skill {id} itself");
        }
        let earlier = kept.note_later.take();
        let note = shaped.take(Context::Note).or(earlier);
        let note = note.filter(|note| {
            let digest = briefed::digest(note);
            let read = kept.note_read.as_ref() == Some(&digest)
                || ctx
                    .launch
                    .store
                    .as_ref()
                    .is_some_and(|store| briefed::knows(store.root(), &super::relink::session_of(store, session), &digest));
            if read {
                log::info!("[acp-opencode] session {chat_id} has read Troupe's note already");
                kept.note_read = Some(digest);
            }
            !read
        });
        match shaped.slash {
            Some(Slash::Compact) => {
                // Compaction would summarize the context before the model
                // reads it, and OpenCode drops the files sent with it.
                kept.note_later = note;
                for (_, said) in shaped.context.drain(..) {
                    if !kept.later.contains(&said) && kept.later.len() < MAX_LATER {
                        kept.later.push(said);
                    }
                }
                if shaped.drop_files() {
                    log::info!("[acp-opencode] session {chat_id}: /compact runs without its files");
                    notice(
                        out,
                        session,
                        Kind::Warning,
                        "/compact does not take attachments",
                        "The attachments sent with /compact were left out. Send them again.",
                    );
                }
            }
            Some(Slash::Command(_)) => {
                kept.note_later = note;
                shaped.add_earlier(std::mem::take(&mut kept.later));
            }
            _ => {
                shaped.add_earlier(std::mem::take(&mut kept.later));
                if let Some(note) = note {
                    shaped.context.push((Context::Note, note.clone()));
                    kept.note_sent = Some(note);
                }
            }
        }
        if !shaped.context.is_empty() {
            log::debug!(
                "[acp-opencode] session {chat_id}: {} context block(s) go apart from the message",
                shaped.context.len()
            );
        }
        frame["params"]["prompt"] = Value::Array(shaped.finish());
    }
}

fn blocks_of(frame: &Value) -> Vec<Value> {
    frame["params"]["prompt"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Give a session whose list has not come the list of another session in
/// the same folder.
fn borrow_list(ctx: &mut Ctx, session: &str) {
    let Some(chat) = ctx.chats.get(session) else {
        return;
    };
    if !chat.commands.is_empty() || !chat.skills.is_empty() {
        return;
    }
    let found = ctx
        .chats
        .values()
        .find(|other| {
            other.cwd == chat.cwd && !(other.commands.is_empty() && other.skills.is_empty())
        })
        .map(|other| (other.commands.clone(), other.skills.clone()));
    let Some((commands, skills)) = found else {
        return;
    };
    let chat = ctx.chat(session);
    chat.commands = commands;
    chat.skills = skills;
}

/// A prompt with its context taken out.
#[derive(Default)]
struct Shaped {
    blocks: Vec<Value>,
    context: Vec<(Context, String)>,
    slash: Option<Slash>,
    native: Option<String>,
}

fn shape(chat: &Chat, blocks: Vec<Value>) -> Shaped {
    let mut shaped = Shaped::default();
    for mut block in blocks {
        let marked = context::take_mark(&mut block);
        let Some(said) = words(&block).map(str::to_string) else {
            shaped.blocks.push(block);
            continue;
        };
        if for_model(&block) || context::ignored(&block) {
            shaped.blocks.push(block);
            continue;
        }
        if let Some(kind) = context::context_of(&said).or(marked.then_some(Context::Marked)) {
            if !said.trim().is_empty() {
                shaped.context.push((kind, said));
            }
            continue;
        }
        let mut rest = said.as_str();
        let mut split = false;
        while let Some((lead, after)) = context::split_lead(rest) {
            let kind = context::context_of(lead).unwrap_or(Context::Marked);
            shaped.context.push((kind, lead.to_string()));
            rest = after;
            split = true;
            if let Some(kind) = context::context_of(rest) {
                shaped.context.push((kind, rest.to_string()));
                rest = "";
                break;
            }
        }
        if split {
            if rest.is_empty() {
                continue;
            }
            block["text"] = json!(rest);
        }
        shaped.blocks.push(block);
    }
    let lead = shaped
        .blocks
        .iter()
        .position(|b| words(b).is_some_and(|w| !w.trim().is_empty()) && context::shows(b));
    if let Some(at) = lead {
        let said = words(&shaped.blocks[at]).unwrap_or_default();
        if let Some(framed) = skills::unframe(chat, said) {
            shaped.blocks[at]["text"] = json!(framed.shown);
            shaped.native = framed.native;
            shaped
                .context
                .extend(framed.context.into_iter().map(|c| (Context::Mentioned, c)));
        }
        shaped.slash = chat.slash(&Value::Array(shaped.blocks.clone()));
        if matches!(shaped.slash, Some(Slash::Command(_) | Slash::Compact)) {
            // Everything else OpenCode would read as the command's arguments.
            let mut index = 0;
            let mut context = Vec::new();
            shaped.blocks.retain(|block| {
                index += 1;
                if index - 1 == at || for_model(block) || context::ignored(block) {
                    return true;
                }
                match words(block)
                    .map(str::to_string)
                    .or_else(|| context::inlined(block))
                {
                    Some(extra) => {
                        if !extra.trim().is_empty() {
                            context.push((Context::Mentioned, extra));
                        }
                        false
                    }
                    None => true,
                }
            });
            shaped.context.extend(context);
        }
    }
    shaped
}

impl Shaped {
    fn take(&mut self, kind: Context) -> Option<String> {
        let at = self.context.iter().position(|(k, _)| *k == kind)?;
        Some(self.context.remove(at).1)
    }

    fn add_earlier(&mut self, earlier: Vec<String>) {
        let mut first: Vec<(Context, String)> = earlier
            .into_iter()
            .filter(|said| !self.context.iter().any(|(_, now)| now == said))
            .map(|said| {
                (
                    context::context_of(&said).unwrap_or(Context::Mentioned),
                    said,
                )
            })
            .collect();
        first.append(&mut self.context);
        self.context = first;
    }

    /// Leave out every block but the text. Whether there were any.
    fn drop_files(&mut self) -> bool {
        let before = self.blocks.len();
        self.blocks.retain(|block| words(block).is_some());
        before != self.blocks.len()
    }

    fn finish(mut self) -> Vec<Value> {
        if !self.blocks.iter().any(context::shows) {
            // OpenCode keeps an empty message otherwise.
            let best = self
                .context
                .iter()
                .enumerate()
                .min_by_key(|(_, (kind, _))| *kind)
                .map(|(at, _)| at);
            if let Some(at) = best {
                let (_, said) = self.context.remove(at);
                self.blocks
                    .retain(|b| words(b).is_none_or(|w| !w.trim().is_empty()));
                self.blocks.insert(0, context::plain(said.trim()));
            }
        }
        self.blocks
            .extend(self.context.iter().map(|(_, said)| hidden(said)));
        self.blocks
    }
}

#[cfg(test)]
#[path = "prompt_tests.rs"]
mod tests;
