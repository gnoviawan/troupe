//! The rail (`ShellRail`, `RailBody`, `RailHeader`, `ProjectSidebar`): expanded to its saved
//! width or collapsed to a 56 px icon column. Every row puts its 16 px icon box at x = 20 and
//! its label at x = 44 when expanded; collapsed, the icon stays on the x = 28 column.

use rune::{Color, El, Icon, el, icon, row, text};
use theme::Tokens;

use super::TROUPE_MARK;
use super::{COLLAPSED_RAIL, TOP_ROW};
use crate::type_::{LABEL_SECTION, TEXT_XS, TEXT_XS_MEDIUM, sans};

/// A rail row is 30 px tall (`h-7.5`) with a 12 px inset and an 8 px icon-to-label gap.
const ROW: f32 = 30.0;
/// The collapsed row's square fill spans x = 13..43 of the 56 px rail.
const COLLAPSED_ROW_INSET: f32 = (COLLAPSED_RAIL - ROW) / 2.0;

/// The ink of a rail row's name at rest: halfway between `secondary-foreground` and
/// `muted-foreground`, so a list of rows stays quiet. `open` is the ink of the row that is open and
/// of the one under the pointer: pure white on a dark theme, `foreground` on a light one.
#[must_use]
pub fn row_ink(t: &Tokens, open: bool) -> Color {
    let c = &t.colors;
    match (open, t.dark) {
        (true, true) => Color::WHITE,
        (true, false) => c.foreground,
        (false, _) => c.secondary_foreground.mix(c.muted_foreground, 0.5),
    }
}

/// The ink of a chat row's age: `muted-foreground`, brought up toward the name's ink on the open row,
/// whose fill is brighter.
#[must_use]
pub fn age_ink(t: &Tokens, open: bool) -> Color {
    let c = &t.colors;
    if open { c.muted_foreground.mix(row_ink(t, true), 0.4) } else { c.muted_foreground }
}

fn label_text(t: &Tokens, label: &str) -> El {
    text(label.to_owned())
        .font(TEXT_XS_MEDIUM)
        .color(t.colors.muted_foreground)
        .group_color(row_ink(t, true))
        .single_line()
        .truncate()
        .min_w(0.0)
        .grow(1.0)
}

/// The 16 px box every rail row puts its leading glyph in.
fn icon_box(lead: El) -> El {
    row().w(16.0).h(16.0).center().child(lead)
}

fn row_shell(t: &Tokens, label: &str, collapsed: bool, disabled: bool) -> El {
    let base = row()
        .role("button")
        .label(label.to_owned())
        .h(ROW)
        .items_center()
        .radius(8.0)
        .focusable(!disabled)
        .disabled(disabled)
        .focus_ring(2.0, 0.0, t.colors.focus_ring);
    let base = if collapsed {
        base.w(ROW)
            .ml(COLLAPSED_ROW_INSET)
            .center()
            .help(label.to_owned())
    } else {
        base.w_full().px(12.0).gap(8.0)
    };
    if disabled {
        base.opacity(0.4)
    } else {
        // The press stacks a second wash on the hover one, as the ghost `Button` does.
        base.hover(t.colors.row_hover).press(t.colors.row_hover).hover_group()
    }
}

/// A navigation row (New chat, Search, Canvas, Automations): a 14 px muted glyph and a 12 px
/// medium label in the same ink, both in the open ink ([`row_ink`]) under the pointer; icon-only on the collapsed rail.
pub fn nav_row(
    t: &Tokens,
    glyph: &'static Icon,
    label: &str,
    collapsed: bool,
    disabled: bool,
) -> El {
    let mut glyph = icon(glyph, 14.0)
        .color(t.colors.muted_foreground)
        .a11y_hidden();
    if !disabled {
        glyph = glyph.group_color(row_ink(t, true));
    }
    let e = row_shell(t, label, collapsed, disabled).child(icon_box(glyph));
    if collapsed {
        e
    } else {
        e.child(label_text(t, label))
    }
}

/// The swatch colour of a project colour name (`blue`, `green`, ...), as `getColorClasses`
/// maps it; an unknown name is gray.
pub fn project_color(t: &Tokens, name: &str) -> Color {
    let c = &t.colors;
    match name {
        "blue" => c.project_blue,
        "cyan" => c.project_cyan,
        "green" => c.project_green,
        "orange" => c.project_orange,
        "pink" => c.project_pink,
        "purple" => c.project_purple,
        "red" => c.project_red,
        "yellow" => c.project_yellow,
        _ => c.project_gray,
    }
}

/// The letter tile's fill for a colour picked for the project (`--project-avatar-<c>`). `None`
/// keeps the tile neutral: every project starts out blue, so blue says nothing was picked, as do
/// gray and an unknown name.
pub fn project_avatar_fill(t: &Tokens, name: &str) -> Option<Color> {
    let c = &t.colors;
    Some(match name {
        "cyan" => c.project_avatar_cyan,
        "green" => c.project_avatar_green,
        "orange" => c.project_avatar_orange,
        "pink" => c.project_avatar_pink,
        "purple" => c.project_avatar_purple,
        "red" => c.project_avatar_red,
        "yellow" => c.project_avatar_yellow,
        _ => return None,
    })
}

/// `projectMonogram`: the name's first grapheme, upper-cased; `?` for a blank name.
pub fn project_monogram(name: &str) -> String {
    use unicode_segmentation::UnicodeSegmentation as _;
    name.trim().graphemes(true).next().map(str::to_uppercase).filter(|g| !g.is_empty()).unwrap_or_else(|| "?".to_owned())
}

/// The monogram's size on a `size` px tile: 11 px on the 16 px tile, never below 8 px.
pub fn project_monogram_size(size: f32) -> f32 {
    (size * 11.0 / 16.0).round().max(8.0)
}

/// What a [`project_tile`] holds.
pub enum ProjectFace<'a> {
    /// The project's monogram, on the fill of its picked colour when it has one.
    Letter { name: &'a str, color: &'a str },
    /// The project's icon, covering the tile. It never shows the project colour.
    Image(&'a rune::Pixels),
}

/// `ProjectIcon`'s tile (`.project-avatar` in index.css, after OpenCode's project icons): a
/// `size` px square with 4 px corners on a quiet neutral face, an oval glaze lit from above the
/// top edge over the letter or image, and a 0.5 px rim that fades from top to bottom.
pub fn project_tile(t: &Tokens, face: ProjectFace<'_>, size: f32) -> El {
    const RADIUS: f32 = 4.0;
    let (light, shade) = (t.colors.project_avatar_foreground, t.colors.overlay);
    let tint = match face {
        ProjectFace::Letter { color, .. } => project_avatar_fill(t, color),
        ProjectFace::Image(_) => None,
    };
    let neutral = if t.dark { light.alpha(0.07) } else { shade.alpha(0.045) };
    let glaze = match (&face, tint.is_some(), t.dark) {
        (ProjectFace::Image(_), _, true) => 0.2,
        (_, true, true) => 0.24,
        (_, false, true) => 0.3,
        (ProjectFace::Image(_), _, false) | (_, true, false) => 0.26,
        (_, false, false) => 0.9,
    };
    let (rim_top, rim_bottom) = match (t.dark, tint.is_some()) {
        (true, true) => (light.alpha(0.22), light.alpha(0.05)),
        (true, false) => (light.alpha(0.18), light.alpha(0.04)),
        (false, true) => (shade.alpha(0.09), shade.alpha(0.17)),
        (false, false) => (shade.alpha(0.09), shade.alpha(0.16)),
    };
    let content = match face {
        ProjectFace::Letter { name, .. } => {
            let ink = match (tint, t.dark) {
                (Some(_), _) => light,
                (None, true) => light.alpha(0.8),
                (None, false) => shade.alpha(0.66),
            };
            let letter = project_monogram_size(size);
            text(project_monogram(name)).font(sans(letter, 560.0, letter)).color(ink)
        }
        ProjectFace::Image(pixels) => el().size(size, size).radius(RADIUS).pixels_fit(pixels, rune::SurfaceFit::Fill),
    };
    let layer = || el().absolute(0.0, 0.0).size(size, size).radius(RADIUS);
    let tile = row()
        .size(size, size)
        .shrink()
        .center()
        .radius(RADIUS)
        .fill(tint.unwrap_or(neutral))
        .a11y_hidden()
        .child(content)
        .child(layer().radial_gradient(
            [0.5, -0.15],
            [size * 0.95, size * 0.62],
            [(0.0, light.alpha(glaze)), (0.55, light.alpha(glaze * 0.35)), (1.0, light.alpha(0.0))],
        ))
        .child(layer().border_gradient(0.5, rim_top, rim_bottom));
    if t.dark { tile } else { tile.box_shadow(rune::Shadow { y: 0.5, blur: 1.0, color: shade.alpha(0.08), ..rune::Shadow::default() }) }
}

/// How far before the name box's end the hover actions start (`fade-before-row-actions`):
/// two 20 px buttons and a 4 px gap, plus 4 px of air.
pub const ROW_ACTIONS_CLEAR: f32 = 48.0;
/// The fade's length before [`ROW_ACTIONS_CLEAR`].
const ROW_ACTIONS_FADE: f32 = 20.0;

/// What a project row shows while it is hovered or focused ([`project_row`]).
pub struct RowActions {
    /// Whether it shows at rest too: keyboard focus or an open menu.
    pub shown: bool,
    /// The chats' fold toggle, drawn right after the name. None for a project with no chats.
    pub fold: Option<El>,
}

/// How a row's name ends when it is too long ([`name_parts`]).
#[derive(Clone, Copy, PartialEq)]
enum Ending {
    /// Cut with "…".
    Ellipsis,
    /// It runs on, for a fade around it to clip.
    RunOn,
    /// It keeps its own width, so the fold toggle sits right after it, and fades out at its end
    /// once it does not fit.
    Fade,
}

/// A project row: `lead` (the 16 px project icon) and name ([`row_ink`], open while it is `active`), then
/// `trailing` (the row's actions). The collapsed rail shows the lead alone, plain whether or
/// not it is `active`. A press on the picked worktree's branch runs `on_branch` (the
/// worktree switcher).
///
/// `actions`: the row draws hover actions over the name box's end, and its fold toggle after the
/// name. The name then fades out
/// [`ROW_ACTIONS_CLEAR`] points before the box's end while they show, as React's
/// `group-hover:fade-before-row-actions`, so the actions need no backdrop of their own.
#[allow(clippy::too_many_arguments)]
pub fn project_row<S: 'static>(
    t: &Tokens,
    name: &str,
    lead: El,
    active: bool,
    collapsed: bool,
    trailing: Option<El>,
    worktree: Option<&str>,
    actions: Option<RowActions>,
    on_branch: impl Fn(&mut S) + 'static,
) -> El {
    let c = &t.colors;
    let mut badge = lead;
    if let Some(branch) = worktree.filter(|_| collapsed) {
        // `ProjectIconItem`'s pick mark: an 11 px muted disc on the icon's corner.
        badge = row().w(16.0).h(16.0).child(badge).child(
            row()
                .absolute(10.0, 10.0)
                .size(11.0, 11.0)
                .radius(5.5)
                .center()
                .fill(c.muted)
                .border(1.5, c.rail_ground)
                .label(format!("Worktree: {branch}"))
                .child(icon(&theme::icons::GIT_BRANCH, 7.0).color(c.foreground).a11y_hidden()),
        );
    }
    let e = row_shell(t, &format!("Project: {name}"), collapsed, false).child(badge);
    if collapsed {
        // `ProjectIconItem`: the open project is plain on the collapsed rail too (Paper 1BU1).
        return e;
    }
    let e = match actions {
        None => e.children(name_parts(t, name, active, worktree, Some(on_branch), Ending::Ellipsis, false)),
        Some(RowActions { shown, fold }) => {
            // The name as it rests (cut with "…"), and the same name faded out before the
            // actions, crossfaded by the row's hover. The faded name is drawn only; the fold toggle after
            // it is a control, which Tab reaches while it is hidden.
            let rest = row().key("rail-project-name").grow(1.0).min_w(0.0).gap(8.0).items_center();
            let names = |ending| name_parts(t, name, active, worktree, None::<fn(&mut S)>, ending, true);
            let clear = row().grow(1.0).min_w(0.0).h_full().mr(ROW_ACTIONS_CLEAR).items_center();
            let clear = match fold {
                Some(fold) => clear
                    .child(row().shrink().min_w(0.0).gap(8.0).items_center().a11y_hidden().children(names(Ending::Fade)))
                    .child(fold),
                None => clear.gap(8.0).clip_fade_x_edges(0.0, ROW_ACTIONS_FADE).a11y_hidden().children(names(Ending::RunOn)),
            };
            let faded = row()
                .key("rail-project-name-faded")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .items_center()
                .group_opacity(if shown { 1.0 } else { 0.0 }, 1.0)
                .child(clear);
            e.child(
                row()
                    .key("rail-project-name-box")
                    .grow(1.0)
                    .min_w(0.0)
                    .h_full()
                    .items_center()
                    .child(
                        rest.group_opacity(if shown { 0.0 } else { 1.0 }, 0.0)
                            .children(name_parts(t, name, active, worktree, Some(on_branch), Ending::Ellipsis, true)),
                    )
                    .child(faded),
            )
        }
    };
    match trailing {
        Some(trailing) => e.child(trailing),
        None => e,
    }
}

/// The project name, and after it the picked worktree's branch (`RailWorktreeBranch`): the
/// name keeps its own width (it shrinks only when the two together overflow), and the branch
/// takes what is left. `label_text` grows from a zero basis, so beside a branch the name is a
/// plain, content-sized text or it collapses to 0. `ending`: how a long text ends. A branch with no `on_branch` is drawn only. `lit`: the name
/// turns to the open ink while the row is hovered (`group-hover:text-foreground`).
#[allow(clippy::too_many_arguments)]
fn name_parts<S: 'static, F: Fn(&mut S) + 'static>(
    t: &Tokens,
    name: &str,
    active: bool,
    worktree: Option<&str>,
    on_branch: Option<F>,
    ending: Ending,
    lit: bool,
) -> Vec<El> {
    let c = &t.colors;
    let ink = |e: El| if lit { e.group_color(row_ink(t, true)) } else { e };
    let line = |e: El| {
        let e = e.single_line().min_w(0.0);
        match ending {
            Ending::Ellipsis => e.truncate(),
            Ending::RunOn => e,
            Ending::Fade => e.truncate_fade_width(ROW_ACTIONS_FADE / 12.0).shrink(),
        }
    };
    let Some(branch) = worktree else {
        let name = ink(text(name.to_owned()).font(TEXT_XS_MEDIUM).color(row_ink(t, active)));
        let name = line(name);
        return vec![if ending == Ending::Fade { name } else { name.grow(1.0) }];
    };
    let mut pick = row()
        .key(if on_branch.is_some() { "worktree-branch" } else { "worktree-branch-faded" })
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .items_center()
        .child(icon(&theme::icons::GIT_BRANCH, 10.0).color(c.muted_foreground).a11y_hidden())
        .child(line(text(branch.to_owned()).font(TEXT_XS).color(c.muted_foreground)));
    if let Some(on_branch) = on_branch {
        pick = pick.role("button").label(format!("Worktree: {branch}. Switch worktree")).on_press(on_branch);
    }
    vec![
        line(ink(text(name.to_owned()).font(TEXT_XS_MEDIUM).color(row_ink(t, active)))),
        pick,
    ]
}

/// A square rail action: `side` 28 (`sm`) or 32 (`base`) with a 14 px glyph, or 20 for a
/// section's `+`. Hover changes only the ink and adds the 3 % wash; `pressed` is the keycap
/// "you are here" surface.
pub fn rail_button(
    t: &Tokens,
    glyph: &'static Icon,
    label: &str,
    side: f32,
    glyph_px: f32,
    pressed: bool,
) -> El {
    let c = &t.colors;
    let ink = if pressed {
        c.foreground
    } else {
        c.muted_foreground
    };
    row()
        .role("button")
        .label(label.to_owned())
        .w(side)
        .h(side)
        .center()
        .radius(if side > 20.0 { 8.0 } else { 4.0 })
        .fill(if pressed {
            c.row_hover
        } else {
            Color::TRANSPARENT
        })
        .hover(c.row_hover)
        .press(c.row_hover)
        .hover_group()
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .help(label.to_owned())
        .child(
            icon(glyph, glyph_px)
                .color(ink)
                .group_color(c.foreground)
                .a11y_hidden(),
        )
}

/// The room the macOS traffic lights leave the Troupe mark (`TrafficLightClearance`): the
/// lights' trailing edge (`ChromeInsets::leading`), then a 4 px gap.
pub const TRAFFIC_LIGHT_GAP: f32 = 4.0;
/// The mark's box after the traffic lights (`ShellBrandMark`, `size-7`).
const MARK_BOX: f32 = 28.0;

/// The empty row of a rail's header. With `line` it draws the top row's hairline, so the line runs
/// on from the main area; the phone drawer has none.
pub fn rail_header_row(t: &Tokens, line: bool) -> El {
    let line = if line { 1.0 } else { 0.0 };
    row().key("rail-header").w_full().h(TOP_ROW).items_center().border_sides([0.0, 0.0, line, 0.0], crate::glass::pane(t.colors.border))
}

/// The rail's part of the top row: the Troupe mark centred on the icon column, drag space,
/// then the collapse toggle 16 px from the edge (expanded only). `lights` is how far the macOS
/// traffic lights reach from the window's left edge (0 elsewhere, in full screen, and while
/// they are hidden): the expanded header then opens with drag space clear of them, and the
/// mark follows in its own 28 px box, as React's `RailHeader` does.
///
/// A collapsed rail given a `toggle` (and no traffic lights over its header) shows the toggle in
/// the mark's place, so the control that expands the rail stays in the rail.
///
/// The desktop rail (one with a `toggle`) draws the top row's hairline ([`rail_header_row`]).
pub fn rail_header(t: &Tokens, collapsed: bool, toggle: Option<El>, lights: f32) -> El {
    let line = toggle.is_some();
    let toggle = match toggle {
        Some(toggle) if collapsed && lights <= 0.0 => {
            return rail_header_row(t, line)
                .child(row().key("rail-header-toggle").w(COLLAPSED_RAIL).h_full().center().child(toggle))
                .child(el().grow(1.0).h_full().window_drag());
        }
        toggle => toggle,
    };
    let clear = !collapsed && lights > 0.0;
    let mark = row().w(if clear { MARK_BOX } else { COLLAPSED_RAIL }).h_full().center().child(
        icon(&TROUPE_MARK, 18.0)
            .color(t.colors.foreground)
            .label("Troupe"),
    );
    let mut header = rail_header_row(t, line);
    if clear {
        header = header.child(el().key("rail-traffic-lights").w(lights + TRAFFIC_LIGHT_GAP).h_full().window_drag());
    }
    let header = header.child(mark.key("rail-header-mark"));
    match (collapsed, toggle) {
        (false, Some(toggle)) => header
            .child(el().grow(1.0).h_full().window_drag())
            .child(row().mr(16.0).child(toggle)),
        _ => header.child(el().grow(1.0).h_full().window_drag()),
    }
}

/// `RailSectionDivider`: on the collapsed rail a section header becomes a 40 px row, 12 px of
/// it on top, holding a 20x1 `border` line centred on the icon column.
pub fn section_divider(t: &Tokens) -> El {
    row()
        .key("rail-section-divider")
        .w_full()
        .h(40.0)
        .pt(12.0)
        .center()
        .a11y_hidden()
        .child(el().key("rail-section-divider-line").w(20.0).h(1.0).fill(t.colors.border))
}

/// A rail section title (Projects, Quick chats) in 12 px medium muted ink, with its action
/// (the `+`) on the right lane of the rows' trailing marks.
pub fn section_header(t: &Tokens, title: &str, action: Option<El>) -> El {
    let header = row()
        .w_full()
        .h(28.0)
        .items_center()
        .pl(20.0)
        .pr(20.0)
        .child(
            text(title.to_owned())
                .font(LABEL_SECTION)
                .color(t.colors.muted_foreground)
                .role("heading")
                .grow(1.0),
        );
    match action {
        Some(action) => header.child(action),
        None => header,
    }
}

/// A folding section's header (`RailSectionHeader` with `fold`): `lead` (the
/// [`section_toggle`], then the folded count and marks) on the left, the action on the right.
/// A hover group, so the toggle's title lights up under the pointer.
pub fn section_fold_header(lead: El, action: Option<El>) -> El {
    let header = row()
        .w_full()
        .h(28.0)
        .items_center()
        .pl(20.0)
        .pr(20.0)
        .gap(8.0)
        .hover_group()
        .child(lead.grow(1.0).min_w(0.0));
    match action {
        Some(action) => header.child(action),
        None => header,
    }
}

/// The title of a folding section as its disclosure button: the 12 px medium muted title, then
/// a 12 px chevron that always shows, so the fold is found without a hover; it points right
/// folded and turns down open. The caller adds the press and keys. It shrinks,
/// cutting the title with "…", only once a folded section's count and spinner after it gave way.
pub fn section_toggle(t: &Tokens, key: &str, title: &str, open: bool) -> El {
    let c = &t.colors;
    row()
        .key(key.to_owned())
        .role("button")
        .label(title.to_owned())
        .expanded(open)
        .h(20.0)
        .mx(-4.0)
        .px(4.0)
        .gap(4.0)
        .items_center()
        .shrink()
        .min_w(0.0)
        .radius(4.0)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(
            text(title.to_owned())
                .font(LABEL_SECTION)
                .color(c.muted_foreground)
                .group_color(c.foreground)
                .single_line()
                .truncate()
                .shrink()
                .min_w(0.0)
                .a11y_hidden(),
        )
        .child(
            icon(theme::icons::named("ChevronRight").unwrap_or(&theme::icons::X), 12.0)
                .key(format!("{key}-chevron"))
                .color(c.muted_foreground)
                .icon_rotation(if open { std::f32::consts::FRAC_PI_2 } else { 0.0 })
                .a11y_hidden(),
        )
}
