package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.cache.CachedEvent
import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.model.WsCodec
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.SessionCursor
import dev.usetroupe.android.core.net.ws.SessionUpdate
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertSame
import kotlin.test.assertTrue
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

/**
 * Opening a chat: the cached render first, the host tail, then the live stream; `Reset` replaces,
 * `Gone` closes, older pages prepend, and the cursor is persisted when a turn ends.
 */
class TranscriptRepositoryTest : PlatformTest() {
    private val chat = dev.usetroupe.android.core.model.SessionId(Fixtures.CHAT)

    @Test
    fun `open shows the cached render and resumes from the cached cursor when the host is silent`() =
        runTest(UnconfinedTestDispatcher()) {
            val link = FakeHostLink()
            val cache = FakeTranscriptCache()
            cache.chats[chat.value] = cache.cachedChat(chat.value, lastSeq = 10, epoch = "e1")
            cache.events[chat.value] = mutableListOf(
                CachedEvent(10, WsCodec.encodeServerFrame(Fixtures.wire(Fixtures.MESSAGE_CHUNK)).toString()),
            )
            link.failWith(WsRequestType.GetSessionPayloadTail, RequestFailure.NotConnected)
            val repo = TranscriptRepository(link, "host-fixture", backgroundScope, cache, compute = UnconfinedTestDispatcher(testScheduler))

            val model = repo.open(chat).value
            runCurrent()

            assertTrue(model.fromCache)
            assertEquals(10L, model.lastSeq)
            assertEquals("e1", model.logEpoch)
            assertEquals("cached title", model.title)
            assertEquals("chunk-1 t=0s", (model.items.single() as TranscriptItem.AssistantText).text)

            // The socket is asked to replay from the cached cursor, not from scratch.
            assertEquals(SessionCursor("e1", 10, 0), link.subscribeCursor)
        }

    @Test
    fun `open fetches the tail then subscribes from its cursor and applies live events`() =
        runTest(UnconfinedTestDispatcher()) {
            val link = FakeHostLink()
            link.respond(WsRequestType.GetSessionPayloadTail, Fixtures.history(Fixtures.HISTORY_TAIL))
            val repo = TranscriptRepository(link, "host-fixture", backgroundScope, compute = UnconfinedTestDispatcher(testScheduler))
            val ends = mutableListOf<TurnEnded>()
            val endsJob = backgroundScope.launch { repo.turnEnds.toList(ends) }

            val model = repo.open(chat).value
            runCurrent()

            assertFalse(model.fromCache)
            assertEquals(62L, model.lastSeq)
            assertEquals(4, model.items.size)
            assertEquals(
                SessionCursor("e07754a6-7529-42cf-9d37-1f82a4298cc2", 62, 0),
                link.subscribeCursor,
            )

            val stream = link.stream(chat.value)
            val live = Fixtures.at(
                """{"sid":"sess-b9ac9edb","seq":63,"type":"message_chunk","payload":{"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}","role":"agent","content":{"type":"text","text":"after the tail"},"messageId":"m9"}}""",
            )
            stream.event(live)
            stream.event(Fixtures.at(Fixtures.PROMPT_COMPLETE))
            runCurrent()

            val next = repo.observe(chat)!!.value
            assertEquals(63L, next.lastSeq)
            assertEquals("after the tail", next.items.last().let { (it as TranscriptItem.AssistantText).text })
            assertEquals(listOf(TurnEnded(chat, TurnId(Fixtures.TURN))), ends)
            endsJob.cancel()
        }

    @Test
    fun `a snapshot reset replaces the transcript and moves the cursor`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.GetSessionPayloadTail, Fixtures.history(Fixtures.HISTORY_TAIL))
        val repo = TranscriptRepository(link, "host-fixture", backgroundScope, compute = UnconfinedTestDispatcher(testScheduler))
        repo.open(chat)
        runCurrent()

        val snapshot = Fixtures.snapshot(Fixtures.SNAPSHOT)
        link.stream(chat.value).push(SessionUpdate.Reset(snapshot, snapshot.events.map { it.decode() }))
        runCurrent()

        val model = repo.observe(chat)!!.value
        assertEquals(2, model.items.size)
        assertEquals("second question", (model.items[0] as TranscriptItem.UserMessage).text)
        assertEquals("recovered answer", (model.items[1] as TranscriptItem.AssistantText).text)
        assertEquals(12L, model.lastSeq)
        assertEquals("epoch-2", model.logEpoch)
    }

    @Test
    fun `gone marks the chat gone and keeps the last transcript`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.GetSessionPayloadTail, Fixtures.history(Fixtures.HISTORY_TAIL))
        val repo = TranscriptRepository(link, "host-fixture", backgroundScope, compute = UnconfinedTestDispatcher(testScheduler))
        repo.open(chat)
        runCurrent()

        link.stream(chat.value).push(SessionUpdate.Gone)
        runCurrent()

        val model = repo.observe(chat)!!.value
        assertTrue(model.gone)
        assertEquals(RunState.Idle, model.runState)
        assertEquals(4, model.items.size)
    }

    @Test
    fun `older prepends a page and stops at the start of the log`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.GetSessionPayloadTail, Fixtures.history(Fixtures.HISTORY_TAIL))
        link.respond(WsRequestType.GetSessionPayloadBefore, Fixtures.history(Fixtures.HISTORY_BEFORE_LAST))
        val repo = TranscriptRepository(link, "host-fixture", backgroundScope, compute = UnconfinedTestDispatcher(testScheduler))
        repo.open(chat)
        runCurrent()

        val result = repo.older(chat)
        runCurrent()

        assertEquals(OlderResult.Loaded(1), result)
        val model = repo.observe(chat)!!.value
        assertEquals("user:seq-3", model.items.first().key)
        assertFalse(model.hasOlder)

        val payload = link.callsOf(WsRequestType.GetSessionPayloadBefore).single().payload
            as dev.usetroupe.android.core.model.SessionPayloadBeforeRequest
        // The oldest message, not the file change at seq 6 the tail carries from before it.
        assertEquals(55L, payload.beforeSeq)
        assertEquals(
            listOf("user:seq-3", "tool:fake-edit-1", "tool:fake-edit-3", "snapshot:agent:55", "snapshot:agent:62"),
            model.items.map { it.key },
        )

        assertEquals(OlderResult.NoMore, repo.older(chat))
        assertEquals(1, link.callsOf(WsRequestType.GetSessionPayloadBefore).size)
    }

    @Test
    fun `an older page brings its tool calls in place of the bare summaries`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.GetSessionPayloadTail, Fixtures.history(Fixtures.HISTORY_TAIL))
        link.respond(WsRequestType.GetSessionPayloadBefore, Fixtures.history(Fixtures.HISTORY_BEFORE_WITH_CALLS))
        val repo = TranscriptRepository(link, "host-fixture", backgroundScope, compute = UnconfinedTestDispatcher(testScheduler))
        repo.open(chat)
        runCurrent()

        repo.older(chat)
        runCurrent()

        val expected = listOf(
            "tool:fake-edit-1", "user:seq-7", "tool:fake-edit-3", "tool:run-1", "snapshot:agent:10",
            "snapshot:agent:55", "snapshot:agent:62",
        )
        val model = repo.observe(chat)!!.value
        assertEquals(expected, model.items.map { it.key })
        val edit = model.items.first { it.key == "tool:fake-edit-3" } as TranscriptItem.ToolCall
        assertEquals("Edit src/token.ts", edit.title)
        assertFalse(edit.restored)

        // The next page starts at this page's oldest message, and a repeated page changes nothing.
        repo.older(chat)
        runCurrent()
        val asked = link.callsOf(WsRequestType.GetSessionPayloadBefore).last().payload
            as dev.usetroupe.android.core.model.SessionPayloadBeforeRequest
        assertEquals(7L, asked.beforeSeq)
        assertEquals(expected, repo.observe(chat)!!.value.items.map { it.key })
    }

    @Test
    fun `rendered events are cached and the cursor is persisted at turn end`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.GetSessionPayloadTail, Fixtures.history(Fixtures.HISTORY_TAIL))
        val cache = FakeTranscriptCache()
        cache.chats[chat.value] = cache.cachedChat(chat.value, lastSeq = 62, epoch = "e07754a6-7529-42cf-9d37-1f82a4298cc2")
        val repo = TranscriptRepository(link, "host-fixture", backgroundScope, cache, compute = UnconfinedTestDispatcher(testScheduler))
        repo.open(chat)
        runCurrent()

        link.stream(chat.value).event(
            Fixtures.at(
                """{"sid":"sess-b9ac9edb","seq":70,"type":"prompt_complete","payload":{"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}","stopReason":"end_turn","turnId":"${Fixtures.TURN}"}}""",
            ),
        )
        runCurrent()

        val cached = cache.events[chat.value].orEmpty()
        assertEquals(1, cached.size)
        assertEquals(70L, cached.single().seq)
        assertTrue(cached.single().eventJson.contains("prompt_complete"))

        val row = cache.chats[chat.value]
        assertEquals(70L, row?.lastSeq)
    }

    @Test
    fun `opening a chat saves its cached row and live events carry the clock`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.GetSessionPayloadTail, Fixtures.history(Fixtures.HISTORY_TAIL))
        val cache = FakeTranscriptCache()
        val repo = TranscriptRepository(
            link,
            "host-fixture",
            backgroundScope,
            cache,
            clock = { 5_000L },
            compute = UnconfinedTestDispatcher(testScheduler),
        )
        repo.open(chat)
        runCurrent()

        val row = cache.chats[chat.value]
        assertEquals("host-fixture", row?.hostId)
        assertEquals(62L, row?.lastSeq)
        assertEquals(5_000L, row?.updatedAt)

        link.stream(chat.value).event(
            Fixtures.at(
                """{"sid":"sess-b9ac9edb","seq":63,"type":"message_chunk","payload":{"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}","role":"agent","content":{"type":"text","text":"after the tail"},"messageId":"m9"}}""",
            ),
        )
        runCurrent()

        val live = repo.observe(chat)!!.value.items.last() as TranscriptItem.AssistantText
        assertEquals(5_000L, live.atMs)
    }

    @Test
    fun `opening the same chat twice does not subscribe twice`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.GetSessionPayloadTail, Fixtures.history(Fixtures.HISTORY_TAIL))
        val repo = TranscriptRepository(link, "host-fixture", backgroundScope, compute = UnconfinedTestDispatcher(testScheduler))

        val first = repo.open(chat)
        val second = repo.open(chat)
        runCurrent()

        assertSame(first, second)
        assertEquals(1, link.subscribeCount)
        assertNull(repo.observe(dev.usetroupe.android.core.model.SessionId("other")))
    }

    @Test
    fun `closing a chat closes its stream`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.GetSessionPayloadTail, Fixtures.history(Fixtures.HISTORY_TAIL))
        val repo = TranscriptRepository(link, "host-fixture", backgroundScope, compute = UnconfinedTestDispatcher(testScheduler))
        repo.open(chat)
        runCurrent()

        repo.close(chat)
        runCurrent()

        assertTrue(link.stream(chat.value).closed)
        assertNull(repo.observe(chat))
    }

    private fun chunkAt(seq: Long, text: String) = Fixtures.at(
        """{"sid":"sess-b9ac9edb","seq":$seq,"type":"message_chunk","payload":{"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}","role":"agent","content":{"type":"text","text":"$text"},"messageId":"m9"}}""",
    )

    @Test
    fun `live events that land while an older page loads are kept`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.GetSessionPayloadTail, Fixtures.history(Fixtures.HISTORY_TAIL))
        link.respond(WsRequestType.GetSessionPayloadBefore, Fixtures.history(Fixtures.HISTORY_BEFORE_LAST))
        val repo = TranscriptRepository(link, "host-fixture", backgroundScope, compute = UnconfinedTestDispatcher(testScheduler))
        repo.open(chat)
        runCurrent()

        val gate = link.hold(WsRequestType.GetSessionPayloadBefore)
        val older = async { repo.older(chat) }
        runCurrent()
        link.stream(chat.value).event(chunkAt(63, "after the tail"))
        runCurrent()
        gate.complete(Unit)

        assertEquals(OlderResult.Loaded(1), older.await())
        val model = repo.observe(chat)!!.value
        assertEquals("user:seq-3", model.items.first().key)
        assertEquals("after the tail", (model.items.last() as TranscriptItem.AssistantText).text)
        assertEquals(63L, model.lastSeq)
    }

    @Test
    fun `live events never wait for the cache and a burst is written in one batch`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.GetSessionPayloadTail, Fixtures.history(Fixtures.HISTORY_TAIL))
        val cache = FakeTranscriptCache()
        cache.chats[chat.value] = cache.cachedChat(chat.value, lastSeq = 62, epoch = "e07754a6-7529-42cf-9d37-1f82a4298cc2")
        val repo = TranscriptRepository(link, "host-fixture", backgroundScope, cache, compute = UnconfinedTestDispatcher(testScheduler))
        repo.open(chat)
        runCurrent()

        val gate = CompletableDeferred<Unit>()
        cache.appendGate = gate
        val stream = link.stream(chat.value)
        stream.event(chunkAt(63, "one"))
        stream.event(chunkAt(64, " two"))
        stream.event(chunkAt(65, " three"))
        runCurrent()

        // Every event is on screen while the first write is still held.
        val model = repo.observe(chat)!!.value
        assertEquals(65L, model.lastSeq)
        assertEquals("one two three", (model.items.last() as TranscriptItem.AssistantText).text)
        assertEquals(1, cache.appendCalls)

        gate.complete(Unit)
        runCurrent()

        // The two frames that queued behind the held write go in one write.
        assertEquals(2, cache.appendCalls)
        assertEquals(listOf(63L, 64L, 65L), cache.events[chat.value].orEmpty().map { it.seq })
    }
}
