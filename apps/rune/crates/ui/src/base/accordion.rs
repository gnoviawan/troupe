//! `Accordion` (`components/ui/accordion.tsx`): stacked items split by `border` hairlines, each
//! a 56 px trigger row (16 px medium title, a chevron that turns over when open) above its
//! 14 px content. One item opens at a time in the preview (`type="single"`).
//!
//! As Radix's: the title underlines on hover, ↑/↓ move focus between triggers (wrapping) and
//! Home/End jump to the ends while every trigger stays a Tab stop; the body enters on
//! `--acc-expand` and leaves on `--acc-collapse` along `--acc-ease`, and the chevron turns on
//! `--acc-chevron`. Reduced motion shows and hides the body at once.

use rune::{El, Key, KeyEvent, Spring, Transition, Tx, col, el, icon, row, text};
use theme::Tokens;

use crate::motion::{reduced_motion, tween};
use crate::type_::{TEXT_SM, sans};

/// The trigger the arrow `key` moves focus to from trigger `at` of `n`: ↑/↓ wrap round, as
/// Radix's accordion loops, and Home/End jump to the ends. None for any other key.
pub fn roving_target(key: &Key, at: usize, n: usize) -> Option<usize> {
    if n == 0 {
        return None;
    }
    let last = n - 1;
    match key {
        Key::Up => Some(if at == 0 { last } else { at - 1 }),
        Key::Down => Some(if at >= last { 0 } else { at + 1 }),
        Key::Home => Some(0),
        Key::End => Some(last),
        _ => None,
    }
}

pub struct AccordionItem {
    title: String,
    body: Body,
    open: bool,
}

enum Body {
    Words(String),
    Holds(El),
}

impl AccordionItem {
    pub fn new(title: impl Into<String>, body: impl Into<String>) -> AccordionItem {
        AccordionItem {
            title: title.into(),
            body: Body::Words(body.into()),
            open: false,
        }
    }
    /// An item whose content is `body` instead of a line of text.
    pub fn holding(title: impl Into<String>, body: El) -> AccordionItem {
        AccordionItem { title: title.into(), body: Body::Holds(body), open: false }
    }
    pub fn open(mut self, o: bool) -> Self {
        self.open = o;
        self
    }
}

pub struct Accordion {
    items: Vec<AccordionItem>,
}

impl Accordion {
    pub fn new(items: Vec<AccordionItem>) -> Accordion {
        Accordion { items }
    }

    /// The accordion; item `i`'s trigger is keyed `"{key}/{i}"`, and pressing it calls
    /// `on_toggle(state, i)`.
    pub fn build<S: 'static>(
        self,
        t: &Tokens,
        key: &str,
        on_toggle: impl Fn(&mut S, usize) + Clone + 'static,
    ) -> El {
        let c = &t.colors;
        let chevron = theme::icons::named("ChevronDown").expect("bundled icon");
        let reduced = reduced_motion();
        let n = self.items.len();
        let ms = |v: f32| v / 1000.0;
        // `transition-transform duration-[var(--acc-chevron)]`: a glyph turn takes a spring, so
        // it runs on a zero-bounce spring of the token's length.
        let chevron_turn = Spring::new(ms(t.numbers.acc_chevron).max(0.001), 0.0);
        let mut root = col().w_full();
        for (i, item) in self.items.into_iter().enumerate() {
            let toggle = on_toggle.clone();
            let base = key.to_owned();
            // `hover:underline`: a 1 px rule under the title, shown while the trigger is hovered;
            // pinned, so the row's layout doesn't move.
            let title = el()
                .shrink()
                .child(text(item.title.clone()).font(sans(16.0, 500.0, 24.0)).color(c.foreground).wrap().shrink())
                .child(
                    el().h(1.0)
                        .fill(c.foreground)
                        .pin(Some(0.0), None, Some(0.0), Some(3.0))
                        .group_opacity(0.0, 1.0)
                        .a11y_hidden(),
                );
            let trigger = row()
                .key(format!("{key}/{i}"))
                .role("button")
                .label(item.title)
                .expanded(item.open)
                .w_full()
                .py(16.0)
                .items_center()
                .justify_between()
                .gap(8.0)
                .focusable(true)
                .focus_ring(2.0, 0.0, c.focus_ring)
                .hover_group_pointer()
                .on_press(move |s: &mut S| toggle(s, i))
                .on_key(move |_: &mut S, k: &KeyEvent, tx: &mut Tx| {
                    if k.mods.shift || k.mods.cmd || k.mods.ctrl || k.mods.alt {
                        return false;
                    }
                    match roving_target(&k.key, i, n) {
                        Some(to) => {
                            tx.focus(format!("{base}/{to}"), true);
                            true
                        }
                        None => false,
                    }
                })
                .child(title)
                .child(
                    icon(chevron, 16.0)
                        .color(c.foreground)
                        .key(format!("{key}/{i}/chevron"))
                        .icon_rotation(if item.open { std::f32::consts::PI } else { 0.0 })
                        .motion(chevron_turn)
                        .a11y_hidden(),
                );
            let mut section = col()
                .w_full()
                .pb(1.0)
                .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
                .child(row().role("heading").w_full().child(trigger));
            if item.open {
                let body = match item.body {
                    Body::Words(words) => text(words).font(TEXT_SM).color(c.foreground).wrap(),
                    Body::Holds(body) => body,
                };
                let body = col().w_full().pb(16.0).child(body);
                // `animate-accordion-down` / `-up`: the body fades in place while its slot opens
                // and, on the way out, holds its slot as it closes.
                let body = if reduced {
                    body.transition(Transition::none())
                } else {
                    body.transition(Transition::opacity().hold_layout()).transition_motion(
                        tween(t.numbers.acc_expand, t.easings.acc_ease),
                        tween(t.numbers.acc_collapse, t.easings.acc_ease),
                    )
                };
                section = section.child(body);
            }
            root = root.child(section);
        }
        root
    }
}
