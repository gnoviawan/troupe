package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.ProjectsState
import dev.usetroupe.android.core.data.domain.RenameProjectResult
import dev.usetroupe.android.core.data.domain.SetDefaultResult
import dev.usetroupe.android.core.data.workspace.AgentSkill
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.FakeWorkspaceApi
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.feature.settings.ComputerStatus
import dev.usetroupe.android.feature.settings.SettingsComputer
import dev.usetroupe.android.feature.settings.projects.ProjectsEvent
import dev.usetroupe.android.feature.settings.projects.SettingsProject
import dev.usetroupe.android.feature.settings.skills.SkillsEvent
import dev.usetroupe.android.feature.settings.skills.SkillsList
import dev.usetroupe.android.session.HostWorkspace
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** The models of Settings, Projects and Settings, Skills. */
@OptIn(ExperimentalCoroutinesApi::class)
class ComputerPagesModelsTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val studio = flowOf(SettingsComputer(Fixtures.HOST_A, "Studio", ComputerStatus.Online, inUse = true))

    @Test
    fun theProjectsAreTheComputersOnesWithTheDefaultMarked() = runTest(main.dispatcher) {
        val ws = FakeWorkspace(projects = ProjectsState())
        val vm = ProjectsViewModel(MutableStateFlow(ws), studio)
        runCurrent()
        assertNull("not known is not none", vm.state.value.projects)

        val sent = Fixtures.projects
        ws.projects.value = sent.copy(projects = sent.projects.map { if (it.id.value == "p-web") it else it.copy(archived = true) }, defaultProjectId = ProjectId("p-web"))
        runCurrent()
        assertEquals(listOf(SettingsProject("p-web", "troupe-web", "/src/troupe-web", isDefault = true)), vm.state.value.projects)
    }

    @Test
    fun aProjectIsRenamedOnTheComputerAndARefusalStaysInTheSheet() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val vm = ProjectsViewModel(MutableStateFlow(ws), studio)
        runCurrent()
        fun rename() = vm.state.value.rename

        vm.onEvent(ProjectsEvent.StartRename("p-api"))
        runCurrent()
        assertEquals("billing-api", rename()?.value)
        vm.onEvent(ProjectsEvent.NameChange("  "))
        vm.onEvent(ProjectsEvent.SaveRename)
        runCurrent()
        assertEquals("Give the project a name.", rename()?.error)

        ws.projectRenameResult = RenameProjectResult.Failed("project not found")
        vm.onEvent(ProjectsEvent.NameChange(" billing "))
        vm.onEvent(ProjectsEvent.SaveRename)
        runCurrent()
        assertEquals("project not found", rename()?.error)

        ws.projectRenameResult = RenameProjectResult.Renamed
        vm.onEvent(ProjectsEvent.SaveRename)
        runCurrent()
        assertNull(rename())
        assertEquals(listOf("p-api" to "billing", "p-api" to "billing"), ws.projectRenames)
    }

    /** The computer's answers to a rename or a new default, given one at a time. */
    private class SlowComputer(private val fake: FakeWorkspace = FakeWorkspace()) : HostWorkspace by fake {
        val renames = Channel<RenameProjectResult>()
        val defaults = Channel<SetDefaultResult>()

        override suspend fun renameProject(projectId: ProjectId, name: String) = renames.receive()

        override suspend fun setDefaultProject(projectId: ProjectId) = defaults.receive()
    }

    @Test
    fun anAnswerToARenameTheSheetOfWhichIsClosedLeavesTheNextSheetAlone() = runTest(main.dispatcher) {
        val ws = SlowComputer()
        val vm = ProjectsViewModel(MutableStateFlow(ws), studio)
        runCurrent()
        fun saveThenOpenAgain(name: String) {
            vm.onEvent(ProjectsEvent.StartRename("p-api"))
            vm.onEvent(ProjectsEvent.NameChange(name))
            vm.onEvent(ProjectsEvent.SaveRename)
            runCurrent()
            vm.onEvent(ProjectsEvent.CancelRename)
            vm.onEvent(ProjectsEvent.StartRename("p-api"))
            vm.onEvent(ProjectsEvent.NameChange("second"))
            runCurrent()
        }

        saveThenOpenAgain("first")
        ws.renames.send(RenameProjectResult.Renamed)
        runCurrent()
        assertEquals("second", vm.state.value.rename?.value)

        vm.onEvent(ProjectsEvent.CancelRename)
        saveThenOpenAgain("first")
        ws.renames.send(RenameProjectResult.Failed("project not found"))
        runCurrent()
        assertEquals("second", vm.state.value.rename?.value)
        assertNull(vm.state.value.rename?.error)
        assertEquals("said on the page", "project not found", vm.state.value.defaultError)
    }

    @Test
    fun aDefaultThatWasSavedTakesTheRefusalOfTheTapBeforeAway() = runTest(main.dispatcher) {
        val ws = SlowComputer()
        val vm = ProjectsViewModel(MutableStateFlow(ws), studio)
        runCurrent()
        repeat(2) { vm.onEvent(ProjectsEvent.MakeDefault("p-api")) }
        runCurrent()
        ws.defaults.send(SetDefaultResult.Failed("not_found", null))
        runCurrent()
        assertEquals("The computer did not save this. Try again.", vm.state.value.defaultError)
        ws.defaults.send(SetDefaultResult.Set)
        runCurrent()
        assertNull(vm.state.value.defaultError)
    }

    @Test
    fun aRefusalIsNotShownOnTheNextProjectNorOnAnotherComputer() = runTest(main.dispatcher) {
        val ws = SlowComputer()
        val workspace = MutableStateFlow<HostWorkspace?>(ws)
        val vm = ProjectsViewModel(workspace, studio)
        runCurrent()
        vm.onEvent(ProjectsEvent.MakeDefault("p-api"))
        runCurrent()
        vm.onOpened()
        ws.defaults.send(SetDefaultResult.Failed("not_found", null))
        runCurrent()
        assertNull("another project's page", vm.state.value.defaultError)

        vm.onEvent(ProjectsEvent.MakeDefault("p-api"))
        runCurrent()
        ws.defaults.send(SetDefaultResult.Failed("not_found", null))
        runCurrent()
        workspace.value = FakeWorkspace(hostId = Fixtures.HOST_B)
        runCurrent()
        assertNull("another computer", vm.state.value.defaultError)
    }

    @Test
    fun theSkillsOfTheLastComputerAreGoneBeforeTheNextOneHasSentItsProjects() = runTest(main.dispatcher) {
        val files = FakeWorkspaceApi().apply { skillList = listOf(AgentSkill("dataviz", "Charts", "global", "/s/dataviz/SKILL.md")) }
        val workspace = MutableStateFlow<HostWorkspace?>(FakeWorkspace(files = files))
        val computer = MutableStateFlow(SettingsComputer(Fixtures.HOST_A, "Studio", ComputerStatus.Online, inUse = true))
        val vm = SkillsViewModel(workspace, computer)
        val seen = mutableListOf<Pair<String?, SkillsList>>()
        backgroundScope.launch { vm.state.collect { seen += it.computer?.name to it.list } }
        runCurrent()
        assertTrue(vm.state.value.list is SkillsList.Ready)

        seen.clear()
        computer.value = SettingsComputer(Fixtures.HOST_B, "Laptop", ComputerStatus.Offline, inUse = true)
        runCurrent()
        workspace.value = FakeWorkspace(hostId = Fixtures.HOST_B, projects = ProjectsState())
        runCurrent()
        assertEquals(SkillsList.Loading, vm.state.value.list)
        assertTrue("never the skills of Studio under Laptop: $seen", seen.none { (name, list) -> name == "Laptop" && list is SkillsList.Ready })
    }

    @Test
    fun theDefaultIsChangedOnTheComputerAndARefusalIsShownUntilAnotherProjectOpens() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { defaultResult = SetDefaultResult.Failed("not_found", null) }
        val vm = ProjectsViewModel(MutableStateFlow(ws), studio)
        vm.onEvent(ProjectsEvent.MakeDefault("p-api"))
        runCurrent()
        assertEquals("The computer did not save this. Try again.", vm.state.value.defaultError)
        assertEquals(listOf("p-api"), ws.defaults)
        vm.onOpened()
        runCurrent()
        assertNull(vm.state.value.defaultError)
    }

    @Test
    fun theSkillsOfTheProjectStandApartAndAFailedReadCanBeTriedAgain() = runTest(main.dispatcher) {
        val files = FakeWorkspaceApi().apply { skillsFailure = WorkspaceResult.Failed("TIMEOUT", "no answer") }
        val vm = SkillsViewModel(MutableStateFlow(FakeWorkspace(files = files)), studio)
        backgroundScope.launch { vm.state.collect {} }
        runCurrent()
        assertEquals(SkillsList.Failed, vm.state.value.list)

        files.skillsFailure = null
        files.skillList = listOf(AgentSkill("dataviz", "Charts", "global", "/home/.agents/skills/dataviz/SKILL.md"), AgentSkill("release", "Notes", "project", "/src/troupe-web/.agents/skills/release/SKILL.md"))
        vm.onEvent(SkillsEvent.Retry)
        vm.onEvent(SkillsEvent.Filter("chart"))
        runCurrent()
        val ready = vm.state.value.list as SkillsList.Ready
        assertEquals("troupe-web", ready.projectName)
        assertEquals(listOf("release"), ready.project.map { it.name })
        assertEquals(listOf("dataviz"), ready.global.map { it.name })
        assertTrue(ready.matching(vm.state.value.filter).project.isEmpty())
    }
}
