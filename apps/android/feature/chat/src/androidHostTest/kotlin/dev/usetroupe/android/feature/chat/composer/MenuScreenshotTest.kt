package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.transcript.media.InstantMediaLoader
import dev.usetroupe.android.feature.chat.transcript.media.LocalMediaLoader
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The `@` and `/` menus and the attachment chips, named after mockup `c-attach`. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class MenuScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun capture(name: String, dark: Boolean, content: @Composable () -> Unit) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                CompositionLocalProvider(LocalMediaLoader provides InstantMediaLoader) {
                    Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) { content() }
                }
            }
        }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/menus/$name.png")
    }

    private fun composer(name: String, state: ComposerUiState, dark: Boolean = true) =
        capture(name, dark) { ComposerScreen(state, onEvent = {}, opening = rememberComposerOpening(open = true)) }

    /** Two files go along and a third was refused, in a room with no line left to say why. */
    private fun low(name: String) = capture(name, dark = true) {
        Column {
            Box(Modifier.weight(1f))
            Box(Modifier.height(100.dp)) {
                ComposerScreen(
                    MenuFakes.attachments.copy(assist = MenuFakes.attachRefused.assist),
                    onEvent = {},
                    opening = rememberComposerOpening(open = true),
                )
            }
        }
    }

    private fun launcher(name: String, state: LauncherUiState, dark: Boolean = true) =
        capture(name, dark) { HomePage(state) }

    @Test fun mentionResults() = composer("mention-results", MenuFakes.mentionResults)

    @Test fun mentionResultsLight() = composer("mention-results-light", MenuFakes.mentionResults, dark = false)

    @Test fun mentionChats() = composer("mention-chats", MenuFakes.mentionChats)

    @Test fun mentionChatsLight() = composer("mention-chats-light", MenuFakes.mentionChats, dark = false)

    @Test fun mentionLoading() = composer("mention-loading", MenuFakes.mentionLoading)

    @Test fun mentionEmptyQuery() = composer("mention-empty-query", MenuFakes.mentionEmpty)

    @Test fun mentionNoMatches() = composer("mention-no-matches", MenuFakes.mentionNoMatches)

    @Test fun slashMenu() = composer("slash-menu", MenuFakes.slashMenu)

    @Test fun slashFuzzy() = composer("slash-fuzzy", MenuFakes.slashFuzzy)

    @Test fun slashMenuLight() = composer("slash-menu-light", MenuFakes.slashMenu, dark = false)

    @Test fun slashFiltered() = composer("slash-filtered", MenuFakes.slashFiltered)

    @Test fun slashEmpty() = composer("slash-empty", MenuFakes.slashEmpty)

    @Test fun attachmentChips() = composer("composer-attachments", MenuFakes.attachments)

    @Test fun attachmentChipsLight() = composer("composer-attachments-light", MenuFakes.attachments, dark = false)

    @Test fun attachRefused() = composer("composer-attach-refused", MenuFakes.attachRefused)

    @Test fun attachRefusedLow() = low("composer-attach-refused-low")

    @Test
    @Config(qualifiers = "w360dp-h780dp-xxhdpi")
    fun attachRefusedLowNarrow() = low("composer-attach-refused-low-narrow")

    @Test
    @Config(qualifiers = "w360dp-h780dp-xxhdpi", fontScale = 2f)
    fun attachRefusedLowLargeText() = low("composer-attach-refused-low-large-text")

    @Test fun launcherSlashSkillsOnly() = launcher("new-chat-slash-skills", MenuFakes.launcherSlash)

    @Test fun launcherMention() = launcher("new-chat-mention", MenuFakes.launcherMention)
}
