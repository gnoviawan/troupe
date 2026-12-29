package dev.usetroupe.android.ui

import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import dev.usetroupe.android.core.data.domain.ProjectsState
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.nav.AppStateStore
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import dev.usetroupe.android.nav.SeenComputer
import java.io.File
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** What the phone keeps of each computer, so that a page has its size before the computer speaks. */
@OptIn(ExperimentalCoroutinesApi::class)
class SeenComputersTest {
    @get:Rule
    val main = MainDispatcherRule()

    @get:Rule
    val folder = TemporaryFolder()

    @Test
    fun theShowSheetKnowsTheFullestOfTheComputersOnThePhone() = runTest(main.dispatcher) {
        val kept = InMemoryLastPlaceStore()
        kept.saveSeenComputers(mapOf(Fixtures.HOST_B to SeenComputer(projects = 14), "removed" to SeenComputer(projects = 40)))
        val saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio"), Fixtures.host(Fixtures.HOST_B, "Laptop"))
        val shell = ShellViewModel(FakeSessions(FakeWorkspace()), FakeHostsPort(saved = saved), kept, clock = { Fixtures.NOW })
        backgroundScope.launch { shell.state.collect {} }
        runCurrent()

        assertEquals(14, shell.state.value.mostProjects)
        val here = Fixtures.projects.projects.count { !it.archived }
        assertEquals(mapOf(Fixtures.HOST_A to SeenComputer(projects = here), Fixtures.HOST_B to SeenComputer(projects = 14)), kept.seenComputers())
    }

    @Test
    fun aListThatIsNotThereYetIsNotAnEmptyOne() = runTest(main.dispatcher) {
        val kept = InMemoryLastPlaceStore()
        kept.saveSeenComputers(mapOf(Fixtures.HOST_A to SeenComputer(projects = 9)))
        val ws = FakeWorkspace(projects = ProjectsState())
        val shell = ShellViewModel(FakeSessions(ws), FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio"))), kept, clock = { Fixtures.NOW })
        backgroundScope.launch { shell.state.collect {} }
        runCurrent()
        assertEquals(9, shell.state.value.mostProjects)
    }

    @Test
    fun theyAreThereAfterTheAppWasClosed() = runTest(main.dispatcher) {
        val file = File(folder.root, "app_state.preferences_pb")
        val seen = mapOf("a" to SeenComputer(projects = 3, saysWhatChatsAsk = true), "b" to SeenComputer(projects = 14))
        val store = PreferenceDataStoreFactory.create(scope = backgroundScope) { file }
        AppStateStore(store).saveSeenComputers(seen)
        assertEquals(seen, AppStateStore(store).seenComputers())
    }
}
