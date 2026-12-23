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

/// Tools that delete something, or may. Add a name here when one is missed.
const MUST_ASK: &[&str] = &[
    "delete_email", "mcp__gmail__delete_message", "mcp__mail__batchDeleteMessages", "DELETE_EMAIL", "chat.delete",
    "gmail_batch_delete_messages", "delete-calendar-event", "deleteJiraIssue", "API-delete-a-block", "mcp__a__b__remove",
    "removeFile", "remove_message", "remove_member", "remove_attendee", "purge-chat", "destroyThread", "erase_history",
    "wipe_folder", "unlink", "unlink_file", "unsend_message", "drop_table", "rm", "schedule_key_deletion",
    // Other verb forms, and deleted items as the destination.
    "SLACK_DELETES_A_MESSAGE_FROM_A_CHAT", "deleting_messages", "removes_file", "move_to_deleted_items", "moveToDeletedItems",
    // Trash and bin as the destination, and emptying them.
    "move_to_trash", "trashFile", "trash_message", "users.messages.trash", "move_to_bin", "move_to_recycle_bin", "empty_trash",
    "emptyRecycleBin", "delete_from_trash", "remove_from_trash",
    // Clear, empty, discard, cancel.
    "clear_calendar", "calendars_clear", "clear_completed_tasks", "clear_chat_history", "empty_folder", "discard_draft",
    "prune_messages", "truncate_table", "cancel_event", "event_cancel", "mcp__notion__notion-calendar-cancel-events",
    "cancel_meeting", "cancel_scheduled_message",
    // Run together.
    "deletemessage", "deletecomment", "deleteissue", "deletetask", "deletepage", "deletecard", "deletelabel", "deletedraft",
    "deletedocument", "deletecalendar", "deletechannel", "deleteevents", "bulkdelete", "batchdelete", "removefile",
    "clearcalendar", "cancelevent",
    // The mark only says which things go, or the thing goes with it.
    "remove_messages_by_label", "remove_emails_with_tag", "delete_starred_messages", "remove_label_and_message",
    "remove_message_and_label", "remove_label_and_delete", "search_and_trash_messages",
    // Ambiguous: the label, tag or bookmark itself can be what goes.
    "delete_label", "delete_tag", "delete_bookmark", "drop_file",
];

/// Tools that delete nothing. The user cannot turn the question off, so a
/// name that asks for no reason belongs here.
const MUST_NOT_ASK: &[&str] = &[
    "undelete", "undelete_message", "untrash_message", "removed_items_list", "mcp__mail__list_deleted", "deleteditems",
    "restore_deleted_items", "move_from_deleted_items", "mcp__mail__reply", "archive_card", "conversations_archive",
    // The app's own name says nothing about the tool.
    "mcp__trash-mail__send",
    // Taking a mark off a thing.
    "remove_label", "remove_label_from_email", "remove_message_label", "batch_remove_labels", "removelabel", "remove_tag",
    "add_or_remove_tags", "remove_reaction", "reactions_remove", "SLACK_REMOVE_A_REACTION_FROM_A_MESSAGE", "delete_reaction",
    "deletereaction", "remove_star", "SLACK_REMOVE_A_STAR_FROM_AN_ITEM", "unstar", "remove_pin", "remove_bookmark",
    "remove_flag", "remove_favorites", "remove_assignee", "remove_reviewer", "remove_watcher", "remove_milestone",
    "clear_labels", "unlink_issue",
    // Looking into the trash, restoring from it and taking a delete back.
    "list_trash", "get_trash", "gmail_search_trash", "restore_from_trash", "trash_restore", "move_from_trash", "list_recycle_bin",
    "restore_from_the_recycle_bin", "undo_delete", "cancel_deletion", "get_deletion_status",
    // Other meanings of the words.
    "drag_and_drop", "browser_drop", "drop_pin", "clear_cache", "clear_filters", "browser_console_clear", "create_empty_file",
    "list_empty_folders", "is_empty", "cancel_order", "cancel_workflow_run", "cancel_upload", "create_bin", "",
];

#[test]
fn delete_tools_ask_and_others_do_not() {
    let missed: Vec<_> = MUST_ASK.iter().filter(|name| !deletes(name)).collect();
    assert!(missed.is_empty(), "must ask: {missed:?}");
    let asked: Vec<_> = MUST_NOT_ASK.iter().filter(|name| deletes(name)).collect();
    assert!(asked.is_empty(), "must not ask: {asked:?}");
}

#[test]
fn a_bare_delete_action_is_read_with_the_tools_name() {
    assert_eq!(bare_delete_verb("Remove"), Some("remove"));
    assert_eq!(bare_delete_verb("deleting"), Some("delete"));
    for action in ["delete_event", "undelete", "removed", "create", ""] { assert_eq!(bare_delete_verb(action), None, "{action}"); }
    for (verb, tool) in [
        ("delete", "mcp__calendar__manage_event"), ("cancel", "mcp__calendar__manage_event"), ("remove", "manage_files"),
        ("delete", "label_write"), ("delete", "http_request"), ("clear", "manage_calendar"), ("remove", ""),
    ] {
        assert!(deletes_as(verb, tool), "{verb} {tool}");
    }
    for (verb, tool) in [
        ("remove", "mcp__gmail__manage_label"), ("remove", "update_issue_labels"), ("delete", "manage_reactions"), ("cancel", "manage_order"),
    ] {
        assert!(!deletes_as(verb, tool), "{verb} {tool}");
    }
}

#[test]
fn only_message_tools_send() {
    for name in [
        "mcp__gmail__send_email", "mcp__mail__reply", "mcp__slack__chat_postMessage", "mcp__slack__conversations_add_message",
        "mcp__github__add_issue_comment", "mcp__github__create_pull_request_review_comment", "mcp__x__post_tweet",
        "mcp__chat__sendmessage", "mcp__crm__message_customer", "mcp__troupe__send_to_chat", "mcp__wa__schedule_message",
        "mcp__blog__publish_comment", "mcp__fb__create_post",
    ] {
        assert!(sends_message(name), "{name}");
    }
    for name in [
        // Deletes, file writes, commands, typing and forms.
        "mcp__gmail__delete_message", "mcp__github__create_or_update_file", "mcp__fs__write_file", "mcp__drive__send_file",
        "mcp__ops__run_command", "mcp__ops__send_command", "mcp__tmux__send_text", "mcp__terminal__send", "mcp__tmux__send-keys",
        "mcp__playwright__browser_type", "mcp__playwright__browser_fill_form", "mcp__troupe__comu_type_text", "mcp__web__post_form",
        "mcp__web__http_post", "mcp__web__post_request", "mcp__web__api_post", "mcp__web__post_json",
        "mcp__cms__publish_site", "mcp__cms__publish", "mcp__db__send_sql", "mcp__crm__create_message_template", "Bash", "Write", "Edit",
        // Reading or changing what is already there, and unclear names.
        "mcp__gmail__get_message", "mcp__gmail__search_email", "mcp__github__update_comment", "mcp__notes__create_note",
        "",
    ] {
        assert!(!sends_message(name), "{name}");
    }
    assert!(comments("mcp__github__add_issue_comment"));
    assert!(!comments("mcp__review__send_file"));
}

#[test]
fn only_tools_with_an_audience_post_publicly() {
    for name in [
        "tweet", "mcp__x__post_tweet", "mcp__x__createTweet", "tweet_text", "retweet", "quote_tweet", "mcp__fb__create_post",
        "publish_post", "share_update", "publish_page", "mcp__cms__publish_site", "mcp__cms__publish", "publish_draft",
        "create_blog_post", "schedule_post", "submit_reddit_post", "TWITTER_CREATION_OF_A_POST", "LINKEDIN_CREATE_LINKED_IN_POST",
        "instagram_media_publish", "post_status_update", "post_to_linkedin", "post_to_x", "mcp__linkedin__share",
        "mcp__twitter__post", "linkedin_post", "createpost", "search_and_create_post",
    ] {
        assert!(posts_publicly(name), "must ask: {name}");
    }
    for name in [
        // Messages to someone.
        "send_message", "mcp__slack__chat_postMessage", "post_message", "mcp__mail__reply", "create_issue_comment",
        "mcp__twitter__post_message", "publish_comment", "create_post_comment", "send_email", "post_to_channel", "share_file",
        // Web calls and event buses.
        "http_post", "post_request", "post_form", "mcp__web__post", "mcp__x__api_get", "publish_event",
        // Looking, or changing what is already there.
        "get_post", "list_posts", "search_tweets", "tweet_lookup", "like_tweet", "bookmark_post", "get_publish_status",
        "update_post", "delete_post", "unpublish_page", "cancel_scheduled_post",
        // Not live, or something else.
        "create_draft_post", "create_post_category", "create_story", "create_pull_request", "update_status", "Bash", "Write", "",
    ] {
        assert!(!posts_publicly(name), "must not ask: {name}");
    }
}
