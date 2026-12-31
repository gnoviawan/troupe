//! A command sent from the command editor, through whatever the host, the shell and the user do
//! meanwhile. The rule: it always ends. If that broke, the editor would wait for ever after Return,
//! and the user would have to close the terminal.

use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

use super::session::{Mode, Phase};
use super::store::{Lifecycle, RpcResult, Store};

const T: &str = "t1";

#[derive(Clone, Debug)]
enum Step {
    /// The user types a command and presses Return.
    Submit,
    /// The host answers the oldest submit it has not answered. A connection that dies answers too.
    Answer(RpcResult),
    /// The shell shows a prompt, which the host hides for the editor or not.
    Prompt { hidden: bool, newer: bool },
    Started,
    Finished,
    /// A frame of another shell: it names another session, or not the secret.
    Stranger(&'static str),
    /// The shell announces itself, as the same one or as another.
    Init { same: bool },
    Desync,
    /// This client lost frames and takes no more word of this shell.
    Invalidate,
    Screen(bool),
    LeaveEditor,
    Exit,
    /// The terminal closes. Its id can come back.
    Forget,
}

fn result() -> impl Strategy<Value = RpcResult> {
    prop::sample::select(&[RpcResult::Accepted, RpcResult::PreWrite, RpcResult::Partial, RpcResult::NotStarted][..])
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        8 => Just(Step::Submit),
        6 => result().prop_map(Step::Answer),
        8 => (prop::bool::weighted(0.85), prop::bool::weighted(0.85)).prop_map(|(hidden, newer)| Step::Prompt { hidden, newer }),
        4 => Just(Step::Started),
        3 => Just(Step::Finished),
        2 => prop::sample::select(&["PromptReady", "CommandStarted", "CommandFinished", "Desync"][..]).prop_map(Step::Stranger),
        3 => prop::bool::weighted(0.7).prop_map(|same| Step::Init { same }),
        1 => Just(Step::Desync),
        1 => Just(Step::Invalidate),
        4 => any::<bool>().prop_map(Step::Screen),
        1 => Just(Step::LeaveEditor),
        1 => Just(Step::Exit),
        1 => Just(Step::Forget),
    ]
}

struct World {
    store: Store,
    /// The shell's secret changes with each shell.
    shell: u32,
    generation: u64,
    /// The submits the host has not answered, each with its count.
    asked: Vec<(u32, u64)>,
    submits: u32,
}

impl World {
    fn frame(&self, kind: &str) -> Lifecycle {
        Lifecycle { kind: kind.into(), session_id: Some("s1".into()), nonce: Some(Some(format!("n{}", self.shell))), ..Lifecycle::default() }
    }

    fn prompt(&mut self, hidden: bool, newer: bool) {
        self.generation += u64::from(newer);
        let frame = Lifecycle {
            prompt_generation: Some(self.generation),
            cwd: Some("/repo".into()),
            line_empty: Some(true),
            prompt_suppressed: Some(hidden),
            ..self.frame("PromptReady")
        };
        self.store.apply(T, &frame);
    }

    fn answer(&mut self, result: RpcResult) -> Result<(), TestCaseError> {
        if self.asked.is_empty() {
            return Ok(());
        }
        let (submit, epoch) = self.asked.remove(0);
        if submit != self.submits {
            let before = self.store.read(T);
            prop_assert!(!self.store.record_submit(T, result, epoch), "the answer to an earlier command counts for this one");
            prop_assert_eq!(self.store.read(T), before);
            return Ok(());
        }
        let (counts, draft) = (self.store.is_submit_current(T, epoch), self.store.draft(T).to_owned());
        if self.store.record_submit(T, result, epoch) && matches!(result, RpcResult::Accepted | RpcResult::Partial) {
            // As the app does (`submit_replied`).
            self.store.submit_accepted(T);
        }
        let refused = matches!(result, RpcResult::PreWrite | RpcResult::NotStarted);
        prop_assert!(!refused || self.store.draft(T) == draft, "a refused command is still in the editor");
        if counts && result != RpcResult::Accepted {
            prop_assert!(self.store.read(T).phase != Phase::Submitting, "it waits on after {:?}", result);
        }
        Ok(())
    }

    fn step(&mut self, step: &Step) -> Result<(), TestCaseError> {
        match step {
            Step::Submit => {
                let mode = self.store.read(T).mode;
                self.store.offer(T, mode, "ls");
                if let Some(token) = self.store.begin_submit(T) {
                    self.submits += 1;
                    self.asked.push((self.submits, token.epoch));
                }
            }
            Step::Answer(result) => self.answer(*result)?,
            Step::Prompt { hidden, newer } => self.prompt(*hidden, *newer),
            Step::Started => {
                let sent = self.store.read(T).phase == Phase::Submitting;
                self.store.apply(T, &self.frame("CommandStarted"));
                prop_assert!(!sent || self.store.read(T).phase == Phase::Executing, "a late refusal would open the editor over a running command");
            }
            Step::Finished => self.store.apply(T, &self.frame("CommandFinished")),
            Step::Stranger(kind) => {
                let other = Lifecycle { nonce: Some(Some("another".into())), prompt_generation: Some(self.generation + 1), ..self.frame(kind) };
                let before = self.store.read(T);
                self.store.apply(T, &other);
                prop_assert_eq!(self.store.read(T), before, "{} without the secret did something", kind);
            }
            Step::Init { same } => {
                self.shell += u32::from(!same);
                self.store.apply(T, &self.frame("InitShell"));
            }
            Step::Desync => self.store.apply(T, &self.frame("Desync")),
            Step::Invalidate => self.store.invalidate(T, crate::Level::Info),
            Step::Screen(on) => self.store.apply_screen(T, *on),
            Step::LeaveEditor => self.store.leave_editor(T),
            Step::Exit => self.store.process_exited(T),
            Step::Forget => self.store.forget(T),
        }
        self.check()
    }

    fn check(&self) -> Result<(), TestCaseError> {
        let s = self.store.read(T);
        let answer_comes = self.asked.iter().any(|(_, epoch)| self.store.is_submit_current(T, *epoch));
        prop_assert!(s.phase != Phase::Submitting || answer_comes || s.committed_submit, "it waits, and no answer will count: {:?}", s);
        let at_prompt = s.alive && s.registered && s.trusted && s.phase == Phase::AtPrompt && !s.committed_submit;
        prop_assert!(s.mode != Mode::Editor || (at_prompt && !s.alternate_screen), "the editor is open where it should not be: {:?}", s);
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 384, ..ProptestConfig::default() })]

    /// Whatever happened, once the host has answered and the shell has run what it got, the editor
    /// is there for the next command.
    #[test]
    fn a_submitted_command_always_ends(steps in prop::collection::vec(step(), 1..40), last in prop::collection::vec(result(), 40)) {
        let mut world = World { store: Store::default(), shell: 1, generation: 0, asked: Vec::new(), submits: 0 };
        world.step(&Step::Init { same: true })?;
        world.step(&Step::Prompt { hidden: true, newer: true })?;
        for step in &steps {
            world.step(step)?;
        }
        for result in last {
            world.answer(result)?;
            world.check()?;
        }
        world.step(&Step::Screen(false))?;
        if !world.store.read(T).registered || !world.store.read(T).alive {
            world.step(&Step::Init { same: true })?;
        }
        for step in [Step::Started, Step::Finished, Step::Prompt { hidden: true, newer: true }] {
            world.step(&step)?;
        }
        let s = world.store.read(T);
        prop_assert_eq!((s.mode, s.phase), (Mode::Editor, Phase::AtPrompt), "{:?}", s);
        prop_assert!(world.store.begin_submit(T).is_some(), "the next command can't be sent");
    }
}
