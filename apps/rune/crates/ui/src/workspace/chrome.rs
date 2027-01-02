//! `TabChrome` and its context menu: the tab's raised-keycap chrome, inline terminal
//! rename, and the shared menu every kind opens on a secondary press.

use crate::overlay::FieldMenu as _;
use std::rc::Rc;

use model::workspace::{CrewTab, Leaf, Tab};
use rune::{Beat, Drag, Easing, El, Icon, Key, KeyEvent, Phase, Sequence, Transition, Tx, el, icon, row, text, text_input};
use theme::icons as i;

use super::dnd::{DropTarget, Side};
use super::view::{ChatTabStatus, Ctx, tab_key};
use crate::editor::EditorSlot;
use super::{Request, TabDrag};
use crate::overlay::{Menu, MenuItem};
use crate::paint::shadows;
use crate::type_::TEXT_XS_MEDIUM;

/// How far a pressed tab moves before it drags.
use super::past_slop;

/// `animate-alive-in` (`index.css`): the live edge fades in once over 150 ms on
/// `cubic-bezier(0.23, 1, 0.32, 1)` and holds; `motion-reduce:animate-none` shows it whole.
/// A finite sequence on the render clock plays whatever caused the commit (a turn starting is
/// server data, which skips entrance transitions) and asks for no frames once it lands.
static ALIVE_IN: [Beat; 2] = [
    Beat::new(0.0).opacity(0.0),
    Beat::new(0.15).opacity(1.0).easing(Easing::cubic(0.23, 1.0, 0.32, 1.0)),
];

/// The tab close button's hit square: the whole 24 px close slot, its 11 px X centred in it.
pub(super) const CLOSE_HIT: f32 = 24.0;

pub(super) fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// A tab's icon and label, as each kind's `*TabInline` draws them before its data loads.
pub(super) fn identity<S>(ctx: &Ctx<'_, S>, tab: &Tab) -> (&'static Icon, String) {
    tab_identity(tab, (ctx.title)(tab), ctx.dark)
}

/// [`identity`] for a view outside the panes. `title` is the app's own name for the tab.
pub fn tab_identity(tab: &Tab, title: Option<String>, dark: bool) -> (&'static Icon, String) {
    match tab {
        Tab::Editor { file_path, .. } => {
            let name = file_name(file_path);
            (i::file(name, dark), name.to_owned())
        }
        Tab::Terminal { terminal_id, .. } => (&i::TERMINAL, title.unwrap_or_else(|| terminal_id.clone())),
        Tab::Browser { .. } => (&i::GLOBE, title.unwrap_or_else(|| "New Tab".to_owned())),
        Tab::Git { .. } => (&i::GIT_BRANCH, "Git Changes".to_owned()),
        Tab::GitHistory { .. } => (&i::HISTORY, "Git History".to_owned()),
        Tab::AgentChat { .. } => (&i::CIRCLE_DOT, title.unwrap_or_else(|| "New chat".to_owned())),
        Tab::GithubItem { number, title, .. } => (
            &i::GITHUB,
            if title.is_empty() {
                format!("#{number}")
            } else {
                format!("#{number} {title}")
            },
        ),
        Tab::Diff { path, staged, .. } => {
            let name = file_name(path);
            (
                &i::FILE_DIFF,
                if *staged {
                    format!("{name} (staged)")
                } else {
                    name.to_owned()
                },
            )
        }
        Tab::CommitDiff { path, commit, .. } => (
            &i::FILE_DIFF,
            format!("{} @ {}", file_name(path), &commit[..commit.len().min(7)]),
        ),
        Tab::Canvas { doc_path, .. } => (&i::CANVAS, file_name(doc_path).to_owned()),
        Tab::Automations { .. } => (&i::CALENDAR_CLOCK, "Automations".to_owned()),
        Tab::CrewGroup { .. } => (&i::USERS, title.unwrap_or_else(|| "Group".to_owned())),
        Tab::CrewPage { page, .. } => match page {
            CrewTab::Home => (&i::USERS, "Crew".to_owned()),
            CrewTab::Activity => (&i::HISTORY, "Activity".to_owned()),
            CrewTab::Hire => (&i::USER_PLUS, "Hire someone".to_owned()),
            CrewTab::About { .. } => (&i::USER, title.unwrap_or_else(|| "About".to_owned())),
        },
    }
}

/// `KIND_PLURAL_LABELS`: the kind-scoped bulk-close items' plural labels.
fn plural(tab: &Tab) -> &'static str {
    match tab {
        Tab::Terminal { .. } => "terminals",
        Tab::Editor { .. } => "editors",
        Tab::Browser { .. } => "browser tabs",
        Tab::Git { .. } => "Git tabs",
        Tab::GitHistory { .. } => "Git history tabs",
        Tab::GithubItem { .. } => "GitHub tabs",
        Tab::Diff { .. } => "diff tabs",
        Tab::CommitDiff { .. } => "commit diff tabs",
        Tab::AgentChat { .. } => "agent chats",
        Tab::Canvas { .. } => "canvas tabs",
        Tab::Automations { .. } => "automations tabs",
        Tab::CrewGroup { .. } => "groups",
        Tab::CrewPage { .. } => "Crew tabs",
    }
}

/// A conversation: its tab says whether somebody works or waits in it.
fn talks(tab: &Tab) -> bool {
    matches!(tab, Tab::AgentChat { .. } | Tab::CrewGroup { .. })
}

fn same_kind(a: &Tab, b: &Tab) -> bool {
    plural(a) == plural(b)
}

/// The tab-bar close guards: a terminal close in flight, an editor saving or reloading,
/// and the terminal's own inline rename (`closeDisabled`).
fn close_blocked<S>(ctx: &Ctx<'_, S>, tab: &Tab) -> bool {
    match tab {
        Tab::Terminal { terminal_id, .. } => {
            (ctx.terminal_closing)(terminal_id)
                || ctx.ws.rename.as_ref().is_some_and(|rename| rename.terminal == *terminal_id)
        }
        Tab::Editor { file_path, .. } => (ctx.editor_busy)(file_path),
        _ => false,
    }
}

/// `TabChrome`: a 32 pt tab, the active one a raised keycap; the close slot shows the
/// dirty dot until hovered, and the close button on hover or while active.
/// `CountBadge` at `h-4 min-w-[14px] text-3xs`.
fn tab_badge<S>(ctx: &Ctx<'_, S>, tab: &Tab) -> Option<El> {
    let count = (ctx.badge)(tab);
    (count > 0).then(|| {
        crate::CountBadge::new(count as u64)
            .text_size(crate::type_::MICRO)
            .build(ctx.t)
            .key(format!("tab-badge-{}", tab.id()))
            .h(16.0)
            .min_w(14.0)
    })
}

/// The single trailing status slot of a chat's tab (`AgentChatTabInline`) and of a Crew group's. A live turn
/// spins, a pending request is the warning CircleDot, and an unread turn end is the primary
/// dot; their priority is Needs you, then Working, then New activity.
fn chat_status<S>(ctx: &Ctx<'_, S>, tab: &Tab) -> Option<El> {
    if !talks(tab) {
        return None;
    }
    let status = (ctx.chat_tab)(tab).status;
    let label = status.label()?;
    let c = &ctx.t.colors;
    let glyph = match status {
        ChatTabStatus::NeedsYou => icon(&i::CIRCLE_DOT, 12.0).color(c.warning).a11y_hidden(),
        ChatTabStatus::Working => crate::Spinner::new().size(12.0).decorative().build(c.muted_foreground, ctx.still).key(format!("tab-spinner-{}", tab.id())),
        ChatTabStatus::NewActivity => el().size(8.0, 8.0).radius(4.0).fill(c.primary_fill).a11y_hidden(),
        ChatTabStatus::Idle => return None,
    };
    Some(
        row().key(format!("tab-status-{}", tab.id()))
            .role("img")
            .label(label)
            .help(label)
            .center()
            .child(glyph),
    )
}

/// A chat tab's persistent live region (`role="status"`), announcing status changes on a
/// background tab without focus. It sits beside the tab list, not inside the tab: a `tab` is
/// one leaf control whose name already says the status, so a child there is pruned from the
/// accessibility tree. It paints nothing, so it needs no opacity (zero opacity also prunes it).
pub(super) fn chat_status_live<S>(ctx: &Ctx<'_, S>, tab: &Tab) -> Option<El> {
    if !talks(tab) {
        return None;
    }
    let status = (ctx.chat_tab)(tab).status;
    Some(
        el().key(format!("tab-status-live-{}", tab.id()))
            .role("status")
            .label(status.label().unwrap_or_default())
            .size(1.0, 1.0)
            .pin(None, None, Some(0.0), Some(0.0)),
    )
}

/// The fill of the open tab. Dark themes give it the open chat row's, a quieter step than the
/// shared keycap.
pub fn open_tab_fill(t: &theme::Tokens) -> rune::Color {
    if t.dark { t.colors.rail_keycap_fill } else { t.colors.keycap_fill }
}

pub(super) fn tab_chrome<S: 'static>(ctx: &Ctx<'_, S>, leaf: &Leaf, tab: &Tab, layer: &mut Vec<El>) -> El {
    let t = ctx.t;
    let c = &t.colors;
    let ws = ctx.ws;
    let active = leaf.active_tab_id.as_deref() == Some(tab.id());
    let (glyph, label) = identity(ctx, tab);
    let supplied_glyph = (ctx.glyph)(tab);
    let chat = (ctx.chat_tab)(tab);
    let status_label = chat.status.label();
    let dirty = match tab {
        Tab::Editor { file_path, .. } => ws.files.get(file_path).is_some_and(|f| f.needs_attention()),
        _ => false,
    };
    let close_guarded = close_blocked(ctx, tab);
    // The open tab is in the open Rail row's ink, on the same fill.
    let ink = if active {
        crate::shell::row_ink(t, true)
    } else {
        c.muted_foreground
    };
    let drag = ws.drag.as_ref();
    let dragging = drag.is_some_and(|d| d.moving && d.tab == tab.id());
    let indicator = drag.and_then(|d| match &d.target {
        Some(DropTarget::Bar {
            pane,
            at: Some((over, side)),
        }) if d.moving && *pane == leaf.id && d.source == leaf.id && over == tab.id() && d.tab != tab.id() => {
            Some(*side)
        }
        _ => None,
    });

    let lens = ctx.lens;
    let tab_id = tab.id().to_owned();
    let slot = match tab {
        Tab::Editor { file_path, .. } => (ctx.editor_slot)(file_path),
        _ => EditorSlot::Idle,
    };
    let file_name = match tab {
        Tab::Editor { file_path, .. } => file_path.rsplit(['/', '\\']).next().unwrap_or(file_path),
        _ => "",
    };
    // `EditorTab`: Saving / Reloading replace the mark, and saved is a check that still closes.
    let close_label = match slot {
        EditorSlot::Saving => "Saving file".to_owned(),
        EditorSlot::Reloading => "Reloading file".to_owned(),
        EditorSlot::Saved => format!("Close {file_name}"),
        EditorSlot::Idle => "Close tab".to_owned(),
    };
    let mut close_slot = row().w(CLOSE_HIT).h(32.0).center();
    if dirty {
        close_slot = close_slot.child(
            el().key(format!("tab-dirty-{}", tab.id()))
                .size(8.0, 8.0)
                .radius(4.0)
                .fill(c.foreground.alpha(0.7))
                .pin(Some(8.0), Some(12.0), None, None)
                .group_opacity(1.0, 0.0)
                .a11y_hidden(),
        );
    }
    let close_ink = match slot {
        EditorSlot::Saving | EditorSlot::Reloading => crate::Spinner::new()
            .size(12.0)
            .decorative()
            .build(c.muted_foreground, ctx.still)
            .key(format!("tab-busy-{}", tab.id())),
        EditorSlot::Saved => icon(&i::CHECK, 12.0).color(c.success).key(format!("tab-saved-{}", tab.id())),
        EditorSlot::Idle => icon(&i::X, 11.0).color(c.muted_foreground).group_color(c.foreground).a11y_hidden(),
    };
    let close_id = tab_id.clone();
    let close_pane = leaf.id.clone();
    let close = row()
        .key(format!("tab-close-{}", tab.id()))
        .role("button")
        .label(close_label.clone())
        .help(close_label)
        // The whole 24 px slot is the target; its own wash answers hover and press.
        .size(CLOSE_HIT, CLOSE_HIT)
        .radius(6.0)
        .center()
        .hover(c.secondary)
        // `secondary` is opaque, so the press stacks a translucent wash to read as held.
        .press(c.foreground.alpha(crate::base::button::GHOST_PRESS))
        .focusable(active && !close_guarded)
        .disabled(close_guarded)
        .group_opacity(if matches!(slot, EditorSlot::Saved) || (active && !dirty) { 1.0 } else { 0.0 }, 1.0)
        .child(close_ink)
        .on_press(move |s: &mut S| {
            if close_guarded {
                return;
            }
            let ws = lens(s);
            ws.focus_pane(&close_pane);
            ws.close_in_pane(&close_pane, &close_id);
        });
    close_slot = close_slot.child(close);

    let renaming = match tab {
        Tab::Terminal { terminal_id, .. } => ws.rename.as_ref().filter(|rename| rename.terminal == *terminal_id),
        _ => None,
    };
    let label_view = if let Some(rename) = renaming {
        let key = format!("tab-rename-{}", tab.id());
        text_input(&rename.edit, TEXT_XS_MEDIUM)
            .single_line()
            .align_y(rune::Align::Center)
            .key(key)
            .label("Terminal name")
            .color(ink)
            .min_w(0.0)
            .grow(1.0)
            .h(16.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
            .on_edit_menu(move |s: &mut S| {
                let ws = lens(s);
                if let Some(rename) = &mut ws.rename { &mut rename.edit } else { &mut ws.spare_rename }
            })
            .on_submit(move |s: &mut S, _: &mut Tx| lens(s).end_rename(true))
            .on_input_key(move |s: &mut S, key: &KeyEvent, _: &mut Tx| {
                if matches!(key.key, Key::Escape) {
                    lens(s).end_rename(false);
                    return true;
                }
                false
            })
    } else {
        text(label.clone())
            .font(TEXT_XS_MEDIUM)
            .color(if active && chat.closed { c.foreground } else { ink })
            .group_color(if active && chat.closed { c.foreground } else if active { ink } else { c.foreground })
            .single_line()
            .truncate()
            .min_w(0.0)
            .opacity(if matches!(tab, Tab::AgentChat { .. }) && chat.closed { 0.6 } else { 1.0 })
    };

    let mut chrome = row()
        .key(tab_key(tab.id()))
        .role("tab")
        .label(status_label.map_or_else(|| label.clone(), |status| format!("{label}, {status}")))
        .checked(active)
        .h(32.0)
        .min_w(100.0)
        .max_w(200.0)
        .pl(10.0)
        .pr(6.0)
        .radius(8.0)
        .items_center()
        .hover_group()
        .focusable(active)
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .items_center()
                .gap(8.0)
                // A fixed box: a long title fades, it never squeezes the icon. The face of a
                // teammate is larger than an icon and keeps its size.
                .child(row().key(format!("tab-glyph-{}", tab.id())).min_w(14.0).min_h(14.0).shrink_by(0.0).center().child(
                    supplied_glyph.unwrap_or_else(|| icon(glyph, 14.0).color(ink).group_color(if active { ink } else { c.foreground }).a11y_hidden()),
                ))
                .child(label_view)
                .children(chat_status(ctx, tab))
                .children(tab_badge(ctx, tab))
                .children(super::browser_mark::marks(ctx, tab)),
        )
        .child(close_slot);
    // A hovered tab takes the 3% wash in a dark theme: `secondary` would come too close to the
    // open one.
    let hover_fill = if t.dark { c.row_hover } else { c.secondary };
    chrome = if active {
        shadows(chrome.fill(open_tab_fill(t)), &t.shadows.keycap_shadow)
    } else {
        chrome.hover(hover_fill).press(c.foreground.alpha(crate::base::button::GHOST_PRESS))
    };
    if talks(tab) && chat.busy {
        let edge = el().key(format!("tab-live-{}", tab.id()))
            .h(2.0)
            .radius(1.0)
            .linear_gradient(std::f32::consts::FRAC_PI_2, [(0.0, c.primary), (1.0, c.primary.alpha(0.0))])
            .pin(Some(4.0), None, Some(4.0), Some(0.0))
            .a11y_hidden()
            // React mounts and unmounts the edge with `alive`; its only motion is `alive-in`.
            .transition(Transition::none());
        chrome = chrome.child(if ctx.still { edge } else { edge.sequence(Sequence::new(&ALIVE_IN)) });
    }
    if dragging {
        chrome = chrome.opacity(0.5).scale(0.98);
    }
    if let Some(side) = indicator {
        let line = el()
            .w(2.0)
            .radius(1.0)
            .fill(c.primary_fill)
            .a11y_hidden();
        chrome = chrome.child(match side {
            Side::Before => line.pin(Some(0.0), Some(4.0), None, Some(4.0)),
            Side::After => line.pin(None, Some(4.0), Some(0.0), Some(4.0)),
        });
    }
    let (select_pane, select_tab) = (leaf.id.clone(), tab_id.clone());
    chrome = chrome.on_press(move |s: &mut S| {
        let ws = lens(s);
        ws.end_rename(true);
        ws.select(&select_pane, &select_tab);
    });
    // `handleTabAuxClick`: a middle click closes the tab through the close button's path.
    let (middle_pane, middle_tab) = (leaf.id.clone(), tab_id.clone());
    chrome = chrome.on_middle_press(move |s: &mut S, _: &mut Tx| {
        if close_guarded {
            return;
        }
        let ws = lens(s);
        ws.focus_pane(&middle_pane);
        ws.close_in_pane(&middle_pane, &middle_tab);
    });
    let (menu_pane, menu_tab) = (leaf.id.clone(), tab.id().to_owned());
    chrome = chrome.on_secondary_press(move |s: &mut S, at, _: &mut Tx| {
        lens(s).open_tab_menu(&menu_pane, &menu_tab, at);
    });
    let pane_id = leaf.id.clone();
    let geometry = Rc::clone(&ctx.geometry);
    let chrome = chrome.on_drag(move |s: &mut S, d: &mut Drag, _: &mut Tx| {
        let ws = lens(s);
        let point = d.window_point();
        match d.phase {
            Phase::Down => {
                // `PaneContent`'s mousedown: any press in a pane makes it the active one.
                ws.focus_pane(&pane_id);
                ws.drag = Some(TabDrag {
                    tab: tab_id.clone(),
                    source: pane_id.clone(),
                    point,
                    moving: false,
                    target: None,
                });
            }
            Phase::Move => {
                let fullscreen = ws.tree().fullscreen_pane_id.clone();
                if let Some(drag) = ws.drag.as_mut() {
                    drag.point = point;
                    drag.moving |= past_slop(d.dx, d.dy);
                    if drag.moving {
                        drag.target = geometry.target(point, fullscreen.as_deref());
                    }
                }
            }
            Phase::Up => {
                let Some(drag) = ws.drag.take() else {
                    return;
                };
                if d.cancelled() {
                    return;
                }
                if let Some(target) = drag.target.as_ref().filter(|_| drag.moving) {
                    ws.drop_tab(&drag.tab, &drag.source, target);
                }
            }
        }
    });
    tab_context_menu(ctx, leaf, tab, chrome, layer)
}

/// `TabContextMenu`: every kind has Close, kind-scoped Close Other/Close All, pane-scoped
/// Close other tabs/Close all tabs, plus Rename/Kill on terminals, Copy Path on editors and
/// Reload this chat and Open in new window on agent chats. Items carry no shortcut labels.
fn tab_context_menu<S: 'static>(ctx: &Ctx<'_, S>, leaf: &Leaf, tab: &Tab, chrome: El, layer: &mut Vec<El>) -> El {
    let lens = ctx.lens;
    let at = ctx.ws.tab_menu.as_ref().filter(|menu| menu.tab == tab.id() && menu.pane == leaf.id).map(|menu| menu.at);
    let key = format!("tab-menu-{}", tab.id());
    let mut menu = Menu::new(key.clone()).min_width(224.0).at(at);
    let blocked = close_blocked(ctx, tab);

    if let Tab::Terminal { terminal_id, .. } = tab {
        let terminal = terminal_id.clone();
        let current = (ctx.title)(tab).unwrap_or_else(|| terminal_id.clone());
        let field = format!("tab-rename-{}", tab.id());
        menu = menu.item(MenuItem::new("Rename").icon(&i::EDIT).on_select_tx(move |s: &mut S, tx: &mut Tx| {
            let ws = lens(s);
            ws.tab_menu = None;
            ws.start_rename(&terminal, &current);
            tx.focus_when_shown(field.clone(), false);
        }));
    }
    if let Tab::AgentChat { session_id, .. } = tab {
        let reason = (ctx.reload_blocked)(session_id);
        let session = session_id.clone();
        let mut item = MenuItem::new("Reload this chat").icon(&i::REFRESH_CW).disabled(reason.is_some()).on_select(move |s: &mut S| {
            let ws = lens(s);
            ws.tab_menu = None;
            ws.requests.push(Request::ReloadChat { session_id: session.clone() });
        });
        if let Some(reason) = reason {
            item = item.help(reason);
        }
        menu = menu.item(item);
        if (ctx.can_fork)(session_id) {
            let session = session_id.clone();
            menu = menu.item(MenuItem::new(crate::chat::fork::FORK_CHAT).icon(&i::GIT_BRANCH).on_select(move |s: &mut S| {
                let ws = lens(s);
                ws.tab_menu = None;
                ws.requests.push(Request::ForkChat { session_id: session.clone() });
            }));
        }
        // Another window asks the host for the chat, which doesn't know a failed launch.
        if ctx.pop_out && !model::acp::launch_failed::is_launch_placeholder(session_id) {
            let session = session_id.clone();
            menu = menu.item(MenuItem::new("Open in new window").icon(&i::POP_OUT).on_select(move |s: &mut S| {
                let ws = lens(s);
                ws.tab_menu = None;
                ws.requests.push(Request::PopOutChat { session_id: session.clone() });
            }));
        }
    }

    let close_tab = tab.id().to_owned();
    let close_pane = leaf.id.clone();
    menu = menu.item(MenuItem::new("Close").icon(&i::X).disabled(blocked).on_select(move |s: &mut S| {
        let ws = lens(s);
        ws.tab_menu = None;
        ws.focus_pane(&close_pane);
        ws.close_in_pane(&close_pane, &close_tab);
    }));

    let closable: Vec<Tab> = leaf.tabs.iter().filter(|candidate| !close_blocked(ctx, candidate)).cloned().collect();
    let self_count = usize::from(closable.iter().any(|candidate| candidate.id() == tab.id()));
    let same: Vec<String> = closable.iter().filter(|candidate| same_kind(candidate, tab)).map(|candidate| candidate.id().to_owned()).collect();
    let others_same: Vec<String> = same.iter().filter(|id| id.as_str() != tab.id()).cloned().collect();
    let all_ids: Vec<String> = closable.iter().map(|candidate| candidate.id().to_owned()).collect();
    let other_ids: Vec<String> = all_ids.iter().filter(|id| id.as_str() != tab.id()).cloned().collect();
    let plural = plural(tab);

    let targets = others_same.clone();
    let bulk_pane = leaf.id.clone();
    menu = menu.item(
        MenuItem::new(format!("Close other {plural}"))
            .icon(&i::COPY_X)
            .disabled(others_same.is_empty())
            .on_select(move |s: &mut S| lens(s).close_many_in_pane(&bulk_pane, targets.clone())),
    );
    let targets = same.clone();
    let bulk_pane = leaf.id.clone();
    menu = menu.item(
        MenuItem::new(format!("Close all {plural}"))
            .icon(&i::XCIRCLE)
            .on_select(move |s: &mut S| lens(s).close_many_in_pane(&bulk_pane, targets.clone())),
    );
    menu = menu.separator();
    let targets = other_ids.clone();
    let bulk_pane = leaf.id.clone();
    menu = menu.item(
        MenuItem::new("Close other tabs")
            .icon(&i::COPY_X)
            .disabled(all_ids.len().saturating_sub(self_count) == 0)
            .on_select(move |s: &mut S| lens(s).close_many_in_pane(&bulk_pane, targets.clone())),
    );
    let targets = all_ids.clone();
    let bulk_pane = leaf.id.clone();
    menu = menu.item(
        MenuItem::new("Close all tabs")
            .icon(&i::XCIRCLE)
            .on_select(move |s: &mut S| lens(s).close_many_in_pane(&bulk_pane, targets.clone())),
    );

    let mut extras = false;
    if let Tab::Editor { file_path, .. } = tab {
        extras = true;
        let path = file_path.clone();
        menu = menu.separator().item(MenuItem::new("Copy path").icon(&i::COPY).on_select_tx(move |s: &mut S, tx: &mut Tx| {
            lens(s).tab_menu = None;
            tx.copy(path.clone());
        }));
    }
    if let Tab::Terminal { terminal_id, .. } = tab {
        if !extras {
            menu = menu.separator();
        }
        let terminal = terminal_id.clone();
        let closing = (ctx.terminal_closing)(terminal_id);
        menu = menu.item(
            MenuItem::new("Kill process…")
                .icon(&i::SKULL)
                .destructive()
                .disabled(closing)
                .on_select(move |s: &mut S| {
                    let ws = lens(s);
                    ws.tab_menu = None;
                    ws.requests.push(Request::KillTerminal { terminal_id: terminal.clone() });
                }),
        );
    }

    let menu_tab = tab.id().to_owned();
    menu
        .on_close(move |s: &mut S| {
            let ws = lens(s);
            if ws.tab_menu.as_ref().is_some_and(|menu| menu.tab == menu_tab) {
                ws.tab_menu = None;
            }
        })
        .build(ctx.t, layer, chrome)
}

