package dev.usetroupe.android.feature.chat.transcript

import android.view.View
import androidx.compose.foundation.background
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetLayer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The menu of a message on a phone with a clock of 32 dp and a navigation of 48 dp. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class MessageMenuBarsTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val clock = 32.dp
    private val navigation = 48.dp

    /** Opens the menu of the message that says [words], and gives the top of its first row without the bars and with them. */
    private fun menuTops(name: String, words: String, vararg rows: TranscriptRow): Pair<Dp, Dp> {
        fun top() = composeRule.onNodeWithText("Copy").getUnclippedBoundsInRoot().top
        lateinit var view: View
        composeRule.setContent {
            view = LocalView.current
            TroupeTheme(dark = true, reducedMotion = true) {
                SheetLayer(Modifier.background(TroupeTheme.colors.terminalBg)) {
                    ChatTranscriptScreen(ChatTranscriptUiState(rows = rows.toList(), hero = TranscriptFakes.MarkdownCode.hero), onEvent = {}, composer = {})
                }
            }
        }
        composeRule.onNodeWithText(words, substring = true).performTouchInput { longClick() }
        composeRule.waitForIdle()
        val before = top()
        composeRule.runOnUiThread {
            fun px(dp: Dp) = (dp.value * view.resources.displayMetrics.density).toInt()
            ViewCompat.dispatchApplyWindowInsets(
                view,
                WindowInsetsCompat.Builder()
                    .setInsets(WindowInsetsCompat.Type.statusBars(), Insets.of(0, px(clock), 0, 0))
                    .setInsets(WindowInsetsCompat.Type.navigationBars(), Insets.of(0, 0, 0, px(navigation)))
                    .build(),
            )
        }
        composeRule.waitForIdle()
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/menu-bars/$name.png")
        return before to top()
    }

    private fun reply(key: String, paragraphs: Int) =
        TranscriptRow.Assistant(key = key, messageId = key, markdown = (1..paragraphs).joinToString("\n\n") { "Part $it of $key: the session is read before the redirect, so the test waits for it." })

    @Test
    fun besideAnAnswerTallerThanThePage() {
        val (before, after) = menuTops("tall", "Part 24 of long", reply("long", 24))
        assertTrue("without bars the first row is at $before", before < clock)
        assertTrue("the first row is at $after", after >= clock)
    }

    @Test
    fun aboveAShortAnswerItStaysWhereItWas() {
        val (before, after) = menuTops("fits", "Part 1 of short", reply("long", 8), reply("short", 1))
        assertEquals(before, after)
    }
}
