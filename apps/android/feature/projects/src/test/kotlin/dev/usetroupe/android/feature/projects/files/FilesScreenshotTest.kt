package dev.usetroupe.android.feature.projects.files

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.Density
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.projects.shell.ScopeLink
import dev.usetroupe.android.feature.projects.shell.ScopeUi
import dev.usetroupe.android.feature.projects.shell.Tab
import dev.usetroupe.android.feature.projects.shell.TroupeTabBar
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * The Files tab at 412x915 dp, the first three named after the mockup screens they match (`t-files`,
 * `t-push`, `t-files2`). Reduced motion is on so the spinners hold still.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class FilesScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val studio = ScopeUi("troupe-web", "Studio", branch = "main")

    private fun capture(name: String, state: FilesUiState, dark: Boolean = true, scope: ScopeUi = studio, fontScale: Float = 1f, menu: Boolean = false) {
        composeRule.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, fontScale)) {
                TroupeTheme(dark = dark, reducedMotion = true) {
                    FilesScreen(
                        state = state,
                        scope = scope,
                        onEvent = {},
                        tabBar = { TroupeTabBar(current = Tab.Files, attentionCount = 3, onSelect = {}) },
                    )
                }
            }
        }
        if (menu) composeRule.onNodeWithContentDescription("More for files").performClick()
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/$name.png")
    }

    private val offline = studio.copy(link = ScopeLink.Offline, since = "14:02")

    @Test
    fun changesDark() = capture("t_files_dark", FilesSamples.changes())

    @Test
    fun changesLight() = capture("t_files_light", FilesSamples.changes(), dark = false)

    @Test
    fun pushDark() = capture("t_push_dark", FilesSamples.push())

    @Test
    fun pushLight() = capture("t_push_light", FilesSamples.push(), dark = false)

    @Test
    fun menuDark() = capture("t_files2_dark", FilesSamples.files(), menu = true)

    @Test
    fun menuLight() = capture("t_files2_light", FilesSamples.files(), dark = false, menu = true)

    @Test
    fun allFilesLight() = capture("files_all_light", FilesSamples.files(), dark = false)

    @Test
    fun committed() = capture("files_committed_dark", FilesSamples.committed())

    @Test
    fun noChanges() = capture("files_clean_dark", FilesSamples.clean())

    @Test
    fun onlyPushLeft() = capture("files_clean_push_dark", FilesSamples.cleanToPush())

    @Test
    fun twoHundredChanges() = capture("files_200_dark", FilesSamples.many())

    @Test
    @Config(qualifiers = "w360dp-h640dp-xxhdpi")
    fun twoHundredChangesSmallPhone() = capture("files_200_small_light", FilesSamples.many(), dark = false)

    @Test
    fun stagedOnTheComputer() = capture("files_staged_dark", FilesSamples.staged())

    @Test
    fun longMessage() = capture("files_message_dark", FilesSamples.longMessage())

    @Test
    fun committing() = capture("files_committing_dark", FilesSamples.committing())

    @Test
    fun pushRejected() = capture("files_push_rejected_dark", FilesSamples.pushRejected())

    @Test
    fun commitRefused() = capture("files_commit_refused_light", FilesSamples.commitRefused(), dark = false)

    @Test
    fun awayDark() = capture("files_away_dark", FilesSamples.away(), scope = offline)

    @Test
    fun awayLight() = capture("files_away_light", FilesSamples.away(), dark = false, scope = offline)

    @Test
    fun awayAllFiles() = capture("files_away_all_dark", FilesSamples.awayFiles(), scope = offline)

    @Test
    fun awayMenu() = capture("files_away_menu_dark", FilesSamples.awayFiles(), scope = offline, menu = true)

    @Test
    fun awayBeforeReading() = capture("files_away_empty_dark", FilesSamples.awayBeforeReading(), scope = offline)

    @Test
    fun readOnly() = capture("files_readonly_dark", FilesSamples.readOnly())

    @Test
    fun folder() = capture("files_folder_dark", FilesSamples.folder())

    @Test
    fun emptyFolder() = capture("files_folder_empty_dark", FilesSamples.emptyFolder())

    @Test
    fun folderFailed() = capture("files_folder_failed_dark", FilesSamples.failed())

    @Test
    fun fileActions() = capture("files_actions_dark", FilesSamples.fileActions())

    @Test
    fun deleteConfirm() = capture("files_delete_dark", FilesSamples.deleteConfirm())

    @Test
    fun branches() = capture("files_branches_dark", FilesSamples.branchSheet())

    @Test
    fun largeText() = capture("files_large_text_dark", FilesSamples.staged(), fontScale = 2f)

    @Test
    @Config(qualifiers = "w360dp-h640dp-xxhdpi")
    fun largeTextRejectedSmallPhone() = capture("files_large_text_small_dark", FilesSamples.pushRejected(), fontScale = 2f)
}
