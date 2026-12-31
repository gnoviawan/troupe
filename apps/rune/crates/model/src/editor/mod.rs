//! The open text files of the editor (`stores/editor-store.ts`, text files only): each file's
//! buffer, the text on disk it was read at, its save and its unsaved draft.
//!
//! [`step`] applies one event and returns the [`Effect`]s the app carries out: read a file,
//! write it with the hash it was read at as the precondition, log, toast. A draft the workspace
//! record kept (`OpenFile.draftContent`) is reconciled with the file read from disk as
//! `reconcileDraft` does: the same text is nothing, a disk file not newer than the draft takes
//! the draft as an unsaved edit, and a newer disk file shows the draft conflict bar.

use std::collections::BTreeMap;

use sha2::{Digest, Sha256};
use troupe_editor::{Editor, Rope};

use crate::Level;

pub mod html_preview;
pub mod images;
pub mod markdown;
pub mod media;
pub mod outline;
pub mod stats;

/// A draft the record kept for a file.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub content: String,
    /// Milliseconds since the epoch.
    pub saved_at: f64,
}

/// What a `GET /fs/read` returned (`HashedFileContent`).
#[derive(Clone, Debug, PartialEq)]
pub struct Read {
    pub content: String,
    /// Milliseconds since the epoch.
    pub modified_at: f64,
    pub content_hash: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Load {
    Loading,
    Ready,
    /// The file opens as `UnsupportedFileView`: too large, binary, gone or unreadable.
    Unavailable(Unavailable),
}

/// Why a file has no text to edit (`PreviewUnavailable`).
#[derive(Clone, Debug, PartialEq)]
pub enum Unavailable {
    Binary,
    TooLarge { size: Option<u64>, limit: Option<u64> },
    Missing,
    Unreadable(String),
}

impl Unavailable {
    /// The host's refusal of a read: its code and message.
    #[must_use]
    pub fn from_refusal(code: &str, message: &str) -> Self {
        match code {
            "BINARY_FILE" => Self::Binary,
            "FILE_TOO_LARGE" => {
                let numbers: Vec<u64> = message
                    .split_once('(')
                    .map(|(_, rest)| rest.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect())
                    .unwrap_or_default();
                Self::TooLarge { size: numbers.first().copied(), limit: numbers.get(1).copied() }
            }
            "NOT_FOUND" => Self::Missing,
            _ => Self::Unreadable(message.to_owned()),
        }
    }

    #[must_use]
    pub fn headline(&self) -> &'static str {
        match self {
            Self::Binary => "This file can't be previewed",
            Self::TooLarge { .. } => "This file is too large to preview",
            Self::Missing => "This file no longer exists",
            Self::Unreadable(_) => "This file couldn't be read",
        }
    }

    #[must_use]
    pub fn detail(&self) -> Option<String> {
        match self {
            Self::TooLarge { size: Some(size), limit: Some(limit) } => {
                Some(format!("{}, the preview limit is {}", format_size(*size), format_size(*limit)))
            }
            Self::TooLarge { size: Some(size), .. } => Some(format_size(*size)),
            Self::Unreadable(message) => Some(message.clone()),
            _ => None,
        }
    }
}

/// `formatSize` (`lib/sftp-format.ts`).
#[must_use]
pub fn format_size(bytes: u64) -> String {
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1_048_576 {
        format!("{:.1} KB", b / 1024.0)
    } else if bytes < 1_073_741_824 {
        format!("{:.1} MB", b / 1_048_576.0)
    } else {
        format!("{:.1} GB", b / 1_073_741_824.0)
    }
}

/// One open text file.
#[derive(Clone)]
pub struct Doc {
    pub path: String,
    pub editor: Editor,
    /// The text on disk as last read or written.
    pub saved: Rope,
    /// The sha256 of `saved`: the precondition of the next write.
    pub hash: Option<String>,
    /// Milliseconds since the epoch: the disk file's time, or the last save's.
    pub modified_at: f64,
    pub load: Load,
    /// The user asked for the disk version again: the buffer stays until it is read.
    reloading: bool,
    /// A write is in flight with this content.
    pub saving: Option<String>,
    /// An earlier tab's save that landed while this one was read, with the text it replaced.
    landed: Option<(String, String)>,
    /// A save asked for while a write was in flight or the read was loading: it runs once
    /// that lands, against the buffer as it is then (`savesInFlight`).
    pub queued: bool,
    /// A kept draft that differs from a newer file on disk; the buffer is read-only until the
    /// user keeps one.
    pub draft_conflict: Option<Draft>,
    /// The host refused the last save because the file changed on disk.
    pub external_conflict: bool,
    /// The user chose Overwrite and no write landed since: writes carry no precondition.
    overwrite: bool,
    /// The disk file broke every line with `\r\n`. The buffer holds `\n` (as CodeMirror
    /// reads it); a write puts the `\r\n` back, so an edit changes only the lines it touched.
    pub crlf: bool,
    /// The disk file starts with a byte order mark, which the buffer leaves out and a write
    /// puts back.
    pub bom: bool,
    /// Reads that replaced the buffer: a new buffer restarts its revision at 0, so caches key
    /// on this and the revision together ([`Doc::version`]).
    loads: u64,
    /// A draft to reconcile once the read lands.
    pending_draft: Option<Draft>,
}

impl Doc {
    fn new(path: &str, draft: Option<Draft>) -> Self {
        Self {
            path: path.to_owned(),
            editor: Editor::new(""),
            saved: Rope::new(),
            hash: None,
            modified_at: 0.0,
            load: Load::Loading,
            reloading: false,
            saving: None,
            landed: None,
            queued: false,
            draft_conflict: None,
            external_conflict: false,
            overwrite: false,
            crlf: false,
            bom: false,
            loads: 0,
            pending_draft: draft,
        }
    }

    /// A save is out, or starts once the file is read.
    #[must_use]
    pub fn save_ahead(&self) -> bool {
        self.saving.is_some() || (self.queued && self.load == Load::Loading)
    }

    /// The buffer differs from the disk text.
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        (self.load == Load::Ready || self.reloading) && *self.editor.rope() != self.saved
    }

    /// The file may have moved since the user chose Overwrite: the next save checks the disk.
    pub fn check_again(&mut self) {
        self.overwrite = false;
    }

    /// Unsaved work the unsaved-changes dialog guards: dirty, or a conflicted draft.
    #[must_use]
    pub fn needs_attention(&self) -> bool {
        self.is_dirty() || self.draft_conflict.is_some()
    }

    #[must_use]
    pub fn read_only(&self) -> bool {
        self.draft_conflict.is_some() || self.load != Load::Ready
    }

    /// Changes whenever the buffer's text may have: the read count and the edit revision.
    #[must_use]
    pub fn version(&self) -> (u64, u64) {
        (self.loads, self.editor.revision())
    }

    /// The buffer as the disk holds it: with the file's own line breaks.
    #[must_use]
    pub fn disk_text(&self) -> String {
        self.as_on_disk(self.editor.text())
    }

    /// `text` with this file's line breaks and byte order mark.
    fn as_on_disk(&self, text: String) -> String {
        let text = if self.crlf { text.replace('\n', "\r\n") } else { text };
        if self.bom { format!("{BOM}{text}") } else { text }
    }

    /// The draft the record keeps: the conflicted draft, else the dirty buffer.
    #[must_use]
    pub fn draft(&self) -> Option<Draft> {
        if let Some(conflict) = &self.draft_conflict {
            return Some(conflict.clone());
        }
        self.is_dirty().then(|| Draft { content: self.editor.text(), saved_at: self.modified_at })
    }
}

/// Every open text file, by path.
#[derive(Clone, Default)]
pub struct Docs {
    pub docs: BTreeMap<String, Doc>,
    /// Per file, the text its last write replaces: the version a tab opened during that write
    /// still shows until it learns of it.
    replaced: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Open `path`, with the draft the record kept for it.
    Open { path: String, draft: Option<Draft> },
    /// The read answered: the file, or the host's code and message.
    Loaded { path: String, result: Result<Read, (String, String)> },
    /// Ctrl+S, or the unsaved-changes dialog's Save.
    Save { path: String },
    /// The write of `content` answered: Ok, or the host's code and message.
    Written { path: String, content: String, result: Result<(), (String, String)> },
    /// The draft conflict bar: keep the draft (true) or the disk version.
    ResolveDraft { path: String, keep_draft: bool },
    /// "Reload" after a refused save: read the disk version again.
    Reload { path: String },
    /// A filesystem watch read the file again. A clean buffer takes the disk text. A dirty
    /// buffer, a draft conflict, or a failed read stays as it is.
    Refreshed { path: String, result: Result<Read, (String, String)> },
    /// "Overwrite" after a refused save: write without a precondition.
    Overwrite { path: String },
    /// The file read back after a write whose reply was lost: its text, or `None` when the
    /// read failed too.
    ReadBack { path: String, content: String, disk: Option<String> },
    Close { path: String },
    /// The tab was renamed through the explorer.
    Rename { from: String, to: String },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// `GET /fs/read?path=`.
    Read { path: String },
    /// `POST /fs/write`; `expected` is the sha256 precondition.
    Write { path: String, content: String, expected: Option<String> },
    /// A save landed (or there was nothing to write). `clean`: the buffer still equals what
    /// is on disk, so a tab waiting to close may close. `wrote`: a write landed (false when
    /// there was nothing to write), so the watcher's next change to this path is our own.
    Saved { path: String, clean: bool, wrote: bool },
    /// The disk version could not be read again; the buffer is as it was.
    ReloadFailed { path: String, message: String },
    /// A save failed; the buffer stays dirty.
    SaveFailed { path: String, message: String },
    /// The write's reply was lost: read the file to learn whether it landed.
    ReadBack { path: String, content: String },
    /// "File changed externally" with Reload and Overwrite.
    ExternalChange { path: String },
    Log { level: Level, message: String },
}

fn log(level: Level, message: String) -> Effect {
    Effect::Log { level, message }
}

fn name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// The lower-case hex sha256 of `text`, as the host hashes a file (`contentHash`).
#[must_use]
pub fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// Apply one event at `now` (milliseconds since the epoch).
pub fn step(docs: &mut Docs, event: Event, now: f64) -> Vec<Effect> {
    let fx = run(docs, event, now);
    for effect in &fx {
        if let Effect::Write { path, .. } = effect
            && let Some(doc) = docs.docs.get(path)
        {
            docs.replaced.insert(path.clone(), doc.as_on_disk(doc.saved.to_string()));
        }
    }
    fx
}

fn run(docs: &mut Docs, event: Event, now: f64) -> Vec<Effect> {
    match event {
        Event::Open { path, draft } => {
            if docs.docs.contains_key(&path) {
                return Vec::new();
            }
            docs.docs.insert(path.clone(), Doc::new(&path, draft));
            vec![Effect::Read { path }]
        }
        Event::Loaded { path, result } => {
            let Some(doc) = docs.docs.get_mut(&path) else {
                return Vec::new();
            };
            // A tab closed while it loaded and opened again has two reads on the wire. The
            // later answer is news of an open file, which may hold edits by now.
            if doc.load == Load::Ready {
                if result.as_ref().is_ok_and(|read| read.modified_at < doc.modified_at) {
                    return vec![log(Level::Info, format!("editor ignored an old read of {}", name(&path)))];
                }
                return step(docs, Event::Refreshed { path, result }, now);
            }
            match result {
                Ok(read) => {
                    let mut fx = load(doc, read);
                    // The read can be from before a save that landed meanwhile.
                    if let Some((content, base)) = doc.landed.take()
                        && !doc.needs_attention()
                        && doc.saving.is_none()
                        && doc.disk_text() == base
                    {
                        // With the time of the read, so that a later one still counts as newer.
                        let read_at = doc.modified_at;
                        fx.extend(take_saved(doc, content, read_at));
                    }
                    fx
                }
                Err((code, message)) if std::mem::take(&mut doc.reloading) => {
                    // The text and its edits stay, with the conflict that made the user ask.
                    doc.load = Load::Ready;
                    let mut fx = vec![log(Level::Warn, format!("editor reload of {} failed ({code})", name(&path)))];
                    if std::mem::take(&mut doc.queued) {
                        fx.extend(save(doc, false));
                    }
                    fx.push(Effect::ReloadFailed { path, message });
                    fx
                }
                Err((code, message)) => {
                    doc.load = Load::Unavailable(Unavailable::from_refusal(&code, &message));
                    vec![log(Level::Info, format!("editor opened {} as unsupported ({code})", name(&path)))]
                }
            }
        }
        Event::Save { path } => docs.docs.get_mut(&path).map(|doc| save(doc, false)).unwrap_or_default(),
        Event::Overwrite { path } => docs
            .docs
            .get_mut(&path)
            .map(|doc| {
                doc.external_conflict = false;
                save(doc, true)
            })
            .unwrap_or_default(),
        Event::Written { path, content, result } => {
            // An unknown outcome is read back first.
            let unknown = result.as_ref().is_err_and(|(code, _)| UNCERTAIN.contains(&code.as_str()));
            let base = if unknown { None } else { docs.replaced.remove(&path) };
            let Some(doc) = docs.docs.get_mut(&path) else {
                return Vec::new();
            };
            match result {
                // A tab closed while its save was on the way and opened again: this one sent no
                // save. With the text from before that save, and nothing of its own, it takes
                // what was saved. Text it read since, or typed, stays.
                Ok(()) if doc.saving.is_none() && doc.load == Load::Loading && base.is_some() => {
                    doc.landed = base.map(|base| (content, base));
                    // A draft or a save of its own waits for the read: the file is not clean yet.
                    let clean = doc.pending_draft.is_none() && !doc.queued;
                    if clean { vec![Effect::Saved { path, clean, wrote: true }] } else { Vec::new() }
                }
                Ok(()) if doc.saving.is_none() && doc.load == Load::Ready && !doc.needs_attention() && doc.disk_text() != content => {
                    let mut fx = if base.is_some_and(|base| doc.disk_text() == base) { take_saved(doc, content, now) } else { Vec::new() };
                    fx.push(Effect::Saved { path, clean: true, wrote: true });
                    fx
                }
                Ok(()) => written(doc, &content, now),
                // The host may or may not have applied it (`UNCERTAIN_WRITE_CODES`): a checked
                // write reads the file back; an unchecked one asks the user again.
                Err((code, _)) if UNCERTAIN.contains(&code.as_str()) && doc.hash.is_some() => {
                    vec![Effect::ReadBack { path, content }]
                }
                Err((code, message)) => {
                    let unchecked_unknown = UNCERTAIN.contains(&code.as_str());
                    let mut fx = failed(doc, &format!("{code}: {message}"));
                    if code == "PRECONDITION_FAILED" || unchecked_unknown {
                        doc.external_conflict = true;
                    }
                    if code == "PRECONDITION_FAILED" {
                        fx.push(Effect::ExternalChange { path });
                    }
                    fx
                }
            }
        }
        Event::ReadBack { path, content, disk } => {
            let Some(doc) = docs.docs.get_mut(&path) else {
                return Vec::new();
            };
            if disk.as_deref() == Some(content.as_str()) {
                step(docs, Event::Written { path, content, result: Ok(()) }, now)
            } else {
                // The disk may have changed since the user chose Overwrite, so the next save
                // checks it again.
                doc.overwrite = false;
                failed(doc, "the write's reply was lost and the file does not hold it")
            }
        }
        Event::ResolveDraft { path, keep_draft } => {
            let Some(doc) = docs.docs.get_mut(&path) else {
                return Vec::new();
            };
            let Some(draft) = doc.draft_conflict.take() else {
                return Vec::new();
            };
            if keep_draft {
                doc.editor.reset(&draft.content, now / 1000.0);
            }
            Vec::new()
        }
        Event::Reload { path } => {
            let Some(doc) = docs.docs.get_mut(&path) else {
                return Vec::new();
            };
            doc.reloading |= doc.load == Load::Ready;
            doc.load = Load::Loading;
            vec![Effect::Read { path }]
        }
        Event::Refreshed { path, result } => {
            let Some(doc) = docs.docs.get_mut(&path) else {
                return Vec::new();
            };
            if doc.is_dirty() || doc.draft_conflict.is_some() || doc.saving.is_some() || doc.load == Load::Loading {
                return Vec::new();
            }
            match result {
                Ok(read) => {
                    doc.external_conflict = false;
                    doc.load = Load::Loading;
                    load(doc, read)
                }
                Err((code, message)) => {
                    vec![log(Level::Warn, format!("editor refresh of {} failed ({code}): {message}", name(&path)))]
                }
            }
        }
        Event::Close { path } => {
            docs.docs.remove(&path);
            Vec::new()
        }
        Event::Rename { from, to } => {
            if let Some(base) = docs.replaced.remove(&from) {
                docs.replaced.insert(to.clone(), base);
            }
            let Some(mut doc) = docs.docs.remove(&from) else {
                return Vec::new();
            };
            doc.path.clone_from(&to);
            // Its read answers for the old path, where no file is open any more.
            let loading = doc.load == Load::Loading;
            docs.docs.insert(to.clone(), doc);
            if loading { vec![Effect::Read { path: to }] } else { Vec::new() }
        }
    }
}

/// The read landed: the buffer takes the disk text, then a kept draft is reconciled with it.
fn load(doc: &mut Doc, read: Read) -> Vec<Effect> {
    let reloading = doc.load == Load::Loading && doc.editor.rope().len_chars() > 0;
    if std::mem::take(&mut doc.reloading) {
        doc.external_conflict = false;
    }
    let caret = doc.editor.selection();
    doc.bom = read.content.starts_with(BOM);
    doc.editor = Editor::new(read.content.strip_prefix(BOM).unwrap_or(&read.content));
    doc.loads += 1;
    doc.crlf = only_crlf(&read.content);
    if reloading {
        doc.editor.apply(troupe_editor::Command::Select(caret), 0.0);
    }
    doc.saved = doc.editor.rope().clone();
    doc.hash = read.content_hash;
    doc.overwrite = false;
    doc.modified_at = read.modified_at;
    doc.load = Load::Ready;
    let mut fx = vec![log(Level::Info, format!("editor opened {} {} bytes", name(&doc.path), read.content.len()))];
    if let Some(draft) = doc.pending_draft.take()
        && draft.content != doc.editor.text()
    {
        if read.modified_at <= draft.saved_at {
            doc.editor = Editor::new(&draft.content);
        } else {
            doc.draft_conflict = Some(draft);
            fx.push(log(Level::Info, format!("editor draft conflict {}", name(&doc.path))));
        }
    }
    // A save asked for while the file loaded (the unsaved-changes dialog on a tab that had
    // not mounted) runs on the reconciled buffer.
    if std::mem::take(&mut doc.queued) {
        fx.extend(save(doc, false));
    }
    fx
}

/// The buffer still shows the version an earlier tab's save replaced: it takes the saved text.
fn take_saved(doc: &mut Doc, content: String, modified_at: f64) -> Vec<Effect> {
    doc.load = Load::Loading;
    doc.external_conflict = false;
    let content_hash = Some(sha256_hex(&content));
    load(doc, Read { content, modified_at, content_hash })
}

const BOM: char = '\u{feff}';

/// Every line break in `text` is `\r\n`, and there is at least one.
fn only_crlf(text: &str) -> bool {
    let crlf = text.matches("\r\n").count();
    crlf > 0 && crlf == text.matches('\n').count() && crlf == text.matches('\r').count()
}

/// Write failures that say nothing about whether the host applied the write.
const UNCERTAIN: [&str; 3] = ["NETWORK_ERROR", "OUTCOME_UNKNOWN", "COMMAND_IN_PROGRESS"];

/// The host holds `content`: it is the new disk text, and a queued save runs now.
fn written(doc: &mut Doc, content: &str, now: f64) -> Vec<Effect> {
    doc.saving = None;
    doc.overwrite = false;
    doc.hash = Some(sha256_hex(content));
    // Only the byte order mark this file was read with is set aside; a U+FEFF typed at the
    // start of a file without one is text.
    let text = if doc.bom { content.strip_prefix(BOM).unwrap_or(content) } else { content };
    doc.saved = Editor::new(text).rope().clone();
    doc.modified_at = now;
    doc.external_conflict = false;
    let mut fx = vec![log(Level::Info, format!("editor save succeeded {} {} bytes", name(&doc.path), content.len()))];
    if std::mem::take(&mut doc.queued) {
        let mut queued = save(doc, false);
        // This write landed even when the queued save finds nothing left to write.
        if let [Effect::Saved { wrote, .. }] = queued.as_mut_slice() {
            *wrote = true;
        }
        fx.extend(queued);
    } else {
        fx.push(Effect::Saved { path: doc.path.clone(), clean: !doc.is_dirty(), wrote: true });
    }
    fx
}

fn failed(doc: &mut Doc, message: &str) -> Vec<Effect> {
    doc.saving = None;
    doc.queued = false;
    vec![
        log(Level::Error, format!("editor save failed {}: {message}", name(&doc.path))),
        Effect::SaveFailed { path: doc.path.clone(), message: message.to_owned() },
    ]
}

fn save(doc: &mut Doc, overwrite: bool) -> Vec<Effect> {
    let path = doc.path.clone();
    if doc.draft_conflict.is_some() {
        return vec![log(Level::Info, format!("save skipped for {}: unresolved draft conflict", name(&path)))];
    }
    if doc.saving.is_some() || doc.load == Load::Loading {
        doc.queued = true;
        return Vec::new();
    }
    if doc.load != Load::Ready {
        return Vec::new();
    }
    // A buffer that matches the last saved text has nothing to write (`if (!file.isDirty)
    // return true`). An Overwrite still drops the hash as `overwriteFile` does, so the next
    // save writes over the disk text without a precondition.
    if !doc.is_dirty() {
        if overwrite {
            doc.hash = None;
        }
        return vec![Effect::Saved { path, clean: true, wrote: false }];
    }
    // Another try after a failure keeps the user's choice.
    doc.overwrite |= overwrite;
    let content = doc.disk_text();
    doc.saving = Some(content.clone());
    let expected = if doc.overwrite { None } else { doc.hash.clone() };
    vec![Effect::Write { path, content, expected }]
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod save_props_tests;
