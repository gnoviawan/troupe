//! The tabs of a member's About page, and the strip that has them.

use crate::State;

/// The About tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum AboutTab {
    #[default]
    Job,
    Brain,
    Abilities,
    Routines,
    Initiative,
    Memory,
}

impl AboutTab {
    pub(crate) const ALL: [AboutTab; 6] = [
        AboutTab::Job,
        AboutTab::Brain,
        AboutTab::Abilities,
        AboutTab::Routines,
        AboutTab::Initiative,
        AboutTab::Memory,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            AboutTab::Job => "Job",
            AboutTab::Brain => "Brain",
            AboutTab::Abilities => "Abilities",
            AboutTab::Routines => "Routines",
            AboutTab::Initiative => "Initiative",
            AboutTab::Memory => "Memory and files",
        }
    }

    /// The tab's key in the strip.
    pub(super) fn key(self) -> String {
        format!("crew-about-tab-{}", self.label().to_lowercase().replace(' ', "-"))
    }
}

impl State {
    /// The strip shows the picked tab in its middle, whoever picked it: a phone has room for four of
    /// them, and a page can open on the last.
    pub(crate) fn about_tab_poll(&mut self, tx: &mut rune::Tx) {
        self.about_saved_wake(tx);
        let now = self.about_member_id().map(|id| (id, self.crew_ui.about_tab));
        if now == self.crew_ui.tab_seen {
            return;
        }
        if let Some((_, tab)) = &now {
            tx.scroll_into_view_in(super::about::TABS, tab.key());
        }
        self.crew_ui.tab_seen = now;
    }

    /// Where a member is set to ask first or to act without asking.
    pub(crate) fn open_member_brain(&mut self, member: &str) {
        self.open_crew_member(member);
        self.open_crew_about(member);
        self.select_about_tab(AboutTab::Brain);
    }
}
