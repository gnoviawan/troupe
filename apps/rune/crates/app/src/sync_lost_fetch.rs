//! HTTP requests a replaced link took with it. Their answers never come, so an owner that
//! waits for one would wait forever. Runs once the new link is in place and before `begin`,
//! which sends requests of its own.

use model::explorer::{Effect, Listing};

use crate::State;
use crate::host::Fetch;

impl State {
    /// Reads go out again on the new link. A command that may have run frees its button.
    pub(crate) fn fetches_link_replaced(&mut self) {
        let mut lost = 0;
        // `begin` asks for the shells again.
        if self.settings_ui.shells_loading {
            self.settings_ui.shells = None;
            self.settings_ui.shells_loading = false;
            lost += 1;
        }
        if std::mem::take(&mut self.settings_ui.time_limits_reading) {
            lost += 1;
        }
        for root in std::mem::take(&mut self.session.composer.skills_loading) {
            self.session.composer.skills.remove(&root);
            self.fetch_skills_for(root);
            lost += 1;
        }
        for draft in self.session.composer.drafts.values_mut() {
            lost += usize::from(std::mem::take(&mut draft.factory_key_saving));
            lost += usize::from(std::mem::take(&mut draft.mention_search.pending));
        }
        let explorer = &mut self.session.explorer;
        for (dir, listing) in &explorer.tree.listings {
            let read = Effect::List(dir.clone());
            if matches!(listing, Listing::Loading) && !explorer.effects.contains(&read) {
                explorer.effects.push(read);
                lost += 1;
            }
        }
        lost += usize::from(explorer.tree.search.rerun_lost(self.now * 1000.0));
        if !self.session.chat.factory_key.is_empty()
            && let Some(host) = &mut self.session.host
        {
            host.fetch("/acp/factory-key".to_owned(), Fetch::FactoryKey);
            lost += 1;
        }
        lost += self.history_link_replaced();
        lost += self.canvas_link_replaced();
        lost += self.strips_link_replaced();
        if lost > 0 {
            log::warn!("[app] the link was replaced with {lost} request(s) unanswered; reads go again");
        }
    }
}
