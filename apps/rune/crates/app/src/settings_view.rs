//! The Settings window (`AppPreferencesModal` in `SettingsWindow` and `SettingsLayout`): a
//! full-window layer with the rail (Back to app, search, grouped pages) and one page at a time
//! in a 640 px column, the page's selects as menus, and the two reset confirms. Phones get the
//! narrow layout: a title bar with Close and a scrolling strip of pages over the page. The
//! page bodies are `settings_pages`.

use ui::glass::Float as _;
use rune::{El, Key, KeyEvent, TextEdit, Tx, col, el, icon, row, text};
use theme::Tokens;
use ui::overlay::{ConfirmDialog, ConfirmVariant};
use ui::settings::pages::{self, APP_PAGES, Owner, PROJECT_PAGES, Page};
use ui::type_::{TEXT_SM_SEMIBOLD, TEXT_XS, TEXT_XS_MEDIUM};

use crate::State;
use crate::project_settings::{LEAVE, PROJECT};

/// The overlay key of the App Preferences window.
pub const APP: &str = "settings-app";
pub const RESET_ALL: &str = "settings-reset-all";
pub const RESET_SHORTCUTS: &str = "settings-reset-shortcuts";
/// The overlay key of an open settings select; [`SettingsUi::select`] says which.
pub const SELECT: &str = "settings-select";

/// The rail's width on a wide window.
const RAIL: f32 = 240.0;
/// The page body's side padding on a wide window (`md:px-10`) and on a phone (`px-4`).
const PAD: f32 = 40.0;
const PHONE_PAD: f32 = 16.0;

#[derive(Default)]
pub struct SettingsUi {
    /// The Add custom agent dialog and icon picker.
    pub custom_agent: crate::settings_agents_custom::CustomAgentUi,
    /// The App Preferences page; None is the first.
    pub page: Option<&'static str>,
    /// The select whose menu is open.
    pub select: Option<&'static str>,
    pub search: TextEdit,
    /// The row a search jump marks and when the mark ends (`data-settings-target`).
    pub target: Option<(&'static str, f64)>,
    /// A row a search jump marks arrived after the jump (its page's data loaded late); the
    /// next poll scrolls to it again.
    pub rescroll: bool,
    pub shortcut_filter: TextEdit,
    /// Disclosures the user opened ("terminal-advanced", "agents-limits").
    pub open: Vec<&'static str>,
    /// The ACP time limits the host uses, once it answered a push or a read; `None` while
    /// unknown or when the read failed.
    pub time_limits: Option<model::settings::time_limits::TimeLimits>,
    /// A `/host/acp-time-limits` read is out.
    pub time_limits_reading: bool,
    pub profile: crate::settings_profiles::ProfileEditor,
    pub skills: crate::settings_profiles::SkillsUi,
    /// The shells `/shells` detected; empty while the read is out.
    pub shells: Option<Vec<crate::settings_profiles::ShellInfo>>,
    /// The `/shells` read is out.
    pub shells_loading: bool,
    /// The last `/shells` read failed; the next ask reads again.
    pub shells_failed: bool,
    /// The shell `/shells` named the default, by path.
    pub shells_default: Option<String>,
    /// The undo toast on screen and what its Undo puts back.
    pub undo: Option<(u64, crate::settings_profiles::Undo)>,
    /// Change theme closed Settings for the picker: the page to open again when the picker
    /// closes, the computer Back returns to then, and the computer Settings was editing.
    pub theme_return: Option<(Option<&'static str>, Option<(String, String)>, String)>,
    /// A control to focus on the next poll: Change theme once Settings is back, so the
    /// keyboard does not stay on the app behind it.
    pub refocus: Option<&'static str>,
}

/// Which Settings window is open: App Preferences or a project's settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Window {
    App,
    Project,
}

impl Window {
    pub(crate) fn pages(self) -> &'static [Page] {
        match self {
            Window::App => &APP_PAGES,
            Window::Project => &PROJECT_PAGES,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Window::App => "Preferences",
            Window::Project => "Project settings",
        }
    }
}

impl State {
    /// The Settings window on screen, if any.
    pub(crate) fn settings_window(&self) -> Option<Window> {
        if self.overlays.is_open(APP) {
            Some(Window::App)
        } else if self.overlays.is_open(PROJECT) {
            Some(Window::Project)
        } else {
            None
        }
    }

    pub(crate) fn window_page(&self, w: Window) -> &'static Page {
        match w {
            Window::App => self.settings_page(),
            Window::Project => pages::find(&PROJECT_PAGES, self.session.project_ui.page.unwrap_or("general")),
        }
    }

    pub(crate) fn pick_page(&mut self, w: Window, id: &'static str) {
        log::info!("[settings] page {id}");
        match w {
            Window::App => {
                // Selecting Remote access again keeps the mounted page as it is: a ready pairing
                // code and its access choice stay.
                let here = crate::settings_remote_access::PAGE;
                if self.settings_ui.page == Some(here) && id == here {
                    return;
                }
                if self.settings_ui.page == Some(here) && id != here {
                    self.remote_access_left();
                }
                // About and Remote access both read `/server/config` for this visit only.
                if self.settings_ui.page == Some("about") && id != "about" {
                    self.about.config_for_this_visit = false;
                }
                self.settings_ui.page = Some(id);
                self.settings_ui.target = None;
                self.settings_ui.rescroll = false;
                self.stop_recording();
                self.settings_page_opened();
            }
            Window::Project => {
                self.session.project_ui.page = Some(id);
                self.project_policy_page_opened();
            }
        }
    }

    /// A rail or strip press on a page: [`Self::pick_page`], and a new page opens at its top.
    /// Every page shares one scroll viewport, so without this a tall page opened from the
    /// bottom of another starts scrolled past its heading.
    pub(crate) fn pick_page_at_top(&mut self, w: Window, id: &'static str, tx: &mut Tx) {
        let before = self.window_page(w).id;
        self.pick_page(w, id);
        if self.window_page(w).id != before {
            tx.scroll_to_y(crate::settings_search::PAGE_SCROLL, 0.0);
        }
    }

    /// Preferences → Change theme. The picker previews on the whole app, so Settings gets out
    /// of the way, as React's does; unlike React, Settings comes back on the same page when
    /// the picker closes, whether it applied a theme or was dismissed.
    pub(crate) fn change_theme_from_settings(&mut self) {
        let page = self.settings_ui.page;
        let back = self.fleet.settings_return.clone();
        let host = self.host_switcher.active_host_id.clone();
        log::info!("[settings] change theme from {}", page.unwrap_or("preferences"));
        self.close_settings();
        self.open_theme_picker();
        self.settings_ui.theme_return = Some((page, back, host));
    }

    /// The theme picker closed: Settings opens again where Change theme left it, unless the
    /// computer shown changed or Settings is already back.
    pub(crate) fn theme_picker_returned(&mut self) {
        let Some((page, back, host)) = self.settings_ui.theme_return.take() else {
            return;
        };
        if self.host_switcher.active_host_id != host || self.settings_window().is_some() {
            log::info!("[settings] theme picker closed; settings stay closed");
            return;
        }
        self.open_settings_here(page);
        self.fleet.settings_return = back;
        self.settings_ui.refocus = Some("change-theme");
    }

    fn close_window(&mut self, w: Window) {
        match w {
            Window::App => {
                let back = self.settings_back_to();
                self.close_settings();
                if let Some(back) = back {
                    self.switch_host(&back);
                }
            }
            Window::Project => self.close_project_settings(),
        }
    }

    /// `openApp(page)`: the window on `page` (old ids follow their alias), else the first page.
    /// Opened with no page (the rail's Settings, its shortcut, the palette), it edits This
    /// computer, as Settings does with more than one computer connected. A page asked for from
    /// somewhere (an agent's sign-in, Remote access) opens on the computer in front.
    pub fn open_settings(&mut self, page: Option<&str>) {
        if page.is_none()
            && !self.overlays.is_open(APP)
            && self.host_switcher.active_host_id != model::remote_cache::LOCAL_HOST_ID
            && self.fleet.parked.contains_key(model::remote_cache::LOCAL_HOST_ID)
        {
            self.settings_edit_computer(model::remote_cache::LOCAL_HOST_ID);
            return;
        }
        self.open_settings_here(page);
    }

    /// [`Self::open_settings`] on the computer shown now.
    pub(crate) fn open_settings_here(&mut self, page: Option<&str>) {
        let id = page.map(pages::resolve_app_page);
        let here = crate::settings_remote_access::PAGE;
        if self.settings_ui.page == Some(here) && id != Some(here) && self.overlays.is_open(APP) {
            self.remote_access_left();
        }
        if self.settings_ui.page == Some("about") && id != Some("about") && self.overlays.is_open(APP) {
            self.about.config_for_this_visit = false;
        }
        self.settings_ui.page = id.and_then(|id| APP_PAGES.iter().find(|p| p.id == id)).map(|p| p.id);
        self.settings_ui.search = TextEdit::new("");
        self.settings_ui.target = None;
        self.settings_ui.shortcut_filter = TextEdit::new("");
        log::info!("[settings] open {}", self.settings_ui.page.unwrap_or("preferences"));
        self.settings_page_opened();
        // Directly, without `forget`: keep an open terminal rename as the drawer does on blur.
        self.drawer_end_rename(true);
        self.close_drawer_raw();
        // Settings covers the composers. One that has the focus, or had it when its computer
        // was left and is drawn again now, would take the keys from it.
        for draft in self.session.composer.drafts.values_mut() {
            draft.edit.focused = false;
        }
        if !self.overlays.is_open(APP) {
            // A close that skipped `forget` (Troupe Connect's switch) can leave one behind.
            self.fleet.settings_return = None;
            self.overlays.open(APP);
        }
    }

    /// Reads what the shown page lists, once per window.
    pub(crate) fn settings_page_opened(&mut self) {
        if self.settings_page().id == "preferences" {
            self.push_refresh_env();
        }
        if self.settings_page().id == crate::settings_mcp::PAGE {
            self.mcp_page_opened();
        }
        if self.settings_page().id == crate::settings_accounts::PAGE {
            self.accounts_opened();
        }
        if self.settings_page().id == crate::settings_browser::PAGE {
            self.browser_page_opened();
        }
        if self.settings_page().id == crate::settings_comu::PAGE {
            self.comu_page_opened();
        }
        if self.settings_page().id == crate::settings_remote_access::PAGE {
            self.remote_access_opened();
        }
        if self.settings_page().id == model::privacy::PAGE {
            self.privacy_page_opened();
        }
        if self.settings_page().id == model::settings::troupe_mcp::PAGE {
            self.troupe_mcp_opened();
        }
        if self.settings_page().id == crate::settings_subagents::PAGE {
            self.subagents_opened();
        }
        if self.settings_page().id == model::settings::agents::PAGE {
            self.agents_page_opened();
        }
        if self.settings_page().id == "about" {
            self.about_opened();
        }
        if self.settings_page().id == "skills" {
            let root = self.active_project().and_then(|p| p.path.clone()).unwrap_or_default();
            self.fetch_skills_for(root);
        }
        if self.settings_page().id == "terminal" {
            self.fetch_shells();
        }
    }

    pub fn close_settings(&mut self) {
        self.stop_recording();
        self.settings_ui.custom_agent = Default::default();
        self.remote_access_left();
        self.device_trust_close_settings();
        self.push_close_settings();
        self.close(crate::settings_agents_custom::ICON_PICKER);
        self.close(crate::settings_agents_custom::ADD_DIALOG);
        self.close(APP);
    }

    pub(crate) fn settings_page(&self) -> &'static Page {
        pages::find(&APP_PAGES, self.settings_ui.page.unwrap_or("preferences"))
    }

    pub(crate) fn open_select(&mut self, id: &'static str) {
        self.settings_ui.select = Some(id);
        self.overlays.open(SELECT);
    }

    pub(crate) fn close_select(&mut self) {
        self.settings_ui.select = None;
        self.close(SELECT);
    }

    pub(crate) fn toggle_disclosure(&mut self, id: &'static str) {
        let open = &mut self.settings_ui.open;
        match open.iter().position(|o| *o == id) {
            Some(at) => {
                open.remove(at);
            }
            None => open.push(id),
        }
    }

    /// `handleResetConfirm`: the settings, then the shortcuts.
    fn reset_all_settings(&mut self) {
        log::info!("[settings] reset all settings");
        self.unread_note_reset(crate::sync::Shared::AppSettings);
        self.settings_step(model::settings::Event::Reset);
        self.reset_look();
        self.reset_all_shortcuts();
        self.close(RESET_ALL);
    }

    #[cfg(test)]
    pub(crate) fn reset_all_settings_for_test(&mut self) {
        self.reset_all_settings();
    }

    pub(crate) fn reset_all_shortcuts(&mut self) {
        self.unread_note_reset(crate::sync::Shared::Shortcuts);
        model::shortcuts::step(&mut self.shortcuts, model::shortcuts::Event::ResetAllShortcuts);
        self.save_shortcuts();
        self.close(RESET_SHORTCUTS);
    }
}

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).expect("bundled icon")
}

/// A 28 px rail row (`RAIL_ROW_CLASS`): a page, or Back to app.
fn rail_row(t: &Tokens, key: String, label: &str, glyph_name: &str, active: bool) -> El {
    rail_item(t, key, label, glyph_name, active).w_full()
}

fn rail_item(t: &Tokens, key: String, label: &str, glyph_name: &str, active: bool) -> El {
    let c = &t.colors;
    let ink = if active { c.foreground } else { c.secondary_foreground };
    let mut r = row()
        .key(key)
        .role("button")
        .label(label.to_owned())
        .h(28.0)
        .px(8.0)
        .gap(8.0)
        .radius(6.0)
        .items_center()
        .focusable(true)
        .child(icon(glyph(glyph_name), 14.0).color(ink).a11y_hidden())
        .child(
            text(label)
                .font(TEXT_XS_MEDIUM)
                .color(ink)
                .single_line()
                .truncate()
                .min_w(0.0),
        );
    if active {
        r = r.fill(c.foreground.alpha(0.1));
    } else {
        r = r.hover(c.row_hover).press(c.foreground.alpha(0.06));
    }
    r
}

/// A page row in the rail or the phone's strip. Arrow keys move focus between pages,
/// wrapping at either end, and never change the page: React's `handleCategoryKeyDown` moves
/// focus only (`SettingsLayout.tsx:280-291`).
fn rail_page_row(t: &Tokens, w: Window, id: &'static str, label: &str, glyph_name: &str, active: bool) -> El {
    rail_item(t, format!("page-{id}"), label, glyph_name, active)
        .on_key(move |_s: &mut State, key: &KeyEvent, tx: &mut Tx| rail_key(w, id, key, tx))
}

fn rail_key(w: Window, id: &'static str, key: &KeyEvent, tx: &mut Tx) -> bool {
    let forward = matches!(key.key, Key::Down | Key::Right);
    let back = matches!(key.key, Key::Up | Key::Left);
    if !forward && !back {
        return false;
    }
    let pages = w.pages();
    let Some(index) = pages.iter().position(|page| page.id == id) else {
        return false;
    };
    let len = pages.len();
    let next = if forward {
        (index + 1) % len
    } else {
        (index + len - 1) % len
    };
    tx.focus(format!("page-{}", pages[next].id), true);
    true
}

fn rail(s: &State, t: &'static Tokens, w: Window) -> El {
    let c = &t.colors;
    let active = s.window_page(w).id;
    let mut nav = col()
        .key("settings-nav")
        .role("navigation")
        .label("Settings pages")
        .w_full()
        .gap(1.0)
        .px(12.0)
        // Room above the first row so its 2 px focus ring is not cut by the scroll area.
        .pt(2.0)
        .pb(12.0);
    let mut last_group = None;
    let searching = s.settings_searching();
    if searching {
        nav = nav.children(crate::settings_search::results(s, t, w, false));
    }
    for page in w.pages().iter().filter(|_| !searching) {
        if page.group != last_group {
            if let Some(group) = page.group {
                nav = nav.child(
                    row()
                        .key(format!("group-{group}"))
                        .w_full()
                        .px(8.0)
                        .pt(16.0)
                        .pb(4.0)
                        .child(text(group).font(TEXT_XS).color(c.muted_foreground)),
                );
            }
            last_group = page.group;
        }
        let id = page.id;
        nav = nav.child(
            rail_page_row(t, w, id, page.label, page.icon, id == active)
                .w_full()
                .on_press(move |s: &mut State, tx: &mut Tx| s.pick_page_at_top(w, id, tx)),
        );
    }
    let search = crate::settings_search::field(s, t, false);
    // `flex-col gap-1 px-3`, then the search band's `md:pt-1`.
    let mut back = col().key("back-band").px(12.0).gap(4.0).child(
        rail_row(t, "settings-back".into(), "Back to app", "ArrowLeft", false).on_press(move |s: &mut State| s.close_window(w)),
    );
    if w == Window::App {
        back = back.children(computer_picker(s, t, false));
    }
    if let Some(subtitle) = subtitle(s, w) {
        back = back.child(
            col()
                .key("rail-title")
                .w_full()
                .px(8.0)
                .pt(8.0)
                .pb(4.0)
                .child(text(w.title()).font(TEXT_XS_MEDIUM).color(c.foreground).truncate())
                .child(text(subtitle).font(TEXT_XS).color(c.muted_foreground).truncate()),
        );
    }
    col()
        .key("settings-rail")
        .w(RAIL)
        .h_full()
        .fill(ui::glass::well(t, c.sidebar_background))
        .items_stretch()
        .child(el().key("top").h(44.0))
        .child(back)
        .child(search)
        .child(ui::scroll_area(t, "settings-nav-scroll", nav))
}

/// With more than one computer connected, the computers Settings can edit, This computer
/// first. The one it edits is marked; pressing another edits that one. `compact`: the narrow
/// layout's scrolling strip under the title, instead of the rail's list.
fn computer_picker(s: &State, t: &'static Tokens, compact: bool) -> Option<El> {
    if s.fleet.parked.is_empty() {
        return None;
    }
    let c = &t.colors;
    let shown = s.host_switcher.active_host_id.clone();
    let rows = crate::rail_hosts_view::computers(s).into_iter().map(|(id, _)| {
        let name = crate::rail_hosts_view::computer_label(s, &id);
        let glyph_name = if id == model::remote_cache::LOCAL_HOST_ID { "Monitor" } else { "Server" };
        let editing = id == shown;
        let item = rail_item(t, format!("settings-computer-{id}"), &name, glyph_name, editing);
        let mut r = if compact { item.h(44.0) } else { item.w_full() }.role("radio").checked(editing);
        if !editing {
            r = r.on_press(move |s: &mut State| s.settings_edit_computer(&id));
        }
        r
    });
    if compact {
        let strip = row()
            .key("settings-computers")
            .role("radiogroup")
            .label("Computer to edit")
            .gap(1.0)
            .px(12.0)
            .pb(8.0)
            .children(rows);
        return Some(row().key("computers-scroll").w_full().scroll_x().child(strip));
    }
    let list = col()
        .key("settings-computers")
        .role("radiogroup")
        .label("Computer to edit")
        .w_full()
        .gap(1.0)
        .child(
            row()
                .key("settings-computers-title")
                .w_full()
                .px(8.0)
                .pt(8.0)
                .pb(4.0)
                .child(text("Computer").font(TEXT_XS).color(c.muted_foreground)),
        )
        .children(rows);
    Some(list)
}

/// The line under the window's title: the project's name.
fn subtitle(s: &State, w: Window) -> Option<String> {
    match w {
        Window::App => None,
        Window::Project => s.settings_project().map(|p| p.name.clone()),
    }
}

/// The narrow layout's top: the title and Close, then the pages as a scrolling strip.
fn phone_bar(s: &State, t: &'static Tokens, w: Window) -> El {
    let c = &t.colors;
    let active = s.window_page(w).id;
    let mut strip = row()
        .key("settings-strip")
        .role("navigation")
        .label("Settings pages")
        .gap(1.0)
        .px(12.0)
        .pb(8.0);
    let searching = s.settings_searching();
    if searching {
        strip = strip.children(crate::settings_search::results(s, t, w, true));
    }
    for page in w.pages().iter().filter(|_| !searching) {
        let id = page.id;
        strip = strip.child(
            rail_page_row(t, w, id, page.label, page.icon, id == active)
                .h(44.0)
                .on_press(move |s: &mut State, tx: &mut Tx| s.pick_page_at_top(w, id, tx)),
        );
    }
    let mut title = col().key("words").grow(1.0).min_w(0.0).py(8.0).child(text(w.title()).font(TEXT_SM_SEMIBOLD).color(c.foreground).truncate());
    if let Some(subtitle) = subtitle(s, w) {
        title = title.child(text(subtitle).font(TEXT_XS).color(c.muted_foreground).truncate());
    }
    col()
        .key("settings-phone-bar")
        .w_full()
        .fill(ui::glass::well(t, c.sidebar_background))
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .child(
            row()
                .key("title")
                .w_full()
                .min_h(48.0)
                .pl(16.0)
                .pr(10.0)
                .items_center()
                .child(title)
                .child(
                    ui::quiet_icon_button(t, glyph("X"), format!("Close {}", w.title()), 44.0, 16.0)
                        .key("settings-close")
                        .on_press(move |s: &mut State| s.close_window(w)),
                ),
        )
        .children(if w == Window::App { computer_picker(s, t, true) } else { None })
        .child(crate::settings_search::field(s, t, true))
        .child(row().key("strip-scroll").w_full().scroll_x().child(strip))
}

/// The page column's width in a `window_w` wide window.
fn column_width(window_w: f32, phone: bool) -> f32 {
    let body = if phone { window_w - 2.0 * PHONE_PAD } else { window_w - RAIL - 2.0 * PAD };
    body.clamp(0.0, ui::settings::COLUMN)
}

fn page_body(s: &State, t: &'static Tokens, w: Window, phone: bool, window_w: f32, layer: &mut Vec<El>) -> El {
    let page = s.window_page(w);
    let mut column = col()
        .key(format!("settings-page-{}", page.id))
        .role("region")
        .label(page.label)
        .w_full()
        .max_w(ui::settings::COLUMN)
        .items_stretch();
    // A server's detail page has its own title (`SettingsSection` `subpage`).
    if !(page.id == crate::settings_mcp::PAGE && s.mcp_ui.detail.is_some()) {
        let about = if page.id == "skills" && s.skills_by_dollar() { ui::settings::pages::DOLLAR_SKILLS } else { page.description };
        column = column.child(ui::settings::header(t, page.label, about));
    }
    let width = column_width(window_w, phone);
    let groups = ui::settings::page(width, || {
        ui::settings::marking(s.settings_target(), || match page.owner {
            Owner::Here if w == Window::Project => crate::project_settings_view::page(s, t, page.id, phone, layer),
            Owner::Here => crate::settings_pages::page(s, t, page.id, phone, layer),
        })
    });
    let gap = if width >= ui::settings::SPLIT_FROM { 24.0 } else { 32.0 };
    log::debug!("[settings] page {} column {width} split {}", page.id, width >= ui::settings::SPLIT_FROM);
    column = column.child(col().key("groups").w_full().gap(gap).items_stretch().children(groups));
    ui::scroll_area(
        t,
        crate::settings_search::PAGE_SCROLL,
        row()
            .key("settings-page-pad")
            .w_full()
            .px(if phone { PHONE_PAD } else { PAD })
            .pt(if phone { 24.0 } else { 20.0 })
            .pb(80.0)
            .justify_center()
            .child(column),
    )
}

pub fn build(s: &State, t: &'static Tokens, phone: bool, (width, height): (f32, f32), titlebar: bool, layer: &mut Vec<El>) {
    let Some(w) = s.settings_window() else {
        return;
    };
    let c = &t.colors;
    let mut frame = if phone { col() } else { row() }
        .key("settings-window")
        .role("dialog")
        .label(w.title())
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .float_fill(t, c.background)
        .items_stretch();
    let mut inner = Vec::new();
    let body = page_body(s, t, w, phone, width, &mut inner);
    // Where the view is the window's titlebar, the band moves the window under this full-window
    // page and keeps the caption buttons off its controls.
    let band = || titlebar.then(crate::view::titlebar_band);
    let mut main = col()
        .key("settings-main")
        .grow(1.0)
        .items_stretch()
        .children(if phone { None } else { band() })
        .child(col().key("settings-body").grow(1.0).min_h(0.0).child(body));
    if w == Window::Project && s.project_dirty() {
        main = main.child(crate::project_settings_view::footer(t, phone));
    }
    frame = if phone {
        frame.children(band()).child(phone_bar(s, t, w)).child(main.min_h(0.0))
    } else {
        frame.child(rail(s, t, w)).child(main.min_w(0.0).h_full())
    };
    layer.push(frame);
    layer.extend(inner);
    if w == Window::Project {
        let name = s.settings_project().map_or_else(|| "this project".to_owned(), |p| p.name.clone());
        ConfirmDialog::new(LEAVE, format!("Discard your changes to {name}?"), "Leaving loses them.")
            .variant(ConfirmVariant::Danger)
            .confirm_label("Leave")
            .cancel_label("Cancel")
            .open(s.overlays.is_open(LEAVE))
            .on_cancel(|s: &mut State| s.close(LEAVE))
            .on_confirm(|s: &mut State| s.leave_project_settings())
            .build(t, layer);
        return;
    }
    crate::settings_profiles::editor(s, t, layer);
    crate::settings_mcp_dialog::server_dialog(s, t, phone, height, layer);
    crate::settings_mcp_dialog::paste_dialog(s, t, layer);
    crate::mcp_install_view::install_dialog(s, t, phone, height, layer);
    crate::settings_browser::clear_confirm(s, t, layer);
    crate::device_trust_view::revoke_confirm(s, t, layer);
    crate::device_trust_view::access_confirm(s, t, layer);
    crate::device_trust_removed::forget_confirm(s, t, layer);
    crate::settings_remote_access_devices_view::add_device_sheet(s, t, phone, layer);
    crate::push_view::move_confirm(s, t, layer);
    ConfirmDialog::new(
        RESET_ALL,
        "Reset all settings?",
        "Every setting goes back to its default, including keyboard shortcuts. Terminal profiles stay. You cannot undo this.",
    )
    .variant(ConfirmVariant::Danger)
    .confirm_label("Reset settings")
    .cancel_label("Cancel")
    .open(s.overlays.is_open(RESET_ALL))
    .on_cancel(|s: &mut State| s.close(RESET_ALL))
    .on_confirm(|s: &mut State| s.reset_all_settings())
    .build(t, layer);
    ConfirmDialog::new(
        RESET_SHORTCUTS,
        "Reset all shortcuts?",
        "Every keyboard shortcut goes back to its default keys. You cannot undo this.",
    )
    .variant(ConfirmVariant::Danger)
    .confirm_label("Reset shortcuts")
    .cancel_label("Cancel")
    .open(s.overlays.is_open(RESET_SHORTCUTS))
    .on_cancel(|s: &mut State| s.close(RESET_SHORTCUTS))
    .on_confirm(|s: &mut State| s.reset_all_shortcuts())
    .build(t, layer);
}

#[cfg(test)]
#[path = "settings_view_tests.rs"]
mod tests;
