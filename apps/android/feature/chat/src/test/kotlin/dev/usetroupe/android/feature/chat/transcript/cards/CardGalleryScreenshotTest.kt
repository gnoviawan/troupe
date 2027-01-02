package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import com.github.takahirom.roborazzi.captureRoboImage
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Charts, drawings and the standard list: dark, light, and the narrowest phone with the largest text. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h2600dp-xhdpi")
class CardGalleryScreenshotTest : CardsTestBase() {
    private fun capture(name: String) = rule.onRoot().captureRoboImage("build/outputs/roborazzi/cards/$name.png")

    private fun shot(sample: String, look: String = "dark") {
        show(sample(sample), dark = look != "light")
        capture("${sample}_$look")
    }

    private fun large(sample: String) {
        RuntimeEnvironment.setFontScale(2f)
        shot(sample, "360dp-font2")
    }

    @Test fun toolCharts() = shot("tool-charts")

    @Test fun toolChartsLight() = shot("tool-charts", "light")

    @Test @Config(qualifiers = LARGE) fun toolChartsLarge() = large("tool-charts")

    @Test fun charts() = shot("charts")

    @Test fun chartsLight() = shot("charts", "light")

    @Test @Config(qualifiers = LARGE) fun chartsLarge() = large("charts")

    @Test fun roundCharts() = shot("round-charts")

    @Test fun roundChartsLight() = shot("round-charts", "light")

    @Test @Config(qualifiers = LARGE) fun roundChartsLarge() = large("round-charts")

    @Test @Config(qualifiers = TALL) fun moreCharts() = shot("more-charts")

    @Test @Config(qualifiers = TALL) fun moreChartsLight() = shot("more-charts", "light")

    @Test @Config(qualifiers = LARGE) fun moreChartsLarge() = large("more-charts")

    @Test fun drawing() = shot("drawing")

    @Test fun labels() = shot("labels")

    @Test fun labelsLight() = shot("labels", "light")

    @Test fun report() = shot("report")

    @Test fun reportLight() = shot("report", "light")

    @Test fun tiles() = shot("tiles")

    @Test fun tilesLight() = shot("tiles", "light")

    @Test @Config(qualifiers = LARGE) fun tilesLarge() = large("tiles")

    @Test fun standard() = shot("standard")

    @Test fun standardLight() = shot("standard", "light")

    @Test @Config(qualifiers = LARGE) fun standardLarge() = large("standard")

    @Test fun form() = shot("form")

    @Test fun formLight() = shot("form", "light")

    @Test @Config(qualifiers = LARGE) fun formLarge() = large("form")

    @Test fun fields() = shot("fields")

    @Test fun fieldsLight() = shot("fields", "light")

    @Test @Config(qualifiers = LARGE) fun fieldsLarge() = large("fields")

    @Test
    @Config(qualifiers = "w412dp-h915dp-xhdpi")
    fun aDialogOpensInASheet() {
        show(sample("dialog"))
        rule.onNodeWithText("Change the dates").performClick()
        capture("dialog_open_dark")
    }

    @Test
    @Config(qualifiers = "w412dp-h915dp-xhdpi")
    fun aTapSaysTheValue() {
        show("```openui\nroot = Card([CardHeader(\"Visitors\"), LineChart([\"Mon\", \"Tue\", \"Wed\", \"Thu\", \"Fri\"], [Series(\"New\", [12, 30, 22, 41, 38]), Series(\"Back\", [8, 12, 18, 20, 31])])])\n```")
        rule.onNode(hasContentDescription("Line chart", substring = true)).performTouchInput { click(percentOffset(0.6f, 0.4f)) }
        capture("chart_picked_dark")
    }

    private companion object {
        const val TALL = "w412dp-h4200dp-xhdpi"
        const val LARGE = "w360dp-h5200dp-xhdpi"
    }
}
