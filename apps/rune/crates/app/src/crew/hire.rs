//! Hiring stays in the main pane: job cards on the left, the member's setup on the right,
//! each under its own title bar ("Hire someone" | the job). A phone shows the same two as steps:
//! a job is picked, then the form comes, with its buttons always on screen.
use super::code_hire::Start;
use super::members::Editor;
use super::page::Page;
use crate::State;
use model::crew_face::{Face, FaceState};
use model::settings::mcp::{self as rules, Tone};
use rune::{El, col, el, row, text};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;
use ui::ThinBar as _;
use ui::crew_face::Motion;
use ui::mobile;
use ui::settings::{StatusTone, card, status_word};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Switch, SwitchSize};

/// Width of the setup column beside the jobs.
const SETUP: f32 = 400.0;
const PAD: f32 = 48.0;
const GAP: f32 = 8.0;
const COLUMNS: usize = 3;
/// Side of a face over its job, and beside it where the cards are a list.
const FACE: f32 = 112.0;
const LIST_FACE: f32 = 56.0;
/// Three cards side by side. More room than this leaves them as they are.
const MAX_GRID: f32 = 600.0;
/// How far the jobs' scroll bar stays from the line it would lie on.
const BAR_INSET: f32 = 6.0;

/// The card that is no job of ours.
pub(super) const CUSTOM: &str = "Custom";

/// A job card's title.
pub(super) fn job_name(title: &str) -> &str {
    if title == CUSTOM { "Someone else" } else { title }
}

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

/// What the form is about: the picked job or profile.
fn picked(e: &Editor) -> &str {
    e.job.map(job_name).or(e.profile.as_ref().map(|p| p.id.as_str())).unwrap_or("New teammate")
}

pub(super) fn page(s: &State, t: &'static Tokens, phone: bool) -> Page {
    let e = s.crew_ui.editor.as_ref().expect("hire page");
    let page = Page::new("crew-hire-dialog");
    if phone && e.on_form {
        let form = col().w_full().px(16.0).py(20.0).child(super::editor::form(s, t, true));
        return page.bar(phone_bar(t, e)).child(scroller("crew-hire-form", form).thin_bar(t)).child(super::editor::foot(s, t, true));
    }
    if phone {
        return page.bar(phone_bar(t, e)).child(scroller("crew-hire-jobs", jobs(s, t, e, true)).thin_bar(t));
    }
    let setup = col().key("crew-hire-setup").w(SETUP).h_full().border_sides([0.0, 0.0, 0.0, 1.0], t.colors.border);
    let form = col().w_full().px(24.0).py(20.0).child(super::editor::form(s, t, false));
    let details = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(scroller("crew-hire-form", form).thin_bar(t))
        .child(super::editor::foot(s, t, false));
    page.bar(bar(t, "Hire someone", "crew-hire-bar"))
        .child(scroller("crew-hire-jobs", jobs(s, t, e, false)).thin_bar_inset(t, BAR_INSET))
        .side(setup, bar(t, picked(e), "crew-hire-job-bar"), details)
}

/// The one scroller of a column: what is in it keeps its own height.
fn scroller(key: &'static str, body: El) -> El {
    col().key(key).w_full().grow(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(body)
}

/// The jobs to pick from, or the profiles of Code to copy one from.
fn jobs(s: &State, t: &'static Tokens, e: &Editor, phone: bool) -> El {
    let copying = e.start == Start::Profile;
    let (title, about) = if copying {
        ("Who do you want to copy?", "They get the same work and think with the same AI.")
    } else {
        ("Who do you need?", "Pick a job. You can change anything after.")
    };
    let heading = col()
        .w_full()
        .gap(4.0)
        .child(text(title).font(sans(22.0, 500.0, 28.0)).color(t.colors.foreground).role("heading").wrap())
        .child(
            text(about)
                .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 20.0))
                .color(t.colors.muted_foreground)
                .wrap(),
        );
    let list = if copying { super::code_hire::profile_list(s, t, phone) } else { cards(s, t, e, phone) };
    col()
        .w_full()
        .gap(if phone { 12.0 } else { 20.0 })
        .px(if phone { 16.0 } else { PAD })
        .py(if phone { 16.0 } else { 36.0 })
        .child(heading)
        .child(list)
        .children(other_way(s, t, e, phone))
}

/// From the jobs to the profiles, when Code has any, and back.
fn other_way(s: &State, t: &'static Tokens, e: &Editor, phone: bool) -> Option<El> {
    let (words, key, start) = if e.start == Start::Profile {
        ("Pick a job instead", "crew-start-job", Start::Job)
    } else if s.crew_ui.profiles.list().is_empty() {
        return None;
    } else if e.in_code {
        ("Copy a sub-agent profile", "crew-start-profile", Start::Profile)
    } else {
        ("Copy one from Code", "crew-start-profile", Start::Profile)
    };
    let link = Button::new(words)
        .variant(ButtonVariant::Link)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Sm })
        .disabled(e.saving)
        .build(t)
        .key(key)
        .px(0.0)
        .on_press(move |s: &mut State| s.hire_start(start));
    Some(row().w_full().child(link))
}

fn cards(s: &State, t: &'static Tokens, e: &Editor, phone: bool) -> El {
    let room = (s.crew_ui.pane_width.get() - SETUP - 2.0 * PAD).min(MAX_GRID);
    let cell = (room - GAP * (COLUMNS - 1) as f32) / COLUMNS as f32;
    // Too narrow for three faces side by side, the jobs are a list as on a phone.
    let list = phone || cell < FACE + 2.0 * GAP;
    let taken = s.faces_in_use();
    let job = |job: (&'static str, Face, &str)| job_card(s, t, e, job.0, job.1.free(&taken), list, phone);
    if list {
        return col().w_full().children(model::crew::JOBS.map(job));
    }
    let mut cards = col().w_full().max_w(MAX_GRID).gap(GAP);
    for (n, line) in model::crew::JOBS.chunks(COLUMNS).enumerate() {
        let mut jobs = row().key(format!("crew-jobs-{n}")).w_full().gap(GAP).items_stretch();
        for one in line {
            jobs = jobs.child(job(*one).grow(1.0).flex_basis(0.0).min_w(0.0));
        }
        for _ in line.len()..COLUMNS {
            jobs = jobs.child(el().grow(1.0).flex_basis(0.0));
        }
        cards = cards.child(jobs);
    }
    cards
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
                .truncate()
                .min_w(0.0),
        )
        .child(el().grow(1.0).h_full().window_drag())
}

/// The phone's header: ✕ over the jobs, an arrow back to them over the form.
fn phone_bar(t: &'static Tokens, e: &Editor) -> El {
    if e.on_form {
        let back = mobile::icon_button(t, &i::CHEVRON_LEFT, "Back to the jobs")
            .key("crew-phone-hire-back")
            .on_press(|s: &mut State| s.hire_back());
        return super::shell::phone_bar(t, picked(e), Some(back), true);
    }
    let close = mobile::icon_button(t, &i::X, "Close")
        .key("crew-phone-hire-close")
        .on_press(|s: &mut State| s.leave_hire());
    super::shell::phone_bar(t, "Hire someone", Some(close), false)
}

/// One job: its face over its name in the grid, beside it in a list.
fn job_card(
    s: &State,
    t: &'static Tokens,
    e: &Editor,
    title: &'static str,
    face: Face,
    list: bool,
    phone: bool,
) -> El {
    let picked = e.job == Some(title);
    let ink = t.colors.foreground;
    let art = s.crew_faces.view(face, FaceState::Idle, if list { LIST_FACE } else { FACE }, Motion::Still);
    let words = col()
        .min_w(0.0)
        .gap(2.0)
        .child(text(job_name(title)).font(sans(if phone { 15.0 } else { 14.0 }, 500.0, 20.0)).color(ink))
        .child(
            text(job_line(title))
                .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, if phone { 20.0 } else { 16.0 }))
                .color(t.colors.muted_foreground)
                .wrap(),
        );
    let card = if list {
        row().w_full().gap(12.0).items_center().child(art).child(words.grow(1.0))
    } else {
        col().gap(GAP).child(row().w_full().child(art)).child(words.w_full().px(4.0))
    };
    let card = card
        .padding(GAP)
        .radius(12.0)
        .hover(t.colors.row_hover)
        .focus_ring(2.0, -2.0, t.colors.focus_ring)
        .key(format!("crew-job-{title}"))
        .role("button")
        .label(job_name(title))
        .checked(picked)
        .focusable(!e.saving)
        .on_press(move |s: &mut State| s.crew_job(title));
    if picked { card.fill(ink.alpha(0.10)) } else { card }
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
                button(&s.app_words("Browse apps"), "crew-hire-browse-apps").on_press(State::browse_crew_apps),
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
    let name = s.app_title(server);
    let on = s.crew_ui.editor.as_ref().is_some_and(|e| e.apps.contains(&id));
    let enabled = crate::settings_mcp::enabled(server);
    let probe = acp.mcp_probe_status.get(&id).and_then(Value::as_str);
    let checking = s.mcp_flag(&acp.mcp_probing, &id);
    let connecting = enabled && s.mcp_flag(&acp.mcp_oauth_connecting, &id);
    let state = if connecting {
        Some(super::apps_view::cancel_sign_in(t, &id, phone))
    } else if enabled && probe == Some("authRequired") {
        let target = id.clone();
        Some(
            Button::new("Sign in")
                .variant(ButtonVariant::Secondary)
                .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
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
            text(super::apps_view::said(&status))
                .key("status")
                .role("status")
                .font(sans(15.0, 400.0, 20.0))
                .color(t.colors.muted_foreground)
        } else {
            status_word(t, "status", tone, super::apps_view::said(&status), status.pending)
        })
    };
    let toggle = id.clone();
    let title = text(name.clone())
        .font(sans(if phone { 15.0 } else { 12.0 }, 500.0, 20.0))
        .color(if enabled { t.colors.foreground } else { t.colors.muted_foreground });
    // Beside "Sign in" and the switch a small phone has no room for a long name on one line.
    let title = if phone { title.wrap_anywhere().max_lines(2) } else { title.single_line().truncate() };
    line(&format!("crew-hire-app-{id}"))
        .child(super::apps_view::tile(s, t, &name, Some(&id), if phone { 24.0 } else { 18.0 }))
        .child(
            col()
                .key("words")
                .grow(1.0)
                .min_w(0.0)
                .child(title.w_full())
                .children(connecting.then(|| super::apps_view::waiting(t, phone))),
        )
        .children(state)
        .child(
            Switch::new(on)
                .size(if phone { SwitchSize::Default } else { SwitchSize::Sm })
                .label(format!("Use {name}"))
                .disabled(locked)
                .build(t)
                .key(format!("crew-hire-app-{id}-switch"))
                .on_press(move |s: &mut State| s.toggle_hire_app(&toggle)),
        )
}

impl State {
    /// The phone's way back from the form to the jobs. What was typed stays.
    pub(super) fn hire_back(&mut self) {
        if let Some(e) = &mut self.crew_ui.editor {
            e.hold();
        }
        match &mut self.crew_ui.editor {
            Some(e) if !e.saving => e.on_form = false,
            _ => self.leave_hire(),
        }
    }

    /// Close the hire, whatever is in it. One on its way to the host keeps its form until the
    /// answer: Crew stays on it, and Code goes back to what was under it.
    pub(super) fn close_hire(&mut self) {
        let Some(e) = &self.crew_ui.editor else { return };
        if e.in_code {
            self.leave_code_tab(model::workspace::CrewTab::Hire.tab_id());
        } else if !e.saving {
            self.crew_address.up = true;
            super::editor::close_editor(self);
        }
    }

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
        let agent = self.new_hire_agent_id();
        if let Some(e) = &mut self.crew_ui.editor {
            if e.saving || e.id.is_some() {
                return;
            }
            let blank = title == CUSTOM;
            e.leave_profile(&agent);
            e.start = if blank { Start::Blank } else { Start::Job };
            e.job = Some(title);
            e.fill_title(if blank { "" } else { title });
            e.fill_role(if blank { "" } else { role });
            if !e.face_picked {
                e.face = face.free(&taken);
            }
            e.on_form = true;
        }
        log::info!("[crew] selected hire job");
    }
}
