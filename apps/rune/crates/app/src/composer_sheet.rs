//! The phone composer's Add to chat sheet (`ComposerAddSheet`, Paper "2.6d"): three attach
//! tiles, Mention and Commands, then Troupe tools and Connectors (each a sub-view).

use rune::{El, Tx, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::composer::view::tool_icon;
use ui::composer::wire::TOOLS;
use ui::type_::{TEXT_BASE, TEXT_TOUCH};

use crate::State;
use crate::composer::Host;
use crate::composer_attach::PickKind;

/// The sheet's overlay key, and those of its sub-views above it: Troupe tools, Connectors, the
/// skills, and who can be asked.
pub const ADD_SHEET: &str = "composer-add-sheet";
pub const ADD_TOOLS: &str = "composer-add-tools";
pub const ADD_CONNECTORS: &str = "composer-add-connectors";
pub const ADD_SKILLS: &str = "composer-add-skills";
pub const ADD_PEOPLE: &str = "composer-add-people";

impl State {
    /// The phone's +: the sheet for `host`'s composer.
    pub fn open_add_sheet(&mut self, host: &Host) {
        if self.composer_locked(host) {
            return;
        }
        // The Connectors row says how many servers are on: read the registry if the
        // connection's own read has not come back yet, instead of saying "None added".
        self.read_connectors();
        self.session.composer.sheet_host = Some(host.clone());
        self.overlays.open(ADD_SHEET);
    }

    /// A sheet row that writes into the draft: close the sheet, then act as the desktop menu.
    fn sheet_add(&mut self, what: &str, tx: &mut Tx) {
        self.close(ADD_SHEET);
        if let Some(host) = self.session.composer.sheet_host.clone() {
            self.composer_add(&host, what, tx);
        }
    }
}

/// `SheetIconWell`: an 18-point muted glyph.
pub(crate) fn well(t: &Tokens, glyph: &'static rune::Icon) -> El {
    row().w(18.0).h(18.0).center().child(icon(glyph, 18.0).color(t.colors.muted_foreground))
}

/// `SheetIconWell` around a character (`@`, `/`, `$`).
fn well_text(t: &Tokens, c: &str) -> El {
    row()
        .w(18.0)
        .h(18.0)
        .center()
        .child(text(c.to_owned()).font(TEXT_BASE).color(t.colors.muted_foreground))
}

/// `SheetRow`: the well, a 15-point title over a 15-point muted subtitle (the phone floor), and a
/// chevron for a sub-view.
pub(crate) fn sheet_row(t: &Tokens, key: &str, well: El, title: &str, subtitle: &str, chevron: bool) -> El {
    let c = &t.colors;
    let mut words = col().grow(1.0).min_w(0.0).child(text(title.to_owned()).font(TEXT_TOUCH).color(c.foreground).wrap());
    if !subtitle.is_empty() {
        words = words.child(text(subtitle.to_owned()).font(TEXT_TOUCH).color(c.muted_foreground).wrap());
    }
    let mut e = row()
        .key(key.to_owned())
        .role("button")
        .label(title.to_owned())
        .w_full()
        .min_h(60.0)
        .py(8.0)
        .pl(14.0)
        .pr(10.0)
        .gap(12.0)
        .items_center()
        .hover(c.foreground.alpha(0.06))
        .press(c.foreground.alpha(0.1))
        .child(well)
        .child(words);
    if chevron {
        e = e.child(icon(&i::CHEVRON_RIGHT, 14.0).color(c.muted_foreground));
    }
    e
}

/// `SheetGroup`: a rounded muted card, rows split by a hairline.
pub(crate) fn group(t: &Tokens, rows: Vec<El>) -> El {
    let c = &t.colors;
    let mut list = col();
    for (n, r) in rows.into_iter().enumerate() {
        if n > 0 {
            list = list.child(row().w_full().h(0.5).fill(c.border));
        }
        list = list.child(r);
    }
    ui::paint::shadows(ui::paint::clipped(col().w_full().fill(c.muted), 12.0, list), &t.shadows.shadow_control)
}

/// `AttachTile`: an 18-point glyph over a 15-point label on a 76-point muted tile.
fn tile(t: &Tokens, glyph: &'static rune::Icon, label: &'static str, kind: PickKind, enabled: bool) -> El {
    let c = &t.colors;
    let tile = col()
        .key(format!("add-tile-{}", label.to_lowercase()))
        .role("button")
        .label(label)
        .grow(1.0)
        .h(76.0)
        .gap(8.0)
        .center()
        .radius(12.0)
        .fill(c.muted)
        .child(well(t, glyph))
        .child(text(label).font(TEXT_TOUCH).color(c.foreground))
        .focusable(enabled)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            // A disabled tile (`canPick` / `canPickImages` false) does nothing.
            if !enabled {
                return;
            }
            s.close(ADD_SHEET);
            if let Some(host) = s.session.composer.sheet_host.clone() {
                // The phone sheet hands focus back to `+`, not the prompt: no keyboard pops up.
                s.composer_pick_files(&host, kind, tx, false);
            }
        });
    let tile = if enabled { tile.press(c.foreground.alpha(0.1)) } else { tile.opacity(0.5) };
    ui::paint::shadows(tile, &t.shadows.shadow_control)
}

fn root_view(s: &State, t: &Tokens) -> Vec<El> {
    // `canPick` and `canPickImages`: the web takes an image only for an agent that takes them.
    let host = s.session.composer.sheet_host.as_ref();
    let can_pick = host.is_some_and(|h| !s.composer_locked(h));
    let can_pick_images = can_pick && host.is_some_and(|h| s.attach_caps(h).image || s.attach_caps(h).temp_files);
    let connectors = match host.map(|h| s.connectors(h)) {
        Some(c) => c.shown().then(|| crate::composer_connectors::summary(&c)),
        None => Some("None added".to_owned()),
    };
    let trigger = |key: &str, c: &'static str, title: &str, subtitle: &str| {
        sheet_row(t, key, well_text(t, c), title, subtitle, false)
            .on_press(move |s: &mut State, tx: &mut Tx| s.sheet_add(c, tx))
    };
    let tiles = row()
        .w_full()
        .gap(8.0)
        .child(tile(t, &i::CAMERA, "Camera", PickKind::Camera, can_pick_images))
        .child(tile(t, &i::IMAGE_ICON, "Photos", PickKind::Photos, can_pick_images))
        .child(tile(t, &i::FILE_TEXT, "Files", PickKind::Files, can_pick));
    // A teammate in Crew and a group have files and the rows of the crew. The other rows are Code's.
    let is_crew = match host {
        Some(Host::Chat(id)) => s.crew_member_for_chat(id).is_some(),
        Some(Host::Group(_)) => true,
        _ => false,
    };
    if is_crew {
        let entries = host.map(|host| crate::crew::use_skill::sheet_entries(s, t, host));
        return std::iter::once(tiles).chain(entries.into_iter().flatten()).collect();
    }
    let mut triggers = vec![
        trigger("add-mention", "@", "Mention a file or conversation", "Attach project files or another chat as context"),
        trigger("add-commands", "/", "Commands", "Agent commands and skills"),
    ];
    if s.skills_by_dollar() {
        triggers.push(trigger("add-skills", "$", "Skills", "Skills in this project and your home folder"));
    }
    let mut tools = vec![
        sheet_row(t, "add-tools", well(t, &i::WRENCH), "Troupe tools", "Browser, canvas, computer use, automations and orchestration", true)
            .on_press(|s: &mut State| s.overlays.open(ADD_TOOLS)),
    ];
    if let Some(connectors) = connectors {
        tools.push(sheet_row(t, "add-connectors", well(t, &i::SERVER), "Connectors", &connectors, true).on_press(|s: &mut State| s.open_sheet_connectors()));
    }
    let mut rows = vec![
        tiles,
        group(t, triggers),
        group(t, tools),
    ];
    // The chat of a teammate in Code.
    let skills = host.and_then(|host| crate::crew::use_skill::sheet_entry(s, t, host));
    let topic = host.and_then(|host| crate::crew::use_skill::topic_entry(s, t, host));
    rows.extend([skills, topic].into_iter().flatten().map(|row| group(t, vec![row])));
    rows
}

fn tools_view(t: &Tokens) -> Vec<El> {
    let rows = TOOLS
        .iter()
        .map(|tool| {
            let id = tool.id;
            sheet_row(t, &format!("add-tool-{id}"), well(t, tool_icon(id)), tool.label, tool.description, false)
                .on_press(move |s: &mut State, tx: &mut Tx| s.sheet_add(id, tx))
        })
        .collect();
    vec![group(t, rows)]
}

/// The sheet, when it is open.
pub fn add_sheet(s: &State, t: &'static Tokens, window: (f32, f32), layer: &mut Vec<El>) {
    let sub = [ADD_TOOLS, ADD_CONNECTORS, ADD_SKILLS, ADD_PEOPLE].into_iter().find(|k| s.overlays.is_open(k));
    let (title, depth, body) = match sub {
        Some(ADD_TOOLS) => ("Troupe tools", 1, tools_view(t)),
        Some(ADD_SKILLS) => {
            let host = s.session.composer.sheet_host.as_ref();
            ("Use a skill", 1, host.map(|host| crate::crew::use_skill::sheet_view(s, t, host)).unwrap_or_default())
        }
        Some(ADD_PEOPLE) => {
            let host = s.session.composer.sheet_host.as_ref();
            ("Ask a teammate", 1, host.map(|host| crate::crew::use_skill::people_view(s, t, host)).unwrap_or_default())
        }
        Some(_) => ("Connectors", 1, crate::composer_connectors::sheet_view(s, t)),
        None => ("Add to chat", 0, root_view(s, t)),
    };
    let mut sheet = crate::phone::sheet(ADD_SHEET, title.to_owned(), s)
        .depth(depth)
        .on_back(move |s: &mut State| s.close(sub.unwrap_or(ADD_TOOLS)))
        .on_close(move |s: &mut State| s.close(sub.unwrap_or(ADD_SHEET)));
    if sub.is_some() {
        // The swipe dismisses the whole sheet, sub-view and all, as the web drawer does; the
        // card follows the finger at either depth.
        sheet = sheet.drag(s.phone.drag);
    }
    for e in body {
        sheet = sheet.child(e);
    }
    sheet.build(t, window, layer);
}
