//! Where the composers mount: under a chat's transcript (`ChatInputBar`, centred in the
//! transcript's 768-point column) and under the launcher's greeting (the 680-point start
//! column).

use rune::{El, col, el};
use theme::Tokens;
use ui::composer::view::{self, Place, Spec};

use crate::State;
use crate::composer::Host;

/// The field's placeholder (`disabledPlaceholder`): an older chat says it is read-only, a stopped
/// chat waits for Resume, a launcher says its chat is starting, a running turn takes a follow-up.
pub(crate) fn placeholder(older: bool, stopped: bool, launching: Option<bool>, busy: bool, place: Place) -> &'static str {
    if older {
        model::acp::older_chat::OLDER_READ_ONLY
    } else if stopped {
        "Resume the chat to send a message"
    } else if let Some(own) = launching {
        if own { crate::launch::STARTING } else { crate::launch::STARTING_ELSEWHERE }
    } else if busy {
        view::FOLLOW_UP
    } else if place == Place::Phone {
        view::PHONE_PLACEHOLDER
    } else {
        view::PLACEHOLDER
    }
}

/// The composer of `host`.
pub fn composer(s: &State, t: &'static Tokens, host: &Host, place: Place) -> El {
    let draft = s.draft(host).unwrap_or(&s.session.composer.empty);
    if let Host::Chat(id) = host {
        s.session.chat.restore.note_draft(id, s.resumable_stop(id) && draft.edit.text.is_empty() && draft.attachments.is_empty());
    }
    s.session.composer.attach.shown.borrow_mut().push(host.clone());
    let busy = match host {
        Host::Chat(id) => s.chat_busy(id),
        Host::Launcher(_) => false,
    };
    // A stopped chat's field waits for Resume chat (`disabledPlaceholder`).
    let stopped = match host {
        Host::Chat(id) => crate::chat_view::stopped_dock(s, t, id, place == Place::Phone),
        Host::Launcher(_) => None,
    };
    let closed = match host {
        Host::Chat(id) => s.session.chat.acp.sessions.get(id).is_some_and(|x| x.status == model::acp::types::SessionStatus::Closed),
        Host::Launcher(_) => false,
    };
    let codex = match host {
        Host::Chat(id) => s.session.chat.acp.sessions.get(id).and_then(|x| x.last_error.clone().flatten()).as_deref() == Some(crate::chat_lifecycle::CODEX_SIGNED_OUT),
        Host::Launcher(_) => false,
    };
    // The launcher waits while a chat starts: its own launch, or another project's.
    let launching = match host {
        Host::Launcher(id) => s.session.composer.launching.as_ref().map(|l| &l.project_id == id),
        Host::Chat(_) => None,
    };
    // An older chat opens read-only (`olderReadOnly`): its composer is off and says why.
    let older = matches!(host, Host::Chat(id) if s.session.chat.acp.is_older_chat(id));
    let placeholder = placeholder(older, stopped.is_some() && !codex, launching, busy, place);
    // The agent's predicted next prompt takes the ordinary placeholder's place
    // (`ChatInputBar`'s placeholder): a read-only, stopped or starting chat keeps its own.
    let ordinary = [view::PLACEHOLDER, view::PHONE_PLACEHOLDER, view::FOLLOW_UP].contains(&placeholder);
    let suggestion = if ordinary { s.offered_suggestion(host) } else { None };
    let narrow = place != Place::Phone && s.composer_narrow(host);
    let mut spec = Spec {
        chat: matches!(host, Host::Chat(_)),
        key: host.key(),
        edit: &draft.edit,
        place,
        // A narrow pane also holds the mode chip in the card, and a phone's suggestion its Use
        // button: neither leaves the prompt a readable line.
        one_row: match place {
            Place::Start => false,
            Place::Chat => !narrow && !draft.has_content(),
            Place::Phone => suggestion.is_none() && !draft.has_content(),
        },
        narrow,
        busy,
        // A chat's draft waits for its transcript: the model refuses a prompt for a session it
        // has not installed, and Send clears the draft.
        disabled: s.session.host.is_none()
            || match host {
                Host::Launcher(id) => s.session.composer.launching.is_some() || !s.launcher_ready(id),
                // A clean stop keeps its field: the first keystroke resumes it.
                // An empty chat starting again elsewhere keeps the draft it sent until the new chat
                // takes its tab: edits made meanwhile would be lost.
                Host::Chat(id) => !s.session.chat.loaded.contains(id) || older || (closed && !s.resumable_stop(id)) || s.restart_pending(id),
            },
        placeholder: if suggestion.is_some() { String::new() } else { placeholder.to_owned() },
        agent: s.agent_label(host),
        agent_visual: crate::agent_icons::shown_data(s, host),
        agents: s.agent_choices(host),
        agent_icons: Some(&s.agent_icons),
        agent_open: draft.agent_open,
        switch: s.switch_view(host),
        selector: s.selector_spec(host, place),
        // Elsewhere the model panel holds the account.
        accounts: if place == Place::Phone { s.account_chip_views(host, place) } else { Vec::new() },
        foot: s.foot(host),
        connectors: s.connectors(host),
        attachments: &draft.attachments,
        thumbs: s.attachment_thumbs(&draft.attachments),
        attachment_hover: draft.attachment_hover,
        drop_active: draft.drop_active,
        menu: s.menu_view(host),
        add_open: draft.add_open,
        tools_open: draft.tools_open,
        matched: match host {
            Host::Launcher(id) => Some(morph_id(id)),
            Host::Chat(id) => s.session.composer.morphed.get(id).map(|project| morph_id(project)).or_else(|| crate::chat_start::morph_id(s, id)),
        },
        queue: s.queue_rows(host),
        // `defaultOpen={!isMobileShell}`.
        queue_open: (place != Place::Phone) != draft.queue_toggled,
        queue_announcement: draft.queue_announcement.clone(),
        queue_steer_joins_turn: match host {
            Host::Chat(id) => s.session.chat.acp.session_can_steer(id),
            Host::Launcher(_) => false,
        },
        // Prompt recall is off on the phone (`enabled: !isMobileShell`).
        history: if place == Place::Phone { None } else { s.history_position(host) },
        suggestion: suggestion.map(str::to_owned),
        prompt: match host {
            Host::Chat(id) => {
                // One notice at a time: a stopped chat, else the usage limit, else a turn error.
                let phone = place == Place::Phone;
                let limit = if stopped.is_none() && s.at_usage_limit(id) { limit_dock(s, t, id, phone, true) } else { None };
                let at_limit = limit.is_some();
                let notice = stopped.or(limit).or_else(|| crate::chat_view::error_notice(s, t, id));
                let permission = s
                    .session.chat
                    .acp
                    .pending_permissions
                    .values()
                    .find(|p| &p.session_id == id)
                    .map(|p| {
                        // `askingOrchestratedSubagent`: an orchestrated child's request names it.
                        let child = s.session.chat.acp.asking_subagent(id, &p.agent_id);
                        let asking = child.as_ref().map(|child| ui::chat::approvals::Asking {
                            child,
                            glyph: (crate::chat_view::lenses().agent_glyph)(s, t, &child.agent_id, child.config_id.as_deref(), Some(&child.name), 14.0),
                        });
                        ui::chat::approvals::permission_prompt(t, p, asking, phone, crate::chat_view::lenses())
                    });
                // The near-limit warning only while no notice shows and the composer is usable.
                let usable = !closed && s.session.chat.loaded.contains(id);
                let warning = if notice.is_none() && !at_limit && usable { limit_dock(s, t, id, phone, false) } else { None };
                let parts: Vec<El> = [notice, permission, warning].into_iter().flatten().collect();
                match parts.len() {
                    0 => None,
                    1 => parts.into_iter().next(),
                    _ => Some(col().w_full().children(parts)),
                }
            }
            // On the desktop [`launcher`] draws it under the composer.
            Host::Launcher(id) => s.launcher_worktree_card(t, id).filter(|_| place == Place::Phone),
        },
        mode: s.mode_view(host),
        usage: s.usage_view(host),
        cta: s.launcher_update_cta(t, host, place == Place::Phone),
    };
    // A field that takes no input offers nothing (`enabled: !disabled`).
    if spec.disabled && spec.suggestion.is_some() {
        spec.suggestion = None;
        spec.placeholder = placeholder.to_owned();
    }
    s.note_suggestion_drawn(host, spec.suggestion.is_some());
    s.note_launch_focus_drawn(host, place == Place::Phone, !spec.disabled);
    view::composer(t, spec, &State::composer_hooks(host))
}

/// A chat's usage-limit dock: the at-limit notice (`notice`) or the near-limit warning.
fn limit_dock(s: &State, t: &'static Tokens, session_id: &str, phone: bool, notice: bool) -> Option<El> {
    let dock = s.limit_dock(t, session_id, phone, notice)?;
    let id = session_id.to_owned();
    let on: ui::composer::limit_dock::OnLimit<State> = std::rc::Rc::new(move |s: &mut State, act| s.limit_act(&id, act));
    Some(ui::composer::limit_dock::limit_dock(t, &dock, &on))
}

/// The launcher-to-chat morph's shared id (`data-composer-morph`), per project.
fn morph_id(project_id: &str) -> String {
    format!("composer-morph-{project_id}")
}

/// A chat tab's composer dock: 12 points above, 24 below, in the transcript's column, under the
/// agents tray's slot; `place`
/// is `Phone` in the phone workspace, so `+` opens the Add to chat sheet.
pub fn chat_dock(s: &State, t: &'static Tokens, session_id: &str, place: Place) -> El {
    let host = Host::Chat(session_id.to_owned());
    // React's `CHAT_GUTTER_X`: 12 points below the 400-point pane breakpoint, 20 at or above it.
    let gutter = if place == Place::Phone { 16.0 } else { crate::composer::chat_gutter(s.composer_narrow(&host)) };
    // The agents tray holds a 38-point slot (its 32-point strip and the 6-point gap) above the
    // composer, in the same column and as wide; opened, it grows upward over the chat.
    col()
        .key(format!("composer-dock-{session_id}"))
        .w_full()
        .items_center()
        .px(gutter)
        .pt(12.0)
        .pb(24.0)
        .child(
            col()
                .w_full()
                .max_w(ui::chat::COLUMN_MAX_W)
                .children(crate::chat_agents_tray::agents_tray(s, t, session_id, place))
                .child(composer(s, t, &host, place)),
        )
}

/// The launcher's greeting: a quick chat has no project to name (`ChatStartHero`'s `quick`).
fn heading(t: &'static Tokens, project_id: &str, name: &str) -> El {
    if project_id == crate::new_chat::QUICK {
        ui::shell::launcher_question(t, "What should we do?".to_owned())
    } else {
        ui::shell::launcher_heading(t, name)
    }
}

/// The ASCII glow under the launcher (`AgentLauncher` mounts `AsciiGlow` on every launcher).
fn glow(t: &'static Tokens, project_id: &str) -> El {
    ui::glow::backdrop(format!("launcher-glow-{project_id}"), t.colors.foreground, ui::base::shimmer_text::reduced_motion())
}

/// The launcher's start block (`chat-start.tsx`): the greeting 24 points over the composer,
/// centred in the free height with a 44-point basis under it, so the block sits 22 points
/// above the pane's middle (centred in the window, under the tab bar). Rune's `grow` has a
/// zero basis, so the greeting and the 44 points stand outside the two growing parts.
/// The glow sits on the full pane, behind that block, so the block's padding does not inset it.
pub fn launcher(s: &State, t: &'static Tokens, project_id: &str, name: &str) -> El {
    let host = Host::Launcher(project_id.to_owned());
    let block = col()
        .w_full()
        .h_full()
        .grow(1.0)
        .items_center()
        .px(20.0)
        .child(el().key("launcher-top").grow(1.0).min_h(0.0))
        .child(heading(t, project_id, name).mb(24.0))
        .child(col().w_full().max_w(680.0).child(composer(s, t, &host, Place::Start)))
        // The worktree being made hangs under the composer, in the free height: it does not move it.
        .child(col().key("launcher-bottom").w_full().max_w(680.0).grow(1.0).children(s.launcher_worktree_card(t, project_id)))
        .child(el().key("launcher-tab-bar").h(44.0));
    el().key(format!("launcher-{project_id}")).w_full().h_full().grow(1.0).child(glow(t, project_id)).child(block)
}

/// The phone launcher (Paper "2.6g"): the greeting in the middle of the room above, 28 points
/// kept under it, and the compact composer at the bottom, 16 points in from the sides.
pub fn launcher_phone(s: &State, t: &'static Tokens, project_id: &str, name: &str) -> El {
    let host = Host::Launcher(project_id.to_owned());
    let block = col()
        .w_full()
        .h_full()
        .grow(1.0)
        .child(
            col()
                .key("launcher-hero")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .center()
                .px(20.0)
                .pb(28.0)
                .child(heading(t, project_id, name)),
        )
        .child(
            col()
                .w_full()
                .px(16.0)
                .pb(24.0)
                .child(composer(s, t, &host, Place::Phone)),
        );
    el().key(format!("launcher-{project_id}")).w_full().h_full().grow(1.0).child(glow(t, project_id)).child(block)
}
