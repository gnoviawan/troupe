package dev.usetroupe.android.feature.chat.composer

import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The pill under the composer: chat spec v2 `.cmp .tl.pill`, labels as `AgentModelSelector.tsx:235-294`. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class ModelPillTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun show(picker: ModelPickerState) = composeRule.setContent {
        TroupeTheme(dark = true, reducedMotion = true) { ModelPill(picker, onClick = {}) }
    }

    @Test
    fun aKnownModelShowsItsNameThenTheEffort() {
        show(ComposerFakes.claude)
        composeRule.onNodeWithText("Opus 4.5", useUnmergedTree = true).assertExists()
        composeRule.onNodeWithText("\u00B7 High", useUnmergedTree = true).assertExists()
    }

    @Test
    fun withNoModelKnownTheAgentNameStandsInAndNoEffortShows() {
        show(ComposerFakes.claude.copy(label = "Claude Agent", models = ModelListState.NoChoice))
        composeRule.onNodeWithText("Claude Agent", useUnmergedTree = true).assertExists()
        composeRule.onAllNodesWithText("High", substring = true, useUnmergedTree = true).assertCountEquals(0)
    }

    @Test
    fun askFirstShowsNoModeIcon() {
        show(ComposerFakes.claude)
        composeRule.onAllNodesWithTag("pill-mode", useUnmergedTree = true).assertCountEquals(0)
    }

    @Test
    fun anyOtherModeShowsItsIcon() {
        show(ComposerFakes.claude.copy(modeId = "plan"))
        composeRule.onNodeWithTag("pill-mode", useUnmergedTree = true).assertExists()
    }
}
