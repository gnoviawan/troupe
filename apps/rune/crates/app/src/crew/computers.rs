//! The computers in Crew's switch, with the rows and the press of Code's switcher, and what every
//! page of Crew says while the computer it shows does not answer.

use client::link::Status;
use model::chat_activity::needs_you_label;
use model::crew::WorkspaceMode;
use model::remote_access::copy;
use model::remote_cache::LOCAL_HOST_LABEL;
use rune::{El, col, icon, row, text};
use theme::Tokens;
use ui::overlay::{Menu, MenuItem};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::paused_strip::{self, Said};
use super::SWITCH_MENU;
use super::rail::glyph;
use super::today::{counted_waiting, link_live};
use crate::State;
use crate::host_switcher::{DisplayHost, HostReachability, HostTag};

/// So many tries in a row have failed: about seven seconds, as long as a computer that stopped on
/// purpose has. A link that only blinks says nothing.
const TRIES: u32 = 3;

/// The computers this app knows, or none while it knows only one.
fn known(s: &State) -> Vec<DisplayHost> {
    let (hosts, _) = s.host_switcher_display_hosts();
    if hosts.len() > 1 { hosts } else { Vec::new() }
}

/// The group "Computers" at the end of `menu`, while Crew is on screen.
pub(super) fn group(s: &State, menu: Menu) -> Menu {
    let hosts = if s.crew.mode == WorkspaceMode::Crew { known(s) } else { Vec::new() };
    if hosts.is_empty() {
        return menu;
    }
    let now = s.host_switcher_now_ms();
    hosts.into_iter().fold(menu.separator().label("Computers"), |menu, host| {
        let tag = host.tag.map(|tag| match tag {
            HostTag::ThisComputer => copy("thisComputer.tag"),
            HostTag::ThisWindow => copy("picker.thisWindow"),
        });
        let about: Vec<String> = tag.map(str::to_owned).into_iter().chain([host.status.status_label(host.last_seen_at, now)]).collect();
        let item = MenuItem::new(host.display_name)
            .description(about.join(" · "))
            .icon(glyph(if host.is_local { "Monitor" } else { "Server" }))
            .picked(host.id == s.host_switcher.active_host_id);
        let item = match waiting(s, &host.id) {
            Some(count) => item.badge(needs_you_label(count)),
            None => item,
        };
        let id = host.id;
        menu.item(item.on_select(move |s: &mut State| s.show_computer(&id)))
    })
}

/// What waits for the user on another computer, where this window has a link to it anyway.
fn waiting(s: &State, host: &str) -> Option<usize> {
    let other = s.fleet.parked.get(host).filter(|other| link_live(other))?;
    counted_waiting(other).filter(|count| *count > 0)
}

/// The computer on screen does not answer.
pub(super) fn is_off(s: &State) -> bool {
    match s.session.status {
        Status::HostOffline => s.session.connection.away(),
        Status::Reconnecting { tries, .. } => tries >= TRIES,
        _ => false,
    }
}

/// Whether the line over a talk says that the computer does not answer, or will in a few seconds.
/// Then the talk's own pill is one too many. Code has no such line.
pub(crate) fn told_over_talk(s: &State) -> bool {
    s.in_crew() && (is_off(s) || s.session.status == Status::HostOffline)
}

/// A computer's name inside a sentence.
fn named(host: Option<&DisplayHost>) -> String {
    match host {
        Some(host) if host.display_name != LOCAL_HOST_LABEL => host.display_name.clone(),
        _ => "this computer".to_owned(),
    }
}

/// Above the folders of the crew's computer: which one it is, for a person who has several.
pub(crate) fn folders_on(s: &State) -> Option<String> {
    let host = s.active_display_host().filter(|_| !known(s).is_empty())?;
    Some(format!("Folders on {}", named(Some(&host))))
}

/// The first of the other computers that is on.
fn elsewhere(s: &State) -> Option<DisplayHost> {
    let active = &s.host_switcher.active_host_id;
    known(s).into_iter().find(|host| host.id != *active && host.status == HostReachability::Online)
}

fn cannot_reach(s: &State) -> String {
    format!("Can't reach {}", named(s.active_display_host().as_ref()))
}

/// The same over a talk, in one line with one button. A phone has no room for a computer's name in
/// the button.
pub(super) fn off_line(s: &State, t: &'static Tokens, phone: bool) -> El {
    let button = if s.session.status == Status::HostOffline {
        let trying = s.session.connection.probing();
        let again = paused_strip::button(t, if trying { "Trying…" } else { "Try now" }, trying, phone);
        Some(again.key("crew-computer-try").on_press(|s: &mut State| s.probe_host()))
    } else {
        elsewhere(s).map(|host| {
            let whole = format!("Open {}", named(Some(&host)));
            let open = paused_strip::button(t, if phone { "Other computer" } else { whole.as_str() }, false, phone).label(whole);
            open.key("crew-computer-open").on_press(move |s: &mut State| s.show_computer(&host.id))
        })
    };
    let said = Said { key: "crew-computer-off", glyph: glyph("WifiOff"), title: cannot_reach(s), detail: "This is the chat as it was before." };
    paused_strip::line(t, said, button, phone)
}

/// Over the page while its computer does not answer: what that means, and the way on.
pub(super) fn off_card(s: &State, t: &Tokens, phone: bool) -> Option<El> {
    if !is_off(s) {
        return None;
    }
    let c = &t.colors;
    let (size, line) = if phone { (15.0, 20.0) } else { (12.0, 18.0) };
    let about = if s.crew.loaded {
        "You see your crew as it was before. Troupe keeps trying."
    } else {
        "Your crew shows up here once the computer is back. Troupe keeps trying."
    };
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .child(
            text(cannot_reach(s))
                .font(sans(if phone { 15.0 } else { 14.0 }, 500.0, 20.0))
                .color(c.foreground)
                .wrap(),
        )
        .child(text(about).font(sans(size, 400.0, line)).color(c.muted_foreground).wrap());
    let button = |words: String, variant: ButtonVariant| {
        let button = Button::new(words).variant(variant);
        if phone { button.size(ButtonSize::Touch) } else { button.size(ButtonSize::Sm) }
    };
    // While the tries go on by themselves there is nothing to ask for.
    let again = (s.session.status == Status::HostOffline).then(|| {
        let trying = s.session.connection.probing();
        button(if trying { "Trying…" } else { "Try now" }.to_owned(), ButtonVariant::Secondary)
            .disabled(trying)
            .build(t)
            .key("crew-computer-try")
            .on_press(|s: &mut State| s.probe_host())
    });
    let other = elsewhere(s).map(|host| {
        let words = format!("Open {}", named(Some(&host)));
        button(words, ButtonVariant::Default)
            .build(t)
            .key("crew-computer-open")
            .on_press(move |s: &mut State| s.show_computer(&host.id))
    });
    // The main one is on top on a phone, and at the end of a row on a desktop.
    let buttons: Vec<El> = if phone { other.into_iter().chain(again).collect() } else { again.into_iter().chain(other).collect() };
    let head = row()
        .grow(1.0)
        .min_w(0.0)
        .gap(12.0)
        .items_center()
        .child(icon(glyph("WifiOff"), 16.0).color(c.muted_foreground).a11y_hidden())
        .child(words);
    // A phone has no room for a computer's name beside the words.
    let card = if phone {
        col().gap(12.0).child(head.w_full()).children((!buttons.is_empty()).then(|| {
            col().w_full().gap(8.0).children(buttons.into_iter().map(El::w_full))
        }))
    } else {
        row().gap(12.0).items_center().child(head).children(buttons.into_iter().map(|button| button.shrink_by(0.0)))
    };
    Some(
        card.key("crew-computer-off")
            .role("status")
            .w_full()
            .px(16.0)
            .py(12.0)
            .radius(12.0)
            .fill(c.card)
            .border(1.0, c.border),
    )
}

impl State {
    /// A press on a computer: it opens as Code's switcher opens it, in the workspace on screen.
    pub(super) fn show_computer(&mut self, id: &str) {
        self.close(SWITCH_MENU);
        let mode = self.crew.mode;
        self.switch_host(id);
        if self.host_switcher.active_host_id == id {
            self.arrive_in(mode);
        }
    }

    /// The other computer keeps a place of its own for this device. Where it isn't read yet, it is
    /// put right when it is (`crew_place_read`).
    fn arrive_in(&mut self, mode: WorkspaceMode) {
        if self.crew_ui.place_loaded {
            self.switch_workspace(mode);
            return;
        }
        self.crew.mode = mode;
        self.crew_address.arrive = Some(mode);
    }

    /// The switch is open and lists computers, so what it says of them is read again.
    pub(crate) fn switch_lists_computers(&self) -> bool {
        self.overlays.is_open(SWITCH_MENU) && self.crew.mode == WorkspaceMode::Crew && !known(self).is_empty()
    }
}

#[cfg(test)]
#[path = "computers_tests.rs"]
mod tests;
