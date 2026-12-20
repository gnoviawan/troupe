package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.PopoverAnchor
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.popoverAnchor
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Every screen and state of the hosts unit at 412x915 dp, dark (the PWA's default) plus a few light
 * captures. `01_` mirrors the PWA screenshot it is checked against; `a_` names follow the screens of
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

    // --- 01 boot loading -------------------------------------------------------
    @Test
    fun bootLoading() = capture("01_boot_loading_dark") { BootLoadingScreen() }

    // --- host picker -----------------------------------------------------------
    @Test
    fun hostPicker() = capture("host_picker_dark") { HostPickerScreen(HostsFakes.picker) {} }

    @Test
    fun hostPickerLight() = capture("host_picker_light", dark = false) { HostPickerScreen(HostsFakes.picker) {} }

    @Test
    fun hostPickerLoading() = capture("host_picker_loading_dark") { HostPickerScreen(HostsFakes.pickerLoading) {} }

    @Test
    fun hostPickerOfflinePanel() = capture("host_picker_offline_dark") { HostPickerScreen(HostsFakes.pickerOffline) {} }

    @Test
    fun hostPickerRename() = capture("host_picker_rename_dark") { HostPickerScreen(HostsFakes.pickerRename) {} }

    @Test
    fun hostPickerRemove() = capture("host_picker_remove_dark") { HostPickerScreen(HostsFakes.pickerRemove) {} }

    @Test
    fun hostPickerDiagnostics() = capture("host_picker_failure_reason_dark") { HostPickerScreen(HostsFakes.pickerDiagnostics) {} }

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
    fun aDeviceWait() = capture("a_device_wait_dark") { DevicePendingScreen(HostsFakes.pendingWaiting) {} }

    @Test
    fun aDeviceWaitOtherWay() = capture("a_device_wait_other_way_dark") { DevicePendingScreen(HostsFakes.pendingOtherWay) {} }

    @Test
    fun aDeviceWaitRejected() = capture("a_device_wait_rejected_dark") { DevicePendingScreen(HostsFakes.pendingRejected) {} }

    @Test
    fun aPaired() = capture("a_paired_dark") { PairedScreen(HostsFakes.pairedConnected) {} }

    @Test
    fun aPairedLight() = capture("a_paired_light", dark = false) { PairedScreen(HostsFakes.pairedConnected) {} }

    @Test
    fun aPairedConnecting() = capture("a_paired_connecting_dark") { PairedScreen(HostsFakes.pairedConnecting) {} }

    @Test
    fun aReconnectingStrip() = capture("a_reconnecting_strip_dark") {
        Column(Modifier.fillMaxSize().padding(horizontal = 12.dp, vertical = 8.dp)) {
            ReconnectStrip(HostsFakes.reconnectStrip, {})
        }
    }

    @Test
    fun aOffline() = capture("a_offline_dark") { OfflineHostScreen(HostsFakes.offlineScreen) {} }

    @Test
    fun aOfflineCantReach() = capture("a_offline_cant_reach_dark") { OfflineHostScreen(HostsFakes.offlineCantReach) {} }

    @Test
    fun aPolicyOff() = capture("a_policy_off_dark") { RemotePolicyOffScreen(HostsFakes.policyOff) {} }

    // --- Host picker popover (the drawer's) -----------------------------------
    @Composable
    private fun PopoverUnderRow(state: HostPickerUiState) {
        val anchor = remember { PopoverAnchor() }
        Box(Modifier.fillMaxSize()) {
            HostSwitcherButton(label = "Studio", onClick = {}, modifier = Modifier.padding(8.dp).popoverAnchor(anchor))
            HostPickerPopover(visible = true, anchor = anchor, state = state) {}
        }
    }

    @Test
    fun hostPickerPopover() = capture("host_picker_popover_dark") { PopoverUnderRow(HostsFakes.picker) }

    @Test
    fun hostPickerPopoverLight() = capture("host_picker_popover_light", dark = false) { PopoverUnderRow(HostsFakes.picker) }

    @Test
    fun hostPickerPopoverRename() = capture("host_picker_popover_rename_dark") { PopoverUnderRow(HostsFakes.pickerRename) }

    @Test
    fun hostPickerPopoverOffline() = capture("host_picker_popover_offline_dark") { PopoverUnderRow(HostsFakes.pickerOffline) }

    // --- Device changes banner -------------------------------------------------
    @Test
    fun changesAvailable() = capture("device_changes_available_dark") {
        Box(Modifier.fillMaxSize().padding(12.dp), contentAlignment = Alignment.BottomCenter) {
            DeviceChangesBanner(HostsFakes.changesAvailable, {})
        }
    }

    @Test
    fun changesRequested() = capture("device_changes_requested_dark") {
        Box(Modifier.fillMaxSize().padding(12.dp), contentAlignment = Alignment.BottomCenter) {
            DeviceChangesBanner(HostsFakes.changesRequested, {})
        }
    }

    @Test
    fun changesAsking() = capture("device_changes_asking_dark") {
        Box(Modifier.fillMaxSize().padding(12.dp), contentAlignment = Alignment.BottomCenter) {
            DeviceChangesBanner(HostsFakes.changesAsking, {})
        }
    }

    @Test
    fun changesRefused() = capture("device_changes_refused_dark") {
        Box(Modifier.fillMaxSize().padding(12.dp), contentAlignment = Alignment.BottomCenter) {
            DeviceChangesBanner(HostsFakes.changesRefused, {})
        }
    }

    // --- First run -------------------------------------------------------------
    @Test
    fun welcome() = capture("first_run_welcome_dark") { FirstRunScreen(HostsFakes.welcome) {} }

    @Test
    fun welcomeLight() = capture("first_run_welcome_light", dark = false) { FirstRunScreen(HostsFakes.welcome) {} }

    @Test
    fun agents() = capture("first_run_agents_dark") { FirstRunScreen(HostsFakes.agents) {} }

    @Test
    fun agentsLoading() = capture("first_run_agents_loading_dark") { FirstRunScreen(HostsFakes.agentsLoading) {} }

    @Test
    fun projectPicked() = capture("first_run_project_dark") { FirstRunScreen(HostsFakes.project) {} }

    @Test
    fun projectEmpty() = capture("first_run_project_empty_dark") { FirstRunScreen(HostsFakes.projectEmpty) {} }
}
