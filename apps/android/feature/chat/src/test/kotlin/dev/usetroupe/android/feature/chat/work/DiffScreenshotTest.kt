package dev.usetroupe.android.feature.chat.work

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The full-screen diff (mockup `d-diff`) at the PWA's 412x915 dp phone viewport. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class DiffScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val path = "/work/troupe/tests/e2e/login.spec.ts"

    private val loginSpec = FileDiffUiState(
        file = ChangedFile(path = path, dir = "tests/e2e", added = 12, removed = 1),
        edits = listOf(diffHunks(LoginSpecDiff.old, LoginSpecDiff.new)),
        position = 1,
        total = 2,
        next = "/work/troupe/src/auth.ts",
    )

    private fun show(dark: Boolean, wrap: Boolean, state: FileDiffUiState = loginSpec) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                FileDiffScreen(path = path, state = state, onEvent = {}, initialWrap = wrap)
            }
        }
    }

    private fun capture(name: String) = composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/work/$name.png")

    @Test fun wrapped() {
        show(dark = true, wrap = true)
        capture("d-diff")
    }

    @Test fun wrappedLight() {
        show(dark = false, wrap = true)
        capture("d-diff_light")
    }

    @Test fun unwrapped() {
        show(dark = true, wrap = false)
        capture("d-diff_nowrap")
    }

    @Test fun unwrappedLight() {
        show(dark = false, wrap = false)
        capture("d-diff_nowrap_light")
    }

    @Test fun unfolded() {
        show(dark = true, wrap = true)
        composeRule.onNodeWithText("13 unchanged lines").performClick()
        composeRule.waitForIdle()
        capture("d-diff_unfolded")
    }

    @Test fun aFileStagedInPart() {
        val second = diffHunks(LoginSpecDiff.new, LoginSpecDiff.new.replace("5_000", "10_000"))
        show(dark = true, wrap = true, state = loginSpec.copy(edits = listOf(second) + loginSpec.edits, labels = listOf("Staged", "Not staged")))
        composeRule.onNodeWithText("Staged").assertIsDisplayed()
        composeRule.onNodeWithText("Not staged").assertIsDisplayed()
        composeRule.onNodeWithText("Change 1 of 2").assertDoesNotExist()
        capture("d-diff_staged_in_part")
    }

    @Test fun twoEdits() {
        val second = diffHunks(LoginSpecDiff.new, LoginSpecDiff.new.replace("5_000", "10_000"))
        show(dark = true, wrap = true, state = loginSpec.copy(edits = loginSpec.edits + listOf(second)))
        capture("d-diff_two_edits")
    }
}
