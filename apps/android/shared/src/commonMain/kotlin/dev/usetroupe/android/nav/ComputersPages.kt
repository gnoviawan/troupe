package dev.usetroupe.android.nav

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.feature.hosts.AddDeviceEvent
import dev.usetroupe.android.feature.hosts.AddDeviceScreen
import dev.usetroupe.android.feature.hosts.ComputerScreen
import dev.usetroupe.android.feature.hosts.ComputersScreen
import dev.usetroupe.android.feature.hosts.DevicesScreen
import dev.usetroupe.android.feature.hosts.HostPickerEvent
import dev.usetroupe.android.feature.settings.AllowPlainLanRow
import dev.usetroupe.android.feature.settings.SettingsCopy
import dev.usetroupe.android.feature.settings.SettingsEvent
import dev.usetroupe.android.ui.DevicesNav

// The saved computers, and the devices that may open the shown one.

@Composable
internal fun ComputersPage(app: NavScope) {
    val state by app.vms.hosts.picker.collectAsStateWithLifecycle()
    val settings by app.vms.settings.state.collectAsStateWithLifecycle()
    ComputersScreen(
        state = state,
        onBack = app.nav::pop,
        onAdd = { app.nav.push(HostsRoute.AddHost) },
        thisPhone = {
            SectionLabel(SettingsCopy.THIS_PHONE, top = 20.dp)
            AllowPlainLanRow(settings.allowCleartextDirect, { app.vms.settings.onEvent(SettingsEvent.AllowCleartextDirect(it)) })
        },
        onOpen = { app.nav.push(HostsRoute.Computer(it)) },
    )
}

@Composable
internal fun ComputerPage(app: NavScope, hostId: String) {
    val hosts = app.vms.hosts
    val state by hosts.picker.collectAsStateWithLifecycle()
    val here = (state.hosts + state.archived).any { it.id == hostId }
    var seen by remember { mutableStateOf(false) }
    LaunchedEffect(here) {
        if (here) seen = true else if (seen) app.nav.pop()
    }
    // "Copied" belongs to the page it was tapped on.
    LaunchedEffect(hostId) { hosts.onPicker(HostPickerEvent.Close) }
    ComputerScreen(hostId, state, onBack = app.nav::pop, onCopyLog = { hosts.copyLog(hostId) }) { hosts.onPicker(it) }
}

@Composable
internal fun DevicesPage(app: NavScope) {
    val devices = viewModel { app.vms.hosts.devicesModel() }
    val state by devices.state.collectAsStateWithLifecycle()
    LaunchedEffect(devices) { devices.refresh() }
    DisposableEffect(devices) { onDispose { devices.left() } }
    LaunchedEffect(devices) {
        devices.nav.collect {
            when (it) {
                DevicesNav.Back -> app.nav.pop()
                DevicesNav.Add -> app.nav.push(HostsRoute.AddDevice)
                DevicesNav.Left -> app.nav.toRoot()
            }
        }
    }
    DevicesScreen(state, devices::onEvent)
}

@Composable
internal fun AddDevicePage(app: NavScope) {
    val add = viewModel { app.vms.hosts.addDeviceModel() }
    val devices = viewModel { app.vms.hosts.devicesModel() }
    val state by add.state.collectAsStateWithLifecycle()
    OnShown { again -> add.open(again) }
    LaunchedEffect(add) {
        add.arrived.collect { device ->
            if (!device.waits) devices.cameIn(device.name)
            app.nav.pop()
        }
    }
    AddDeviceScreen(state) { event ->
        when (event) {
            AddDeviceEvent.Back -> app.nav.pop()
            AddDeviceEvent.NewCode -> add.newCode()
            AddDeviceEvent.Copy -> add.link?.let { app.copy(it, secret = true) }
            AddDeviceEvent.Share -> add.link?.let(app::share)
        }
    }
}
