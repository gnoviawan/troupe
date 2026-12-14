//! The marks after a browser tab's label (`BrowserTabInline` in `workspace/tabs/browser-tab.tsx`).

use model::workspace::Tab;

use crate::State;

impl State {
    /// Agent while an agent drives the tab, with a Stop for its session until that is stopped
    /// (`useAgentTabSession`, `useSessionBrowserStopped`, the state the chat's Stop strip
    /// reads), else Annotating.
    pub(crate) fn browser_tab_mark(&self, tab: &Tab) -> ui::workspace::BrowserTab {
        let Tab::Browser { browser_tab_id, .. } = tab else {
            return ui::workspace::BrowserTab::default();
        };
        let state = self.browser.session.tabs.get(browser_tab_id);
        let control = &self.browser.control;
        let stop = control
            .agent_tab_session(browser_tab_id)
            .filter(|session| !control.is_session_stopped(session))
            .map(|session| ui::workspace::TabStop { session: session.to_owned(), pending: self.browser_stop_pending(session) });
        ui::workspace::BrowserTab {
            agent: state.and_then(|tab| tab.agent_controlled).unwrap_or(false),
            annotating: state.is_some_and(|tab| tab.annotate_mode),
            stop,
        }
    }
}
