//! Property tests for env reference expansion, one per past fix (#3012, P1.4b).

use std::collections::HashMap;

use proptest::prelude::*;
use proptest::sample::select;

use super::{expand_env_references, value_references_var};

/// A marker that no generated value contains, so finding it in the output means expansion
/// substituted the one variable that maps to it.
const MARK: &str = "\u{1}";

/// Values built from whole references and the characters that delimit them, so
/// back-to-back forms such as `%FOO%PATH%`, `$PATH{` and unterminated `${` come up often.
fn value() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        select(
            &[
                "%FOO%", "%PATH%", "%Path%", "$PATH", "${PATH}", "$FOO", "${HOME}", "PATH", "FOO",
                "%", "$", "${", "{", "}", "x", ":",
            ][..],
        ),
        0..8,
    )
    .prop_map(|parts| parts.concat())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    /// From 51c91afd0 (#2010): a project value that references PATH must make the spawn
    /// refresh PATH before expanding it. `value_references_var` makes that call, so it has to
    /// agree with what expansion actually substitutes. A complete `%FOO%` used to lend its
    /// closing `%` to the next name, so `%FOO%PATH%` counted as a PATH reference.
    #[test]
    fn a_reference_is_reported_exactly_when_expansion_substitutes_it(
        value in value(),
        name in select(&["PATH", "FOO", "HOME"][..]),
        case_insensitive in any::<bool>(),
    ) {
        let base = HashMap::from([(name.to_string(), MARK.to_string())]);
        let substituted = expand_env_references(&value, &base, case_insensitive).contains(MARK);
        prop_assert_eq!(
            value_references_var(&value, name, case_insensitive),
            substituted,
            "{:?} and {}", value, name
        );
    }
}
