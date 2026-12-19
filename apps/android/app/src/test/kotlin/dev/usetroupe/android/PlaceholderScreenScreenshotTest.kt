package dev.usetroupe.android

import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

// 412x915 dp matches the PWA's mobile viewport the app mirrors.
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class PlaceholderScreenScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    @Test
    fun placeholderDark() {
        composeRule.setContent { TroupeTheme(darkTheme = true) { PlaceholderScreen(versionName = "0.1.0") } }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/placeholder_dark.png")
    }

    @Test
    fun placeholderLight() {
        composeRule.setContent { TroupeTheme(darkTheme = false) { PlaceholderScreen(versionName = "0.1.0") } }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/placeholder_light.png")
    }
}
