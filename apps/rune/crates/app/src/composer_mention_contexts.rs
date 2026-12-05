//! The transcripts a composer's `@conversation` pills send (`resolveMentionContexts` in
//! `lib/composer/retry-wire.ts`, `use-chat-composer.ts` `conversationContexts`). Send waits
//! while the chats the store has not loaded are read from the host
//! (`get_session_payload_tail`), then runs again with their context blocks.

use std::collections::BTreeMap;

use model::acp::mention_transcript::{self, Plan, TRANSCRIPT_TAIL_LIMIT};
use model::acp::types::{ChatMessage, Object};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::composer::{Attachment, ChatContexts};
use ui::composer::field;

use crate::State;
use crate::composer::Host;
use crate::sync::Pending;

type Records = (Vec<ChatMessage>, Vec<Object>);

/// One Send's transcript reads, waiting on the host.
pub(crate) struct MentionRead {
    seq: u64,
    /// The draft's token text when Send was pressed; a later edit cancels the send.
    token_text: String,
    /// The draft's attachments at the latest Send; a change after it cancels the send too.
    attachments: Vec<Attachment>,
    refs: Vec<(String, String)>,
    plans: BTreeMap<String, Plan>,
    /// Each chain member's durable tail: `None` while asked, then the records (or `None`).
    reads: BTreeMap<String, Option<Option<Records>>>,
    /// Built once every read is back; the next Send of the same text takes it.
    ready: Option<ChatContexts>,
}

/// What Send may go on with.
pub(crate) enum MentionContexts {
    /// No chat pills (`None`), or every mentioned chat's context.
    Ready(Option<ChatContexts>),
    /// Reads are out: Send runs again when they are back.
    Waiting,
}

impl State {
    /// The contexts `token_text`'s chat pills send, or [`MentionContexts::Waiting`] after
    /// asking the host for the transcripts the store lacks.
    pub(crate) fn mention_contexts(&mut self, host: &Host, token_text: &str) -> MentionContexts {
        let refs = ui::composer::wire::conversation_refs(token_text);
        if refs.is_empty() {
            self.composer.mention_reads.remove(host);
            return MentionContexts::Ready(None);
        }
        let attachments = self.draft(host).map(|d| d.attachments.clone()).unwrap_or_default();
        if let Some(read) = self.composer.mention_reads.get_mut(host).filter(|r| r.token_text == token_text) {
            // A later Send of the same text supersedes the earlier one: the reply sends the
            // draft's attachments as they are now (`use-chat-composer.ts` reads them at send).
            read.attachments = attachments;
            return match read.ready.take() {
                Some(ready) => {
                    self.composer.mention_reads.remove(host);
                    MentionContexts::Ready(Some(ready))
                }
                None => {
                    log::info!("[mention] Send waits: mentioned chats are still being read");
                    MentionContexts::Waiting
                }
            };
        }
        let plans: BTreeMap<String, Plan> =
            refs.iter().map(|(_, id)| (id.clone(), mention_transcript::plan(&self.chat.acp, id))).collect();
        let mut reads = BTreeMap::new();
        for plan in plans.values() {
            if let Plan::Read { read, .. } = plan {
                reads.extend(read.iter().map(|m| (m.clone(), None)));
            }
        }
        if reads.is_empty() {
            self.composer.mention_reads.remove(host);
            return MentionContexts::Ready(Some(self.build_mention_contexts(&refs, &plans, &BTreeMap::new())));
        }
        self.composer.mention_read_seq += 1;
        let seq = self.composer.mention_read_seq;
        log::info!("[mention] reading {} mentioned chat transcript(s) before Send", reads.len());
        let members: Vec<String> = reads.keys().cloned().collect();
        self.composer.mention_reads.insert(
            host.clone(),
            MentionRead { seq, token_text: token_text.to_owned(), attachments, refs, plans, reads, ready: None },
        );
        for member in members {
            let payload = json!({ "sessionId": member, "limit": TRANSCRIPT_TAIL_LIMIT });
            self.call(WsRequestType::GetSessionPayloadTail, payload, Pending::MentionTranscript { host: host.clone(), seq, member });
        }
        MentionContexts::Waiting
    }

    /// A transcript tail a Send asked for. When it is the last, Send runs again, unless the
    /// draft changed meanwhile.
    pub(crate) fn mention_transcript_read(&mut self, host: Host, seq: u64, member: String, result: Result<Option<Value>, WsError>) {
        let Some(read) = self.composer.mention_reads.get_mut(&host).filter(|r| r.seq == seq) else {
            return;
        };
        let records = match result {
            Ok(payload) => payload.as_ref().and_then(mention_transcript::payload_records),
            Err(e) => {
                log::warn!("[mention] a mentioned chat's transcript read failed: {}", e.code);
                None
            }
        };
        read.reads.insert(member, Some(records));
        if read.reads.values().any(Option::is_none) {
            return;
        }
        let reads: BTreeMap<String, Option<Records>> = read.reads.iter().map(|(k, v)| (k.clone(), v.clone().flatten())).collect();
        let (refs, plans, token_text) = (read.refs.clone(), read.plans.clone(), read.token_text.clone());
        let attachments = read.attachments.clone();
        if let Host::Launcher(project_id) = &host
            && !self.launcher_shown(project_id)
        {
            log::info!("[mention] the launcher closed while mentioned chats were read; Send dropped");
            self.composer.mention_reads.remove(&host);
            return;
        }
        let contexts = self.build_mention_contexts(&refs, &plans, &reads);
        let unchanged = self
            .draft(&host)
            .is_some_and(|d| field::doc_of(&d.edit).display_text() == token_text && d.attachments == attachments);
        if !unchanged {
            log::info!("[mention] the draft changed while mentioned chats were read; Send dropped");
            self.composer.mention_reads.remove(&host);
            return;
        }
        if let Some(read) = self.composer.mention_reads.get_mut(&host) {
            read.ready = Some(contexts);
        }
        self.composer_send(&host);
    }

    /// Whether a launcher composer is still on screen: a reply that lands after it was
    /// dismissed (Escape, the phone's close, New chat, Ctrl+T) must not start a chat.
    fn launcher_shown(&self, project_id: &str) -> bool {
        if project_id == crate::new_chat::QUICK {
            return self.new_chat.quick == Some(crate::new_chat::QuickView::Launcher);
        }
        launcher_on_screen(self, project_id)
    }

    fn build_mention_contexts(
        &self,
        refs: &[(String, String)],
        plans: &BTreeMap<String, Plan>,
        reads: &BTreeMap<String, Option<Records>>,
    ) -> ChatContexts {
        let acp = &self.chat.acp;
        ui::composer::mentions::chat_contexts(refs, |id| {
            let transcript = match plans.get(id) {
                Some(Plan::Loaded(t)) => Some(t.clone()),
                Some(Plan::Read { members, loaded, .. }) => mention_transcript::assemble(acp, members, loaded, reads),
                None => None,
            };
            if transcript.as_ref().is_some_and(|t| t.partial) {
                log::warn!("[mention] a mentioned chat's chain is partly unreadable; its context is partial");
            }
            (transcript, mention_transcript::agent_name_of(acp, id))
        })
    }
}

/// What `view.rs` paints: the visible project's launcher shows while a pane carries the
/// launcher id (an overlay, or an empty pane it was opened on) or any pane has no tab (an
/// empty pane's content is the launcher, with or without the id).
fn launcher_on_screen(s: &State, project_id: &str) -> bool {
    if s.workspace.project() != Some(project_id) || s.active_project().map(|p| p.id.as_str()) != Some(project_id) {
        return false;
    }
    s.workspace.tree().agent_launcher_pane_id.is_some()
        || model::workspace::leaves(s.workspace.root()).iter().any(|leaf| leaf.tabs.is_empty())
}
