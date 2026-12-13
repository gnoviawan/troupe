//! Host switcher trigger, popover, and remove confirmation dialog (`HostSwitcher.tsx`).

use model::remote_access::copy;
use model::remote_cache::LOCAL_HOST_ID;
use rune::{Align, Color, El, Key, KeyEvent, Side, Tx, col, el, icon, row, text, text_input};
use theme::Tokens;
use ui::overlay::{ConfirmDialog, ConfirmVariant, ModalSurface, Placement, at_anchor};
use ui::paint::shadows;
use ui::shell;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::host_switcher::{
    DRAWER_TRIGGER_KEY, DisplayHost, HostTag, KEY, OFFLINE_TRIGGER_KEY, REMOVE_CONFIRM, TRIGGER_KEY,
};
use crate::offline_host_view::offline_chats_section;

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&theme::icons::X)
}

fn host_icon(is_local: bool) -> &'static rune::Icon {
    if is_local { glyph("Monitor") } else { glyph("Server") }
}

/// Tool-strip button (`ShellToolStrip` slot above the connection lamp).
pub fn tool_strip_button(s: &State, t: &'static Tokens) -> El {
    let local = s.host_switcher.is_desktop && s.host_switcher.active_host_id == LOCAL_HOST_ID;
    let open = s.overlays.is_open(KEY) && s.host_switcher.anchor == TRIGGER_KEY;
    shell::tool_button(t, host_icon(local), "Switch host", open, false, None)
        .key(TRIGGER_KEY)
        .on_press(|s: &mut State| s.toggle_host_switcher(TRIGGER_KEY))
}

/// Labeled row trigger used in the phone drawer and offline screen header.
pub fn row_trigger(s: &State, t: &'static Tokens, anchor_key: &'static str) -> El {
    let c = &t.colors;
    let local = s.host_switcher.is_desktop && s.host_switcher.active_host_id == LOCAL_HOST_ID;
    let active_label = s.active_host_label();
    let open = s.overlays.is_open(KEY) && s.host_switcher.anchor == anchor_key;
    row()
        .key(anchor_key)
        .role("button")
        .label(format!("Switch host: {active_label}"))
        .expanded(open)
        .w_full()
        .min_h(40.0)
        .px(12.0)
        .py(6.0)
        .gap(8.0)
        .items_center()
        .justify_between()
        .radius(8.0)
        .fill(if open { c.foreground.alpha(0.06) } else { Color::TRANSPARENT })
        .hover(c.foreground.alpha(0.06))
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(8.0)
                .items_center()
                .child(icon(host_icon(local), 16.0).color(c.muted_foreground).a11y_hidden())
                .child(
                    text(active_label)
                        .font(sans(14.0, 500.0, 20.0))
                        .color(c.foreground)
                        .single_line()
                        .truncate()
                        .min_w(0.0)
                        .grow(1.0),
                ),
        )
        .child(icon(glyph("ChevronDown"), 14.0).color(c.muted_foreground).a11y_hidden())
        .on_press(move |s: &mut State| s.toggle_host_switcher(anchor_key))
}

/// Mounts the host switcher popover and the remove-host confirmation dialog on `layer`.
pub fn build(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    if s.overlays.is_open(KEY) {
        build_popover(s, t, phone, layer);
    }
    if s.overlays.is_open(REMOVE_CONFIRM)
        && let Some(target) = &s.host_switcher.pending_remove
    {
        let message = format!(
            "Remove \"{}\" from this device? This deletes its saved record, cached chats, and device credential on this device only. Other hosts are not affected.",
            target.display_name
        );
        let mut dialog = ConfirmDialog::new(REMOVE_CONFIRM, "Remove host", message)
            .confirm_label("Remove")
            .cancel_label("Cancel")
            .variant(ConfirmVariant::Danger)
            .loading(s.host_switcher.removing)
            .open(true)
            .on_confirm(|s: &mut State| s.confirm_remove_host())
            .on_cancel(|s: &mut State| s.cancel_remove_host());
        if let Some(err) = &s.host_switcher.remove_error {
            let c = &t.colors;
            dialog = dialog.extra(
                row()
                    .key("host-remove-error")
                    .role("alert")
                    .w_full()
                    .px(10.0)
                    .py(8.0)
                    .radius(6.0)
                    .fill(c.destructive.alpha(0.1))
                    .border(1.0, c.destructive.alpha(0.3))
                    .child(
                        text(err.clone())
                            .font(sans(12.0, 400.0, 16.0))
                            .color(c.destructive)
                            .wrap(),
                    ),
            );
        }
        dialog.build(t, layer);
    }
}

fn build_popover(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    let c = &t.colors;
    let now_ms = s.host_switcher_now_ms();
    let (visible, archived) = s.host_switcher_display_hosts();
    let active_id = s.host_switcher.active_host_id.as_str();
    let active_host = s.active_display_host();
    let active_label = s.active_host_label();

    let header = row()
        .key("host-switcher-header")
        .w_full()
        .px(6.0)
        .pt(2.0)
        .items_center()
        .justify_between()
        .gap(8.0)
        .child(
            text(copy("picker.title"))
                .font(sans(12.0, 500.0, 16.0))
                .color(c.muted_foreground)
                .role("heading"),
        )
        .child(
            text(active_label)
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .single_line()
                .truncate(),
        );

    let visible_list = col()
        .key("host-switcher-list")
        .role("list")
        .label("Saved hosts")
        .w_full()
        .gap(2.0)
        .children(visible.iter().map(|host| host_row(s, t, phone, host, active_id, now_ms)));

    let mut scroll_content = col().w_full().gap(8.0).child(visible_list);

    if let Some(active) = active_host.as_ref()
        && !active.is_local
        && s.active_host_offline_readable()
    {
        let chats = s.offline_chats.list_host(&active.id);
        let reconnecting = s.offline_host_reconnecting();
        scroll_content = scroll_content.child(
            col()
                .w_full()
                .pt(8.0)
                .border_sides([1.0, 0.0, 0.0, 0.0], c.border)
                .child(offline_chats_section(
                    s,
                    t,
                    &active.id,
                    &active.display_name,
                    &chats,
                    reconnecting,
                    s.host_switcher.blocked_route_reason.as_deref(),
                    Some(active.archived),
                    now_ms,
                )),
        );
    }

    if !archived.is_empty() {
        scroll_content = scroll_content.child(
            col()
                .w_full()
                .gap(4.0)
                .pt(8.0)
                .border_sides([1.0, 0.0, 0.0, 0.0], c.border)
                .child(
                    text("Archived (local only)")
                        .font(sans(12.0, 500.0, 16.0))
                        .color(c.muted_foreground)
                        .px(6.0),
                )
                .child(
                    col()
                        .key("host-switcher-archived")
                        .role("list")
                        .label("Archived hosts")
                        .w_full()
                        .gap(2.0)
                        .children(archived.iter().map(|host| host_row(s, t, phone, host, active_id, now_ms))),
                ),
        );
    }

    let mut body = col().w_full().gap(8.0).child(header);

    // React renders the host-action failure above the list as a bordered
    // destructive box (`role="alert"` in `HostSwitcher.tsx`).
    if let Some(err) = &s.host_switcher.action_error {
        body = body.child(
            row()
                .key("host-action-error")
                .role("alert")
                .w_full()
                .px(8.0)
                .py(6.0)
                .radius(6.0)
                .fill(c.destructive.alpha(0.1))
                .border(1.0, c.destructive.alpha(0.3))
                .child(
                    text(err.clone())
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.destructive)
                        .wrap(),
                ),
        );
    }

    let body = body
        .child(
            col()
                .key("host-switcher-scroll")
                .w_full()
                .max_h(360.0)
                .scroll(rune::ScrollSpec { stick_bottom: false })
                .child(scroll_content),
        )
        .child(add_host_section(s, t, phone));

    let width = if phone { 304.0 } else { 320.0 };
    let anchor_key = s.host_switcher.anchor.as_str();
    let panel = col()
        .key("host-switcher-content")
        .role("dialog")
        .label(copy("picker.title"))
        .w(width)
        .padding(9.0)
        .radius(8.0)
        .fill(c.popover)
        .border(1.0, c.border)
        .focus_return(anchor_key)
        .child(body);
    let panel = shadows(panel, &t.shadows.elevation_md).modal_surface(true, |s: &mut State| s.close(KEY));
    if anchor_key == DRAWER_TRIGGER_KEY || anchor_key == OFFLINE_TRIGGER_KEY {
        at_anchor(anchor_key, Placement::BottomStart, 6.0, panel, layer);
    } else {
        // Match React's `side="left" align="end"` so the tool-strip popover grows upward inside the window.
        layer.push(panel.anchored(anchor_key, Side::Left, Align::End, 6.0).anchored_round());
    }
}

fn host_row(
    s: &State,
    t: &'static Tokens,
    phone: bool,
    host: &DisplayHost,
    active_id: &str,
    now_ms: u64,
) -> El {
    let c = &t.colors;
    let is_active = host.id == active_id;

    if s.host_switcher.renaming_id.as_deref() == Some(host.id.as_str()) {
        return rename_row(s, t, &host.display_name);
    }

    let status_text = host.status.status_label(host.last_seen_at, now_ms);
    let select_id = host.id.clone();
    let mut name_row = row().w_full().items_center().gap(6.0).child(
        text(host.display_name.clone())
            .font(sans(12.0, 500.0, 16.0))
            .color(c.foreground)
            .single_line()
            .truncate()
            .min_w(0.0),
    );
    // One name with its tag (spec section 5.1); the picked row stays neutral, with no tick.
    if let Some(tag) = host.tag {
        let words = match tag {
            HostTag::ThisComputer => copy("thisComputer.tag"),
            HostTag::ThisWindow => copy("picker.thisWindow"),
        };
        name_row = name_row.child(crate::settings_remote_access_view::tag(t, format!("host-tag-{}", host.id), words));
    }
    if host.e2ee_only {
        name_row = name_row.child(
            icon(glyph("Lock"), 10.0).key(format!("host-lock-{}", host.id)).color(c.muted_foreground).label(copy("computers.lock")),
        );
    }

    let status_line = row()
        .w_full()
        .mt(2.0)
        .items_center()
        .gap(6.0)
        .children(crate::settings_remote_access_view::lamp(t, host.status.lamp()))
        .child(
            text(status_text)
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .single_line()
                .truncate()
                .min_w(0.0),
        );

    let select_button = row()
        .key(format!("host-select-{}", host.id))
        .role("button")
        .label(host.display_name.clone())
        .focus_selected(is_active)
        .grow(1.0)
        .min_w(0.0)
        .min_h(if phone { 44.0 } else { 0.0 })
        .px(4.0)
        .py(4.0)
        .gap(8.0)
        .items_center()
        .radius(6.0)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(icon(host_icon(host.is_local), 14.0).color(c.muted_foreground).a11y_hidden())
        .child(col().grow(1.0).min_w(0.0).child(name_row).child(status_line))
        .on_press(move |s: &mut State| s.switch_host(&select_id));

    let mut item = row()
        .key(format!("host-row-{}", host.id))
        .role("listitem")
        .w_full()
        .px(6.0)
        .py(4.0)
        .gap(4.0)
        .items_center()
        .radius(8.0)
        .fill(if is_active { c.foreground.alpha(0.1) } else { Color::TRANSPARENT })
        .hover(if is_active { c.foreground.alpha(0.1) } else { c.foreground.alpha(0.06) })
        .child(select_button);

    if !host.is_local {
        let rename_id = host.id.clone();
        let archive_id = host.id.clone();
        let remove_id = host.id.clone();
        let archive_icon = if host.archived { glyph("ArchiveRestore") } else { glyph("Archive") };
        let archive_label = if host.archived {
            format!("Unarchive {}", host.display_name)
        } else {
            format!("Archive {}", host.display_name)
        };
        let actions = row()
            .gap(2.0)
            .items_center()
            .child(
                row_icon_button(t, glyph("Edit"), &format!("Rename {}", host.display_name), false)
                    .key(format!("host-rename-{}", host.id))
                    .on_press(move |s: &mut State| s.start_rename_host(&rename_id)),
            )
            .child(
                row_icon_button(t, archive_icon, &archive_label, false)
                    .key(format!("host-archive-{}", host.id))
                    .on_press(move |s: &mut State| s.toggle_archive_host(&archive_id)),
            )
            .child(
                row_icon_button(t, glyph("Trash2"), &format!("Remove {}", host.display_name), true)
                    .key(format!("host-remove-{}", host.id))
                    .on_press(move |s: &mut State| s.request_remove_host(&remove_id)),
            );
        item = item.child(actions);
    }

    item
}

fn row_icon_button(t: &Tokens, glyph: &'static rune::Icon, label: &str, danger: bool) -> El {
    let c = &t.colors;
    let hover_bg = if danger { c.destructive.alpha(0.1) } else { c.foreground.alpha(0.06) };
    let hover_ink = if danger { c.destructive } else { c.foreground };
    row()
        .role("button")
        .label(label.to_owned())
        .size(24.0, 24.0)
        .center()
        .radius(6.0)
        .hover(hover_bg)
        .hover_group()
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(icon(glyph, 12.0).color(c.muted_foreground).group_color(hover_ink).a11y_hidden())
}

fn rename_row(s: &State, t: &Tokens, current_name: &str) -> El {
    let c = &t.colors;
    let input = text_input(&s.host_switcher.rename_input, sans(12.0, 400.0, 16.0))
        .single_line()
        .key("host-rename-input")
        .label("Host name")
        .color(c.foreground)
        .w_full()
        .h(32.0)
        .px(8.0)
        .py(6.0)
        .radius(6.0)
        .fill(c.background)
        .border(1.0, c.input)
        .focus_ring(1.0, 0.0, c.focus_ring)
        .autofocus()
        .on_submit(|s: &mut State, _tx: &mut Tx| s.save_rename_host())
        .on_input_key(|s: &mut State, key: &KeyEvent, _tx: &mut Tx| {
            if key.key == Key::Escape {
                s.cancel_rename_host();
                return true;
            }
            false
        })
        .on_edit(|s: &mut State| &mut s.host_switcher.rename_input);

    let mut form = col()
        .key("host-rename-form")
        .role("listitem")
        .label(format!("Rename {current_name}"))
        .w_full()
        .padding(8.0)
        .gap(6.0)
        .radius(8.0)
        .fill(c.foreground.alpha(0.06))
        .child(input);

    if let Some(err) = &s.host_switcher.rename_error {
        form = form.child(
            text(err.clone())
                .role("alert")
                .font(sans(12.0, 400.0, 16.0))
                .color(c.destructive)
                .wrap(),
        );
    }

    form.child(
        row()
            .w_full()
            .justify_end()
            .gap(6.0)
            .child(
                Button::new("Cancel")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Xs)
                    .build(t)
                    .key("host-rename-cancel")
                    .on_press(|s: &mut State| s.cancel_rename_host()),
            )
            .child(
                Button::new("Save")
                    .variant(ButtonVariant::Default)
                    .size(ButtonSize::Xs)
                    .build(t)
                    .key("host-rename-save")
                    .on_press(|s: &mut State| s.save_rename_host()),
            ),
    )
}

fn add_host_section(s: &State, t: &Tokens, phone: bool) -> El {
    let c = &t.colors;
    let trigger = row()
        .key("host-add-button")
        .role("button")
        .label("Add host")
        .w_full()
        .h(if phone { 44.0 } else { 32.0 })
        .px(8.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .hover(c.foreground.alpha(0.06))
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(icon(glyph("Plus"), 14.0).color(c.muted_foreground).a11y_hidden())
        .child(text("Add host").font(sans(12.0, 500.0, 16.0)).color(c.foreground))
        .on_press(|s: &mut State| s.toggle_add_host());

    let mut section = col()
        .w_full()
        .pt(6.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], c.border)
        .child(trigger);

    if s.host_switcher.add_open {
        let input = text_input(&s.host_switcher.connect_input, sans(12.0, 400.0, 16.0))
            .single_line()
            .key("host-connect-input")
            .label("Host pairing link or address")
            .placeholder("https://host.example.com/#pair=…".to_owned(), c.muted_foreground)
            .color(c.foreground)
            .w_full()
            .h(32.0)
            .px(8.0)
            .py(6.0)
            .radius(6.0)
            .fill(c.background)
            .border(1.0, c.input)
            .focus_ring(1.0, 0.0, c.focus_ring)
            .autofocus()
            .on_submit(|s: &mut State, _tx: &mut Tx| s.submit_add_host())
            .on_edit(|s: &mut State| &mut s.host_switcher.connect_input);

        let mut form = col()
            .key("host-add-form")
            .w_full()
            .mt(8.0)
            .px(4.0)
            .gap(8.0)
            .child(
                text("Paste a pairing link or server address from another Troupe host.")
                    .font(sans(12.0, 400.0, 16.0))
                    .color(c.muted_foreground)
                    .wrap(),
            )
            .child(input);

        if let Some(err) = &s.host_switcher.connect_error {
            form = form.child(
                text(err.clone())
                    .role("alert")
                    .font(sans(12.0, 400.0, 16.0))
                    .color(c.destructive)
                    .wrap(),
            );
        }

        let leading = if !s.host_switcher.is_desktop {
            Button::new("Server QR & settings")
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .build(t)
                .key("host-connect-qr")
                .on_press(|s: &mut State| {
                    s.close(KEY);
                    s.open_settings(Some(crate::settings_remote_access::PAGE));
                })
        } else {
            el()
        };

        form = form.child(
            row()
                .w_full()
                .items_center()
                .justify_between()
                .gap(8.0)
                .child(leading)
                .child(
                    Button::new("Connect")
                        .variant(ButtonVariant::Default)
                        .size(ButtonSize::Xs)
                        .build(t)
                        .key("host-connect-submit")
                        .on_press(|s: &mut State| s.submit_add_host()),
                ),
        );
        section = section.child(form);
    }

    // The way to this computer's Remote access page (spec section 6).
    section.child(
        row()
            .key("host-remote-access-settings")
            .role("button")
            .label(copy("popover.settings"))
            .w_full()
            .h(if phone { 44.0 } else { 32.0 })
            .px(8.0)
            .gap(8.0)
            .items_center()
            .radius(8.0)
            .hover(c.foreground.alpha(0.06))
            .focusable(true)
            .focus_ring(2.0, 0.0, c.focus_ring)
            .child(icon(glyph("Settings"), 14.0).color(c.muted_foreground).a11y_hidden())
            .child(text(copy("popover.settings")).font(sans(12.0, 500.0, 16.0)).color(c.foreground))
            .on_press(|s: &mut State| {
                s.close(KEY);
                s.open_settings(Some(crate::settings_remote_access::PAGE));
            }),
    )
}
