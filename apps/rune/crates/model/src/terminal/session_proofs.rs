//! Kani proofs for the shell session: `cargo kani -p model`, see `docs/quality/invariants.md`.
//!
//! Not one run of events but one step from any state that keeps the rule, so it holds after any
//! number of them. An id is none or one of two: the reducer only asks whether two are equal.

use super::*;

fn id() -> Option<String> {
    match kani::any_where(|n: &u8| *n < 3) {
        0 => None,
        1 => Some("a".to_owned()),
        _ => Some("b".to_owned()),
    }
}

fn session() -> Session {
    Session {
        session_id: id(),
        nonce: id(),
        registered: kani::any(),
        alive: kani::any(),
        trusted: kani::any(),
        mode: match kani::any_where(|n: &u8| *n < 4) {
            0 => Mode::Editor,
            1 => Mode::Pty,
            2 => Mode::Raw,
            _ => Mode::Exited,
        },
        phase: match kani::any_where(|n: &u8| *n < 5) {
            0 => Phase::Unknown,
            1 => Phase::AtPrompt,
            2 => Phase::Submitting,
            3 => Phase::Executing,
            _ => Phase::Terminated,
        },
        prompt_generation: kani::any(),
        last_exit_code: kani::any(),
        committed_submit: kani::any(),
        completion_pending: kani::any(),
        alternate_screen: kani::any(),
        held_prompt_generation: kani::any(),
        cwd: None,
    }
}

fn event() -> Event {
    match kani::any_where(|n: &u8| *n < 11) {
        0 => Event::PromptReady {
            session_id: id(),
            frame: Prompt {
                nonce: id(),
                prompt_generation: kani::any(),
                line_empty: kani::any(),
                prompt_suppressed: kani::any(),
                cwd: None,
            },
        },
        1 => Event::CommandStarted { session_id: id(), nonce: id() },
        2 => Event::CommandFinished { session_id: id(), nonce: id(), exit_code: kani::any() },
        3 => Event::Osc133,
        4 => Event::IntegrationLost,
        5 => Event::ProcessExit,
        6 => Event::CompletionPending,
        7 => Event::Desync,
        8 => Event::AlternateScreenEnter,
        9 => Event::AlternateScreenLeave,
        _ => Event::Elapsed,
    }
}

/// The editor is there only at a trusted prompt of a live, registered shell, and not over a
/// program that has the whole screen. A prompt is held back only for such a shell too, since
/// leaving that screen opens the editor for it.
fn sound(s: &Session) -> bool {
    let at_prompt = s.trusted && s.phase == Phase::AtPrompt && !s.committed_submit;
    (s.mode != Mode::Editor || (s.alive && s.registered && at_prompt && !s.alternate_screen))
        && (s.held_prompt_generation.is_none() || (s.alive && s.registered))
}

#[kani::proof]
#[kani::unwind(3)]
fn the_editor_opens_only_at_a_trusted_prompt() {
    assert!(sound(&Session::default()));
    let (mut s, event) = (session(), event());
    kani::assume(sound(&s));
    let before = s.mode;
    // The shell's own word for it: this session, with its secret, at an empty line it hid.
    let asked = match &event {
        Event::PromptReady { session_id, frame } => {
            session_id.is_some() && *session_id == s.session_id && frame.nonce.is_some() && frame.nonce == s.nonce && frame.line_empty == Some(true) && frame.prompt_suppressed == Some(true)
        }
        Event::AlternateScreenLeave => s.held_prompt_generation.is_some(),
        _ => false,
    };
    reduce(&mut s, &event);
    assert!(sound(&s));
    assert!(s.mode != Mode::Editor || before == Mode::Editor || asked);
}
