package dev.usetroupe.android.feature.projects

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotDisplayed
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.Density
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.shiftsBetween
import dev.usetroupe.android.core.design.shiftsWhen
import dev.usetroupe.android.feature.projects.files.BranchSheetUi
import dev.usetroupe.android.feature.projects.files.ChangesUiState
import dev.usetroupe.android.feature.projects.files.FilesSamples
import dev.usetroupe.android.feature.projects.files.FilesScreen
import dev.usetroupe.android.feature.projects.files.FilesUiState
import dev.usetroupe.android.feature.projects.github.GithubFilterKind
import dev.usetroupe.android.feature.projects.github.GithubFilterUi
import dev.usetroupe.android.feature.projects.github.GithubHomeSamples
import dev.usetroupe.android.feature.projects.github.GithubHomeScreen
import dev.usetroupe.android.feature.projects.github.GithubHomeUiState
import dev.usetroupe.android.feature.projects.github.GithubPick
import dev.usetroupe.android.feature.projects.shell.ChatFilter
import dev.usetroupe.android.feature.projects.shell.ChatHeaderStatus
import dev.usetroupe.android.feature.projects.shell.ChatTopBar
import dev.usetroupe.android.feature.projects.shell.ComposerPlace
import dev.usetroupe.android.feature.projects.shell.DiffStat
import dev.usetroupe.android.feature.projects.shell.HomeSamples
import dev.usetroupe.android.feature.projects.shell.HomeScreen
import dev.usetroupe.android.feature.projects.shell.HomeUi
import dev.usetroupe.android.feature.projects.shell.HomeView
import dev.usetroupe.android.feature.projects.shell.HostStatus
import dev.usetroupe.android.feature.projects.shell.ProjectEntry
import dev.usetroupe.android.feature.projects.shell.ScopeHeader
import dev.usetroupe.android.feature.projects.shell.ScopeLink
import dev.usetroupe.android.feature.projects.shell.ScopeUi
import dev.usetroupe.android.feature.projects.shell.ShellOverlays
import dev.usetroupe.android.feature.projects.shell.ShellSamples
import dev.usetroupe.android.feature.projects.shell.ShellUiState
import dev.usetroupe.android.feature.projects.shell.Tab
import dev.usetroupe.android.feature.projects.shell.scope
import dev.usetroupe.android.feature.projects.terminal.TerminalListUiState
import dev.usetroupe.android.feature.projects.terminal.TerminalSamples
import dev.usetroupe.android.feature.projects.terminal.TerminalsScreen
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** What comes late, or comes because of a tap, moves nothing a finger may be on its way to. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class ProjectsStillTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val none = emptyList<String>()

    private fun projects(count: Int) = (1..count).map { ProjectEntry(id = "p$it", name = "project-$it", isCurrent = it == 1) }

    private val show = ShellSamples.scopeSheet()

    /** The quick chats are the last row, after the projects of whichever computer it is. */
    private fun show(from: ShellUiState, to: ShellUiState, textScale: Float = 1f, stats: (ShellUiState) -> Boolean = { true }) =
        composeRule.shiftsBetween(from, to, textScale, except = { it == "Quick chats" || it == "1 chat" }, stays = "Close") { state ->
            Box(Modifier.fillMaxSize()) {
                ShellOverlays(state, {}, changes = { if (stats(state)) mapOf("p-web" to DiffStat(214, 38)) else emptyMap() })
            }
        }

    @Test
    fun theProjectsOfAComputerArriveUnderTheComputers() = assertEquals(none, show(show.copy(loaded = false), show))

    @Test
    fun aComputerWithManyProjectsOpensTheSameSheet() = assertEquals(none, show(show, show.copy(projects = projects(40))))

    @Test
    fun aComputerWithoutProjectsOpensTheSameSheet() = assertEquals(none, show(show.copy(projects = projects(40)), show.copy(projects = emptyList())))

    private val studio2 = show.copy(projects = projects(2), mostProjects = 14, hosts = show.hosts.map { it.copy(status = HostStatus.Online, detail = null) })
    private val laptop14 = studio2.copy(projects = projects(14), hosts = studio2.hosts.map { it.copy(isActive = !it.isActive) })

    @Test
    fun theSheetOpensTheSameForAComputerWithTwoProjectsAndForOneWithFourteen() {
        var state by mutableStateOf(studio2)
        composeRule.setContent { TroupeTheme(reducedMotion = true) { Box(Modifier.fillMaxSize()) { ShellOverlays(state, {}) } } }
        val moved = composeRule.shiftsWhen(except = { it == "Quick chats" || it == "1 chat" || it == "View" || it in listOf("Inbox", "By project", "Focus") }, stays = "Close") {
            state = laptop14.copy(sheet = null)
            composeRule.waitForIdle()
            composeRule.onNodeWithText("Show").assertDoesNotExist()
            state = laptop14
        }
        assertEquals(none, moved)
        assertEquals("72% of 915 is more than 600", 315f, top(), 1f)
    }

    /** Where the sheet starts, in dp from the top of the screen. */
    private fun top() = composeRule.onNodeWithContentDescription("Close").getUnclippedBoundsInRoot().top.value

    /** How far its list can be scrolled, in pixels. */
    private fun hidden() = composeRule.onNode(hasScrollAction() and hasAnyDescendant(hasText("Focus"))).fetchSemanticsNode().config[SemanticsProperties.VerticalScrollAxisRange].maxValue()

    private fun open(state: ShellUiState, textScale: Float = 1f) = composeRule.setContent {
        TroupeTheme(reducedMotion = true) {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, textScale)) { Box(Modifier.fillMaxSize()) { ShellOverlays(state, {}) } }
        }
    }

    /** The handle 22, the title 46, the computers 54, four rows of 52, View 35 and 51, one of rounding and 12 under it. */
    @Test
    fun aComputerWithTwoProjectsGetsNoMoreThanItNeeds() {
        open(show.copy(projects = projects(2), homeViews = HomeView.entries))
        assertEquals(486f, top(), 2f)
        assertEquals(0f, hidden(), 0f)
    }

    @Test
    fun inLargerTextItStillFits() {
        open(show.copy(projects = projects(2), homeViews = HomeView.entries), textScale = 1.3f)
        assertEquals(0f, hidden(), 0f)
    }

    @Test
    fun aComputerThatAnswersKeepsItsPlaceAmongTheOthers() = assertEquals(
        none,
        show(show.copy(hosts = listOf(ShellSamples.laptop.copy(status = HostStatus.Connecting), ShellSamples.studio)), show.copy(hosts = listOf(ShellSamples.laptop.copy(status = HostStatus.Online), ShellSamples.studio))),
    )

    @Test
    fun theCountsOfChangedLinesArriveInTheirRows() = assertEquals(none, show(show, show.copy(announcement = "x"), stats = { it.announcement != null }))

    private fun many() = show.copy(projects = projects(40), filter = ChatFilter.All)

    @Test
    fun theProjectsScrollUnderTheTitleAndTheComputers() {
        composeRule.setContent { TroupeTheme(reducedMotion = true) { Box(Modifier.fillMaxSize()) { ShellOverlays(many(), {}) } } }
        composeRule.onNodeWithText("project-30").assertIsNotDisplayed()

        val moved = composeRule.shiftsWhen { composeRule.onNodeWithText("project-30").performScrollTo() }

        assertTrue("$moved", moved.any { it.startsWith("project-1: ") })
        assertEquals(none, moved.filter { it.startsWith("Show") || it.startsWith("Studio") || it.startsWith("Laptop") || it.startsWith("Add a computer") })
        listOf("Studio, Online, via relay", "Laptop, Offline, last seen 2m", "Add a computer").forEach { composeRule.onNodeWithContentDescription(it).assertIsDisplayed() }
    }

    @Test
    fun aSheetThatLeavesForAnotherComputerKeepsItsProjects() {
        var state by mutableStateOf(show)
        composeRule.setContent { TroupeTheme(reducedMotion = false) { Box(Modifier.fillMaxSize()) { ShellOverlays(state, {}) } } }
        composeRule.waitForIdle()
        composeRule.mainClock.autoAdvance = false

        state = show.copy(sheet = null, loaded = false, projects = emptyList(), hosts = show.hosts.map { it.copy(isActive = !it.isActive) })
        composeRule.mainClock.advanceTimeBy(64)
        composeRule.onNodeWithText("api-server").assertIsDisplayed()
        composeRule.onNodeWithContentDescription("Loading projects").assertDoesNotExist()

        composeRule.mainClock.advanceTimeBy(1_000)
        composeRule.onNodeWithText("api-server").assertDoesNotExist()
    }

    private fun home(from: HomeUi, to: HomeUi, scopes: Pair<ScopeUi, ScopeUi> = ShellSamples.home().scope(Tab.Chats).let { it to it }, textScale: Float = 1f) =
        composeRule.shiftsBetween(from to scopes.first, to to scopes.second, textScale) { (home, scope) ->
            HomeScreen(
                scope = scope,
                home = home,
                onEvent = {},
                onAnswer = { _, _, _ -> },
                composer = { ComposerPlace("New task in troupe-web") },
                accountInitials = "OC",
                tabBar = {},
            )
        }

    @Test
    fun whatTheChatsSayArrivesInTheirRows() = assertEquals(none, home(HomeSamples.home(HomeSamples.input(details = emptyMap()).copy(detailsComing = true)), HomeSamples.home()))

    private val scope = ScopeUi("troupe-web", "Studio", branch = "main")

    /** The words of the link go before the branch, on the same line. */
    private fun header(from: ScopeUi, to: ScopeUi, textScale: Float = 1f) = composeRule.shiftsBetween(from, to, textScale, except = { it == " \u00B7 main" }) { scope -> ScopeHeader(scope, onOpen = {}) }

    @Test
    fun theBranchArrivesBesideTheComputer() = assertEquals(none, header(scope.copy(branch = null), scope))

    @Test
    fun theBranchArrivesInLargeText() = assertEquals(none, header(scope.copy(branch = null), scope, 2f))

    @Test
    fun aLostConnectionIsSaidInItsPlace() = assertEquals(none, header(scope, scope.copy(link = ScopeLink.Reconnecting)))

    @Test
    fun aLostConnectionIsSaidInItsPlaceInLargeText() = assertEquals(none, header(scope, scope.copy(link = ScopeLink.Reconnecting), 2f))

    private data class Chat(val waiting: Int = 0, val branch: String? = "main", val status: ChatHeaderStatus? = null)

    private fun chat(from: Chat, to: Chat) = composeRule.shiftsBetween(from, to) {
        ChatTopBar(ShellSamples.home().copy(attentionCount = it.waiting), onBack = {}, onEvent = {}, status = it.status, branch = it.branch)
    }

    @Test
    fun anotherChatThatWaitsLeavesTheTitleWhereItIs() = assertEquals(none, chat(Chat(), Chat(waiting = 2)))

    @Test
    fun theBranchOfAChatArrivesBehindItsProject() = assertEquals(none, chat(Chat(branch = null), Chat()))

    @Test
    fun theStateOfAChatComesBehindItsPlace() = assertEquals(none, chat(Chat(), Chat(status = ChatHeaderStatus.Working)))

    @Test
    fun aQuestionInAChatComesBehindItsPlace() = assertEquals(none, chat(Chat(status = ChatHeaderStatus.Working), Chat(status = ChatHeaderStatus.NeedsYou)))

    private val studio = ScopeUi("troupe-web", "Studio", branch = "main")

    @Composable
    private fun Files(state: FilesUiState) = FilesScreen(state = state, scope = studio, onEvent = {}, tabBar = {})

    private fun files(from: FilesUiState, to: FilesUiState, except: (String) -> Boolean = { false }, stays: String? = null, open: () -> Unit = {}) =
        composeRule.shiftsBetween(from, to, except = except, stays = stays, open = open) { Files(it) }

    @Test
    fun theFilesStayWhenTheComputerGoes() = assertEquals(none, files(FilesSamples.changes(), FilesSamples.away()))

    @Test
    fun allFilesStayWhenTheComputerGoes() = assertEquals(none, files(FilesSamples.files(), FilesSamples.awayFiles()))

    /** Commit says what it does beside the message, which gets shorter on one line. */
    @Test
    fun aCommitOnItsWayMovesNoFile() = assertEquals(none, files(FilesSamples.changes(), FilesSamples.committing(), except = { it == "Add dark mode to settings" }))

    @Test
    fun aRefusedPushMovesNoFile() = assertEquals(none, files(FilesSamples.push(), FilesSamples.pushRejected()))

    @Test
    fun theChangesArriveUnderTheChoice() = assertEquals(none, files(FilesSamples.loading().copy(segment = FilesSamples.changes().segment), FilesSamples.changes()))

    @Test
    fun aFolderOpensWithoutMovingTheChoice() = assertEquals(none, files(FilesSamples.files(), FilesSamples.folder(), except = { it == "src" }))

    @Test
    fun theFilesMenuIsWholeBeforeGitAnswers() = assertEquals(
        none,
        files(FilesSamples.files().copy(changes = ChangesUiState()), FilesSamples.files(), stays = "Close") { composeRule.onNodeWithContentDescription("More for files").performClick() },
    )

    private fun branches(from: BranchSheetUi, to: BranchSheetUi): List<String> {
        val files = FilesSamples.changes()
        // A search leaves fewer rows, so the ones it finds come up to the field.
        return files(files.copy(changes = files.changes.copy(branchSheet = from)), files.copy(changes = files.changes.copy(branchSheet = to)), except = { from.query != to.query && (it == "main" || it.contains("remote branches")) }, stays = "Close")
    }

    private val branches = FilesSamples.branchSheet().changes.branchSheet!!.copy(local = listOf("main", "feat/settings-layout", "release/0.7") + (1..12).map { "fix/$it" })

    @Test
    fun theBranchesArriveUnderTheSearch() = assertEquals(none, branches(branches.copy(loading = true, local = emptyList(), remoteCount = 0), branches))

    @Test
    fun aSearchForABranchKeepsItsField() = assertEquals(none, branches(branches, branches.copy(query = "main")))

    private fun github(from: GithubHomeUiState, to: GithubHomeUiState) = composeRule.shiftsBetween(from, to) { GithubHomeScreen(it, studio, onEvent = {}, tabBar = {}) }

    @Test
    fun pullRequestsStayWhenTheComputerGoes() = assertEquals(none, github(GithubHomeSamples.pulls(), GithubHomeSamples.away()))

    @Test
    fun aNoteAboutTheAgeOfTheListMovesNoRow() = assertEquals(none, github(GithubHomeSamples.pulls(), GithubHomeSamples.stale()))

    @Test
    fun pullRequestsArriveUnderTheChoice() = assertEquals(none, github(GithubHomeSamples.loading(), GithubHomeSamples.pulls()))

    @Test
    fun theLabelsArriveUnderTheirTitle() {
        fun menu(labels: GithubFilterUi) = GithubHomeSamples.pulls().let { it.copy(filters = it.filters!!.copy(labels = labels)) }
        val moved = composeRule.shiftsBetween(menu(GithubFilterUi("Any", emptyList(), loading = true)), menu(GithubFilterUi("Any", List(30) { GithubPick("l$it", "label $it", selected = false) })), stays = "Close") {
            GithubHomeScreen(it, studio, onEvent = {}, tabBar = {}, menuOn = GithubFilterKind.Label)
        }
        assertEquals(none, moved)
    }

    private fun terminals(from: TerminalListUiState, to: TerminalListUiState) = composeRule.shiftsBetween(from, to) { TerminalsScreen(it, studio, onEvent = {}, tabBar = {}) }

    @Test
    fun terminalsStayWhenTheComputerGoes() = assertEquals(none, terminals(TerminalSamples.list(), TerminalSamples.listAway()))
}
