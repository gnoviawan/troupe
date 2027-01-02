//! What the hire and edit form holds until it is saved.

use std::collections::BTreeMap;

use model::crew::{CrewMemberView, suggested_id};
use model::crew_requests::APPROVE_NOT_ALLOWED;
use rune::TextEdit;
use troupe_protocol::ws::WsError;

use super::face_picker::own::DROPPED;
use super::members::{UNFINISHED, UNFINISHED_DETAIL};
use super::refusals::lasting;
use crate::State;

/// What the host takes for a name or a job.
pub(super) const MAX_NAME: usize = 80;
/// Hire is off without a name, and Enter in the empty field says why.
pub(super) const NO_NAME: &str = "Give them a name";

/// A kept hire that opened in place of the job that was pressed.
pub struct Instead {
    /// "Throw away" goes on with it.
    pub job: &'static str,
    /// Whom the form was hiring when it was left, or when it last went to the host. What is typed
    /// in it now is no news to the person.
    pub name: String,
}

pub struct Editor {
    pub id: Option<String>,
    pub name: TextEdit,
    pub title: TextEdit,
    /// The job the form filled in. Another pick replaces it only while it is unchanged.
    pub title_opened: String,
    /// The model picked for the agent. Empty is the agent's own.
    pub model: String,
    /// What a hire will do. An edit leaves the role to About's Job tab.
    pub role: TextEdit,
    /// The words the form filled in. Another pick replaces them only while they are unchanged.
    pub role_opened: String,
    pub agent: String,
    /// The user chose the AI, so the one they used last leaves it alone when it is read.
    pub agent_picked: bool,
    pub face: model::crew_face::Face,
    /// The user chose the face, so a job card leaves it alone.
    pub face_picked: bool,
    /// The face the sheet opened with. An edit saves the face only when it differs, so an
    /// untouched teammate keeps the avatar value the host has.
    pub face_opened: model::crew_face::Face,
    /// The picture that is the face instead.
    pub(crate) own: super::face_picker::own::OwnFace,
    /// The job card the hire started from, for the page's title bar and selected card.
    pub job: Option<&'static str>,
    /// Why this hire is here again, when a job on the empty Today was pressed.
    pub instead: Option<Instead>,
    /// A phone shows a hire in two steps. Past the list of jobs, it shows the form.
    pub on_form: bool,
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
    /// A hire that acts without asking.
    pub allow: bool,
    /// The agent's options picked for a hire, like how long it thinks. None: the profile's that it
    /// copies, or the agent's own.
    pub options: Option<BTreeMap<String, String>>,
    /// Ids of the members a hire may ask.
    pub can_ask: Vec<String>,
    /// Where a hire will work.
    pub(crate) works: super::hire_works::HireWorks,
    /// The id of a hire on its way. It stays after a lost link: the hire may have landed.
    pub sent: Option<String>,
    /// The crew was read after the link closed on `sent`, and they are not in it.
    pub not_there: bool,
    pub error: Option<String>,
    /// The free id the host offered for a name somebody had before. It is tried once.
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
        self.model.clear();
        self.options = None;
    }

    /// Writes the job, unless the user has typed one.
    pub(super) fn fill_title(&mut self, job: &str) {
        if self.title.text.trim().is_empty() || self.title.text == self.title_opened {
            self.title = TextEdit::new(job);
            self.title_opened = job.to_owned();
        }
    }

    /// What a refused save says. One that no second try can cure does not offer one.
    pub(super) fn refusal(&self, refused: &WsError) -> String {
        let name = self.name.text.trim();
        let (verb, not) = if self.id.is_none() { ("hire", "couldn't be hired") } else { ("change", "wasn't changed") };
        // This one the form can cure.
        if self.id.is_none() && self.allow && refused.code == APPROVE_NOT_ALLOWED {
            return format!("This device can't approve, so pick Ask me first, or hire {name} from one that can.");
        }
        lasting(refused, verb, name).unwrap_or_else(|| format!("{name} {not}. Try again."))
    }

    /// The link closed under the form. A save on its way may have landed.
    pub(crate) fn link_lost(&mut self) {
        // Nothing of it was on its way yet.
        if self.own.stop_waiting() {
            (self.saving, self.error) = (false, Some(DROPPED.to_owned()));
        }
        if std::mem::take(&mut self.saving) {
            let name = self.name.text.trim();
            self.error = Some(if self.id.is_none() {
                format!("The connection dropped. If {name} is in your crew, the hire worked.")
            } else {
                format!("{UNFINISHED}. {UNFINISHED_DETAIL}")
            });
        }
    }

    /// Nobody knows whether this hire landed.
    pub(super) fn may_be_hired(&self) -> bool {
        self.sent.is_some() && !self.not_there
    }

    /// The crew was read, and the hire the link closed on is not in it. Pressing again is safe: the
    /// host writes the same teammate over itself when the first one lands late after all.
    pub(super) fn did_not_land(&mut self) {
        if self.id.is_none() && !self.saving && self.may_be_hired() {
            self.not_there = true;
            self.error = Some(format!("The connection dropped before {} was hired.", self.name.text.trim()));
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

/// Why `name` can't be given to `id`, or to somebody new: another teammate has it, and "@Leo"
/// reaches only one Leo. A teammate who has shared a name since before keeps it.
pub(super) fn namesake(members: &[CrewMemberView], id: Option<&str>, name: &str) -> Option<String> {
    let same = |m: &&CrewMemberView| m.name.trim().to_lowercase() == name.to_lowercase();
    if members.iter().filter(same).any(|m| Some(m.id.as_str()) == id) {
        return None;
    }
    let other = members.iter().find(same)?.name.trim();
    let a = if other.starts_with(['A', 'E', 'I', 'O', 'U', 'a', 'e', 'i', 'o', 'u']) { "an" } else { "a" };
    Some(format!("You already have {a} {other}. Pick another name."))
}

impl State {
    /// Somebody who left had this name, and their id is still taken: the hire goes out again
    /// under the id the host offers, once. True when it did.
    pub(super) fn hire_under_offered_id(&mut self, refused: &WsError) -> bool {
        let Some(e) = self.crew_ui.editor.as_mut().filter(|e| e.id.is_none() && e.suggestion.is_none()) else {
            return false;
        };
        let Some(id) = suggested_id(&refused.message).filter(|_| refused.code == "VALIDATION_ERROR") else {
            return false;
        };
        log::info!("[crew] hiring again under the id the host offers");
        e.suggestion = Some(id);
        e.saving = false;
        self.save_crew_member(true);
        self.crew_ui.editor.as_ref().is_some_and(|e| e.saving)
    }
}
