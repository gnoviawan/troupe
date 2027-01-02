//! The desktop foot row's Connectors button and its menu (`ComposerConnectorsButton`, Paper
//! "5.1 Connectors / Menu open"): the project's MCP servers with a switch each, Sign in when the
//! probe asks for one, Manage, and what a change does to this chat.

use std::rc::Rc;

use rune::{El, Image, SurfaceFit, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::controls::{chevron, chip, off};
use super::foot_fit::text_width;
use crate::base::diff_stat_counts::tabular;
use crate::overlay::{Menu, MenuItem, Placement};
use crate::type_::{TEXT_XS, sans};

/// One MCP server in the menu (`ConnectorRow`).
#[derive(Clone, Debug)]
pub struct ConnectorRow {
    pub id: String,
    pub name: String,
    pub on: bool,
    /// The probe answered `authRequired`: the row also offers Sign in.
    pub needs_sign_in: bool,
    /// The host's resolved icon, when it has decoded.
    pub icon: Option<Image>,
}

/// What a change does, under the rows (`ConnectorsFootnote`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Footnote {
    #[default]
    None,
    /// The launcher: the chat it starts takes the list.
    NextChat,
    /// A chat started on another list: Reload, unless `blocked` says why not.
    ReloadChat { blocked: Option<String> },
    /// The agent can use no MCP servers: the composer shows no connectors.
    Unavailable,
}

#[derive(Clone, Debug, Default)]
pub struct Connectors {
    pub rows: Vec<ConnectorRow>,
    pub footnote: Footnote,
    pub open: bool,
    /// The chat is starting on the list as it is.
    pub disabled: bool,
}

impl Connectors {
    pub fn shown(&self) -> bool {
        self.footnote != Footnote::Unavailable
    }

    pub fn on_count(&self) -> usize {
        self.rows.iter().filter(|r| r.on).count()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectorsAct {
    Open(bool),
    /// Switch a server, by id, to the given state.
    Toggle(String, bool),
    /// Manage MCP servers, or a row's Sign in: the MCP settings.
    Manage,
    Reload,
}

pub type OnConnectors<S> = Rc<dyn Fn(&mut S, ConnectorsAct)>;

/// A connector with a known logo (`ConnectorBrand`), matched on the server name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brand {
    Gmail,
    Github,
    Notion,
}

/// `connectorBrand`: the brand a connector name points to, or none for a letter tile.
pub fn brand_of(name: &str) -> Option<Brand> {
    let key = name.to_lowercase();
    if key.contains("gmail") {
        Some(Brand::Gmail)
    } else if key.contains("github") {
        Some(Brand::Github)
    } else if key.contains("notion") {
        Some(Brand::Notion)
    } else {
        None
    }
}

/// `GmailLogo`: its own colours, centred in a square view as the web's `viewBox` meets it.
static GMAIL: rune::Icon = rune::Icon {
    name: "ConnectorGmail",
    view: 56.411,
    body: r##"<defs><linearGradient id="connector-gmail-a" x1="50.315" y1="5.767" x2="50.315" y2="44.87" gradientUnits="userSpaceOnUse"><stop stop-color="#60D673"/><stop offset="0.39" stop-color="#0EBC5F"/><stop offset="0.62" stop-color="#00A9BB"/><stop offset="1" stop-color="#3186FF"/></linearGradient><linearGradient id="connector-gmail-b" x1="0" y1="6.452" x2="56.411" y2="6.452" gradientUnits="userSpaceOnUse"><stop offset="0.08" stop-color="#FF63A0"/><stop offset="0.3" stop-color="#FC413D"/><stop offset="0.72" stop-color="#FC5C30"/><stop offset="0.86" stop-color="#FEB10C"/><stop offset="0.96" stop-color="#FFDB0F"/></linearGradient></defs><g transform="translate(0 5.7695)"><path d="M44.225 5.767H56.405V41.024C56.405 43.148 54.683 44.87 52.559 44.87H46.149C44.088 44.87 44.225 43.2 44.225 42.947V5.767Z" fill="url(#connector-gmail-a)"/><path d="M12.18 5.767H0V41.024C0 43.148 1.722 44.87 3.846 44.87H10.257C11.316 44.87 12.18 44.006 12.18 42.947V5.767Z" fill="#FC413D"/><path d="M10.008 1.428C7.434 -0.736 3.592 -0.404 1.428 2.171C-0.736 4.745 -0.403 8.587 2.172 10.751L26.556 31.248C27.512 32.051 28.9 32.051 29.855 31.248L54.24 10.751C56.814 8.587 57.147 4.745 54.983 2.171C52.818 -0.404 48.977 -0.736 46.403 1.428L28.205 16.724L10.008 1.428Z" fill="url(#connector-gmail-b)"/></g>"##,
};

/// `GithubLogo`: Octicons mark-github (MIT), in the text colour.
static GITHUB: rune::Icon = rune::Icon {
    name: "ConnectorGithub",
    view: 16.0,
    body: r##"<path fill="currentColor" d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0 0 16 8c0-4.42-3.58-8-8-8Z"/>"##,
};

/// `NotionLogo`: Hugeicons Notion02, in the text colour.
static NOTION: rune::Icon = rune::Icon {
    name: "ConnectorNotion",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"><path d="M2.5 3.5L16.5 2.5L21.5 5.5M2.5 3.5L6.5 6.5M2.5 3.5V16.5L6.5 21.5M21.5 5.5L6.5 6.5M21.5 5.5V19.5L6.5 21.5M6.5 6.5V21.5"/><path d="M12.4704 17.704L9.5 18.1M18.5 8.70001L16.2654 8.84899M17.5 8.76668V17L11.7148 9.15236L9.5 9.30001M11 9.20001V17.7"/></g>"##,
};

/// `ConnectorLogo`: a connector's brand logo; monochrome marks take the text colour.
pub fn logo(t: &Tokens, brand: Brand, size: f32) -> El {
    let glyph = match brand {
        Brand::Gmail => &GMAIL,
        Brand::Github => &GITHUB,
        Brand::Notion => &NOTION,
    };
    icon(glyph, size).color(t.colors.foreground).a11y_hidden()
}

/// A server's mark at `size` points: the built-in brand, else the host's icon, else the letter tile.
pub fn server_mark(t: &Tokens, name: &str, icon: Option<&Image>, size: f32) -> El {
    if let Some(brand) = brand_of(name) {
        return logo(t, brand, size);
    }
    if let Some(image) = icon.filter(|image| image.is_ready() && image.error().is_none()) {
        return el()
            .size(size, size)
            .shrink()
            .radius(4.0)
            .a11y_hidden()
            .pixels_fit(image.pixels(), SurfaceFit::Fit);
    }
    row()
        .w(size)
        .h(size)
        .center()
        .radius(4.0)
        .fill(t.colors.muted)
        .a11y_hidden()
        .child(letter(t, name, size))
}

fn letter(t: &Tokens, name: &str, line: f32) -> El {
    let initial = name.trim().chars().next().map_or_else(|| "?".to_owned(), |ch| ch.to_uppercase().collect());
    text(initial).font(sans(12.0, 600.0, line)).color(t.colors.muted_foreground)
}

const TILE: f32 = 20.0;
/// How tall a list of what somebody has grows before it scrolls.
pub(super) const MENU_MAX_H: f32 = 416.0;

/// A server's mark in the menu: its logo or letter on a small tile, so every row starts alike.
fn server_tile(t: &Tokens, name: &str, icon: Option<&Image>) -> El {
    let mark = server_logo(t, name, icon, 14.0).unwrap_or_else(|| letter(t, name, 16.0).color(t.colors.foreground));
    row().size(TILE, TILE).center().radius(6.0).fill(t.colors.muted).border(0.5, t.colors.border).child(mark)
}

/// Brand logo or resolved icon, and none when the row would be a letter tile.
/// A tool-call row keeps the plug glyph in that case.
pub fn server_logo(t: &Tokens, name: &str, icon: Option<&Image>, size: f32) -> Option<El> {
    if brand_of(name).is_none() && icon.filter(|image| image.is_ready() && image.error().is_none()).is_none() {
        return None;
    }
    Some(server_mark(t, name, icon, size))
}

/// How wide [`button`] draws.
pub(super) fn button_width(model: &Connectors) -> f32 {
    52.0 + text_width(&model.on_count().to_string(), tabular(TEXT_XS))
}

pub(super) fn button<S: 'static>(t: &Tokens, key: &str, model: &Connectors, on: &OnConnectors<S>, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let key = format!("{key}-connectors");
    let on_count = model.on_count();
    let ink = if model.open { c.foreground } else { c.muted_foreground };
    let trigger = chip(t, key.clone(), format!("Connectors, {on_count} on"), model.open)
        .help("Connectors")
        .child(icon(&i::PLUG, 14.0).color(ink))
        .child(text(on_count.to_string()).font(tabular(TEXT_XS)).color(ink))
        .child(chevron(ink));
    let trigger = if model.disabled {
        off(trigger)
    } else {
        let (on, next) = (on.clone(), !model.open);
        trigger.on_press(move |s: &mut S| on(s, ConnectorsAct::Open(next)))
    };
    let act = |a: ConnectorsAct| {
        let on = on.clone();
        move |s: &mut S| on(s, a.clone())
    };
    let mut menu = Menu::new(key.clone())
        .name("Connectors")
        .width(320.0)
        .panel()
        .max_height(MENU_MAX_H)
        .placement(Placement::TopEnd)
        .label(format!("MCP servers · {on_count} on"));
    if model.rows.is_empty() {
        menu = menu.note("No connectors yet");
    }
    for r in &model.rows {
        menu = menu.item(
            MenuItem::new(r.name.clone())
                .leading(server_tile(t, &r.name, r.icon.as_ref()))
                .switch(r.on)
                .on_select(act(ConnectorsAct::Toggle(r.id.clone(), !r.on))),
        );
        if r.needs_sign_in {
            menu = menu.item(MenuItem::new("Needs sign-in").inset(TILE).shortcut("Sign in").on_select(act(ConnectorsAct::Manage)));
        }
    }
    menu = menu.separator().item(
        MenuItem::new("Manage MCP servers")
            .icon(theme::icons::named("Settings2").expect("bundled icon"))
            .on_select(act(ConnectorsAct::Manage)),
    );
    match &model.footnote {
        Footnote::None | Footnote::Unavailable => {}
        Footnote::NextChat => menu = menu.note("Changes apply to the next chat you start."),
        Footnote::ReloadChat { blocked } => {
            let mut reload = MenuItem::new("Reload this chat")
                .icon(theme::icons::named("RefreshCw").expect("bundled icon"))
                .disabled(blocked.is_some());
            if let Some(reason) = blocked {
                reload = reload.help(reason.clone());
            }
            menu = menu.note("This chat still uses the previous servers.").item(reload.on_select(act(ConnectorsAct::Reload)));
        }
    }
    menu.open(model.open).on_close(act(ConnectorsAct::Open(false))).build(t, layer, trigger)
}
