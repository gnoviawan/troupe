package dev.usetroupe.android.feature.chat.transcript

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.requiredHeight
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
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
 * What is composed only once its room is known (a sheet) is composed in the middle of a layout, and that wakes the
 * follower of the live edge right there.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class FollowWhileLayingOutTest {
    @get:Rule
    val composeRule = createComposeRule()

    private var lines by mutableStateOf(20)
    private var sheet by mutableStateOf(true)

    /** Higher than the list. */
    private fun message() = TranscriptRow.User(key = "u1", messageId = "u1", text = (1..lines).joinToString("\n") { "Line $it" })

    private fun assertTheEndShows() {
        val last = composeRule.onNodeWithText("Line $lines", substring = true)
        last.assertIsDisplayed()
        assertTrue("the last words are above the edge", last.getUnclippedBoundsInRoot().bottom <= 200.dp)
    }

    @Test
    fun aChatUnderASheetShowsItsEnd() {
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                Box(Modifier.fillMaxSize()) {
                    Box(Modifier.requiredHeight(200.dp)) {
                        ChatTranscriptScreen(state = ChatTranscriptUiState(rows = listOf(message())), onEvent = {})
                    }
                    if (sheet) BoxWithConstraints { Text("Always allow?", Modifier.widthIn(max = maxWidth)) }
                }
            }
        }
        composeRule.onNodeWithText("Always allow?").assertIsDisplayed()
        assertTheEndShows()

        sheet = false
        composeRule.waitForIdle()
        lines = 30
        sheet = true
        composeRule.waitForIdle()
        assertTheEndShows()
    }
}
