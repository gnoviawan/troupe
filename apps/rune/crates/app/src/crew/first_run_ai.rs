//! First run's first step: the AI the crew thinks with. The ones the user has come first, then
//! the three Troupe suggests, then all others behind "Other AI". One press on "Set up" installs
//! an AI and goes on to its sign-in. The catalog, the accounts and the calls are those of Code's
//! step (`first_run_agents`); the words and the order are `model::setup::agents`.

use model::selector::SupportedEntry;
use model::setup::agents::{self as rules, Action, SignIn, Status};
use rune::{El, Tx, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::settings::{StatusTone, card};
use ui::{Button, ButtonSize, ButtonVariant, Spinner};

use super::first_run::{Path, Step};
use super::form_rows::disclosure;
use super::first_run_view::{TRY_AGAIN, button_size, footer, heading, named, note, phone_foot, set_up_later, small, state_word};
use crate::State;
use crate::first_run_agents::{has_accounts, icon_data, tone};

/// What "Set up" does, in order.
const SET_UP: [&str; 3] = ["Get it", "Install", "Sign in"];
const GET: usize = 0;
const INSTALL: usize = 1;
const SIGN_IN: usize = 2;

impl State {
    /// "Set up": the AI is installed, then signed in to ([`State::crew_ai_goes_on`]).
    fn crew_set_up_ai(&mut self, id: &str) {
        self.first_run.crew.setting_up.insert(id.to_owned());
        self.onboarding_install(id);
    }

    /// Takes each AI that "Set up" installed to its sign-in, once the computer has said what it
    /// still needs. One sign-in is on screen at a time. Runs on every poll; whether the page
    /// changed. A person who left the step has moved on: the install ends without a word, and
    /// neither their pick nor their screen changes for it.
    pub(crate) fn crew_ai_goes_on(&mut self) -> bool {
        if self.first_run.crew.path != Path::Crew(Step::Ai) || !self.onboarding_shown() {
            self.first_run.crew.setting_up.clear();
            return false;
        }
        let step = &self.first_run.agents_step;
        if self.first_run.crew.setting_up.is_empty()
            || step.checking
            || step.sign_in_after_save.is_some()
            || self.accounts_ui.sign_in.is_some()
            || self.accounts_ui.add.is_some()
        {
            return false;
        }
        let entries = self.onboarding_entries();
        let mut changed = false;
        for id in self.first_run.crew.setting_up.clone() {
            if self.first_run.agents_step.busy.contains_key(&id) {
                continue;
            }
            let entry = entries.iter().find(|e| e.id == id);
            let status = entry.map(|e| self.onboarding_status(e));
            if status == Some(Status::CheckingSignIn) {
                continue;
            }
            self.first_run.crew.setting_up.remove(&id);
            changed = true;
            // The one they just set up is the one they want.
            if let Some(entry) = entry.filter(|_| matches!(status, Some(Status::Ready | Status::NeedsSignIn))) {
                self.first_run.agent = Some(entry.config_id.clone());
            }
            if status == Some(Status::NeedsSignIn) {
                self.onboarding_open_sign_in(&id);
                break;
            }
        }
        changed
    }

    /// Opens or closes what a row says when Troupe could not set it up.
    fn crew_ai_guide(&mut self, id: &str) {
        let open = &mut self.first_run.agents_step.guides;
        if !open.remove(id) {
            open.insert(id.to_owned());
        }
    }

    /// The step of [`SET_UP`] an AI is at. The computer answers once, when it has the program, so
    /// the first step lasts until then and the second while it looks at what is installed now.
    fn crew_ai_at(&self, entry: &SupportedEntry, status: Status) -> Option<usize> {
        let (run, accounts) = (&self.first_run.agents_step, &self.accounts_ui);
        if run.busy.contains_key(&entry.id) {
            return Some(GET);
        }
        if run.failed.contains_key(&entry.id) || status == Status::Ready {
            return None;
        }
        let installed = matches!(status, Status::CheckingSignIn | Status::NeedsSignIn);
        if self.first_run.crew.setting_up.contains(&entry.id) {
            return Some(if installed { SIGN_IN } else { INSTALL });
        }
        let dialog = accounts.sign_in.as_ref().map(|flow| &flow.target).or_else(|| accounts.add.as_ref()?.account.as_ref());
        let open = run.sign_in_after_save.as_ref().or(dialog)?;
        (installed && self.onboarding_account(&entry.id).as_ref() == Some(open)).then_some(SIGN_IN)
    }

    fn signed_in_for_sure(&self, entry: &SupportedEntry) -> bool {
        self.onboarding_status(entry) == Status::Ready && self.onboarding_sign_in(&entry.id) == Some(SignIn::Ready)
    }
}

/// The step's words and rows, and its way on: on a phone that is the page's foot.
pub(super) fn step(s: &State, t: &'static Tokens, phone: bool) -> (El, Option<El>) {
    let ui = &s.first_run.agents_step;
    let entries = s.onboarding_entries();
    let saved: Vec<String> = s.session.composer.agents.iter().map(|a| a.id.clone()).collect();
    let list = rules::crew_list(
        &entries,
        |e| s.signed_in_for_sure(e) || s.onboarding_status(e) == Status::Ready && rules::owned(e, &saved),
        |e| s.signed_in_for_sure(e),
    );
    let ready: Vec<&SupportedEntry> = entries.iter().filter(|e| s.onboarding_status(e) == Status::Ready).collect();
    let picked = s.first_run.agent.as_deref();
    // A sign-in check that still runs may find the AI to start on, so none is offered yet. The
    // sign-in of one that is not installed yet decides nothing.
    let undecided = picked.is_none()
        && !entries.iter().any(|e| s.signed_in_for_sure(e))
        && entries.iter().any(|e| s.onboarding_status(e) == Status::CheckingSignIn);
    let first = list.yours.first().map(|&at| &entries[at]);
    let chosen = rules::crew_chosen(&ready, first, picked).filter(|_| !undecided);
    let rows = |at: &[usize]| -> Vec<El> {
        at.iter().map(|&at| ai_row(s, t, &entries[at], chosen.is_some_and(|c| c.config_id == entries[at].config_id), phone)).collect()
    };

    let mut content = col().w_full().gap(8.0);
    if entries.is_empty() {
        let line = if ui.checking {
            row()
                .w_full()
                .gap(12.0)
                .justify_between()
                .items_center()
                .child(note(t, "Looking for the AI you already have", phone).min_w(0.0))
                .child(state_word(t, StatusTone::Muted, "Checking…", true, phone))
        } else {
            note(t, "Troupe couldn't read what is on your computer. Check again.", phone).w_full()
        };
        content = content.child(card(t, "onboarding-agents-list", vec![line.min_h(56.0).px(14.0).py(10.0)]));
    } else {
        let mut shown = list.yours.clone();
        shown.extend(&list.suggested);
        content = content.child(card(t, "onboarding-agents-list", rows(&shown)).role("radiogroup").label("AI"));
    }
    let mut more = row().w_full().gap(8.0).items_center().justify_between();
    if list.other.is_empty() {
        more = more.child(row());
    } else {
        let glyph = if ui.show_all { &i::CHEVRON_DOWN } else { &i::CHEVRON_RIGHT };
        more = more.child(
            Button::new("Other AI")
                .variant(ButtonVariant::Ghost)
                .size(button_size(phone, ButtonSize::Xs))
                .trailing(icon(glyph, 14.0).color(t.colors.muted_foreground).a11y_hidden())
                .build(t)
                .key("onboarding-show-all")
                .expanded(ui.show_all)
                .on_press(|s: &mut State| s.first_run.agents_step.show_all = !s.first_run.agents_step.show_all),
        );
    }
    content = content.child(more.child(
        Button::new("Check again")
            .variant(ButtonVariant::Ghost)
            .size(button_size(phone, ButtonSize::Xs))
            .disabled(ui.checking)
            .build(t)
            .key("onboarding-check-again")
            .on_press(|s: &mut State| s.onboarding_check_agents()),
    ));
    if ui.show_all && !list.other.is_empty() {
        content = content.child(card(t, "onboarding-agents-other", rows(&list.other)).role("radiogroup").label("Other AI"));
    }

    let nobody = !ui.checking && !undecided && chosen.is_none();
    let body = "Use a plan you already pay for. Troupe never sees your password. You can add more later, and pick one for each teammate.";
    let page = col()
        .gap(20.0)
        // "with" never stands alone in the last line.
        .child(heading(t, "Connect the AI your crew thinks\u{a0}with", note(t, body, phone)))
        .child(content);
    let missing = nobody.then(|| note(t, "Connect one to continue", phone));
    let (later, next) = (set_up_later(t, phone), next_button(s, t, chosen, phone));
    if phone {
        return (page, Some(phone_foot(t, missing.map(El::w_full), [next, later])));
    }
    (page.child(footer().children(missing).child(later).child(next)), None)
}

/// Goes on with the AI that is picked.
fn next_button(s: &State, t: &'static Tokens, chosen: Option<&SupportedEntry>, phone: bool) -> El {
    let words = chosen.map_or("Continue".to_owned(), |e| format!("Continue with {}", rules::crew_name(&e.id, &e.agent_name)));
    let id = chosen.map(|e| e.id.clone());
    Button::new(words)
        .size(button_size(phone, ButtonSize::Sm))
        .disabled(chosen.is_none() || s.first_run.agents_step.meet_after_save)
        .build(t)
        .key("onboarding-continue")
        .on_press(move |s: &mut State| {
            if let Some(id) = &id {
                // This is the one they want now, whatever they set up before.
                s.first_run.crew.setting_up.clear();
                s.first_run.agents_step.sign_in_after_save = None;
                s.onboarding_crew_agent(id);
            }
        })
}

/// The steps of "Set up" on one line, where the row otherwise says which plan it uses, so the
/// rows under it stay where they are. An AI without a sign-in here has two.
fn set_up_steps(t: &Tokens, at: usize, id: &str, signed_in: bool, phone: bool) -> El {
    let c = &t.colors;
    let mut line = row().key("steps").role("group").label("Setting up").flex_wrap().gap(12.0).items_center();
    for (n, words) in SET_UP.into_iter().enumerate().filter(|(n, _)| *n != SIGN_IN || has_accounts(id)) {
        let done = n < at || n == SIGN_IN && signed_in;
        let (mark, ink, said) = if done {
            (icon(&i::CIRCLE_CHECK, 12.0).color(c.success).a11y_hidden(), c.muted_foreground, "done")
        } else if n == at {
            (Spinner::new().size(12.0).decorative().build(c.foreground, false), c.foreground, "running")
        } else {
            (row().size(12.0, 12.0).center().child(row().size(8.0, 8.0).radius(4.0).border(1.0, c.muted_foreground)), c.muted_foreground, "next")
        };
        let words = text(words).font(small(phone, 400.0)).color(ink).single_line();
        line = line.child(row().key(format!("step-{n}-{said}")).gap(4.0).items_center().child(mark).child(words));
    }
    line
}

/// One AI: its logo, its name over who uses it, its state, and the one press that is left to do.
/// Only a ready one can be picked.
fn ai_row(s: &State, t: &'static Tokens, entry: &SupportedEntry, chosen: bool, phone: bool) -> El {
    let c = &t.colors;
    let step = &s.first_run.agents_step;
    let name = rules::crew_name(&entry.id, &entry.agent_name);
    let status = s.onboarding_status(entry);
    let sign_in = s.onboarding_sign_in(&entry.id);
    let account = s.onboarding_account(&entry.id);
    let at = s.crew_ai_at(entry, status);
    let busy = at.is_some();
    let failed = step.failed.get(&entry.id).filter(|_| !busy && status == Status::Installable);
    let why = rules::crew_why(&name, status);
    let guide_open = step.guides.contains(&entry.id);
    let why_open = why.is_some() && guide_open;
    let trouble = failed.map(|_| {
        // On a phone the button right under it says the rest.
        let line = format!("{name} couldn't be set up.{}", if phone { "" } else { TRY_AGAIN });
        text(line).key("detail").font(small(phone, 400.0)).color(c.destructive).role("alert").wrap().w_full()
    });
    // A phone has no room for it beside the buttons, so it goes under the row.
    let (beside, mut under) = if phone { (None, trouble) } else { (trouble, None) };

    let mut words = col()
        .key("words")
        .grow(1.0)
        .min_w(0.0)
        .gap(if phone { 2.0 } else { 0.0 })
        .child(named(t, name.clone(), phone).single_line().truncate().w_full());
    if let Some(trouble) = beside {
        words = words.child(trouble);
    } else if let Some(at) = at {
        words = words.child(set_up_steps(t, at, &entry.id, sign_in == Some(SignIn::Ready), phone));
    } else if let Some(detail) = rules::crew_detail(&entry.id, status, sign_in, account.as_ref().map(|a| a.name.as_str())) {
        let detail = note(t, detail, phone).key("detail").w_full();
        // Beside a button a small phone has less room than "Uses your ChatGPT plan" needs.
        words = words.child(if phone { detail.wrap_anywhere().max_lines(2) } else { detail.single_line().truncate() });
    }
    let word = if busy {
        // The spinner is on the step that runs.
        Some(state_word(t, StatusTone::Muted, "Setting up…", false, phone))
    } else {
        rules::crew_word(status, sign_in).filter(|_| failed.is_none()).map(|w| state_word(t, tone(w.tone), &w.label, w.pending, phone))
    };
    let mut end = row().key("end").gap(if phone { 0.0 } else { 12.0 }).items_center();
    // The name has the width of a phone's row, so the state is a line of its own there.
    if phone {
        words = words.children(word);
    } else {
        end = end.children(word);
    }
    if why.is_some() {
        let id = entry.id.clone();
        end = end.child(
            Button::new("Why?")
                .variant(ButtonVariant::Ghost)
                .size(button_size(phone, ButtonSize::Xs))
                .build(t)
                .key(format!("onboarding-agent-why-{}", entry.id))
                .label(format!("Why isn't {name} set up?"))
                .expanded(why_open)
                .on_press(move |s: &mut State| s.crew_ai_guide(&id)),
        );
    }
    let label = match status {
        _ if busy => None,
        Status::Installable if failed.is_some() => Some("Try again"),
        Status::Installable => Some("Set up"),
        Status::NeedsSignIn if account.is_some() => Some("Sign in"),
        _ => None,
    };
    if let Some(label) = label {
        let id = entry.id.clone();
        let action = Button::new(label)
            .variant(ButtonVariant::Secondary)
            .size(button_size(phone, ButtonSize::Xs))
            .build(t)
            .key(format!("onboarding-agent-action-{}", entry.id))
            .label(format!("{label}: {name}"))
            .on_press(move |s: &mut State| if status == Status::NeedsSignIn { s.onboarding_open_sign_in(&id) } else { s.crew_set_up_ai(&id) });
        match under.take() {
            Some(trouble) => under = Some(col().key("trouble").w_full().gap(8.0).items_start().pl(50.0).pr(14.0).pb(12.0).child(trouble).child(action)),
            None => end = end.child(action),
        }
    }

    let logo = row().key("icon").size(24.0, 24.0).center().child(crate::agent_icons::view(s, t, &icon_data(entry), 16.0));
    let line = row().w_full().min_h(if phone { 64.0 } else { 52.0 }).px(14.0).py(8.0).gap(12.0).items_center().child(logo).child(words).child(end);
    let mut out = col().key(format!("agent-{}", entry.id)).label(name.clone()).w_full().child(line).children(under);
    if let Some(said) = failed {
        let id = entry.id.clone();
        let head = disclosure(t, &format!("onboarding-agent-why-{}", entry.id), "Details for whoever helps you", guide_open, phone)
            .on_press(move |s: &mut State| s.crew_ai_guide(&id));
        let said = guide_open.then(|| note(t, said.clone(), phone).wrap_anywhere().w_full());
        out = out.child(col().key("details").w_full().pl(50.0).pr(14.0).pb(8.0).child(row().w_full().child(head)).children(said));
    }
    if why_open {
        let mut more = col().key("why").w_full().gap(8.0).items_start().pl(50.0).pr(14.0).pb(12.0).child(note(t, why.unwrap_or_default(), phone).w_full());
        if let Status::NeedsRuntime(runtime) = status {
            let id = entry.id.clone();
            more = more.child(
                Button::new(format!("Get {}", runtime.name()))
                    .variant(ButtonVariant::Secondary)
                    .size(button_size(phone, ButtonSize::Xs))
                    .build(t)
                    .key(format!("onboarding-agent-get-{}", entry.id))
                    .on_press(move |s: &mut State, tx: &mut Tx| s.onboarding_act(&id, Action::GetRuntime(runtime), tx)),
            );
        }
        out = out.child(more);
    }
    if status != Status::Ready {
        return out.role("group");
    }
    let config_id = entry.config_id.clone();
    out.role("radio")
        .checked(chosen)
        .fill(c.foreground.alpha(if chosen { 0.10 } else { 0.0 }))
        .hover(c.foreground.alpha(if chosen { 0.10 } else { 0.05 }))
        .focus_ring(2.0, -2.0, c.focus_ring)
        .on_press(move |s: &mut State| s.first_run.agent = Some(config_id.clone()))
}
