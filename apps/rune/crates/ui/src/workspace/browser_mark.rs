//! A browser tab's trailing marks (`BrowserTabInline`'s `after` in `workspace/tabs/browser-tab.tsx`):
//! the "Agent" pill with the per-tab Stop (`BrowserAgentTabStop`) while an agent drives the tab,
//! else the "Annotating" pill while the user annotates it.

use model::workspace::Tab;
use rune::{El, icon, row, text};
use theme::icons as i;

use super::Request;
use super::view::Ctx;
use crate::type_::TEXT_XS_MEDIUM;

/// `BROWSER_STOP_LABEL`.
pub const STOP_LABEL: &str = "Stop agent browsing";
/// The Agent pill's tooltip.
pub const AGENT_HELP: &str = "This tab is being driven by the agent \u{2014} closing it revokes control";

/// The browser-specific chrome state the app supplies for a tab.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserTab {
    /// An agent drives the tab (`agentControlled`).
    pub agent: bool,
    /// The user annotates the tab (`annotateMode`); shown only while no agent drives it.
    pub annotating: bool,
    /// Stop for the session driving the tab, unless its browsing is already stopped.
    pub stop: Option<TabStop>,
}

/// The tab's Stop button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabStop {
    pub session: String,
    /// Its call is in flight (`pending`): the button is disabled.
    pub pending: bool,
}

/// `inline-flex h-5 rounded-full bg-primary/15 px-1.5 text-xs font-medium leading-none text-primary`.
fn pill<S: 'static>(ctx: &Ctx<'_, S>, key: String, words: &'static str) -> El {
    let c = &ctx.t.colors;
    row()
        .key(key)
        .h(20.0)
        .px(6.0)
        .radius(10.0)
        .center()
        .fill(c.primary.alpha(0.15))
        .child(text(words).font(TEXT_XS_MEDIUM).color(c.primary))
}

/// The marks after a browser tab's label, none for another kind or an idle tab.
pub(super) fn marks<S: 'static>(ctx: &Ctx<'_, S>, tab: &Tab) -> Option<El> {
    if !matches!(tab, Tab::Browser { .. }) {
        return None;
    }
    let state = (ctx.browser_tab)(tab);
    let c = &ctx.t.colors;
    let id = tab.id();
    if state.agent {
        let mut group = row()
            .key(format!("tab-browser-agent-{id}"))
            .gap(4.0)
            .items_center()
            .child(pill(ctx, format!("tab-agent-pill-{id}"), "Agent").help(AGENT_HELP));
        if let Some(stop) = state.stop {
            let lens = ctx.lens;
            let session = stop.session;
            let mut button = row()
                .key(format!("browser-agent-tab-stop-{id}"))
                .role("button")
                .label(STOP_LABEL)
                .help(STOP_LABEL)
                .size(16.0, 16.0)
                .radius(6.0)
                .center()
                .child(icon(&i::SQUARE, 10.0).color(c.destructive).a11y_hidden());
            button = if stop.pending {
                button.disabled(true).opacity(0.5).focusable(false)
            } else {
                // A press here stops the agent and leaves the tab as it was (`stopPropagation`).
                button.focusable(true).on_press(move |s: &mut S| {
                    lens(s).requests.push(Request::StopBrowserAgent { session_id: session.clone() });
                })
            };
            group = group.child(button);
        }
        return Some(group);
    }
    state.annotating.then(|| pill(ctx, format!("tab-annotating-pill-{id}"), "Annotating"))
}
