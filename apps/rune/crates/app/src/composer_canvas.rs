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
    /// Layer reads, per reader: a composer's Send or a chat's Retry.
    sends: BTreeMap<Reader, SendRead>,
    /// A Send running again by itself (a read came back), not the user's: it does not stand
    /// for the attachments the user last sent with.
    resuming: bool,
}

/// Who waits for a layer read, and runs again once it is back.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Reader {
    /// A composer's Send.
    Send(Host),
    /// A live chat's Retry of its last turn (`retry_last_turn`).
    Retry(String),
    /// A stopped chat's Retry (`retry_stopped`).
    RetryStopped(String),
}

impl Reader {
    /// The composer whose project's canvas is read.
    fn host(&self) -> Host {
        match self {
            Reader::Send(host) => host.clone(),
            Reader::Retry(session) | Reader::RetryStopped(session) => Host::Chat(session.clone()),
        }
    }
}

/// `generation` is the listing's: a reply for a listing the panel read again since is dropped.
enum Call {
    Inspect {
        host: Host,
        generation: u64,
    },
    Lookup {
        host: Host,
        id: String,
        generation: u64,
    },
    Layer {
        reader: Reader,
        seq: u64,
        at: (usize, usize),
    },
}

struct Listing {
    /// The tag of the `document.inspect` that started it.
    generation: u64,
    shown: CanvasListing,
    inspected: Option<Inspected>,
    looked_up: BTreeMap<String, Option<cm::Layer>>,
    since: f64,
    /// The editor went away (a reload) while the panel was open: once it is ready again, the
    /// panel reads it afresh instead of showing what the old one listed.
    stale: bool,
}

pub(crate) struct SendRead {
    seq: u64,
    /// The explicit Send this read serves (`send_numbers`).
    send: u64,
    /// What the read was started for besides its text: a Retry's turn (message id), or the
    /// agent and checkout a launcher's Send picked. A change stops the resume.
    target: Option<String>,
    token_text: String,
    /// The draft's attachments at the latest explicit Send: other ones stop the resume.
    attachments: Vec<ui::composer::Attachment>,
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
    matches!(
        reply,
        Reply::Err {
            code: Code::Closed,
            ..
        }
    )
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
        let pick = CanvasPick {
            label: cm::selection_label(&selection),
            ids: selection.iter().map(|l| l.id.clone()).collect(),
            selection: true,
        };
        (pick, cm::selection_detail(&selection))
    });
    let layers = read
        .layers
        .iter()
        .map(|layer| {
            (
                CanvasPick {
                    label: layer.shown_name(),
                    ids: vec![layer.id.clone()],
                    selection: false,
                },
                layer.detail(),
            )
        })
        .collect();
    CanvasPage {
        page_name: read.page_name.clone(),
        selection,
        layers,
    }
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
            let listing = Listing {
                generation: 0,
                shown: CanvasListing::Error,
                inspected: None,
                looked_up: BTreeMap::new(),
                since,
                stale: false,
            };
            self.composer.canvas.listings.insert(host.clone(), listing);
            return;
        };
        // The listing this one replaces: its inspect and lookups get no answer worth waiting for.
        self.cancel_calls(|call| matches!(call, Call::Inspect { host: h, .. } | Call::Lookup { host: h, .. } if h == host));
        let generation = self.composer.canvas.next_tag + 1;
        let tag = self.canvas_tag(Call::Inspect {
            host: host.clone(),
            generation,
        });
        self.composer.canvas.listings.insert(
            host.clone(),
            Listing {
                generation,
                shown: CanvasListing::Loading,
                inspected: None,
                looked_up: BTreeMap::new(),
                since,
                stale: false,
            },
        );
        if let Some(reply) =
            self.canvases
                .local_call(&project, "document.inspect", &cm::inspect_params(), tag)
        {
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
        let Some(listing) = self.composer.canvas.listings.get_mut(host) else {
            return;
        };
        let Some(read) = &listing.inspected else {
            return;
        };
        if read
            .lookups()
            .iter()
            .all(|id| listing.looked_up.contains_key(id))
        {
            listing.shown = CanvasListing::Ready(page_of(read, &listing.looked_up));
        }
    }

    /// The canvas checks with `send`'s text before it goes (`resolveCanvasContexts`). A send
    /// that waits runs again once every mentioned layer is read.
    pub(crate) fn canvas_contexts(&mut self, host: &Host, token_text: &str) -> CanvasContexts {
        self.reader_contexts(&Reader::Send(host.clone()), token_text)
    }

    /// [`Self::canvas_contexts`] for any reader.
    pub(crate) fn reader_contexts(&mut self, reader: &Reader, token_text: &str) -> CanvasContexts {
        if self.reader_waiting(reader, token_text) {
            return CanvasContexts::Waiting;
        }
        let refs = ui::composer::wire::canvas_refs(token_text);
        if refs.is_empty() {
            return CanvasContexts::Ready(None);
        }
        match self
            .composer
            .canvas
            .sends
            .remove(reader)
            .filter(|r| r.token_text == token_text)
            .and_then(|r| r.ready)
        {
            Some(ready) => CanvasContexts::Ready(Some(ready)),
            None => {
                log::info!(
                    "[mention] {} canvas mention(s) sent while the canvas is not open",
                    refs.len()
                );
                CanvasContexts::Ready(Some((
                    Vec::new(),
                    refs.iter().map(|r| (r.key(), Gap::Closed)).collect(),
                )))
            }
        }
    }

    /// Whether a send with `token_text` waits for its mentioned layers, starting their reads
    /// when none run. It takes nothing: the read result stays for [`Self::canvas_contexts`], so
    /// a send can check the canvas before it takes its other contexts.
    pub(crate) fn canvas_waiting(&mut self, host: &Host, token_text: &str) -> bool {
        self.reader_waiting(&Reader::Send(host.clone()), token_text)
    }

    fn reader_waiting(&mut self, reader: &Reader, token_text: &str) -> bool {
        let refs = ui::composer::wire::canvas_refs(token_text);
        if refs.is_empty() {
            self.composer.canvas.sends.remove(reader);
            return false;
        }
        let host = reader.host();
        let attachments = match reader {
            Reader::Send(host) => self
                .draft(host)
                .map(|d| d.attachments.clone())
                .unwrap_or_default(),
            Reader::Retry(_) | Reader::RetryStopped(_) => Vec::new(),
        };
        let resuming = self.composer.canvas.resuming;
        let send = self.send_number(&host);
        let target = self.read_target(reader);
        // A read an earlier Send started, finished or not, is that Send's: a new explicit Send
        // reads the canvas as it is now (a layer may have changed since its reply). A Retry
        // read belongs to the turn it retries.
        if self
            .composer
            .canvas
            .sends
            .get(reader)
            .is_some_and(|r| (!resuming && r.send != send) || r.target != target)
        {
            log::info!("[mention] a new Send reads the mentioned canvas layers again");
            self.composer.canvas.sends.remove(reader);
            self.cancel_layer_calls(reader);
        }
        if let Some(read) = self
            .composer
            .canvas
            .sends
            .get_mut(reader)
            .filter(|r| r.token_text == token_text)
        {
            // The user's Send takes the draft's attachments as they are now; a Send that runs
            // again by itself keeps those of the user's last one.
            if !resuming {
                read.attachments = attachments;
                read.send = send;
            }
            if read.ready.is_none() {
                log::info!("[mention] Send waits: mentioned canvas layers are still being read");
            }
            return read.ready.is_none();
        }
        let Some(project) = self.canvas_project(&host) else {
            self.composer.canvas.sends.remove(reader);
            return false;
        };
        let seq = self.composer.canvas.next_tag + 1;
        let nodes = refs
            .iter()
            .map(|r| vec![None; r.ids.len().min(cm::MAX_LAYERS_PER_REF)])
            .collect();
        // The calls of a read this one replaces get no answer worth waiting for.
        self.cancel_layer_calls(reader);
        let read = SendRead {
            seq,
            send,
            target,
            token_text: token_text.to_owned(),
            attachments,
            closed: vec![false; refs.len()],
            refs: refs.clone(),
            nodes,
            since: crate::editor_host::epoch_ms(),
            started: false,
            ready: None,
        };
        self.composer.canvas.sends.insert(reader.clone(), read);
        log::info!(
            "[mention] reading {} mentioned canvas layer set(s) before Send",
            refs.len()
        );
        for (r, mentioned) in refs.iter().enumerate() {
            for (i, id) in mentioned
                .ids
                .iter()
                .take(cm::MAX_LAYERS_PER_REF)
                .enumerate()
            {
                let tag = self.canvas_tag(Call::Layer {
                    reader: reader.clone(),
                    seq,
                    at: (r, i),
                });
                let params = cm::node_params(id, cm::SUMMARY_DEPTH, &cm::SUMMARY_FIELDS);
                if let Some(reply) = self.canvases.local_call(&project, "node.get", &params, tag) {
                    self.canvas_answer(tag, reply);
                }
            }
        }
        let Some(read) = self.composer.canvas.sends.get_mut(reader) else {
            return false;
        };
        read.started = true;
        read.ready.is_none()
    }

    /// `chats` with the send's canvas contexts: each mentioned layer's summary rides in its own
    /// block, and a pill the canvas could not read names why. None while the layers are read.
    #[allow(clippy::option_option)]
    pub(crate) fn with_canvas_contexts(
        &mut self,
        host: &Host,
        token_text: &str,
        chats: Option<ui::composer::ChatContexts>,
    ) -> Option<Option<ui::composer::ChatContexts>> {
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
    fn send_settle(&mut self, reader: &Reader) -> bool {
        let Some(read) = self.composer.canvas.sends.get_mut(reader) else {
            return false;
        };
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
            let nodes: Vec<Option<Value>> = read.nodes[n]
                .iter()
                .map(|node| node.clone().flatten())
                .collect();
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
            log::info!(
                "[mention] canvas mentions: {} resolved, {} without details",
                blocks.len(),
                gaps.len()
            );
        }
        read.ready = Some((blocks, gaps));
        true
    }

    /// One editor reply to a composer call.
    fn canvas_answer(&mut self, tag: u64, reply: Reply) {
        let Some(call) = self.composer.canvas.calls.remove(&tag) else {
            return;
        };
        match call {
            Call::Inspect { host, generation } => {
                if !self.listing_is(&host, generation) {
                    return;
                }
                let Some(read) = parsed(&reply).as_ref().and_then(cm::inspected) else {
                    let why = match &reply {
                        Reply::Err { code, message } => format!("{}: {message}", code.as_str()),
                        Reply::Ok(_) => "document.inspect returned no document".to_owned(),
                    };
                    return self.listing_failed(&host, &why);
                };
                let lookups = read.lookups();
                let Some(listing) = self.composer.canvas.listings.get_mut(&host) else {
                    return;
                };
                listing.inspected = Some(read);
                if !lookups.is_empty() && self.canvas_project(&host).is_none() {
                    // The canvas closed before the selection's names could be asked for.
                    return self.listing_failed(
                        &host,
                        "the canvas closed before its layers were looked up",
                    );
                }
                if let Some(project) = self.canvas_project(&host) {
                    for id in lookups {
                        let tag = self.canvas_tag(Call::Lookup {
                            host: host.clone(),
                            id: id.clone(),
                            generation,
                        });
                        let params = cm::node_params(&id, 0, &cm::MENU_FIELDS);
                        if let Some(reply) =
                            self.canvases.local_call(&project, "node.get", &params, tag)
                        {
                            self.canvas_answer(tag, reply);
                        }
                    }
                }
                self.listing_settle(&host);
            }
            Call::Lookup {
                host,
                id,
                generation,
            } => {
                if !self.listing_is(&host, generation) {
                    return;
                }
                let layer = parsed(&reply).as_ref().and_then(cm::layer_of);
                if let Some(listing) = self.composer.canvas.listings.get_mut(&host) {
                    listing.looked_up.insert(id, layer);
                }
                self.listing_settle(&host);
            }
            Call::Layer {
                reader,
                seq,
                at: (r, i),
            } => {
                let Some(read) = self
                    .composer
                    .canvas
                    .sends
                    .get_mut(&reader)
                    .filter(|read| read.seq == seq)
                else {
                    return;
                };
                if closed(&reply) {
                    read.closed[r] = true;
                }
                read.nodes[r][i] = Some(parsed(&reply).filter(Value::is_object));
                let started = read.started;
                if self.send_settle(&reader) && started {
                    match reader {
                        Reader::Send(host) => self.resume_canvas_send(&host),
                        Reader::Retry(session) => self.resume_canvas_retry(&session, false),
                        Reader::RetryStopped(session) => self.resume_canvas_retry(&session, true),
                    }
                }
            }
        }
    }

    /// Every layer is read: the send that waited goes now, unless its launcher is no longer
    /// shown or the draft (text or attachments) changed meanwhile. Then the read is dropped, so
    /// a later Send reads the canvas again.
    fn resume_canvas_send(&mut self, host: &Host) {
        let reader = Reader::Send(host.clone());
        let Some(read) = self.composer.canvas.sends.get(&reader) else {
            return;
        };
        if read.send != self.send_number(host) {
            log::info!("[mention] canvas layers read for an older Send; dropped");
            self.composer.canvas.sends.remove(&reader);
            return;
        }
        if read.target != self.read_target(&reader) {
            // The launcher's agent or checkout changed while the layers were read: the Send
            // goes only as it was pressed (React captures the launch before waiting).
            log::info!(
                "[mention] the launcher's agent or checkout changed while canvas layers were read; Send dropped"
            );
            self.composer.canvas.sends.remove(&reader);
            return;
        }
        let hidden = matches!(host, Host::Launcher(_))
            && !self.composer.attach.shown.borrow().contains(host);
        let unchanged = self.draft(host).is_some_and(|d| {
            ui::composer::field::doc_of(&d.edit).display_text() == read.token_text
                && d.attachments == read.attachments
        });
        if hidden || !unchanged {
            log::info!(
                "[mention] canvas layers read, but the {} meanwhile; Send dropped",
                if hidden {
                    "launcher closed"
                } else {
                    "draft changed"
                }
            );
            self.composer.canvas.sends.remove(&reader);
            return;
        }
        self.resume_send(host);
    }

    /// The user pressed Send in `host` (not a Send running again by itself): reads left from
    /// an earlier Send no longer resume.
    pub(crate) fn note_explicit_send(&mut self, host: &Host) {
        if !self.composer.canvas.resuming {
            *self.composer.send_numbers.entry(host.clone()).or_default() += 1;
            if matches!(host, Host::Launcher(_)) {
                let target = self.read_target(&Reader::Send(host.clone()));
                self.composer.send_targets.insert(host.clone(), target);
            }
        }
    }

    /// A launcher's Send running again by itself (a canvas or transcript read came back) whose
    /// agent or checkout changed since it was pressed: it does not launch with the later pick.
    pub(crate) fn launch_target_moved(&self, host: &Host) -> bool {
        self.composer.canvas.resuming
            && self
                .composer
                .send_targets
                .get(host)
                .is_some_and(|pressed| *pressed != self.read_target(&Reader::Send(host.clone())))
    }

    /// The latest explicit Send's number in `host`.
    pub(crate) fn send_number(&self, host: &Host) -> u64 {
        self.composer
            .send_numbers
            .get(host)
            .copied()
            .unwrap_or_default()
    }

    /// The Send a dropped read served is over: the canvas result it kept goes too, so a later
    /// Send reads the current canvas.
    pub(crate) fn drop_send_reads(&mut self, host: &Host) {
        self.composer
            .canvas
            .sends
            .remove(&Reader::Send(host.clone()));
        self.composer.mention_reads.remove(host);
    }

    /// A launcher that is no longer drawn was dismissed: the Sends it left waiting never run,
    /// even if the same project's launcher opens again before their reads come back.
    pub(crate) fn drop_unshown_launcher_reads(&mut self) {
        let shown = self.composer.attach.shown.borrow().clone();
        let mut gone: Vec<Host> = self
            .composer
            .mention_reads
            .keys()
            .filter(|h| matches!(h, Host::Launcher(_)) && !shown.contains(h))
            .cloned()
            .collect();
        gone.extend(self.composer.canvas.sends.keys().filter_map(|r| match r {
            Reader::Send(h @ Host::Launcher(_)) if !shown.contains(h) => Some(h.clone()),
            _ => None,
        }));
        for host in gone {
            log::info!("[mention] the launcher closed while its Send waited; Send dropped");
            self.drop_send_reads(&host);
        }
    }

    /// Runs `host`'s Send again by itself, once a read it waited for is back.
    pub(crate) fn resume_send(&mut self, host: &Host) {
        let was = std::mem::replace(&mut self.composer.canvas.resuming, true);
        self.composer_send(host);
        self.composer.canvas.resuming = was;
    }

    /// A Retry's layers are read: it runs again, unless the chat's last prompt changed.
    fn resume_canvas_retry(&mut self, session: &str, stopped: bool) {
        let reader = if stopped {
            Reader::RetryStopped(session.to_owned())
        } else {
            Reader::Retry(session.to_owned())
        };
        let last = if stopped {
            self.last_prompt_text(session)
        } else {
            self.last_user_blocks(session)
                .map(|d| ui::composer::send::display_token_text(&d))
        };
        let turn = self.read_target(&reader);
        // The Retry was pressed on one turn: a later turn with the same text is not it.
        if self
            .composer
            .canvas
            .sends
            .get(&reader)
            .is_none_or(|r| Some(&r.token_text) != last.as_ref() || r.target != turn)
        {
            log::info!("[composer] a canvas Retry was dropped: its turn is no longer the last");
            self.composer.canvas.sends.remove(&reader);
            return;
        }
        if stopped && (!self.can_retry_stopped(session) || self.chat.acp.history_opening(session)) {
            // The chat was resumed (or is reopening) while the layers were read: no restart.
            log::info!(
                "[composer] a stopped chat's canvas Retry was dropped: the chat is no longer stopped"
            );
            self.composer.canvas.sends.remove(&reader);
            return;
        }
        if stopped {
            // The stopped Retry sends the turn again: a live Retry's read left from before the
            // stop must not send it once more when it lands.
            self.composer
                .canvas
                .sends
                .remove(&Reader::Retry(session.to_owned()));
            self.cancel_layer_calls(&Reader::Retry(session.to_owned()));
            self.retry_stopped(session)
        } else {
            self.retry_last_turn(session)
        }
    }

    /// What `reader`'s read is bound to besides its text: a Retry's turn, or the agent and
    /// checkout of a launcher's Send. None for a chat's Send.
    fn read_target(&self, reader: &Reader) -> Option<String> {
        let messages = |session: &str| {
            self.chat
                .acp
                .messages
                .get(session)
                .map_or(&[][..], Vec::as_slice)
        };
        match reader {
            // A Retry is bound to its turn and to the blocks that turn showed when it was pressed,
            // which it sends again: either changing drops the read.
            Reader::Retry(session) => messages(session)
                .iter()
                .rev()
                .find(|m| model::acp::subagent_update::is_user_turn(m))
                .map(turn_key),
            Reader::RetryStopped(session) => {
                let id = model::acp::queries::last_own_user_prompt_id(messages(session))?;
                messages(session).iter().find(|m| m.id == id).map(turn_key)
            }
            Reader::Send(Host::Launcher(project)) => Some(format!(
                "{:?}|{:?}",
                self.composer.picked,
                self.launch_checkout(project)
            )),
            Reader::Send(Host::Chat(_)) => None,
        }
    }

    /// Forgets the layer calls `reader`'s read made, here and in the editor.
    fn cancel_layer_calls(&mut self, reader: &Reader) {
        self.cancel_calls(|call| matches!(call, Call::Layer { reader: r, .. } if r == reader));
    }

    /// Forgets the calls `owned` picks, here and in the editor (a replaced read's calls).
    fn cancel_calls(&mut self, owned: impl Fn(&Call) -> bool) {
        let tags: Vec<u64> = self
            .composer
            .canvas
            .calls
            .iter()
            .filter(|(_, call)| owned(call))
            .map(|(tag, _)| *tag)
            .collect();
        for tag in tags {
            self.composer.canvas.calls.remove(&tag);
            self.canvases.cancel_local(tag);
        }
    }

    /// The token text of the chat's last own prompt, which a Retry sends again.
    pub(crate) fn last_prompt_text(&self, session: &str) -> Option<String> {
        let messages = self.chat.acp.messages.get(session)?;
        model::acp::queries::last_own_user_prompt_blocks(messages)
            .map(ui::composer::send::display_token_text)
    }

    /// A Retry's canvas contexts for `display`'s pills: None while the layers are read (the
    /// Retry runs again then), else the blocks and gaps (both empty with no canvas pill).
    pub(crate) fn retry_canvas(
        &mut self,
        session: &str,
        stopped: bool,
        display: &[Value],
    ) -> Option<Option<ui::composer::CanvasRetry>> {
        let reader = if stopped {
            Reader::RetryStopped(session.to_owned())
        } else {
            Reader::Retry(session.to_owned())
        };
        match self.reader_contexts(&reader, &ui::composer::send::display_token_text(display)) {
            CanvasContexts::Waiting => None,
            CanvasContexts::Ready(canvas) => Some(canvas),
        }
    }

    /// Whether `host`'s listing is still the one `generation` started.
    fn listing_is(&self, host: &Host, generation: u64) -> bool {
        self.composer
            .canvas
            .listings
            .get(host)
            .is_some_and(|l| l.generation == generation)
    }

    /// Delivers the editor's replies to composer calls, and gives up on reads the editor left
    /// unanswered. True when something changed.
    pub(crate) fn drain_canvas_mentions(&mut self, now_ms: f64) -> bool {
        let answers = self.canvases.take_local_answers();
        let mut changed = !answers.is_empty();
        for (_, tag, reply) in answers {
            self.canvas_answer(tag, reply);
        }
        // An open Canvas panel whose editor went away and came back reads it again (React reads
        // afresh when the canvas is available again); replies to the old read are dropped by
        // their generation.
        let hosts: Vec<Host> = self.composer.canvas.listings.keys().cloned().collect();
        for host in hosts {
            if !self
                .draft(&host)
                .is_some_and(|d| matches!(d.panel, Panel::Canvas))
            {
                // The Canvas panel closed: its listing goes (`useMentionCanvas` clears it), and
                // a reload reads nothing for it.
                self.composer.canvas.listings.remove(&host);
                self.cancel_calls(|call| matches!(call, Call::Inspect { host: h, .. } | Call::Lookup { host: h, .. } if *h == host));
                continue;
            }
            let ready = self.canvas_project(&host).is_some();
            let Some(listing) = self.composer.canvas.listings.get_mut(&host) else {
                continue;
            };
            if !ready {
                listing.stale = true;
            } else if listing.stale {
                log::info!("[mention] the canvas editor is back; the Canvas panel reads it again");
                self.read_canvas_listing(&host);
                changed = true;
            }
        }
        let late: Vec<u64> = self
            .composer
            .canvas
            .calls
            .iter()
            .filter(|(_, call)| {
                let since = match call {
                    Call::Inspect { host, .. } | Call::Lookup { host, .. } => {
                        self.composer.canvas.listings.get(host).map(|l| l.since)
                    }
                    Call::Layer { reader, .. } => {
                        self.composer.canvas.sends.get(reader).map(|r| r.since)
                    }
                };
                since.is_none_or(|since| now_ms - since >= READ_TIMEOUT_MS)
            })
            .map(|(tag, _)| *tag)
            .collect();
        for tag in late {
            log::warn!("[mention] a canvas read got no answer within {READ_TIMEOUT_MS}ms");
            // The editor's call goes too, so a mounted editor that never answers leaves nothing.
            self.canvases.cancel_local(tag);
            self.canvas_answer(
                tag,
                Reply::failure(Code::Closed, "the canvas did not answer"),
            );
            changed = true;
        }
        changed
    }

    /// When the oldest unanswered composer read gives up (ms), if any.
    pub(crate) fn canvas_mention_due(&self) -> Option<f64> {
        let listings = self
            .composer
            .canvas
            .listings
            .values()
            .filter(|l| l.shown == CanvasListing::Loading)
            .map(|l| l.since);
        let sends = self
            .composer
            .canvas
            .sends
            .values()
            .filter(|r| r.ready.is_none())
            .map(|r| r.since);
        listings
            .chain(sends)
            .reduce(f64::min)
            .map(|since| since + READ_TIMEOUT_MS)
    }
}

/// A turn's identity for a Retry: its message id and the blocks it sends again.
fn turn_key(message: &model::acp::types::ChatMessage) -> String {
    format!(
        "{}|{}",
        message.id,
        serde_json::to_string(&message.blocks).unwrap_or_default()
    )
}

/// Whether `panel` is the Canvas panel.
pub(crate) fn is_canvas(panel: &Panel) -> bool {
    matches!(panel, Panel::Canvas)
}
