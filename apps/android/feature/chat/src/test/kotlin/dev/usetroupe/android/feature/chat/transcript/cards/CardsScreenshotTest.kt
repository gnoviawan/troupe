package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import com.github.takahirom.roborazzi.captureRoboImage
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Sample replies as cards in the chat, on a phone tall enough to hold a whole one: dark, light, the
 * narrowest phone, and the largest text.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h2000dp-xhdpi")
class CardsScreenshotTest : CardsTestBase() {
    private fun capture(name: String) = rule.onRoot().captureRoboImage("build/outputs/roborazzi/cards/$name.png")

    private fun shot(sample: String, dark: Boolean = true, name: String = "${sample}_${if (dark) "dark" else "light"}") {
        show(sample(sample), dark = dark)
        capture(name)
    }

    @Test fun trip() = shot("trip")

    @Test fun tripLight() = shot("trip", dark = false)

    @Test fun calc() = shot("calc")

    @Test fun fields() = shot("t-fields")

    @Test fun fieldsLight() = shot("t-fields", dark = false)

    @Test fun content() = shot("t-content")

    @Test fun contentLight() = shot("t-content", dark = false)

    @Test fun kit() = shot("s-kit")

    @Test fun words() = shot("w-flash")

    @Test fun quiz() = shot("claude3")

    @Test fun library() = shot("codex4")

    @Test
    fun formulas() {
        show(sample("t-math"))
        // The fonts of formulas load once, off the main thread.
        Thread.sleep(3_000)
        rule.waitForIdle()
        capture("t-math_dark")
    }

    @Test
    @Config(qualifiers = "w360dp-h2000dp-xhdpi")
    fun narrowPhone() = shot("t-fields", name = "t-fields_360dp")

    @Test
    @Config(qualifiers = "w360dp-h2000dp-xhdpi")
    fun narrowPhoneTable() = shot("trip", name = "trip_360dp")

    @Test
    @Config(qualifiers = "w360dp-h3600dp-xhdpi")
    fun largestText() {
        RuntimeEnvironment.setFontScale(2f)
        shot("t-fields", name = "t-fields_font2")
    }

    @Test
    @Config(qualifiers = "w360dp-h3600dp-xhdpi")
    fun largestTextTable() {
        RuntimeEnvironment.setFontScale(2f)
        shot("trip", name = "trip_font2")
    }

    @Test
    @Config(qualifiers = "w412dp-h915dp-xhdpi")
    fun aListOpensInASheet() {
        show("```openui\n\$sort = \"new\"\nroot = Card([Select(\$sort, [{value: \"new\", label: \"Recently updated\"}, {value: \"old\", label: \"Oldest first\"}, {value: \"top\", label: \"Most replies, then the ones nobody answered yet\"}], \"Sort by\")])\n```")
        rule.onNodeWithText("Recently updated").performClick()
        capture("select_dark")
    }

    @Test
    @Config(qualifiers = "w412dp-h915dp-xhdpi")
    fun aCalendarOpensInASheet() {
        show("```openui\n\$day = \"2026-12-28\"\nroot = Card([DatePicker(\$day, \"From\")])\n```", dark = false)
        rule.onNodeWithText("28", substring = true).performClick()
        capture("calendar_light")
    }
}
