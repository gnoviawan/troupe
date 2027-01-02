package dev.usetroupe.android.bench

import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonObject

/**
 * The words of the benchmark transcripts: what a coding agent writes, with the markdown the
 * transcript renders (headings, lists, inline code, fenced code, tables, links). Every string is a
 * function of the turn number, so the fixture is the same on every run.
 */
internal object BenchText {
    private val areas = listOf("session", "transcript", "composer", "relay", "pairing", "drawer", "settings", "cache")
    private val dirs = listOf("src/lib", "src/components/chat", "src-tauri/src/web", "crates/troupe-protocol/src", "apps/android/core/data")
    private val files = listOf("store.ts", "chat-message.tsx", "session_payload.rs", "frames.rs", "TranscriptFold.kt", "router.ts")
    private val languages = listOf("kotlin", "ts", "rust", "bash")

    private val asks = listOf(
        "The %s reconnect loop retries too fast after a drop. Can you back it off and add a test?",
        "Rename the `%s` helpers so the call sites read better, and keep the old names deprecated.",
        "Why does the %s list jump when older rows load? Fix it without changing the page size.",
        "Add a setting that keeps the %s state across a restart.",
        "Profile the %s path: something allocates on every frame.",
        "Split the %s module so the tests do not need a socket.",
    )

    fun area(turn: Int): String = areas[turn % areas.size]

    fun path(turn: Int, edit: Int): String = "${dirs[(turn + edit) % dirs.size]}/${area(turn + edit)}/${files[(turn * 3 + edit) % files.size]}"

    fun prompt(turn: Int): String = asks[turn % asks.size].format(area(turn)) + if (turn % 5 == 0) "\n\nStep $turn of the plan." else ""

    fun thought(turn: Int): String =
        "The **${area(turn)}** code keeps its state in one store. Before editing I should read " +
            "`${path(turn, 0)}` and check who calls it; the tests in `${path(turn, 1)}` pin the current behaviour, " +
            "so the change must keep them green. A backoff of 250 ms doubling to 8 s matches the host."

    fun intro(turn: Int): String =
        "I'll start with `${path(turn, 0)}`: it owns the ${area(turn)} state, so the fix belongs there " +
            "rather than in each caller."

    fun summary(turn: Int): String = buildString {
        val lang = languages[turn % languages.size]
        appendLine("### Step $turn: ${area(turn)}")
        appendLine()
        appendLine("Changed `${path(turn, 0)}` and ${1 + turn % 3} more files:")
        appendLine()
        appendLine("- Moved the retry loop into `retry${turn}()` so every caller backs off the same way")
        appendLine("- Added a `timeoutMs` parameter (default **5000**) and *kept* the old signature")
        appendLine("- The ${area(turn)} tests now cover the reconnect after a drop")
        appendLine()
        appendLine("```$lang")
        append(code(lang, turn))
        appendLine("```")
        if (turn % 3 == 0) {
            appendLine()
            appendLine("| File | Added | Removed | Why |")
            appendLine("| --- | ---: | ---: | --- |")
            for (edit in 0 until 2 + turn % 3) {
                appendLine("| `${path(turn, edit).substringAfterLast('/')}` | ${4 + (turn * 7 + edit * 3) % 40} | ${(turn * 5 + edit) % 17} | ${area(turn + edit)} backoff |")
            }
        }
        appendLine()
        append("All ${6 + turn % 9} tests pass. See [the protocol notes](https://usetroupe.dev/docs/protocol) for the retry budget.")
    }

    private fun code(lang: String, turn: Int): String = when (lang) {
        "kotlin" -> """
            |suspend fun <T> retry$turn(times: Int = 5, timeoutMs: Long = 5_000, block: suspend () -> T): T {
            |    var delayMs = 250L
            |    repeat(times - 1) { attempt ->
            |        val result = withTimeoutOrNull(timeoutMs) { runCatching { block() } }
            |        if (result != null && result.isSuccess) return result.getOrThrow()
            |        log.warn("attempt ${'$'}attempt failed, retrying in ${'$'}delayMs ms")
            |        delay(delayMs)
            |        delayMs = (delayMs * 2).coerceAtMost(8_000)
            |    }
            |    return block()
            |}
            |""".trimMargin()
        "ts" -> """
            |export async function retry$turn<T>(block: () => Promise<T>, times = 5, timeoutMs = 5000): Promise<T> {
            |  let delayMs = 250
            |  for (let attempt = 0; attempt < times - 1; attempt++) {
            |    try {
            |      return await withTimeout(block(), timeoutMs)
            |    } catch (error) {
            |      console.warn(`attempt ${'$'}{attempt} failed`, error)
            |      await sleep(delayMs)
            |      delayMs = Math.min(delayMs * 2, 8000)
            |    }
            |  }
            |  return block()
            |}
            |""".trimMargin()
        "rust" -> """
            |pub async fn retry_$turn<T, F, Fut>(mut block: F, times: u32) -> anyhow::Result<T>
            |where
            |    F: FnMut() -> Fut,
            |    Fut: std::future::Future<Output = anyhow::Result<T>>,
            |{
            |    let mut delay = Duration::from_millis(250);
            |    for attempt in 0..times.saturating_sub(1) {
            |        match block().await {
            |            Ok(value) => return Ok(value),
            |            Err(error) => tracing::warn!(attempt, %error, "retrying"),
            |        }
            |        tokio::time::sleep(delay).await;
            |        delay = (delay * 2).min(Duration::from_secs(8));
            |    }
            |    block().await
            |}
            |""".trimMargin()
        else -> """
            |#!/usr/bin/env bash
            |set -euo pipefail
            |for attempt in 1 2 3 4 5; do
            |  if bun test src/${area(turn)} --bail; then
            |    exit 0
            |  fi
            |  echo "attempt ${'$'}attempt failed" >&2
            |  sleep "${'$'}((attempt * 2))"
            |done
            |exit 1
            |""".trimMargin()
    }

    fun dispatchId(chatId: String, turn: Int): String = "termul-subagent:$chatId-sub-$turn"

    fun subagentTitle(turn: Int): String = "Review the ${area(turn)} change"

    /** `_meta["termul/subagent"]` as the host writes it on a dispatch card. */
    fun subagentMeta(
        chatId: String,
        dispatch: String,
        title: String,
        activity: String = "idle",
        reason: String? = "completed",
        ended: Boolean = true,
    ): JsonElement = buildJsonObject {
        putJsonObject("termul/subagent") {
            put("id", dispatch.removePrefix("termul-subagent:"))
            put("rootSessionId", chatId)
            put("dispatchToolCallId", dispatch)
            put("source", "acp-rfd")
            put("title", title)
            put("description", "general-purpose")
            put("background", false)
            put("activity", activity)
            if (reason != null) putJsonObject("end") { put("reason", reason) }
            put("startedAt", BenchFixture.NOW - 120_000)
            if (ended) put("endedAt", BenchFixture.NOW - 72_000)
            putJsonObject("caps") {
                put("stop", "session-cancel")
                put("transcript", "live")
                put("liveProgress", true)
                put("usage", true)
            }
        }
    }
}
