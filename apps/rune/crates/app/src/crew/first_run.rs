//! Crew's first run: which way the user picked on the welcome screen, what they told Nina, the
//! people she suggested, and the hires going out one at a time. Crew's empty Today opens the
//! same suggestions from its own field. The state lives in `FirstRun`, not `crew_ui`, which is
//! rebuilt on every link and would lose the answers.

use std::collections::BTreeSet;

use client::http::HttpRequest;
use client::link::Status;
use model::crew::{CrewPage, WorkspaceMode, clip_role_bytes, suggested_id};
use model::crew_face::Face;
use model::crew_first_run::{self as rules, NINA, Person};
use model::privacy::StepOutcome;
use model::setup::Decision;
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use super::members::Call;
use super::refusals::lasting;
use crate::State;
use crate::settings_troupe_connect::ConnectFetch;
use crate::sync::{CLOSED, Pending};

/// The host's cap on a member's name and title, in characters.
pub(super) const MAX_NAME: usize = 80;

/// The way through first run: today's Code steps, or Crew's own three.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Path {
    #[default]
    Code,
    Crew(Step),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Connect the AI the crew thinks with.
    Ai,
    /// Nina asks, suggests and hires.
    Meet,
    /// Apps and alerts.
    Apps,
}

/// What the welcome screen's Crew card says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CrewCard {
    /// The host has not sent its crew yet.
    Loading,
    On,
    /// This host cannot hire, and why.
    Off(String),
}

/// Where one person's hire stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Hire {
    #[default]
    Idle,
    Waiting,
    Hiring,
    Hired,
    /// With the line their row shows.
    Failed(String),
    /// Not hired, and trying again would end the same way. With the line their row shows.
    Refused(String),
}

/// One person on the Meet screen.
pub struct Candidate {
    pub name: TextEdit,
    pub job: TextEdit,
    /// Who Nina suggested; none for a person the user added by hand.
    pub person: Option<&'static Person>,
    pub face: Face,
    pub on: bool,
    pub hire: Hire,
    /// The member id their hire was sent with. A resend after a dropped link repeats it, so the
    /// host can only ever hold one of them.
    pub id: Option<String>,
    /// The host's own suggested id was tried.
    suggested: bool,
}

impl Candidate {
    /// `face` is the person's own, or a near one when the crew already has it.
    fn suggested(person: &'static Person, face: Face) -> Candidate {
        Candidate {
            name: TextEdit::new(person.name),
            job: TextEdit::new(person.job),
            person: Some(person),
            face,
            on: true,
            hire: Hire::Idle,
            id: None,
            suggested: false,
        }
    }

    /// Picked, and not hired or on the way.
    #[must_use]
    pub fn to_hire(&self) -> bool {
        self.on && matches!(self.hire, Hire::Idle | Hire::Failed(_))
    }
}

/// The answer Nina's suggestions came from.
pub struct Asked {
    pub answer: String,
    /// False when nothing in it named a job: the people are a common start.
    pub matched: bool,
}

/// Crew's first run, and the same suggestions opened from Crew's empty Today.
#[derive(Default)]
pub struct CrewRun {
    pub path: Path,
    /// The card picked on the welcome screen; Crew when none was.
    pub choice: Option<WorkspaceMode>,
    /// Meet is open inside Crew's Today instead of in onboarding.
    pub in_crew: bool,
    pub answer: TextEdit,
    pub asked: Option<Asked>,
    pub people: Vec<Candidate>,
    /// Hires are going out.
    pub running: bool,
    /// The link dropped a hire: the crew here is older than that, so the line waits for a new one.
    pub(super) stale: bool,
    /// The AIs "Set up" was pressed for, by catalog id, until each is installed and signed in to.
    pub(super) setting_up: BTreeSet<String>,
    /// The app whose "who may use it" menu is open.
    pub app: Option<String>,
    /// The computer these people are for: another one never gets their hires.
    pub(super) host: Option<String>,
    /// Stands in for a field whose row is gone.
    spare: TextEdit,
}

impl CrewRun {
    /// A run that starts over with the words already written.
    pub(super) fn with_answer(answer: TextEdit) -> CrewRun {
        CrewRun { answer, ..CrewRun::default() }
    }

    /// A row's name or job field.
    pub(super) fn field(&mut self, at: usize, job: bool) -> &mut TextEdit {
        match self.people.get_mut(at) {
            Some(p) if job => &mut p.job,
            Some(p) => &mut p.name,
            None => &mut self.spare,
        }
    }

    pub fn to_hire(&self) -> usize {
        self.people.iter().filter(|p| p.to_hire()).count()
    }

    pub fn hired(&self) -> usize {
        self.people.iter().filter(|p| p.hire == Hire::Hired).count()
    }

    /// The people whose hire can be tried again.
    pub fn failed(&self) -> usize {
        self.people.iter().filter(|p| matches!(p.hire, Hire::Failed(_))).count()
    }

    /// Everybody who was not hired.
    pub fn refused(&self) -> usize {
        self.people.iter().filter(|p| matches!(p.hire, Hire::Failed(_) | Hire::Refused(_))).count()
    }

    /// The crew takes nobody that was picked, and a second try cures it for no one.
    pub fn refused_for_good(&self) -> bool {
        !self.people.is_empty() && self.people.iter().all(|p| matches!(p.hire, Hire::Refused(_)))
    }

    /// What keeps two or more people out for the same reason, without their names.
    pub fn shared_refusal(&self) -> Option<String> {
        let mut whys = self.people.iter().filter_map(|p| match &p.hire {
            Hire::Refused(why) => Some(why.replacen(&format!(" hire {}", p.name.text.trim()), " hire", 1)),
            _ => None,
        });
        let first = whys.next()?;
        let mut others = whys.peekable();
        (others.peek().is_some() && others.all(|why| why == first)).then_some(first)
    }

    /// Someone picked has no name yet.
    pub fn unnamed(&self) -> bool {
        self.people.iter().any(|p| p.to_hire() && p.name.text.trim().is_empty())
    }

    /// The faces of the people whose hire is not answered yet.
    pub(super) fn faces_on_the_way(&self) -> impl Iterator<Item = Face> + '_ {
        self.people.iter().filter(|p| matches!(p.hire, Hire::Waiting | Hire::Hiring)).map(|p| p.face)
    }

    /// Someone is hired or on the way, so the answer behind the suggestions is settled.
    pub fn started(&self) -> bool {
        self.running || self.hired() > 0
    }
}

/// Where a refused hire stands, with what its row says. The code is in the log.
pub(super) fn refusal(name: &str, refused: &WsError) -> Hire {
    if let Some(why) = lasting(refused, "hire", name) {
        return Hire::Refused(why);
    }
    Hire::Failed(match refused.code.as_str() {
        "CONFLICT" | "REVISION_CONFLICT" => "Someone else changed your crew. Look again.".to_owned(),
        _ => format!("{name} could not join. Try again."),
    })
}

impl State {
    pub(crate) fn crew_card(&self) -> CrewCard {
        match self.crew.hire_blocked() {
            None => CrewCard::On,
            Some(reason) if self.crew.unavailable.is_some() || self.crew.read_only => CrewCard::Off(reason),
            Some(_) => CrewCard::Loading,
        }
    }

    /// The welcome card that is selected. A host that cannot hire leaves only Code.
    pub(crate) fn first_run_choice(&self) -> WorkspaceMode {
        match self.crew_card() {
            CrewCard::Off(_) => WorkspaceMode::Code,
            CrewCard::Loading | CrewCard::On => self.first_run.crew.choice.unwrap_or(WorkspaceMode::Crew),
        }
    }

    pub(crate) fn choose_first_run(&mut self, mode: WorkspaceMode) {
        if mode == WorkspaceMode::Crew && matches!(self.crew_card(), CrewCard::Off(_)) {
            return;
        }
        self.first_run.crew.choice = Some(mode);
    }

    /// The welcome screen's Continue.
    pub(crate) fn start_first_run(&mut self) {
        match self.first_run_choice() {
            WorkspaceMode::Code => {
                self.first_run.crew.path = Path::Code;
                self.leave_onboarding_step(StepOutcome::Completed);
            }
            WorkspaceMode::Crew if self.crew_card() == CrewCard::On => self.crew_step(Step::Ai),
            WorkspaceMode::Crew => {}
        }
    }

    pub(crate) fn crew_step(&mut self, step: Step) {
        log::info!("[onboarding] Crew step {step:?}");
        self.first_run.crew.path = Path::Crew(step);
        match step {
            Step::Ai => self.onboarding_agents_opened(),
            Step::Meet => {}
            // The registry is read with the link; ask again only if that read failed.
            Step::Apps => {
                self.read_notification_permission(false);
                let acp = &self.session.chat.acp;
                if !acp.mcp_servers_loaded && !acp.mcp_read_pending {
                    self.retry_about_abilities();
                }
                // The phone row needs the administrator's policy. The desktop app reads it
                // nowhere else before Settings opens.
                if self.first_run.remote_policy.is_none() {
                    self.troupe_connect_send(ConnectFetch::NoticePolicy, HttpRequest::get("/health"));
                }
            }
        }
    }

    pub(crate) fn crew_step_back(&mut self) {
        if self.first_run.crew.running {
            return;
        }
        if self.first_run.crew.in_crew {
            // The words go back to Today's field, unless someone was hired from them.
            let mut run = std::mem::take(&mut self.first_run.crew);
            if run.hired() == 0 {
                self.first_run.crew.answer = std::mem::take(&mut run.answer);
            }
            return;
        }
        match self.first_run.crew.path {
            Path::Crew(Step::Apps) => self.crew_step(Step::Meet),
            Path::Crew(Step::Meet) => self.crew_step(Step::Ai),
            // A step Continue is saving the agent for would open over the welcome screen.
            Path::Crew(Step::Ai) if self.first_run.agents_step.meet_after_save => {}
            Path::Crew(Step::Ai) | Path::Code => {
                self.first_run.crew.path = Path::Code;
                self.first_run.step = 0;
            }
        }
    }

    /// "Suggest people", and the send button of Crew's empty Today.
    pub(crate) fn suggest_crew(&mut self) {
        let answer = clip_role_bytes(self.first_run.crew.answer.text.trim()).to_owned();
        if answer.is_empty() || self.first_run.crew.started() {
            return;
        }
        let found = rules::suggest(&answer);
        log::info!("[crew] suggested {} people, matched={}", found.people.len(), found.matched);
        let nina = !self.crew.members.iter().any(|m| m.job == NINA.job);
        let people = nina.then_some(&NINA).into_iter().chain(found.people);
        let host = self.crew_computer();
        let mut taken = self.faces_in_use();
        let run = &mut self.first_run.crew;
        // Someone the user added by hand stays when they change the answer.
        let mut by_hand: Vec<Candidate> =
            std::mem::take(&mut run.people).into_iter().filter(|p| p.person.is_none()).collect();
        // The reason they were refused for may be gone.
        for p in by_hand.iter_mut().filter(|p| matches!(p.hire, Hire::Refused(_))) {
            p.hire = Hire::Idle;
        }
        taken.extend(by_hand.iter().map(|p| p.face));
        run.people = people
            .map(|person| {
                let face = person.face.free(&taken);
                taken.push(face);
                Candidate::suggested(person, face)
            })
            .chain(by_hand)
            .collect();
        run.asked = Some(Asked { answer, matched: found.matched });
        run.host = Some(host);
        if !self.onboarding_shown() {
            self.first_run.crew.in_crew = true;
        }
    }

    /// Back to the question, with the words still in the field.
    pub(crate) fn change_crew_answer(&mut self) {
        if !self.first_run.crew.started() {
            self.first_run.crew.asked = None;
        }
    }

    pub(crate) fn toggle_candidate(&mut self, at: usize) {
        let run = &mut self.first_run.crew;
        if run.running {
            return;
        }
        if let Some(p) = run.people.get_mut(at)
            && p.hire == Hire::Idle
        {
            p.on = !p.on;
        }
    }

    pub(crate) fn add_candidate(&mut self) {
        let mut taken = self.faces_in_use();
        let run = &mut self.first_run.crew;
        if run.running || run.asked.is_none() {
            return;
        }
        taken.extend(run.people.iter().map(|p| p.face));
        run.people.push(Candidate {
            name: TextEdit::new(""),
            job: TextEdit::new(""),
            person: None,
            face: Face::from_seed(crate::ids::random_u64()).free(&taken),
            on: true,
            hire: Hire::Idle,
            id: None,
            suggested: false,
        });
    }

    /// Whether Hire can go out now.
    pub(crate) fn can_hire_people(&self) -> bool {
        let run = &self.first_run.crew;
        !run.running
            && run.to_hire() > 0
            && !run.unnamed()
            && self.crew.hire_blocked().is_none()
            && self.new_hire_agent().is_some()
    }

    /// "Hire N": everyone picked goes in line, one crew write at a time.
    pub(crate) fn hire_people(&mut self) {
        if !self.can_hire_people() {
            return;
        }
        let run = &mut self.first_run.crew;
        for p in run.people.iter_mut().filter(|p| p.to_hire()) {
            p.hire = Hire::Waiting;
            p.suggested = false;
        }
        run.running = true;
        log::info!("[crew] hiring {} people", run.people.iter().filter(|p| p.hire == Hire::Waiting).count());
        self.crew_hire_next();
    }

    /// One refused person's "Try again"; they join the line if others are still going out.
    pub(crate) fn hire_again(&mut self, at: usize) {
        if self.crew.hire_blocked().is_some() || self.new_hire_agent().is_none() {
            return;
        }
        let run = &mut self.first_run.crew;
        let Some(p) = run.people.get_mut(at) else { return };
        if !matches!(p.hire, Hire::Failed(_)) || p.name.text.trim().is_empty() {
            return;
        }
        p.hire = Hire::Waiting;
        p.suggested = false;
        run.running = true;
        self.crew_hire_next();
    }

    /// The link was replaced and took a hire's answer with it: that person is back in line. An
    /// install's answer went with it too, so its row can be pressed again.
    pub(crate) fn crew_hires_relinked(&mut self) {
        self.first_run.crew.setting_up.clear();
        self.first_run.agents_step.busy.clear();
        for p in self.first_run.crew.people.iter_mut().filter(|p| p.hire == Hire::Hiring) {
            log::warn!("[crew] a hire went unanswered: the link was replaced");
            p.hire = Hire::Waiting;
        }
    }

    /// The host answered for its crew on this link, so the line may go on.
    pub(crate) fn crew_hires_view_read(&mut self) {
        self.first_run.crew.stale = false;
    }

    /// Hires are held until the link and the host's crew are back.
    pub(super) fn crew_hires_offline(&self) -> bool {
        let run = &self.first_run.crew;
        run.running && (self.session.status != Status::Live || run.stale)
    }

    /// Sends the next hire in line once nothing else is writing the crew. Runs after each
    /// answer and on every poll, so the line goes on after a busy write or a dropped link.
    /// Whether the page changed, for the poll's redraw.
    pub(crate) fn crew_hire_next(&mut self) -> bool {
        if self.first_run.crew.host.as_ref().is_some_and(|h| *h != self.crew_computer()) {
            log::info!("[crew] another computer opened: its crew gets none of these hires");
            self.first_run.crew = CrewRun::default();
            return true;
        }
        if !self.first_run.crew.running || self.crew_hires_offline() {
            return false;
        }
        let mut changed = false;
        if let CrewCard::Off(reason) = self.crew_card() {
            for p in &mut self.first_run.crew.people {
                if p.hire == Hire::Waiting {
                    p.hire = Hire::Failed(reason.clone());
                    changed = true;
                }
            }
        }
        let busy = self.first_run.crew.people.iter().any(|p| p.hire == Hire::Hiring);
        if busy || self.crew_ui.mutation_pending {
            return changed;
        }
        while let Some(at) = self.first_run.crew.people.iter().position(|p| p.hire == Hire::Waiting) {
            // The fresh crew says whether a hire the link dropped has landed.
            if !self.crew.loaded {
                return changed;
            }
            changed = true;
            let landed = self.first_run.crew.people[at]
                .id
                .as_ref()
                .is_some_and(|id| self.crew.members.iter().any(|m| &m.id == id));
            if !landed {
                if self.send_hire(at) {
                    return true;
                }
                continue;
            }
            self.first_run.crew.people[at].hire = Hire::Hired;
            self.crew_first_hire_landed();
        }
        self.crew_hires_settled();
        true
    }

    /// False when there is no agent to hire them on: they are marked refused.
    fn send_hire(&mut self, at: usize) -> bool {
        let Some(agent) = self.new_hire_agent().map(|a| a.id.clone()) else {
            self.first_run.crew.people[at].hire = Hire::Failed("Set up an AI first.".into());
            return false;
        };
        let run = &self.first_run.crew;
        let p = &run.people[at];
        // Somebody may have joined with this face since it was suggested.
        let mut taken = self.member_faces();
        taken.extend(run.people.iter().enumerate().filter(|(n, _)| *n != at).map(|(_, p)| p.face));
        let face = p.face.free(&taken);
        let name = p.name.text.trim().to_owned();
        let title = p.job.text.trim().to_owned();
        let id = p.id.clone().unwrap_or_else(|| {
            rules::free_id(&name, |id| {
                self.crew.members.iter().any(|m| m.id == id) || run.people.iter().any(|p| p.id.as_deref() == Some(id))
            })
        });
        let job = p.person.map_or_else(|| rules::custom_role(&title), |person| person.role.to_owned());
        let answer = run.asked.as_ref().map_or("", |a| a.answer.as_str());
        let payload = json!({
            "member": {
                "id": id,
                "name": name,
                "title": title,
                "avatar": face.encode(),
                "brain": { "agentId": agent, "model": Value::Null },
            },
            "role": rules::role_text(&job, answer),
        });
        let p = &mut self.first_run.crew.people[at];
        p.hire = Hire::Hiring;
        p.face = face;
        p.id = Some(id.clone());
        self.crew_ui.mutation_pending = true;
        log::info!("[crew] hiring a member from first run");
        self.call(WsRequestType::CrewMemberUpsert, payload, Pending::Crew(Call::Hire(id)));
        true
    }

    pub(super) fn crew_hire_reply(&mut self, id: &str, result: Result<Option<Value>, WsError>) {
        self.crew_ui.mutation_pending = false;
        let at = self
            .first_run
            .crew
            .people
            .iter()
            .position(|p| p.hire == Hire::Hiring && p.id.as_deref() == Some(id));
        match result {
            Ok(view) => {
                if let Some(view) = view {
                    self.crew_watched(view);
                }
                if let Some(at) = at {
                    log::info!("[crew] hired a member from first run");
                    self.first_run.crew.people[at].hire = Hire::Hired;
                    self.crew_first_hire_landed();
                }
            }
            // The hire may have landed: `crew_hire_next` asks the crew before it sends again.
            Err(e) if e.code == CLOSED => {
                log::warn!("[crew] a hire went unanswered: the link closed");
                if let Some(at) = at {
                    self.first_run.crew.people[at].hire = Hire::Waiting;
                    self.first_run.crew.stale = true;
                }
                // A poll goes on once the link and a fresh crew are here.
                self.flush_queued_about_role();
                return;
            }
            Err(e) => {
                log::warn!("[crew] a hire was refused: {}: {}", e.code, e.message);
                if let Some(at) = at {
                    let p = &mut self.first_run.crew.people[at];
                    let other = (e.code == "VALIDATION_ERROR" && !p.suggested).then(|| suggested_id(&e.message)).flatten();
                    p.hire = if other.is_some() { Hire::Waiting } else { refusal(p.name.text.trim(), &e) };
                    p.suggested |= other.is_some();
                    // Refused is not hired, so a retry may take another id.
                    p.id = other;
                }
            }
        }
        self.flush_queued_about_role();
        self.crew_hire_next();
    }

    /// Records that first run is done, once.
    fn mark_onboarded(&mut self) {
        if self.settings.get("onboardingCompletedAt").as_str().is_none() {
            self.set_setting("onboardingCompletedAt", json!(model::snapshots::iso(crate::editor_host::epoch_ms())));
        }
    }

    /// The first member landed: onboarding stays away from now on, though its last step is
    /// still open.
    fn crew_first_hire_landed(&mut self) {
        if self.onboarding_shown() {
            self.mark_onboarded();
        }
    }

    /// Nobody is left in line. Everyone hired moves on; a refusal stays on screen.
    fn crew_hires_settled(&mut self) {
        let run = &mut self.first_run.crew;
        run.running = false;
        let failed = run.refused();
        log::info!("[crew] hires settled: {} hired, {failed} refused", run.hired());
        if failed == 0 {
            self.leave_meet();
        }
    }

    /// Meet's way on: apps in first run, Today inside Crew.
    pub(crate) fn leave_meet(&mut self) {
        let run = &self.first_run.crew;
        if run.running || run.hired() == 0 {
            return;
        }
        if run.in_crew {
            self.first_run.crew = CrewRun::default();
        } else if run.path == Path::Crew(Step::Meet) {
            self.crew_step(Step::Apps);
        }
    }

    /// "Open Crew" and "Set up later": first run ends in Crew's Today.
    pub(crate) fn finish_crew_first_run(&mut self) {
        if !self.onboarding_shown() || self.first_run.crew.running {
            return;
        }
        log::info!("[onboarding] Completed: landing=Crew hired={}", self.first_run.crew.hired());
        self.mark_onboarded();
        self.first_run.latched = Some(Decision::Skip);
        self.first_run.crew = CrewRun::default();
        // An AI they set up on the way may still be on its way to the computer. They moved on.
        self.first_run.agents_step.sign_in_after_save = None;
        self.switch_workspace(WorkspaceMode::Crew);
        self.open_crew_page(CrewPage::Today);
    }

    /// "Add apps": the apps page is in Settings, over Crew.
    pub(crate) fn finish_crew_for_apps(&mut self) {
        self.finish_crew_first_run();
        self.open_settings(Some(crate::settings_mcp::PAGE));
    }

    /// "Approve from my phone": the remote access setup, over Crew.
    pub(crate) fn finish_crew_for_phone(&mut self) {
        self.finish_crew_first_run();
        self.remote_access_setup_open(crate::remote_access_setup::Source::Resume, None);
    }
}
