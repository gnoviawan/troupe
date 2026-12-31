package dev.usetroupe.android.feature.chat.files

import androidx.compose.ui.test.assertHasClickAction
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.work.ChangedFileStatus
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The file viewer, Markdown preview, editor and conflict card at the PWA's 412x915 dp phone viewport. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class FileViewScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun capture(name: String, state: FileViewUiState, dark: Boolean = true) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) { FileViewScreen(state, onEvent = {}) }
        }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/files/$name.png")
    }

    @Test fun viewer() {
        capture("f_viewer_dark", FileViewSamples.viewer)
        composeRule.onNodeWithContentDescription("See changes, Modified, 18 added, 4 removed").assertHasClickAction()
    }

    @Test
    @Config(qualifiers = "w320dp-h740dp-xxhdpi")
    fun viewerNarrow() = capture(
        "f_viewer_320_dark",
        FileViewSamples.viewer.copy(git = FileGitStrip(ChangedFileStatus.Modified, added = 1284, removed = 976, staged = true)),
    )

    @Test fun viewerLight() = capture("f_viewer_light", FileViewSamples.viewer, dark = false)

    @Test fun viewerNoWrap() = capture("f_viewer_nowrap_dark", FileViewSamples.viewerNoWrap)

    @Test fun readOnly() = capture("f_viewer_read_only_dark", FileViewSamples.viewer.copy(readOnlyReason = "This phone can only watch. Ask for full access on Studio."))

    @Test fun markdown() = capture("f_markdown_dark", FileViewSamples.markdownPreview)

    @Test fun markdownLight() = capture("f_markdown_light", FileViewSamples.markdownPreview, dark = false)

    @Test fun markdownSource() = capture("f_markdown_source_dark", FileViewSamples.markdownSource)

    @Test fun editor() = capture("f_editor_dark", FileViewSamples.editor)

    @Test fun editorLight() = capture("f_editor_light", FileViewSamples.editor, dark = false)

    @Test fun conflict() = capture("f_conflict_dark", FileViewSamples.conflict)

    @Test fun conflictLight() = capture("f_conflict_light", FileViewSamples.conflict, dark = false)

    @Test fun leaveConfirm() = capture("f_leave_confirm_dark", FileViewSamples.leaveConfirm)

    @Test fun leaveConfirmLight() = capture("f_leave_confirm_light", FileViewSamples.leaveConfirm, dark = false)

    @Test fun unsupported() {
        capture("f_unsupported_dark", FileViewSamples.unsupported)
        composeRule.onNodeWithText("Try again").assertDoesNotExist()
    }
}
