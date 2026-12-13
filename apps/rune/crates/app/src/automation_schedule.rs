//! The trigger's Once option and the Next runs preview (`TriggerInspector.tsx`).
//! The preview asks `POST /api/automations/preview-schedule` after typing settles.

use client::http::HttpError;
use model::automations::format::{self, format_date_time};
use model::automations::routes::Call;
use model::automations::{Schedule, TRIGGER, Trigger};
use rune::{El, col, text};
use serde::Deserialize;
use serde_json::Value;
use theme::Tokens;
use ui::overlay::{DateTimeField, Minute};
use ui::type_::{TEXT_XS, sans};

use crate::State;
use crate::automation_fields::Fields;
use crate::automations::{AutoFetch, decode};

/// `PREVIEW_DELAY_MS` in `TriggerInspector.tsx`.
const PREVIEW_DELAY: f64 = 0.3;

/// The host's `SchedulePreview`: an invalid schedule is an answer, with `error` set.
#[derive(Debug, Default)]
pub struct Preview {
    /// Schedule JSON the shown result answers. Empty until the first reply.
    pub shown_key: String,
    pub runs: Vec<i64>,
    pub error: Option<String>,
    /// A reply has arrived (`preview !== undefined`).
    pub ready: bool,
    due_key: Option<String>,
    due_at: Option<f64>,
    inflight: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SchedulePreview {
    next_runs: Vec<i64>,
    #[serde(default)]
    error: Option<String>,
}

fn kind_of(trigger: &Trigger) -> &'static str {
    match trigger {
        Trigger::Manual => "manual",
        Trigger::Schedule {
            schedule: Schedule::Every { .. },
        } => "every",
        Trigger::Schedule {
            schedule: Schedule::Cron { .. },
        } => "cron",
        Trigger::Schedule {
            schedule: Schedule::At { .. },
        } => "at",
    }
}

/// The schedule the open trigger inspector is typing, including text not applied yet.
pub fn typed_schedule(trigger: &Trigger, fields: &Fields) -> Option<Schedule> {
    let offset = crate::automations_view::offset_min();
    match trigger {
        Trigger::Manual => None,
        Trigger::Schedule {
            schedule: Schedule::Cron { .. },
        } => Some(Schedule::Cron {
            expr: fields.a.text.trim().to_owned(),
            timezone: fields.b.text.trim().to_owned(),
        }),
        Trigger::Schedule {
            schedule:
                Schedule::Every {
                    every_ms,
                    anchor_ms,
                },
        } => {
            let every = fields
                .a
                .text
                .trim()
                .parse::<f64>()
                .ok()
                .map(|minutes| (minutes * 60_000.0).round() as u64)
                .filter(|ms| *ms > 0)
                .unwrap_or(*every_ms);
            Some(Schedule::Every {
                every_ms: every,
                anchor_ms: *anchor_ms,
            })
        }
        Trigger::Schedule {
            schedule: Schedule::At { at },
        } => {
            let parsed = format::parse_local_input(fields.a.text.trim(), offset);
            Some(Schedule::At {
                at: parsed.unwrap_or(*at),
            })
        }
    }
}

fn schedule_key(schedule: &Schedule) -> String {
    serde_json::to_string(schedule).unwrap_or_default()
}

fn caption(t: &Tokens, label: &str) -> El {
    text(label.to_owned())
        .font(sans(12.0, 500.0, 16.0))
        .color(t.colors.foreground)
}

/// The Run at control: the same `datetime-local` field React uses, as a picker.
pub fn run_at(
    t: &'static Tokens,
    trigger: &Trigger,
    open: bool,
    phone: bool,
    layer: &mut Vec<El>,
) -> El {
    let c = &t.colors;
    let at = match trigger {
        Trigger::Schedule {
            schedule: Schedule::At { at },
        } => *at,
        _ => 0,
    };
    let part = format::local_minute(at, crate::automations_view::offset_min());
    let value = Minute {
        year: part.year,
        month: part.month,
        day: part.day,
        hour: part.hour,
        minute: part.minute,
    };
    col()
        .w_full()
        .gap(4.0)
        .child(
            text("Run at".to_owned())
                .font(sans(12.0, 500.0, 16.0))
                .color(c.muted_foreground),
        )
        .child(
            DateTimeField::new("automation-run-at")
                .value(value)
                .label("Run at")
                .touch(phone)
                .open(open)
                .on_open(|s: &mut State| s.automation_toggle_menu("automation-run-at"))
                .on_change(|s: &mut State, next: Minute| {
                    let offset = crate::automations_view::offset_min();
                    let Some(ms) = format::local_minute_ms(
                        format::LocalMinute {
                            year: next.year,
                            month: next.month,
                            day: next.day,
                            hour: next.hour,
                            minute: next.minute,
                        },
                        offset,
                    ) else {
                        return;
                    };
                    s.automation_set_trigger(Trigger::Schedule {
                        schedule: Schedule::At { at: ms },
                    });
                })
                .on_close(|s: &mut State| s.automation_close_menu())
                .build(t, layer),
        )
}

/// Next runs for the schedule currently typed. A result for an older schedule stays up,
/// in the muted color, until the new one arrives (`aria-busy` while it is stale).
pub fn next_runs(t: &'static Tokens, trigger: &Trigger, fields: &Fields, preview: &Preview) -> El {
    let c = &t.colors;
    let key = typed_schedule(trigger, fields)
        .as_ref()
        .map(schedule_key)
        .unwrap_or_default();
    let stale = preview.ready && preview.shown_key != key;
    let ink = if stale {
        c.muted_foreground
    } else {
        c.foreground
    };
    let body = if !preview.ready || preview.shown_key.is_empty() {
        text("Checking…".to_owned())
            .font(TEXT_XS)
            .color(c.muted_foreground)
    } else if let Some(error) = &preview.error {
        text(error.clone()).font(TEXT_XS).color(c.destructive)
    } else if preview.runs.is_empty() {
        text("No runs ahead.".to_owned())
            .font(TEXT_XS)
            .color(c.muted_foreground)
    } else {
        let now = crate::editor_host::epoch_ms();
        let offset = crate::automations_view::offset_min();
        col()
            .w_full()
            .gap(2.0)
            .children(preview.runs.iter().map(|at| {
                text(format_date_time(*at as f64, now, offset))
                    .font(TEXT_XS)
                    .color(ink)
            }))
    };
    col()
        .key("automation-next-runs")
        .role("region")
        .label("Next runs")
        .w_full()
        .gap(6.0)
        .child(caption(t, "Next runs"))
        .child(body)
}

enum Tick {
    Idle,
    Wait(f64),
    Send(Schedule, String),
}

impl State {
    fn schedule_preview_action(&mut self, now: f64) -> Tick {
        let Some(editor) = self.session.automations.editor.as_mut() else {
            return Tick::Idle;
        };
        if editor.inspected.as_deref() != Some(TRIGGER) {
            return Tick::Idle;
        }
        let Some(schedule) = typed_schedule(&editor.draft.doc.trigger, &editor.fields) else {
            editor.runs_preview.due_key = None;
            editor.runs_preview.due_at = None;
            return Tick::Idle;
        };
        let key = schedule_key(&schedule);
        let preview = &mut editor.runs_preview;
        if preview.inflight.as_deref() == Some(key.as_str()) {
            return Tick::Idle;
        }
        if preview.ready && preview.shown_key == key && preview.due_key.is_none() {
            return Tick::Idle;
        }
        if preview.due_key.as_deref() != Some(key.as_str()) {
            preview.due_key = Some(key);
            preview.due_at = Some(now + PREVIEW_DELAY);
            return Tick::Wait(preview.due_at.unwrap_or(now));
        }
        let due = preview.due_at.unwrap_or(now);
        if now < due {
            return Tick::Wait(due);
        }
        preview.due_key = None;
        preview.due_at = None;
        preview.inflight = Some(key.clone());
        Tick::Send(schedule, key)
    }

    /// Asks the host for the next runs once the typed schedule has settled.
    pub(crate) fn schedule_preview_tick(&mut self, now: f64) -> Option<f64> {
        match self.schedule_preview_action(now) {
            Tick::Idle => None,
            Tick::Wait(at) => Some(at),
            Tick::Send(schedule, key) => {
                self.automation_send(
                    Call::PreviewSchedule { schedule },
                    AutoFetch::SchedulePreview { key },
                );
                None
            }
        }
    }

    pub(crate) fn schedule_preview_replied(
        &mut self,
        key: String,
        result: Result<Value, HttpError>,
    ) {
        let Some(editor) = self.session.automations.editor.as_mut() else {
            log::info!("[automations] dropped a schedule preview: the editor is closed");
            return;
        };
        if editor.runs_preview.inflight.as_deref() != Some(key.as_str()) {
            return;
        }
        editor.runs_preview.inflight = None;
        match decode::<SchedulePreview>("preview_schedule", result) {
            Ok(reply) => {
                if let Some(error) = &reply.error {
                    log::info!("[automations] schedule preview: {error}");
                }
                editor.runs_preview.shown_key = key;
                editor.runs_preview.runs = reply.next_runs;
                editor.runs_preview.error = reply.error;
                editor.runs_preview.ready = true;
            }
            Err(text) => {
                editor.runs_preview.shown_key = key;
                editor.runs_preview.runs.clear();
                editor.runs_preview.error = Some(text);
                editor.runs_preview.ready = true;
            }
        }
    }
}

/// The trigger kind the inspector is showing: `manual`, `every`, `cron` or `at`.
pub fn open_kind(s: &State) -> &'static str {
    s.session.automations
        .editor
        .as_ref()
        .map(|editor| kind_of(&editor.draft.doc.trigger))
        .unwrap_or("manual")
}

#[cfg(test)]
#[path = "automation_inspector_once_tests.rs"]
mod tests;
