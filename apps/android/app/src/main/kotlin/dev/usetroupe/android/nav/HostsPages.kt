package dev.usetroupe.android.nav

import android.Manifest
import android.content.pm.PackageManager
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.feature.hosts.AddHostScreen
import dev.usetroupe.android.feature.hosts.BootLoadingScreen
import dev.usetroupe.android.feature.hosts.ComputersScreen
import dev.usetroupe.android.feature.hosts.NoComputersScreen
import dev.usetroupe.android.feature.hosts.PairedScreen
import dev.usetroupe.android.feature.hosts.PairingCodeScreen
import dev.usetroupe.android.feature.hosts.ScanQrEvent
import dev.usetroupe.android.feature.hosts.ScanQrScreen
import dev.usetroupe.android.feature.hosts.WelcomeScreen
import dev.usetroupe.android.feature.hosts.openAppSettings
import dev.usetroupe.android.feature.hosts.rememberCameraPermissionPrompt
import dev.usetroupe.android.feature.projects.shell.ShellEvent
import dev.usetroupe.android.feature.settings.AllowPlainLanRow
import dev.usetroupe.android.feature.settings.SettingsCopy
import dev.usetroupe.android.feature.settings.SettingsEvent
import dev.usetroupe.android.ui.HostsNav
import dev.usetroupe.android.ui.HostsViewModel
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/** Getting to a computer: the screens before the shell opens, adding a computer, and the list of them. */
sealed interface HostsRoute : Route {
    /** Saved hosts not read yet. */
    data object Loading : HostsRoute

    /** No saved host and not signed in. */
    data object SignIn : HostsRoute

    /** Signed in, nothing saved yet: Your computers, empty. */
    data object NoHosts : HostsRoute

    data object AddHost : HostsRoute

    data object ScanQr : HostsRoute

    data object PairingCode : HostsRoute

    /** The connected screen for the shown host, where every way to connect ends. */
    data object Paired : HostsRoute

    /** Settings › Computers (mockup `b-computers`). */
    data object Computers : HostsRoute
}

internal val hostsScreens = listOf(
    screen("loading", HostsRoute.Loading),
    screen("sign-in", HostsRoute.SignIn),
    screen("no-hosts", HostsRoute.NoHosts),
    screen("add-host", HostsRoute.AddHost),
    screen("scan-qr", HostsRoute.ScanQr),
    screen("pairing-code", HostsRoute.PairingCode),
    screen("paired", HostsRoute.Paired),
    screen("computers", HostsRoute.Computers),
)

@Composable
internal fun HostsPage(app: NavScope, route: HostsRoute) {
    val hosts = app.vms.hosts
    when (route) {
        HostsRoute.Loading -> BootLoadingScreen()
        HostsRoute.SignIn -> {
            val state by hosts.signInState.collectAsStateWithLifecycle()
            WelcomeScreen(state, hosts::onSignIn)
        }
        HostsRoute.NoHosts -> {
            val state by hosts.noComputers.collectAsStateWithLifecycle()
            NoComputersScreen(state, hosts::onNoComputers)
        }
        HostsRoute.AddHost -> {
            val state by hosts.addHost.collectAsStateWithLifecycle()
            val entry by hosts.code.collectAsStateWithLifecycle()
            AddHostScreen(state, entry, hosts::onAddHost, hosts::onPairingCode)
        }
        HostsRoute.Paired -> {
            val state by hosts.paired.collectAsStateWithLifecycle()
            // The link needs the user (pairing, policy, refusal): the shell's cover says what to do.
            when (val s = state) {
                null -> LaunchedEffect(Unit) { app.nav.toRoot() }
                else -> PairedScreen(s, hosts::onPaired)
            }
        }
        HostsRoute.PairingCode -> {
            val state by hosts.code.collectAsStateWithLifecycle()
            PairingCodeScreen(state, hosts::onPairingCode)
        }
        HostsRoute.ScanQr -> ScanPane(hosts, app.scanPreview)
        HostsRoute.Computers -> {
            val state by hosts.picker.collectAsStateWithLifecycle()
            val settings by app.vms.settings.state.collectAsStateWithLifecycle()
            ComputersScreen(
                state,
                onBack = app.nav::pop,
                thisPhone = {
                    SectionLabel(SettingsCopy.THIS_PHONE, top = 20.dp)
                    AllowPlainLanRow(settings.allowCleartextDirect, { app.vms.settings.onEvent(SettingsEvent.AllowCleartextDirect(it)) })
                },
            ) { hosts.onPicker(it) }
        }
    }
}

internal fun CoroutineScope.collectHosts(app: NavScope) {
    val hosts = app.vms.hosts
    launch {
        hosts.nav.collect { nav ->
            when (nav) {
                HostsNav.AddHost -> app.nav.push(HostsRoute.AddHost)
                HostsNav.ScanQr -> app.nav.push(HostsRoute.ScanQr)
                HostsNav.PairingCode -> app.nav.push(HostsRoute.PairingCode)
                HostsNav.Settings -> app.nav.push(SettingsRoute.Settings)
                HostsNav.Back -> app.nav.pop()
                HostsNav.BackToShell -> app.nav.startOver()
                HostsNav.Paired -> app.nav.showPaired()
                HostsNav.AddAnother -> app.nav.edit(BackStack::addAnother)
                HostsNav.SwitchComputer -> app.vms.shell.onEvent(ShellEvent.OpenScope(app.nav.tabs.current))
            }
        }
    }
    launch { hosts.clipboard.collect { app.copy(it) } }
    launch { hosts.share.collect { app.share(it) } }
}

@Composable
private fun ScanPane(hosts: HostsViewModel, preview: (@Composable (Modifier, Boolean, (String) -> Unit) -> Unit)?) {
    val context = LocalContext.current
    val state by hosts.scan.collectAsStateWithLifecycle()
    val prompt = rememberCameraPermissionPrompt { granted ->
        hosts.onScan(if (granted) ScanQrEvent.PermissionGranted else ScanQrEvent.PermissionDenied)
    }
    LaunchedEffect(Unit) {
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
            hosts.onScan(ScanQrEvent.PermissionGranted)
        }
    }
    val onEvent: (ScanQrEvent) -> Unit = { event ->
        hosts.onScan(event)
        when (event) {
            ScanQrEvent.RequestPermission -> prompt()
            ScanQrEvent.OpenSettings -> openAppSettings(context)
            else -> Unit
        }
    }
    if (preview != null) ScanQrScreen(state, onEvent, preview = preview) else ScanQrScreen(state, onEvent)
}
