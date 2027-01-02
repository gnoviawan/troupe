package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.WsRequestType
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonPrimitive

/**
 * A chat the host already runs opens with its composer controls: the history page carries the
 * session's models, modes and config options (`session_payload/controls.rs`), and the reopen path
 * that seeds them on a cold chat never runs for a live one. A control the chat already holds wins
 * over the page (`session-controls.ts` `resolveReopenControls`).
 */
class HistoryControlsTest : PlatformTest() {
    private val chat = SessionId(Fixtures.CHAT)
    private val agent = AgentId(Fixtures.AGENT)

    private val modes =
        """{"currentModeId":"default","availableModes":[{"id":"default","name":"Default"},{"id":"plan","name":"Plan"}]}"""

    private val tailWithControls = Fixtures.HISTORY_TAIL.replace(
        "\"switches\":[]",
        "\"configOptions\":${Fixtures.CONFIG_OPTIONS},\"modes\":$modes,\"controlsSeq\":3,\"switches\":[]",
    )

    @Test
    fun `a running chat's history page seeds its models and effort and modes`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.GetSessionPayloadTail, Fixtures.history(tailWithControls))
        val domain = HostDomain(link, backgroundScope, "host-fixture")

        domain.transcript.open(chat)
        runCurrent()

        val controls = domain.picker.controlsFor(chat).value
        assertEquals(agent, controls.agentId)
        assertEquals(listOf("opus-5-5" to "Opus 5.5", "sonnet-5-5" to "Sonnet 5.5"), controls.modelChoices)
        assertEquals("opus-5-5", controls.currentModelId)
        assertEquals(JsonPrimitive("high"), controls.thoughtLevelOption?.currentValue)
        assertEquals("default", controls.currentModeId)
        assertEquals(listOf("default", "plan"), controls.modes?.availableModes?.map { it.id })
    }

    @Test
    fun `a control the chat already holds wins over the page`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.GetSessionPayloadTail, Fixtures.history(tailWithControls))
        val domain = HostDomain(link, backgroundScope, "host-fixture")
        val held = Fixtures.configOptions(Fixtures.CONFIG_OPTIONS.replace("\"currentValue\":\"opus-5-5\"", "\"currentValue\":\"sonnet-5-5\""))
        domain.picker.seed(chat, agent, configOptions = held)

        domain.transcript.open(chat)
        runCurrent()

        val controls = domain.picker.controlsFor(chat).value
        assertEquals("sonnet-5-5", controls.currentModelId)
        assertEquals("default", controls.currentModeId)
    }
}
