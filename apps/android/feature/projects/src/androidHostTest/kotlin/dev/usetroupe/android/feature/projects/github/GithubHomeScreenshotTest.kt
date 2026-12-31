package dev.usetroupe.android.feature.projects.github

import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.isDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeUp
import androidx.compose.ui.unit.Density
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.data.github.GithubItemKind
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.projects.shell.ScopeLink
import dev.usetroupe.android.feature.projects.shell.ShellSamples
import dev.usetroupe.android.feature.projects.shell.Tab
import dev.usetroupe.android.feature.projects.shell.TroupeTabBar
import dev.usetroupe.android.feature.projects.shell.scope
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The GitHub tab at 412x915 dp; `t_git_*` is the mockup's `t-git`. Reduced motion holds the spinners still. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class GithubHomeScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val events = mutableListOf<GithubHomeEvent>()

    private fun show(
        state: GithubHomeUiState,
        dark: Boolean = true,
        link: ScopeLink = ScopeLink.Online,
        fontScale: Float = 1f,
        menuOn: GithubFilterKind? = null,
    ) = composeRule.setContent {
        CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, fontScale)) {
            TroupeTheme(dark = dark, reducedMotion = true) {
                GithubHomeScreen(
                    state = state,
                    scope = ShellSamples.home().scope(Tab.GitHub).copy(link = link),
                    onEvent = { events += it },
                    tabBar = { TroupeTabBar(current = Tab.GitHub, attentionCount = 1, onSelect = {}) },
                    menuOn = menuOn,
                )
            }
        }
    }

    private fun capture(
        name: String,
        state: GithubHomeUiState,
        dark: Boolean = true,
        link: ScopeLink = ScopeLink.Online,
        fontScale: Float = 1f,
        menuOn: GithubFilterKind? = null,
    ) {
        show(state, dark, link, fontScale, menuOn)
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/$name.png")
    }

    @Test
    fun pullsDark() = capture("t_git_dark", GithubHomeSamples.pulls())

    @Test
    fun pullsLight() = capture("t_git_light", GithubHomeSamples.pulls(), dark = false)

    @Test
    fun issuesDark() = capture("t_git_issues_dark", GithubHomeSamples.issues())

    @Test
    fun checksDark() = capture("t_git_checks_dark", GithubHomeSamples.checks())

    @Test
    fun awayDark() = capture("t_git_away_dark", GithubHomeSamples.away(), link = ScopeLink.Offline)

    @Test
    fun awayLight() = capture("t_git_away_light", GithubHomeSamples.away(), dark = false, link = ScopeLink.Offline)

    @Test
    fun crowdedDark() = capture("t_git_crowded_dark", GithubHomeSamples.crowded())

    @Test
    @Config(qualifiers = "w360dp-h780dp-xxhdpi")
    fun crowdedBigTextDark() = capture("t_git_bigtext_dark", GithubHomeSamples.crowded(), fontScale = 2f)

    @Test
    fun signedOutDark() = capture(
        "t_git_signin_dark",
        GithubHomeSamples.note("Sign in to GitHub on Studio to see its pull requests and issues here.", GithubHelp.SignIn),
    )

    @Test
    fun signedOutLight() = capture(
        "t_git_signin_light",
        GithubHomeSamples.note("Sign in to GitHub on Studio to see its pull requests and issues here.", GithubHelp.SignIn),
        dark = false,
    )

    @Test
    fun toolMissingDark() = capture(
        "t_git_notool_dark",
        GithubHomeSamples.note("Studio needs the GitHub command line tool, gh, for this tab.", GithubHelp.HowToInstall),
    )

    @Test
    fun notGithubDark() = capture("t_git_notgithub_dark", GithubHomeSamples.note("This project is not on GitHub.", GithubHelp.OtherProject))

    @Test
    fun emptyDark() = capture(
        "t_git_empty_dark",
        GithubHomeSamples.note("No pull request is open in this project.", GithubHelp.OpenOnGithub, listing = true),
    )

    @Test
    fun searchingDark() = capture("t_git_search_dark", GithubHomeSamples.searching())

    @Test
    fun allStatesDark() = capture("t_git_allstates_dark", GithubHomeSamples.allStates())

    @Test
    fun allStatesLight() = capture("t_git_allstates_light", GithubHomeSamples.allStates(), dark = false)

    @Test
    fun signInCommandDark() = capture("t_git_command_dark", GithubHomeSamples.signInCommand())

    @Test
    fun staleDark() = capture("t_git_stale_dark", GithubHomeSamples.stale())

    @Test
    fun stateFilterDark() = capture("t_git_filter_state_dark", GithubHomeSamples.pulls(), menuOn = GithubFilterKind.State)

    @Test
    fun awayTheListIsReadOnlyAndSaysWhy() {
        show(GithubHomeSamples.away(), link = ScopeLink.Offline)
        composeRule.onNodeWithText("This is what the phone read before Studio went offline.").assertExists()
        composeRule.onNodeWithText("Add dark mode to settings", substring = true).assertExists()
        composeRule.onNodeWithContentDescription("Search GitHub").assertIsNotEnabled()

        composeRule.onNodeWithContentDescription("More for GitHub").performClick()
        composeRule.onNodeWithText("Refresh").assertIsNotEnabled()
        composeRule.onNodeWithText("Open on GitHub").assertIsEnabled()
    }

    /** The row is one node for a screen reader, so what stands in it is also what is read out. */
    @Test
    fun aRowOfAMixedListSaysItsState() {
        show(GithubHomeSamples.allStates())
        composeRule.onNodeWithText("Upgrade to React 20").assertTextContains("#482  Merged")
        composeRule.onNodeWithText("Try another bundler").assertTextContains("#471  Closed")
    }

    @Test
    fun aPhoneThatOnlyLooksSeesTheCommandAndCopiesIt() {
        show(GithubHomeSamples.signInCommand())
        composeRule.onNodeWithText("gh auth login --hostname github.com").assertExists()
        composeRule.onNodeWithText("Copy command").performClick()
        assertEquals(listOf<GithubHomeEvent>(GithubHomeEvent.Help(GithubHelp.CopyCommand)), events)
        composeRule.onNodeWithText("Copied").assertExists()
    }

    @Test
    fun aFilterIsPickedBehindTheDots() {
        show(GithubHomeSamples.pulls())
        composeRule.onNodeWithContentDescription("More for GitHub").performClick()
        composeRule.onNodeWithText("State").performClick()
        composeRule.onNodeWithText("Closed").performClick()
        assertEquals(listOf<GithubHomeEvent>(GithubHomeEvent.Pick(GithubFilterKind.State, "Closed")), events)
        composeRule.onNodeWithText("Assignee").assertExists()
    }

    @Test
    fun aSearchThatIsOpenAgainGoesOnBehindItsWords() {
        show(GithubHomeSamples.searching())
        composeRule.onNodeWithContentDescription("Search issues and pull requests").performTextInput("s")
        assertEquals(listOf<GithubHomeEvent>(GithubHomeEvent.Search("uploads")), events)
    }

    @Test
    fun aFailureComesBeforeTheOtherWords() {
        fun words(checks: ChecksTone) = GithubRowUi(GithubItemKind.Pr, 1, "", "Review asked, Draft", checks, "").quiet(Color.Red)?.text
        assertEquals("Checks failed, Review asked, Draft", words(ChecksTone.Failed))
        assertEquals("Review asked, Draft, Checks passed", words(ChecksTone.Passed))
    }

    @Test
    @Config(qualifiers = "w320dp-h640dp-xhdpi")
    fun onTheSmallestPhone() = everyPage("320", textScale = 1f)

    @Test
    @Config(qualifiers = "w360dp-h800dp-xhdpi")
    fun atOneAndAHalfTheTextSize() = everyPage("150", textScale = 1.5f)

    private val pages: Map<String, @Composable () -> Unit> = mapOf(
        "github" to @Composable { GithubHomeScreen(GithubHomeSamples.crowded(), ShellSamples.home().scope(Tab.GitHub), onEvent = {}, tabBar = { TroupeTabBar(current = Tab.GitHub, attentionCount = 3, onSelect = {}) }) },
        "github-states" to @Composable { GithubHomeScreen(GithubHomeSamples.allStates(), ShellSamples.home().scope(Tab.GitHub), onEvent = {}, tabBar = { TroupeTabBar(current = Tab.GitHub, attentionCount = 3, onSelect = {}) }) },
        "github-search" to @Composable { GithubHomeScreen(GithubHomeSamples.searching(), ShellSamples.home().scope(Tab.GitHub), onEvent = {}, tabBar = { TroupeTabBar(current = Tab.GitHub, attentionCount = 3, onSelect = {}) }) },
    )

    /** The last row of a list that is longer than the screen at 150% text. */
    private val ends = mapOf("github-search" to "Swap the icon set")

    /** The top of each page, and its end. */
    private fun everyPage(size: String, textScale: Float) {
        var name by mutableStateOf(pages.keys.first())
        composeRule.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, textScale)) {
                TroupeTheme(dark = true, reducedMotion = true) { key(name) { pages.getValue(name)() } }
            }
        }
        pages.keys.forEach { page ->
            name = page
            composeRule.waitForIdle()
            composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/small/$size-$page.png")
            if (size == "150") ends[page]?.let { assertFalse(it, composeRule.onNodeWithText(it, useUnmergedTree = true).isDisplayed()) }
            // From the middle of the list: the bar at the bottom does not scroll it.
            repeat(6) { composeRule.onRoot().performTouchInput { swipeUp(startY = height * 0.55f, endY = height * 0.15f) } }
            composeRule.waitForIdle()
            ends[page]?.let { composeRule.onNodeWithText(it, useUnmergedTree = true).assertIsDisplayed() }
            composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/small/$size-$page-end.png")
        }
    }
}
