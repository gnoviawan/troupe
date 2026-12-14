//! A browser tab restored from the workspace record opens the page it was saved at
//! (`createTab(id, tab.url)` in `deserializePaneTree`).

use std::collections::BTreeSet;

use crate::State;

impl State {
    /// A restored tab opens its saved page the first time it is shown, so a background tab
    /// costs no host tab until then. True when one opened.
    pub(super) fn open_restored_pages(&mut self, visible: &BTreeSet<String>) -> bool {
        let mut opened = false;
        for id in visible {
            let ready = self.browser.panes.get(id).is_some_and(|rt| rt.host_tab_id.is_none() && !rt.opening);
            let Some(url) = self.browser.restored.get(id).cloned().filter(|_| ready) else { continue };
            self.browser.restored.remove(id);
            log::info!("[browser] opening a restored tab at its saved page");
            self.browser_open_user_url(id, &url);
            opened = true;
        }
        opened
    }
}
