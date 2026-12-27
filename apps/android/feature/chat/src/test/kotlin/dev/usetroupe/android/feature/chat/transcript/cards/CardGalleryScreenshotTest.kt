package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import com.github.takahirom.roborazzi.captureRoboImage
import org.junit.Assert.assertFalse
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The sample cards in dark and in light, and on the narrowest phone with the largest text. */
@RunWith(ParameterizedRobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34])
class CardGalleryScreenshotTest(private val sample: String) {
    @get:Rule
    val rule = createComposeRule()

    private fun capture(look: String, dark: Boolean, fontScale: Float = 1f) {
        val stage = CardStage(rule)
        stage.show(CardStage.sample(sample), dark, fontScale)
        rule.onRoot().captureRoboImage("build/outputs/roborazzi/cards/${sample}_$look.png")
        assertFalse(stage.says("could not be drawn") || stage.says("cannot be drawn") || stage.says("NOT A CARD"))
    }

    @Test
    @Config(qualifiers = "w412dp-h1900dp-xhdpi")
    fun dark() = capture("dark", dark = true)

    @Test
    @Config(qualifiers = "w412dp-h1900dp-xhdpi")
    fun light() = capture("light", dark = false)

    @Test
    @Config(qualifiers = "w360dp-h3000dp-xhdpi")
    fun large() = capture("large", dark = true, fontScale = 2f)

    companion object {
        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0}")
        fun samples(): List<Array<Any>> = listOf(
            "tool-charts", "charts", "round-charts", "more-charts", "drawing", "labels", "report", "tool-kit", "tiles", "standard", "form", "dialog", "fields",
        ).map { arrayOf(it) }
    }
}
