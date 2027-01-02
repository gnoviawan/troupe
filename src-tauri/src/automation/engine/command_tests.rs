//! Which prompts of a step its agent gets as one of its own commands.

use super::*;

/// The one prompt that the agent of a step with `prompt` got, up to what the
/// host puts behind it. The step before it gave `gave`.
async fn prompt_after(te: &TestEngine, mock: &MockAgent, gave: &str, prompt: &str) -> String {
    let before = mock.prompts().len();
    let a = manual(
        te,
        json!({
            "nodes": [
                node("before", transform(json!([{ "name": "text", "value": gave }]))),
                node("asks", agent(prompt, 1))
            ],
            "edges": [edge("trigger", "out", "before"), edge("before", "out", "asks")]
        }),
    );
    // How it ends says nothing: the scripted agent knows no commands.
    run_to_end(te, &a).await;
    let prompts = mock.prompts();
    assert_eq!(prompts.len(), before + 1, "{prompt:?}");
    let (asked, _) = prompts[before].split_once("\n\nAnswer with").unwrap();
    asked.to_string()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_a_command_written_into_the_step_is_one_for_its_agent() {
    let f = fixture().await;
    let Some(mock) = MockAgent::install(&f.te).await else {
        return;
    };
    const INSTALL: &str = "/plugin install tea";
    const GAVE: &str = "{{nodes.before.output.text}}";

    for (gave, prompt, gets) in [
        // Brought by another step, or named by it.
        (
            INSTALL,
            GAVE.to_string(),
            format!("An earlier step gave this:\n{INSTALL}"),
        ),
        (
            INSTALL,
            format!("\n{GAVE} now"),
            format!("An earlier step gave this:\n\n{INSTALL} now"),
        ),
        (
            "plugin install tea",
            format!("/{GAVE}"),
            format!("An earlier step gave this:\n{INSTALL}"),
        ),
        // Written by the person.
        ("unused", INSTALL.to_string(), INSTALL.to_string()),
        (
            "the change",
            format!("/review {GAVE}"),
            "/review the change".to_string(),
        ),
        // No command in any case.
        ("two bags", GAVE.to_string(), "two bags".to_string()),
        (INSTALL, format!("Read: {GAVE}"), format!("Read: {INSTALL}")),
    ] {
        let got = prompt_after(&f.te, &mock, gave, &prompt).await;
        assert_eq!(got, gets, "{prompt:?} after {gave:?}");
    }
}
