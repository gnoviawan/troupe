//! Crew inside Code: a page over the pane area. It is not a tab and no record knows it, so the
//! workspace React shares stays as it was, and opening any tab closes it.

use model::crew::WorkspaceMode;
use model::workspace::{Tab, find_leaf};
use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::overlay::{Menu, MenuItem};
use ui::paint::shadows;
use ui::shell;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::code_hire::{Profiles, Start};
use super::{code_hire_brain, code_hire_page, code_home_view, editor, hire, routine_dialog, routine_panel};
use crate::new_chat::QuickView;
use crate::{Route, State};

/// Overlay key of the Crew section's + menu.
pub(super) const ADD_MENU: &str = "code-crew-add-menu";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Everyone on the crew, or how to start one.
    Home,
    /// The hire form.
    Hire,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CodePage {
    pub kind: Kind,
    /// The way to start picked on an empty crew's page.
    pub pick: Start,
    /// What was under the page when it opened. Another project, or a tab opened since, closes it.
    project: Option<String>,
    opened: u64,
    /// The quick chat view it covers. It stays open, and shows again when the page closes.
    quick: Option<QuickView>,
}

impl CodePage {
    /// Whether `now` is the view this page covers. A quick launch under it may still end.
    fn covers(&self, now: Option<&QuickView>) -> bool {
        self.quick.as_ref() == now || self.quick == Some(QuickView::Starting) && now.is_some()
    }
}

impl State {
    /// The page over Code's panes, while nothing has taken its place.
    pub(crate) fn code_page_on(&self) -> Option<&CodePage> {
        let page = self.crew_ui.code_page.as_ref()?;
        let project = self.active_project().map(|p| p.id.as_str());
        let hiring = self.crew_ui.editor.as_ref().is_some_and(|e| e.id.is_none() && e.in_code);
        let on = self.crew.mode == WorkspaceMode::Code
            && self.route == Route::Workspace
            && page.covers(self.new_chat.quick.as_ref())
            && !(self.ssh.model.workspace_open && self.ssh_available())
            && self.session.workspace.opened == page.opened
            // A new link has no projects for a moment.
            && (project.is_none() || project == page.project.as_deref())
            && (page.kind == Kind::Home || hiring);
        on.then_some(page)
    }

    fn show_code_page(&mut self, kind: Kind) {
        self.leave_ssh_workspace_if_open();
        self.route = Route::Workspace;
        // Directly, without `forget`: keep an open terminal rename as the drawer does on blur.
        self.drawer_end_rename(true);
        self.close_drawer_raw();
        // A member's chat still on its way must not take the place of what the user opened now.
        self.crew_ui.code_open = None;
        log::info!("[crew] open the {kind:?} page over Code");
        self.crew_ui.code_page = Some(CodePage {
            kind,
            pick: Start::Job,
            project: self.active_project().map(|p| p.id.clone()),
            opened: self.session.workspace.opened,
            quick: self.new_chat.quick.clone(),
        });
    }

    /// The Crew section's title in Code's rail.
    pub fn open_crew_home(&mut self) {
        if self.crew.mode != WorkspaceMode::Code {
            return;
        }
        self.close_code_page();
        self.show_code_page(Kind::Home);
    }

    /// The hire form in Code.
    pub fn open_code_hire(&mut self, start: Start) {
        if self.crew.mode != WorkspaceMode::Code
            || self.crew.hire_blocked().is_some()
            || self.crew_ui.mutation_pending
        {
            return;
        }
        self.close_code_page();
        self.edit_crew_member(None);
        let Some(e) = &mut self.crew_ui.editor else { return };
        e.in_code = true;
        e.preview = true;
        self.show_code_page(Kind::Hire);
        self.hire_start(start);
    }

    /// Close the page and the hire on it. A hire already on its way to the host keeps its form
    /// until the answer. True when a page was open.
    pub(crate) fn close_code_page(&mut self) -> bool {
        if self.crew_ui.code_page.take().is_none() {
            return false;
        }
        routine_panel::close(self);
        routine_dialog::close(self);
        if self.crew_ui.editor.as_ref().is_some_and(|e| e.in_code && !e.saving) {
            editor::close_editor(self);
        }
        true
    }

    /// The hire form closed: its page goes with it.
    pub(super) fn drop_code_hire_page(&mut self) {
        if self.crew_ui.code_page.as_ref().is_some_and(|page| page.kind == Kind::Hire) {
            self.crew_ui.code_page = None;
        }
    }

    /// The user moved on while Code's hire was on its way, so its form is not on screen.
    pub(super) fn left_code_hire(&self) -> bool {
        self.crew.mode == WorkspaceMode::Code
            && self.crew_ui.editor.as_ref().is_some_and(|e| e.in_code)
            && self.code_page_on().is_none_or(|page| page.kind != Kind::Hire)
    }

    /// Closes a page something else has covered, and reads what an open one still needs.
    pub(crate) fn crew_code_tick(&mut self) -> bool {
        let covered = self.crew_ui.code_page.is_some() && self.code_page_on().is_none();
        let closed = covered && self.close_code_page();
        let wanted = self.profiles_wanted();
        if wanted {
            self.read_profiles();
        }
        let opened = self.open_waiting_group();
        closed || wanted || opened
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
        self.close_code_page();
        self.close_drawer_raw();
    }

    /// Whether Code has `member`'s home chat on screen, or is on its way there.
    pub(super) fn code_shows_member(&self, member: &str) -> bool {
        use model::crew::MemberChat;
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

/// The page's name, for the tab over it and the phone header.
pub fn code_page_title(s: &State) -> Option<&'static str> {
    Some(match s.code_page_on()?.kind {
        Kind::Home => "Crew",
        Kind::Hire => "New member",
    })
}

/// The page in place of the desktop panes, under a top row of its own that keeps the tabs of
/// the pane it covers in reach. `width` is the main area's.
pub fn code_page(s: &State, t: &'static Tokens, width: f32, caption: f32) -> Option<El> {
    let page = s.code_page_on()?;
    s.crew_ui.pane_width.set(width);
    let body = match page.kind {
        Kind::Home => code_home_view::page(s, t, page, false),
        Kind::Hire => code_hire_page::page(s, t),
    };
    Some(col().key("code-crew-page").grow(1.0).w_full().min_h(0.0).child(top_row(s, t, page.kind, caption)).child(body))
}

/// The same page under the phone header.
pub fn code_page_phone(s: &State, t: &'static Tokens) -> Option<El> {
    let page = s.code_page_on()?;
    let body = match page.kind {
        Kind::Home => code_home_view::page(s, t, page, true),
        Kind::Hire => hire::page(s, t, true).phone(s, t),
    };
    let back = row().w_full().h(48.0).px(4.0).items_center().child(
        Button::new("Back")
            .icon(&i::CHEVRON_LEFT)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Touch)
            .build(t)
            .label(format!("Close {}", code_page_title(s).unwrap_or("Crew")))
            .key("code-crew-close")
            .on_press(|s: &mut State| {
                s.close_code_page();
            }),
    );
    Some(col().key("code-crew-page").grow(1.0).w_full().min_h(0.0).child(back).child(body))
}

/// What the page and the rail's Crew section hang over the shell.
pub fn code_layer(s: &State, t: &'static Tokens, phone: Option<(f32, f32)>, layer: &mut Vec<El>) {
    add_menu(s, t, phone.is_some(), layer);
    s.group_layer(t, phone, layer);
    match s.code_page_on().map(|page| page.kind) {
        Some(Kind::Home) => routine_panel::layer(s, t, phone, layer),
        Some(Kind::Hire) => {
            editor::form_menus(s, t, phone.is_some(), layer);
            code_hire_brain::ask_menu(s, t, phone.is_some(), layer);
        }
        None => {}
    }
}

fn add_menu(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    // On a phone its button is in the drawer.
    if !s.overlays.is_open(ADD_MENU) || phone && !s.overlays.is_open(crate::DRAWER) {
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
        .item(hire("New member", &i::USER_PLUS, Start::Job))
        .item(group);
    if s.crew_ui.profiles != Profiles::Hidden {
        menu = menu.item(hire("From a sub-agent profile", &i::GIT_BRANCH, Start::Profile));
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
        .overlay(t, layer, "code-crew-add");
}

pub(super) fn crew_shortcut(s: &State) -> String {
    model::shortcuts::format_key_for_display("ctrl+shift+2", s.shortcuts.platform)
}

/// The page's own tab, then the covered pane's tabs. Pressing one of those opens it.
fn top_row(s: &State, t: &'static Tokens, kind: Kind, caption: f32) -> El {
    let c = &t.colors;
    let (glyph, title) = match kind {
        Kind::Home => (&i::USERS, "Crew"),
        Kind::Hire => (&i::USER_PLUS, "New member"),
    };
    let here = shadows(
        row()
            .key("code-crew-tab")
            .h(32.0)
            .pl(10.0)
            .pr(4.0)
            .gap(8.0)
            .items_center()
            .radius(8.0)
            .fill(c.keycap_fill)
            .child(icon(glyph, 14.0).color(c.muted_foreground).a11y_hidden())
            .child(text(title).font(sans(12.0, 500.0, 16.0)).color(c.foreground).single_line())
            .child(
                Button::icon_only(&i::X, format!("Close {title}"), ButtonSize::IconXs)
                    .variant(ButtonVariant::Ghost)
                    .build(t)
                    .key("code-crew-close")
                    .on_press(|s: &mut State| {
                        s.close_code_page();
                    }),
            ),
        &t.shadows.keycap_shadow,
    );
    let mut tabs = row().key("code-crew-covered").min_w(0.0).shrink().gap(4.0).items_center().clip_rounded(8.0);
    let tree = s.session.workspace.tree();
    if s.new_chat.quick.is_some() {
        if let Some(tab) = s.quick_chat_tab() {
            tabs = tabs.child(covered_tab(s, t, &tab).on_press(|s: &mut State| {
                s.close_code_page();
            }));
        }
    } else if let Some(leaf) = find_leaf(s.session.workspace.root(), &tree.active_pane_id).filter(|_| s.workspace_settled()) {
        for tab in &leaf.tabs {
            let (pane, id) = (leaf.id.clone(), tab.id().to_owned());
            tabs = tabs.child(covered_tab(s, t, tab).on_press(move |s: &mut State| s.session.workspace.select(&pane, &id)));
        }
    }
    shell::top_row(
        t,
        vec![here, tabs],
        std::iter::once(crate::view::new_tab_button(t).on_press(|s: &mut State| s.open_new_chat(None, None, "menu")))
            .chain(shell::controls_inset(caption))
            .collect(),
    )
    .key("code-crew-top")
}

fn covered_tab(s: &State, t: &'static Tokens, tab: &Tab) -> El {
    let c = &t.colors;
    let (glyph, title) = ui::workspace::tab_identity(tab, crate::view::tab_title(s, tab), t.dark);
    let mark = crate::view::tab_glyph(s, t, tab).unwrap_or_else(|| icon(glyph, 14.0).color(c.muted_foreground));
    row()
        .key(format!("code-crew-under-{}", tab.id()))
        .role("button")
        .label(format!("Open {title}"))
        .focusable(true)
        .focus_ring(2.0, -2.0, c.focus_ring)
        .h(32.0)
        .max_w(200.0)
        .px(10.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .hover(c.row_hover)
        .child(el().child(mark).a11y_hidden())
        .child(
            text(title)
                .font(sans(12.0, 500.0, 16.0))
                .color(c.muted_foreground)
                .single_line()
                .truncate()
                .min_w(0.0),
        )
}
