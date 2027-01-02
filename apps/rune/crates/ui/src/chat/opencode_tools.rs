//! What the host read of an OpenCode tool (`_meta["troupe/opencodeTool"]`, written by
//! `acp::vendor::opencode::tools` and `asks` of the host): the words of a row, the script of a
//! Code Mode call, and what an approval card says.

use model::acp::opencode::tool as read;
use model::acp::types::Object;
use rune::{El, col, text};
use serde_json::Value;
use theme::Tokens;

use super::diff;
use super::prompt_card::INSET;
use super::tool_call::Summary;
use super::tool_names::Human;
use crate::type_::{TEXT_SM, TEXT_TOUCH, TEXT_XS, XS};

/// The longest script or input an approval shows. The reader approves all of it, so it gets
/// more room than other arguments.
const SHOWN_CHARS: usize = 8000;

fn field<'a>(meta: &'a Object, key: &str) -> Option<&'a str> {
    meta.get(key)?.as_str().filter(|s| !s.trim().is_empty())
}

fn cut(words: String) -> String {
    match words.char_indices().nth(SHOWN_CHARS) {
        Some((at, _)) => format!("{}…", &words[..at]),
        None => words,
    }
}

fn icon(name: &str) -> &'static str {
    ["skill", "question", "execute", "search", "mcp"].into_iter().find(|known| *known == name).unwrap_or("tool")
}

/// The words of a row whose kind says nothing.
pub fn human(tool: &Object, running: bool) -> Option<Human> {
    let label = read(tool)?.get("label")?.as_object()?;
    let verb = field(label, if running { "now" } else { "done" }).unwrap_or_default().to_owned();
    let subject = field(label, "subject").unwrap_or_default().to_owned();
    let icon = icon(field(label, "icon").unwrap_or_default());
    Some(if subject.is_empty() {
        Human { verb: String::new(), primary: verb, detail: None, icon }
    } else {
        Human { verb, primary: subject, detail: None, icon }
    })
}

/// Add the exit code of a failed command, and the counts of a change too large to show whole.
pub fn describe(tool: &Object, mut summary: Summary) -> Summary {
    let Some(meta) = read(tool) else { return summary };
    if let Some(exit) = meta.get("exit").and_then(Value::as_i64) {
        summary.detail = Some(format!("exit {exit}"));
    }
    if let Some(stat) = meta.get("stat").filter(|_| summary.diff_stat.is_some()) {
        let n = |key: &str| stat.get(key).and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok());
        if let (Some(a), Some(r)) = (n("added"), n("removed")) {
            summary.diff_stat = Some((a, r));
            summary.detail = Some(if r > 0 { format!("+{a} \u{2212}{r}") } else { format!("+{a}") });
        }
    }
    summary
}

/// Whether the open row shows the script behind it. A row that stands for one tool shows
/// that tool's result alone.
pub fn has_script(tool: &Object) -> bool {
    read(tool).is_some_and(|meta| meta.contains_key("label") && field(meta, "script").is_some())
}

/// "troupe.plan · failed" for each tool the script called.
pub fn calls(tool: &Object) -> Vec<String> {
    let list = read(tool).and_then(|meta| meta.get("calls")).and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    list.iter()
        .filter_map(|call| {
            let name = call.get("tool")?.as_str()?;
            Some(match call.get("status").and_then(Value::as_str) {
                Some("error") => format!("{name} \u{b7} failed"),
                Some("interrupted") => format!("{name} \u{b7} stopped"),
                _ => name.to_owned(),
            })
        })
        .collect()
}

/// The tools a script called and its source, under its result.
pub(super) fn script(t: &Tokens, key: &str, tool: &Object, block: impl Fn(&str, &str) -> El) -> Vec<El> {
    let Some(source) = read(tool).filter(|_| has_script(tool)).and_then(|meta| field(meta, "script")) else {
        return Vec::new();
    };
    let caption = |words: &str| text(words.to_owned()).font(TEXT_XS).color(t.colors.muted_foreground);
    let mut out = Vec::new();
    let calls = calls(tool);
    if !calls.is_empty() {
        out.push(caption("Tools called"));
        out.push(block(&format!("{key}-calls"), &calls.join("\n")));
    }
    out.push(caption("Script"));
    out.push(block(&format!("{key}-script"), source.trim()));
    out
}

/// What an approval card of an OpenCode request says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub verb: String,
    pub subject: String,
    /// The subagent that asks.
    pub child: Option<String>,
    /// Rejecting ends the turn.
    pub stops: bool,
    always: Option<String>,
    script: bool,
    /// The teammate whose chat asks.
    teammate: Option<String>,
}

pub fn ask(call: Option<&Object>) -> Option<Ask> {
    let meta = read(call?)?;
    Some(Ask {
        verb: field(meta, "verb")?.to_owned(),
        subject: field(meta, "subject").unwrap_or("this action").to_owned(),
        child: field(meta, "child").map(str::to_owned),
        stops: meta.get("stops") == Some(&Value::Bool(true)),
        always: field(meta, "always").map(str::to_owned),
        script: field(meta, "name") == Some("execute"),
        teammate: None,
    })
}

impl Ask {
    pub(super) fn of(mut self, teammate: Option<&str>) -> Self {
        self.teammate = teammate.map(str::to_owned);
        self
    }

    /// The label of an option of `kind`.
    pub fn label(&self, kind: &str) -> Option<String> {
        match kind {
            "reject_once" if self.stops => Some("Reject and stop".into()),
            "allow_always" => self.always.clone(),
            _ => None,
        }
    }

    /// The words before the subject.
    pub fn lead(&self, asker: Option<&str>) -> String {
        let verb = &self.verb;
        match (asker.or(self.teammate.as_deref().filter(|_| self.child.is_none())), &self.child) {
            (Some(name), None) if asker.is_none() => format!("{name} wants to {verb}"),
            (Some(name), _) => format!("{name} sub-agent wants to {verb}"),
            (None, Some(child)) => format!("Subagent \u{201c}{child}\u{201d} wants to {verb}"),
            (None, None) => format!("The agent is waiting for permission to {verb}"),
        }
    }

    /// The whole sentence of the card and the byte range of the subject in it. `repeated`: a
    /// block below says the subject in full, so a long one is cut here.
    pub fn words(&self, asker: Option<&str>, worktree: bool, repeated: bool) -> (String, std::ops::Range<usize>) {
        let mut words = self.lead(asker);
        words.push(' ');
        let start = words.len();
        let subject = self.subject.split_whitespace().collect::<Vec<_>>().join(" ");
        match subject.char_indices().nth(super::approvals::CHIP_CHARS) {
            Some((at, _)) if repeated => {
                words.push_str(subject[..at].trim_end());
                words.push('…');
            }
            _ => words.push_str(&subject),
        }
        let range = start..words.len();
        words.push_str(if worktree { " in its worktree." } else { "." });
        (words, range)
    }

    /// The sentence as one run of text, so the period sits right after the subject.
    pub(super) fn sentence(&self, t: &Tokens, asker: Option<&str>, worktree: bool, repeated: bool, phone: bool) -> El {
        let c = &t.colors;
        let (words, range) = self.words(asker, worktree, repeated);
        let span = rune::Span::new(range.start, range.end).mono().color(c.foreground).bg(c.muted, 2.0);
        let span = if phone { span } else { span.size(XS) };
        text(words).key("permission-sentence").font(if phone { TEXT_TOUCH } else { TEXT_SM }).color(c.muted_foreground).spans(vec![span]).wrap_anywhere().w_full().min_w(0.0)
    }

    /// The line under the answers.
    pub fn note(&self) -> String {
        let mut parts = Vec::new();
        if self.script {
            parts.push("One step of this script needs approval. OpenCode does not say which step.");
        }
        if self.always.is_some() {
            parts.push("\u{201c}Always allow\u{201d} saves a rule for this project.");
        }
        parts.push(match (self.stops, self.child.is_some()) {
            (true, true) => "Reject stops this subagent.",
            (true, false) => "Reject stops the agent.",
            (false, _) if self.script => "Reject fails this step, and the agent goes on.",
            (false, _) => "Choose an option to resume the agent.",
        });
        parts.join(" ")
    }

    /// The script, or the input the subject leaves out.
    pub fn input(&self, call: Option<&Object>) -> Option<String> {
        let call = call?;
        let input = call.get("rawInput")?.as_object()?;
        if self.script {
            return field(input, "code").map(|code| cut(code.trim().to_owned()));
        }
        if field(input, "command").is_some() {
            // The command has its own block.
            let dir = field(input, "workdir")?;
            return Some(format!("In folder {dir}"));
        }
        let mut rest = input.clone();
        let name = read(call).and_then(|meta| field(meta, "name")).unwrap_or_default();
        let said: &[&str] = match name {
            "read" | "edit" | "write" => &["path", "filePath"],
            "grep" | "glob" => &["pattern"],
            "websearch" => &["query"],
            "webfetch" => &["url"],
            "skill" => &["id"],
            "subagent" => &["agent"],
            _ => &[],
        };
        for key in said {
            rest.shift_remove(*key);
        }
        let mut shown = call.clone();
        shown.insert("rawInput".into(), Value::Object(rest.clone()));
        super::approval_args::arguments(Some(&shown), &self.subject)?;
        serde_json::to_string_pretty(&rest).ok().map(cut)
    }
}

/// The answers on a phone: the long "Always allow" label leaves no room beside it for the
/// refusal, so that takes a line of its own.
pub(super) fn stacked(start: Vec<El>, end: Vec<El>) -> El {
    col()
        .w_full()
        .gap(12.0)
        .child(super::prompt_card::actions(true, start, Vec::new()))
        .child(super::prompt_card::actions(true, Vec::new(), end))
}

fn diffs(call: Option<&Object>) -> Vec<&Value> {
    call.and_then(|c| c.get("content"))
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |items| items.iter().filter(|i| i.get("type").and_then(Value::as_str) == Some("diff")).collect())
}

/// The change the request would make.
pub(super) fn preview<S: 'static>(t: &'static Tokens, call: Option<&Object>) -> Option<El> {
    let diffs = diffs(call);
    if diffs.is_empty() {
        return None;
    }
    let offsets = super::diff_offset::offsets(call?);
    let blocks = diffs.into_iter().zip(offsets).enumerate().map(|(n, (item, offset))| {
        let block = diff::Block {
            key: format!("permission-diff-{n}"),
            path: item.get("path").and_then(Value::as_str).unwrap_or(""),
            old_text: item.get("oldText").and_then(Value::as_str),
            new_text: item.get("newText").and_then(Value::as_str).unwrap_or(""),
            running: false,
            failed: false,
            expanded: true,
            offset,
        };
        diff::edit_block(t, block, None::<fn(&mut S, String, usize)>, |_: &mut S| {})
    });
    Some(col().key("permission-preview").w_full().px(INSET).children(blocks.collect::<Vec<_>>()))
}

#[cfg(test)]
#[path = "opencode_tools_tests.rs"]
mod tests;
