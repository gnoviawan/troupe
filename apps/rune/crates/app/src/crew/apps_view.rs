//! Crew Settings → Apps (mockup 44): a search, Installed or All, and one card per app; and the
//! side sheet of an installed app. The row pieces are shared with About's Abilities tab and with
//! the install dialog's last step.

use model::crew::CrewMemberView;
use model::settings::mcp::{self as servers, Object, Tone};
use model::settings::mcp_catalog::{self as catalog, Block, More, Row, Search};
use rune::{El, TextEdit, col, el, icon, row, text, text_input};
use serde_json::Value;
use theme::Tokens;
use ui::ThinBar as _;
use ui::overlay::{FieldMenu as _, Sheet};
use ui::settings::{StatusTone, card, empty_state, letter_tile, status_word};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Spinner, Switch, SwitchSize};

use super::apps::{AppState, Tab};
use crate::State;
use crate::mcp_catalog::CatalogStatus;
use crate::settings_mcp::id_of;

const GAP: f32 = 8.0;
const COLUMN: f32 = 960.0;
const SHEET: f32 = 420.0;

/// 12 px words on a wide window, 15 px on a phone.
pub(super) fn words(phone: bool, weight: f32) -> rune::TextStyle {
    if phone { sans(15.0, weight, 20.0) } else { sans(12.0, weight, 16.0) }
}

pub(super) fn tone_of(tone: Tone) -> StatusTone {
    match tone {
        Tone::Success => StatusTone::Success,
        Tone::Warning => StatusTone::Warning,
        Tone::Danger => StatusTone::Danger,
        Tone::Muted => StatusTone::Muted,
    }
}

/// An app's logo, the icon its server gives, or its letter.
pub(super) fn tile(s: &State, t: &Tokens, name: &str, id: Option<&str>, side: f32) -> El {
    let image = id.and_then(|id| s.mcp_icon_image(id));
    ui::composer::connectors::server_logo(t, name, image.as_ref(), side).unwrap_or_else(|| letter_tile(t, name, side))
}

fn quiet(t: &Tokens, phone: bool, line: impl Into<String>) -> El {
    let line: String = line.into();
    text(line).font(words(phone, 400.0)).color(t.colors.muted_foreground)
}

fn button(t: &Tokens, key: &str, label: &str, variant: ButtonVariant, disabled: bool, phone: bool) -> El {
    Button::new(label)
        .variant(variant)
        .size(ButtonSize::Xs)
        .disabled(disabled)
        .build(t)
        .key(key.to_owned())
        .min_h(if phone { 44.0 } else { 28.0 })
}

/// "Finish in your browser", while the sign-in page is open there.
pub(super) fn waiting(t: &Tokens, phone: bool) -> El {
    row()
        .key("sign-in-waiting")
        .role("status")
        .min_w(0.0)
        .gap(6.0)
        .items_center()
        .child(Spinner::new().size(12.0).decorative().build(t.colors.muted_foreground, false))
        .child(quiet(t, phone, "Finish in your browser").single_line().truncate().min_w(0.0))
}

/// Starts a sign-in, or starts it over after a failure.
pub(super) fn sign_in(s: &State, t: &Tokens, id: &str, phone: bool) -> El {
    let label = if s.mcp_ui.sign_in_errors.contains_key(id) { "Try again" } else { "Sign in again" };
    let target = id.to_owned();
    button(t, "sign-in", label, ButtonVariant::Secondary, s.crew_apps_view_only().is_some(), phone)
        .on_press(move |s: &mut State| s.connect_mcp(&target))
}

pub(super) fn cancel_sign_in(t: &Tokens, id: &str, phone: bool) -> El {
    let target = id.to_owned();
    button(t, "sign-in-cancel", "Cancel", ButtonVariant::Ghost, false, phone)
        .on_press(move |s: &mut State| s.acp_step(model::acp::Event::CancelMcpOAuth(target.clone())))
}

/// Why the last sign-in failed.
pub(super) fn sign_in_error(s: &State, t: &Tokens, id: &str, phone: bool) -> Option<El> {
    let reason = s.mcp_ui.sign_in_errors.get(id)?;
    Some(text(reason.clone()).key("sign-in-error").role("alert").font(words(phone, 400.0)).color(t.colors.destructive).wrap())
}

/// A switch per member that edits their `mcpServers`.
pub(super) fn who_can_use(s: &State, t: &'static Tokens, app: &str, app_name: &str, phone: bool) -> El {
    let locked = s.crew_apps_locked();
    let still = locked.is_some() || s.crew_ui.mutation_pending;
    let using: Vec<&str> = s.app_users(app).iter().map(|m| m.id.as_str()).collect();
    let mut rows: Vec<El> = s.crew.members.iter().map(|m| member_row(s, t, m, (app, app_name), using.contains(&m.id.as_str()), still, phone)).collect();
    if rows.is_empty() && locked.is_none() {
        rows.push(row().key("crew-app-no-members").px(14.0).py(12.0).child(quiet(t, phone, "Nobody works here yet. Hire someone, then give them this app.").wrap().grow(1.0).min_w(0.0)));
    }
    let mut out = col().key("crew-app-members").w_full().gap(8.0);
    if !rows.is_empty() {
        out = out.child(card(t, "crew-app-members-card", rows));
    }
    out.children(locked.map(|reason| quiet(t, phone, reason).wrap().key("crew-app-members-locked")))
}

fn member_row(s: &State, t: &'static Tokens, m: &CrewMemberView, (app, app_name): (&str, &str), on: bool, still: bool, phone: bool) -> El {
    let (member, target) = (m.id.clone(), app.to_owned());
    row()
        .key(format!("crew-app-member-{}", m.id))
        .w_full()
        .min_h(if phone { 56.0 } else { 48.0 })
        .px(14.0)
        .py(8.0)
        .gap(10.0)
        .items_center()
        .child(super::member_view::avatar(s, m, 24.0, ui::crew_face::Motion::Still))
        .child(
            col()
                .key("words")
                .grow(1.0)
                .min_w(0.0)
                .child(text(m.name.clone()).font(words(phone, 500.0)).color(t.colors.foreground).single_line().truncate())
                .child(quiet(t, phone, m.job.clone()).single_line().truncate()),
        )
        .child(
            Switch::new(on)
                .size(if phone { SwitchSize::Default } else { SwitchSize::Sm })
                .label(format!("{} can use {app_name}", m.name))
                .disabled(still)
                .build(t)
                .key(format!("crew-app-member-{}-switch", m.id))
                .on_press(move |s: &mut State| s.toggle_member_list(&member, "mcpServers", &target, !on)),
        )
}

/// The one line under an installed app's name: the catalog's, else where it runs.
fn line_of(s: &State, server: &Object) -> String {
    let listing = server.get("catalog").and_then(|c| c.get("name")).and_then(Value::as_str);
    let from_catalog = listing.and_then(|name| s.mcp_ui.catalog.listed.get(name)).map(|r| r.description.clone()).filter(|d| !d.is_empty());
    from_catalog.unwrap_or_else(|| if servers::is_remote(server) { format!("Connects to {}", host_of(servers::target(server))) } else { "Runs on this computer".into() })
}

/// The host of a server URL, without the scheme, a login or the path.
pub(super) fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    authority.rsplit_once('@').map_or(authority, |(_, host)| host)
}

fn state_word(state: AppState) -> (StatusTone, &'static str) {
    match state {
        AppState::On => (StatusTone::Success, "On"),
        AppState::Off => (StatusTone::Muted, "Off"),
        AppState::Checking => (StatusTone::Muted, "Checking…"),
        AppState::Unreachable => (StatusTone::Danger, "Unreachable"),
        AppState::SignIn => (StatusTone::Warning, "Needs sign-in"),
        AppState::Waiting => (StatusTone::Muted, "Finish in your browser"),
    }
}

fn state_mark(t: &Tokens, state: AppState) -> El {
    let (tone, word) = state_word(state);
    status_word(t, "state", tone, word, state == AppState::Checking)
}

/// The card both lists draw: a tile, the words, and the state or its button at the right.
fn app_card(t: &Tokens, key: String, label: String, tile: El, lines: Vec<El>, right: Option<El>) -> El {
    let c = &t.colors;
    row()
        .key(key)
        .role("group")
        .label(label)
        .min_h(80.0)
        .padding(12.0)
        .gap(12.0)
        .items_start()
        .radius(12.0)
        .fill(c.card)
        .border(1.0, c.border)
        .child(tile)
        .child(col().key("words").grow(1.0).min_w(0.0).children(lines))
        .children(right)
}

/// An app that is in.
fn installed_card(s: &State, t: &'static Tokens, server: &Object, line: String, phone: bool) -> El {
    let c = &t.colors;
    let id = id_of(server).to_owned();
    let name = s.app_name(server).to_owned();
    let state = s.app_state(server);
    let users: Vec<&str> = s.app_users(&id).iter().map(|m| m.name.as_str()).collect();
    let users = if users.is_empty() { "Nobody uses it yet".to_owned() } else { users.join(", ") };
    let (open, open_name) = (id.clone(), id.clone());
    let mut lines = vec![
        text(name.clone())
            .key("name")
            .role("button")
            .focusable(true)
            .font(words(phone, 500.0))
            .color(if state == AppState::Off { c.muted_foreground } else { c.foreground })
            .single_line()
            .truncate()
            .on_press(move |s: &mut State| s.crew_apps.sheet = Some(open_name.clone())),
        quiet(t, phone, line).single_line().truncate(),
    ];
    lines.push(match state {
        AppState::Waiting => waiting(t, phone).mt(6.0),
        AppState::SignIn => sign_in_error(s, t, &id, phone).map_or_else(|| quiet(t, phone, users.clone()).single_line().truncate(), |e| e.max_lines(2)).mt(6.0),
        _ => quiet(t, phone, users.clone()).key("users").single_line().truncate().mt(6.0),
    });
    let right = match state {
        AppState::SignIn => Some(sign_in(s, t, &id, phone)),
        AppState::Waiting => None,
        state => Some(state_mark(t, state)),
    };
    let label = format!("{name}, {}, {users}", state_word(state).1);
    app_card(t, format!("crew-app-{id}"), label, tile(s, t, &name, Some(&id), 28.0), lines, right)
        .hover(c.secondary)
        .on_press(move |s: &mut State| s.crew_apps.sheet = Some(open.clone()))
}

/// An app of the catalog that is not in yet.
fn catalog_card(s: &State, t: &'static Tokens, r: &Row, blocked: bool, phone: bool) -> El {
    let name = r.display_name().to_owned();
    let reason = r.reason.as_ref().map(catalog::reason_text).filter(|w| !w.is_empty());
    let line = reason.unwrap_or_else(|| r.description.clone());
    let lines = vec![
        text(name.clone()).key("name").font(words(phone, 500.0)).color(t.colors.foreground).single_line().truncate(),
        quiet(t, phone, line).wrap().max_lines(2),
    ];
    let listed = r.name.clone();
    let add = button(t, &format!("crew-app-add-{}", r.name), "Add", ButtonVariant::Secondary, blocked || r.state != "installable", phone)
        .label(format!("Add {name}"))
        .on_press(move |s: &mut State| {
            let who = s.crew_apps_for();
            s.install_start_for(&listed, who);
        });
    app_card(t, format!("crew-app-catalog-{}", r.name), name.clone(), tile(s, t, &name, None, 28.0), lines, Some(add))
}

fn grid(key: &str, cards: Vec<El>, per_row: usize) -> El {
    let mut out = col().key(key.to_owned()).w_full().gap(GAP).items_stretch();
    let mut cards = cards.into_iter().peekable();
    let mut line = 0;
    while cards.peek().is_some() {
        let mut cells: Vec<El> = cards.by_ref().take(per_row).collect();
        cells.resize_with(per_row, el);
        out = out.child(
            row()
                .key(format!("line-{line}"))
                .w_full()
                .gap(GAP)
                .items_stretch()
                .children(cells.into_iter().map(|cell| cell.flex_basis(0.0).grow(1.0).min_w(0.0))),
        );
        line += 1;
    }
    out
}

/// A box with one line and maybe a button, where the cards would be.
fn note(t: &Tokens, key: &str, line: String, spinner: bool, action: Option<El>, phone: bool) -> El {
    let mut out = row().key(key.to_owned()).role("status").w_full().px(16.0).py(12.0).gap(12.0).items_center().radius(12.0).fill(t.colors.card).border(1.0, t.colors.border);
    if spinner {
        out = out.child(Spinner::new().size(13.0).decorative().build(t.colors.muted_foreground, false));
    }
    out.child(quiet(t, phone, line).wrap().grow(1.0).min_w(0.0)).children(action)
}

fn clear_query(s: &mut State) {
    s.mcp_ui.catalog.query = TextEdit::new("");
}

fn installed_list(s: &State, t: &'static Tokens, per_row: usize, phone: bool) -> El {
    let acp = &s.session.chat.acp;
    if !acp.mcp_servers_loaded {
        if acp.mcp_read_pending {
            return note(t, "crew-apps-loading", "Loading your apps…".into(), true, None, phone);
        }
        let again = button(t, "crew-apps-retry", "Try again", ButtonVariant::Secondary, false, phone).on_press(|s: &mut State| s.mcp_page_opened());
        return note(t, "crew-apps-failed", "Could not load your apps.".into(), false, Some(again), phone);
    }
    let all = |label: &str| button(t, "crew-apps-browse", label, ButtonVariant::Secondary, false, phone).on_press(|s: &mut State| s.crew_apps.tab = Tab::All);
    if acp.mcp_servers.is_empty() {
        return empty_state(t, "crew-apps-empty", "Plug", "No apps yet", "Add one from the catalog, then choose who can use it.", Some(all("Browse all apps")));
    }
    let query = s.mcp_ui.catalog.query.text.trim().to_lowercase();
    let cards: Vec<El> = acp
        .mcp_servers
        .iter()
        .map(|server| (server, line_of(s, server)))
        .filter(|(server, line)| s.app_name(server).to_lowercase().contains(&query) || line.to_lowercase().contains(&query))
        .map(|(server, line)| installed_card(s, t, server, line, phone))
        .collect();
    if cards.is_empty() {
        return note(t, "crew-apps-no-match", format!("None of your apps match \"{}\".", s.mcp_ui.catalog.query.text.trim()), false, Some(all("Search all apps")), phone);
    }
    grid("crew-apps-grid", cards, per_row)
}

fn all_list(s: &State, t: &'static Tokens, per_row: usize, phone: bool) -> Vec<El> {
    let search = &s.mcp_ui.catalog.search;
    let results = match (search, search.shown()) {
        (Search::Failed, _) => {
            let again = button(t, "crew-apps-catalog-retry", "Try again", ButtonVariant::Secondary, false, phone).on_press(|s: &mut State| s.catalog_search());
            return vec![note(t, "crew-apps-catalog-failed", "Could not load the app catalog.".into(), false, Some(again), phone)];
        }
        (Search::TooManyTerms, _) => {
            return vec![note(t, "crew-apps-too-many", format!("Search with {} words or fewer.", catalog::MAX_QUERY_TERMS), false, None, phone)];
        }
        (_, None) => return vec![note(t, "crew-apps-catalog-loading", "Loading the app catalog…".into(), true, None, phone)],
        (_, Some(results)) => results,
    };
    if results.updated_at.is_none() {
        return vec![note(t, "crew-apps-no-catalog", "The app catalog is not on this computer yet.".into(), false, Some(catalog_settings(t, phone)), phone)];
    }
    if results.rows.is_empty() {
        let clear = button(t, "crew-apps-clear", "Clear search", ButtonVariant::Secondary, false, phone).on_press(|s: &mut State| clear_query(s));
        return vec![note(t, "crew-apps-nothing", format!("No apps match \"{}\".", results.query), false, Some(clear), phone)];
    }
    let mut out = Vec::new();
    let block = s.catalog_block();
    // A device that can only watch is told above the list, for every control on the page.
    if let Some(block) = block.filter(|b| *b != Block::ViewOnly) {
        let reason = if block == Block::Loading { "You can add apps once yours have loaded." } else { block.text() };
        out.push(quiet(t, phone, reason).wrap().key("crew-apps-block"));
    }
    let cards = results
        .rows
        .iter()
        .map(|r| {
            let is_this = |server: &&Object| server.get("catalog").and_then(|c| c.get("name")).and_then(Value::as_str) == Some(r.name.as_str());
            match s.mcp_servers().iter().find(is_this) {
                Some(server) => installed_card(s, t, server, line_of(s, server), phone),
                None => catalog_card(s, t, r, block.is_some(), phone),
            }
        })
        .collect();
    // The key names the search it answers, so the live drive can tell new results from old ones.
    out.push(grid(&format!("crew-apps-results-{}", results.query), cards, per_row));
    if let Search::Ready { more, .. } = search
        && search.more_cursor().is_some()
    {
        out.push(match more {
            More::Loading => note(t, "crew-apps-more-loading", "Loading more…".into(), true, None, phone),
            _ => button(t, "crew-apps-more", if *more == More::Failed { "Could not load more. Try again" } else { "Show more" }, ButtonVariant::Ghost, false, phone)
                .self_center()
                .on_press(|s: &mut State| s.catalog_more()),
        });
    }
    out.extend(sync_line(s, t, phone));
    out
}

/// The host still downloads the catalog, or shows only the sample it came with.
fn sync_line(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let CatalogStatus::Ready { catalog: status, .. } = &s.mcp_ui.catalog.status else { return None };
    let syncing = catalog::sync_state(status) == "syncing";
    let line = if syncing { catalog::sync_text(status, "") } else { catalog::sample_text(status) }?;
    Some(note(t, "crew-apps-sync", line, syncing, Some(catalog_settings(t, phone)), phone))
}

fn catalog_settings(t: &Tokens, phone: bool) -> El {
    button(t, "crew-apps-settings", "Catalog settings", ButtonVariant::Ghost, false, phone)
        .on_press(|s: &mut State| s.open_settings(Some(crate::settings_mcp::PAGE)))
}

/// The design's search: 36 px, no border, the glyph a spinner while the catalog searches.
fn search_field(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let edit = &s.mcp_ui.catalog.query;
    let h = if phone { 44.0 } else { 36.0 };
    let total = s.mcp_ui.catalog.search.shown().filter(|r| r.query.is_empty() && r.total > 0).map(|r| catalog::count(r.total));
    let hint = match total {
        Some(n) if s.crew_apps.tab == Tab::All => format!("Search {n} apps"),
        _ if s.crew_apps.tab == Tab::All => "Search all apps".to_owned(),
        _ => "Search your apps".to_owned(),
    };
    let searching = s.crew_apps.tab == Tab::All && matches!(&s.mcp_ui.catalog.search, Search::Loading { previous: Some(_) });
    let glyph = if searching {
        Spinner::new().size(14.0).label("Searching").build(c.muted_foreground, false).key("crew-apps-searching")
    } else {
        icon(&theme::icons::SEARCH, 14.0).color(c.muted_foreground).key("search-icon").a11y_hidden()
    };
    let field = text_input(edit, sans(if phone { 16.0 } else { 14.0 }, 400.0, 20.0))
        .single_line()
        .align_y(rune::Align::Center)
        .key("crew-apps-search-input")
        .label("Search apps")
        .placeholder(hint, c.muted_foreground)
        .color(c.foreground)
        .w_full()
        .h(h)
        .pl(34.0)
        .pr(h)
        .radius(8.0)
        .fill(c.muted)
        .focus_within_ring(2.0, -1.0, c.focus_ring)
        .on_edit_menu(|s: &mut State| &mut s.mcp_ui.catalog.query)
        .on_input_change(|s: &mut State, _| s.catalog_query_changed());
    let mut out = row().key("crew-apps-search").min_w(0.0).child(field).child(glyph.pin(Some(12.0), Some((h - 14.0) / 2.0), None, None));
    if !edit.text.is_empty() {
        let side = if phone { 44.0 } else { 28.0 };
        let clear = ui::quiet_icon_button(t, &theme::icons::X, "Clear search", side, 13.0)
            .key("crew-apps-search-clear")
            .pin(None, Some((h - side) / 2.0), Some((h - side) / 2.0), None)
            .on_press(|s: &mut State| clear_query(s));
        out = out.child(clear);
    }
    out
}

/// "Back to Mia", when the page was opened from her Abilities.
fn back_link(t: &'static Tokens, m: &CrewMemberView, phone: bool) -> El {
    let c = &t.colors;
    let label = format!("Back to {}", m.name);
    row()
        .key("crew-apps-back")
        .role("button")
        .label(label.clone())
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .h(if phone { 44.0 } else { 24.0 })
        .gap(6.0)
        .items_center()
        .radius(6.0)
        .child(icon(&theme::icons::ARROW_LEFT, 14.0).color(c.muted_foreground).a11y_hidden())
        .child(text(label).font(words(phone, 400.0)).color(c.secondary_foreground))
        .on_press(|s: &mut State| s.crew_apps_back())
}

pub(super) fn pane(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let pad = if phone { 16.0 } else { 56.0 };
    let width = if phone { 0.0 } else { (s.crew_ui.pane_width.get() - 2.0 * pad).min(COLUMN) };
    let per_row = if width >= 840.0 {
        3
    } else if width >= 520.0 {
        2
    } else {
        1
    };
    let member = s.crew_apps.member.as_ref().and_then(|id| s.crew.members.iter().find(|m| &m.id == id));
    let mut page = col().w_full().max_w(COLUMN).gap(16.0);
    if !phone {
        let mut head = col().gap(4.0).child(text("Apps").font(sans(22.0, 500.0, 28.0).tracking(-0.2)).color(c.foreground).role("heading"));
        head = head.children(member.map(|m| for_member(t, m, phone)));
        page = page.child(head);
    } else if let Some(m) = member {
        page = page.child(col().gap(4.0).child(back_link(t, m, phone)).child(for_member(t, m, phone)));
    }
    let loaded = s.session.chat.acp.mcp_servers_loaded;
    let counts = [loaded.then(|| s.mcp_servers().len().to_string()), None];
    let tabs = ui::Segmented::new("Show", &["Installed", "All"], usize::from(s.crew_apps.tab == Tab::All)).page(&counts).build(
        t,
        "crew-apps-tab",
        false,
        |s: &mut State, n| s.crew_apps.tab = if n == 1 { Tab::All } else { Tab::Installed },
    );
    let search = search_field(s, t, phone);
    page = page.child(if per_row == 1 {
        col().key("crew-apps-tools").w_full().gap(GAP).child(search.w_full()).child(row().child(tabs))
    } else {
        row().key("crew-apps-tools").w_full().gap(GAP).items_center().child(search.grow(1.0)).child(tabs)
    });
    if let Some(reason) = s.crew_apps_view_only() {
        page = page.child(note(t, "crew-apps-view-only", reason.into(), false, None, phone));
    }
    page = match s.crew_apps.tab {
        Tab::Installed => page.child(installed_list(s, t, per_row, phone)),
        Tab::All => page.children(all_list(s, t, per_row, phone)),
    };
    page = page.child(by_link(s, t, phone));
    let scroller = col()
        .key("crew-apps-scroll")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .px(pad)
        .pt(if phone { 12.0 } else { 0.0 })
        .pb(40.0)
        .child(page)
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .thin_bar(t);
    let pane = col().key("crew-apps-page").grow(1.0).w_full().min_h(0.0);
    if phone {
        return pane.child(scroller);
    }
    // The space above the title moves the window, as the other pages' top bars do.
    pane.child(row().w_full().h(40.0).px(pad).items_center().children(member.map(|m| back_link(t, m, phone))).child(el().grow(1.0).h_full().window_drag()))
        .child(scroller)
}

fn for_member(t: &Tokens, m: &CrewMemberView, phone: bool) -> El {
    quiet(t, phone, format!("Apps you add from here are switched on for {}.", m.name)).wrap()
}

/// "Add one by link or JSON": the add form of Settings.
fn by_link(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let off = s.crew_apps_view_only().is_some() || !s.session.chat.acp.mcp_servers_loaded;
    let title = text("Add one by link or JSON").font(words(phone, 400.0)).color(c.secondary_foreground);
    let hint = quiet(t, phone, "For apps not in the catalog");
    let mut out = row()
        .key("crew-apps-by-link")
        .role("button")
        .label("Add one by link or JSON")
        .focus_ring(2.0, 0.0, c.focus_ring)
        .min_h(if phone { 44.0 } else { 24.0 })
        .gap(4.0)
        .items_center()
        .radius(6.0)
        .child(icon(&theme::icons::CHEVRON_RIGHT, 14.0).color(c.muted_foreground).a11y_hidden());
    // The two do not fit beside each other on a phone.
    out = if phone {
        out.w_full().child(col().key("words").grow(1.0).min_w(0.0).child(title.wrap()).child(hint.wrap()))
    } else {
        out.child(title).child(hint)
    };
    out = if off { out.disabled(true).opacity(0.5) } else { out.focusable(true).on_press(|s: &mut State| s.open_mcp_add_for(s.crew_apps_for())) };
    row().w_full().child(out)
}

/// The app sheet over Crew, and the MCP dialogs wherever Settings is not drawing them: a dialog
/// opened in Crew stays on screen when a shortcut switches to Code.
pub(crate) fn layer(s: &State, t: &'static Tokens, phone: bool, window: (f32, f32), layer: &mut Vec<El>) {
    if s.overlays.is_open(crate::settings_view::APP) {
        return;
    }
    if s.crew_apps_open()
        && let Some(server) = s.crew_apps.sheet.as_deref().and_then(|id| s.mcp_servers().iter().find(|server| id_of(server) == id))
    {
        sheet(s, t, server, phone.then_some(window.0), layer);
    }
    crate::settings_mcp_dialog::server_dialog(s, t, phone, window.1, layer);
    crate::settings_mcp_dialog::paste_dialog(s, t, layer);
    crate::mcp_install_view::install_dialog(s, t, phone, window.1, layer);
}

fn sheet_section(t: &Tokens, key: &str) -> El {
    col().key(key.to_owned()).w_full().px(20.0).py(16.0).gap(12.0).border_sides([0.0, 0.0, 0.5, 0.0], t.colors.border)
}

/// An installed app: its state, its sign-in, and who can use it.
fn sheet(s: &State, t: &'static Tokens, server: &Object, phone: Option<f32>, layer: &mut Vec<El>) {
    let c = &t.colors;
    let touch = phone.is_some();
    let id = id_of(server);
    let name = s.app_name(server);
    let rail = if s.layout.record.rail_expanded { s.layout.record.rail_width as f32 } else { ui::shell::COLLAPSED_RAIL };
    let head = row().w_full().gap(12.0).items_center().child(tile(s, t, name, Some(id), 32.0)).child(
        col()
            .grow(1.0)
            .min_w(0.0)
            .child(text(name.to_owned()).font(sans(if touch { 16.0 } else { 14.0 }, 500.0, 20.0)).color(c.foreground).wrap().role("heading"))
            .child(quiet(t, touch, line_of(s, server)).wrap()),
    );
    let who = sheet_section(t, "crew-app-sheet-who")
        .child(text("Who can use it").font(words(touch, 500.0)).color(c.foreground).role("heading"))
        .child(who_can_use(s, t, id, name, touch));
    let more = button(t, "crew-app-sheet-settings", "More in Settings", ButtonVariant::Ghost, false, touch)
        .on_press(|s: &mut State| s.open_settings(Some(crate::settings_mcp::PAGE)));
    Sheet::new("crew-app-sheet", "App")
        .pane(phone.unwrap_or(SHEET))
        .page(if touch { 0.0 } else { rail }, ui::shell::TOP_ROW)
        .child(sheet_section(t, "crew-app-sheet-about").child(head).child(status_line(s, t, server, touch)).children(trouble(s, t, server, touch)))
        .child(who)
        .footer(more)
        .open(true)
        .on_close(|s: &mut State| s.crew_apps.sheet = None)
        .build(t, layer);
}

/// The state in words, and the one thing to do about it.
fn status_line(s: &State, t: &'static Tokens, server: &Object, phone: bool) -> El {
    let id = id_of(server).to_owned();
    let acp = &s.session.chat.acp;
    let state = s.app_state(server);
    let off = s.crew_apps_view_only().is_some();
    let mut out = row().key("crew-app-sheet-status").w_full().min_h(28.0).gap(8.0).items_center();
    if state == AppState::Waiting {
        return out.child(waiting(t, phone)).child(el().grow(1.0)).child(cancel_sign_in(t, &id, phone));
    }
    out = out.child(state_mark(t, state));
    if state == AppState::On
        && let Some(tools) = acp.mcp_tools.get(&id).and_then(Value::as_array)
    {
        out = out.child(quiet(t, phone, servers::tool_count(tools.len())));
    }
    out = out.child(el().grow(1.0));
    match state {
        AppState::SignIn => out.child(sign_in(s, t, &id, phone)),
        AppState::Off => out.child(button(t, "crew-app-turn-on", "Turn on", ButtonVariant::Secondary, off, phone).on_press(move |s: &mut State| s.toggle_mcp_server(&id, true))),
        AppState::Unreachable => {
            out.child(button(t, "crew-app-check", "Try again", ButtonVariant::Secondary, off, phone).on_press(move |s: &mut State| s.acp_step(model::acp::Event::ProbeMcpServer(id.clone()))))
        }
        _ if s.mcp_flag(&acp.mcp_oauth_connected, &id) => {
            out.child(button(t, "crew-app-sign-out", "Sign out", ButtonVariant::Secondary, off, phone).on_press(move |s: &mut State| s.disconnect_mcp(&id)))
        }
        _ => out,
    }
}

/// What the host says is wrong: a failed sign-in, or why the server does not answer.
fn trouble(s: &State, t: &'static Tokens, server: &Object, phone: bool) -> Option<El> {
    let id = id_of(server);
    match s.app_state(server) {
        AppState::SignIn => sign_in_error(s, t, id, phone),
        AppState::Unreachable => {
            let error = s.session.chat.acp.mcp_probe_error.get(id).and_then(Value::as_str).filter(|e| !e.is_empty())?;
            Some(quiet(t, phone, error).wrap_anywhere().key("crew-app-probe-error"))
        }
        _ => None,
    }
}
