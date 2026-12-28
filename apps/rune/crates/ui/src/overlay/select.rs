//! `Select` (`components/ui/select.tsx`): a 40 px field-styled trigger (`combobox`), 32 px in
//! settings (`SettingsSelect`'s `h-8`) and 44 px on a phone, that opens a `listbox` under it on
//! the menu surface, as wide as the trigger and at most 384 px tall (it scrolls past that), its
//! picked option on the `foreground/10` fill, no tick. Up and Down move, Return picks, Escape
//! closes; the listbox opens on the picked option and grows in from the trigger.

use std::rc::Rc;

use rune::{El, col, icon, row, text};
use theme::Tokens;

use crate::ThinBar as _;
use super::floating::{Placement, anchor};
use super::menu::{MENU_HIGHLIGHT, MENU_PICKED};
use super::{Close, OverlayMotion, animate, placement_anchor, popover_surface};
use crate::type_::{LABEL_SECTION, TEXT_SM, TEXT_TOUCH, TEXT_XS, sans};

/// The tallest the listbox grows before it scrolls (`max-h-96`).
pub const LISTBOX_MAX_H: f32 = 384.0;

type Pick = Rc<dyn Fn(El, usize) -> El>;

/// `Select::new("branch", &["main", "dev"]).value(Some(0)).label("Branch").width(224.0)
/// .open(..).on_open(..).on_pick(..).on_close(..).build(t, &mut layer)`. The trigger is keyed
/// `{key}-trigger`, the listbox `{key}-listbox`.
pub struct Select {
    key: String,
    options: Vec<String>,
    value: Option<usize>,
    placeholder: String,
    label: String,
    group: Option<String>,
    width: f32,
    height: Option<f32>,
    text_size: Option<f32>,
    wrap_options: bool,
    disabled: bool,
    touch: bool,
    open: bool,
    toggle: Option<Box<dyn FnOnce(El) -> El>>,
    pick: Option<Pick>,
    close: Option<Close>,
}

impl Select {
    pub fn new(key: impl Into<String>, options: &[&str]) -> Select {
        Select {
            key: key.into(),
            options: options.iter().map(|o| (*o).to_owned()).collect(),
            value: None,
            placeholder: String::new(),
            label: String::new(),
            group: None,
            width: 224.0,
            height: None,
            text_size: None,
            wrap_options: false,
            disabled: false,
            touch: false,
            open: false,
            toggle: None,
            pick: None,
            close: None,
        }
    }
    pub fn value(mut self, v: Option<usize>) -> Self {
        self.value = v;
        self
    }
    pub fn placeholder(mut self, p: impl Into<String>) -> Self {
        self.placeholder = p.into();
        self
    }
    /// The trigger's accessible name (`aria-label`).
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = l.into();
        self
    }
    /// A label over the options (`SelectLabel`).
    pub fn group(mut self, g: impl Into<String>) -> Self {
        self.group = Some(g.into());
        self
    }
    pub fn width(mut self, w: f32) -> Self {
        self.width = w;
        self
    }
    /// The trigger's height; unset keeps 40 (touch stays 44). Settings selects use 32, as
    /// `SettingsSelect`'s `h-8`.
    pub fn height(mut self, h: f32) -> Self {
        self.height = Some(h);
        self
    }
    /// The trigger's text size; unset keeps 14 (touch stays 15).
    pub fn text_size(mut self, size: f32) -> Self {
        self.text_size = Some(size);
        self
    }
    /// Bound the listbox to the trigger (and window) width and wrap long option text instead of
    /// truncating to a single line.
    pub fn wrap_options(mut self, wrap: bool) -> Self {
        self.wrap_options = wrap;
        self
    }
    /// The phone form: a full-width 44 px trigger and 44 px options with 15 px text;
    /// `width` then only floors the listbox.
    pub fn touch(mut self, touch: bool) -> Self {
        self.touch = touch;
        self
    }
    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }
    pub fn open(mut self, o: bool) -> Self {
        self.open = o;
        self
    }
    /// A press on the trigger.
    pub fn on_open<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.toggle = Some(Box::new(move |e: El| e.on_press(f)));
        self
    }
    /// An option picked, by index. The handler also closes the listbox.
    pub fn on_pick<S: 'static>(mut self, f: impl Fn(&mut S, usize) + Clone + 'static) -> Self {
        self.pick = Some(Rc::new(move |e: El, i| {
            let f = f.clone();
            e.on_press(move |s: &mut S| f(s, i))
        }));
        self
    }
    pub fn on_close<S: 'static>(mut self, f: impl Fn(&mut S) + Clone + 'static) -> Self {
        self.close = Some(Close::new(f));
        self
    }

    pub fn build(self, t: &Tokens, layer: &mut Vec<El>) -> El {
        let c = &t.colors;
        let trigger_key = format!("{}-trigger", self.key);
        let shown = self.value.and_then(|i| self.options.get(i));
        let (value, ink) = match shown {
            Some(v) => (v.clone(), c.foreground),
            None => (self.placeholder.clone(), c.muted_foreground),
        };
        let chevron = theme::icons::named("ChevronDown").expect("bundled icon");
        let trigger = row()
            .key(trigger_key.clone())
            .role("combobox")
            .label(self.label.clone())
            .expanded(self.open);
        let trigger = if self.touch { trigger.w_full() } else { trigger.w(self.width) };
        let trigger = if self.wrap_options { trigger.min_w(0.0).gap(8.0) } else { trigger };
        let font = match (self.touch, self.text_size) {
            (true, _) => TEXT_TOUCH,
            (false, None) => TEXT_SM,
            (false, Some(size)) => sans(size, 400.0, 20.0),
        };
        let mut trigger = trigger
            .h(if self.touch { 44.0 } else { self.height.unwrap_or(40.0) })
            .pl(13.0)
            .pr(13.0)
            .items_center()
            .justify_between()
            .radius(8.0)
            .fill(c.card)
            .border(1.0, if self.disabled { c.border } else { c.field_border })
            .focusable(!self.disabled)
            .focus_ring(2.0, 0.0, c.focus_ring)
            .child(text(value).key("value").font(font).color(ink).truncate().shrink())
            .child(icon(chevron, 16.0).color(c.foreground).opacity(0.5).a11y_hidden());
        if self.disabled {
            trigger = trigger.disabled(true).opacity(0.5);
        } else {
            // A wash comes in under the pointer; a press deepens it.
            trigger = trigger.hover(c.foreground.alpha(0.04)).press(c.foreground.alpha(0.04));
            if let Some(toggle) = self.toggle {
                trigger = toggle(trigger);
            }
        }
        let (Some(close), true) = (self.close, self.open && !self.disabled) else { return trigger };
        let mut list = col()
            .key(format!("{}-listbox", self.key))
            .role("listbox")
            .label(self.label)
            .focus_group()
            .items_stretch()
            .max_h(LISTBOX_MAX_H)
            .min_h(0.0);
        // The options scroll inside the surface, so its bar lies over them and its shadow is not cut.
        let mut options = col()
            .key("options")
            .padding(5.0)
            .items_stretch()
            .shrink()
            .min_h(0.0)
            .scroll(rune::ScrollSpec { stick_bottom: false });
        list = if self.wrap_options {
            // Match the trigger's laid-out width (Radix's `--radix-select-trigger-width`),
            // clamped inside the overlay viewport's 8 px window margins.
            let trigger_w = rune::memo::layout_size(&trigger_key).map(|[w, _]| w).filter(|w| *w > 0.0);
            let avail_w = rune::memo::layout_size("overlay-root").map(|[w, _]| (w - 16.0).max(0.0)).filter(|w| *w > 0.0);
            let mut list_w = trigger_w.unwrap_or(self.width);
            if let Some(avail) = avail_w {
                list_w = list_w.min(avail);
            }
            list.w(list_w).min_w(0.0)
        } else {
            list.min_w(self.width + 2.0)
        };
        if let Some(g) = self.group {
            let mut group_text = text(g).font(LABEL_SECTION).color(c.muted_foreground);
            if self.wrap_options {
                group_text = group_text.wrap_anywhere().grow(1.0).min_w(0.0);
            }
            options = options.child(crate::paint::pad(row(), [8.0, 8.0, 4.0, 8.0]).key("group").child(group_text));
        }
        for (i, option) in self.options.into_iter().enumerate() {
            let picked = self.value == Some(i);
            let opt_font = if self.touch { TEXT_TOUCH } else { TEXT_XS };
            let mut row_el = row()
                .key(format!("option{i}"))
                .role("option")
                .label(option.clone())
                .min_h(if self.touch { 44.0 } else { 32.0 })
                .pr(8.0)
                .pl(8.0)
                .radius(8.0)
                .focus_highlight(c.foreground.alpha(MENU_HIGHLIGHT))
                .focusable(true)
                .focus_selected(picked);
            if picked {
                row_el = row_el.fill(c.foreground.alpha(MENU_PICKED));
            }
            row_el = if self.wrap_options {
                let pad_y = if self.touch { 12.0 } else { 8.0 };
                row_el
                    .w_full()
                    .pt(pad_y)
                    .pb(pad_y)
                    .items_start()
                    .child(text(option).font(opt_font).color(c.foreground).wrap_anywhere().grow(1.0).min_w(0.0))
            } else {
                row_el
                    .pt(6.0)
                    .pb(6.0)
                    .items_center()
                    .child(text(option).font(opt_font).color(c.foreground).truncate().shrink())
            };
            if let Some(pick) = &self.pick {
                row_el = pick(row_el, i);
            }
            options = options.child(row_el);
        }
        let list = list.child(options.thin_bar(t));
        let grow = OverlayMotion::Popper { anchor: placement_anchor(Placement::BottomStart) };
        let list = close.surface(animate(popover_surface(t, list, 12.0), grow, t)).focus_return(&trigger_key);
        layer.push(anchor(list, &trigger_key, Placement::BottomStart, 4.0));
        trigger
    }
}
