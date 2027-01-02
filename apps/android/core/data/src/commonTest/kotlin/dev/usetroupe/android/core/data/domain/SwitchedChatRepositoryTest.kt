package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.ChunkRole
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.MaterializedAgentSwitch
import dev.usetroupe.android.core.model.MaterializedChatMessage
import dev.usetroupe.android.core.model.MaterializedSessionPayload
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionPayloadBeforeRequest
import dev.usetroupe.android.core.model.SessionPayloadMetadata
import dev.usetroupe.android.core.model.SessionPayloadTailRequest
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.net.ws.WsResult
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

/** Opening a chat that switched agents draws the session it continues above it, page by page. */
class SwitchedChatRepositoryTest : PlatformTest() {
    private val source = SessionId("sess-source")
    private val target = SessionId("sess-target")

    private fun message(id: String, role: ChunkRole, seq: Long) =
        MaterializedChatMessage(id, role, listOf(ContentBlock.Text("$id text")), streaming = false, timestamp = seq, seq = seq)

    private fun page(id: SessionId, messages: List<MaterializedChatMessage>, continuedFrom: SessionId? = null, exhausted: Boolean? = null, switches: List<MaterializedAgentSwitch>? = null) =
        MaterializedSessionPayload(
            metadata = SessionPayloadMetadata(id = id, messageCount = messages.size.toLong(), lastSeq = (messages.maxOfOrNull { it.seq } ?: 0) + 1, continuedFrom = continuedFrom),
            messages = messages,
            switches = switches,
            exhausted = exhausted,
        )

    private val marker = MaterializedAgentSwitch("switch:seq-9", "fake-longrun", "fake-second", target, "summary", timestamp = 9, seq = 9)

    private fun link(tails: Map<SessionId, MaterializedSessionPayload>, befores: Map<SessionId, MaterializedSessionPayload> = emptyMap()) = FakeHostLink().apply {
        on(WsRequestType.GetSessionPayloadTail) { p ->
            val request = p as SessionPayloadTailRequest
            tails[request.sessionId]?.let { WsResult.Ok(it) } ?: WsResult.Err(WsError(WsErrorCode.NotFound, "persisted session not found"))
        }
        on(WsRequestType.GetSessionPayloadBefore) { p ->
            val request = p as SessionPayloadBeforeRequest
            befores[request.sessionId]?.let { WsResult.Ok(it) } ?: WsResult.Err(WsError(WsErrorCode.NotFound, "persisted session not found"))
        }
    }

    @Test
    fun `a short switched chat opens with the earlier session and its divider above it`() = runTest(UnconfinedTestDispatcher()) {
        val link = link(
            mapOf(
                target to page(target, listOf(message("turn:b", ChunkRole.User, 1), message("agent:b", ChunkRole.Agent, 2)), continuedFrom = source),
                source to page(source, listOf(message("turn:a", ChunkRole.User, 1), message("agent:a", ChunkRole.Agent, 2)), switches = listOf(marker)),
            ),
        )
        val repo = TranscriptRepository(link, "host", backgroundScope, compute = UnconfinedTestDispatcher(testScheduler))

        val model = repo.open(target).value
        runCurrent()

        assertEquals(
            listOf("switch-splice:sess-source:turn:a", "switch-splice:sess-source:agent:a", "turn:b", "agent:b"),
            model.items.map { it.key },
        )
        assertEquals(listOf("switch-splice:sess-source:switch:seq-9"), model.switches.map { it.key })
        assertFalse(model.canLoadOlder, "both sessions are whole")
        assertEquals(listOf(target, source), link.callsOf(WsRequestType.GetSessionPayloadTail).map { (it.payload as SessionPayloadTailRequest).sessionId })

        repo.refresh(target)
        assertEquals(model.items.map { it.key }, repo.observe(target)!!.value.items.map { it.key }, "a refresh keeps the earlier session")
        assertEquals(1, link.callsOf(WsRequestType.GetSessionPayloadTail).count { (it.payload as SessionPayloadTailRequest).sessionId == source }, "drawn once")
    }

    @Test
    fun `older goes on into the earlier session once the chat's own log is exhausted`() = runTest(UnconfinedTestDispatcher()) {
        val ownTail = (3L..52L).map { message("own:$it", if (it % 2 == 0L) ChunkRole.Agent else ChunkRole.User, it) }
        val link = link(
            tails = mapOf(
                target to page(target, ownTail, continuedFrom = source),
                source to page(source, listOf(message("turn:a", ChunkRole.User, 1)), switches = listOf(marker)),
            ),
            befores = mapOf(target to page(target, listOf(message("own:1", ChunkRole.User, 1), message("own:2", ChunkRole.Agent, 2)), exhausted = true)),
        )
        val repo = TranscriptRepository(link, "host", backgroundScope, compute = UnconfinedTestDispatcher(testScheduler))
        repo.open(target)
        runCurrent()
        assertTrue(repo.observe(target)!!.value.items.none { it.spliced }, "a full page may have older pages of its own")

        assertEquals(OlderResult.Loaded(2), repo.older(target))
        assertEquals(listOf("own:1", "own:2"), repo.observe(target)!!.value.items.take(2).map { it.key })
        assertTrue(repo.observe(target)!!.value.canLoadOlder)

        assertEquals(OlderResult.Loaded(1), repo.older(target))
        val model = repo.observe(target)!!.value
        assertEquals(listOf("switch-splice:sess-source:turn:a", "own:1", "own:2"), model.items.take(3).map { it.key })
        assertEquals(OlderResult.NoMore, repo.older(target))
    }

    @Test
    fun `a deleted earlier session ends the chain`() = runTest(UnconfinedTestDispatcher()) {
        val link = link(mapOf(target to page(target, listOf(message("turn:b", ChunkRole.User, 1)), continuedFrom = source)))
        val repo = TranscriptRepository(link, "host", backgroundScope, compute = UnconfinedTestDispatcher(testScheduler))

        val model = repo.open(target).value
        runCurrent()

        assertEquals(listOf("turn:b"), model.items.map { it.key })
        assertFalse(repo.observe(target)!!.value.canLoadOlder)
        assertEquals(OlderResult.NoMore, repo.older(target))
    }
}
