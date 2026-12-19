package dev.usetroupe.android.feature.hosts

import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The picker's rows open their host; the rename pencil and rename mode do not (X1 bug 1). */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class HostPickerInteractionTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val events = mutableListOf<HostPickerEvent>()

    private fun show(state: HostPickerUiState, overlay: Boolean = false) {
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                HostPickerScreen(state, { events += it }, overlay = overlay)
            }
        }
        composeRule.waitForIdle()
    }

    private val isButton = SemanticsMatcher.expectValue(SemanticsProperties.Role, Role.Button)

    @Test
    fun tappingARowSelectsItsHost() {
        show(HostsFakes.picker)

        composeRule.onNodeWithText("studio-mac").performClick()

        assertEquals(listOf<HostPickerEvent>(HostPickerEvent.SelectHost("host-studio-mac")), events)
    }

    @Test
    fun theRowIsOneButtonWithATouchTarget() {
        show(HostsFakes.picker, overlay = true)

        composeRule.onNode(hasClickAction() and isButton and hasText("build-box", substring = true), useUnmergedTree = false)
            .assertHeightIsAtLeast(48.dp)
            .performClick()

        assertEquals(listOf<HostPickerEvent>(HostPickerEvent.SelectHost("host-build-box")), events)
    }

    @Test
    fun theRenamePencilRenamesWithoutSelecting() {
        show(HostsFakes.picker)

        composeRule.onNode(hasContentDescription("Rename studio-mac")).performClick()

        assertEquals(listOf<HostPickerEvent>(HostPickerEvent.StartRename("host-studio-mac")), events)
    }

    @Test
    fun aRowInRenameModeDoesNotSelect() {
        show(HostsFakes.pickerRename)

        composeRule.onNodeWithText("Save").performClick()

        assertFalse(events.any { it is HostPickerEvent.SelectHost })
        assertEquals(listOf<HostPickerEvent>(HostPickerEvent.SaveRename), events)
    }

    @Test
    fun copyConnectionLogIsAQuietRow() {
        show(HostsFakes.picker, overlay = true)

        composeRule.onNodeWithText(HostsCopy.COPY_CONNECTION_LOG).performScrollTo().performClick()

        assertEquals(listOf<HostPickerEvent>(HostPickerEvent.CopyConnectionLog), events)
    }
}
