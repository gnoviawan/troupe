//! What the hire and edit form holds until it is saved.

use rune::TextEdit;

use super::members::{UNFINISHED, UNFINISHED_DETAIL};

pub struct Editor {
    pub id: Option<String>,
    pub name: TextEdit,
    pub title: TextEdit,
    pub model: TextEdit,
    pub role: TextEdit,
    /// The role text the sheet opened with. An edit sends `role` only when it differs.
    pub role_opened: String,
    /// The sheet opened with only the start of ROLE.md, so its role is never sent.
    pub role_locked: bool,
    pub agent: String,
    pub face: model::crew_face::Face,
    /// The user chose the face, so a job card leaves it alone.
    pub face_picked: bool,
    /// The face the sheet opened with. An edit saves the face only when it differs, so an
    /// untouched teammate keeps the avatar value the host has.
    pub face_opened: model::crew_face::Face,
    /// The job card the hire started from, for the page's title bar and selected card.
    pub job: Option<&'static str>,
    /// What a hire starts from.
    pub start: super::code_hire::Start,
    /// The sub-agent profile a hire copies.
    pub profile: Option<model::crew_profile::Profile>,
    /// The role shows as the teammate reads it, not as Markdown to edit.
    pub preview: bool,
    /// The form is on the page over Code's panes, so its chat opens there too.
    pub in_code: bool,
    /// Registry ids of the apps a hire starts with. An edit leaves apps to Abilities.
    pub apps: Vec<String>,
    /// A hire that acts without asking ("Just do it").
    pub allow: bool,
    /// The thinking level picked for a hire: the agent's option and its value.
    pub thinking: Option<(String, String)>,
    /// Ids of the members a hire may ask.
    pub can_ask: Vec<String>,
    /// The id of a hire on its way. It stays after a lost link: the hire may have landed.
    pub sent: Option<String>,
    pub error: Option<String>,
    pub suggestion: Option<String>,
    pub saving: bool,
}

impl Editor {
    /// Pick the agent the member runs on. Reselecting the agent already there keeps a custom
    /// model; only a real agent change returns the model to the new agent's default.
    pub(crate) fn pick_agent(&mut self, agent: &str) {
        if self.agent == agent {
            return;
        }
        self.agent = agent.to_owned();
        self.model = TextEdit::new("");
        self.thinking = None;
    }

    /// Why a device that may not approve cannot hire them. A copied mode is never why: only one
    /// known to ask first is copied.
    pub(super) fn hire_refused(&self) -> Option<&'static str> {
        if self.id.is_some() {
            return None;
        }
        Some(if self.allow {
            "This device cannot let a teammate act without asking. Pick Ask me first, or hire from a device that can approve."
        } else {
            "This device cannot approve, so it cannot hire a teammate who might act without asking you. Hire from a device that can approve."
        })
    }

    /// The link closed under the form. A save on its way may have landed.
    pub(crate) fn link_lost(&mut self) {
        if std::mem::take(&mut self.saving) {
            self.error = Some(format!("{UNFINISHED}. {UNFINISHED_DETAIL}"));
        }
    }

    /// Clip ROLE.md input to the host's byte cap, keeping whole characters and the undo run.
    pub(crate) fn clip_role(&mut self) {
        let clipped = {
            let clipped = model::crew::clip_role_bytes(&self.role.text);
            (clipped.len() != self.role.text.len()).then(|| clipped.to_owned())
        };
        if let Some(clipped) = clipped {
            self.role.amend_text(clipped);
        }
    }
}
