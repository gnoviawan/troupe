//! Bounded reads behind the tail payload (#2251).
//!
//! A long chat's `tool-calls.jsonl` can hold hundreds of thousands of
//! records. The tail payload needs from it only (a) the session-wide
//! file-change summaries and (b) where its `tool_call`s sit, as fold
//! boundaries for the message window. [`scan_tool_log`] streams the log once,
//! line by line, with a light parse that materializes only the few fields the
//! summary fold reads: a tool's (often huge) `content` is tokenized, never
//! built, and a subagent dispatch's content is re-read from its line at the
//! end. Memory stays at the summary state plus a 16-byte [`ToolEntry`] per
//! record instead of the whole log as `serde_json::Value`s.
//!
//! [`scan_messages_log`] is the matching pass over `messages.jsonl` for the
//! rare tail that must reproduce the full payload: it validates every line
//! like `load_jsonl` and indexes each record by seq and kind (a 32-byte
//! [`MessageEntry`] per record), so only the records the payload needs are
//! parsed in full.

use std::fmt;
use std::io::{BufRead, Read, Seek, SeekFrom};

use serde::de::{self, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::Deserializer;

use super::*;
use crate::acp::session_payload::{SummaryContent, ToolSummaryFields, ToolSummaryFolder};

/// One record of `tool-calls.jsonl`, in seq order.
#[derive(Debug, Clone, Copy)]
pub(super) struct ToolEntry {
    pub(super) seq: u64,
    /// A `tool_call` (a fold boundary); anything else in the tool log is
    /// transparent to the message fold.
    pub(super) tool_call: bool,
}

/// Result of [`scan_tool_log`].
pub(super) struct ToolLogScan {
    /// Every record, seq-ascending (the file order, which the scan checks).
    pub(super) entries: Vec<ToolEntry>,
    /// The session-wide summaries, folded in seq order.
    pub(super) summaries: Vec<crate::acp::session_payload::MaterializedToolCallSummary>,
    /// Lines parsed (light parse) by the scan.
    pub(super) parsed: usize,
}

impl ToolLogScan {
    pub(super) fn contains_seq(&self, seq: u64) -> bool {
        self.entries
            .binary_search_by_key(&seq, |entry| entry.seq)
            .is_ok()
    }

    /// The newest `tool_call` older than `seq`.
    pub(super) fn tool_call_before(&self, seq: u64) -> Option<u64> {
        let end = self.entries.partition_point(|entry| entry.seq < seq);
        self.entries[..end]
            .iter()
            .rev()
            .find(|entry| entry.tool_call)
            .map(|entry| entry.seq)
    }
}

/// What [`scan_tool_log`] found.
pub(super) enum ToolLogOutcome {
    Scanned(ToolLogScan),
    /// The file is not in strictly ascending seq order (or holds seq 0):
    /// the caller must take the full-replay path, which sorts and validates
    /// the whole log exactly as before.
    Unordered,
}

/// Stream `tool-calls.jsonl` once. Fails like `load_jsonl(path, _, false)`:
/// a missing file is an I/O error, and an unparseable line (a torn final
/// line included) or a foreign session/schema record is `CorruptSession`.
/// `extra` holds tool-log records that live in `messages.jsonl` (subagent
/// text written before #1688); they are folded in at their seq.
pub(super) fn scan_tool_log(
    path: &Path,
    session_id: &str,
    extra: &[PersistedEventRecord],
) -> Result<ToolLogOutcome> {
    let file = fs::File::open(path)?;
    let mut reader = io::BufReader::with_capacity(256 * 1024, file);
    let mut folder = ToolSummaryFolder::default();
    let mut entries = Vec::new();
    let mut extra = extra.iter().peekable();
    let mut line = Vec::new();
    let mut offset = 0u64;
    let mut previous = 0u64;
    let mut parsed = 0usize;
    loop {
        line.clear();
        let read = reader.read_until(b'\n', &mut line)?;
        if read == 0 {
            break;
        }
        let line_offset = offset;
        offset += read as u64;
        if line.last() == Some(&b'\n') {
            line.pop();
        }
        if line.is_empty() {
            continue;
        }
        parsed += 1;
        let record = parse_lite(&line, session_id)?;
        if record.seq == 0 || record.seq <= previous {
            return Ok(ToolLogOutcome::Unordered);
        }
        previous = record.seq;
        while let Some(earlier) = extra.next_if(|earlier| earlier.seq < record.seq) {
            folder.push_record(earlier);
        }
        entries.push(ToolEntry {
            seq: record.seq,
            tool_call: record.type_ == "tool_call",
        });
        record.fold_into(&mut folder, line_offset, line.len() as u64);
    }
    for earlier in extra {
        folder.push_record(earlier);
    }
    // Only subagent dispatches emit content: re-read just their lines.
    let mut file = reader.into_inner();
    folder.resolve_dispatch_content(|offset, len, key| {
        let mut bytes = vec![0u8; len as usize];
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(&mut bytes)?;
        let record: PersistedEventRecord = serde_json::from_slice(&bytes)?;
        note_full_parses(session_id, 1);
        Ok::<_, SessionPersistenceError>(
            record
                .payload
                .get(key)
                .and_then(|tool| tool.get("content"))
                .cloned(),
        )
    })?;
    Ok(ToolLogOutcome::Scanned(ToolLogScan {
        entries,
        summaries: folder.finish(),
        parsed,
    }))
}

/// How a `messages.jsonl` record matters to a full-equivalent tail payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MessageKind {
    /// `user_prompt`: resets the message fold and opens the turn suffix the
    /// open-turn fold reads.
    TurnStart,
    /// `agent_switch`: a [`MessageKind::TurnStart`] that also yields a
    /// switch marker.
    Switch,
    /// `tool_call` (a legacy log may hold one): resets the message fold.
    ToolCall,
    PromptComplete,
    CommandsUpdate,
    Controls,
    Other,
}

impl MessageKind {
    pub(super) fn starts_turn(self) -> bool {
        matches!(self, MessageKind::TurnStart | MessageKind::Switch)
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct MessageEntry {
    pub(super) seq: u64,
    pub(super) offset: u64,
    pub(super) len: u64,
    pub(super) kind: MessageKind,
}

/// Result of [`scan_messages_log`].
pub(super) struct MessagesLogScan {
    /// Every record, sorted by seq (seqs are checked unique and non-zero).
    pub(super) entries: Vec<MessageEntry>,
    /// Records of the tool log found in this file, parsed, seq-sorted.
    pub(super) tool_log_records: Vec<PersistedEventRecord>,
    pub(super) parsed: usize,
}

static PARENT_TOOL_CALL_NEEDLE: std::sync::LazyLock<memchr::memmem::Finder<'static>> =
    std::sync::LazyLock::new(|| memchr::memmem::Finder::new(b"\"parentToolCallId\""));

/// Whether a `message_chunk` line may carry a `parentToolCallId` key: the
/// literal key, or any `\u` escape (a key spelled with escapes decodes to
/// the same name, so such a line is parsed in full to decide).
fn may_have_parent_tool_call(line: &[u8]) -> bool {
    PARENT_TOOL_CALL_NEEDLE.find(line).is_some() || memchr::memmem::find(line, b"\\u").is_some()
}

/// Validate and index every line of `messages.jsonl` the way
/// `load_jsonl(path, _, false)` + `validate_and_sort` would accept them,
/// parsing only envelopes (and the rare candidate tool-log record).
pub(super) fn scan_messages_log(path: &Path, session_id: &str) -> Result<MessagesLogScan> {
    let file = fs::File::open(path)?;
    let mut reader = io::BufReader::with_capacity(256 * 1024, file);
    let mut entries = Vec::new();
    let mut tool_log_records = Vec::new();
    let mut line = Vec::new();
    let mut offset = 0u64;
    let mut parsed = 0usize;
    loop {
        line.clear();
        let read = reader.read_until(b'\n', &mut line)?;
        if read == 0 {
            break;
        }
        let line_offset = offset;
        offset += read as u64;
        if line.last() == Some(&b'\n') {
            line.pop();
        }
        if line.is_empty() {
            continue;
        }
        parsed += 1;
        let probe = parse_probe(&line, session_id)?;
        let kind = match probe.type_.as_str() {
            "user_prompt" => MessageKind::TurnStart,
            "agent_switch" => MessageKind::Switch,
            "tool_call" => MessageKind::ToolCall,
            "prompt_complete" => MessageKind::PromptComplete,
            "commands_update" => MessageKind::CommandsUpdate,
            type_ if crate::acp::session_payload::CONTROLS_RECORD_TYPES.contains(&type_) => {
                MessageKind::Controls
            }
            _ => MessageKind::Other,
        };
        let maybe_tool_log = matches!(probe.type_.as_str(), "tool_call" | "tool_call_update")
            || (probe.type_ == "message_chunk" && may_have_parent_tool_call(&line));
        if maybe_tool_log {
            let record: PersistedEventRecord = serde_json::from_slice(&line)
                .map_err(|_| SessionPersistenceError::CorruptSession)?;
            note_full_parses(session_id, 1);
            if is_tool_log_record(&record.type_, &record.payload) {
                tool_log_records.push(record);
            }
        }
        entries.push(MessageEntry {
            seq: probe.seq,
            offset: line_offset,
            len: line.len() as u64,
            kind,
        });
    }
    entries.sort_by_key(|entry| entry.seq);
    let mut previous = 0;
    for entry in &entries {
        if entry.seq == 0 || entry.seq <= previous {
            return Err(SessionPersistenceError::CorruptSession);
        }
        previous = entry.seq;
    }
    tool_log_records.sort_by_key(|record| record.seq);
    Ok(MessagesLogScan {
        entries,
        tool_log_records,
        parsed,
    })
}

/// `validate_and_sort` across both logs: no seq in both. Both slices are
/// seq-ascending.
pub(super) fn check_logs_disjoint(messages: &[MessageEntry], tools: &[ToolEntry]) -> Result<()> {
    let (mut m, mut t) = (messages.iter().peekable(), tools.iter().peekable());
    while let (Some(message), Some(tool)) = (m.peek(), t.peek()) {
        match message.seq.cmp(&tool.seq) {
            std::cmp::Ordering::Less => {
                m.next();
            }
            std::cmp::Ordering::Greater => {
                t.next();
            }
            std::cmp::Ordering::Equal => return Err(SessionPersistenceError::CorruptSession),
        }
    }
    Ok(())
}

/// Parse the given `messages.jsonl` entries in full, in entry order.
pub(super) fn read_message_records(
    path: &Path,
    session_id: &str,
    entries: impl IntoIterator<Item = MessageEntry>,
) -> Result<Vec<PersistedEventRecord>> {
    let mut file = fs::File::open(path)?;
    let mut records = Vec::new();
    let mut bytes = Vec::new();
    for entry in entries {
        bytes.resize(entry.len as usize, 0);
        file.seek(SeekFrom::Start(entry.offset))?;
        file.read_exact(&mut bytes)?;
        match serde_json::from_slice::<PersistedEventRecord>(&bytes) {
            Ok(record)
                if record.schema_version == SESSION_SCHEMA_VERSION
                    && record.session_id == session_id
                    && record.seq == entry.seq =>
            {
                records.push(record);
            }
            // The file changed under the scan: fail closed like a corrupt read.
            _ => return Err(SessionPersistenceError::CorruptSession),
        }
    }
    Ok(records)
}

/// A light-parse failure is `CorruptSession`, exactly when a full
/// `PersistedEventRecord` parse would fail. The line is checked as UTF-8
/// first because skipped strings are only tokenized; the one remaining
/// difference is a lone `\u` surrogate escape (or an out-of-range float)
/// inside a skipped field, which no writer produces.
fn checked_str(line: &[u8]) -> Result<&str> {
    std::str::from_utf8(line).map_err(|_| SessionPersistenceError::CorruptSession)
}

fn parse_lite(line: &[u8], session_id: &str) -> Result<LiteRecord> {
    match serde_json::from_str::<LiteRecord>(checked_str(line)?) {
        Ok(record)
            if record.schema_version == SESSION_SCHEMA_VERSION
                && record.session_id == session_id =>
        {
            Ok(record)
        }
        _ => Err(SessionPersistenceError::CorruptSession),
    }
}

fn parse_probe(line: &[u8], session_id: &str) -> Result<Envelope> {
    match serde_json::from_str::<Envelope>(checked_str(line)?) {
        Ok(record)
            if record.schema_version == SESSION_SCHEMA_VERSION
                && record.session_id == session_id =>
        {
            Ok(record)
        }
        _ => Err(SessionPersistenceError::CorruptSession),
    }
}

/// A record envelope with the payload tokenized only. Same required fields
/// as `PersistedEventRecord`, so it rejects the same lines.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Envelope {
    schema_version: u32,
    session_id: String,
    seq: u64,
    #[serde(rename = "type")]
    type_: String,
    #[serde(rename = "recordedAt")]
    _recorded_at: u64,
    #[serde(rename = "payload")]
    _payload: AnyValue,
}

/// A record of the tool log with only what the summary fold reads.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LiteRecord {
    schema_version: u32,
    session_id: String,
    seq: u64,
    #[serde(rename = "type")]
    type_: String,
    recorded_at: u64,
    payload: LitePayload,
}

impl LiteRecord {
    fn fold_into(self, folder: &mut ToolSummaryFolder, offset: u64, len: u64) {
        let (key, tool) = match self.type_.as_str() {
            "tool_call" => ("toolCall", self.payload.tool_call),
            "tool_call_update" => ("update", self.payload.update),
            "message_chunk" => {
                // The fold reads only these keys of a subagent chunk.
                let mut payload = serde_json::Map::new();
                for (name, value) in [
                    ("role", self.payload.role),
                    ("sender", self.payload.sender),
                    ("parentToolCallId", self.payload.parent_tool_call_id),
                    ("messageId", self.payload.message_id),
                    ("content", self.payload.content),
                ] {
                    if let Some(value) = value {
                        payload.insert(name.to_string(), value);
                    }
                }
                folder.push_record(&PersistedEventRecord {
                    schema_version: self.schema_version,
                    session_id: self.session_id,
                    seq: self.seq,
                    type_: self.type_,
                    recorded_at: self.recorded_at,
                    payload: Value::Object(payload),
                });
                return;
            }
            _ => return,
        };
        let Some(tool) = tool else {
            return;
        };
        let Some(tool_call_id) = tool.tool_call_id.as_ref().and_then(Value::as_str) else {
            return;
        };
        folder.push_tool(
            key == "toolCall",
            ToolSummaryFields {
                tool_call_id,
                kind: tool.kind.as_ref(),
                status: tool.status.as_ref(),
                locations: tool.locations.as_ref(),
                diff_stat: tool.diff_stat.as_ref(),
                title: tool.title.as_ref(),
                plan_tool: tool.plan_tool,
                content: tool
                    .content_is_array
                    .then_some(SummaryContent::Line { offset, len, key }),
                meta: tool.meta.as_ref(),
            },
            self.seq,
            self.recorded_at,
        );
    }
}

/// `payload` of a tool-log record. Any JSON value is accepted (as a `Value`
/// payload would be); only an object yields fields, and a repeated key keeps
/// its last value, matching `Value::get`.
#[derive(Default)]
struct LitePayload {
    /// `Some` only when `toolCall` is an object.
    tool_call: Option<LiteTool>,
    update: Option<LiteTool>,
    role: Option<Value>,
    sender: Option<Value>,
    parent_tool_call_id: Option<Value>,
    message_id: Option<Value>,
    content: Option<Value>,
}

/// A `toolCall`/`update` object, light.
#[derive(Default)]
struct LiteTool {
    tool_call_id: Option<Value>,
    kind: Option<Value>,
    status: Option<Value>,
    locations: Option<Value>,
    diff_stat: Option<Value>,
    title: Option<Value>,
    plan_tool: bool,
    /// The last `content` key holds an array.
    content_is_array: bool,
    meta: Option<Value>,
}

/// Visitor arms for every non-object JSON value: consume it, yield `$value`.
macro_rules! non_object_arms {
    ($out:ty, $value:expr) => {
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> std::result::Result<$out, A::Error> {
            while seq.next_element::<IgnoredAny>()?.is_some() {}
            Ok($value)
        }
        fn visit_unit<E: de::Error>(self) -> std::result::Result<$out, E> {
            Ok($value)
        }
        fn visit_bool<E: de::Error>(self, _: bool) -> std::result::Result<$out, E> {
            Ok($value)
        }
        fn visit_i64<E: de::Error>(self, _: i64) -> std::result::Result<$out, E> {
            Ok($value)
        }
        fn visit_u64<E: de::Error>(self, _: u64) -> std::result::Result<$out, E> {
            Ok($value)
        }
        fn visit_f64<E: de::Error>(self, _: f64) -> std::result::Result<$out, E> {
            Ok($value)
        }
        fn visit_str<E: de::Error>(self, _: &str) -> std::result::Result<$out, E> {
            Ok($value)
        }
    };
}

/// Any JSON value, tokenized and dropped.
struct AnyValue;

impl<'de> de::Deserialize<'de> for AnyValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        IgnoredAny::deserialize(deserializer).map(|_| AnyValue)
    }
}

impl<'de> de::Deserialize<'de> for LitePayload {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct PayloadVisitor;
        impl<'de> Visitor<'de> for PayloadVisitor {
            type Value = LitePayload;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a JSON value")
            }

            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<LitePayload, A::Error> {
                let mut payload = LitePayload::default();
                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "toolCall" => payload.tool_call = map.next_value::<MaybeTool>()?.0,
                        "update" => payload.update = map.next_value::<MaybeTool>()?.0,
                        "role" => payload.role = Some(map.next_value()?),
                        "sender" => payload.sender = Some(map.next_value()?),
                        "parentToolCallId" => payload.parent_tool_call_id = Some(map.next_value()?),
                        "messageId" => payload.message_id = Some(map.next_value()?),
                        "content" => payload.content = Some(map.next_value()?),
                        _ => {
                            map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(payload)
            }

            non_object_arms!(LitePayload, LitePayload::default());
        }
        deserializer.deserialize_any(PayloadVisitor)
    }
}

/// `Some` for an object, `None` (consumed) for any other value.
struct MaybeTool(Option<LiteTool>);

impl<'de> de::Deserialize<'de> for MaybeTool {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct ToolVisitor;
        impl<'de> Visitor<'de> for ToolVisitor {
            type Value = MaybeTool;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a JSON value")
            }

            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<MaybeTool, A::Error> {
                let mut tool = LiteTool::default();
                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "toolCallId" => tool.tool_call_id = Some(map.next_value()?),
                        "kind" => tool.kind = Some(map.next_value()?),
                        "status" => tool.status = Some(map.next_value()?),
                        "locations" => tool.locations = Some(map.next_value()?),
                        "diffStat" => tool.diff_stat = Some(map.next_value()?),
                        "title" => tool.title = Some(map.next_value()?),
                        "planTool" => {
                            tool.plan_tool = map.next_value::<Value>()?.as_bool() == Some(true);
                        }
                        "_meta" => tool.meta = Some(map.next_value()?),
                        "content" => tool.content_is_array = map.next_value::<IsArray>()?.0,
                        _ => {
                            map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(MaybeTool(Some(tool)))
            }

            non_object_arms!(MaybeTool, MaybeTool(None));
        }
        deserializer.deserialize_any(ToolVisitor)
    }
}

/// Whether a value is an array; its contents are tokenized, never built.
struct IsArray(bool);

impl<'de> de::Deserialize<'de> for IsArray {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct ArrayVisitor;
        impl<'de> Visitor<'de> for ArrayVisitor {
            type Value = IsArray;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a JSON value")
            }

            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> std::result::Result<IsArray, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(IsArray(true))
            }

            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<IsArray, A::Error> {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(IsArray(false))
            }

            fn visit_unit<E: de::Error>(self) -> std::result::Result<IsArray, E> {
                Ok(IsArray(false))
            }
            fn visit_bool<E: de::Error>(self, _: bool) -> std::result::Result<IsArray, E> {
                Ok(IsArray(false))
            }
            fn visit_i64<E: de::Error>(self, _: i64) -> std::result::Result<IsArray, E> {
                Ok(IsArray(false))
            }
            fn visit_u64<E: de::Error>(self, _: u64) -> std::result::Result<IsArray, E> {
                Ok(IsArray(false))
            }
            fn visit_f64<E: de::Error>(self, _: f64) -> std::result::Result<IsArray, E> {
                Ok(IsArray(false))
            }
            fn visit_str<E: de::Error>(self, _: &str) -> std::result::Result<IsArray, E> {
                Ok(IsArray(false))
            }
        }
        deserializer.deserialize_any(ArrayVisitor)
    }
}

/// How [`SessionPersistence::bounded_tail`] answered.
pub(crate) enum BoundedTail {
    /// The message window's payload; `commands`/`controls` still come from
    /// the session caches, as on the window path before #2251.
    Window(MaterializedSessionPayload),
    /// The full payload's last `limit` messages (the old fallback to a full
    /// materialize), complete.
    Full(MaterializedSessionPayload),
    /// The old deepen-ceiling fallback: the full replay's payload, with
    /// `commands`/`controls` from the caches.
    Ceiling(MaterializedSessionPayload),
    /// The tool log is out of seq order: compute the legacy way.
    Legacy,
}

use crate::acp::session_payload::{materialize_session_payload, MaterializedSessionPayload};

/// A seq-only record standing in for a tool-log record in a fold: the
/// message fold reads only a `tool_call`'s type, and the payload metadata
/// only the newest record's seq. Summaries come from the tool-log scan.
fn tool_stub(seq: u64, tool_call: bool) -> PersistedEventRecord {
    PersistedEventRecord {
        schema_version: SESSION_SCHEMA_VERSION,
        session_id: String::new(),
        seq,
        type_: if tool_call { "tool_call" } else { "tool_call_update" }.to_string(),
        recorded_at: 0,
        payload: Value::Null,
    }
}

/// Stubs for the tool-log records with seq `>= floor`: every `tool_call`,
/// plus the newest record when it is not one (it may carry the payload's
/// `lastSeq`).
pub(super) fn tool_stubs(tools: &ToolLogScan, floor: u64) -> Vec<PersistedEventRecord> {
    let start = tools.entries.partition_point(|entry| entry.seq < floor);
    let mut stubs: Vec<_> = tools.entries[start..]
        .iter()
        .filter(|entry| entry.tool_call)
        .map(|entry| tool_stub(entry.seq, true))
        .collect();
    if let Some(last) = tools.entries[start..].last() {
        if !last.tool_call {
            stubs.push(tool_stub(last.seq, false));
        }
    }
    stubs
}

/// Test-only count of records parsed in full (as `Value` payloads) per
/// session, so tests can bound what a tail read materializes.
#[cfg(test)]
pub(super) static FULL_PARSES: std::sync::LazyLock<parking_lot::Mutex<HashMap<String, usize>>> =
    std::sync::LazyLock::new(Default::default);

#[cfg(test)]
pub(super) fn note_full_parses(session_id: &str, count: usize) {
    *FULL_PARSES.lock().entry(session_id.to_string()).or_default() += count;
}

#[cfg(not(test))]
#[inline]
pub(super) fn note_full_parses(_session_id: &str, _count: usize) {}

impl SessionPersistence {
    /// The tail payload (#2251) without parsing either log whole: one light
    /// streaming pass over `tool-calls.jsonl` (summaries + boundary index),
    /// then the same message window [`Self::replay_tail`] reads. Mirrors the
    /// pre-#2251 `session_payload_tail_async` decision for decision, so the
    /// payload is the same for the same `limit`:
    ///
    /// - the window's fold (tool records enter it as seq stubs: only a
    ///   `tool_call`'s type matters to the message fold);
    /// - its fallbacks to the full payload (the window folds fewer than
    ///   `limit` messages, or a chunk run outgrows the deepen ceiling) are
    ///   answered by [`Self::full_tail`], which folds from a fold reset
    ///   just far enough back instead of the whole transcript.
    pub(super) fn bounded_tail(&self, session_id: &str, limit: usize) -> Result<BoundedTail> {
        let metadata = self.metadata(session_id)?;
        let dir = self.session_dir(&metadata.storage_key)?;
        let messages_path = dir.join(MESSAGES_FILE);
        let tool_calls_path = dir.join(TOOL_CALLS_FILE);
        let tools = match scan_tool_log(&tool_calls_path, session_id, &[])? {
            ToolLogOutcome::Scanned(tools) => tools,
            ToolLogOutcome::Unordered => return Ok(BoundedTail::Legacy),
        };
        let mut max_lines = limit.saturating_mul(4).max(limit + 4);
        loop {
            let tail = load_jsonl_tail(&messages_path, session_id, max_lines)?;
            let mut window = tail.records;
            // `validate_and_sort` over the window plus the whole tool log.
            if window.iter().any(|record| tools.contains_seq(record.seq)) {
                return Err(SessionPersistenceError::CorruptSession);
            }
            validate_and_sort(&mut window)?;
            let is_tool_log = |record: &PersistedEventRecord| {
                is_tool_log_record(&record.type_, &record.payload)
            };
            let oldest_tail_seq = window
                .iter()
                .filter(|record| !is_tool_log(record))
                .map(|record| record.seq)
                .min()
                .unwrap_or(0);
            let kept = |record: &PersistedEventRecord| {
                !is_tool_log(record) || record.seq >= oldest_tail_seq
            };
            // The first fold-relevant record of the result: a window record,
            // or a `tool_call` at or after the oldest tail seq.
            let first_window = window
                .iter()
                .find(|record| kept(record) && is_fold_relevant(record));
            let first_tool = tools
                .entries
                .iter()
                .skip(tools.entries.partition_point(|entry| entry.seq < oldest_tail_seq))
                .find(|entry| entry.tool_call)
                .map(|entry| entry.seq);
            let first = match (first_window, first_tool) {
                (Some(record), Some(tool)) if tool < record.seq => None,
                (Some(record), _) => Some(record),
                (None, _) => None,
            };
            let crosses_edge = match first {
                Some(first) if first.type_ == "message_chunk" && !tail.reached_head => {
                    // The newest fold-relevant record before it, in the
                    // window or the tool log; a tool log one is a `tool_call`,
                    // which ends any run.
                    let prev_window = window
                        .iter()
                        .rev()
                        .find(|record| is_fold_relevant(record) && record.seq < first.seq);
                    let prev_tool = tools.tool_call_before(first.seq);
                    match (prev_window, prev_tool) {
                        (None, None) => true,
                        (Some(prev), tool) if tool.is_none_or(|tool| tool < prev.seq) => {
                            prev.type_ == "message_chunk"
                                && chunk_fold_role(prev) == chunk_fold_role(first)
                        }
                        _ => false,
                    }
                }
                _ => false,
            };
            if !crosses_edge {
                let mut records: Vec<_> = window.into_iter().filter(|record| kept(record)).collect();
                records.extend(tool_stubs(&tools, oldest_tail_seq));
                records.sort_by_key(|record| record.seq);
                log::info!(
                    "[acp-history] bounded_tail session_id={} limit={} tail_records={} \
                     oldest_seq={} tool_lines_scanned={}",
                    crate::logging::redact_session_id(session_id),
                    limit,
                    records.len(),
                    oldest_tail_seq,
                    tools.parsed
                );
                let mut payload = materialize_session_payload(&metadata, &records);
                drop(records);
                if payload.messages.len() < limit
                    && metadata.message_count > payload.messages.len() as u64
                {
                    log::info!(
                        "[acp-history] bounded_tail session_id={} limit={} tail_messages={} \
                         on_disk={} -> full-equivalent tail",
                        crate::logging::redact_session_id(session_id),
                        limit,
                        payload.messages.len(),
                        metadata.message_count
                    );
                    return self.full_tail(session_id, limit, &metadata, &dir, false);
                }
                payload.tool_calls = tools.summaries;
                if payload.messages.len() > limit {
                    payload.messages = payload.messages.split_off(payload.messages.len() - limit);
                    payload.metadata.message_count = payload.messages.len() as u64;
                    let oldest_kept_seq = payload.messages.first().map_or(0, |message| message.seq);
                    payload
                        .switches
                        .retain(|switch| switch.seq >= oldest_kept_seq);
                }
                return Ok(BoundedTail::Window(payload));
            }
            if max_lines >= TAIL_DEEPEN_MAX_LINES {
                log::info!(
                    "[acp-history] bounded_tail session_id={} limit={} max_lines={} \
                     chunk run exceeds tail deepen ceiling -> full-equivalent tail",
                    crate::logging::redact_session_id(session_id),
                    limit,
                    max_lines
                );
                return self.full_tail(session_id, limit, &metadata, &dir, true);
            }
            max_lines = (max_lines.saturating_mul(2)).min(TAIL_DEEPEN_MAX_LINES);
        }
    }

    /// The full payload's last `limit` messages — what the pre-#2251 tail
    /// returned on its fallbacks — without folding the whole transcript.
    ///
    /// `messages.jsonl` is validated and indexed in one light pass (so a
    /// corrupt line fails exactly as the full replay did). The fold then
    /// starts at a fold reset (`user_prompt`, `agent_switch`, `tool_call`),
    /// after which every bubble is what the full fold makes, and the window
    /// doubles until it holds more than `limit` bubbles or reaches the head.
    /// The few older records the payload metadata reads (the open turn's
    /// boundaries, the newest `commands_update`, the controls records) join
    /// the fold; their bubbles fall outside the kept slice.
    ///
    /// `tool-calls.jsonl` is scanned again after `messages.jsonl`, so every
    /// `tool_call` appended before a scanned message is a boundary of its
    /// fold (the scan [`Self::bounded_tail`] made came before the messages).
    ///
    /// `ceiling`: the old deepen-ceiling path, whose payload took its
    /// `commands`/`controls` from the caches unless it fell back further.
    fn full_tail(
        &self,
        session_id: &str,
        limit: usize,
        metadata: &SessionMetadata,
        dir: &Path,
        ceiling: bool,
    ) -> Result<BoundedTail> {
        let messages_path = dir.join(MESSAGES_FILE);
        let messages = scan_messages_log(&messages_path, session_id)?;
        // `extra`: subagent text a pre-#1688 writer put in `messages.jsonl`;
        // the full payload's summaries fold it in at its seq.
        let tools = match scan_tool_log(
            &dir.join(TOOL_CALLS_FILE),
            session_id,
            &messages.tool_log_records,
        )? {
            ToolLogOutcome::Scanned(tools) => tools,
            ToolLogOutcome::Unordered => return Ok(BoundedTail::Legacy),
        };
        check_logs_disjoint(&messages.entries, &tools.entries)?;
        let entries = &messages.entries;
        let resets_at = |entry: &MessageEntry| {
            entry.kind.starts_turn() || entry.kind == MessageKind::ToolCall
        };
        let mut lines = limit.saturating_mul(4).max(limit + 4);
        let (payload, head) = loop {
            let head = lines >= entries.len();
            let start_seq = if head {
                0
            } else {
                let window = &entries[entries.len() - lines..];
                let floor = window[0].seq;
                let message_reset = window.iter().find(|entry| resets_at(entry)).map(|e| e.seq);
                let tool_reset = tools
                    .entries
                    .iter()
                    .skip(tools.entries.partition_point(|entry| entry.seq < floor))
                    .find(|entry| entry.tool_call)
                    .map(|entry| entry.seq);
                match (message_reset, tool_reset) {
                    (Some(a), Some(b)) => a.min(b),
                    (Some(a), None) | (None, Some(a)) => a,
                    (None, None) => {
                        lines = lines.saturating_mul(2);
                        continue;
                    }
                }
            };
            let mut wanted: Vec<MessageEntry> = Vec::new();
            if start_seq > 0 {
                let before = &entries[..entries.partition_point(|entry| entry.seq < start_seq)];
                // The open-turn fold from the last turn start, and the
                // newest turn boundary for `lastTurnError`.
                let turn_start = before.iter().rposition(|entry| entry.kind.starts_turn());
                match turn_start {
                    Some(turn_start) => wanted.extend(before[turn_start..].iter().filter(|entry| {
                        entry.kind.starts_turn() || entry.kind == MessageKind::PromptComplete
                    })),
                    None => wanted.extend(
                        before
                            .iter()
                            .rev()
                            .find(|entry| entry.kind == MessageKind::PromptComplete),
                    ),
                }
                wanted.extend(
                    before
                        .iter()
                        .rev()
                        .find(|entry| entry.kind == MessageKind::CommandsUpdate),
                );
                wanted.extend(before.iter().filter(|entry| entry.kind == MessageKind::Controls));
                if limit == 0 {
                    // No message is kept, so the full payload keeps every
                    // switch marker (the retain cutoff is seq 0). The ones
                    // the open-turn fold already reads are not repeated.
                    let end = turn_start.unwrap_or(before.len());
                    wanted.extend(
                        before[..end]
                            .iter()
                            .filter(|entry| entry.kind == MessageKind::Switch),
                    );
                }
            }
            let from = entries.partition_point(|entry| entry.seq < start_seq);
            wanted.extend(entries[from..].iter().copied());
            note_full_parses(session_id, wanted.len());
            let mut records = read_message_records(&messages_path, session_id, wanted)?;
            records.extend(tool_stubs(&tools, start_seq));
            records.sort_by_key(|record| record.seq);
            let payload = materialize_session_payload(metadata, &records);
            let folded = payload
                .messages
                .iter()
                .filter(|message| message.seq >= start_seq)
                .count();
            if head || folded > limit {
                log::info!(
                    "[acp-history] full_tail session_id={} limit={} records={} start_seq={} \
                     message_lines_scanned={}",
                    crate::logging::redact_session_id(session_id),
                    limit,
                    records.len(),
                    start_seq,
                    messages.parsed
                );
                break (payload, head);
            }
            lines = lines.saturating_mul(2);
        };
        let mut payload = payload;
        payload.tool_calls = tools.summaries;
        let total = payload.messages.len();
        if total > limit {
            payload.messages = payload.messages.split_off(total - limit);
            payload.metadata.message_count = payload.messages.len() as u64;
            let oldest_kept_seq = payload.messages.first().map_or(0, |message| message.seq);
            payload
                .switches
                .retain(|switch| switch.seq >= oldest_kept_seq);
        }
        // The old ceiling path fell back to the full payload only when even
        // the full replay folded fewer than `limit` messages than on disk.
        if ceiling && !(head && total < limit && metadata.message_count > total as u64) {
            return Ok(BoundedTail::Ceiling(payload));
        }
        Ok(BoundedTail::Full(payload))
    }
}
