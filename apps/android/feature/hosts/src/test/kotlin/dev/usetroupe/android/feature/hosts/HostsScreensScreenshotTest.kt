package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.material3.Text
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.PopoverAnchor
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.popoverAnchor
import dev.usetroupe.android.core.design.TroupeIcons
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Every screen and state of the hosts unit at 412x915 dp, dark (the PWA's default) plus a few light
 * captures. Names ending in `14a_` / `14b_` / `01_` mirror the PWA screenshots they are checked
 * against; the rest have no PWA capture and are named after the screen and state.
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

    // --- 14a / 14b transport banners ------------------------------------------
    @Test
    fun serverUnreachable15s() = capture("14a_server_unreachable_15s_dark") {
        ChatBackdrop(HostsFakes.resumingBanner) { Transcript() }
    }

    @Test
    fun serverUnreachable30s() = capture("14b_server_unreachable_30s_dark") {
        ChatBackdrop(HostsFakes.reconnectingBanner) { Transcript() }
    }

    @Test
    fun hostOfflinePill() = capture("14c_host_offline_dark") {
        ChatBackdrop(HostsFakes.hostOfflineBanner) { Transcript() }
    }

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

    // --- Connect sign-in gate --------------------------------------------------
    @Test
    fun connectHosted() = capture("connect_sign_in_dark") { ConnectSignInScreen(HostsFakes.gateHosted) {} }

    @Test
    fun connectHostedLight() = capture("connect_sign_in_light", dark = false) { ConnectSignInScreen(HostsFakes.gateHosted) {} }

    @Test
    fun connectBusy() = capture("connect_sign_in_busy_dark") { ConnectSignInScreen(HostsFakes.gateBusy) {} }

    @Test
    fun connectWaiting() = capture("connect_sign_in_waiting_dark") { ConnectSignInScreen(HostsFakes.gateWaiting) {} }

    @Test
    fun connectWaitingError() = capture("connect_sign_in_waiting_error_dark") { ConnectSignInScreen(HostsFakes.gateWaitingError) {} }

    @Test
    fun connectDirect() = capture("connect_sign_in_direct_dark") { ConnectSignInScreen(HostsFakes.gateDirect) {} }

    @Test
    fun connectDirectTokenError() = capture("connect_sign_in_direct_error_dark") {
        ConnectSignInScreen(HostsFakes.gateDirectTokenError) {}
    }

    // --- Add host --------------------------------------------------------------
    @Test
    fun addHost() = capture("add_host_dark") { AddHostScreen(HostsFakes.addHost) {} }

    @Test
    fun addHostScanUnavailable() = capture("add_host_scan_unavailable_dark") {
        AddHostScreen(HostsFakes.addHostScanUnavailable) {}
    }

    @Test
    fun manualUrl() = capture("add_host_manual_url_dark") { ManualUrlScreen(HostsFakes.manualUrl) {} }

    @Test
    fun manualUrlError() = capture("add_host_manual_url_error_dark") { ManualUrlScreen(HostsFakes.manualUrlError) {} }

    @Test
    fun pairingCode() = capture("add_host_pairing_code_dark") { PairingCodeScreen(HostsFakes.pairingCode) {} }

    @Test
    fun pairingCodeError() = capture("add_host_pairing_code_error_dark") {
        PairingCodeScreen(HostsFakes.pairingCodeError) {}
    }

    // --- Scan QR ---------------------------------------------------------------
    @Test
    fun scanRationale() = capture("add_host_scan_rationale_dark") {
        ScanQrScreen(HostsFakes.scanRationale, {}, preview = { m, _, _ -> FakeCameraPreview(m) })
    }

    @Test
    fun scanDenied() = capture("add_host_scan_denied_dark") {
        ScanQrScreen(HostsFakes.scanDenied, {}, preview = { m, _, _ -> FakeCameraPreview(m) })
    }

    @Test
    fun scanLive() = capture("add_host_scan_live_dark") {
        ScanQrScreen(HostsFakes.scanLive, {}, preview = { m, _, _ -> FakeCameraPreview(m) })
    }

    @Test
    fun scanError() = capture("add_host_scan_error_dark") {
        ScanQrScreen(HostsFakes.scanError, {}, preview = { m, _, _ -> FakeCameraPreview(m) })
    }

    @Test
    fun scanCameraUnavailable() = capture("add_host_scan_unavailable_dark") {
        ScanQrScreen(HostsFakes.scanUnavailable, {}, preview = { m, _, _ -> FakeCameraPreview(m) })
    }

    // --- Device gates ----------------------------------------------------------
    @Test
    fun pendingWaiting() = capture("device_pending_waiting_dark") { DevicePendingScreen(HostsFakes.pendingWaiting) {} }

    @Test
    fun pendingWaitingLight() = capture("device_pending_waiting_light", dark = false) {
        DevicePendingScreen(HostsFakes.pendingWaiting) {}
    }

    @Test
    fun pendingCancelling() = capture("device_pending_cancelling_dark") {
        DevicePendingScreen(HostsFakes.pendingWaitingNoCode) {}
    }

    @Test
    fun pendingRejected() = capture("device_pending_rejected_dark") { DevicePendingScreen(HostsFakes.pendingRejected) {} }

    @Test
    fun policyOff() = capture("remote_policy_off_dark") { RemotePolicyOffScreen(HostsFakes.policyOff) {} }

    @Test
    fun policyOffChecking() = capture("remote_policy_off_checking_dark") {
        RemotePolicyOffScreen(HostsFakes.policyOffChecking) {}
    }

    // --- Offline host ----------------------------------------------------------
    @Test
    fun offlineHost() = capture("offline_host_dark") { OfflineHostScreen(HostsFakes.offlineScreen) {} }

    @Test
    fun offlineHostReader() = capture("offline_host_reader_dark") {
        OfflineHostScreen(HostsFakes.offlineScreen.copy(chats = HostsFakes.offlineChatsReader)) {}
    }

    @Test
    fun offlineHostNeedsPairing() = capture("offline_host_needs_pairing_dark") {
        OfflineHostScreen(HostsFakes.offlineScreen.copy(chats = HostsFakes.offlineChatsNeedsPairing)) {}
    }

    @Test
    fun offlineHostReconnecting() = capture("offline_host_reconnecting_dark") {
        OfflineHostScreen(HostsFakes.offlineScreen.copy(chats = HostsFakes.offlineChatsReconnecting)) {}
    }

    @Test
    fun offlineHostLoading() = capture("offline_host_loading_dark") {
        OfflineHostScreen(HostsFakes.offlineScreen.copy(chats = HostsFakes.offlineChatsLoading)) {}
    }

    @Test
    fun offlineHostEmpty() = capture("offline_host_empty_dark") {
        OfflineHostScreen(HostsFakes.offlineScreen.copy(chats = HostsFakes.offlineChatsEmpty)) {}
    }

    @Test
    fun offlineHostError() = capture("offline_host_error_dark") { OfflineHostScreen(HostsFakes.offlineScreenError) {} }

    @Test
    fun offlineHostPicker() {
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) { OfflineHostScreen(HostsFakes.offlineScreen, HostsFakes.picker) {} }
        }
        composeRule.onNodeWithContentDescription("Switch host:", substring = true).performClick()
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/offline_host_picker_dark.png")
    }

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

/**
 * A stand-in chat panel so the transport pill and the resuming row are checked in place. The real
 * header and transcript belong to the shell and transcript units; only their silhouette matters
 * here.
 */
@Composable
private fun ChatBackdrop(banner: ConnectionBannerUiState, transcript: @Composable () -> Unit) {
    val colors = TroupeTheme.colors
    Column(Modifier.fillMaxSize().background(colors.background)) {
        Row(
            Modifier.fillMaxWidth().height(56.dp).padding(horizontal = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            dev.usetroupe.android.core.design.TroupeIconButton(TroupeIcons.Menu, "Open menu", onClick = {}, iconSize = 20.dp)
            Column(Modifier.weight(1f)) {
                Text(
                    "[SUBAGENTS:60] Review t…",
                    style = TroupeTheme.typography.sheetRowTitle.copy(fontWeight = androidx.compose.ui.text.font.FontWeight.Medium),
                    color = colors.foreground,
                )
                Text("webapp-16bf · main", style = TroupeTheme.typography.caption, color = colors.mutedForeground)
            }
            dev.usetroupe.android.core.design.TroupeIconButton(TroupeIcons.ChatEdit, "New chat", onClick = {}, iconSize = 20.dp)
            dev.usetroupe.android.core.design.TroupeIconButton(TroupeIcons.MoreHorizontal, "More", onClick = {}, iconSize = 20.dp)
        }
        ConnectionBanner(banner) { transcript() }
    }
}

@Composable
private fun Transcript() {
    val colors = TroupeTheme.colors
    Column(Modifier.fillMaxWidth()) {
        Box(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 16.dp), contentAlignment = Alignment.CenterEnd) {
            Text(
                "[SUBAGENTS:60] Review the auth flow with two reviewers",
                style = TroupeTheme.typography.body,
                color = colors.foreground,
                textAlign = TextAlign.Start,
                modifier = Modifier
                    .background(colors.secondary, dev.usetroupe.android.core.design.TroupeRadii.XlShape)
                    .padding(horizontal = 16.dp, vertical = 12.dp),
            )
        }
        Text(
            "Both reviewers finished. The store has one stale selector; the host is clean.",
            style = TroupeTheme.typography.body,
            color = colors.foreground,
            modifier = Modifier.padding(horizontal = 16.dp),
        )
    }
}
