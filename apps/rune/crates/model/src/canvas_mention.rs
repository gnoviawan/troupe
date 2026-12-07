//! Canvas mentions (`lib/composer/canvas-tokens.ts` and `lib/canvas-mention.ts`): layers on the
//! project's Troupe Canvas that the user mentioned from the composer's `@` menu.
//!
//! A pill's display token is `\u{E00E}<label>\u{1F}<id>[,<id>…]\u{E00F}`. The ids are figcraft
//! node ids (u64) kept as decimal text. On the wire each pill becomes
//! `(canvas: <label> [troupe-canvas:<ids>])` where it stands, and each layer's summary, read
//! from the open canvas at send time, rides in its own `<troupe-canvas>` block.

use serde_json::{Value, json};

pub const TOKEN_START: char = '\u{E00E}';
pub const TOKEN_END: char = '\u{E00F}';
pub const TOKEN_SEP: char = '\u{1F}';

/// Longest pill label; a longer layer name is cut with an ellipsis.
pub const MAX_LABEL_CHARS: usize = 60;
/// Total envelope characters one send carries across all canvas pills.
pub const CONTEXT_CHARS: usize = 12_000;
/// Selected layers whose names are looked up for the menu row.
pub const MAX_SELECTION_LOOKUPS: usize = 20;
/// Layers summarised per pill (a large selection names the rest only by id).
pub const MAX_LAYERS_PER_REF: usize = 12;
/// Children listed under one layer before a `… N more` line.
const MAX_CHILDREN_LISTED: usize = 20;
/// Child levels under each mentioned layer.
pub const SUMMARY_DEPTH: u32 = 2;
const MAX_TEXT_PREVIEW: usize = 80;

pub const MENU_FIELDS: [&str; 4] = ["name", "type", "width", "height"];
pub const SUMMARY_FIELDS: [&str; 8] = ["name", "type", "width", "height", "absoluteBounds", "characters", "mainComponentName", "visible"];

/// One mentioned set of layers: what the pill shows and the node ids, in pick order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanvasRef {
    pub label: String,
    pub ids: Vec<String>,
}

impl CanvasRef {
    /// `canvasRefKey`: two pills naming the same layers are one mention.
    pub fn key(&self) -> String {
        self.ids.join(",")
    }
}

/// A node id: a u64 in its canonical decimal form, so it can be written as a raw JSON number
/// (`012` or a value past `u64::MAX` would make the params invalid or change the id).
fn is_id(id: &str) -> bool {
    id.bytes().all(|b| b.is_ascii_digit()) && id.parse::<u64>().is_ok_and(|n| n.to_string() == id)
}

fn is_control(c: char) -> bool {
    ('\u{E000}'..='\u{E011}').contains(&c) || c == TOKEN_SEP || c == '[' || c == ']'
}

/// `canvasLabelText`: one line, no sentinels or brackets, whitespace runs as one space, capped.
pub fn label_text(label: &str) -> String {
    let clean: String = label.chars().filter(|c| !is_control(*c)).collect();
    let flat = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = flat.chars().collect();
    if chars.len() > MAX_LABEL_CHARS {
        chars[..MAX_LABEL_CHARS - 1].iter().chain(std::iter::once(&'…')).collect()
    } else {
        flat
    }
}

/// `normalizeCanvasIds`: valid ids only, trimmed, deduplicated, in order.
pub fn normalize_ids<S: AsRef<str>>(ids: &[S]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in ids {
        let id = id.as_ref().trim();
        if is_id(id) && !out.iter().any(|seen| seen == id) {
            out.push(id.to_owned());
        }
    }
    out
}

/// `canvasToken`.
pub fn token(r: &CanvasRef) -> String {
    let label = label_text(&r.label);
    let label = if label.is_empty() { "Canvas layer".to_owned() } else { label };
    format!("{TOKEN_START}{label}{TOKEN_SEP}{}{TOKEN_END}", normalize_ids(&r.ids).join(","))
}

/// The ref inside a token (between its sentinels), or None for a malformed one: an empty label,
/// or any id that is not decimal digits.
pub fn decode(inner: &str) -> Option<CanvasRef> {
    let (label, raw) = inner.rsplit_once(TOKEN_SEP)?;
    if label.is_empty() {
        return None;
    }
    let raw: Vec<&str> = raw.split(',').collect();
    let ids = normalize_ids(&raw);
    (!ids.is_empty() && ids.len() == raw.len()).then(|| CanvasRef { label: label.to_owned(), ids })
}

/// Why a mentioned layer's details are not in the send (`CanvasGap`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gap {
    /// The canvas is not open, or a read failed.
    Closed,
    /// None of the ref's layers was found.
    Missing,
    /// The send's context budget ran out.
    Omitted,
}

impl Gap {
    fn note(self) -> &'static str {
        match self {
            Gap::Closed => ", details unavailable: the canvas is not open",
            Gap::Missing => ", details unavailable: layer not found",
            Gap::Omitted => ", details omitted: context limit",
        }
    }
}

/// One more backslash before every `(canvas\*: ` in the label, so a name round-trips.
fn escape_label(label: &str) -> String {
    let mut out = String::new();
    let mut rest = label;
    while let Some(at) = rest.find("(canvas") {
        out.push_str(&rest[..at + 7]);
        let after = &rest[at + 7..];
        let slashes = after.chars().take_while(|c| *c == '\\').count();
        if after[slashes..].starts_with(": ") {
            out.push('\\');
        }
        out.push_str(&after[..slashes]);
        rest = &after[slashes..];
    }
    out.push_str(rest);
    out
}

/// `canvasWireLabel`: `(canvas: <label>[, gap note] [troupe-canvas:<ids>])`.
pub fn wire_label(r: &CanvasRef, gap: Option<Gap>) -> String {
    format!("(canvas: {}{} [troupe-canvas:{}])", escape_label(&r.label), gap.map_or("", Gap::note), r.key())
}

/// The inverse of [`escape_label`]: one backslash less before every `(canvas\+: `.
fn unescape_label(label: &str) -> String {
    let mut out = String::new();
    let mut rest = label;
    while let Some(at) = rest.find("(canvas\\") {
        out.push_str(&rest[..at + 7]);
        let after = &rest[at + 7..];
        let slashes = after.chars().take_while(|c| *c == '\\').count();
        if after[slashes..].starts_with(": ") {
            out.push_str(&after[1..slashes]);
        } else {
            out.push_str(&after[..slashes]);
        }
        rest = &after[slashes..];
    }
    out.push_str(rest);
    out
}

/// `restoreCanvasLabels`: each well-formed wire label in a restored message becomes its pill.
pub fn restore_labels(text: &str) -> String {
    const OPEN: &str = "(canvas: ";
    const IDS: &str = " [troupe-canvas:";
    if !text.contains("[troupe-canvas:") {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut i = 0;
    while let Some(found) = text[i..].find(OPEN) {
        let start = i + found;
        let body_at = start + OPEN.len();
        // The label is one line and stops at a later `(canvas: `, so typed text never swallows a
        // real label; the id suffix ties it to layers.
        let line_end = text[body_at..].find('\n').map_or(text.len(), |n| body_at + n);
        let next_open = text[body_at..line_end].find(OPEN).map_or(line_end, |n| body_at + n);
        // The label is lazy: the first ` [troupe-canvas:<ids>])` after at least one character.
        let restored = text[body_at..next_open].match_indices(IDS).filter(|(n, _)| *n > 0).find_map(|(n, _)| {
            let ids_at = body_at + n + IDS.len();
            let close = text[ids_at..line_end].find("])")? + ids_at;
            let ids = &text[ids_at..close];
            if ids.is_empty() || !ids.split(',').all(is_id) {
                return None;
            }
            let mut label = &text[body_at..body_at + n];
            for gap in [Gap::Closed, Gap::Missing, Gap::Omitted] {
                if let Some(cut) = label.strip_suffix(gap.note()) {
                    label = cut;
                    break;
                }
            }
            let name = unescape_label(label);
            let r = decode(&format!("{name}{TOKEN_SEP}{ids}"))?;
            Some((token(&r), close + 2))
        });
        match restored {
            Some((pill, end)) => {
                out.push_str(&text[i..start]);
                out.push_str(&pill);
                i = end;
            }
            None => {
                out.push_str(&text[i..body_at]);
                i = body_at;
            }
        }
    }
    out.push_str(&text[i..]);
    out
}

const CLOSE_TAG: &str = "</troupe-canvas>";
const ENVELOPE_INTRO: &str = "Layers the user mentioned on the Troupe Canvas, read when the message was sent. The ids work with the canvas tools: get_node for every property, select, screenshot and export.";

fn escape_attr(value: &str) -> String {
    value.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;")
}

/// `canvasEnvelope`: the context block for one mentioned ref.
pub fn envelope(r: &CanvasRef, body: &str) -> String {
    let safe = body.replace(CLOSE_TAG, "<\\/troupe-canvas>");
    format!("<troupe-canvas ids=\"{}\" label=\"{}\">\n{ENVELOPE_INTRO}\n{safe}\n{CLOSE_TAG}", r.key(), escape_attr(&r.label))
}

/// `isCanvasEnvelope`: a wire block a restored chat's display drops.
pub fn is_envelope(text: &str) -> bool {
    let Some(rest) = text.strip_prefix("<troupe-canvas ids=\"") else { return false };
    let Some((ids, rest)) = rest.split_once('"') else { return false };
    let attrs_ok = !ids.is_empty() && ids.split(',').all(is_id) && rest.starts_with(" label=\"");
    // A head too short to hold ` label="…">` is no envelope (a checked slice, never a panic).
    let head_ok = rest
        .split_once('\n')
        .is_some_and(|(head, _)| head.ends_with("\">") && head.get(8..head.len() - 2).is_some_and(|label| !label.contains('"')));
    attrs_ok && head_ok && text.ends_with(&format!("\n{CLOSE_TAG}"))
}

// ----- Reading the canvas ------------------------------------------------------------------

/// One layer the `@` menu can offer.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub width: Option<f64>,
    pub height: Option<f64>,
}

impl Layer {
    fn unknown(id: &str) -> Layer {
        Layer { id: id.to_owned(), name: String::new(), kind: "LAYER".to_owned(), width: None, height: None }
    }

    /// `layerDetail`: `FRAME · 320×200`, or the type alone.
    pub fn detail(&self) -> String {
        match layer_size(self.width, self.height) {
            Some(size) => format!("{} · {size}", self.kind),
            None => self.kind.clone(),
        }
    }

    /// The name the menu lists: the layer's name, else its type in lower case.
    pub fn shown_name(&self) -> String {
        if self.name.is_empty() { self.kind.to_lowercase() } else { self.name.clone() }
    }
}

/// A node id as decimal text: a JSON integer or a string of digits.
fn id_of(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(s) if is_id(s) => Some(s.clone()),
        Value::Number(n) => n.as_u64().map(|n| n.to_string()),
        _ => None,
    }
}

/// `toLayer`.
pub fn layer_of(node: &Value) -> Option<Layer> {
    let id = id_of(node.get("id"))?;
    Some(Layer {
        id,
        name: node.get("name").and_then(Value::as_str).unwrap_or_default().to_owned(),
        kind: node.get("type").and_then(Value::as_str).unwrap_or("LAYER").to_owned(),
        width: node.get("width").and_then(Value::as_f64).filter(|n| n.is_finite()),
        height: node.get("height").and_then(Value::as_f64).filter(|n| n.is_finite()),
    })
}

/// `Math.round`, printed as JavaScript prints the number.
fn js_round(n: f64) -> String {
    crate::js_number((n + 0.5).floor())
}

/// `layerSize`: `320×200`, rounded as `Math.round` does.
pub fn layer_size(width: Option<f64>, height: Option<f64>) -> Option<String> {
    Some(format!("{}×{}", js_round(width?), js_round(height?)))
}

/// The `document.inspect` params the menu reads.
pub fn inspect_params() -> String {
    json!({ "depth": 1, "fields": MENU_FIELDS }).to_string()
}

/// `node.get` params; `id` is validated digits, written as a raw JSON number.
pub fn node_params(id: &str, depth: u32, fields: &[&str]) -> String {
    format!("{{\"id\":{id},\"depth\":{depth},\"fields\":{}}}", json!(fields))
}

/// What a `document.inspect` reply offers the menu, before the selection's names are looked up.
#[derive(Clone, Debug, PartialEq)]
pub struct Inspected {
    pub page_name: Option<String>,
    pub layers: Vec<Layer>,
    pub selected: Vec<String>,
}

impl Inspected {
    /// The selected layers as known from the page's top level; the rest need a `node.get`.
    pub fn selection(&self) -> Vec<Layer> {
        self.selected.iter().map(|id| self.layers.iter().find(|l| &l.id == id).cloned().unwrap_or_else(|| Layer::unknown(id))).collect()
    }

    /// Selected ids the page's top level does not name, up to the lookup cap.
    pub fn lookups(&self) -> Vec<String> {
        self.selected.iter().take(MAX_SELECTION_LOOKUPS).filter(|id| !self.layers.iter().any(|l| &&l.id == id)).cloned().collect()
    }
}

/// `readCanvasMentionTargets`' read of the document: the current page (else the first) and its
/// top-level layers, and the selection's ids. None when the reply holds no document.
pub fn inspected(document: &Value) -> Option<Inspected> {
    let document = document.as_object()?;
    let pages = document.get("pages").and_then(Value::as_array).cloned().unwrap_or_default();
    let current = id_of(document.get("currentPage"));
    let page = pages.iter().find(|p| current.is_some() && id_of(p.get("id")) == current).or(pages.first());
    let layers = page.and_then(|p| p.get("children")).and_then(Value::as_array).into_iter().flatten().filter_map(layer_of).collect();
    let selected: Vec<String> = document.get("selection").and_then(Value::as_array).into_iter().flatten().filter_map(|v| id_of(Some(v))).collect();
    Some(Inspected {
        page_name: page.and_then(|p| p.get("name")).and_then(Value::as_str).map(str::to_owned),
        layers,
        selected: normalize_ids(&selected),
    })
}

/// `selectionLabel`: the layer's name, or the first name with a count.
pub fn selection_label(selection: &[Layer]) -> String {
    let Some(first) = selection.first() else { return "Canvas selection".to_owned() };
    let name = label_text(&first.name);
    let name = if name.is_empty() { first.kind.to_lowercase() } else { name };
    if selection.len() == 1 { name } else { format!("{name} +{}", selection.len() - 1) }
}

/// The selection row's detail: one layer's type and size, or how many are selected.
pub fn selection_detail(selection: &[Layer]) -> String {
    match selection {
        [one] => one.detail(),
        many => format!("{} selected layers", many.len()),
    }
}

// ----- Send-time summaries -----------------------------------------------------------------

fn text_preview(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = flat.chars().collect();
    if chars.len() > MAX_TEXT_PREVIEW {
        chars[..MAX_TEXT_PREVIEW - 1].iter().chain(std::iter::once(&'…')).collect()
    } else {
        flat
    }
}

/// `JSON.stringify` of a string.
fn quoted(s: &str) -> String {
    Value::String(s.to_owned()).to_string()
}

fn node_line(node: &Value, id: &str) -> String {
    let kind = node.get("type").and_then(Value::as_str).unwrap_or("LAYER");
    let name = node.get("name").and_then(Value::as_str).unwrap_or_default();
    let mut parts = vec![format!("{kind} {} (id {id})", quoted(name))];
    let num = |v: Option<&Value>| v.and_then(Value::as_f64).filter(|n| n.is_finite());
    if let Some(size) = layer_size(num(node.get("width")), num(node.get("height"))) {
        let bounds = node.get("absoluteBounds");
        match (num(bounds.and_then(|b| b.get("x"))), num(bounds.and_then(|b| b.get("y")))) {
            (Some(x), Some(y)) => parts.push(format!("{size} at {},{}", js_round(x), js_round(y))),
            _ => parts.push(size),
        }
    }
    if let Some(component) = node.get("mainComponentName").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        parts.push(format!("instance of {}", quoted(component)));
    }
    if let Some(text) = node.get("characters").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        parts.push(format!("text {}", quoted(&text_preview(text))));
    }
    if node.get("visible") == Some(&Value::Bool(false)) {
        parts.push("hidden".to_owned());
    }
    let child_count = num(node.get("childCount")).unwrap_or(0.0);
    if child_count > 0.0 && !node.get("children").is_some_and(Value::is_array) {
        parts.push(format!("{} children", crate::js_number(child_count)));
    }
    parts.join(" · ")
}

fn outline(node: &Value, depth: usize, lines: &mut Vec<String>) {
    if !node.is_object() {
        return;
    }
    let id = id_of(node.get("id")).unwrap_or_else(|| "?".to_owned());
    lines.push(format!("{}- {}", "  ".repeat(depth), node_line(node, &id)));
    let children = node.get("children").and_then(Value::as_array).cloned().unwrap_or_default();
    for child in children.iter().take(MAX_CHILDREN_LISTED) {
        outline(child, depth + 1, lines);
    }
    let total = children.len().max(node.get("childCount").and_then(Value::as_u64).unwrap_or(0) as usize);
    if !children.is_empty() && total > MAX_CHILDREN_LISTED {
        lines.push(format!("{}- … {} more", "  ".repeat(depth + 1), total - MAX_CHILDREN_LISTED));
    }
}

/// `summarise`: the outline of each of the ref's first layers, from their `node.get` replies
/// in `ids` order (None for a layer that was not found), and the ids past the cap. None when no
/// layer was found.
pub fn summary(r: &CanvasRef, nodes: &[Option<Value>]) -> Option<String> {
    let mut lines = Vec::new();
    let mut found = 0;
    for (id, node) in r.ids.iter().take(MAX_LAYERS_PER_REF).zip(nodes) {
        match node.as_ref().filter(|n| n.is_object()) {
            Some(node) => {
                found += 1;
                outline(node, 0, &mut lines);
            }
            None => lines.push(format!("- id {id}: not found (deleted or on another document)")),
        }
    }
    if r.ids.len() > MAX_LAYERS_PER_REF {
        let rest = &r.ids[MAX_LAYERS_PER_REF..];
        lines.push(format!("- … {} more selected: {}", rest.len(), rest.join(", ")));
    }
    (found > 0).then(|| lines.join("\n"))
}

#[cfg(test)]
#[path = "canvas_mention_tests.rs"]
mod tests;
