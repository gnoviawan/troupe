package dev.usetroupe.android.core.data.db

import dev.usetroupe.android.core.data.randomUuid
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertTrue
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeoutOrNull
import platform.Foundation.NSFileManager
import platform.Foundation.NSTemporaryDirectory

/**
 * The on-disk database on the SQLite of iOS, which the app opens with a connection pool (the
 * shared tests use the in-memory one): rows survive a reopen, a host delete cascades, and a
 * failed transaction rolls back, and a reader does not wait for a writer.
 */
class IosTroupeDbTest {
    private val directory = NSTemporaryDirectory() + "troupe-db-" + randomUuid()

    @AfterTest
    fun tearDown() {
        NSFileManager.defaultManager.removeItemAtPath(directory, error = null)
    }

    private fun host(id: String) = HostEntity(
        hostId = id,
        name = "Studio",
        routesJson = "[]",
        publicSpki = "spki-a",
        fingerprint = "fp-a",
        e2eeOnly = false,
        lastRouteByNetwork = "{}",
        addedAt = 1,
        lastSeenAt = 2,
        archived = false,
    )

    private fun openFresh(): TroupeDb {
        NSFileManager.defaultManager.createDirectoryAtPath(directory, withIntermediateDirectories = true, attributes = null, error = null)
        return TroupeDb.open(directory)
    }

    @Test
    fun rows_survive_a_reopen() = runBlocking {
        val first = openFresh()
        first.hostDao().insert(host("host-a"))
        first.close()
        assertTrue(NSFileManager.defaultManager.fileExistsAtPath("$directory/${TroupeDb.NAME}"))

        val second = TroupeDb.open(directory)
        try {
            assertEquals("Studio", second.hostDao().find("host-a")?.name)
            assertEquals(1, second.hostDao().count())
        } finally {
            second.close()
        }
    }
    @Test
    fun deleting_a_host_cascades_to_its_rows() = runBlocking {
        val db = openFresh()
        try {
            db.hostDao().insert(host("host-a"))
            db.sessionCursorDao().upsert(SessionCursorEntity("host-a", "sess-1", logEpoch = "e1", lastSeq = 4, updatedAt = 5))
            assertEquals(1, db.sessionCursorDao().forHost("host-a").size)
            db.hostDao().delete("host-a")
            assertEquals(0, db.sessionCursorDao().forHost("host-a").size)
        } finally {
            db.close()
        }
    }

    @Test
    fun a_reader_sees_what_was_there_while_another_connection_writes() = runBlocking {
        val db = openFresh()
        try {
            db.hostDao().insert(host("host-a"))
            val written = CompletableDeferred<Unit>()
            val read = CompletableDeferred<Unit>()
            val writing = launch(Dispatchers.Default) {
                db.withTransaction {
                    db.hostDao().insert(host("host-b"))
                    written.complete(Unit)
                    read.await()
                }
            }
            written.await()
            // The timeout is around the wait alone. Room could take one around its query for its own, and try again without end.
            val counting = async(Dispatchers.Default) { db.hostDao().count() }
            val seen = withTimeoutOrNull(10_000) { counting.await() }
            read.complete(Unit)
            writing.join()
            assertEquals(1, seen, "a reader has to answer before the writer is done")
            assertEquals(2, db.hostDao().count())
            assertTrue(NSFileManager.defaultManager.fileExistsAtPath("$directory/${TroupeDb.NAME}-wal"))
        } finally {
            db.close()
        }
    }

    @Test
    fun a_failed_transaction_rolls_back() = runBlocking {
        val db = openFresh()
        try {
            assertFailsWith<IllegalStateException> {
                db.withTransaction {
                    db.hostDao().insert(host("host-a"))
                    error("abort")
                }
            }
            assertEquals(0, db.hostDao().count())
        } finally {
            db.close()
        }
    }
}
