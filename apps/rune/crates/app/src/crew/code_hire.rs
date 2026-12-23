//! What a hire starts from: a job, a sub-agent profile or a blank role. Crew's hire page and
//! Code's share it. The host's profiles are read when the choice is opened, never at boot.

use client::link::Status;
use model::crew_asks::{Asks, setup_asks};
use model::crew_profile::{Profile, profiles};
use rune::{El, TextEdit, col, icon, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use theme::icons as i;
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::paint::shadows;
use ui::type_::sans;

use super::hire::{line, line_button, quiet};
use super::members::{Call, Editor, NEW_ROLE, default_agent};
use super::routines::unknown_read;
use crate::State;
use crate::sync::Pending;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Start {
    #[default]
    Job,
    Profile,
    Blank,
}

/// The sub-agent profiles of this host, as far as this link knows them.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) enum Profiles {
    #[default]
    Unread,
    /// A read is on its way. What the last one listed stays on screen.
    Reading(Vec<Profile>),
    Ready(Vec<Profile>),
    Failed,
    /// This host refuses to list them, so a hire cannot start from one.
    Hidden,
}

impl Profiles {
    pub(crate) fn list(&self) -> &[Profile] {
        match self {
            Self::Reading(list) | Self::Ready(list) => list,
            _ => &[],
        }
    }

    /// A new link asks again. A list already read stays until then.
    pub(crate) fn relink(&mut self) {
        if !matches!(self, Self::Ready(_)) {
            *self = Self::Unread;
        }
    }
}

impl Editor {
    /// Drops the profile the hire copies, and the agent and model it brought unless they were
    /// changed since.
    pub(super) fn leave_profile(&mut self, agent: &str) {
        let Some(profile) = self.profile.take() else { return };
        if self.agent == profile.agent_id && self.model.text.trim() == profile.model {
            self.agent = agent.to_owned();
            self.model = TextEdit::new("");
            self.thinking = None;
        }
    }

    /// How much a hire's agent asks: from the profile's mode and options while it runs on the
    /// profile's agent, else from how that agent starts.
    pub(super) fn asks(&self) -> Asks {
        let copy = self.profile.as_ref().filter(|p| p.agent_id == self.agent);
        let options = copy.into_iter().flat_map(|p| &p.options);
        setup_asks(&self.agent, copy.and_then(|p| p.mode.as_deref()), options.map(|(id, value)| (id.as_str(), value.as_str())))
    }

    /// Writes the role, unless the user has typed one.
    pub(super) fn fill_role(&mut self, words: &str) {
        if self.role.text != self.role_opened {
            return;
        }
        self.role = TextEdit::new(words);
        self.clip_role();
        self.role_opened = self.role.text.clone();
    }
}

impl State {
    /// The name of the agent a hire runs on.
    pub(super) fn hire_agent_name(&self, e: &Editor) -> String {
        let agent = self.session.composer.agents.iter().find(|a| a.id == e.agent);
        agent.map_or_else(|| model::settings::subagents::agent_short_name(&e.agent), |a| a.name.clone())
    }

    /// The hire form, while it can still change.
    pub(super) fn open_hire(&mut self) -> Option<&mut Editor> {
        self.crew_ui.editor.as_mut().filter(|e| e.id.is_none() && !e.saving)
    }

    pub(crate) fn hire_start(&mut self, start: Start) {
        let agent = default_agent(&self.session.composer.agents).to_owned();
        match start {
            Start::Blank => self.crew_job("Custom"),
            Start::Job => {
                let Some(e) = self.open_hire().filter(|e| e.start != Start::Job) else { return };
                e.start = Start::Job;
                e.job = None;
                e.leave_profile(&agent);
                e.fill_role(NEW_ROLE);
            }
            Start::Profile => {
                let Some(e) = self.open_hire().filter(|e| e.start != Start::Profile) else { return };
                e.start = Start::Profile;
                self.read_profiles();
            }
        }
    }

    /// Copy a profile into the form: its agent, model, mode and options, and its description as
    /// the role when none was typed. What is not known to ask first was left out already.
    pub(crate) fn pick_hire_profile(&mut self, id: &str) {
        let Some(profile) = self.crew_ui.profiles.list().iter().find(|p| p.id == id && p.installed()).cloned() else {
            return;
        };
        let agent = default_agent(&self.session.composer.agents).to_owned();
        let Some(e) = self.open_hire() else { return };
        e.leave_profile(&agent);
        e.start = Start::Profile;
        if e.job.take().is_some_and(|job| job == e.title.text) {
            e.title = TextEdit::new("");
        }
        e.agent = profile.agent_id.clone();
        e.model = TextEdit::new(&profile.model);
        e.thinking = None;
        e.fill_role(if profile.description.is_empty() { NEW_ROLE } else { &profile.description });
        e.profile = Some(profile);
        log::info!("[crew] a hire copies a sub-agent profile");
    }

    pub(crate) fn read_profiles(&mut self) {
        let list = match std::mem::take(&mut self.crew_ui.profiles) {
            Profiles::Reading(list) => {
                self.crew_ui.profiles = Profiles::Reading(list);
                return;
            }
            Profiles::Ready(list) => list,
            _ => Vec::new(),
        };
        self.crew_ui.profiles = Profiles::Reading(list);
        self.call(WsRequestType::SubagentSettingsGet, json!({}), Pending::Crew(Call::Profiles));
    }

    pub(super) fn hire_profiles_reply(&mut self, result: Result<Option<Value>, WsError>) {
        self.crew_ui.profiles = match result {
            Ok(view) => Profiles::Ready(profiles(&view.unwrap_or_default())),
            Err(e) if unknown_read(&e) => {
                log::warn!("[crew] this host does not list sub-agent profiles: {}", e.code);
                Profiles::Hidden
            }
            Err(e) => {
                log::warn!("[crew] reading the sub-agent profiles failed: {}", e.code);
                Profiles::Failed
            }
        };
        if self.crew_ui.profiles == Profiles::Hidden {
            if let Some(page) = &mut self.crew_ui.code_page
                && page.pick == Start::Profile
            {
                page.pick = Start::Job;
            }
            // One already copied stays: the form holds all it needs.
            if self.crew_ui.editor.as_ref().is_some_and(|e| e.start == Start::Profile && e.profile.is_none()) {
                self.hire_start(Start::Job);
            }
        }
    }

    /// Whether a screen that lists the profiles is open and nothing has asked for them yet.
    pub(super) fn profiles_wanted(&self) -> bool {
        let hire = self.crew_ui.editor.as_ref().is_some_and(|e| e.id.is_none() && e.start == Start::Profile);
        let home = self.code_page_on().is_some_and(|page| page.pick == Start::Profile);
        (hire || home) && self.crew_ui.profiles == Profiles::Unread && self.session.status == Status::Live
    }
}

/// The strip a set of [`choice`]s sits in.
pub(super) fn choices(t: &Tokens, key: &str, label: &str, choices: Vec<El>) -> El {
    row()
        .key(key.to_owned())
        .role("group")
        .label(label.to_owned())
        .padding(2.0)
        .gap(2.0)
        .flex_wrap()
        .items_center()
        .radius(8.0)
        .fill(t.colors.muted)
        .children(choices)
}

/// One of a few; the picked one is a keycap.
pub(super) fn choice(t: &Tokens, key: String, words: &str, mark: Option<El>, picked: bool, locked: bool, phone: bool) -> El {
    let c = &t.colors;
    let ink = if picked { c.foreground } else { c.muted_foreground };
    let out = row()
        .key(key)
        .role("button")
        .label(words.to_owned())
        .checked(picked)
        .disabled(locked)
        .focusable(!locked)
        .focus_ring(2.0, -2.0, c.focus_ring)
        .h(if phone { 44.0 } else { 24.0 })
        .px(10.0)
        .gap(8.0)
        .items_center()
        .radius(6.0)
        .hover(c.row_hover)
        .children(mark)
        .child(text(words.to_owned()).font(sans(if phone { 15.0 } else { 12.0 }, 500.0, 16.0)).color(ink).single_line());
    if picked { shadows(out.fill(c.keycap_fill), &t.shadows.keycap_shadow) } else { out }
}

pub(super) fn profile_choice(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let e = s.crew_ui.editor.as_ref()?;
    let mark = icon(&i::GIT_BRANCH, if phone { 18.0 } else { 14.0 }).color(t.colors.muted_foreground).a11y_hidden();
    (s.crew_ui.profiles != Profiles::Hidden).then(|| {
        let picked = e.start == Start::Profile;
        choice(t, "crew-start-profile".to_owned(), "Sub-agent profile", Some(mark), picked, e.saving, phone)
            .on_press(|s: &mut State| s.hire_start(Start::Profile))
    })
}

pub(super) fn blank_choice(t: &'static Tokens, e: &Editor, phone: bool) -> El {
    choice(t, "crew-start-blank".to_owned(), "Blank", None, e.start == Start::Blank, e.saving, phone)
        .on_press(|s: &mut State| s.hire_start(Start::Blank))
}

/// Job, Sub-agent profile or Blank, over Crew's job cards.
pub(super) fn start_switch(s: &State, t: &'static Tokens, phone: bool) -> El {
    let e = s.crew_ui.editor.as_ref().expect("open editor");
    let job = choice(t, "crew-start-job".to_owned(), "Job", None, e.start == Start::Job, e.saving, phone)
        .on_press(|s: &mut State| s.hire_start(Start::Job));
    let starts = [Some(job), profile_choice(s, t, phone), Some(blank_choice(t, e, phone))];
    row()
        .w_full()
        .gap(10.0)
        .items_center()
        .flex_wrap()
        .child(start_label(t, phone))
        .child(choices(t, "crew-start", "Start from", starts.into_iter().flatten().collect()))
}

pub(super) fn start_label(t: &Tokens, phone: bool) -> El {
    text("Start from").font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 18.0)).color(t.colors.muted_foreground).single_line()
}

/// The host's sub-agent profiles to copy one from.
pub(super) fn profile_list(s: &State, t: &'static Tokens, phone: bool) -> El {
    let profiles = &s.crew_ui.profiles;
    let rows = match profiles {
        Profiles::Failed => vec![
            line("crew-profiles-error", phone).child(quiet(t, "Could not load the sub-agent profiles.", phone)).child(
                line_button(t, "Try again", "crew-profiles-retry", phone).on_press(|s: &mut State| s.read_profiles()),
            ),
        ],
        Profiles::Ready(list) if list.is_empty() => vec![
            line("crew-profiles-empty", phone).child(quiet(t, "No sub-agent profiles yet.", phone)).child(
                line_button(t, "Open settings", "crew-profiles-settings", phone)
                    .on_press(|s: &mut State| s.open_settings(Some(crate::settings_subagents::PAGE))),
            ),
        ],
        _ if profiles.list().is_empty() => {
            vec![line("crew-profiles-loading", phone).child(quiet(t, "Loading the sub-agent profiles…", phone))]
        }
        _ => profiles.list().iter().map(|p| profile_row(s, t, p, phone)).collect(),
    };
    ui::settings::card(t, "crew-hire-profiles", rows)
}

fn profile_row(s: &State, t: &'static Tokens, p: &Profile, phone: bool) -> El {
    let c = &t.colors;
    let size = if phone { 15.0 } else { 12.0 };
    let picked = s.crew_ui.editor.as_ref().and_then(|e| e.profile.as_ref()).is_some_and(|x| x.id == p.id);
    let locked = super::editor::locked(s) || !p.installed();
    let agent = p.agent_label();
    let about = if !p.installed() {
        format!("{agent} is not installed on this computer")
    } else if p.description.is_empty() {
        agent
    } else {
        format!("{agent} · {}", p.description)
    };
    let data = crate::agent_icons::agent_ref_data(s, &p.agent_id, p.agent_name.as_deref());
    let id = p.id.clone();
    let mut out = line(&format!("crew-profile-{}", p.id), phone)
        .role("button")
        .label(format!("{}, {about}", p.id))
        .checked(picked)
        .disabled(locked)
        .focusable(!locked)
        .focus_ring(2.0, -2.0, c.focus_ring)
        .hover(c.row_hover)
        .child(crate::agent_icons::glyph(s, t, &data, if phone { 20.0 } else { 16.0 }))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(p.id.clone())
                        .font(sans(size, 500.0, 18.0))
                        .color(if p.installed() { c.foreground } else { c.muted_foreground })
                        .single_line()
                        .truncate(),
                )
                .child(text(about).font(sans(size, 400.0, 18.0)).color(c.muted_foreground).single_line().truncate()),
        )
        .children(picked.then(|| icon(&i::CHECK, 14.0).color(c.foreground).a11y_hidden()))
        .on_press(move |s: &mut State| s.pick_hire_profile(&id));
    if picked {
        out = out.fill(c.foreground.alpha(0.10));
    }
    out
}

/// What a copy means, once a profile is picked. What a hire may do unasked is named once: here,
/// or under Before acting (`code_hire_brain::acting_note`).
pub(super) fn copied(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let e = s.crew_ui.editor.as_ref()?;
    let profile = e.profile.as_ref()?;
    let copy = format!("A copy of {}. Later changes to the profile do not change this teammate.", profile.id);
    let starts = match e.asks() {
        _ if e.allow => String::new(),
        Asks::First => " This teammate starts by asking you first.".to_owned(),
        Asks::Unsaid => format!(" This teammate starts in the mode a new {} chat has.", s.hire_agent_name(e)),
        Asks::SomeThings | Asks::Never => String::new(),
    };
    let left_out =
        (!profile.left_out.is_empty()).then(|| format!("Not copied: {}.{starts}", profile.left_out.join(", ")));
    Some(
        col()
            .key("crew-hire-copied")
            .w_full()
            .gap(4.0)
            .child(super::editor::note(t, copy, phone))
            .children(left_out.map(|words| super::editor::note(t, words, phone).key("crew-hire-not-copied"))),
    )
}
