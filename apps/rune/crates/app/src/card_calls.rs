//! The project's MCP tools for cards in replies (`Query` and `Mutation`), through the host's
//! `/mcp-servers/call`. The host runs a tool that only reads at once and answers
//! `NEEDS_APPROVAL` for any other; the card then asks the reader, and the same call goes out again
//! as approved.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use client::http::{HttpError, HttpRequest, Method};
use rune::Tx;
use serde_json::{Value, json};
use ui::markdown::{CardAsk, CardCall, CardReply};

use crate::State;
use crate::host::Fetch;

/// A card's read runs again no sooner than this after its last, so a dragged slider that is an
/// argument asks for where it stops and not for every step.
const SETTLE: f64 = 0.3;

/// How many calls run at once.
const MAX_INFLIGHT: usize = 6;

/// Why a mutation nobody heard back from is not sent again.
const MAYBE: &str = "No answer came back, so it may have run. Check before you try again.";

/// A statement of one card.
type Place = (String, String);

/// The reads drawn cards still need: the newest question of each statement, and its chat.
type Wanted = Rc<RefCell<BTreeMap<Place, (Option<String>, CardCall)>>>;

#[derive(Default)]
pub(crate) struct CardCalls {
    pub(crate) wanted: Wanted,
    /// The calls that are out, and their chats.
    pub(crate) running: Vec<(Option<String>, CardCall)>,
    /// When each statement last read.
    read: BTreeMap<Place, f64>,
    /// The steps after a mutation, for the next tick.
    asks: Vec<(Option<String>, CardAsk)>,
    #[cfg(test)]
    pub(crate) sent: Vec<Value>,
}

fn place(call: &CardCall) -> Place {
    (call.card.clone(), call.statement.clone())
}

/// Notes what a card that is being drawn needs, and wakes the window for it.
pub(crate) fn want(wanted: &Wanted, session: Option<&str>, calls: &[CardCall], wake: Option<&rune::Waker>) {
    let mut wanted = wanted.borrow_mut();
    let mut new = false;
    for call in calls {
        let before = wanted.insert(place(call), (session.map(str::to_owned), call.clone()));
        new |= before.is_none_or(|(_, held)| held != *call);
    }
    if new && let Some(wake) = wake {
        wake();
    }
}

fn reply(result: Result<Value, HttpError>, mutation: bool) -> CardReply {
    match result {
        Ok(Value::Object(mut data)) => CardReply::Done(data.remove("result").unwrap_or_default()),
        Ok(_) => CardReply::Done(Value::Null),
        Err(HttpError::Refused { code, .. }) if code == "NEEDS_APPROVAL" => CardReply::Asks,
        // It ran, and only what it said cannot be shown.
        Err(HttpError::Refused { code, .. }) if mutation && code == "MCP_RESULT_TOO_LARGE" => CardReply::Done(Value::Null),
        Err(HttpError::Refused { code, .. }) if mutation && code == "MCP_TIMEOUT" => CardReply::Failed(MAYBE.into()),
        Err(HttpError::Refused { message, .. }) => CardReply::Failed(message),
        Err(_) if mutation => CardReply::Failed(MAYBE.into()),
        Err(_) => CardReply::Failed("No answer came back.".into()),
    }
}

impl State {
    /// Sends the reads cards wait for and runs what a finished call left to do. When it wants to
    /// run next.
    pub(crate) fn card_calls_tick(&mut self, now: f64, tx: &mut Tx) -> Option<f64> {
        for (session, ask) in std::mem::take(&mut self.session.chat.card_calls.asks) {
            self.card_asked(session.as_deref(), ask, tx);
        }
        if self.session.chat.card_calls.wanted.borrow().is_empty() {
            return None;
        }
        let wanted = self.session.chat.card_calls.wanted.take();
        // Reads can wait their turn past the moment the reader turns cards off.
        if !self.settings.bool(crate::chat_cards::SETTING) {
            return None;
        }
        let mut next: Option<f64> = None;
        for (place, (session, call)) in wanted {
            let calls = &mut self.session.chat.card_calls;
            if calls.running.iter().any(|(_, running)| running.card == call.card && running.same(&call)) {
                continue;
            }
            let from = calls.read.get(&place).map_or(now, |at| at + SETTLE);
            // A full house needs no wake: an answer brings one.
            if from > now || calls.running.len() >= MAX_INFLIGHT {
                next = next.into_iter().chain((from > now).then_some(from)).reduce(f64::min);
                calls.wanted.borrow_mut().insert(place, (session, call));
                continue;
            }
            calls.read.insert(place, now);
            self.card_call(session, call, false);
        }
        next
    }

    pub(crate) fn card_call(&mut self, session: Option<String>, call: CardCall, allowed: bool) {
        let project = session.as_ref().and_then(|id| self.project_of(&crate::composer::Host::Chat(id.clone()))).unwrap_or_default();
        log::info!("[chat] a card calls {} (allowed: {allowed})", call.tool);
        let body = json!({ "projectId": project, "chatId": session, "tool": call.tool, "arguments": call.args, "approved": allowed });
        #[cfg(test)]
        self.session.chat.card_calls.sent.push(body.clone());
        let Some(host) = self.session.host.as_mut() else {
            self.card_answered(session, call, CardReply::Failed("Troupe is not connected.".into()));
            return;
        };
        self.session.chat.card_calls.running.push((session.clone(), call.clone()));
        let request = HttpRequest { method: Method::Post, path: "/mcp-servers/call".into(), body: Some(body), command_id: None };
        host.request(request, Fetch::CardCall { session, call: Box::new(call) });
    }

    pub(crate) fn card_call_replied(&mut self, session: Option<String>, call: CardCall, result: Result<Value, HttpError>) {
        let running = &mut self.session.chat.card_calls.running;
        if let Some(at) = running.iter().position(|(_, one)| *one == call) {
            running.swap_remove(at);
        }
        if let Err(e) = &result {
            log::info!("[chat] a card's call of {} ended: {}", call.tool, if let HttpError::Refused { code, .. } = e { code.as_str() } else { "no answer" });
        }
        let reply = reply(result, call.mutation);
        self.card_answered(session, call, reply);
    }

    /// The link was replaced, and the answers to what was out went with it. Reads go out again; a
    /// mutation may have run, so the reader has to look.
    pub(crate) fn card_calls_link_replaced(&mut self) {
        for (session, call) in std::mem::take(&mut self.session.chat.card_calls.running) {
            if call.mutation {
                self.card_answered(session, call, CardReply::Failed(MAYBE.into()));
            } else {
                self.session.chat.card_calls.wanted.borrow_mut().entry(place(&call)).or_insert((session, call));
            }
        }
    }

    fn card_answered(&mut self, session: Option<String>, call: CardCall, reply: CardReply) {
        // Not `touch_card`: an answer must not close the panel the reader has open elsewhere.
        let view = self.session.chat.card_views.entry(call.card.clone()).or_default();
        let asks = view.answer(call, reply);
        self.session.chat.card_calls.asks.extend(asks.into_iter().map(|ask| (session.clone(), ask)));
    }
}
