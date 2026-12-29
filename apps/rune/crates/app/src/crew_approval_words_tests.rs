//! What a person reads on an approval card: who wants to do what, all that is in it or that some of
//! it is not shown, what can follow, and all that "without asking" covers.

use rune::{ElementInfo, Runtime};
use serde_json::json;

use crate::State;
use crate::crew;
use crate::tests::{present, runtime_with, tap};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);

fn draw(make: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    let mut s = State::default();
    make(&mut s);
    runtime_with(s, size)
}

fn at(rt: &Runtime<State>, key: &str) -> ElementInfo {
    let found = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key));
    found.unwrap_or_else(|| panic!("no element keyed {key}"))
}

fn said(rt: &Runtime<State>, key: &str) -> String {
    let words = at(rt, key).text;
    // Those of a link are held together, which nobody sees.
    words.unwrap_or_else(|| panic!("no words on {key}")).replace('\u{a0}', " ")
}

/// Everything inside the card of request `id`.
fn inside(rt: &Runtime<State>, id: &str) -> Vec<ElementInfo> {
    let card = format!("crew-approval-{id}");
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.contains(&card))
        .collect()
}

fn says(rt: &Runtime<State>, id: &str, words: &str) -> bool {
    inside(rt, id)
        .iter()
        .any(|e| e.text.as_deref() == Some(words))
}

#[test]
fn a_card_without_its_content_opens_the_chat_first() {
    for size in [DESKTOP, PHONE] {
        let mut rt = draw(crew::approval_unseen_scene, size);
        assert_eq!(
            said(&rt, "crew-approval-title-perm-raka"),
            "Raka wants to post the weekend promo on Instagram"
        );
        assert_eq!(
            said(&rt, "crew-approval-missing-perm-raka"),
            "Troupe can't show the content here. Open the chat to read it first."
        );
        assert_eq!(
            said(&rt, "crew-approval-consequence-perm-raka"),
            "Anyone may be able to see this. Troupe can't undo it."
        );
        let (open, yes) = (
            at(&rt, "crew-approval-open-perm-raka").rect,
            at(&rt, "crew-approval-send-perm-raka").rect,
        );
        assert!(
            open[1] < yes[1] || open[0] < yes[0],
            "{open:?} before {yes:?}"
        );
        assert!(says(&rt, "perm-raka", "Post") && says(&rt, "perm-raka", "Don't post"));
        tap(&mut rt, "crew-approval-open-perm-raka");
        let page = &rt.state.crew.crew_page;
        assert!(
            matches!(page, model::crew::CrewPage::Member { id } if id == "raka"),
            "{page:?}"
        );
    }
}

/// Their own chat is no teammate's page any more, so it opens by itself.
#[test]
fn a_request_of_somebody_who_left_can_be_read_first_too() {
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        crew::approval_unseen_scene(&mut s);
        s.crew.members.retain(|m| m.id != "raka");
        let chat = s.crew_requests().find(|r| r.request_id == "perm-raka").expect("the request stays").session_id.clone();
        let mut rt = runtime_with(s, size);
        assert!(said(&rt, "crew-approval-missing-perm-raka").contains("Open the chat to read it first."));
        tap(&mut rt, "crew-approval-open-perm-raka");
        let page = &rt.state.crew.crew_page;
        assert!(matches!(page, model::crew::CrewPage::Chat { session_id } if *session_id == chat), "{page:?}");
    }
}

#[test]
fn a_draft_alone_says_that_it_is_not_all() {
    for size in [DESKTOP, PHONE] {
        let mut rt = draw(crew::today_waiting_scene, size);
        assert!(said(&rt, "crew-approval-preview-perm-leo").starts_with("Halo Pak Budi"));
        let line = "This is only the text. See the rest, such as who gets it";
        assert_eq!(said(&rt, "crew-approval-missing-perm-leo"), line);
        let open = at(&rt, "crew-approval-open-perm-leo");
        assert_eq!(open.label.as_deref(), Some(line), "the line itself is the press");
        assert!(size == DESKTOP || open.rect[3] >= 44.0);
        assert!(!says(&rt, "perm-leo", "Open chat"));
        tap(&mut rt, "crew-approval-open-perm-leo");
        let page = &rt.state.crew.crew_page;
        assert!(matches!(page, model::crew::CrewPage::Member { id } if id == "leo"), "{page:?}");
    }
}

/// What one says yes to has the room of a phone, and what is cut says so.
#[test]
fn a_phone_shows_eight_lines_of_a_letter() {
    let rt = draw(crew::approval_chat_scene, PHONE);
    assert!(said(&rt, "crew-approval-preview-perm-mia").ends_with("Dina"));
    assert!(!present(&rt, "crew-approval-more-perm-mia"), "a short letter stands whole");

    let mut rt = draw(crew::approval_long_scene, PHONE);
    let letter = |rt: &Runtime<State>| at(rt, "crew-approval-preview-perm-mia").rect;
    let more = |rt: &Runtime<State>| at(rt, "crew-approval-more-perm-mia").rect;
    let shown = more(&rt)[1] - letter(&rt)[1];
    assert!((206.0..216.0).contains(&shown), "eight lines of 24, the edge of the tile and the gap: {shown}");
    let tile = at(&rt, "crew-approval-letter-perm-mia").rect;
    assert!((more(&rt)[0] + 16.0 - tile[0]).abs() < 0.5, "the words of the button start where the tile does");
    tap(&mut rt, "crew-approval-more-perm-mia");
    rt.settle_all();
    assert!(more(&rt)[1] - letter(&rt)[1] > shown + 44.0, "there was more of it");
}

#[test]
fn on_a_phone_a_label_stands_over_its_value_and_the_mark_under_the_title() {
    for (size, stacked) in [(DESKTOP, false), (PHONE, true)] {
        let rt = draw(crew::approval_payment_scene, size);
        let of = |words: &str| {
            let found = inside(&rt, "perm-mia").into_iter().find(|e| e.text.as_deref() == Some(words));
            found.unwrap_or_else(|| panic!("no {words}")).rect
        };
        let (label, value) = (of("To"), of("budi@tokorasa.example"));
        assert_eq!(label[1] + label[3] <= value[1] + 0.5, stacked, "{size:?}");
        assert_eq!((label[0] - value[0]).abs() < 0.5, stacked, "{size:?}");
        let (title, mark) = (at(&rt, "crew-approval-title-perm-mia").rect, at(&rt, "crew-approval-always-perm-mia").rect);
        assert_eq!(title[1] + title[3] <= mark[1], stacked, "{size:?}");
        let middle = |rect: [f32; 4]| rect[1] + rect[3] / 2.0;
        assert!(stacked || (middle(title) - middle(mark)).abs() < 0.3, "beside each other they share a middle: {title:?} {mark:?}");
    }
}

#[test]
fn in_the_chat_the_card_shows_who_gets_it() {
    for size in [DESKTOP, PHONE] {
        let rt = draw(crew::approval_chat_scene, size);
        assert_eq!(
            said(&rt, "crew-approval-uses-perm-mia"),
            "\"Send reply\" in Gmail"
        );
        for words in [
            "To",
            "budi@tokorasa.example",
            "Subject",
            "Pesanan 1204 sudah dikirim ulang",
            "Edit",
        ] {
            assert!(says(&rt, "perm-mia", words), "{words} at {size:?}");
        }
        assert!(
            !present(&rt, "crew-approval-missing-perm-mia"),
            "nothing is left out"
        );
        let rt = draw(crew::approval_many_scene, size);
        assert!(says(&rt, "perm-mia", "To (46)"));
        assert!(says(
            &rt,
            "perm-mia",
            "This can reach more than 10 people at once. Troupe can't undo it."
        ));
    }
}

#[test]
fn a_command_is_shown_whole_and_is_allowed_not_sent() {
    let mut rt = draw(crew::approval_command_scene, PHONE);
    assert_eq!(
        said(&rt, "crew-approval-title-perm-mia"),
        "Mia wants to run a command on your computer"
    );
    assert!(said(&rt, "crew-approval-command-perm-mia").ends_with("toko-rasa-lengkap.csv"));
    assert!(
        says(&rt, "perm-mia", "Allow")
            && says(&rt, "perm-mia", "Don't allow")
            && !says(&rt, "perm-mia", "Edit")
    );
    assert!(
        said(&rt, "crew-approval-rule-covers-perm-mia")
            .starts_with("Covers every command Mia runs, in any chat or group.")
    );
    tap(&mut rt, "crew-approval-rule-switch-perm-mia");
    assert!(rt.state.crew_ui.approval.rule_on.contains("perm-mia"));
}

#[test]
fn the_switch_says_all_that_it_covers() {
    for size in [DESKTOP, PHONE] {
        let rt = draw(crew::approval_chat_scene, size);
        assert!(says(
            &rt,
            "perm-mia",
            "Let Mia send with Gmail without asking"
        ));
        let all = "Covers every \"Send reply\" in Gmail, in your chat and in every group, whoever gets it and whatever it says. You can change this in About Mia.";
        let brief = "Covers every \"Send reply\" in Gmail, in any chat or group, to anyone.";
        assert_eq!(said(&rt, "crew-approval-rule-covers-perm-mia"), if size == PHONE { brief } else { all });
        let switch = at(&rt, "crew-approval-rule-switch-perm-mia");
        if size == DESKTOP {
            assert_eq!(switch.rect[2..], [28.0, 16.0], "as small as every other switch of the crew");
        }
        let switch = switch.label.unwrap_or_default();
        assert!(switch.ends_with(all), "a screen reader has all of it on both: {switch}");
    }
}

#[test]
fn no_card_counts_bytes_and_everything_in_one_fits_a_phone() {
    let scenes: [(fn(&mut State), &str); 9] = [
        (crew::approval_chat_scene, "perm-mia"),
        (crew::approval_long_scene, "perm-mia"),
        (crew::approval_command_scene, "perm-mia"),
        (crew::approval_edit_scene, "perm-mia"),
        (crew::approval_many_scene, "perm-mia"),
        (crew::approval_payment_scene, "perm-mia"),
        (crew::approval_shape_scene, "perm-mia"),
        (crew::approval_unseen_scene, "perm-raka"),
        (crew::today_waiting_scene, "perm-leo"),
    ];
    for (scene, id) in scenes {
        let rt = draw(scene, PHONE);
        let card = at(&rt, &format!("crew-approval-{id}")).rect;
        for e in inside(&rt, id) {
            let words = e.text.as_deref().unwrap_or_default();
            assert!(
                !words.contains("byte") && !words.contains("Contents not shown"),
                "{words}"
            );
            let out = e.rect[0] < card[0] - 0.5 || e.rect[0] + e.rect[2] > card[0] + card[2] + 0.5;
            assert!(
                !out || e.rect[2] == 0.0,
                "{:?} {words:?} at {:?} out of {card:?}",
                e.key,
                e.rect
            );
        }
        for button in ["send", "edit", "reject", "open", "more"] {
            let key = format!("crew-approval-{button}-{id}");
            if present(&rt, &key) {
                assert!(at(&rt, &key).rect[3] >= 44.0, "{key} is too small to press");
            }
        }
    }
}

#[test]
fn an_ais_own_always_says_that_it_is_not_a_rule_of_the_crew() {
    let mut s = State::default();
    crew::approval_chat_scene(&mut s);
    // An older host has no ledger, so the chat's own prompt asks.
    s.crew_ui.approvals.requests.clear();
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "permission-perm-mia"));
    assert_eq!(
        said(&rt, "permission-always-note"),
        "\"Always allow\" is kept by Mia's AI, not by Troupe. It can cover more than this one, and About Mia can't show or end it."
    );
}

#[test]
fn a_request_waits_with_one_name_for_it() {
    let rt = draw(crew::today_waiting_scene, DESKTOP);
    assert_eq!(at(&rt, "crew-waiting").label.as_deref(), Some("Needs you"));
    assert_eq!(
        at(&rt, "crew-approval-perm-leo").label.as_deref(),
        Some("Leo needs you")
    );
    let mut s = State::default();
    crew::approval_chat_scene(&mut s);
    let mut list = crate::crew_approvals_tests::ledger(&s);
    list[0]["state"] = json!("answered");
    list[0]["answer"] = json!({"optionId": "reject", "at": 1, "deviceId": "other", "deviceName": "Rune on Android"});
    s.session.chat.acp.pending_permissions.clear();
    s.apply(crate::crew_approvals_tests::requests_frame(list));
    let line = at(&runtime_with(s, PHONE), "crew-approval-result-perm-mia")
        .label
        .unwrap_or_default();
    assert_eq!(
        line,
        "Not sent · from your phone: Send the reply to Pak Budi"
    );
}
