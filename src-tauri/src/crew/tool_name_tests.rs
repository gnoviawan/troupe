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
        // Whatever is made on a public network, or by an app that posts to them.
        "YOUTUBE_UPLOAD_VIDEO", "TIKTOK_UPLOAD_VIDEO", "FACEBOOK_UPLOAD_VIDEO", "mcp__instagram__upload_photo",
        "LINKEDIN_CREATE_ARTICLE_OR_URL_SHARE", "WORDPRESS_CREATE_PAGE", "mcp__medium__create_article", "MEDIUM_CREATE_ARTICLE",
        "mcp__x__create_thread", "mcp__threads__create_thread", "mcp__reddit__submit", "mcp__reddit__create_submission",
        "mcp__bluesky__create_record", "mcp__youtube__videos_insert", "mcp__mastodon__create_status", "mcp__mastodon__toot", "mcp__buffer__create_update",
        // `publish` wins over what it publishes, and a detail of the post is not the post.
        "mcp__webflow__collections_items_publish_items", "publish_template", "create_post_with_tags", "create_post_in_category",
        "create_post_from_draft",
    ] {
        assert!(posts_publicly(name), "must ask: {name}");
    }
    for name in [
        // Messages to someone.
        "send_message", "mcp__slack__chat_postMessage", "post_message", "mcp__mail__reply", "create_issue_comment",
        "publish_comment", "create_post_comment", "send_email", "post_to_channel", "share_file",
        // Web calls and event buses.
        "http_post", "post_request", "post_form", "mcp__web__post", "mcp__x__api_get", "publish_event",
        // Looking, or changing what is already there.
        "get_post", "list_posts", "search_tweets", "tweet_lookup", "like_tweet", "bookmark_post", "get_publish_status",
        "update_post", "delete_post", "unpublish_page", "cancel_scheduled_post",
        // Not live, or something else.
        "create_draft_post", "create_post_category", "create_story", "create_pull_request", "update_status", "Bash", "Write", "",
        "add_tag_to_post", "create_post_template", "create_tag_for_post",
        // Private on a network, or no network at all.
        "TWITTER_CREATE_DM", "mcp__twitter__create_dm_conversation", "mcp__reddit__create_message", "mcp__docs__create_document", "GOOGLEDOCS_CREATE_DOCUMENT", "mcp__notion__create_page",
        "mcp__drive__upload_file", "mcp__drive__share_file", "mcp__calendar__create_event", "create_medium_task", "mcp__nvim__create_buffer",
        "mcp__mail__create_threads", "mcp__slack__create_channel", "mcp__github__create_issue", "submit_form",
    ] {
        assert!(!posts_publicly(name), "must not ask: {name}");
    }
}

#[test]
fn on_a_public_network_all_but_a_read_or_a_direct_message_asks() {
    for name in [
        // It may post, or the name does not say what it does.
        "mcp__x__send", "mcp__instagram__send_story", "mcp__reddit__new_submission", "mcp__instagram__go_live", "mcp__twitter__quote",
        "mcp__x__manage", "mcp__youtube__videos", "mcp__buffer__boost", "mcp__crm__update_linkedin_url",
        // Others can see it, or it is one step from it.
        "LINKEDIN_CREATE_COMMENT", "mcp__facebook__create_reply", "mcp__twitter__like_or_reply", "mcp__x__create_draft",
        "mcp__twitter__post_message", "mcp__bluesky__create_session",
        // A read with a posting word, and a message next to something else.
        "mcp__youtube__get_upload_status", "mcp__instagram__share_count", "mcp__reddit__get_comment_or_post",
        "mcp__youtube__create_and_list_comments", "mcp__twitter__send_message_and_go_live",
    ] {
        assert!(posts_publicly(name), "must ask: {name}");
    }
    for name in [
        "mcp__twitter__search_tweets", "mcp__reddit__get_new_posts", "TWITTER_GET_POST", "mcp__youtube__videos_list", "mcp__youtube__videos_getVideo",
        "mcp__twitter__get_post_creation_time", "mcp__twitter__get_post_with_replies", "mcp__buffer__get_profiles", "mcp__gmail__search_linkedin_mail",
        "mcp__x__send_direct_message", "mcp__twitter__send_message_and_create_conversation", "mcp__twitter__messages",
    ] {
        assert!(!posts_publicly(name), "must not ask: {name}");
    }
}

#[test]
fn a_post_next_to_something_private_still_asks() {
    for name in [
        "mcp__twitter__create_post_and_send_message", "mcp__twitter__send_message_and_create_post", "create_post_and_send_message",
        "send_dm_then_publish_page", "create_post_send_message", "send_message_create_post", "createPostAndReply",
        "create_comment_or_post", "create_post_or_comment", "send_message_or_tweet", "mcp__x__post_and_message",
        "mcp__x__message_user_and_post", "mcp__twitter__post_and_send_message", "mcp__twitter__post_or_send_message",
        "mcp__youtube__send_message_and_upload_video",
        "mcp__twitter__create_post_with_replies", "create_post_with_comment", "create_post_with_request_id",
        "mcp__youtube__upload_video_and_comment", "create_draft_or_post", "create_post_and_add_tag", "mcp__twitter__search_and_post",
    ] {
        assert!(posts_publicly(name), "must ask: {name}");
    }
    for name in [
        "create_or_update_comment", "post_or_update_comment", "publish_or_update_comment", "create_and_list_comments",
        "create_comments_and_replies", "create_comment_and_notify_user", "reply_to_comment_or_post", "get_comment_or_post",
        "create_comment_on_new_post", "like_or_reply", "create_or_update_draft", "get_post_creation_time", "get_post_with_replies",
        "send_message_and_email", "send_message_to_new_post_author", "create_new_post_comment", "undo_create_post", "cancel_create_post",
        "list_messages_and_posts",
        "mcp__slack__send_message_and_create_channel", "publish_event_and_message",
        "send_message_with_post", "create_comment_with_post_link",
    ] {
        assert!(!posts_publicly(name), "must not ask: {name}");
    }
}

#[test]
fn an_action_in_the_arguments_is_judged_with_the_tools_name() {
    for (action, name) in [
        ("create", "manage_posts"), ("create_new", "manage_posts"), ("post", "mcp__forum__manage_threads"), ("create", "posts_and_messages"),
        // It says all there is to know.
        ("TWITTER_CREATE_POST", "run_tool"), ("tweet", ""), ("create_post_and_send_message", "run_tool"),
        ("create", "manage_comments_and_posts"), ("create", "posts_with_replies"), ("create_post", "api_request"), ("publish_draft", "manage_drafts"),
        ("publish_page", "mcp__cms__request"), ("publish", "mcp__cms__request"), ("publish", "manage_drafts"), ("publish", "manage_posts_and_comments"),
    ] {
        assert!(!posts_publicly(name), "the name alone says nothing: {name}");
        assert!(posts_as(action, name), "must ask: {action} {name}");
    }
    for (action, name) in [
        ("create_new", "manage_drafts"), ("create_item", "manage_drafts"), ("create_new", "manage_comments"), ("create", "manage_drafts"),
        ("send", "manage_messages"), ("create", "mcp__calendar__manage_event"), ("create", "mcp__notion__pages"),
        ("post", "mcp__slack__conversations"), ("create", "get_posts"), ("create_draft", "manage_content"), ("update_post", "manage_posts"),
        ("upload_file", "mcp__drive__manage"), ("GMAIL_SEND_EMAIL", "run_tool"), ("TWITTER_GET_POST", "run_tool"), ("create document", ""),
        // Messages to someone, and threads that are not the network.
        ("publish", "manage_comments"), ("publish", "mcp__chat__messages"), ("post", "mcp__slack__manage_threads"),
        ("create", "mcp__slack__threads"), ("create_thread", "mcp__gmail__threads"),
    ] {
        assert!(!posts_as(action, name), "must not ask: {action} {name}");
    }
}

#[test]
fn an_action_on_a_public_network_asks_unless_it_only_reads_or_sends_a_message() {
    for (action, name) in [
        ("post", "mcp__twitter__manage"), ("create", "mcp__x__tweets"), ("share", "mcp__linkedin__content"), ("create", "linkedin_api"),
        // The network is only in the tool's name, also where that is an ordinary word.
        ("create", "mcp__gateway__medium_api"), ("create_article", "mcp__gateway__medium_api"), ("upload_video", "mcp__gateway__youtube_api_request"),
        ("Upload Video", "mcp__youtube__manage"), ("videos.insert", "mcp__youtube__request"), ("submit_link", "mcp__reddit__manage"),
        ("send_message_and_post", "mcp__twitter__manage"), ("create", "mcp__twitter__posts_with_replies"), ("publish", "mcp__x__manage_drafts"),
        ("create", "mcp__x__manage_drafts"), ("create_comment", "mcp__youtube__manage"), ("send", "mcp__twitter__messages"),
        ("go_live", "mcp__instagram__manage"), ("", "mcp__x__manage"),
        // A harmless action does not excuse a tool that does one thing.
        ("get", "mcp__x__reply"), ("get", "mcp__x__create_post"), ("send_message", "mcp__twitter__tweet"), ("create", "mcp__linkedin__get_posts"),
    ] {
        assert!(posts_as(action, name), "must ask: {action} {name}");
    }
    for (action, name) in [
        ("list", "mcp__youtube__manage"), ("list_videos", "mcp__youtube__manage"), ("videos.list", "mcp__youtube__request"),
        ("get", "mcp__gateway__medium_api"), ("list", "mcp__x__manage_drafts"), ("send_message", "mcp__twitter__manage"),
    ] {
        assert!(!posts_as(action, name), "must not ask: {action} {name}");
    }
}

#[test]
fn what_may_send_is_told_strictly() {
    for name in [
        "mcp__mail__send_mail", "mcp__mail__reply", "mcp__chat__sendMessage", "forward_email", "notify_user", "invite_user", "share_file",
        "publish_page", "submit_form", "post_request", "mcp__issues__add_comment", "get_mail_and_reply", "list_or_send",
    ] {
        assert!(may_send(name), "may send: {name}");
    }
    // What a draft is offered for is among them.
    for name in ["get_posts", "list_invites", "mcp__mail__create_draft", "search_mail", "read_post", "Edit", "Bash", ""] {
        assert!(!may_send(name), "does not send: {name}");
        assert!(!sends_message(name), "{name}");
    }
    for (action, name) in [
        ("send", "manage_messages"), ("create", "manage_messages"), ("GMAIL_SEND_EMAIL", "run_tool"), ("reply", ""), ("share", "mcp__drive__manage"),
    ] {
        assert!(may_send_as(action, name), "may send: {action} {name}");
    }
    for (action, name) in [("list", "manage_messages"), ("create_draft", "manage_drafts"), ("update", "mcp__drive__manage")] {
        assert!(!may_send_as(action, name), "does not send: {action} {name}");
    }
}

#[test]
fn what_may_run_commands_is_told_strictly() {
    for name in [
        "Bash", "BashOutput", "shell", "exec_command", "run_terminal_cmd", "runcommand", "mcp__shell__start", "mcp__box__execute_code",
        "mcp__box__run_python", "mcp__box__start_process", "browser_evaluate", "GMAIL_REMOTE_BASH_TOOL", "sh", "run_applescript", "docker_start",
    ] {
        assert!(may_run_commands(name), "may run commands: {name}");
    }
    for name in [
        "Edit", "Write", "mcp__mail__create_draft", "run_tool", "EXECUTE_ACTION", "process_refund", "publish_page", "share_file",
        "mcp__crm__update_contact", "mcp__docs__recommend", "",
    ] {
        assert!(!may_run_commands(name), "runs no commands: {name}");
    }
}

#[test]
fn what_works_a_page_or_a_screen_is_told_by_the_tool_or_its_app() {
    for name in [
        "mcp__playwright__browser_click", "browser_type", "mcp__chrome-devtools__fill_form", "mcp__desktop__screenshot", "computer",
        "mcp__pages__pressKey", "comu_set_value", "mouse_move", "launch_app", "navigate", "mcp__browserhub__open",
    ] {
        assert!(controls_a_screen(name), "works a screen: {name}");
    }
    for name in ["Edit", "mcp__filesystem__write_file", "mcp__mail__create_draft", "mcp__clickup__create_task", "create_event", ""] {
        assert!(!controls_a_screen(name), "works no screen: {name}");
    }
}

#[test]
fn what_takes_a_query_that_can_write_is_told_from_a_search() {
    for name in ["query", "mcp__db__read_query", "mcp__mysql__read", "run_sql", "query_database", "cypher"] {
        assert!(takes_a_query(name), "takes a query: {name}");
    }
    for name in ["query_notes", "search_mail", "mcp__mail__list", "Edit", ""] {
        assert!(!takes_a_query(name), "takes none: {name}");
    }
}

#[test]
fn a_tool_whose_arguments_say_what_it_does_is_generic() {
    for name in [
        "run_tool", "mcp__hub__MULTI_EXECUTE_TOOL", "manage_messages", "mcp__crm__api_request", "call", "list_actions", "graphql", "http_post",
    ] {
        assert!(is_generic(name), "generic: {name}");
    }
    for name in ["Edit", "Write", "mcp__mail__create_draft", "mcp__mail__label_mail", "mcp__api__get_event", ""] {
        assert!(!is_generic(name), "says what it does: {name}");
    }
}

#[test]
fn a_plain_name_leaves_the_app_out() {
    for (name, plain) in [
        ("mcp__mail__create_draft", "Create draft"), ("mcp__files__write-file", "Write file"), ("Edit", "Edit"), ("NotebookEdit", "NotebookEdit"),
        ("__", ""), ("", ""),
    ] {
        assert_eq!(plain_name(name), plain, "{name}");
    }
    assert_eq!(plain_name(&"x".repeat(500)).chars().count(), 100);
}
