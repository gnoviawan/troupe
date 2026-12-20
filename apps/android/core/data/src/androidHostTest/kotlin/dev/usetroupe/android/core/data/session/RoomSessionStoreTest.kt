package dev.usetroupe.android.core.data.session

import dev.usetroupe.android.core.data.db.HostEntity
import dev.usetroupe.android.core.data.db.TroupeDb
import dev.usetroupe.android.core.data.db.open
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

/** Cursors and the command journal in Room, including across a closed and reopened database. */
@RunWith(RobolectricTestRunner::class)
class RoomSessionStoreTest {
    private val context = RuntimeEnvironment.getApplication()
    private lateinit var db: TroupeDb
    private var now = 1_700_000_000_000L

    @Before
    fun setUp() {
        context.deleteDatabase(TroupeDb.NAME)
        db = TroupeDb.open(context)
        runBlocking { db.hostDao().insert(host("host-a")) }
    }

    @After
    fun tearDown() {
        db.close()
        context.deleteDatabase(TroupeDb.NAME)
    }

    private fun host(hostId: String) = HostEntity(
        hostId = hostId,
        name = "Studio",
        routesJson = "[]",
        publicSpki = "spki-$hostId",
        fingerprint = "",
        e2eeOnly = false,
        lastRouteByNetwork = "{}",
        addedAt = 0,
        lastSeenAt = 0,
    )

    private fun store() = RoomSessionStore(db) { now }

    private fun command(id: String, createdAt: Long, hostId: String = "host-a") =
        JournaledCommand(hostId, id, "send_prompt", """{"turnId":"$id"}""", "sess-1", createdAt)

    @Test
    fun cursorsRoundTripAndUpdateInPlace() = runBlocking {
        val store = store()
        store.saveCursor(StoredCursor("host-a", "sess-1", "e1", 3))
        store.saveCursor(StoredCursor("host-a", "sess-1", "e1", 9))

        assertEquals(StoredCursor("host-a", "sess-1", "e1", 9), store.cursor("host-a", "sess-1"))
        store.deleteCursor("host-a", "sess-1")
        assertNull(store.cursor("host-a", "sess-1"))
    }

    @Test
    fun aCursorForAnUnknownHostIsDroppedNotACrash() = runBlocking {
        store().saveCursor(StoredCursor("host-gone", "sess-1", "e1", 3))

        assertNull(store().cursor("host-gone", "sess-1"))
    }

    @Test
    fun theJournalKeepsIssueOrderAndForgetsSettledAndExpiredCommands() = runBlocking {
        val store = store()
        store.addCommand(command("turn-2", createdAt = 200))
        store.addCommand(command("turn-1", createdAt = 100))
        store.addCommand(command("turn-3", createdAt = 300))

        assertEquals(listOf("turn-1", "turn-2", "turn-3"), store.journal("host-a").map { it.commandId })
        store.removeCommand("host-a", "turn-2")
        store.pruneCommands(beforeMs = 150)
        assertEquals(listOf("turn-3"), store.journal("host-a").map { it.commandId })
        store.clearJournal("host-a")
        assertTrue(store.journal("host-a").isEmpty())
    }

    @Test
    fun theJournalAndCursorsSurviveAReopenedDatabase() = runBlocking {
        store().addCommand(command("turn-1", createdAt = 100))
        store().saveCursor(StoredCursor("host-a", "sess-1", "e1", 5))
        db.close()

        // A new process opens the same file.
        db = TroupeDb.open(context)

        assertEquals(listOf(command("turn-1", createdAt = 100)), store().journal("host-a"))
        assertEquals(5L, store().cursor("host-a", "sess-1")?.lastSeq)
    }

    @Test
    fun removingTheHostCascadesToItsSessionRows() = runBlocking {
        store().addCommand(command("turn-1", createdAt = 100))
        store().saveCursor(StoredCursor("host-a", "sess-1", "e1", 5))

        db.hostDao().delete("host-a")

        assertTrue(store().journal("host-a").isEmpty())
        assertNull(store().cursor("host-a", "sess-1"))
    }
}
