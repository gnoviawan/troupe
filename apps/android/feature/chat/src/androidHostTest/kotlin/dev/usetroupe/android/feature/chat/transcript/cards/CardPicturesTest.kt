package dev.usetroupe.android.feature.chat.transcript.cards

import android.graphics.Bitmap
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.test.assertHasClickAction
import androidx.compose.ui.test.assertHasNoClickAction
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.feature.chat.transcript.media.ComputerFile
import dev.usetroupe.android.feature.chat.transcript.media.MediaFailure
import dev.usetroupe.android.feature.chat.transcript.media.MediaImageState
import dev.usetroupe.android.feature.chat.transcript.media.MediaLoader
import dev.usetroupe.android.feature.chat.transcript.media.MediaPlace
import dev.usetroupe.android.feature.chat.transcript.media.VideoInfo
import kotlinx.coroutines.flow.flowOf
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** A picture in a card, named by its path in the chat's folder. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xhdpi")
class CardPicturesTest : CardsTestBase() {
    @Test
    fun `a file of the chat's folder shows in a card`() {
        val asked = mutableSetOf<String?>()
        place = MediaPlace("host-a", "/work/alpha")
        loader = object : MediaLoader {
            override suspend fun videoInfo(url: String): VideoInfo? = null

            override suspend fun image(url: String, maxPx: Int): ImageBitmap {
                asked += ComputerFile.of(url)?.path
                return Bitmap.createBitmap(320, 200, Bitmap.Config.ARGB_8888).apply { eraseColor(0xFF3F8F6F.toInt()) }.asImageBitmap()
            }
        }
        show("```openui\nroot = Stack([ImageBlock(\"charts/sales.png\", \"Sales chart\")])\n```")
        // Only a picture that is drawn can be opened.
        rule.onNodeWithContentDescription("Sales chart", useUnmergedTree = true).assertIsDisplayed().assertHasClickAction()
        assertEquals(setOf<String?>("/work/alpha/charts/sales.png"), asked)
        rule.onRoot().captureRoboImage("build/outputs/roborazzi/V57-card-dark.png")
    }

    @Test
    fun `a picture with too many pixels says so in a card and opens`() {
        place = MediaPlace("host-a", "/work/alpha")
        loader = object : MediaLoader {
            override suspend fun videoInfo(url: String): VideoInfo? = null

            override suspend fun image(url: String, maxPx: Int): ImageBitmap? = null

            override fun follow(url: String, maxPx: Int, works: Boolean) =
                flowOf(MediaImageState.Failed(if ("map" in url) MediaFailure.TooManyPixels else MediaFailure.Broken))
        }
        show("```openui\nroot = Stack([ImageBlock(\"map.png\", \"The map\"), ImageBlock(\"plan.png\", \"The plan\")])\n```")
        rule.onNodeWithContentDescription("The plan couldn't be read").assertHasNoClickAction()
        rule.onNodeWithContentDescription("The map is too large to show here").performClick()
        rule.onNodeWithContentDescription("Close").assertIsDisplayed()
    }
}
