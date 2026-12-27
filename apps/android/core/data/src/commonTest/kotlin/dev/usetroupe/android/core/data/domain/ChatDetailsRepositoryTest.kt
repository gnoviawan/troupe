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

    private fun delta(body: String) = Fixtures.watch(
        """{"type":"watch","watch":"chat_details","scope":"","revision":{"hostEpoch":"e","n":2},"delta":$body}""",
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

        watch.emit(
            state(
                """{"sessions":{"a":{"ask":{"kind":"permission","requestId":"perm-1","agentId":"ag-1","tool":"execute",""" +
                    """"text":"rm -rf dist","cut":true,"options":[{"optionId":"yes","name":"Allow once","kind":"allow_once"}],""" +
                    """"count":2,"since":1798390000000},"later":{"x":1}},""" +
                    """"b":{"failure":{"text":"Usage limit reached. Resets 18:40.","code":null}}}}""",
            ),
        )
        runCurrent()
        val yes = PermissionOption("yes", "Allow once", PermissionOptionKind.AllowOnce)
        val ask = ChatAsk(
            kind = ChatAskKind.Permission,
            requestId = "perm-1",
            agentId = AgentId("ag-1"),
            tool = ToolKind("execute"),
            text = "rm -rf dist",
            cut = true,
            options = listOf(yes),
            count = 2,
            since = 1_798_390_000_000,
        )
        assertEquals(
            mapOf(SessionId("a") to ChatDetail(ask = ask), SessionId("b") to ChatDetail(failure = ChatFailure("Usage limit reached. Resets 18:40."))),
            repo.details.value,
        )
        assertEquals(yes, ask.allowOption)
        assertNull(ask.rejectOption)

        watch.emit(delta("""{"sessionId":"a","ask":null,"step":null,"failure":null,"last":{"text":"Draft is in CHANGELOG.md","files":6}}"""))
        watch.emit(delta("""{"sessionId":"b","ask":null,"step":null,"failure":null,"last":null}"""))
        runCurrent()
        assertEquals(mapOf(SessionId("a") to ChatDetail(last = ChatLastMessage("Draft is in CHANGELOG.md", 6))), repo.details.value)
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
}
