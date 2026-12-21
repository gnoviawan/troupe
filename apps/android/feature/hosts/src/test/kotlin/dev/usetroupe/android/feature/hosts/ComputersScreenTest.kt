package dev.usetroupe.android.feature.hosts

import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Settings › Computers against mockup `b-computers`. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class ComputersScreenTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val events = mutableListOf<HostPickerEvent>()
    private var backs = 0

    private val studio = HostRowUi(
        id = "studio",
        name = "Studio",
        status = HostStatusWord.Online,
        routeLabel = "relay",
        isActive = true,
        routeDetail = "Relay",
        lastSeenDetail = "Now",
        pairedLabel = "Dec 2",
    )
    private val laptop = HostRowUi(
        id = "laptop",
        name = "Laptop",
        status = HostStatusWord.Offline,
        lastSeenLabel = "2m",
        routeDetail = "Same Wi-Fi (last time)",
        lastSeenDetail = "2 minutes ago",
        pairedLabel = "Dec 12",
    )
    private val state = HostPickerUiState(hosts = listOf(studio, laptop))

    private fun show(s: HostPickerUiState = state, dark: Boolean = true) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                ComputersScreen(s, onBack = { backs++ }) { events += it }
            }
        }
        composeRule.waitForIdle()
    }

    private fun shot(name: String) = composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/$name.png")

    @Test
    fun everyComputerIsACardWithItsDetails() {
        show()
        listOf("Studio", "via relay", "In use", "Relay", "Now", "Dec 2", "Laptop", "last seen 2m", "Same Wi-Fi (last time)", "2 minutes ago", "Dec 12")
            .forEach { composeRule.onNodeWithText(it).assertExists() }
        shot("b-computers_dark")
        composeRule.onNodeWithText(ComputersCopy.COPY_LOG).performScrollTo()
    }

    @Test
    fun theLightThemeDrawsTheSameCards() {
        show(dark = false)
        shot("b-computers_light")
    }

    @Test
    fun cardButtonsAndRowsAreEvents() {
        show()
        composeRule.onNodeWithContentDescription("Rename Laptop").performClick()
        composeRule.onNodeWithContentDescription("Remove Laptop").performClick()
        composeRule.onNodeWithText(ComputersCopy.ADD).performClick()
        composeRule.onNodeWithText(ComputersCopy.COPY_LOG).performScrollTo().performClick()
        composeRule.onNodeWithContentDescription(ComputersCopy.BACK).performClick()

        assertEquals(
            listOf(
                HostPickerEvent.StartRename("laptop"),
                HostPickerEvent.RequestRemove("laptop"),
                HostPickerEvent.AddHost,
                HostPickerEvent.CopyConnectionLog,
            ),
            events,
        )
        assertEquals(1, backs)
    }

    @Test
    fun renameIsAFieldInsideTheCard() {
        show(state.copy(renamingId = "laptop", renameValue = "Work laptop"))
        shot("b-computers_rename_dark")
        composeRule.onNodeWithText(ComputersCopy.SAVE).performClick()
        assertEquals(listOf<HostPickerEvent>(HostPickerEvent.SaveRename), events)
    }

    @Test
    fun removeAsksFirst() {
        show(state.copy(removeTarget = laptop))
        composeRule.onNodeWithText("Remove Laptop?").assertExists()
        shot("b-computers_remove_dark")
    }

    @Test
    fun aCopiedLogSaysSo() {
        show(state.copy(logCopied = true))
        composeRule.onNodeWithText(ComputersCopy.COPIED).performScrollTo()
        shot("b-computers_copied_dark")
    }
}
