//! The About-page content tab strip: a horizontal row of quiet text tabs, a foreground
//! underline on the selected tab, optional counts, manual keyboard activation and horizontal
//! overflow. The component is stateless; callers own and update the selected index.

use rune::{el, row, text, El};
use theme::Tokens;

use crate::type_::sans;
use crate::CountBadge;

/// One tab in a [`ContentTabs`] strip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentTab {
    label: String,
    count: Option<u64>,
}

impl ContentTab {
    pub fn new(label: impl Into<String>) -> ContentTab {
        ContentTab {
            label: label.into(),
            count: None,
        }
    }

    #[must_use]
    pub fn count(mut self, count: u64) -> Self {
        self.count = Some(count);
        self
    }

    pub fn label(&self) -> &str {
        &self.label
    }
}

/// A stateless horizontal tab strip. `selected` is render input only: arrows rove focus, but
/// selection changes only after Enter, Space or a pointer press calls `on_select` and the
/// caller stores the index.
pub struct ContentTabs<'a> {
    label: String,
    tabs: &'a [ContentTab],
    selected: usize,
}

impl<'a> ContentTabs<'a> {
    pub fn new(
        label: impl Into<String>,
        tabs: &'a [ContentTab],
        selected: usize,
    ) -> ContentTabs<'a> {
        ContentTabs {
            label: label.into(),
            tabs,
            selected,
        }
    }

    /// The strip. Tab `i` is keyed `"{key}/{i}"`; pressing it calls `on_select(state, i)`.
    pub fn build<S: 'static>(
        self,
        t: &Tokens,
        key: &str,
        on_select: impl Fn(&mut S, usize) + Clone + 'static,
    ) -> El {
        let c = &t.colors;
        let mut strip = row()
            .key(key.to_owned())
            .role("tablist")
            .label(self.label)
            .w_full()
            .h(36.0)
            .gap(2.0)
            .scroll_x()
            .scroll_x_wheel(true)
            .focus_group()
            .no_focus_follows()
            .border_sides([0.0, 0.0, 0.5, 0.0], c.border);
        for (i, tab) in self.tabs.iter().enumerate() {
            let active = i == self.selected;
            let ink = if active {
                c.foreground
            } else {
                c.muted_foreground
            };
            let mut item = row()
                .key(Self::tab_key(key, i))
                .role("tab")
                .label(tab.label.clone())
                .checked(active)
                .focus_selected(active)
                .a11y_selected(active)
                .h(36.0)
                .px(12.0)
                .center()
                .gap(4.0)
                .focusable(true)
                .focus_ring(2.0, 0.0, c.focus_ring)
                .hover(c.foreground.alpha(0.03))
                .press(c.foreground.alpha(0.06))
                .child(
                    text(tab.label.clone())
                        .font(sans(12.0, if active { 500.0 } else { 400.0 }, 16.0))
                        .color(ink)
                        .single_line(),
                );
            if let Some(count) = tab.count {
                item = item.child(CountBadge::new(count).text_size(12.0).neutral().build(t));
            }
            if active {
                item = item.child(
                    el().pin(Some(12.0), None, Some(12.0), Some(0.0))
                        .h(1.5)
                        .radius(1.0)
                        .fill(c.foreground)
                        .a11y_hidden(),
                );
            }
            let select = on_select.clone();
            item = item.on_press(move |s: &mut S| select(s, i));
            strip = strip.child(item);
        }
        strip
    }

    pub fn tab_key(key: &str, i: usize) -> String {
        format!("{key}/{i}")
    }
}
