package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertHeightIsEqualTo
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * The live strip is 44dp tall (mockup `chat-working`). With nothing to say on the left (an idle
 * turn with past changes) it keeps only its segments, at the right, instead of an empty half.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class LiveStripLayoutTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val changes = ChangesCount(files = 2, added = 13, removed = 1, unseen = false)
    private val changesLabel = "Changes, 2 files, 13 added, 1 removed"

    private fun show(strip: LiveStrip) {
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                Box(Modifier.fillMaxWidth()) { LiveStripBar(strip, onTap = {}, onParent = {}) }
            }
        }
    }

    @Test
    fun `an idle strip keeps only its segments, at the right`() {
        val idle = LiveStrip(changes = changes)
        show(idle)
        composeRule.onAllNodesWithContentDescription(idle.label).assertCountEquals(0)
        val segment = composeRule.onNodeWithContentDescription(changesLabel).assertHeightIsEqualTo(44.dp).getBoundsInRoot()
        val root = composeRule.onRoot().getBoundsInRoot()
        assertTrue("segment sits in the right half: $segment of $root", segment.left > (root.left + root.right) / 2)
    }

    @Test
    fun `a working strip shows its step and is 44dp tall`() {
        val working = LiveStrip(status = StripStatus.Working("Running bun test login"), changes = changes)
        show(working)
        composeRule.onNodeWithContentDescription(working.label).assertHeightIsEqualTo(44.dp)
        composeRule.onNodeWithContentDescription(changesLabel).assertHeightIsEqualTo(44.dp)
    }
}
