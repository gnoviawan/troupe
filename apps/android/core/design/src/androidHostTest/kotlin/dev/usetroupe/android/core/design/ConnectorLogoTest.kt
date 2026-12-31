package dev.usetroupe.android.core.design

import androidx.compose.foundation.layout.Row
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PixelMap
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.util.Base64

/** The mark of a connector on its tile: there is always something to see. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class ConnectorLogoTest {
    @get:Rule
    val composeRule = createComposeRule()

    /** The tile with [logo] beside the one of a connector that has none. */
    private fun tiles(logo: String, dark: Boolean): Pair<PixelMap, PixelMap> {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                Row {
                    RowTile(Modifier.testTag("logo")) { ConnectorLogo(logo, 17.dp) }
                    RowTile(Modifier.testTag("plug")) { ConnectorLogo(null, 17.dp) }
                }
            }
        }
        // It is drawn off the main thread.
        repeat(3) {
            Thread.sleep(100)
            composeRule.waitForIdle()
        }
        fun pixels(tag: String) = composeRule.onNodeWithTag(tag).captureToImage().toPixelMap()
        return pixels("logo") to pixels("plug")
    }

    private fun svg(body: String) = "data:image/svg+xml;base64," +
        Base64.getEncoder().encodeToString("""<svg width="400" height="400" viewBox="0 0 400 400" fill="none" xmlns="http://www.w3.org/2000/svg">$body</svg>""".toByteArray())

    /** As a design tool writes a file: each colour once more for a wide screen, and the marks in a gradient. */
    private val wide = svg(
        """
        <rect width="400" height="400" rx="200" fill="#08090A" style="fill:#08090A;fill:color(display-p3 0.0314 0.0353 0.0392);fill-opacity:1;"/>
        <path d="M100 100H300V300H100Z" fill="url(#paint0)" style=""/>
        <defs><linearGradient id="paint0" x1="200" y1="75" x2="200" y2="325" gradientUnits="userSpaceOnUse">
        <stop stop-color="white" style="stop-color:white;stop-opacity:1;"/>
        <stop offset="1" stop-color="#CCCCCC" style="stop-color:#CCCCCC;stop-color:color(display-p3 0.8000 0.8000 0.8000);stop-opacity:1;"/>
        </linearGradient></defs>
        """.trimIndent(),
    )

    private fun aLogoInWideColoursIsDrawn(dark: Boolean) {
        val (logo, _) = tiles(wide, dark)
        val middle = logo[logo.width / 2, logo.height / 2]
        assertTrue("the mark is nearly white: $middle", middle.red > 0.8f && middle.green > 0.8f && middle.blue > 0.8f)
        // 3dp in from the left side of the logo: on the circle, beside the mark.
        val circle = logo[(logo.width * 10.5f / 32f).toInt(), logo.height / 2]
        assertEquals("the circle is nearly black: $circle", 0.03f, circle.red, 0.02f)
    }

    @Test fun wideColoursInTheDark() = aLogoInWideColoursIsDrawn(dark = true)

    @Test fun wideColoursInTheLight() = aLogoInWideColoursIsDrawn(dark = false)

    private fun assertPlug(logo: String, dark: Boolean) {
        val (shown, plug) = tiles(logo, dark)
        // The mark alone: at its edge a tile takes a little of what stands beside it.
        fun PixelMap.mark(): List<Color> {
            val edge = width / 5
            return (edge until height - edge).flatMap { y -> (edge until width - edge).map { x -> this[x, y] } }
        }
        assertTrue("a plug has something to see", plug.mark().distinct().size > 1)
        assertTrue("it is the plug", plug.mark() == shown.mark())
    }

    @Test
    fun aLogoOfWhichNothingIsDrawnIsAPlug() = assertPlug(svg("""<rect width="400" height="400" style="fill:lab(50% 40 59)"/>"""), dark = true)

    @Test
    fun aWhiteLogoOnALightTileIsAPlug() = assertPlug(svg("""<rect width="400" height="400" fill="#FFFFFF"/>"""), dark = false)

    @Test
    fun aBlackLogoOnADarkTileIsAPlug() = assertPlug(svg("""<rect width="400" height="400" fill="#000000"/>"""), dark = true)

    @Test
    fun aBlackLogoOnALightTileStays() {
        val (logo, _) = tiles(svg("""<rect width="400" height="400" fill="#000000"/>"""), dark = false)
        assertEquals(Color.Black, logo[logo.width / 2, logo.height / 2])
    }
}
