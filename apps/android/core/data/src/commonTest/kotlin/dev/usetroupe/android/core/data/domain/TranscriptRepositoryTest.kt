package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.cache.CachedEvent
import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.SessionCursorReply
import dev.usetroupe.android.core.model.SessionId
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
import kotlinx.coroutines.CoroutineStart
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
    private val chat = SessionId(Fixtures.CHAT)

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
    fun `a cached chat of a computer that is away shows without waiting for it`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val cache = FakeTranscriptCache()
        cache.chats[chat.value] = cache.cachedChat(chat.value, lastSeq = 10, epoch = "e1")
        cache.events[chat.value] = mutableListOf(
            CachedEvent(10, WsCodec.encodeServerFrame(Fixtures.wire(Fixtures.MESSAGE_CHUNK)).toString()),
        )
        link.respond(WsRequestType.GetSessionPayloadTail, Fixtures.history(Fixtures.HISTORY_TAIL))
        val back = link.hold(WsRequestType.GetSessionPayloadTail)
        val repo = TranscriptRepository(link, "host-fixture", backgroundScope, cache, compute = UnconfinedTestDispatcher(testScheduler))

        val opening = async { repo.open(chat, hostAway = true) }
        runCurrent()

        assertTrue(opening.isCompleted)
        val view = opening.await()
        assertEquals("chunk-1 t=0s", (view.value.items.single() as TranscriptItem.AssistantText).text)
        assertEquals(0, link.subscribeCount)

        back.complete(Unit)
        runCurrent()
        assertEquals(62L, view.value.lastSeq)
        assertEquals(1, link.subscribeCount)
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
    fun `a chat shorter than a page has nothing older to load`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.GetSessionPayloadTail, Fixtures.history(Fixtures.HISTORY_WHOLE))
        val repo = TranscriptRepository(link, "host-fixture", backgroundScope, compute = UnconfinedTestDispatcher(testScheduler))
        repo.open(chat)
        runCurrent()

        assertFalse(repo.observe(chat)!!.value.canLoadOlder)
        assertEquals(OlderResult.NoMore, repo.older(chat))
        assertTrue(link.callsOf(WsRequestType.GetSessionPayloadBefore).isEmpty())
    }

    @Test
    fun `a short page that starts inside a turn is not the start of the chat`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.GetSessionPayloadTail, Fixtures.history(Fixtures.HISTORY_TAIL))
        link.respond(WsRequestType.GetSessionPayloadBefore, Fixtures.history(Fixtures.HISTORY_BEFORE_LAST))
        val repo = TranscriptRepository(link, "host-fixture", backgroundScope, compute = UnconfinedTestDispatcher(testScheduler))
        repo.open(chat)
        runCurrent()

        assertTrue(repo.observe(chat)!!.value.canLoadOlder)
        assertEquals(OlderResult.Loaded(1), repo.older(chat))
        assertFalse(repo.observe(chat)!!.value.canLoadOlder)
    }

    @Test
    fun `a chat this phone stored the end of opens whole`() = runTest(UnconfinedTestDispatcher()) {
        fun event(seq: Long, type: String, more: String) = CachedEvent(
            seq,
            WsCodec.encodeServerFrame(
                Fixtures.wire("""{"sid":"${chat.value}","seq":$seq,"type":"$type","payload":{"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}",$more}}"""),
            ).toString(),
        )
        val epoch = "e07754a6-7529-42cf-9d37-1f82a4298cc2"
        val link = FakeHostLink()
        link.respond(WsRequestType.GetSessionPayloadTail, Fixtures.history(Fixtures.HISTORY_WHOLE))
        val cache = FakeTranscriptCache()
        cache.chats[chat.value] = cache.cachedChat(chat.value, lastSeq = 70, epoch = epoch)
        // The end of the answer, which the page has whole, and an event the log does not keep.
        cache.events[chat.value] = mutableListOf(
            event(60, "message_chunk", """"role":"agent","content":{"type":"text","text":" answer"}"""),
            event(70, "agent_working", """"working":true"""),
        )
        val repo = TranscriptRepository(link, "host-fixture", backgroundScope, cache, compute = UnconfinedTestDispatcher(testScheduler))

        val model = repo.open(chat).value
        runCurrent()

        assertEquals(listOf("user:seq-3", "snapshot:agent:55"), model.items.map { it.key })
        assertFalse(model.fromCache)
        assertFalse(model.canLoadOlder)
        assertEquals(SessionCursor(epoch, 70, 0), link.subscribeCursor)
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
        assertNull(repo.observe(SessionId("other")))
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

    private val epoch = "e07754a6-7529-42cf-9d37-1f82a4298cc2"

    /** The host's log of the chat ends at [seq]. */
    private fun FakeHostLink.logEndsAt(seq: Long, epoch: String = this@TranscriptRepositoryTest.epoch) =
        respond(WsRequestType.GetSessionCursor, SessionCursorReply(chat, watermark = seq, logEpoch = epoch))

    private fun FakeHostLink.tails() = callsOf(WsRequestType.GetSessionPayloadTail).size

    @Test
    fun `a chat closed lately opens again before the host answers and resumes where it stopped`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.GetSessionPayloadTail, Fixtures.history(Fixtures.HISTORY_TAIL))
        link.logEndsAt(64)
        val repo = TranscriptRepository(link, "host-fixture", backgroundScope, compute = UnconfinedTestDispatcher(testScheduler))
        repo.open(chat)
        link.stream(chat.value).event(chunkAt(63, "after the tail"))
        val left = repo.observe(chat)!!.value
        repo.close(chat)
        val answer = link.hold(WsRequestType.GetSessionCursor)

        val reopened = async(start = CoroutineStart.UNDISPATCHED) { repo.open(chat) }

        assertTrue(reopened.isCompleted)
        assertEquals(left.copy(catchingUp = true), reopened.await().value)
        assertEquals(1, link.subscribeCount)

        answer.complete(Unit)
        runCurrent()
        assertEquals(1, link.tails())
        assertEquals(2, link.subscribeCount)
        assertEquals(SessionCursor(epoch, 63, 0), link.subscribeCursor)
        assertTrue(reopened.await().value.catchingUp, "the host has not answered yet")
        link.stream(chat.value).event(chunkAt(64, " and what it missed"))
        assertEquals("after the tail and what it missed", (reopened.await().value.items.last() as TranscriptItem.AssistantText).text)
        link.stream(chat.value).push(SessionUpdate.CaughtUp(emptyList()))
        assertFalse(reopened.await().value.catchingUp)
    }

    @Test
    fun `a permission that ended while its chat was closed is not asked again`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.GetSessionPayloadTail, Fixtures.history(Fixtures.HISTORY_TAIL))
        link.logEndsAt(70)
        val repo = TranscriptRepository(link, "host-fixture", backgroundScope, compute = UnconfinedTestDispatcher(testScheduler))
        repo.open(chat)
        link.stream(chat.value).event(Fixtures.at(Fixtures.PERMISSION_REQUEST.replace(""""seq":9""", """"seq":70""")))
        assertEquals("perm-fixture", repo.observe(chat)!!.value.pendingPermissions.single().requestId)
        repo.close(chat)

        val model = repo.open(chat)
        runCurrent()
        assertEquals("perm-fixture", model.value.pendingPermissions.single().requestId, "it may still wait: the host has not said")

        link.stream(chat.value).push(SessionUpdate.CaughtUp(emptyList()))
        assertTrue(model.value.pendingPermissions.isEmpty())
    }

    @Test
    fun `a chat that missed too much or got a new log loads a page behind what it shows`() = runTest(UnconfinedTestDispatcher()) {
        for ((seq, log) in listOf(62 + TranscriptRepository.RESUME_LIMIT + 1 to epoch, 62L to "another-log")) {
            val link = FakeHostLink()
            link.respond(WsRequestType.GetSessionPayloadTail, Fixtures.history(Fixtures.HISTORY_TAIL))
            link.logEndsAt(seq, log)
            val repo = TranscriptRepository(link, "host-fixture", backgroundScope, compute = UnconfinedTestDispatcher(testScheduler))
            repo.open(chat)
            repo.close(chat)
            val page = link.hold(WsRequestType.GetSessionPayloadTail)

            val model = repo.open(chat)

            assertEquals(4, model.value.items.size)
            assertEquals(2, link.tails())
            assertEquals(1, link.subscribeCount)
            page.complete(Unit)
            runCurrent()
            assertEquals(2, link.subscribeCount)
            assertTrue(model.value.catchingUp, "the page may be older than the newest message")
            link.stream(chat.value).push(SessionUpdate.CaughtUp(emptyList()))
            assertFalse(model.value.catchingUp)
        }
    }

    @Test
    fun `a reload and a chat that never loaded open from the host`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.failWith(WsRequestType.GetSessionPayloadTail, RequestFailure.NotConnected)
        val repo = TranscriptRepository(link, "host-fixture", backgroundScope, compute = UnconfinedTestDispatcher(testScheduler))
        repo.open(chat)
        repo.close(chat)
        link.respond(WsRequestType.GetSessionPayloadTail, Fixtures.history(Fixtures.HISTORY_TAIL))

        assertEquals(4, repo.open(chat).value.items.size)
        repo.close(chat, keep = false)
        repo.open(chat)

        assertEquals(3, link.tails())
    }

    @Test
    fun `only the chats closed last keep their messages`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.GetSessionPayloadTail, Fixtures.history(Fixtures.HISTORY_TAIL))
        link.logEndsAt(62)
        val repo = TranscriptRepository(link, "host-fixture", backgroundScope, compute = UnconfinedTestDispatcher(testScheduler))
        val chats = (0..TranscriptRepository.RECENT_CHATS).map { SessionId("chat-$it") }
        for (id in chats) {
            repo.open(id)
            repo.close(id)
        }
        val before = link.tails()

        repo.open(chats.last())
        assertEquals(before, link.tails())
        repo.open(chats.first())
        assertEquals(before + 1, link.tails())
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
