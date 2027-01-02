//! A filled hire form is not lost by leaving it. Another page of Crew leaves it waiting, and "Hire
//! someone" goes on with it. Its arrow, Back, Escape and Cancel close it, after a question.

use model::crew::WorkspaceMode;
use model::workspace::{CrewTab, find_pane_containing_tab};
use rune::{El, col, row, text};
use theme::Tokens;
use ui::overlay::ToastKind;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::hire_form::{Editor, Instead};
use super::keep_draft::{Form, NEW, closed, leave};
use super::{editor, shell};
use crate::State;
use crate::new_chat::QuickView;

/// Who the form is for while it has no name.
const NAMELESS: &str = "This teammate";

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
    if e.is_some_and(Editor::may_be_hired) {
        let who = if name.is_empty() { NAMELESS } else { name };
        return format!("{who} may be hired already. What is in this form is lost.");
    }
    let who = if name.is_empty() { NAMELESS } else { name };
    format!("{who} isn't hired yet, and what you filled in is lost.")
}

/// Why the form shows somebody else than the job that was pressed, and the way to that job.
pub(super) fn note(t: &'static Tokens, e: &Editor, phone: bool) -> Option<El> {
    let Instead { job, name } = e.instead.as_ref()?;
    let job = *job;
    // The link closed on it, so the host may have them.
    let before = match (e.may_be_hired(), name.as_str()) {
        (true, "") => format!("{NAMELESS} may be hired already"),
        (true, name) => format!("{name} may be hired already"),
        (false, "") => "You were hiring somebody".to_owned(),
        (false, name) => format!("You were hiring {name}"),
    };
    let words = text(format!("{before}. Finish or throw this away first."))
        .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, if phone { 20.0 } else { 18.0 }))
        .color(t.colors.foreground)
        .wrap()
        .role("status");
    let away = Button::new("Throw away")
        .variant(ButtonVariant::Secondary)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
        .disabled(e.saving)
        .build(t)
        .label(format!("Throw away, and hire for {job}"))
        .key("crew-hire-instead-throw")
        .on_press(move |s: &mut State| s.hire_instead(job));
    let note = col().key("crew-hire-instead").w_full().padding(12.0).gap(8.0).radius(12.0).fill(t.colors.muted);
    Some(note.child(words).child(row().w_full().child(away)))
}

impl Editor {
    /// A save is on its way to the computer. One that waits for its picture to open is still only here.
    fn on_its_way(&self) -> bool {
        self.saving && !self.own.waits()
    }

    /// A save that waits for its picture is taken back: the person is on the way out, and presses it
    /// again if they stay.
    pub(super) fn hold(&mut self) {
        if self.own.stop_waiting() {
            self.saving = false;
        }
    }

    /// The form goes off the screen with all that is in it.
    fn kept(mut self) -> Self {
        self.hold();
        self
    }

    /// Whether a hire holds something a person put in. A picked job or profile is one press, so
    /// what it wrote does not count.
    pub(super) fn filled(&self) -> bool {
        let typed = |now: &str, opened: &str| !now.trim().is_empty() && now != opened;
        let model = self.profile.as_ref().map_or("", |profile| profile.model.as_str());
        self.id.is_none()
            && !self.on_its_way()
            && (typed(&self.name.text, "")
                || typed(&self.title.text, &self.title_opened)
                || typed(&self.role.text, &self.role_opened)
                || !self.apps.is_empty()
                || !self.can_ask.is_empty()
                || !self.works.is_empty()
                || self.allow
                || self.face_picked
                || self.own.picked()
                || self.agent_picked
                || self.options.is_some()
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
        if let Some(e) = &mut self.crew_ui.editor {
            e.hold();
        }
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
        self.crew_ui.code_tabs.left = Some(left.kept());
        // The menus and the question that were over it.
        editor::close_editor(self);
        self.say_hire_kept();
        true
    }

    fn say_hire_kept(&mut self) {
        self.hire_is_back();
        let how = "Press Hire someone to go on where you were.";
        self.crew_ui.code_tabs.kept_told = Some(self.toasts.push(self.now, ToastKind::Info, "Your changes are kept", Some(how)));
    }

    /// No hire waits any more, so nothing says that one does.
    fn hire_is_back(&mut self) {
        if let Some(told) = self.crew_ui.code_tabs.kept_told.take() {
            self.toasts.dismiss(told);
        }
    }

    /// Tell the panes whether the hire's tab holds words, so that nothing closes it without a
    /// question.
    pub(crate) fn crew_hire_asks(&mut self) {
        let ui = &self.crew_ui;
        let filled = ui.editor.iter().chain(&ui.code_tabs.aside).any(|e| e.in_code && e.filled());
        self.session.workspace.asks = filled.then(|| CrewTab::Hire.tab_id().to_owned());
    }

    /// The ✕ of the hire's tab, or "Close tab" on it: it comes to the front and asks.
    pub(crate) fn ask_to_close_tab(&mut self, tab: &str) {
        let pane = find_pane_containing_tab(self.session.workspace.root(), tab).map(|leaf| leaf.id.clone());
        if let Some(pane) = pane {
            self.session.workspace.select(&pane, tab);
        }
        if self.code_hire_form() {
            self.leave_hire();
        }
    }

    /// "Close tab" with the hire over Code's panes. Whether it asks first.
    pub(crate) fn ask_to_close_hire_page(&mut self) -> bool {
        let asks = self.new_chat.quick == Some(QuickView::Crew(CrewTab::Hire)) && self.hire_filled();
        if asks {
            self.leave_hire();
        }
        asks
    }

    /// The hire and its page close together, whichever goes first. A hire on its way to the host
    /// keeps its form until the answer. One that is filled in and lost its page in another way than
    /// by its own ✕ (a quick chat over it, its project taken off the list) waits for "Hire someone".
    pub(super) fn keep_hire_and_tab(&mut self) -> bool {
        let (hiring, page) = (self.code_hiring(), self.hire_tab_open());
        let ui = &self.crew_ui;
        let filled = ui.editor.iter().chain(&ui.code_tabs.aside).any(|e| e.in_code && e.filled());
        let loose = filled && !page;
        let was = std::mem::replace(&mut self.crew_ui.code_tabs.loose, loose);
        let back = was && !loose;
        if back {
            self.hire_is_back();
        }
        let changed = match (hiring, page) {
            _ if loose => {
                if !was {
                    log::info!("[crew] keeping the hire whose page closed");
                    self.say_hire_kept();
                }
                !was
            }
            (true, false) => self.close_code_hire(),
            (false, true) => self.drop_hire_tab(),
            _ => false,
        };
        back || changed
    }

    /// Close Code's hire for good. Whether there was one to close.
    pub(super) fn close_code_hire(&mut self) -> bool {
        let aside = &mut self.crew_ui.code_tabs.aside;
        let before = aside.len();
        aside.retain(|e| !e.in_code);
        let waited = aside.len() < before;
        let open = self.crew_ui.editor.as_ref().is_some_and(|e| e.id.is_none() && e.in_code && !e.on_its_way());
        if open {
            log::info!("[crew] the hire closed with its tab");
            editor::close_editor(self);
        }
        waited || open
    }

    /// Code and Crew each keep a half-filled hire of their own, and the one of the workspace that
    /// is on screen now takes the form. An edit, and a hire on its way to the host, keep it.
    pub(super) fn sort_hires(&mut self) {
        let code = self.crew.mode == WorkspaceMode::Code;
        self.hire_aside(|e| e.in_code != code);
        self.take_hire_back();
    }

    /// An edit of a teammate opens over Code's hire page: what is typed there waits.
    pub(super) fn put_hire_aside(&mut self) {
        self.hire_aside(|e| e.in_code);
    }

    fn hire_aside(&mut self, which: impl Fn(&Editor) -> bool) {
        let ui = &mut self.crew_ui;
        if let Some(hire) = ui.editor.take_if(|e| e.id.is_none() && !e.on_its_way() && which(e)) {
            ui.code_tabs.aside.retain(|e| e.in_code != hire.in_code);
            ui.code_tabs.aside.push(hire.kept());
        }
    }

    /// The hire of the workspace on screen is back once nothing is over it.
    pub(super) fn take_hire_back(&mut self) {
        let code = self.crew.mode == WorkspaceMode::Code;
        let ui = &mut self.crew_ui;
        if ui.editor.is_none()
            && let Some(at) = ui.code_tabs.aside.iter().position(|e| e.in_code == code)
        {
            ui.editor = Some(ui.code_tabs.aside.remove(at));
        }
    }

    /// "Hire someone" in Crew goes on with the form that was filled in, on screen or left for
    /// another page. Whether there was one.
    pub(super) fn go_on_with_hire(&mut self) -> bool {
        let shut = self.crew.read_only || !self.crew.loaded || self.crew_ui.mutation_pending;
        if shut || self.crew.mode != WorkspaceMode::Crew {
            return false;
        }
        if let Some(open) = self.crew_ui.editor.as_mut().filter(|e| !e.in_code && e.filled()) {
            open.instead = None;
            return true;
        }
        let Some(mut left) = self.crew_ui.code_tabs.left.take() else { return false };
        left.instead = None;
        self.hire_is_back();
        self.read_agents();
        editor::close_editor(self);
        self.crew_ui.editor = Some(left);
        self.retry_about_abilities();
        log::info!("[crew] back to the hire that was left");
        true
    }

    /// A job pressed on the empty Today. A hire that was kept opens instead, on its form, and says so.
    pub(super) fn hire_for(&mut self, job: &'static str) {
        self.edit_crew_member(None);
        if !self.hire_filled() {
            self.crew_job(job);
        } else if let Some(e) = &mut self.crew_ui.editor {
            e.instead = Some(Instead { job, name: e.name.text.trim().to_owned() });
            e.on_form = true;
        }
    }

    /// The kept hire is thrown away for the job that was pressed.
    fn hire_instead(&mut self, job: &'static str) {
        if self.crew_ui.editor.as_ref().is_none_or(|e| e.saving) {
            return;
        }
        log::info!("[crew] the kept hire makes room for another");
        editor::close_editor(self);
        self.edit_crew_member(None);
        self.crew_job(job);
    }

    /// The link closed on a hire, and the crew was read again. One that is in it landed: its form
    /// shows them as after any hire, and one that was left has nothing to go on with.
    pub(super) fn settle_lost_hires(&mut self) {
        let open = self.crew_ui.editor.as_ref().filter(|e| e.id.is_none() && !e.saving).and_then(|e| e.sent.clone());
        if let Some(id) = open.filter(|id| self.crew.members.iter().any(|m| m.id == *id)) {
            self.hire_landed(&id);
        }
        let members = &self.crew.members;
        let landed = |e: &mut Editor| e.sent.as_ref().is_some_and(|id| members.iter().any(|m| m.id == *id));
        let left = self.crew_ui.code_tabs.left.take_if(landed);
        for e in self.crew_ui.editor.iter_mut().chain(&mut self.crew_ui.code_tabs.left) {
            e.did_not_land();
        }
        let Some(hired) = left else { return };
        self.hire_is_back();
        let words = format!("{} joined your crew", hired.name.text.trim());
        self.toasts.push(self.now, ToastKind::Success, words, None);
        self.folders_after_hire(&hired.sent.unwrap_or_default(), hired.works.folders);
    }
}
