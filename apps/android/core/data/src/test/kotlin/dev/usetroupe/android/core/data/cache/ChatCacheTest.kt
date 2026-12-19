package dev.usetroupe.android.core.data.cache

import dev.usetroupe.android.core.data.db.HostEntity
import dev.usetroupe.android.core.data.db.TroupeDb
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

/** The offline chat cache: chat rows, the bounded transcript window and idempotent appends. */
@RunWith(RobolectricTestRunner::class)
class ChatCacheTest {
    private lateinit var db: TroupeDb
    private lateinit var cache: ChatCache

    @Before
    fun setUp() {
        db = TroupeDb.inMemory(RuntimeEnvironment.getApplication())
        cache = ChatCache(db, clock = { 1_700_000_000_000 })
        runBlocking {
            db.hostDao().insert(
                HostEntity(
                    hostId = "host-a",
                    name = "Studio Mac",
                    routesJson = "[]",
                    publicSpki = "spki",
                    fingerprint = "fp",
                    e2eeOnly = false,
                    lastRouteByNetwork = "{}",
                    addedAt = 1,
                    lastSeenAt = 1,
                    archived = false,
                )
            )
        }
    }

    @After
    fun tearDown() {
        db.close()
    }

    @Test
    fun aSavedChatComesBackNewestFirst() = runBlocking {
        cache.saveChat(chat("session-1", "First", updatedAt = 10))
        cache.saveChat(chat("session-2", "Second", updatedAt = 20))

        val chats = cache.observeChats("host-a").first()

        assertEquals(listOf("session-2", "session-1"), chats.map { it.sessionId })
        assertEquals("Second", chats.first().title)
        assertEquals(0, chats.first().unread)
        assertEquals("idle", chats.first().status)
    }

    @Test
    fun savingTheSameChatUpdatesItInPlace() = runBlocking {
        cache.saveChat(chat("session-1", "First", updatedAt = 10))
        cache.saveChat(chat("session-1", "Renamed", updatedAt = 30, lastSeq = 12, unread = 2))

        val stored = checkNotNull(cache.findChat("host-a", "session-1"))
        assertEquals("Renamed", stored.title)
        assertEquals(12L, stored.lastSeq)
        assertEquals(2, stored.unread)
        assertEquals(1, db.chatCacheDao().countForHost("host-a"))
    }

    @Test
    fun appendedEventsStayInSeqOrderAndTheWindowDropsTheOldest() = runBlocking {
        cache.saveChat(chat("session-1", "Chat"))

        cache.appendEvents(
            "host-a",
            "session-1",
            (1L..5L).map { CachedEvent(it, """{"seq":$it}""") },
            keep = 3,
        )

        val events = cache.recentEvents("host-a", "session-1")
        assertEquals(listOf(3L, 4L, 5L), events.map { it.seq })
        assertEquals("""{"seq":5}""", events.last().eventJson)
        assertEquals(listOf(3L, 4L, 5L), cache.observeTranscript("host-a", "session-1").first().map { it.seq })
    }

    @Test
    fun appendingTheSameEventTwiceDoesNotDuplicateIt() = runBlocking {
        cache.saveChat(chat("session-1", "Chat"))

        cache.appendEvents("host-a", "session-1", listOf(CachedEvent(1, """{"v":1}""")))
        cache.appendEvents("host-a", "session-1", listOf(CachedEvent(1, """{"v":2}""")))

        val events = cache.recentEvents("host-a", "session-1")
        assertEquals(1, events.size)
        assertEquals("""{"v":2}""", events.single().eventJson)
    }

    @Test
    fun deletingAChatRemovesItsTranscriptToo() = runBlocking {
        cache.saveChat(chat("session-1", "Chat"))
        cache.appendEvents("host-a", "session-1", listOf(CachedEvent(1, "{}")))

        cache.deleteChat("host-a", "session-1")

        assertNull(cache.findChat("host-a", "session-1"))
        assertEquals(0, db.transcriptCacheDao().count("host-a", "session-1"))
    }

    private fun chat(
        sessionId: String,
        title: String,
        updatedAt: Long = 1,
        lastSeq: Long = 0,
        unread: Int = 0,
    ) = CachedChat(
        hostId = "host-a",
        sessionId = sessionId,
        projectId = "project-1",
        title = title,
        agentId = "agent-1",
        updatedAt = updatedAt,
        lastSeq = lastSeq,
        epoch = "epoch-1",
        unread = unread,
        status = "idle",
    )
}
