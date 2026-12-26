//! Looks and ideas as Crew clients read and change them. A look is an
//! automation in a member's scope that watches an app and holds one `look`
//! node; its schedule, what it saw and its runs are the automation engine's.

use serde::Serialize;
use serde_json::Value;

use super::events::{day_start, AppItems, EventTrigger};
use super::initiative::{
    holding, topic_key, Answer, Facts, Hire, Holding, Hours, Idea, IdeaState, Level, Settings,
    SettingsChange, StartOutcome, MAX_LOOKS_PER_MEMBER,
};
use super::model::{
    Automation, AutomationId, Edge, EdgeSource, Graph, Node, NodeId, NodeSpec, Port, Purpose,
    RunId, RunStatus, Trigger,
};
use super::routines::RoutineRef;
use super::scope::Scope;
use super::service::{AutomationService, ServiceError, ServiceResult};
use super::store::{EndedLook, IdeaRefusal};

const LOOK_NODE: &str = "look";
const LAST_LOOKS: usize = 5;
/// Answered ideas are shown this long.
const ANSWERED_SHOWN_MS: i64 = 7 * 24 * 60 * 60 * 1000;
/// The most ideas shown of one member; every open one is among them.
const MAX_IDEAS_SHOWN: usize = 20;

/// That the host starts nothing for a member now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Paused {
    /// `None` until a person ends it.
    pub until: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberInitiative {
    pub member_id: String,
    /// 0 until a person sets anything.
    pub revision: u64,
    pub level: Level,
    pub every_ms: u64,
    pub hours: Hours,
    pub stop_at_percent: u8,
    pub max_looks_per_day: u32,
    pub max_acts_per_day: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub looks: Vec<CrewLook>,
    pub looks_today: u32,
    pub last_looks: Vec<LookRun>,
    pub muted_topics: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holding: Option<Holding>,
    /// It could act, and only suggests since a person said no twice in a row.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dropped_back: Option<DroppedBack>,
    /// The plan could not be read last time; only the daily limit counts.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub plan_unknown: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct DroppedBack {
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrewLook {
    pub id: AutomationId,
    pub member_id: String,
    pub revision: u64,
    pub enabled: bool,
    pub label: String,
    /// The `app_items` object without the fields the member's settings hold.
    pub source: Value,
    /// The last check of the app failed.
    pub failing: bool,
    /// The last check that worked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_checked_at: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LookOutcome {
    Ideas,
    NoIdeas,
    Skipped,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LookRun {
    pub run_id: RunId,
    pub look_id: AutomationId,
    pub at: i64,
    pub outcome: LookOutcome,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub ideas: u32,
}

impl From<EndedLook> for LookRun {
    fn from(look: EndedLook) -> Self {
        let outcome = match look.status {
            RunStatus::Succeeded if look.ideas > 0 => LookOutcome::Ideas,
            RunStatus::Succeeded => LookOutcome::NoIdeas,
            RunStatus::Failed => LookOutcome::Failed,
            RunStatus::Running | RunStatus::Skipped | RunStatus::Cancelled => LookOutcome::Skipped,
        };
        Self {
            run_id: look.run_id,
            look_id: look.look_id,
            at: look.at,
            outcome,
            reason: look.reason,
            ideas: look.ideas,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrewIdea {
    pub id: String,
    pub member_id: String,
    pub title: String,
    pub text: String,
    pub why: String,
    pub topic: String,
    pub source: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub state: IdeaState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answered_at: Option<i64>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub edited: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat_id: Option<String>,
    /// The member started it by itself.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub by_member: bool,
}

impl From<Idea> for CrewIdea {
    fn from(idea: Idea) -> Self {
        let runs = matches!(idea.state, IdeaState::Starting | IdeaState::Started);
        Self {
            id: idea.id,
            member_id: idea.hire.member.to_string(),
            title: idea.body.title,
            text: idea.body.text,
            why: idea.body.why,
            topic: idea.topic,
            source: idea.body.source,
            created_at: idea.created_at,
            expires_at: idea.expires_at,
            state: idea.state,
            answered_at: idea.answered_at,
            edited: idea.body.edited,
            chat_id: idea.body.chat_id,
            by_member: runs && idea.body.by_member,
        }
    }
}

fn look_graph() -> ServiceResult<Graph> {
    let id = NodeId::parse(LOOK_NODE).map_err(|error| ServiceError::Internal(error.to_string()))?;
    Ok(Graph {
        nodes: vec![Node {
            id: id.clone(),
            label: "Look".to_string(),
            spec: NodeSpec::Look {},
        }],
        edges: vec![Edge {
            from: EdgeSource::Trigger,
            port: Port::Out,
            to: id,
        }],
    })
}

/// Whether `graph` is the trigger and one `look` node, all that a look is.
pub(super) fn is_look_graph(graph: &Graph) -> bool {
    let ([node], [edge]) = (graph.nodes.as_slice(), graph.edges.as_slice()) else {
        return false;
    };
    matches!(node.spec, NodeSpec::Look {})
        && edge.from == EdgeSource::Trigger
        && edge.port == Port::Out
        && edge.to == node.id
}

/// `source` as clients write it: how often and when come from the settings.
fn source_view(source: &AppItems) -> Value {
    let mut value =
        serde_json::to_value(EventTrigger::AppItems(source.clone())).unwrap_or(Value::Null);
    if let Some(fields) = value.as_object_mut() {
        fields.remove("every_ms");
        fields.remove("active_hours");
    }
    value
}

impl AutomationService {
    /// The settings of `hire`, its looks and how they went.
    pub fn member_initiative(
        &self,
        hire: &Hire,
        paused: Option<Paused>,
    ) -> ServiceResult<MemberInitiative> {
        let store = self.engine().store();
        let stored = store.initiative(hire)?;
        let looks = store.looks(hire)?;
        let now_ms = self.engine().now_ms();
        let day = day_start(stored.settings.hours.tz(), now_ms);
        let counted = store.look_facts(hire, day, None, now_ms)?;
        let plan = self.engine().last_plan_read(hire);
        let on = stored.settings.level != Level::Quiet;
        let held = holding(
            &stored.settings,
            &Facts {
                now_ms,
                looks_on: looks.iter().any(Automation::armed),
                agent_unsupported: on && self.engine().agent_unsupported(hire),
                paused: paused.is_some(),
                paused_until: paused.and_then(|paused| paused.until),
                looks_today: counted.looks_today,
                open_ideas: counted.open_ideas,
                failures: stored.failures,
                failed_on: stored.failed_on,
                plan_used: plan.flatten(),
            },
        );
        let Settings {
            level,
            every_ms,
            hours,
            stop_at_percent,
            max_looks_per_day,
            max_acts_per_day,
            model,
        } = stored.settings;
        Ok(MemberInitiative {
            member_id: hire.member.to_string(),
            revision: stored.revision,
            level,
            every_ms,
            hours,
            stop_at_percent,
            max_looks_per_day,
            max_acts_per_day,
            model,
            looks: looks
                .iter()
                .map(|look| self.look_view(hire, look))
                .collect::<ServiceResult<_>>()?,
            looks_today: counted.looks_today,
            last_looks: store
                .ended_looks(hire, LAST_LOOKS)?
                .into_iter()
                .map(LookRun::from)
                .collect(),
            muted_topics: store.muted_topics(hire)?,
            holding: held.filter(|_| on),
            dropped_back: stored.dropped_back_at.map(|at| DroppedBack { at }),
            plan_unknown: on && plan == Some(None),
        })
    }

    pub fn look_view(&self, hire: &Hire, look: &Automation) -> ServiceResult<CrewLook> {
        let store = self.engine().store();
        Ok(CrewLook {
            id: look.id.clone(),
            member_id: hire.member.to_string(),
            revision: look.revision,
            enabled: look.enabled,
            label: look.name.clone(),
            source: look.event().map_or(Value::Null, source_view),
            // A look that is off checks nothing.
            failing: look.armed() && store.event_state(&look.id)?.failing,
            last_checked_at: store.last_check(&look.id)?,
        })
    }

    /// The ideas of `hire` a person can answer or answered lately, newest
    /// first.
    pub fn member_ideas(&self, hire: &Hire) -> ServiceResult<Vec<CrewIdea>> {
        let since = self.engine().now_ms() - ANSWERED_SHOWN_MS;
        let ideas = self.engine().store().ideas(hire, since, MAX_IDEAS_SHOWN)?;
        Ok(ideas.into_iter().map(CrewIdea::from).collect())
    }

    /// Changes the settings of `hire`. Going quiet stops a look that thinks.
    pub fn set_initiative(
        &self,
        hire: &Hire,
        base_revision: u64,
        change: SettingsChange,
    ) -> ServiceResult<()> {
        let change = change.checked()?;
        let store = self.engine().store();
        let saved = store.set_initiative(hire, base_revision, change, self.engine().now_ms())?;
        if saved.settings.level == Level::Quiet {
            self.stop_looks(hire)?;
        }
        log::info!(
            "[Automation] initiative of {} saved at revision {} ({:?})",
            hire.member,
            saved.revision,
            saved.settings.level
        );
        self.initiative_changed(hire);
        Ok(())
    }

    /// Stops the looks of `hire` that run now.
    pub fn stop_looks(&self, hire: &Hire) -> ServiceResult<()> {
        for look in self.engine().store().look_ids(hire)? {
            self.engine().cancel_automation(&look);
        }
        Ok(())
    }

    /// Makes or changes a look of `hire`; a change stops its run. The app is
    /// asked first when the look will be on and did not watch the same list
    /// before.
    pub async fn save_look(
        &self,
        hire: &Hire,
        change: Option<RoutineRef>,
        enabled: Option<bool>,
        source: AppItems,
    ) -> ServiceResult<Automation> {
        let scope = Scope::member_key(&hire.member);
        let now = self.engine().now_ms();
        let store = self.engine().store();
        let current = match &change {
            None => None,
            Some(RoutineRef { id, base_revision }) => {
                let look = store
                    .looks(hire)?
                    .into_iter()
                    .find(|look| look.id == *id)
                    .ok_or_else(|| ServiceError::NotFound(format!("look {id}")))?;
                if look.revision != *base_revision {
                    return Err(ServiceError::RevisionConflict {
                        current: look.revision,
                    });
                }
                Some(look)
            }
        };
        let known = current.as_ref().is_some_and(|look| {
            look.enabled
                && look
                    .event()
                    .is_some_and(|before| before.same_source(&source))
        });
        let on = enabled.unwrap_or_else(|| current.as_ref().is_none_or(|look| look.enabled));
        let app = self.engine().mcp().server(&scope, &source.server_id);
        let app = app.map_or_else(|| source.server_id.clone(), |server| server.name.clone());

        let mut look = current.unwrap_or_else(|| Automation::new(scope, String::new(), now));
        if change.is_some() {
            look.revision += 1;
        }
        look.approved_revision = Some(look.revision);
        look.name = format!("{app} · {}", source.tool);
        look.purpose = Purpose::Look;
        look.graph = look_graph()?;
        look.trigger = Trigger::Event {
            event: EventTrigger::AppItems(source.clone()),
        };
        let issues = super::graph::validate(&look);
        if !issues.is_empty() {
            return Err(ServiceError::HasIssues(issues));
        }
        if on && !known {
            self.check_app(&hire.member, &source).await?;
        }
        let base = change.map(|change| change.base_revision);
        let saved = store
            .save_look(hire, &look, base, enabled, self.engine().now_ms())?
            .ok_or_else(|| {
                ServiceError::InvalidInput(format!(
                    "a member can have at most {MAX_LOOKS_PER_MEMBER} looks"
                ))
            })?;
        log::info!(
            "[Automation] look {} of {} saved at revision {}",
            saved.id,
            hire.member,
            saved.revision
        );
        if base.is_some() {
            self.engine().cancel_automation(&saved.id);
        }
        self.changed(&saved);
        Ok(saved)
    }

    /// Deletes a look that is still at `revision` and cancels its run. One
    /// already deleted answers like the first time.
    pub fn delete_look(&self, id: &AutomationId, revision: u64) -> ServiceResult<()> {
        let store = self.engine().store();
        store
            .member_scope_of(id, Purpose::Look)?
            .ok_or_else(|| ServiceError::NotFound(format!("look {id}")))?;
        let Some(look) = store.get(id)? else {
            return Ok(());
        };
        match self.delete_loaded(&look, Some(revision)) {
            Err(ServiceError::NotFound(_)) => Ok(()),
            result => result,
        }
    }

    pub fn answer_idea(&self, id: &str, answer: Answer) -> Result<Idea, IdeaRefusal> {
        let now = self.engine().now_ms();
        self.idea_changed(self.engine().store().answer_idea(id, answer, now))
    }

    /// Takes a waiting idea for a start; see [`Self::end_start`].
    pub fn claim_idea(&self, id: &str, text: Option<String>) -> Result<Idea, IdeaRefusal> {
        let now = self.engine().now_ms();
        self.idea_changed(self.engine().store().claim_idea(id, text, now))
    }

    /// Ends the start of an idea: it was sent, or waits again.
    pub fn end_start(&self, id: &str, outcome: StartOutcome) -> Result<Idea, IdeaRefusal> {
        let now = self.engine().now_ms();
        self.idea_changed(self.engine().store().end_start(id, outcome, now))
    }

    /// Takes a waiting idea for a start by its member; `None` when it may not
    /// start it now. See [`Self::end_start`].
    pub fn claim_act(&self, id: &str) -> Result<Option<Idea>, IdeaRefusal> {
        let claimed = self
            .engine()
            .store()
            .claim_act(id, self.engine().now_ms())?;
        if let Some(idea) = &claimed {
            self.initiative_changed(&idea.hire);
        }
        Ok(claimed)
    }

    /// Makes a start whose member's own never reached the chat the person's.
    pub fn take_over_start(&self, id: &str) -> Result<Idea, IdeaRefusal> {
        let now = self.engine().now_ms();
        self.idea_changed(self.engine().store().take_over_start(id, now))
    }

    /// Notes how something `hire` started by itself ended: whether a person
    /// stopped it or refused what it asked.
    pub fn act_ended(&self, hire: &Hire, refused: bool) -> ServiceResult<()> {
        let now = self.engine().now_ms();
        if self.engine().store().act_ended(hire, refused, now)? {
            log::info!("[Automation] {} only suggests again", hire.member);
            self.initiative_changed(hire);
        }
        Ok(())
    }

    pub fn unmute_topic(&self, hire: &Hire, topic: &str) -> ServiceResult<()> {
        if self
            .engine()
            .store()
            .unmute_topic(hire, &topic_key(topic))?
        {
            self.initiative_changed(hire);
        }
        Ok(())
    }

    fn idea_changed(&self, changed: Result<Idea, IdeaRefusal>) -> Result<Idea, IdeaRefusal> {
        if let Ok(idea) = &changed {
            self.initiative_changed(&idea.hire);
        }
        changed
    }

    fn initiative_changed(&self, hire: &Hire) {
        self.engine().notify(&Scope::member_key(&hire.member), None);
    }
}
