package dev.usetroupe.android.ui

import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.feature.projects.shell.HostLink
import dev.usetroupe.android.feature.projects.shell.ScopeLink
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import dev.usetroupe.android.session.LinkState
import java.time.LocalDateTime
import java.time.ZoneOffset
import java.util.Locale
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.datetime.TimeZone
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test

/** What the header of the tabs says about the link and the branch, as time goes by. */
@OptIn(ExperimentalCoroutinesApi::class)
class ShownLinkTest {
    @get:Rule
    val main = MainDispatcherRule()

    private fun TestScope.shell(sessions: FakeSessions) =
        ShellViewModel(sessions, FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio"))), InMemoryLastPlaceStore(), clock = { Fixtures.NOW })
            .also { vm -> backgroundScope.launch { vm.state.collect {} } }

    @Test
    fun aDropIsSaidAfterASecondAndIsOfflineAfterThirty() = runTest(main.dispatcher) {
        val sessions = FakeSessions(FakeWorkspace())
        val vm = shell(sessions)
        runCurrent()
        assertEquals(HostLink(ScopeLink.Online), vm.state.value.link)

        sessions.setLink(LinkState.Reconnecting(1))
        advanceTimeBy(900)
        assertEquals("a short drop is not said", ScopeLink.Online, vm.state.value.link.state)
        advanceTimeBy(200)
        assertEquals(HostLink(ScopeLink.Reconnecting), vm.state.value.link)
        sessions.setLink(LinkState.Reconnecting(2))
        advanceTimeBy(29_000)
        assertEquals("a new attempt does not start the count again", ScopeLink.Offline, vm.state.value.link.state)
        assertNotNull(vm.state.value.link.since)

        sessions.setLink(LinkState.Connected(write = true))
        runCurrent()
        assertEquals(HostLink(ScopeLink.Online), vm.state.value.link)
    }

    @Test
    fun aComputerThatWasNeverReachedIsConnectingUntilItIsOffline() = runTest(main.dispatcher) {
        val vm = shell(FakeSessions(FakeWorkspace(), LinkState.Reconnecting(1)))
        advanceTimeBy(5_000)
        assertEquals(HostLink(ScopeLink.Connecting), vm.state.value.link)
        advanceTimeBy(26_000)
        assertEquals(ScopeLink.Offline, vm.state.value.link.state)
    }

    @Test
    fun aPhoneThatIsNotAllowedIsNotOffline() = runTest(main.dispatcher) {
        val sessions = FakeSessions(FakeWorkspace(), LinkState.PolicyOff)
        val vm = shell(sessions)
        runCurrent()
        assertEquals(HostLink(ScopeLink.NotAllowed), vm.state.value.link)
        sessions.setLink(LinkState.Pending("1234"))
        runCurrent()
        assertEquals(HostLink(ScopeLink.NeedsYou), vm.state.value.link)
    }

    @Test
    fun theBranchIsTheActiveProjectsAndStaysWhileTheComputerIsAway() = runTest(main.dispatcher) {
        val sessions = FakeSessions(FakeWorkspace())
        val vm = shell(sessions)
        runCurrent()
        assertEquals("main", vm.state.value.branch)
        sessions.setLink(LinkState.Reconnecting(1))
        advanceTimeBy(31_000)
        assertEquals("main", vm.state.value.branch)
    }

    @Test
    fun theBranchIsReadAgainWhenAPageShows() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val vm = shell(FakeSessions(ws))
        runCurrent()
        ws.files.branch = "feature"
        vm.tick()
        runCurrent()
        assertEquals("feature", vm.state.value.branch)
    }

    @Test
    fun theBranchIsStillThereWhenTheAppComesBackToAComputerThatIsAway() = runTest(main.dispatcher) {
        val sessions = FakeSessions(FakeWorkspace())
        val vm = ShellViewModel(sessions, FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio"))), InMemoryLastPlaceStore(), clock = { Fixtures.NOW })
        val onScreen = backgroundScope.launch { vm.state.collect {} }
        runCurrent()
        onScreen.cancel()
        advanceTimeBy(60_000)
        sessions.setLink(LinkState.Reconnecting(1))
        backgroundScope.launch { vm.state.collect {} }
        runCurrent()
        assertEquals("main", vm.state.value.branch)
    }

    @Test
    fun aFolderWithoutGitHasNoBranch() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { files.isRepo = false }
        val vm = shell(FakeSessions(ws))
        runCurrent()
        assertNull(vm.state.value.branch)
    }

    @Test
    fun sinceIsATimeTodayAndADayBefore() {
        fun at(day: Int, hour: Int) = LocalDateTime.of(2026, 12, day, hour, 2).toInstant(ZoneOffset.UTC).toEpochMilli()
        fun label(day: Int, hour: Int) = sinceLabel(at(day, hour), nowMs = at(19, 20), zone = TimeZone.UTC, locale = Locale.UK)
        assertEquals("14:02", label(19, 14))
        assertEquals("yesterday", label(18, 14))
        assertEquals("12 Dec", label(12, 14))
    }
}
