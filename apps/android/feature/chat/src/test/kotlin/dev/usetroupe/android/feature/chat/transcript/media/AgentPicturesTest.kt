package dev.usetroupe.android.feature.chat.transcript.media

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Shader
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.data.composer.SentAttachment
import dev.usetroupe.android.core.data.composer.SentMedia
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.transcript.markdown.AgentProse
import dev.usetroupe.android.feature.chat.transcript.markdown.LocalMarkdownActions
import dev.usetroupe.android.feature.chat.transcript.markdown.MarkdownActions
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.flow.flowOf
import org.junit.Assert.assertEquals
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
    private val opened = mutableListOf<Pair<List<String>, Int>>()

    /** Named after what each one is: a picture's shape, or why it is missing. */
    private val loader = object : MediaLoader {
        override suspend fun image(url: String, maxPx: Int): ImageBitmap? = null

        override fun shown(url: String, maxPx: Int): ImageBitmap? {
            asked += url
            return if ("missing" in url || "old" in url || "big" in url || "loading" in url || "away" in url) null else gradient(url.hashCode())
        }

        override fun follow(url: String, maxPx: Int, works: Boolean): Flow<MediaImageState> = when {
            "away" in url -> flowOf(MediaImageState.Failed(MediaFailure.Away))
            "missing" in url -> flowOf(MediaImageState.Failed(MediaFailure.NotFound))
            "old" in url -> flowOf(MediaImageState.Failed(MediaFailure.HostTooOld))
            "big" in url -> flowOf(MediaImageState.Failed(MediaFailure.TooLarge(30_000_000, 26_214_400)))
            else -> emptyFlow()
        }

        override suspend fun videoInfo(url: String): VideoInfo? =
            if ("away" in url) VideoInfo(null, null, failure = MediaFailure.Away) else VideoInfo(null, null, sizeBytes = 4_200_000)
    }

    private fun gradient(seed: Int): ImageBitmap {
        val bitmap = Bitmap.createBitmap(480, 300, Bitmap.Config.ARGB_8888)
        val color = 0xFF000000.toInt() or (seed and 0x7F7F7F) or 0x203040
        val paint = Paint().apply { shader = LinearGradient(0f, 0f, 480f, 300f, color, 0xFFE0A050.toInt(), Shader.TileMode.CLAMP) }
        Canvas(bitmap).drawRect(0f, 0f, 480f, 300f, paint)
        return bitmap.asImageBitmap()
    }

    private val actions = MarkdownActions(onMedia = { items, index -> opened += items.map { it.alt } to index })

    @Composable
    private fun Page(dark: Boolean = true, scale: Float = 1f, content: @Composable () -> Unit) {
        TroupeTheme(dark = dark, reducedMotion = true) {
            CompositionLocalProvider(
                LocalMediaLoader provides loader,
                LocalMediaPlace provides MediaPlace("host-a", "/work/alpha"),
                LocalMarkdownActions provides actions,
                LocalDensity provides Density(LocalDensity.current.density, scale),
            ) {
                Column(
                    Modifier.fillMaxSize().background(TroupeTheme.colors.terminalBg).verticalScroll(rememberScrollState()).padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) { content() }
            }
        }
    }

    @Composable
    private fun Reply(markdown: String) = Page { AgentProse(markdown, streaming = false) }

    private fun capture(name: String) {
        composeRule.waitForIdle()
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/$name.png")
    }

    private fun asks(markdown: String, ending: String) {
        composeRule.setContent { Reply(markdown) }
        composeRule.waitForIdle()
        assertTrue("asked for $asked", asked.any { it.endsWith(ending) })
    }

    @Test
    fun `a file by its full path`() = asks("![Sales](/work/alpha/sales.png)", "/work/alpha/sales.png")

    @Test
    fun `a file with spaces in its name`() = asks("![Sales](charts/my sales.png)", "/work/alpha/charts/my sales.png")

    @Test
    fun `a picture in a sentence`() = asks("Here it is: ![Sales](https://example.test/sales.png)", "sales.png")

    @Test
    fun `a picture in a heading`() = asks("## Sales ![Sales](https://example.test/sales.png)", "sales.png")

    @Test
    fun `a picture in a table`() = asks("| Before |\n| --- |\n| ![Sales](https://example.test/sales.png) |", "sales.png")

    @Test
    fun `a link to a picture`() = asks("See [the chart](/work/alpha/sales.png) for more.", "/work/alpha/sales.png")

    @Test
    fun `a path in the folder of the chat`() = asks("![Sales](charts/sales.png)", "/work/alpha/charts/sales.png")

    @Test
    fun `a tap opens the picture among those beside it`() {
        composeRule.setContent { Reply("Three:\n\n![One](1.png)\n\n![Two](2.png)\n\n![Three](3.png)") }
        composeRule.onNodeWithContentDescription("Two").performClick()
        assertEquals(listOf(listOf("One", "Two", "Three") to 1), opened)
    }

    @Test
    fun `the pictures of a table are one gallery`() {
        composeRule.setContent { Reply("| Before | After |\n| --- | --- |\n| ![Old](a.png) | ![New](b.png) The new one |") }
        capture("V57-table-dark")
        composeRule.onNodeWithContentDescription("New").performClick()
        assertEquals(listOf(listOf("Old", "New") to 1), opened)
    }

    @Test
    fun `a missing picture says so`() {
        composeRule.setContent { Reply("![Sales chart](missing.png)") }
        composeRule.onNodeWithContentDescription("Sales chart was not found").assertIsDisplayed()
    }

    @Test
    fun `a long name leaves room for why it is missing`() {
        composeRule.setContent { Reply("![Sales of every shop in the north and the south for the first quarter](missing.png)") }
        composeRule.onNodeWithText("Sales of every shop in the north and the south… was not found", useUnmergedTree = true).assertExists()
    }

    private val tooOld = "The chart is done.\n\n![Sales chart](old.png)\n\nBoth:\n\n![North](old1.png) ![South](old2.png)"

    @Test
    fun `an older computer says what to do`() {
        composeRule.setContent { Reply(tooOld) }
        composeRule.onNodeWithText("Update Troupe on this computer to see Sales chart", useUnmergedTree = true).assertIsDisplayed()
        capture("V57-old-computer-dark")
    }

    @Test
    fun `an older computer says what to do on a light screen`() {
        composeRule.setContent { Page(dark = false) { AgentProse(tooOld, streaming = false) } }
        composeRule.onNodeWithText("Update Troupe on this computer to see Sales chart", useUnmergedTree = true).assertIsDisplayed()
        capture("V57-old-computer-light")
    }

    private val away = "The phone has this one:\n\n![Sales chart](charts/sales.png)\n\nAnd not this one:\n\n![Costs](away.png)\n\n" +
        "Both:\n\n![North](north.png) ![South](away2.png)\n\nThe run:\n\n![The run](away.mp4)"

    @Test
    fun `a computer that is away`() {
        composeRule.setContent { Reply(away) }
        composeRule.onNodeWithContentDescription("Sales chart").assertIsDisplayed()
        composeRule.onNodeWithContentDescription("Costs shows here once this computer is connected").assertIsDisplayed()
        composeRule.onNodeWithContentDescription("The run plays here once this computer is connected").assertExists()
        capture("V57b-away-dark")
    }

    @Test
    fun `a computer that is away on a light screen`() {
        composeRule.setContent { Page(dark = false) { AgentProse(away, streaming = false) } }
        capture("V57b-away-light")
    }

    @Test
    fun `a computer that is away in large letters`() {
        composeRule.setContent { Page(scale = 2f) { AgentProse(away, streaming = false) } }
        capture("V57b-away-dark-200")
    }

    @Test
    fun `small tiles of a computer that is away have no words in large letters`() {
        val small = "Three:\n\n![One](1.png) ![Two](away1.png) ![Three](away2.png)\n\n| Before | After |\n| --- | --- |\n| ![Before](a.png) | ![After](away.png) |"
        composeRule.setContent { Page(scale = 2f) { AgentProse(small, streaming = false) } }
        composeRule.onNodeWithContentDescription("After shows here once this computer is connected").assertExists()
        capture("V62-away-small-200")
    }

    private val ways = "The chart is done.\n\n![Sales chart](charts/sales.png)\n\nIn a sentence: ![Costs](charts/costs.png)\n\n" +
        "See [the plan](docs/plan.png) for the rest.\n\n| Before | After |\n| --- | --- |\n| ![Before](a.png) | ![After](b.png) |"

    @Test
    fun `the ways in one reply`() {
        composeRule.setContent { Reply(ways) }
        capture("V57-ways-dark")
    }

    @Test
    fun `the ways in one reply on a light screen`() {
        composeRule.setContent { Page(dark = false) { AgentProse(ways, streaming = false) } }
        capture("V57-ways-light")
    }

    private val states = "Loading:\n\n![Sales chart](loading.png)\n\n![Sales chart](missing.png)\n\nThe whole set:\n\n![Team photo of the spring meeting](big.png)\n\n" +
        "Two of them:\n\n![One](1.png) ![Two of the spring meeting](missing2.png)\n\nThe run:\n\n![The run](run.mp4)"

    @Test
    fun `loading and missing`() {
        composeRule.setContent { Reply(states) }
        capture("V57-states-dark")
    }

    @Test
    fun `loading and missing in large letters on a light screen`() {
        composeRule.setContent { Page(dark = false, scale = 2f) { AgentProse(states, streaming = false) } }
        capture("V57-states-light-200")
    }

    @Test
    fun `what an agent sends as blocks`() {
        val picture = SentAttachment.Image("Screenshot", SentMedia.url("file:///work/alpha/shot.png"))
        composeRule.setContent { Page { ReplyAttachments(listOf(picture, SentAttachment.File("report.pdf", "application/pdf"))) } }
        capture("V57-blocks-dark")
        composeRule.onNodeWithContentDescription("Screenshot").performClick()
        assertEquals(listOf(listOf("Screenshot") to 0), opened)
        assertEquals("/work/alpha/shot.png", ComputerFile.of(asked.first())?.path)
    }

    @Test
    fun `a picture file linked in a sent message`() {
        composeRule.setContent {
            Page { SentAttachments(listOf(SentAttachment.Image("sales.png", SentMedia.url("file:///work/alpha/sales.png"))), onOpen = {}, onLongPress = null) }
        }
        capture("V57-sent-dark")
        assertEquals(setOf<String?>("/work/alpha/sales.png"), asked.map { ComputerFile.of(it)?.path }.toSet())
    }

    @Test
    fun `what was sent and is not on the phone says so while the computer is away`() {
        fun picture(name: String) = SentAttachment.Image("$name.png", SentMedia.url("file:///work/alpha/$name.png"))
        val clip = SentAttachment.Video("away-run.mp4", SentMedia.url("file:///work/alpha/away-run.mp4"))
        composeRule.setContent {
            Page {
                SentAttachments(listOf(picture("sales"), picture("away"), picture("loading"), clip), onOpen = {}, onLongPress = null)
                SentAttachments(listOf(clip), onOpen = {}, onLongPress = null)
            }
        }
        capture("V62-sent-away-dark")
        val words = listOf(
            "away.png shows here once this computer is connected, 2 of 4",
            "away-run.mp4 plays here once this computer is connected, 4 of 4",
            "away-run.mp4 plays here once this computer is connected",
        )
        words.forEach { composeRule.onNodeWithContentDescription(it).assertExists() }
    }
}
