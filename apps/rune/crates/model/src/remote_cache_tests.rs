use serde_json::json;

use super::*;

#[test]
fn offline_cache_isolates_colliding_chat_ids_and_deletes_only_one_host() {
    let mut cache = OfflineChatCache::default();
    cache.upsert(
        "host-alpha",
        OfflineCachedChat {
            chat_id: "chat-1".into(),
            title: "Alpha chat".into(),
            updated_at: Some(2_000),
            preview: "alpha msg".into(),
            messages: vec![CachedChatMessage {
                role: CachedMessageRole::User,
                content: "alpha msg".into(),
            }],
        },
    );
    cache.upsert(
        "host-beta",
        OfflineCachedChat {
            chat_id: "chat-1".into(),
            title: "Beta chat".into(),
            updated_at: Some(3_000),
            preview: "beta msg".into(),
            messages: vec![CachedChatMessage {
                role: CachedMessageRole::Assistant,
                content: "beta msg".into(),
            }],
        },
    );

    assert_eq!(cache.list_host("host-alpha")[0].title, "Alpha chat");
    assert_eq!(cache.list_host("host-beta")[0].title, "Beta chat");

    assert!(cache.delete_host("host-alpha"));
    assert!(cache.list_host("host-alpha").is_empty());
    assert_eq!(cache.list_host("host-beta").len(), 1);
    assert_eq!(cache.list_host("host-beta")[0].title, "Beta chat");
}

#[test]
fn extract_offline_chat_reads_title_timestamp_and_messages() {
    let payload = json!({
        "metadata": { "title": "Deploy pipeline", "lastActivityAt": 1_700_000_000_000.0 },
        "messages": [
            { "role": "user", "blocks": [{ "type": "text", "text": "Ship it" }] },
            {
                "role": "agent",
                "blocks": [
                    { "type": "thought", "text": "internal scratchpad" },
                    { "type": "text", "text": "Done." }
                ]
            },
            { "role": "system", "blocks": [{ "type": "text", "text": "ignored" }] }
        ]
    });
    let chat = extract_offline_chat("chat-9", &payload, 1_000);
    assert_eq!(chat.chat_id, "chat-9");
    assert_eq!(chat.title, "Deploy pipeline");
    assert_eq!(chat.updated_at, Some(1_700_000_000_000));
    assert_eq!(chat.preview, "Done.");
    assert_eq!(chat.messages.len(), 2);
    assert_eq!(chat.messages[0].role, CachedMessageRole::User);
    assert_eq!(chat.messages[0].content, "Ship it");
    assert_eq!(chat.messages[1].role, CachedMessageRole::Assistant);
    assert_eq!(chat.messages[1].content, "Done.");

    let mut cache = OfflineChatCache::default();
    assert!(cache.upsert("host-a", chat.clone()));
    assert!(!cache.upsert("host-a", chat));
}

#[test]
fn extract_offline_chat_keeps_resource_link_names_and_embedded_resource_text() {
    // Same fixture shape as React's `makeRealSessionPayload` in host-management.test.ts:
    // `blocks` ContentBlock[] messages, a skipped thought turn, a skipped
    // handoffBoundary marker, and agent blocks mixing text/resource_link/resource.
    let payload = json!({
        "metadata": { "title": "Fix tests", "lastActivityAt": 5_000.0 },
        "messages": [
            {
                "role": "user",
                "blocks": [{ "type": "text", "text": "Run vitest on the host switcher" }]
            },
            {
                "role": "thought",
                "blocks": [{ "type": "text", "text": "Internal reasoning should stay hidden" }]
            },
            {
                "role": "user",
                "handoffBoundary": true,
                "blocks": [{ "type": "text", "text": "Handoff summary" }]
            },
            {
                "role": "agent",
                "blocks": [
                    { "type": "text", "text": "All 12 tests passed." },
                    { "type": "resource_link", "name": "HostSwitcher.test.tsx" },
                    { "type": "resource", "resource": { "uri": "file:///tmp/log", "text": "embedded log body" } }
                ]
            },
            {
                "role": "assistant",
                "content": [
                    { "type": "resource_link", "name": "legacy-link.rs" },
                    { "type": "resource", "resource": { "text": " " } }
                ]
            }
        ]
    });
    let chat = extract_offline_chat("chat-9", &payload, 1_000);
    assert_eq!(chat.title, "Fix tests");
    assert_eq!(chat.messages.len(), 3);
    assert_eq!(chat.messages[0].role, CachedMessageRole::User);
    assert_eq!(chat.messages[0].content, "Run vitest on the host switcher");
    assert_eq!(chat.messages[1].role, CachedMessageRole::Assistant);
    assert_eq!(
        chat.messages[1].content,
        "All 12 tests passed.\nHostSwitcher.test.tsx\nembedded log body"
    );
    assert_eq!(chat.messages[2].role, CachedMessageRole::Assistant);
    assert_eq!(chat.messages[2].content, "legacy-link.rs");
    assert_eq!(chat.preview, "legacy-link.rs");
}

#[test]
fn parse_connect_host_url_accepts_http_https_and_rejects_credentials_or_other_schemes() {
    assert_eq!(
        parse_connect_host_url(" https://host.example.com/#pair=abc&host=h1&key=fp "),
        Some("https://host.example.com/#pair=abc&host=h1&key=fp".to_owned())
    );
    assert_eq!(
        parse_connect_host_url("http://192.168.1.20:8080"),
        Some("http://192.168.1.20:8080/".to_owned())
    );
    assert_eq!(parse_connect_host_url("https://user:pass@host.example.com"), None);
    assert_eq!(parse_connect_host_url("javascript:alert(1)"), None);
    assert_eq!(parse_connect_host_url("not a url"), None);
}

#[test]
fn format_relative_time_ms_matches_compact_units() {
    let now = 1_700_000_000_000_u64;
    assert_eq!(format_relative_time_ms(now - 20_000, now), "now");
    assert_eq!(format_relative_time_ms(now - 5 * 60_000, now), "5m");
    assert_eq!(format_relative_time_ms(now - 3 * 3_600_000, now), "3h");
    assert_eq!(format_relative_time_ms(now - 2 * 86_400_000, now), "2d");
    assert_eq!(format_relative_time_ms(now - 14 * 86_400_000, now), "2w");
}

#[test]
fn offline_cache_enforces_byte_budget_and_lru_eviction_across_hosts() {
    assert_eq!(OFFLINE_CHAT_BYTE_BUDGET, 50 * 1024 * 1024);

    let make = |id: &str, body: &str| OfflineCachedChat {
        chat_id: id.into(),
        title: id.into(),
        updated_at: Some(1_000),
        preview: body.into(),
        messages: vec![CachedChatMessage {
            role: CachedMessageRole::User,
            content: body.into(),
        }],
    };

    let sample_bytes = serde_json::to_vec(&make("chat-1", &"a".repeat(80))).unwrap().len();
    let mut cache = OfflineChatCache::with_budget(sample_bytes * 2 + 16);

    assert!(cache.upsert("host-a", make("chat-1", &"a".repeat(80))));
    assert!(cache.upsert("host-b", make("chat-2", &"b".repeat(80))));
    // Touching chat-1 makes chat-2 the least recently used entry.
    assert!(cache.touch("host-a", "chat-1"));
    assert!(cache.upsert("host-c", make("chat-3", &"c".repeat(80))));

    assert!(cache.get_chat("host-a", "chat-1").is_some(), "touched chat stays cached");
    assert!(cache.get_chat("host-c", "chat-3").is_some(), "new chat is cached");
    assert!(cache.get_chat("host-b", "chat-2").is_none(), "least recently used chat is evicted");
    assert!(cache.total_bytes() <= cache.budget());

    // Entries larger than the total budget are skipped without evicting existing entries.
    assert!(!cache.upsert("host-d", make("oversized", &"x".repeat(sample_bytes * 4))));
    assert!(cache.get_chat("host-d", "oversized").is_none());
    assert!(cache.get_chat("host-a", "chat-1").is_some());

    // Payload round-trip stays React-compatible.
    let payload = offline_chat_payload_json(&cache.get_chat("host-a", "chat-1").unwrap());
    let round_tripped = extract_offline_chat("chat-1", &payload, 2_000);
    assert_eq!(round_tripped.title, "chat-1");
    assert_eq!(round_tripped.messages.len(), 1);
    assert_eq!(round_tripped.messages[0].content, "a".repeat(80));
}
