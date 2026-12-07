//! What the run inspector and its approval card read (`canvas/run/RunInspector.tsx`,
//! `AutomationApprovalCard.tsx`, `AutomationRunDetail.tsx`'s `approvalMessage` and the
//! `parseApprovalOutput` of `lib/automation-wire.ts`), and the Secrets dialog's names
//! (`AutomationSecretsDialog.tsx`). Pure.

use std::collections::BTreeSet;

use serde_json::Value;

use super::format::{Tone, format_date_time, format_duration};
use super::run::Overlay;
use super::types::{NodeKind, Run, Step, StepStatus};

/// `ApprovalDecision`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Approved,
    Rejected,
    TimedOut,
}

impl Decision {
    fn parse(s: &str) -> Option<Decision> {
        match s {
            "approved" => Some(Decision::Approved),
            "rejected" => Some(Decision::Rejected),
            "timed_out" => Some(Decision::TimedOut),
            _ => None,
        }
    }

    /// `DECISION_PRESENTATION`.
    pub fn presentation(self) -> (&'static str, Tone) {
        match self {
            Decision::Approved => ("Approved", Tone::Success),
            Decision::Rejected => ("Rejected", Tone::Destructive),
            Decision::TimedOut => ("Timed out", Tone::Destructive),
        }
    }
}

/// An approval step's output: its rendered message, and the decision once there is one.
#[derive(Clone, Debug, PartialEq)]
pub struct ApprovalOutput {
    pub message: String,
    pub decided: Option<(Decision, f64)>,
}

/// `parseApprovalOutput`: none when the output has another shape, so a mismatch hides the
/// approval detail instead of failing the step.
pub fn approval_output(output: &Value) -> Option<ApprovalOutput> {
    let o = output.as_object()?;
    let message = o.get("message")?.as_str()?.to_owned();
    let Some(decision) = o.get("decision") else {
        return Some(ApprovalOutput {
            message,
            decided: None,
        });
    };
    let decision = Decision::parse(decision.as_str()?)?;
    let at = o.get("decided_at")?.as_f64()?;
    Some(ApprovalOutput {
        message,
        decided: Some((decision, at)),
    })
}

/// `approvalMessage`: the parked step's message; none while the steps load, empty when it
/// has none (so Approve stays disabled only while loading).
pub fn approval_message(run: &Run, steps: Option<&[Step]>) -> Option<String> {
    let parked = run.parked.as_ref()?;
    let steps = steps?;
    let step = steps
        .iter()
        .find(|row| row.node_id == parked.node_id && row.iteration == parked.iteration);
    Some(
        step.and_then(|row| approval_output(&row.output))
            .map(|o| o.message)
            .unwrap_or_default(),
    )
}

/// The park a run view follows: the step, and its iteration inside a loop. A new key opens
/// the inspector on that step.
pub fn park_key(run: &Run) -> Option<(String, Option<u64>)> {
    super::format::parked_approval(run)?;
    let parked = run.parked.as_ref()?;
    Some((parked.node_id.clone(), parked.iteration))
}

/// Whether the decide card shows for the inspected `node_id`: outside a loop always while the
/// run is parked on it, inside one only in the iteration that waits.
pub fn parked_here(run: &Run, node_id: &str, overlay: &Overlay) -> bool {
    let Some((parked, iteration)) = park_key(run) else {
        return false;
    };
    if parked != node_id {
        return false;
    }
    match overlay.loop_of.get(node_id) {
        None => true,
        // No iteration known yet (the steps have not loaded): the card shows, so a failed
        // read can offer "Try again".
        Some(loop_id) => match overlay.loops.get(loop_id).and_then(|l| l.picked) {
            None => true,
            picked => picked == iteration,
        },
    }
}

/// `CLOCK`: en-US "9:05:07 AM" in the local zone `offset_min` minutes from UTC.
pub fn clock(ms: f64, offset_min: i64) -> String {
    let seconds = (ms as i64).div_euclid(1000) + offset_min * 60;
    let of_day = seconds.rem_euclid(86_400);
    let (hour, minute, second) = (of_day / 3600, of_day / 60 % 60, of_day % 60);
    let (h12, half) = match hour {
        0 => (12, "AM"),
        1..=11 => (hour, "AM"),
        12 => (12, "PM"),
        _ => (hour - 12, "PM"),
    };
    format!("{h12}:{minute:02}:{second:02} {half}")
}

/// `StepFacts`' rows: started, duration, and how long a waiting step waits.
pub fn step_facts(
    step: &Step,
    kind: NodeKind,
    now_ms: f64,
    offset_min: i64,
) -> Vec<(String, String)> {
    let mut facts = Vec::new();
    if let Some(start) = step.started_at {
        facts.push(("Started".to_owned(), clock(start, offset_min)));
        if let Some(end) = step.finished_at {
            facts.push(("Duration".to_owned(), format_duration(end - start)));
        }
    }
    if step.status == StepStatus::Waiting
        && let Some(until) = step.wait_until
    {
        let term = if kind == NodeKind::Approval {
            "Waiting for approval until"
        } else {
            "Waiting until"
        };
        facts.push((term.to_owned(), format_date_time(until, now_ms, offset_min)));
    }
    facts
}

/// The decision an approval step's row shows in place of its error.
pub fn step_decision(step: &Step, kind: NodeKind) -> Option<(Decision, f64)> {
    if kind != NodeKind::Approval {
        return None;
    }
    approval_output(&step.output)?.decided
}

/// `Output`'s text: a string as it is, anything else as `JSON.stringify(value, null, 2)`.
/// None when the step has no output.
pub fn output_text(output: &Value) -> Option<String> {
    match output {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        other => serde_json::to_string_pretty(other).ok(),
    }
}

/// How much of an output the inspector lays out; Copy still takes all of it.
pub const OUTPUT_PREVIEW_BYTES: usize = 16 * 1024;

/// A writer that keeps the first `cap` bytes and then refuses, so pretty-printing a large
/// value stops early instead of building the whole text every frame.
struct Capped {
    out: Vec<u8>,
    cap: usize,
    full: bool,
}

impl std::io::Write for Capped {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let room = self.cap - self.out.len();
        if buf.len() > room {
            self.out.extend_from_slice(&buf[..room]);
            self.full = true;
            return Err(std::io::Error::other("preview full"));
        }
        self.out.extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The start of [`output_text`], at most `cap` bytes on a char boundary, and whether it was
/// cut. None when the step has no output.
pub fn output_preview(output: &Value, cap: usize) -> Option<(String, bool)> {
    let cut = |text: &str| -> (String, bool) {
        if text.len() <= cap {
            return (text.to_owned(), false);
        }
        let mut end = cap;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        (text[..end].to_owned(), true)
    };
    match output {
        Value::Null => None,
        Value::String(s) => Some(cut(s)),
        other => {
            let mut w = Capped {
                out: Vec::new(),
                cap,
                full: false,
            };
            let _ = serde_json::to_writer_pretty(&mut w, other);
            let text = String::from_utf8_lossy(&w.out).into_owned();
            if w.full {
                // The cut may split a multi-byte char; drop the lossy tail.
                let text = text.trim_end_matches('\u{FFFD}').to_owned();
                Some((text, true))
            } else {
                Some((text, false))
            }
        }
    }
}

/// The dialog's rows: the names the graph references and the names the host keeps, sorted.
pub fn secret_names(referenced: &[String], stored: Option<&BTreeSet<String>>) -> Vec<String> {
    let mut names: BTreeSet<String> = referenced.iter().cloned().collect();
    if let Some(stored) = stored {
        names.extend(stored.iter().cloned());
    }
    names.into_iter().collect()
}

#[cfg(test)]
#[path = "inspect_tests.rs"]
mod tests;
