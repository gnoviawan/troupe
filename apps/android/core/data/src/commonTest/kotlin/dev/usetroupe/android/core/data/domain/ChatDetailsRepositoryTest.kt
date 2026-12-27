package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.ChatAsk
import dev.usetroupe.android.core.model.ChatAskKind
import dev.usetroupe.android.core.model.ChatDetail
import dev.usetroupe.android.core.model.ChatFailure
import dev.usetroupe.android.core.model.ChatLastMessage
import dev.usetroupe.android.core.model.ChatStep
import dev.usetroupe.android.core.model.PermissionOption
import dev.usetroupe.android.core.model.PermissionOptionKind
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.ToolKind
import dev.usetroupe.android.core.model.WsWatchName
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

@OptIn(ExperimentalCoroutinesApi::class)
class ChatDetailsRepositoryTest : PlatformTest() {
    private fun state(body: String) = Fixtures.watch(
        """{"type":"watch","watch":"chat_details","scope":"","revision":{"hostEpoch":"e","n":1},"reset":true,"state":$body}""",
    )

    @Test
    fun `the watch runs only while someone listens and forgets when it stops`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val watch = link.watchFlow(WsWatchName.ChatDetails)
        val repo = ChatDetailsRepository(link, backgroundScope)
        runCurrent()
        assertEquals(0, watch.subscriptionCount.value)

        val home = launch { repo.details.collect {} }
        runCurrent()
        assertEquals(1, watch.subscriptionCount.value)
        watch.emit(state("""{"sessions":{"a":{"step":{"text":"Running the test suite"}}}}"""))
        runCurrent()
        assertEquals(mapOf(SessionId("a") to ChatDetail(step = ChatStep("Running the test suite"))), repo.details.value)

        home.cancel()
        advanceTimeBy(5_001)
        runCurrent()
        assertEquals(0, watch.subscriptionCount.value)
        assertEquals(emptyMap(), repo.details.value)
    }

    @Test
    fun `a state fills the details and a delta replaces or removes one chat`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val watch = link.watchFlow(WsWatchName.ChatDetails)
        val repo = ChatDetailsRepository(link, backgroundScope)
        backgroundScope.launch { repo.details.collect {} }
        runCurrent()

        watch.emit(Fixtures.watch(HOST_STATE))
        runCurrent()
        val allow = PermissionOption("allow", "Allow once", PermissionOptionKind.AllowOnce)
        val reject = PermissionOption("reject", "Reject", PermissionOptionKind.RejectOnce)
        val approval = ChatAsk(
            kind = ChatAskKind.Permission,
            requestId = "perm-fixture",
            agentId = AgentId("agent-fixture"),
            tool = ToolKind.Execute,
            text = "rm -rf dist .turbo && bun run build",
            cut = false,
            options = listOf(allow, reject),
            count = 1,
            since = 1_798_390_000_000,
        )
        val state = mapOf(
            SessionId("sess-approval") to ChatDetail(ask = approval, step = ChatStep("Build the web bundle", since = 1_798_389_990_000)),
            SessionId("sess-failed") to
                ChatDetail(failure = ChatFailure("Usage limit reached. Resets 18:40.", "provider_quota_exceeded")),
            SessionId("sess-finished") to ChatDetail(last = ChatLastMessage("Draft is in CHANGELOG.md", 6)),
        )
        assertEquals(state, repo.details.value)
        assertEquals(allow, approval.allowOption)
        assertEquals(reject, approval.rejectOption)

        val chat = SessionId("sess-fixture")
        watch.emit(Fixtures.watch(HOST_DELTA_STEP))
        runCurrent()
        assertEquals(
            state + (chat to ChatDetail(step = ChatStep("Running the test suite", ToolKind.Execute, 1_798_390_000_000))),
            repo.details.value,
        )

        watch.emit(Fixtures.watch(HOST_DELTA_QUESTION))
        runCurrent()
        val question = ChatAsk(
            kind = ChatAskKind.Question,
            requestId = "question-fixture",
            agentId = AgentId("agent-fixture"),
            text = "Which region should the preview run in?",
            count = 2,
            since = 1_798_390_000_000,
        )
        assertEquals(state + (chat to ChatDetail(ask = question)), repo.details.value)
        assertNull(question.allowOption)

        watch.emit(Fixtures.watch(HOST_DELTA_NOTHING))
        runCurrent()
        assertEquals(state, repo.details.value)
    }

    @Test
    fun `an older computer sends nothing and the details stay empty`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val repo = ChatDetailsRepository(link, backgroundScope)
        val seen = mutableListOf<Map<SessionId, ChatDetail>>()
        backgroundScope.launch { repo.details.collect { seen += it } }
        runCurrent()

        assertEquals(listOf(emptyMap()), seen)
    }

    /** `crates/troupe-protocol/fixtures/handwritten.json`, the four `chat_details` frames as the host writes them. */
    private companion object {
        const val HOST_STATE =
            """{"type":"watch","watch":"chat_details","scope":"","revision":{"hostEpoch":"0e9b7a52-6c1f-4f0e-9a53-3f1f1f2b7c11","n":1},""" +
                """"reset":true,"state":{"sessions":{"sess-approval":{"ask":{"kind":"permission","requestId":"perm-fixture",""" +
                """"agentId":"agent-fixture","tool":"execute","text":"rm -rf dist .turbo && bun run build","cut":false,""" +
                """"options":[{"optionId":"allow","name":"Allow once","kind":"allow_once"},""" +
                """{"optionId":"reject","name":"Reject","kind":"reject_once"}],"count":1,"since":1798390000000},""" +
                """"step":{"text":"Build the web bundle","tool":null,"since":1798389990000},"failure":null,"last":null},""" +
                """"sess-failed":{"ask":null,"step":null,"failure":{"text":"Usage limit reached. Resets 18:40.",""" +
                """"code":"provider_quota_exceeded"},"last":null},""" +
                """"sess-finished":{"ask":null,"step":null,"failure":null,"last":{"text":"Draft is in CHANGELOG.md","files":6}}}}}"""

        const val DELTA =
            """{"type":"watch","watch":"chat_details","scope":"","revision":{"hostEpoch":"0e9b7a52-6c1f-4f0e-9a53-3f1f1f2b7c11","n":2},"""

        const val HOST_DELTA_STEP = DELTA +
            """"delta":{"sessionId":"sess-fixture","ask":null,"step":{"text":"Running the test suite","tool":"execute",""" +
            """"since":1798390000000},"failure":null,"last":null}}"""

        const val HOST_DELTA_QUESTION = DELTA +
            """"delta":{"sessionId":"sess-fixture","ask":{"kind":"question","requestId":"question-fixture","agentId":"agent-fixture",""" +
            """"tool":null,"text":"Which region should the preview run in?","cut":false,"options":null,"count":2,"since":1798390000000},""" +
            """"step":null,"failure":null,"last":null}}"""

        const val HOST_DELTA_NOTHING = DELTA +
            """"delta":{"sessionId":"sess-fixture","ask":null,"step":null,"failure":null,"last":null}}"""
    }
}
