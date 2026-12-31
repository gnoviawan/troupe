package dev.usetroupe.android.feature.chat.github

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.unit.Density
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Pull request, issue and checks at the mockup's 412x915 dp phone viewport. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class GithubScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun capture(name: String, dark: Boolean = true, content: @Composable () -> Unit) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) { content() }
            }
        }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/github/$name.png")
    }

    @Test
    fun prDark() = capture("g_pr_dark") { GithubItemScreen(GithubItemSamples.pr, onEvent = {}) }

    @Test
    fun prLight() = capture("g_pr_light", dark = false) { GithubItemScreen(GithubItemSamples.pr, onEvent = {}) }

    @Test
    fun mergeSheetDark() = capture("g_merge_dark") { GithubItemScreen(GithubItemSamples.prMergeSheet, onEvent = {}) }

    @Test
    fun prReadOnlyDark() = capture("g_pr_readonly_dark") { GithubItemScreen(GithubItemSamples.prReadOnly, onEvent = {}) }

    @Test
    fun issueDark() = capture("g_issue_dark") { GithubItemScreen(GithubItemSamples.issue, onEvent = {}) }

    @Test
    fun issueLight() = capture("g_issue_light", dark = false) { GithubItemScreen(GithubItemSamples.issue, onEvent = {}) }

    @Test
    fun composerDark() = capture("g_issue_composer_dark") { GithubItemScreen(GithubItemSamples.issueComposer, onEvent = {}) }

    @Test
    fun handOffDark() = capture("g_issue_handoff_dark") { GithubItemScreen(GithubItemSamples.issueHandOff, onEvent = {}) }

    @Test
    fun checksDark() = capture("g_checks_dark") { GithubChecksScreen(GithubItemSamples.checks, onEvent = {}) }

    @Test
    fun checksOthersExpandedDark() = capture("g_checks_others_dark") { GithubChecksScreen(GithubItemSamples.checksOthersExpanded, onEvent = {}) }

    @Test
    fun checksLoadingDark() = capture("g_checks_loading_dark") { GithubChecksScreen(GithubItemSamples.checksLoading, onEvent = {}) }

    @Test
    fun itemLoadingDark() = capture("g_item_loading_dark") { GithubItemScreen(GithubItemSamples.itemLoading, onEvent = {}) }

    @Test
    fun itemFailedDark() = capture("g_item_failed_dark") { GithubItemScreen(GithubItemSamples.itemFailed, onEvent = {}) }

    /** What was read last stays, the buttons are off, and one sentence says why. */
    @Test
    fun issueAwayDark() = capture("g_issue_away_dark") { GithubItemScreen(GithubItemSamples.issueAway, onEvent = {}) }

    @Test
    fun issueAwayLight() = capture("g_issue_away_light", dark = false) { GithubItemScreen(GithubItemSamples.issueAway, onEvent = {}) }

    @Test
    fun issueClosedDark() = capture("g_issue_closed_dark") { GithubItemScreen(GithubItemSamples.issueClosed, onEvent = {}) }

    @Test
    fun commentRefusedDark() = capture("g_issue_refused_dark") { GithubItemScreen(GithubItemSamples.issueRefused, onEvent = {}) }

    @Test
    fun prBigTextDark() = capture("g_pr_bigtext_dark") {
        BigText { GithubItemScreen(GithubItemSamples.pr, onEvent = {}) }
    }

    @Test
    fun aComputerThatIsAwayLeavesTheIssueToReadAndTurnsTheButtonsOff() {
        composeRule.setContent { TroupeTheme { GithubItemScreen(GithubItemSamples.issueAway, onEvent = {}) } }
        composeRule.onNodeWithText("This is what the phone read before Studio went offline.").assertExists()
        composeRule.onNodeWithText("Comment").assertIsNotEnabled()
        composeRule.onNodeWithText("Hand to an agent").assertIsNotEnabled()
        composeRule.onNodeWithContentDescription("More actions").performClick()
        composeRule.onNodeWithText("Close issue").assertIsNotEnabled()
        composeRule.onNodeWithText("Open on GitHub").assertIsEnabled()
    }

    @Test
    fun aCommentThatWasBegunGoesOnBehindItsWords() {
        val events = mutableListOf<GithubItemEvent>()
        composeRule.setContent { TroupeTheme(dark = true, reducedMotion = true) { GithubItemScreen(GithubItemSamples.issueComposer, onEvent = { events += it }) } }
        val field = composeRule.onNode(hasSetTextAction() and hasContentDescription("Comment"))
        field.performTextInput(" Soon.")
        assertEquals(listOf<GithubItemEvent>(GithubItemEvent.Draft("I can reproduce it with `--repeat-each 10`. Looking now. Soon.")), events)
    }

    @Test
    fun aPullRequestAndAnIssueHaveTheSameTwoButtons() {
        val events = mutableListOf<GithubItemEvent>()
        var state by mutableStateOf(GithubItemSamples.pr)
        composeRule.setContent { TroupeTheme { GithubItemScreen(state, onEvent = { events += it }) } }
        composeRule.onNodeWithText("Comment").performClick()
        composeRule.onNodeWithText("Hand to an agent").performClick()
        state = GithubItemSamples.issue
        composeRule.onNodeWithText("Comment").performClick()
        composeRule.onNodeWithText("Hand to an agent").performClick()
        val once = listOf(GithubItemEvent.Composer(true), GithubItemEvent.HandOffSheet(true))
        assertEquals(once + once, events)
    }

    @Composable
    private fun BigText(content: @Composable () -> Unit) {
        val density = LocalDensity.current
        CompositionLocalProvider(LocalDensity provides Density(density.density, fontScale = 2f), content = content)
    }
}
