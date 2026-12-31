package dev.usetroupe.android.core.design

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import androidx.compose.foundation.Canvas as ComposeCanvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.unit.dp
import com.caverock.androidsvg.RenderOptions
import com.caverock.androidsvg.SVG
import com.github.takahirom.roborazzi.captureRoboImage
import kotlin.math.abs
import org.json.JSONArray
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Every bundled logo, in one picture and one by one. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class AgentLogosTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun asset(name: String): String =
        RuntimeEnvironment.getApplication().assets.open("agent-icons/acp/$name").bufferedReader().use { it.readText() }

    /** Id and file. */
    private val logos: List<Pair<String, String>> by lazy {
        val manifest = JSONArray(asset("manifest.json"))
        (0 until manifest.length()).map { manifest.getJSONObject(it) }.map { it.getString("id") to it.getString("file") }
    }

    /** The longer side of what a logo draws in a square of 96 pixels. */
    private fun drawn(file: String): Int {
        val bitmap = Bitmap.createBitmap(96, 96, Bitmap.Config.ARGB_8888)
        SVG.getFromString(asset(file).replace("currentColor", "#ffffff")).scalable()
            .renderToCanvas(Canvas(bitmap), RenderOptions().viewPort(0f, 0f, 96f, 96f))
        val ink = (0 until 96 * 96).filter { Color.alpha(bitmap.getPixel(it % 96, it / 96)) > 40 }
        if (ink.isEmpty()) return 0
        return maxOf(ink.maxOf { it % 96 } - ink.minOf { it % 96 }, ink.maxOf { it / 96 } - ink.minOf { it / 96 })
    }

    @Test
    fun everyLogoFillsItsTile() {
        assertEquals(emptyList<String>(), logos.filter { (_, file) -> drawn(file) < 45 }.map { (id, _) -> id })
    }

    /** A logo as its shapes, faded as a whole. [AgentLogo] has to look like it. */
    @Composable
    private fun Shapes(spec: AgentLogoSpec, dark: Boolean) {
        val tint = TroupeTheme.colors.foreground.copy(alpha = 0.8f)
        val (text, brand) = checkNotNull(AgentLogoCatalog.get(assetsOf(RuntimeEnvironment.getApplication())).resolve(spec))
        val svg = remember(spec, dark) { SVG.getFromString(paint(text, brand, dark, tint.copy(alpha = 1f))).scalable() }
        ComposeCanvas(Modifier.size(13.dp).alpha(if (brand == null) tint.alpha else 1f)) {
            drawIntoCanvas { svg.renderToCanvas(it.nativeCanvas, RenderOptions().viewPort(0f, 0f, size.width, size.height)) }
        }
    }

    private enum class Way { None, Shapes, Logo }

    @Test
    fun aRowLooksAsIfItsLogoWereDrawnFromItsShapes() {
        var dark by mutableStateOf(true)
        var way by mutableStateOf(Way.None)
        var id by mutableStateOf("codex-acp")
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                Box(Modifier.testTag("row").background(TroupeTheme.colors.background)) {
                    ListRow(title = "Fix the login test", quiet = "troupe-web", glyph = {
                        when (way) {
                            Way.None -> Unit
                            Way.Shapes -> Shapes(AgentLogoSpec(id), dark)
                            Way.Logo -> AgentLogo(AgentLogoSpec(id), 13.dp) {}
                        }
                    }, onClick = {})
                }
            }
        }
        fun row(drawn: Way): IntArray {
            way = drawn
            composeRule.waitForIdle()
            return composeRule.onNodeWithTag("row").captureToImage().toPixelMap().buffer
        }
        val apart = mutableListOf<String>()
        listOf(true, false).forEach { theme ->
            dark = theme
            val empty = row(Way.None)
            logos.forEach { (logo, _) ->
                id = logo
                val shapes = row(Way.Shapes)
                assertTrue("$logo is drawn", farthest(empty, shapes) > 40)
                val most = farthest(shapes, row(Way.Logo))
                if (most > 2) apart += "$logo, dark $theme: $most of 255"
            }
        }
        assertEquals(emptyList<String>(), apart)
    }

    /** The most that one colour of one pixel differs, of 255. */
    private fun farthest(one: IntArray, other: IntArray): Int {
        assertEquals(one.size, other.size)
        return one.indices.maxOf { i -> listOf(0, 8, 16).maxOf { abs((one[i] shr it and 0xFF) - (other[i] shr it and 0xFF)) } }
    }

    /** Copies of copies. Each try to draw them takes half a second of the main thread. */
    @Test
    fun aLogoWithoutAnEndDoesNotHoldEachRow() {
        val copies = (0 until 40).joinToString("") { "<g id='u$it'><use href='#u${it + 1}'/><use href='#u${it + 1}'/></g>" }
        val shape = "<g id='u40'><rect width='32' height='32'/></g>"
        val logo = AgentLogoSpec(null, customSvg = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 32 32'><defs>$shape$copies</defs><use href='#u0'/></svg>")
        var rows by mutableIntStateOf(0)
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                Column { repeat(rows) { AgentLogo(logo, (10 + it).dp) { Text("A") } } }
            }
        }
        composeRule.waitForIdle()
        val start = System.nanoTime()
        rows = 10
        composeRule.onAllNodesWithText("A").assertCountEquals(10)
        val millis = (System.nanoTime() - start) / 1_000_000
        assertTrue("ten rows in ten sizes took $millis ms", millis < 3_000)
    }

    @OptIn(ExperimentalLayoutApi::class)
    @Test
    fun allInOnePicture() {
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                FlowRow(Modifier.background(TroupeTheme.colors.background).padding(12.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    logos.forEach { (id, _) ->
                        Column(Modifier.width(76.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                            Box(Modifier.background(TroupeTheme.colors.card, TroupeRadii.XlShape).size(40.dp), contentAlignment = Alignment.Center) {
                                AgentLogo(AgentLogoSpec(id), 24.dp) {}
                            }
                            Text(id, style = TroupeTheme.typography.caption, color = TroupeTheme.colors.mutedForeground, maxLines = 1)
                        }
                    }
                }
            }
        }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/agent_logos.png")
    }
}
