//! Drawing the workspace: `PaneRenderer` (splits and their handles), `PaneContent` (a leaf:
//! its tab bar over its content), `WorkspaceTabBar` with `TabChrome`, `NewTabMenu`, the
//! `DropZoneOverlay` and the unsaved-changes dialog from `WorkspaceCloseDialogs`.

use std::collections::BTreeSet;
use std::rc::Rc;

use model::workspace::{Direction, Leaf, PaneNode, Split, Tab};
use rune::{Cursor, Cx, Drag, El, Phase, Transition, Tx, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::chrome;
use super::dnd::{DropTarget, Geometry, zone_rect};
use super::{NewTab, Request, Shells, Sizing, Workspace};
use crate::overlay::{ConfirmDialog, ConfirmVariant, Menu, MenuItem};
use crate::shell::TOP_ROW;
use crate::type_::TEXT_SM;

/// `minSize` of every panel, in percent.
const MIN_SHARE: f64 = 10.0;

/// What a chat tab's trailing status slot shows (`useAgentChatStatusSignals`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChatTabStatus {
    #[default]
    Idle,
    NeedsYou,
    Working,
    NewActivity,
}

impl ChatTabStatus {
    /// The status text the tab's accessible name appends.
    #[must_use]
    pub fn label(self) -> Option<&'static str> {
        match self {
            ChatTabStatus::Idle => None,
            ChatTabStatus::NeedsYou => Some("Needs you"),
            ChatTabStatus::Working => Some("Working"),
            ChatTabStatus::NewActivity => Some("New activity"),
        }
    }
}

/// The chat-specific chrome state the app supplies for a tab.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChatTab {
    pub status: ChatTabStatus,
    /// A turn is open (`turnBusy`): draws the moving live edge whatever the status slot shows,
    /// so a busy chat that needs you keeps its edge under the Needs you dot.
    pub busy: bool,
    /// A cleanly stopped or otherwise closed chat dims its label (`opacity-60`).
    pub closed: bool,
}

/// What the app puts in the workspace.
pub struct Slots<'a> {
    /// At the start of the top-left pane's tab bar (the rail's expand toggle).
    pub leading: Vec<El>,
    /// What a pane with no tab shows (the launcher greeting).
    pub empty: &'a dyn Fn() -> El,
    /// The launcher the overlay shows over a pane with tabs (New chat, the shortcut).
    pub launcher: &'a dyn Fn() -> El,
    /// What the `+` menu offers.
    pub new_tab: NewTab,
    /// The body of a tab the app draws itself (a chat), or None for the placeholder.
    pub tab: &'a dyn Fn(&Tab) -> Option<El>,
    /// The label of a tab the app names itself (a chat's title), or None for the default.
    pub title: &'a dyn Fn(&Tab) -> Option<String>,
    /// The count pill after a tab's label (the Git tab's changed files), when above zero.
    pub badge: &'a dyn Fn(&Tab) -> usize,
    /// A dynamic glyph for a tab (an agent logo), or None for its kind's bundled icon.
    pub glyph: &'a dyn Fn(&Tab) -> Option<El>,
    /// A chat tab's status slot, closed dimming and spoken status.
    pub chat_tab: &'a dyn Fn(&Tab) -> ChatTab,
    /// A browser tab's Agent and Annotating marks and its Stop.
    pub browser_tab: &'a dyn Fn(&Tab) -> super::BrowserTab,
    /// An editor path is saving or reloading: its Close items are disabled and it is left
    /// out of bulk-close targets (`busyEditorPathSet`).
    pub editor_busy: &'a dyn Fn(&str) -> bool,
    /// The editor tab's close slot: Saving, Reloading, the saved check, or the close mark.
    pub editor_slot: &'a dyn Fn(&str) -> crate::editor::EditorSlot,
    /// A terminal close is already in flight (`closingTerminalIds`).
    pub terminal_closing: &'a dyn Fn(&str) -> bool,
    /// Why a chat's Reload this chat is unavailable, or None when enabled.
    pub reload_blocked: &'a dyn Fn(&str) -> Option<String>,
    /// Whether a chat's menu offers Fork this chat.
    pub can_fork: &'a dyn Fn(&str) -> bool,
    /// The app can open a chat in a window of its own.
    pub pop_out: bool,
    pub dark: bool,
    /// What the window's caption buttons take from its right edge, for the top-right pane's
    /// tab bar to end clear of (`crate::shell::controls_inset`); 0 for none.
    pub caption: f32,
}

type Lens<S> = fn(&mut S) -> &mut Workspace;

pub(super) struct Ctx<'a, S> {
    pub(super) ws: &'a Workspace,
    pub(super) lens: Lens<S>,
    pub(super) t: &'static Tokens,
    pub(super) geometry: Rc<Geometry>,
    pub(super) dark: bool,
    pub(super) tab: &'a dyn Fn(&Tab) -> Option<El>,
    pub(super) title: &'a dyn Fn(&Tab) -> Option<String>,
    pub(super) badge: &'a dyn Fn(&Tab) -> usize,
    pub(super) glyph: &'a dyn Fn(&Tab) -> Option<El>,
    pub(super) chat_tab: &'a dyn Fn(&Tab) -> ChatTab,
    pub(super) browser_tab: &'a dyn Fn(&Tab) -> super::BrowserTab,
    pub(super) still: bool,
    pub(super) editor_busy: &'a dyn Fn(&str) -> bool,
    pub(super) editor_slot: &'a dyn Fn(&str) -> crate::editor::EditorSlot,
    pub(super) terminal_closing: &'a dyn Fn(&str) -> bool,
    pub(super) reload_blocked: &'a dyn Fn(&str) -> Option<String>,
    pub(super) can_fork: &'a dyn Fn(&str) -> bool,
    pub(super) pop_out: bool,
    pub(super) launcher: &'a dyn Fn() -> El,
    pub(super) new_tab: NewTab,
    pub(super) caption: f32,
    /// The pane whose tab bar ends at the workspace's top-right corner.
    pub(super) top_right: Option<&'a str>,
}

fn content_key(pane: &str) -> String {
    format!("pane-content-{pane}")
}

fn bar_key(pane: &str) -> String {
    format!("tab-bar-{pane}")
}

pub(super) fn tab_key(tab: &str) -> String {
    format!("tab-{tab}")
}

fn split_key(split: &str) -> String {
    format!("split-{split}")
}

/// The rects of the last layout, for a drag to test: a tab's, or a rail chat's (the app reads
/// it each frame; a workspace not drawn last frame has no rects).
pub fn drop_geometry<S>(ws: &Workspace, cx: &Cx<S>) -> Geometry {
    let mut g = Geometry::default();
    for leaf in model::workspace::leaves(ws.root()) {
        if let Some(rect) = cx.layout(&content_key(&leaf.id)) {
            g.contents.push((leaf.id.clone(), rect));
        }
        if let Some(rect) = cx.layout(&bar_key(&leaf.id)) {
            g.bars.push((leaf.id.clone(), rect));
        }
        for tab in &leaf.tabs {
            if let Some(rect) = cx.layout(&tab_key(tab.id())) {
                g.tabs.push((leaf.id.clone(), tab.id().to_owned(), rect));
            }
        }
    }
    g
}

/// The workspace for an app state `S` whose [`Workspace`] `lens` reaches. Menus and dialogs
/// go into `layer`.
pub fn view<S: 'static>(
    ws: &Workspace,
    lens: Lens<S>,
    t: &'static Tokens,
    cx: &Cx<S>,
    slots: Slots<'_>,
    layer: &mut Vec<El>,
) -> El {
    let tree = &ws.store.tree;
    let fullscreen = tree
        .fullscreen_pane_id
        .as_deref()
        .and_then(|id| model::workspace::find_leaf(&tree.root, id));
    let ctx = Ctx {
        ws,
        lens,
        t,
        geometry: Rc::new(drop_geometry(ws, cx)),
        dark: slots.dark,
        tab: slots.tab,
        title: slots.title,
        badge: slots.badge,
        glyph: slots.glyph,
        chat_tab: slots.chat_tab,
        browser_tab: slots.browser_tab,
        still: cx.is_reduced_motion(),
        editor_busy: slots.editor_busy,
        editor_slot: slots.editor_slot,
        terminal_closing: slots.terminal_closing,
        reload_blocked: slots.reload_blocked,
        can_fork: slots.can_fork,
        pop_out: slots.pop_out,
        launcher: slots.launcher,
        new_tab: slots.new_tab,
        caption: slots.caption,
        top_right: fullscreen.map_or_else(|| top_right(&tree.root), |leaf| Some(leaf.id.as_str())),
    };
    let mut leading = Some(slots.leading);
    let body = match fullscreen {
        Some(leaf) => pane(&ctx, leaf, &mut leading, slots.empty, layer, cx),
        None => node(&ctx, &tree.root, &mut leading, slots.empty, layer, cx),
    };
    unsaved_dialog(&ctx, layer);
    bulk_close_dialog(&ctx, layer);
    // A tab switch, a closed tab, a project switch (another project's panes) and the fullscreen
    // toggle swap what the panes show. Rune's default presence fade would cross-fade the old and new bodies
    // on every switch (a 100+ times a day action), so the commit that swaps them lands at once;
    // every later commit keeps the motion inside a body.
    let root = col().key("workspace").w_full().h_full().min_w(0.0).min_h(0.0);
    let root = if swapped("workspace", shown(tree, fullscreen)) { root.instant_changes() } else { root };
    root.child(body.transition(Transition::none()))
}

thread_local! {
    /// What each swap slot showed on its last build, and the commit it last changed in: see
    /// [`swapped`].
    static SHOWN: std::cell::RefCell<std::collections::HashMap<&'static str, (String, u64)>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// Each shown pane's id, active tab and tabs, and the fullscreen pane: what a switch or a closed
/// tab changes. The tabs are in id order, so a tab dragged to a new place still slides there.
fn shown(tree: &model::workspace::ProjectWorkspace, fullscreen: Option<&Leaf>) -> String {
    fn leaf_into(leaf: &Leaf, out: &mut String) {
        out.push_str(&leaf.id);
        out.push('=');
        out.push_str(leaf.active_tab_id.as_deref().unwrap_or_default());
        let mut tabs: Vec<&str> = leaf.tabs.iter().map(Tab::id).collect();
        tabs.sort_unstable();
        for tab in tabs {
            out.push(',');
            out.push_str(tab);
        }
        out.push(';');
    }
    fn walk(node: &PaneNode, out: &mut String) {
        match node {
            PaneNode::Leaf(leaf) => leaf_into(leaf, out),
            PaneNode::Split(split) => split.children.iter().for_each(|child| walk(child, out)),
        }
    }
    let mut out = String::new();
    match fullscreen {
        Some(leaf) => {
            out.push_str("fullscreen:");
            leaf_into(leaf, &mut out);
        }
        None => walk(&tree.root, &mut out),
    }
    out
}

/// Whether what `slot` shows now differs from its last build, remembering it. A view that swaps
/// its body whole (a tab or panel switch) lands that one commit at once with `instant_changes`.
///
/// Rune can build the view more than once for one commit (a focus move or a layout read makes it
/// build again) and only the last build goes to the screen, so every build of the commit that
/// changed answers true.
pub fn swapped(slot: &'static str, now: String) -> bool {
    let commit = rune::commit_generation();
    SHOWN.with_borrow_mut(|shown| match shown.get(slot) {
        Some((before, changed)) if *before == now => *changed == commit,
        _ => {
            shown.insert(slot, (now, commit));
            true
        }
    })
}

/// Whether this commit closed a tab of `ws`: one is gone and none came. Every build of the
/// commit answers the same, as [`swapped`] does. The workspace keeps what it compares: windows
/// share a thread, and another window's tabs say nothing about this one's.
pub fn tab_closed(ws: &Workspace) -> bool {
    let commit = rune::commit_generation();
    let now: BTreeSet<String> = model::workspace::leaves(ws.root()).iter().flat_map(|leaf| leaf.tabs.iter().map(|tab| tab.id().to_owned())).collect();
    let (before, closed) = &mut *ws.drawn_tabs.borrow_mut();
    if *before != now {
        *closed = now.is_subset(before).then_some(commit);
        *before = now;
    }
    *closed == Some(commit)
}

/// The leaf at `node`'s top-right corner: the last child of a row, the first of a column.
fn top_right(node: &PaneNode) -> Option<&str> {
    match node {
        PaneNode::Leaf(leaf) => Some(&leaf.id),
        PaneNode::Split(split) => {
            let child = if split.direction == Direction::Horizontal { split.children.last() } else { split.children.first() };
            child.and_then(top_right)
        }
    }
}

fn node<S: 'static>(
    ctx: &Ctx<'_, S>,
    node: &PaneNode,
    leading: &mut Option<Vec<El>>,
    empty: &dyn Fn() -> El,
    layer: &mut Vec<El>,
    cx: &Cx<S>,
) -> El {
    match node {
        PaneNode::Leaf(leaf) => pane(ctx, leaf, leading, empty, layer, cx),
        PaneNode::Split(split) => split_view(ctx, split, leading, empty, layer, cx),
    }
}

fn split_view<S: 'static>(
    ctx: &Ctx<'_, S>,
    split: &Split,
    leading: &mut Option<Vec<El>>,
    empty: &dyn Fn() -> El,
    layer: &mut Vec<El>,
    cx: &Cx<S>,
) -> El {
    let horizontal = split.direction == Direction::Horizontal;
    let key = split_key(&split.id);
    let length = cx
        .layout_size(&key)
        .map_or(0.0, |[w, h]| if horizontal { w } else { h });
    let sizes = match &ctx.ws.sizing {
        Some(Sizing { split: id, sizes, .. }) if *id == split.id => sizes.clone(),
        _ => split.sizes.clone(),
    };
    let container = if horizontal { row() } else { col() };
    let mut container = container.key(key).w_full().h_full().min_w(0.0).min_h(0.0);
    let last = split.children.len().saturating_sub(1);
    for (index, child) in split.children.iter().enumerate() {
        // Only the first child of a split can sit at the window's top-left corner.
        let mut none = None;
        let child_leading = if index == 0 { &mut *leading } else { &mut none };
        let share = sizes.get(index).copied().unwrap_or(50.0) as f32;
        container = container.child(
            el().key(format!("panel-{}", child.id()))
                .grow(share.max(0.001))
                .min_w(0.0)
                .min_h(0.0)
                .w_full()
                .h_full()
                .child(node(ctx, child, child_leading, empty, layer, cx)),
        );
        if index < last {
            container = container.child(handle(ctx, split, index, horizontal, length));
        }
        if index == 0 && !horizontal {
            *leading = None;
        }
    }
    container
}

/// `ResizableHandle`: a 1 pt border line with a 4 pt hit strip that resizes its two
/// neighbours, each kept at 10 % or more, and commits on release.
fn handle<S: 'static>(
    ctx: &Ctx<'_, S>,
    split: &Split,
    index: usize,
    horizontal: bool,
    length: f32,
) -> El {
    let lens = ctx.lens;
    let id = split.id.clone();
    let hit = el()
        .key(format!("resize-{}-{index}", split.id))
        .role("separator")
        .label("Resize panes")
        .cursor(if horizontal {
            Cursor::ResizeColumn
        } else {
            Cursor::ResizeRow
        })
        .on_drag(move |s: &mut S, d: &mut Drag, _: &mut Tx| {
            let ws = lens(s);
            match d.phase {
                Phase::Down => {
                    let sizes = model::workspace::find_split(ws.root(), &id)
                        .map(|split| split.sizes.clone())
                        .unwrap_or_default();
                    ws.sizing = Some(Sizing {
                        split: id.clone(),
                        start: sizes.clone(),
                        sizes,
                    });
                }
                Phase::Move => {
                    let travel = if horizontal { d.dx } else { d.dy };
                    if let Some(sizing) = ws.sizing.as_mut().filter(|s| s.split == id) {
                        sizing.sizes = resized(&sizing.start, index, travel, length);
                    }
                }
                Phase::Up => {
                    let done = ws.sizing.take().filter(|s| s.split == id);
                    if let Some(sizing) = done.filter(|s| !d.cancelled() && s.sizes != s.start) {
                        ws.resize(&id, sizing.sizes);
                    }
                }
            }
        });
    let hit = if horizontal {
        hit.w(4.0).pin(Some(-1.5), Some(0.0), None, Some(0.0))
    } else {
        hit.h(4.0).pin(Some(0.0), Some(-1.5), Some(0.0), None)
    };
    let line = el().fill(ctx.t.colors.border).child(hit);
    if horizontal {
        line.w(1.0).h_full()
    } else {
        line.h(1.0).w_full()
    }
}

/// The shares after the handle between `index` and `index + 1` moved `travel` points along
/// a group `length` points long.
#[must_use]
pub fn resized(start: &[f64], index: usize, travel: f32, length: f32) -> Vec<f64> {
    let mut sizes = start.to_vec();
    if length <= 0.0 || index + 1 >= sizes.len() {
        return sizes;
    }
    let pair = sizes[index] + sizes[index + 1];
    let delta = f64::from(travel) / f64::from(length) * 100.0;
    // A pair a stored layout left under twice the minimum splits evenly at most, never below 0.
    let floor = MIN_SHARE.min(pair / 2.0);
    let first = (sizes[index] + delta).clamp(floor, pair - floor);
    sizes[index] = first;
    sizes[index + 1] = pair - first;
    sizes
}

fn pane<S: 'static>(
    ctx: &Ctx<'_, S>,
    leaf: &Leaf,
    leading: &mut Option<Vec<El>>,
    empty: &dyn Fn() -> El,
    layer: &mut Vec<El>,
    cx: &Cx<S>,
) -> El {
    let ws = ctx.ws;
    let t = ctx.t;
    let tree = ws.tree();
    let fullscreen = tree.fullscreen_pane_id.as_deref() == Some(leaf.id.as_str());
    let active = tree.active_pane_id == leaf.id;
    let lens = ctx.lens;
    let pane_id = leaf.id.clone();
    let bar = tab_bar(ctx, leaf, leading.take().unwrap_or_default(), layer);
    let mut content = col()
        .key(content_key(&leaf.id))
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .fill(crate::glass::pane(t.colors.terminal_bg))
        .clip_rounded(0.0)
        // A tab switch swaps the body whole: Rune's default presence fade would cross-fade the
        // two bodies on every switch (a 100+ times a day action), so the swapped child mounts
        // and unmounts at once. Motion inside a body is its own.
        .child(
            match active_tab(leaf) {
                Some(tab) => (ctx.tab)(tab).unwrap_or_else(|| placeholder(ctx, tab)),
                None => col().w_full().grow(1.0).min_h(0.0).center().child(empty()),
            }
            .transition(Transition::none()),
        );
    if let Some(target) = ws.drop_target().filter(|_| !fullscreen) {
        content = content.child(drop_zone(ctx, &leaf.id, target, cx));
    }
    if ws.launcher_pane() == Some(leaf.id.as_str()) {
        content = content.child(launcher_overlay(ctx, &leaf.id));
    }
    let mut frame = col()
        .key(format!("pane-{}", leaf.id))
        .w_full()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        // The press only makes this the active pane; the pane is no control, so no hand.
        .cursor(Cursor::Default)
        .on_press(move |s: &mut S| lens(s).focus_pane(&pane_id))
        .child(bar)
        .child(content);
    if active && (fullscreen || ws.leaf_count() > 1) {
        frame = frame.child(
            el().key(format!("pane-ring-{}", leaf.id))
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(if fullscreen { 12.0 } else { 0.0 })
                .border(1.0, t.colors.primary.alpha(0.3))
                .a11y_hidden(),
        );
    }
    frame
}

fn active_tab(leaf: &Leaf) -> Option<&Tab> {
    leaf.tabs
        .iter()
        .find(|tab| Some(tab.id()) == leaf.active_tab_id.as_deref())
}

/// Until the tab kinds are ported, a pane shows its active tab's icon and name.
fn placeholder<S: 'static>(ctx: &Ctx<'_, S>, tab: &Tab) -> El {
    let (glyph, label) = chrome::identity(ctx, tab);
    col()
        .key(format!("tab-body-{}", tab.id()))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .gap(10.0)
        .child(icon(glyph, 28.0).color(ctx.t.colors.muted_foreground))
        .child(
            text(label)
                .font(TEXT_SM)
                .color(ctx.t.colors.muted_foreground),
        )
}

/// `WorkspaceTabBar`: `leading`, the tabs, drag space, then `+` and (with more than one
/// pane) the focus toggle, on a 44 pt row with a bottom hairline.
fn tab_bar<S: 'static>(ctx: &Ctx<'_, S>, leaf: &Leaf, leading: Vec<El>, layer: &mut Vec<El>) -> El {
    let t = ctx.t;
    let has_leading = !leading.is_empty();
    let mut list = row()
        .role("tablist")
        .h_full()
        .items_center()
        .gap(2.0)
        .px(4.0);
    for tab in &leaf.tabs {
        list = list.child(chrome::tab_chrome(ctx, leaf, tab, layer));
    }
    let mut actions = row().h_full().items_center().gap(4.0).pl(4.0);
    actions = actions.child(new_tab_menu(ctx, &leaf.id, layer));
    if ctx.ws.leaf_count() > 1 {
        let lens = ctx.lens;
        let pane_id = leaf.id.clone();
        let fullscreen = ctx.ws.tree().fullscreen_pane_id.as_deref() == Some(leaf.id.as_str());
        let (glyph, label) = if fullscreen {
            (&i::MINIMIZE2, "Restore pane layout")
        } else {
            (&i::MAXIMIZE2, "Focus pane")
        };
        actions = actions.child(
            crate::shell::rail_button(t, glyph, label, 28.0, 12.0, false)
                .key(format!("pane-focus-{}", leaf.id))
                .on_press(move |s: &mut S| lens(s).toggle_fullscreen(&pane_id)),
        );
    }
    row()
        .key(bar_key(&leaf.id))
        .w_full()
        .h(TOP_ROW)
        .items_center()
        .pl(if has_leading { 0.0 } else { 6.0 })
        .pr(6.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], crate::glass::line(t, t.colors.border))
        .children(leading)
        .children(leaf.tabs.iter().filter_map(|tab| chrome::chat_status_live(ctx, tab)))
        .child(
            // Keyed: the chats' live regions before it come and go with their tabs, and a strip
            // told apart by its place would mount again, tabs, scroll and all, as one closes.
            row()
                .key(format!("tab-strip-{}", leaf.id))
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .child(super::tab_scroll::tab_scroll::<S>(format!("tab-scroll-{}", leaf.id), list))
                .child(el().grow(1.0).h_full().window_drag()),
        )
        .child(actions)
        .children(crate::shell::controls_inset(ctx.caption).filter(|_| ctx.top_right == Some(leaf.id.as_str())))
}

/// `DropZoneOverlay`: while a tab or a rail chat drags, the zone under the pointer lights up
/// in the pane.
fn drop_zone<S>(ctx: &Ctx<'_, S>, pane: &str, target: Option<&DropTarget>, cx: &Cx<S>) -> El {
    let overlay = el()
        .key(format!("drop-zones-{pane}"))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .a11y_hidden();
    let hovered = match target {
        Some(DropTarget::Zone { pane: over, position }) if over == pane => Some(*position),
        _ => None,
    };
    let (Some(position), Some([w, h])) = (hovered, cx.layout_size(&content_key(pane))) else {
        return overlay;
    };
    let [left, top, right, bottom] = zone_rect(position);
    let c = &ctx.t.colors;
    overlay.child(
        el().key(format!("drop-zone-{pane}"))
            .pin(Some(left * w), Some(top * h), Some((1.0 - right) * w), Some((1.0 - bottom) * h))
            .radius(2.0)
            .fill(c.primary.alpha(0.1))
            .border(1.0, c.primary.alpha(0.4)),
    )
}

/// The agent launcher over a pane with tabs (`PaneContent`'s overlay, `LauncherOverlayChrome`):
/// a 95 % background wash under the launcher and a close control 12 points in from the top
/// right. It covers the pane's content and leaves its tab bar uncovered, as a top-edge pane
/// does in React.
fn launcher_overlay<S: 'static>(ctx: &Ctx<'_, S>, pane: &str) -> El {
    let t = ctx.t;
    let lens = ctx.lens;
    let close = crate::shell::rail_button(t, &i::X, "Close agent launcher", 32.0, 16.0, false)
        .key(format!("agent-launcher-close-{pane}"))
        .pin(None, Some(12.0), Some(12.0), None)
        .on_press(move |s: &mut S| {
            lens(s).hide_launcher();
        });
    col()
        .key(super::launcher_key(pane))
        .role("dialog")
        .label("Agent launcher")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(t.colors.background.alpha(0.95))
        // A press on the wash stays in the launcher instead of reaching the tab under it.
        .cursor(Cursor::Default)
        .on_press(|_: &mut S| {})
        .child((ctx.launcher)())
        .child(close)
}

/// `NewTabMenu`: a new chat, a terminal on the default shell or on a detected one, in this
/// pane. The items hand the app a [`Request`]. New chat opens the agent launcher over the
/// pane (composer-first: the agent starts on Send). The browser tab item is desktop-only in
/// React and waits for Rune's browser pane.
fn new_tab_menu<S: 'static>(ctx: &Ctx<'_, S>, pane: &str, layer: &mut Vec<El>) -> El {
    let t = ctx.t;
    let lens = ctx.lens;
    let open = ctx.ws.menu.as_deref() == Some(pane);
    let active = ctx.ws.tree().active_pane_id == pane;
    let opener = pane.to_owned();
    let trigger = crate::shell::rail_button(t, &i::PLUS, "New tab", 28.0, 14.0, open)
        .key(format!("new-tab-{pane}"))
        .on_press(move |s: &mut S| {
            let ws = lens(s);
            ws.focus_pane(&opener);
            if ws.menu.as_deref() == Some(opener.as_str()) {
                ws.menu = None;
            } else {
                ws.menu = Some(opener.clone());
                // Shells are detected on first use.
                ws.requests.push(Request::DetectShells);
            }
        });
    let new_tab = &ctx.new_tab;
    let chat_pane = pane.to_owned();
    let terminal_pane = pane.to_owned();
    let field = new_tab.launcher_field.clone();
    let mut chat = MenuItem::new("New chat")
        .icon(&i::CHAT_EDIT)
        .disabled(!new_tab.chat || new_tab.switching)
        .on_select_tx(move |s: &mut S, tx: &mut Tx| {
            lens(s).new_tab(Request::NewChat {
                pane: chat_pane.clone(),
            });
            if let Some(field) = &field {
                tx.focus(field.clone(), true);
            }
        });
    if let Some(label) = new_tab.chat_shortcut.clone().filter(|_| active) {
        chat = chat.shortcut(label);
    }
    let mut terminal = MenuItem::new("New terminal")
        .icon(&i::TERMINAL)
        .disabled(new_tab.switching)
        .on_select(move |s: &mut S| {
            lens(s).new_tab(Request::NewTerminal {
                pane: terminal_pane.clone(),
            });
        });
    if let Some(label) = new_tab.terminal_shortcut.clone().filter(|_| active) {
        terminal = terminal.shortcut(label);
    }
    let mut shells = Menu::new(format!("new-tab-shells-{pane}")).label("Shells");
    shells = match &new_tab.shells {
        Shells::Detecting => shells.item(MenuItem::new("Detecting shells…").disabled(true)),
        Shells::Failed => shells.item(
            MenuItem::new("Could not detect shells. Try again")
                .on_select(move |s: &mut S| lens(s).requests.push(Request::DetectShells)),
        ),
        Shells::Found(list) if list.is_empty() => {
            shells.item(MenuItem::new("No shells detected").disabled(true))
        }
        Shells::Found(list) => list.iter().fold(shells, |menu, shell| {
            let pane = pane.to_owned();
            let path = shell.path.clone();
            let mut item = MenuItem::new(shell.display_name.clone()).on_select(move |s: &mut S| {
                lens(s).new_tab(Request::NewTerminalWith {
                    pane: pane.clone(),
                    shell: path.clone(),
                });
            });
            if shell.default {
                item = item.shortcut("Default");
            }
            menu.item(item)
        }),
    };
    let browser_pane = pane.to_owned();
    let mut browser = MenuItem::new("New browser tab")
        .icon(&i::GLOBE)
        .disabled(new_tab.switching)
        .on_select(move |s: &mut S| {
            lens(s).new_tab(Request::NewBrowser {
                pane: browser_pane.clone(),
            });
        });
    if let Some(label) = new_tab.browser_shortcut.clone().filter(|_| active) {
        browser = browser.shortcut(label);
    }
    // `min-w-56`: the rows set the width, so a long shortcut (`Ctrl+Shift+Alt+T`) never cuts
    // a label to "New termi…".
    Menu::new(format!("new-tab-menu-{pane}"))
        .min_width(224.0)
        .item(chat)
        .item(terminal)
        .item(
            MenuItem::new("New terminal with")
                .icon(&i::TERMINAL)
                .disabled(new_tab.switching)
                .submenu(shells),
        )
        .item(browser)
        .open(open)
        .on_close(move |s: &mut S| {
            lens(s).menu = None;
        })
        .build(t, layer, trigger)
}

/// The aggregate bulk-close confirmation (`WorkspaceCloseDialogs`): one dialog covers the
/// whole target list, with Save and close / Don't Save when dirty editors are among it.
fn bulk_close_dialog<S: 'static>(ctx: &Ctx<'_, S>, layer: &mut Vec<El>) {
    let Some(bulk) = ctx.ws.bulk_close.as_ref() else { return };
    let mut parts = Vec::new();
    if bulk.terminal_count > 0 {
        parts.push(format!("{} terminal{} running processes", bulk.terminal_count, if bulk.terminal_count == 1 { " has" } else { "s have" }));
    }
    if !bulk.dirty_paths.is_empty() {
        parts.push(format!("{} file{} unsaved changes", bulk.dirty_paths.len(), if bulk.dirty_paths.len() == 1 { " has" } else { "s have" }));
    }
    let tabs = bulk.tabs.len();
    let title = format!("Close {tabs} tab{}?", if tabs == 1 { "" } else { "s" });
    let message = format!("{}.", parts.join("; "));
    let dirty = !bulk.dirty_paths.is_empty();
    let lens = ctx.lens;
    let mut dialog = ConfirmDialog::new("bulk-close-tabs", title, message)
        .confirm_label(if dirty { "Save and close" } else { "Close" })
        .cancel_label("Cancel")
        .variant(ConfirmVariant::Danger)
        .loading(bulk.saving)
        .loading_label("Saving…")
        .open(true)
        .on_cancel(move |s: &mut S| lens(s).bulk_close_cancel())
        .on_confirm(move |s: &mut S| lens(s).bulk_close_confirm());
    if dirty {
        dialog = dialog.secondary("Don't save", move |s: &mut S| lens(s).bulk_close_discard());
    }
    dialog.build(ctx.t, layer);
}

/// `WorkspaceCloseDialogs`' dirty-file confirm: Save, Discard or Cancel.
fn unsaved_dialog<S: 'static>(ctx: &Ctx<'_, S>, layer: &mut Vec<El>) {
    let Some(path) = ctx.ws.confirm_close.as_deref() else {
        return;
    };
    let lens = ctx.lens;
    ConfirmDialog::new(
        "unsaved-changes",
        format!("Save changes to \"{}\"?", chrome::file_name(path)),
        "They are lost if you discard them.",
    )
    .confirm_label("Save")
    .cancel_label("Cancel")
    .secondary("Discard", move |s: &mut S| lens(s).discard_and_close())
    .open(true)
    .on_cancel(move |s: &mut S| lens(s).cancel_close())
    .on_confirm(move |s: &mut S| lens(s).save_and_close())
    .build(ctx.t, layer);
}
