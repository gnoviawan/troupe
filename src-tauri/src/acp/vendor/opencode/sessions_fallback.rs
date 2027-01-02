//! A chat the host reopens on a model or mode OpenCode no longer has. OpenCode
//! keeps that value on the session, and the next turn fails or hangs. The
//! session moves to the value a new session in its folder starts with.

use std::collections::{HashMap, HashSet, VecDeque};

use serde_json::{json, Value};

use super::super::{call, fail, list, text, ASK_MODE, INTERNAL};
use super::is_gone_choice;
use crate::logging::redact_session_id;

const CHOICES: [&str; 2] = ["model", "mode"];

fn option<'a>(result: &'a Value, id: &str) -> Option<&'a Value> {
    list(result, "configOptions")
        .iter()
        .find(|o| text(o, "id") == Some(id))
}

fn current<'a>(result: &'a Value, id: &str) -> Option<&'a str> {
    text(option(result, id)?, "currentValue")
}

fn offers(result: &Value, id: &str, value: &str) -> bool {
    let Some(option) = option(result, id) else {
        return false;
    };
    let is = |entry: &Value| text(entry, "value") == Some(value);
    list(option, "options")
        .iter()
        .any(|entry| is(entry) || list(entry, "options").iter().any(is))
}

/// The choices whose value the session does not offer.
fn stale(result: &Value) -> VecDeque<&'static str> {
    CHOICES
        .into_iter()
        .filter(|id| {
            current(result, id)
                .is_some_and(|now| now != super::super::ASK_MODE && !offers(result, id, now))
        })
        .collect()
}

#[derive(Clone, Copy)]
enum Step {
    /// OpenCode reads its catalog again before it refuses.
    Try(&'static str),
    Probe,
    Set(&'static str),
    /// A new session of a chat that asked first.
    Keep,
}

struct Mend {
    session: String,
    cwd: String,
    reply: Value,
    left: VecDeque<&'static str>,
    gone: VecDeque<&'static str>,
    defaults: Value,
    step: Step,
}

/// What becomes of a frame from the process.
#[derive(Default)]
pub(super) struct Passed {
    pub(super) host: Option<Value>,
    pub(super) agent: Vec<Value>,
}

#[derive(Default)]
pub(super) struct Fallback {
    next: u64,
    /// Reopens to look at, by request id: session and folder.
    watched: HashMap<String, (String, String)>,
    /// New sessions that must ask first, by request id.
    guarded: HashSet<String>,
    mends: HashMap<String, Mend>,
    /// Throwaway sessions, whose updates nobody reads.
    probes: HashSet<String>,
    dropped: HashSet<String>,
}

impl Fallback {
    pub(super) fn watch(&mut self, id: String, session: &str, cwd: &str) {
        self.watched
            .insert(id, (session.to_string(), cwd.to_string()));
    }

    /// The new session that request `id` opens must start in [`ASK_MODE`].
    pub(super) fn guard(&mut self, id: String) {
        self.guarded.insert(id);
    }

    fn keep(&mut self, passed: &mut Passed, reply: Value) {
        let Some(session) = text(&reply["result"], "sessionId").map(str::to_string) else {
            passed.host = Some(reply);
            return;
        };
        if current(&reply["result"], "mode") == Some(ASK_MODE) {
            passed.host = Some(reply);
            return;
        }
        let mend = Mend {
            session,
            cwd: String::new(),
            reply,
            left: VecDeque::new(),
            gone: VecDeque::new(),
            defaults: Value::Null,
            step: Step::Keep,
        };
        self.set(passed, mend, Step::Keep, "mode", ASK_MODE);
    }

    fn ask(&mut self, passed: &mut Passed, method: &str, params: Value) -> String {
        self.next += 1;
        let id = json!(format!("troupe-opencode-mend-{}", self.next));
        let key = id.to_string();
        passed.agent.push(call(id, method, params));
        key
    }

    fn set(&mut self, passed: &mut Passed, mut mend: Mend, step: Step, id: &str, value: &str) {
        let params = json!({ "sessionId": mend.session, "configId": id, "value": value });
        let asked = self.ask(passed, "session/set_config_option", params);
        mend.step = step;
        self.mends.insert(asked, mend);
    }

    fn advance(&mut self, passed: &mut Passed, mut mend: Mend) {
        if let Some(id) = mend.left.pop_front() {
            let now = current(&mend.reply["result"], id)
                .unwrap_or_default()
                .to_string();
            return self.set(passed, mend, Step::Try(id), id, &now);
        }
        if !mend.gone.is_empty() && mend.defaults.is_null() {
            let params = json!({ "cwd": mend.cwd, "mcpServers": [] });
            let asked = self.ask(passed, "session/new", params);
            mend.step = Step::Probe;
            self.mends.insert(asked, mend);
            return;
        }
        while let Some(id) = mend.gone.pop_front() {
            if let Some(value) = current(&mend.defaults, id).map(str::to_string) {
                return self.set(passed, mend, Step::Set(id), id, &value);
            }
        }
        passed.host = Some(mend.reply);
    }

    pub(super) fn pass(&mut self, frame: Value) -> Passed {
        let mut passed = Passed::default();
        if frame.get("method").is_some() {
            let session = text(&frame["params"], "sessionId").unwrap_or_default();
            if !self.probes.contains(session) {
                passed.host = Some(frame);
            }
            return passed;
        }
        let id = frame.get("id").map(Value::to_string).unwrap_or_default();
        if self.dropped.remove(&id) {
            return passed;
        }
        if self.guarded.remove(&id) {
            self.keep(&mut passed, frame);
            return passed;
        }
        if let Some((session, cwd)) = self.watched.remove(&id) {
            let left = stale(&frame["result"]);
            if !left.is_empty() {
                let mend = Mend {
                    session,
                    cwd,
                    reply: frame,
                    left,
                    gone: VecDeque::new(),
                    defaults: Value::Null,
                    step: Step::Probe,
                };
                self.advance(&mut passed, mend);
                return passed;
            }
        }
        let Some(mut mend) = self.mends.remove(&id) else {
            passed.host = Some(frame);
            return passed;
        };
        let name = redact_session_id(&mend.session);
        let result = &frame["result"];
        let error = frame
            .get("error")
            .map(|error| text(error, "message").unwrap_or_default());
        if matches!(mend.step, Step::Keep) && current(result, "mode") != Some(ASK_MODE) {
            log::warn!("[acp-opencode] the new session {name} did not take the asking mode");
            let asked = self.ask(
                &mut passed,
                "session/delete",
                json!({ "sessionId": mend.session }),
            );
            self.dropped.insert(asked);
            passed.host = Some(fail(
                mend.reply["id"].clone(),
                INTERNAL,
                "OpenCode could not continue this chat in the Ask first mode.",
            ));
            return passed;
        }
        match (mend.step, error) {
            (Step::Probe, _) => match text(result, "sessionId") {
                Some(probe) => {
                    self.probes.insert(probe.to_string());
                    let asked =
                        self.ask(&mut passed, "session/delete", json!({ "sessionId": probe }));
                    self.dropped.insert(asked);
                    mend.defaults = result.clone();
                }
                None => {
                    log::warn!("[acp-opencode] no defaults to mend chat {name} with");
                    mend.gone.clear();
                }
            },
            (step, None) => {
                let held = &mut mend.reply["result"];
                if result["configOptions"].is_array() {
                    held["configOptions"] = result["configOptions"].clone();
                }
                if let Some(mode) = current(result, "mode") {
                    if held["modes"].is_object() {
                        held["modes"]["currentModeId"] = json!(mode);
                    }
                }
                if let Step::Set(choice) = step {
                    log::warn!(
                        "[acp-opencode] chat {name} had a {choice} OpenCode no longer offers; it takes the default"
                    );
                }
            }
            (Step::Try(choice), Some(error)) => {
                if is_gone_choice(error) {
                    mend.gone.push_back(choice);
                }
            }
            (Step::Keep, Some(_)) => {}
            (Step::Set(choice), Some(_)) => {
                log::warn!("[acp-opencode] chat {name} did not take the default {choice}");
            }
        }
        self.advance(&mut passed, mend);
        passed
    }
}
