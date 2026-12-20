package dev.usetroupe.android.feature.settings

import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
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
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class SettingsScreenTest {
    @get:Rule
    val composeRule = createComposeRule()

    @Test
    fun theCleartextSwitchStartsOffAndTogglesOn() {
        val events = mutableListOf<SettingsEvent>()
        var state by mutableStateOf(SettingsUiState())
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                SettingsScreen(state) { event ->
                    events += event
                    if (event is SettingsEvent.AllowCleartextDirect) state = state.copy(allowCleartextDirect = event.allowed)
                }
            }
        }
        val row = composeRule.onNodeWithText(SettingsCopy.ALLOW_CLEARTEXT, substring = true)
        row.assertIsOff()
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/settings_cleartext_off_dark.png")

        row.performClick()

        row.assertIsOn()
        assertEquals(listOf<SettingsEvent>(SettingsEvent.AllowCleartextDirect(true)), events)
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/settings_cleartext_on_dark.png")
    }
}
