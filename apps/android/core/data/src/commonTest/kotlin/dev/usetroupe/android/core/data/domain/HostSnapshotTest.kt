package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsWatchName
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

/** The chat list this phone keeps: it is there before the computer answers, and the computer always wins. */
class HostSnapshotTest : PlatformTest() {
    private class Kept(var snapshot: HostSnapshot? = null) : HostSnapshots {
        var saves = 0
        override suspend fun load(hostId: String): HostSnapshot? = snapshot
        override suspend fun save(hostId: String, snapshot: HostSnapshot) {
            saves++
            this.snapshot = snapshot
        }
    }

    private val archived = SidebarLayout(mapOf("sess-b9ac9edb" to ChatPlace(archivedAt = 1_795_449_270_000)))
    private val snapshot = HostSnapshot(Fixtures.sessions(Fixtures.LIST_SESSIONS), Fixtures.projects(Fixtures.PROJECTS_STATE), archived)

    @Test
    fun `a kept list shows before the host answers with its archive`() = runTest(UnconfinedTestDispatcher()) {
        val domain = HostDomain(FakeHostLink(), backgroundScope, "host-fixture", snapshots = Kept(snapshot))
        runCurrent()

        assertTrue(domain.chats.loaded.value)
        assertFalse(domain.chats.live.value)
        assertEquals(listOf("Proj A", "Proj C"), domain.projects.state.value.projects.map { it.name })
        assertEquals(
            listOf("sess-da8ce08a" to false, "sess-b9ac9edb" to true),
            domain.chats.chats.value.map { it.id.value to it.archived },
        )
    }

    @Test
    fun `the host replaces a kept list and is kept in its place`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val kept = Kept(snapshot)
        val domain = HostDomain(link, backgroundScope, "host-fixture", snapshots = kept)
        runCurrent()
        assertEquals(0, kept.saves)

        link.watchFlow(WsWatchName.Projects).emit(WatchUpdate.Projects(Fixtures.projects(Fixtures.PROJECTS_STATE)))
        val one = Fixtures.sessions(Fixtures.LIST_SESSIONS).take(1)
        link.watchFlow(WsWatchName.ChatHistory).emit(WatchUpdate.ChatHistoryState(one))
        link.watchFlow(WsWatchName.ChatActivity).emit(WatchUpdate.ChatActivity(Fixtures.activity("""{"sessions":{}}""")))
        runCurrent()

        assertTrue(domain.chats.live.value)
        assertEquals(listOf("sess-da8ce08a"), domain.chats.chats.value.map { it.id.value })
        assertEquals(1, kept.saves)
        assertEquals(one, kept.snapshot?.sessions)
    }

    @Test
    fun `nothing kept leaves the list not loaded`() = runTest(UnconfinedTestDispatcher()) {
        val kept = Kept()
        val domain = HostDomain(FakeHostLink(), backgroundScope, "host-fixture", snapshots = kept)
        runCurrent()

        assertFalse(domain.chats.loaded.value)
        assertFalse(domain.projects.state.value.loaded)
        assertNull(kept.snapshot)
    }

    @Test
    fun `a snapshot survives being written and read`() {
        val text = TroupeJson.encodeToString(HostSnapshot.serializer(), snapshot)
        assertEquals(snapshot, TroupeJson.decodeFromString(HostSnapshot.serializer(), text))
    }
}
