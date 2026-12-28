package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.ComputerDevice
import dev.usetroupe.android.core.data.domain.DeviceAsk
import dev.usetroupe.android.core.data.domain.DeviceResult
import dev.usetroupe.android.core.data.domain.DevicesState
import dev.usetroupe.android.core.model.DeviceAccess
import dev.usetroupe.android.feature.hosts.DeviceAskUi
import dev.usetroupe.android.feature.hosts.DeviceKind
import dev.usetroupe.android.feature.hosts.DeviceMay
import dev.usetroupe.android.feature.hosts.DeviceRowUi
import dev.usetroupe.android.feature.hosts.DevicesCopy
import dev.usetroupe.android.feature.settings.SettingsRow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map

/** Devices as the Devices page draws them. The names come from the devices themselves. */
internal object DevicesMapping {
    fun may(access: DeviceAccess): DeviceMay = if (access == DeviceAccess.FullControl) DeviceMay.MakeChanges else DeviceMay.ViewOnly

    fun access(may: DeviceMay): DeviceAccess = if (may == DeviceMay.MakeChanges) DeviceAccess.FullControl else DeviceAccess.ViewOnly

    /** A device that calls itself "This phone" must not read as the phone in the hand. */
    fun name(device: ComputerDevice): String = when {
        device.name.isEmpty() -> DevicesCopy.UNNAMED
        device.name.equals(DevicesCopy.THIS_PHONE, ignoreCase = true) -> "\"${device.name}\""
        else -> device.name
    }

    fun ask(device: ComputerDevice, now: Long): DeviceAskUi = DeviceAskUi(
        id = device.id.value,
        name = name(device),
        askedLabel = ShellMapping.lastSeenShort(device.lastSeen, now),
        wantsChanges = device.ask == DeviceAsk.MakeChanges,
        code = device.code,
    )

    fun row(device: ComputerDevice, thisPhone: Boolean, now: Long): DeviceRowUi = DeviceRowUi(
        id = device.id.value,
        name = name(device),
        kind = kind(device),
        may = may(device.access),
        seenLabel = if (thisPhone) ShellMapping.lastSeenShort(now, now) else ShellMapping.lastSeenShort(device.lastSeen, now),
        thisPhone = thisPhone,
        oldLink = device.oldLink,
    )

    /** The row on Settings. A phone that may not manage devices has no row, so nothing there leads to a refusal. */
    val settingsRow: ComputerRowSource = { ws ->
        (ws.devices?.state ?: flowOf(DevicesState.Unsupported)).map(::rowFor).distinctUntilChanged()
    }

    private fun rowFor(state: DevicesState): SettingsRow? = when (state) {
        DevicesState.Unknown -> SettingsRow()
        DevicesState.NotAllowed, DevicesState.Unsupported -> null
        is DevicesState.Ready -> {
            val waiting = state.devices.count { it.ask != null }
            if (waiting > 0) SettingsRow(DevicesCopy.waiting(waiting), needsYou = true) else SettingsRow(state.devices.size.toString())
        }
    }

    private val PHONE = Regex("android|iphone|ios|ipad|pixel|galaxy|phone|tablet", RegexOption.IGNORE_CASE)
    private val BROWSER = Regex("chrome|firefox|safari|edge|opera|browser", RegexOption.IGNORE_CASE)

    private fun kind(device: ComputerDevice): DeviceKind = when {
        BROWSER.containsMatchIn(device.name) -> DeviceKind.Browser
        PHONE.containsMatchIn(device.platform) || PHONE.containsMatchIn(device.name) -> DeviceKind.Phone
        else -> DeviceKind.Computer
    }

    /** What to say about [result] of [computer], or null when it did what was asked. */
    fun error(result: DeviceResult, computer: String): String? = when (result) {
        DeviceResult.Done, DeviceResult.WrongCode -> null
        DeviceResult.Gone -> DevicesCopy.GONE
        DeviceResult.NotAllowed -> DevicesCopy.LOST_ACCESS
        DeviceResult.ViewOnlyPolicy -> DevicesCopy.COMPUTER_VIEW_ONLY
        DeviceResult.TooOld -> DevicesCopy.updateToChange(computer)
        is DeviceResult.Failed -> result.message ?: DevicesCopy.NOT_ANSWERED
    }
}
