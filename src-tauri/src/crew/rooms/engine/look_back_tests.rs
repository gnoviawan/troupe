//! `crew_look_back`: what a member finds of its own places, and that nothing
//! gets from one place to another that must not.

use super::files_tests::{file, send, PNG};
use super::*;
use troupe_protocol::ws::written_by_ai;

use crate::acp::orchestrator::WAKE_TURN_PREFIX;
use crate::acp::session_persistence::{replay_reads, PersistedEventRecord, SESSION_SCHEMA_VERSION};
use crate::crew::another_ai::GoOn;

/// The other group that ana is in, "Ads team".
const ADS: &str = "ana-group";
const SECRET: &str = "https://ana:hunter2@example.com";

fn ads(keeps_to_itself: bool) -> CrewGroup {
    let mut ads = group(&["ana"], Some("ana"));
    ads.id = ADS.to_string();
    ads.name = "Ads team".to_string();
    ads.keeps_to_itself = keeps_to_itself;
    ads
}

fn in_ads() -> String {
    chat_in(ADS, "ana")
}

/// Ana and ben are in "Launch", and ana in "Ads team". Nothing runs by itself.
/// The own chats of both are saved.
async fn quiet() -> (Host, Arc<SessionPersistence>) {
    let dir = tempfile::tempdir().unwrap();
    let history = SessionPersistence::open(dir.path().join("sessions"));
    let history = history.await.unwrap();
    for member in ["ana", "ben"] {
        let registration = SessionRegistration {
            session_id: chat_of(member),
            cwd: dir.path().to_path_buf(),
            ..Default::default()
        };
        history.register_session(registration).await.unwrap();
    }
    let crew = crew(dir.path(), &["ana", "ben"], Some("ana"));
    crew.upsert_group(ads(false)).unwrap();
    crew.chat_in_group("ana", ADS, &in_ads());
    let host = with_closed_queue(dir, crew, Some(Arc::clone(&history)), Box::new(|_| None));
    assert!(host.engine.open());
    (host, history)
}

/// The user asked `member` for `ask` in `group`, and it ended with `end`.
/// Answers what the turn is looked up by.
fn worked(host: &Host, group: &str, member: &str, ask: &str, end: End, at: i64) -> String {
    let store = &host.engine.store;
    let member = target(&host.crew.state(), member).unwrap();
    let chat = chat_in(group, &member.member_id);
    let entries = store.post(group, ask, &[], vec![member], None, at).unwrap();
    let id = entries[1].id();
    store.claim(id, at).unwrap().unwrap();
    store.accepted(id, &chat).unwrap().unwrap();
    let ended = store.finish(id, TurnState::Running, end, at).unwrap();
    ended.unwrap().seq.to_string()
}

fn said(text: &str) -> End {
    End::Done(Some(text.to_string()))
}

/// Saves that `asked` was answered with `said` in the own chat of `member`.
/// `more` goes on the record of the prompt.
fn talked(
    history: &SessionPersistence,
    member: &str,
    seq: u64,
    asked: &str,
    said: &str,
    more: Value,
) {
    let at = now() - 1000 + i64::try_from(seq).unwrap();
    talked_in(history, &chat_of(member), at, (seq, asked, said), more);
}

/// The same in the chat `chat`, at `at`.
fn talked_in(
    history: &SessionPersistence,
    chat: &str,
    at: i64,
    (seq, asked, said): (u64, &str, &str),
    more: Value,
) {
    let mut prompt = json!({ "content": [{ "type": "text", "text": asked }] });
    let more = more.as_object().unwrap().clone();
    prompt.as_object_mut().unwrap().extend(more);
    let answer = json!({ "role": "agent", "content": { "type": "text", "text": said } });
    for (seq, type_, payload) in [
        (seq, "user_prompt", prompt),
        (seq + 1, "message_chunk", answer),
    ] {
        let record = PersistedEventRecord {
            schema_version: SESSION_SCHEMA_VERSION,
            session_id: chat.to_string(),
            seq,
            type_: type_.to_string(),
            recorded_at: u64::try_from(at).unwrap(),
            payload,
        };
        history.enqueue_event(record).unwrap();
    }
}

/// Ana goes on in the new chat `new`: a new topic, or with another AI.
async fn goes_on(host: &Host, history: &SessionPersistence, new: &str, new_topic: bool) {
    let registration = SessionRegistration {
        session_id: new.to_string(),
        cwd: host.dir.path().to_path_buf(),
        ..Default::default()
    };
    history.register_session(registration).await.unwrap();
    // Two chats never end in the same moment.
    std::thread::sleep(Duration::from_millis(2));
    let member = host.crew.state().member("ana").cloned().unwrap();
    let old = member.chat_id.clone().unwrap();
    let picked = GoOn {
        agent: &member.brain.agent_id,
        instead_of: &old,
        may_approve: false,
        new_topic,
    };
    host.crew.goes_on_in(&member, &picked, new, true).unwrap();
}

/// What `page` says to look before for the rest.
fn rest_of(page: &str) -> Option<i64> {
    let rest = page.split("with before ").nth(1)?;
    Some(rest.split('.').next().unwrap().parse().unwrap())
}

fn at(place: &str) -> LookBack {
    LookBack {
        place: Some(place.to_string()),
        ..LookBack::default()
    }
}

fn for_words(query: &str) -> LookBack {
    LookBack {
        query: Some(query.to_string()),
        ..LookBack::default()
    }
}

fn in_full(turn: &str) -> LookBack {
    LookBack {
        turn: Some(turn.to_string()),
        ..LookBack::default()
    }
}

async fn look(host: &Host, chat: &str, ask: LookBack) -> Result<String, LookBackError> {
    Arc::clone(&host.engine).look_back(chat, ask).await
}

async fn finds(host: &Host, chat: &str, ask: LookBack) -> String {
    look(host, chat, ask).await.unwrap()
}

/// The code and the words of a refusal.
async fn refused(host: &Host, chat: &str, ask: LookBack) -> (&'static str, String) {
    let error = look(host, chat, ask).await.unwrap_err();
    (error.code(), error.to_string())
}

#[tokio::test]
async fn a_member_finds_its_own_work_of_this_hire_and_nobody_elses() {
    let (host, history) = quiet().await;
    let paid = worked(
        &host,
        GROUP,
        "ana",
        "Is it paid?",
        said("On Tuesday."),
        now(),
    );
    let lost = End::Failed("turn_failed");
    worked(&host, ADS, "ana", "Post the ad", lost, now());
    let bens = worked(
        &host,
        GROUP,
        "ben",
        "Ben, is it sent?",
        said("Not yet."),
        now(),
    );
    talked(&history, "ana", 1, "What do I like?", "Tea.", json!({}));
    talked(
        &history,
        "ben",
        1,
        "What does Ben like?",
        "Milk.",
        json!({}),
    );
    // Somebody else had the id before.
    let store = &host.engine.store;
    let mut before = target(&host.crew.state(), "ana").unwrap();
    before.hire -= 1;
    let entries = store.post(GROUP, "The one before", &[], vec![before], None, now());
    let id = entries.unwrap()[1].id().to_string();
    store.claim(&id, now()).unwrap().unwrap();
    let ended = store.finish(&id, TurnState::Running, said("Old words"), now());
    let old = ended.unwrap().unwrap().seq.to_string();

    let own = chat_of("ana");
    let all = finds(&host, &own, LookBack::default()).await;
    for its in [
        "Launch, today",
        "the user asked: \"Is it paid?\" You said: \"On Tuesday.\"",
        "the user asked: \"Post the ad\" It did not finish: the work ended with an error.",
        "Your chat with the user, today",
        "the user asked: \"What do I like?\" You said: \"Tea.\" [turn c1]",
    ] {
        assert!(all.contains(its), "{its} is not in {all}");
    }
    for other in ["Not yet", "Milk", "Old words", "The one before"] {
        assert!(!all.contains(other), "{other} is in {all}");
        let searched = finds(&host, &own, for_words(other)).await;
        assert!(searched.contains("Nothing was found."), "{searched}");
    }
    for other in [bens, old, "c99".to_string(), "never".to_string()] {
        assert_eq!(refused(&host, &own, in_full(&other)).await.0, "not_found");
    }
    let full = finds(&host, &own, in_full(&paid)).await;
    assert!(full.contains("The user asked:\nIs it paid?\nYou said:\nOn Tuesday.\n"));
    let full = finds(&host, &own, in_full("[turn c1]")).await;
    assert!(full.contains("The user asked:\nWhat do I like?\nYou said:\nTea.\n"));
    let ads = finds(&host, &own, at("ads TEAM")).await;
    assert!(ads.contains("Post the ad") && !ads.contains("Is it paid?"));
    assert_eq!(finds(&host, &own, at(ADS)).await, ads, "by its id too");
    let two_words = finds(&host, &own, for_words("PAID tuesday")).await;
    assert!(two_words.contains("Is it paid?") && !two_words.contains("Tea"));
}

/// Everybody in a group reads what was posted there, also what the block of a
/// turn has no room for.
#[tokio::test]
async fn inside_a_group_a_member_finds_what_everyone_posted_there() {
    let (host, _history) = quiet().await;
    worked(
        &host,
        GROUP,
        "ben",
        "Ben, is it sent?",
        said("Not yet."),
        now(),
    );
    worked(&host, ADS, "ana", "Post the ad", said("Done."), now());
    // Her turn after it is told what is new.
    worked(&host, GROUP, "ana", "And paid?", said("Yes."), now());
    let here = finds(&host, &group_chat_of("ana"), at("here")).await;
    assert!(
        here.contains("The user wrote: \"Ben, is it sent?\""),
        "{here}"
    );
    assert!(here.contains("Member ben said: \"Not yet.\""), "{here}");
    assert!(!here.contains("Post the ad"), "{here}");
    assert!(!here.contains("does not see your other chats"));
}

#[tokio::test]
async fn a_group_that_keeps_to_itself_is_found_only_from_inside_it() {
    let (host, _history) = quiet().await;
    let kept = worked(&host, ADS, "ana", "Between us", said("Yes."), now());
    worked(&host, GROUP, "ana", "Is it paid?", said("Paid."), now());
    host.crew.upsert_group(ads(true)).unwrap();
    let unknown = refused(&host, &chat_of("ana"), at("Nowhere")).await;
    assert_eq!(unknown.0, "no_such_place");
    for outside in [chat_of("ana"), group_chat_of("ana")] {
        assert_eq!(refused(&host, &outside, at("Ads team")).await, unknown);
        assert_eq!(refused(&host, &outside, at(ADS)).await, unknown);
        let missing = refused(&host, &outside, in_full("999999")).await;
        assert_eq!(refused(&host, &outside, in_full(&kept)).await, missing);
    }
    for ask in [LookBack::default(), for_words("between")] {
        let all = finds(&host, &chat_of("ana"), ask).await;
        assert!(!all.contains("Between us") && !all.contains("Ads"), "{all}");
        assert!(
            !all.contains("left out"),
            "nor that there is something: {all}"
        );
    }
    for ask in [at("here"), at("Ads team"), in_full(&kept)] {
        let inside = finds(&host, &in_ads(), ask).await;
        assert!(inside.contains("Between us"), "{inside}");
    }
    host.crew.upsert_group(ads(false)).unwrap();
    let open = finds(&host, &chat_of("ana"), LookBack::default()).await;
    assert!(open.contains("Between us"), "{open}");
}

/// A group's turns ran in the own chat before each group had one, and the host
/// may have woken that chat for them.
#[tokio::test]
async fn a_groups_words_in_the_own_chat_are_not_told_as_the_users() {
    let (host, history) = quiet().await;
    let of_group = format!("crew-{}", uuid::Uuid::new_v4());
    let woken = format!("{WAKE_TURN_PREFIX}1");
    let sent = json!({ "origin": { "kind": "group", "id": ADS } });
    let turns = [
        ("From the group", json!({ "turnId": of_group })),
        ("Sent by the group", sent),
        ("Woken for it", json!({ "turnId": woken })),
        ("From the user", json!({ "turnId": "typed" })),
        ("By itself", json!({ "turnId": "idea-1-self" })),
        (
            "On a button",
            json!({ "content": [written_by_ai("On a button")] }),
        ),
    ];
    for (seq, (asked, more)) in (1..).step_by(2).zip(turns) {
        talked(&history, "ana", seq, asked, &format!("{asked}: done"), more);
    }
    let own = finds(&host, &chat_of("ana"), at("user")).await;
    assert!(own.contains("From the user: done"), "{own}");
    assert!(own.contains("you began this by yourself. You said: \"By itself: done\""));
    // The member drew the button, so its words are not the user's.
    assert!(own.contains("the user asked: \"From the user\""), "{own}");
    assert!(own.contains("you worked on \"On a button\""), "{own}");
    for hidden in ["From the group", "Sent by the group", "Woken for it"] {
        assert!(!own.contains(hidden), "{own}");
    }
    // The member would else say that there is nothing. No word finds out more.
    let left_out = "1 answer is left out because Troupe cannot tell what it was for.";
    assert!(own.contains(left_out), "{own}");
    let guessed = finds(&host, &chat_of("ana"), for_words("Prices")).await;
    assert!(guessed.contains("Nothing was found."), "{guessed}");
    assert!(guessed.contains(left_out), "{guessed}");
    let elsewhere = finds(&host, &chat_of("ana"), at("ideas")).await;
    assert!(!elsewhere.contains("left out"), "{elsewhere}");
    for hidden in ["c1", "c3", "c5"] {
        let refusal = refused(&host, &chat_of("ana"), in_full(hidden)).await;
        assert_eq!(refusal.0, "not_found", "{hidden}");
    }
}

/// The digest names it by its row, and the chat it ran in has it too.
#[tokio::test]
async fn an_idea_of_its_own_is_found_once_and_by_the_number_of_its_row() {
    let (host, history) = quiet().await;
    let own = chat_of("ana");
    let store = &host.engine.store;
    let ana = target(&host.crew.state(), "ana").unwrap();
    let idea = store.open_own_turn(ana, &own, "idea-1-self", 3, now());
    let idea = idea.unwrap();
    let ended = store.finish(&idea.id, TurnState::Running, said("The lamp broke"), now());
    let row = ended.unwrap().unwrap().seq.to_string();
    let turn = json!({ "turnId": "idea-1-self" });
    talked(&history, "ana", 1, "The lamp", "The lamp broke", turn);

    let all = finds(&host, &own, at("ideas")).await;
    let line = format!("you began this by yourself. You said: \"The lamp broke\" [turn {row}]");
    assert!(all.contains(&line), "{all}");
    assert_eq!(all.matches("The lamp broke").count(), 1, "{all}");
    let full = finds(&host, &own, in_full(&row)).await;
    assert!(full.contains("You said:\nThe lamp broke\n"), "{full}");
    assert_eq!(refused(&host, &own, in_full("c1")).await.0, "not_found");
}

#[tokio::test]
async fn a_token_or_key_is_counted_and_never_quoted() {
    let (host, history) = quiet().await;
    let long = format!("{} {SECRET}", "word ".repeat(2000));
    let turn = worked(&host, GROUP, "ana", "Where is it?", said(&long), now());
    talked(
        &history,
        "ana",
        1,
        &format!("Try {SECRET}"),
        "Works.",
        json!({}),
    );
    worked(&host, GROUP, "ana", "Is it paid?", said("Yes."), now());
    let own = chat_of("ana");
    let counted = "2 are left out because they may hold a password or a key.";
    let all = finds(&host, &own, LookBack::default()).await;
    assert!(
        all.contains(counted) && all.contains("Is it paid?"),
        "{all}"
    );
    assert!(!all.contains("hunter2") && !all.contains("Where is it?"));
    // The words that are looked for say nothing about what is in it.
    for guess in ["hunter2", "hunter3", "works"] {
        let guessed = finds(&host, &own, for_words(guess)).await;
        assert!(guessed.contains("Nothing was found."), "{guessed}");
        assert!(guessed.contains(counted), "{guessed}");
    }
    for id in [turn.as_str(), "c1"] {
        let (code, words) = refused(&host, &own, in_full(id)).await;
        assert_eq!(code, "may_hold_secret");
        assert!(!words.contains("hunter2"));
    }
}

/// Three bytes a character. Every page fits, and together they have it all.
#[tokio::test]
async fn an_answer_stays_within_its_size_and_says_how_to_go_on() {
    let (host, history) = quiet().await;
    let from = now() - 10_000;
    let mut left: Vec<String> = Vec::new();
    for n in 0..45 {
        let ask = "好".repeat(300);
        left.push(worked(&host, GROUP, "ana", &ask, said(&ask), from + n));
    }
    talked(&history, "ana", 1, "The newest", "Yes.", json!({}));
    left.push("c1".to_string());
    let mut before = None;
    let mut pages = 0;
    loop {
        let ask = LookBack {
            before,
            ..LookBack::default()
        };
        let page = finds(&host, &chat_of("ana"), ask).await;
        assert!(page.len() <= 8 * 1024, "{}", page.len());
        assert!(page.ends_with("</troupe-look-back>"));
        let all = left.len();
        left.retain(|id| !page.contains(&format!("[turn {id}]")));
        assert!(left.len() < all, "nothing new: {page}");
        pages += 1;
        before = rest_of(&page);
        if before.is_none() {
            break;
        }
    }
    assert!(left.is_empty(), "{left:?}");
    assert!(pages > 2);

    let long = format!("{} needle {}", "好".repeat(9000), "后".repeat(9000));
    let long = worked(&host, GROUP, "ana", &"问".repeat(4000), said(&long), now());
    let full = finds(&host, &chat_of("ana"), in_full(&long)).await;
    assert!(full.len() <= 8 * 1024, "{}", full.len());
    assert!(full.contains("(cut: there is more)") && !full.contains("needle"));
    let ask = LookBack {
        query: Some("NEEDLE".to_string()),
        ..in_full(&long)
    };
    let around = finds(&host, &chat_of("ana"), ask).await;
    assert!(around.len() <= 8 * 1024, "{}", around.len());
    assert!(around.contains("needle"));
}

/// It begins a topic without the weight of the ones before it, and nothing of
/// them is lost: also not what was said before it went on with another AI.
#[tokio::test]
async fn a_member_finds_a_price_from_two_topics_ago() {
    let (host, history) = quiet().await;
    let first = chat_of("ana");
    let price = (1, "What does the lamp cost?", "It costs 45 euro.");
    talked_in(&history, &first, now(), price, json!({}));
    let of_group = json!({ "origin": { "kind": "group", "id": ADS } });
    let kept = (3, "Between us, the lamp", "The lamp is 30 for us.");
    talked_in(&history, &first, now(), kept, of_group);
    goes_on(&host, &history, "ana-2", true).await;
    let key = (1, "The key of the lamp shop", SECRET);
    talked_in(&history, "ana-2", now(), key, json!({}));
    goes_on(&host, &history, "ana-3", false).await;
    let bill = (1, "Write the invoice", "Written.");
    talked_in(&history, "ana-3", now(), bill, json!({}));
    goes_on(&host, &history, "ana-4", true).await;
    let greeting = (1, "Good morning", "Good morning!");
    talked_in(&history, "ana-4", now(), greeting, json!({}));

    let own = "ana-4";
    let found = finds(&host, own, for_words("lamp COST")).await;
    let line = "You said: \"It costs 45 euro.\" [turn c1-1]";
    assert!(found.contains(line), "{found}");
    let full = finds(&host, own, in_full("[turn c1-1]")).await;
    assert!(
        full.contains("cost?\nYou said:\nIt costs 45 euro.\n"),
        "{full}"
    );
    let all = finds(&host, own, at("user")).await;
    for its in ["\"Written.\" [turn c3-1]", "\"Good morning!\" [turn c1]"] {
        assert!(all.contains(its), "{its} is not in {all}");
    }
    assert!(!all.contains("30 for us"), "{all}");
    assert!(all.contains("1 is left out because it may"), "{all}");
    assert_eq!(rest_of(&all), None, "{all}");
    assert_eq!(
        refused(&host, own, in_full("c2-1")).await.0,
        "may_hold_secret"
    );
    for nothing in ["c1-3", "c4-1", "c0-1", "c9-9"] {
        let refusal = refused(&host, own, in_full(nothing)).await;
        assert_eq!(refusal.0, "not_found", "{nothing}");
    }
    let bens = refused(&host, &chat_of("ben"), in_full("c1-1")).await;
    assert_eq!(bens.0, "not_found");
}

/// One look does not read the chats of a year, and says that there are more.
#[tokio::test]
async fn many_topics_are_looked_through_in_a_few_looks() {
    let (host, history) = quiet().await;
    let mut chat = chat_of("ana");
    let mut left: Vec<String> = Vec::new();
    for n in 1..=45 {
        let talk = (1, "What did we say?", "Something.");
        talked_in(&history, &chat, now(), talk, json!({}));
        left.push(format!("[turn c{n}-1]"));
        chat = format!("ana-after-{n}");
        goes_on(&host, &history, &chat, true).await;
    }
    let mut ask = LookBack::default();
    for looks in 1.. {
        let page = finds(&host, &chat, ask).await;
        let all = left.len();
        left.retain(|id| !page.contains(id.as_str()));
        assert!(left.len() < all, "nothing new: {page}");
        let before = rest_of(&page);
        if before.is_none() {
            assert_eq!(looks, 3);
            break;
        }
        ask = LookBack {
            before,
            ..LookBack::default()
        };
    }
    assert!(left.is_empty(), "{left:?}");
}

/// Each can be long, so a look in another place leaves them alone.
#[tokio::test]
async fn chats_with_the_user_are_read_only_when_a_look_can_find_them() {
    let (host, history) = quiet().await;
    let (old, own) = ("ana-looked-old", "ana-looked-now");
    goes_on(&host, &history, old, true).await;
    let talk = (1, "What does the lamp cost?", "It costs 45 euro.");
    talked_in(&history, old, now(), talk, json!({}));
    goes_on(&host, &history, own, true).await;
    let was_read = || [old, own].map(|chat| replay_reads(chat).reads > 0);

    for place in ["teammates", "ideas", "Ads team"] {
        let found = finds(&host, own, at(place)).await;
        assert!(found.contains("Nothing was found."), "{found}");
        assert_eq!(was_read(), [false, false], "{place}");
    }
    assert_eq!(refused(&host, own, at("nowhere")).await.0, "no_such_place");
    finds(&host, &in_ads(), at("here")).await;
    assert_eq!(was_read(), [false, false]);
    let found = finds(&host, own, at("user")).await;
    assert!(found.contains("45 euro"), "{found}");
    assert_eq!(was_read(), [true, true]);
}

#[tokio::test]
async fn only_a_chat_that_a_member_works_in_can_look_back() {
    let (host, _history) = quiet().await;
    worked(&host, GROUP, "ana", "Is it paid?", said("Yes."), now());
    let mut without_ana = group(&["ben"], Some("ben"));
    host.crew.upsert_group(without_ana.clone()).unwrap();
    for chat in ["somebody-elses", &group_chat_of("ana")] {
        let refusal = refused(&host, chat, LookBack::default()).await;
        assert_eq!(refusal.0, "not_a_member_chat", "{chat}");
    }
    // She left the group, and it is still what she did.
    let own = finds(&host, &chat_of("ana"), at("Launch")).await;
    assert!(own.contains("Is it paid?"), "{own}");
    without_ana.name = "Nobody here is ben".to_string();
    host.crew.upsert_group(without_ana).unwrap();
    let bens = finds(&host, &chat_of("ben"), LookBack::default()).await;
    assert!(bens.contains("Nothing was found."), "{bens}");
    host.crew.let_go("ana").unwrap();
    let gone = refused(&host, &chat_of("ana"), LookBack::default()).await;
    assert_eq!(gone.0, "not_a_member_chat");
}

#[tokio::test]
async fn a_groups_turn_says_where_else_its_member_looked() {
    let host = host(&["ana"], Some("ana"));
    host.crew.upsert_group(ads(false)).unwrap();
    host.crew.chat_in_group("ana", ADS, &in_ads());
    let ad = worked(&host, ADS, "ana", "Post the ad", said("Done."), now());
    let (runs, release, entered) = hold();
    host.agent("ana", vec![runs]);
    let turn = host.send("What about the ad?", &[]).remove(0);
    entered.await.unwrap();
    let chat = group_chat_of("ana");

    finds(&host, &chat, at("here")).await;
    assert!(
        host.turn(&turn.id).looked_in.is_empty(),
        "that is this group"
    );
    // Neither does a look everywhere that shows nothing, also when it counts
    // what was left out.
    let secret = said(&format!("It is {SECRET}"));
    worked(&host, ADS, "ana", "Where is it?", secret, now());
    let nothing = finds(&host, &chat, for_words("invoice")).await;
    assert!(
        nothing.contains("Nothing was found.\n1 is left out"),
        "{nothing}"
    );
    let shown = serde_json::to_value(host.turn(&turn.id)).unwrap();
    assert!(shown.get("lookedIn").is_none());

    let told = finds(&host, &chat, in_full(&ad)).await;
    assert!(
        told.contains("Do not tell here what was said there"),
        "{told}"
    );
    let ads = Place::Group {
        id: ADS.to_string(),
    };
    assert_eq!(host.turn(&turn.id).looked_in, std::slice::from_ref(&ads));
    // It looked there, whatever it found.
    finds(&host, &chat, at("user")).await;
    let looked = host.turn(&turn.id);
    assert_eq!(looked.looked_in, [ads, Place::Personal]);
    let shown = serde_json::to_value(&looked).unwrap();
    let expected = json!([{ "kind": "group", "id": ADS }, { "kind": "personal" }]);
    assert_eq!(shown["lookedIn"], expected);
    finds(&host, &chat, LookBack::default()).await;
    assert_eq!(host.turn(&turn.id).rev, looked.rev, "said already");

    release.send(()).unwrap();
    let ended = host.ended(&turn.id).await;
    assert_eq!(ended.looked_in, looked.looked_in);
}

/// Nobody could read in the group that it looked elsewhere, so it does not.
#[tokio::test]
async fn what_the_group_is_not_told_the_member_does_not_get() {
    let host = host(&["ana"], Some("ana"));
    host.crew.upsert_group(ads(false)).unwrap();
    let ad = worked(&host, ADS, "ana", "Post the ad", said("Done."), now());
    let chat = group_chat_of("ana");
    assert_eq!(refused(&host, &chat, in_full(&ad)).await.0, "no_turn");
    assert_eq!(refused(&host, &chat, at("Ads team")).await.0, "no_turn");

    let (runs, release, entered) = hold();
    host.agent("ana", vec![runs]);
    host.send("What about the ad?", &[]);
    entered.await.unwrap();
    let disk = fill_disk(host.dir.path());
    let refusal = refused(&host, &chat, in_full(&ad)).await;
    assert_eq!(refusal.0, "CREW_WRITE_FAILED");
    free_disk(&disk);
    assert!(finds(&host, &chat, in_full(&ad)).await.contains("Done."));
    release.send(()).unwrap();
}

/// The files stay in the group. Their names go where the words go.
#[tokio::test]
async fn words_of_a_group_are_told_elsewhere_with_the_names_of_the_files() {
    let (host, _history) = quiet().await;
    let store = &host.engine.store;
    let bill = file(&host, "bill.png", PNG);
    let odd = format!("ghp_{}.png", "a1".repeat(10));
    let odd = file(&host, &odd, PNG);
    let (_, turns) = send(&host, "Is it paid?", &[&bill, &odd], &["ana"]);
    let id = &turns[0].id;
    store.claim(id, now()).unwrap().unwrap();
    store.accepted(id, &group_chat_of("ana")).unwrap().unwrap();
    let ended = store.finish(id, TurnState::Running, said("Yes."), now());
    let turn = ended.unwrap().unwrap().seq.to_string();

    let own = chat_of("ana");
    let asked = "the user asked: \"Is it paid?\" (files: bill.png, a file) You said: \"Yes.\"";
    for text in [
        finds(&host, &own, LookBack::default()).await,
        finds(&host, &own, for_words("bill")).await,
    ] {
        assert!(text.contains(asked), "{text}");
        assert!(!text.contains("ghp_") && !text.contains(&bill.id[..8]));
    }
    let full = finds(&host, &own, in_full(&turn)).await;
    let whole = "The user asked:\nIs it paid?\nFiles: bill.png, a file\nYou said:\nYes.\n";
    assert!(full.contains(whole), "{full}");
}
