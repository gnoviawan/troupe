package dev.usetroupe.android.feature.chat.transcript.media

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Shader
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.test.assertHasNoClickAction
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flowOf
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * v2 E3, E4 and E5 at the PWA's 412x915dp phone viewport (xxhdpi), reduced motion on so captures
 * are still. A fake [MediaLoader] serves generated gradients, so no capture touches the network.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class MediaScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val gradients = listOf(
        0xFF1E2A3A to 0xFF0E1116,
        0xFFFFD36E to 0xFFB45309,
        0xFF0F3D33 to 0xFF0B1F1A,
        0xFF2A2140 to 0xFF5B2333,
        0xFFE5E7EB to 0xFF1D4ED8,
    )
    private val images = gradients.indices.map { replyMediaItem("https://example.test/shot-${it + 1}.png", "Screenshot ${it + 1}") }
    private val video = replyMediaItem("https://example.test/fixed-flow.mp4", "Recording of the fixed flow")
    private val audio = replyMediaItem("data:audio/mpeg;base64,AAAA", "Narration")

    private val loader by lazy { FakeLoader() }

    private inner class FakeLoader : MediaLoader {
        private val bitmaps = images.zip(gradients).associate { (item, colors) -> item.url to gradient(colors.first, colors.second) }
        private val poster = gradient(0xFF1E3A5F, 0xFF111827)

        override suspend fun image(url: String, maxPx: Int): ImageBitmap? = bitmaps[url]

        override suspend fun videoInfo(url: String): VideoInfo? = when (url) {
            video.url -> VideoInfo(poster, 24_000)
            audio.url -> VideoInfo(null, 41_000)
            else -> null
        }
    }

    private fun setScreen(dark: Boolean = true, content: @Composable () -> Unit) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                CompositionLocalProvider(LocalMediaLoader provides loader) { content() }
            }
        }
    }

    private fun reply(content: @Composable () -> Unit) = setScreen {
        Column(
            Modifier.fillMaxSize().background(TroupeTheme.colors.terminalBg).padding(horizontal = 16.dp, vertical = 24.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) { content() }
    }

    private fun capture(name: String) {
        composeRule.waitForIdle()
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/$name.png")
    }

    @Composable
    private fun Prose(text: String) {
        Text(text, style = TroupeTheme.typography.body, color = TroupeTheme.colors.foreground)
    }

    @Test
    fun e3Media() {
        reply {
            Prose("Before and after, a recording of the fixed flow, and the narration you asked for.")
            ReplyMediaBlock(images + video + audio, onOpen = {})
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FileChip("report.pdf", 217_088, onClick = {})
                FileChip("timings.csv", null, onClick = {})
            }
        }
        capture("E3-media")
    }

    @Test
    fun e4Previews() {
        reply {
            Prose("Here is the signup page with the new footer. Open it to try it at any size.")
            HtmlPreviewCard("signup-preview.html", onOpen = {})
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                ToolChip(TroupeIcons.Canvas, "Footer canvas", "3 frames")
                ToolChip(TroupeIcons.Terminal, "dev server", ":5173")
            }
        }
        capture("E4-previews")
    }

    @Test
    fun e5Lightbox() {
        setScreen { MediaLightbox(images, startIndex = 1, onDismiss = {}, onSave = {}, onShare = {}) }
        composeRule.onNodeWithText("2 of 5").assertExists()
        capture("E5-lightbox")
    }

    /** The viewer is black in both. */
    @Test
    fun whyAPictureIsNotInTheViewerCanBeReadInALightAppToo() {
        val missing = listOf(replyMediaItem("https://example.test/map.png", "The map"), replyMediaItem("https://example.test/run.mp4", "The run"))
        setScreen(dark = false) { MediaLightbox(missing, startIndex = 0, onDismiss = {}, onSave = {}, onShare = {}) }
        capture("E5-lightbox-failed-light")
        val chip = composeRule.onNodeWithContentDescription("The map couldn't be read").captureToImage().toPixelMap()
        // Inside its border.
        val light = (chip.width / 10 until chip.width * 9 / 10).flatMap { x -> (chip.height / 4 until chip.height * 3 / 4).map { y -> chip[x, y].luminance() + 0.05f } }
        assertTrue("the contrast is ${light.max() / light.min()}", light.max() / light.min() > 4.5f)
    }

    @Test
    fun tilesOpenTheirLightboxIndex() {
        val opened = mutableListOf<Int>()
        reply { ReplyMediaBlock(images + video + audio, onOpen = { opened += it }) }
        composeRule.onNodeWithContentDescription("Screenshot 1").performClick()
        composeRule.onNodeWithContentDescription("Screenshot 3, 2 more").performClick()
        composeRule.onNodeWithContentDescription("Video: Recording of the fixed flow, 0:24").performClick()
        assertEquals(listOf(0, 2, 5), opened)
        assertEquals(video, lightboxItems(images + video + audio)[5])
    }

    @Test
    fun aPictureWithTooManyPixelsSaysSoAndOpens() {
        val tooLarge = object : MediaLoader by loader {
            override fun follow(url: String, maxPx: Int, works: Boolean): Flow<MediaImageState> =
                flowOf(MediaImageState.Failed(if ("map" in url) MediaFailure.TooManyPixels else MediaFailure.Broken))
        }
        val opened = mutableListOf<String>()
        reply {
            CompositionLocalProvider(LocalMediaLoader provides tooLarge) {
                listOf("map", "plan").forEach { name ->
                    val address = "https://example.test/$name.png"
                    ReplyMediaBlock(listOf(replyMediaItem(address, "The $name")), onOpen = { opened += name })
                    CellPictures(listOf(replyMediaItem(address, "The $name of a cell")), onOpen = { opened += it.alt })
                }
            }
        }
        listOf("", " of a cell").forEach { place ->
            composeRule.onNodeWithContentDescription("The map$place is too large to show here").performClick()
            composeRule.onNodeWithContentDescription("The plan$place couldn't be read").assertHasNoClickAction()
        }
        assertEquals(listOf("map", "The map of a cell"), opened)
    }

    @Test
    fun lightboxThumbJumpsAndActsOnTheCurrentItem() {
        val saved = mutableListOf<ReplyMediaItem>()
        var dismissed = false
        setScreen { MediaLightbox(images, startIndex = 1, onDismiss = { dismissed = true }, onSave = { saved += it }, onShare = {}) }
        composeRule.onNodeWithContentDescription("Show 4 of 5").performClick()
        composeRule.onNodeWithText("4 of 5").assertExists()
        composeRule.onNodeWithContentDescription("Save").performClick()
        assertEquals(listOf(images[3]), saved)
        composeRule.onNodeWithContentDescription("Close").performClick()
        assertEquals(true, dismissed)
    }

    private fun gradient(top: Long, bottom: Long, width: Int = 480, height: Int = 360): ImageBitmap {
        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        val paint = Paint().apply {
            shader = LinearGradient(0f, 0f, 0f, height.toFloat(), top.toInt(), bottom.toInt(), Shader.TileMode.CLAMP)
        }
        Canvas(bitmap).drawRect(0f, 0f, width.toFloat(), height.toFloat(), paint)
        return bitmap.asImageBitmap()
    }
}
