//! The rail while Crew Settings is open: Back to Crew, then the settings pages. Approvals,
//! Initiative and Apps are Crew's own; the pages the app already has open there; the rest are not built yet.

use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use ui::paint::shadows;
use ui::shell::{COLLAPSED_RAIL, TOP_ROW};
use ui::type_::sans;

use super::apps::SettingsPage;
use crate::State;

#[derive(Clone, Copy)]
enum Goes {
    /// A page Crew draws itself.
    Crew(SettingsPage),
    /// A page of the app's Settings window.
    App(&'static str),
    Soon,
}

const ROWS: [(&str, &str, Goes); 8] = [
    ("SlidersHorizontal", "General", Goes::App("preferences")),
    ("Users", "Crew mode", Goes::Soon),
    ("ShieldCheck", "Approvals", Goes::Crew(SettingsPage::Approvals)),
    ("Compass", "Initiative", Goes::Crew(SettingsPage::Initiative)),
    ("KeyRound", "Accounts", Goes::App(crate::settings_accounts::PAGE)),
    ("Plug", "Apps", Goes::Crew(SettingsPage::Apps)),
    ("MonitorSmartphone", "Remote access", Goes::App(crate::settings_remote_access::PAGE)),
    // The app keeps its notification switches on Preferences.
    ("Bell", "Notifications", Goes::App("preferences")),
];

/// `head` is what a phone's list has over it; without it the top keeps room for the window's own
/// buttons (`lights`).
pub(super) fn body(s: &State, t: &'static Tokens, collapsed: bool, lights: f32, head: Option<El>) -> El {
    let phone = head.is_some();
    let top = head.unwrap_or_else(|| {
        el().w_full().h(if lights > 0.0 { TOP_ROW } else { 12.0 }).window_drag()
    });
    let mut nav = col()
        .key("crew-settings-nav")
        .w_full()
        .px(if collapsed { 0.0 } else { 8.0 })
        .gap(1.0);
    // On a phone the list is a page: its header goes back, and a row opens the next page.
    if !phone {
        nav = nav
            .child(
                nav_row(t, "ArrowLeft", "Back to Crew", collapsed, phone, false, true)
                    .key("crew-settings-back")
                    .on_press(|s: &mut State| s.leave_crew_settings()),
            )
            .child(el().h(10.0));
    }
    for (glyph, label, goes) in ROWS {
        let active = !phone && matches!(goes, Goes::Crew(page) if page == s.crew_apps.page);
        let r = nav_row(t, glyph, label, collapsed, phone, active, !matches!(goes, Goes::Soon))
            .key(format!("crew-settings-nav-{}", label.to_lowercase().replace(' ', "-")));
        nav = nav.child(match goes {
            Goes::Crew(SettingsPage::Approvals) => r.on_press(|s: &mut State| s.open_crew_approvals()),
            Goes::Crew(SettingsPage::Apps) => r.on_press(|s: &mut State| s.open_crew_apps(None)),
            Goes::Crew(SettingsPage::Initiative) => r.on_press(|s: &mut State| s.open_crew_initiative()),
            Goes::App(page) => r.on_press(move |s: &mut State| s.open_settings(Some(page))),
            Goes::Soon => r.help(format!("{label} is coming soon")),
        });
    }
    col()
        .w_full()
        .h_full()
        .child(top)
        .child(super::rail::rail_bar(nav, t, collapsed))
}

fn nav_row(t: &Tokens, glyph: &str, label: &str, collapsed: bool, phone: bool, active: bool, enabled: bool) -> El {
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
    if !enabled {
        return r.disabled(true).opacity(0.4);
    }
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
