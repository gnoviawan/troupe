//! `DropdownMenu` and `ContextMenu` (`components/ui/dropdown-menu.tsx`, `context-menu.tsx`) on
//! the shared menu styles (`menu-styles.ts`): a 12 px-radius popover with 4 px of padding, 32 px
//! rows at 12/16 (44 px at 15/20 on a coarse pointer), a `foreground/6 %` highlight that the
//! pointer and the arrow keys share, group labels, 0.5 px separators, shortcuts at the row end
//! and submenus. It grows in from its trigger's side (`OverlayMotion::Popper`).
//!
//! Up and Down move between rows and wrap, Home and End jump, typing selects by name, Return
//! and Space pick (Rune's `focus_group` on a `menu`). Right on a row with a submenu opens it,
//! as Radix's `SubTrigger` does. Escape and a press outside close the top menu only; focus
//! returns to the trigger.
//!
//! A submenu also opens when the pointer rests on its row for [`SUBMENU_HOVER_DELAY`], as
//! Radix's `SubTrigger` opens on pointer move. One submenu is open at a time: a submenu that has
//! an [`Menu::on_close`] closes when the pointer rests on another row of its parent, or that row
//! is pressed, or Right opens a sibling. A pass across a row shorter than the delay does nothing,
//! so the pointer can cross rows on its way into the open submenu; inside the submenu, or
//! outside the menu, the submenu stays open until another parent row is hovered.
//!
//! [`Menu::panel`] gives a menu the composer's panel look: the model panel's insets and corners,
//! quiet glyphs, dividers inset to the text, and 44 px rows where a row has a second line.
//!
//! Left closes an open submenu, as Radix's `SubContent` does: on one of its rows, focus goes
//! back to the row that opened it; on that row itself, focus stays there.

use std::time::Duration;

use rune::{BoolHandler, El, KeyHandler, PointerPress, TxHandler, col, el, icon, row, text};
use theme::Tokens;

use crate::ThinBar as _;
use super::floating::{Placement, anchor};
use super::{Close, OverlayMotion, animate, placement_anchor, popover_surface};
use crate::type_::{LABEL_SECTION, TEXT_TOUCH, TEXT_TOUCH_MEDIUM, TEXT_XS};

/// How long the pointer rests on a row before its submenu opens, or before a sibling's open
/// submenu closes. Short enough to feel immediate, long enough that crossing a row on the way
/// into an open submenu does not swap it.
pub const SUBMENU_HOVER_DELAY: Duration = Duration::from_millis(100);

/// How a parent menu closes one of its open submenus from a sibling row: the pointer resting on
/// it, a press on it, or Right on it (which opens the sibling's own submenu).
#[derive(Clone)]
struct Dismiss {
    hover: BoolHandler,
    press: TxHandler,
    right: KeyHandler,
}

impl Dismiss {
    fn new<S: 'static>(f: impl Fn(&mut S) + Clone + 'static) -> Dismiss {
        let (hover, press, right) = (f.clone(), f.clone(), f);
        Dismiss {
            hover: BoolHandler::new(move |s: &mut S, inside: bool, _: &mut rune::Tx| {
                if inside {
                    hover(s);
                }
            }),
            press: TxHandler::new(move |s: &mut S, _: &mut rune::Tx| press(s)),
            right: KeyHandler::new(move |s: &mut S, k: &rune::KeyEvent, _: &mut rune::Tx| {
                if k.key == rune::Key::Right && plain(k) {
                    right(s);
                }
                false
            }),
        }
    }
}

/// Left's close of a submenu: given the parent row to focus (or none, when the parent row has
/// focus already), the key handler that closes it.
type Back = std::rc::Rc<dyn Fn(Option<String>) -> KeyHandler>;

fn back<S: 'static>(f: impl Fn(&mut S) + Clone + 'static) -> Back {
    std::rc::Rc::new(move |parent: Option<String>| {
        let close = f.clone();
        KeyHandler::new(move |s: &mut S, k: &rune::KeyEvent, tx: &mut rune::Tx| {
            if k.key != rune::Key::Left || !plain(k) {
                return false;
            }
            close(s);
            if let Some(parent) = &parent {
                tx.focus(parent.clone(), true);
            }
            true
        })
    })
}

/// Runs `f` once the pointer has rested on the row (`build` gives it the wait).
fn on_enter<S: 'static, F: Fn(&mut S, &mut rune::Tx) + 'static>(f: std::rc::Rc<F>) -> BoolHandler {
    BoolHandler::new(move |s: &mut S, inside: bool, tx: &mut rune::Tx| {
        if inside {
            f(s, tx);
        }
    })
}

fn plain(k: &rune::KeyEvent) -> bool {
    !k.mods.shift && !k.mods.cmd && !k.mods.ctrl && !k.mods.alt
}

/// The row highlight the pointer and the arrow keys share, in `foreground`: 6 %, the project's
/// one hover wash, under the 10 % picked fill.
pub const MENU_HIGHLIGHT: f32 = 0.06;
/// The fill under a picked row ([`MenuItem::picked`]), which the highlight lays over.
pub const MENU_PICKED: f32 = 0.1;

/// A panel's edge, and a row's inset inside it: text starts 16 px in.
pub const PANEL_PAD: f32 = 6.0;
pub const PANEL_ROW_PX: f32 = 10.0;
pub const PANEL_ROW_RADIUS: f32 = 6.0;
/// A panel row with a second line.
pub(crate) const PANEL_ROW_TALL: f32 = 44.0;

fn small(touch: bool) -> rune::TextStyle {
    if touch { TEXT_TOUCH } else { TEXT_XS }
}

fn label_font(touch: bool) -> rune::TextStyle {
    if touch { TEXT_TOUCH_MEDIUM } else { LABEL_SECTION }
}

pub fn panel_label(t: &Tokens, label: String, touch: bool) -> El {
    row().h(28.0).px(PANEL_ROW_PX).items_center().child(text(label).font(label_font(touch)).color(t.colors.muted_foreground).single_line().truncate().min_w(0.0))
}

pub(crate) fn panel_divider(t: &Tokens) -> El {
    el().mx(PANEL_ROW_PX).my(4.0).h(0.5).fill(t.colors.border).role("separator")
}

/// How a menu draws its rows: for a finger, and in the panel look.
#[derive(Clone, Copy)]
struct Look {
    touch: bool,
    panel: bool,
}

pub enum MenuEntry {
    Label(String),
    /// A line of prose, which wraps.
    Note(String),
    Item(Box<MenuItem>),
    Separator,
    /// Content of the menu's own (a segmented control, a caption): drawn as given.
    Custom(El),
}

/// One row. `checked` gives it the 32 px indicator lane (checkbox rows); `picked` marks the
/// current choice of a one-of-many list with a fill instead.
pub struct MenuItem {
    label: String,
    icon: Option<&'static rune::Icon>,
    leading: Option<El>,
    shortcut: Option<String>,
    /// A trailing word a reader hears. A keyboard chord stays in `shortcut` and out of the tree.
    badge: Option<String>,
    checked: Option<bool>,
    picked: Option<bool>,
    switch: Option<bool>,
    destructive: bool,
    caution: bool,
    inset: f32,
    disabled: bool,
    submenu: Option<Box<Menu>>,
    /// Binds the row's pick. The flags: the row opens a submenu, so Right picks it too; and
    /// resting the pointer on it picks it too (no [`MenuItem::on_hover_open`] of its own).
    select: Option<Box<dyn FnOnce(El, bool, bool) -> El>>,
    /// Opens the submenu when the pointer rests on the row, in place of `select`.
    hover_open: Option<BoolHandler>,
    help: Option<String>,
    description: Option<String>,
}

/// Between a menu and its submenu.
const SUBMENU_GAP: f32 = 4.0;
/// Between a surface and the edge of the window.
const WINDOW_EDGE: f32 = 8.0;

/// Whether a submenu `width` wide has room on either side of the surface keyed `menu`, as the
/// window last laid out. Without it the submenu opens over the menu, not past the window's edge.
fn fits_beside(menu: &str, width: f32) -> bool {
    let (Some([window, _]), Some([x, _, w, _])) = (rune::memo::layout_size("overlay-root"), rune::memo::window_layout(menu)) else { return true };
    let need = width + SUBMENU_GAP + WINDOW_EDGE;
    x >= need || window - x - w >= need
}

impl MenuItem {
    pub fn new(label: impl Into<String>) -> MenuItem {
        MenuItem {
            label: label.into(),
            icon: None,
            leading: None,
            shortcut: None,
            badge: None,
            checked: None,
            picked: None,
            switch: None,
            destructive: false,
            caution: false,
            inset: 0.0,
            disabled: false,
            submenu: None,
            select: None,
            hover_open: None,
            help: None,
            description: None,
        }
    }
    /// A muted second line under the label (`text-2xs text-muted-foreground`), such as what
    /// a tool does. A reader hears it after the name.
    pub fn description(mut self, d: impl Into<String>) -> Self {
        self.description = Some(d.into());
        self
    }
    /// The hover help, such as why a disabled row is off (a `title`).
    pub fn help(mut self, h: impl Into<String>) -> Self {
        self.help = Some(h.into());
        self
    }
    /// A 14 px glyph before the label (`size-3.5 mr-2`).
    pub fn icon(mut self, i: &'static rune::Icon) -> Self {
        self.icon = Some(i);
        self
    }
    /// A dynamic leading element (an agent logo raster), replacing the static icon.
    pub fn leading(mut self, leading: El) -> Self {
        self.leading = Some(leading);
        self
    }
    pub fn shortcut(mut self, s: impl Into<String>) -> Self {
        self.shortcut = Some(s.into());
        self
    }
    /// A muted word at the row end that stays in the accessibility tree, such as "Default".
    /// A keyboard chord uses [`shortcut`](Self::shortcut), which is hidden as a duplicate.
    pub fn badge(mut self, s: impl Into<String>) -> Self {
        self.badge = Some(s.into());
        self
    }
    /// A checkbox or radio row: the tick shows when `on`.
    pub fn checked(mut self, on: bool) -> Self {
        self.checked = Some(on);
        self
    }
    /// A one-of-many row (`menuitemradio`): the picked one sits on a `foreground/10` fill that
    /// stays under the hover highlight. No tick and no indicator lane, so the labels line up
    /// with plain rows. Use [`checked`](Self::checked) for a real checkbox.
    pub fn picked(mut self, on: bool) -> Self {
        self.picked = Some(on);
        self
    }
    /// A checkbox row drawn as an on/off switch at the row end (`SwitchMark`), with no tick lane.
    pub fn switch(mut self, on: bool) -> Self {
        self.switch = Some(on);
        self
    }
    /// Deletes or discards something for good: the last row, after a separator.
    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }
    /// A choice to make with care, such as a mode that never asks: warning ink on its name and glyph.
    pub fn caution(mut self) -> Self {
        self.caution = true;
        self
    }
    /// Starts the label past an empty leading `width`, in line with the row above.
    pub fn inset(mut self, width: f32) -> Self {
        self.inset = width;
        self
    }
    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }
    /// Opens `menu` beside this row; this row's `on_select` opens it, on a press, on Right and
    /// when the pointer rests on the row. Give `menu` an [`Menu::on_close`] so hovering another
    /// row of this menu closes it.
    pub fn submenu(mut self, menu: Menu) -> Self {
        self.submenu = Some(Box::new(menu));
        self
    }
    pub fn on_select<S: 'static>(self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_select_tx(move |s: &mut S, _: &mut rune::Tx| f(s))
    }
    /// `on_select` with the frame's `Tx`, for a row that copies or moves focus.
    pub fn on_select_tx<S: 'static>(mut self, f: impl Fn(&mut S, &mut rune::Tx) + 'static) -> Self {
        let f = std::rc::Rc::new(f);
        self.select = Some(Box::new(move |e: El, opens: bool, hovers: bool| {
            let e = if opens {
                let open = f.clone();
                e.chain_on_key(move |s: &mut S, k: &rune::KeyEvent, tx: &mut rune::Tx| {
                    if k.key == rune::Key::Right && plain(k) {
                        open(s, tx);
                        return true;
                    }
                    false
                })
            } else {
                e
            };
            let e = if hovers { e.chain_on_hover_change_handler(on_enter(f.clone())) } else { e };
            // Chained: a sibling's open submenu closes first (`build`).
            e.chain_on_press(TxHandler::new(move |s: &mut S, tx: &mut rune::Tx| f(s, tx)))
        }));
        self
    }

    /// What resting the pointer on a submenu row does, when it differs from a pick: a pick that
    /// moves focus into the submenu (Radix does that from the keyboard, not the pointer).
    pub fn on_hover_open<S: 'static>(mut self, f: impl Fn(&mut S, &mut rune::Tx) + 'static) -> Self {
        self.hover_open = Some(on_enter(std::rc::Rc::new(f)));
        self
    }

    /// `menu`: the key of the menu's surface. `siblings`: how to close its other open submenus.
    fn build(self, t: &Tokens, key: String, look: Look, layer: &mut Vec<El>, (menu, siblings): (&str, &[Dismiss])) -> El {
        let c = &t.colors;
        let Look { touch, panel } = look;
        let ink = if self.destructive {
            c.destructive
        } else if self.caution {
            c.warning
        } else {
            c.foreground
        };
        let glyph_ink = if panel && !self.destructive && !self.caution { c.muted_foreground } else { ink };
        // A panel row that is off fades its name only: the reason beside or under it stays legible.
        let fade = panel && self.disabled;
        let (ink, glyph_ink) = if fade { (ink.alpha(0.5), glyph_ink.alpha(0.5)) } else { (ink, glyph_ink) };
        let (px, gap) = if panel { (PANEL_ROW_PX, 10.0) } else { (8.0, 8.0) };
        let role = if self.picked.is_some() {
            "menuitemradio"
        } else if self.checked.is_some() || self.switch.is_some() {
            "menuitemcheckbox"
        } else {
            "menuitem"
        };
        let lane = self.checked.is_some();
        // The web mirror names a menu row from this label and drops the words inside it.
        // A badge has to be part of the name, or a reader never hears it.
        let name = match &self.badge {
            Some(badge) => format!("{} {}", self.label, badge),
            None => self.label.clone(),
        };
        let mut e = row()
            .key(key.clone())
            .role(role)
            .label(name)
            .min_h(if touch {
                crate::pointer::TOUCH_TARGET
            } else if panel && self.description.is_some() {
                PANEL_ROW_TALL
            } else {
                32.0
            })
            .pt(6.0)
            .pb(6.0)
            .pr(px)
            .pl(if lane {
                32.0
            } else if self.inset > 0.0 {
                px + self.inset + gap
            } else {
                px
            })
            .items_center()
            .radius(if panel { PANEL_ROW_RADIUS } else { 8.0 })
            .focus_highlight(if self.destructive { c.destructive.alpha(0.1) } else { c.foreground.alpha(MENU_HIGHLIGHT) })
            .press(if self.destructive { c.destructive.alpha(0.06) } else { c.foreground.alpha(0.04) })
            .focusable(!self.disabled)
            .disabled(self.disabled);
        if let Some(on) = self.picked {
            e = e.checked(on);
            if on {
                e = e.fill(c.foreground.alpha(MENU_PICKED));
            }
        }
        if let Some(on) = self.checked {
            e = e.checked(on);
            let tick = theme::icons::named("Check").expect("bundled icon");
            e = e.child(
                el().key("indicator")
                    .absolute(8.0, 0.0)
                    .h_full()
                    .w(14.0)
                    .center()
                    .a11y_hidden()
                    .child(icon(tick, 14.0).color(ink).opacity(if on { 1.0 } else { 0.0 })),
            );
        }
        if let Some(leading) = self.leading {
            e = e.child(leading.key("icon").mr(gap).a11y_hidden());
        } else if let Some(glyph) = self.icon {
            e = e.child(icon(glyph, 14.0).key("icon").mr(gap).color(glyph_ink).a11y_hidden());
        }
        // The label is content-sized, not a zero-basis grow item, so a menu sized to its rows
        // grows to the whole label; a fixed-width menu cuts it with "…" inside its edge. The
        // spacer after it pushes a shortcut to the row's end (`ml-auto`).
        let label = text(self.label).key("label").font(small(touch)).color(ink).shrink().truncate();
        let detail_ink = if self.picked == Some(true) { c.foreground } else { c.muted_foreground };
        e = match self.description {
            Some(d) => e.description(d.clone()).child(
                col()
                    .key("label-stack")
                    .shrink()
                    .min_w(0.0)
                    .child(label)
                    .child(text(d).key("description").font(small(touch)).color(detail_ink).wrap_anywhere().a11y_hidden()),
            ),
            None => e.child(label),
        };
        e = e.child(el().key("label-space").grow(1.0));
        if let Some(on) = self.switch {
            let mark = crate::base::Switch::new(on).size(crate::base::SwitchSize::Sm).decorative().build(t);
            e = e.checked(on).child(row().key("switch").pl(16.0).a11y_hidden().child(mark));
        }
        if let Some(s) = self.shortcut {
            e = e.child(text(s).key("shortcut").font(small(touch)).color(c.muted_foreground).pl(16.0).a11y_hidden());
        }
        if let Some(s) = self.badge {
            e = e.child(text(s).key("badge").font(small(touch)).color(c.muted_foreground).pl(16.0));
        }
        let opens = self.submenu.is_some();
        if let Some(sub) = self.submenu {
            let chevron = theme::icons::named("ChevronRight").expect("bundled icon");
            e = e.expanded(sub.open).child(row().key("chevron").pl(16.0).a11y_hidden().child(icon(chevron, 14.0).color(c.muted_foreground)));
            if sub.open {
                e = e.fill(c.foreground.alpha(MENU_HIGHLIGHT));
                // Left on this row closes its open submenu.
                if let Some(back) = &sub.back {
                    e = e.chain_on_key_handler(back(None));
                }
                let mut deeper = Vec::new();
                let mut sub = sub.touch(touch);
                sub.panel |= panel;
                // Beside its row nothing else cuts it to the window, and the rows past the edge are out of reach.
                if let Some(window) = super::window_height() {
                    let room = window - 2.0 * WINDOW_EDGE;
                    sub.max_height = Some(sub.max_height.map_or(room, |h| h.min(room)));
                }
                let (placement, beside) = match sub.placement {
                    _ if !fits_beside(menu, sub.width.unwrap_or(sub.min_width)) => (Placement::BottomEnd, key.clone()),
                    Placement::RightEnd => (Placement::RightEnd, menu.to_owned()),
                    _ => (Placement::RightStart, key.clone()),
                };
                let surface = sub.surface(t, placement, &mut deeper, Some(&key));
                layer.push(anchor(surface, &beside, placement, SUBMENU_GAP));
                layer.extend(deeper);
            }
        }
        if let Some(h) = self.help {
            e = e.help(h);
        }
        // Resting on this row closes a sibling's open submenu, and opens this row's own.
        let hover_opens = opens && (self.select.is_some() || self.hover_open.is_some()) && !self.disabled;
        if hover_opens || !siblings.is_empty() {
            e = e.hover_delays(SUBMENU_HOVER_DELAY, Duration::ZERO);
        }
        for sibling in siblings {
            e = e.chain_on_hover_change_handler(sibling.hover.clone()).chain_on_press(sibling.press.clone());
            if opens {
                e = e.chain_on_key_handler(sibling.right.clone());
            }
        }
        if self.disabled {
            return if fade { e } else { e.opacity(0.5) };
        }
        let own_hover = self.hover_open.is_some();
        if let (true, Some(hover)) = (opens, self.hover_open) {
            e = e.chain_on_hover_change_handler(hover);
        }
        match self.select {
            Some(select) => select(e, opens, opens && !own_hover),
            None => e,
        }
    }
}

/// `Menu::new("view-menu").label("Editor").item(..).separator().open(..).on_close(..)
/// .build(t, &mut layer, button)` returns the trigger in its anchor (`{key}-trigger`); the
/// surface is keyed `{key}-menu`. A context menu opens [`Menu::at`] the pressed point.
pub struct Menu {
    key: String,
    entries: Vec<MenuEntry>,
    open: bool,
    placement: Placement,
    width: Option<f32>,
    min_width: f32,
    max_height: Option<f32>,
    at: Option<PointerPress>,
    clear_of: Option<String>,
    name: Option<String>,
    touch: bool,
    panel: bool,
    close: Option<Close>,
    /// The same close request, for the parent menu of a submenu (a sibling row closes it).
    dismiss: Option<Dismiss>,
    /// The same close request, for Left inside a submenu or on its parent row.
    back: Option<Back>,
}

impl Menu {
    pub fn new(key: impl Into<String>) -> Menu {
        Menu {
            key: key.into(),
            entries: Vec::new(),
            open: false,
            placement: Placement::BottomStart,
            width: None,
            min_width: 128.0,
            max_height: None,
            at: None,
            clear_of: None,
            name: None,
            touch: false,
            panel: false,
            close: None,
            dismiss: None,
            back: None,
        }
    }
    /// The menu's accessible name: its trigger's text, as `aria-labelledby` gives it.
    pub fn name(mut self, n: impl Into<String>) -> Self {
        self.name = Some(n.into());
        self
    }
    /// A group label (`label-panel`, 12 px medium muted).
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.entries.push(MenuEntry::Label(l.into()));
        self
    }
    /// A muted line of prose, such as what a change does. It wraps.
    pub fn note(mut self, n: impl Into<String>) -> Self {
        self.entries.push(MenuEntry::Note(n.into()));
        self
    }
    pub fn item(mut self, i: MenuItem) -> Self {
        self.entries.push(MenuEntry::Item(Box::new(i)));
        self
    }
    pub fn separator(mut self) -> Self {
        self.entries.push(MenuEntry::Separator);
        self
    }
    /// Content that is not a row, such as `OutlineDepthMenu`'s heading-level track.
    pub fn custom(mut self, e: El) -> Self {
        self.entries.push(MenuEntry::Custom(e));
        self
    }
    pub fn open(mut self, o: bool) -> Self {
        self.open = o;
        self
    }
    /// Where it opens from its trigger. A submenu opens beside its row, or at
    /// [`Placement::RightEnd`] beside the whole parent menu with their bottoms in line.
    pub fn placement(mut self, p: Placement) -> Self {
        self.placement = p;
        self
    }
    /// Lines up with its trigger, above or below the whole element keyed `key` the trigger is in,
    /// so the menu stays by what opened it and covers none of that element. Its layer has to start
    /// at the window's corner ([`super::PANELS`], [`super::root`]'s layer).
    pub fn clear_of(mut self, key: impl Into<String>) -> Self {
        self.clear_of = Some(key.into());
        self
    }
    /// A fixed width (`w-56`); otherwise the rows set it, `min_width` at least.
    pub fn width(mut self, w: f32) -> Self {
        self.width = Some(w);
        self
    }
    /// The rows' minimum width (`min-w-56` is 224).
    pub fn min_width(mut self, w: f32) -> Self {
        self.min_width = w;
        self
    }
    /// The tallest it grows (`max-h-[min(26rem,…)]`) before it scrolls; it is never taller
    /// than the room beside its trigger.
    pub fn max_height(mut self, h: f32) -> Self {
        self.max_height = Some(h);
        self
    }
    /// The phone form: 44 px rows with 15 px labels. A coarse pointer
    /// ([`crate::pointer::coarse`]) turns it on by itself.
    pub fn touch(mut self, touch: bool) -> Self {
        self.touch = touch;
        self
    }
    /// The composer's panel look; its submenus take it too.
    pub fn panel(mut self) -> Self {
        self.panel = true;
        self
    }
    /// A context menu: opens at the window point a secondary press (or Shift+F10) gave.
    pub fn at(mut self, p: Option<PointerPress>) -> Self {
        self.open = p.is_some();
        self.at = p;
        self
    }
    /// Closes the menu: Escape and a press outside. On a submenu it is what closes it when the
    /// pointer rests on another row of its parent (a submenu is not modal: Escape there closes
    /// the whole menu, as in Radix).
    pub fn on_close<S: 'static>(mut self, f: impl Fn(&mut S) + Clone + 'static) -> Self {
        self.dismiss = Some(Dismiss::new(f.clone()));
        self.back = Some(back(f.clone()));
        self.close = Some(Close::new(f));
        self
    }

    /// The menu's surface, growing in from the corner nearest its trigger at `placement`; a
    /// submenu's (`parent`: the row that opened it) is not modal, so its parent's rows keep taking
    /// the pointer while it is open, and Left on its rows closes it.
    fn surface(self, t: &Tokens, placement: Placement, layer: &mut Vec<El>, parent: Option<&str>) -> El {
        let nested = parent.is_some();
        let left = parent.zip(self.back.as_ref()).map(|(parent, back)| back(Some(parent.to_owned())));
        let c = &t.colors;
        let key = self.key;
        let look = Look { touch: self.touch || crate::pointer::coarse(), panel: self.panel };
        let frame_key = format!("{key}-menu");
        let mut frame = col()
            .key(frame_key.clone())
            .role("menu")
            .focus_group()
            .min_w(self.min_width)
            .items_stretch()
            .shrink()
            .min_h(0.0);
        // The rows scroll inside the surface, so its bar lies over them and its shadow is not cut.
        let mut rows = col()
            .key("rows")
            .padding(if look.panel { PANEL_PAD } else { 5.0 })
            .items_stretch()
            .shrink()
            .min_h(0.0)
            .scroll(rune::ScrollSpec { stick_bottom: false });
        if let Some(w) = self.width {
            frame = frame.w(w);
        }
        if let Some(h) = self.max_height {
            frame = frame.max_h(h);
        }
        if let Some(n) = self.name {
            frame = frame.label(n);
        }
        // One submenu at a time needs each one's close request: without it a sibling row cannot
        // close it, and hovering down the menu stacks every submenu it passes.
        debug_assert!(
            self.entries.iter().filter(|e| matches!(e, MenuEntry::Item(item) if item.submenu.is_some())).count() < 2
                || self.entries.iter().all(|e| match e {
                    MenuEntry::Item(item) => item.submenu.as_ref().is_none_or(|sub| sub.dismiss.is_some()),
                    _ => true,
                }),
            "menu {key}: a submenu beside another needs Menu::on_close, or they stack"
        );
        // The open submenus' close requests, by entry, for their siblings' rows.
        let open_subs: Vec<(usize, Dismiss)> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, entry)| match entry {
                MenuEntry::Item(item) => item.submenu.as_ref().filter(|sub| sub.open).and_then(|sub| sub.dismiss.clone()).map(|d| (i, d)),
                _ => None,
            })
            .collect();
        for (i, entry) in self.entries.into_iter().enumerate() {
            rows = rows.child(match entry {
                MenuEntry::Label(l) if look.panel => panel_label(t, l, look.touch).key(format!("label{i}")),
                MenuEntry::Label(l) => crate::paint::pad(row(), [8.0, 8.0, 4.0, 8.0])
                    .key(format!("label{i}"))
                    .child(text(l).font(label_font(look.touch)).color(c.muted_foreground)),
                MenuEntry::Note(n) => crate::paint::pad(col(), [4.0, PANEL_ROW_PX, 6.0, PANEL_ROW_PX])
                    .key(format!("note{i}"))
                    .child(text(n).font(small(look.touch)).color(c.muted_foreground).wrap_anywhere()),
                MenuEntry::Separator if look.panel => panel_divider(t).key(format!("sep{i}")),
                MenuEntry::Separator => el().key(format!("sep{i}")).h(0.5).mt(4.0).mb(4.0).ml(-4.0).mr(-4.0).fill(c.border).role("separator"),
                MenuEntry::Item(item) => {
                    let siblings: Vec<Dismiss> = open_subs.iter().filter(|(at, _)| *at != i).map(|(_, d)| d.clone()).collect();
                    let row = item.build(t, format!("{key}-item{i}"), look, layer, (&frame_key, &siblings));
                    match &left {
                        Some(left) => row.chain_on_key_handler(left.clone()),
                        None => row,
                    }
                }
                MenuEntry::Custom(e) => e,
            });
        }
        let frame = frame.child(rows.thin_bar(t));
        let frame = animate(popover_surface(t, frame, 12.0), OverlayMotion::Popper { anchor: placement_anchor(placement) }, t);
        match self.close {
            Some(close) if !nested => close.surface(frame),
            _ => frame,
        }
    }

    pub fn build(self, t: &Tokens, layer: &mut Vec<El>, trigger: El) -> El {
        let anchor_key = format!("{}-trigger", self.key);
        let context = self.at.is_some();
        let trigger = row().key(anchor_key.clone()).child(if context { trigger } else { trigger.expanded(self.open) });
        if !self.open {
            return trigger;
        }
        // The trigger's width across, the cleared element's height down.
        let clear = self.clear_of.as_ref().and_then(|key| {
            let (x, w) = rune::memo::window_layout_with(&anchor_key, |[x, _, w, _]| (x, w))?;
            let (y, h) = rune::memo::window_layout_with(key, |[_, y, _, h]| (y, h))?;
            Some([x, y, w, h])
        });
        let (anchor_to, gap) = match (self.at, clear) {
            (Some(p), _) => {
                let point = format!("{}-point", self.key);
                layer.push(el().key(point.clone()).absolute(p.x, p.y).size(0.0, 0.0));
                (point, 0.0)
            }
            (None, Some([x, y, w, h])) => {
                let span = format!("{}-span", self.key);
                layer.push(el().key(span.clone()).absolute(x, y).size(w, h));
                (span, 4.0)
            }
            (None, None) => (anchor_key.clone(), 4.0),
        };
        let placement = if context { Placement::BottomStart } else { self.placement };
        // Submenus anchor to rows inside this surface, so they mount after it.
        let mut subs = Vec::new();
        let surface = self.surface(t, placement, &mut subs, None).focus_return(&anchor_key);
        layer.push(anchor(surface, &anchor_to, placement, gap));
        layer.extend(subs);
        trigger
    }

    /// The open surface anchored to an element another view already drew (a menu whose state
    /// lives above the trigger's view). Escape and a press outside close it through `on_close`.
    pub fn overlay(self, t: &Tokens, layer: &mut Vec<El>, anchor_to: &str) {
        if !self.open {
            return;
        }
        let placement = self.placement;
        let mut subs = Vec::new();
        let surface = self.surface(t, placement, &mut subs, None).focus_return(anchor_to);
        layer.push(anchor(surface, anchor_to, placement, 4.0));
        layer.extend(subs);
    }
}
