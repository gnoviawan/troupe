package dev.usetroupe.android.feature.chat.work

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.Density
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The plan and the tabs stand over the files of the Work sheet, and in a small window they leave them room. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34])
class WorkSheetRoomTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun theLastFileCanBeRead(textScale: Float = 1f) {
        val work = WorkFakes.chatWorking.state
        val files = (1..12).map { ChangedFile("src/file-$it.ts", "src", added = it, status = ChangedFileStatus.Modified) }
        composeRule.setContent {
            TroupeTheme(reducedMotion = true) {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, textScale)) {
                    ChatWorkScreen(work.copy(changes = work.changes.copy(files = files), canOpenGit = true), onEvent = {}, initialSheet = WorkTab.Changes) {}
                }
            }
        }
        composeRule.onNodeWithText("file-12.ts", substring = true).assertCanBeRead()
        composeRule.onNodeWithText("Open files").assertCanBeRead()
        composeRule.onNode(hasText("Background", substring = true) and hasClickAction()).assertCanBeRead()
        composeRule.onNodeWithText("Read the whole plan").assertCanBeRead()
    }

    private fun SemanticsNodeInteraction.assertCanBeRead() {
        if (hasAnyAncestor(hasScrollAction()).matches(fetchSemanticsNode())) performScrollTo()
        assertIsDisplayed()
        val node = fetchSemanticsNode()
        assertEquals("cut off", node.size.height.toFloat(), node.boundsInRoot.height, 2f)
    }

    @Test
    @Config(qualifiers = "w915dp-h412dp-xhdpi")
    fun onAPhoneOnItsSide() = theLastFileCanBeRead()

    @Test
    @Config(qualifiers = "w412dp-h448dp-xhdpi")
    fun onHalfOfTheScreen() = theLastFileCanBeRead()

    @Test
    @Config(qualifiers = "w360dp-h640dp-xhdpi")
    fun atTwiceTheText() = theLastFileCanBeRead(textScale = 2f)

    @Test
    @Config(qualifiers = "w412dp-h915dp-xhdpi")
    fun onAWholeScreen() = theLastFileCanBeRead()
}
