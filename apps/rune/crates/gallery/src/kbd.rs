//! The `kbd` scene (`design-system/src/previews/kbd.tsx`): the key chip for each platform from
//! one key list, both sizes and both surfaces, and in a menu row.

use rune::{El, col, row, text};
use ui::type_::sans;
use ui::*;

use crate::Ctx;
use crate::kit::{caption, labelled_center, pad};

const COMBOS: [&str; 6] = ["mod+k", "mod+shift+p", "alt+enter", "esc", "up+down", "/"];

pub fn kbd_scene(c: &Ctx) -> El {
    let t = c.t;
    let k = &t.colors;
    let menu_row = |label: &str, keys: &str, lit: bool| {
        let r = row()
            .w_full()
            .h(32.0)
            .px(8.0)
            .radius(8.0)
            .items_center()
            .child(text(label.to_owned()).font(sans(12.0, 400.0, 16.0)).color(k.foreground).grow(1.0))
            .child(Kbd::new(keys).mac(true).build(t));
        if lit { r.fill(k.foreground.alpha(0.06)) } else { r }
    };
    pad(
        16.0,
        vec![
            labelled_center(t, "macOS", COMBOS.iter().map(|keys| Kbd::new(*keys).mac(true).build(t)).collect()),
            labelled_center(t, "Windows", COMBOS.iter().map(|keys| Kbd::new(*keys).mac(false).build(t)).collect()),
            labelled_center(
                t,
                "md",
                vec![Kbd::new("mod+k").size(KbdSize::Md).mac(true).build(t), Kbd::new("mod+k").size(KbdSize::Md).mac(false).build(t)],
            ),
            labelled_center(
                t,
                "keycap",
                vec![
                    Kbd::new("mod+k").surface(KbdSurface::Keycap).mac(true).build(t),
                    Kbd::new("mod+k").surface(KbdSurface::Keycap).mac(false).build(t),
                ],
            ),
            labelled_center(
                t,
                "in a menu",
                vec![
                    col()
                        .w(240.0)
                        .padding(4.0)
                        .radius(12.0)
                        .border(1.0, k.border)
                        .fill(k.popover)
                        .child(menu_row("Search chats", "mod+k", true))
                        .child(menu_row("Command palette", "mod+shift+p", false)),
                ],
            ),
            caption(
                t,
                "One key list per shortcut: mod is \u{2318} on a Mac and Ctrl elsewhere, found from the platform when it is not set. Screen readers hear the keys spelled out.",
            ),
        ],
    )
}
