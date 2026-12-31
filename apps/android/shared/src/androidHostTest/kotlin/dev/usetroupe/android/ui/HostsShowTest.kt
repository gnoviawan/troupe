package dev.usetroupe.android.ui

import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeSignIn
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.Fixtures.HOST_A
import dev.usetroupe.android.fakes.Fixtures.HOST_B
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** A tapped notification asks for a computer that takes its time. */
@OptIn(ExperimentalCoroutinesApi::class)
class HostsShowTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val sessions = FakeSessions(FakeWorkspace())
    private val hosts = FakeHostsPort(listOf(Fixtures.host(HOST_A, "Studio"), Fixtures.host(HOST_B, "Laptop")), signedIn = true)
    private val answer = CompletableDeferred<Unit>()

    private fun model() = HostsViewModel(hosts, sessions, FakeSignIn(), InMemoryLastPlaceStore(), clock = { Fixtures.NOW }).also {
        hosts.opening = { hostId ->
            answer.await()
            sessions.activeHostId.value = hostId
            sessions.workspace.value = FakeWorkspace(hostId = hostId)
        }
    }

    @Test
    fun aComputerThatAnswersTooLateDoesNotTakeTheScreen() = runTest(main.dispatcher) {
        val vm = model()
        val shown = async { vm.show(HOST_B) }
        advanceTimeBy(5_001)
        assertFalse(shown.await())
        answer.complete(Unit)
        runCurrent()
        assertEquals(HOST_A, sessions.activeHostId.value)
    }

    @Test
    fun aComputerThatAnswersInTimeIsShown() = runTest(main.dispatcher) {
        val vm = model()
        val shown = async { vm.show(HOST_B) }
        advanceTimeBy(2_000)
        answer.complete(Unit)
        assertTrue(shown.await())
        assertEquals(HOST_B, sessions.activeHostId.value)
    }
}
