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

use rune::{El, PointerPress, col, el, icon, row, text};
use theme::Tokens;

use super::floating::{Placement, anchor};
use super::{Close, OverlayMotion, animate, placement_anchor, popover_surface};
use crate::type_::{LABEL_SECTION, TEXT_TOUCH, TEXT_XS};

/// The row highlight the pointer and the arrow keys share, in `foreground`: 6 %, the project's
/// one hover wash, under the 10 % picked fill.
pub const MENU_HIGHLIGHT: f32 = 0.06;
/// The fill under a picked row ([`MenuItem::picked`]), which the highlight lays over.
pub const MENU_PICKED: f32 = 0.1;

pub enum MenuEntry {
    Label(String),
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
    disabled: bool,
    submenu: Option<Box<Menu>>,
    /// Binds the row's pick; `true` when the row opens a submenu, so Right picks it too.
    select: Option<Box<dyn FnOnce(El, bool) -> El>>,
    help: Option<String>,
    description: Option<String>,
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
            disabled: false,
            submenu: None,
            select: None,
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
    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }
    /// Opens `menu` beside this row; this row's `on_select` opens it.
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
        self.select = Some(Box::new(move |e: El, opens: bool| {
            let e = if opens {
                let open = f.clone();
                e.chain_on_key(move |s: &mut S, k: &rune::KeyEvent, tx: &mut rune::Tx| {
                    let plain = !k.mods.shift && !k.mods.cmd && !k.mods.ctrl && !k.mods.alt;
                    if k.key == rune::Key::Right && plain {
                        open(s, tx);
                        return true;
                    }
                    false
                })
            } else {
                e
            };
            e.on_press(move |s: &mut S, tx: &mut rune::Tx| f(s, tx))
        }));
        self
    }

    fn build(self, t: &Tokens, key: String, touch: bool, layer: &mut Vec<El>) -> El {
        let c = &t.colors;
        let ink = if self.destructive { c.destructive } else { c.foreground };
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
            .min_h(if touch { crate::pointer::TOUCH_TARGET } else { 32.0 })
            .pt(6.0)
            .pb(6.0)
            .pr(8.0)
            .pl(if lane { 32.0 } else { 8.0 })
            .items_center()
            .radius(8.0)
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
        // A described row tops its glyph to the label line (`self-start pt-0.5`).
        let described = self.description.is_some();
        if let Some(leading) = self.leading {
            e = e.child(leading.key("icon").mr(8.0).a11y_hidden());
        } else if let Some(glyph) = self.icon {
            let glyph = icon(glyph, 14.0).key("icon").mr(8.0).color(ink).a11y_hidden();
            e = e.child(if described { glyph.self_start().mt(1.0) } else { glyph });
        }
        // The label is content-sized, not a zero-basis grow item, so a menu sized to its rows
        // grows to the whole label; a fixed-width menu cuts it with "…" inside its edge. The
        // spacer after it pushes a shortcut to the row's end (`ml-auto`).
        let label = text(self.label).key("label").font(if touch { TEXT_TOUCH } else { TEXT_XS }).color(ink).shrink().truncate();
        e = match self.description {
            Some(d) => e.description(d.clone()).child(
                col()
                    .key("label-stack")
                    .shrink()
                    .min_w(0.0)
                    .child(label)
                    .child(text(d).key("description").font(TEXT_XS).color(c.muted_foreground).truncate().a11y_hidden()),
            ),
            None => e.child(label),
        };
        e = e.child(el().key("label-space").grow(1.0));
        if let Some(on) = self.switch {
            let mark = crate::base::Switch::new(on).size(crate::base::SwitchSize::Sm).decorative().build(t);
            e = e.checked(on).child(row().key("switch").pl(16.0).a11y_hidden().child(mark));
        }
        if let Some(s) = self.shortcut {
            e = e.child(text(s).key("shortcut").font(TEXT_XS).color(c.muted_foreground).pl(16.0).a11y_hidden());
        }
        if let Some(s) = self.badge {
            e = e.child(text(s).key("badge").font(TEXT_XS).color(c.muted_foreground).pl(16.0));
        }
        let opens = self.submenu.is_some();
        if let Some(sub) = self.submenu {
            let chevron = theme::icons::named("ChevronRight").expect("bundled icon");
            e = e.expanded(sub.open).child(row().key("chevron").pl(16.0).a11y_hidden().child(icon(chevron, 14.0).color(c.muted_foreground)));
            if sub.open {
                e = e.fill(c.foreground.alpha(MENU_HIGHLIGHT));
                let mut deeper = Vec::new();
                let sub = sub.touch(touch);
                let surface = sub.surface(t, Placement::RightStart, &mut deeper);
                layer.push(anchor(surface, &key, Placement::RightStart, 4.0));
                layer.extend(deeper);
            }
        }
        if let Some(h) = self.help {
            e = e.help(h);
        }
        if self.disabled {
            return e.opacity(0.5);
        }
        match self.select {
            Some(select) => select(e, opens),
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
    name: Option<String>,
    touch: bool,
    close: Option<Close>,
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
            name: None,
            touch: false,
            close: None,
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
    pub fn placement(mut self, p: Placement) -> Self {
        self.placement = p;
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
    /// A context menu: opens at the window point a secondary press (or Shift+F10) gave.
    pub fn at(mut self, p: Option<PointerPress>) -> Self {
        self.open = p.is_some();
        self.at = p;
        self
    }
    pub fn on_close<S: 'static>(mut self, f: impl Fn(&mut S) + Clone + 'static) -> Self {
        self.close = Some(Close::new(f));
        self
    }

    /// The menu surface, growing in from the corner nearest its trigger at `placement`.
    fn surface(self, t: &Tokens, placement: Placement, layer: &mut Vec<El>) -> El {
        let c = &t.colors;
        let key = self.key;
        let touch = self.touch || crate::pointer::coarse();
        let mut frame = col()
            .key(format!("{key}-menu"))
            .role("menu")
            .focus_group()
            .min_w(self.min_width)
            .padding(5.0)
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
        for (i, entry) in self.entries.into_iter().enumerate() {
            frame = frame.child(match entry {
                MenuEntry::Label(l) => crate::paint::pad(row(), [8.0, 8.0, 4.0, 8.0])
                    .key(format!("label{i}"))
                    .child(text(l).font(LABEL_SECTION).color(c.muted_foreground)),
                MenuEntry::Separator => el().key(format!("sep{i}")).h(0.5).mt(4.0).mb(4.0).ml(-4.0).mr(-4.0).fill(c.border).role("separator"),
                MenuEntry::Item(item) => item.build(t, format!("{key}-item{i}"), touch, layer),
                MenuEntry::Custom(e) => e,
            });
        }
        let frame = animate(popover_surface(t, frame, 12.0), OverlayMotion::Popper { anchor: placement_anchor(placement) }, t);
        match self.close {
            Some(close) => close.surface(frame),
            None => frame,
        }
    }

    pub fn build(self, t: &Tokens, layer: &mut Vec<El>, trigger: El) -> El {
        let anchor_key = format!("{}-trigger", self.key);
        let context = self.at.is_some();
        let trigger = row().key(anchor_key.clone()).child(if context { trigger } else { trigger.expanded(self.open) });
        if !self.open {
            return trigger;
        }
        let (anchor_to, gap) = match self.at {
            Some(p) => {
                let point = format!("{}-point", self.key);
                layer.push(el().key(point.clone()).absolute(p.x, p.y).size(0.0, 0.0));
                (point, 0.0)
            }
            None => (anchor_key.clone(), 4.0),
        };
        let placement = if context { Placement::BottomStart } else { self.placement };
        // Submenus anchor to rows inside this surface, so they mount after it.
        let mut subs = Vec::new();
        let surface = self.surface(t, placement, &mut subs).focus_return(&anchor_key);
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
        let surface = self.surface(t, placement, &mut subs).focus_return(anchor_to);
        layer.push(anchor(surface, anchor_to, placement, 4.0));
        layer.extend(subs);
    }
}
