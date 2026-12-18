//! Property tests for terminal claims, one per past fix (#3012, P1.4b).
//!
//! A run is a random sequence of shared-claim requests and verifications against one
//! terminal, checked against a model of which credentials should still be live.

use proptest::prelude::*;

use super::TerminalClaimRegistry;

/// The cap on credentials per terminal: the primary plus `MAX_SHARED_HOLDERS - 1` shared.
const CAP: usize = 8;

#[derive(Clone, Debug)]
enum Step {
    /// Another device attaches, presenting the terminal's project (`true`) or another one.
    Share {
        right_project: bool,
    },
    /// Verify the credential issued `back` shares ago (`0`: the newest), or the primary.
    VerifyShared {
        back: usize,
    },
    VerifyPrimary,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => any::<bool>().prop_map(|right_project| Step::Share { right_project }),
        2 => (0usize..12).prop_map(|back| Step::VerifyShared { back }),
        1 => Just(Step::VerifyPrimary),
    ]
}

proptest! {
    /// From 853edc8f9 (#850, #851) and 4c39b7c22 (#851): any number of devices may attach to
    /// a terminal, but only from the terminal's own project. The credential set stays bounded
    /// by evicting the oldest shared credential. The primary spawn credential is never
    /// evicted, and the newest shared ones keep working.
    #[test]
    fn shared_claims_stay_bounded_and_the_primary_always_verifies(
        steps in proptest::collection::vec(step(), 1..40),
    ) {
        let registry = TerminalClaimRegistry::new();
        let primary = registry.issue("term", Some("proj"));
        let mut shared: Vec<String> = Vec::new();
        for step in steps {
            match step {
                Step::Share { right_project } => {
                    let project = if right_project { "proj" } else { "other" };
                    match registry.issue_shared("term", Some(project)) {
                        Ok(credential) => {
                            prop_assert!(right_project, "a shared claim was issued for another project");
                            shared.push(credential);
                        }
                        Err(_) => prop_assert!(!right_project, "the terminal's own project was refused"),
                    }
                }
                Step::VerifyShared { back } => {
                    if back < shared.len() {
                        let credential = &shared[shared.len() - 1 - back];
                        let live = back < CAP - 1;
                        prop_assert_eq!(
                            registry.verify("term", credential, Some("proj")).is_ok(),
                            live,
                            "the shared credential {} back", back
                        );
                        prop_assert!(registry.verify("term", credential, Some("other")).is_err());
                    }
                }
                Step::VerifyPrimary => {
                    prop_assert!(registry.verify("term", &primary, Some("proj")).is_ok());
                }
            }
            let holders = registry.holder_count("term");
            prop_assert_eq!(holders, 1 + shared.len().min(CAP - 1));
            prop_assert!(holders <= CAP);
        }
        prop_assert!(registry.verify("term", &primary, Some("proj")).is_ok());
    }
}
