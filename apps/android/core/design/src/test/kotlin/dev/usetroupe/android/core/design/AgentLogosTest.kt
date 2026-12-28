package dev.usetroupe.android.core.design

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.unit.dp
import com.caverock.androidsvg.RenderOptions
import com.caverock.androidsvg.SVG
import com.github.takahirom.roborazzi.captureRoboImage
import org.json.JSONArray
import org.junit.Assert.assertEquals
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
