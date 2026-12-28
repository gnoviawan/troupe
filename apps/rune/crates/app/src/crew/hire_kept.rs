//! A filled hire form is not lost by leaving it. Another page of Crew leaves it waiting, and "Hire
//! someone" goes on with it. Its arrow, Back, Escape and Cancel close it, after a question.

use model::crew::WorkspaceMode;
use model::workspace::CrewTab;
use ui::overlay::ToastKind;

use super::hire_form::Editor;
use super::keep_draft::{Form, NEW, closed, leave};
use super::{editor, shell};
use crate::State;

/// The form as something that is not lost by one wrong press.
pub(super) static FORM: Form = Form {
    key: "crew-hire-throw-away",
    title: |_| NEW,
    lost,
    filled: State::hire_filled,
    close: |s| {
        closed(s);
        s.close_hire();
    },
};

fn lost(s: &State) -> String {
    let e = s.crew_ui.editor.as_ref();
    let name = e.map_or("", |e| e.name.text.trim());
    // The link closed on it, so the host may have them.
    if e.is_some_and(|e| e.sent.is_some()) {
        let who = if name.is_empty() { "They" } else { name };
        return format!("{who} may be hired already. What is in this form is lost.");
    }
    let who = if name.is_empty() { "They aren't".to_owned() } else { format!("{name} isn't") };
    format!("{who} hired yet, and what you filled in is lost.")
}

impl Editor {
    /// Whether a hire holds something a person put in. A picked job or profile is one press, so
    /// what it wrote does not count.
    pub(super) fn filled(&self) -> bool {
        let typed = |now: &str, opened: &str| !now.trim().is_empty() && now != opened;
        let model = self.profile.as_ref().map_or("", |profile| profile.model.as_str());
        self.id.is_none()
            && !self.saving
            && (typed(&self.name.text, "")
                || typed(&self.title.text, &self.title_opened)
                || typed(&self.role.text, &self.role_opened)
                || !self.apps.is_empty()
                || !self.can_ask.is_empty()
                || self.allow
                || self.face_picked
                || self.agent_picked
                || self.thinking.is_some()
                || self.model != model)
    }
}

impl State {
    /// The hire that is open holds something that would be lost.
    pub(super) fn hire_filled(&self) -> bool {
        self.crew_ui.editor.as_ref().is_some_and(Editor::filled)
    }

    /// A way out of the hire that can be pressed by mistake.
    pub(super) fn leave_hire(&mut self) {
        leave(self, &FORM);
    }

    /// Escape on Crew's hire page. In Code the form is a tab, and Escape closes no tab.
    pub(crate) fn escape_hire(&mut self) -> bool {
        let open = self.crew_ui.editor.as_ref().is_some_and(|e| !e.in_code && !e.saving);
        if !open || !self.in_crew() || !shell::hiring(self) {
            return false;
        }
        self.leave_hire();
        true
    }

    /// The ✕ of a page that Code shows over its panes.
    pub(super) fn close_code_view(&mut self, id: &str) {
        if self.hire_filled() && id == CrewTab::Hire.tab_id() {
            self.leave_hire();
        } else {
            self.leave_code_tab(id);
        }
    }

    /// Something else opens in Crew: a filled hire waits for "Hire someone". Whether there was one.
    pub(super) fn keep_crew_hire(&mut self) -> bool {
        let Some(left) = self.crew_ui.editor.take_if(|e| !e.in_code && e.filled()) else { return false };
        log::info!("[crew] keeping the hire that was open");
        self.crew_ui.code_tabs.left = Some(left);
        // The menus and the question that were over it.
        editor::close_editor(self);
        let how = "Press Hire someone to go on where you were.";
        self.toasts.push(self.now, ToastKind::Info, "Your changes are kept", Some(how));
        true
    }

    /// "Hire someone" in Crew goes on with the form that was filled in, on screen or left for
    /// another page. Whether there was one.
    pub(super) fn go_on_with_hire(&mut self) -> bool {
        let shut = self.crew.read_only || !self.crew.loaded || self.crew_ui.mutation_pending;
        if shut || self.crew.mode != WorkspaceMode::Crew {
            return false;
        }
        if self.crew_ui.editor.as_ref().is_some_and(|e| !e.in_code && e.filled()) {
            return true;
        }
        let Some(left) = self.crew_ui.code_tabs.left.take() else { return false };
        self.read_agents();
        editor::close_editor(self);
        self.crew_ui.editor = Some(left);
        self.retry_about_abilities();
        log::info!("[crew] back to the hire that was left");
        true
    }

    /// The link closed on a hire, the form was left, and the crew has them now: nothing is left to
    /// go on with.
    pub(super) fn drop_landed_hire(&mut self) {
        let members = &self.crew.members;
        let landed = |e: &mut Editor| e.sent.as_ref().is_some_and(|id| members.iter().any(|m| m.id == *id));
        let Some(hired) = self.crew_ui.code_tabs.left.take_if(landed) else { return };
        let words = format!("{} joined your crew", hired.name.text.trim());
        self.toasts.push(self.now, ToastKind::Success, words, None);
    }
}
