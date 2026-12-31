package dev.usetroupe.android.core.design

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Every part of a phone page, in both themes, at text size 100% and 200%, and right to left. */
@RunWith(ParameterizedRobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class PartsScreenshotTest(private val page: PartsPage) {
    @get:Rule
    val composeRule = createComposeRule()

    private fun capture(name: String, dark: Boolean = true, fontScale: Float = 1f, direction: LayoutDirection = LayoutDirection.Ltr) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                CompositionLocalProvider(
                    LocalDensity provides Density(LocalDensity.current.density, fontScale),
                    LocalLayoutDirection provides direction,
                ) { page.content() }
            }
        }
        if (page == PartsPage.Toast) {
            composeRule.onNodeWithTag("swiped").performTouchInput {
                down(center)
                val out = if (direction == LayoutDirection.Ltr) -1f else 1f
                repeat(5) { moveBy(Offset(out * 30.dp.toPx(), 0f)) }
            }
        }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/parts_${page.name.lowercase()}_$name.png")
    }

    @Test fun dark() = capture("dark")

    @Test fun light() = capture("light", dark = false)

    @Test fun rightToLeft() = capture("rtl", direction = LayoutDirection.Rtl)

    @Test
    @Config(qualifiers = "w360dp-h1700dp-xhdpi")
    fun largeText() = capture("dark-font2", fontScale = 2f)

    @Test
    @Config(qualifiers = "w360dp-h1700dp-xhdpi")
    fun largeTextLight() = capture("light-font2", dark = false, fontScale = 2f)

    companion object {
        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0}")
        fun pages(): List<Array<Any>> = PartsPage.entries.map { arrayOf(it) }
    }
}
