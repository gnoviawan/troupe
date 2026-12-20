package dev.usetroupe.android.core.data.db

import dev.usetroupe.android.core.data.randomUuid
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue
import kotlinx.coroutines.runBlocking
import platform.Foundation.NSFileManager
import platform.Foundation.NSTemporaryDirectory

/** The on-disk database on the bundled SQLite: rows survive a close and reopen. */
class IosTroupeDbTest {
    private val directory = NSTemporaryDirectory() + "troupe-db-" + randomUuid()

    @AfterTest
    fun tearDown() {
        NSFileManager.defaultManager.removeItemAtPath(directory, error = null)
    }

    @Test
    fun rows_survive_a_reopen() = runBlocking {
        NSFileManager.defaultManager.createDirectoryAtPath(directory, withIntermediateDirectories = true, attributes = null, error = null)
        val first = TroupeDb.open(directory)
        first.hostDao().insert(
            HostEntity(
                hostId = "host-a",
                name = "Studio",
                routesJson = "[]",
                publicSpki = "spki-a",
                fingerprint = "fp-a",
                e2eeOnly = false,
                lastRouteByNetwork = "{}",
                addedAt = 1,
                lastSeenAt = 2,
                archived = false,
            ),
        )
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
}
