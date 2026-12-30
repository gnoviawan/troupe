//! Scroll-back past a switched chat's own head (`slices/switch-seam.ts`): a
//! head inside a band an in-chat switch spliced pages on from that band's
//! source log (`olderInSourceBand`), and the head of a band continues into the
//! newest page of the band spliced before it (`newestOfPreviousBand`), hop by
//! hop along the separators the splices left. Each source read is the host's
//! re-read first, then the cached copy (`loadFreshSourcePayload`), except the
//! band's own log, which is read cached first and fresh only on a miss.
//!
//! A chat opened with `one_earlier` has a band only for the newest chat it goes on from. The chat
//! before that one has just its separator, and each page that lands from such a chat leaves the
//! separator of the next one (`leave_next_separator`), so the reader gets to all of them.

use serde_json::{Value, json};

use super::history_install::{max_payload_seq, renderable_rows};
use super::js;
use super::older::anchor_index;
use super::reopen_switch::restored_switches;
use super::splice::SPLICE_PREFIX;
use super::types::ChatMessage;
use super::window::{PayloadRead, PayloadReadOutcome, Reload};
use super::{Effect, State};

const SOURCE: &str = "acp.loadOlderMessages";
const SPLICE_SOURCE: &str = "acp.switchAgent.splice";

/// `SpliceOrigin`: the session a spliced row came from, its id there, and
/// the prefixes every hop stamped on it (`switch-splice:B:switch-splice:A:`).
#[derive(Clone, Debug, PartialEq)]
pub struct SpliceOrigin {
    pub source_id: String,
    pub original_id: String,
    pub prefix: String,
}

/// `spliceOrigin`: the innermost source owns the row.
pub fn splice_origin(id: &str) -> Option<SpliceOrigin> {
    let mut origin = None;
    let mut prefix = String::new();
    let mut rest = id;
    while let Some(after) = rest.strip_prefix(SPLICE_PREFIX) {
        let Some(end) = after.find(':') else { break };
        prefix.push_str(&rest[..SPLICE_PREFIX.len() + end + 1]);
        let original = &after[end + 1..];
        origin = Some(SpliceOrigin {
            source_id: after[..end].to_owned(),
            original_id: original.to_owned(),
            prefix: prefix.clone(),
        });
        rest = original;
    }
    origin
}

/// `restampBand`: source rows as the splice installed their band.
fn restamp_band(rows: &[ChatMessage], prefix: &str, seq_offset: f64) -> Vec<ChatMessage> {
    rows.iter()
        .map(|row| ChatMessage {
            id: format!("{prefix}{}", row.id),
            seq: Some(row.seq.unwrap_or(0.0) + seq_offset),
            ..row.clone()
        })
        .collect()
}

/// The separator a splice left before `successor`'s band.
fn separator_before<'s>(switches: &'s [Value], successor: &str) -> Option<&'s Value> {
    switches.iter().find(|record| {
        record.get("newSessionId").and_then(Value::as_str) == Some(successor)
            && record
                .get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| id.starts_with(SPLICE_PREFIX))
    })
}

/// Marks a separator whose band is read as the reader gets there, its tool calls with it.
const READS_ON: &str = "readsOn";

pub(super) fn reads_on(separator: &mut Value) {
    separator[READS_ON] = json!(true);
}

/// Whether what stands before `separator` may not have been read yet.
pub fn does_read_on(separator: &Value) -> bool {
    separator.get(READS_ON).is_some_and(js::truthy)
}

/// What a source knows of the separator behind its band, in the place that this chat gave it.
fn known_separator(own: &Value, placed: &Value) -> Value {
    let mut known = own.clone();
    for key in ["id", "seq", "newSessionId", READS_ON] {
        known[key] = placed[key].clone();
    }
    known
}

/// Where a band read stands.
#[derive(Clone, Debug, PartialEq)]
pub enum BandRead {
    /// `olderInSourceBand`: the page before the head inside `origin`'s band,
    /// `fresh` once the cached copy missed it.
    Source { origin: SpliceOrigin, fresh: bool },
    /// A hop of `newestOfPreviousBand`: the band spliced before `successor`'s,
    /// from `origin`'s log, which `separator_seq` places. `cached` once the
    /// host's re-read had nothing.
    Previous {
        successor: String,
        origin: SpliceOrigin,
        separator_seq: f64,
        visited: Vec<String>,
        cached: bool,
    },
}

/// A band read of `target`'s scroll-back, from the window head `head_id`.
#[derive(Clone, Debug, PartialEq)]
pub struct OlderBand {
    pub target: String,
    pub count: usize,
    pub head_id: String,
    pub band: BandRead,
}

impl State {
    /// The window's head sits in a spliced band: read its source's log.
    pub(super) fn older_in_source_band(&mut self, target: &str, count: usize, head: &ChatMessage, origin: SpliceOrigin, fx: &mut Vec<Effect>) {
        self.book.loading_older.insert(target.to_owned());
        fx.push(Effect::ReadSessionPayload {
            session_id: origin.source_id.clone(),
            read: PayloadRead::OlderBand(Box::new(OlderBand {
                target: target.to_owned(),
                count,
                head_id: head.id.clone(),
                band: BandRead::Source { origin, fresh: false },
            })),
        });
    }

    /// At the head of `band_session`'s band: page on into the band before it.
    pub(super) fn newest_of_previous_band(&mut self, target: &str, count: usize, head_id: &str, band_session: &str, fx: &mut Vec<Effect>) {
        let visited = vec![target.to_owned(), band_session.to_owned()];
        self.previous_hop(target, count, head_id, band_session.to_owned(), visited, fx);
    }

    fn previous_hop(&mut self, target: &str, count: usize, head_id: &str, successor: String, mut visited: Vec<String>, fx: &mut Vec<Effect>) {
        let switches = self.agent_switches.get(target).map_or(&[][..], Vec::as_slice);
        let Some(separator) = separator_before(switches, &successor) else {
            self.mark_at_oldest(target, head_id);
            return self.older_done(target);
        };
        let origin = separator.get("id").and_then(Value::as_str).and_then(splice_origin);
        let Some(origin) = origin.filter(|origin| !visited.contains(&origin.source_id)) else {
            self.mark_at_oldest(target, head_id);
            return self.older_done(target);
        };
        let separator_seq = js::finite(separator.get("seq")).unwrap_or(0.0);
        visited.push(origin.source_id.clone());
        self.book.loading_older.insert(target.to_owned());
        fx.push(Effect::ReloadSessionPayload {
            session_id: origin.source_id.clone(),
            read: Reload::OlderBand(Box::new(OlderBand {
                target: target.to_owned(),
                count,
                head_id: head_id.to_owned(),
                band: BandRead::Previous { successor, origin, separator_seq, visited, cached: false },
            })),
        });
    }

    fn older_done(&mut self, target: &str) {
        self.book.loading_older.remove(target);
    }

    /// The band's source could not be read or placed: the reader gets Try again.
    fn older_band_failed(&mut self, target: &str) {
        self.older_done(target);
        self.book.older_error.insert(target.to_owned());
    }

    /// The host's re-read of a band source answered.
    pub(crate) fn on_band_reload(&mut self, read: OlderBand, outcome: PayloadReadOutcome, fx: &mut Vec<Effect>) {
        let outcome = match outcome {
            Ok(Some(payload)) => return self.on_band_payload(read, Some(payload), fx),
            other => other,
        };
        let mut read = read;
        let BandRead::Previous { origin, cached, .. } = &mut read.band else {
            return self.on_band_payload(read, None, fx);
        };
        let session_id = origin.source_id.clone();
        if let Err(message) = outcome {
            fx.push(Effect::warn(
                SPLICE_SOURCE,
                format!("Host re-read of switch source {session_id} failed; using the cached copy if there is one: {message}"),
            ));
        }
        *cached = true;
        fx.push(Effect::ReadSessionPayload { session_id, read: PayloadRead::OlderBand(Box::new(read)) });
    }

    /// A band source's payload, `None` when it could not be read.
    pub(crate) fn on_band_payload(&mut self, read: OlderBand, payload: Option<Value>, fx: &mut Vec<Effect>) {
        let OlderBand { target, count, head_id, band } = read;
        // A trim, a close or another page moved the head meanwhile: this read no longer abuts it.
        let head = self.messages.get(&target).and_then(|list| list.first()).filter(|head| head.id == head_id).cloned();
        let Some(head) = head else { return self.older_done(&target) };
        match band {
            BandRead::Source { origin, fresh } => {
                let rows = payload.as_ref().map(renderable_rows).unwrap_or_default();
                let Some(index) = anchor_index(&rows, &origin.original_id, head.host_seq) else {
                    if !fresh {
                        // `loadFreshSourcePayload`: the host's copy may hold rows the cache lacks.
                        return fx.push(Effect::ReloadSessionPayload {
                            session_id: origin.source_id.clone(),
                            read: Reload::OlderBand(Box::new(OlderBand {
                                target,
                                count,
                                head_id,
                                band: BandRead::Source { origin, fresh: true },
                            })),
                        });
                    }
                    fx.push(Effect::warn(
                        SOURCE,
                        format!(
                            "Spliced head of switch source {} is not in that session's log; older history will not load",
                            origin.source_id
                        ),
                    ));
                    return self.older_band_failed(&target);
                };
                let anchor_seq = rows[index].seq.unwrap_or(0.0);
                let head_seq = head.seq.unwrap_or(0.0);
                let mut page = restamp_band(&rows[index.saturating_sub(count)..index], &origin.prefix, head_seq - anchor_seq);
                // A live-spliced band keeps its bubbles' renderer seqs while the source log spaces
                // them by host seq; a page that would sink below the band's separator packs right
                // under the head instead.
                let switches = self.agent_switches.get(&target).map_or(&[][..], Vec::as_slice);
                let floor = separator_before(switches, &origin.source_id).and_then(|sw| js::finite(sw.get("seq")));
                if let Some(floor) = floor
                    && page.first().is_some_and(|first| first.seq.unwrap_or(0.0) <= floor)
                {
                    let len = page.len();
                    for (n, row) in page.iter_mut().enumerate() {
                        row.seq = Some(head_seq - (len - n) as f64);
                    }
                }
                if page.is_empty() {
                    return self.newest_of_previous_band(&target, count, &head_id, &origin.source_id, fx);
                }
                self.older_done(&target);
                let from = page[0].seq;
                self.prepend_older(&target, &head_id, page, None);
                if let Some(payload) = payload.filter(|_| self.band_reads_on(&target, &origin)) {
                    self.land_band_calls(&target, &origin, &payload, head_seq - anchor_seq, from, head_seq);
                }
            }
            BandRead::Previous { successor, origin, separator_seq, visited, cached } => {
                let Some(payload) = payload else {
                    if !cached {
                        let session_id = origin.source_id.clone();
                        let band = BandRead::Previous { successor, origin, separator_seq, visited, cached: true };
                        return fx.push(Effect::ReadSessionPayload {
                            session_id,
                            read: PayloadRead::OlderBand(Box::new(OlderBand { target, count, head_id, band })),
                        });
                    }
                    fx.push(Effect::info(
                        SOURCE,
                        format!(
                            "Scroll-back for session {target} stopped: switch source {} payload unavailable",
                            origin.source_id
                        ),
                    ));
                    return self.older_band_failed(&target);
                };
                let rows = renderable_rows(&payload);
                let own = restored_switches(&payload)
                    .into_iter()
                    .find(|sw| sw.get("newSessionId").and_then(Value::as_str) == Some(successor.as_str()));
                let own_seq = own.as_ref().and_then(|sw| js::finite(sw.get("seq")));
                let seq_offset = separator_seq - own_seq.unwrap_or_else(|| max_payload_seq(&payload) + 1.0);
                let reads_on = self.band_reads_on(&target, &origin);
                if reads_on {
                    self.leave_next_separator(&target, &origin, own.as_ref(), &payload, seq_offset);
                }
                if rows.is_empty() {
                    return self.previous_hop(&target, count, &head_id, origin.source_id, visited, fx);
                }
                let page = restamp_band(&rows[rows.len().saturating_sub(count)..], &origin.prefix, seq_offset);
                self.older_done(&target);
                let from = page[0].seq;
                self.prepend_older(&target, &head_id, page, None);
                if reads_on {
                    self.land_band_calls(&target, &origin, &payload, seq_offset, from, separator_seq);
                }
            }
        }
    }

    /// Whether the band of `origin` came, or comes, as the reader gets there.
    fn band_reads_on(&self, target: &str, origin: &SpliceOrigin) -> bool {
        let behind = |record: &&Value| {
            let id = record.get("id").and_then(Value::as_str).and_then(splice_origin);
            id.is_some_and(|id| id.prefix == origin.prefix)
        };
        self.agent_switches.get(target).is_some_and(|switches| switches.iter().filter(behind).any(does_read_on))
    }

    /// `origin`'s log is here: the separator behind its band says what the log says of it (`own`), and
    /// the chat that `origin` goes on from gets a separator in front of everything.
    fn leave_next_separator(&mut self, target: &str, origin: &SpliceOrigin, own: Option<&Value>, payload: &Value, seq_offset: f64) {
        let source = origin.source_id.as_str();
        let next = payload.pointer("/metadata/continuedFrom").and_then(Value::as_str);
        let marker = next.map(|next| self.fabricated_marker(next, source, payload));
        let Some(switches) = self.agent_switches.get_mut(target) else { return };
        let of_origin = |record: &Value| {
            record.get("id").and_then(Value::as_str).and_then(splice_origin).is_some_and(|id| id.prefix == origin.prefix)
        };
        if let (Some(own), Some(placed)) = (own, switches.iter_mut().find(|record| of_origin(record) && does_read_on(record))) {
            *placed = known_separator(own, placed);
        }
        let (Some(next), Some(mut marker)) = (next, marker) else { return };
        // A band has a separator in front of it already, and so has a chain that comes back to itself.
        let is_known = next == source || next == target || separator_before(switches, next).is_some();
        if is_known || separator_before(switches, source).is_some() {
            return;
        }
        let nested = &origin.prefix[..origin.prefix.len() - SPLICE_PREFIX.len() - source.len() - 1];
        let first = switches.iter().filter_map(|record| js::finite(record.get("seq"))).fold(seq_offset, f64::min);
        marker["id"] = json!(format!("{nested}{SPLICE_PREFIX}{next}:switch:fabricated:1"));
        marker["seq"] = json!(first - 1.0);
        reads_on(&mut marker);
        switches.insert(0, marker);
    }

    /// The tool calls of `origin`'s log from `from` up to `before`, both as the window counts, go with
    /// the page that landed.
    fn land_band_calls(&mut self, target: &str, origin: &SpliceOrigin, payload: &Value, seq_offset: f64, from: Option<f64>, before: f64) {
        let mut calls = self.page_tool_calls(payload, from.map(|from| from - seq_offset), before - seq_offset);
        for call in &mut calls {
            let id = format!("{}{}", origin.prefix, js::string_of(call.get("toolCallId")));
            let seq = js::finite(call.get("seq")).unwrap_or(0.0) + seq_offset;
            call.insert("toolCallId".into(), json!(id));
            call.insert("seq".into(), json!(seq));
        }
        self.prepend_tool_calls(target, calls);
    }
}

#[cfg(test)]
#[path = "older_band_tests.rs"]
mod tests;
