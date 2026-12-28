package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.pressKey
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.data.composer.PromptToken
import dev.usetroupe.android.core.data.composer.isPromptSentinel
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.transcript.ChatTranscriptScreen
import dev.usetroupe.android.feature.chat.transcript.ChatTranscriptUiState
import dev.usetroupe.android.feature.chat.transcript.TranscriptRow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Picked commands, skills and files on screen: the real field takes a pick, a Backspace and typing,
 * and the captures under `tokens/` show the draft and the bubble in both themes.
 */
@OptIn(ExperimentalTestApi::class)
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class TokenComposerTest {
    @get:Rule
    val composeRule = createComposeRule()

    private var state by mutableStateOf(MenuFakes.slashMenu.copy(draft = ComposerDraft()))

    private fun show(dark: Boolean = true, rows: List<TranscriptRow> = emptyList()) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                Column(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) {
                    Box(Modifier.weight(1f)) { if (rows.isNotEmpty()) ChatTranscriptScreen(ChatTranscriptUiState(rows = rows), onEvent = {}) }
                    ChatComposer(state, onEvent = { state = state.reduce(it) }, opening = rememberComposerOpening(open = true))
                }
            }
        }
    }

    private fun field(): SemanticsNodeInteraction = composeRule.onNode(hasSetTextAction())

    /** What the keyboard and the clipboard see. */
    private fun fieldText(): String = field().fetchSemanticsNode().config.getOrNull(SemanticsProperties.InputText)?.text.orEmpty()

    @Test
    fun `a command picked from the menu is one unit in the real field`() {
        show()
        field().performClick()
        field().performTextInput("Please /rev")
        composeRule.onNodeWithContentDescription("/review, Review the changes so far").performClick()
        composeRule.waitForIdle()
        assertEquals("Please /review ", fieldText())
        assertEquals("Please \uE004review\uE005 ", state.draft.displayText())

        field().performTextInput("the diff")
        assertEquals("Please /review the diff", fieldText())

        // The caret steps over the command, and one Backspace behind it takes it whole.
        field().performSemanticsAction(SemanticsActions.SetSelection) { it(15, 15, true) }
        field().performKeyInput { pressKey(Key.DirectionLeft) }
        composeRule.waitForIdle()
        assertEquals(14, state.draft.caret)
        field().performKeyInput { pressKey(Key.DirectionLeft) }
        composeRule.waitForIdle()
        assertEquals(7, state.draft.caret)
        field().performKeyInput { pressKey(Key.DirectionRight) }
        composeRule.waitForIdle()
        assertEquals(14, state.draft.caret)
        field().performKeyInput { pressKey(Key.Backspace) }
        composeRule.waitForIdle()
        assertEquals("Please  the diff", fieldText())
        assertTrue(state.draft.tokens.isEmpty())
    }

    @Test
    fun `a sent message comes back into the field with its pills`() {
        val row = TranscriptRow.User("u1", "u1", DISPLAY)
        assertTrue(row.copyText.none(::isPromptSentinel))
        show(rows = listOf(row))
        composeRule.runOnIdle { state = state.copy(draft = ComposerDraft.fromDisplay(row.editText)) }
        composeRule.waitForIdle()
        assertEquals("/review with bmad-build in login.ts and src/routes/ please", fieldText())
        assertEquals(DISPLAY, state.draft.displayText())
    }

    private fun capture(name: String, dark: Boolean) {
        state = state.copy(
            draft = ComposerDraft.fromDisplay(DISPLAY),
            busy = true,
            queue = listOf(QueuedPrompt("q1", "/compact keep the plan", editText = "\uE004compact\uE005 keep the plan")),
        )
        show(
            dark,
            listOf(
                TranscriptRow.User("u1", "u1", PromptToken.Command("review").raw + " the last change"),
                TranscriptRow.User("u2", "u2", "Plan it with " + PromptToken.Skill("bmad-build").raw + " first"),
                TranscriptRow.User("u3", "u3", "Look at " + PromptToken.File("login.ts", "/w/src/auth/login.ts").raw + " and " + PromptToken.File("src/routes/", "/w/src/routes/").raw),
                TranscriptRow.User("u4", "u4", DISPLAY),
                TranscriptRow.User(
                    "u5",
                    "u5",
                    "Why " + PromptToken.Context("the session token is refreshed twice", null).raw + " here? Use " + PromptToken.Tool("browser").raw,
                ),
            ),
        )
        composeRule.waitForIdle()
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/tokens/$name.png")
    }

    @Test fun draftAndBubbleDark() = capture("tokens-dark", dark = true)

    @Test fun draftAndBubbleLight() = capture("tokens-light", dark = false)

    private companion object {
        val DISPLAY = PromptToken.Command("review").raw + " with " + PromptToken.Skill("bmad-build").raw + " in " +
            PromptToken.File("login.ts", "/w/src/auth/login.ts").raw + " and " + PromptToken.File("src/routes/", "/w/src/routes/").raw + " please"
    }
}
