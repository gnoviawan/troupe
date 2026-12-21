//! Overlay findings: reach on touch, menu highlight and pick rules, and the smaller gaps.

use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::type_::{MONO_XS, TEXT_XS, sans};

use super::base::{hit, line, spec};
use super::{Call, Case, Severity};
use crate::Ctx;

fn handle(t: &Tokens) -> El {
    el().w(36.0).h(5.0).radius(3.0).fill(t.colors.muted_foreground.alpha(0.5))
}

fn sheet_top(t: &Tokens, hit_w: f32, hit_h: f32) -> El {
    col()
        .w(240.0)
        .padding(8.0)
        .items_center()
        .radius(14.0)
        .fill(t.colors.popover)
        .border(1.0, t.colors.border)
        .child(hit(t, &format!("Close {hit_w}×{hit_h}"), hit_w, hit_h, handle(t)))
        .child(text("Session settings").font(sans(15.0, 600.0, 20.0)).color(t.colors.foreground).pt(8.0))
}

fn handle_before(c: &Ctx) -> El {
    sheet_top(c.t, 36.0, 5.0)
}

fn handle_after(c: &Ctx) -> El {
    sheet_top(c.t, 68.0, 44.0)
}

fn rows(t: &Tokens, h: f32, size: f32, lit: f32) -> El {
    let k = &t.colors;
    let row_of = |label: &str, on: bool| {
        row()
            .w_full()
            .h(h)
            .px(8.0)
            .items_center()
            .radius(8.0)
            .fill(if on { k.foreground.alpha(lit) } else { rune::Color::TRANSPARENT })
            .child(text(label.to_owned()).font(sans(size, 400.0, size + 4.0)).color(k.foreground))
    };
    col().w(220.0).padding(4.0).radius(12.0).fill(k.popover).border(1.0, k.border).child(row_of("Rename", true)).child(row_of("Duplicate", false)).child(row_of("Delete chat", false))
}

fn menu_touch_before(c: &Ctx) -> El {
    col().gap(8.0).child(rows(c.t, 32.0, 12.0, 0.08)).child(text("32 px rows on every pointer.").font(TEXT_XS).color(c.t.colors.muted_foreground))
}

fn menu_touch_after(c: &Ctx) -> El {
    col().gap(8.0).child(rows(c.t, 44.0, 15.0, 0.06)).child(text("On touch: 44 px rows, 15 px text (as Select already does).").font(TEXT_XS).color(c.t.colors.muted_foreground))
}

fn close_x(t: &Tokens, side: f32) -> El {
    row().w(side).h(side).items_center().justify_center().radius(6.0).child(icon(&i::X, 16.0).color(t.colors.muted_foreground))
}

fn close_before(c: &Ctx) -> El {
    let t = c.t;
    line(vec![hit(t, "Dialog ✕ 32", 32.0, 32.0, close_x(t, 32.0)), hit(t, "Sheet, Modal ✕ 28", 28.0, 28.0, close_x(t, 28.0))])
}

fn close_after(c: &Ctx) -> El {
    let t = c.t;
    line(vec![hit(t, "44 on touch", 44.0, 44.0, close_x(t, 32.0)), hit(t, "44 on touch", 44.0, 44.0, close_x(t, 28.0))])
}

fn highlight_before(c: &Ctx) -> El {
    let t = c.t;
    line(vec![
        col().gap(6.0).child(rows(t, 32.0, 12.0, 0.08)).child(text("Menu highlight 8%").font(MONO_XS).color(t.colors.muted_foreground)),
        col().gap(6.0).child(rows(t, 32.0, 12.0, 0.06)).child(text("Select, Command 6%").font(MONO_XS).color(t.colors.muted_foreground)),
    ])
}

fn highlight_after(c: &Ctx) -> El {
    let t = c.t;
    line(vec![col().gap(6.0).child(rows(t, 32.0, 12.0, 0.06)).child(text("6% everywhere (menus.md)").font(MONO_XS).color(t.colors.muted_foreground))])
}

fn picked(t: &Tokens, tick: bool) -> El {
    let k = &t.colors;
    let row_of = |label: &str, on: bool| {
        let mut r = row().w_full().h(32.0).px(8.0).gap(8.0).items_center().radius(8.0);
        if tick {
            r = r.child(row().w(16.0).child(if on { icon(&i::CHECK, 14.0).color(k.foreground) } else { el() }));
        } else if on {
            r = r.fill(k.foreground.alpha(0.10));
        }
        r.child(text(label.to_owned()).font(TEXT_XS).color(k.foreground))
    };
    col().w(220.0).padding(4.0).radius(12.0).fill(k.popover).border(1.0, k.border).child(row_of("bash", false)).child(row_of("zsh", true)).child(row_of("fish", false))
}

fn picked_before(c: &Ctx) -> El {
    col().gap(8.0).child(picked(c.t, true)).child(text("Tick in a 32 px lane, role menuitemcheckbox.").font(TEXT_XS).color(c.t.colors.muted_foreground))
}

fn picked_after(c: &Ctx) -> El {
    col().gap(8.0).child(picked(c.t, false)).child(text("10% fill, no tick, role menuitemradio (MENU_PICKED_CLASS).").font(TEXT_XS).color(c.t.colors.muted_foreground))
}

fn day(t: &Tokens, n: u8, picked_fill: Option<rune::Color>, ink: rune::Color) -> El {
    let mut d = row().w(32.0).h(32.0).items_center().justify_center().radius(8.0);
    if let Some(f) = picked_fill {
        d = d.fill(f);
    }
    d.child(text(format!("{n}")).font(TEXT_XS).color(ink)).label(format!("December {n}, 2026")).hover(t.colors.foreground.alpha(0.06))
}

fn days_before(c: &Ctx) -> El {
    let t = c.t;
    let k = &t.colors;
    col()
        .gap(8.0)
        .child(row().gap(4.0).children((19..=23).map(|n| if n == 21 { day(t, n, Some(k.primary_fill), k.primary_foreground) } else { day(t, n, None, k.foreground) })))
        .child(text("Picked day solid primary; no hover, press or focus; labelled “21”.").font(TEXT_XS).color(k.muted_foreground).wrap())
}

fn days_after(c: &Ctx) -> El {
    let t = c.t;
    let k = &t.colors;
    col()
        .gap(8.0)
        .child(row().gap(4.0).children((19..=23).map(|n| if n == 21 { day(t, n, Some(k.foreground.alpha(0.10)), k.foreground) } else { day(t, n, None, k.foreground) })))
        .child(text("Picked 10% fill (or keep primary and record it), hover 6%, press 10%, ring, arrows by day and week, “December 21, 2026”.").font(TEXT_XS).color(k.muted_foreground).wrap())
}

fn scrim(t: &Tokens, alpha: f32) -> El {
    let k = &t.colors;
    let field = row().h(32.0).px(12.0).items_center().radius(8.0).fill(k.popover).border(1.0, k.border).child(text("Type a command").font(TEXT_XS).color(k.muted_foreground));
    let stage = col()
        .w(240.0)
        .h(120.0)
        .radius(8.0)
        .fill(k.background)
        .border(1.0, k.border)
        .clip_rounded(8.0)
        .child(text("Added GET /healthz returning 200 with the uptime in seconds.").font(TEXT_XS).color(k.foreground).wrap().padding(12.0))
        .child(row().w(240.0).h(120.0).absolute(0.0, 0.0).fill(k.overlay.alpha(alpha)).items_center().justify_center().child(field));
    col().gap(8.0).child(stage).child(text(format!("scrim overlay at {alpha}")).font(MONO_XS).color(k.muted_foreground))
}

fn scrim_before(c: &Ctx) -> El {
    scrim(c.t, 0.9)
}

fn scrim_after(c: &Ctx) -> El {
    scrim(c.t, 0.4)
}

fn rest_before(c: &Ctx) -> El {
    spec(
        c.t,
        &[
            ("Select listbox", "no max height or scroll without wrap_options"),
            ("Dialog, ConfirmDialog", "no max height; a tall one runs off the window"),
            ("MobileSheet Back", "not focusable; no press; hover sticks on touch"),
            ("MobileSheet body", "pb 12, no safe area"),
            ("Submenu trigger open", "6% while rows highlight 8%"),
            ("Modal, ConfirmDialog", "elevation-2xl (0 24 48 blur)"),
            ("Toast", "elevation-lg; React none (light), 0 4 12 (dark); inset 16 vs 20"),
            ("ConfirmDialog extra row", "mt 8 (React 16)"),
        ],
    )
}

fn rest_after(c: &Ctx) -> El {
    spec(
        c.t,
        &[
            ("Select listbox", "max 384, scroll, always"),
            ("Dialog, ConfirmDialog", "max window − 32, scroll by default"),
            ("MobileSheet Back", "focusable, press 10%, ring, hover on fine pointer only"),
            ("MobileSheet body", "pb max(12, safe area)"),
            ("Submenu trigger open", "same as the highlight (6%)"),
            ("Modal, ConfirmDialog", "elevation-lg in both clients"),
            ("Toast", "elevation-md and inset 16 in both clients"),
            ("ConfirmDialog extra row", "mt 16"),
        ],
    )
}

pub const CASES: &[Case] = &[
    Case {
        title: "Mobile sheet close handle is a 36×5 target",
        severity: Severity::Blocking,
        call: Call::Fix,
        source: "overlay/mobile_sheet.rs:181 (rune-only; React widens it to ~68×44)",
        problem: "The handle is the sheet's only Close control and can be hit only on its 36×5 pill; it has no focus ring and no press state.",
        fix: "Keep the pill; the press area is a 68×44 row that is focusable, shows the ring and fills 10% on press.",
        before: handle_before,
        after: handle_after,
    },
    Case {
        title: "Menu rows are 32 px on touch",
        severity: Severity::Blocking,
        call: Call::Fix,
        source: "overlay/menu.rs:162 (rune-only; React pointer-coarse:min-h-11)",
        problem: "Dropdown, context and field menus have no touch size; a phone gets 32 px rows and 12 px text.",
        fix: "Menu::touch(bool) as Select has: 44 px rows, 15 px text on a coarse pointer.",
        before: menu_touch_before,
        after: menu_touch_after,
    },
    Case {
        title: "Close ✕ stays 28–32 px on touch",
        severity: Severity::Should,
        call: Call::Fix,
        source: "overlay/dialog.rs:142, sheet.rs:118, modal.rs:74 (both clients: React's sheet ✕ is 16 px)",
        problem: "Every overlay ✕ keeps its desktop size on a phone.",
        fix: "44×44 on touch with the 16 px glyph; sheet.tsx gets pointer-coarse:size-11.",
        before: close_before,
        after: close_after,
    },
    Case {
        title: "Menu highlight 8%, pickers 6%",
        severity: Severity::Should,
        call: Call::Fix,
        source: "overlay/menu.rs:20, :225; select.rs:210; command.rs:149",
        problem: "Rune menus highlight at 8% while its selects and the palette use 6%, the project rule and React's value.",
        fix: "6% everywhere, including the open submenu trigger.",
        before: highlight_before,
        after: highlight_after,
    },
    Case {
        title: "Picked rows show a tick",
        severity: Severity::Should,
        call: Call::Fix,
        source: "overlay/menu.rs:173, select.rs:171; React dropdown-menu.tsx:131-139, select.tsx",
        problem: "A pick-one row is drawn as a checked item with a tick. menus.md says the picked row is a 10% fill with no tick.",
        fix: "MenuItem::picked: menuitemradio, 10% fill under hover, no lane; the same in Select and React's DropdownMenuRadioItem and SelectItem.",
        before: picked_before,
        after: picked_after,
    },
    Case {
        title: "Date picker days have no states",
        severity: Severity::Should,
        call: Call::Yours,
        source: "overlay/datetime.rs:326 (rune-only)",
        problem: "Day cells, steppers and words show no hover, press or focus and have no arrow-key grid; the picked day is solid primary; each day is labelled only by its number.",
        fix: "States and a focus grid; a full date label; picked as a 10% fill, or keep primary and record the exception.",
        before: days_before,
        after: days_after,
    },
    Case {
        title: "Command palette scrim is 90%",
        severity: Severity::Nit,
        call: Call::Yours,
        source: "overlay/command.rs:201; React CommandDialog inherits Dialog's /90",
        problem: "overlays.md says the command palette and shortcut overlay use /40, so the work stays visible behind them.",
        fix: "overlay at 0.4 in Rune; bg-overlay/40 on React's CommandDialog.",
        before: scrim_before,
        after: scrim_after,
    },
    Case {
        title: "Heights, safe areas, shadows and spacing",
        severity: Severity::Should,
        call: Call::Fix,
        source: "overlay/select.rs:190, dialog.rs:121, :260, :312, mobile_sheet.rs:195, :239, menu.rs:225, toast.rs:422",
        problem: "A long select or dialog runs off the window, the sheet's Back and body miss touch states and the home indicator, and a few values differ from React.",
        fix: "Each row on the right.",
        before: rest_before,
        after: rest_after,
    },
];
