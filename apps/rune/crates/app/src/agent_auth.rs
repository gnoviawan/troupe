//! The agent sign-in prompts of `BrowserAuthDialogHost.tsx`: a browser-auth
//! link and loopback paste-back, or a sign-in link with a device code. URLs and
//! pasted redirect addresses are credentials in transit: they cross only to the
//! host route that needs them and are never logged.

use std::collections::{BTreeMap, BTreeSet};

use model::acp::Event;
use rune::{El, TextEdit, Tx, col, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::overlay::Dialog;
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant, Input};

use crate::State;
use crate::sync::Pending;

/// One browser prompt's paste-back draft and delivery.
#[derive(Clone, Default)]
pub struct BrowserAuth {
    pub redirect: TextEdit,
    pub delivering: bool,
}

/// The mutable fields of the browser paste-back and device-code prompts.
#[derive(Default)]
pub struct AgentAuthUi {
    /// Each browser prompt keeps its own redirect draft and in-flight delivery.
    pub browsers: BTreeMap<String, BrowserAuth>,
    /// `agent\0request` elicitations the user already opened and accepted.
    pub accepted: BTreeSet<String>,
    /// True only while the model settles a failed sign-in response; its refusal
    /// is already named by the prompt's own toast.
    pub response_rejection: bool,
    /// The browser URL each agent's prompt already opened by itself, so a
    /// prompt auto-opens once, as React's `useEffect([autoOpen, url])` does.
    pub auto_opened: BTreeMap<String, String>,
}

/// How one browser prompt behaves (`BrowserAuthDialogHost`'s props).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BrowserFlags {
    /// Open the URL without a click.
    pub auto_open: bool,
    /// The agent opened the URL on this machine: no paste-back.
    pub agent_opened: bool,
}

/// `agentOpened` holds only on desktop: a remote client's browser cannot
/// reach the host's localhost callback, so it keeps the paste-back. The
/// auto-open grant runs on desktop, or on the web for Factory Droid.
pub(crate) fn browser_flags(
    prompt: &Value,
    auto_url: Option<&Value>,
    desktop: bool,
    name: &str,
) -> BrowserFlags {
    let url = prompt.get("url").and_then(Value::as_str);
    let granted = url.is_some() && auto_url.and_then(Value::as_str) == url;
    BrowserFlags {
        auto_open: granted && (desktop || name == "Factory Droid"),
        agent_opened: desktop && prompt.get("agentOpened") == Some(&Value::Bool(true)),
    }
}

/// The browser prompt's description, by whether the browser opens here.
pub(crate) fn browser_description(name: &str, flags: BrowserFlags) -> String {
    if flags.auto_open || flags.agent_opened {
        "Waiting for sign-in in your browser. If the page did not open, use Open or Copy below. Troupe will continue when sign-in finishes.".to_owned()
    } else {
        format!(
            "{name} tried to open a sign-in page, but this machine cannot open a browser. Open the link on your own device and sign in, then paste the failed localhost address your browser lands on back here."
        )
    }
}

fn prompt_key(agent_id: &str, request_id: &str) -> String {
    format!("{agent_id}\0{request_id}")
}

/// IPv4 as WHATWG normalizes it: decimal, hexadecimal and octal parts, and
/// shorthand (`127.1` is `127.0.0.1`).
fn ipv4_number(part: &str) -> Option<u64> {
    if part.is_empty() {
        return None;
    }
    let hexadecimal =
        part.len() > 2 && part.as_bytes()[0] == b'0' && matches!(part.as_bytes()[1], b'x' | b'X');
    let (digits, radix) = if hexadecimal {
        (&part[2..], 16)
    } else if part.len() > 1 && part.starts_with('0') {
        (&part[1..], 8)
    } else {
        (part, 10)
    };
    if digits.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(digits, radix).ok()
}

fn ipv4_loopback(host: &str) -> bool {
    if host.is_empty() {
        return false;
    }
    let parts: Vec<&str> = host.split('.').collect();
    if !(1..=4).contains(&parts.len()) || parts.iter().any(|part| part.is_empty()) {
        return false;
    }
    let mut numbers = Vec::with_capacity(parts.len());
    for part in parts {
        let Some(number) = ipv4_number(part) else {
            return false;
        };
        numbers.push(number);
    }
    let (last, leading) = numbers.split_last().expect("a nonempty split");
    if leading.iter().any(|part| *part > 255) || *last >= 256u64.pow((5 - leading.len() - 1) as u32)
    {
        return false;
    }
    let mut address = *last;
    for (i, part) in leading.iter().enumerate() {
        address += *part * 256u64.pow((3 - i) as u32);
    }
    address >> 24 == 127
}

fn port_ok(port: Option<&str>) -> bool {
    port.map_or(true, |port| {
        port.is_empty()
            || (port.bytes().all(|b| b.is_ascii_digit())
                && port.parse::<u32>().is_ok_and(|n| n <= 65535))
    })
}

/// `isLoopbackAuthRedirectUrl`: an http(s) address on the host machine.
pub(crate) fn loopback(raw: &str) -> bool {
    let lower = raw.get(..8).unwrap_or(raw).to_ascii_lowercase();
    let rest = if lower.starts_with("http://") {
        &raw[7..]
    } else if lower.starts_with("https://") {
        &raw[8..]
    } else {
        return false;
    };
    let authority = &rest[..rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len())];
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let (host, port) = if host_port.starts_with('[') {
        let Some(end) = host_port.find(']') else {
            return false;
        };
        let rest = &host_port[end + 1..];
        if !rest.is_empty() && !rest.starts_with(':') {
            return false;
        }
        (&host_port[1..end], rest.strip_prefix(':'))
    } else if let Some((host, port)) = host_port.split_once(':') {
        (host, Some(port))
    } else {
        (host_port, None)
    };
    if !port_ok(port) {
        return false;
    }
    let host = host.to_ascii_lowercase();
    if host == "localhost" || host.ends_with(".localhost") || host == "::1" {
        return true;
    }
    !host.contains(':') && ipv4_loopback(&host)
}

/// `splitSignInCode`: a trailing code-shaped token, shown and copied on its own.
pub(crate) fn split_code(message: &str) -> Option<(String, String)> {
    let (text, code) = message.rsplit_once(':')?;
    let text = text.trim_end();
    let code = code.trim();
    let bare: String = code.chars().filter(|c| *c != '-').collect();
    let shaped = !code.is_empty()
        && code.split('-').all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        });
    if text.is_empty() || bare.len() < 4 || !bare.chars().any(|c| c.is_ascii_digit()) || !shaped {
        return None;
    }
    Some((text.to_owned(), code.to_owned()))
}

impl State {
    pub(crate) fn agent_auth_name(&self, agent_id: &str) -> String {
        if self
            .accounts_ui
            .sign_in
            .as_ref()
            .is_some_and(|sign| sign.agent_id.as_deref() == Some(agent_id))
        {
            return self
                .accounts_ui
                .sign_in
                .as_ref()
                .map(|sign| sign.target.provider.name())
                .unwrap_or_default()
                .to_owned();
        }
        if let Some(flow) = &self.accounts_ui.add
            && let crate::settings_accounts_dialogs::Step::AgentSigning(sign) = &flow.step
            && sign.agent_id.as_deref() == Some(agent_id)
        {
            return sign.target.provider.name().to_owned();
        }
        if let Some(name) = self.selector_sign_in_name(agent_id) {
            return name;
        }
        if let Some(name) = self.chat.acp.agent_display_name(agent_id) {
            return name;
        }
        // The host's own name for the agent, carried on its browser capture.
        if let Some(name) = self
            .chat
            .acp
            .pending_sign_in
            .get(agent_id)
            .and_then(|prompt| prompt.get("agentName"))
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
        {
            return name.to_owned();
        }
        "Agent".to_owned()
    }

    fn agent_auth_browser_flags(&self, agent_id: &str, prompt: &Value) -> BrowserFlags {
        let desktop = !crate::settings_about::is_web(self);
        browser_flags(
            prompt,
            self.chat.acp.auto_open_browser_url.get(agent_id),
            desktop,
            &self.agent_auth_name(agent_id),
        )
    }

    /// The browser prompts that should open by themselves and have not yet,
    /// marked opened. A new URL for the same agent opens again.
    pub(crate) fn agent_auth_due_opens(&mut self) -> Vec<String> {
        // Only a browser prompt keeps its mark: any other prompt kind lets a later browser
        // prompt for the same URL open again.
        self.agent_auth.auto_opened.retain(|agent_id, _| {
            self.chat
                .acp
                .pending_sign_in
                .get(agent_id)
                .and_then(|prompt| prompt.get("kind"))
                .and_then(Value::as_str)
                == Some("browser")
        });
        let mut due = Vec::new();
        for (agent_id, prompt) in &self.chat.acp.pending_sign_in {
            if prompt.get("kind").and_then(Value::as_str) != Some("browser")
                || !self.agent_auth_browser_flags(agent_id, prompt).auto_open
            {
                continue;
            }
            let url = prompt
                .get("url")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if self
                .agent_auth
                .auto_opened
                .get(agent_id)
                .map(String::as_str)
                != Some(url)
            {
                due.push((agent_id.clone(), url.to_owned()));
            }
        }
        for (agent_id, url) in &due {
            self.agent_auth
                .auto_opened
                .insert(agent_id.clone(), url.clone());
        }
        due.into_iter().map(|(_, url)| url).collect()
    }

    /// React's auto-open effect: a failed open keeps the visible Open and
    /// Copy as the fallback. Never logs the URL.
    pub(crate) fn agent_auth_tick(&mut self, tx: &mut Tx) {
        for url in self.agent_auth_due_opens() {
            if tx.open_url(&url).is_err() {
                log::warn!("[agent-auth] the sign-in page did not auto-open");
                self.toasts.push(
                    self.now,
                    ui::overlay::ToastKind::Error,
                    "The sign-in page did not open. Use Open or Copy below.",
                    None,
                );
            }
        }
    }

    pub(crate) fn agent_auth_dismiss(&mut self, agent_id: String) {
        let prompt = self.chat.acp.pending_sign_in.get(&agent_id).cloned();
        let kind = prompt
            .as_ref()
            .and_then(|prompt| prompt.get("kind"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        // A browser prompt is only a hint: dismissing it leaves authenticate
        // running, as React's `clearPendingSignIn` does. An unanswered
        // elicitation instead needs the agent's cancel.
        if kind == "browser" {
            self.acp_step(Event::ClearPendingSignIn(agent_id));
            return;
        }
        let accepted = prompt
            .as_ref()
            .filter(|_| kind == "elicitation")
            .and_then(|prompt| prompt.get("requestId").and_then(Value::as_str))
            .is_some_and(|request| {
                self.agent_auth
                    .accepted
                    .contains(&prompt_key(&agent_id, request))
            });
        if accepted {
            self.acp_step(Event::ClearPendingSignIn(agent_id));
        } else {
            self.acp_step(Event::RespondAgentSignIn(agent_id, "cancel".to_owned()));
        }
    }

    pub(crate) fn agent_auth_forget_accept(&mut self, agent_id: &str, request_id: &str) {
        self.agent_auth
            .accepted
            .remove(&prompt_key(agent_id, request_id));
    }

    /// Drop prompt-local input once the model no longer shows that prompt.
    pub(crate) fn agent_auth_prune(&mut self) {
        self.agent_auth.browsers.retain(|agent_id, _| {
            self.chat
                .acp
                .pending_sign_in
                .get(agent_id)
                .and_then(|prompt| prompt.get("kind"))
                .and_then(Value::as_str)
                == Some("browser")
        });
        self.agent_auth.accepted.retain(|key| {
            let Some((agent_id, request_id)) = key.split_once('\0') else {
                return false;
            };
            self.chat
                .acp
                .pending_sign_in
                .get(agent_id)
                .is_some_and(|prompt| {
                    prompt.get("kind").and_then(Value::as_str) == Some("elicitation")
                        && prompt.get("requestId").and_then(Value::as_str) == Some(request_id)
                })
        });
    }

    pub(crate) fn agent_auth_accept(&mut self, agent_id: String) {
        if let Some(request) = self
            .chat
            .acp
            .pending_sign_in
            .get(&agent_id)
            .and_then(|prompt| prompt.get("requestId").and_then(Value::as_str))
        {
            self.agent_auth
                .accepted
                .insert(prompt_key(&agent_id, request));
        }
        self.acp_step(Event::RespondAgentSignIn(agent_id, "accept".to_owned()));
    }

    /// `handleDeliver`: the loopback redirect goes to the host without ever
    /// entering a log line.
    pub(crate) fn agent_auth_complete(&mut self, agent_id: String) {
        let url = self
            .agent_auth
            .browsers
            .entry(agent_id.clone())
            .or_default()
            .redirect
            .text
            .trim()
            .to_owned();
        if !loopback(&url) {
            self.toasts.push(self.now, ui::overlay::ToastKind::Error, "Paste the failed localhost address your browser landed on (http://localhost or 127.0.0.1).", None);
            return;
        }
        self.agent_auth
            .browsers
            .entry(agent_id.clone())
            .or_default()
            .delivering = true;
        self.command(
            WsRequestType::AcpDeliverAuthRedirect,
            json!({ "agentId": agent_id, "url": url }),
            Pending::AgentAuthRedirect(agent_id),
        );
    }

    pub(crate) fn agent_auth_redirect_settled(
        &mut self,
        agent_id: String,
        result: Result<Option<Value>, WsError>,
    ) {
        if let Some(browser) = self.agent_auth.browsers.get_mut(&agent_id) {
            browser.delivering = false;
        }
        match result {
            Ok(reply) => {
                let status = reply
                    .as_ref()
                    .and_then(|r| r.get("status"))
                    .and_then(Value::as_i64)
                    .unwrap_or_default();
                if (200..400).contains(&status) {
                    self.agent_auth.browsers.remove(&agent_id);
                    self.toasts.push(
                        self.now,
                        ui::overlay::ToastKind::Success,
                        "Redirect delivered — finishing sign-in.",
                        None,
                    );
                    self.acp_step(Event::CompleteBrowserAuth(agent_id));
                } else {
                    self.toasts.push(self.now, ui::overlay::ToastKind::Error, format!("The agent's sign-in listener returned HTTP {status}. Check the pasted address and try again."), None);
                }
            }
            Err(e) => {
                log::warn!("[agent-auth] auth redirect delivery request failed");
                self.toasts
                    .push(self.now, ui::overlay::ToastKind::Error, e.message, None);
            }
        }
    }
}

fn link_row(
    t: &'static Tokens,
    url: &str,
    copy_label: &'static str,
    copy_success: &'static str,
    open: bool,
) -> El {
    let c = &t.colors;
    let (open_url, copy_url) = (url.to_owned(), url.to_owned());
    let mut row = row().key("link").w_full().gap(8.0).items_center().child(
        text(url.to_owned())
            .font(mono(12.0, 400.0, 16.0))
            .color(c.muted_foreground)
            .single_line()
            .truncate()
            .min_w(0.0)
            .grow(1.0)
            .px(8.0)
            .py(6.0)
            .radius(6.0)
            .fill(c.muted.alpha(0.4))
            .border(1.0, c.border.alpha(0.6)),
    );
    if open {
        row = row.child(
            Button::new("Open")
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Sm)
                .build(t)
                .key("open")
                .on_press_tx(move |_: &mut State, tx: &mut Tx| {
                    if tx.open_url(&open_url).is_err() {
                        log::warn!("[agent-auth] the sign-in page did not open");
                    }
                }),
        );
    }
    row.child(
        Button::new(copy_label)
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Sm)
            .build(t)
            .key("copy")
            .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                tx.copy(copy_url.clone());
                s.toasts
                    .push(s.now, ui::overlay::ToastKind::Success, copy_success, None);
            }),
    )
}

fn browser_dialog(
    s: &State,
    t: &'static Tokens,
    agent_id: &str,
    prompt: &Value,
    layer: &mut Vec<El>,
) {
    let c = &t.colors;
    let name = s.agent_auth_name(agent_id);
    let url = prompt
        .get("url")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let browser = s
        .agent_auth
        .browsers
        .get(agent_id)
        .cloned()
        .unwrap_or_default();
    let input_agent = agent_id.to_owned();
    let input = Input::new(&browser.redirect)
        .placeholder("http://127.0.0.1:PORT/callback?code=…")
        .label("Paste the redirect address")
        .disabled(browser.delivering)
        .build(t)
        .key("redirect")
        .on_edit(move |s: &mut State| {
            &mut s
                .agent_auth
                .browsers
                .entry(input_agent.clone())
                .or_default()
                .redirect
        })
        .on_submit({
            let agent_id = agent_id.to_owned();
            move |s: &mut State, _tx: &mut Tx| {
                if !s
                    .agent_auth
                    .browsers
                    .get(&agent_id)
                    .is_some_and(|browser| browser.delivering)
                {
                    s.agent_auth_complete(agent_id.clone());
                }
            }
        });
    let flags = s.agent_auth_browser_flags(agent_id, prompt);
    let mut body = col()
        .key("browser-body")
        .w_full()
        .gap(16.0)
        .items_stretch()
        .child(link_row(t, url, "Copy", "Sign-in URL copied", true));
    if !flags.agent_opened {
        body = body.child(col().key("redirect-field").gap(8.0).items_stretch().child(text("Paste the redirect address").font(sans(12.0, 500.0, 16.0)).color(c.foreground)).child(input).child(text("After signing in, your browser fails to load a localhost address — copy it from the address bar and paste it here. Only localhost/127.0.0.1 addresses are accepted.").font(sans(12.0, 400.0, 17.0)).color(c.muted_foreground).wrap()));
    }
    let id = agent_id.to_owned();
    let id_complete = agent_id.to_owned();
    let id_close = agent_id.to_owned();
    let can = !browser.delivering && !browser.redirect.text.trim().is_empty();
    let mut dialog = Dialog::new(
        format!("agent-auth-browser-{agent_id}"),
        format!("Finish signing in to {name}"),
    )
    .description(browser_description(&name, flags))
    .width(520.0)
    .child(body)
    .footer(
        Button::new("Dismiss")
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Sm)
            .disabled(browser.delivering)
            .build(t)
            .key("dismiss")
            .on_press(move |s: &mut State| s.agent_auth_dismiss(id.clone())),
    );
    if !flags.agent_opened {
        dialog = dialog.footer(
            Button::new(if browser.delivering {
                "Delivering…"
            } else {
                "Complete sign-in"
            })
            .size(ButtonSize::Sm)
            .disabled(!can)
            .build(t)
            .key("complete")
            .on_press(move |s: &mut State| s.agent_auth_complete(id_complete.clone())),
        );
    }
    dialog
        .open(true)
        .on_close(move |s: &mut State| s.agent_auth_dismiss(id_close.clone()))
        .build(t, layer);
}

fn elicitation_dialog(
    s: &State,
    t: &'static Tokens,
    agent_id: &str,
    prompt: &Value,
    layer: &mut Vec<El>,
) {
    let c = &t.colors;
    let name = s.agent_auth_name(agent_id);
    let url = prompt
        .get("url")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let message = prompt
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let request = prompt
        .get("requestId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let accepted = s
        .agent_auth
        .accepted
        .contains(&prompt_key(agent_id, &request));
    let mut body = col()
        .key("elicitation-body")
        .w_full()
        .gap(16.0)
        .items_stretch();
    if let Some((text_before, code)) = split_code(message) {
        let copy_code = code.clone();
        body = body
            .child(
                text(text_before)
                    .font(sans(14.0, 400.0, 20.0))
                    .color(c.foreground)
                    .wrap(),
            )
            .child(
                row()
                    .key("code-row")
                    .gap(8.0)
                    .items_center()
                    .child(
                        text(code)
                            .font(mono(18.0, 600.0, 24.0))
                            .color(c.foreground)
                            .grow(1.0)
                            .center()
                            .px(12.0)
                            .py(8.0)
                            .radius(6.0)
                            .fill(c.muted.alpha(0.4))
                            .border(1.0, c.border.alpha(0.6)),
                    )
                    .child(
                        Button::new("Copy code")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .build(t)
                            .key("copy-code")
                            .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                                tx.copy(copy_code.clone());
                                s.toasts.push(
                                    s.now,
                                    ui::overlay::ToastKind::Success,
                                    "Code copied",
                                    None,
                                );
                            }),
                    ),
            );
    } else {
        body = body.child(
            text(message.to_owned())
                .font(sans(14.0, 400.0, 20.0))
                .color(c.foreground)
                .wrap(),
        );
    }
    body = body.child(link_row(t, url, "Copy link", "Link copied", false));
    let id_open = agent_id.to_owned();
    let open_url = url.to_owned();
    let id_dismiss = agent_id.to_owned();
    let id_close = agent_id.to_owned();
    Dialog::new(
        format!("agent-auth-elicitation-{agent_id}"),
        format!("Sign in to {name}"),
    )
    .description(if accepted {
        "Finish signing in on the page that opened. This closes on its own when sign-in is done."
    } else {
        "Open the sign-in page on this or any other device and enter the code below."
    })
    .width(480.0)
    .child(body)
    .footer(
        Button::new(if accepted { "Hide" } else { "Cancel sign-in" })
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Sm)
            .build(t)
            .key("dismiss")
            .on_press(move |s: &mut State| s.agent_auth_dismiss(id_dismiss.clone())),
    )
    .footer(
        Button::new("Open sign-in page")
            .size(ButtonSize::Sm)
            .build(t)
            .key("open-sign-in")
            .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                if tx.open_url(&open_url).is_err() {
                    log::warn!("[agent-auth] the sign-in page did not open");
                }
                if !s
                    .agent_auth
                    .accepted
                    .contains(&prompt_key(&id_open, &request))
                {
                    s.agent_auth_accept(id_open.clone());
                }
            }),
    )
    .open(true)
    .on_close(move |s: &mut State| s.agent_auth_dismiss(id_close.clone()))
    .build(t, layer);
}

/// Every pending agent sign-in prompt, as React's global host shows them.
pub fn dialog(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    for (agent_id, prompt) in &s.chat.acp.pending_sign_in {
        match prompt.get("kind").and_then(Value::as_str) {
            Some("elicitation") => elicitation_dialog(s, t, agent_id, prompt, layer),
            Some("browser") => browser_dialog(s, t, agent_id, prompt, layer),
            _ => {}
        }
    }
}
