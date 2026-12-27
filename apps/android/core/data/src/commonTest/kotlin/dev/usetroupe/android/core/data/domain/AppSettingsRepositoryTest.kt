package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.model.StoreReadReply
import dev.usetroupe.android.core.model.StoreWatchState
import dev.usetroupe.android.core.model.StoreWritePayload
import dev.usetroupe.android.core.model.StoreWriteReply
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.model.WsWatchName
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonNull
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

@OptIn(ExperimentalCoroutinesApi::class)
class AppSettingsRepositoryTest {
    private val stored = Fixtures.json("""{"_version":3,"data":{"uiScale":1.1,"openUiCards":false}}""")
    private val on = Fixtures.json("""{"_version":3,"data":{"uiScale":1.1,"openUiCards":true}}""")

    @Test
    fun `cards are off until the settings say on and follow another device`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val settings = AppSettingsRepository(link, backgroundScope)
        val watch = link.watchFlow(WsWatchName.Store, APP_SETTINGS_STORE_KEY)
        runCurrent()

        assertFalse(settings.loaded.value, "off is only the default until the computer answers")
        watch.emit(WatchUpdate.Store(StoreWatchState(exists = false)))
        assertFalse(settings.cards.value)
        assertTrue(settings.loaded.value)
        watch.emit(WatchUpdate.Store(StoreWatchState(exists = true, value = on)))
        assertTrue(settings.cards.value)
        watch.emit(WatchUpdate.Store(StoreWatchState(exists = true, value = stored)))
        assertFalse(settings.cards.value)
    }

    @Test
    fun `turning cards on keeps every other setting`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.StoreRead, StoreReadReply(stored, revision = 9))
        link.respond(WsRequestType.StoreWrite, StoreWriteReply(revision = 10, value = on, merged = false))
        val settings = AppSettingsRepository(link, backgroundScope)

        assertTrue(settings.setCards(true))

        assertEquals(StoreWritePayload(APP_SETTINGS_STORE_KEY, on, baseRevision = 9), link.callsOf(WsRequestType.StoreWrite).single().payload)
        assertTrue(settings.cards.value)
    }

    @Test
    fun `a host with no settings yet gets the first one`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.StoreRead, StoreReadReply(JsonNull, revision = 0))
        link.respond(WsRequestType.StoreWrite, StoreWriteReply(revision = 1))
        val settings = AppSettingsRepository(link, backgroundScope)

        assertTrue(settings.setCards(true))

        val first = Fixtures.json("""{"_version":1,"data":{"openUiCards":true}}""")
        assertEquals(StoreWritePayload(APP_SETTINGS_STORE_KEY, first, baseRevision = 0), link.callsOf(WsRequestType.StoreWrite).single().payload)
        assertTrue(settings.cards.value)
    }

    @Test
    fun `a change the host does not save goes back`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.StoreRead, StoreReadReply(stored, revision = 9))
        link.refuse(WsRequestType.StoreWrite, "STORE_WRITE_FAILED")
        val settings = AppSettingsRepository(link, backgroundScope)

        assertFalse(settings.setCards(true))
        assertFalse(settings.cards.value)
    }
}
