package dev.usetroupe.android.feature.chat.transcript

import dev.usetroupe.android.core.design.AgentLogoSpec

/** Realistic transcript states for previews and screenshot tests. */
object TranscriptFakes {
    /** The reply of screenshot 06: a `ts` fence, a blockquote with inline code and a table. */
    val TokenRefreshReply: String = """
        |Token refresh fails after a reconnect because the refresh token is read once at start-up and never rotated. The fix reads it from the store on every refresh and persists the next one:
        |
        |```ts
        |export async function refresh(store: SessionStore): Promise<Tokens> {
        |  const token = await store.get("refreshToken")
        |  if (!token) throw new AuthError("signed out")
        |  const res = await fetch("/oauth/token", {
        |    method: "POST",
        |    body: JSON.stringify({ grant_type: "refresh_token", token })
        |  })
        |  const next = (await res.json()) as Tokens
        |  await store.set("refreshToken", next.refreshToken)
        |  return next
        |}
        |```
        |
        |> The failing test `survives a reconnect` should pass after this change.
        |
        || File | Change |
        ||---|---|
        || `src/auth.ts` | read + rotate token |
        || `src/session.ts` | persist token |
    """.trimMargin()

    /** Every other markdown kind, for the markdown sheet. */
    val MarkdownKitchenSink: String = """
        |# Session refresh
        |
        |The store now keeps **one** refresh token per host, and *rotates* it on every call. See [the RFC](https://datatracker.ietf.org/doc/html/rfc6749#section-6) or https://github.com/usetroupe/troupe/pull/42 for details.
        |
        |## What changed
        |
        |1. `refresh()` reads the token from the store
        |2. The response's token replaces it
        |   - before the promise resolves
        |   - even when the caller ignores it
        |3. Errors keep the old token
        |
        |### Checklist
        |
        |- [x] Read on every refresh
        |- [x] Persist the rotated token
        |- [ ] Add a reconnect test
        |
        |Open src/auth/session.ts:42 to see the call site, ~~or the old helper~~.
        |
        |---
        |
        |#### Notes
        |
        |Inline `code` sits on the line; long words like `SessionStore.refreshTokenRotation` wrap as needed.
    """.trimMargin()

    val ProjectName = "webapp-16bf"

    /** Screenshot 06: the tail of a settled reply with its action row. */
    val MarkdownCode = ChatTranscriptUiState(
        rows = listOf(
            TranscriptRow.User(
                key = "u1",
                messageId = "u1",
                text = "Why does token refresh fail after a reconnect?",
            ),
            TranscriptRow.Assistant(
                key = "a1",
                messageId = "a1",
                markdown = TokenRefreshReply,
                lastReply = true,
                retryOffered = true,
            ),
        ),
        hero = EmptyHero(ProjectName),
    )

    val KitchenSink = ChatTranscriptUiState(
        rows = listOf(
            TranscriptRow.Assistant(key = "a1", messageId = "a1", markdown = MarkdownKitchenSink, lastReply = true),
        ),
        hero = EmptyHero(ProjectName),
    )

    /** A user turn, a handoff with summary, a reload divider and a reply still streaming. */
    val Streaming = ChatTranscriptUiState(
        rows = listOf(
            TranscriptRow.User(key = "u1", messageId = "u1", text = "Fix the flaky reconnect test.\nIt fails about one run in ten."),
            TranscriptRow.Assistant(
                key = "a1",
                messageId = "a1",
                markdown = "I'll look at the reconnect path first.",
                turnTail = true,
            ),
            TranscriptRow.AgentSwitch(
                key = "s1",
                fromName = "Claude",
                toName = "Codex",
                summary = "# Conversation handoff\nThe reconnect test races the token refresh. Continue from `src/auth.ts`.",
            ),
            TranscriptRow.AgentReloaded(key = "r1"),
            TranscriptRow.User(key = "u2", messageId = "u2", text = "Carry on from the summary."),
            TranscriptRow.Assistant(
                key = "a2",
                messageId = "a2",
                markdown = "The test awaits `refresh()` before the socket reopens, so a slow refresh",
                streaming = true,
            ),
        ),
        hero = EmptyHero(ProjectName),
    )

    /** The turn just started: the caret before the first token. */
    val WaitingFirstToken = ChatTranscriptUiState(
        rows = listOf(
            TranscriptRow.User(key = "u1", messageId = "u1", text = "Summarise the open PRs."),
            TranscriptRow.Assistant(key = "a1", messageId = "a1", markdown = "", streaming = true),
        ),
        hero = EmptyHero(ProjectName),
    )

    val Empty = ChatTranscriptUiState(hero = EmptyHero(ProjectName))

    val EmptyQuick = ChatTranscriptUiState(hero = EmptyHero(projectName = null, quick = true))

    /** A long history the reader scrolled up into, with each older-history banner phase. */
    fun longHistory(phase: OlderHistoryPhase, atHead: Boolean): ChatTranscriptUiState = ChatTranscriptUiState(
        rows = (1..12).flatMap { i ->
            listOf(
                TranscriptRow.User(key = "u$i", messageId = "u$i", text = "Question $i: what does step $i of the migration change?"),
                TranscriptRow.Assistant(
                    key = "a$i",
                    messageId = "a$i",
                    markdown = "Step $i moves the **session** table to the new schema and keeps a copy of the old rows until the backfill finishes.",
                    lastReply = i == 12,
                ),
            )
        },
        olderHistory = OlderHistory(phase = phase, atHead = atHead),
        hero = EmptyHero(ProjectName),
    )

    val ClaudeCode = TranscriptAgent("Claude Code", AgentLogoSpec(templateId = "claude-acp"))

    /** When the thinking fixture's prompt arrived; screenshots pin the clock 3 s later. */
    const val THINKING_STARTED_AT = 1_766_300_000_000L

    /** Mockup `c-thinking`: the prompt, then "Claude Code is thinking · 3s". */
    val ThinkingTurn = ChatTranscriptUiState(
        rows = listOf(
            TranscriptRow.User(key = "u1", messageId = "t1", text = "Add a retry to the upload client when the network drops for a moment"),
        ),
        runningIndicator = true,
        hero = EmptyHero("troupe-web"),
        editEnabled = false,
        agent = ClaudeCode,
        thinking = Thinking(startedAtMs = THINKING_STARTED_AT),
    )

    /** Mockup `c-message-actions`: a settled reply the user long-presses. */
    val LoginTestReply = ChatTranscriptUiState(
        rows = listOf(
            TranscriptRow.User(key = "u1", messageId = "t1", text = "The login test fails one run in five. Can you find out why?"),
            TranscriptRow.Assistant(
                key = "a1",
                messageId = "a1",
                markdown = "The test waits for the redirect with a fixed 500 ms sleep. On a slow run the session cookie lands later, so the assertion reads the old page.\n\n" +
                    "I replaced the sleep with `waitForSession()`, which waits for the cookie. The test passed ten runs in a row.",
                lastReply = true,
                retryOffered = true,
            ),
        ),
        hero = EmptyHero("troupe-web"),
        agent = ClaudeCode,
    )

    /** The next message right after Send: on its way, its answer not started. */
    val SendingTurn = LoginTestReply.copy(
        rows = LoginTestReply.rows.map { if (it is TranscriptRow.Assistant) it.copy(retryOffered = false) else it } +
            TranscriptRow.User(key = "turn:t2", messageId = "t2", text = "Now do the same for the signup test", pending = true),
        editEnabled = false,
        thinking = Thinking(startedAtMs = null),
    )

    /** The same message in a chat whose agent has to start first. */
    val StartingAgentTurn = SendingTurn.copy(thinking = Thinking(startedAtMs = null, step = ThinkingStep.StartingAgent(ClaudeCode)))

    /** The same message while the connection to the host is down. */
    val WaitingForConnectionTurn = SendingTurn.copy(thinking = Thinking(startedAtMs = null, step = ThinkingStep.Connecting))

    /** Mockup `c-chat-error`: the restore failed with the host's raw error behind "Show details". */
    val RestoreFailed = ChatTranscriptUiState(
        phase = ChatPhase.RestoreFailed("""{"code":-32603,"message":"session/load failed","data":{"reason":"connection closed"}}"""),
        hero = EmptyHero("troupe-web"),
        agent = ClaudeCode,
        newChatDraft = "Pick up from the chat \"Fix the flaky login test\".\n\n",
        hostName = "Studio",
    )

    /** The chat no longer exists on the host. */
    val SessionGone = RestoreFailed.copy(phase = ChatPhase.SessionGone)
}
