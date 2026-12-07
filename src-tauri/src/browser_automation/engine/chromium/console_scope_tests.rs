use serde_json::json;

use super::ConsoleScope;

const MAIN: &str = "TARGET-1";

fn created(scope: &mut ConsoleScope, id: i64, frame: &str, default: bool) {
    let params =
        json!({ "context": { "id": id, "auxData": { "frameId": frame, "isDefault": default } } });
    assert!(scope.track(MAIN, "Runtime.executionContextCreated", &params));
}

fn log(context: i64) -> serde_json::Value {
    json!({ "type": "log", "executionContextId": context, "args": [{ "type": "string", "value": "x" }] })
}

/// The preview page `<iframe srcdoc="<script>console.log('child')</script>">`:
/// the parent logs in context 1, the child frame in context 2. Only the
/// parent's line reaches the console, so the count stays at one.
#[test]
fn a_child_iframe_console_call_is_not_admitted() {
    let mut scope = ConsoleScope::default();
    created(&mut scope, 1, MAIN, true);
    created(&mut scope, 2, "CHILD-FRAME", true);
    let admitted = [log(1), log(2)]
        .iter()
        .filter(|p| scope.admits("Runtime.consoleAPICalled", p))
        .count();
    assert_eq!(admitted, 1);
    assert!(!scope.admits("Runtime.consoleAPICalled", &log(2)));
    let child_error =
        json!({ "exceptionDetails": { "executionContextId": 2, "text": "Uncaught" } });
    assert!(!scope.admits("Runtime.exceptionThrown", &child_error));
    let main_error = json!({ "exceptionDetails": { "executionContextId": 1, "text": "Uncaught" } });
    assert!(scope.admits("Runtime.exceptionThrown", &main_error));
}

#[test]
fn isolated_worlds_and_unknown_contexts_are_not_the_page() {
    let mut scope = ConsoleScope::default();
    created(&mut scope, 3, MAIN, false);
    assert!(!scope.admits("Runtime.consoleAPICalled", &log(3)));
    assert!(!scope.admits("Runtime.consoleAPICalled", &log(99)));
    assert!(!scope.admits("Runtime.consoleAPICalled", &json!({ "type": "log" })));
}

#[test]
fn a_reload_replaces_the_main_context() {
    let mut scope = ConsoleScope::default();
    created(&mut scope, 1, MAIN, true);
    assert!(scope.track(MAIN, "Runtime.executionContextsCleared", &json!({})));
    assert!(!scope.admits("Runtime.consoleAPICalled", &log(1)));
    created(&mut scope, 4, MAIN, true);
    assert!(scope.admits("Runtime.consoleAPICalled", &log(4)));
    assert!(scope.track(
        MAIN,
        "Runtime.executionContextDestroyed",
        &json!({ "executionContextId": 4 })
    ));
    assert!(!scope.admits("Runtime.consoleAPICalled", &log(4)));
    assert!(!scope.track(MAIN, "Page.loadEventFired", &json!({})));
}
