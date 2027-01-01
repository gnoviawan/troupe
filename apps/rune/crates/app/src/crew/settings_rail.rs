//! The rail while Crew Settings is open: Back to Crew or to Code, Crew's own pages, and under a line the
//! pages of the app's Settings window that a crew needs too. Those leave the page, and say so.

use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use ui::paint::shadows;
use ui::shell::{COLLAPSED_RAIL, TOP_ROW};
use ui::type_::sans;

use super::apps::SettingsPage;
use crate::State;

/// Crew's own pages.
const OWN: [(&str, &str, SettingsPage); 5] = [
    ("ShieldCheck", "Approvals", SettingsPage::Approvals),
    ("Compass", "Initiative", SettingsPage::Initiative),
    ("Folder", "Projects", SettingsPage::Projects),
    ("Plug", "Apps", SettingsPage::Apps),
    ("Smartphone", "Your phone", SettingsPage::Phone),
];

/// Pages of the app's Settings window. Notifications are on General.
const ALL_OF_TROUPE: [(&str, &str, &str); 3] = [
    ("SlidersHorizontal", "General", "preferences"),
    ("KeyRound", "Accounts", crate::settings_accounts::PAGE),
    ("MonitorSmartphone", "Remote access", crate::settings_remote_access::PAGE),
];

/// The bar over each of Crew's own pages on a wide window. The page under it has its own name.
pub(super) fn top_bar(t: &'static Tokens) -> El {
    super::today::top_bar(t, "Crew settings")
}

fn row_key(label: &str) -> String {
    format!("crew-settings-nav-{}", label.to_lowercase().replace(' ', "-"))
}

/// `head` is what a phone's list has over it; without it the top keeps room for the window's own
/// buttons (`lights`).
pub(super) fn body(s: &State, t: &'static Tokens, collapsed: bool, lights: f32, head: Option<El>) -> El {
    let phone = head.is_some();
    let top = head.unwrap_or_else(|| {
        el().w_full().h(if lights > 0.0 { TOP_ROW } else { 12.0 }).window_drag()
    });
    let back = if s.page_from_code().is_some() { "Back to Code" } else { "Back to Crew" };
    let mut nav = col()
        .key("crew-settings-nav")
        .w_full()
        .px(if collapsed { 0.0 } else { 8.0 })
        .gap(1.0);
    // On a phone the list is a page: its header goes back, and a row opens the next page.
    if !phone {
        nav = nav
            .child(
                nav_row(t, "ArrowLeft", back, collapsed, phone, false)
                    .key("crew-settings-back")
                    .on_press(|s: &mut State| s.leave_crew_settings()),
            )
            .child(el().h(10.0));
    }
    for (glyph, label, page) in OWN {
        // Nothing leads to a page for something this computer does not offer.
        let offered = match page {
            SettingsPage::Phone => s.crew_phone_offered(),
            SettingsPage::Projects => s.crew.takes.projects.taken,
            _ => true,
        };
        if !offered {
            continue;
        }
        let active = !phone && page == s.crew_apps.page;
        let r = nav_row(t, glyph, label, collapsed, phone, active).key(row_key(label));
        nav = nav.child(r.on_press(move |s: &mut State| match page {
            SettingsPage::Approvals => s.open_crew_approvals(),
            SettingsPage::Initiative => s.open_crew_initiative(),
            SettingsPage::Projects => s.open_crew_projects(),
            SettingsPage::Apps => s.open_crew_apps(None),
            SettingsPage::Phone => s.open_crew_phone(),
        }));
    }
    let c = &t.colors;
    nav = nav.child(el().key("rule").mt(10.0).h(0.5).w_full().fill(c.border).a11y_hidden());
    if collapsed {
        nav = nav.child(el().h(10.0));
    } else {
        let words = text("All of Troupe").font(sans(if phone { 15.0 } else { 12.0 }, 500.0, 16.0)).color(c.muted_foreground);
        nav = nav.child(row().key("crew-settings-all").px(12.0).pt(12.0).pb(4.0).child(words.role("heading")));
    }
    for (glyph, label, page) in ALL_OF_TROUPE {
        let mut r = nav_row(t, glyph, label, collapsed, phone, false).label(format!("{label}, opens Troupe's settings"));
        if !collapsed {
            let leaves = icon(&theme::icons::EXTERNAL_LINK, 12.0).color(c.muted_foreground).a11y_hidden();
            r = r.child(el().grow(1.0)).child(leaves);
        }
        nav = nav.child(r.key(row_key(label)).on_press(move |s: &mut State| s.open_settings(Some(page))));
    }
    col()
        .w_full()
        .h_full()
        .child(top)
        .child(super::rail::rail_bar(nav))
}

fn nav_row(t: &Tokens, glyph: &str, label: &str, collapsed: bool, phone: bool, active: bool) -> El {
    let c = &t.colors;
    let ink = if active { c.foreground } else { c.secondary_foreground };
    let h = if phone { 44.0 } else { 28.0 };
    let mut r = row()
        .role("button")
        .label(label.to_owned())
        .h(h)
        .items_center()
        .radius(8.0)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(icon(super::rail::glyph(glyph), 14.0).color(ink).a11y_hidden());
    r = if collapsed {
        r.w(h).ml((COLLAPSED_RAIL - h) / 2.0).center()
    } else {
        r.w_full().px(12.0).gap(8.0).child(
            text(label.to_owned())
                .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, if phone { 20.0 } else { 16.0 }))
                .color(ink)
                .single_line()
                .truncate()
                .min_w(0.0),
        )
    };
    if collapsed {
        r = r.help(label.to_owned());
    }
    if active {
        r = shadows(r.fill(c.keycap_fill), &t.shadows.keycap_shadow);
    } else {
        r = r.hover(c.row_hover).press(c.row_hover);
    }
    r.focusable(true)
}
