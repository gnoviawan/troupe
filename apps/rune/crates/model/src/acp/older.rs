//! `loadOlderMessages` (`slices/transcript.ts`): scrolling up past the live
//! window's head pages the next older messages in from the durable payload.
//! The read is an effect; a cached copy that stops short of the head is read
//! again from the host first. The page lands only where it still abuts the
//! head, without the bubbles the window already shows, and the window keeps
//! it (`backfillCounts`) until the reader returns to the live edge.
//!
//! A switched chat pages on past its own head into the bands an in-chat
//! switch spliced before it (`older_band.rs`).

use std::collections::BTreeSet;

use serde_json::Value;

use super::types::{ChatMessage, Role};
use super::window::{PayloadRead, PayloadReadOutcome, Reload};
use super::{Effect, State};

const SOURCE: &str = "acp.loadOlderMessages";
/// `SWITCH_SPLICE_ID_PREFIX`.
const SPLICE: &str = "switch-splice:";
/// `TWIN_SEAM_SLACK`: how far from the seam a streaming bubble's persisted
/// twin may sit and still fold by prefix.
const TWIN_SEAM_SLACK: usize = 4;

/// `hostSeqOf`. A live `turn:` or `msg-` row stores a renderer counter in
/// `seq` until the host stamps `host_seq`. That counter is not a host-log
/// position. Restored `snapshot:` and `user:seq-` rows keep the host
/// position on `seq`.
fn host_seq_of(message: &ChatMessage) -> Option<f64> {
    let unstamped = message.host_seq.is_none()
        && (message.id.starts_with("turn:") || message.id.starts_with("msg-"));
    if unstamped {
        return None;
    }
    message.host_seq.or(message.seq).filter(|seq| seq.is_finite())
}

/// Seq used when the head's id is missing. A renderer counter anchors only
/// when it sits above every stored seq, which lands on the page tail.
fn anchor_host_seq(message: &ChatMessage, rows: &[ChatMessage]) -> Option<f64> {
    if let Some(seq) = message.host_seq.filter(|seq| seq.is_finite()) {
        return Some(seq);
    }
    let seq = message.seq.filter(|seq| seq.is_finite())?;
    let unstamped =
        message.host_seq.is_none() && (message.id.starts_with("turn:") || message.id.starts_with("msg-"));
    if !unstamped {
        return Some(seq);
    }
    let max = rows
        .iter()
        .filter_map(|row| row.seq)
        .filter(|seq| seq.is_finite())
        .fold(f64::NEG_INFINITY, f64::max);
    (seq > max).then_some(seq)
}

/// Visible rows of a page, with user bubbles normalized, then the last
/// `count` of them. Hidden turns are dropped before the count, so a greeting
/// that sits just outside the count window cannot leave its replies visible.
fn shown_prefix(rows: Vec<ChatMessage>, count: usize) -> Vec<ChatMessage> {
    let mut visible = shown_rows(rows);
    let start = visible.len().saturating_sub(count);
    visible.split_off(start)
}

fn shown_rows(rows: Vec<ChatMessage>) -> Vec<ChatMessage> {
    let mut visible = super::history_install::visible_only(rows);
    for message in &mut visible {
        super::turn::normalize_user_message(message);
    }
    visible
}

/// `payloadReachesHead`: the payload holds the window's oldest bubble. A
/// head with no host seq (this client's own prompt) is never proven covered.
fn payload_reaches_head(payload: &Value, head: &ChatMessage) -> bool {
    if head.id.starts_with(SPLICE) {
        return true;
    }
    let messages = payload.get("messages").and_then(Value::as_array);
    if messages
        .into_iter()
        .flatten()
        .any(|message| message.get("id").and_then(Value::as_str) == Some(head.id.as_str()))
    {
        return true;
    }
    let last_seq = payload
        .get("metadata")
        .and_then(|metadata| metadata.get("lastSeq"))
        .and_then(Value::as_f64);
    matches!((head.host_seq, last_seq), (Some(seq), Some(last)) if seq <= last)
}

/// `anchorIndex`: the row that holds the head, by id, else the last row at
/// or below the head's host seq.
pub(super) fn anchor_index(rows: &[ChatMessage], id: &str, host_seq: Option<f64>) -> Option<usize> {
    if let Some(index) = rows.iter().position(|row| row.id == id) {
        return Some(index);
    }
    let host_seq = host_seq.filter(|seq| seq.is_finite())?;
    rows.iter().rposition(|row| {
        row.seq
            .is_some_and(|seq| seq.is_finite() && seq <= host_seq)
    })
}

/// `transcriptText`.
fn transcript_text(message: &ChatMessage) -> String {
    message
        .blocks
        .iter()
        .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|block| block.get("text").and_then(Value::as_str))
        .collect()
}

/// `twinFileEvidence`, from the blocks: the mention tokens of the display
/// text belong to the composer's wire framing, which is not ported.
fn file_evidence(message: &ChatMessage) -> BTreeSet<String> {
    let text = |block: &Value, key: &str| {
        block
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    message
        .blocks
        .iter()
        .filter_map(|block| match block.get("type").and_then(Value::as_str) {
            Some("resource_link" | "resource") => {
                let name = block
                    .get("name")
                    .and_then(Value::as_str)
                    .map_or_else(|| text(block, "uri"), str::to_owned);
                Some(format!("file:{name}"))
            }
            Some(kind @ ("image" | "audio")) => Some(format!("{kind}:{}", text(block, "mimeType"))),
            _ => None,
        })
        .collect()
}

/// `isPersistedTwin`, on the text as sent: the canonical form undoes the
/// composer's wire framing, which is not ported.
pub(crate) fn is_persisted_twin(
    persisted: &ChatMessage,
    live: &ChatMessage,
    seam_aligned: bool,
) -> bool {
    if persisted.role != live.role {
        return false;
    }
    let persisted_text = transcript_text(persisted);
    let persisted_text = persisted_text.trim();
    let live_text = transcript_text(live);
    let live_text = live_text.trim();
    if persisted_text == live_text {
        if persisted_text.is_empty() {
            return persisted.blocks == live.blocks;
        }
        return persisted.role != Role::User || file_evidence(persisted) == file_evidence(live);
    }
    seam_aligned && live.streaming && !live_text.is_empty() && persisted_text.starts_with(live_text)
}

impl State {
    /// `pageCursor`: the host-log seq the next older page ends at. None for a spliced head and
    /// for a live row the host has not stamped, which need the whole transcript.
    pub fn older_cursor(&self, session_id: &str) -> Option<f64> {
        let head = self.messages.get(session_id)?.first()?;
        self.host_position(session_id, head).filter(|_| !head.id.starts_with(SPLICE))
    }

    fn host_position(&self, session_id: &str, message: &ChatMessage) -> Option<f64> {
        let noted = self.book.host_heads.get(session_id).filter(|(id, _)| *id == message.id);
        noted.map(|(_, seq)| *seq).or_else(|| host_seq_of(message))
    }

    /// `first`, a row of a host payload, now starts the window.
    pub(super) fn note_host_head(&mut self, session_id: &str, first: Option<&ChatMessage>) {
        let first = first.filter(|row| !row.id.starts_with(SPLICE));
        if let Some((id, seq)) = first.and_then(|row| Some((row.id.clone(), row.seq.filter(|seq| seq.is_finite())?))) {
            self.book.host_heads.insert(session_id.to_owned(), (id, seq));
        }
    }

    /// `loadOlderMessages`. One load per session at a time.
    pub(crate) fn load_older_messages(
        &mut self,
        session_id: String,
        count: usize,
        fx: &mut Vec<Effect>,
    ) {
        let head = self.messages.get(&session_id).and_then(|list| list.first());
        if head.is_some_and(|head| self.book.at_oldest.get(&session_id) == Some(&head.id)) {
            return;
        }
        if self.book.loading_older.contains(&session_id) {
            return;
        }
        self.book.older_error.remove(&session_id);
        self.read_older(session_id, count, fx);
    }

    /// Asks for the page before the window's head and remembers that head.
    fn read_older(&mut self, session_id: String, count: usize, fx: &mut Vec<Effect>) {
        self.book.loading_older.insert(session_id.clone());
        match self.messages.get(&session_id).and_then(|list| list.first()) {
            Some(head) => self.book.older_from.insert(session_id.clone(), head.id.clone()),
            None => self.book.older_from.remove(&session_id),
        };
        fx.push(Effect::ReadSessionPayload {
            session_id,
            read: PayloadRead::Older { count },
        });
    }

    /// `payload` is one page, cut to end at a head the window no longer starts at: the rows
    /// from there to the head it has now are in neither. The window trimmed that head, or the
    /// chat closed and dropped the record of it. A whole transcript (no `exhausted`) holds any
    /// head.
    fn page_missed_head(&self, session_id: &str, payload: &Value) -> bool {
        let head = self.messages.get(session_id).and_then(|list| list.first());
        payload.get("exhausted").is_some_and(Value::is_boolean)
            && head.is_some_and(|head| self.book.older_from.get(session_id) != Some(&head.id))
    }

    /// The payload read answered. A failed read keeps the current view: the
    /// reader can scroll up again.
    pub(crate) fn on_older_payload(
        &mut self,
        session_id: String,
        count: usize,
        outcome: PayloadReadOutcome,
        fx: &mut Vec<Effect>,
    ) {
        let Ok(Some(payload)) = outcome else {
            self.book.loading_older.remove(&session_id);
            self.book.older_error.insert(session_id);
            return;
        };
        self.book.older_error.remove(&session_id);
        if self.page_missed_head(&session_id, &payload) {
            return self.read_older(session_id, count, fx);
        }
        let head = self.messages.get(&session_id).and_then(|list| list.first());
        if head.is_some_and(|head| !payload_reaches_head(&payload, head)) {
            return fx.push(Effect::ReloadSessionPayload {
                session_id,
                read: Reload::Older {
                    count,
                    cached: payload,
                },
            });
        }
        self.page_older(&session_id, count, &payload, fx);
    }

    /// `reloadSessionPayloadFromHost` answered: its payload, else the cached
    /// one when the host has none. A failed re-read waits for the next
    /// scroll-up rather than page from a stale copy.
    pub(crate) fn on_older_reload(
        &mut self,
        session_id: String,
        count: usize,
        cached: Value,
        outcome: PayloadReadOutcome,
        fx: &mut Vec<Effect>,
    ) {
        match outcome {
            Ok(payload) => {
                let payload = payload.unwrap_or(cached);
                if self.page_missed_head(&session_id, &payload) {
                    return self.read_older(session_id, count, fx);
                }
                self.page_older(&session_id, count, &payload, fx);
            }
            Err(_) => {
                self.book.loading_older.remove(&session_id);
                self.book.older_error.insert(session_id.clone());
                let short: String = session_id.chars().take(8).collect();
                fx.push(Effect::warn(
                    SOURCE,
                    format!(
                        "Host re-read for session {short}… failed; scroll-back waits for the next scroll-up instead of paging from a stale copy"
                    ),
                ));
            }
        }
    }

    /// The page before the window's head, without the bubbles the window
    /// already shows, lands in front of it.
    fn page_older(
        &mut self,
        session_id: &str,
        count: usize,
        payload: &Value,
        fx: &mut Vec<Effect>,
    ) {
        self.book.loading_older.remove(session_id);
        let Some(head) = self
            .messages
            .get(session_id)
            .and_then(|list| list.first())
            .cloned()
        else {
            return;
        };
        if let Some(origin) = super::older_band::splice_origin(&head.id) {
            return self.older_in_source_band(session_id, count, &head, origin, fx);
        }
        let rows: Vec<ChatMessage> = serde_json::from_value(
            payload.get("messages").cloned().unwrap_or(Value::Array(Vec::new())),
        )
        .unwrap_or_default();
        // A head the payload cannot anchor is not the oldest message: the reader can scroll
        // up again (as React's `loadOlderMessages`), so nothing marks the chat at its oldest.
        let Some(oldest) = anchor_index(&rows, &head.id, anchor_host_seq(&head, &rows)) else {
            // A follow-up page ends before the window head. Its rows are older
            // history, not a failed anchor.
            let head_seq = self.host_position(session_id, &head);
            let ends_before = head_seq.is_some_and(|head_seq| {
                rows.iter().filter_map(|message| host_seq_of(message)).all(|seq| seq < head_seq)
            });
            if ends_before {
                let visible = shown_rows(rows);
                if !visible.is_empty() {
                    self.prepend_older(session_id, &head.id, visible, None);
                    self.land_page_calls(session_id, &head.id, payload, f64::INFINITY);
                } else if payload.get("exhausted").and_then(Value::as_bool) == Some(false) {
                    if let Some(before) = head_seq.and_then(|head_seq| {
                        payload
                            .get("messages")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                            .filter_map(|message| message.get("seq").and_then(Value::as_f64))
                            .filter(|seq| seq.is_finite() && *seq < head_seq)
                            .min_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
                    }) {
                        self.book.loading_older.insert(session_id.to_owned());
                        fx.push(Effect::ReadSessionPayload {
                            session_id: session_id.to_owned(),
                            read: PayloadRead::OlderAt { before: before.floor() as u64, count },
                        });
                    }
                } else if payload.get("exhausted").and_then(Value::as_bool) == Some(true) {
                    self.mark_at_oldest(session_id, &head.id);
                }
                return;
            }
            // React's `loadOlderMessages` returns `'failed'` for the same miss,
            // so the transcript can offer Try again.
            self.book.older_error.insert(session_id.to_owned());
            return fx.push(Effect::warn(
                SOURCE,
                format!(
                    "Oldest live message for session {session_id} is not in the persisted payload and could not be anchored by seq; older history will not load"
                ),
            ));
        };
        // Only a head anchored on its renderer seq can leave its persisted
        // twins inside the page under other ids.
        let mut seq_anchored: Option<BTreeSet<String>> = None;
        if rows[oldest].id != head.id {
            fx.push(Effect::warn(
                SOURCE,
                format!(
                    "Oldest live message id for session {session_id} missing from persisted payload; anchored scroll-back by seq at index {oldest}"
                ),
            ));
            if head.host_seq.is_none() {
                seq_anchored = Some(rows.iter().map(|row| row.id.clone()).collect());
            }
        }
        let page = shown_prefix(rows[..oldest].to_vec(), count);
        // At the head of the chat's own band: a switched chat continues into
        // the band spliced before it. A page of only hidden rows is not that
        // head while the host says more stored messages exist.
        if page.is_empty() {
            if payload.get("exhausted").and_then(Value::as_bool) == Some(false) {
                let head_seq = self.host_position(session_id, &head);
                let floor = payload
                    .get("messages")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|message| message.get("seq").and_then(Value::as_f64))
                    .filter(|seq| seq.is_finite() && head_seq.is_none_or(|head| *seq < head))
                    .min_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                if let Some(before) = floor {
                    self.book.loading_older.insert(session_id.to_owned());
                    fx.push(Effect::ReadSessionPayload {
                        session_id: session_id.to_owned(),
                        read: PayloadRead::OlderAt { before: before.floor() as u64, count },
                    });
                }
                return;
            }
            return self.newest_of_previous_band(session_id, count, &head.id, session_id, fx);
        }
        let before = rows[oldest].seq.unwrap_or(f64::INFINITY);
        self.prepend_older(session_id, &head.id, page.to_vec(), seq_anchored);
        self.land_page_calls(session_id, &head.id, payload, before);
    }

    /// The page landed in front of the old head `head_id`: its tool calls up to `before` go
    /// with it. Nothing lands when the page did not.
    fn land_page_calls(&mut self, session_id: &str, head_id: &str, payload: &Value, before: f64) {
        let first = self.messages.get(session_id).and_then(|list| list.first());
        let Some(from) = first.filter(|first| first.id != head_id).map(|first| first.seq) else {
            return;
        };
        let calls = self.page_tool_calls(payload, from, before);
        self.prepend_tool_calls(session_id, calls);
    }

    /// Paging found nothing older than the window head `head_id`.
    pub(super) fn mark_at_oldest(&mut self, session_id: &str, head_id: &str) {
        self.book
            .at_oldest
            .insert(session_id.to_owned(), head_id.to_owned());
    }

    /// Lands `page` in front of the window head `head_id`, without the
    /// bubbles the window already shows, and grows the window's allowance by
    /// what it kept. `seq_anchored` holds the payload's ids when the head
    /// anchored on its renderer seq, so twins under other ids fold too.
    pub(super) fn prepend_older(
        &mut self,
        session_id: &str,
        head_id: &str,
        page: Vec<ChatMessage>,
        seq_anchored: Option<BTreeSet<String>>,
    ) {
        let Some(live) = self.messages.get(session_id) else {
            return;
        };
        // A trim during the reads moved the head: this page no longer abuts it.
        if live.first().map(|head| head.id.as_str()) != Some(head_id) {
            return;
        }
        let live_ids: BTreeSet<&str> = live.iter().map(|m| m.id.as_str()).collect();
        let live_host_seqs: Vec<Option<f64>> = live.iter().map(|m| m.host_seq).collect();
        let mut twin_used = vec![false; live.len()];
        let mut kept: Vec<ChatMessage> = Vec::new();
        for (from_end, candidate) in page.iter().rev().enumerate() {
            if live_ids.contains(candidate.id.as_str()) {
                continue;
            }
            if let Some(persisted) = &seq_anchored {
                if candidate.seq.is_some() && live_host_seqs.contains(&candidate.seq) {
                    continue;
                }
                let twin = live.iter().enumerate().position(|(index, message)| {
                    let gap = (live.len() - 1 - index).checked_sub(from_end);
                    !twin_used[index]
                        && message.host_seq.is_none()
                        && !persisted.contains(&message.id)
                        && !message.id.starts_with(SPLICE)
                        && is_persisted_twin(
                            candidate,
                            message,
                            gap.is_some_and(|gap| gap <= TWIN_SEAM_SLACK),
                        )
                });
                if let Some(twin) = twin {
                    twin_used[twin] = true;
                    continue;
                }
            }
            kept.push(candidate.clone());
        }
        if kept.is_empty() {
            return;
        }
        kept.reverse();
        self.note_host_head(session_id, kept.first());
        *self
            .book
            .backfill_counts
            .entry(session_id.to_owned())
            .or_default() += kept.len();
        let list = self.messages.get_mut(session_id).expect("read above");
        kept.append(list);
        *list = kept;
    }
}
