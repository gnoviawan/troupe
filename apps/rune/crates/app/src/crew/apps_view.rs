//! Crew Settings → Apps (mockup 44): a search, Installed or All, the shelf, and one card per app.
//! The row pieces are shared with the app sheet, with About's Abilities tab and with the install
//! dialog's last step.

use model::crew::CrewMemberView;
use model::crew_apps::{self, ShelfApp, Tint, hidden_line, plain_name};
use model::crew_route::Place;
use model::settings::mcp::{self as servers, Object, Tone};
use model::settings::mcp_catalog::{self as catalog, Block, More, Row, Search};
use rune::{Color, El, TextEdit, col, el, icon, row, text, text_input};
use theme::Tokens;
use ui::ThinBar as _;
use ui::overlay::FieldMenu as _;
use ui::settings::{StatusTone, card, empty_state, status_word, touch_empty_state};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Spinner, Switch, SwitchSize};

use super::app_shelf::listing_of;
use super::apps::{AppState, Tab};
use super::form_rows::pressed;
use super::page::Page;
use crate::State;
use crate::mcp_catalog::CatalogStatus;
use crate::settings_mcp::id_of;

const GAP: f32 = 8.0;
const COLUMN: f32 = 960.0;
const CARD_PAD: f32 = 12.0;
/// A sign-in that was refused, closed or timed out: the host does not tell these apart.
pub(super) const SIGN_IN_FAILED: &str = "Sign-in didn't finish.";
pub(super) const NOBODY_USES: &str = "Nobody uses it yet";
const NOBODY_HERE: &str = "Nobody works here yet. Hire someone, then come back to this app.";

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

/// The word for a server's state while a crew is hired: "On", as [`state_word`] has it here.
pub(super) fn said(status: &servers::Status) -> &'static str {
    if status.tone == Tone::Success { "On" } else { status.label }
}

/// An app's logo, the icon its server gives, or its letter in the app's colour. `id` is the
/// server's, or the listing's name for an app that is not in yet.
pub(super) fn tile(s: &State, t: &Tokens, name: &str, id: Option<&str>, side: f32) -> El {
    let image = id.and_then(|id| s.mcp_icon_image(id));
    ui::composer::connectors::server_logo(t, name, image.as_ref(), side).unwrap_or_else(|| {
        let (fill, ink) = tile_colors(t, crew_apps::tint(name));
        let (radius, size) = if side >= 32.0 {
            (9.0, 15.0)
        } else if side >= 28.0 {
            (8.0, 13.0)
        } else {
            (5.0, if side >= 24.0 { 12.0 } else { 10.0 })
        };
        row()
            .key("tile")
            .size(side, side)
            .center()
            .radius(radius)
            .fill(fill)
            .shrink_by(0.0)
            .a11y_hidden()
            .child(text(crew_apps::tile_letter(name)).font(sans(size, 700.0, 20.0)).color(ink))
    })
}

/// A letter tile's fill and its letter: white, or black where white can't be read (3:1).
pub(crate) fn tile_colors(t: &Tokens, tint: Tint) -> (Color, Color) {
    let quiet = |name| match ui::shell::project_avatar_fill(t, name) {
        Some(fill) => (fill, t.colors.project_avatar_foreground),
        None => (t.colors.primary_fill, t.colors.primary_foreground),
    };
    match tint {
        Tint::Own(hex) => rune::color::hex(hex).map_or_else(
            || quiet(""),
            |fill| (fill, if ui::paint::contrast(fill, Color::WHITE) >= 3.0 { Color::WHITE } else { Color::BLACK }),
        ),
        Tint::Quiet(name) => quiet(name),
    }
}

pub(super) fn quiet(t: &Tokens, phone: bool, line: impl Into<String>) -> El {
    let line: String = line.into();
    text(line).font(words(phone, 400.0)).color(t.colors.muted_foreground)
}

/// 28 px on a wide window. On a phone it is a finger tall, and never narrower than a word needs.
pub(super) fn button(t: &Tokens, key: &str, label: &str, variant: ButtonVariant, disabled: bool, phone: bool) -> El {
    let out = Button::new(label)
        .variant(variant)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
        .disabled(disabled)
        .build(t)
        .key(key.to_owned())
        .shrink_by(0.0);
    if phone { out.min_w(72.0) } else { out }
}

/// "Finish in your browser", while the sign-in page is open there.
pub(super) fn waiting(t: &Tokens, phone: bool) -> El {
    let words = quiet(t, phone, "Finish in your browser");
    // Under a name with a button beside it, a small phone has room for a word or two on a line.
    let words = if phone { words.wrap().max_lines(3).shrink() } else { words.single_line().truncate() };
    row()
        .key("sign-in-waiting")
        .role("status")
        .min_w(0.0)
        .gap(6.0)
        .items_center()
        .child(Spinner::new().size(12.0).decorative().build(t.colors.muted_foreground, false))
        .child(words.min_w(0.0))
}

/// Starts a sign-in, or starts it over after a failure.
pub(super) fn sign_in(s: &State, t: &Tokens, id: &str, phone: bool) -> El {
    let label = if s.mcp_ui.sign_in_errors.contains_key(id) { "Try again" } else { "Sign in" };
    let target = id.to_owned();
    button(t, "sign-in", label, ButtonVariant::Secondary, s.crew_apps_view_only().is_some(), phone)
        .on_press(move |s: &mut State| s.connect_mcp(&target))
}

pub(super) fn cancel_sign_in(t: &Tokens, id: &str, phone: bool) -> El {
    let target = id.to_owned();
    button(t, "sign-in-cancel", "Cancel", ButtonVariant::Ghost, false, phone)
        .on_press(move |s: &mut State| s.acp_step(model::acp::Event::CancelMcpOAuth(target.clone())))
}

/// That the last sign-in failed. The app's sheet says more, and has the server's own words.
pub(super) fn sign_in_error(s: &State, t: &Tokens, id: &str, phone: bool) -> Option<El> {
    s.mcp_ui.sign_in_errors.get(id)?;
    Some(text(SIGN_IN_FAILED).key("sign-in-error").role("alert").font(words(phone, 400.0)).color(t.colors.destructive).wrap())
}

/// A switch per member that edits their `mcpServers`.
pub(super) fn who_can_use(s: &State, t: &'static Tokens, app: &str, app_name: &str, phone: bool) -> El {
    let locked = s.crew_apps_locked();
    let still = locked.is_some() || s.crew_ui.mutation_pending;
    let using: Vec<&str> = s.app_users(app).iter().map(|m| m.id.as_str()).collect();
    let rows = s.crew.members.iter().map(|m| {
        let on = using.contains(&m.id.as_str());
        let (member, target) = (m.id.clone(), app.to_owned());
        member_row(s, t, m, app_name, (on, still), phone, move |s| s.toggle_member_list(&member, "mcpServers", &target, !on))
    });
    member_card(t, rows.collect(), locked, phone)
}

/// The rows of [`who_can_use`] in their card, or why there are none.
pub(super) fn member_card(t: &'static Tokens, mut rows: Vec<El>, locked: Option<String>, phone: bool) -> El {
    if rows.is_empty() && locked.is_none() {
        rows.push(row().key("crew-app-no-members").w_full().px(14.0).py(12.0).child(quiet(t, phone, NOBODY_HERE).wrap().grow(1.0).min_w(0.0)));
    }
    let mut out = col().key("crew-app-members").w_full().gap(8.0);
    if !rows.is_empty() {
        out = out.child(card(t, "crew-app-members-card", rows));
    }
    out.children(locked.map(|reason| quiet(t, phone, reason).wrap().key("crew-app-members-locked")))
}

/// A teammate with a switch, `on` or off, that `still` holds. One on "Without asking" is marked,
/// because the switch then lets the app be used with no question.
pub(super) fn member_row(
    s: &State,
    t: &'static Tokens,
    m: &CrewMemberView,
    app_name: &str,
    (on, still): (bool, bool),
    phone: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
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
                .child(quiet(t, phone, m.job.clone()).single_line().truncate())
                .children(m.just_does_it().then(|| {
                    let line = if on { "Uses it without asking" } else { "Would use it without asking" };
                    text(line).key("free").font(words(phone, 400.0)).color(t.colors.warning).wrap()
                })),
        )
        .child(
            Switch::new(on)
                .size(if phone { SwitchSize::Default } else { SwitchSize::Sm })
                .label(format!("{} can use {app_name}", m.name))
                .disabled(still)
                .build(t)
                .key(format!("crew-app-member-{}-switch", m.id))
                .on_press(move |s: &mut State| press(s)),
        )
}

/// The one line under an installed app's name: the shelf's, the catalog's, else where it runs.
pub(super) fn line_of(s: &State, server: &Object) -> String {
    let listing = listing_of(server);
    if let Some(app) = crew_apps::on_shelf(listing) {
        return app.line.to_owned();
    }
    let from_catalog = s.mcp_ui.catalog.listed.get(listing).map(|r| r.description.clone()).filter(|d| !d.is_empty());
    from_catalog.unwrap_or_else(|| if servers::is_remote(server) { format!("Connects to {}", host_of(servers::target(server))) } else { "Runs on your computer".into() })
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
        AppState::Unreachable => (StatusTone::Danger, "Not answering"),
        AppState::SignIn => (StatusTone::Warning, "Needs sign-in"),
        AppState::Waiting => (StatusTone::Muted, "Finish in your browser"),
    }
}

pub(super) fn state_mark(t: &Tokens, state: AppState, phone: bool) -> El {
    let c = &t.colors;
    let (tone, word) = state_word(state);
    if !phone {
        return status_word(t, "state", tone, word, state == AppState::Checking);
    }
    let (dot, ink) = match tone {
        StatusTone::Success => (c.success, c.muted_foreground),
        StatusTone::Warning => (c.warning, c.warning),
        StatusTone::Danger => (c.destructive, c.destructive),
        StatusTone::Muted => (c.muted_foreground.alpha(0.6), c.muted_foreground),
    };
    row()
        .key("state")
        .role("status")
        .label(word)
        .gap(6.0)
        .items_center()
        .shrink_by(0.0)
        .child(el().size(6.0, 6.0).radius(3.0).fill(dot).a11y_hidden())
        .child(text(word).font(words(true, 400.0)).color(ink).single_line())
}

/// The card both lists draw: a tile, the words, and the state or its button at the right.
fn app_card(t: &Tokens, key: String, label: String, tile: El, lines: Vec<El>, right: Option<El>) -> El {
    let c = &t.colors;
    row()
        .key(key)
        .role("group")
        .label(label)
        .min_h(80.0)
        .padding(CARD_PAD)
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
    let name = s.app_title(server);
    let state = s.app_state(server);
    let users: Vec<&str> = s.app_users(&id).iter().map(|m| m.name.as_str()).collect();
    let users = if users.is_empty() { NOBODY_USES.to_owned() } else { users.join(", ") };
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
            .on_press(move |s: &mut State| s.open_app_sheet(&open_name)),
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
        state => Some(state_mark(t, state, phone)),
    };
    let label = format!("{name}, {}, {users}", state_word(state).1);
    app_card(t, format!("crew-app-{id}"), label, tile(s, t, &name, Some(&id), 28.0), lines, right)
        .hover(c.secondary)
        .on_press(move |s: &mut State| s.open_app_sheet(&open))
}

/// Writing with the crew from Telegram is no app of a teammate, but this is where a person looks for
/// it: one row that opens its page. It is there only when the computer offers it.
fn your_phone(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    if !s.crew_phone_offered() || !model::crew_messenger::found(&s.mcp_ui.catalog.query.text) {
        return None;
    }
    let name = "Telegram, to write with your crew";
    let lines = vec![
        text(name).key("name").font(words(phone, 500.0)).color(t.colors.foreground).wrap(),
        quiet(t, phone, "In Crew settings, Your phone").wrap(),
    ];
    let open = button(t, "crew-apps-your-phone-open", "Open", ButtonVariant::Secondary, false, phone).label("Open Your phone");
    let open = open.on_press(|s: &mut State| s.open_crew_phone());
    Some(app_card(t, "crew-apps-your-phone".into(), name.into(), tile(s, t, "Telegram", None, 28.0), lines, Some(open)))
}

/// An app that is not in yet: its name, what it does, and Add.
fn offer(s: &State, t: &'static Tokens, listing: &str, name: &str, line: String, blocked: bool, phone: bool) -> El {
    let lines = vec![
        text(name.to_owned()).key("name").font(words(phone, 500.0)).color(t.colors.foreground).single_line().truncate(),
        quiet(t, phone, line).wrap().max_lines(2),
    ];
    let listed = listing.to_owned();
    let add = button(t, &format!("crew-app-add-{listing}"), "Add", ButtonVariant::Secondary, blocked, phone).label(format!("Add {name}"));
    let add = pressed(add, blocked, move |s| {
        let who = s.crew_apps_for();
        s.install_start_for(&listed, who);
    });
    app_card(t, format!("crew-app-catalog-{listing}"), name.to_owned(), tile(s, t, name, Some(listing), 28.0), lines, Some(add))
}

fn catalog_card(s: &State, t: &'static Tokens, r: &Row, blocked: bool, phone: bool) -> El {
    offer(s, t, &r.name, &plain_name(r.title.as_deref(), &r.name), r.description.clone(), blocked, phone)
}

fn shelf_card(s: &State, t: &'static Tokens, app: &ShelfApp, blocked: bool, phone: bool) -> El {
    offer(s, t, app.listing, app.title, app.line.to_owned(), blocked, phone)
}

fn part_title(t: &Tokens, words_: &str, phone: bool) -> El {
    let font = if phone { sans(16.0, 500.0, 24.0) } else { sans(14.0, 500.0, 20.0) };
    text(words_.to_owned()).font(font).color(t.colors.foreground).role("heading")
}

/// "Works well with your crew", or the name of the teammate the page is for.
fn shelf(s: &State, t: &'static Tokens, apps: &[(&'static ShelfApp, &Row)], per_row: usize, phone: bool) -> Option<El> {
    if apps.is_empty() {
        return None;
    }
    let whom = page_member(s).map_or("your crew", |m| m.name.as_str());
    let blocked = s.catalog_block().is_some();
    let cards = apps.iter().map(|(app, _)| shelf_card(s, t, app, blocked, phone)).collect();
    Some(
        col()
            .key("crew-apps-shelf")
            .w_full()
            .gap(10.0)
            .child(part_title(t, &format!("Works well with {whom}"), phone))
            .child(grid("crew-apps-shelf-grid", cards, per_row)),
    )
}

fn grid(key: &str, cards: Vec<El>, per_row: usize) -> El {
    let mut out = col().key(key.to_owned()).w_full().gap(GAP).items_stretch();
    let mut cards = cards.into_iter().peekable();
    let mut line = 0;
    while cards.peek().is_some() {
        let mut cells: Vec<El> = cards.by_ref().take(per_row).collect();
        // An empty cell takes the space a card does around its words, or the last line's cards
        // would be wider than the ones above.
        cells.resize_with(per_row, || el().padding(CARD_PAD));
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
    let mut out = row().key(key.to_owned()).role("status").w_full().px(16.0).py(12.0).gap(12.0).items_center().flex_wrap().radius(12.0).fill(t.colors.card).border(1.0, t.colors.border);
    if spinner {
        out = out.child(Spinner::new().size(13.0).decorative().build(t.colors.muted_foreground, false));
    }
    // On a phone the button goes under the words when both do not fit.
    out.child(quiet(t, phone, line).wrap().flex_basis(if phone { 180.0 } else { 0.0 }).grow(1.0).min_w(0.0)).children(action)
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
        let look = if phone { touch_empty_state } else { empty_state };
        let empty = look(t, "crew-apps-empty", "Plug", "No apps yet", "Add one, then choose who can use it.", Some(all("See all apps")));
        return col().w_full().gap(24.0).child(empty).children(shelf(s, t, &s.crew_shelf(""), per_row, phone));
    }
    let query = s.mcp_ui.catalog.query.text.trim().to_lowercase();
    let cards: Vec<El> = acp
        .mcp_servers
        .iter()
        .map(|server| (server, line_of(s, server)))
        .filter(|(server, line)| s.app_title(server).to_lowercase().contains(&query) || line.to_lowercase().contains(&query))
        .map(|(server, line)| installed_card(s, t, server, line, phone))
        .collect();
    if cards.is_empty() {
        return note(t, "crew-apps-no-match", format!("None of your apps match \"{}\".", s.mcp_ui.catalog.query.text.trim()), false, Some(all("Search all apps")), phone);
    }
    grid("crew-apps-grid", cards, per_row)
}

/// Every app there is. `by_link`: the page's last line, which goes where the list has its button.
fn all_list(s: &State, t: &'static Tokens, per_row: usize, phone: bool, by_link: &mut Option<El>) -> Vec<El> {
    let search = &s.mcp_ui.catalog.search;
    let results = match (search, search.shown()) {
        (Search::Failed, _) => {
            let again = button(t, "crew-apps-catalog-retry", "Try again", ButtonVariant::Secondary, false, phone).on_press(|s: &mut State| s.catalog_search());
            return vec![note(t, "crew-apps-catalog-failed", "Could not load the list of apps.".into(), false, Some(again), phone)];
        }
        (Search::TooManyTerms, _) => {
            return vec![note(t, "crew-apps-too-many", format!("Search with {} words or fewer.", catalog::MAX_QUERY_TERMS), false, None, phone)];
        }
        (_, None) => return vec![note(t, "crew-apps-catalog-loading", "Loading the apps…".into(), true, None, phone)],
        (_, Some(results)) => results,
    };
    if results.updated_at.is_none() {
        return vec![note(t, "crew-apps-no-catalog", "The list of apps is not on your computer yet.".into(), false, full_list(s, t, phone), phone)];
    }
    let mut out = Vec::new();
    let block = s.catalog_block();
    // A device that can only watch is told above the list, for every control on the page.
    if block == Some(Block::Loading) {
        out.push(quiet(t, phone, "You can add apps once yours have loaded.").wrap().key("crew-apps-block"));
    }
    let query = results.query.as_str();
    let on_shelf = s.crew_shelf(query);
    let server_of = |r: &Row| s.mcp_servers().iter().find(|server| listing_of(server) == r.name);
    // What can't be installed here is one line at the end, not a card with a dead button.
    let fits_here: Vec<&Row> = results.rows.iter().filter(|r| r.state == "installable" || server_of(r).is_some()).collect();
    let hidden_here = results.rows.len() - fits_here.len();
    let more_pages = search.more_cursor().is_some();
    // Without a search the catalog has what can be installed first, so the rest is all hidden.
    let end_of_list = query.is_empty() && hidden_here > 0;
    let hidden = if end_of_list { results.total.saturating_sub(fits_here.len() as u64) } else { hidden_here as u64 };

    let rows = fits_here.into_iter().filter(|r| !on_shelf.iter().any(|(app, _)| app.listing == r.name));
    let rows = rows.map(|r| match server_of(r) {
        Some(server) => installed_card(s, t, server, line_of(s, server), phone),
        None => catalog_card(s, t, r, block.is_some(), phone),
    });
    let mut cards: Vec<El> = Vec::new();
    if query.is_empty() {
        out.extend(shelf(s, t, &on_shelf, per_row, phone));
        if !on_shelf.is_empty() {
            out.push(part_title(t, "All apps", phone).mt(8.0));
        }
    } else {
        // The shelf's words find what an app reaches: "gmail" finds the app that reads Gmail.
        cards.extend(on_shelf.iter().map(|(app, _)| shelf_card(s, t, app, block.is_some(), phone)));
    }
    cards.extend(rows);
    // The key names the search it answers, so the live drive can tell new results from old ones.
    let key = format!("crew-apps-results-{query}");
    let nothing = cards.is_empty();
    // The row over the list can be what was looked for.
    let no_match = nothing && !query.is_empty() && !more_pages && your_phone(s, t, phone).is_none();
    // A search that finds nothing among the few apps of the sample has one next step, the whole
    // list. The way to add an app that is in no list stands under it on every page.
    let whole_list = (no_match && few_apps(s)).then(|| full_list(s, t, phone)).flatten();
    let few_told = whole_list.is_some();
    if nothing && query.is_empty() {
        out.push(note(t, &key, "No app here runs on your computer yet.".into(), false, None, phone));
    } else if no_match {
        let line = format!("Nothing called \"{query}\" yet.");
        let (line, next) = if let Some(get) = whole_list {
            (format!("{line} {A_FEW}"), get)
        } else {
            *by_link = None;
            let off = link_off(s);
            let link = button(t, "crew-apps-nothing-link", "Add by link", ButtonVariant::Secondary, off, phone);
            (line, pressed(link, off, |s| s.open_mcp_add_for(s.crew_apps_for())))
        };
        out.push(note(t, "crew-apps-nothing", line, false, Some(next), phone));
    } else {
        out.push(grid(&key, cards, per_row));
    }
    if more_pages && !end_of_list && let Search::Ready { more, .. } = search {
        out.push(match more {
            More::Loading => note(t, "crew-apps-more-loading", "Loading more…".into(), true, None, phone),
            _ => button(t, "crew-apps-more", if *more == More::Failed { "Could not load more. Try again" } else { "Show more" }, ButtonVariant::Ghost, false, phone)
                .self_center()
                .on_press(|s: &mut State| s.catalog_more()),
        });
    }
    if hidden > 0 {
        out.push(quiet(t, phone, hidden_line(hidden, more_pages && !end_of_list)).wrap().key("crew-apps-hidden"));
    }
    if !few_told {
        out.extend(sync_line(s, t, phone));
    }
    out
}

const A_FEW: &str = "These are only a few apps.";

/// Only the sample that comes with Troupe is here, and nothing brings the rest.
fn few_apps(s: &State) -> bool {
    let CatalogStatus::Ready { catalog: status, .. } = &s.mcp_ui.catalog.status else { return false };
    catalog::sync_state(status) != "syncing" && catalog::sample_text(status).is_some()
}

/// The list is still on its way, or only the sample that comes with Troupe is here.
fn sync_line(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let CatalogStatus::Ready { catalog: status, .. } = &s.mcp_ui.catalog.status else { return None };
    if catalog::sync_state(status) == "syncing" {
        return Some(note(t, "crew-apps-sync", "Getting more apps…".into(), true, None, phone));
    }
    catalog::sample_text(status)?;
    let get = full_list(s, t, phone);
    let line = if get.is_some() { A_FEW.to_owned() } else { format!("{A_FEW} The full list is on its way.") };
    Some(note(t, "crew-apps-sync", line, false, get, phone))
}

/// Turns the download of the whole list on, where someone turned it off.
fn full_list(s: &State, t: &Tokens, phone: bool) -> Option<El> {
    let CatalogStatus::Ready { catalog: status, requested } = &s.mcp_ui.catalog.status else { return None };
    let off = catalog::sync_state(status) == "disabled" && *requested != Some(true);
    off.then(|| {
        let watches = s.crew_apps_view_only().is_some();
        let get = button(t, "crew-apps-full-list", "Get the full list", ButtonVariant::Secondary, watches, phone);
        pressed(get, watches, |s| s.catalog_set_sync(true))
    })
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

/// "Back to Mia", when it leads to her Abilities, else to the page that opened this one.
fn back_link(s: &State, t: &'static Tokens, m: &CrewMemberView) -> El {
    let c = &t.colors;
    let to_them = s.page_from_code().is_some() || s.crew_back_place() == Place::Member { id: m.id.clone(), about: true };
    let label = if to_them { format!("Back to {}", m.name) } else { s.leave_crew_page_words().to_owned() };
    row()
        .key("crew-apps-back")
        .role("button")
        .label(label.clone())
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .h(24.0)
        .gap(6.0)
        .items_center()
        .radius(6.0)
        .child(icon(&theme::icons::ARROW_LEFT, 14.0).color(c.muted_foreground).a11y_hidden())
        .child(text(label).font(words(false, 400.0)).color(c.secondary_foreground))
        .on_press(|s: &mut State| s.leave_crew_page())
}

/// The teammate for whom the page adds apps.
fn page_member(s: &State) -> Option<&CrewMemberView> {
    let id = s.crew_apps.member.as_ref()?;
    s.crew.members.iter().find(|m| &m.id == id)
}

pub(super) fn pane(s: &State, t: &'static Tokens, phone: bool) -> Page {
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
    let member = page_member(s);
    let mut page = col().w_full().max_w(COLUMN).gap(16.0);
    if !phone {
        let mut head = col().gap(4.0).child(text("Apps").font(sans(22.0, 500.0, 28.0).tracking(-0.2)).color(c.foreground).role("heading"));
        head = head.children(member.map(|m| for_member(t, m, phone)));
        page = page.child(head);
    } else if let Some(m) = member {
        // The bar has the way back.
        page = page.child(for_member(t, m, phone));
    }
    let loaded = s.session.chat.acp.mcp_servers_loaded;
    let counts = [loaded.then(|| s.mcp_servers().len().to_string()), None];
    let tabs = ui::Segmented::new("Show", &["Installed", "All"], usize::from(s.crew_apps.tab == Tab::All)).page(&counts);
    let tabs = if phone { tabs.touch(sans(15.0, 500.0, 20.0)) } else { tabs };
    let tabs = tabs.build(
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
    page = page.children(your_phone(s, t, phone));
    let mut link = Some(by_link(s, t, phone));
    page = match s.crew_apps.tab {
        Tab::Installed => page.child(installed_list(s, t, per_row, phone)),
        Tab::All => page.children(all_list(s, t, per_row, phone, &mut link)),
    };
    page = page.children(link);
    let scroller = col()
        .key("crew-apps-scroll")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .px(pad)
        .pt(if phone { 16.0 } else { 24.0 })
        .pb(40.0)
        .child(page)
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .thin_bar(t);
    let page = Page::new("crew-apps-page").child(scroller);
    if phone {
        return page;
    }
    page.bar(match member {
        Some(m) => {
            let bar = row().key("crew-top").w_full().h(ui::shell::TOP_ROW).px(16.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], c.border);
            bar.child(back_link(s, t, m)).child(el().grow(1.0).h_full().window_drag())
        }
        None => super::settings_rail::top_bar(t),
    })
}

fn for_member(t: &Tokens, m: &CrewMemberView, phone: bool) -> El {
    quiet(t, phone, format!("Apps you add from here are switched on for {}.", m.name)).wrap()
}

fn link_off(s: &State) -> bool {
    s.crew_apps_view_only().is_some() || !s.session.chat.acp.mcp_servers_loaded
}

/// "Add one by link": the add form of Settings, which takes JSON too and says so.
fn by_link(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let off = link_off(s);
    let title = text("Add one by link").font(words(phone, 400.0)).color(c.secondary_foreground);
    let hint = quiet(t, phone, "For an app that is not in the list");
    let mut out = row()
        .key("crew-apps-by-link")
        .role("button")
        .label("Add one by link")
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
        // Closer they read as one sentence.
        out.child(title).child(hint.ml(4.0))
    };
    out = if off { out.disabled(true).opacity(0.5) } else { out.focusable(true).on_press(|s: &mut State| s.open_mcp_add_for(s.crew_apps_for())) };
    row().w_full().child(out)
}
