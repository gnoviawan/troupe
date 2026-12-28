//! Foundation findings: type, elevation, focus rings and radii.

use rune::{Color, El, Shadow, col, row, text};
use theme::Tokens;
use ui::paint::shadows;
use ui::type_::{MONO_XS, TEXT_XS, sans};

use super::{Call, Case, Severity};
use crate::Ctx;

fn sh(x: f32, y: f32, blur: f32, spread: f32, rgba: u32) -> Shadow {
    Shadow { x, y, blur, spread, color: Color::srgba(rgba), inset: false }
}

fn tile(t: &Tokens, label: &str, list: &[Shadow]) -> El {
    col()
        .gap(8.0)
        .child(shadows(col().w(112.0).h(64.0).radius(8.0).fill(t.colors.popover), list))
        .child(text(label.to_owned()).font(MONO_XS).color(t.colors.muted_foreground))
}

fn tiles(children: Vec<El>) -> El {
    row().flex_wrap().gap(24.0).padding(8.0).children(children)
}

/* ---------------------------------------------------------------- type */

const WEEK: &str = "Su  Mo  Tu  We  Th  Fr  Sa";

fn type_before(c: &Ctx) -> El {
    let k = &c.t.colors;
    col()
        .gap(6.0)
        .child(text(WEEK).font(sans(11.0, 500.0, 16.0)).color(k.muted_foreground))
        .child(text("DateTimeField weekdays · sans(11, 500, 16)").font(MONO_XS).color(k.muted_foreground))
        .child(text("base/: 17 inline sans(..) calls, 2 named. overlay/: 30 inline, 0 named; sizes 11, 12, 13, 14, 15, 16, 18.").font(TEXT_XS).color(k.muted_foreground).wrap())
}

fn type_after(c: &Ctx) -> El {
    let k = &c.t.colors;
    let named = [
        ("TEXT_XS_MEDIUM", sans(12.0, 500.0, 16.0), "Rename · Duplicate"),
        ("LABEL_SECTION", sans(12.0, 500.0, 16.8), "Projects"),
        ("TEXT_SM_MEDIUM", sans(14.0, 500.0, 20.0), "Run task"),
        ("TITLE", sans(16.0, 600.0, 24.0), "Rename session"),
        ("TITLE_LG", sans(18.0, 600.0, 28.0), "Keyboard shortcuts"),
    ];
    col()
        .gap(10.0)
        .child(text(WEEK).font(sans(12.0, 500.0, 16.0)).color(k.muted_foreground))
        .children(named.map(|(name, style, sample)| {
            row().gap(12.0).items_center().child(text(name).font(MONO_XS).color(k.muted_foreground).w(132.0)).child(text(sample).font(style).color(k.foreground))
        }))
}

/* ------------------------------------------------------------ elevation */

/// Dark menu, panel and pill shadows are a black drop with no edge; xs and 2xs are 5% black.
fn edge_before(c: &Ctx) -> El {
    let t = c.t;
    let s = &t.shadows;
    tiles(vec![
        tile(t, "elevation-menu", &s.elevation_menu),
        tile(t, "elevation-panel", &s.elevation_panel),
        tile(t, "elevation-pill", &s.elevation_pill),
        tile(t, "elevation-xs", &s.elevation_xs),
    ])
}

fn edge_after(c: &Ctx) -> El {
    let t = c.t;
    if !t.dark {
        return edge_before(c);
    }
    let ring = sh(0.0, 0.0, 0.0, 1.0, 0xffffff17);
    tiles(vec![
        tile(t, "menu: ring + 0 8 20", &[ring, sh(0.0, 8.0, 20.0, 0.0, 0x00000099)]),
        tile(t, "panel: ring + 0 8 20", &[ring, sh(0.0, 8.0, 20.0, 0.0, 0x00000080)]),
        tile(t, "pill: ring + 0 4 12", &[ring, sh(0.0, 4.0, 12.0, 0.0, 0x00000066)]),
        tile(t, "xs: ring + 0 1 2", &[sh(0.0, 0.0, 0.0, 1.0, 0xffffff0f), sh(0.0, 1.0, 2.0, 0.0, 0x00000080)]),
    ])
}

/// Big soft blurs: dark 2xl 0 24 48, light xl/2xl/menu/panel 0 8 40.
fn blur_before(c: &Ctx) -> El {
    let t = c.t;
    let s = &t.shadows;
    tiles(vec![tile(t, "elevation-xl", &s.elevation_xl), tile(t, "elevation-2xl", &s.elevation_2xl), tile(t, "elevation-menu", &s.elevation_menu)])
}

fn blur_after(c: &Ctx) -> El {
    let t = c.t;
    let (ring, drop_xl, drop_2xl, drop_menu) = if t.dark {
        (sh(0.0, 0.0, 0.0, 1.0, 0xffffff1f), sh(0.0, 12.0, 24.0, 0.0, 0x000000a6), sh(0.0, 12.0, 24.0, 0.0, 0x000000b3), sh(0.0, 8.0, 20.0, 0.0, 0x00000099))
    } else {
        (sh(0.0, 0.0, 0.0, 0.5, 0x1717170f), sh(0.0, 6.0, 16.0, 0.0, 0x1717171a), sh(0.0, 6.0, 16.0, 0.0, 0x1717171f), sh(0.0, 4.0, 12.0, 0.0, 0x1717171a))
    };
    tiles(vec![
        tile(t, "xl: capped", &[ring, drop_xl]),
        tile(t, "2xl: capped", &[ring, drop_2xl]),
        tile(t, "menu: capped", &[ring, drop_menu]),
    ])
}

/// Light `rail-hover-panel-shadow` was copied from dark: 60% and 50% black.
fn rail_before(c: &Ctx) -> El {
    let t = c.t;
    tiles(vec![tile(t, "rail-hover-panel-shadow", &t.shadows.rail_hover_panel_shadow)])
}

fn rail_after(c: &Ctx) -> El {
    let t = c.t;
    if t.dark {
        return rail_before(c);
    }
    tiles(vec![tile(
        t,
        "0.5 ring · 0 1 2 · 0 4 8 -4",
        &[sh(0.0, 0.0, 0.0, 0.5, 0x1717170f), sh(0.0, 1.0, 2.0, 0.0, 0x1717171a), sh(0.0, 4.0, 8.0, -4.0, 0x1717170f)],
    )])
}

/* ----------------------------------------------------------- focus ring */

fn ringed(t: &Tokens, label: &str, ring: &[Shadow]) -> El {
    col()
        .gap(8.0)
        .items_center()
        .child(shadows(row().h(32.0).px(12.0).items_center().radius(8.0).fill(t.colors.control_fill).child(text(label.to_owned()).font(TEXT_XS).color(t.colors.foreground)), ring))
}

fn focus_before(c: &Ctx) -> El {
    let t = c.t;
    let (ring, page) = (t.colors.focus_ring, t.colors.background);
    let solid = |spread: f32, color: Color| Shadow { x: 0.0, y: 0.0, blur: 0.0, spread, color, inset: false };
    tiles(vec![
        ringed(t, "Switch · 2 px, offset 0", &[solid(2.0, ring)]),
        ringed(t, "Toggle, Button · 2 px, offset 2", &[solid(4.0, ring), solid(2.0, page)]),
        ringed(t, "Resizable · 1 px, offset 1", &[solid(2.0, ring), solid(1.0, page)]),
    ])
}

fn focus_after(c: &Ctx) -> El {
    let t = c.t;
    let solid = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 2.0, color: t.colors.focus_ring, inset: false };
    tiles(vec![ringed(t, "Switch", &[solid]), ringed(t, "Toggle, Button", &[solid]), ringed(t, "Resizable", &[solid])])
}

/* -------------------------------------------------------------- radius */

fn surface(t: &Tokens, label: &str, radius: f32) -> El {
    col()
        .gap(8.0)
        .child(shadows(col().w(120.0).h(72.0).radius(radius).fill(t.colors.popover).border(1.0, t.colors.border), &t.shadows.elevation_md))
        .child(text(label.to_owned()).font(MONO_XS).color(t.colors.muted_foreground))
}

fn radius_before(c: &Ctx) -> El {
    let t = c.t;
    tiles(vec![
        surface(t, "Popover, HoverCard · 6", 6.0),
        surface(t, "Tooltip, DateTime · 8", 8.0),
        surface(t, "V2 panel · 10", 10.0),
        surface(t, "Menu, Select · 12", 12.0),
    ])
}

fn radius_after(c: &Ctx) -> El {
    let t = c.t;
    tiles(vec![surface(t, "Popover, HoverCard, DateTime, Menu, Select · 12", 12.0), surface(t, "Tooltip · 8 (a pill-sized label)", 8.0)])
}

pub const CASES: &[Case] = &[
    Case {
        title: "Text below the 12 px floor, and sizes typed in place",
        severity: Severity::Blocking,
        call: Call::Fix,
        source: "ui/src/overlay/datetime.rs:281 (rune-only); ui/src/type_.rs:29-32",
        problem: "The DateTimeField weekday row is 11 px. Beyond it, 47 call sites write sizes inline, and overlays mix 13, 15 and 18 with no named style, so the ramp can't be changed in one place.",
        fix: "Weekdays at 12/500/16. Add named styles (TEXT_XS_MEDIUM, LABEL_SECTION, TEXT_SM_MEDIUM, TITLE, TITLE_LG), move call sites onto them, and fold 13 and 15 into the ramp.",
        before: type_before,
        after: type_after,
    },
    Case {
        title: "Dark floating surfaces lean on a shadow alone",
        severity: Severity::Should,
        call: Call::Fix,
        source: "theme termul.json: elevation-menu, -panel, -pill, -xs, -2xs (both clients)",
        problem: "Menu, panel and pill shadows are a black drop with no edge, and xs is 5% black: on the dark page a drop barely shows, so the floating edge disappears. Switch to Light to compare: light is unchanged.",
        fix: "Dark only: a 1 px light ring (#ffffff17, #ffffff0f on xs) before each drop, and shorter drops (menu and panel 0 8 20, pill 0 4 12).",
        before: edge_before,
        after: edge_after,
    },
    Case {
        title: "Big soft shadow blurs",
        severity: Severity::Should,
        call: Call::Yours,
        source: "theme: dark elevation-2xl 0 24 48; light elevation-xl, -2xl, -menu, -panel 0 8 40 (both clients)",
        problem: "A 40–48 px blur reads as a glow under modals and menus rather than a crisp lift.",
        fix: "Ring plus a short drop: dark 0 12 24, light 0 6 16 (menus 0 4 12). Dialogs, sheets and the palette lose some float.",
        before: blur_before,
        after: blur_after,
    },
    Case {
        title: "Light rail hover panel uses the dark shadow",
        severity: Severity::Should,
        call: Call::Fix,
        source: "theme termul-light.json: rail-hover-panel-shadow (both clients)",
        problem: "60% and 50% black on a light surface, about 8× heavier than every other light shadow. Visible in Light only.",
        fix: "Light: 0.5 px ring 6%, 0 1 2 at 10%, 0 4 8 −4 at 6%.",
        before: rail_before,
        after: rail_after,
    },
    Case {
        title: "Three focus ring looks",
        severity: Severity::Should,
        call: Call::Fix,
        source: "base/toggle.rs:110, button.rs:328 (offset 2); resizable.rs (1 px); switch.rs:108, icon_action_button.rs:76 (2 px, 0)",
        problem: "Controls draw the ring at 2 px with no offset, 2 px offset 2, or 1 px offset 1, so focus looks different from one control to the next.",
        fix: "One ring everywhere, as FOCUS_RING_CLASS: 2 px, no offset, focus-ring ink. Fields keep their 1 px hairline.",
        before: focus_before,
        after: focus_after,
    },
    Case {
        title: "Floating surfaces use four radii",
        severity: Severity::Nit,
        call: Call::Yours,
        source: "overlay/floating.rs:153 (6), datetime (8), V2 panel (10), menu.rs and select.rs (12); React the same",
        problem: "Popovers, hover cards, the date panel, menus and selects float the same way but round 6, 8, 10 and 12.",
        fix: "12 with 4 px padding (the menu shell) for every floating panel; the tooltip keeps 8 as a label.",
        before: radius_before,
        after: radius_after,
    },
];
