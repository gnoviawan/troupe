//! Model-based property for a write held until its key is read (#3012, P1.3a).
//!
//! From d6dd3b8ff (#2900): a write to `settings/app` or the shortcuts before the boot read
//! landed used to be dropped. It is now held, and when the read lands the host's record stands
//! except for the fields the user changed. This property checks `Unread::record`,
//! `Unread::reset` and `merge_held` against a reference written from that rule.

use std::collections::BTreeSet;

use proptest::prelude::*;
use proptest::sample::select;
use serde_json::{Map, Value};

use crate::sync_unread::{Unread, merge_held};

const FIELDS: [&str; 4] = ["a", "b", "c", "k"];
/// The fields a Reset all keeps from the host's record.
static KEEP: [&str; 1] = ["k"];

/// A record over a few fields, each absent or one of three values.
fn record() -> impl Strategy<Value = Value> {
    proptest::collection::vec(proptest::option::of(select(&[0, 1, 2][..])), FIELDS.len()).prop_map(
        |values| {
            let map: Map<String, Value> = FIELDS
                .iter()
                .zip(values)
                .filter_map(|(field, value)| value.map(|v| ((*field).to_owned(), Value::from(v))))
                .collect();
            Value::Object(map)
        },
    )
}

#[derive(Clone, Debug)]
enum Step {
    /// The user saves the screen as this record.
    Write(Value),
    /// A Reset all writes this record.
    Reset(Value),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![4 => record().prop_map(Step::Write), 1 => record().prop_map(Step::Reset)]
}

/// The steps as the app makes them: a Reset all writes the kept fields as the screen shows
/// them (it resets the rest).
fn as_the_app_makes_them(baseline: &Value, steps: Vec<Step>) -> Vec<Step> {
    let mut screen = baseline.clone();
    steps
        .into_iter()
        .map(|step| match step {
            Step::Write(next) => {
                screen = next.clone();
                Step::Write(next)
            }
            Step::Reset(mut next) => {
                let map = next.as_object_mut().expect("an object");
                for field in KEEP {
                    match screen.get(field) {
                        Some(value) => map.insert(field.to_owned(), value.clone()),
                        None => map.remove(field),
                    };
                }
                screen = next.clone();
                Step::Reset(next)
            }
        })
        .collect()
}

/// The rule, written apart from the code: start from the host's record (the baseline when it
/// has none or it is not an object), or after a Reset all from the reset's record with the kept
/// fields taken from the host's; then every field the user changed (a write that made it
/// differ from the screen before it, kept fields only up to the last reset) takes its value on
/// the last screen, or goes if the last screen lacks it.
fn expected(baseline: &Value, fresh: Option<&Value>, steps: &[Step]) -> Value {
    let last_reset = steps.iter().rposition(|s| matches!(s, Step::Reset(_)));
    let mut screen = baseline.clone();
    let mut changed: BTreeSet<String> = BTreeSet::new();
    for (i, step) in steps.iter().enumerate() {
        let (Step::Write(next) | Step::Reset(next)) = step;
        if let Step::Write(_) = step {
            for field in FIELDS {
                if screen.get(field) != next.get(field) {
                    changed.insert(field.to_owned());
                }
            }
        }
        if Some(i) == last_reset {
            changed.retain(|field| KEEP.contains(&field.as_str()));
        }
        screen = next.clone();
    }
    let fresh = fresh.and_then(Value::as_object);
    let mut out = match (last_reset.map(|i| &steps[i]), fresh) {
        (Some(Step::Reset(reset) | Step::Write(reset)), _) => {
            let mut out = reset.as_object().expect("an object").clone();
            for field in KEEP {
                if let Some(value) = fresh.and_then(|f| f.get(field)) {
                    out.insert(field.to_owned(), value.clone());
                }
            }
            out
        }
        (None, Some(fresh)) => fresh.clone(),
        (None, None) => baseline.as_object().expect("an object").clone(),
    };
    for field in changed {
        match screen.get(&field) {
            Some(value) => {
                out.insert(field, value.clone());
            }
            None => {
                out.remove(&field);
            }
        }
    }
    Value::Object(out)
}

proptest! {
    /// Whatever the user saves (and resets) while the key is unread, the record that goes out
    /// when the read lands is the host's with the user's changes laid over it: a change back
    /// to the shown value still counts, a removed field goes, and a Reset all keeps only its
    /// kept fields from the host.
    #[test]
    fn the_held_write_is_the_hosts_record_with_the_users_changes(
        baseline in record(),
        fresh in proptest::option::of(prop_oneof![4 => record(), 1 => Just(Value::from("not an object"))]),
        steps in proptest::collection::vec(step(), 1..6),
    ) {
        let steps = as_the_app_makes_them(&baseline, steps);
        let mut held = Unread::new(baseline.clone(), baseline.clone());
        for step in &steps {
            match step {
                Step::Write(data) => held.record(data),
                Step::Reset(data) => held.reset(data, &KEEP),
            }
        }
        prop_assert_eq!(merge_held(fresh.as_ref(), &held), expected(&baseline, fresh.as_ref(), &steps), "steps {:?}", steps);
    }
}
