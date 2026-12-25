//! Your computers (build contract 2026-12-18, mockups `Home.dc.html` and `Phone.dc.html`; React
//! `HostedFleetLobby`): what a signed-in page that is not a computer itself shows on the access
//! token screen. Open is the only button on a row; Disconnect sits in the row's menu; an offline
//! row says why instead of a dead Open; Add a computer opens inline. Open hands over to the
//! Opening screen (`opening_view.rs`).

use model::connect::{DEFAULT_MAX_HOSTS, FleetHostRecord, plan_summary_label};
use model::remote_access::{Status, computer_order, copy, fill};
use model::setup::AuthGate;
use rune::{El, ScrollSpec, TextStyle, col, row, text};
use theme::Tokens;
use ui::ThinBar as _;
use ui::overlay::{Menu, MenuItem, Placement};
use ui::settings::{Tone, toned_notice};
use ui::type_::{TEXT_TOUCH, TEXT_TOUCH_MEDIUM, TEXT_XS, TEXT_XS_MEDIUM, TITLE_LG, sans};
use ui::{Button, ButtonSize, ButtonVariant, Spinner};

use crate::State;
use crate::add_computer::Tab;
use crate::settings_remote_access_view::{glyph, icon_tile, lamp, link};

/// How often the token screen re-reads the fleet while signed in (`HostedFleetLobby`'s 5 s).
pub(crate) const TOKEN_FLEET_REFRESH_SECS: f64 = 5.0;

/// The computer list before its first read (`HostedFleetLobby`'s `FLEET_LOADING`).
pub(crate) const FLEET_LOADING: &str = "Loading your computers…";

const ACCOUNT_MENU: &str = "home-account-menu";

/// Add a computer opens by itself while the account has no computer or a server waits for its
/// code, until the user closes it (React `AddSection`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum AddSection {
    #[default]
    Auto,
    Open,
    Closed,
}

#[derive(Default)]
pub struct Home {
    pub(crate) add: AddSection,
    /// The home called `add_computer_show` and owes the matching `add_computer_hide`.
    add_shown: bool,
    /// "Using your own Troupe Connect server?" is expanded.
    pub(crate) own_server: bool,
    /// The computer Open was pressed on: the Opening screen follows it.
    pub(crate) opening: Option<String>,
}

/// 14 px reading text; 15/24 on a phone (`docs/design/typography.md`).
pub(crate) fn sm(phone: bool, weight: f32) -> TextStyle {
    if phone { sans(15.0, weight, 24.0) } else { sans(14.0, weight, 20.0) }
}

/// 12 px row text; 15/24 on a phone.
pub(crate) fn xs(phone: bool) -> TextStyle {
    if phone { TEXT_TOUCH } else { TEXT_XS }
}

fn menu_key(host_id: &str) -> String {
    format!("home-computer-menu-{host_id}")
}

impl State {
    /// A boot that lands on the token screen with a saved Connect session lists its fleet.
    /// `troupe_connect_boot_with` already read it when the session was saved, so only a
    /// screen with no fleet read yet asks again; the 5 s refresh keeps it current.
    pub(crate) fn first_run_token_gate_fleet(&mut self) {
        if self.first_run.auth == AuthGate::Unauthorized && self.troupe_connect.model.session.is_some() {
            log::info!("[first-run] the token screen lists the signed-in Troupe Connect fleet");
            if self.troupe_connect.fleet_seq == 0 {
                self.troupe_connect_fetch_control_plane();
            }
        }
    }

    /// While the token screen is up with a Connect session the fleet is re-read every
    /// [`TOKEN_FLEET_REFRESH_SECS`] (React's lobby interval); leaving the screen or signing
    /// out stops it. Returns the next due time.
    pub(crate) fn first_run_token_fleet_tick(&mut self, now: f64) -> Option<f64> {
        self.home_sync_add();
        let shown = self.first_run.auth == AuthGate::Unauthorized && self.troupe_connect.model.session.is_some();
        if !shown {
            if self.first_run.token_fleet_refresh_at.take().is_some() {
                log::info!("[first-run] the token screen's fleet refresh stopped");
            }
            return None;
        }
        let due = match self.first_run.token_fleet_refresh_at {
            Some(due) if now < due => return Some(due),
            Some(_) => {
                self.troupe_connect_fetch_control_plane();
                now + TOKEN_FLEET_REFRESH_SECS
            }
            // The screen just opened and already read the fleet: the first refresh is 5 s out.
            None => now + TOKEN_FLEET_REFRESH_SECS,
        };
        self.first_run.token_fleet_refresh_at = Some(due);
        Some(due)
    }

    /// "Sign in with GitHub" on the token screen (`handleConnectSignIn`): the token error goes,
    /// and a failure of the sign-in shows on the screen from now on.
    pub(crate) fn first_run_sign_in(&mut self) {
        log::info!("[first-run] Sign in with GitHub pressed on the token screen");
        self.first_run.token_error = None;
        self.first_run.sign_in_pressed = true;
        self.troupe_connect_sign_in_oauth();
    }

    /// The signed-in fleet has been read successfully at least once for this session.
    /// Before that an empty list means "not known yet", not "no computers".
    pub(crate) fn troupe_connect_fleet_read(&self) -> bool {
        self.troupe_connect.fleet_read_generation == Some(self.troupe_connect.model.sign_in_generation)
    }

    /// The failure the token screen shows for a sign-in (`model::setup::sign_in`).
    pub(crate) fn first_run_sign_in_error(&self) -> Option<String> {
        // Signed in, Your computers shows the error itself (`token-fleet-error`).
        let pressed = self.first_run.sign_in_pressed && self.troupe_connect.model.session.is_none();
        model::setup::sign_in::error_line(pressed, self.troupe_connect.model.error.as_deref())
    }

    /// A computer opened from the token screen replaces the refused server, so the screen
    /// gives way to the shell; a refusal from the new computer brings it back.
    pub(crate) fn first_run_leave_token_gate(&mut self) {
        if self.first_run.auth == AuthGate::Unauthorized {
            log::info!("[first-run] a Troupe Connect computer was opened from the token screen");
            self.first_run.auth = AuthGate::Ok;
            self.first_run.token_error = None;
            self.first_run.sign_in_pressed = false;
        }
    }

    /// Your computers takes the token screen: signed in, on a page that is not a computer.
    pub(crate) fn home_shown(&self) -> bool {
        self.first_run.auth == AuthGate::Unauthorized
            && self.troupe_connect.model.session.is_some()
            && !self.first_run_is_direct()
    }

    fn home_fleet_loading(&self) -> bool {
        !self.troupe_connect_fleet_read() && self.troupe_connect.model.fleet_hosts.is_empty()
    }

    /// Add a computer shows on Your computers.
    pub(crate) fn home_add_open(&self) -> bool {
        let m = &self.troupe_connect.model;
        self.home_shown()
            && match self.home.add {
                AddSection::Open => true,
                AddSection::Closed => false,
                AddSection::Auto => {
                    !self.home_fleet_loading() && (m.fleet_hosts.is_empty() || !m.pending_requests.is_empty())
                }
            }
    }

    /// Start or stop Add a computer's account watch as the section comes and goes. A server
    /// that asks to join while it shows brings It's a server forward, until the user picks a
    /// tab themselves (React `AddComputerSteps`).
    pub(crate) fn home_sync_add(&mut self) {
        let open = self.home_add_open();
        let waiting = !self.troupe_connect.model.pending_requests.is_empty();
        if open && !self.home.add_shown {
            self.add_computer_show(if waiting { Tab::Server } else { Tab::Screen });
            self.home.add_shown = true;
        } else if open && waiting && !self.add_computer.picked && self.add_computer.tab != Tab::Server {
            log::info!("[home] a server asks to join: Add a computer shows It's a server");
            self.add_computer.tab = Tab::Server;
        } else if !open && self.home.add_shown {
            self.add_computer_hide();
            self.home.add_shown = false;
        }
    }

    pub(crate) fn home_set_add(&mut self, open: bool) {
        if open {
            log::info!("[home] Add a computer opened on Your computers");
        }
        self.home.add = if open { AddSection::Open } else { AddSection::Closed };
        self.home_sync_add();
    }

    /// Open on a row: the computer replaces the token screen and the Opening screen follows it.
    pub(crate) fn home_open(&mut self, host_id: &str) {
        log::info!("[home] opening {host_id} from Your computers");
        self.home.opening = Some(host_id.to_owned());
        self.troupe_connect_switch_to_host(host_id);
    }

    fn home_disconnect(&mut self, host_id: &str) {
        log::info!("[home] disconnecting {host_id} from Your computers");
        self.close(&menu_key(host_id));
        self.troupe_connect_remove_fleet_host(host_id);
    }

    fn home_sign_out(&mut self) {
        log::info!("[home] signed out from Your computers");
        self.close(ACCOUNT_MENU);
        self.troupe_connect_sign_out();
    }

    fn home_save_server(&mut self) {
        let typed = self.troupe_connect.url_edit.text.trim();
        if typed.is_empty() || typed == self.troupe_connect.model.connect_url {
            return;
        }
        log::info!("[home] switching Your computers to another Troupe Connect server");
        self.troupe_connect_save_url();
    }
}

fn touch(el: El, phone: bool) -> El {
    if phone { el.min_h(44.0) } else { el }
}

/// One computer: its name and status line, why it is offline, Open when online, and its menu.
fn host_row(s: &State, t: &'static Tokens, phone: bool, host: &FleetHostRecord, primary: bool, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let id = host.host_id.clone();
    let status = if host.online { Status::Online } else { Status::Offline };
    let line = if host.online && host.repos.len() == 1 {
        copy("home.online.one").to_owned()
    } else if host.online {
        fill("home.online.line", &[("n", &host.repos.len().to_string())])
    } else if host.last_seen_at_ms > 0 {
        let rel = model::device_trust::format_device_last_seen_with(host.last_seen_at_ms, s.device_trust_now_ms(), |ms| {
            crate::ids::short_date_with_year(ms as f64)
        });
        fill("home.offline.line", &[("rel", &rel)])
    } else {
        status.word().to_owned()
    };
    let mut status_line = row().gap(6.0).items_center();
    if let Some(dot) = lamp(t, status.lamp()) {
        status_line = status_line.child(dot);
    }
    let status_line = status_line.child(text(line).font(xs(phone)).color(c.muted_foreground).wrap().min_w(0.0));
    let mut words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text(host.display_name.clone()).font(sm(phone, 500.0)).color(c.foreground).single_line().truncate())
        .child(status_line);
    if !host.online {
        let why = fill("home.offline.why", &[("name", &host.display_name)]);
        words = words.child(text(why).key("why").font(xs(phone)).color(c.foreground).wrap());
    }
    let mut out = row()
        .key(format!("token-fleet-{id}"))
        .role("listitem")
        .w_full()
        .pl(16.0)
        .pr(8.0)
        .py(12.0)
        .gap(12.0)
        .items_center()
        .child(icon_tile(t, "Monitor").w(28.0).h(28.0))
        .child(words);
    if host.online {
        let open_id = id.clone();
        let open = Button::new(copy("home.open"))
            .variant(if primary { ButtonVariant::Default } else { ButtonVariant::Secondary })
            .size(ButtonSize::Sm)
            .build(t)
            .key(format!("token-fleet-open-{id}"))
            .on_press(move |s: &mut State| s.home_open(&open_id));
        out = out.child(touch(open, phone));
    }
    let key = menu_key(&id);
    // `size-7` (44 on a phone) through `side`: a size set after `build` lands on the icon-xs
    // hit box, not the button.
    let trigger = Button::icon_only(glyph("MoreHorizontal"), fill("home.menu.more", &[("name", &host.display_name)]), ButtonSize::IconXs)
        .variant(ButtonVariant::Ghost)
        .disabled(s.troupe_connect.removing_hosts.contains(&id))
        .side(if phone { 44.0 } else { 28.0 })
        .build(t)
        .key(format!("token-fleet-more-{id}"))
        .on_press({
            let key = key.clone();
            move |s: &mut State| s.overlays.open(key.clone())
        });
    let close_key = key.clone();
    // React's `min-w-44`: the row sets the width, so "Disconnect from my account" fits.
    let menu = Menu::new(key.clone())
        .min_width(176.0)
        .placement(Placement::BottomEnd)
        .open(s.overlays.is_open(&key))
        .on_close(move |s: &mut State| s.close(&close_key))
        .item(MenuItem::new(copy("home.menu.disconnect")).destructive().on_select(move |s: &mut State| s.home_disconnect(&id)))
        .build(t, layer, trigger);
    out.child(menu)
}

fn account_menu(s: &State, t: &'static Tokens, phone: bool, login: &str, layer: &mut Vec<El>) -> El {
    let open = s.overlays.is_open(ACCOUNT_MENU);
    let mut trigger = Button::new(fill("account.login", &[("login", login)]))
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Sm)
        .ink(t.colors.muted_foreground);
    if open {
        // React's `data-[state=open]:bg-foreground/[0.06]`.
        trigger = trigger.fill(t.colors.foreground.alpha(0.06));
    }
    let trigger = trigger.build(t).key("home-account").on_press(|s: &mut State| s.overlays.open(ACCOUNT_MENU));
    Menu::new(ACCOUNT_MENU)
        .min_width(176.0)
        .placement(Placement::BottomEnd)
        .open(open)
        .on_close(|s: &mut State| s.close(ACCOUNT_MENU))
        .item(MenuItem::new(copy("account.signOut")).on_select(|s: &mut State| s.home_sign_out()))
        .build(t, layer, touch(trigger, phone))
}

/// Add a computer: a button, or the base steps under a title with Close.
fn add_section(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    if !s.home_add_open() {
        return Button::new(copy("addComputer.title"))
            .icon(glyph("Plus"))
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Touch)
            .build(t)
            .key("home-add-computer")
            .w_full()
            .on_press(|s: &mut State| s.home_set_add(true));
    }
    let side = if phone { 44.0 } else { 32.0 };
    let close = Button::icon_only(glyph("X"), copy("addComputer.close"), ButtonSize::IconSm)
        .variant(ButtonVariant::Ghost)
        .side(side)
        .build(t)
        .key("home-add-computer-close")
        .on_press(|s: &mut State| s.home_set_add(false));
    col()
        .key("home-add-computer-section")
        .role("region")
        .label(copy("addComputer.title"))
        .w_full()
        .padding(16.0)
        .gap(16.0)
        .radius(8.0)
        .border(1.0, c.border)
        .child(
            row()
                .w_full()
                .gap(12.0)
                .items_center()
                .justify_between()
                .child(text(copy("addComputer.title")).font(sm(phone, 600.0)).color(c.foreground).role("heading"))
                .child(close),
        )
        .child(crate::add_computer_view::add_computer_steps(s, t, phone))
}

/// The plan line, and the own-server link that opens the server field from setup.
fn footer(s: &State, t: &'static Tokens, phone: bool, plan_line: Option<String>) -> El {
    let c = &t.colors;
    let expanded = s.home.own_server;
    // A phone has no room for both on one line: the link wraps under the plan line, as in React.
    let mut top = if phone { col().gap(8.0).items_start() } else { row().gap(16.0).items_center().justify_between() }
        .key("home-footer")
        .w_full();
    if let Some(line) = plan_line {
        let line = text(line).key("token-fleet-plan").font(xs(phone)).color(c.muted_foreground).wrap();
        top = top.child(if phone { line.w_full() } else { line.min_w(0.0).shrink() });
    }
    top = top.child(
        link(t, copy("home.ownServer"), "home-own-server")
            .expanded(expanded)
            .on_press(|s: &mut State| s.home.own_server = !s.home.own_server),
    );
    let mut out = col().w_full().gap(12.0).child(top);
    if expanded {
        let typed = s.troupe_connect.url_edit.text.trim();
        let unchanged = typed.is_empty() || typed == s.troupe_connect.model.connect_url;
        let field = ui::panel_field(t, &s.troupe_connect.url_edit, copy("advanced.serverUrl"), phone)
            .key("home-server-url")
            .w_full()
            .h(if phone { 44.0 } else { 32.0 })
            .on_edit(|s: &mut State| {
                s.troupe_connect.url_dirty = true;
                &mut s.troupe_connect.url_edit
            })
            .on_submit(|s: &mut State, _tx: &mut rune::Tx| s.home_save_server());
        let save = Button::new(copy("advanced.save"))
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Sm)
            .disabled(unchanged)
            .build(t)
            .key("home-save-server-url")
            .on_press(|s: &mut State| s.home_save_server());
        out = out.child(
            row()
                .w_full()
                .gap(8.0)
                .items_end()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(4.0)
                        .child(text(copy("advanced.serverUrl")).font(if phone { TEXT_TOUCH_MEDIUM } else { TEXT_XS_MEDIUM }).color(c.foreground))
                        .child(field),
                )
                .child(touch(save, phone)),
        );
    }
    out
}

/// Your computers, in place of the token screen, while [`State::home_shown`].
pub(crate) fn home(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> Option<El> {
    if !s.home_shown() {
        return None;
    }
    let c = &t.colors;
    let m = &s.troupe_connect.model;
    let login = m.session.as_ref().and_then(|s| s.user.as_ref()).map_or("you", |u| u.github_login.as_str());
    let max_hosts = m
        .entitlement
        .as_ref()
        .map(|e| e.max_hosts)
        .or_else(|| m.meta.as_ref().map(|meta| meta.default_max_hosts))
        .unwrap_or(DEFAULT_MAX_HOSTS);
    let active = m.entitlement.as_ref().map_or(m.fleet_hosts.len() as u32, |e| e.active_hosts);
    let plan = m.entitlement.as_ref().map_or("free", |e| e.plan.as_str());
    let fleet_loading = s.home_fleet_loading();
    let header = row()
        .key("home-header")
        .w_full()
        .h(56.0)
        .px(20.0)
        .gap(12.0)
        .items_center()
        .justify_between()
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .child(text("Troupe").font(sm(phone, 600.0)).color(c.foreground))
        .child(account_menu(s, t, phone, login, layer));
    let mut body = col().key("token-fleet").w_full().max_w(672.0).px(20.0).py(32.0).gap(24.0).child(
        col()
            .w_full()
            .gap(6.0)
            .child(text(copy("home.title")).font(TITLE_LG).color(c.foreground).role("heading"))
            .child(text(copy("home.body")).font(sm(phone, 400.0)).color(c.muted_foreground).wrap()),
    );
    // Back here because the opened computer refused this device's key: why, and Pair again.
    if let Some(notice) = crate::first_run_view::refused_key_notice(s, t, phone) {
        body = body.child(notice);
    }
    // `SettingsNotice`: the plan limit stands over a plain error, as in React.
    if let Some(quota) = &m.quota_exceeded {
        let limit = fill("status.limit.title", &[("n", &quota.active_hosts.to_string()), ("max", &quota.max_hosts.to_string())]);
        let line = format!("{limit}. {}", copy("status.limit.action"));
        body = body.child(toned_notice(t, "token-fleet-quota-warning", Tone::Warning, &line));
    } else if let Some(error) = &m.error {
        body = body.child(toned_notice(t, "token-fleet-error", Tone::Danger, error));
    }
    if fleet_loading {
        body = body.child(
            row()
                .key("token-fleet-loading")
                .role("status")
                .w_full()
                .px(16.0)
                .py(16.0)
                .gap(8.0)
                .items_center()
                .radius(8.0)
                .border(1.0, c.border)
                .child(Spinner::new().size(14.0).decorative().build(c.muted_foreground, false))
                .child(text(FLEET_LOADING).font(xs(phone)).color(c.muted_foreground)),
        );
    } else if !m.fleet_hosts.is_empty() {
        let keyed: Vec<(bool, bool, &str)> = m.fleet_hosts.iter().map(|h| (false, h.online, h.display_name.as_str())).collect();
        let order = computer_order(&keyed);
        let first_online = order.iter().map(|&i| &m.fleet_hosts[i]).find(|h| h.online).map(|h| h.host_id.as_str());
        let rows = order
            .iter()
            .map(|&i| &m.fleet_hosts[i])
            .map(|host| host_row(s, t, phone, host, first_online == Some(host.host_id.as_str()), layer))
            .collect();
        // React's `SETTINGS_CARD_CLASS` list: the settings card, 0.5 px rules between rows.
        body = body.child(ui::settings::card(t, "token-fleet-list", rows).role("list").label(copy("home.title")));
    }
    let plan_line = (!fleet_loading || m.entitlement.is_some()).then(|| {
        if plan == "free" {
            fill("home.plan", &[("n", &active.to_string()), ("max", &max_hosts.to_string())])
        } else {
            plan_summary_label(plan, active, max_hosts)
        }
    });
    let body = body.child(add_section(s, t, phone)).child(footer(s, t, phone, plan_line));
    Some(
        col().key("home").w_full().h_full().fill(c.background).child(header).child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .items_center()
                .child(body)
                .scroll(ScrollSpec { stick_bottom: false }).thin_bar(t),
        ),
    )
}
