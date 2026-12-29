package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isToggleable
import androidx.compose.ui.test.junit4.StateRestorationTester
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.AgentLogoSpec
import dev.usetroupe.android.core.design.LocalProjectLooks
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The sheet behind the header and the search page: their pictures and what a tap does. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class ScopeSheetTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val events = mutableListOf<ShellEvent>()
    private val now = ShellSamples.now
    private val claude = AgentLogoSpec(templateId = "claude-acp")

    private fun chat(title: String, project: String?, minutesAgo: Int, status: RowStatus = RowStatus.Idle, unread: Boolean = false, branch: String? = null) =
        HomeChat(
            id = title,
            title = title,
            projectId = project,
            projectName = project,
            quick = project == null,
            status = status,
            unread = unread,
            updatedAt = now - minutesAgo * 60_000L,
            agentName = "Claude Code",
            agentLogo = claude,
            branch = branch,
        )

    private val chats = listOf(
        chat("Clean up the build cache", "troupe-web", 0, RowStatus.NeedsYou),
        chat("Fix the flaky login test", "api-server", 2, RowStatus.Working),
        chat("Pick the footer for signup", "troupe-web", 4, RowStatus.NeedsYou),
        chat("Rate limit the upload route", "api-server", 12, RowStatus.Working),
        chat("Billing webhook retries", "billing-api", 22, RowStatus.NeedsYou),
        chat("Add dark mode to settings", "docs-site", 60, unread = true),
        chat("Quick question about regex", null, 120),
        chat("Move uploads to object storage", "docs-site", 4_000, branch = "object-store"),
    )
    private val names = listOf("troupe-web", "api-server", "billing-api", "docs-site")
    private val home = ShellSamples.home().copy(
        chats = chats,
        projects = names.mapIndexed { i, name -> ProjectEntry(id = name, name = name, isCurrent = i == 0, isDefault = i == 0) },
        homeViews = HomeView.entries,
    )
    private val changes = mapOf("troupe-web" to DiffStat(214, 38), "api-server" to DiffStat(42, 7), "docs-site" to DiffStat(12, 3))
    private val long = home.copy(
        hosts = listOf("Studio", "Laptop", "Workstation in the back office by the window", "Build box", "Old mini").mapIndexed { i, name ->
            HostEntry(
                id = name,
                name = name,
                status = listOf(HostStatus.Online, HostStatus.Offline, HostStatus.Connecting, HostStatus.NeedsYou, HostStatus.Offline)[i],
                isActive = i == 2,
            )
        },
        link = HostLink(ScopeLink.Reconnecting),
        projects = (1..40).map { ProjectEntry(id = "p$it", name = if (it == 1) "customer-portal-web-frontend-monorepo-v2" else "project-$it") },
        filter = ChatFilter.Project("p1"),
        chats = chats.map { it.copy(projectId = "p1") },
    )

    /** [overHome] is for a picture; without it a name is on the screen once. */
    private fun show(state: ShellUiState, dark: Boolean = true, fontScale: Float = 1f, stats: Map<String, DiffStat> = changes, overHome: Boolean = false) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, fontScale), LocalProjectLooks provides IconSamples) {
                    Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) {
                        if (overHome) {
                            HomeScreen(
                                scope = state.scope(Tab.Chats),
                                home = HomeSamples.home(),
                                onEvent = {},
                                onAnswer = { _, _, _ -> },
                                composer = { ComposerPlace("New task in troupe-web") },
                                accountInitials = "OC",
                                tabBar = {},
                            )
                        }
                        ShellOverlays(state, events::add, changes = { stats })
                    }
                }
            }
        }
    }

    private fun picture(name: String) {
        IconSamples.drawn(composeRule)
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/$name.png")
    }

    private fun ShellUiState.open(tab: Tab = Tab.Chats) = ShellReducer.reduce(this, ShellEvent.OpenScope(tab))

    @Test
    fun dark() {
        show(home.open(), overHome = true)
        picture("scope_sheet_dark")
    }

    @Test
    fun light() {
        show(home.open(), dark = false, overHome = true)
        picture("scope_sheet_light")
    }

    @Test
    fun largeText() {
        show(home.open(), fontScale = 2f)
        picture("scope_sheet_200")
    }

    @Test
    @Config(qualifiers = "w360dp-h915dp-xxhdpi")
    fun narrow() {
        show(long.open(), stats = mapOf("p1" to DiffStat(12_840, 9_034)))
        picture("scope_sheet_360_long")
    }

    @Test
    fun aProjectWithAnIconShowsItAndOneWithoutItsLetter() {
        show(home.open())
        IconSamples.drawn(composeRule)
        fun orange(project: String): Int {
            val pixels = composeRule.onNode(hasText(project) and hasClickAction()).captureToImage().toPixelMap()
            return (0 until pixels.height).sumOf { y -> (0 until pixels.width).count { x -> pixels[x, y] == IconSamples.ORANGE } }
        }
        assertTrue("the icon of troupe-web", orange("troupe-web") > 1_000)
        assertEquals("billing-api has none", 0, orange("billing-api"))
    }

    @Test
    fun oneComputerAndOneProjectOnFiles() {
        show(home.copy(hosts = home.hosts.take(1), projects = home.projects.take(1)).open(Tab.Files))
        picture("scope_sheet_files_one")
        composeRule.onNode(hasText("All chats") and hasText("need you", substring = true)).assertDoesNotExist()
        composeRule.onNodeWithText("Quick chats").assertDoesNotExist()
        composeRule.onNodeWithText("View").assertDoesNotExist()
        composeRule.onNode(hasText("troupe-web") and hasClickAction()).assertIsSelected()
    }

    @Test
    fun theShownComputerIsInViewAmongFiveAndTheLastProjectScrolls() {
        show(long.open())
        picture("scope_sheet_five_computers")
        composeRule.onNodeWithContentDescription("Workstation in the back office by the window, Connecting").assertIsDisplayed().assertIsSelected()
        composeRule.onNodeWithText("project-40").performScrollTo().assertIsDisplayed()
    }

    private val more = listOf("landing-page", "mobile-app", "design-tokens", "search-index", "status-page", "import-jobs", "playground", "infra", "style-guide", "release-notes")
    private val fourteen = home.copy(projects = home.projects + more.map { ProjectEntry(id = it, name = it) })

    private fun ShellUiState.onLaptop() = copy(hosts = hosts.map { it.copy(isActive = !it.isActive, status = HostStatus.Online, detail = null) }, chats = chats.take(2))

    private fun scrolled(dark: Boolean) {
        show(fourteen.open(), dark = dark, overHome = true)
        composeRule.onNode(hasScrollAction() and hasAnyDescendant(hasText("Focus"))).performSemanticsAction(SemanticsActions.ScrollBy) { it(0f, 230f * 3) }
        picture("scope_sheet_scrolled_${if (dark) "dark" else "light"}")
    }

    @Test
    fun scrolledDark() = scrolled(dark = true)

    @Test
    fun scrolledLight() = scrolled(dark = false)

    @Test
    fun anotherComputerDark() {
        show(home.onLaptop().open(), overHome = true)
        picture("scope_sheet_laptop_dark")
    }

    @Test
    fun anotherComputerLight() {
        show(home.onLaptop().open(), dark = false, overHome = true)
        picture("scope_sheet_laptop_light")
    }

    private val small = home.copy(hosts = home.hosts.take(1), projects = home.projects.take(2), chats = chats.take(2))

    @Test
    fun oneComputerWithTwoProjectsDark() {
        show(small.open(), overHome = true)
        picture("scope_sheet_small_dark")
    }

    @Test
    fun oneComputerWithTwoProjectsLight() {
        show(small.open(), dark = false, overHome = true)
        picture("scope_sheet_small_light")
    }

    @Test
    fun eachPartSaysWhatWasPicked() {
        show(home.open())
        composeRule.onNodeWithContentDescription("Laptop, Offline, last seen 2m").assertHeightIsAtLeast(44.dp).performClick()
        composeRule.onNodeWithContentDescription("Add a computer").performClick()
        composeRule.onNodeWithContentDescription("Manage computers").performClick()
        composeRule.onNode(hasText("api-server") and hasText("+42", substring = true)).performClick()
        composeRule.onNodeWithText("Quick chats").performClick()
        composeRule.onNodeWithText("billing-api").performTouchInput { longClick() }
        composeRule.onNodeWithText("Focus").performScrollTo().performClick()
        assertEquals(
            listOf(
                ShellEvent.SelectHost("h-laptop"),
                ShellEvent.AddHost,
                ShellEvent.OpenManageComputers,
                ShellEvent.SetFilter(ChatFilter.Project("api-server")),
                ShellEvent.SetFilter(ChatFilter.Quick),
                ShellEvent.OpenProjectActions("billing-api"),
                ShellEvent.SetHomeView(HomeView.Focus),
            ),
            events,
        )
    }

    @Test
    fun beforeTheChatsArriveOnlyTheComputersShow() {
        show(home.copy(loaded = false).open())
        composeRule.onNodeWithContentDescription("Studio, Online, via relay").assertIsDisplayed()
        composeRule.onNodeWithText("Quick chats").assertDoesNotExist()
    }

    @Test
    fun aProjectIsRenamedAndTheDefaultSaysWhyItIsOff() {
        val actions = ShellReducer.reduce(home.open(), ShellEvent.OpenProjectActions("troupe-web"))
        show(actions)
        picture("scope_sheet_project")
        composeRule.onNode(hasText("Set as default project") and hasText("It is the default project")).assertIsNotEnabled()
        composeRule.onNodeWithText("Rename project").performClick()
        assertEquals(listOf(ShellEvent.StartRenameProject), events)
    }

    @Test
    fun theRenameViewSavesWhatWasTyped() {
        show(ShellReducer.reduce(ShellReducer.reduce(home.open(), ShellEvent.OpenProjectActions("api-server")), ShellEvent.StartRenameProject))
        picture("scope_sheet_rename")
        composeRule.onNodeWithContentDescription("Project name").performTextReplacement("api")
        composeRule.onNodeWithText("Save").performClick()
        assertEquals(listOf(ShellEvent.ChangeRenameDraft("api"), ShellEvent.CommitRenameProject), events)
    }

    @Test
    fun aPhoneThatCanOnlyViewHasNoProjectActions() {
        show(home.copy(canWrite = false).open())
        composeRule.onNode(hasText("billing-api") and hasClickAction()).performTouchInput { longClick() }
        assertEquals(emptyList<ShellEvent.OpenProjectActions>(), events.filterIsInstance<ShellEvent.OpenProjectActions>())
    }

    @Test
    fun aComputerThatTakesNoRemoteAccessSaysSoAsTheHeaderDoes() {
        show(home.copy(link = HostLink(ScopeLink.NotAllowed)).open())
        composeRule.onNodeWithText("remote access is off", useUnmergedTree = true).assertIsDisplayed()
        composeRule.onNodeWithContentDescription("${home.hosts.first { it.isActive }.name}, remote access is off").assertIsDisplayed()
    }

    private fun search(query: String, filter: SearchFilter? = null, from: List<HomeChat> = chats) =
        SearchUi(query, filter, SearchModel.build(from, query, filter, now, ShellSamples.zone, ShellSamples.locale), loaded = true)

    private fun showSearch(search: SearchUi, dark: Boolean = true, fontScale: Float = 1f) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, fontScale)) {
                    SearchScreen(search, events::add, onBack = {})
                }
            }
        }
    }

    @Test
    fun searchDark() {
        showSearch(search("claude"))
        picture("search_dark")
    }

    @Test
    fun theFilterWordsAreAsLargeAsTheNamesUnderThem() {
        showSearch(search("claude"))
        val words = mutableListOf<TextLayoutResult>()
        composeRule.onNode(hasText("Needs you") and isToggleable()).performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(words) }
        assertEquals(15.sp, words.single().layoutInput.style.fontSize)
    }

    @Test
    fun searchLight() {
        showSearch(search("claude"), dark = false)
        picture("search_light")
    }

    @Test
    fun searchLargeText() {
        showSearch(search("", SearchFilter.NeedsYou), fontScale = 2f)
        picture("search_200")
    }

    @Test
    @Config(qualifiers = "w360dp-h915dp-xxhdpi")
    fun searchLongNames() {
        val title = "Migrate the customer portal from the old session cookies to short lived tokens everywhere now"
        val branch = "chat/fix-footer-overlap-on-login-and-signup-pages-small-phones"
        showSearch(search("", from = listOf(chat(title, "customer-portal-web-frontend-monorepo-v2", 4_000, RowStatus.Working, branch = branch)) + chats))
        picture("search_360_long")
    }

    @Test
    fun searchEmpty() {
        showSearch(search("deploy", SearchFilter.Archived))
        picture("search_empty")
        composeRule.onNodeWithText("Nothing for \u201Cdeploy\u201D.").assertIsDisplayed()
        composeRule.onNodeWithText("Archived").performClick()
        composeRule.onNodeWithText("Unread").performClick()
        composeRule.onNodeWithContentDescription("Clear search").performClick()
        assertEquals(listOf(ShellEvent.SetSearchFilter(null), ShellEvent.SetSearchFilter(SearchFilter.Unread), ShellEvent.SetSearch("")), events)
    }

    /** The words live as long as the list they were asked of: a process death takes both. */
    @Test
    fun theFieldComesBackWithTheWordsOfTheList() {
        val restoration = StateRestorationTester(composeRule)
        var shown = search("claude")
        restoration.setContent {
            TroupeTheme(dark = true, reducedMotion = true) { SearchScreen(shown, events::add, onBack = {}) }
        }
        composeRule.onNodeWithContentDescription("Search").assertTextEquals("claude")
        shown = search("")
        restoration.emulateSavedInstanceStateRestore()
        composeRule.onNodeWithText("Title, agent, branch or model", useUnmergedTree = true).assertIsDisplayed()
    }

    @Test
    fun aFoundChatOpensAndALongPressOpensItsActions() {
        showSearch(search("webhook"))
        composeRule.onNodeWithText("Billing webhook retries").performClick()
        composeRule.onNodeWithText("Billing webhook retries").performTouchInput { longClick() }
        assertEquals(listOf(ShellEvent.SelectChat("Billing webhook retries"), ShellEvent.OpenChatMenu("Billing webhook retries")), events)
    }
}
