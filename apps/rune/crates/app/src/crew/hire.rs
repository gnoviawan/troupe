//! Hiring stays in the main pane: job cards on the left, the member's setup on the right,
//! each under its own title bar ("Hire someone" | the job).
use crate::State;
use rune::{El, col, row, text};
use theme::Tokens;
use ui::type_::sans;

/// Side of a job card's face.
const ART: f32 = 128.0;

pub fn page(s: &State, t: &'static Tokens, phone: bool) -> El {
    let e = s.crew_ui.editor.as_ref().expect("hire page");
    let mut cards = row().w_full().gap(12.0).flex_wrap();
    for (title, face, role) in model::crew::JOBS {
        let picked = e.job == Some(title);
        cards = cards.child(
            col()
                .w(ART + 16.0)
                .gap(6.0)
                .px(8.0)
                .py(8.0)
                .radius(14.0)
                .border(
                    1.0,
                    if picked {
                        t.colors.border
                    } else {
                        t.colors.background
                    },
                )
                .fill(if picked {
                    t.colors.card
                } else {
                    t.colors.background
                })
                .hover(t.colors.row_hover)
                .key(format!("crew-job-{title}"))
                .role("button")
                .label(title)
                .checked(picked)
                .focusable(!e.saving)
                .child(s.crew_faces.view(
                    face,
                    model::crew_face::FaceState::Idle,
                    ART,
                    ui::crew_face::Motion::Still,
                ))
                .child(
                    text(title)
                        .font(sans(if phone { 16.0 } else { 14.0 }, 500.0, 20.0))
                        .color(t.colors.foreground),
                )
                .child(
                    text(role)
                        .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 18.0))
                        .color(t.colors.muted_foreground)
                        .wrap(),
                )
                .on_press(move |s: &mut State| s.crew_job(title)),
        );
    }
    let jobs = col()
        .w_full()
        .gap(16.0)
        .px(if phone { 16.0 } else { 48.0 })
        .py(32.0)
        .child(
            text("Who do you need?")
                .font(sans(22.0, 500.0, 28.0))
                .color(t.colors.foreground)
                .role("heading"),
        )
        .child(
            text("Pick a job. You can change anything after.")
                .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0))
                .color(t.colors.muted_foreground),
        )
        .child(cards);
    let (body, footer) = super::editor::form(s, t, phone);
    let details = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(24.0)
        .py(20.0)
        .gap(16.0)
        .child(body)
        .child(footer);
    let job = e.job.unwrap_or("New teammate");
    if phone {
        return col()
            .key("crew-hire-dialog")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(
                col()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .scroll(rune::ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(jobs)
                    .child(bar(t, job, "crew-hire-job-bar"))
                    .child(details.grow(0.0)),
            );
    }
    row()
        .key("crew-hire-dialog")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .child(bar(t, "Hire someone", "crew-hire-bar"))
                .child(jobs.grow(1.0).min_h(0.0).scroll(rune::ScrollSpec {
                    stick_bottom: false,
                })),
        )
        .child(
            col()
                .w(400.0)
                .h_full()
                .border_sides([0.0, 0.0, 0.0, 1.0], t.colors.border)
                .child(bar(t, job, "crew-hire-job-bar"))
                .child(details),
        )
}

fn bar(t: &Tokens, title: &str, key: &str) -> El {
    row()
        .key(key.to_owned())
        .w_full()
        .h(ui::shell::TOP_ROW)
        .px(16.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.colors.border)
        .child(
            text(title.to_owned())
                .font(sans(12.0, 500.0, 16.0))
                .color(t.colors.foreground)
                .single_line()
                .truncate(),
        )
        .child(rune::el().grow(1.0).h_full().window_drag())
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
            e.job = Some(title);
            e.title = rune::TextEdit::new(if title == "Custom" { "" } else { title });
            e.role = rune::TextEdit::new(role);
            e.face = face;
        }
        log::info!("[crew] selected hire job");
    }
}
