#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;

#[test]
fn identifiers_split_into_words() {
    for name in ["sendDirectMessage", "send-direct-message", "SEND_DIRECT_MESSAGE", "send.direct.message", "SendDirectMessage"] {
        assert_eq!(word_parts(name), ["send", "direct", "message"], "{name}");
    }
    assert_eq!(word_parts("sendSMSMessage2Ana"), ["send", "sms", "message", "2", "ana"]);
    assert!(word_parts("__").is_empty());
}

#[test]
fn delete_words_match_whole_words_of_the_tool() {
    for name in [
        "delete_email", "mcp__gmail__delete_message", "mcp__mail__batchDeleteMessages", "DELETE_EMAIL", "removeFile",
        "move_to_trash", "purge-chat", "destroyThread", "deletemessage", "mcp__a__b__remove", "unsend_message",
    ] {
        assert!(deletes(name), "{name}");
    }
    for name in [
        "undelete", "undelete_message", "removed_items_list", "mcp__mail__list_deleted", "mcp__mail__reply",
        // The app's own name says nothing about the tool.
        "mcp__trash-mail__send", "",
    ] {
        assert!(!deletes(name), "{name}");
    }
}

#[test]
fn only_message_tools_send() {
    for name in [
        "mcp__gmail__send_email", "mcp__mail__reply", "mcp__slack__chat_postMessage", "mcp__slack__conversations_add_message",
        "mcp__github__add_issue_comment", "mcp__github__create_pull_request_review_comment", "mcp__x__post_tweet",
        "mcp__chat__sendmessage", "mcp__crm__message_customer", "mcp__troupe__send_to_chat", "mcp__wa__schedule_message",
    ] {
        assert!(sends_message(name), "{name}");
    }
    for name in [
        // Deletes, file writes, commands, typing and forms.
        "mcp__gmail__delete_message", "mcp__github__create_or_update_file", "mcp__fs__write_file", "mcp__drive__send_file",
        "mcp__ops__run_command", "mcp__ops__send_command", "mcp__tmux__send_text", "mcp__terminal__send", "mcp__tmux__send-keys",
        "mcp__playwright__browser_type", "mcp__playwright__browser_fill_form", "mcp__troupe__comu_type_text", "mcp__web__post_form",
        "mcp__web__http_post", "mcp__web__post_request", "Bash", "Write", "Edit",
        // Reading or changing what is already there, and unclear names.
        "mcp__gmail__get_message", "mcp__gmail__search_email", "mcp__github__update_comment", "mcp__notes__create_note",
        "",
    ] {
        assert!(!sends_message(name), "{name}");
    }
    assert!(comments("mcp__github__add_issue_comment"));
    assert!(!comments("mcp__review__send_file"));
}
