//! What a chat tab draws: the transcript of its session from `State::chat` with the chat's
//! composer under it, and the full-window table above everything.

use model::log_ids::redact_session_id;
use std::rc::Rc;

use model::workspace::Tab;
use rune::{El, col, row, text};
use theme::Tokens;
use ui::ThinBar as _;
use ui::chat::{Lenses, Reader};
use ui::overlay::dialog::{Dialog, DialogKind};
use ui::overlay::{Menu, MenuItem};
use ui::{Button, ButtonSize, ButtonVariant};
use model::link_previews::{self, Peek};
use ui::markdown::{Hooks, LinkChipView, LinkTarget, TABLE_ZOOM, Waits};
use ui::type_::{MONO_XS, TEXT_SM};

use crate::State;
use crate::chat_diagrams::{DiagramFormat, diagram_download};

pub(crate) fn lenses() -> Lenses<State> {
    Lenses {
        acp: |s: &State| &s.session.chat.acp,
        reader: |s: &State| &s.session.chat.reader,
        reader_mut: |s: &mut State| -> &mut Reader { &mut s.session.chat.reader },
        step: |s: &mut State, e| s.acp_step(e),
        stop_subagent: |s: &mut State, session, id| s.stop_subagent(session, id),
        open_file: |s: &mut State, session, workspace, path| s.open_file_link_in(Some(session), workspace, &path),
        agent_glyph: |s: &State, t: &Tokens, agent_id, config_id, name, size| {
            let data = crate::agent_icons::agent_ref_data(s, config_id.unwrap_or(agent_id), name);
            crate::agent_icons::glyph(s, t, &data, size)
        },
        session_glyph: |s: &State, t: &Tokens, session_id, size| {
            let data = crate::agent_icons::chat_data(s, session_id);
            crate::agent_icons::view(s, t, &data, size)
        },
        edit_message: |s: &mut State, session_id, typed, tx| s.seed_composer(session_id, &typed, tx),
        can_retry: |s: &State, session_id| {
            !s.only_reads(session_id)
                && (s.can_retry_failed_launch(session_id) || (!s.session.chat.acp.is_failed_launch(session_id) && (s.can_offer_retry(session_id) || s.can_retry_stopped(session_id))))
        },
        retry: |s: &mut State, session_id| {
            if s.session.chat.acp.is_failed_launch(session_id) {
                s.retry_failed_launch(session_id)
            } else if s.can_offer_retry(session_id) {
                s.retry_last_turn(session_id)
            } else {
                s.retry_stopped(session_id)
            }
        },
        worktree_card: |s: &State, t, session_id| s.session_worktree_card(t, session_id),
        select: |s: &mut State, session_id, selected| s.transcript_selected(session_id, selected),
        note_flash: |s: &State, _| {
            let note = s.session.chat.notes.flash.clone().map(|(id, color)| (id, Some(color)));
            note.or_else(|| Some((s.marked_message()?.to_owned(), None)))
        },
        note_marks: |s: &State, session_id| {
            let messages = s.session.chat.acp.messages.get(session_id).map_or(&[][..], Vec::as_slice);
            model::notes::note_marks(&s.notes_of(session_id), messages, s.session.chat.acp.history_complete(session_id), session_id)
        },
        message_sheet: |s: &mut State, _, sheet| s.open_message_sheet(sheet),
        keeps_notes: |s: &State, session_id| s.keeps_notes(session_id),
        has_selection: |s: &State, session_id| s.session.chat.selection.held.as_ref().is_some_and(|h| h.session == session_id && !h.dragging && !h.cleared && s.selection_visible(h)),
        save_selection: |s: &mut State, tx| s.save_selection_note_written(tx),
        exit_select: |s: &mut State| s.close(crate::chat_select::MESSAGE_SELECT),
        chat_scope: |s: &State, session_id| s.chat_scope(session_id),
    }
}

/// The transcript row key an inline table Download trigger belongs to, or None for the
/// full-window table's trigger. Reply prose keys are `md-{message id}` and table keys append
/// `-table-{segment}`; the Download trigger then appends `-download`.
pub(crate) fn table_menu_row_key(key: &str) -> Option<&str> {
    let key = key.strip_prefix("md-")?;
    let (id, suffix) = key.rsplit_once("-table-")?;
    let segment = suffix.strip_suffix("-download")?;
    (!segment.is_empty() && segment.bytes().all(|b| b.is_ascii_digit())).then_some(id)
}

/// Whether a Markdown Copy button shows its Copied tick in this frame.
/// How long a copy button shows its tick, in seconds.
const COPY_TICK: f64 = 1.5;

pub(crate) fn copied(s: &State) -> ui::markdown::Copied {
    let (ticks, now) = (s.session.chat.copy_ticks.clone(), s.now);
    Rc::new(move |key: &str| ticks.get(key).is_some_and(|until| *until > now))
}

/// A Markdown Copy button: the clipboard, then 1.5 s of its Copied tick.
pub(crate) fn on_copy() -> ui::markdown::OnCopy<State> {
    Rc::new(|s: &mut State, key: &str, text: String, tx: &mut rune::Tx| {
        if text.is_empty() {
            return;
        }
        tx.copy(text);
        let now = s.now;
        s.session.chat.copy_ticks.retain(|_, until| *until > now);
        s.session.chat.copy_ticks.insert(key.to_owned(), now + COPY_TICK);
        tx.wake_after(std::time::Duration::from_secs_f64(1.5));
    })
}

/// The transcript's Markdown hooks; `session` is the chat whose folder relative file links
/// resolve against.
pub(crate) fn hooks(s: &State, session: Option<&str>) -> Hooks<State> {
    hooks_in(s, session, None)
}

/// [`hooks`] whose file links and relative media resolve in `workspace` when it is set (a
/// sub-agent's own checkout), else in the chat's folders.
pub(crate) fn hooks_in(s: &State, session: Option<&str>, workspace: Option<&str>) -> Hooks<State> {
    hooks_pane(s, session, workspace, None)
}

/// [`hooks_in`] from the view drawn in `pane`: a diagram, table or menu it opens makes that
/// pane the active one, so the next tick does not close it as another pane's chat.
pub(crate) fn hooks_pane(s: &State, session: Option<&str>, workspace: Option<&str>, pane: Option<&str>) -> Hooks<State> {
    let link_workspace = workspace.map(str::to_owned);
    let pane = pane.map(str::to_owned);
    let (link_session, zoom_session, download_session, mermaid_session) = (session.map(str::to_owned), session.map(str::to_owned), session.map(str::to_owned), session.map(str::to_owned));
    let images = s.session.chat.images.clone();
    let chip_images = s.session.chat.images.clone();
    let previews = s.session.chat.previews.clone();
    let scan_previews = s.session.chat.previews.clone();
    let scan = s.session.chat.link_scan.clone();
    let wake = s.waker.clone();
    let has_host = s.session.host.is_some();
    let cwd = workspace.map(str::to_owned).or_else(|| s.file_link_roots(session).0);
    // The table, diagram and menu handlers below capture these; a cached row built for another
    // pane builds again rather than keep handlers naming that pane.
    let scope: Rc<str> = Rc::from(format!("{}\n{}\n{}", session.unwrap_or(""), workspace.unwrap_or(""), pane.as_deref().unwrap_or("")));
    Hooks {
        chat_media: Some(ui::markdown::ChatMedia {
            open: crate::chat_lightbox::opener(),
            again: crate::chat_lightbox::again(s),
            cwd,
            workspace: workspace.map(str::to_owned),
            clips: Some(ui::chat::playable::Clips {
                face: {
                    let clips = s.session.chat.clips.clone();
                    std::rc::Rc::new(move |clip, message| clips.face(clip, message))
                },
                play: std::rc::Rc::new(|s: &mut State, key: &str| s.session.chat.clips.play(key)),
            }),
            mark: images.as_ref().and_then(|cache| cache.clip_mark()),
            message_id: None,
        }),
        chips: Some(crate::chat_chips::hooks(s, session)),
        diagrams: Some(crate::chat_diagrams::hooks(s, session, pane.as_deref())),
        cards: crate::chat_cards::hooks(s, &crate::chat_cards::CardIn::chat_or_none(session)),
        formulas: false,
        on_download: Some(Rc::new(State::download_markdown_text)),
        copied: Some(copied(s)),
        on_table_download_menu: Some(Rc::new({
            let pane = pane.clone();
            move |s: &mut State, menu| {
                if s.session.chat.table_download.as_ref().is_some_and(|open| open.table.key == menu.key) {
                    s.session.chat.table_download = None;
                } else {
                    s.session.chat.table_download = Some(crate::chat::TableDownloadMenu { table: menu, session: download_session.clone() });
                    // The button's press reaches no pane, and the tick closes a menu whose chat is
                    // not the active pane's: a split pane's menu would shut on the next frame.
                    if let Some(session) = download_session.as_deref() {
                        s.focus_chat_pane_in(pane.as_deref(), session);
                    }
                }
            }
        })),
        on_mermaid_download_menu: Some(Rc::new({
            let pane = pane.clone();
            move |s: &mut State, menu| {
                if s.session.chat.mermaid_download.as_ref().is_some_and(|open| open.diagram.key == menu.key) {
                    s.session.chat.mermaid_download = None;
                } else {
                    s.session.chat.mermaid_download = Some(crate::chat::MermaidDownloadMenu { diagram: menu, session: mermaid_session.clone() });
                    if let Some(session) = mermaid_session.as_deref() {
                        s.focus_chat_pane_in(pane.as_deref(), session);
                    }
                }
            }
        })),
        on_copy: Some(on_copy()),
        on_link: Rc::new(move |s: &mut State, target: LinkTarget, _tx: &mut rune::Tx| match target {
            LinkTarget::File(path) => s.open_file_link_in(link_session.as_deref(), link_workspace.as_deref(), &path),
            LinkTarget::Url(url) => s.request_link_open(&url),
            LinkTarget::Fragment(_) => {}
        }),
        on_table_zoom: Rc::new(move |s: &mut State, table: ui::markdown::ZoomedTable| {
            s.session.chat.zoomed_table = Some(table);
            s.session.chat.zoomed_session = zoom_session.clone();
            // Every full-window table shares one Copy key: a tick from the last one must not
            // read Copied on this one.
            s.session.chat.copy_ticks.remove(ui::markdown::TABLE_ZOOM_COPY);
            s.overlays.open(TABLE_ZOOM);
            // The full-window table belongs to its chat: opening it from a pane that is not
            // the active one makes that pane active, or the next tick shuts it again.
            if let Some(session) = zoom_session.as_deref() {
                s.focus_chat_pane_in(pane.as_deref(), session);
            }
        }),
        images: Rc::new(move |src: &str| images.as_ref().and_then(|store| store.get(src))),
        link_scan: Some(Rc::new(move |session: &str, message: &model::acp::types::ChatMessage, visible: bool| {
            let (urls, entered) = {
                let mut scan = scan.borrow_mut();
                let urls = scan.scan_message(session, message, visible);
                let entered = urls.iter().any(|url| !scan.active_contains(url));
                (urls, entered)
            };
            if !has_host || !entered {
                return;
            }
            let needs_fetch = {
                let cache = scan_previews.borrow();
                urls.iter().any(|url| matches!(cache.peek(url), Peek::Unknown))
            };
            if needs_fetch && let Some(wake) = &wake {
                wake();
            }
        })),
        visible_rows: Some(Rc::new(move |s: &mut State, session: &str, keys: Vec<String>| {
            let row = s.session.chat.table_download.as_ref().and_then(|menu| {
                (menu.session.as_deref() == Some(session)).then_some(menu.table.key.as_str()).and_then(table_menu_row_key).map(str::to_owned)
            });
            if let Some(row) = row
                && !keys.iter().any(|key| key == &row)
            {
                s.session.chat.table_download = None;
                return true;
            }
            false
        })),
        mcp_icon: Rc::new({
            let images = s.session.chat.images.clone();
            let servers = s.session.chat.acp.mcp_servers.clone();
            let icons = s.mcp_icons.clone();
            move |name: &str| {
                let key = crate::mcp_icons::normalize(name);
                let mut found: Option<String> = None;
                for server in &servers {
                    let Some(id) = server.get("id").and_then(|v| v.as_str()) else { continue };
                    let Some(server_name) = server.get("name").and_then(|v| v.as_str()) else { continue };
                    if crate::mcp_icons::normalize(server_name) != key {
                        continue;
                    }
                    if found.is_some() {
                        return None;
                    }
                    found = Some(id.to_owned());
                }
                let id = found?;
                let uri = icons.uri(&id)?.to_owned();
                let image = images.as_ref()?.get(&uri)?;
                (image.is_ready() && image.error().is_none()).then_some(image)
            }
        }),
        link_chips: Some(Rc::new(move |url: &str, resolve: bool| {
            let (label, icon) = {
                let cache = previews.borrow();
                let peek = cache.peek(url);
                let label = link_previews::chip_label(url, peek, resolve);
                let icon = match peek {
                    Peek::Ready(preview) => preview.icon_data_uri.as_deref().and_then(|src| {
                        let image = chip_images.as_ref()?.get(src)?;
                        (image.is_ready() && image.error().is_none()).then(|| image.pixels().clone())
                    }),
                    _ => None,
                };
                (label, icon)
            };
            Some(LinkChipView { label, icon })
        })),
        on_link_secondary: Some(Rc::new(|s, url, at, _tx| s.open_link_menu(url, at))),
        hired: session
            .and_then(|id| s.crew_home_member(id))
            .map(|_| Rc::new(crate::crew::hired_words) as Rc<dyn Fn(f64) -> String>),
        speaker: crate::crew::member_speaker(s, session),
        noted: crate::crew::member_noted(s, session),
        end_open: session.is_some_and(|id| s.made_end_open(id)),
        beside: crate::crew::reply::in_code(s, session),
        replied: crate::crew::reply::quote_in_code(s, session),
        topics: session.map(|id| s.topics_in(id)).unwrap_or_default(),
        // Of somebody an older host kept no name of there is nobody to name.
        worker: session.and_then(|id| s.crew_chat_member(id)).map(|m| m.name.clone()).filter(|name| name != model::crew_activity::PAST),
        worker_waits: match session.filter(|id| s.crew_chat_member(id).is_some() && s.chat_waiting(id) > 0) {
            None => Waits::No,
            // A request has the line that says so under its card (`apart_dock`), and the sheet of a
            // question or a form, which takes the place of that line, names who asks.
            Some(id) if s.only_reads(id) => Waits::Beside,
            Some(_) => Waits::InRow,
        },
        folds: None,
        watched: session.and_then(|id| s.crew_home_member(id)).and(session).map(crate::crew::unseen::in_code),
        scope,
        href_as_written: false,
        body_font: None,
        mentions: None,
    }
}

/// The body of `tab` when the app draws it: a chat's transcript.
pub fn tab_body(s: &State, t: &'static Tokens, tab: &Tab, place: ui::composer::view::Place) -> Option<El> {
    let Tab::AgentChat { session_id, .. } = tab else {
        return None;
    };
    {
        let mut drawn = s.session.chat.drawn.borrow_mut();
        if !drawn.contains(session_id) {
            drawn.push(session_id.clone());
        }
    }
    let phone = place == ui::composer::view::Place::Phone;
    s.session.chat.motion.observe_phone(phone);
    let member_chat = s.crew_member_for_chat(session_id).is_some();
    let simple = member_chat && !s.crew.detailed;
    // The pane this view is drawn in: a table or diagram it opens becomes that pane's.
    let pane = model::workspace::find_pane_containing_tab(s.session.workspace.root(), tab.id()).map(|leaf| leaf.id.clone());
    let start = !member_chat && crate::chat_start::shown(s, t, session_id);
    let loaded = s.session.chat.loaded.contains(session_id);
    if start || loaded {
        s.session.chat.opens.shown(session_id);
    }
    let body = if start {
        crate::chat_start::start_screen(s, t, session_id, phone)
    } else if loaded {
        let transcript = if let Some(member) = s.crew_member_for_chat(session_id) {
            crate::crew::member_transcript(s, t, member, session_id, phone)
        } else {
            let hooks = Hooks { folds: crate::crew::chat_folds(s, session_id), ..hooks_pane(s, Some(session_id), None, pane.as_deref()) };
            ui::chat::transcript_mode_on(t, s, session_id, lenses(), hooks, phone, simple)
        };
        crate::chat_start::stage(s, session_id, transcript)
    } else {
        crate::chat_restore::unloaded_body(s, t, session_id, phone)
    };
    let mut chat = col().w_full().grow(1.0).min_h(0.0);
    // Decoration: a native thread window goes without it (it has no compositor to paint it).
    let glow = cfg!(target_arch = "wasm32") || !matches!(s.route, crate::Route::ThreadWindow(_));
    if start && glow {
        chat = chat.child(crate::chat_start::glow(t, session_id));
    }
    chat = chat.children(crate::crew::member_card(s, t, session_id, phone));
    chat = chat.children(crate::crew::apart_top(s, t, session_id, phone));
    if let Some(banner) = crate::chat_notices::pending_restart_banner(s, t, session_id, phone) {
        chat = chat.child(banner);
    }
    if let Some(plan) = (!member_chat && !simple).then(|| plan_panel(s, t, session_id, phone)).flatten() {
        chat = chat.child(plan);
    }
    // The notes minimap rail on the chat's left edge (`NoteMinimapRail`).
    let body = match crate::notes_view::minimap_rail(s, t, session_id).filter(|_| s.session.chat.loaded.contains(session_id)) {
        Some(rail) => col().key(format!("chat-notes-rail-{session_id}")).w_full().grow(1.0).min_h(0.0).child(body).child(rail),
        None => body,
    };
    let body = match s.transport_pill_shown().filter(|_| !crate::crew::told_over_talk(s)) {
        Some(host_offline) => col()
            .key(format!("chat-body-{session_id}"))
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(body)
            .child(ui::chat::lifecycle::transport_pill(t, format!("chat-transport-{session_id}"), host_offline, phone).pin(None, Some(8.0), Some(8.0), None)),
        None => body,
    };
    chat = chat.child(body);
    if let Some(notice) = crate::chat_notices::reconcile_notice(s, t, session_id, phone) {
        chat = chat.child(notice);
    }
    chat = chat.children(crate::chat_strips::strips(s, t, session_id, phone));
    // The desktop start block holds the composer itself.
    let chat = if start && !phone { chat } else { chat.child(crate::chat_docks::bottom(s, t, session_id, place)) };
    let frame = row().key(format!("tab-body-{}", tab.id())).w_full().grow(1.0).min_h(0.0);
    let frame = if s.crew_chat_member(session_id).is_some() { crate::crew::watched_talk(frame, session_id.clone()) } else { frame };
    let title = tab_title(s, tab).unwrap_or_default();
    Some(match (!member_chat && !simple).then(|| crate::subagent_panel_view::subagent_panel(s, t, session_id, phone, &title)).flatten() {
        Some(panel) if phone => frame.child(panel.w_full()),
        // The detail covers the chat column, composer and all; the chat stays mounted under it.
        Some(panel) => frame.child(crate::subagent_panel_view::chat_column(chat, session_id, true)).child(panel),
        None if phone => frame.child(chat),
        None => frame.child(crate::subagent_panel_view::chat_column(chat, session_id, false)),
    })
}

/// Whether the chat shows its composer (`composerHidden` is false): not stopped (a clean stop
/// resumes on input) and no card standing in its place.
pub(crate) fn composer_shown(s: &State, session_id: &str) -> bool {
    let Some(session) = s.session.chat.acp.sessions.get(session_id) else { return false };
    !s.only_reads(session_id)
        && (session.status != model::acp::types::SessionStatus::Closed || s.resumable_stop(session_id) || s.goes_on_elsewhere(session_id))
        && crate::chat_docks::pending_elicitation(s, session_id).is_none()
        && s.pending_mcp_install(session_id).is_none()
        && crate::chat_docks::pending_question(s, session_id).is_none()
}

/// `PlanPanel` over the transcript, when the agent shared a plan.
fn plan_panel(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> Option<El> {
    let entries = s.session.chat.acp.plans.get(session_id).filter(|e| !e.is_empty())?;
    let reader = &s.session.chat.reader;
    let collapsed = reader.plan_collapsed(session_id, ui::chat::plan::is_settled(entries), phone);
    let opened = |id: &str| reader.is_plan_entry_open(session_id, id);
    Some(ui::chat::plan::panel(t, session_id, entries, collapsed, &opened, phone, lenses()))
}

/// The open choice menu of an MCP install card, which floats over the window.
fn mcp_install_menus(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    for (request, form) in &s.session.chat.mcp_cards {
        if form.choice_open.is_none() {
            continue;
        }
        if let Some(install) = s.session.chat.acp.pending_mcp_installs.get(request) {
            let _ = crate::mcp_card::card(s, t, install, false, layer);
        }
    }
}

/// A turn of the person that can go out again.
pub(crate) struct UserTurn {
    display: Vec<serde_json::Value>,
    /// The skills it names, with the path of each.
    skills: Vec<(String, String)>,
    /// The host's id of the turn.
    pub(crate) turn: Option<String>,
}

impl State {
    /// The message that opened the chat's last turn.
    pub(crate) fn last_turn(&self, session_id: &str) -> Option<&model::acp::types::ChatMessage> {
        self.session.chat.acp.messages.get(session_id)?.iter().rev().find(|m| model::acp::queries::opens_turn(m))
    }

    /// Whether this message of the chat must not go again as the person's own words.
    pub(crate) fn not_typed(&self, session_id: &str, message: &str) -> bool {
        model::crew_posts::not_typed(message, self.crew_chat_member(session_id).is_some())
    }

    /// The last user message's display blocks, when one has something to send again
    /// (`canRetryLastUserTurn`). Its pill tokens go back on the wire through
    /// [`ui::composer::retry_wire_blocks`]. None when the host wrote it: sent again, it would be
    /// the person's message.
    pub(crate) fn last_user_blocks(&self, session_id: &str) -> Option<Vec<serde_json::Value>> {
        let last = self.last_turn(session_id).filter(|m| !self.not_typed(session_id, &m.id))?;
        let text = |b: &serde_json::Value| b.get("text").and_then(serde_json::Value::as_str).unwrap_or("").to_owned();
        let sendable = last.blocks.iter().any(|b| b.get("type").and_then(serde_json::Value::as_str) != Some("text") || !text(b).trim().is_empty());
        sendable.then(|| last.blocks.clone())
    }

    /// Whether a live chat offers Retry (`canOfferRetry`): idle, with a last user turn that has
    /// something to send again. A crashed or stopped chat's Retry is `can_retry_stopped`.
    pub(crate) fn can_offer_retry(&self, session_id: &str) -> bool {
        use model::acp::types::SessionStatus;
        let Some(session) = self.session.chat.acp.sessions.get(session_id) else { return false };
        !session.turn_busy()
            && !matches!(session.status, SessionStatus::Closed | SessionStatus::Error)
            && self.last_user_blocks(session_id).is_some()
    }

    /// A user message's Edit (`seedComposer`): its text replaces the chat composer's draft,
    /// chips and all, with the caret at the end and the field focused. The menu state follows
    /// the new text as if typed (`updateMentions`): highlight, drilled panel and an Escape's
    /// dismissal reset.
    pub(crate) fn seed_composer(&mut self, session_id: &str, typed: &str, tx: &mut rune::Tx) {
        let host = crate::composer::Host::Chat(session_id.to_owned());
        if self.composer_locked(&host) {
            return log::info!("[chat] Edit ignored: the composer holds a message that is on its way");
        }
        self.composer_draft_seeded(&host);
        self.note_sent_before(&host, typed);
        let (reply, typed) = self.split_reply(session_id, typed);
        let draft = self.draft_mut(&host);
        draft.reply = reply;
        draft.edit = ui::composer::field::edit_of(&ui::composer::parse_display(typed));
        let end = draft.edit.text.len();
        draft.edit.set_caret(end);
        self.composer_changed(&host);
        tx.focus(format!("{}-field", host.key()), true);
    }

    /// Retry for a live chat (the error notice's and a reply's): send the last user turn again.
    pub(crate) fn retry_last_turn(&mut self, session_id: &str) {
        if self.can_offer_retry(session_id) {
            if let Some(turn) = self.last_user_turn(session_id) {
                self.send_turn_again(turn, session_id);
            }
        }
    }

    /// The last turn of the person in this chat, to be sent again: there, or in the chat that takes
    /// its place.
    pub(crate) fn last_user_turn(&self, session_id: &str) -> Option<UserTurn> {
        let display = self.last_user_blocks(session_id)?;
        // A restored prompt keeps the paths its original wire framed its skills with.
        let last = self.last_turn(session_id);
        let skills = last.map(model::acp::queries::wire_skills).unwrap_or_default();
        let turn = last.and_then(|message| model::crew_posts::turn_id(&message.id));
        Some(UserTurn { display, skills, turn })
    }

    /// `turn` goes out in this chat. Whether it is on its way, or waits for what it mentions.
    pub(crate) fn send_turn_again(&mut self, turn: UserTurn, session_id: &str) -> bool {
        let UserTurn { display, skills: kept, .. } = turn;
        if !self.notes_ready_for(session_id, &ui::composer::send::display_token_text(&display)) {
            return false;
        }
        // Skill paths are not kept with the message: frame the pills from the agent's skills
        // list as the composer's send does, and stop if one no longer resolves.
        let skills = [kept.clone(), self.skill_paths(&crate::composer::Host::Chat(session_id.to_owned()))].concat();
        let framed = match ui::composer::retry_skills(&display, &skills) {
            Ok(framed) => framed,
            Err(e) => {
                self.toast_error(&e.to_string(), "");
                return false;
            }
        };
        // `retryWireBlocks` reads the mentioned canvas layers again; Retry runs once they are back.
        let Some(canvas) = self.retry_canvas(session_id, false, &display) else { return true };
        // A hello shows only its marker, so its hidden prompt is built again.
        let hello = crate::crew::intro::hidden_wire(self, session_id, &display);
        let record_display = hello.is_some();
        let wire = hello.unwrap_or_else(|| ui::composer::retry_wire_blocks_with_notes(&display, &framed, &self.notes_of(session_id), canvas.as_ref()));
        if wire.is_empty() {
            self.toast_error("Nothing left to retry", "The prompt only mentioned a note that was deleted.");
            return false;
        }
        self.dismiss_error(session_id);
        log::info!("[chat] send the last turn again in {session_id}", session_id = redact_session_id(session_id));
        // What was held back in this chat waits for this turn.
        let leads_queue = self.session.chat.acp.book.awaiting_launch.contains(session_id);
        let options = model::acp::prompt::SendOptions { display_blocks: Some(display), record_display, leads_queue };
        self.acp_step(model::acp::Event::SendPromptBlocks(session_id.to_owned(), wire, Some(options)));
        // The new bubble shows pathless chips: it keeps the restored paths for the next Retry.
        let last = self.session.chat.acp.messages.get_mut(session_id).and_then(|messages| {
            messages.iter_mut().rev().find(|m| model::acp::queries::opens_turn(m))
        });
        if let (false, Some(last)) = (kept.is_empty(), last) {
            model::acp::turn::carry_wire_skills(last, kept);
        }
        true
    }
}

pub(crate) fn elicitation_prompt(s: &State, t: &'static Tokens, e: &model::acp::approvals::PendingElicitation, phone: bool, layer: &mut Vec<El>) -> El {
    let empty = ui::chat::elicitation::Form::default();
    let form = s.session.chat.reader.form_of(&e.request_id).unwrap_or(&empty);
    let hooks = ui::chat::elicitation::Hooks {
        toast: |s: &mut State, why: &str| s.toast_error(why, ""),
        request_link: |s: &mut State, url: &str| s.request_link_open(url),
        form: |s: &mut State, id: &str| s.session.chat.reader.form(id),
    };
    ui::chat::elicitation::prompt(t, e, form, phone, lenses(), hooks, layer, crate::chat_docks::asker(s, &e.session_id))
}

/// The open list of an elicitation form's select, which floats over the window.
fn elicitation_menus(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    for e in s.session.chat.acp.pending_elicitations.values() {
        if s.session.chat.reader.form_of(&e.request_id).is_some_and(|f| f.select_open.is_some()) {
            let _ = elicitation_prompt(s, t, e, phone, layer);
        }
    }
}

/// A chat tab's label (`AgentChatTabInline`): the teammate it belongs to, the live session's
/// title, then the session index's title, then the agent's name for a chat nobody has named yet.
pub fn tab_title(s: &State, tab: &Tab) -> Option<String> {
    let Tab::AgentChat { session_id, .. } = tab else {
        return None;
    };
    // It is in no list, and the host names it after nothing the user wrote.
    if let Some(title) = s.work_title(session_id) {
        return Some(title);
    }
    if let Some(member) = s.crew_home_member(session_id) {
        return Some(member.name.clone());
    }
    let nonempty = |title: Option<&str>| title.filter(|title| !title.trim().is_empty()).map(str::to_owned);
    if let Some(title) = nonempty(s.session.chat.acp.sessions.get(session_id).and_then(|session| session.title.as_deref())) {
        return Some(title);
    }
    let index_title = s
        .session.chat
        .acp
        .session_index
        .iter()
        .find(|entry| entry.get("id").and_then(serde_json::Value::as_str) == Some(session_id))
        .and_then(|entry| entry.get("title"))
        .and_then(serde_json::Value::as_str);
    if let Some(title) = nonempty(index_title) {
        return Some(title);
    }
    if let Some(title) = s.session.chats.get(session_id).and_then(model::chats::Chat::named_title) {
        return Some(title.to_owned());
    }
    Some(s.shown_agent_name(&crate::composer::Host::Chat(session_id.to_owned())).unwrap_or_else(|| "Agent Chat".to_owned()))
}

/// `ExternalLinkConfirm`: "Open external link?" with the full URL; only Open opens it, and
/// Cancel, Escape and a press outside open nothing.
fn link_confirm(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let Some(url) = s.session.chat.link_confirm.clone() else { return };
    let c = &t.colors;
    let cancel = Button::new("Cancel")
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Sm)
        .build(t)
        .key("link-confirm-cancel")
        .autofocus()
        .on_press(|s: &mut State| s.settle_link(false, None));
    let open = Button::new("Open")
        .size(ButtonSize::Sm)
        .build(t)
        .key("link-confirm-open")
        .on_press(|s: &mut State, tx: &mut rune::Tx| s.settle_link(true, Some(tx)));
    let address = col()
        .key("link-confirm-url")
        .w_full()
        .max_h(160.0)
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .child(text(url).font(MONO_XS).color(c.muted_foreground).wrap_anywhere())
        .thin_bar(t);
    Dialog::new("link-confirm", "Open external link?")
        .kind(DialogKind::Alert)
        .child(address)
        .footer(cancel)
        .footer(open)
        .open(true)
        .on_close(|s: &mut State| s.settle_link(false, None))
        .build(t, layer);
}

/// `ReloadChatConfirmDialog`: "Reload this chat?" while background agents or commands run.
fn reload_confirm(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let Some(request) = s.session.chat.lifecycle.reload_confirm.as_ref() else { return };
    if !s.overlays.is_open(crate::chat_lifecycle::RELOAD_CONFIRM) {
        return;
    }
    let c = &t.colors;
    let cancel = Button::new("Cancel")
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Sm)
        .build(t)
        .key("reload-confirm-cancel")
        .autofocus()
        .on_press(|s: &mut State| s.settle_reload_confirm(false));
    let reload = Button::new("Reload anyway")
        .variant(ButtonVariant::Destructive)
        .size(ButtonSize::Sm)
        .build(t)
        .key("reload-confirm-reload")
        .on_press(|s: &mut State| s.settle_reload_confirm(true));
    let words = model::acp::reload_confirm_text(request.agents, request.commands);
    Dialog::new(crate::chat_lifecycle::RELOAD_CONFIRM, "Reload this chat?")
        .kind(DialogKind::Alert)
        .child(text(words).font(TEXT_SM).color(c.muted_foreground).wrap())
        .footer(cancel)
        .footer(reload)
        .open(true)
        .on_close(|s: &mut State| s.settle_reload_confirm(false))
        .build(t, layer);
}

impl State {
    /// A copy that landed from the button `key`: its label reads "Copied" for a moment, where the
    /// user is looking ([`copy_words`](Self::copy_words)), instead of a toast.
    pub fn mark_copied(&mut self, key: &str, tx: &mut rune::Tx) {
        let until = self.now + COPY_TICK;
        self.session.chat.copy_ticks.insert(key.to_owned(), until);
        tx.wake_at(until);
        // The button keeps its name, so a screen reader hears the result here.
        tx.announce("Copied", rune::LiveRegion::Polite);
    }

    /// The label and glyph of the copy button `key`: `idle`, or a tick and "Copied" just after.
    pub(crate) fn copy_words<'a>(&self, key: &str, idle: &'a str) -> (&'a str, &'static rune::Icon) {
        let ticked = self.session.chat.copy_ticks.get(key).is_some_and(|until| *until > self.now);
        if ticked { ("Copied", &theme::icons::CHECK) } else { (idle, &theme::icons::COPY) }
    }

    /// `requestExternalLinkOpen`: ask before opening `url`; a second request while one waits,
    /// or an empty link, asks nothing.
    pub(crate) fn request_link_open(&mut self, url: &str) {
        if url.is_empty() || self.session.chat.link_confirm.is_some() {
            return;
        }
        log::info!("[chat] asking before opening an external link");
        self.session.chat.link_confirm = Some(url.to_owned());
    }

    /// The user's answer: Open hands the link to the system browser once; anything else drops it.
    fn settle_link(&mut self, open: bool, tx: Option<&mut rune::Tx>) {
        let Some(url) = self.session.chat.link_confirm.take() else { return };
        let (true, Some(tx)) = (open, tx) else {
            log::info!("[chat] external link not opened");
            return;
        };
        log::info!("[chat] opening an external link the user confirmed");
        self.open_confirmed_link(&url, tx);
    }
}

/// The table Download format menu (`TableDownloadDropdown`), anchored to the table button that
/// opened it. CSV and Markdown both download the table as rendered.
fn table_download_menu(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let Some(open) = s.session.chat.table_download.clone() else { return };
    let csv_drawn = open.table.drawn.clone();
    let md_drawn = open.table.drawn.clone();
    Menu::new("chat-table-download")
        .name("Download table")
        .open(true)
        .placement(ui::overlay::Placement::BottomEnd)
        .min_width(120.0)
        .item(MenuItem::new("CSV").help("Download table as CSV").on_select_tx(move |s: &mut State, tx: &mut rune::Tx| {
            s.session.chat.table_download = None;
            let file = ui::markdown::Download {
                filename: "table.csv".to_owned(),
                contents: ui::markdown::table_csv(&csv_drawn),
                mime: "text/csv".to_owned(),
                title: "Save table".to_owned(),
                error: "Failed to download table".to_owned(),
            };
            s.download_markdown_text(file, tx);
        }))
        .item(MenuItem::new("Markdown").help("Download table as Markdown").on_select_tx(move |s: &mut State, tx: &mut rune::Tx| {
            s.session.chat.table_download = None;
            let file = ui::markdown::Download {
                filename: "table.md".to_owned(),
                contents: ui::markdown::table_markdown(&md_drawn),
                mime: "text/markdown".to_owned(),
                title: "Save table".to_owned(),
                error: "Failed to download table".to_owned(),
            };
            s.download_markdown_text(file, tx);
        }))
        .on_close(|s: &mut State| s.session.chat.table_download = None)
        .overlay(t, layer, &open.table.key);
}


/// The Mermaid Download format menu (Streamdown's `DownloadMenu` on a diagram: SVG, PNG and
/// the Mermaid source), anchored to the diagram button that opened it.
fn mermaid_download_menu(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let Some(open) = s.session.chat.mermaid_download.clone() else { return };
    // Streamdown's PNG pick is missing: rune builds resvg/usvg without their `text` feature,
    // so a rasterized diagram would drop every label. SVG and MMD only, until it can.
    let pick = |format: DiagramFormat| {
        let source = open.diagram.source.clone();
        move |s: &mut State, tx: &mut rune::Tx| {
            s.session.chat.mermaid_download = None;
            match diagram_download(t, &source, format) {
                Some(file) => s.download_markdown_text(file, tx),
                None => s.toast_error("Failed to download diagram", ""),
            }
        }
    };
    Menu::new("chat-mermaid-download")
        .name("Download diagram")
        .open(true)
        .placement(ui::overlay::Placement::BottomEnd)
        .min_width(120.0)
        .item(MenuItem::new("SVG").help("Download diagram as SVG").on_select_tx(pick(DiagramFormat::Svg)))
        .item(MenuItem::new("MMD").help("Download diagram as MMD").on_select_tx(pick(DiagramFormat::Mmd)))
        .on_close(|s: &mut State| s.session.chat.mermaid_download = None)
        .overlay(t, layer, &open.diagram.key);
}

/// The full-window table, when one is open, and the external link confirm.
pub fn layer(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    // Bottom to top: the full-window table, the image viewer (opened from it too), then the
    // confirms either of them can ask for (Download of a web image asks to open the link).
    if let Some(table) = s.session.chat.zoomed_table.as_ref().filter(|_| s.overlays.is_open(TABLE_ZOOM)) {
        ui::markdown::table_zoom(t, table, true, &hooks(s, s.session.chat.zoomed_session.as_deref()), State::close_table_zoom, layer);
    }
    crate::chat_diagrams::layer(s, t, layer);
    crate::chat_cards::layer(s, t, layer);
    crate::chat_lightbox::layer(s, t, phone, layer);
    table_download_menu(s, t, layer);
    mermaid_download_menu(s, t, layer);
    link_confirm(s, t, layer);
    reload_confirm(s, t, layer);
    mcp_install_menus(s, t, layer);
    elicitation_menus(s, t, phone, layer);
}
