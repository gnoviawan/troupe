//! Chat lists and chat rows of the rail (`RailChatGroup`, `RailShowMore`, `RailChatItem`).

use model::chats::Chat;
use rune::{El, PointerPress, Tx, icon, row, text};
use theme::Tokens;
use ui::type_::TEXT_XS;

use crate::rail::Paint;
use crate::rail_arrange::ListRow;
use crate::rail_live::RailIndex;
use crate::{State, rail_menus};

use super::{CHAT_LIMIT, glyph, renaming};

/// `isRailChatRowShown`: a row shows when the list is opened past its first rows, it is one of
/// the first [`CHAT_LIMIT`], or it is the open chat.
pub(crate) fn row_shown(index: usize, pinned: Option<usize>, all: bool) -> bool {
    all || index < CHAT_LIMIT || Some(index) == pinned
}

/// The open chat's row in `rows`, which stays drawn past the limit.
pub(crate) fn open_row(s: &State, rows: &[ListRow<'_>]) -> Option<usize> {
    let open = s.rail_open_chat()?;
    rows.iter().position(|r| matches!(r, ListRow::Chat(c) if c.shows(&open)))
}

/// How many chats "Show N more" names: those past the limit, less the open chat it already
/// shows (`RailShowMore`).
pub(crate) fn hidden_count(total: usize, pinned: Option<usize>) -> usize {
    let pinned_past = usize::from(pinned.is_some_and(|i| i >= CHAT_LIMIT));
    total.saturating_sub(CHAT_LIMIT + pinned_past)
}

/// One chat list (`RailChatGroup`): its shown rows, then "Show N more" / "Show less" when
/// some chats do not fit. `key` names the list in `shown_all`; `nested` lists sit under a
/// project row; `peek` draws the collapsed rail's chat peek, whose keys start `rail-peek-`.
/// `quick` is the Quick chats list: its Show more stays on this device. A project's list keeps
/// it in the shared layout, whatever the project's id (`quick-chats` included).
#[allow(clippy::too_many_arguments)]
pub(crate) fn chat_list(
    ix: &RailIndex,
    t: &'static Tokens,
    key: &str,
    rows: Vec<ListRow<'_>>,
    nested: bool,
    peek: bool,
    quick: bool,
    show_all: bool,
) -> Vec<El> {
    let s = ix.s;
    let pinned = open_row(s, &rows);
    // The peek's list keeps its own "Show more", which goes with the peek (no `expandedKey`).
    // A project's list keeps it in the shared sidebar layout; Quick chats keep it on this device.
    // `show_all`: the filter lists every match, with no Show more.
    let all = show_all
        || if peek {
        s.rail.peek.shown_all() || s.rail.drag.peek_shows_all()
    } else if quick {
        s.rail.shown_all.contains(key)
    } else {
        s.chats_shown_all(key)
    };
    let hidden = hidden_count(rows.len(), pinned);
    let mut out: Vec<El> = rows
        .iter()
        .enumerate()
        // A chat or folder row being renamed stays, past the limit too (React's `keepShown`).
        .filter(|(i, row)| {
            row_shown(*i, pinned, all)
                || match row {
                    ListRow::Chat(chat) => renaming(s, &Paint::Chat(chat.session_id.clone())).is_some(),
                    ListRow::Folder { id, .. } => renaming(s, &Paint::Folder((*id).to_owned())).is_some(),
                }
        })
        .map(|(i, row)| match *row {
            ListRow::Chat(chat) => chat_row(ix, t, chat, Some(i) == pinned, peek),
            ListRow::Folder { id, name, count, collapsed } => folder_row(s, t, key, id, name, count, collapsed, peek, show_all),
        })
        .collect();
    if (hidden > 0 || all) && !show_all {
        out.push(show_more(t, key, hidden, all, nested, peek, quick));
    }
    out
}

/// The start padding of a row under its project in the rail, whose list is itself indented past the
/// guide line (`project_row.rs`): the 14 px icon sits 8 px into the row, the title at 31.
const NESTED_PL: f32 = 8.0;

/// `RailShowMore`: a 30 px row whose muted words sit on the title column.
fn show_more(t: &'static Tokens, key: &str, hidden: usize, all: bool, nested: bool, peek: bool, quick: bool) -> El {
    let c = &t.colors;
    let list = key.to_owned();
    let words = if all { "Show less".to_owned() } else { format!("Show {hidden} more") };
    row()
        .key(format!("rail-{}show-more-{key}", if peek { "peek-" } else { "" }))
        .role("button")
        .label(words.clone())
        .expanded(all)
        .w_full()
        .h(30.0)
        .pl(match (nested, peek) {
            (true, false) => NESTED_PL + 23.0,
            (true, true) => 13.0,
            _ => 36.0,
        })
        .items_center()
        .radius(8.0)
        .hover(c.row_hover)
        .press(c.foreground.alpha(0.06))
        .hover_group()
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(
            text(words)
                .font(TEXT_XS)
                .color(c.muted_foreground)
                .group_color(c.foreground)
                .single_line(),
        )
        .on_press(move |s: &mut State| {
            if peek {
                s.rail.peek.toggle_shown_all();
            } else if !quick {
                s.toggle_chats_shown_all(&list);
            } else if !s.rail.shown_all.remove(&list) {
                s.rail.shown_all.insert(list.clone());
            }
        })
}

/// How far before the title box's end a row's title is gone while the pop-out and "…" show
/// (`fade-before-chat-row-actions`). The pop-out starts 54 px from the row's right edge, and the
/// box ends at least 33 px from it (12 px padding, a 12 px trail, a 9 px gap).
const CHAT_ACTIONS_CLEAR: f32 = 26.0;
/// The fade's length before [`CHAT_ACTIONS_CLEAR`].
const CHAT_ACTIONS_FADE: f32 = 20.0;
/// The pin mark and its gap, which end a pinned row's title box that much sooner.
const PIN_SLOT: f32 = 19.0;

/// `RailChatTitle`. `fade-end` (`menus.md`): a long title fades over its last 24 px instead of
/// ending in "…", so two similar titles stay readable. `actions`: hover actions reach over the
/// title box's end (`Some`, with whether they show at rest). The title then crossfades by the
/// row's hover to a copy, drawn only, that fades out before them.
fn chat_title(t: &Tokens, label: &str, open: bool, actions: Option<bool>, pinned: bool) -> El {
    let words = || {
        text(label.to_owned())
            .font(TEXT_XS)
            .color(ui::shell::row_ink(t, open))
            .group_color(ui::shell::row_ink(t, true))
            .single_line()
    };
    let title = words().key("rail-chat-title").truncate_fade_width(2.0).min_w(0.0).grow(1.0);
    let Some(shown) = actions else { return title };
    let (rest, faded) = if shown { (0.0, 1.0) } else { (1.0, 0.0) };
    row()
        .key("rail-chat-title-box")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .items_center()
        .child(title.group_opacity(rest, 0.0))
        .child(
            row()
                .key("rail-chat-title-faded")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .items_center()
                .a11y_hidden()
                .group_opacity(faded, 1.0)
                .child(
                    row()
                        .key("rail-chat-title-clip")
                        .grow(1.0)
                        .min_w(0.0)
                        .h_full()
                        .mr(if pinned { CHAT_ACTIONS_CLEAR - PIN_SLOT } else { CHAT_ACTIONS_CLEAR })
                        .items_center()
                        .clip_fade_x_edges(0.0, CHAT_ACTIONS_FADE)
                        .child(words().min_w(0.0).grow(1.0)),
                ),
        )
}

/// A chat row (`RailProjectChatRow`): the agent glyph (or a multi-agent stack) on the label
/// column, the title, and the live trail (`ChatRowTrail`: running spinner, needs-you or
/// finished dot, else the age); hovered or focused, a "More actions" button takes the trail's
/// place. The tooltip and accessible name say the live state.
///
/// The pointer's hover is drawn, not stored (`hover_group`), as React's `group-hover/rail-chat`
/// is CSS: moving over the rail commits nothing, so the whole view is not built again for it.
/// Keyboard focus, an open menu, and in the peek the pointer on the chat's rail icon show the
/// actions from state.
fn chat_row(ix: &RailIndex, t: &'static Tokens, chat: &Chat, open: bool, peek: bool) -> El {
    let s = ix.s;
    let c = &t.colors;
    if let Some(r) = renaming(s, &Paint::Chat(chat.session_id.clone())) {
        return crate::rail_forms::chat_rename_field(t, &r.edit, chat.label());
    }
    let shown = (peek && s.rail.hovered_chat.as_deref() == Some(chat.session_id.as_str()))
        || s.rail.focused_chat.as_deref() == Some(chat.session_id.as_str())
        || s.rail.chat.as_deref() == Some(&chat.session_id);
    let (rest, trail_rest) = if shown { (1.0, 0.0) } else { (0.0, 1.0) };
    // The menu acts on this row as the list rendered it (folded or not).
    let (hover_id, focus_id, open_id, menu_row, more_row) = (chat.session_id.clone(), chat.session_id.clone(), chat.session_id.clone(), chat.clone(), chat.clone());
    // F2 renames the focused row (`isRenameKey`), for chats the menu offers Rename on.
    let rename_id = (rail_menus::can_rename(chat) && !s.chat_archived(&chat.session_id))
        .then(|| (chat.session_id.clone(), chat.label().to_owned()));
    // The peek offers no pin or move, as React's (`arrange` absent).
    let move_project = if peek { None } else { chat.project().map(str::to_owned) };
    let move_id = chat.session_id.clone();
    let row_key = format!("rail-{}chat-{}", if peek { "peek-" } else { "" }, chat.session_id);
    if move_project.is_some() {
        s.rail.rows.drew(row_key.clone());
    }
    let pinned = !peek
        && chat.project().is_some()
        // The pin sits under the id the entry is kept under (an agent switch keys the row by the
        // new session), as the ordering and the menu read it.
        && s.session
            .sidebar
            .shown()
            .and_then(|l| l.chats.get(crate::rail_arrange::layout_chat_id(l, chat)))
            .is_some_and(|e| e.pin_key.is_some());
    let menu_open = s.overlays.is_open(crate::rail::CHAT_MENU)
        && s.rail.chat.as_deref() == Some(&chat.session_id);
    // The "More actions" button is always there for keyboards and screen readers; it shows,
    // in place of the age, while the row is hovered or its menu is open.
    let more = row()
        .key(if menu_open && s.rail.at.is_none() {
            "chat-menu-trigger"
        } else {
            "more"
        })
        .role("button")
        .label(format!("More actions for {}", chat.label()))
        .size(20.0, 20.0)
        .center()
        .radius(4.0)
        .hover(c.row_hover)
        .press(c.foreground.alpha(0.06))
        // Reachable by Tab like React's `<button>`; the row keeps its actions shown while it
        // or they have focus (`on_focus_within_change`). Only the glyph hides: Tab skips a
        // control whose own opacity is 0, as React's `opacity-0` button is not skipped.
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(icon(glyph("MoreHorizontal"), 14.0).color(c.muted_foreground))
        .on_press(move |s: &mut State| s.open_chat_dropdown(&more_row, peek));
    let facts = crate::rail_live_view::chat_facts_in(ix, chat);
    // The stack's cutouts take the row's surface: the keycap, the hover wash, or the rail.
    // An open chat's cutouts take its keycap (`CUTOUT_CLASS`). The peek sits on the popover
    // (`RAIL_HOVER_PANEL_GROUND_CLASS`), so its ground and flattened wash are popover-based.
    let surface = |hovered: bool| match (peek, open, hovered) {
        (false, true, _) => c.rail_keycap_fill,
        (true, true, _) => c.keycap_fill,
        (false, false, true) => c.rail_row_hover_solid,
        (false, false, false) => c.rail_ground,
        (true, false, true) => peek_row_hover_solid(t),
        (true, false, false) => c.popover,
    };
    // The trail keeps its place and goes invisible (`RailChatTrailSlot`), and the actions sit
    // over its right end (`RailChatRowMore`, `right-3`). The same elements in both states keep
    // the focused "More actions" button's path, so focus stays on it. They draw no backdrop
    // (a solid wash read as a dark patch on the glass rail): the title fades out before them.
    // The fade sits on this container, under the row's group: a control with its own `hover`
    // is a hover group itself, so a glyph inside one would follow that control, not the row.
    // `group_opacity` leaves the controls' own opacity alone, so Tab still reaches them.
    let mut hover_actions =
        row().key("rail-chat-hover-actions").gap(4.0).items_center().pin(None, Some(-2.0), Some(0.0), None).group_opacity(rest, 1.0);
    let popout = crate::thread_window::popout_button(t, &chat.session_id, chat.label());
    let over_title = popout.is_some();
    hover_actions = hover_actions.children(popout);
    let trailing = row()
        .key("rail-chat-actions")
        .gap(4.0)
        .items_center()
        .child(ui::shell::rail_chat_trail(t, facts.state, &facts.age, open).key("rail-chat-trail").group_opacity(trail_rest, 0.0))
        .child(hover_actions.child(more));
    // The open chat sits on the keycap (`RailChatRow` `open`): the Rail keycap on the Rail,
    // the plain one in the peek. A row that shows its actions with no pointer on it (keyboard
    // focus, its open menu, the peek's row whose rail icon is hovered) takes the hover fill too.
    let (keycap_fill, keycap_shadow) =
        if peek { (c.keycap_fill, &t.shadows.keycap_shadow) } else { (c.rail_keycap_fill, &t.shadows.rail_keycap_shadow) };
    let e = row()
        .fill(if open {
            keycap_fill
        } else if shown {
            c.row_hover
        } else {
            rune::Color::TRANSPARENT
        })
        .key(row_key.clone())
        .role("button")
        .label(pinned_label(crate::rail_live_view::chat_label(chat, &facts), chat.label(), pinned))
        .w_full()
        .h(30.0)
        // Under its project the list is indented past the guide line. Elsewhere (Quick chats, the
        // peek) the 14 px icon is centred on the project rows' 16 px icon column (x 12 in the
        // list), and the title on their title's x 36.
        .pl(if !peek && chat.project().is_some() { NESTED_PL } else { 13.0 })
        .pr(12.0)
        .gap(9.0)
        .items_center()
        .radius(8.0)
        .hover(if open { keycap_fill } else { c.row_hover })
        // Focusable, so Shift+F10 and the Menu key open its menu.
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .hover_group()
        .child(crate::rail_live_view::chat_icon_in(ix, t, chat, ui::shell::Cutout { rest: surface(shown), hovered: Some(surface(true)) }, 14.0, false))
        .child(chat_title(t, chat.label(), open, over_title.then_some(shown), pinned))
        .children(pinned.then(|| {
            let pin = icon(glyph("Pin"), 10.0).key("rail-chat-pinned").color(c.muted_foreground).a11y_hidden();
            // The pop-out shows in the pin's place.
            if over_title { pin.group_opacity(trail_rest, 0.0) } else { pin }
        }))
        .child(trailing);
    // The peek links its rows to the collapsed rail's icons through the stored hover.
    let e = if peek {
        e.on_hover_change(move |s: &mut State, on: bool, _tx: &mut Tx| {
            if on {
                s.rail.hovered_chat = Some(hover_id.clone());
            } else if s.rail.hovered_chat.as_deref() == Some(&hover_id) {
                s.rail.hovered_chat = None;
            }
        })
    } else {
        e
    };
    let e = e
        // React's row is `group/rail-chat` + `focus-within`: its "More actions" and pop-out
        // show while the row or one of them has keyboard focus, not only under the pointer.
        .on_focus_within_change(move |s: &mut State, within: bool, _tx: &mut Tx| {
            if within {
                s.rail.focused_chat = Some(focus_id.clone());
            } else if s.rail.focused_chat.as_deref() == Some(&focus_id) {
                s.rail.focused_chat = None;
            }
        })
        .on_key(move |s: &mut State, key: &rune::KeyEvent, tx: &mut Tx| {
            // The rail's rows (not the peek's): Up and Down move between them, Left goes to the
            // project, P pins or unpins and E archives (`rail_keys`).
            if let Some(project) = move_project.as_deref()
                && crate::rail_keys::chat_row_key(s, key, &row_key, project, &move_id, tx)
            {
                return true;
            }
            // Alt+Up / Alt+Down moves a project chat one row (`chatMoveKey`).
            if let (Some(step), Some(project)) = (crate::rail_arrange::move_key(key), move_project.as_deref()) {
                if s.chat_arrange(project, &move_id).is_some() {
                    s.move_chat(project, &move_id, step);
                    return true;
                }
            }
            let Some((id, shown)) = rename_id.as_ref() else { return false };
            if key.key != rune::Key::Function(2) || key.mods != rune::Mods::default() {
                return false;
            }
            s.start_chat_rename(id, shown, tx);
            true
        })
        .on_press(move |s: &mut State| {
            s.open_chat(&open_id);
            // A chat opened from the peek closes it.
            if peek {
                s.rail.peek.close();
            }
        })
        .on_secondary_press(move |s: &mut State, at: PointerPress, _tx: &mut Tx| {
            s.open_chat_menu(&menu_row, at, peek)
        });
    let e = if open { ui::paint::shadows(e, keycap_shadow) } else { e };
    // A rail row (not the peek's) takes a chat of its list dropped on it: it keeps its rect for
    // the drop, and shows the insertion line on the half the dragged chat is over.
    let e = match chat.project().filter(|_| !peek).map(str::to_owned) {
        Some(project) => {
            let drop_edge = s.rail.drag.drop.as_ref().filter(|d| d.target == chat.session_id).map(|d| d.edge);
            let e = match drop_edge {
                Some(crate::rail_arrange::DropEdge::Before) => e.border_sides([2.0, 0.0, 0.0, 0.0], c.primary),
                Some(crate::rail_arrange::DropEdge::After) => e.border_sides([0.0, 0.0, 2.0, 0.0], c.primary),
                None => e,
            };
            let row_id = chat.session_id.clone();
            s.rail.drag.chat_drawn(&row_id);
            e.on_layout_tx(move |s: &mut State, rect, tx| crate::rail_drag::watch_chat_row(s, &row_id, &project, rect, tx))
        }
        None => e,
    };
    let e = crate::rail_drag::draggable(s, chat, peek, e);
    crate::rail_live_view::with_tooltip(e, chat, &facts)
}

/// `RailChatFolderRow`: a folder in a project's chat list, under the Pinned block. Chevron,
/// folder glyph, name and how many chats it holds; a press folds or unfolds its chats. The
/// rail's row (not the peek's) opens Rename and Delete folder from "More actions" or a
/// secondary press, renames on F2, and files a chat of the project dropped on it. `forced`:
/// the filter holds it open, so a press folds nothing (and saves no fold to find later).
#[allow(clippy::too_many_arguments)]
fn folder_row(
    s: &State,
    t: &'static Tokens,
    project: &str,
    id: &str,
    name: &str,
    count: usize,
    collapsed: bool,
    peek: bool,
    forced: bool,
) -> El {
    let c = &t.colors;
    if !peek && let Some(r) = renaming(s, &Paint::Folder(id.to_owned())) {
        return crate::rail_forms::folder_rename_field(t, &r.edit, name);
    }
    let chats = if count == 1 { "chat" } else { "chats" };
    let drop_into = !peek
        && s.rail
            .drag
            .drop
            .as_ref()
            .is_some_and(|d| d.into_folder && d.target == id);
    let (toggle, menu_id, more_id, key_id) =
        (id.to_owned(), id.to_owned(), id.to_owned(), id.to_owned());
    let mut e = row()
        .key(format!(
            "rail-{}chat-folder-{id}",
            if peek { "peek-" } else { "" }
        ))
        .role("button")
        .label(format!("{name}, folder, {count} {chats}"))
        .expanded(!collapsed)
        .w_full()
        .h(30.0)
        // The 12 px chevron is centred on the chats' 14 px icon.
        .pl(if peek { 14.0 } else { NESTED_PL + 1.0 })
        .pr(12.0)
        .gap(6.0)
        .items_center()
        .radius(8.0)
        .hover(c.row_hover)
        .press(c.foreground.alpha(0.06))
        .hover_group()
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(
            icon(glyph("ChevronRight"), 12.0)
                .color(c.muted_foreground)
                .icon_rotation(if collapsed {
                    0.0
                } else {
                    std::f32::consts::FRAC_PI_2
                })
                .a11y_hidden(),
        )
        .child(
            icon(glyph("Folder"), 14.0)
                .color(c.muted_foreground)
                .a11y_hidden(),
        )
        .child(
            text(name.to_owned())
                .font(TEXT_XS)
                .color(c.muted_foreground)
                .group_color(c.foreground)
                .single_line()
                .truncate_fade_width(2.0)
                .min_w(0.0)
                .grow(1.0),
        )
        .on_press(move |s: &mut State| {
            if !forced {
                s.set_chat_folder_collapsed(&toggle, !collapsed);
            }
        });
    if drop_into {
        e = e.border(2.0, c.primary);
    }
    let count = text(count.to_string())
        .key("rail-chat-folder-count")
        .font(TEXT_XS)
        .color(c.muted_foreground)
        .single_line()
        .a11y_hidden();
    if peek {
        return e.child(count);
    }
    s.rail.drag.folder_drawn(id);
    // The open dropdown anchors to this button (`{menu}-trigger`), as a chat row's does.
    let menu_open =
        s.overlays.is_open(crate::rail::CHAT_FOLDER_MENU) && s.rail.folder.as_deref() == Some(id);
    let more = row()
        .key(if menu_open && s.rail.at.is_none() {
            "chat-folder-menu-trigger"
        } else {
            "more"
        })
        .role("button")
        .label(format!("More actions for folder {name}"))
        .size(20.0, 20.0)
        .center()
        .radius(4.0)
        .hover(c.row_hover)
        .press(c.foreground.alpha(0.06))
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(icon(glyph("MoreHorizontal"), 14.0).color(c.muted_foreground))
        .on_press(move |s: &mut State| s.open_folder_menu(&more_id, None));
    // The count gives way to "More actions" under the pointer (`group-hover:invisible`), as
    // a chat row's trail does; the button stays reachable by Tab.
    let trailing = row()
        .key("rail-chat-folder-actions")
        .items_center()
        .child(count.group_opacity(1.0, 0.0))
        .child(
            row()
                .items_center()
                .pin(None, Some(-2.0), Some(0.0), None)
                .group_opacity(0.0, 1.0)
                .child(more),
        );
    let (row_project, row_id) = (project.to_owned(), id.to_owned());
    let row_key = format!("rail-chat-folder-{id}");
    s.rail.rows.drew(row_key.clone());
    e.child(trailing)
        .on_key(move |s: &mut State, key: &rune::KeyEvent, tx: &mut Tx| {
            match crate::rail_keys::row_key(key) {
                Some(step @ (crate::rail_keys::RowKey::Up | crate::rail_keys::RowKey::Down)) => {
                    return crate::rail_keys::step(s, &row_key, step == crate::rail_keys::RowKey::Up, tx);
                }
                // Held open by the filter, a fold would show only once the filter clears.
                Some(crate::rail_keys::RowKey::Fold) if !collapsed && !forced => {
                    s.set_chat_folder_collapsed(&key_id, true);
                    return true;
                }
                Some(crate::rail_keys::RowKey::Unfold) if collapsed && !forced => {
                    s.set_chat_folder_collapsed(&key_id, false);
                    return true;
                }
                _ => {}
            }
            if key.key != rune::Key::Function(2) || key.mods != rune::Mods::default() {
                return false;
            }
            s.start_rename(Paint::Folder(key_id.clone()), tx);
            true
        })
        .on_secondary_press(move |s: &mut State, at: PointerPress, _tx: &mut Tx| {
            s.open_folder_menu(&menu_id, Some(at))
        })
        .on_layout_tx(move |s: &mut State, rect, tx| {
            crate::rail_drag::watch_folder_row(s, &row_id, &row_project, rect, tx)
        })
}

/// The peek's `--rail-row-hover-solid` (`RAIL_HOVER_PANEL_GROUND_CLASS`): the row wash flattened
/// on the popover, mixed in OKLab like CSS `color-mix(in oklab, …)`.
fn peek_row_hover_solid(t: &Tokens) -> rune::Color {
    let (base, ink) = (t.colors.popover.to_oklab(), t.colors.foreground.to_oklab());
    let k = t.numbers.row_hover_strength;
    rune::Color::from_oklab(std::array::from_fn(|i| base[i] + (ink[i] - base[i]) * k))
}

/// The row's accessible name with "pinned" after the title, as React's `aria-label` reads.
fn pinned_label(label: String, title: &str, pinned: bool) -> String {
    match label.strip_prefix(title) {
        Some(rest) if pinned => format!("{title}, pinned{rest}"),
        _ => label,
    }
}

/// `RailArchivedShelf`: under a project's chat list, "Archived (N)" opens the project's archived
/// chats, dimmed, newest archive first. Shut by default; its fold is shared (`archived:<id>`).
pub(crate) fn archived_shelf(ix: &RailIndex, t: &'static Tokens, project_id: &str, archived: &[&Chat]) -> Option<El> {
    if archived.is_empty() {
        return None;
    }
    let s = ix.s;
    let c = &t.colors;
    let open = s.archived_shelf_open(project_id);
    let id = project_id.to_owned();
    let words = format!("Archived ({})", archived.len());
    let toggle = row()
        .key(format!("rail-archived-toggle-{project_id}"))
        .role("button")
        .label(words.clone())
        .expanded(open)
        .w_full()
        .h(30.0)
        .pl(NESTED_PL + 1.0)
        .gap(6.0)
        .items_center()
        .radius(8.0)
        .hover(c.row_hover)
        .press(c.foreground.alpha(0.06))
        .hover_group()
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(
            icon(glyph("ChevronRight"), 12.0)
                .color(c.muted_foreground)
                .icon_rotation(if open { std::f32::consts::FRAC_PI_2 } else { 0.0 })
                .a11y_hidden(),
        )
        .child(text(words).font(TEXT_XS).color(c.muted_foreground).group_color(c.foreground).single_line())
        .on_press(move |s: &mut State| s.toggle_archived_shelf(&id));
    let mut shelf = rune::col().key(format!("rail-archived-{project_id}")).w_full().gap(1.0).child(toggle);
    if open {
        let on_screen = ix.s.rail_open_chat();
        shelf = shelf.child(
            rune::col()
                .key(format!("rail-archived-list-{project_id}"))
                .role("list")
                .label("Archived chats")
                .w_full()
                .gap(1.0)
                .opacity(0.7)
                .children(archived.iter().map(|chat| chat_row(ix, t, chat, on_screen.as_deref().is_some_and(|id| chat.shows(id)), false))),
        );
    }
    Some(shelf)
}
