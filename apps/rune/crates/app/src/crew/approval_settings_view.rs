//! Crew Settings → Approvals (mockup 41): Without asking, Always asks, Who can approve. On a
//! wide window each section's words sit left of its card; on a phone they sit above it.

use model::crew::CrewMemberView;
use model::crew_asks::{Asks, member_says};
use model::crew_groups::CrewGroupView;
use model::crew_room_words::name_list;
use model::crew_rules::{self, DeviceControl, DeviceFacts, Rule, Support};
use model::device_trust::{DeviceDisplayState, device_display_state, is_compat_device};
use model::remote_access::shown_device_access;
use rune::{El, col, icon, row, text};
use theme::Tokens;
use troupe_protocol::ws::{DeviceAccess, DevicePublic};
use ui::ThinBar as _;
use ui::paint::shadows;
use ui::settings::{card, letter_tile};
use ui::type_::sans;
use ui::{ButtonVariant, Switch, SwitchSize};

use super::approval_settings::{NEEDS_FULL_CONTROL, always_asks_words};
use super::member_view::{no_crew_words, older_ways, older_words};
use super::page::Page;
use crate::State;

const EMPTY: &str = "Nobody is set to act without asking. Turn it on in a request, or when Troupe offers it on Today.";
/// Between a row's 14 px icon and its words, so the words of both cards with icons start together.
const ICON_GAP: f32 = 10.0;
const FAILED: &str = "Could not load this.";
const LOADING: &str = "Loading…";
const OWN_DEVICE: &str = "This is the device you're on. Change it from another one.";

/// 12 px words on a wide window, 15 px on a phone.
fn words(phone: bool, weight: f32) -> rune::TextStyle {
    if phone { sans(15.0, weight, 20.0) } else { sans(12.0, weight, 16.0) }
}

/// What the rows are, and that turning a rule off does not make everybody ask everywhere.
fn rules_note(s: &State) -> &'static str {
    let ui = &s.crew_ui.approval_settings;
    let free = |id: &str| s.crew.members.iter().any(|m| m.id == id && m.just_does_it());
    if ui.shown_rules().any(|(rule, _)| free(&rule.member_id)) {
        "Who acts without asking, and what you allowed for good. Turn one off, and that teammate asks again next time. A teammate on \"Without asking\" then asks only in groups that ask first."
    } else {
        "Who acts without asking, and what you allowed for good. Turn one off, and that teammate asks again next time."
    }
}

/// What approving takes, in the words of the host's own check (`Device::may_approve`): full control,
/// and nobody turned it off. The switch takes away nothing else.
fn devices_note(s: &State) -> &'static str {
    if s.crew_ui.approval_settings.approve_support == Support::Yes {
        "Every device with full control can approve until you turn that off here. Turned off, the device can still write to teammates, hire and delete."
    } else {
        "Every device with full control can approve. One that can only watch can't."
    }
}

pub(super) fn pane(s: &State, t: &'static Tokens, phone: bool) -> Page {
    let c = &t.colors;
    let mut page = col().w_full().max_w(900.0);
    if !phone {
        page = page.child(
            text("Approvals")
                .font(sans(22.0, 500.0, 28.0).tracking(-0.2))
                .color(c.foreground)
                .role("heading")
                .pb(12.0),
        );
    }
    let ui = &s.crew_ui.approval_settings;
    let free = free_rows(s, t, phone);
    let count = (ui.rules_support == Support::Yes && s.crew.loaded).then(|| free.len() + ui.shown_rules().count()).filter(|n| *n > 0);
    let first = section(t, phone, "Without asking", count, rules_note(s), rules_card(s, t, phone, free));
    page = page
        // Every page of Settings starts at one height under a phone's bar.
        .child(if phone { first.pt(16.0) } else { first })
        .child(section(
            t,
            phone,
            "Always asks",
            None,
            always_asks_words(s),
            col().w_full().gap(12.0).child(always_card(s, t, phone)).children(super::known_addresses_view::row_card(s, t, phone)),
        ))
        .child(section(
            t,
            phone,
            "Who can approve",
            None,
            devices_note(s),
            devices_card(s, t, phone),
        ));
    let scroller = col()
        .key("crew-approvals-scroll")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .px(if phone { 16.0 } else { 56.0 })
        .pt(if phone { 0.0 } else { 24.0 })
        .pb(40.0)
        .child(page)
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .thin_bar(t);
    let page = Page::new("crew-approvals-page").child(scroller);
    if phone { page } else { page.bar(super::settings_rail::top_bar(t)) }
}

/// A part of a Settings page: its words, then its card.
pub(super) fn section(t: &Tokens, phone: bool, title: &str, count: Option<usize>, note: &str, body: El) -> El {
    let c = &t.colors;
    let mut heading = row().gap(8.0).items_center().child(
        text(title.to_owned())
            .font(if phone { sans(16.0, 500.0, 24.0) } else { sans(14.0, 500.0, 20.0) })
            .color(c.foreground)
            .role("heading"),
    );
    if let Some(n) = count {
        heading = heading.child(
            text(n.to_string()).key("crew-approvals-count").font(ui::base::diff_stat_counts::tabular(words(phone, 400.0))).color(c.muted_foreground),
        );
    }
    let intro = col()
        .gap(4.0)
        .child(heading)
        .child(text(note.to_owned()).font(words(phone, 400.0)).color(c.muted_foreground).wrap());
    let group = if phone {
        col().gap(12.0).child(intro.w_full()).child(body)
    } else {
        // The card drops under the words when the window is too narrow for both.
        row()
            .gap(24.0)
            .flex_wrap()
            .child(intro.w(240.0))
            .child(col().w(360.0).grow(1.0).child(body))
    };
    group.w_full().py(24.0).border_sides([if phone { 0.0 } else { 0.5 }, 0.0, 0.0, 0.0], c.border)
}

pub(super) fn line(t: &Tokens, phone: bool, key: &str, words_: &str) -> El {
    row()
        .key(key.to_owned())
        .w_full()
        .px(14.0)
        .py(12.0)
        .child(
            text(words_.to_owned())
                .font(words(phone, 400.0))
                .color(t.colors.muted_foreground)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
}

/// What an older Troupe on the computer has no answer for, and under it the ways on.
fn older(s: &State, t: &'static Tokens, phone: bool, key: &str) -> El {
    let again = super::apps_view::button(t, &format!("{key}-retry"), "Check again", ButtonVariant::Secondary, false, phone)
        .on_press(|s: &mut State| s.crew_rules_check_again());
    let said = text(older_words(s, "see this here")).role("status").font(words(phone, 400.0)).color(t.colors.muted_foreground);
    col().key(key.to_owned()).w_full().px(14.0).py(12.0).gap(8.0).child(said.wrap()).child(older_ways(t, again, phone))
}

pub(super) fn retry(t: &'static Tokens, phone: bool, key: &str, message: &str, again: impl Fn(&mut State) + 'static) -> El {
    asking(t, phone, key, "alert", message, "Try again", again)
}

/// One line and a button.
fn asking(
    t: &'static Tokens,
    phone: bool,
    key: &str,
    role: &'static str,
    message: &str,
    label: &str,
    again: impl Fn(&mut State) + 'static,
) -> El {
    row()
        .key(key.to_owned())
        .w_full()
        .px(14.0)
        .py(8.0)
        .gap(12.0)
        .items_center()
        .child(
            text(message.to_owned())
                .role(role)
                .font(words(phone, 400.0))
                .color(t.colors.muted_foreground)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(
            super::apps_view::button(t, &format!("{key}-retry"), label, ButtonVariant::Secondary, false, phone)
                .on_press(again),
        )
}

/// A row's words: what it is, what is known about it, and why its last change failed.
pub(super) fn label(t: &Tokens, phone: bool, weight: f32, title: &str, detail: Option<&str>, error: Option<&String>) -> El {
    let c = &t.colors;
    let mut out = col()
        .grow(1.0)
        .min_w(0.0)
        .child(text(title.to_owned()).font(words(phone, weight)).color(c.foreground).wrap());
    if let Some(detail) = detail.filter(|d| !d.is_empty()) {
        out = out.child(text(detail.to_owned()).font(words(phone, 400.0)).color(c.muted_foreground).wrap());
    }
    if let Some(error) = error {
        out = out.child(text(error.clone()).role("alert").font(words(phone, 400.0)).color(c.destructive).wrap());
    }
    out
}

/// Everyone and every group on "Without asking", with the way to where that is set. They need no
/// rule to act alone, so an empty list of rules is not enough to say that nobody does.
fn free_rows(s: &State, t: &'static Tokens, phone: bool) -> Vec<El> {
    let free_row = |key: String, face: El, name: &str, detail: &str, open: El| {
        row()
            .key(key)
            .w_full()
            .min_h(56.0)
            .px(14.0)
            .py(8.0)
            .gap(12.0)
            .items_center()
            .child(face)
            .child(label(t, phone, 500.0, name, Some(detail), None))
            .child(open)
    };
    let open = |key: String, words: &str, name: &str| {
        super::apps_view::button(t, &key, words, ButtonVariant::Secondary, false, phone).label(format!("{words}, {name}"))
    };
    let members = s.crew.members.iter().filter(|m| m.just_does_it()).map(|m| {
        let id = m.id.clone();
        let face = super::member_view::avatar(s, m, 24.0, ui::crew_face::Motion::Still);
        let brain = open(format!("crew-free-open-{id}"), "Open Brain", &m.name).on_press(move |s: &mut State| s.open_member_brain(&id));
        free_row(format!("crew-free-{}", m.id), face, &m.name, "Acts without asking, except in groups that ask first", brain)
    });
    // Archive takes no new messages, and what runs there by then goes on as it was set.
    let works = |group: &CrewGroupView| s.crew_ui.rooms.running(&group.id) > 0;
    let groups = s.crew.groups.iter().filter(|group| group.just_do_it() && (!group.archived || works(group))).map(|group| {
        let id = group.id.clone();
        let face = super::group_faces::faces(s, group, 24.0, t.colors.card);
        let about = open(format!("crew-free-group-open-{id}"), "Open group", &group.name).on_press(move |s: &mut State| {
            s.open_group_here(&id);
            s.open_group_about(&id);
        });
        let detail = if group.archived {
            "Archived. Its work under way still acts without asking, until it's done"
        } else {
            "A group on \"Without asking\". A teammate set to \"Ask me first\" still asks in it"
        };
        free_row(format!("crew-free-group-{}", group.id), face, &group.name, detail, about)
    });
    members.chain(groups).collect()
}

/// Who is set to ask and has an AI that may do some things all the same, by the host's own word. A
/// teammate it says nothing about is not named.
fn asks_sometimes(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    const KEY: &str = "crew-rules-sometimes";
    let told = s.crew.asks.as_ref()?;
    let some = |m: &&CrewMemberView| !m.just_does_it() && member_says(Some(told), m) == Asks::SomeThings;
    let members: Vec<&CrewMemberView> = s.crew.members.iter().filter(some).collect();
    match members.as_slice() {
        [] => None,
        [one] => {
            let id = one.id.clone();
            let words = format!("{}'s AI may still do some things unasked.", one.name);
            let open = move |s: &mut State| s.open_member_brain(&id);
            Some(asking(t, phone, KEY, "note", &words, "Open Brain", open))
        }
        more => {
            let names: Vec<&str> = more.iter().map(|m| m.name.as_str()).collect();
            let words = format!("The AIs of {} may still do some things unasked.", name_list(&names));
            Some(line(t, phone, KEY, &words))
        }
    }
}

/// `free` stands first: who acts without asking in everything.
fn rules_card(s: &State, t: &'static Tokens, phone: bool, free: Vec<El>) -> El {
    let ui = &s.crew_ui.approval_settings;
    let alone = free.is_empty();
    let rules = match ui.rules_support {
        Support::No => vec![older(s, t, phone, "crew-rules-older")],
        // The rules can be here first, and they do not say who needs none.
        _ if !s.crew.loaded => {
            let why = s.crew.unavailable.as_deref().map(|reason| no_crew_words(s, reason));
            vec![line(t, phone, "crew-rules-loading", why.as_deref().unwrap_or(LOADING))]
        }
        Support::Unknown if ui.rules_failed => {
            vec![retry(t, phone, "crew-rules-failed", FAILED, |s: &mut State| s.crew_approval_settings_opened())]
        }
        Support::Unknown => vec![line(t, phone, "crew-rules-loading", LOADING)],
        Support::Yes => {
            let rows: Vec<El> = ui.shown_rules().map(|(rule, on)| rule_row(s, t, phone, rule, on, true)).collect();
            if rows.is_empty() && alone { vec![line(t, phone, "crew-rules-empty", EMPTY)] } else { rows }
        }
    };
    let sometimes = s.crew.loaded.then(|| asks_sometimes(s, t, phone)).flatten();
    card(t, "crew-rules-card", free.into_iter().chain(rules).chain(sometimes).collect())
}

/// Whose rule it is.
pub(super) fn rule_face(s: &State, t: &'static Tokens, rule: &Rule, side: f32) -> El {
    let member = s.crew.members.iter().find(|m| m.id == rule.member_id);
    member.map_or_else(
        || letter_tile(t, &rule.member_id, side),
        |m| super::member_view::avatar(s, m, side, ui::crew_face::Motion::Still),
    )
}

/// Since when, how often and where from: "Since 12 Dec · used 14 times · allowed on Dina's iPhone".
pub(super) fn rule_meta(s: &State, rule: &Rule) -> String {
    let now = crate::ids::now_ms();
    let since = rule.created_at.and_then(|at| day_month(at, now as u64));
    let last = rule.last_used_at.map(|at| super::local_time::ended(at, now as i64));
    crew_rules::meta(since.as_deref(), rule.uses, last.as_deref(), allowed_on(s, rule).as_deref())
}

/// A rule: what it is for, what it covers, how it was used, and its switch. `face` names whose it
/// is, where the page does not. A press on the row opens the rule's sheet, which can delete it.
pub(super) fn rule_row(s: &State, t: &'static Tokens, phone: bool, rule: &Rule, on: bool, face: bool) -> El {
    let ui = &s.crew_ui.approval_settings;
    // The label can be one command, and the rule every command: say so.
    let detail = crew_rules::line(rule.covers(), rule_meta(s, rule));
    let title = rule.title();
    let words = label(t, phone, 400.0, &title, Some(&detail), ui.rule_errors.get(&rule.id).map(|error| &error.why));
    let out = row()
        .key(format!("crew-rule-{}", rule.id))
        .w_full()
        .min_h(56.0)
        .px(14.0)
        .py(8.0)
        .gap(12.0)
        .items_center()
        .children(face.then(|| rule_face(s, t, rule, 24.0)));
    if ui.rules_fixed {
        return out.child(words);
    }
    let open = |id: &str| {
        let id = id.to_owned();
        move |s: &mut State| s.crew_ui.approval_settings.sheet = Some(id.clone())
    };
    let words = words
        .key(format!("crew-rule-open-{}", rule.id))
        .role("button")
        .label(format!("{title}, details"))
        .focusable(true)
        .radius(6.0)
        .focus_ring(2.0, 2.0, t.colors.focus_ring)
        .on_press(open(&rule.id));
    out.hover(t.colors.row_hover).on_press(open(&rule.id)).child(words).child(rule_switch(s, t, rule, on, phone, "crew-rule-switch"))
}

pub(super) fn rule_switch(s: &State, t: &'static Tokens, rule: &Rule, on: bool, phone: bool, key: &str) -> El {
    let toggle = Switch::new(on)
        .size(if phone { SwitchSize::Default } else { SwitchSize::Sm })
        .label(rule.title())
        .disabled(s.crew.read_only)
        .build(t)
        .key(format!("{key}-{}", rule.id))
        .shrink_by(0.0);
    let id = rule.id.clone();
    super::form_rows::pressed(toggle, s.crew.read_only, move |s| s.crew_rule_set_enabled(&id, !on))
}

/// The device a rule was allowed on, when this client can name it.
fn allowed_on(s: &State, rule: &Rule) -> Option<String> {
    let id = rule.created_by_device.as_deref()?;
    let list = &s.device_trust.list;
    if let Some(device) = list.devices.iter().find(|d| d.id == id) {
        return Some(device_words(&device.name, false));
    }
    // The computer's own window is no paired device: it signs in under its own id.
    (list.current_device_id.is_none() && s.session.device_id == id).then(|| "your computer".to_owned())
}

fn always_card(s: &State, t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let ui = &s.crew_ui.approval_settings;
    let rows = match ui.always_support {
        Support::No => vec![older(s, t, phone, "crew-always-older")],
        Support::Unknown if ui.always_failed => {
            vec![retry(t, phone, "crew-always-failed", FAILED, |s: &mut State| s.crew_approval_settings_opened())]
        }
        Support::Unknown => vec![line(t, phone, "crew-always-loading", LOADING)],
        Support::Yes => ui
            .always
            .iter()
            .map(|a| {
                row()
                    .key(format!("crew-always-{}", a.id))
                    .w_full()
                    .min_h(if phone { 44.0 } else { 40.0 })
                    .px(14.0)
                    .py(8.0)
                    .gap(ICON_GAP)
                    .items_center()
                    .child(icon(super::rail::glyph(crew_rules::always_icon(&a.id)), 14.0).color(c.muted_foreground).a11y_hidden())
                    .child(
                        text(always_words(a))
                            .font(words(phone, 400.0))
                            .color(c.secondary_foreground)
                            .wrap()
                            .grow(1.0)
                            .min_w(0.0),
                    )
            })
            .collect(),
    };
    card(t, "crew-always-card", rows)
}

/// The computer's own words, but for the one that says "member".
fn always_words(a: &crew_rules::AlwaysAsks) -> String {
    if a.id == "unassigned_app" { "Using an app that teammate wasn't given".to_owned() } else { a.label.clone() }
}

/// The names a client gives itself (`model::this_device`), up to " on ".
const BROWSERS: [&str; 7] = ["Browser", "Chrome", "Edge", "Firefox", "Opera", "Safari", "Samsung Internet"];

/// A device's name for its owner: "This browser on Linux" for the one in use. The app calls
/// itself by the name of its toolkit, which nobody knows. A name someone typed stays.
fn device_words(name: &str, own: bool) -> String {
    let Some((client, system)) = name.split_once(" on ") else { return name.to_owned() };
    let app = client == "Rune";
    if !app && !BROWSERS.contains(&client) {
        return name.to_owned();
    }
    match (own, app) {
        (true, true) if cfg!(not(target_arch = "wasm32")) => format!("This app on {system}"),
        (true, _) => format!("This browser on {system}"),
        (false, true) => format!("Troupe on {system}"),
        (false, false) => name.to_owned(),
    }
}

fn devices_card(s: &State, t: &'static Tokens, phone: bool) -> El {
    let list = &s.device_trust.list;
    let always = text("Always").font(words(phone, 400.0)).color(t.colors.muted_foreground);
    let mut rows = vec![device_shell(t, phone, "crew-approver-host", "Monitor", "Your computer", None, None).child(always)];
    if let Some(message) = list.error_message {
        rows.push(retry(t, phone, "crew-approvers-failed", message, |s: &mut State| s.refresh_devices()));
    } else if list.loading {
        rows.push(line(t, phone, "crew-approvers-loading", LOADING));
    }
    rows.extend(
        list.sorted_devices()
            .iter()
            .filter(|d| device_display_state(d) == DeviceDisplayState::Approved)
            .map(|d| device_row(s, t, phone, d)),
    );
    card(t, "crew-approvers-card", rows)
}

fn device_shell(t: &Tokens, phone: bool, key: &str, glyph: &str, name: &str, detail: Option<&str>, error: Option<&String>) -> El {
    row()
        .key(key.to_owned())
        .w_full()
        .min_h(52.0)
        .px(14.0)
        .py(8.0)
        .gap(ICON_GAP)
        .items_center()
        .child(icon(super::rail::glyph(glyph), 14.0).color(t.colors.muted_foreground).a11y_hidden())
        .child(label(t, phone, 500.0, name, detail, error))
}

fn device_row(s: &State, t: &'static Tokens, phone: bool, device: &DevicePublic) -> El {
    let ui = &s.crew_ui.approval_settings;
    let id = &device.id;
    let own = s.device_trust.list.current_device_id.as_deref() == Some(id.as_str());
    let name = device_words(&device.name, own);
    let full = shown_device_access(device.access, s.remote_access_writes()) == DeviceAccess::FullControl;
    let control = crew_rules::device_control(DeviceFacts {
        support: ui.approve_support,
        manages: s.remote_manages_devices(),
        compat: is_compat_device(device),
        own,
        full_control: full,
    });
    let hint = match control {
        DeviceControl::OwnDevice => Some(OWN_DEVICE),
        DeviceControl::NeedsFullControl => Some(NEEDS_FULL_CONTROL),
        DeviceControl::Label | DeviceControl::Choice => None,
    };
    let glyph = crate::settings_remote_access_devices_view::platform_glyph(&device.platform);
    let shell = device_shell(t, phone, &format!("crew-approver-{id}"), glyph, &name, hint, ui.approve_errors.get(id));
    if control == DeviceControl::Label {
        return shell.child(
            text(if full { "Full control" } else { "Watch only" })
                .key(format!("crew-approver-{id}-access"))
                .font(words(phone, 400.0))
                .color(t.colors.muted_foreground),
        );
    }
    let fixed = control != DeviceControl::Choice;
    let chosen = usize::from(ui.can_approve(id));
    let mut choice = row()
        .key(format!("crew-approver-{id}-choice"))
        .role("radiogroup")
        .label(format!("Whether {name} can approve"))
        .h(if phone { 44.0 } else { 28.0 })
        .padding(2.0)
        .gap(2.0)
        .items_center()
        .radius(8.0)
        .fill(t.colors.muted);
    for (i, (name, part)) in [("Can't approve", "refuse"), ("Can approve", "approve")].into_iter().enumerate() {
        let option = choice_option(t, phone, name, i == chosen).key(format!("crew-approver-{id}-{part}"));
        let option = if phone { option.grow(1.0).center() } else { option };
        choice = choice.child(if fixed {
            option.disabled(true)
        } else {
            let id = id.clone();
            option.focusable(true).on_press(move |s: &mut State| s.device_set_can_approve(&id, i == 1))
        });
    }
    let choice = if fixed { choice.opacity(0.5) } else { choice };
    if phone {
        // Beside the choice a name has 80 px left, so the choice goes under it, past the icon.
        let under = row().w_full().pl(14.0 + 14.0 + ICON_GAP).pr(14.0).pb(12.0).child(choice.grow(1.0));
        return col().w_full().child(shell).child(under);
    }
    shell.child(choice)
}

/// One side of a choice between two: a keycap when chosen, quiet words when not.
pub(super) fn choice_option(t: &Tokens, phone: bool, name: &str, on: bool) -> El {
    let c = &t.colors;
    let option = row()
        .role("radio")
        .label(name.to_owned())
        .checked(on)
        .h_full()
        .px(10.0)
        .items_center()
        .radius(6.0)
        .focus_ring(2.0, -2.0, c.focus_ring)
        .child(
            text(name.to_owned())
                .font(words(phone, 400.0))
                .color(if on { c.foreground } else { c.muted_foreground }),
        );
    if on {
        shadows(option.fill(c.keycap_fill), &t.shadows.keycap_shadow)
    } else {
        option.hover(c.foreground.alpha(0.03)).press(c.foreground.alpha(0.06))
    }
}

/// "12 Dec", with the year when it is not this one. None for a time the platform cannot read.
fn day_month(ms: u64, now: u64) -> Option<String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use chrono::{Datelike, TimeZone};
        let zone = crate::ids::local_zone();
        let at = zone.timestamp_millis_opt(i64::try_from(ms).ok()?).single()?;
        let today = zone.timestamp_millis_opt(i64::try_from(now).ok()?).single()?;
        Some(at.format(if at.year() == today.year() { "%-d %b" } else { "%-d %b %Y" }).to_string())
    }
    #[cfg(target_arch = "wasm32")]
    {
        const MONTHS: [&str; 12] =
            ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
        let at = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(ms as f64));
        let today = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(now as f64));
        if at.get_time().is_nan() {
            return None;
        }
        let day = format!("{} {}", at.get_date(), MONTHS.get(at.get_month() as usize)?);
        Some(if at.get_full_year() == today.get_full_year() { day } else { format!("{day} {}", at.get_full_year()) })
    }
}
