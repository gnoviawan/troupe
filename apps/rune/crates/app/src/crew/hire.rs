//! Hiring stays in the main pane: job cards on the left, the member's setup on the right,
//! each under its own title bar ("Hire someone" | the job).
use super::code_hire::Start;
use crate::State;
use model::settings::mcp::{self as rules, Tone};
use rune::{El, col, el, row, text};
use serde_json::Value;
use theme::Tokens;
use ui::ThinBar as _;
use ui::settings::{StatusTone, card, letter_tile, status_word};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Switch};

/// Width of the setup column beside the jobs.
const SETUP: f32 = 400.0;
const PAD: f32 = 48.0;
const GAP: f32 = 8.0;
const COLUMNS: usize = 3;
/// Side of a job card's face where the cards are a list.
const LIST_FACE: f32 = 64.0;
/// Past this the faces stop growing with the window.
const MAX_GRID: f32 = 760.0;

/// What a job card says under its title. Picking the card fills in the full role.
fn job_line(title: &str) -> &'static str {
    match title {
        "Writer" => "Captions, product pages, the newsletter",
        "Scheduler" => "Bookings, reminders, your calendar",
        "Orders" => "Orders, stock and couriers",
        "Website" => "Keeps the shop site up to date",
        "Designer" => "Promo images and menu boards",
        "Researcher" => "Prices, suppliers, competitors",
        _ => "Describe the job yourself",
    }
}

pub fn page(s: &State, t: &'static Tokens, phone: bool) -> El {
    let e = s.crew_ui.editor.as_ref().expect("hire page");
    let room = (s.crew_ui.pane_width.get() - SETUP - 2.0 * PAD).min(MAX_GRID);
    let cell = (room - GAP * (COLUMNS - 1) as f32) / COLUMNS as f32;
    // Too narrow for three faces side by side, the jobs are a list as on a phone.
    let list = phone || cell < 96.0;
    let mut cards = col().w_full().gap(GAP);
    if list {
        for job in model::crew::JOBS {
            cards = cards.child(job_card(s, t, e, job, None, phone));
        }
    } else {
        cards = cards.max_w(MAX_GRID);
        for (n, line) in model::crew::JOBS.chunks(COLUMNS).enumerate() {
            let mut jobs = row().key(format!("crew-jobs-{n}")).w_full().gap(GAP).items_stretch();
            for job in line {
                jobs = jobs.child(job_card(s, t, e, *job, Some(cell), phone).grow(1.0).flex_basis(0.0).min_w(0.0));
            }
            for _ in line.len()..COLUMNS {
                jobs = jobs.child(el().grow(1.0).flex_basis(0.0));
            }
            cards = cards.child(jobs);
        }
    }
    let jobs = col()
        .w_full()
        .gap(22.0)
        .px(if phone { 16.0 } else { PAD })
        .py(if phone { 24.0 } else { 36.0 })
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(
                    text("Who do you need?")
                        .font(sans(22.0, 500.0, 28.0))
                        .color(t.colors.foreground)
                        .role("heading"),
                )
                .child(
                    text("Pick a job. You can change anything after.")
                        .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 20.0))
                        .color(t.colors.muted_foreground)
                        .wrap(),
                ),
        )
        .child(super::code_hire::start_switch(s, t, phone))
        .child(if e.start == Start::Profile { super::code_hire::profile_list(s, t, phone) } else { cards });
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
    let job = e.job.or(e.profile.as_ref().map(|p| p.id.as_str())).unwrap_or("New teammate");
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
                    .child(details.grow(0.0))
                    .thin_bar(t),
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
                .child(jobs.grow(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }).thin_bar(t)),
        )
        .child(
            col()
                .w(SETUP)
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
        .child(el().grow(1.0).h_full().window_drag())
}

/// One job. `cell` is its width in the grid; without one the card is a row of a list.
fn job_card(
    s: &State,
    t: &'static Tokens,
    e: &super::members::Editor,
    (title, face, _): (&'static str, model::crew_face::Face, &'static str),
    cell: Option<f32>,
    phone: bool,
) -> El {
    let picked = e.job == Some(title);
    let ink = t.colors.foreground;
    let side = cell.map_or(LIST_FACE, |cell| (cell - 2.0 * GAP).floor());
    let art = s.crew_faces.view(face, model::crew_face::FaceState::Idle, side, ui::crew_face::Motion::Still);
    let words = col()
        .min_w(0.0)
        .gap(if cell.is_some() { 6.0 } else { 2.0 })
        .px(4.0)
        .child(
            text(title)
                .font(sans(if phone { 15.0 } else { 14.0 }, 500.0, 20.0))
                .color(ink),
        )
        .child(
            text(job_line(title))
                .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, if phone { 20.0 } else { 16.0 }))
                .color(t.colors.muted_foreground)
                .wrap(),
        );
    let card = if cell.is_some() {
        col().gap(GAP).pb(12.0).child(art).child(words.w_full())
    } else {
        row().w_full().gap(12.0).pb(GAP).items_center().child(art).child(words.grow(1.0))
    };
    card.px(GAP)
        .pt(GAP)
        .radius(12.0)
        .border(1.0, ink.alpha(if picked { 0.12 } else { 0.0 }))
        .fill(ink.alpha(if picked { 0.03 } else { 0.0 }))
        .hover(t.colors.row_hover)
        .key(format!("crew-job-{title}"))
        .role("button")
        .label(title)
        .checked(picked)
        .focusable(!e.saving)
        .on_press(move |s: &mut State| s.crew_job(title))
}

/// A row of a card in the hire form.
pub(super) fn line(key: &str, phone: bool) -> El {
    row()
        .key(key.to_owned())
        .w_full()
        .min_h(if phone { 52.0 } else { 40.0 })
        .px(14.0)
        .py(6.0)
        .gap(10.0)
        .items_center()
}

/// What such a card says when it has nothing to list.
pub(super) fn quiet(t: &Tokens, words: &str, phone: bool) -> El {
    text(words.to_owned())
        .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 18.0))
        .color(t.colors.muted_foreground)
        .wrap()
        .grow(1.0)
        .min_w(0.0)
}

pub(super) fn line_button(t: &Tokens, label: &str, key: &str, phone: bool) -> El {
    Button::new(label)
        .variant(ButtonVariant::Secondary)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
        .build(t)
        .key(key.to_owned())
}

/// The apps a new teammate starts with: every app on this host, each off until picked.
pub(super) fn apps(s: &State, t: &'static Tokens, phone: bool, locked: bool) -> El {
    let acp = &s.session.chat.acp;
    let quiet = |words: &'static str| quiet(t, words, phone);
    let line = |key: &str| line(key, phone);
    let button = |label: &str, key: &str| line_button(t, label, key, phone);
    let rows = if !acp.mcp_servers_loaded {
        // The read is asked for as the page opens, so none under way means it failed.
        vec![if acp.mcp_read_pending {
            line("crew-hire-apps-loading").child(quiet("Loading the apps…"))
        } else {
            line("crew-hire-apps-error").child(quiet("Could not load the apps.")).child(
                button("Try again", "crew-hire-apps-retry")
                    .on_press(|s: &mut State| s.retry_about_abilities()),
            )
        }]
    } else if acp.mcp_servers.is_empty() {
        vec![
            line("crew-hire-apps-empty").child(quiet("No apps added yet.")).child(
                button("Browse apps", "crew-hire-browse-apps")
                    .on_press(|s: &mut State| s.open_settings(Some(crate::settings_mcp::PAGE))),
            ),
        ]
    } else {
        acp.mcp_servers.iter().map(|server| app_row(s, t, server, line, phone, locked)).collect()
    };
    card(t, "crew-hire-apps", rows)
}

fn app_row(
    s: &State,
    t: &'static Tokens,
    server: &rules::Object,
    line: impl Fn(&str) -> El,
    phone: bool,
    locked: bool,
) -> El {
    let acp = &s.session.chat.acp;
    let id = crate::settings_mcp::id_of(server).to_owned();
    let name = crate::settings_mcp::name_of(server).to_owned();
    let on = s.crew_ui.editor.as_ref().is_some_and(|e| e.apps.contains(&id));
    let enabled = crate::settings_mcp::enabled(server);
    let probe = acp.mcp_probe_status.get(&id).and_then(Value::as_str);
    let checking = s.mcp_flag(&acp.mcp_probing, &id);
    let state = if enabled && probe == Some("authRequired") {
        let connecting = s.mcp_flag(&acp.mcp_oauth_connecting, &id);
        let target = id.clone();
        Some(
            Button::new(if connecting { "Connecting…" } else { "Sign in" })
                .variant(ButtonVariant::Secondary)
                .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
                .disabled(connecting)
                .build(t)
                .label(format!("Sign in to {name}"))
                .key(format!("crew-hire-app-{id}-sign-in"))
                .on_press(move |s: &mut State| s.connect_mcp(&target)),
        )
    } else if enabled && !checking && probe.is_none() {
        // This page never probes, and "Not checked" is nothing a person hiring can act on.
        None
    } else {
        let status = rules::status(enabled, checking, probe);
        let tone = match status.tone {
            Tone::Success => StatusTone::Success,
            Tone::Warning => StatusTone::Warning,
            Tone::Danger => StatusTone::Danger,
            Tone::Muted => StatusTone::Muted,
        };
        Some(if phone {
            text(status.label)
                .key("status")
                .role("status")
                .font(sans(15.0, 400.0, 20.0))
                .color(t.colors.muted_foreground)
        } else {
            status_word(t, "status", tone, status.label, status.pending)
        })
    };
    let toggle = id.clone();
    line(&format!("crew-hire-app-{id}"))
        .child(letter_tile(t, &name, if phone { 24.0 } else { 18.0 }))
        .child(
            text(name.clone())
                .font(sans(if phone { 15.0 } else { 12.0 }, 500.0, 20.0))
                .color(if enabled { t.colors.foreground } else { t.colors.muted_foreground })
                .single_line()
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .children(state)
        .child(
            Switch::new(on)
                .label(format!("Use {name}"))
                .disabled(locked)
                .build(t)
                .key(format!("crew-hire-app-{id}-switch"))
                .on_press(move |s: &mut State| s.toggle_hire_app(&toggle)),
        )
}

impl State {
    fn toggle_hire_app(&mut self, id: &str) {
        let Some(e) = self.crew_ui.editor.as_mut().filter(|e| e.id.is_none() && !e.saving) else {
            return;
        };
        if e.apps.iter().any(|app| app == id) {
            e.apps.retain(|app| app != id);
        } else {
            e.apps.push(id.to_owned());
        }
    }

    pub fn crew_job(&mut self, title: &str) {
        let Some((title, face, role)) = model::crew::JOBS.into_iter().find(|j| j.0 == title) else {
            return;
        };
        let taken = self.faces_in_use();
        let agent = super::members::default_agent(&self.session.composer.agents).to_owned();
        if let Some(e) = &mut self.crew_ui.editor {
            if e.saving || e.id.is_some() {
                return;
            }
            let blank = title == "Custom";
            e.leave_profile(&agent);
            e.start = if blank { Start::Blank } else { Start::Job };
            e.job = Some(title);
            e.title = rune::TextEdit::new(if blank { "" } else { title });
            e.fill_role(role);
            if !e.face_picked {
                e.face = face.free(&taken);
            }
            // In Code the role opens as it reads, unless it is there to be written.
            if e.in_code {
                e.preview = !blank;
            }
        }
        log::info!("[crew] selected hire job");
    }
}
