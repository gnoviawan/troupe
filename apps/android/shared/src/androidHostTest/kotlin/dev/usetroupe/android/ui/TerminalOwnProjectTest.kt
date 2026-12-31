package dev.usetroupe.android.ui

import dev.usetroupe.android.core.terminal.TerminalStatus
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.feature.projects.shell.HostEntry
import dev.usetroupe.android.feature.projects.shell.HostLink
import dev.usetroupe.android.feature.projects.shell.ProjectEntry
import dev.usetroupe.android.feature.projects.shell.ScopeLink
import dev.usetroupe.android.feature.projects.shell.ShellUiState
import dev.usetroupe.android.feature.projects.terminal.SessionSheet
import dev.usetroupe.android.feature.projects.terminal.SnapshotsEvent
import dev.usetroupe.android.feature.projects.terminal.TerminalListEvent
import dev.usetroupe.android.feature.projects.terminal.TerminalSessionEvent
import dev.usetroupe.android.terminal.InMemoryTerminalNotes
import java.util.Locale
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.datetime.TimeZone
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Rule
import org.junit.Test

/** A terminal that is on screen while another project is chosen belongs to its own project, and so does what is done with it. */
@OptIn(ExperimentalCoroutinesApi::class)
class TerminalOwnProjectTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val alpha = ProjectEntry(id = "p-alpha", name = "alpha-app")
    private val beta = ProjectEntry(id = "p-beta", name = "beta-app")
    private val shell = MutableStateFlow(ShellUiState(project = alpha, host = HostEntry(id = "host-a", name = "Studio")))
    private val hub = FakeTerminalHub()
    private val notes = InMemoryTerminalNotes()
    private val sessions = FakeSessions(FakeWorkspace())
    private val nav = mutableListOf<TerminalNav>()

    private fun TestScope.vm(): TerminalViewModel {
        val vm = TerminalViewModel(sessions, FakeTerminalPort(hub), notes, shell, clock = { NOW }, zone = TimeZone.UTC, locale = Locale.UK)
        backgroundScope.launch { vm.list.collect {} }
        backgroundScope.launch { vm.session.collect {} }
        backgroundScope.launch { vm.snapshots.collect {} }
        backgroundScope.launch { vm.nav.collect { nav += it } }
        runCurrent()
        return vm
    }

    private fun TestScope.open(vm: TerminalViewModel, name: String = "") {
        vm.onList(TerminalListEvent.NewTerminal)
        vm.onList(TerminalListEvent.NewName(name))
        vm.onList(TerminalListEvent.NewOpen)
        runCurrent()
    }

    private fun link(state: ScopeLink) {
        shell.value = shell.value.copy(link = HostLink(state))
    }

    private suspend fun names(project: ProjectEntry) = notes.load(sessions.activeHostId.value!!, project.id).names

    private suspend fun commands(project: ProjectEntry) =
        notes.load(sessions.activeHostId.value!!, project.id).history.map { it.command }

    /** "dev server" of alpha is on screen, and beta is the project of the header. */
    private fun TestScope.openInAlphaThenChooseBeta(): TerminalViewModel {
        val vm = vm()
        open(vm, "dev server")
        vm.show("terminal-1")
        runCurrent()
        shell.value = shell.value.copy(project = beta)
        runCurrent()
        return vm
    }

    private fun TestScope.on(vm: TerminalViewModel, event: TerminalSessionEvent) {
        vm.onSession(event)
        runCurrent()
    }

    @Test
    fun itsNameStaysAndARenameGoesToItsOwnProject() = runTest(main.dispatcher) {
        val vm = openInAlphaThenChooseBeta()
        assertEquals("dev server", vm.session.value?.name)

        on(vm, TerminalSessionEvent.StartRename)
        assertEquals(SessionSheet.Rename("dev server"), vm.session.value?.sheet)
        on(vm, TerminalSessionEvent.RenameDraft("api"))
        on(vm, TerminalSessionEvent.RenameSave)
        assertEquals("api", vm.session.value?.name)
        assertEquals(mapOf("terminal-1" to "api"), names(alpha))
        assertEquals(emptyMap<String, String>(), names(beta))

        shell.value = shell.value.copy(project = alpha)
        runCurrent()
        assertEquals(listOf("api"), vm.list.value.rows.map { it.name })
    }

    @Test
    fun whatIsTypedIsOfferedAgainOnlyInItsOwnProject() = runTest(main.dispatcher) {
        val vm = openInAlphaThenChooseBeta()
        vm.onSession(TerminalSessionEvent.Input("bun test\r"))
        vm.onSession(TerminalSessionEvent.Input("rm -r build\r"))
        runCurrent()
        assertEquals(listOf("rm -r build", "bun test"), commands(alpha))
        assertEquals(emptyList<String>(), commands(beta))
        on(vm, TerminalSessionEvent.ShowHistory)
        assertEquals(listOf("rm -r build", "bun test"), (vm.session.value?.sheet as SessionSheet.History).commands.map { it.command })

        vm.onList(TerminalListEvent.NewTerminal)
        assertEquals(emptyList<String>(), vm.list.value.newTerminal?.recent)
    }

    @Test
    fun aRestartKeepsItsNameInItsOwnProject() = runTest(main.dispatcher) {
        val vm = openInAlphaThenChooseBeta()
        hub.handle("terminal-1").screen.value = screen("terminal-1", status = TerminalStatus.Exited(1, null))
        runCurrent()
        on(vm, TerminalSessionEvent.Restart)
        assertEquals(TerminalNav.ReplaceSession("terminal-2"), nav.last())
        assertEquals(mapOf("terminal-2" to "dev server"), names(alpha))
        assertEquals(emptyMap<String, String>(), names(beta))
    }

    @Test
    fun aClosedOneLeavesItsOwnProject() = runTest(main.dispatcher) {
        val vm = openInAlphaThenChooseBeta()
        on(vm, TerminalSessionEvent.ConfirmClose)
        assertEquals(emptyMap<String, String>(), names(alpha))
    }

    @Test
    fun awayNothingIsRestoredAndNothingStarts() = runTest(main.dispatcher) {
        val vm = vm()
        open(vm, "dev server")
        vm.onSnapshots(SnapshotsEvent.StartSave)
        vm.onSnapshots(SnapshotsEvent.Save)
        runCurrent()
        link(ScopeLink.Offline)
        runCurrent()

        vm.onSnapshots(SnapshotsEvent.Restore(vm.snapshots.value.snapshots.single().id))
        vm.openHere(cwd = "/work/alpha-app")
        runCurrent()
        assertFalse(hub.handle("terminal-1").killed)
        assertEquals(1, hub.spawned.size)
        assertEquals("Studio is not connected.", vm.list.value.toast?.text)
    }

    private companion object {
        /** 2026-12-20 12:00 UTC. */
        const val NOW = 1_797_768_000_000L
    }
}
