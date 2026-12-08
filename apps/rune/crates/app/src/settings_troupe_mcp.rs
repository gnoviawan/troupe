//! Settings → Troupe MCP (`TroupeMcpSettings.tsx`, `TroupeMcpClients.tsx`, `use-troupe-mcp.ts`):
//! turn Troupe MCP on, see where AI apps reach it, which ones connected and what they did, and
//! copy the one prompt that connects any AI. Reads `/host/troupe-mcp` when the page opens and
//! every five seconds while it shows; changes go to `/host/troupe-mcp/settings` and
//! `/host/troupe-mcp/clients/forget`.

use std::collections::BTreeSet;

use client::http::{HttpError, HttpRequest, Method};
use model::settings::policy::Failure;
use model::settings::troupe_mcp::{
    self as words, Activity, Client, PAGE, REFRESH_SECS, Status, Target,
};
use rune::{El, Tx, col, row, text};
use serde_json::{Value, json};
use theme::Tokens;
// A long meta wraps under the title in React's split heading, as `described` draws it.
use ui::settings::{Tone, card, described, group, group_with_meta, switch_row_with, toned_notice};
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::host::Fetch;
use crate::settings_policy::failure_of;

/// How long a Copy button reads "Copied", in seconds.
const COPIED_SECS: f64 = 2.0;

/// What a `/host/troupe-mcp` request is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum McpFetch {
    /// A status read, with its number.
    Read(u64),
    Change,
    Forget,
}

/// `useTroupeMcp`'s state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TroupeMcpUi {
    pub status: Option<Status>,
    /// The last read failure; the next good read clears it.
    pub load_error: Option<String>,
    /// The last change failure; it stays until the next change, so a
    /// background read does not hide it.
    pub change_error: Option<String>,
    /// The latest change failed because the host could not be reached.
    pub change_unreachable: bool,
    /// Changes out.
    pub saving: u32,
    /// A change came back `FORBIDDEN`: this device may only look.
    pub refused: bool,
    /// A read is out.
    pub reading: bool,
    /// Reads sent, numbered as React's `readSeq`; each read's number rides
    /// in its [`McpFetch::Read`] tag, since replies can come back out of order.
    pub reads_sent: u64,
    /// The last read sent before a change was refused; only a later read
    /// lifts the latch (React's `refusedAfter`).
    pub refused_after: u64,
    /// When the shown page reads again.
    pub next_read: Option<f64>,
    /// The clients whose activity is open.
    pub open: BTreeSet<String>,
    /// Which Copy button reads "Copied", until when.
    pub copied: Option<(&'static str, f64)>,
    #[cfg(test)]
    pub sent: Vec<(String, Option<Value>)>,
}

impl TroupeMcpUi {
    /// The failure the page shows: a change's first.
    #[must_use]
    pub fn error(&self) -> Option<&String> {
        self.change_error.as_ref().or(self.load_error.as_ref())
    }

    /// The latest read (or change) could not reach the host: endpoint status is stale.
    #[must_use]
    pub fn unreachable(&self) -> bool {
        self.load_error.is_some() || self.change_unreachable
    }

    /// `viewOnly`: refused once, or the host says this caller may not change anything.
    #[must_use]
    pub fn view_only(&self) -> bool {
        self.refused || self.status.as_ref().is_some_and(|s| !s.can_change)
    }
}

impl State {
    fn troupe_mcp_visible(&self) -> bool {
        self.overlays.is_open(crate::settings_view::APP) && self.settings_page().id == PAGE
    }

    fn troupe_mcp_send(&mut self, request: HttpRequest, tag: McpFetch) {
        #[cfg(test)]
        self.troupe_mcp
            .sent
            .push((request.path.clone(), request.body.clone()));
        if let Some(host) = &mut self.host {
            host.request(request, Fetch::TroupeMcp(tag));
        }
    }

    fn troupe_mcp_read(&mut self) {
        self.troupe_mcp.reading = true;
        self.troupe_mcp.reads_sent += 1;
        self.troupe_mcp.next_read = Some(self.now + REFRESH_SECS);
        let seq = self.troupe_mcp.reads_sent;
        self.troupe_mcp_send(HttpRequest::get("/host/troupe-mcp"), McpFetch::Read(seq));
    }

    /// The page opened: read now, then every five seconds while it shows.
    pub(crate) fn troupe_mcp_opened(&mut self) {
        self.troupe_mcp_read();
    }

    /// `reload`: Try again.
    pub(crate) fn troupe_mcp_reload(&mut self) {
        if self.troupe_mcp.status.is_none() {
            self.troupe_mcp.load_error = None;
        }
        self.troupe_mcp_read();
    }

    fn troupe_mcp_post(&mut self, path: &str, body: Value, tag: McpFetch) {
        self.troupe_mcp.saving += 1;
        let request = HttpRequest {
            method: Method::Post,
            path: path.into(),
            body: Some(body),
            command_id: None,
        };
        self.troupe_mcp_send(request, tag);
    }

    /// `update`: a settings change, fields left out stay.
    pub(crate) fn troupe_mcp_update(&mut self, change: Value) {
        self.troupe_mcp_post("/host/troupe-mcp/settings", change, McpFetch::Change);
    }

    /// `forget`: take an app off the list.
    pub(crate) fn troupe_mcp_forget(&mut self, client_id: &str) {
        self.troupe_mcp_post(
            "/host/troupe-mcp/clients/forget",
            json!({ "clientId": client_id }),
            McpFetch::Forget,
        );
    }

    pub(crate) fn troupe_mcp_fetched(&mut self, tag: McpFetch, result: Result<Value, HttpError>) {
        let read = match tag {
            McpFetch::Read(seq) => Some(seq),
            _ => None,
        };
        let change = read.is_none();
        if change {
            self.troupe_mcp.saving = self.troupe_mcp.saving.saturating_sub(1);
        } else {
            self.troupe_mcp.reading = false;
        }
        let parsed = result.map_err(failure_of).and_then(|v| {
            serde_json::from_value::<Status>(v).map_err(|_| {
                Failure::new(
                    "BAD_REPLY",
                    "The host sent a Troupe MCP status this version can't read.",
                )
            })
        });
        match parsed {
            Ok(status) => {
                // The host lets this device change things again: drop the
                // latch a refused change set, unless this read was sent
                // before the refusal.
                if status.can_change && read.is_none_or(|seq| seq > self.troupe_mcp.refused_after) {
                    self.troupe_mcp.refused = false;
                }
                self.troupe_mcp.status = Some(status);
                if change {
                    self.troupe_mcp.change_error = None;
                    self.troupe_mcp.change_unreachable = false;
                } else {
                    self.troupe_mcp.load_error = None;
                    self.troupe_mcp.change_unreachable = false;
                }
            }
            Err(failure) if change && failure.code == "FORBIDDEN" => {
                self.troupe_mcp.refused = true;
                self.troupe_mcp.refused_after = self.troupe_mcp.reads_sent;
                self.troupe_mcp.change_error = None;
                self.troupe_mcp.change_unreachable = false;
            }
            Err(failure) if change => {
                let what = if tag == McpFetch::Forget {
                    "forget client"
                } else {
                    "change settings"
                };
                log::warn!("[troupe-mcp-api] {what} failed: code={}", failure.code);
                self.troupe_mcp.change_unreachable = failure.code == "NETWORK_ERROR";
                self.troupe_mcp.change_error =
                    Some(words::describe_error(&failure.code, &failure.error));
            }
            Err(failure) => {
                // One log line when reads start failing, not one per refresh.
                if self.troupe_mcp.load_error.is_none() {
                    log::warn!("[troupe-mcp-api] read status failed: code={}", failure.code);
                }
                self.troupe_mcp.load_error =
                    Some(words::describe_error(&failure.code, &failure.error));
            }
        }
    }

    /// Reads again while the page shows, and lets a "Copied" label go back. Returns the next due
    /// time.
    pub(crate) fn troupe_mcp_tick(&mut self, now: f64) -> Option<f64> {
        if self
            .troupe_mcp
            .copied
            .is_some_and(|(_, until)| until <= now)
        {
            self.troupe_mcp.copied = None;
        }
        let copied = self.troupe_mcp.copied.map(|(_, until)| until);
        if !self.troupe_mcp_visible() {
            return copied;
        }
        if !self.troupe_mcp.reading && self.troupe_mcp.next_read.is_some_and(|at| at <= now) {
            self.troupe_mcp_read();
        }
        [self.troupe_mcp.next_read, copied]
            .into_iter()
            .flatten()
            .reduce(f64::min)
    }

    fn troupe_mcp_copy(&mut self, tx: &mut Tx, key: &'static str, words: String) {
        tx.copy(words);
        log::info!("[troupe-mcp-settings] copied {key}");
        self.troupe_mcp.copied = Some((key, self.now + COPIED_SECS));
    }
}

fn copy_label(s: &State, key: &str, idle: &'static str) -> &'static str {
    if s.troupe_mcp.copied.is_some_and(|(k, _)| k == key) {
        "Copied"
    } else {
        idle
    }
}

fn small(t: &'static Tokens, label: &str, key: &str) -> El {
    Button::new(label.to_owned())
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Xs)
        .build(t)
        .key(key.to_owned())
}

fn dot(t: &Tokens, on: bool) -> El {
    let c = &t.colors;
    rune::el()
        .w(6.0)
        .h(6.0)
        .radius(3.0)
        .fill(if on { c.success } else { c.muted_foreground })
        .a11y_hidden()
}

fn quiet(t: &Tokens, words: impl Into<String>) -> El {
    text(words.into())
        .font(sans(12.0, 400.0, 16.0))
        .color(t.colors.muted_foreground)
        .wrap()
}

fn endpoint(s: &State, t: &'static Tokens, status: &Status, unreachable: bool) -> El {
    let c = &t.colors;
    let url = words::endpoint_url(status, &s.server);
    let listening = !unreachable && status.enabled && url.is_some();
    let failed = if status.same_computer {
        status.local.as_ref().and_then(|l| l.error.clone())
    } else {
        None
    };
    let state_words = if unreachable {
        "Server unreachable"
    } else {
        words::listening_words(status)
    };
    let mut line = col()
        .key("endpoint-words")
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(
            row()
                .key("endpoint-state")
                .gap(6.0)
                .items_center()
                .child(dot(t, listening))
                .child(
                    text(state_words)
                        .font(sans(14.0, 400.0, 20.0))
                        .color(c.foreground),
                ),
        );
    if let Some(url) = &url {
        line = line.child(
            text(url.clone())
                .font(mono(12.0, 400.0, 16.0))
                .color(c.secondary_foreground)
                .single_line()
                .truncate(),
        );
    }
    if status.enabled && status.same_computer && status.local.as_ref().is_some_and(|l| l.fell_back)
    {
        line = line.child(quiet(
            t,
            format!(
                "Port {} was in use, so Troupe picked the next free one.",
                status.port
            ),
        ));
    }
    let mut top = row()
        .key("endpoint-row")
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .items_center()
        .child(line);
    if let Some(url) = url {
        let label = copy_label(s, "url", "Copy URL");
        top = top.child(small(t, label, "troupe-mcp-copy-url").on_press_tx(
            move |s: &mut State, tx: &mut Tx| s.troupe_mcp_copy(tx, "url", url.clone()),
        ));
    }
    let mut rows = vec![top];
    if let (true, Some(failed)) = (status.enabled, failed) {
        rows.push(
            col()
                .key("endpoint-error")
                .w_full()
                .px(16.0)
                .py(12.0)
                .child(toned_notice(
                    t,
                    "troupe-mcp-local-error",
                    Tone::Danger,
                    &failed,
                )),
        );
    }
    card(t, "settings-troupe-mcp-endpoint", rows)
}

fn client_row(
    s: &State,
    t: &'static Tokens,
    client: &Client,
    activity: &[Activity],
    can_change: bool,
) -> El {
    let c = &t.colors;
    let open = s.troupe_mcp.open.contains(&client.id);
    let mut name = row()
        .key("client-name")
        .gap(8.0)
        .items_center()
        .min_w(0.0)
        .child(
            text(client.name.clone())
                .font(sans(14.0, 400.0, 20.0))
                .color(c.foreground)
                .single_line()
                .truncate(),
        );
    if let Some(version) = &client.version {
        name = name.child(
            text(version.clone())
                .font(mono(12.0, 400.0, 16.0))
                .color(c.muted_foreground),
        );
    }
    let id = client.id.clone();
    let toggle_label = if open {
        format!("Hide {} activity", client.name)
    } else {
        format!("Show {} activity", client.name)
    };
    let chevron =
        theme::icons::named(if open { "ChevronUp" } else { "ChevronDown" }).expect("bundled icon");
    let head = row()
        .key("client-head")
        .w_full()
        .gap(12.0)
        .items_center()
        .child(
            row()
                .key("client-initials")
                .w(32.0)
                .h(32.0)
                .radius(6.0)
                .fill(c.muted)
                .items_center()
                .justify_center()
                .a11y_hidden()
                .child(
                    text(words::initials(&client.name))
                        .font(mono(12.0, 400.0, 16.0))
                        .color(c.secondary_foreground),
                ),
        )
        .child(
            col()
                .key("client-words")
                .grow(1.0)
                .min_w(0.0)
                .child(name)
                .child(
                    text(words::client_where(client, crate::ids::clock_time))
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.muted_foreground)
                        .single_line()
                        .truncate(),
                ),
        )
        .child(
            row()
                .key("client-state")
                .gap(6.0)
                .items_center()
                .child(dot(t, client.active))
                .child(
                    text(if client.active { "Active" } else { "Idle" })
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.secondary_foreground),
                ),
        )
        .child(
            row().key("client-calls").w(64.0).justify_end().child(
                text(words::calls(client.tool_calls))
                    .font(sans(12.0, 400.0, 16.0))
                    .color(c.muted_foreground),
            ),
        )
        .child(
            Button::new("")
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::IconXs)
                .icon(chevron)
                .build(t)
                .key("client-toggle")
                .label(toggle_label)
                .expanded(open)
                .on_press(move |s: &mut State| {
                    if !s.troupe_mcp.open.remove(&id) {
                        s.troupe_mcp.open.insert(id.clone());
                    }
                }),
        );
    let mut body = col()
        .key(format!("client-{}", client.id))
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .child(head);
    if open {
        let calls: Vec<&Activity> = activity
            .iter()
            .filter(|a| a.client_id == client.id)
            .take(6)
            .collect();
        let mut details = col()
            .key("client-activity")
            .pl(44.0)
            .gap(8.0)
            .child(quiet(t, "Recent activity"));
        if calls.is_empty() {
            details = details.child(quiet(t, "No tool calls yet."));
        } else {
            let mut list = col().key("calls").gap(4.0);
            for (i, a) in calls.into_iter().enumerate() {
                list = list.child(
                    row()
                        .key(format!("call{i}"))
                        .gap(12.0)
                        .items_center()
                        .child(
                            row().w(80.0).child(
                                text(crate::ids::clock_time(a.at_ms))
                                    .font(mono(12.0, 400.0, 16.0))
                                    .color(c.muted_foreground)
                                    .single_line(),
                            ),
                        )
                        .child(
                            row().w(144.0).child(
                                text(words::tool_label(&a.tool).to_owned())
                                    .font(sans(12.0, 400.0, 16.0))
                                    .color(c.foreground)
                                    .single_line()
                                    .truncate(),
                            ),
                        )
                        .child(
                            row().grow(1.0).min_w(0.0).child(
                                text(a.thread_id.clone().unwrap_or_default())
                                    .font(mono(12.0, 400.0, 16.0))
                                    .color(c.muted_foreground)
                                    .single_line()
                                    .truncate(),
                            ),
                        )
                        .child(
                            text(if a.ok { "Done" } else { "Failed" })
                                .font(sans(12.0, 400.0, 16.0))
                                .color(if a.ok { c.success } else { c.warning }),
                        ),
                );
            }
            details = details.child(list);
        }
        let mut foot = row()
            .key("client-foot")
            .w_full()
            .gap(8.0)
            .flex_wrap()
            .items_center()
            .justify_between()
            .child(quiet(t, words::NAME_NOTE));
        if can_change {
            let id = client.id.clone();
            foot = foot.child(
                small(t, "Remove from list", "client-forget")
                    .on_press(move |s: &mut State| s.troupe_mcp_forget(&id)),
            );
        }
        body = body.child(details.child(foot));
    }
    body
}

fn clients(s: &State, t: &'static Tokens, status: &Status, can_change: bool) -> El {
    if status.clients.is_empty() {
        let empty = if status.enabled {
            words::NO_CLIENTS_ON
        } else {
            words::NO_CLIENTS_OFF
        };
        return card(
            t,
            "settings-troupe-mcp-clients",
            vec![
                col()
                    .key("clients-empty")
                    .w_full()
                    .px(16.0)
                    .py(12.0)
                    .child(quiet(t, empty)),
            ],
        );
    }
    let rows = status
        .clients
        .iter()
        .map(|client| client_row(s, t, client, &status.activity, can_change))
        .collect();
    card(t, "settings-troupe-mcp-clients", rows)
}

fn connect(s: &State, t: &'static Tokens, status: &Status) -> El {
    let c = &t.colors;
    // No prompt while off: it would point an AI at a listener that is not running.
    let command = if status.enabled && status.same_computer {
        status.local.as_ref().and_then(|l| l.helper_command.clone())
    } else {
        None
    };
    let url = if status.enabled {
        words::endpoint_url(status, &s.server)
    } else {
        None
    };
    let prompt = match (&command, &url) {
        (Some(command), _) => Some(words::connect_prompt(&Target::Local(command))),
        (None, Some(url)) => Some(words::connect_prompt(&Target::Remote(url))),
        (None, None) => None,
    };
    let mut works = row()
        .key("works-with")
        .gap(6.0)
        .flex_wrap()
        .items_center()
        .child(quiet(t, "Works with"));
    for app in words::WORKS_WITH {
        works = works.child(
            row()
                .key(format!("app-{app}"))
                .px(6.0)
                .py(2.0)
                .radius(4.0)
                .fill(c.muted)
                .child(
                    text(app)
                        .font(sans(12.0, 400.0, 16.0))
                        .color(c.secondary_foreground),
                ),
        );
    }
    works = works.child(quiet(t, "and any MCP app"));
    let mut top = col()
        .key("connect-body")
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .child(works);
    match prompt {
        Some(prompt) => {
            let note = if command.is_some() {
                words::PROMPT_LOCAL_NOTE
            } else {
                words::PROMPT_REMOTE_NOTE
            };
            let label = copy_label(s, "prompt", "Copy prompt");
            let copy = Button::new(label)
                .size(ButtonSize::Xs)
                .icon(theme::icons::named("Copy").expect("bundled icon"))
                .build(t)
                .key("troupe-mcp-copy-prompt")
                .on_press_tx({
                    let prompt = prompt.clone();
                    move |s: &mut State, tx: &mut Tx| {
                        s.troupe_mcp_copy(tx, "prompt", prompt.clone())
                    }
                });
            top = top
                .child(
                    col()
                        .key("prompt")
                        .w_full()
                        .px(12.0)
                        .py(10.0)
                        .radius(6.0)
                        .fill(c.background)
                        .border(0.5, c.border)
                        .child(
                            text(prompt)
                                .font(mono(12.0, 400.0, 19.5))
                                .color(c.foreground)
                                .wrap(),
                        ),
                )
                .child(
                    row()
                        .key("prompt-actions")
                        .gap(12.0)
                        .flex_wrap()
                        .items_center()
                        .child(copy)
                        .child(quiet(t, note)),
                );
        }
        None => top = top.child(quiet(t, words::PROMPT_OFF)),
    }
    let mut rows = vec![top];
    if let Some(v) = words::verified_call(&status.activity) {
        let g = theme::icons::named("CheckCircle2").expect("bundled icon");
        rows.push(
            row()
                .key("verified")
                .w_full()
                .px(16.0)
                .py(12.0)
                .gap(8.0)
                .items_start()
                .child(rune::icon(g, 14.0).color(c.success).mt(2.0).a11y_hidden())
                .child(
                    col()
                        .key("verified-words")
                        .gap(2.0)
                        .child(
                            text(format!(
                                "Verified · {} listed your projects at {}",
                                v.client_name,
                                crate::ids::clock_time(v.at_ms)
                            ))
                            .font(sans(12.0, 400.0, 16.0))
                            .color(c.foreground),
                        )
                        .child(quiet(t, words::VERIFIED_NOTE)),
                ),
        );
    }
    card(t, "settings-troupe-mcp-connect", rows)
}

/// `TroupeMcpSettings`.
pub fn page(s: &State, t: &'static Tokens) -> Vec<El> {
    let ui = &s.troupe_mcp;
    let Some(status) = &ui.status else {
        return vec![match ui.error() {
            Some(error) => {
                let retry = small(t, "Try again", "troupe-mcp-retry")
                    .on_press(|s: &mut State| s.troupe_mcp_reload());
                row()
                    .key("troupe-mcp-load-error")
                    .w_full()
                    .gap(8.0)
                    .items_center()
                    .child(toned_notice(t, "troupe-mcp-error", Tone::Danger, error).grow(1.0))
                    .child(retry)
            }
            None => row()
                .key("troupe-mcp-loading")
                .gap(8.0)
                .items_center()
                .role("status")
                .child(quiet(t, words::LOADING)),
        }];
    };
    let view_only = ui.view_only();
    let locked = view_only || ui.saving > 0;
    let mut out = Vec::new();
    if view_only {
        out.push(toned_notice(
            t,
            "troupe-mcp-view-only",
            Tone::Info,
            words::VIEW_ONLY,
        ));
    }
    let unreachable = ui.unreachable();
    if let Some(error) = ui.error() {
        if unreachable {
            let retry = small(t, "Try again", "troupe-mcp-retry")
                .on_press(|s: &mut State| s.troupe_mcp_reload());
            out.push(
                row()
                    .key("troupe-mcp-load-error")
                    .w_full()
                    .gap(8.0)
                    .items_center()
                    .child(
                        toned_notice(t, "troupe-mcp-change-error", Tone::Danger, error).grow(1.0),
                    )
                    .child(retry),
            );
        } else {
            out.push(toned_notice(
                t,
                "troupe-mcp-change-error",
                Tone::Danger,
                error,
            ));
        }
    }
    // Shown with a change error too, so Save again is there when it is needed.
    if let Some(reason) = &status.not_saved {
        let notice = toned_notice(
            t,
            "troupe-mcp-not-saved",
            Tone::Warning,
            &format!("{} {reason}", words::NOT_SAVED),
        )
        .grow(1.0);
        let mut line = row()
            .key("troupe-mcp-not-saved-row")
            .w_full()
            .gap(8.0)
            .items_center()
            .child(notice);
        if !view_only {
            // Locked while a change is out, as React disables it while saving.
            let save = Button::new("Save again")
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .disabled(locked)
                .build(t)
                .key("troupe-mcp-save-again");
            // An empty change: the host saves the settings in effect, so a
            // stale page cannot send back values changed since its last read.
            line = line.child(if locked {
                save
            } else {
                save.on_press(|s: &mut State| s.troupe_mcp_update(json!({})))
            });
        }
        out.push(line);
    }
    let enabled = status.enabled;
    out.push(group(
        t,
        "troupe-mcp-main",
        "Troupe MCP",
        vec![],
        vec![card(
            t,
            "troupe-mcp-main-card",
            vec![switch_row_with(
                t,
                "setting-troupe-mcp-enabled",
                words::TITLE_SWITCH,
                words::TITLE_SWITCH_HELP,
                enabled,
                locked,
                move |el| {
                    el.on_press(move |s: &mut State| {
                        s.troupe_mcp_update(json!({ "enabled": !enabled }))
                    })
                },
            )],
        )],
    ));
    out.push(group_with_meta(
        t,
        "troupe-mcp-endpoint",
        "Endpoint",
        &words::endpoint_meta(status),
        vec![],
        vec![endpoint(s, t, status, unreachable)],
    ));
    let approvals = status.allow_approvals;
    out.push(described(
        t,
        "troupe-mcp-permissions",
        "Permissions",
        "What connected AI may decide for you",
        vec![],
        vec![card(
            t,
            "troupe-mcp-permissions-card",
            vec![switch_row_with(
                t,
                "setting-troupe-mcp-approvals",
                words::APPROVALS,
                words::APPROVALS_HELP,
                approvals,
                locked,
                move |el| {
                    el.on_press(move |s: &mut State| {
                        s.troupe_mcp_update(json!({ "allowApprovals": !approvals }))
                    })
                },
            )],
        )],
    ));
    let summary = words::clients_summary(&status.clients).unwrap_or_default();
    out.push(group_with_meta(
        t,
        "troupe-mcp-clients",
        "Connected AI",
        &summary,
        vec![],
        vec![clients(s, t, status, !view_only)],
    ));
    out.push(described(
        t,
        "troupe-mcp-connect",
        "Connect your AI",
        words::CONNECT_META,
        vec![],
        vec![connect(s, t, status)],
    ));
    out
}
