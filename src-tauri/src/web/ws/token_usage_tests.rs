use super::*;

#[tokio::test]
async fn a_host_without_transcripts_answers_an_empty_history() {
    let acp = Arc::new(AcpManager::new(vec![]));
    let reply = handle_list_token_usage(
        "1".into(),
        &json!({ "days": 400, "utcOffsetMinutes": 420 }),
        &acp,
    )
    .await;
    let payload = reply.payload.unwrap();
    assert_eq!(payload["rows"], json!([]));
    let day = |key: &str| {
        chrono::NaiveDate::parse_from_str(payload[key].as_str().unwrap(), "%Y-%m-%d").unwrap()
    };
    assert_eq!(
        (day("until") - day("since")).num_days(),
        89,
        "at most 90 days"
    );
}

#[tokio::test]
async fn an_offset_that_is_no_time_zone_is_refused() {
    let acp = Arc::new(AcpManager::new(vec![]));
    for payload in [
        json!({ "utcOffsetMinutes": i32::MAX }),
        json!({ "utcOffsetMinutes": i64::from(i32::MAX) + 1 }),
        json!({ "days": "week", "utcOffsetMinutes": 420 }),
    ] {
        let reply = handle_list_token_usage("1".into(), &payload, &acp).await;
        assert_eq!(reply.err.unwrap().code, "unsupported", "{payload}");
    }
}
