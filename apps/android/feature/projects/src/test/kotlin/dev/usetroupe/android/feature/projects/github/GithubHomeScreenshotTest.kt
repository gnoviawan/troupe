package dev.usetroupe.android.feature.projects.github

import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.projects.shell.ShellSamples
import dev.usetroupe.android.feature.projects.shell.Tab
import dev.usetroupe.android.feature.projects.shell.TroupeTabBar
import dev.usetroupe.android.feature.projects.shell.scope
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * The GitHub tab at 412x915 dp, named after the mockup frames they match (`g-home.png`,
 * `g-issues.png`, `g-signin.png`). Dark by default, light for the list and the sign-in card.
 * Reduced motion is on so the spinners hold still.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class GithubHomeScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun capture(name: String, state: GithubHomeUiState, dark: Boolean = true) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                GithubHomeScreen(
                    state = state,
                    scope = ShellSamples.home().scope(Tab.GitHub),
                    onEvent = {},
                    tabBar = { TroupeTabBar(current = Tab.GitHub, attentionCount = 1, onSelect = {}) },
                )
            }
        }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/$name.png")
    }

    @Test
    fun prsDark() = capture("g_home_dark", GithubHomeSamples.prs())

    @Test
    fun prsLight() = capture("g_home_light", GithubHomeSamples.prs(), dark = false)

    @Test
    fun issuesDark() = capture("g_issues_dark", GithubHomeSamples.issues())

    @Test
    fun checksDark() = capture("g_home_checks_dark", GithubHomeSamples.checks())

    @Test
    fun signedOutDark() = capture("g_signin_dark", GithubHomeSamples.signedOut())

    @Test
    fun signedOutLight() = capture("g_signin_light", GithubHomeSamples.signedOut(), dark = false)

    @Test
    fun cliMissingDark() = capture("g_cli_missing_dark", GithubHomeSamples.cliMissing())

    @Test
    fun notGithubDark() = capture("g_not_github_dark", GithubHomeSamples.notGithub())

    @Test
    fun emptyDark() = capture("g_home_empty_dark", GithubHomeSamples.empty())

    @Test
    fun loadingDark() = capture("g_home_loading_dark", GithubHomeSamples.loading())

    @Test
    fun failedDark() = capture("g_home_failed_dark", GithubHomeSamples.failed())

    @Test
    fun stateSheetDark() = capture("g_filter_state_dark", GithubHomeSamples.filterSheet())

    @Test
    fun labelsSheetDark() = capture("g_filter_labels_dark", GithubHomeSamples.labelsSheet())
}
