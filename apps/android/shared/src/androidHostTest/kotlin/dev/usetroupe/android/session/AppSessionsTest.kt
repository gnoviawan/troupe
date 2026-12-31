package dev.usetroupe.android.session

import dev.usetroupe.android.fakes.FakeComputers
import dev.usetroupe.android.fakes.Fixtures.HOST_A
import dev.usetroupe.android.fakes.Fixtures.HOST_B
import dev.usetroupe.android.fakes.Fixtures.NOW
import dev.usetroupe.android.fakes.NoSnapshots
import dev.usetroupe.android.feature.hosts.ReconnectEscalation.Stage
import dev.usetroupe.android.ui.ShownLink
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** The link to the shown computer, over real sessions to computers that come and go. */
@OptIn(ExperimentalCoroutinesApi::class)
class AppSessionsTest {
    private class Phone(val test: TestScope, val computers: FakeComputers) {
        val sessions = AppSessions(
            manager = computers.manager,
            cacheFor = { null },
            snapshots = NoSnapshots,
            scope = test.backgroundScope,
            clock = { NOW + test.testScheduler.currentTime },
        )
        val now: Long get() = NOW + test.testScheduler.currentTime
        val shown: ShownLink get() = sessions.shownLink.value

        fun pass(ms: Long) {
            test.advanceTimeBy(ms)
            test.runCurrent()
        }

        fun show(hostId: String) {
            computers.manager.selectHost(hostId)
            pass(1)
        }

        /** Cuts [hostId] off and says when. */
        fun cutOff(hostId: String): Long {
            computers.cutOff(hostId)
            return now.also { pass(1) }
        }
    }

    private fun phone(vararg hosts: String, body: Phone.() -> Unit) = runTest {
        val phone = Phone(this, FakeComputers(this, *hosts))
        try {
            phone.body()
        } finally {
            phone.computers.manager.close()
            phone.pass(50)
        }
    }

    private fun Phone.connectTo(hostId: String) {
        show(hostId)
        pass(2_000)
        assertTrue("$hostId is connected, but the link is $shown", shown.link is LinkState.Connected)
    }

    @Test
    fun aDropInThePocketIsNotOfflineWhenTheAppComesBack() = phone(HOST_A) {
        connectTo(HOST_A)
        val left = cutOff(HOST_A)
        pass(5_000)
        assertEquals(Stage.Reconnecting, shown.stage)

        computers.onScreen.value = false
        pass(60_000)
        val seen = mutableListOf<Stage?>()
        test.backgroundScope.launch(UnconfinedTestDispatcher(test.testScheduler)) { sessions.shownLink.collect { seen += it.stage } }
        computers.onScreen.value = true
        pass(29_000)
        assertEquals("no page over the app in the first 30 seconds", listOf(Stage.Quiet, Stage.Reconnecting), seen.distinct())

        pass(1_500)
        assertEquals("then the count is over", Stage.Offline, shown.stage)
        assertEquals("and it still says when the computer went", left, shown.since)
    }

    @Test
    fun aComputerThatDropsBehindAnotherKeepsItsOwnCount() = phone(HOST_A, HOST_B) {
        connectTo(HOST_A)
        connectTo(HOST_B)
        val left = cutOff(HOST_A)
        pass(5_000)
        assertTrue("the shown computer is still there", shown.link is LinkState.Connected)

        show(HOST_A)
        assertEquals(Stage.Reconnecting to left, shown.stage to shown.since)
        pass(24_000)
        assertEquals(Stage.Reconnecting, shown.stage)
        pass(1_500)
        assertEquals("30 seconds after it went, not after the switch", Stage.Offline to left, shown.stage to shown.since)
    }

    @Test
    fun aComputerThatWasNeverReachedLeavesTheOthersHistoryAlone() = phone(HOST_A) {
        connectTo(HOST_A)
        val left = cutOff(HOST_A)
        pass(5_000)

        show(HOST_B)
        pass(5_000)
        assertEquals("never reached, so it went nowhere", Stage.Reconnecting to null, shown.stage to shown.since)

        show(HOST_A)
        assertEquals(Stage.Reconnecting to left, shown.stage to shown.since)
    }
}
