//! Hiring stays in the main pane, with job cards beside the member's configuration.
use crate::State;
use rune::{El, col, row, text};
use theme::Tokens;
use ui::type_::sans;

pub fn page(s: &State, t: &'static Tokens, phone: bool) -> El {
    let e = s.crew_ui.editor.as_ref().expect("hire page");
    let mut cards = row().w_full().gap(12.0).flex_wrap();
    for (title, face, role) in model::crew::JOBS {
        cards = cards.child(
            col()
                .w(if phone { 148.0 } else { 200.0 })
                .gap(8.0)
                .px(8.0)
                .py(8.0)
                .radius(14.0)
                .border(
                    1.0,
                    if e.title.text == title {
                        t.colors.border
                    } else {
                        t.colors.background
                    },
                )
                .hover(t.colors.row_hover)
                .key(format!("crew-job-{title}"))
                .role("button")
                .label(title)
                .focusable(!e.saving)
                .child(s.crew_faces.view(
                    face,
                    model::crew_face::FaceState::Idle,
                    if phone { 128.0 } else { 184.0 },
                    ui::crew_face::Motion::Still,
                ))
                .child(
                    text(title)
                        .font(sans(16.0, 500.0, 24.0))
                        .color(t.colors.foreground),
                )
                .child(
                    text(role)
                        .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 20.0))
                        .color(t.colors.muted_foreground)
                        .wrap(),
                )
                .on_press(move |s: &mut State| s.crew_job(title)),
        );
    }
    let jobs = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(16.0)
        .px(if phone { 16.0 } else { 48.0 })
        .py(32.0)
        .child(
            text("Who do you need?")
                .font(sans(22.0, 500.0, 28.0))
                .color(t.colors.foreground),
        )
        .child(
            text("Pick a job. You can change anything after.")
                .font(sans(15.0, 400.0, 24.0))
                .color(t.colors.muted_foreground),
        )
        .child(cards);
    let (body, footer) = super::editor::form(s, t, phone);
    let details = col()
        .w(if phone { 354.0 } else { 400.0 })
        .max_w(if phone { 354.0 } else { 400.0 })
        .px(24.0)
        .py(20.0)
        .gap(16.0)
        .border_sides([0.0, 0.0, 0.0, 1.0], t.colors.border)
        .child(body)
        .child(footer);
    let content = if phone {
        col().child(jobs).child(details)
    } else {
        row().child(jobs).child(details)
    };
    col()
        .key("crew-hire-dialog")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(
            content
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                }),
        )
}

impl State {
    pub fn crew_job(&mut self, title: &str) {
        let Some((title, face, role)) = model::crew::JOBS.into_iter().find(|j| j.0 == title) else {
            return;
        };
        if let Some(e) = &mut self.crew_ui.editor {
            if e.saving || e.id.is_some() {
                return;
            }
            e.title = rune::TextEdit::new(if title == "Custom" { "" } else { title });
            e.role = rune::TextEdit::new(role);
            e.face = face;
        }
        log::info!("[crew] selected hire job");
    }
}
