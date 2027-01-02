//! `ToolCallCard`: one tool call in a turn's steps. An edit shows its diffs inline
//! (`EditDiffBlock`); every other call is a row (its kind's icon, the verb and what it acted on,
//! `+N −M` or a line range, the failure mark) that opens to the call's result: its text, a
//! terminal's output, a picture, or a diff it carries beside other content. The row shows how
//! long the call took once it was seen to settle, or "Running in background" and the elapsed
//! time of a command the agent left running; its label is the row's hover text.
//! `describeToolCall` and `readableOutput` are ported from `tool-call-summary.ts`; a call with no
//! kind of its own reads its tool name as words (`tool_names`), and a JSON result prints indented.

use rune::{El, col, el, icon, row, text};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;

use crate::ThinBar as _;
use super::background::Command;
use super::diff;
use crate::type_::{MONO_XS_RELAXED, TEXT_XS};
use crate::{IconActionButton, IconActionSize};

type Object = model::acp::types::Object;

const PATH_KEYS: [&str; 10] = ["path", "filePath", "file_path", "file", "target_file", "targetFile", "abspath", "absPath", "filename", "fileName"];
const COMMAND_KEYS: [&str; 4] = ["command", "cmd", "script", "commandLine"];
const QUERY_KEYS: [&str; 6] = ["query", "pattern", "q", "search", "searchTerm", "regex"];
const URL_KEYS: [&str; 4] = ["url", "uri", "href", "link"];
/// `READABLE_TEXT_KEYS`.
const TEXT_KEYS: [&str; 6] = ["output", "stdout", "result", "text", "content", "message"];
const FILE_OPEN_KINDS: [&str; 4] = ["read", "edit", "delete", "move"];

/// `firstString`: the first key holding a non-blank string, trimmed.
fn first_string<'a>(obj: Option<&'a Value>, keys: &[&str]) -> Option<&'a str> {
    let obj = obj?.as_object()?;
    keys.iter().filter_map(|k| obj.get(*k)?.as_str()).map(str::trim).find(|s| !s.is_empty())
}

fn first_number(obj: Option<&Value>, keys: &[&str]) -> Option<f64> {
    let obj = obj?.as_object()?;
    keys.iter().find_map(|k| obj.get(*k)?.as_f64())
}

fn kind(tool: &Object) -> &str {
    tool.get("kind").and_then(Value::as_str).unwrap_or("")
}

fn content(tool: &Object) -> &[Value] {
    tool.get("content").and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn is_diff(item: &Value) -> bool {
    item.get("type").and_then(Value::as_str) == Some("diff")
}

fn is_subagent(tool: &Object) -> bool {
    tool.get("subagent").is_some_and(|v| !v.is_null())
}

fn is_subagent_control(tool: &Object) -> bool {
    tool.get("subagentControl").is_some_and(|v| !v.is_null())
}

/// `isToolCallRunning`.
pub fn is_running(tool: &Object) -> bool {
    matches!(tool.get("status").and_then(Value::as_str), Some("pending" | "in_progress"))
}

/// `toolCallPath`: the first location, a path in the input, else the first diff's path.
pub fn path(tool: &Object) -> Option<&str> {
    let location = tool.get("locations").and_then(|l| l.get(0)).and_then(|l| l.get("path")).and_then(Value::as_str).filter(|p| !p.is_empty());
    location
        .or_else(|| first_string(tool.get("rawInput"), &PATH_KEYS))
        .or_else(|| content(tool).iter().filter(|c| is_diff(c)).find_map(|c| c.get("path")?.as_str().filter(|p| !p.is_empty())))
}

/// `describeToolCall`'s result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub verb: String,
    pub primary: String,
    pub detail: Option<String>,
    pub diff_stat: Option<(usize, usize)>,
}

fn verb(kind: &str, running: bool) -> &'static str {
    let (now, done) = match kind {
        "read" => ("Reading", "Read"),
        "edit" => ("Editing", "Edited"),
        "delete" => ("Deleting", "Deleted"),
        "move" => ("Moving", "Moved"),
        "search" => ("Searching", "Searched"),
        "execute" => ("Running", "Ran"),
        "think" => ("Thinking", "Thinking"),
        "fetch" => ("Fetching", "Fetched"),
        "switch_mode" => ("Switching mode", "Switched mode"),
        _ => ("", ""),
    };
    if running { now } else { done }
}

/// "L<start>-<end>" from the common range keys.
fn line_range(input: Option<&Value>) -> Option<String> {
    let start = first_number(input, &["startLine", "start_line", "start", "line", "lineStart"]);
    let end = first_number(input, &["endLine", "end_line", "end", "lineEnd"]);
    if let (Some(s), Some(e)) = (start, end) {
        return Some(format!("L{s}-{e}"));
    }
    let offset = first_number(input, &["offset"])?;
    let limit = first_number(input, &["limit", "count", "lines"]).filter(|l| *l > 0.0)?;
    Some(format!("L{offset}-{}", offset + limit))
}

/// The summed `+N −M` of the call's diffs, else the host's durable `diffStat`.
fn diff_stat(tool: &Object) -> Option<(usize, usize)> {
    let diffs: Vec<&Value> = content(tool).iter().filter(|c| is_diff(c)).collect();
    if diffs.is_empty() {
        let stat = tool.get("diffStat")?;
        let n = |k: &str| stat.get(k)?.as_u64().map(|v| v as usize);
        return Some((n("added")?, n("removed")?));
    }
    Some(diffs.iter().fold((0, 0), |(a, r), d| {
        let lines = diff::lines_of(d.get("oldText").and_then(Value::as_str), d.get("newText").and_then(Value::as_str).unwrap_or(""));
        let (da, dr) = diff::counts(&lines);
        (a + da, r + dr)
    }))
}

/// `describeToolCall`: the verb, what the call acted on, and its trailing meta.
/// `text` on one line: a heredoc command's newlines would otherwise lay out as lines the
/// collapsed row clips but still makes room for. Same byte length, so spans stay put.
fn one_line(text: &str) -> String {
    text.replace(['\n', '\r'], " ")
}

pub fn describe(tool: &Object) -> Summary {
    super::opencode_tools::describe(tool, described(tool))
}

fn described(tool: &Object) -> Summary {
    let input = tool.get("rawInput");
    let title = tool.get("title").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty());
    let k = kind(tool);
    let v = verb(k, is_running(tool)).to_owned();
    let plain = |verb: String, primary: &str| Summary { verb, primary: primary.to_owned(), detail: None, diff_stat: None };
    if is_subagent(tool) {
        let name = tool.get("subagent").and_then(|s| s.get("title")).and_then(Value::as_str).unwrap_or("");
        return plain(String::new(), name);
    }
    if is_subagent_control(tool) {
        return plain(String::new(), title.unwrap_or("Agent command"));
    }
    match k {
        "read" | "delete" | "move" => {
            let primary = path(tool).map_or_else(|| title.unwrap_or("file").to_owned(), |p| diff::base_name(p).to_owned());
            let detail = if k == "read" { line_range(input) } else { None };
            Summary { verb: v, primary, detail, diff_stat: None }
        }
        "edit" => {
            let primary = path(tool).map_or_else(|| title.unwrap_or("file").to_owned(), |p| diff::base_name(p).to_owned());
            let stat = diff_stat(tool);
            let detail = stat.map(|(a, r)| if r > 0 { format!("+{a} \u{2212}{r}") } else { format!("+{a}") });
            Summary { verb: v, primary, detail, diff_stat: stat }
        }
        "execute" => plain(v, first_string(input, &COMMAND_KEYS).or(title).unwrap_or("command")),
        "search" => plain(v, first_string(input, &QUERY_KEYS).or(title).unwrap_or("")),
        "fetch" => plain(v, first_string(input, &URL_KEYS).or(title).unwrap_or("")),
        "think" => plain(v, first_string(input, &["thought", "text", "message"]).or(title).unwrap_or("Thinking")),
        // A mode switch keeps its kind's verb ("Switched mode"), whatever its tool name.
        "switch_mode" => super::exit_plan::summary(tool).unwrap_or_else(|| plain(v, title.unwrap_or(k))),
        _ => match super::tool_names::human_title(tool, is_running(tool)) {
            Some(human) => Summary { verb: human.verb, primary: human.primary, detail: human.detail, diff_stat: None },
            None => plain(v, title.unwrap_or(if k.is_empty() { "Tool call" } else { k })),
        },
    }
}

/// `readableOutput`: a plain output field, else a unified diff the output carries, else nothing.
pub fn readable_output(value: Option<&Value>) -> String {
    let Some(value) = value.filter(|v| !v.is_null()) else { return String::new() };
    if let Some(s) = value.as_str() {
        return s.trim().to_owned();
    }
    if !value.is_object() {
        return String::new();
    }
    if let Some(direct) = first_string(Some(value), &TEXT_KEYS) {
        return direct.to_owned();
    }
    let meta = value.get("metadata");
    if let Some(d) = first_string(meta, &["diff"]) {
        return d.to_owned();
    }
    let file_diff = meta.and_then(|m| m.get("fileDiff")).or_else(|| value.get("fileDiff"));
    first_string(file_diff, &["patch", "diff"]).unwrap_or("").to_owned()
}

/// `extractItemText`: readable text on an item of an unknown type, one level deep.
fn item_text(item: &Value) -> Option<&str> {
    first_string(Some(item), &TEXT_KEYS).or_else(|| TEXT_KEYS.iter().find_map(|k| item.get(*k).filter(|v| v.is_object()).and_then(|v| first_string(Some(v), &TEXT_KEYS))))
}

/// `toolIconName`: the robot for a sub-agent call, else the kind's icon, else the icon of the
/// call's recognized tool name, else the wrench (`tool`).
pub fn icon_name(tool: &Object) -> &'static str {
    if is_subagent(tool) || is_subagent_control(tool) {
        return "agent";
    }
    match kind(tool) {
        "read" => "read",
        "edit" => "edit",
        "delete" => "delete",
        "move" => "move",
        "search" => "search",
        "execute" => "execute",
        "think" => "think",
        "fetch" => "fetch",
        "switch_mode" if super::exit_plan::is_exit_plan(tool) => "plan",
        "switch_mode" => "switch",
        _ => super::tool_names::human_title(tool, false).map_or("tool", |h| h.icon),
    }
}

/// `ICONS[toolIconName]`.
pub fn glyph(tool: &Object) -> &'static rune::Icon {
    match icon_name(tool) {
        "agent" => &i::BOT,
        "read" => &i::FILE_TEXT,
        "edit" => &i::FILE_EDIT,
        "delete" => &i::TRASH2,
        "move" => &i::FOLDER_INPUT,
        "search" => &i::SEARCH,
        "execute" => &i::TERMINAL_SQUARE,
        "think" => &i::BRAIN,
        "fetch" => &i::GLOBE,
        "switch" => &i::SHUFFLE,
        "plan" => &i::LIST_CHECKS,
        "question" => &i::HELP_CIRCLE,
        "chat" => &i::MESSAGE_SQUARE,
        "mcp" => &i::PLUG,
        "skill" => &i::SPARKLES,
        _ => &i::WRENCH,
    }
}

/// `prettyPrintsJson`: a JSON text result prints indented, save a file read's contents and a
/// command's output, which show as the agent produced them.
pub fn pretty_prints_json(tool: &Object) -> bool {
    !matches!(kind(tool), "read" | "execute")
}

/// `PRETTY_JSON_MAX_DEPTH`: a result nested deeper than this keeps its own layout.
pub const PRETTY_JSON_MAX_DEPTH: usize = 32;

/// `PRETTY_JSON_MAX_ADDED`: the most whitespace indenting may add before a result keeps its own
/// layout. Counting only the added (ASCII) whitespace makes both clients agree whatever the text's
/// encoding, and bounds the output at the input plus this much.
pub const PRETTY_JSON_MAX_ADDED: usize = 256 * 1024;

/// `prettyJsonResult`: a text result holding a JSON object or array, re-indented two spaces per
/// level with its own tokens kept verbatim, or None when it is not one, or when it nests past
/// `PRETTY_JSON_MAX_DEPTH` or indenting it would add more than `PRETTY_JSON_MAX_ADDED`.
pub fn pretty_json(text: &str) -> Option<String> {
    let json = model::js_trim(text).as_bytes();
    if !matches!(json.first(), Some(b'{' | b'[')) {
        return None;
    }
    // Depth first: serde_json refuses past 128 levels where JSON.parse does not, and the cap
    // keeps both clients on the same answer.
    if nesting_exceeds(json, PRETTY_JSON_MAX_DEPTH) {
        log::debug!("tool result JSON nests past {PRETTY_JSON_MAX_DEPTH} levels; shown as sent");
        return None;
    }
    serde_json::from_slice::<serde::de::IgnoredAny>(json).ok()?;
    let space = |b: u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r');
    let mut out: Vec<u8> = Vec::with_capacity(json.len() * 2);
    let (mut depth, mut in_string, mut escaped) = (0usize, false, false);
    let mut added = 0usize;
    let newline = |out: &mut Vec<u8>, depth: usize, added: &mut usize| {
        out.push(b'\n');
        out.extend(std::iter::repeat_n(b' ', depth * 2));
        *added += 1 + depth * 2;
    };
    let mut at = 0;
    while at < json.len() {
        let b = json[at];
        at += 1;
        if in_string {
            out.push(b);
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            continue;
        }
        match b {
            b'"' => {
                in_string = true;
                out.push(b);
            }
            b'{' | b'[' => {
                let close = if b == b'{' { b'}' } else { b']' };
                let next = at + json[at..].iter().take_while(|c| space(**c)).count();
                if json.get(next) == Some(&close) {
                    out.extend([b, close]);
                    at = next + 1;
                } else {
                    depth += 1;
                    out.push(b);
                    newline(&mut out, depth, &mut added);
                }
            }
            b'}' | b']' => {
                depth = depth.saturating_sub(1);
                newline(&mut out, depth, &mut added);
                out.push(b);
            }
            b',' => {
                out.push(b);
                newline(&mut out, depth, &mut added);
            }
            b':' => {
                out.extend(*b": ");
                added += 1;
            }
            _ if space(b) => {}
            _ => out.push(b),
        }
        if added > PRETTY_JSON_MAX_ADDED {
            log::debug!("tool result JSON would grow past {PRETTY_JSON_MAX_ADDED} added bytes; shown as sent");
            return None;
        }
    }
    String::from_utf8(out).ok()
}

/// Whether the brackets outside strings nest deeper than `max`.
pub(crate) fn nesting_exceeds(json: &[u8], max: usize) -> bool {
    let (mut depth, mut in_string, mut escaped) = (0usize, false, false);
    for &b in json {
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'{' | b'[' => {
                depth += 1;
                if depth > max {
                    return true;
                }
            }
            b'}' | b']' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    false
}

/// `RESULT_BLOCK_CLASS`: monospace output in a bordered box that scrolls past 288 points. `key`
/// names it among its card's items, which keeps each box's scroll its own.
fn result_block(t: &Tokens, key: &str, words: &str, lang: Option<&str>) -> El {
    let c = &t.colors;
    let mut body = text(words.to_owned()).font(MONO_XS_RELAXED).color(c.foreground.alpha(0.9)).wrap();
    if let Some(lang) = lang {
        let highlights = crate::markdown::recut(words, rune_kit::syntax::Highlighter::builtin().highlight(Some(lang), words).to_vec());
        body = body.spans(crate::markdown::syntax_theme(t).spans(&highlights, 0));
    }
    col()
        .key(format!("{key}-output"))
        .w_full()
        .max_h(288.0)
        .radius(4.0)
        .border(1.0, c.border.alpha(0.4))
        .fill(c.background.alpha(0.6))
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .child(col().w_full().px(8.0).py(6.0).child(body))
        .thin_bar(t)
}

/// `formatDuration`: a settled call's elapsed time, `840ms`, `2.4s`, `75s`.
pub fn format_duration(ms: f64) -> String {
    if ms < 1000.0 {
        return format!("{}ms", ms.round().max(0.0));
    }
    if ms < 60_000.0 {
        return format!("{:.1}s", ms / 1000.0);
    }
    format!("{}s", (ms / 1000.0).round())
}

/// The `data:` source of an ACP image block (`chatMediaFromBlock`'s inline bytes): its `data`
/// as given when it is already a `data:` URL, else base64 under its MIME type. None without data.
pub fn image_source(block: &Value) -> Option<String> {
    let data = block.get("data").and_then(Value::as_str).map(str::trim).filter(|d| !d.is_empty())?;
    if data.starts_with("data:") {
        return Some(data.to_owned());
    }
    let mime = block.get("mimeType").and_then(Value::as_str).filter(|m| m.starts_with("image/")).unwrap_or("image/png");
    Some(format!("data:{mime};base64,{data}"))
}

fn plain_text(t: &Tokens, words: &str) -> El {
    text(words.to_owned()).font(TEXT_XS).color(t.colors.foreground.alpha(0.9)).wrap()
}

/// Where a result's pictures come from and what a press on one does.
struct Media<'a, S> {
    images: Option<&'a crate::markdown::Images>,
    open: Option<&'a super::attachments::OnImageOpen<S>>,
    clips: Option<&'a super::playable::Clips<S>>,
}

// By hand: a derive would ask `S: Copy`, but only references are copied.
impl<S> Clone for Media<'_, S> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<S> Copy for Media<'_, S> {}

/// `renderContentItem`; `key` names the item within its card.
fn item<S: 'static>(t: &'static Tokens, key: &str, it: &Value, lang: Option<&str>, json: bool, terminal: (&str, Option<i64>), media: Media<'_, S>) -> Option<El> {
    match it.get("type").and_then(Value::as_str) {
        Some("diff") => {
            let path = it.get("path").and_then(Value::as_str).unwrap_or("");
            Some(diff::preview(t, path, it.get("oldText").and_then(Value::as_str), it.get("newText").and_then(Value::as_str).unwrap_or("")))
        }
        Some("content") => {
            let block = it.get("content")?;
            match block.get("type").and_then(Value::as_str) {
                Some("text") => {
                    let words = block.get("text").and_then(Value::as_str).unwrap_or("");
                    // A JSON result (an MCP tool's response) reads as indented code, not prose.
                    let pretty = if json && lang.is_none() { pretty_json(words) } else { None };
                    Some(match (lang, pretty) {
                        (Some(_), _) => result_block(t, key, words, lang),
                        (None, Some(pretty)) => result_block(t, key, &pretty, None),
                        (None, None) => plain_text(t, words),
                    })
                }
                // `MediaBlocks blocks={[block]}`: an image tile with its own viewer, a file
                // card or embedded text.
                _ => {
                    let items = model::chat_media::attachments(std::slice::from_ref(block));
                    super::attachments::media_blocks(t, key, &items, media.images, media.open, media.clips)
                }
            }
        }
        Some("terminal") => {
            let c = &t.colors;
            let id = it.get("terminalId").and_then(Value::as_str);
            let mut label = id.map_or_else(|| "Terminal".to_owned(), |id| format!("Terminal {id}"));
            if let Some(code) = terminal.1 {
                label.push_str(&format!(" \u{b7} exit {code}"));
            }
            let mut out = col().w_full().gap(4.0).child(
                row().w_full().px(8.0).py(4.0).radius(4.0).border(1.0, c.border.alpha(0.4)).child(text(label).font(TEXT_XS).color(c.muted_foreground)),
            );
            if !terminal.0.is_empty() {
                out = out.child(result_block(t, key, terminal.0, None));
            }
            Some(out)
        }
        _ => item_text(it).map(|words| plain_text(t, words)),
    }
}

/// Shows the `n`-th diff of a card in full.
pub type ExpandDiff<S> = std::rc::Rc<dyn Fn(&mut S, usize)>;
/// Opens a file, at a line when one is given.
pub type OpenFile<S> = std::rc::Rc<dyn Fn(&mut S, String, Option<usize>)>;

/// How a card answers: the reader's toggles and the file opener.
pub struct Actions<S> {
    pub toggle: Box<dyn Fn(&mut S)>,
    pub expand_diff: ExpandDiff<S>,
    pub open_file: Option<OpenFile<S>>,
    /// Opens the image viewer from a result's image tile.
    pub open_image: Option<super::attachments::OnImageOpen<S>>,
}

/// What the reader set on this card (its result open, and which diffs show in full) and what
/// the chat knows beside the call.
pub struct Shown<'a, S> {
    pub open: bool,
    pub expanded: &'a dyn Fn(usize) -> bool,
    /// Arrival to the settle the view saw (`endedAt - timestamp`); None for a call loaded settled.
    pub duration_ms: Option<f64>,
    /// The command the agent left running from this call, running or ended (`useBackgroundCommand`).
    pub background: Option<&'a Command>,
    /// The wall clock (epoch ms) a running background command's elapsed time reads.
    pub now: f64,
    /// Pictures for image results, from the chat's image cache.
    pub images: Option<&'a crate::markdown::Images>,
    /// The other MCP server this call ran on, when the row should use that server's icon.
    pub mcp_server: Option<String>,
    /// That server's resolved icon, when the host has one and it has decoded.
    pub mcp_image: Option<rune::Image>,
    /// Inline video and audio in a tool result.
    pub clips: Option<&'a super::playable::Clips<S>>,
    /// The reveal count of the ring this card wears while the agents tray's row for it was just
    /// pressed (`RevealRing`); a new count mounts a new ring.
    pub ring: Option<u64>,
}

/// The card for `tool` keyed `key`.
pub fn card<S: 'static>(t: &'static Tokens, key: &str, tool: &Object, shown: Shown<S>, actions: Actions<S>) -> El {
    card_in(t, key, tool, shown, actions, None)
}

/// [`card`] in a chat, whose Markdown hooks a plan's links use.
pub(super) fn card_in<S: 'static>(t: &'static Tokens, key: &str, tool: &Object, shown: Shown<S>, actions: Actions<S>, links: Option<&crate::markdown::Hooks<S>>) -> El {
    let c = &t.colors;
    let items = content(tool);
    let has_diff = items.iter().any(is_diff);
    let terminal_output = tool.get("terminalOutput").and_then(Value::as_str).unwrap_or("");
    let exit = tool.get("terminalExitCode").and_then(Value::as_i64);
    let result = if items.is_empty() { readable_output(tool.get("rawOutput")) } else { String::new() };
    let status = tool.get("status").and_then(Value::as_str).unwrap_or("pending");
    let failed = status == "failed";
    let running = is_running(tool);
    let detail_items: Vec<&Value> = items.iter().filter(|it| !(has_diff && is_diff(it))).collect();
    let has_detail = !detail_items.is_empty() || (!has_diff && !result.is_empty()) || !terminal_output.is_empty() || super::exit_plan::has_detail(tool) || super::opencode_tools::has_script(tool);
    let lang = (kind(tool) == "read").then(|| path(tool).and_then(rune_kit::syntax::lang_for_path)).flatten();
    let json = pretty_prints_json(tool);

    let offsets = if has_diff { super::diff_offset::offsets(tool) } else { Vec::new() };
    let diffs = items.iter().enumerate().filter(|(_, it)| is_diff(it)).zip(offsets).map(|((n, it), offset)| {
        let expand = actions.expand_diff.clone();
        let open = actions.open_file.clone();
        diff::edit_block(
            t,
            diff::Block {
                key: format!("{key}-diff-{n}"),
                path: it.get("path").and_then(Value::as_str).unwrap_or(""),
                old_text: it.get("oldText").and_then(Value::as_str),
                new_text: it.get("newText").and_then(Value::as_str).unwrap_or(""),
                running,
                failed,
                expanded: (shown.expanded)(n),
                offset,
            },
            open.map(|open| move |s: &mut S, path: String, line: usize| open(s, path, Some(line))),
            move |s: &mut S| expand(s, n),
        )
    });
    let inline = has_diff.then(|| col().key(format!("{key}-diffs")).w_full().px(4.0).children(diffs.collect::<Vec<_>>()));
    if has_diff && !has_detail {
        return inline.unwrap_or_else(el);
    }

    let summary = describe(tool);
    let label = format!("{} {}", summary.verb, summary.primary).trim().to_owned();
    let font = TEXT_XS;
    let in_background = shown.background.filter(|b| b.running);
    // A command left running is a filled card of its own (Wonder S15), not a row.
    if let Some(bg) = in_background {
        let ring = shown.ring.map(|nonce| reveal_ring(t, key, nonce));
        return super::tool_call_background::card(t, key, tool, bg, &shown, actions, ring);
    }
    // `<Spinner size={13} decorative />` while the command runs on: the shared comet ring, which
    // turns (the runtime holds it still under reduced motion and off screen).
    let mark = match in_background {
        Some(_) => crate::Spinner::new().size(13.0).decorative().build(c.muted_foreground, false).key(format!("{key}-spinner")),
        None => match shown.mcp_server.as_deref().and_then(|name| {
            crate::composer::connectors::server_logo(t, name, shown.mcp_image.as_ref(), 14.0)
        }) {
            Some(mark) => mark,
            None => icon(glyph(tool), 13.0).color(if failed { c.destructive } else { c.muted_foreground }),
        },
    };
    let mut line = row().grow(1.0).min_w(0.0).min_h(28.0).gap(8.0).items_center().child(mark);
    let (words, hover, name) = if let Some(bg) = in_background {
        let what = bg.command.as_deref().unwrap_or(&summary.primary);
        let shown = format!("Running in background {what}");
        let spans = vec![rune::Span::new(shown.len() - what.len(), shown.len()).color(c.foreground).weight(500.0)];
        let words = text(one_line(&shown)).font(font).color(c.muted_foreground).spans(spans).single_line().truncate().min_w(0.0);
        (words, bg.command.clone().unwrap_or_else(|| label.clone()), shown)
    } else if running {
        (crate::shimmer_text(t, format!("{}\u{2026}", one_line(&label)), font, false).min_w(0.0), label.clone(), label.clone())
    } else {
        let mut spans = Vec::new();
        let mut shown = String::new();
        if !summary.verb.is_empty() {
            shown.push_str(&summary.verb);
            shown.push(' ');
        }
        let start = shown.len();
        shown.push_str(&summary.primary);
        spans.push(rune::Span::new(start, shown.len()).color(if failed { c.destructive } else { c.foreground }).weight(500.0));
        (text(one_line(&shown)).font(font).color(c.muted_foreground).spans(spans).single_line().truncate().min_w(0.0), label.clone(), label.clone())
    };
    // `title={label}` on the truncating span: the whole label on hover.
    line = line.child(row().key(format!("{key}-label")).grow(1.0).min_w(0.0).help(hover).child(words));
    let meta = TEXT_XS;
    if in_background.is_none() {
        if let Some((a, r)) = summary.diff_stat {
            line = line.child(diff::stat(t, a, r, false, meta));
        } else if let Some(d) = &summary.detail {
            line = line.child(text(d.clone()).font(meta).color(c.muted_foreground));
        }
    }
    if has_detail {
        line = line.key(format!("{key}-toggle")).role("button").label(name).focusable(true).on_press(move |s: &mut S, tx: &mut rune::Tx| {
            (actions.toggle)(s);
            // `CollapseExpandMotion motion="chat"`: the result opens and shuts on the 250 ms tween.
            super::turn::glide(tx, crate::base::shimmer_text::reduced_motion());
        });
    }
    let mut head = row().w_full().min_h(28.0).gap(8.0).px(4.0).items_center().child(line);
    // `BackgroundCommandElapsed` for a background command, else the observed duration.
    let elapsed = match shown.background {
        // A command with no start stamp has no elapsed time to show (the clock skips it too).
        Some(bg) => (bg.started_ms > 0.0).then(|| super::background::elapsed(bg.ended_ms.unwrap_or(shown.now) - bg.started_ms)),
        None => shown.duration_ms.map(format_duration),
    };
    if let Some(elapsed) = elapsed {
        head = head.child(text(elapsed).key(format!("{key}-elapsed")).font(meta).color(c.muted_foreground).single_line().min_w(28.0).align(rune::Align::End));
    }
    if failed {
        head = head.child(icon(&i::ALERT_CIRCLE, 12.0).color(c.destructive));
    }
    if has_detail {
        head = head.child(super::turn::chevron(shown.open, 13.0, c.muted_foreground));
    }
    let file = FILE_OPEN_KINDS.contains(&kind(tool)).then(|| path(tool)).flatten();
    if let (Some(open), Some(file)) = (actions.open_file.clone(), file) {
        let file = file.to_owned();
        head = head.child(IconActionButton::new(&i::EXTERNAL_LINK, "Open file").size(IconActionSize::Sm).build(t).key(format!("{key}-open")).on_press(move |s: &mut S| open(s, file.clone(), None)));
    }
    let mut body = col().key(key.to_owned()).w_full().child(head);
    if let Some(nonce) = shown.ring {
        body = body.child(reveal_ring(t, key, nonce));
    }
    // An answered `ask_user` keeps what the user chose under its question.
    let answer = super::tool_results::ask_user_answer(tool);
    if let Some(words) = super::tool_results::ask_user_answer_line(answer.as_ref()) {
        body = body.child(answer_line(t, key, &words, answer.is_some_and(|a| a.cancelled)));
    }
    if has_detail && shown.open {
        let mut blocks: Vec<El> = if let Some(plan) = super::exit_plan::detail(t, key, tool, links) {
            plan
        } else if !detail_items.is_empty() {
            let media = Media { images: shown.images, open: actions.open_image.as_ref(), clips: shown.clips };
            detail_items.iter().enumerate().filter_map(|(n, it)| item(t, &format!("{key}-item{n}"), it, lang, json, (terminal_output, exit), media)).collect()
        } else if !result.is_empty() {
            let pretty = if json && lang.is_none() { pretty_json(&result) } else { None };
            vec![result_block(t, key, pretty.as_deref().unwrap_or(&result), lang)]
        } else if terminal_output.is_empty() && super::opencode_tools::has_script(tool) {
            Vec::new()
        } else {
            let words = match exit {
                Some(code) => format!("{terminal_output}\nexit {code}"),
                None => terminal_output.to_owned(),
            };
            vec![result_block(t, key, &words, lang)]
        };
        blocks.extend(super::opencode_tools::script(t, key, tool, |key, words| result_block(t, key, words, None)));
        body = body.child(
            // No `w_full`: a full width plus the 16 pt inset ran every open result 16 pt past
            // the column. A column child stretches to what the margin leaves.
            col()
                .key(format!("{key}-detail"))
                .min_w(0.0)
                .ml(16.0)
                .gap(6.0)
                .px(8.0)
                .pt(6.0)
                .pb(8.0)
                .border_sides([0.0, 0.0, 0.0, 1.0], c.border.alpha(0.5))
                .transition(super::turn::fold_body(crate::base::shimmer_text::reduced_motion()))
                .children(blocks),
        );
    }
    match inline {
        Some(inline) => col().w_full().child(inline).child(body),
        None => body,
    }
}

/// `RevealRing`: the outline over a card the agents tray revealed (Wonder "S15 Background
/// Command Revealed"), a `primary` ring with its soft glow round the card's bounds. The glow is
/// widening rings: a blurred shadow would also tint the text inside, as this overlay has no fill. An overlay
/// whose opacity moves (150 ms in, 1.2 s hold, 400 ms out), never an animated shadow; under
/// reduced motion it shows at full opacity, with no fades. It takes no room and no pointer.
fn reveal_ring(t: &Tokens, key: &str, nonce: u64) -> El {
    let c = &t.colors;
    let ring = [2.0, 4.0, 6.0, 8.0].into_iter().fold(el(), |ring, spread| {
        ring.box_shadow(rune::Shadow { spread, color: c.primary.alpha(0.04), ..rune::Shadow::default() })
    });
    let ring = ring
        .key(format!("{key}-ring-{nonce}"))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .radius(12.0)
        .border(1.0, c.primary)
        .a11y_hidden();
    match super::tray_motion::reveal_ring_sequence(crate::base::shimmer_text::reduced_motion()) {
        Some(fade) => ring.sequence(fade),
        None => ring,
    }
}

/// The `ask-user-answer` line: "Answered <choices>" (the choices medium weight), or a muted
/// "Dismissed", on the result's left rule.
fn answer_line(t: &Tokens, key: &str, words: &str, dismissed: bool) -> El {
    let c = &t.colors;
    let font = TEXT_XS;
    let line = if dismissed {
        text(words.to_owned()).font(font).color(c.muted_foreground).wrap()
    } else {
        let shown = format!("Answered {words}");
        let spans = vec![rune::Span::new(shown.len() - words.len(), shown.len()).color(c.foreground).weight(500.0)];
        text(shown).font(font).color(c.muted_foreground).spans(spans).wrap()
    };
    col().key(format!("{key}-answer")).min_w(0.0).ml(16.0).px(8.0).pb(6.0).border_sides([0.0, 0.0, 0.0, 1.0], c.border.alpha(0.5)).child(line)
}

/// `ACTIVITY_PHRASES`: each category's settled verb, running verb, and one and many forms, in
/// `ACTIVITY_CATEGORY_RULES` order of first match.
type Category = [&'static str; 4];

fn category(tool: &Object) -> Category {
    let created = || {
        let diffs: Vec<&Value> = content(tool).iter().filter(|c| is_diff(c)).collect();
        !diffs.is_empty() && diffs.iter().all(|d| d.get("oldText").is_none_or(Value::is_null))
    };
    let background = tool.get("subagent").and_then(|s| s.get("background")).and_then(Value::as_bool) == Some(true);
    match kind(tool) {
        _ if is_subagent_control(tool) => ["sent", "sending", "1 agent command", "{} agent commands"],
        _ if background => ["ran", "running", "1 background agent", "{} background agents"],
        _ if is_subagent(tool) => ["ran", "running", "1 agent", "{} agents"],
        "execute" => ["ran", "running", "1 command", "{} commands"],
        "read" => ["read", "reading", "1 file", "{} files"],
        "edit" if created() => ["created", "creating", "1 file", "{} files"],
        "edit" => ["edited", "editing", "1 file", "{} files"],
        "delete" => ["deleted", "deleting", "1 file", "{} files"],
        "move" => ["moved", "moving", "1 file", "{} files"],
        "search" => ["ran", "running", "1 search", "{} searches"],
        "fetch" => ["fetched", "fetching", "1 page", "{} pages"],
        "switch_mode" if super::exit_plan::is_exit_plan(tool) => ["proposed", "proposing", "1 plan", "{} plans"],
        "switch_mode" => ["switched", "switching", "mode", "mode {} times"],
        _ => ["used", "using", "1 tool", "{} tools"],
    }
}

/// `summarizeToolActivity`: "Thought 2 times, ran 3 commands" and the summed `+N −M`; past
/// four phrases the rest count as "and N more". None with neither calls nor thoughts. The calls
/// that still run (`running`) count apart, in the present: "ran 2 commands, running 1 command".
pub fn summarize(calls: &[&Object], thoughts: usize, running: impl Fn(&Object) -> bool) -> Option<(String, usize, usize)> {
    if calls.is_empty() && thoughts == 0 {
        return None;
    }
    let mut counts: Vec<((&str, &str, &str), usize)> = Vec::new();
    let (mut added, mut removed) = (0, 0);
    for call in calls {
        let [settled, present, one, many] = category(call);
        let phrase = (if running(call) { present } else { settled }, one, many);
        match counts.iter_mut().find(|(c, _)| *c == phrase) {
            Some((_, n)) => *n += 1,
            None => counts.push((phrase, 1)),
        }
        if let Some((a, r)) = describe(call).diff_stat {
            added += a;
            removed += r;
        }
    }
    if thoughts > 0 {
        counts.insert(0, (("thought", "", "{} times"), thoughts));
    }
    let phrase = |((verb, one, many), n): &((&str, &str, &str), usize)| {
        let what = if *n == 1 { (*one).to_owned() } else { many.replace("{}", &n.to_string()) };
        format!("{verb} {what}").trim_end().to_owned()
    };
    let mut label = counts.iter().take(4).map(phrase).collect::<Vec<_>>().join(", ");
    let hidden: usize = counts.iter().skip(4).map(|(_, n)| n).sum();
    if hidden > 0 {
        label.push_str(&format!(", and {hidden} more"));
    }
    let mut chars = label.chars();
    let label = chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default();
    Some((label, added, removed))
}
