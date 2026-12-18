//! Add a computer's state (build contract 2026-12-18, mockup `AddComputer.dc.html`; React
//! `AddComputerSteps.tsx`): the three ways to bring another computer into this account. It has
//! a screen: install and sign in, it appears by itself. It's a server: run the request command
//! there and approve its 6-digit code here, through the account's join-request approval. I have a
//! link: paste a pairing link, through Add host's path. The view is `add_computer_view.rs`.
//!
//! The surface that shows the steps calls [`State::add_computer_show`] and
//! [`State::add_computer_hide`]; while they show, the account is read every
//! [`WATCH_SECS`], so a new computer or a server's join request appears by itself.

#![cfg_attr(not(test), expect(dead_code, reason = "the redesign's slices mount these steps; drop this when one does"))]

use rune::{TextEdit, Tx};

use crate::State;

/// The stable release page, where Troupe is downloaded (React `TROUPE_DOWNLOAD_URL`).
pub(crate) const DOWNLOAD_URL: &str = "https://github.com/gnoviawan/troupe/releases/latest";

/// How often the account is read while the steps show (React `ADD_COMPUTER_WATCH_MS`).
pub(crate) const WATCH_SECS: f64 = 5.0;

/// How long the Copy button shows its check.
const COPIED_SECS: f64 = 2.0;

/// A code no request matched waits this long for the account read it asked for.
const RETRY_SECS: f64 = 10.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Screen,
    Server,
    Link,
}

impl Tab {
    pub const ALL: [Tab; 3] = [Tab::Screen, Tab::Server, Tab::Link];

    /// The tab's copy key.
    pub const fn label_key(self) -> &'static str {
        match self {
            Tab::Screen => "addComputer.tab.screen",
            Tab::Server => "addComputer.tab.server",
            Tab::Link => "addComputer.tab.link",
        }
    }
}

/// A typed code no pending request matched: the account read asked for, and its deadline.
#[derive(Clone, Debug, PartialEq)]
struct Retry {
    code: String,
    after_seq: u64,
    until: f64,
}

#[derive(Default)]
pub struct AddComputerUi {
    pub tab: Tab,
    /// Some surface shows the steps; the account is watched while it does.
    pub showing: bool,
    next_watch: Option<f64>,
    pub code: TextEdit,
    pub link: TextEdit,
    /// The join request being approved: `(request_id, server name)`.
    pub approving: Option<(String, String)>,
    retry: Option<Retry>,
    /// The server that joined with the last approval.
    pub joined: Option<String>,
    pub server_error: Option<String>,
    pub link_error: Option<String>,
    pub copied_until: Option<f64>,
}

fn code_digits(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).take(6).collect()
}

impl State {
    /// The steps came into view on `tab`.
    pub(crate) fn add_computer_show(&mut self, tab: Tab) {
        let next_watch = Some(self.now + WATCH_SECS);
        self.add_computer = AddComputerUi { tab, showing: true, next_watch, ..Default::default() };
        log::info!("[add-computer] showing the steps ({tab:?})");
    }

    /// The steps left view: stop watching the account.
    pub(crate) fn add_computer_hide(&mut self) {
        self.add_computer.showing = false;
        self.add_computer.next_watch = None;
        self.add_computer.retry = None;
    }

    pub(crate) fn add_computer_pick(&mut self, tab: Tab) {
        self.add_computer.tab = tab;
    }

    /// The GitHub login this client is signed in with; the screen and server tabs need it.
    pub(crate) fn add_computer_login(&self) -> Option<String> {
        let session = self.troupe_connect.model.session.as_ref()?;
        session.user.as_ref().map(|u| u.github_login.clone())
    }

    /// The server tab's command, for the signed-in account.
    pub(crate) fn add_computer_command(&self) -> Option<String> {
        let login = self.add_computer_login()?;
        Some(model::remote_access::fill("addComputer.server.command", &[("login", &login)]))
    }

    pub(crate) fn add_computer_copy_command(&mut self, tx: &mut Tx) {
        let Some(command) = self.add_computer_command() else { return };
        tx.copy(command);
        self.add_computer.copied_until = Some(self.now + COPIED_SECS);
        log::info!("[add-computer] copied the server join command");
    }

    pub(crate) fn add_computer_open_download(&mut self, tx: &mut Tx) {
        log::info!("[add-computer] opening the Troupe download page");
        if let Err(err) = tx.open_url(DOWNLOAD_URL) {
            log::warn!("[add-computer] could not open the download page: {err}");
        }
    }

    /// The typed code, when it has six digits.
    pub(crate) fn add_computer_code(&self) -> Option<String> {
        Some(code_digits(&self.add_computer.code.text)).filter(|code| code.len() == 6)
    }

    pub(crate) fn add_computer_busy(&self) -> bool {
        self.add_computer.approving.is_some() || self.add_computer.retry.is_some()
    }

    /// Approve the server whose join request printed the typed code. A code no request matches
    /// reads the account once first: the request may be newer than the last read.
    pub(crate) fn add_computer_approve(&mut self) {
        let Some(code) = self.add_computer_code() else { return };
        if self.add_computer_busy() {
            return;
        }
        self.add_computer.server_error = None;
        self.add_computer.joined = None;
        if self.add_computer_approve_matching(&code) {
            return;
        }
        self.troupe_connect_fetch_control_plane();
        self.add_computer.retry =
            Some(Retry { code, after_seq: self.troupe_connect.fleet_seq, until: self.now + RETRY_SECS });
    }

    /// Send the approval for the request `code` belongs to; false when none matches.
    fn add_computer_approve_matching(&mut self, code: &str) -> bool {
        let Some(request) =
            self.troupe_connect.model.pending_requests.iter().find(|r| code_digits(&r.code) == code).cloned()
        else {
            return false;
        };
        log::info!("[add-computer] approving a server join request");
        self.troupe_connect.approval_codes.insert(request.request_id.clone(), TextEdit::new(code));
        self.add_computer.approving = Some((request.request_id.clone(), request.display_name));
        self.troupe_connect_approve_pending(&request.request_id);
        true
    }

    fn add_computer_no_match(&mut self) {
        log::warn!("[add-computer] no join request matches the typed code");
        self.add_computer.server_error = Some(model::device_trust::copy::APPROVAL_CODE_INVALID.to_owned());
    }

    /// The account answered an approval (`ConnectControlAsk::ApproveHostRequest`).
    pub(crate) fn add_computer_join_replied(&mut self, request_id: &str, ok: bool) {
        let Some((id, server)) = self.add_computer.approving.take() else { return };
        if id != request_id {
            self.add_computer.approving = Some((id, server));
            return;
        }
        if ok {
            self.add_computer.joined = Some(server);
            self.add_computer.code = TextEdit::default();
        } else {
            log::warn!("[add-computer] approving a server join request failed");
            let message = self.troupe_connect.model.error.clone();
            self.add_computer.server_error =
                Some(message.unwrap_or_else(|| model::device_trust::copy::APPROVAL_CODE_INVALID.to_owned()));
        }
    }

    /// Open the pasted link through Add host's path; the error shows under the field.
    pub(crate) fn add_computer_connect_link(&mut self) {
        let raw = self.add_computer.link.text.clone();
        match self.open_connect_link(&raw) {
            Ok(()) => {
                self.add_computer.link_error = None;
                self.add_computer.link = TextEdit::default();
            }
            Err(message) => self.add_computer.link_error = Some(message),
        }
    }

    /// Watch the account, retry a waiting code, keep the code field to six digits and end the
    /// Copy check.
    pub(crate) fn add_computer_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        let mut changed = false;
        let cleaned = code_digits(&self.add_computer.code.text);
        if cleaned != self.add_computer.code.text {
            self.add_computer.code = TextEdit::new(cleaned);
            changed = true;
        }
        if self.add_computer.copied_until.is_some_and(|until| until <= now) {
            self.add_computer.copied_until = None;
            changed = true;
        }
        if let Some(retry) = self.add_computer.retry.clone()
            && (self.troupe_connect.fleet_floor >= retry.after_seq || now >= retry.until)
        {
            self.add_computer.retry = None;
            if !self.add_computer_approve_matching(&retry.code) {
                self.add_computer_no_match();
            }
            changed = true;
        }
        if self.add_computer.showing && self.add_computer_login().is_some() {
            match self.add_computer.next_watch {
                Some(at) if at <= now => {
                    self.troupe_connect_fetch_control_plane();
                    self.add_computer.next_watch = Some(now + WATCH_SECS);
                }
                None => self.add_computer.next_watch = Some(now + WATCH_SECS),
                Some(_) => {}
            }
        }
        let next = [
            self.add_computer.copied_until,
            self.add_computer.retry.as_ref().map(|r| r.until),
            self.add_computer.next_watch.filter(|_| self.add_computer.showing),
        ]
        .into_iter()
        .flatten()
        .reduce(f64::min);
        (changed, next)
    }
}
