package dev.usetroupe.android.feature.chat.github

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Pull request, issue and checks at the mockup's 412x915 dp phone viewport (`g-pr`, `g-merge`, `g-issue`, `g-checks`). */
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
}
