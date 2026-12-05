//! What a chat tab draws: the transcript of its session from `State::chat` with the chat's
//! composer under it, and the full-window table above everything.

use std::rc::Rc;

use model::workspace::Tab;
use rune::{El, col, row, text};
use theme::Tokens;
use ui::chat::{Lenses, Reader};
use ui::overlay::dialog::{Dialog, DialogKind};
use ui::{Button, ButtonSize, ButtonVariant};
use model::link_previews::{self, Peek};
use ui::markdown::{Hooks, LinkChipView, LinkTarget, TABLE_ZOOM};
use ui::type_::sans;

use crate::State;

pub(crate) fn lenses() -> Lenses<State> {
    Lenses {
        acp: |s: &State| &s.chat.acp,
        reader: |s: &State| &s.chat.reader,
        reader_mut: |s: &mut State| -> &mut Reader { &mut s.chat.reader },
        step: |s: &mut State, e| s.acp_step(e),
        stop_subagent: |s: &mut State, session, id| s.stop_subagent(session, id),
        open_file: |s: &mut State, session, path| s.open_file_link(Some(session), &path),
        agent_glyph: |s: &State, t: &Tokens, agent_id, config_id, name, size| {
            let data = crate::agent_icons::agent_ref_data(s, config_id.unwrap_or(agent_id), name);
            crate::agent_icons::glyph(s, t, &data, size)
        },
        session_glyph: |s: &State, t: &Tokens, session_id, size| {
            let data = crate::agent_icons::chat_data(s, session_id);
            crate::agent_icons::view(s, t, &data, size)
        },
        edit_message: |s: &mut State, session_id, typed, tx| s.seed_composer(session_id, &typed, tx),
        can_retry: |s: &State, session_id| s.can_offer_retry(session_id) || s.can_retry_stopped(session_id),
        retry: |s: &mut State, session_id| {
            if s.can_offer_retry(session_id) { s.retry_last_turn(session_id) } else { s.retry_stopped(session_id) }
        },
        worktree_card: |s: &State, t, session_id| s.session_worktree_card(t, session_id),
        select: |s: &mut State, session_id, selected| s.transcript_selected(session_id, selected),
        note_flash: |s: &State, _| s.chat.notes.flash.clone(),
    }
}

/// The transcript's Markdown hooks; `session` is the chat whose folder relative file links
/// resolve against.
fn hooks(s: &State, session: Option<&str>) -> Hooks<State> {
    let (link_session, zoom_session) = (session.map(str::to_owned), session.map(str::to_owned));
    let images = s.chat.images.clone();
    let chip_images = s.chat.images.clone();
    let previews = s.chat.previews.clone();
    let scan_previews = s.chat.previews.clone();
    let scan = s.chat.link_scan.clone();
    let wake = s.waker.clone();
    let has_host = s.host.is_some();
    Hooks {
        on_link: Rc::new(move |s: &mut State, target: LinkTarget, _tx: &mut rune::Tx| match target {
            LinkTarget::File(path) => s.open_file_link(link_session.as_deref(), &path),
            LinkTarget::Url(url) => s.request_link_open(&url),
            LinkTarget::Fragment(_) => {}
        }),
        on_table_zoom: Rc::new(move |s: &mut State, table: ui::markdown::ZoomedTable| {
            s.chat.zoomed_table = Some(table);
            s.chat.zoomed_session = zoom_session.clone();
            s.overlays.open(TABLE_ZOOM);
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
    }
}

/// The body of `tab` when the app draws it: a chat's transcript.
pub fn tab_body(s: &State, t: &'static Tokens, tab: &Tab, place: ui::composer::view::Place) -> Option<El> {
    let Tab::AgentChat { session_id, .. } = tab else {
        return None;
    };
    {
        let mut drawn = s.chat.drawn.borrow_mut();
        if !drawn.contains(session_id) {
            drawn.push(session_id.clone());
        }
    }
    let c = &t.colors;
    let body = if s.chat.loaded.contains(session_id) {
        ui::chat::transcript(t, s, session_id, lenses(), hooks(s, Some(session_id)))
    } else {
        col().key(format!("chat-loading-{session_id}")).w_full().grow(1.0).min_h(0.0).center().child(
            text("Loading chat…").font(sans(13.0, 400.0, 20.0)).color(c.muted_foreground),
        )
    };
    let closed = s.chat.acp.sessions.get(session_id).is_some_and(|x| x.status == model::acp::types::SessionStatus::Closed);
    let elicitation = s.chat.acp.pending_elicitations.values().find(|e| e.session_id == *session_id);
    let install = s.pending_mcp_install(session_id).filter(|_| !closed);
    let composer = match (elicitation, install, pending_question(s, session_id)) {
        (Some(e), _, _) => elicitation_dock(s, t, e, place),
        (None, Some(install), _) => mcp_install_dock(s, t, session_id, install, place),
        (None, None, Some(q)) => question_dock(s, t, q, place),
        (None, None, None) => crate::composer_view::chat_dock(s, t, session_id, place),
    };
    let phone = place == ui::composer::view::Place::Phone;
    let mut chat = col().w_full().grow(1.0).min_h(0.0);
    if let Some(banner) = pending_restart_banner(s, t, session_id, phone) {
        chat = chat.child(banner);
    }
    if let Some(resuming) = resuming_row(s, t, session_id, phone) {
        chat = chat.child(resuming);
    }
    if let Some(plan) = plan_panel(s, t, session_id, phone) {
        chat = chat.child(plan);
    }
    // The notes minimap rail on the chat's left edge (`NoteMinimapRail`).
    let body = match crate::notes_view::minimap_rail(s, t, session_id).filter(|_| s.chat.loaded.contains(session_id)) {
        Some(rail) => col().key(format!("chat-notes-rail-{session_id}")).w_full().grow(1.0).min_h(0.0).child(body).child(rail),
        None => body,
    };
    // The status rail at the chat's top right: the commands its agent left running and the
    // files it changed.
    let body = match status_rail(s, t, session_id, phone) {
        Some(rail) => col()
            .key(format!("chat-status-{session_id}"))
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(body)
            .child(rail.pin(None, Some(12.0), Some(12.0), None)),
        None => body,
    };
    let body = match s.transport_pill_shown() {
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
    if let Some(notice) = reconcile_notice(s, t, session_id, phone) {
        chat = chat.child(notice);
    }
    if let Some(consent) = consent_card(s, t, session_id, phone) {
        chat = chat.child(consent);
    }
    let chat = chat.child(composer);
    let frame = row().key(format!("tab-body-{}", tab.id())).w_full().grow(1.0).min_h(0.0);
    Some(match subagent_panel(s, t, session_id) {
        Some(panel) if phone => frame.child(panel.w_full()),
        Some(panel) => frame
            .child(chat.min_w(0.0))
            .child(panel.w_frac(0.38).min_w(320.0).max_w(480.0).border_sides([0.0, 0.0, 0.0, 1.0], c.border)),
        None => frame.child(chat),
    })
}

/// The status rail: its Background segment while the chat's agent holds a command list, and
/// its Changes segment while the chat has changed files (or the panel is open).
fn status_rail(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> Option<El> {
    let session = s.chat.acp.sessions.get(session_id)?;
    let mut layer = Vec::new();
    let mut segments = Vec::new();
    let commands = ui::chat::background::commands(session);
    if !commands.is_empty() {
        let spec = ui::chat::background::Spec {
            key: format!("chat-background-{session_id}"),
            commands: &commands,
            open: s.chat.background_open.as_deref() == Some(session_id),
            now_ms: crate::ids::now_ms(),
            phone,
        };
        let id = session_id.to_owned();
        segments.push(ui::chat::background::segment(
            t,
            spec,
            move |s: &mut State, open: bool| s.chat.background_open = open.then(|| id.clone()),
            |s: &mut State, tx: &mut rune::Tx, tool: String| {
                // The row closes the panel and shows its tool call card in the chat.
                s.chat.background_open = None;
                tx.scroll_into_view(format!("tool-{tool}"));
            },
            &mut layer,
        ));
    }
    if let Some(segment) = changes_segment(s, t, session_id, phone, &mut layer) {
        segments.push(segment);
    }
    if segments.is_empty() {
        return None;
    }
    Some(ui::chat::background::frame(t, &format!("chat-status-rail-{session_id}"), phone, segments, layer))
}

/// The Changes segment and its panel (`ChangesChip`).
fn changes_segment(s: &State, t: &'static Tokens, session_id: &str, phone: bool, layer: &mut Vec<El>) -> Option<El> {
    use std::rc::Rc;
    use ui::chat::changes::{Actions, Mark, Spec};
    let view = s.chat_changes(session_id)?;
    let open = s.chat.changes.open.as_deref() == Some(session_id);
    if view.changes.files.is_empty() && !open {
        return None;
    }
    let mark = if view.status_error.is_some() {
        Some(Mark::Failed)
    } else {
        s.chat_changes_new(session_id, &view.changes).then_some(Mark::New)
    };
    let error = s.chat.changes.errors.get(session_id).cloned().or(view.status_error.clone());
    let spec = Spec {
        key: format!("chat-changes-{session_id}"),
        changes: &view.changes,
        open,
        phone,
        mark,
        first_read: view.first_read,
        skeleton: s.changes_skeleton_shown(session_id),
        error: error.as_deref(),
        phase: if open { s.chat.changes.phase(session_id) } else { ui::chat::changes::Phase::Idle },
        turn_active: ui::chat::turn_active(&s.chat.acp, session_id),
        // `useServerAdmitsRemoteWrites`: a read-only server hides Discard all.
        writable: s.writes_admitted(),
    };
    let id = |s: &str| s.to_owned();
    let (a, b, c, d, e) = (id(session_id), id(session_id), id(session_id), id(session_id), id(session_id));
    let actions = Actions {
        open: Rc::new(move |s: &mut State, open| s.set_changes_open(&a, open)),
        file: Rc::new(|s: &mut State, path: String| {
            s.chat.changes.open = None;
            s.open_file(&path);
        }),
        open_git: Some(Rc::new(move |s: &mut State| s.open_git_changes(&e, phone))),
        phase: Rc::new(move |s: &mut State, phase| s.set_changes_phase(&b, phase)),
        discard: Rc::new(move |s: &mut State| s.discard_chat_changes(&c)),
        retry: Rc::new(move |s: &mut State| s.retry_chat_changes(&d)),
    };
    Some(ui::chat::changes::segment(t, &spec, &actions, layer))
}

/// Whether the chat shows its composer (`composerHidden` is false): not stopped and no card
/// standing in its place.
pub(crate) fn composer_shown(s: &State, session_id: &str) -> bool {
    let Some(session) = s.chat.acp.sessions.get(session_id) else { return false };
    session.status != model::acp::types::SessionStatus::Closed
        && !s.chat.acp.pending_elicitations.values().any(|e| e.session_id == session_id)
        && s.pending_mcp_install(session_id).is_none()
        && pending_question(s, session_id).is_none()
}

/// "Add to context" over the chat's text selection, once the press making it lets go.
pub(crate) fn selection_layer(s: &State, t: &'static Tokens, cx: &rune::Cx<State>, phone: bool, layer: &mut Vec<El>) {
    let Some(held) = s.chat.selection.held.as_ref() else { return };
    let transcript = cx.layout(&format!("chat-transcript-{}", held.session));
    s.chat.selection.laid_out.replace(transcript.map(|_| held.session.clone()));
    s.chat.selection.phone.set(phone);
    // Shown once the press making the selection lets go; after a clear only for the press
    // on the button that cleared it.
    if held.dragging || (held.cleared && !s.chat.selection.hover) || !composer_shown(s, &held.session) {
        return;
    }
    let Some(transcript) = transcript else { return };
    let height = if phone { 44.0 } else { ui::chat::selection::BUTTON_HEIGHT };
    let at = if held.cleared {
        s.chat.selection.anchor.get()
    } else {
        let at = ui::chat::selection::anchor(&cx.selection_rects(), transcript, height);
        s.chat.selection.anchor.set(at);
        at
    };
    let Some(at) = at else { return };
    let mac = s.shortcuts.platform.mac;
    layer.push(ui::chat::selection::button(
        t,
        at,
        phone,
        mac,
        |s: &mut State, tx: &mut rune::Tx| {
            s.add_selection_context(tx);
        },
        |s: &mut State, tx: &mut rune::Tx| {
            s.save_selection_note(tx);
        },
        |s: &mut State, on| s.selection_button_hover(on),
    ));
}

/// The open subagent's panel (`SubagentSurface`), docked beside the chat.
fn subagent_panel(s: &State, t: &'static Tokens, session_id: &str) -> Option<El> {
    let open = s.chat.reader.subagent_panel(session_id)?;
    let dispatches = ui::chat::subagents::dispatches(&s.chat.acp, session_id);
    let index = dispatches.iter().position(|d| d.tool.get("toolCallId").and_then(serde_json::Value::as_str) == Some(open))?;
    let (tool, parent) = (dispatches[index].tool, dispatches[index].parent);
    let status = ui::chat::subagents::status(tool, parent);
    let stopping = status == ui::chat::subagents::Status::Running
        && ui::chat::subagents::subagent_id(tool).is_some_and(|id| s.chat.reader.is_stopping(&id));
    let agent = s.shown_agent_name(&crate::composer::Host::Chat(session_id.to_owned()));
    let chat_agent = s.chat.acp.sessions.get(session_id).map_or("", |session| session.agent_id.as_str());
    let glyph = match ui::chat::subagents::glyph_of(tool, chat_agent) {
        ui::chat::subagents::Glyph::Agent { agent_id, config_id, name } => {
            crate::agent_icons::glyph(s, t, &crate::agent_icons::agent_ref_data(s, config_id.unwrap_or(agent_id), name), 16.0)
        }
        ui::chat::subagents::Glyph::Chat(agent_id) => crate::agent_icons::glyph(s, t, &crate::agent_icons::agent_ref_data(s, agent_id, None), 16.0),
        ui::chat::subagents::Glyph::Bot => ui::agent_icon::bot(t, 16.0),
    };
    let spec = ui::chat::subagents::PanelSpec {
        session: session_id,
        tool,
        index,
        total: dispatches.len(),
        parent,
        stopping,
        agent_name: agent.as_deref().unwrap_or("The agent"),
        glyph,
    };
    Some(ui::chat::subagents::panel(t, spec, lenses()))
}

/// `PlanPanel` over the transcript, when the agent shared a plan.
fn plan_panel(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> Option<El> {
    let entries = s.chat.acp.plans.get(session_id).filter(|e| !e.is_empty())?;
    let reader = &s.chat.reader;
    let collapsed = reader.plan_collapsed(session_id, ui::chat::plan::is_settled(entries), phone);
    let opened = |n: usize| reader.is_plan_entry_open(session_id, n);
    Some(ui::chat::plan::panel(t, session_id, entries, collapsed, &opened, phone, lenses()))
}

/// The error the chat shows (`activeError`): its last error, unless dismissed or the
/// signed-out Codex note the stopped dock words itself.
fn active_error(s: &State, session_id: &str) -> Option<String> {
    let session = s.chat.acp.sessions.get(session_id)?;
    let raw = session.last_error.clone().flatten().filter(|e| !e.is_empty())?;
    (raw != crate::chat_lifecycle::CODEX_SIGNED_OUT && s.chat.reader.dismissed_error.get(session_id) != Some(&raw)).then_some(raw)
}

/// `StoppedChatDock`: a stopped chat that is not reopening says why and offers Resume chat
/// (Sign in for a signed-out Codex chat) and New chat.
pub(crate) fn stopped_dock(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> Option<El> {
    let acp = &s.chat.acp;
    let session = acp.sessions.get(session_id)?;
    let busy = acp.history_opening(session_id) || acp.is_reloading(session_id) || acp.is_retrying_crashed(session_id);
    if session.status != model::acp::types::SessionStatus::Closed || busy || !s.chat.loaded.contains(session_id) {
        return None;
    }
    let codex = session.last_error.as_ref().and_then(Option::as_deref) == Some(crate::chat_lifecycle::CODEX_SIGNED_OUT);
    let reason = if codex {
        Some(crate::chat_lifecycle::CODEX_SIGNED_OUT.to_owned())
    } else {
        active_error(s, session_id).map(|raw| ui::chat::notice::format_agent_error(&raw))
    };
    let spec = ui::chat::lifecycle::Stopped {
        key: format!("chat-stopped-{session_id}"),
        reason,
        action: if codex { "Sign in" } else { "Resume chat" },
        new_chat: !codex,
        phone,
    };
    let (act, new) = (session_id.to_owned(), session_id.to_owned());
    Some(ui::chat::lifecycle::stopped_notice(
        t,
        spec,
        move |s: &mut State| s.stopped_action(&act),
        move |s: &mut State| s.stopped_new_chat(&new),
    ))
}

/// `ChatErrorNotice` for the chat's last error, unless the reader dismissed it. A crashed or
/// stopped chat offers Resume chat, which starts it again on a new process.
pub(crate) fn error_notice(s: &State, t: &'static Tokens, session_id: &str) -> Option<El> {
    let session = s.chat.acp.sessions.get(session_id)?;
    let raw = active_error(s, session_id)?;
    use model::acp::types::SessionStatus;
    let closed = session.status == SessionStatus::Closed;
    let stopped = matches!(session.status, SessionStatus::Closed | SessionStatus::Error);
    let busy = session.turn_busy();
    let can = if stopped { s.can_retry_stopped(session_id) } else { s.can_offer_retry(session_id) };
    let retry = (!busy && can).then_some(if stopped { "Resume chat" } else { "Retry" });
    let (details, retried, dismissed) = (session_id.to_owned(), session_id.to_owned(), session_id.to_owned());
    let error = raw.clone();
    let spec = ui::chat::notice::Spec {
        key: format!("chat-error-{session_id}"),
        title: if closed { "This chat stopped." } else { "The last turn did not finish." },
        message: ui::chat::notice::format_agent_error(&raw),
        code: session.last_error_code.flatten(),
        data: session.last_error_data.as_ref().and_then(Option::as_ref),
        details_open: s.chat.reader.error_details.contains(session_id),
        retry,
    };
    let actions = ui::chat::notice::Actions {
        details: Box::new(move |s: &mut State| {
            let open = &mut s.chat.reader.error_details;
            if !open.remove(&details) {
                open.insert(details.clone());
            }
        }),
        retry: Box::new(move |s: &mut State| {
            if s.can_offer_retry(&retried) { s.retry_last_turn(&retried) } else { s.retry_stopped(&retried) }
        }),
        dismiss: Box::new(move |s: &mut State| {
            s.chat.reader.dismissed_error.insert(dismissed.clone(), error.clone());
        }),
    };
    Some(ui::chat::notice::error_notice(t, spec, actions))
}

/// `PendingRestartBanner` over the transcript.
fn pending_restart_banner(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> Option<El> {
    let (config, version) = s.pending_restart(session_id)?;
    let opening = s.pending_restart_opening(&config);
    let id = session_id.to_owned();
    let banner = ui::chat::lifecycle::pending_restart_banner(t, format!("pending-restart-{session_id}"), &version, opening, phone, move |s: &mut State| {
        s.open_pending_restart_chat(&id)
    });
    Some(col().key(format!("pending-restart-row-{session_id}")).w_full().px(if phone { 16.0 } else { 20.0 }).pt(8.0).child(banner))
}

/// "Resuming chat…" while a stopped chat reopens.
fn resuming_row(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> Option<El> {
    let acp = &s.chat.acp;
    let closed = acp.sessions.get(session_id)?.status == model::acp::types::SessionStatus::Closed;
    if !closed || !(acp.history_opening(session_id) || acp.is_reloading(session_id) || acp.is_retrying_crashed(session_id)) {
        return None;
    }
    let c = &t.colors;
    let (font, line) = if phone { (15.0, 20.0) } else { (12.0, 16.0) };
    Some(
        row()
            .key(format!("chat-resuming-{session_id}"))
            .role("status")
            .w_full()
            .gap(8.0)
            .px(if phone { 16.0 } else { 20.0 })
            .py(6.0)
            .items_center()
            .border_sides([0.0, 0.0, 1.0, 0.0], c.border.alpha(0.6))
            .fill(c.muted.alpha(0.3))
            .child(ui::base::Spinner::new().size(12.0).decorative().build(c.muted_foreground, false))
            .child(text("Resuming chat…").font(sans(font, 400.0, line)).color(c.muted_foreground)),
    )
}

/// `PromptReconcileNotice` above the composer, once the prompt has waited past the grace.
fn reconcile_notice(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> Option<El> {
    let (checking, unknown) = s.reconcile_shown(session_id)?;
    let id = session_id.to_owned();
    let notice = ui::chat::lifecycle::reconcile_notice(t, format!("prompt-reconcile-{session_id}"), checking, unknown, phone, move |s: &mut State| s.recheck_prompt(&id));
    Some(
        col()
            .key(format!("prompt-reconcile-row-{session_id}"))
            .w_full()
            .items_center()
            .px(if phone { 16.0 } else { 20.0 })
            .pt(8.0)
            .pb(4.0)
            .child(row().w_full().max_w(ui::chat::COLUMN_MAX_W).child(notice)),
    )
}

/// The chat's dock while an agent's MCP install request waits: the composer turned into the
/// install card.
fn mcp_install_dock(s: &State, t: &'static Tokens, session_id: &str, install: &serde_json::Value, place: ui::composer::view::Place) -> El {
    let phone = place == ui::composer::view::Place::Phone;
    let mut menus = Vec::new();
    let card = crate::mcp_card::card(s, t, install, phone, &mut menus);
    let mut dock = col()
        .key(format!("mcp-install-dock-{session_id}"))
        .w_full()
        .items_center()
        .px(if phone { 16.0 } else { 20.0 })
        .pt(12.0)
        .pb(24.0);
    if let Some(error) = error_notice(s, t, session_id) {
        dock = dock.child(col().w_full().max_w(ui::chat::COLUMN_MAX_W).mb(12.0).child(error));
    }
    // An open choice's menu goes in the window layer (`layer`).
    drop(menus);
    dock.child(col().w_full().max_w(ui::chat::COLUMN_MAX_W).child(card))
}

/// The open choice menu of an MCP install card, which floats over the window.
fn mcp_install_menus(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    for (request, form) in &s.chat.mcp_cards {
        if form.choice_open.is_none() {
            continue;
        }
        if let Some(install) = s.chat.acp.pending_mcp_installs.get(request) {
            let _ = crate::mcp_card::card(s, t, install, false, layer);
        }
    }
}

impl State {
    /// The last user message's display blocks, when one has something to send again
    /// (`canRetryLastUserTurn`). Its pill tokens go back on the wire through
    /// [`ui::composer::retry_wire_blocks`].
    pub(crate) fn last_user_blocks(&self, session_id: &str) -> Option<Vec<serde_json::Value>> {
        let messages = self.chat.acp.messages.get(session_id)?;
        let last = messages.iter().rev().find(|m| m.role == model::acp::types::Role::User)?;
        let text = |b: &serde_json::Value| b.get("text").and_then(serde_json::Value::as_str).unwrap_or("").to_owned();
        let sendable = last.blocks.iter().any(|b| b.get("type").and_then(serde_json::Value::as_str) != Some("text") || !text(b).trim().is_empty());
        sendable.then(|| last.blocks.clone())
    }

    /// Whether a live chat offers Retry (`canOfferRetry`): idle, with a last user turn that has
    /// something to send again. A crashed or stopped chat's Retry is `can_retry_stopped`.
    pub(crate) fn can_offer_retry(&self, session_id: &str) -> bool {
        use model::acp::types::SessionStatus;
        let Some(session) = self.chat.acp.sessions.get(session_id) else { return false };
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
        let draft = self.draft_mut(&host);
        draft.edit = ui::composer::field::edit_of(&ui::composer::parse_display(typed));
        let end = draft.edit.text.len();
        draft.edit.set_caret(end);
        self.composer_changed(&host);
        tx.focus(format!("{}-field", host.key()), true);
    }

    /// Retry for a live chat (the error notice's and a reply's): send the last user turn again.
    pub(crate) fn retry_last_turn(&mut self, session_id: &str) {
        if !self.can_offer_retry(session_id) {
            return;
        }
        let Some(display) = self.last_user_blocks(session_id) else { return };
        if !self.notes_ready_for(session_id, &ui::composer::send::display_token_text(&display)) {
            return;
        }
        // Skill paths are not kept with the message: frame the pills from the agent's skills
        // list as the composer's send does, and stop if one no longer resolves.
        let skills = self.skill_paths(&crate::composer::Host::Chat(session_id.to_owned()));
        let framed = match ui::composer::retry_skills(&display, &skills) {
            Ok(framed) => framed,
            Err(e) => {
                self.toast_error(&e.to_string(), "");
                return;
            }
        };
        let wire = ui::composer::retry_wire_blocks_with_notes(&display, &framed, self.notes_of(session_id));
        if wire.is_empty() {
            self.toast_error("Nothing left to retry", "The prompt only mentioned a note that was deleted.");
            return;
        }
        if let Some(error) = self.chat.acp.sessions.get(session_id).and_then(|s| s.last_error.clone().flatten()) {
            self.chat.reader.dismissed_error.insert(session_id.to_owned(), error);
        }
        log::info!("[chat] retry the last turn of {session_id}");
        self.acp_step(model::acp::Event::SendPromptBlocks(session_id.to_owned(), wire, Some(model::acp::prompt::SendOptions { display_blocks: Some(display) })));
    }
}

/// The oldest question waiting in the chat (`pendingQuestion`).
fn pending_question<'s>(s: &'s State, session_id: &str) -> Option<&'s model::acp::approvals::PendingQuestion> {
    s.chat.acp.pending_questions.values().find(|q| q.session_id == session_id)
}

/// The chat's dock while a question waits: the composer turned into the question card, in the
/// transcript's column, 12 points above and 24 below.
fn question_dock(s: &State, t: &'static Tokens, q: &model::acp::approvals::PendingQuestion, place: ui::composer::view::Place) -> El {
    let phone = place == ui::composer::view::Place::Phone;
    let picked = s.chat.reader.picks.of(&q.question_id);
    col()
        .key(format!("question-dock-{}", q.session_id))
        .w_full()
        .items_center()
        .px(if phone { 16.0 } else { 20.0 })
        .pt(12.0)
        .pb(24.0)
        .child(
            col()
                .w_full()
                .max_w(ui::chat::COLUMN_MAX_W)
                .child(ui::chat::approvals::question_card(t, q, picked, s.chat.reader.picks.other_of(&q.question_id), s.chat.reader.picks.is_minimized(&q.question_id), phone, lenses())),
        )
}

/// `BrowserConsentCard` over the composer while a host ticket for this chat waits, unless the
/// focused browser pane's consent strip already hosts it (`useConsentStripHost`).
fn consent_card(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> Option<El> {
    let closed = s.chat.acp.sessions.get(session_id).is_none_or(|x| x.status == model::acp::types::SessionStatus::Closed);
    let request_of = |v: &serde_json::Value| v.get("requestId").and_then(serde_json::Value::as_str).map(str::to_owned);
    let hosted = s.browser_consent_host().and_then(|(_, v)| request_of(v));
    let ticket = s
        .chat
        .acp
        .pending_browser_consents
        .values()
        .filter(|v| hosted.is_none() || request_of(v) != hosted)
        .find(|v| v.get("sessionId").and_then(serde_json::Value::as_str) == Some(session_id))
        .filter(|_| !closed)?;
    let agent = s.shown_agent_name(&crate::composer::Host::Chat(session_id.to_owned()));
    let card = ui::chat::consent::card(t, ticket, agent.as_deref().unwrap_or("The agent"), phone, |s: &mut State, request, option| s.respond_browser_consent(request, option));
    Some(
        col()
            .key(format!("browser-consent-dock-{session_id}"))
            .w_full()
            .items_center()
            .px(if phone { 16.0 } else { 20.0 })
            .pt(12.0)
            .pb(8.0)
            .child(col().w_full().max_w(ui::chat::COLUMN_MAX_W).child(card)),
    )
}

/// The chat's dock while an elicitation waits: the composer turned into the agent's form.
fn elicitation_dock(s: &State, t: &'static Tokens, e: &model::acp::approvals::PendingElicitation, place: ui::composer::view::Place) -> El {
    let phone = place == ui::composer::view::Place::Phone;
    // An open select's list goes in the window layer (`elicitation_menus`).
    let mut menus = Vec::new();
    let prompt = elicitation_prompt(s, t, e, phone, &mut menus);
    col()
        .key(format!("elicitation-dock-{}", e.session_id))
        .w_full()
        .items_center()
        .px(if phone { 16.0 } else { 20.0 })
        .pt(12.0)
        .pb(24.0)
        .child(col().w_full().max_w(ui::chat::COLUMN_MAX_W).child(prompt))
}

fn elicitation_prompt(s: &State, t: &'static Tokens, e: &model::acp::approvals::PendingElicitation, phone: bool, layer: &mut Vec<El>) -> El {
    let empty = ui::chat::elicitation::Form::default();
    let form = s.chat.reader.form_of(&e.request_id).unwrap_or(&empty);
    let hooks = ui::chat::elicitation::Hooks {
        toast: |s: &mut State, why: &str| s.toast_error(why, ""),
        request_link: |s: &mut State, url: &str| s.request_link_open(url),
        form: |s: &mut State, id: &str| s.chat.reader.form(id),
    };
    ui::chat::elicitation::prompt(t, e, form, phone, lenses(), hooks, layer)
}

/// The open list of an elicitation form's select, which floats over the window.
fn elicitation_menus(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    for e in s.chat.acp.pending_elicitations.values() {
        if s.chat.reader.form_of(&e.request_id).is_some_and(|f| f.select_open.is_some()) {
            let _ = elicitation_prompt(s, t, e, phone, layer);
        }
    }
}

/// A chat tab's label (`AgentChatTabInline`): the live session's title, then the session
/// index's title, then the agent's name for a chat nobody has named yet.
pub fn tab_title(s: &State, tab: &Tab) -> Option<String> {
    let Tab::AgentChat { session_id, .. } = tab else {
        return None;
    };
    let nonempty = |title: Option<&str>| title.filter(|title| !title.trim().is_empty()).map(str::to_owned);
    if let Some(title) = nonempty(s.chat.acp.sessions.get(session_id).and_then(|session| session.title.as_deref())) {
        return Some(title);
    }
    let index_title = s
        .chat
        .acp
        .session_index
        .iter()
        .find(|entry| entry.get("id").and_then(serde_json::Value::as_str) == Some(session_id))
        .and_then(|entry| entry.get("title"))
        .and_then(serde_json::Value::as_str);
    if let Some(title) = nonempty(index_title) {
        return Some(title);
    }
    if let Some(title) = s.chats.get(session_id).and_then(model::chats::Chat::named_title) {
        return Some(title.to_owned());
    }
    Some(s.shown_agent_name(&crate::composer::Host::Chat(session_id.to_owned())).unwrap_or_else(|| "Agent Chat".to_owned()))
}

/// `ExternalLinkConfirm`: "Open external link?" with the full URL; only Open opens it, and
/// Cancel, Escape and a press outside open nothing.
fn link_confirm(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let Some(url) = s.chat.link_confirm.clone() else { return };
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
        .on_press_tx(|s: &mut State, tx: &mut rune::Tx| s.settle_link(true, Some(tx)));
    let address = col()
        .key("link-confirm-url")
        .w_full()
        .max_h(160.0)
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .child(text(url).font(ui::type_::mono(12.0, 400.0, 16.0)).color(c.muted_foreground).wrap_anywhere());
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
    let Some(request) = s.chat.lifecycle.reload_confirm.as_ref() else { return };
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
        .child(text(words).font(sans(14.0, 400.0, 20.0)).color(c.muted_foreground).wrap())
        .footer(cancel)
        .footer(reload)
        .open(true)
        .on_close(|s: &mut State| s.settle_reload_confirm(false))
        .build(t, layer);
}

impl State {
    /// `requestExternalLinkOpen`: ask before opening `url`; a second request while one waits,
    /// or an empty link, asks nothing.
    pub(crate) fn request_link_open(&mut self, url: &str) {
        if url.is_empty() || self.chat.link_confirm.is_some() {
            return;
        }
        log::info!("[chat] asking before opening an external link");
        self.chat.link_confirm = Some(url.to_owned());
    }

    /// The user's answer: Open hands the link to the system browser once; anything else drops it.
    fn settle_link(&mut self, open: bool, tx: Option<&mut rune::Tx>) {
        let Some(url) = self.chat.link_confirm.take() else { return };
        let (true, Some(tx)) = (open, tx) else {
            log::info!("[chat] external link not opened");
            return;
        };
        log::info!("[chat] opening an external link the user confirmed");
        if let Err(e) = tx.open_url(&url) {
            log::warn!("[chat] could not open the confirmed link: {e}");
        }
    }
}

/// The full-window table, when one is open, and the external link confirm.
pub fn layer(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    link_confirm(s, t, layer);
    reload_confirm(s, t, layer);
    mcp_install_menus(s, t, layer);
    elicitation_menus(s, t, phone, layer);
    let open = s.overlays.is_open(TABLE_ZOOM);
    let Some(table) = s.chat.zoomed_table.as_ref().filter(|_| open) else {
        return;
    };
    ui::markdown::table_zoom(t, table, true, &hooks(s, s.chat.zoomed_session.as_deref()), State::close_table_zoom, layer);
}
