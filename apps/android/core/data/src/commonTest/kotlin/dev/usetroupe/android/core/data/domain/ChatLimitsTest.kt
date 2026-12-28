package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.core.model.LastTurnError
import dev.usetroupe.android.core.model.MaterializedSessionPayload
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionPayloadMetadata
import dev.usetroupe.android.core.model.StopReason
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.net.ws.SessionUpdate
import dev.usetroupe.android.core.net.ws.WsResult
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

/**
 * Whether a chat stopped at a limit, for which account and until when, from literal events. Their
 * fields are those of `src-tauri/src/acp/events.rs` (`UsageUpdateEvent`, `AgentErrorEvent`,
 * `AcpErrorDetail::codex_plan_limit` and `antigravity_plan_limit`) and `handwritten.json`.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class ChatLimitsTest : PlatformTest() {
    private val chat = SessionId(Fixtures.CHAT)

    private class Watched(val host: AccountHost, private val scope: TestScope, private val seen: MutableList<ChatLimit?>) {
        private var seq = 10L

        val limit: ChatLimit? get() = seen.last()

        suspend fun event(type: String, fields: String) {
            seq++
            host.link.stream(Fixtures.CHAT).event(
                Fixtures.at("""{"sid":"${Fixtures.CHAT}","seq":$seq,"type":"$type","payload":{"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}",$fields}}"""),
            )
            scope.runCurrent()
        }
    }

    private suspend fun TestScope.watch(
        provider: AccountProvider = AccountProvider.Claude,
        clock: () -> Long = { AccountFrames.NOW },
        configure: FakeHostLink.() -> Unit = {},
    ): Watched {
        val h = accountHost(provider, clock = clock, configure = configure)
        h.transcripts.open(chat)
        val seen = mutableListOf<ChatLimit?>()
        backgroundScope.launch { h.limits.of(chat).collect { seen += it } }
        runCurrent()
        return Watched(h, this, seen)
    }

    @Test
    fun `a claude limit names its account window reset and the others`() = runTest(UnconfinedTestDispatcher()) {
        val w = watch()
        assertNull(w.limit)
        assertTrue(w.host.link.callsOf(AccountProvider.Claude.methods.listAccounts.type).isEmpty())

        w.event("usage_update", """"used":20000,"size":200000,"limitReached":{"status":"rejected","resetsAt":1798396800,"kind":"five_hour","percent":100.0,"overageInUse":false}""")

        val limit = checkNotNull(w.limit)
        assertEquals("Personal", limit.account?.name)
        assertEquals("5-hour", limit.window)
        assertEquals(AccountFrames.RESET, limit.resetsAt)
        assertEquals(listOf("Spare", "Work"), limit.alternatives.map { it.name })
        assertFalse(limit.over(AccountFrames.NOW))
        assertTrue(limit.over(AccountFrames.RESET))
    }

    @Test
    fun `a rate limit that does not stop the chat is no limit`() = runTest(UnconfinedTestDispatcher()) {
        val w = watch()
        w.event("usage_update", """"used":20000,"size":200000,"rateLimit":{"status":"allowed_warning","resetsAt":1798396800,"kind":"five_hour","percent":84.0,"overageInUse":false}""")
        assertNull(w.limit)
        w.event("usage_update", """"used":20000,"size":200000""")
        assertNull(w.limit)
    }

    @Test
    fun `a failed turn takes the reset from the window its message names`() = runTest(UnconfinedTestDispatcher()) {
        val w = watch()
        w.event("agent_error", """"message":"Claude weekly limit reached","code":-32603,"providerCode":"provider_quota_exceeded"""")

        assertEquals("weekly", w.limit?.window)
        assertNull(w.limit?.resetsAt, "38% used is not the window that stopped it")
        assertTrue(w.limit?.over(AccountFrames.NOW) == true, "the weekly window has room again")
    }

    @Test
    fun `a codex limit takes the reset of the fullest window`() = runTest(UnconfinedTestDispatcher()) {
        val codex = AccountProvider.Codex
        val w = watch(codex) {
            answer(codex.methods.listAccounts, AccountFrames.CODEX_ACCOUNTS)
            answer(codex.methods.listUsage, AccountFrames.CODEX_USAGE)
        }
        w.event("agent_error", """"message":"Codex reached its usage limit","code":-32603,"data":{"errorKind":"quota_exhausted"},"providerCode":"provider_quota_exceeded"""")

        assertEquals(codex, w.limit?.provider)
        assertEquals("weekly", w.limit?.window)
        assertEquals(AccountFrames.WEEKLY_RESET, w.limit?.resetsAt)
        assertEquals(emptyList(), w.limit?.alternatives)
    }

    @Test
    fun `an antigravity limit brings its own reset`() = runTest(UnconfinedTestDispatcher()) {
        val w = watch(AccountProvider.Antigravity)
        w.event(
            "agent_error",
            """"message":"Antigravity reached its usage limit","code":-32603,"data":{"errorKind":"quota_exhausted","agent":"antigravity","resetsAt":1798396800000},"providerCode":"provider_quota_exceeded"""",
        )

        assertEquals(AccountFrames.RESET, w.limit?.resetsAt)
        assertNull(w.limit?.window)
        assertEquals(listOf("Work", "Spare"), w.limit?.alternatives?.map { it.name })
    }

    @Test
    fun `another failure is no limit and a new prompt ends one`() = runTest(UnconfinedTestDispatcher()) {
        val w = watch()
        w.event("agent_error", """"message":"Bad request","code":-32603,"providerCode":"provider_request_rejected"""")
        assertNull(w.limit)

        w.event("prompt_complete", """"stopReason":"error","turnId":"t1","error":{"message":"You reached your session limit","code":-32603,"providerCode":"provider_session_limit"}""")
        assertEquals("Personal", w.limit?.account?.name)

        w.event("user_prompt", """"turnId":"t2","content":[{"type":"text","text":"go on"}]""")
        assertNull(w.limit)
    }

    @Test
    fun `a chat opened while another phone moves it offers no second move`() = runTest(UnconfinedTestDispatcher()) {
        val m = AccountProvider.Claude.methods
        val stopped = LastTurnError(StopReason("error"), "Claude 5-hour limit reached", -32603, "provider_quota_exceeded")
        val w = watch {
            answer(m.listAccounts, AccountFrames.accounts(chats = """"${Fixtures.CHAT}":"${AccountFrames.WORK}""""))
            on(WsRequestType.GetSessionPayloadTail) {
                WsResult.Ok(MaterializedSessionPayload(SessionPayloadMetadata(chat, messageCount = 0, lastSeq = 1, lastTurnError = stopped), messages = emptyList()))
            }
        }

        assertEquals("5-hour", w.limit?.window)
        assertNull(w.limit?.account, "Work has used 71%, so it is not the one that ran out")
        assertEquals(emptyList(), w.limit?.alternatives?.map { it.name })
        assertTrue(w.limit?.over(AccountFrames.NOW) == false, "Personal is still full, and the agent may run on it")
    }

    @Test
    fun `an agent that started before the default changed ran out of the old one`() = runTest(UnconfinedTestDispatcher()) {
        val m = AccountProvider.Claude.methods
        val w = watch { answer(m.listAccounts, AccountFrames.accounts(default = AccountFrames.WORK.value)) }
        w.event("user_prompt", """"turnId":"t1","content":[{"type":"text","text":"go"}]""")
        w.event("agent_error", """"message":"Claude 5-hour limit reached","code":-32603,"providerCode":"provider_quota_exceeded"""")

        assertEquals("Personal", w.limit?.account?.name)
        assertEquals(AccountFrames.RESET, w.limit?.resetsAt)
        assertEquals(listOf("Work", "Spare"), w.limit?.alternatives?.map { it.name })
    }

    @Test
    fun `no account is named when two others are full and the chosen one has room`() = runTest(UnconfinedTestDispatcher()) {
        val m = AccountProvider.Claude.methods
        val w = watch {
            answer(m.listAccounts, AccountFrames.accounts(default = AccountFrames.WORK.value))
            answer(m.listUsage, AccountFrames.CLAUDE_USAGE.replace(""""percent":12.0,"resetsAt":null""", """"percent":100.0,"resetsAt":"2026-12-27T18:40:00Z""""))
        }
        w.event("user_prompt", """"turnId":"t1","content":[{"type":"text","text":"go"}]""")
        w.event("agent_error", """"message":"Claude 5-hour limit reached","code":-32603,"providerCode":"provider_quota_exceeded"""")

        assertEquals("5-hour", w.limit?.window)
        assertNull(w.limit?.account, "Work has used 71%, and Personal and Spare are both full")
        assertEquals(emptyList(), w.limit?.alternatives?.map { it.name })
    }

    @Test
    fun `a limit is over when every window started again`() = runTest(UnconfinedTestDispatcher()) {
        val codex = AccountProvider.Codex
        val w = watch(codex) {
            answer(codex.methods.listAccounts, AccountFrames.CODEX_ACCOUNTS)
            answer(codex.methods.listUsage, AccountFrames.CODEX_USAGE.replace("2026-12-27T18:40", "2026-12-26T18:40").replace("2026-12-31", "2026-12-24"))
        }
        w.event("agent_error", """"message":"Codex reached its usage limit","code":-32603,"providerCode":"provider_quota_exceeded"""")

        assertEquals("Default", w.limit?.account?.name)
        assertNull(w.limit?.resetsAt)
        assertTrue(w.limit?.over(AccountFrames.NOW) == true)
    }

    @Test
    fun `a snapshot with a later turn ends a limit that was only heard`() = runTest(UnconfinedTestDispatcher()) {
        val w = watch()
        w.event("user_prompt", """"turnId":"t1","content":[{"type":"text","text":"go"}]""")
        w.event("usage_update", """"used":20000,"size":200000,"limitReached":{"status":"rejected","resetsAt":1798396800,"kind":"five_hour","percent":100.0,"overageInUse":false}""")
        assertEquals("Personal", w.limit?.account?.name)

        val snapshot = Fixtures.snapshot(Fixtures.SNAPSHOT)
        w.host.link.stream(Fixtures.CHAT).push(SessionUpdate.Reset(snapshot, snapshot.events.map { it.decode() }))
        runCurrent()

        assertNull(w.limit)
    }

    @Test
    fun `a chat whose own account is out goes on with the others`() = runTest(UnconfinedTestDispatcher()) {
        val m = AccountProvider.Claude.methods
        val w = watch {
            answer(m.listAccounts, AccountFrames.accounts(chats = """"${Fixtures.CHAT}":"${AccountFrames.WORK}""""))
            answer(m.listUsage, AccountFrames.CLAUDE_USAGE.replace(""""percent":71.0""", """"percent":100.0"""))
        }
        w.event("agent_error", """"message":"Claude 5-hour limit reached","code":-32603,"providerCode":"provider_quota_exceeded"""")

        assertEquals("Work", w.limit?.account?.name)
        assertEquals(listOf("Spare"), w.limit?.alternatives?.map { it.name })
    }

    @Test
    fun `an account whose window starts again joins the others while the card is up`() = runTest(UnconfinedTestDispatcher()) {
        val w = watch(clock = { AccountFrames.NOW + testScheduler.currentTime }) {
            answer(AccountProvider.Claude.methods.listUsage, AccountFrames.CLAUDE_USAGE.replace(""""percent":71.0""", """"percent":100.0"""))
        }
        w.event("agent_error", """"message":"Claude 5-hour limit reached","code":-32603,"providerCode":"provider_quota_exceeded"""")
        assertEquals(listOf("Spare"), w.limit?.alternatives?.map { it.name })

        advanceTimeBy(AccountFrames.RESET - AccountFrames.NOW)
        runCurrent()

        assertEquals(listOf("Work", "Spare"), w.limit?.alternatives?.map { it.name })
    }

    @Test
    fun `an older host still has the limit without its accounts`() = runTest(UnconfinedTestDispatcher()) {
        val w = watch { refuse(AccountProvider.Claude.methods.listAccounts.type, "not_implemented", "unknown request type") }
        w.event("agent_error", """"message":"Claude 5-hour limit reached","code":-32603,"providerCode":"provider_quota_exceeded"""")

        assertEquals(ChatLimit(AccountProvider.Claude, account = null, window = "5-hour", resetsAt = null), w.limit)
    }

    @Test
    fun `a continue the computer promised shows until it is cancelled`() = runTest(UnconfinedTestDispatcher()) {
        val w = watch()
        w.event("agent_error", """"message":"Claude 5-hour limit reached","code":-32603,"providerCode":"provider_quota_exceeded"""")
        assertNull(w.limit?.resumeAt)

        w.event("claude_limit_action", """"projectId":"fixture-proj-a","action":"resume_scheduled","at":1798396800000""")
        assertEquals(AccountFrames.RESET, w.limit?.resumeAt)
        w.event("claude_limit_action", """"projectId":"fixture-proj-a","action":"resume_cancelled"""")
        assertNull(w.limit?.resumeAt)
    }
}
