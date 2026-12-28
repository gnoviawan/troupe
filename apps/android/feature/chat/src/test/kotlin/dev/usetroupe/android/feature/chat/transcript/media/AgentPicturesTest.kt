package dev.usetroupe.android.feature.chat.transcript.media

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.transcript.markdown.AgentProse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Every way an agent writes a picture into its reply asks for the picture. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class AgentPicturesTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val asked = mutableListOf<String>()
    private val loader = object : MediaLoader {
        override suspend fun image(url: String, maxPx: Int): ImageBitmap? {
            asked += url
            return null
        }

        override suspend fun videoInfo(url: String): VideoInfo? = null
    }

    @Composable
    private fun Reply(markdown: String) {
        TroupeTheme(dark = true, reducedMotion = true) {
            CompositionLocalProvider(LocalMediaLoader provides loader) {
                Column(
                    Modifier.fillMaxSize().background(TroupeTheme.colors.terminalBg).padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) { AgentProse(markdown, streaming = false) }
            }
        }
    }

    private fun asks(markdown: String, ending: String) {
        composeRule.setContent { Reply(markdown) }
        composeRule.waitForIdle()
        assertTrue("asked for $asked", asked.any { it.endsWith(ending) })
    }

    @Test
    fun `a file by its full path`() = asks("![Sales](/work/alpha/sales.png)", "/work/alpha/sales.png")

    @Test
    fun `a file with spaces in its name`() = asks("![Sales](https://example.test/my sales.png)", "sales.png")

    @Test
    fun `a picture in a sentence`() = asks("Here it is: ![Sales](https://example.test/sales.png)", "sales.png")

    @Test
    fun `a picture in a heading`() = asks("## Sales ![Sales](https://example.test/sales.png)", "sales.png")

    @Test
    fun `a picture in a table`() = asks("| Before |\n| --- |\n| ![Sales](https://example.test/sales.png) |", "sales.png")

    @Test
    fun `a link to a picture`() = asks("See [the chart](/work/alpha/sales.png) for more.", "/work/alpha/sales.png")

    @Test
    fun `the ways in one reply`() {
        composeRule.setContent {
            Reply(
                "The chart is done.\n\n![Sales chart](charts/sales.png)\n\nIn a sentence: ![Costs](charts/costs.png)\n\n" +
                    "See [the plan](docs/plan.png) for the rest.\n\n| Before | After |\n| --- | --- |\n| ![Before](a.png) | ![After](b.png) |",
            )
        }
        composeRule.waitForIdle()
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/V57-ways-dark.png")
    }
}
