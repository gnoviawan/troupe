//! Offline host fallback screen and read-only cached chat viewer
//! (`OfflineHostScreen.tsx`, `OfflineHostChats.tsx`).

use model::remote_access;
use model::remote_cache::{
    CachedMessageRole, OFFLINE_SAVED_CHATS_LABEL, OfflineCachedChat, format_relative_time_ms,
};
use rune::{El, ScrollSpec, col, el, icon, row, text};
use theme::Tokens;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::host_switcher::OFFLINE_TRIGGER_KEY;
use crate::host_switcher_view::{build, row_trigger};

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&theme::icons::X)
}

/// Full-page fallback rendered when the active saved host cannot be reached at boot.
pub fn offline_screen(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> Option<El> {
    if !s.is_offline_host_screen() {
        return None;
    }
    let c = &t.colors;
    let active = s.active_display_host();
    let host_id = active
        .as_ref()
        .map(|h| h.id.clone())
        .unwrap_or_else(|| s.host_switcher.active_host_id.clone());
    let host_name = active
        .as_ref()
        .map(|h| h.display_name.clone())
        .unwrap_or_else(|| host_id.clone());
    let archived = active.as_ref().map(|h| h.archived);
    let chats = s.active_offline_chats();
    let reconnecting = s.offline_host_reconnecting();
    let now_ms = s.host_switcher_now_ms();

    build(s, t, phone, layer);
    // The picker's Add a computer, and Pair again for a computer off Connect, open its sheet here.
    crate::remote_access_popover_open_view::add_computer_sheet(s, t, phone, layer);

    let header = row()
        .key("offline-host-header")
        .w_full()
        .items_center()
        .justify_between()
        .gap(8.0)
        .pb(12.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(host_name.clone())
                        .font(sans(16.0, 600.0, 24.0))
                        .color(c.foreground)
                        .role("heading")
                        .single_line()
                        .truncate(),
                )
                .child(
                    text("Switch to another host or read chats saved on this device.")
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.muted_foreground)
                        .wrap(),
                ),
        )
        .child(el().w(192.0).child(row_trigger(s, t, OFFLINE_TRIGGER_KEY)));

    let content = col()
        .w_full()
        .max_w(512.0)
        .gap(16.0)
        .child(header)
        .child(offline_chats_section(
            s,
            t,
            &host_id,
            &host_name,
            &chats,
            reconnecting,
            s.host_switcher.blocked_route_reason.as_deref(),
            archived,
            now_ms,
        ));

    Some(
        col()
            .key("offline-host-screen")
            .w_full()
            .h_full()
            .fill(c.background)
            .px(24.0)
            .py(32.0)
            .items_center()
            .child(content)
            .scroll(ScrollSpec { stick_bottom: false }),
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn offline_chats_section(
    s: &State,
    t: &Tokens,
    host_id: &str,
    host_name: &str,
    chats: &[OfflineCachedChat],
    reconnecting: bool,
    blocked_reason: Option<&str>,
    archived: Option<bool>,
    now_ms: u64,
) -> El {
    let c = &t.colors;
    let reconnect_id = host_id.to_owned();
    // The key was refused for good and is already dropped: reconnecting enrolls a new one.
    let needs_pairing = s.active_host_needs_pairing();
    let reconnect_label = if reconnecting {
        "Reconnecting…"
    } else if needs_pairing {
        remote_access::copy("devices.legacy.pairAgain")
    } else {
        "Reconnect"
    };
    let banner = row()
        .key("offline-host-banner")
        .role("status")
        .w_full()
        .items_start()
        .justify_between()
        .gap(8.0)
        .px(10.0)
        .py(8.0)
        .radius(8.0)
        .fill(c.warning.alpha(0.1))
        .border(1.0, c.warning.alpha(0.3))
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .items_start()
                .gap(8.0)
                .child(icon(glyph(if needs_pairing { "KeyRound" } else { "WifiOff" }), 14.0).color(c.warning).mt(2.0).a11y_hidden())
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(OFFLINE_SAVED_CHATS_LABEL)
                                .font(sans(12.0, 500.0, 16.0))
                                .color(c.foreground)
                                .wrap(),
                        )
                        .child(
                            text(if let Some(reason) = blocked_reason {
                                format!(
                                    "{reason}. Add an https:// route or open this host from a matching address."
                                )
                            } else if reconnecting {
                                "Reconnecting…".to_owned()
                            } else if needs_pairing {
                                remote_access::fill("hosts.needsPairing", &[("host", host_name)])
                            } else {
                                format!("{host_name} is currently unreachable.")
                            })
                            .font(sans(12.0, 400.0, 16.0))
                            .color(c.muted_foreground)
                            .wrap(),
                        ),
                ),
        )
        .child(
            Button::new(reconnect_label)
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .icon(glyph(if needs_pairing { "KeyRound" } else { "RefreshCw" }))
                .disabled(reconnecting)
                .build(t)
                .key("offline-reconnect")
                .on_press(move |s: &mut State| {
                    if s.active_host_needs_pairing() {
                        s.pair_again_host(&reconnect_id);
                    } else {
                        s.reconnect_host(&reconnect_id);
                    }
                }),
        );

    let selected = s
        .host_switcher
        .selected_offline_chat
        .as_deref()
        .and_then(|id| chats.iter().find(|chat| chat.chat_id == id));

    let body = if let Some(chat) = selected {
        offline_chat_reader(t, chat)
    } else if chats.is_empty() {
        text("No saved chats cached on this device.")
            .font(sans(12.0, 400.0, 16.0))
            .color(c.muted_foreground)
            .px(8.0)
            .py(8.0)
    } else {
        col()
            .key("offline-cached-chats")
            .role("list")
            .label("Cached chats")
            .w_full()
            .max_h(192.0)
            .gap(2.0)
            .children(chats.iter().map(|chat| offline_chat_row(t, chat, now_ms)))
            .scroll(ScrollSpec { stick_bottom: false })
    };

    let mut section = col()
        .key("offline-host-chats")
        .role("region")
        .label(format!("Saved chats for {host_name}"))
        .w_full()
        .gap(8.0)
        .child(banner)
        .child(body);

    if let Some(is_archived) = archived {
        let archive_id = host_id.to_owned();
        let archive_icon = if is_archived { glyph("ArchiveRestore") } else { glyph("Archive") };
        let archive_label = if is_archived { "Unarchive" } else { "Archive" };
        section = section.child(
            row()
                .w_full()
                .items_center()
                .justify_between()
                .gap(8.0)
                .pt(8.0)
                .border_sides([1.0, 0.0, 0.0, 0.0], c.border)
                .child(
                    text("Archive is local to this device only.")
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.muted_foreground)
                        .wrap(),
                )
                .child(
                    Button::new(archive_label)
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Xs)
                        .icon(archive_icon)
                        .build(t)
                        .key("offline-archive-toggle")
                        .on_press(move |s: &mut State| s.toggle_archive_host(&archive_id)),
                ),
        );
    }

    section
}

fn offline_chat_row(t: &Tokens, chat: &OfflineCachedChat, now_ms: u64) -> El {
    let c = &t.colors;
    let age = chat.updated_at.map(|ts| format_relative_time_ms(ts, now_ms));
    let chat_id = chat.chat_id.clone();
    let mut details = col().grow(1.0).min_w(0.0).child(
        text(chat.title.clone())
            .font(sans(12.0, 500.0, 16.0))
            .color(c.foreground)
            .single_line()
            .truncate(),
    );
    if !chat.preview.is_empty() {
        details = details.child(
            text(chat.preview.clone())
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .single_line()
                .truncate(),
        );
    }
    let mut button = row()
        .key(format!("offline-chat-{}", chat.chat_id))
        .role("button")
        .label(chat.title.clone())
        .w_full()
        .px(8.0)
        .py(6.0)
        .gap(8.0)
        .items_center()
        .justify_between()
        .radius(8.0)
        .hover(c.foreground.alpha(0.06))
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(details)
        .on_press(move |s: &mut State| s.open_offline_chat(&chat_id));
    if let Some(age) = age {
        button = button.child(text(age).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground));
    }
    button
}

fn offline_chat_reader(t: &Tokens, chat: &OfflineCachedChat) -> El {
    let c = &t.colors;
    let header = row()
        .w_full()
        .items_center()
        .justify_between()
        .gap(8.0)
        .pb(6.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .child(
            Button::new("Back")
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .icon(glyph("ArrowLeft"))
                .build(t)
                .key("offline-chat-back")
                .on_press(|s: &mut State| s.close_offline_chat()),
        )
        .child(
            text(chat.title.clone())
                .font(sans(12.0, 500.0, 16.0))
                .color(c.foreground)
                .single_line()
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        );

    let messages = saved_messages(t, chat).max_h(192.0);

    col()
        .key("offline-chat-reader")
        .w_full()
        .padding(8.0)
        .gap(8.0)
        .radius(8.0)
        .fill(c.card)
        .border(1.0, c.border)
        .child(header)
        .child(messages)
}

/// A saved chat's messages, scrolling: the offline screen's reader and the
/// saved chat dialog show them.
pub(crate) fn saved_messages(t: &Tokens, chat: &OfflineCachedChat) -> El {
    let c = &t.colors;
    if chat.messages.is_empty() {
        text("No saved messages.")
            .font(sans(12.0, 400.0, 16.0))
            .color(c.muted_foreground)
            .px(4.0)
            .py(8.0)
    } else {
        col()
            .key("offline-chat-messages")
            .w_full()
            .gap(6.0)
            .children(chat.messages.iter().enumerate().map(|(index, msg)| {
                let is_user = msg.role == CachedMessageRole::User;
                col()
                    .key(format!("offline-msg-{index}"))
                    .w_full()
                    .px(8.0)
                    .py(6.0)
                    .gap(2.0)
                    .radius(6.0)
                    .fill(if is_user { c.foreground.alpha(0.06) } else { c.background })
                    .child(
                        text(if is_user { "You" } else { "Agent" })
                            .font(sans(11.0, 500.0, 14.0))
                            .color(c.muted_foreground),
                    )
                    .child(
                        text(msg.content.clone())
                            .font(sans(12.0, 400.0, 16.0))
                            .color(if is_user { c.foreground } else { c.secondary_foreground })
                            .wrap(),
                    )
            }))
            .scroll(ScrollSpec { stick_bottom: false })
    }
}
