package dev.usetroupe.android.feature.chat.composer

import android.graphics.Bitmap
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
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

/** Chat v2 flow A (start a chat): A1 to A5, named after the spec's screens. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class StartMenusScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun setScreen(dark: Boolean, content: @Composable () -> Unit) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                CompositionLocalProvider(LocalMediaLoader provides InstantMediaLoader) {
                    Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) { content() }
                }
            }
        }
    }

    private fun capture(name: String) = composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/start/$name.png")

    private fun launcher(name: String, state: LauncherUiState, dark: Boolean = true) {
        setScreen(dark) { NewChatLauncherScreen(state, onEvent = {}, autoFocus = false) }
        capture(name)
    }

    private fun composer(name: String, state: ComposerUiState, dark: Boolean = true) {
        setScreen(dark) { ComposerScreen(state, onEvent = {}, opening = rememberComposerOpening(open = true)) }
        capture(name)
    }

    private fun photo(color: Int) = RecentPhoto(
        id = "content://media/external/images/media/$color",
        thumbnail = Bitmap.createBitmap(76, 76, Bitmap.Config.ARGB_8888).apply { eraseColor(color) }.asImageBitmap(),
    )

    private val photos = listOf(photo(0xFF5B2A3A.toInt()), photo(0xFFE9EDF2.toInt()), photo(0xFFE0A43A.toInt()), photo(0xFF1F5E52.toInt()))

    private fun addSheet(recent: RecentPhotos, attached: Set<String> = emptySet(), dark: Boolean = true, assist: ComposerAssist = MenuFakes.a4AddSheet.assist) {
        val state = MenuFakes.a4AddSheet
        setScreen(dark) {
            NewChatLauncherScreen(state.copy(sheet = null), onEvent = {}, autoFocus = false)
            AddToChatSheet(
                visible = true,
                enabled = true,
                assist = assist,
                attached = attached,
                onDismiss = {},
                onPick = {},
                onAssist = {},
                recent = RecentPhotoSource(recent, allow = {}, toggle = { _, _ -> }),
            )
        }
    }

    @Test fun a1NewChat() = launcher("a1-new-chat", MenuFakes.a1NewChat)

    @Test fun a1NewChatLight() = launcher("a1-new-chat-light", MenuFakes.a1NewChat, dark = false)

    @Test fun a2Mention() = launcher("a2-mention", MenuFakes.a2Mention)

    @Test fun a2MentionLight() = launcher("a2-mention-light", MenuFakes.a2Mention, dark = false)

    @Test fun a3Slash() = composer("a3-slash", MenuFakes.a3Slash)

    @Test fun a3SlashLight() = composer("a3-slash-light", MenuFakes.a3Slash, dark = false)

    @Test fun a3SlashNewChat() = launcher("a3-slash-new-chat", MenuFakes.a3SlashNewChat)

    @Test fun a3SlashSkillsFailed() = composer("a3-slash-skills-failed", MenuFakes.slashSkillsFailed)

    @Test fun a3SlashHostTooOld() = composer("a3-slash-host-too-old", MenuFakes.slashHostTooOld)

    @Test fun a2MentionFailed() = composer("a2-mention-failed", MenuFakes.mentionFailed)

    @Test fun a2MentionNoProject() = launcher("a2-mention-no-project", MenuFakes.mentionNoProject)

    @Test fun a4AddSheet() {
        addSheet(RecentPhotos.Shown(photos), attached = setOf(photos[1].id))
        capture("a4-add-sheet")
    }

    @Test fun a4AddSheetLight() {
        addSheet(RecentPhotos.Shown(photos), dark = false)
        capture("a4-add-sheet-light")
    }

    @Test fun a4AddSheetNeedsAccess() {
        addSheet(RecentPhotos.NeedsAccess)
        capture("a4-add-sheet-needs-access")
    }

    @Test fun a4AddSheetPartialAccess() {
        addSheet(RecentPhotos.Shown(photos.take(2), partial = true))
        capture("a4-add-sheet-partial")
    }

    @Test fun a4SkillsList() {
        addSheet(RecentPhotos.Shown(photos))
        composeRule.onNodeWithTag("attach-skills").performClick()
        composeRule.waitForIdle()
        composeRule.onNodeWithTag("attach-command-search").assertExists()
        capture("a4-skills-list")
    }

    /** The host cannot list skills: our own line sits under the commands, which stay usable. */
    private fun skillsListWithout(state: ComposerUiState, name: String, line: String) {
        addSheet(RecentPhotos.Shown(photos), assist = state.assist)
        composeRule.onNodeWithTag("attach-skills").performClick()
        composeRule.waitForIdle()
        composeRule.onNodeWithText("/review").assertIsDisplayed()
        composeRule.onNodeWithText(line).assertIsDisplayed()
        capture(name)
    }

    @Test fun a4SkillsHostTooOld() =
        skillsListWithout(MenuFakes.slashHostTooOld, "a4-skills-host-too-old", "Update Troupe on this computer to see skills here")

    @Test fun a4SkillsFailed() = skillsListWithout(MenuFakes.slashSkillsFailed, "a4-skills-failed", "Couldn't load skills")

    @Test fun a5Ready() = launcher("a5-ready", MenuFakes.a5Ready)

    @Test fun a5ReadyLight() = launcher("a5-ready-light", MenuFakes.a5Ready, dark = false)
}
