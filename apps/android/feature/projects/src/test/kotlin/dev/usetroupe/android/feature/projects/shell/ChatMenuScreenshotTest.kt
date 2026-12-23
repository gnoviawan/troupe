package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The chat header menu (v2 `J1`) and the delete confirm sheet (v2 `J2`) over the chat's top bar, at 412x915dp. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class ChatMenuScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val events = mutableListOf<ShellEvent>()

    private fun screen(state: ShellUiState, dark: Boolean = true) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) {
                    Column(Modifier.fillMaxSize()) {
                        ChatTopBar(state = state, onBack = {}, onEvent = { events += it })
                    }
                    ShellOverlays(state = state, onEvent = { events += it })
                }
            }
        }
    }

    private fun capture(name: String) {
        composeRule.waitForIdle()
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/chat-menu/$name.png")
    }

    @Test
    fun j1Dark() {
        screen(ShellSamples.chatMenu())
        capture("J1-chat-menu_dark")
    }

    @Test
    fun j1Light() {
        screen(ShellSamples.chatMenu(), dark = false)
        capture("J1-chat-menu_light")
    }

    @Test
    fun j2Dark() {
        screen(ShellSamples.deleteConfirm())
        capture("J2-delete-confirm_dark")
    }

    @Test
    fun j2Light() {
        screen(ShellSamples.deleteConfirm(), dark = false)
        capture("J2-delete-confirm_light")
    }

    @Test
    fun theMenuSendsEachRowsEventAndDeleteNamesTheChat() {
        screen(ShellSamples.chatMenu())
        composeRule.onNodeWithText("Reload chat").performClick()
        composeRule.onNodeWithText("Delete chat").performClick()
        assertEquals(listOf(ShellEvent.ReloadChat, ShellEvent.RequestDeleteChat("c-flaky")), events)
    }

    @Test
    fun theDeleteSheetConfirmsOrCancels() {
        screen(ShellSamples.deleteConfirm())
        composeRule.onNodeWithText("Delete this chat?").assertIsDisplayed()
        composeRule.onNodeWithText("Cancel").performClick()
        composeRule.onNodeWithText("Delete chat").performClick()
        assertEquals(listOf(ShellEvent.CancelDeleteChat, ShellEvent.ConfirmDeleteChat), events)
    }
}
