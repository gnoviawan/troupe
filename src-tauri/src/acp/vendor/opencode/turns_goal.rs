//! `/goal` in a chat. A goal can run for long, and its controls wait while a
//! prompt turn is open. So the turn ends once the goal's work starts, or
//! after a short wait, and the rest runs as work outside a turn.

use serde_json::{json, Value};

use super::watch::{Sign, Watch};
use super::{short, tell, Command, Sent, Turns};
use crate::acp::vendor::opencode::{Ctx, Out, Role};

pub(super) fn brief(role: Role, command: &Command) -> bool {
    role == Role::Chat && command.name == "goal"
}

impl Turns {
    /// OpenCode took a goal command. Returns the reply when it goes at once.
    pub(super) fn goal(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        session: &str,
        command: Command,
        sent: Sent,
        frame: Value,
    ) -> Option<Value> {
        let (now, times, probing) = (ctx.now, self.times, self.probing);
        let Some(turn) = self.chats.get_mut(session) else {
            return Some(frame);
        };
        let mut watch = match sent.carried {
            Some(mut watch) => {
                watch.nudged(now, &times);
                watch
            }
            None if command.quiet => {
                turn.calls.clear();
                return Some(frame);
            }
            None => Watch::new(now, &times, probing, true),
        };
        for sign in sent.early {
            watch.saw(sign, now, &times);
        }
        turn.watch = Some(watch);
        // What follows belongs to this turn's group.
        turn.marked = true;
        let start = if probing {
            times.start
        } else {
            times.start_blind
        };
        let until = if command.quiet { now } else { now + start };
        turn.held = Some(super::Held {
            reply: frame,
            command: Some(command),
            limit: None,
            check: Some(until),
        });
        self.step(ctx, out, session);
        None
    }

    /// Whether the held goal turn of `session` ends now, with work going on.
    pub(super) fn goal_due(&self, ctx: &Ctx, session: &str) -> bool {
        let Some(turn) = self.chats.get(session) else {
            return false;
        };
        let (Some(held), Some(watch)) = (&turn.held, &turn.watch) else {
            return false;
        };
        held.command.as_ref().is_some_and(|c| brief(self.role, c))
            && (watch.output || held.check.is_some_and(|at| at <= ctx.now))
    }

    /// End the held goal turn and let its work go on outside it.
    pub(super) fn hand_over(&mut self, ctx: &mut Ctx, out: &mut Out, session: &str) {
        let Some(turn) = self.chats.get_mut(session) else {
            return;
        };
        let Some(held) = turn.held.take() else { return };
        if let Some(watch) = &mut turn.watch {
            watch.expect_none();
            if watch.output || watch.busy {
                turn.working = true;
                turn.handed = true;
                if let Some(chat) = ctx.chats.get_mut(session) {
                    chat.working = true;
                }
                // Before the reply: the driver takes it up when the turn ends.
                tell(out, session, "turns.handover", json!({}));
            }
        }
        log::info!(
            "[acp-opencode] the goal in {} goes on outside its turn",
            short(session)
        );
        out.host.push(held.reply);
    }

    /// A goal command was refused: the work it passed goes on.
    pub(super) fn carry_on(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        session: &str,
        watch: Watch,
        early: Vec<Sign>,
    ) {
        let Some(turn) = self.chats.get_mut(session) else {
            return;
        };
        let mut watch = watch;
        for sign in early {
            watch.saw(sign, ctx.now, &self.times);
        }
        turn.watch = Some(watch);
        turn.marked = true;
        turn.working = true;
        turn.handed = true;
        if let Some(chat) = ctx.chats.get_mut(session) {
            chat.working = true;
        }
        tell(out, session, "turns.handover", json!({}));
    }
}
