package dev.usetroupe.android.feature.projects.files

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
 * The Files tab at 412x915 dp, named after the mockup frames they match (`f-files.png`,
 * `f-changes.png` and so on). Dark by default, light where the mockup has a light frame. Reduced
 * motion is on so the spinners hold still.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class FilesScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun capture(name: String, state: FilesUiState, dark: Boolean = true) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                FilesScreen(
                    state = state,
                    scope = ShellSamples.home().scope(Tab.Files),
                    onEvent = {},
                    tabBar = { TroupeTabBar(current = Tab.Files, attentionCount = 1, onSelect = {}) },
                )
            }
        }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/$name.png")
    }

    @Test
    fun filesDark() = capture("f_files_dark", FilesSamples.files())

    @Test
    fun filesLight() = capture("f_files_light", FilesSamples.files(), dark = false)

    @Test
    fun fileActionsDark() = capture("f_file_actions_dark", FilesSamples.fileActions())

    @Test
    fun deleteConfirmDark() = capture("f_delete_confirm_dark", FilesSamples.deleteConfirm())

    @Test
    fun changesDark() = capture("f_changes_dark", FilesSamples.changes())

    @Test
    fun changesLight() = capture("f_changes_light", FilesSamples.changes(), dark = false)

    @Test
    fun branchDark() = capture("f_branch_dark", FilesSamples.branchSheet())

    @Test
    fun filesEmptyDark() = capture("f_files_empty_dark", FilesSamples.empty())

    @Test
    fun filesFailedDark() = capture("f_files_failed_dark", FilesSamples.failed())

    @Test
    fun changesCleanDark() = capture("f_changes_clean_dark", FilesSamples.clean())

    @Test
    fun filesReadOnlyDark() = capture("f_files_readonly_dark", FilesSamples.readOnly())
}
