//! The Crew workspace: mode switch, persisted place, the shell, and snapshot scenes.
//! Code stays the existing shell. Crew draws its own rail and Today page, and opens a
//! chat with a synthetic `Tab::AgentChat` so the Code tabs stay untouched.

mod about;
mod activity;
mod activity_rows;
mod activity_state;
mod activity_told;
mod activity_told_scenes;
pub use activity_told_scenes::{activity_told_scene, code_activity_told_scene};
pub(crate) mod address;
mod address_scenes;
pub use address_scenes::{
    chat_failed_scene, chat_opening_scene, chat_paused_scene, from_code_scene, new_hire_opening_scene, people_empty_scene,
    people_menu_scene, routine_chat_closed_scene, routine_chat_scene, settings_list_scene, steps_menu_scene,
};
mod ai_pick;
mod another_ai;
pub mod brain_pick_scenes;
mod another_ai_view;
mod apart;
pub(crate) use apart::dock as apart_dock;
mod apart_bar;
pub(crate) use apart_bar::{over_code as apart_over_code, phone_head as apart_head, top as apart_top};
mod apart_row;
mod apart_scenes;
pub use apart_scenes::{
    apart_asks_scene, apart_code_scene, apart_earlier_scene, apart_ideas_scene, apart_left_scene, apart_open_code_scene, apart_open_scene,
    apart_asks_code_scene, apart_scene, apart_waiting_scene,
};
pub(crate) mod apps;
mod app_notice;
mod app_notice_scenes;
pub use app_notice_scenes::signing_in_scene as member_app_signing_in_scene;
mod app_sheet;
pub(crate) use app_sheet::layer as apps_layer;
pub(crate) mod app_shelf;
pub(crate) mod apps_install;
mod apps_scenes;
pub use apps_scenes::{
    all_light_scene as apps_all_light_scene, all_scene as apps_all_scene, connect_details_scene as apps_connect_details_scene, connect_scene as apps_connect_scene,
    away_light_scene as apps_away_light_scene, away_scene as apps_away_scene, empty_scene as apps_empty_scene, failed_scene as apps_failed_scene, found_scene as apps_found_scene,
    hidden_scene as apps_hidden_scene, installed_scene as apps_scene, nothing_scene as apps_nothing_scene,
    searching_scene as apps_searching_scene, sheet_refused_scene as apps_sheet_refused_scene, sheet_scene as apps_sheet_scene,
    remove_scene as apps_remove_scene, sign_in_scene as apps_sign_in_scene, sign_out_scene as apps_sign_out_scene,
    who_free_scene as apps_who_free_scene, who_nobody_scene as apps_who_nobody_scene, who_scene as apps_who_scene,
};
#[cfg(test)]
pub(crate) use apps_scenes::checks_gmail;
pub(crate) mod apps_view;
pub(crate) mod app_source;
mod app_source_calls;
mod app_source_view;
mod app_source_words;
pub(crate) mod approvals;
mod approval_card;
pub(crate) use approval_card::{after_prompt as after_approval_prompt, dock_card as approval_dock_card};
mod approval_check;
mod approval_contents;
mod approval_finding;
pub mod approval_marks_scenes;
mod approval_picture;
pub mod approval_picture_scenes;
pub(crate) use approval_finding::over_prompt as over_approval_prompt;
mod ask_scenes;
pub use ask_scenes::{code_own_answers_scene, lost_scene as approval_lost_scene, own_answers_scene, work_question_scene};
pub(crate) mod approval_guard;
mod check_scenes;
pub use check_scenes::{
    account_scene as check_account_scene, again_scene as check_again_scene, alike_light_scene as check_alike_light_scene, alike_scene as check_alike_scene,
    amount_scene as check_amount_scene, asked_scene as check_asked_scene, button_light_scene as check_button_light_scene, button_scene as check_button_scene,
    code_scene as check_code_scene, command_scene as check_command_scene, edit_scene as check_edit_scene,
    group_scene as check_group_scene, link_scene as check_link_scene, many_open_scene as check_many_open_scene,
    many_scene as check_many_scene, older_host_scene as check_older_host_scene, rtl_scene as check_rtl_scene,
    several_scene as check_several_scene, today_scene as check_today_scene,
};
mod approval_kept;
mod approval_lost;
mod approval_more_scenes;
pub use approval_more_scenes::{
    command_group_scene, command_today_scene as approval_command_today_scene, comment_scene as approval_comment_scene,
    gone_scene as approval_gone_scene, long_scene as approval_long_scene, many_light_scene as approval_many_light_scene,
    question_explained_scene, question_light_scene, two_scene as approval_two_scene, unread_scene as approval_unread_scene,
};
mod approval_scenes;
pub use approval_scenes::{
    chat_scene as approval_chat_scene, command_scene as approval_command_scene, edit_scene as approval_edit_scene,
    many_scene as approval_many_scene, payment_scene as approval_payment_scene, question_scene, sent_scene as approval_sent_scene,
    went_scene as approval_went_scene, shape_scene as approval_shape_scene, today_waiting_scene, unseen_scene as approval_unseen_scene,
};
mod about_folder;
mod about_saved;
mod about_scenes;
pub use about_scenes::{
    abilities_empty_scene as about_abilities_empty_scene, abilities_scene as about_abilities_scene,
    brain_account_scene as about_brain_account_scene, brain_account_used_scene as about_brain_account_used_scene,
    brain_go_on_scene as about_brain_go_on_scene, brain_none_scene as about_brain_none_scene, brain_other_ai_scene as about_brain_other_ai_scene, brain_scene as about_brain_scene,
    brain_signed_out_scene as about_brain_signed_out_scene, job_full_scene as about_job_full_scene,
    job_saved_scene as about_job_saved_scene, job_shared_scene as about_job_shared_scene, let_go_since_scene,
    from_code_home_scene as code_about_from_home_scene, memory_detailed_scene as about_memory_detailed_scene, memory_empty_scene as about_memory_empty_scene,
    memory_light_scene as about_memory_light_scene, memory_menu_scene as about_memory_menu_scene, memory_scene as about_memory_scene, older_scene as about_older_scene, runs_scene as routines_runs_scene,
};
pub(crate) mod about_state;
mod about_tab;
pub(crate) mod approval_settings;
mod approval_settings_view;
pub(crate) mod known_addresses;
mod known_addresses_view;
mod known_addresses_scenes;
pub use known_addresses_scenes::{empty_scene as settings_addresses_empty_scene, light_scene as settings_addresses_light_scene, scene as settings_addresses_scene};
mod approval_talk;
pub(crate) use approval_talk::{Ask, PROMPT};
mod box_scenes;
pub use box_scenes::{
    group_draft_scene, group_files_back_scene, group_nobody_scene, group_only_words_scene, group_read_already_scene, group_send_failed_scene,
    group_take_back_scene, group_words_back_scene, member_queued_scene, stopped_details_scene, stopped_failed_scene,
    stopped_model_gone_scene, stopped_scene, stopped_signed_out_scene,
};
mod card_places;
pub(crate) use card_places::{scrolls as scrolls_cards, stands_alone as stands_as_card};
mod chat_wait;
pub(crate) use chat_wait::instead_of_chat;
mod code_chat;
pub(crate) use code_chat::{member_card, member_face, member_speaker};
pub(crate) use remembered::member_noted;
pub(crate) mod computer;
mod computers;
pub(crate) use computers::{folders_on, told_over_talk};
pub(crate) mod code_address;
pub(crate) mod code_hire;
mod code_hire_brain;
mod code_hire_page;
pub(crate) mod code_home;
pub use code_home::code_layer;
mod code_tab_scenes;
pub use code_tab_scenes::{
    apps_from_code_scene, code_about_scene, code_activity_scene, code_approval_scene, code_chat_apps_scene, code_folded_scene, code_initiative_scene,
    activity_beside, code_activity_narrow_scene, code_group_beside_scene, code_palette_scene, code_routine_scene, code_settings_scene, code_unasked_scene, code_working_scene, code_automations_filter_scene, code_automations_first_scene, code_automations_groups_scene, code_automations_light_scene, code_automations_none_light_scene, code_automations_none_scene, code_automations_scene,
};
pub(crate) mod code_tabs;
mod code_home_parts;
mod code_home_view;
mod code_rail;
pub use code_rail::section as code_rail_section;
mod code_scenes;
pub use code_scenes::{
    code_chat_group_scene, code_first_chat_scene, code_group_scene, code_group_settings_scene, code_groups_scene, code_hire_profile_scene,
    code_home_empty_scene, code_home_light_scene, code_home_scene, code_menu_scene, code_new_group_scene,
};
mod doing;
pub(crate) mod done_alone;
mod done_alone_view;
mod editor;
pub mod face_picker;
pub(crate) mod failures;
mod form_rows;
pub(crate) mod first_run;
mod first_run_ai;
mod first_run_apps;
mod first_run_offers;
mod first_run_scenes;
pub use first_run_scenes::{
    ai_failed_scene, ai_installing_scene, ai_other_scene, ai_ready_scene, ai_sign_in_scene, ai_why_scene, first_apps_added_scene, first_apps_connect_scene, first_apps_empty_scene,
    first_apps_loading_scene, first_apps_offer_scene, first_apps_offers_light_scene, first_apps_offers_scene, apps_step_scene, apps_waiting_scene, hiring_scene,
    master_in_group_scene, meet_scene, refused_all_scene, refused_scene, suggested_light_scene, suggested_scene, unavailable_scene, welcome_code_scene, welcome_off_scene, welcome_scene, zero_scene,
};
pub(crate) mod first_run_view;
mod group_composer;
mod group_drafts;
mod group_faces;
mod group_file_scenes;
pub use group_file_scenes::{group_files_box_many_scene, group_files_box_scene, group_files_missing_scene, group_files_scene, group_files_sending_scene};
mod group_file_view;
mod group_files;
mod group_history;
mod group_new;
mod group_outbox;
mod group_page;
mod group_parts;
mod group_picture_scenes;
pub use group_picture_scenes::{
    chat_pictures_scene, group_picture_scene, group_picture_words_light_scene, group_picture_words_scene,
    group_pictures_coming_light_scene, group_pictures_coming_scene, group_pictures_missing_light_scene,
    group_pictures_missing_scene, group_pictures_mixed_light_scene, group_pictures_mixed_scene, group_pictures_scene,
    group_pictures_shapes_scene,
};
mod group_plan;
mod group_rail;
mod group_read;
mod group_runs;
mod group_scenes;
pub use group_scenes::{
    group_about_asks_older_scene, group_about_asks_scene, group_about_phone_scene, group_about_scene, group_archive_undo_scene, group_archived_scene,
    group_changed_scene, group_delete_working_scene, group_empty_rail_scene, group_lead_removed_scene, group_menu_scene,
    group_new_at_once_scene, group_new_early_scene, group_new_many_scene, group_new_phone_scene, group_new_scene,
    group_panel_closed_scene, group_paused_scene, group_throw_away_scene,
};
mod group_settings;
mod group_side;
pub(crate) mod group_tab;
mod group_transcript;
mod group_turn;
mod group_undo;
pub(crate) mod groups;
pub(crate) mod handoffs;
mod hire;
mod hire_ai;
mod hire_form;
mod hire_kept;
mod hire_works;
pub(crate) mod idea_places;
mod idea_scenes;
pub use idea_scenes::{
    idea_marker_scene, ideas_edit_scene, ideas_hard_scene, ideas_menu_scene, ideas_notes_scene, ideas_scene,
    ideas_starting_scene, looking_around_scene,
};
pub(crate) mod initiative;
mod initiative_page;
mod initiative_scenes;
pub use initiative_scenes::{
    failing_scene as initiative_failing_scene, hours_scene as initiative_hours_scene, limit_scene as initiative_limit_scene,
    light_scene as initiative_light_scene, limits_scene as initiative_limits_scene,
    look_scene as initiative_look_scene, muted_scene as initiative_muted_scene, quiet_scene as initiative_quiet_scene,
    settings_scene as initiative_settings_scene, suggest_scene as initiative_scene, unasked_scene as initiative_unasked_scene,
    unknown_scene as initiative_unknown_scene,
};
pub(crate) mod initiative_settings;
pub(crate) mod intro;
mod today_files;
mod intro_scenes;
pub use intro_scenes::{
    first_chat_scene, hire_apps_scene, hire_no_agent_scene, hire_no_apps_scene, today_ask_drop_scene, today_ask_files_scene, today_ask_scene, today_first_day_scene,
    today_hello_scene, today_ideas_scene,
};
mod keep_draft;
mod knows;
mod knows_scenes;
pub use knows_scenes::{chat_knows_detailed_scene, chat_knows_many_scene, chat_knows_scene, chat_knows_text_scene, code_chat_knows_scene, group_kept_scene, group_looked_scene};
#[cfg(test)]
pub(crate) use knows_scenes::knew;
mod learned;
mod learned_scenes;
pub use learned_scenes::{
    answered_scene as group_skill_answered_scene, changed_scene as chat_learned_changed_scene, code_scene as code_chat_learned_scene, group_scene as group_learned_scene,
    followed_scene as chat_followed_scene, kept_scene as chat_skill_kept_scene, learned_scene as chat_learned_scene,
    learning_scene as chat_learning_scene, offer_light_scene as chat_skill_offer_light_scene,
    offer_scene as chat_skill_offer_scene, open_scene as chat_learned_open_scene, teach_scene as chat_teach_scene, today_scene as today_skill_offer_scene,
    since_scene as chat_learned_since_scene, undone_scene as chat_learned_undone_scene,
};
#[cfg(test)]
pub(crate) use learned_scenes::{change as skill_change, followed as skill_followed, known as skills_known, new_offer as new_skill_offer};
pub(crate) mod live_words;
mod local_time;
mod left_words;
mod long_talk;
pub(crate) mod look_dialog;
mod member_view;
pub(crate) use member_view::avatar;
mod made;
pub mod made_scenes;
mod member_folders;
pub(crate) mod members;
mod memory_tidy;
pub mod memory_tidy_scenes;
mod memory_undo;
mod message_box;
pub(crate) mod new_topic;
pub mod new_topic_scenes;
mod notices;
mod offer_scenes;
pub use offer_scenes::{done_alone_scene, done_menu_scene, done_page_scene, offers_answered_scene, offers_scene, offers_view_only_scene, own_rules_scene};
pub(crate) mod offers;
mod offer_rows;
mod own_rules;
mod page;
pub(crate) mod page_swap;
pub(crate) mod palette_rows;
mod phone;
mod phone_lists;
mod phone_scenes;
pub use phone_scenes::{
    phone_blocked_scene, phone_disconnect_scene, phone_elsewhere_scene, phone_goes_on_scene, phone_hello_scene, phone_key_refused_scene,
    phone_no_line_scene, phone_not_allowed_scene, phone_on_light_scene, phone_on_scene, phone_steps_light_scene, phone_steps_scene,
    phone_turned_off_scene, today_phone_broken_light_scene, today_phone_broken_scene,
};
mod phone_steps;
mod phone_view;
pub(crate) mod pause;
mod paused_strip;
mod pausing;
mod places;
mod plan_usage;
pub mod projects;
mod question;
mod rail;
mod rail_marks;
mod rail_scenes;
pub use rail_scenes::{
    code_rail_folded_scene, code_rail_scene, computer_off_chat_scene, computer_off_light_scene, computer_off_other_scene, computer_off_scene, rail_folded_scene, rail_phone_scene,
    rail_light_scene, rail_scene, switch_computers_scene,
};
mod ran_on;
mod refusals;
mod remembered;
mod remembered_scenes;
pub use remembered_scenes::{
    chat_remembered_scene, chat_remembered_undone_scene, code_chat_remembered_scene, group_remembered_kept_scene,
    group_remembered_scene, memory_alike_scene, memory_from_scene, memory_kept_scene, work_remembered_scene,
};
#[cfg(test)]
pub(crate) use remembered_scenes::{change as remembered_change, group_silent_scene};
pub(crate) mod reply;
mod reply_scenes;
pub use reply_scenes::{chat_reply_light_scene, chat_reply_scene, chat_sheet_scene, code_chat_marked_scene, code_chat_reply_light_scene, code_chat_reply_scene, code_group_replied_scene, code_group_reply_scene, group_marked_scene, group_replied_light_scene, group_replied_scene, group_reply_scene};
mod room_scenes;
pub use room_scenes::{
    activity_hand_offs_scene, chat_group_gone_scene, chat_hand_offs_detailed_scene, chat_hand_offs_phone_scene,
    chat_hand_offs_scene, deciding_scenes, group_approval_scene, group_card_scenes, group_chat_phone_scene, group_chat_scene, group_detailed_scene, group_empty_scene,
    group_failed_scene, group_limit_phone_scene, group_limit_scene, group_mention_scene, group_unsupported_scene,
    group_waiting_answer_scene, group_waiting_apps_scene, group_waiting_scene, group_window_buttons_scene, group_writing_held_scene,
    group_writing_scene, group_writing_two_scene, today_runs_failed_scene,
};
pub(crate) mod rooms;
mod routine_app;
pub(crate) mod routine_ask;
mod routine_commands;
mod routine_dialog;
pub(crate) mod routine_draft;
mod routine_event;
mod routine_event_view;
mod routine_event_scenes;
pub use routine_event_scenes::{
    details_scene as event_details_scene, edit_scene as event_edit_scene, found_scene as event_found_scene,
    none_scene as event_none_scene, older_scene as event_older_scene, pick_scene as event_pick_scene, sign_in_scene as event_sign_in_scene,
};
mod routine_panel;
mod routine_parts;
mod routine_scenes;
pub use routine_scenes::{
    about_phone_scene, dialog_changed_scene, dialog_custom_scene, dialog_late_date_scene, dialog_late_scene,
    dialog_new_scene, dialog_off_scene, dialog_proposal_scene, dialog_rename_scene, dialog_throw_away_scene,
    dialog_throw_changes_scene,
    marker_detailed_scene, marker_simple_scene, once_failed_scene, panel_late_date_scene, panel_scene, panel_sign_in_scene, routine_delete_scene,
    routines_empty_scene, routines_failing_scene, routines_light_scene, routines_paused_scene,
    routines_proposal_scene, routines_scene, routines_unsupported_scene, today_all_scene,
    today_columns_scene,
};
pub(crate) mod routines;
mod schedule;
mod schedule_daily;
mod schedule_scenes;
pub use schedule_scenes::{
    activity_failed_scene, activity_group_scene, activity_light_scene, activity_needs_you_scene, activity_no_match_scene, activity_requests_refused_scene, activity_scene,
    activity_search_scene, activity_times_scene, activity_unread_scene, schedule_all_scene, schedule_empty_scene, schedule_failed_scene, schedule_group_all_scene, schedule_group_light_scene, schedule_group_scene, schedule_light_scene, schedule_scene,
};
mod scenes;
pub use scenes::{
    about_scene, approval_rule_scene, approval_settings_empty_scene, approval_settings_free_scene, approval_settings_scene,
    approval_settings_sometimes_scene, approval_settings_waiting_scene, code_collapsed_scene, code_expanded_scene, detailed_scene, faces_done_scene,
    edit_name_scene, faces_idle_scene, faces_working_scene, first_scene, hire_form_scene, hire_jobs_scene,
    hire_instead_scene, hire_reconnected_scene, hire_refused_scene, hire_light_scene, hire_scene, hire_signed_out_scene, hire_throw_away_scene,
    let_go_scene, member_window_buttons_scene, members_scene, pause_scene, paused_scene, phone_scene, simple_scene, switch_scene, working_scene,
};
mod rule_sheet;
mod settings_rail;
mod skills;
mod skill_calls;
mod skill_form;
mod skill_give;
mod skill_give_scenes;
#[cfg(test)]
pub(crate) use skill_give_scenes::only_in_group as skill_only_in_group;
pub use skill_give_scenes::{
    code_give_scene as code_skill_give_scene, give_failed_scene as skill_give_failed_scene, give_has_one_scene as skill_give_has_one_scene,
    give_light_scene as skill_give_light_scene,
    give_nobody_scene as skill_give_nobody_scene, give_off_scene as skill_give_off_scene, give_older_scene as skill_give_older_scene,
    give_only_in_group_scene as skill_give_only_in_group_scene, give_replaced_scene as skill_give_replaced_scene,
    give_same_name_scene as skill_give_same_name_scene, give_scene as skill_give_scene, give_waits_scene as skill_give_waits_scene,
};
mod skill_offer;
pub(crate) mod skill_press;
mod skill_scenes;
pub use skill_scenes::{
    code_scene as code_about_skills_scene,
    list_scene as about_skills_scene,
    detailed_scene as about_skills_detailed_scene,
    empty_scene as about_skills_empty_scene,
    failed_scene as about_skills_failed_scene,
    full_scene as about_skills_full_scene,
    light_scene as about_skills_light_scene,
    loading_scene as about_skills_loading_scene,
    long_scene as about_skills_long_scene,
    older_scene as about_skills_older_scene,
    unreadable_scene as about_skills_unreadable_scene,
    view_only_scene as about_skills_view_only_scene,
    sheet_scene as skill_sheet_scene,
    sheet_change_scene as skill_sheet_change_scene,
    sheet_change_private_scene as skill_sheet_change_private_scene,
    sheet_conflict_scene as skill_sheet_conflict_scene,
    sheet_failed_scene as skill_sheet_failed_scene,
    sheet_file_scene as skill_sheet_file_scene,
    sheet_light_scene as skill_sheet_light_scene,
    sheet_long_scene as skill_sheet_long_scene,
    sheet_new_scene as skill_sheet_new_scene,
    sheet_off_scene as skill_sheet_off_scene,
    sheet_offer_scene as skill_sheet_offer_scene,
    sheet_offer_closed_scene as skill_sheet_offer_closed_scene,
    sheet_offer_closed_private_scene as skill_sheet_offer_closed_private_scene,
    sheet_offer_full_scene as skill_sheet_offer_full_scene,
    sheet_versions_scene as skill_sheet_versions_scene,
    sheet_view_only_scene as skill_sheet_view_only_scene,
};
#[cfg(test)]
pub(crate) use skill_scenes::{detail as skill_detail, frame as skill_frame, heard_invoices as skill_heard, invoices as skill_invoices, late as skill_late, offer as skill_offer, skill as skill_row, words as skill_words};
mod skill_sheet;
mod skill_words;
mod skill_steps;
mod skill_stranger;
mod shell;
mod suggested;
mod suggested_scenes;
pub use suggested_scenes::{chat_routine_offer_scene, chat_routine_on_scene, code_chat_routine_scene, group_routine_scene, today_routine_offer_scene};
#[cfg(test)]
pub(crate) use suggested_scenes::{promo as suggested_promo, turned_on as suggested_turned_on};
mod take_back;
mod talk;
mod talk_scenes;
#[cfg(test)]
pub(crate) use talk_scenes::{new_chat, others_set_up, with_new_chat};
pub use talk_scenes::{
    app_sign_in_scene as member_app_sign_in_scene, arrived_scene as member_arrived_scene, days_scene as member_days_scene,
    detailed_apps_scene as member_detailed_apps_scene, doing_scene as member_doing_scene, group_left_scene, group_long_words_scene, group_new_line_scene, group_unread_long_scene, group_unread_scene, limit_scene as member_limit_scene,
    limit_told_scene as member_limit_told_scene, limit_wait_scene as member_limit_wait_scene,
    limit_pick_scene as member_limit_pick_scene, went_over_scene as member_went_over_scene,
};
mod talk_seen;
mod today;
mod today_ideas;
mod today_offers;
mod today_routines;
mod today_rows;
mod today_scenes;
mod today_skipped;
pub use today_scenes::{
    today_busy_light_scene, today_busy_scene, today_checking_scene, today_group_routine_scene, today_link_back_scene, today_menu_scene, today_paused_light_scene, today_paused_scene, today_quiet_scene,
    today_routines_failed_scene, today_routines_loading_scene, today_waiting_day_scene,
};
mod transcript;
mod transcript_hand_offs;
mod turn_asks;
pub(crate) mod use_skill;
mod use_skill_scenes;
#[cfg(test)]
pub(crate) use use_skill_scenes::know as skills_to_use;
pub use use_skill_scenes::{
    box_add_scene as box_skills_add_scene, box_ask_scene, box_light_scene as box_skills_light_scene, box_long_scene as box_skills_long_scene,
    box_scene as box_skills_scene,
    box_written_scene as box_skills_written_scene, code_box_scene as code_box_skills_scene, code_group_box_scene as code_group_box_skills_scene,
    group_box_ask_scene, group_box_many_scene as group_box_skills_many_scene, group_box_scene as group_box_skills_scene,
};
pub(crate) mod viewer;
mod viewer_file;
pub mod viewer_scenes;
mod viewer_view;
pub(crate) use viewer_view::{layer as viewer_layer, picture_coming as viewer_picture_coming, picture_note as viewer_picture_note};
mod via_scenes;
#[cfg(test)]
pub(crate) use via_scenes::FORWARDED;
pub use via_scenes::{approval_answered_there_light_scene, approval_answered_there_scene, chat_via_light_scene, chat_via_scene, code_chat_via_light_scene, code_chat_via_scene, group_via_light_scene, group_via_scene};
pub(crate) mod unseen;
mod written;
mod waiting_row;
pub mod where_scenes;
mod work_scenes;
pub use work_scenes::{code_work_passed_scene, code_work_scene, group_stray_scene, work_asked_scene, work_passed_scene, work_scene, work_waiting_scene};
mod work_view;
mod works;
mod works_card;
mod works_group;
pub(crate) use works_group::watched as watched_talk;
mod works_group_scenes;
pub use works_group_scenes::{
    code_until_away_scene, group_until_away_code_scene, group_until_away_light_scene, group_until_away_scene, group_until_detailed_scene,
    group_until_hand_offs_scene, until_away_scene, until_hand_offs_scene,
};
mod works_halt_scenes;
pub use works_halt_scenes::{
    code_until_rounds_scene, group_until_asked_often_scene, group_until_asks_scene, group_until_rounds_scene, until_ai_limit_scene,
    until_asks_scene, until_by_words_scene, until_cannot_scene, until_failed_scene, until_limit_scene, until_needs_yes_scene,
    until_paused_scene, until_restarted_scene, until_rounds_open_scene, until_rounds_scene, until_stopped_scene, until_stuck_scene,
    until_waits_scene,
};
#[cfg(test)]
pub(crate) use works_halt_scenes::{fourth as until_fourth, still as until_still};
mod works_halts;
mod works_notices;
mod works_rounds;
pub(crate) use works_rounds::chat_folds;
mod works_scenes;
mod works_today;
mod works_today_scenes;
pub use works_today_scenes::{today_until_light_scene, today_until_needs_scene, today_until_scene};
#[cfg(test)]
pub(crate) use works_today_scenes::{cafes as until_cafes, day_of as until_day};
pub use works_scenes::{
    code_until_scene, group_until_scene, until_between_scene, until_done_scene, until_done_unchecked_scene, until_last_look_scene,
    until_left_scene, until_offer_light_scene, until_offer_rounds_scene, until_offer_scene, until_proof_scene, until_working_many_scene,
    until_working_scene,
};
#[cfg(test)]
pub(crate) use works_scenes::{at_end as until_at_end, at_work as until_at_work, job as until_job, until_next};
pub(crate) use transcript::{hired_words, view as member_transcript};
mod zero;

use model::crew::{self, CrewPage, Record, WorkspaceMode};
use serde_json::Value;

use crate::State;
use crate::sync::Pending;

pub use rail::code_rail_header;
pub(crate) use shell::desktop_frame;
pub use shell::{phone_code_switch_row, phone_frame};

/// Every surface that picks something to check in an app. An answer goes to the one that waits.
const SOURCE_HOSTS: [app_source::Host; 2] = [routine_event::HOST, look_dialog::HOST];

/// Overlay key of the Code / Crew menu on the Troupe mark.
pub const SWITCH_MENU: &str = "workspace-switch";

impl State {
    /// True while the Crew shell is the workspace on screen.
    #[must_use]
    pub fn in_crew(&self) -> bool {
        self.crew.mode == WorkspaceMode::Crew && self.route == crate::Route::Workspace
    }

    /// Whose chat `session` is, while Crew's reading view draws it: their own, their work for a
    /// group or for teammates, their ideas, or a routine's. None in Code, which has a transcript of
    /// its own. Whether it is the chat they have with the person is `crew_home_member`, and whether
    /// the person can write in it `only_to_read`.
    pub(crate) fn crew_member_for_chat(
        &self,
        session: &str,
    ) -> Option<&model::crew::CrewMemberView> {
        if !self.in_crew() {
            return None;
        }
        match &self.crew.crew_page {
            CrewPage::Member { id } => {
                member_view::shown_chat(self, id).filter(|chat| *chat == session)?;
                self.crew.members.iter().find(|m| &m.id == id)
            }
            CrewPage::Chat { session_id } if session_id == session => self.crew_chat_member(session),
            CrewPage::Group { .. } if self.work_on_screen() == Some(session) => self.crew_chat_member(session),
            _ => None,
        }
    }

    /// Switch to Code or Crew and restore that workspace's last place.
    pub fn switch_workspace(&mut self, mode: WorkspaceMode) {
        if self.crew.mode == mode {
            self.close(SWITCH_MENU);
            return;
        }
        self.crew_ui.code_open = None;
        self.crew_ui.from_code = None;
        if mode == WorkspaceMode::Crew {
            routine_panel::close(self);
            routine_dialog::put_aside(self);
        }
        let code_tab = self.active_code_tab_id();
        log::info!("[crew] switch to {mode:?}");
        self.crew.switch(mode, code_tab);
        self.sort_hires();
        if mode == WorkspaceMode::Code {
            self.restore_code_tab();
        }
        self.route = crate::Route::Workspace;
        self.close(SWITCH_MENU);
        self.close_drawer_raw();
        self.persist_crew();
        if let Some(chat) = self.crew_chat_session().filter(|chat| !self.session.chat.acp.messages.contains_key(chat)) {
            // The host stopped it while Code showed, and its messages went.
            self.open_stopped_chat(&chat);
        }
        if mode == WorkspaceMode::Crew && self.crew.loaded {
            if let CrewPage::Member { id } = self.crew.crew_page.clone() {
                // The hire that was over their page is over it again.
                let hire = self.crew_ui.editor.take_if(|e| e.id.is_none());
                self.show_crew_member(&id);
                if hire.is_some() {
                    self.crew_ui.editor = hire;
                }
            }
            self.leave_gone_group();
        }
    }

    /// The user opens a Crew page: Today, a chat, Settings.
    pub fn open_crew_page(&mut self, page: CrewPage) {
        self.leave_hire_page();
        self.show_crew_page(page);
    }

    /// Something else was opened in Crew: an open hire page closes, and one that is filled in waits
    /// for "Hire someone". One that is saving stays, so a refusal still lands in the form with its
    /// retry.
    fn leave_hire_page(&mut self) {
        if !self.crew_ui.editor.as_ref().is_some_and(|e| e.id.is_none() && !e.saving) {
            return;
        }
        log::info!("[crew] left the hire page");
        if !self.keep_crew_hire() {
            editor::close_editor(self);
        }
    }

    /// Put a Crew page on screen without closing what the user has open.
    pub(crate) fn show_crew_page(&mut self, page: CrewPage) {
        let close_about = !matches!(page, CrewPage::Member { .. });
        if page == CrewPage::Schedule && self.crew.crew_page != CrewPage::Schedule {
            self.enter_schedule();
        }
        self.save_about_role();
        log::info!("[crew] open page {page:?}");
        let settings = page == CrewPage::Settings;
        if settings && self.crew.crew_page != CrewPage::Settings {
            self.crew_ui.approval_settings.back = Some(self.crew.crew_page.clone());
        }
        if self.crew_ui.from_code.as_ref().is_some_and(|from| from.page != page) {
            self.crew_ui.from_code = None;
        }
        self.crew.open_page(page);
        if !settings {
            self.crew_apps_left();
        }
        if settings {
            self.route = crate::Route::Workspace;
            self.crew_approval_settings_opened();
        }
        if close_about {
            self.close_crew_about();
        }
        self.show_done_page(false);
        self.crew_ui.phone_list = None;
        self.close_group_about();
        self.close_drawer_raw();
        self.persist_crew();
    }

    /// Open a chat inside the Crew shell, without adding a Code workspace tab. A teammate's own
    /// chat is their page, and one they have for a group is the group's. Any other, as a routine
    /// has for each run, is a page of its own.
    pub fn open_crew_chat(&mut self, session_id: &str) {
        let owner = self.crew_home_member(session_id).map(|m| m.id.clone());
        if let Some(owner) = owner {
            self.open_crew_member(&owner);
            return;
        }
        let group = self.crew.crew_chat(session_id).and_then(|chat| chat.group);
        if let Some(id) = group.filter(|id| self.group_named(id).is_some()).map(str::to_owned) {
            self.open_crew_page(CrewPage::Group { id });
            return;
        }
        self.chat_open_asked(session_id);
        // A stopped chat reopens from its history, as a press on its row in Code does.
        self.open_stopped_chat(session_id);
        self.open_crew_page(CrewPage::Chat {
            session_id: session_id.to_owned(),
        });
    }

    /// Shows every step a teammate took in a chat, or the short of it.
    pub(crate) fn show_every_step(&mut self, on: bool) {
        self.crew.detailed = on;
        self.persist_crew();
    }

    /// The Crew chat this window is drawing, for restore and `each_open_chat`.
    #[must_use]
    pub fn crew_chat_session(&self) -> Option<String> {
        self.in_crew()
            .then(|| self.crew.open_chat().map(str::to_owned))
            .flatten()
    }

    /// Whether Crew comes back to this stopped chat without opening it again, so that its messages
    /// stay: a member's page shows them at once, and Crew's own page waits while Code shows.
    pub(crate) fn crew_keeps_chat(&self, session: &str) -> bool {
        let page = matches!(&self.crew.crew_page, CrewPage::Chat { session_id } if session_id == session);
        page || self.crew_home_member(session).is_some()
    }

    fn active_code_tab_id(&self) -> Option<String> {
        let pane = &self.session.workspace.tree().active_pane_id;
        let leaf = model::workspace::leaves(self.session.workspace.root())
            .into_iter()
            .find(|l| &l.id == pane)?;
        leaf.active_tab_id.clone()
    }

    /// Put the Code tab that was on screen back in front, if it is still in the tree.
    fn restore_code_tab(&mut self) {
        let Some(tab) = self.crew.last_code_tab.clone() else {
            return;
        };
        let Some(pane) =
            model::workspace::find_pane_containing_tab(self.session.workspace.root(), &tab)
                .map(|leaf| leaf.id.clone())
        else {
            return;
        };
        log::info!("[crew] restore Code tab {tab}");
        self.session
            .workspace
            .step(model::workspace::Event::SetActivePane(pane.clone()));
        self.session
            .workspace
            .step(model::workspace::Event::SetActiveTab(pane, tab));
    }

    /// The store watch supplies the initial device place without reserving a call id.
    pub(crate) fn read_crew_place(&mut self) {
        for key in [crew::KEY, crew::WORDS_KEY] {
            self.send(client::ws::Command::Watch {
                watch: troupe_protocol::ws::WsWatchName::Store,
                scope: self.device_key(key),
            });
        }
    }

    pub(crate) fn crew_place_read(
        &mut self,
        result: Result<Option<Value>, troupe_protocol::ws::WsError>,
    ) {
        let opened_in_code = self.crew_address.opened_in_code();
        match result {
            Ok(reply) => {
                if let Some(value) = reply
                    .and_then(|v| v.get("value").cloned())
                    .map(model::persistence::unwrap_stored)
                    .filter(|v| !v.is_null())
                {
                    match serde_json::from_value::<Record>(value) {
                        Ok(mut record) => {
                            log::info!(
                                "[crew] restored {:?} / {:?}",
                                record.mode,
                                record.crew_page
                            );
                            self.crew_words_kept_before(std::mem::take(&mut record.words_left));
                            self.crew.hydrate(record);
                            // Crew keeps its page for later: the address asked for Code.
                            if opened_in_code {
                                self.crew.mode = WorkspaceMode::Code;
                            }
                            // The user did not open this page now, so Back must not lead before it.
                            self.crew_address.settle = true;
                        }
                        Err(e) => log::warn!("[crew] unreadable workspace place: {e}"),
                    }
                }
            }
            Err(e) => log::warn!("[crew] reading the workspace place failed: {}", e.code),
        }
        // The person came here from another computer, and stays in the workspace they were in.
        if let Some(mode) = self.crew_address.arrive.take()
            && self.crew.mode != mode
        {
            self.switch_workspace(mode);
        }
    }

    pub(crate) fn persist_crew(&mut self) {
        self.crew_ui.place_loaded = true;
        let value = serde_json::to_value(self.crew.record()).unwrap_or(Value::Null);
        self.write(crew::KEY, value, Pending::Write(crew::KEY.to_owned()));
    }
}

/// `--scene crew-shell`: Crew Today with nobody hired.
pub fn shell_scene(s: &mut State) {
    s.session.status = client::link::Status::Live;
    s.layout.status = model::shell_layout::Status::Ready;
    s.layout.record.rail_expanded = true;
    s.crew.members.clear();
    s.crew.groups.clear();
    s.crew_ui.approvals.heard = model::crew_requests::Heard::Answer;
    s.rail.live.heard = model::crew_requests::Heard::Answer;
    s.crew_ui.works.heard = model::crew_requests::Heard::Answer;
    s.crew_ui.hand_offs.hear(model::crew_requests::Heard::Answer);
    s.crew.enter(CrewPage::Today);
}

/// `--scene crew-shell-phone`: the same Today, for a narrow window.
pub fn shell_phone_scene(s: &mut State) {
    shell_scene(s);
}
