package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetLayer
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import kotlin.math.abs

/** How much of Home is left to see under its open composer and the sheets over that. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-mdpi")
class HomeDimTest {
    @get:Rule
    val composeRule = createComposeRule()

    private var sheet by mutableStateOf(false)

    private fun home(dark: Boolean) = composeRule.setContent {
        TroupeTheme(dark = dark, reducedMotion = false) {
            SheetLayer {
                Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) {
                    Box(Modifier.size(40.dp).background(if (dark) Color.White else Color.Black).testTag("words"))
                    Box(Modifier.align(Alignment.TopEnd).size(40.dp).testTag("page"))
                    HomeComposer(
                        PickerFakes.newChat,
                        onEvent = {},
                        voice = StaticVoiceInput(VoicePhase.Idle),
                        opening = rememberComposerOpening(open = true),
                        modifier = Modifier.align(Alignment.BottomCenter),
                    )
                    TroupeMobileSheet(visible = sheet, onDismissRequest = { sheet = false }, title = "Branch") { Text("main") }
                }
            }
        }
    }

    private fun light(tag: String): Float = composeRule.onNodeWithTag(tag).captureToImage().toPixelMap()[20, 20].red

    /** How far the words stand out from the page. */
    private fun contrast(): Float = abs(light("words") - light("page"))

    @Test
    fun behindASheetOfTheOpenComposerThePageIsAsBrightAsBehindAnyOther() {
        home(dark = true)
        assertEquals("a third of it shows under the open composer", 0.32f * (1f - light("page")), contrast(), 0.02f)
        sheet = true
        composeRule.waitForIdle()
        assertEquals("a fifth of white", 0.2f, light("words"), 0.01f)
        sheet = false
        composeRule.waitForIdle()
        assertEquals(0.32f * (1f - light("page")), contrast(), 0.02f)
    }

    @Test
    fun inTheLightThemeToo() {
        home(dark = false)
        sheet = true
        composeRule.waitForIdle()
        assertEquals("a fifth of the page", 0.2f, light("page"), 0.01f)
        assertEquals("the words are as black as they were", 0f, light("words"), 0.01f)
    }

    @Test
    fun thePageOnlyGetsDarkerWhileTheSheetComes() {
        home(dark = true)
        val seen = mutableListOf(light("words"))
        composeRule.mainClock.autoAdvance = false
        sheet = true
        repeat(30) {
            composeRule.runOnUiThread { Snapshot.sendApplyNotifications() }
            composeRule.waitForIdle()
            composeRule.mainClock.advanceTimeByFrame()
            composeRule.waitForIdle()
            seen += light("words")
        }
        assertEquals("it is there", 0.2f, seen.last(), 0.01f)
        assertTrue("$seen", seen.zipWithNext().all { (before, after) -> after <= before + 0.01f })
        assertTrue("in many steps: $seen", seen.distinct().size > 5)
    }
}
