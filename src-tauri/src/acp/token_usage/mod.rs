//! Tokens used per day, agent and model, summed from the transcripts Claude
//! Code, Codex and Pi keep on this host. Only token counts, model names and
//! times leave a transcript line. No prompt, path or project name does.
//!
//! A transcript only grows, so a file is read on from where the last read
//! stopped, and an unchanged file is not opened again.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use chrono::{DateTime, FixedOffset, NaiveDate, TimeDelta, Utc};
use serde::Serialize;

mod claude;
mod codex;
mod pi;

pub use pi::sessions_dir as pi_sessions_dir;

/// The longest history a client can ask for.
pub const MAX_DAYS: u32 = 90;
/// Folders below a transcript root that are searched. Every agent nests less.
const MAX_DEPTH: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TranscriptAgent {
    Claude,
    Codex,
    Pi,
}

/// Token counts. The four never overlap: cached tokens are not in `input`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tokens {
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
}

impl Tokens {
    fn zip(self, other: Self, f: impl Fn(u64, u64) -> u64) -> Self {
        Self {
            input: f(self.input, other.input),
            cache_read: f(self.cache_read, other.cache_read),
            cache_write: f(self.cache_write, other.cache_write),
            output: f(self.output, other.output),
        }
    }

    fn plus(self, other: Self) -> Self {
        self.zip(other, u64::saturating_add)
    }

    fn max(self, other: Self) -> Self {
        self.zip(other, u64::max)
    }

    fn is_zero(self) -> bool {
        self == Self::default()
    }
}

/// One day of one model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsageRow {
    /// `YYYY-MM-DD` in the time zone the client asked for.
    pub day: NaiveDate,
    pub agent: TranscriptAgent,
    pub model: String,
    #[serde(flatten)]
    pub tokens: Tokens,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsageHistory {
    pub since: NaiveDate,
    pub until: NaiveDate,
    /// Oldest day first. A day without use has no row.
    pub rows: Vec<TokenUsageRow>,
    /// Transcripts and folders that could not be read.
    pub unread_files: usize,
    /// Unix epoch milliseconds.
    pub checked_at: i64,
}

/// One model request in a transcript.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Request {
    /// The same request written again has the same key. For Codex that holds
    /// only within a thread and its forks.
    key: Option<u64>,
    at: DateTime<Utc>,
    model: Arc<str>,
    tokens: Tokens,
}

/// What a transcript holds so far, and what its next lines continue from.
#[derive(Debug, Default)]
struct Transcript {
    /// Where the next read starts: after the last whole line.
    offset: u64,
    /// The file's size and time at the last read. A coarse clock can leave the
    /// time of a file that grew.
    seen: Option<(u64, SystemTime)>,
    requests: Vec<Request>,
    codex: codex::State,
    pi: pi::State,
}

/// Where an agent keeps its transcripts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscriptRoot {
    pub agent: TranscriptAgent,
    pub dir: PathBuf,
}

/// Reads the transcripts of this host and remembers what it has read.
#[derive(Default)]
pub struct TokenUsageReader {
    files: parking_lot::Mutex<HashMap<PathBuf, (TranscriptAgent, Transcript)>>,
}

impl TokenUsageReader {
    /// The last `days` days up to `now`, in the time zone `offset`. Blocks on
    /// the disk; one read runs at a time.
    pub fn read(
        &self,
        roots: &[TranscriptRoot],
        days: u32,
        offset: FixedOffset,
        now: DateTime<Utc>,
    ) -> TokenUsageHistory {
        let days = days.clamp(1, MAX_DAYS);
        let until = now.with_timezone(&offset).date_naive();
        let since = until - TimeDelta::days(i64::from(days) - 1);
        // Files outside the longest history are never needed.
        let oldest = SystemTime::from(now) - Duration::from_secs(u64::from(MAX_DAYS + 1) * 86_400);

        let mut files = self.files.lock();
        let mut found = HashSet::new();
        let (paths, unread_folders) = transcripts(roots, oldest);
        let mut unread_files = unread_folders;
        for (agent, path) in paths {
            if !found.insert(path.clone()) {
                continue;
            }
            let (_, transcript) = files
                .entry(path.clone())
                .or_insert_with(|| (agent, Transcript::default()));
            if let Err(error) = transcript.read_on(agent, &path) {
                log::warn!(
                    "[token-usage] a transcript could not be read: {:?}",
                    error.kind()
                );
                unread_files += 1;
            }
        }
        // A folder that could not be read hides its files. They keep their counts.
        if unread_folders == 0 {
            files.retain(|path, _| found.contains(path));
        }

        let rows = sum(files.values(), |at| {
            let day = at.with_timezone(&offset).date_naive();
            (since..=until).contains(&day).then_some(day)
        });
        log::info!(
            "[token-usage] read {days} days from {} transcripts ({unread_files} unread)",
            files.len()
        );
        TokenUsageHistory {
            since,
            until,
            rows,
            unread_files,
            checked_at: now.timestamp_millis(),
        }
    }
}

impl Transcript {
    fn read_on(&mut self, agent: TranscriptAgent, path: &Path) -> std::io::Result<()> {
        let mut file = std::fs::File::open(path)?;
        let metadata = file.metadata()?;
        let seen = metadata.modified().ok().map(|at| (metadata.len(), at));
        if metadata.len() < self.offset {
            // Not the file it was: read it from the start.
            *self = Self::default();
        } else if self.seen.is_some() && self.seen == seen {
            return Ok(());
        }
        file.seek(SeekFrom::Start(self.offset))?;
        let mut reader = BufReader::with_capacity(1 << 16, file);
        let mut line = Vec::new();
        loop {
            line.clear();
            let read = reader.read_until(b'\n', &mut line)?;
            if line.last() != Some(&b'\n') {
                // The end, or a line the agent is still writing.
                break;
            }
            self.offset += read as u64;
            let Ok(text) = std::str::from_utf8(&line) else {
                continue;
            };
            match agent {
                TranscriptAgent::Claude => claude::read_line(text, &mut self.requests),
                TranscriptAgent::Codex => self.codex.read_line(text, &mut self.requests),
                TranscriptAgent::Pi => self.pi.read_line(text, &mut self.requests),
            }
        }
        self.seen = seen;
        Ok(())
    }
}

/// Every transcript below `roots` changed since `oldest`, and how many files and
/// folders could not be looked at. A folder that is not there is no failure.
fn transcripts(
    roots: &[TranscriptRoot],
    oldest: SystemTime,
) -> (Vec<(TranscriptAgent, PathBuf)>, usize) {
    let mut out = Vec::new();
    let mut unread = 0;
    let mut missed = |error: std::io::Error| {
        if error.kind() != std::io::ErrorKind::NotFound {
            log::warn!("[token-usage] a folder could not be read: {:?}", error.kind());
            unread += 1;
        }
    };
    let mut seen = HashSet::new();
    for root in roots {
        // An Account folder links to the shared one: read it once.
        let dir = match root.dir.canonicalize() {
            Ok(dir) => dir,
            Err(error) => {
                missed(error);
                continue;
            }
        };
        if !seen.insert(dir.clone()) {
            continue;
        }
        let mut folders = vec![(dir, 0)];
        while let Some((folder, depth)) = folders.pop() {
            let entries = match std::fs::read_dir(&folder) {
                Ok(entries) => entries,
                Err(error) => {
                    missed(error);
                    continue;
                }
            };
            for entry in entries {
                let looked = entry.and_then(|entry| {
                    let path = entry.path();
                    let kind = entry.file_type()?;
                    if kind.is_dir() {
                        return Ok((path, true));
                    }
                    let recent = kind.is_file()
                        && path.extension().is_some_and(|ext| ext == "jsonl")
                        && entry.metadata()?.modified()? >= oldest;
                    Ok((if recent { path } else { PathBuf::new() }, false))
                });
                match looked {
                    Ok((path, true)) if depth < MAX_DEPTH => folders.push((path, depth + 1)),
                    Ok((path, false)) if !path.as_os_str().is_empty() => {
                        out.push((root.agent, path));
                    }
                    Ok(_) => {}
                    Err(error) => missed(error),
                }
            }
        }
    }
    (out, unread)
}

type Read<'a> = &'a (TranscriptAgent, Transcript);
/// When a request ran, on which model, and its counts so far.
type Counted = (DateTime<Utc>, Arc<str>, Tokens);

/// Sum the requests of the days `day_of` accepts. A copied request counts once,
/// where it was first made: a resumed Claude chat, a forked Codex thread and a
/// forked Pi session start with a copy of the chat they came from.
fn sum<'a>(
    transcripts: impl Iterator<Item = Read<'a>>,
    day_of: impl Fn(DateTime<Utc>) -> Option<NaiveDate>,
) -> Vec<TokenUsageRow> {
    let mut totals: BTreeMap<(NaiveDate, TranscriptAgent, Arc<str>), Tokens> = BTreeMap::new();
    let mut add = |agent, at, model: &Arc<str>, tokens: Tokens| {
        if let Some(day) = day_of(at) {
            let total = totals.entry((day, agent, Arc::clone(model))).or_default();
            *total = total.plus(tokens);
        }
    };
    // Claude and Pi name each request, so a name is one request wherever it is
    // written.
    let mut replies: HashMap<(TranscriptAgent, u64), Counted> = HashMap::new();
    let mut threads: Vec<&Transcript> = Vec::new();
    for (agent, transcript) in transcripts {
        if *agent == TranscriptAgent::Codex {
            threads.push(transcript);
            continue;
        }
        for request in &transcript.requests {
            let Some(key) = request.key else {
                add(*agent, request.at, &request.model, request.tokens);
                continue;
            };
            // Each line of one reply carries the counts so far.
            replies
                .entry((*agent, key))
                .and_modify(|(at, _, tokens)| {
                    *at = (*at).min(request.at);
                    *tokens = tokens.max(request.tokens);
                })
                .or_insert_with(|| (request.at, Arc::clone(&request.model), request.tokens));
        }
    }
    for ((agent, _), (at, model, tokens)) in &replies {
        add(*agent, *at, model, *tokens);
    }
    codex::count_threads(&threads, |request| {
        add(
            TranscriptAgent::Codex,
            request.at,
            &request.model,
            request.tokens,
        );
    });
    totals
        .into_iter()
        .filter(|(_, tokens)| !tokens.is_zero())
        .map(|((day, agent, model), tokens)| TokenUsageRow {
            day,
            agent,
            model: model.to_string(),
            tokens,
        })
        .collect()
}

fn hashed(parts: impl std::hash::Hash) -> u64 {
    use std::hash::{DefaultHasher, Hasher as _};
    let mut hasher = DefaultHasher::new();
    parts.hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
