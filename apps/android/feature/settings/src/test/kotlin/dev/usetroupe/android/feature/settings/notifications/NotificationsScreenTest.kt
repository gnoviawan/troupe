package dev.usetroupe.android.feature.settings.notifications

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class NotificationsScreenTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val events = mutableListOf<NotificationsEvent>()

    /** As the mockup draws it: two kinds on, the lock screen rows off. */
    private val chosen = NotificationsUiState(on = setOf(NotificationSwitch.NeedsYou, NotificationSwitch.Problems))

    private val refused = NotificationsUiState(
        notes = listOf(NotificationsNote(NotificationsCopy.PHONE_OFF, NoteAction.OpenPhoneSettings)),
    )

    private fun show(state: NotificationsUiState, dark: Boolean = true, fontScale: Float = 1f) = composeRule.setContent {
        CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, fontScale)) {
            TroupeTheme(dark = dark, reducedMotion = true) { NotificationsScreen(state) { events += it } }
        }
    }

    private fun shot(name: String) = composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/$name.png")

    @Test
    fun theSwitchesOfTheMockup() {
        show(chosen)
        shot("s-notif_dark")
        listOf(
            "Notifications",
            "On this phone, for every computer.",
            "A question, a plan or a command to allow",
            "The work stopped before the end",
            "The agent is done and you were away",
            "Lock screen",
            "Off means only the chat title",
        ).forEach { composeRule.onNodeWithText(it).assertExists() }
        composeRule.onNodeWithText("Needs you").assertIsOn()
        composeRule.onNodeWithText("Failed or at a limit").assertIsOn()
        composeRule.onNodeWithText("Finished").assertIsOff()
        composeRule.onNodeWithText("Show the command").assertIsOff().assertIsEnabled()
        composeRule.onNodeWithText("Allow and Reject buttons").assertIsOff().assertIsEnabled()
    }

    @Test
    fun light() {
        show(chosen, dark = false)
        shot("s-notif_light")
    }

    @Test
    fun everythingOn() {
        show(NotificationsUiState(on = NotificationSwitch.entries.toSet()))
        shot("s-notif_all_dark")
        composeRule.onNodeWithText("Android asks you to unlock first").assertExists()
    }

    @Test
    fun aRowAsksForItsSwitch() {
        show(chosen)
        composeRule.onNodeWithText("Finished").assertHeightIsAtLeast(48.dp).performClick()
        composeRule.onNodeWithText("Needs you").performClick()
        composeRule.onNodeWithText("Allow and Reject buttons").performClick()
        composeRule.onNodeWithContentDescription("Back").performClick()
        assertEquals(
            listOf(
                NotificationsEvent.Turn(NotificationSwitch.Finished, true),
                NotificationsEvent.Turn(NotificationSwitch.NeedsYou, false),
                NotificationsEvent.Turn(NotificationSwitch.AnswerButtons, true),
                NotificationsEvent.Back,
            ),
            events,
        )
    }

    @Test
    fun theLockScreenRowsWaitForNeedsYou() {
        show(NotificationsUiState(on = setOf(NotificationSwitch.Finished)))
        composeRule.onNodeWithText("Show the command").assertIsNotEnabled()
        composeRule.onNodeWithText("Allow and Reject buttons").assertIsNotEnabled()
    }

    @Test
    fun anOlderPhoneHasNoButtonsRow() {
        show(chosen.copy(canAskToUnlock = false))
        composeRule.onNodeWithText("Allow and Reject buttons").assertDoesNotExist()
        composeRule.onNodeWithText("Show the command").assertExists()
    }

    @Test
    fun refusedByAndroidSaysWhatToDo() {
        show(refused)
        shot("s-notif_refused_dark")
        composeRule.onNodeWithText("Open phone settings").performClick()
        assertEquals(listOf(NotificationsEvent.Act(NoteAction.OpenPhoneSettings)), events)
    }

    @Test
    fun atTwiceTheTextSizeEveryRowCanBeReached() {
        show(refused.copy(on = chosen.on), fontScale = 2f)
        shot("s-notif_text200_dark")
        composeRule.onNodeWithText("Allow and Reject buttons").performScrollTo().performClick()
        assertEquals(listOf(NotificationsEvent.Turn(NotificationSwitch.AnswerButtons, true)), events)
    }
}
