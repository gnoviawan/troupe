package dev.usetroupe.android.core.data.db

import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

/** The Room layer on Robolectric: schema, queries, ordering and the cascade on host delete. */
@RunWith(RobolectricTestRunner::class)
class TroupeDbTest {
    private lateinit var db: TroupeDb

    @Before
    fun setUp() {
        db = TroupeDb.inMemory(RuntimeEnvironment.getApplication())
    }

    @After
    fun tearDown() {
        db.close()
    }

    private fun host(hostId: String, name: String, archived: Boolean = false) =
        HostEntity(
            hostId = hostId,
            name = name,
            routesJson = "[]",
            publicSpki = "spki-$hostId",
            fingerprint = "fp-$hostId",
            e2eeOnly = false,
            lastRouteByNetwork = "{}",
            addedAt = 1_700_000_000_000,
            lastSeenAt = 1_700_000_000_000,
            archived = archived,
        )

    @Test
    fun hostsRoundTripThroughTheDao() = runBlocking {
        db.hostDao().insert(host("host-a", "Studio Mac"))

        val stored = db.hostDao().find("host-a")

        assertEquals("Studio Mac", stored?.name)
        assertEquals("spki-host-a", stored?.publicSpki)
        assertEquals(1_700_000_000_000, stored?.addedAt)
        assertEquals(1, db.hostDao().count())
    }

    @Test
    fun observeActiveHidesArchivedHosts() = runBlocking {
        db.hostDao().insert(host("host-a", "Alpha"))
        db.hostDao().insert(host("host-b", "Beta", archived = true))

        val active = db.hostDao().observeActive().first()

        assertEquals(listOf("host-a"), active.map { it.hostId })
    }

    @Test
    fun archivingAndUnarchivingMovesAHostBetweenGroups() = runBlocking {
        db.hostDao().insert(host("host-a", "Alpha"))

        db.hostDao().setArchived("host-a", true)
        assertTrue(db.hostDao().observeActive().first().isEmpty())

        db.hostDao().setArchived("host-a", false)
        assertEquals(1, db.hostDao().observeActive().first().size)
    }

    @Test
    fun updateKeepsTheRowAndWritesTheNewValues() = runBlocking {
        db.hostDao().insert(host("host-a", "Old name"))

        db.hostDao().update(host("host-a", "New name"))

        assertEquals("New name", db.hostDao().find("host-a")?.name)
        assertEquals(1, db.hostDao().count())
    }

    @Test
    fun lastRouteAndLastSeenUpdatesLand() = runBlocking {
        db.hostDao().insert(host("host-a", "Alpha"))

        db.hostDao().updateLastRouteByNetwork("host-a", """{"wifi":"https://studio.local"}""")
        db.hostDao().updateLastSeen("host-a", 1_800_000_000_000)

        val stored = db.hostDao().find("host-a")
        assertEquals("""{"wifi":"https://studio.local"}""", stored?.lastRouteByNetwork)
        assertEquals(1_800_000_000_000, stored?.lastSeenAt)
    }

    @Test
    fun aCredentialUpsertsOverTheSameHost() = runBlocking {
        db.hostDao().insert(host("host-a", "Alpha"))
        val first = HostCredentialEntity("host-a", byteArrayOf(1, 2, 3), "device-1", "view-only", 10)
        db.hostCredentialDao().upsert(first)

        db.hostCredentialDao().upsert(
            HostCredentialEntity("host-a", byteArrayOf(4, 5), "device-2", "full-control", 20)
        )

        val stored = checkNotNull(db.hostCredentialDao().find("host-a"))
        assertEquals("device-2", stored.deviceId)
        assertEquals("full-control", stored.access)
        assertEquals(listOf("host-a"), db.hostCredentialDao().enrolledHostIds())
    }

    @Test
    fun deletingAHostCascadesToCredentialsChatsAndTranscripts() = runBlocking {
        db.hostDao().insert(host("host-a", "Alpha"))
        db.hostCredentialDao().upsert(
            HostCredentialEntity("host-a", byteArrayOf(1), null, "view-only", 1)
        )
        db.chatCacheDao().upsert(chat("host-a", "session-1"))
        db.transcriptCacheDao().upsertAll(listOf(event("host-a", "session-1", 1)))

        db.hostDao().delete("host-a")

        assertNull(db.hostCredentialDao().find("host-a"))
        assertEquals(0, db.chatCacheDao().countForHost("host-a"))
        assertEquals(0, db.transcriptCacheDao().count("host-a", "session-1"))
    }

    @Test
    fun chatsListNewestFirstAndUpsertInPlace() = runBlocking {
        db.hostDao().insert(host("host-a", "Alpha"))
        db.chatCacheDao().upsertAll(
            listOf(chat("host-a", "session-1", updatedAt = 10), chat("host-a", "session-2", updatedAt = 20))
        )

        db.chatCacheDao().upsert(chat("host-a", "session-1", title = "Renamed", updatedAt = 30))

        val chats = db.chatCacheDao().observeForHost("host-a").first()
        assertEquals(listOf("session-1", "session-2"), chats.map { it.sessionId })
        assertEquals("Renamed", chats.first().title)
        assertEquals(2, db.chatCacheDao().countForHost("host-a"))
    }

    @Test
    fun transcriptReadsOldestFirstAndPrunesToTheWindow() = runBlocking {
        db.hostDao().insert(host("host-a", "Alpha"))
        db.chatCacheDao().upsert(chat("host-a", "session-1"))
        db.transcriptCacheDao().upsertAll((1L..5L).map { event("host-a", "session-1", it) })

        db.transcriptCacheDao().prune("host-a", "session-1", keep = 3)

        assertEquals(3, db.transcriptCacheDao().count("host-a", "session-1"))
        val newest = db.transcriptCacheDao().newest("host-a", "session-1", limit = 10)
        assertEquals(listOf(3L, 4L, 5L), newest.map { it.seq })
        assertEquals(3, db.transcriptCacheDao().observeNewest("host-a", "session-1", limit = 10).first().size)
    }

    @Test
    fun reInsertingTheSameEventReplacesIt() = runBlocking {
        db.hostDao().insert(host("host-a", "Alpha"))
        db.transcriptCacheDao().upsertAll(listOf(event("host-a", "session-1", 1, """{"v":1}""")))

        db.transcriptCacheDao().upsertAll(listOf(event("host-a", "session-1", 1, """{"v":2}""")))

        val stored = db.transcriptCacheDao().newest("host-a", "session-1", limit = 10).single()
        assertEquals("""{"v":2}""", stored.eventJson)
    }

    private fun chat(hostId: String, sessionId: String, title: String = "Chat", updatedAt: Long = 1) =
        ChatCacheEntity(
            hostId = hostId,
            sessionId = sessionId,
            projectId = "project-1",
            title = title,
            agentId = "agent-1",
            updatedAt = updatedAt,
            lastSeq = 0,
            epoch = null,
            unread = 0,
            status = "idle",
        )

    private fun event(
        hostId: String,
        sessionId: String,
        seq: Long,
        eventJson: String = """{"seq":$seq}""",
    ) = TranscriptCacheEntity(
        hostId = hostId,
        sessionId = sessionId,
        seq = seq,
        eventJson = eventJson,
        recordedAt = 1,
    )
}
