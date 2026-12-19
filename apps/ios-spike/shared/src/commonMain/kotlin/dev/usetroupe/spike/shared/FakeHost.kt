package dev.usetroupe.spike.shared

import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonObject

/**
 * A host that answers from memory. It writes the same text frames troupe-server sends, so the
 * app decodes them through `:core:model` exactly as the Android app does:
 * - the `projects` watch state frame, shaped like `crates/troupe-protocol/fixtures/ws-watch.json`
 *   `projects.state` (`ProjectListPayload`, `src-tauri/src/web/project_registry/mod.rs`);
 * - `user_prompt` and `message_chunk` event frames, shaped like `ws-event.json` `user_prompt` and
 *   `message_chunk` (`crates/troupe-protocol/src/ws/frames.rs` `WsEvent`).
 */
class FakeHost {
    fun projectsFrame(): String = buildJsonObject {
        put("type", "watch")
        put("watch", "projects")
        put("scope", "")
        putJsonObject("revision") {
            put("hostEpoch", "spike-host")
            put("n", 1)
        }
        put("reset", true)
        putJsonObject("state") {
            put(
                "projects",
                buildJsonArray {
                    PROJECTS.forEachIndexed { index, (name, color) ->
                        add(
                            buildJsonObject {
                                put("id", "fixture-$name")
                                put("name", name)
                                put("color", color)
                                put("path", "/work/$name")
                                put("isArchived", false)
                                put("isDefault", index == 0)
                            },
                        )
                    }
                },
            )
        }
    }.toString()

    /** Every event frame of one chat, in order: a prompt, then its reply in small chunks. */
    fun transcriptFrames(projectId: String): List<String> {
        val sid = "sess-$projectId"
        var seq = 0L
        val frames = ArrayList<String>()
        fun event(type: String, payload: JsonObject) {
            seq++
            frames += buildJsonObject {
                put("sid", sid)
                put("seq", seq)
                put("type", type)
                put("payload", payload)
            }.toString()
        }
        TURNS.forEachIndexed { turn, (prompt, reply) ->
            event(
                "user_prompt",
                buildJsonObject {
                    put("agentId", AGENT)
                    put("sessionId", sid)
                    put("turnId", "turn-$turn")
                    put("content", buildJsonArray { add(text(prompt)) })
                },
            )
            for (chunk in reply.chunked(CHUNK)) {
                event(
                    "message_chunk",
                    buildJsonObject {
                        put("agentId", AGENT)
                        put("sessionId", sid)
                        put("role", "agent")
                        put("content", text(chunk))
                        put("messageId", "reply-$turn")
                    },
                )
            }
        }
        return frames
    }

    private fun text(value: String) = buildJsonObject {
        put("type", "text")
        put("text", value)
    }

    companion object {
        const val CHAT_TITLE = "Chat list jumps on a new chat"
        private const val AGENT = "e57cf051-ca37-42f1-ba67-7be8bfeb93c0"
        private const val CHUNK = 48

        /** The two fixture projects first, then enough rows to scroll. */
        private val PROJECTS = listOf(
            "proj-a" to "blue", "composer" to "blue", "troupe" to "purple", "troupe-android" to "green",
            "connect" to "cyan", "rune" to "orange", "website-docs" to "yellow", "infra" to "gray",
            "acp-registry" to "pink", "design-system" to "purple", "mobile-research" to "green",
            "relay" to "red", "fake-agent" to "cyan", "perf-lab" to "orange", "parity-harness" to "blue",
            "e2e-fixtures" to "yellow", "release-tools" to "gray", "crew" to "pink", "plugins" to "purple",
            "bots" to "green", "telemetry" to "red", "notes" to "cyan", "scratch" to "orange", "sandbox" to "gray",
        )

        private val TURNS = listOf(
            "Why does the Android chat list jump when a new chat arrives?" to """
                |## What happens
                |
                |The chat list is keyed by **session id**, but the *projection* re-sorts on every `chat_activity` delta. When a new chat arrives:
                |
                |1. `ChatsRepository` emits the full list.
                |2. The lazy list sees a new first key and keeps the old scroll anchor.
                |3. The visible rows shift down by one.
                |
                |> The host sends the delta before the history row exists, so the first frame has no title.
                |
                |See [the watch contract](https://usetroupe.dev/docs) and core/data/src/main/kotlin/ChatsRepository.kt:42 for the fold.
            """.trimMargin(),
            "Show me the fix." to """
                |Keep the anchor on the first visible key:
                |
                |```kotlin
                |val state = rememberLazyListState()
                |LaunchedEffect(chats.firstOrNull()?.id) {
                |    if (state.firstVisibleItemIndex == 0) state.scrollToItem(0)
                |}
                |```
                |
                || Case | Before | After |
                ||:--|:-:|--:|
                || New chat on top | jumps | stays |
                || Chat renamed | stays | stays |
                |
                |- [x] Anchor on the first key
                |- [ ] Add a screenshot test
            """.trimMargin(),
            "Anything else to watch for on iOS?" to """
                |### Three things
                |
                |- Large titles collapse as the list scrolls, so the first row must not sit under the bar.
                |- ~~Fixed row heights~~ Rows grow with Dynamic Type, up to the accessibility sizes.
                |- Rubber-band bounce at both ends is the platform default; do not clamp it.
                |
                |---
                |
                |Everything above comes from one parse in shared Kotlin. Each platform only draws the blocks.
            """.trimMargin(),
        )
    }
}
