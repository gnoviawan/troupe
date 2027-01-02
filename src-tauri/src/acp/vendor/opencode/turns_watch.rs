//! Whether OpenCode works outside an ACP prompt. OpenCode sends no end
//! event. A steer with an image that has no data tells: an idle session
//! answers `promptRequired`, and a busy one refuses the image before it
//! takes anything in.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::{text, Ctx, Out};

pub(super) const STEER: &str = "_session/steering";

/// The waits of this stage.
#[derive(Clone, Copy)]
pub(super) struct Times {
    /// Quiet before the first probe.
    pub settle: Duration,
    /// Between probes while busy.
    pub poll: Duration,
    /// Longest gap between probes.
    pub poll_max: Duration,
    /// How long work may take to show, with and without the probe.
    pub start: Duration,
    pub start_blind: Duration,
    /// Without the probe: quiet after a reply, and after anything else.
    pub quiet_text: Duration,
    pub quiet: Duration,
    /// Without the probe: quiet with an open call or request.
    pub stale: Duration,
    /// How often the driver hears that work goes on.
    pub beat: Duration,
    /// A probe that takes longer is given up.
    pub probe_limit: Duration,
}

impl Default for Times {
    fn default() -> Self {
        Self {
            settle: Duration::from_millis(400),
            poll: Duration::from_millis(700),
            poll_max: Duration::from_secs(3),
            start: Duration::from_secs(2),
            start_blind: Duration::from_secs(10),
            quiet_text: Duration::from_secs(8),
            quiet: Duration::from_secs(20),
            stale: Duration::from_secs(600),
            beat: Duration::from_secs(10),
            probe_limit: Duration::from_secs(5),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Seen {
    Busy,
    Idle,
    Unknown,
}

pub(super) fn probe(ctx: &mut Ctx, out: &mut Out, session: &str) -> Value {
    ctx.ask(
        out,
        STEER,
        json!({ "sessionId": session, "prompt": [{ "type": "image", "data": "", "mimeType": "image/png" }] }),
    )
}

pub(super) fn read_probe(frame: &Value) -> Seen {
    if text(&frame["result"], "outcome") == Some("promptRequired") {
        return Seen::Idle;
    }
    let error = &frame["error"];
    let refused = error["code"] == json!(-32602)
        && text(error, "message").is_some_and(|m| m.contains("image content has no data"));
    if refused {
        Seen::Busy
    } else {
        Seen::Unknown
    }
}

/// What an update of the root session says of its work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Sign {
    Text,
    Thought,
    Tool,
    Retry(Option<Duration>),
    Compacting,
    /// A retry or a compaction ended.
    Settled,
    /// A goal, mode or option changed.
    Effect,
    None,
}

impl Sign {
    pub(super) fn of(update: &Value) -> Self {
        let meta = &update["_meta"];
        match text(update, "sessionUpdate").unwrap_or_default() {
            "agent_message_chunk" => Self::Text,
            "agent_thought_chunk" => Self::Thought,
            "tool_call" | "tool_call_update" => Self::Tool,
            "compaction_summary_chunk" => Self::Compacting,
            "compaction_update" => compaction(text(update, "status")),
            "current_mode_update" | "config_option_update" => Self::Effect,
            "session_info_update" => {
                if let Some(retry) = meta.get("opencode/retry") {
                    if retry.is_null() {
                        Self::Settled
                    } else {
                        Self::Retry(until(text(retry, "nextRetryAt")))
                    }
                } else if meta["opencode/compaction"].is_object() {
                    compaction(text(&meta["opencode/compaction"], "status"))
                } else if meta.get("opencode/goal").is_some() {
                    Self::Effect
                } else {
                    Self::None
                }
            }
            _ => Self::None,
        }
    }

    /// The model or a tool is at work.
    pub(super) fn works(self) -> bool {
        matches!(
            self,
            Self::Text | Self::Thought | Self::Tool | Self::Retry(_) | Self::Compacting
        )
    }
}

fn compaction(status: Option<&str>) -> Sign {
    match status {
        Some("started" | "in_progress") => Sign::Compacting,
        _ => Sign::Settled,
    }
}

fn until(at: Option<&str>) -> Option<Duration> {
    let at = chrono::DateTime::parse_from_rfc3339(at?).ok()?;
    let left = at
        .signed_duration_since(chrono::Utc::now())
        .to_std()
        .unwrap_or_default();
    Some(left.min(Duration::from_secs(16 * 60)))
}

/// One stretch of work outside an ACP prompt.
pub(super) struct Watch {
    pub last: Instant,
    /// Output came in this stretch.
    pub output: bool,
    pub effect: bool,
    /// The probe saw the session busy.
    pub busy: bool,
    /// Work is expected until then.
    expect: Option<Instant>,
    after_text: bool,
    hold_until: Option<Instant>,
    compacting: bool,
    next: Instant,
    gap: Duration,
    /// The probe under way, when it left, and whether output came since.
    asked: Option<(Value, Instant, bool)>,
    idle: bool,
    pub beat: Instant,
}

impl Watch {
    pub(super) fn new(now: Instant, times: &Times, probing: bool, expect: bool) -> Self {
        let start = if probing {
            times.start
        } else {
            times.start_blind
        };
        Self {
            last: now,
            output: false,
            effect: false,
            busy: false,
            expect: expect.then(|| now + start),
            after_text: false,
            hold_until: None,
            compacting: false,
            next: if expect { now } else { now + times.settle },
            gap: times.poll,
            asked: None,
            idle: false,
            beat: now + times.beat,
        }
    }

    pub(super) fn expect(&mut self, now: Instant, times: &Times, probing: bool) {
        let start = if probing {
            times.start
        } else {
            times.start_blind
        };
        self.expect = Some(now + start);
        self.busy = false;
        self.idle = false;
        self.gap = times.poll;
        self.next = now + times.settle.min(start) / 2;
        if let Some(asked) = &mut self.asked {
            asked.2 = true;
        }
    }

    /// Do not wait for work that has not begun.
    pub(super) fn expect_none(&mut self) {
        self.expect = None;
    }

    /// The user added to this work: give it time to show.
    pub(super) fn nudged(&mut self, now: Instant, times: &Times) {
        self.last = now;
        self.after_text = false;
        self.idle = false;
        self.gap = times.poll;
        self.next = now + times.settle;
        if let Some(asked) = &mut self.asked {
            asked.2 = true;
        }
    }

    pub(super) fn saw(&mut self, sign: Sign, now: Instant, times: &Times) {
        match sign {
            Sign::None => return,
            Sign::Settled if !self.output => return,
            Sign::Effect => {
                self.effect = true;
                return;
            }
            _ => {}
        }
        self.output = true;
        self.expect = None;
        self.last = now;
        self.idle = false;
        self.after_text = sign == Sign::Text;
        self.hold_until = match sign {
            Sign::Retry(wait) => Some(now + wait.unwrap_or(times.quiet)),
            _ => None,
        };
        self.compacting = sign == Sign::Compacting;
        self.gap = times.poll;
        self.next = now + times.settle;
        if let Some(asked) = &mut self.asked {
            asked.2 = true;
        }
    }

    pub(super) fn asks(&self, id: &Value) -> bool {
        self.asked.as_ref().is_some_and(|(asked, ..)| asked == id)
    }

    pub(super) fn due(&self, now: Instant) -> bool {
        self.asked.is_none() && !self.idle && self.next <= now
    }

    pub(super) fn sent(&mut self, id: Value, now: Instant) {
        self.asked = Some((id, now, false));
    }

    pub(super) fn overdue(&self, now: Instant, times: &Times) -> bool {
        self.asked
            .as_ref()
            .is_some_and(|(_, at, _)| *at + times.probe_limit <= now)
    }

    pub(super) fn forget_probe(&mut self) {
        self.asked = None;
    }

    pub(super) fn answer(&mut self, seen: Seen, now: Instant, times: &Times) {
        let Some((_, sent, late)) = self.asked.take() else {
            return;
        };
        let now = now.max(sent);
        match seen {
            Seen::Busy => {
                self.busy = true;
                self.expect = None;
                self.next = now + self.gap;
                self.gap = (self.gap * 3 / 2).min(times.poll_max);
            }
            Seen::Idle if late => self.next = now + times.settle / 2,
            Seen::Idle => match self.expect {
                Some(until) if until > now => self.next = (now + times.settle).min(until),
                _ => self.idle = true,
            },
            Seen::Unknown => {}
        }
    }

    fn blind_end(&self, times: &Times, blocked: bool) -> Instant {
        if let Some(until) = self.expect {
            return until;
        }
        if blocked || self.compacting {
            return self.last + times.stale;
        }
        let quiet = if self.after_text {
            times.quiet_text
        } else {
            times.quiet
        };
        self.hold_until.map_or(self.last, |at| at.max(self.last)) + quiet
    }

    /// Whether the work is over. `blocked`: a call or request is open.
    pub(super) fn over(&self, now: Instant, times: &Times, probing: bool, blocked: bool) -> bool {
        if probing {
            self.idle
        } else {
            self.blind_end(times, blocked) <= now
        }
    }

    pub(super) fn deadline(&self, times: &Times, probing: bool, blocked: bool) -> Instant {
        let at = if !probing {
            self.blind_end(times, blocked)
        } else if let Some((_, at, _)) = &self.asked {
            *at + times.probe_limit
        } else if self.idle {
            self.last
        } else {
            self.next
        };
        at.min(self.beat)
    }
}
