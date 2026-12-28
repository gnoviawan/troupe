//! ArrowUp and ArrowDown in a chat's composer, on any draft and any earlier prompts (#3012, from
//! #2569 and #2608). A second composer without earlier prompts says what the arrows do to the
//! caret alone.

use model::composer::doc::{Doc, Part, Pill};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;
use rune::TextEdit;
use ui::composer::field;

use super::*;

#[derive(Clone, Debug)]
enum Piece {
    /// Words, which wrap in a line.
    Words(usize),
    /// One word longer than a line can be.
    Unbroken(usize),
    Newline,
    Wide(usize),
    Space,
    Note,
}

fn a_text(long: usize) -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        4 => (1..40usize).prop_map(Piece::Words),
        1 => (1..300usize).prop_map(Piece::Unbroken),
        3 => Just(Piece::Newline),
        1 => (1..60usize).prop_map(Piece::Wide),
        1 => Just(Piece::Space),
        1 => Just(Piece::Note),
    ];
    prop::collection::vec(piece, 0..long).prop_map(|pieces| {
        let mut parts = Vec::new();
        for (at, piece) in pieces.iter().enumerate() {
            parts.push(match piece {
                Piece::Words(count) => Part::Text(format!("word{at} ").repeat(*count)),
                Piece::Unbroken(count) => Part::Text("x".repeat(*count)),
                Piece::Newline => Part::Text("\n".into()),
                Piece::Wide(count) => Part::Text("漢字😀".repeat(*count)),
                Piece::Space => Part::Text(" ".into()),
                Piece::Note => Part::Pill(Pill::Note { title: format!("Note {at}"), note_id: format!("note{at}") }),
            });
        }
        // As the text it is sent and recalled as.
        ui::composer::parse_display(&Doc { parts }.display_text()).display_text()
    })
}

#[derive(Clone, Debug)]
enum Step {
    Up,
    Down,
    /// The user puts the caret somewhere.
    Click(prop::sample::Index),
    SelectAll,
    Type,
    /// A note goes in as a pill, from its card in the chat.
    Pill,
    Undo,
    /// A queued prompt is sent, so the chat has one more.
    Lands,
}

fn steps() -> impl Strategy<Value = Vec<Step>> {
    let one = prop_oneof![
        12 => Just(vec![Step::Up]),
        6 => Just(vec![Step::Down]),
        2 => any::<prop::sample::Index>().prop_map(|at| vec![Step::Click(at)]),
        3 => Just(vec![Step::SelectAll, Step::Up]),
        1 => Just(vec![Step::SelectAll, Step::Down]),
        1 => Just(vec![Step::Type]),
        1 => Just(vec![Step::Pill]),
        1 => Just(vec![Step::Undo]),
        3 => Just(vec![Step::Lands]),
        2 => Just(vec![Step::Type, Step::Undo]),
        2 => Just(vec![Step::Pill, Step::Undo]),
    ];
    prop::collection::vec(one, 1..14).prop_map(|steps| steps.concat())
}

/// What the composer has to show.
struct Expected {
    /// The prompts a new walk has, newest first.
    all: Vec<String>,
    /// The prompts of the walk that runs: one that lands later is not in it.
    entries: Vec<String>,
    draft: String,
    /// The place in `entries` of the prompt that shows.
    at: Option<usize>,
}

struct World {
    rt: Runtime<State>,
    plain: Runtime<State>,
    want: Expected,
}

fn shown(rt: &Runtime<State>) -> String {
    rt.state.draft(&host()).map(|draft| field::doc_of(&draft.edit).display_text()).unwrap_or_default()
}

/// A chat with `messages`, once its composer moved from the start screen's place to its own.
fn chat(messages: &[model::acp::types::ChatMessage]) -> Runtime<State> {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        s.session.chat.acp.messages.insert("chat-1".into(), messages.to_vec());
        true
    });
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..2 {
        rt.settle_all();
        rt.frame(1.0);
    }
}

fn put(rt: &mut Runtime<State>, edit: TextEdit) {
    rt.update_if(move |s, _| {
        s.draft_mut(&host()).edit = edit.clone();
        true
    });
    settle(rt);
}

impl World {
    fn new(prompts: &[String], draft: String) -> Self {
        // A reply alone is nothing to recall, but the chat then has the same composer.
        let mut messages = vec![message("reply", "agent", "reply")];
        let plain = chat(&messages);
        messages.extend(prompts.iter().enumerate().map(|(at, text)| message(&at.to_string(), "user", text)));
        let entries = model::prompt_history::entries(&messages, false);
        let mut rt = chat(&messages);
        let mut edit = field::edit_of(&ui::composer::parse_display(&draft));
        edit.set_caret(edit.text.len());
        put(&mut rt, edit);
        World { rt, plain, want: Expected { entries: entries.clone(), all: entries, draft, at: None } }
    }

    fn arrow(&mut self, up: bool) -> Result<(), TestCaseError> {
        let key = if up { Key::Up } else { Key::Down };
        focus_field(&mut self.rt, FIELD);
        focus_field(&mut self.plain, FIELD);
        let edit = self.rt.state.draft(&host()).map(|draft| draft.edit.clone()).unwrap_or_default();
        let (start, before) = edit.range();
        let (selects, was) = (start != before, shown(&self.rt));
        // The arrow keeps its column from the arrows before it: start this one anew in both.
        put(&mut self.plain, edit);
        let lines = |rt: &Runtime<State>| rt.input_visual_line(FIELD);
        prop_assert_eq!(lines(&self.rt), lines(&self.plain), "the same composer");
        press(&mut self.plain, key.clone());
        let alone = caret_at(&self.plain);
        // From the first line it goes to the start, or stays: anything else is another line.
        let end = was.is_empty() || alone == before || alone == if up { 0 } else { self.plain.state.draft(&host()).map_or(0, |d| d.edit.text.len()) };

        let took = recall(&mut self.rt, key);
        settle(&mut self.rt);
        if self.want.at.is_none() {
            self.want.entries = self.want.all.clone();
        }
        let last = self.want.entries.len().checked_sub(1);
        let next = match (up, self.want.at) {
            (true, None) => last.map(|_| Some(0)),
            (true, Some(at)) => Some(Some((at + 1).min(last.unwrap_or(at)))),
            (false, None) => None,
            (false, Some(at)) => Some(at.checked_sub(1)),
        };
        if took {
            prop_assert!(end, "{up} recalled off the edge line: the caret would go from {before} to {alone}");
            prop_assert!(next.is_some(), "there is nothing to recall");
            prop_assert!(!selects, "an arrow leaves a selection first");
            // At the oldest prompt nothing changes, the caret too.
            let shows = next.flatten();
            let caret = if shows == self.want.at { before } else { self.rt.state.draft(&host()).map_or(0, |d| d.edit.text.len()) };
            prop_assert_eq!(caret_at(&self.rt), caret, "the caret goes to the end of the text");
            self.want.at = shows;
        } else {
            prop_assert_eq!(shown(&self.rt), was, "the text stays");
            let at_edge = before == if up { 0 } else { self.rt.state.draft(&host()).map_or(0, |d| d.edit.text.len()) };
            prop_assert!(!at_edge || selects || next.is_none(), "an arrow at the very edge recalls");
        }
        self.check()
    }

    fn check(&self) -> Result<(), TestCaseError> {
        let want = self.want.at.map_or(&self.want.draft, |at| &self.want.entries[at]);
        prop_assert_eq!(&shown(&self.rt), want);
        let place = self.want.at.map(|at| (at + 1, self.want.entries.len()));
        prop_assert_eq!(self.rt.state.history_position(&host()), place);
        Ok(())
    }

    /// An edit makes the text the draft, for good: no undo brings the walk back.
    fn edit(&mut self, change: impl FnOnce(&mut Runtime<State>)) {
        focus_field(&mut self.rt, FIELD);
        let was = shown(&self.rt);
        change(&mut self.rt);
        settle(&mut self.rt);
        let now = shown(&self.rt);
        if now != was {
            self.want.draft = now;
            self.want.at = None;
        }
    }

    fn step(&mut self, step: &Step) -> Result<(), TestCaseError> {
        match step {
            Step::Up => self.arrow(true)?,
            Step::Down => self.arrow(false)?,
            Step::Click(index) => {
                let mut edit = self.rt.state.draft(&host()).map(|draft| draft.edit.clone()).unwrap_or_default();
                let mut at = index.index(edit.text.len() + 1);
                while !edit.text.is_char_boundary(at) {
                    at -= 1;
                }
                edit.set_caret(at);
                put(&mut self.rt, edit);
            }
            Step::SelectAll => self.edit(|rt| rt.key(KeyEvent { key: Key::Command('a'), mods: Mods { cmd: true, ..Mods::default() } })),
            Step::Type => self.edit(|rt| typed(rt, "z")),
            Step::Pill => self.edit(|rt| {
                rt.update_if(|s, tx| {
                    let note = model::notes::ThreadNote { id: "n1".into(), comment: "Remember this".into(), ..Default::default() };
                    s.session.chat.notes.by_chat.insert("chat-1".into(), vec![note]);
                    s.mention_note("chat-1", "n1", tx);
                    true
                });
            }),
            Step::Undo => self.edit(|rt| rt.key(KeyEvent { key: Key::Command('z'), mods: Mods { cmd: true, ..Mods::default() } })),
            Step::Lands => {
                let id = format!("landed-{}", self.want.all.len());
                self.want.all.insert(0, id.clone());
                self.rt.update_if(move |s, _| {
                    s.session.chat.acp.messages.entry("chat-1".into()).or_default().push(message(&id, "user", &id));
                    true
                });
                settle(&mut self.rt);
            }
        }
        self.check()
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 16, ..ProptestConfig::default() })]

    /// The arrows move the caret line by line, and only from the edge line walk the earlier
    /// prompts. However they are pressed, the draft is there again at the end of the walk.
    #[test]
    fn the_arrows_walk_the_prompts_and_never_lose_the_draft(
        prompts in prop::collection::vec(a_text(4), 0..4),
        draft in a_text(5),
        steps in steps(),
    ) {
        let mut world = World::new(&prompts, draft);
        for step in &steps {
            world.step(step)?;
        }
        // Down to the end again.
        for _ in 0..200 {
            if world.want.at.is_none() {
                break;
            }
            world.arrow(false)?;
        }
        prop_assert_eq!(world.want.at, None, "it never came back to the draft");
    }
}
