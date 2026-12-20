package dev.usetroupe.android.feature.settings

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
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

    private val events = mutableListOf<SettingsEvent>()

    private val signedIn = SettingsUiState(
        theme = ThemeChoice.Troupe,
        signedIn = true,
        connectLogin = "octo",
        deviceName = "Pixel 9",
        version = "0.1.0-staging",
    )

    private fun show(state: SettingsUiState = signedIn, dark: Boolean = true) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                SettingsScreen(state) { events += it }
            }
        }
    }

    @Test
    fun theCleartextSwitchStartsOffAndTogglesOn() {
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

    @Test
    fun everyItemIsListedInTheWebOrder() {
        show()
        listOf(
            "Preferences",
            "Appearance",
            "Theme",
            "Troupe",
            "Change theme",
            "Connections",
            "Allow plain LAN connections",
            "Account",
            "@octo",
            "Sign out",
            "This phone",
            "Pixel 9",
            "Version",
            "Troupe for Android 0.1.0-staging",
            "Logs and bug reports",
            "Connection log",
        ).forEach { composeRule.onNodeWithText(it).performScrollTo() }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/settings_dark.png")
    }

    @Test
    fun aPairedOnlyPhoneSaysItIsNotSignedIn() {
        show(signedIn.copy(signedIn = false, connectLogin = null), dark = false)
        composeRule.onNodeWithText(SettingsCopy.NOT_SIGNED_IN).performScrollTo()
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/settings_light.png")
    }

    @Test
    fun theThemePickerAppliesTroupeLight() {
        show()
        composeRule.onNodeWithText(SettingsCopy.CHANGE_THEME).performClick()
        composeRule.waitForIdle()
        composeRule.onNodeWithText(SettingsCopy.THEME_PICKER_TITLE).assertExists()
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/settings_theme_picker.png")

        composeRule.onNodeWithText("Troupe Light").performClick()

        assertEquals(listOf<SettingsEvent>(SettingsEvent.SetTheme(ThemeChoice.TroupeLight)), events)
    }

    @Test
    fun signOutAsksFirst() {
        show()
        composeRule.onNodeWithText(SettingsCopy.SIGN_OUT).performScrollTo().performClick()
        composeRule.waitForIdle()
        composeRule.onNodeWithText(SettingsCopy.SIGN_OUT_CONFIRM_TITLE).assertExists()
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/settings_sign_out_confirm.png")
        assertEquals(emptyList<SettingsEvent>(), events)

        composeRule.onAllNodesWithText(SettingsCopy.SIGN_OUT).onLast().performClick()

        assertEquals(listOf<SettingsEvent>(SettingsEvent.SignOut), events)
    }

    @Test
    fun copyAndBackAreEvents() {
        show(signedIn.copy(logCopied = true))
        composeRule.onNodeWithText(SettingsCopy.COPIED).assertExists()
        composeRule.onNodeWithContentDescription(SettingsCopy.COPY_CONNECTION_LOG).performScrollTo().performClick()
        composeRule.onNodeWithContentDescription(SettingsCopy.BACK).performScrollTo().performClick()

        assertEquals(listOf(SettingsEvent.CopyConnectionLog, SettingsEvent.Back), events)
    }
}
