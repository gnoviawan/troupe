package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.TextLayoutResult
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Every screen and state of the hosts unit at 412x915 dp, dark (the PWA's default) plus a few light
 * captures. `a_` names follow the screens of
 * mockup flow A (`ux-mobile-android/mockup/parts/a-onboarding.html`); the rest are named after the
 * screen and state.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class HostsScreensScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun capture(name: String, dark: Boolean = true, content: @Composable () -> Unit) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) { content() }
            }
        }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/$name.png")
    }

    // --- Getting connected (mockup flow A) -------------------------------------
    @Test
    fun aWelcome() = capture("a_welcome_dark") { WelcomeScreen(HostsFakes.signIn) {} }

    @Test
    fun aWelcomeLight() = capture("a_welcome_light", dark = false) { WelcomeScreen(HostsFakes.signIn) {} }

    @Test
    fun aWelcomeWaiting() = capture("a_welcome_waiting_dark") { WelcomeScreen(HostsFakes.signInWaiting) {} }

    @Test
    fun aWelcomeError() = capture("a_welcome_error_dark") { WelcomeScreen(HostsFakes.signInError) {} }

    @Test
    fun aNoComputers() = capture("a_no_computers_dark") { NoComputersScreen(HostsFakes.noComputers) {} }

    @Test
    fun aNoComputersArchived() = capture("a_no_computers_archived_light", dark = false) { NoComputersScreen(HostsFakes.noComputersArchived) {} }

    @Test
    fun aAddComputer() = capture("a_add_computer_dark") {
        AddHostScreen(HostsFakes.addComputer, HostsFakes.pairingEntry, {}, {})
    }

    @Test
    fun aAddComputerServer() = capture("a_add_computer_server_dark") {
        AddHostScreen(HostsFakes.addComputerServer, HostsFakes.pairingEntry, {}, {})
    }

    @Test
    fun aAddComputerLink() = capture("a_add_computer_link_dark") {
        AddHostScreen(HostsFakes.addComputerLink, HostsFakes.pairingEntry, {}, {})
    }

    @Test
    fun aPairCode() = capture("a_pair_code_dark") { PairingCodeScreen(HostsFakes.pairingEntry) {} }

    @Test
    fun aPairCodeAddress() = capture("a_pair_code_address_dark") { PairingCodeScreen(HostsFakes.pairingEntryAddress) {} }

    @Test
    fun aScan() = capture("a_scan_dark") {
        ScanQrScreen(HostsFakes.scanLive, {}, preview = { m, _, _ -> FakeCameraPreview(m) })
    }

    @Test
    fun aScanDenied() = capture("a_scan_denied_dark") {
        ScanQrScreen(HostsFakes.scanDenied, {}, preview = { m, _, _ -> FakeCameraPreview(m) })
    }

    @Test
    fun aDeviceWaitLight() = capture("a_device_wait_light", dark = false) { DevicePendingScreen(HostsFakes.pendingWaiting) {} }

    @Test
    fun aDeviceWait() = capture("a_device_wait_dark") { DevicePendingScreen(HostsFakes.pendingWaiting) {} }

    @Test
    fun aDeviceWaitOtherWay() = capture("a_device_wait_other_way_dark") { DevicePendingScreen(HostsFakes.pendingOtherWay) {} }

    @Test
    fun aDeviceWaitRejected() = capture("a_device_wait_rejected_dark") { DevicePendingScreen(HostsFakes.pendingRejected) {} }

    @Test
    fun aPaired() = capture("a_paired_dark") { PairedScreen(HostsFakes.pairedConnected) {} }

    @Test
    fun aPairedLongName() = capture("a_paired_long_name_dark") { PairedScreen(PairedUiState.Connected("workstation-in-the-back-room", viewOnly = true)) {} }

    @Test
    fun aPairedLight() = capture("a_paired_light", dark = false) { PairedScreen(HostsFakes.pairedConnected) {} }

    @Test
    fun aPairedConnecting() = capture("a_paired_connecting_dark") { PairedScreen(HostsFakes.pairedConnecting) {} }

    @Test
    fun aOffline() = capture("a_offline_dark") { OfflineHostScreen(HostsFakes.offlineScreen) {} }

    @Test
    fun aOfflineCantReach() {
        capture("a_offline_cant_reach_dark") { OfflineHostScreen(HostsFakes.offlineCantReach) {} }
        saysOverTheSavedChats("Can't reach Studio", "Try again")
    }

    @Test
    fun aOfflineNeedsPairing() {
        capture("a_offline_needs_pairing_light", dark = false) { OfflineHostScreen(HostsFakes.offlineNeedsPairing) {} }
        saysOverTheSavedChats("Studio needs pairing again", "Pair again")
    }

    private fun saysOverTheSavedChats(why: String, button: String) {
        composeRule.onNodeWithText(why).assertIsDisplayed()
        composeRule.onNodeWithText(button).assertIsDisplayed()
        composeRule.onNodeWithText("Fix the pairing banner").assertIsDisplayed()
    }

    @Test
    fun aOfflineSavedChat() = capture("a_offline_saved_chat_dark") { OfflineHostScreen(HostsFakes.offlineReading) {} }

    @Test
    @Config(qualifiers = "w360dp-h740dp-xxhdpi", fontScale = 2f)
    fun aOfflineLargeText() = capture("a_offline_text200_360_dark") { OfflineHostScreen(HostsFakes.offlineCantReach) {} }

    @Test
    @Config(qualifiers = "w360dp-h740dp-xxhdpi", fontScale = 2f)
    fun aAddComputerLargeText() {
        capture("a_add_computer_link_text200_360_dark") { AddHostScreen(HostsFakes.addComputerLink, HostsFakes.pairingEntryError, {}, {}) }
        listOf("It has a screen", "It's a server", "I have a link").forEach { assertFalse("$it is cut", drawn(it).hasVisualOverflow) }
    }

    private fun drawn(text: String): TextLayoutResult {
        val drawn = mutableListOf<TextLayoutResult>()
        composeRule.onNodeWithText(text, useUnmergedTree = true).performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(drawn) }
        return drawn.single()
    }

    @Test
    @Config(qualifiers = "w360dp-h740dp-xxhdpi", fontScale = 2f)
    fun aWelcomeLargeText() {
        capture("a_welcome_text200_360_dark") { WelcomeScreen(HostsFakes.signIn) {} }
        assertEquals("the title keeps its room", 1, drawn("Troupe").lineCount)
        for (button in listOf("Continue with GitHub", "Pair with a code instead")) composeRule.onNodeWithText(button).assertIsDisplayed()
    }

    @Test
    @Config(qualifiers = "w360dp-h740dp-xxhdpi", fontScale = 2f)
    fun aWelcomeWaitingLargeText() {
        capture("a_welcome_waiting_text200_360_dark") { WelcomeScreen(HostsFakes.signInWaiting) {} }
        for (button in listOf("Reopen", "Cancel")) assertEquals("$button is on one line", 1, drawn(button).lineCount)
    }

    @Test
    @Config(qualifiers = "w360dp-h740dp-xxhdpi", fontScale = 2f)
    fun aDeviceWaitLargeText() = capture("a_device_wait_text200_360_dark") { DevicePendingScreen(HostsFakes.pendingWaiting) {} }

    @Test
    fun aAddComputerLight() = capture("a_add_computer_light", dark = false) {
        AddHostScreen(HostsFakes.addComputer, HostsFakes.pairingEntry, {}, {})
    }

    @Test
    fun aPolicyOff() = capture("a_policy_off_dark") { RemotePolicyOffScreen(HostsFakes.policyOff) {} }
}
