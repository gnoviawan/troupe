//! Canvas mentions in the composer (`use-mention-canvas.ts`, `lib/canvas-mention.ts`): the `@`
//! menu's Canvas panel reads the project's open canvas (the current page's top-level layers and
//! the selection), and a send that carries canvas pills reads each mentioned layer first, so
//! its summary rides in a `<troupe-canvas>` block. Everything goes through the project's own
//! editor ([`ui::canvas::Canvases::local_call`]): no canvas open, no canvas mention.

use std::collections::BTreeMap;

use model::canvas_mention::{self as cm, CanvasRef, Gap, Inspected};
use serde_json::{Value, json};
use ui::canvas::bridge::{Code, Reply};
use ui::composer::menu::{CanvasListing, CanvasPage, CanvasPick, Panel};

use crate::State;
use crate::composer::Host;

/// How long a read waits for the editor before it counts as closed (ms).
const READ_TIMEOUT_MS: f64 = 15_000.0;

/// The composer's canvas reads, by the tags their editor calls carry.
#[derive(Default)]
pub(crate) struct CanvasMentions {
    next_tag: u64,
    calls: BTreeMap<u64, Call>,
    /// The Canvas panel's listing, per composer, while that panel is open.
    listings: BTreeMap<Host, Listing>,
    /// A send's layer reads, per composer.
    sends: BTreeMap<Host, SendRead>,
}

enum Call {
    Inspect { host: Host },
    Lookup { host: Host, id: String },
    Layer { host: Host, seq: u64, at: (usize, usize) },
}

struct Listing {
    shown: CanvasListing,
    inspected: Option<Inspected>,
    looked_up: BTreeMap<String, Option<cm::Layer>>,
    since: f64,
}

pub(crate) struct SendRead {
    seq: u64,
    token_text: String,
    refs: Vec<CanvasRef>,
    /// Each ref's layer replies in `ids` order: unanswered, a node, or not found.
    nodes: Vec<Vec<Option<Option<Value>>>>,
    /// Refs whose read hit a closed canvas.
    closed: Vec<bool>,
    since: f64,
    /// Every call went out: a later answer that completes the read sends again. Answers that
    /// came back while the calls went out are taken by the send that started them.
    started: bool,
    ready: Option<(Vec<Value>, BTreeMap<String, Gap>)>,
}

/// Whether a send can go now with its canvas contexts.
pub(crate) enum CanvasContexts {
    /// No canvas pills (None), or every mentioned layer read: its envelopes and gaps.
    Ready(Option<(Vec<Value>, BTreeMap<String, Gap>)>),
    Waiting,
}

fn closed(reply: &Reply) -> bool {
    matches!(reply, Reply::Err { code: Code::Closed, .. })
}

/// A reply's parsed result, None for a failure or text that is not JSON.
fn parsed(reply: &Reply) -> Option<Value> {
    match reply {
        Reply::Ok(text) => serde_json::from_str(text).ok(),
        Reply::Err { .. } => None,
    }
}

/// The menu's page from the read: the selection's row (named from the lookups) and each
/// top-level layer's row.
fn page_of(read: &Inspected, looked_up: &BTreeMap<String, Option<cm::Layer>>) -> CanvasPage {
    let selection: Vec<cm::Layer> = read
        .selection()
        .into_iter()
        .map(|layer| looked_up.get(&layer.id).cloned().flatten().unwrap_or(layer))
        .collect();
    let selection = (!selection.is_empty()).then(|| {
        let pick = CanvasPick { label: cm::selection_label(&selection), ids: selection.iter().map(|l| l.id.clone()).collect(), selection: true };
        (pick, cm::selection_detail(&selection))
    });
    let layers = read
        .layers
        .iter()
        .map(|layer| (CanvasPick { label: layer.shown_name(), ids: vec![layer.id.clone()], selection: false }, layer.detail()))
        .collect();
    CanvasPage { page_name: read.page_name.clone(), selection, layers }
}

impl State {
    fn canvas_project(&self, host: &Host) -> Option<String> {
        self.project_of(host).filter(|p| self.canvases.is_ready(p))
    }

    /// The `@` menu's canvas input for `host`: set while its project's canvas is open, with the
    /// Canvas panel's listing once it was asked for.
    pub(crate) fn canvas_menu(&self, host: &Host) -> Option<Option<&CanvasListing>> {
        self.canvas_project(host)?;
        Some(self.composer.canvas.listings.get(host).map(|l| &l.shown))
    }

    fn canvas_tag(&mut self, call: Call) -> u64 {
        self.composer.canvas.next_tag += 1;
        let tag = self.composer.canvas.next_tag;
        self.composer.canvas.calls.insert(tag, call);
        tag
    }

    /// The Canvas panel opened: read the page and the selection now, so the selection is the one
    /// the user has when they look (`useMentionCanvas`).
    pub(crate) fn read_canvas_listing(&mut self, host: &Host) {
        let since = crate::editor_host::epoch_ms();
        let Some(project) = self.canvas_project(host) else {
            let listing = Listing { shown: CanvasListing::Error, inspected: None, looked_up: BTreeMap::new(), since };
            self.composer.canvas.listings.insert(host.clone(), listing);
            return;
        };
        self.composer.canvas.listings.insert(host.clone(), Listing { shown: CanvasListing::Loading, inspected: None, looked_up: BTreeMap::new(), since });
        let tag = self.canvas_tag(Call::Inspect { host: host.clone() });
        if let Some(reply) = self.canvases.local_call(&project, "document.inspect", &cm::inspect_params(), tag) {
            self.canvas_answer(tag, reply);
        }
    }

    fn listing_failed(&mut self, host: &Host, why: &str) {
        log::warn!("[mention] composer mention canvas read failed: {why}");
        if let Some(listing) = self.composer.canvas.listings.get_mut(host) {
            listing.shown = CanvasListing::Error;
        }
    }

    fn listing_settle(&mut self, host: &Host) {
        let Some(listing) = self.composer.canvas.listings.get_mut(host) else { return };
        let Some(read) = &listing.inspected else { return };
        if read.lookups().iter().all(|id| listing.looked_up.contains_key(id)) {
            listing.shown = CanvasListing::Ready(page_of(read, &listing.looked_up));
        }
    }

    /// The canvas checks with `send`'s text before it goes (`resolveCanvasContexts`). A send
    /// that waits runs again once every mentioned layer is read.
    pub(crate) fn canvas_contexts(&mut self, host: &Host, token_text: &str) -> CanvasContexts {
        let refs = ui::composer::wire::canvas_refs(token_text);
        if refs.is_empty() {
            self.composer.canvas.sends.remove(host);
            return CanvasContexts::Ready(None);
        }
        if let Some(read) = self.composer.canvas.sends.get_mut(host).filter(|r| r.token_text == token_text) {
            return match read.ready.take() {
                Some(ready) => {
                    self.composer.canvas.sends.remove(host);
                    CanvasContexts::Ready(Some(ready))
                }
                None => {
                    log::info!("[mention] Send waits: mentioned canvas layers are still being read");
                    CanvasContexts::Waiting
                }
            };
        }
        let Some(project) = self.canvas_project(host) else {
            log::info!("[mention] {} canvas mention(s) sent while the canvas is not open", refs.len());
            return CanvasContexts::Ready(Some((Vec::new(), refs.iter().map(|r| (r.key(), Gap::Closed)).collect())));
        };
        let seq = self.composer.canvas.next_tag + 1;
        let nodes = refs.iter().map(|r| vec![None; r.ids.len().min(cm::MAX_LAYERS_PER_REF)]).collect();
        let read = SendRead { seq, token_text: token_text.to_owned(), closed: vec![false; refs.len()], refs: refs.clone(), nodes, since: crate::editor_host::epoch_ms(), started: false, ready: None };
        self.composer.canvas.sends.insert(host.clone(), read);
        log::info!("[mention] reading {} mentioned canvas layer set(s) before Send", refs.len());
        for (r, mentioned) in refs.iter().enumerate() {
            for (i, id) in mentioned.ids.iter().take(cm::MAX_LAYERS_PER_REF).enumerate() {
                let tag = self.canvas_tag(Call::Layer { host: host.clone(), seq, at: (r, i) });
                let params = cm::node_params(id, cm::SUMMARY_DEPTH, &cm::SUMMARY_FIELDS);
                if let Some(reply) = self.canvases.local_call(&project, "node.get", &params, tag) {
                    self.canvas_answer(tag, reply);
                }
            }
        }
        if let Some(read) = self.composer.canvas.sends.get_mut(host) {
            read.started = true;
        }
        match self.composer.canvas.sends.get_mut(host).and_then(|r| r.ready.take()) {
            Some(ready) => {
                self.composer.canvas.sends.remove(host);
                CanvasContexts::Ready(Some(ready))
            }
            None => CanvasContexts::Waiting,
        }
    }

    /// `chats` with the send's canvas contexts: each mentioned layer's summary rides in its own
    /// block, and a pill the canvas could not read names why. None while the layers are read.
    #[allow(clippy::option_option)]
    pub(crate) fn with_canvas_contexts(&mut self, host: &Host, token_text: &str, chats: Option<ui::composer::ChatContexts>) -> Option<Option<ui::composer::ChatContexts>> {
        match self.canvas_contexts(host, token_text) {
            CanvasContexts::Waiting => None,
            CanvasContexts::Ready(None) => Some(chats),
            CanvasContexts::Ready(Some((blocks, gaps))) => {
                let mut chats = chats.unwrap_or_default();
                chats.blocks.extend(blocks);
                chats.canvas_gaps = Some(gaps);
                Some(Some(chats))
            }
        }
    }

    /// Builds a send's envelopes and gaps once every layer answered, in pill order, within the
    /// send's context budget.
    fn send_settle(&mut self, host: &Host) -> bool {
        let Some(read) = self.composer.canvas.sends.get_mut(host) else { return false };
        if read.ready.is_some() || read.nodes.iter().flatten().any(Option::is_none) {
            return false;
        }
        let mut blocks = Vec::new();
        let mut gaps = BTreeMap::new();
        let mut chars = 0;
        for (n, r) in read.refs.iter().enumerate() {
            let key = r.key();
            if chars >= cm::CONTEXT_CHARS {
                gaps.insert(key, Gap::Omitted);
                continue;
            }
            if read.closed[n] {
                gaps.insert(key, Gap::Closed);
                continue;
            }
            let nodes: Vec<Option<Value>> = read.nodes[n].iter().map(|node| node.clone().flatten()).collect();
            let Some(body) = cm::summary(r, &nodes) else {
                gaps.insert(key, Gap::Missing);
                continue;
            };
            let text = cm::envelope(r, &body);
            let size = model::acp::js::len(&text);
            if chars + size > cm::CONTEXT_CHARS {
                gaps.insert(key, Gap::Omitted);
                continue;
            }
            chars += size;
            blocks.push(json!({ "type": "text", "text": text }));
        }
        if !gaps.is_empty() {
            log::info!("[mention] canvas mentions: {} resolved, {} without details", blocks.len(), gaps.len());
        }
        read.ready = Some((blocks, gaps));
        true
    }

    /// One editor reply to a composer call.
    fn canvas_answer(&mut self, tag: u64, reply: Reply) {
        let Some(call) = self.composer.canvas.calls.remove(&tag) else { return };
        match call {
            Call::Inspect { host } => {
                let Some(read) = parsed(&reply).as_ref().and_then(cm::inspected) else {
                    let why = match &reply {
                        Reply::Err { code, message } => format!("{}: {message}", code.as_str()),
                        Reply::Ok(_) => "document.inspect returned no document".to_owned(),
                    };
                    return self.listing_failed(&host, &why);
                };
                let lookups = read.lookups();
                let Some(listing) = self.composer.canvas.listings.get_mut(&host) else { return };
                listing.inspected = Some(read);
                if let Some(project) = self.canvas_project(&host) {
                    for id in lookups {
                        let tag = self.canvas_tag(Call::Lookup { host: host.clone(), id: id.clone() });
                        let params = cm::node_params(&id, 0, &cm::MENU_FIELDS);
                        if let Some(reply) = self.canvases.local_call(&project, "node.get", &params, tag) {
                            self.canvas_answer(tag, reply);
                        }
                    }
                }
                self.listing_settle(&host);
            }
            Call::Lookup { host, id } => {
                let layer = parsed(&reply).as_ref().and_then(cm::layer_of);
                if let Some(listing) = self.composer.canvas.listings.get_mut(&host) {
                    listing.looked_up.insert(id, layer);
                }
                self.listing_settle(&host);
            }
            Call::Layer { host, seq, at: (r, i) } => {
                let Some(read) = self.composer.canvas.sends.get_mut(&host).filter(|read| read.seq == seq) else { return };
                if closed(&reply) {
                    read.closed[r] = true;
                }
                read.nodes[r][i] = Some(parsed(&reply).filter(Value::is_object));
                let started = read.started;
                if self.send_settle(&host) && started {
                    // Every layer is read: the send that waited goes now, unless the draft
                    // changed meanwhile (a later Send reads again).
                    let current = self.draft(&host).map(|d| ui::composer::field::doc_of(&d.edit).display_text());
                    if current.as_deref() == self.composer.canvas.sends.get(&host).map(|r| r.token_text.as_str()) {
                        self.composer_send(&host);
                    }
                }
            }
        }
    }

    /// Delivers the editor's replies to composer calls, and gives up on reads the editor left
    /// unanswered. True when something changed.
    pub(crate) fn drain_canvas_mentions(&mut self, now_ms: f64) -> bool {
        let answers = self.canvases.take_local_answers();
        let mut changed = !answers.is_empty();
        for (_, tag, reply) in answers {
            self.canvas_answer(tag, reply);
        }
        let late: Vec<u64> = self
            .composer
            .canvas
            .calls
            .iter()
            .filter(|(_, call)| {
                let since = match call {
                    Call::Inspect { host } | Call::Lookup { host, .. } => self.composer.canvas.listings.get(host).map(|l| l.since),
                    Call::Layer { host, .. } => self.composer.canvas.sends.get(host).map(|r| r.since),
                };
                since.is_none_or(|since| now_ms - since >= READ_TIMEOUT_MS)
            })
            .map(|(tag, _)| *tag)
            .collect();
        for tag in late {
            log::warn!("[mention] a canvas read got no answer within {READ_TIMEOUT_MS}ms");
            self.canvas_answer(tag, Reply::failure(Code::Closed, "the canvas did not answer"));
            changed = true;
        }
        changed
    }

    /// When the oldest unanswered composer read gives up (ms), if any.
    pub(crate) fn canvas_mention_due(&self) -> Option<f64> {
        let listings = self.composer.canvas.listings.values().filter(|l| l.shown == CanvasListing::Loading).map(|l| l.since);
        let sends = self.composer.canvas.sends.values().filter(|r| r.ready.is_none()).map(|r| r.since);
        listings.chain(sends).reduce(f64::min).map(|since| since + READ_TIMEOUT_MS)
    }
}

/// Whether `panel` is the Canvas panel.
pub(crate) fn is_canvas(panel: &Panel) -> bool {
    matches!(panel, Panel::Canvas)
}
