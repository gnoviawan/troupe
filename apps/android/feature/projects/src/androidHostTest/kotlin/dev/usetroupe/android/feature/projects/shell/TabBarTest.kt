package dev.usetroupe.android.feature.projects.shell

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w360dp-h800dp-xhdpi")
class TabBarTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun textOf(words: String): TextLayoutResult {
        val found = mutableListOf<TextLayoutResult>()
        val node = composeRule.onNodeWithText(words, useUnmergedTree = true).fetchSemanticsNode()
        composeRule.runOnIdle { node.config[SemanticsActions.GetTextLayoutResult].action!!(found) }
        return found.single()
    }

    private fun showAtTwiceTheTextSize() = composeRule.setContent {
        CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, 2f)) {
            TroupeTheme(dark = true, reducedMotion = true) { TroupeTabBar(current = Tab.Terminal, attentionCount = 3, onSelect = {}) }
        }
    }

    @Test
    fun atTwiceTheTextSizeTheLabelsAreWholeAndHaveOneSize() {
        showAtTwiceTheTextSize()
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/small/200-tabs.png")
        val drawn = listOf("Chats", "Terminal", "Files", "GitHub").map(::textOf)
        drawn.forEach { assertEquals(it.layoutInput.text.text, it.layoutInput.text.length, it.getLineEnd(0)) }
        assertEquals(1, drawn.map { it.layoutInput.style.fontSize }.distinct().size)
    }

    @Test
    fun atTwiceTheTextSizeTheCountDoesNotPushItsLabelDown() {
        showAtTwiceTheTextSize()
        fun top(label: String) = composeRule.onNodeWithText(label, useUnmergedTree = true).getUnclippedBoundsInRoot().top
        assertEquals(top("Files"), top("Chats"))
    }
}
