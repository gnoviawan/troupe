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
    /// The explicit Send this read serves (`send_numbers`).
    send: u64,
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
            self.session.composer.mention_reads.remove(host);
            return MentionContexts::Ready(None);
        }
        let attachments = self.draft(host).map(|d| d.attachments.clone()).unwrap_or_default();
        let send = self.send_number(host);
        if let Some(read) = self.session.composer.mention_reads.get_mut(host).filter(|r| r.token_text == token_text) {
            // A later Send of the same text supersedes the earlier one: the reply sends the
            // draft's attachments as they are now (`use-chat-composer.ts` reads them at send).
            read.attachments = attachments;
            read.send = send;
            return match read.ready.take() {
                Some(ready) => {
                    self.session.composer.mention_reads.remove(host);
                    MentionContexts::Ready(Some(ready))
                }
                None => {
                    log::info!("[mention] Send waits: mentioned chats are still being read");
                    MentionContexts::Waiting
                }
            };
        }
        let saved = self.adopt_listed_chats();
        let plans: BTreeMap<String, Plan> =
            refs.iter().map(|(_, id)| (id.clone(), mention_transcript::plan(&self.session.chat.acp, id))).collect();
        self.session.chat.acp.session_index = saved;
        let mut reads = BTreeMap::new();
        for plan in plans.values() {
            if let Plan::Read { read, .. } = plan {
                reads.extend(read.iter().map(|m| (m.clone(), None)));
            }
        }
        if reads.is_empty() {
            self.session.composer.mention_reads.remove(host);
            return MentionContexts::Ready(Some(self.build_mention_contexts(&refs, plans, &BTreeMap::new())));
        }
        self.session.composer.mention_read_seq += 1;
        let seq = self.session.composer.mention_read_seq;
        log::info!("[mention] reading {} mentioned chat transcript(s) before Send", reads.len());
        let members: Vec<String> = reads.keys().cloned().collect();
        self.session.composer.mention_reads.insert(
            host.clone(),
            MentionRead { seq, send, token_text: token_text.to_owned(), attachments, refs, plans, reads, ready: None },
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
        let Some(read) = self.session.composer.mention_reads.get_mut(&host).filter(|r| r.seq == seq) else {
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
        // Every read is back: the Send resumes from the read itself, nothing copied out of it.
        let Some(mut read) = self.session.composer.mention_reads.remove(&host) else { return };
        if read.send != self.send_number(&host) {
            // A newer Send is under way; it reads for itself.
            log::info!("[mention] mentioned chats read for an older Send; dropped");
            return;
        }
        // The launchers the last frame drew (`composer_view::composer` records each composer it
        // draws): a reply landing after its launcher was dismissed or hidden starts no chat.
        if matches!(host, Host::Launcher(_)) && !self.session.composer.attach.shown.borrow().contains(&host) {
            log::info!("[mention] the launcher closed while mentioned chats were read; Send dropped");
            self.drop_send_reads(&host);
            return;
        }
        let unchanged = self
            .draft(&host)
            .is_some_and(|d| field::doc_of(&d.edit).display_text() == read.token_text && d.attachments == read.attachments);
        if !unchanged {
            // The Send is over: the canvas context it kept goes with it.
            log::info!("[mention] the draft changed while mentioned chats were read; Send dropped");
            self.drop_send_reads(&host);
            return;
        }
        let reads = std::mem::take(&mut read.reads).into_iter().map(|(k, v)| (k, v.flatten())).collect();
        read.ready = Some(self.build_mention_contexts(&read.refs, std::mem::take(&mut read.plans), &reads));
        self.session.composer.mention_reads.insert(host.clone(), read);
        self.resume_send(&host);
    }

    /// React's index holds every listed chat; Rune's only the ones opened here. A mention
    /// resolves and assembles its chain over both, as `delete_chat` does; the caller puts the
    /// returned index back.
    fn adopt_listed_chats(&mut self) -> model::acp::revised::Revised<Vec<Object>> {
        let saved = self.session.chat.acp.session_index.clone();
        let listed = std::mem::take(&mut self.rail.listed);
        self.session.chat.acp.adopt_listed_index(&listed);
        self.rail.listed = listed;
        saved
    }

    fn build_mention_contexts(
        &mut self,
        refs: &[(String, String)],
        plans: BTreeMap<String, Plan>,
        reads: &BTreeMap<String, Option<Records>>,
    ) -> ChatContexts {
        let saved = self.adopt_listed_chats();
        let contexts = self.chat_contexts_of(refs, plans, reads);
        self.session.chat.acp.session_index = saved;
        contexts
    }

    fn chat_contexts_of(
        &self,
        refs: &[(String, String)],
        mut plans: BTreeMap<String, Plan>,
        reads: &BTreeMap<String, Option<Records>>,
    ) -> ChatContexts {
        let acp = &self.session.chat.acp;
        // Refs are distinct, so each plan is taken once.
        ui::composer::mentions::chat_contexts(refs, |id| {
            let transcript = match plans.remove(id) {
                Some(Plan::Loaded(t)) => Some(t),
                Some(Plan::Read { members, loaded, .. }) => mention_transcript::assemble(acp, &members, loaded, reads),
                None => None,
            };
            if transcript.as_ref().is_some_and(|t| t.partial) {
                log::warn!("[mention] a mentioned chat's chain is partly unreadable; its context is partial");
            }
            (transcript, self.mention_agent_name(id))
        })
    }

    /// `agentNameOf`: the name of the agent config a chat's index row names. React's index
    /// holds the host's listed chats too, so a chat never opened here reads its listed row.
    pub(crate) fn mention_agent_name(&self, session_id: &str) -> Option<String> {
        let acp = &self.session.chat.acp;
        mention_transcript::agent_name_of(acp, session_id).or_else(|| {
            let row = self.rail.listed.iter().find(|e| e.get("id").and_then(Value::as_str) == Some(session_id))?;
            let config = row.get("agentConfigId").and_then(Value::as_str).filter(|c| !c.is_empty())?;
            let named = acp.agent_configs.iter().find(|c| c.get("id").and_then(Value::as_str) == Some(config))?;
            named.get("name").and_then(Value::as_str).map(str::to_owned)
        })
    }
}
