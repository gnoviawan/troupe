//! Crew inside Code: opening Crew's page and the hire form, the way into a teammate's chat, and the
//! + menu. Where the pages stand is `code_tabs`.

use model::crew::{MemberChat, WorkspaceMode};
use model::workspace::CrewTab;
use rune::El;
use theme::Tokens;
use theme::icons as i;
use ui::overlay::{Menu, MenuItem};

use super::code_hire::{Profiles, Start};
use super::code_tabs::Shown;
use super::{code_chat, code_hire_brain, code_home_parts, editor, look_dialog, routine_panel};
use crate::new_chat::QuickView;
use crate::{Route, State};

/// Overlay key of the Crew section's + menu.
pub(super) const ADD_MENU: &str = "code-crew-add-menu";

impl State {
    /// Crew's page in Code: everyone on the crew, or how to start one.
    pub fn open_crew_home(&mut self) {
        if self.crew.mode == WorkspaceMode::Code && !self.code_home_on() {
            self.crew_ui.code_tabs.pick = Start::Job;
        }
        self.open_code_page(CrewTab::Home);
    }

    /// The hire form in Code. One that is half filled is shown as it was left.
    pub fn open_code_hire(&mut self, start: Start) {
        if self.crew.mode != WorkspaceMode::Code || self.crew.hire_blocked().is_some() {
            return;
        }
        if !self.code_hiring() {
            if self.crew_ui.mutation_pending {
                return;
            }
            self.edit_crew_member(None);
            let Some(e) = &mut self.crew_ui.editor else { return };
            e.in_code = true;
            self.hire_start(start);
        } else if start != Start::Job {
            self.hire_start(start);
        }
        if !self.code_hire_on() {
            // It may be open in another project. There is one hire, so it comes here.
            self.drop_hire_tab();
        }
        self.open_code_page(CrewTab::Hire);
    }

    /// The host has the new teammate: open their first chat, which starts with one hello. A user
    /// who has left Code's form meanwhile stays where they are and is told.
    pub(super) fn hire_landed(&mut self, id: &str) {
        let in_code = self.crew.mode == WorkspaceMode::Code;
        // Crew's own form is not on screen in Code either.
        let left = in_code && !(self.code_hire_form() && self.code_hire_on());
        let folders = self.crew_ui.editor.as_mut().map(|e| std::mem::take(&mut e.works.folders)).unwrap_or_default();
        super::editor::close_editor(self);
        self.folders_after_hire(id, folders);
        if left {
            let name = self.crew.members.iter().find(|m| m.id == id).map_or(id, |m| m.name.as_str());
            let words = format!("{name} joined your crew");
            self.toasts.push(self.now, ui::overlay::ToastKind::Success, words, None);
            return;
        }
        if in_code {
            self.show_code_crew_member(id);
        } else {
            self.show_crew_member(id);
        }
        self.greet_new_hire(id);
    }

    /// The user moved on while Code's hire was on its way, so its form is not on screen.
    pub(super) fn left_code_hire(&self) -> bool {
        self.crew.mode == WorkspaceMode::Code && self.code_hire_form() && !self.code_hire_on()
    }

    /// A member's home chat as Code opens any chat: a tab, or with no project the view a chat
    /// without one has.
    pub(super) fn show_home_chat_in_code(&mut self, chat: &str) {
        log::info!("[crew] opened member home chat in Code");
        self.route = Route::Workspace;
        if self.active_project().is_some() {
            self.show_chat(chat);
        } else {
            self.leave_ssh_workspace_if_open();
            self.new_chat.quick = Some(QuickView::Chat(chat.to_owned()));
        }
        self.close_drawer_raw();
    }

    /// Whether Code has `member`'s home chat on screen, or is on its way there.
    pub(super) fn code_shows_member(&self, member: &str) -> bool {
        if self.crew.mode != WorkspaceMode::Code || self.route != Route::Workspace {
            return false;
        }
        if self.crew_ui.code_open.as_ref().is_some_and(|(id, _)| id == member) {
            return true;
        }
        let MemberChat::Open { member_id, chat_id } = &self.crew.member_chat else {
            return false;
        };
        let coming = self.session.chat.open_when_shown.as_ref().is_some_and(|(_, id)| id == chat_id);
        let shown = match &self.new_chat.quick {
            Some(QuickView::Chat(id)) => id == chat_id,
            Some(_) => false,
            None => self.active_code_tab_id().is_some_and(|tab| tab == format!("chat-{chat_id}")),
        };
        member_id == member && (coming || shown)
    }
}

/// What Crew's tabs and the rail's Crew section hang over the shell.
pub fn code_layer(s: &State, t: &'static Tokens, phone: Option<(f32, f32)>, layer: &mut Vec<El>) {
    add_menu(s, t, phone.is_some(), layer);
    code_chat::card_menu(s, t, phone.is_some(), layer);
    super::works::layer(s, t, phone.is_some(), layer);
    super::made::layer(s, t, phone, layer);
    s.group_layer(t, phone, layer);
    let shown = s.code_crew_on_screen();
    let on = |wanted: fn(&CrewTab) -> bool| shown.iter().any(|shown| matches!(shown, Shown::Page(page) if wanted(page)));
    let (hire, home) = (on(|page| *page == CrewTab::Hire), on(|page| *page == CrewTab::Home));
    let about = on(|page| matches!(page, CrewTab::About { .. }));
    if home || about {
        // The edit sheet, "Pause everyone" and "Let go".
        editor::layer(s, t, phone, layer);
    } else if hire {
        editor::form_menus(s, t, phone.is_some(), layer);
        crate::settings_accounts_dialogs::dialogs(s, t, layer);
    }
    if hire {
        code_hire_brain::ask_menu(s, t, phone.is_some(), layer);
        super::hire_works::menu(s, t, phone.is_some(), layer);
    }
    if home {
        code_home_parts::more_menu(s, t, phone.is_some(), layer);
    }
    if home || about || on(|page| *page == CrewTab::Activity) || s.routine_over_its_answer() || s.code_automations_on() {
        routine_panel::layer(s, t, phone, layer);
    }
    if about {
        look_dialog::layer(s, t, phone, layer);
    }
}

/// The "+" of Crew's page in its header on a phone, where the rail is not on screen.
pub(super) fn page_add_button(s: &State, t: &'static Tokens) -> El {
    let open = s.overlays.is_open(ADD_MENU);
    ui::mobile::icon_button(t, &i::PLUS, "Add to your crew").key(PAGE_ADD).expanded(open).on_press(toggle_add_menu)
}

pub(super) fn toggle_add_menu(s: &mut State) {
    if s.overlays.is_open(ADD_MENU) {
        s.close(ADD_MENU);
    } else {
        s.overlays.open(ADD_MENU);
    }
}

const PAGE_ADD: &str = "code-crew-page-add";

fn add_menu(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    // On a phone its button is in the drawer, or in the header of Crew's page.
    let page = phone && !s.overlays.is_open(crate::DRAWER);
    if !s.overlays.is_open(ADD_MENU) || page && s.code_crew_in_front() != Some(Shown::Page(&CrewTab::Home)) {
        return;
    }
    let hire = |label: &str, glyph: &'static rune::Icon, start: Start| {
        let item = MenuItem::new(label)
            .icon(glyph)
            .disabled(s.crew.hire_blocked().is_some() || s.crew_ui.mutation_pending)
            .on_select(move |s: &mut State| {
                s.close(ADD_MENU);
                s.open_code_hire(start);
            });
        match s.crew.hire_blocked() {
            Some(reason) => item.help(reason),
            None => item,
        }
    };
    let blocked = s.new_group_blocked();
    let group = MenuItem::new("New group").icon(&i::USERS).disabled(blocked.is_some()).on_select(|s: &mut State| {
        s.close(ADD_MENU);
        s.new_group();
    });
    let group = match blocked {
        Some(reason) => group.help(reason),
        None => group,
    };
    let mut menu = Menu::new(ADD_MENU)
        .name("Add to your crew")
        .width(if phone { 280.0 } else { 264.0 })
        .touch(phone)
        .open(true)
        .on_close(|s: &mut State| s.close(ADD_MENU))
        .item(hire("Hire someone", &i::USER_PLUS, Start::Job))
        .item(group);
    if s.crew_ui.profiles != Profiles::Hidden {
        menu = menu.item(hire("From a sub-agent profile", &i::GIT_BRANCH, Start::Profile));
    }
    if s.any_archived() {
        menu = menu.item(MenuItem::new("Archived groups").icon(&i::ARCHIVE).on_select(|s: &mut State| {
            s.close(ADD_MENU);
            s.crew_ui.groups.archived_open = true;
        }));
    }
    menu.separator()
        .item(
            MenuItem::new("Open Crew workspace")
                .icon(&i::ARROW_RIGHT)
                .shortcut(crew_shortcut(s))
                .on_select(|s: &mut State| {
                    s.close(ADD_MENU);
                    s.switch_workspace(WorkspaceMode::Crew);
                }),
        )
        .overlay(t, layer, if page { PAGE_ADD } else { "code-crew-add" });
}

pub(super) fn crew_shortcut(s: &State) -> String {
    model::shortcuts::format_key_for_display("ctrl+shift+2", s.shortcuts.platform)
}
