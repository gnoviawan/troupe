//! State-machine property for the editor's saves against a simulated host disk, from
//! d4ef3b491 (#2711, #2726) and 6e81d5424 (#2740, #2767, #2768) (#3012, P1.2o).
//!
//! The host here holds one file and applies a write only when its precondition hash matches,
//! as `/fs/write` does. Nothing else touches the file, so every precondition Rune sends must
//! match, and every save someone asks for must reach the disk.

use proptest::prelude::*;
use proptest::sample::select;

use super::{Docs, Effect, Event, Read, sha256_hex, step};

const PATH: &str = "/p/a.txt";

#[derive(Clone, Debug)]
enum Op {
    /// The user replaces the buffer's text.
    Edit(&'static str),
    Save,
    Overwrite,
    /// The host answers the write in flight: it applies it, or fails with an I/O error.
    Land {
        ok: bool,
    },
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        3 => select(&["", "a", "a\nb", "b\n"][..]).prop_map(Op::Edit),
        3 => Just(Op::Save),
        1 => Just(Op::Overwrite),
        3 => Just(Op::Land { ok: true }),
        1 => Just(Op::Land { ok: false }),
    ]
}

/// The host: the disk text and the one write it holds, if any.
struct Host {
    disk: String,
    pending: Option<(String, Option<String>)>,
}

/// Feeds `fx` to the host, checking each effect against it. `landed` says a write landed in
/// the step that produced `fx`.
fn take(
    host: &mut Host,
    fx: Vec<Effect>,
    landed: bool,
    overwrote: &mut bool,
) -> Result<(), TestCaseError> {
    for e in fx {
        match e {
            Effect::Write {
                path,
                content,
                expected,
            } => {
                prop_assert_eq!(path.as_str(), PATH);
                prop_assert!(
                    host.pending.is_none(),
                    "a second write while one is in flight"
                );
                if let Some(hash) = &expected {
                    prop_assert_eq!(
                        hash,
                        &sha256_hex(&host.disk),
                        "the precondition does not match the disk"
                    );
                }
                if std::mem::take(overwrote) {
                    prop_assert!(
                        expected.is_none(),
                        "the first write after an Overwrite carries a precondition"
                    );
                }
                host.pending = Some((content, expected));
            }
            Effect::Saved { wrote, .. } => prop_assert_eq!(wrote, landed, "Saved.wrote"),
            Effect::ExternalChange { .. } => prop_assert!(false, "no one else changed the file"),
            _ => {}
        }
    }
    Ok(())
}

/// The host answers the write it holds, if any.
fn land(
    docs: &mut Docs,
    host: &mut Host,
    ok: bool,
    now: f64,
    overwrote: &mut bool,
) -> Result<(), TestCaseError> {
    let Some((content, _)) = host.pending.take() else {
        return Ok(());
    };
    let result = if ok {
        host.disk.clone_from(&content);
        Ok(())
    } else {
        Err(("IO_ERROR".to_owned(), "disk full".to_owned()))
    };
    let fx = step(
        docs,
        Event::Written {
            path: PATH.into(),
            content,
            result,
        },
        now,
    );
    take(host, fx, ok, overwrote)
}

fn run(initial: &str, ops: &[Op]) -> Result<(), TestCaseError> {
    let mut docs = Docs::default();
    let mut host = Host {
        disk: initial.to_owned(),
        pending: None,
    };
    let mut now = 1.0;
    let mut overwrote = false;
    step(
        &mut docs,
        Event::Open {
            path: PATH.into(),
            draft: None,
        },
        now,
    );
    let read = Read {
        content: initial.into(),
        modified_at: 1.0,
        content_hash: Some(sha256_hex(initial)),
    };
    let fx = step(
        &mut docs,
        Event::Loaded {
            path: PATH.into(),
            result: Ok(read),
        },
        now,
    );
    take(&mut host, fx, false, &mut overwrote)?;

    for op in ops {
        now += 1.0;
        match op {
            Op::Edit(text) => docs
                .docs
                .get_mut(PATH)
                .expect("open")
                .editor
                .reset(text, now),
            Op::Save | Op::Overwrite => {
                let event = if matches!(op, Op::Save) {
                    Event::Save { path: PATH.into() }
                } else {
                    Event::Overwrite { path: PATH.into() }
                };
                // An Overwrite that writes nothing now still leaves the next write without a
                // precondition; one that writes now carries none itself.
                if matches!(op, Op::Overwrite) && docs.docs[PATH].saving.is_none() {
                    overwrote = true;
                }
                let fx = step(&mut docs, event, now);
                take(&mut host, fx, false, &mut overwrote)?;
            }
            Op::Land { ok } => land(&mut docs, &mut host, *ok, now, &mut overwrote)?,
        }
    }

    // Someone asks for a save, and every write lands: the disk holds the buffer.
    now += 1.0;
    let fx = step(&mut docs, Event::Save { path: PATH.into() }, now);
    take(&mut host, fx, false, &mut overwrote)?;
    for _ in 0..4 {
        now += 1.0;
        land(&mut docs, &mut host, true, now, &mut overwrote)?;
    }
    prop_assert!(host.pending.is_none(), "a write is still in flight");
    let doc = &docs.docs[PATH];
    prop_assert_eq!(
        &host.disk,
        &doc.disk_text(),
        "the last save did not reach the disk"
    );
    prop_assert!(!doc.is_dirty() && !doc.queued && doc.saving.is_none());
    Ok(())
}

proptest! {
    /// From d4ef3b491 (#2726) and 6e81d5424 (#2768): over any run of edits, saves,
    /// Overwrites and writes that land or fail, at most one write is in flight, each
    /// precondition matches the disk, `Saved.wrote` says whether a write landed (so the
    /// watcher's echo of it is ours), the first write after an Overwrite has no precondition,
    /// and a final save reaches the disk once its writes land: a save asked for while
    /// another is in flight is never lost.
    #[test]
    fn saves_reach_the_disk_one_write_at_a_time(
        initial in select(&["", "a\n", "a\r\nb\r\n"][..]),
        ops in proptest::collection::vec(op(), 0..24),
    ) {
        run(initial, &ops)?;
    }
}
