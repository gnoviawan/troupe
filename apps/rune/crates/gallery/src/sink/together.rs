//! Together: one chat pane from the parts above, as the web compare page built it from React's
//! primitives. The changed-files rows have no component in the system, so they are plain markup
//! on role tokens; the composer is a product surface, so a Textarea and a Button stand in for it.

use rune::{El, col, row, text};
use theme::icons as i;
use ui::type_::{MONO_XS, TEXT_XS};
use ui::*;

use super::caption;
use crate::{Ctx, State};

const CHANGES: [(&str, u64, u64, bool); 3] = [
    ("src/server/health.ts", 24, 0, false),
    ("src/server/routes.ts", 3, 1, false),
    ("src/server/index.ts → main.ts", 0, 0, true),
];

pub fn section(c: &Ctx) -> El {
    let t = c.t;
    let k = &t.colors;
    let room = 560.0;
    let user = Message::new(MessageAlign::End).body(
        Bubble::new("Add a health check to the API server and log the port on startup.")
            .variant(BubbleVariant::Tinted)
            .align(BubbleAlign::End)
            .max_w(room)
            .build(t),
    );
    // Hole: no "changed files" component, so plain rows on role tokens.
    let files = col().w_full().radius(8.0).fill(k.card).border(1.0, k.border).children(CHANGES.iter().enumerate().map(|(n, &(path, added, removed, renamed))| {
        let mut r = row()
            .w_full()
            .h(32.0)
            .px(12.0)
            .gap(12.0)
            .items_center()
            .child(text(path).font(MONO_XS).color(k.foreground).grow(1.0).truncate());
        r = if renamed {
            r.child(text("Renamed").font(TEXT_XS).color(k.connection))
        } else {
            r.children(diff_stat_counts(t, added, removed, false, TEXT_XS))
        };
        if n + 1 < CHANGES.len() { r.border_sides([0.0, 0.0, 1.0, 0.0], k.border) } else { r }
    }));
    let agent = Message::new(MessageAlign::Start)
        .body(
            col()
                .w_full()
                .gap(8.0)
                .child(
                    Bubble::new("Added health.ts with GET /healthz returning 200 and the uptime in seconds. The server now logs “listening on :4000”.")
                        .variant(BubbleVariant::Ghost)
                        .build(t),
                )
                .child(files),
        )
        .footer(icon_action_group(t, true, vec![IconActionButton::new(&i::COPY, "Copy").size(IconActionSize::Sm).build(t)]));
    let timeline = col()
        .w_full()
        .gap(12.0)
        .child(Marker::new("Today").variant(MarkerVariant::Separator).build(t))
        .child(bubble_group(vec![user.build(t)]))
        .child(bubble_group(vec![agent.build(t)]))
        .child(Marker::new("Tests passed in 12.4s").icon(&i::CHECK).variant(MarkerVariant::Border).build(t));
    let composer = col()
        .w_full()
        .gap(8.0)
        .padding(12.0)
        .radius(16.0)
        .fill(k.card)
        .border(1.0, k.border)
        .child(Textarea::new(&c.s.sink_draft).placeholder("Ask anything… (/ for commands, @ for files)").rows(2).label("Message").build(t).on_edit(|s: &mut State| &mut s.sink_draft))
        .child(
            row()
                .w_full()
                .items_center()
                .child(IconActionButton::new(&i::PAPERCLIP, "Attach files").size(IconActionSize::Sm).build(t))
                .child(row().grow(1.0))
                .child(Button::new("Send").size(ButtonSize::Sm).build(t)),
        );
    col()
        .w_full()
        .gap(12.0)
        .child(
            col()
                .w_full()
                .max_w(760.0)
                .padding(20.0)
                .gap(16.0)
                .radius(12.0)
                .fill(k.background)
                .border(1.0, k.border)
                .child(timeline)
                .child(composer),
        )
        .child(caption(t, "Holes: the changed-files rows (plain markup) and the composer (a product surface; Textarea and Button stand in)."))
}
