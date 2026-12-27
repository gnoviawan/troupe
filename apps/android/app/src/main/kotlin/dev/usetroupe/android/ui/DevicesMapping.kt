package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.ComputerDevice
import dev.usetroupe.android.core.data.domain.DeviceAsk
import dev.usetroupe.android.core.data.domain.DeviceResult
import dev.usetroupe.android.core.model.DeviceAccess
import dev.usetroupe.android.feature.hosts.DeviceAskUi
import dev.usetroupe.android.feature.hosts.DeviceKind
import dev.usetroupe.android.feature.hosts.DeviceMay
import dev.usetroupe.android.feature.hosts.DeviceRowUi
import dev.usetroupe.android.feature.hosts.DevicesCopy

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

    private val PHONE = Regex("android|iphone|ios|ipad|pixel|galaxy|phone|tablet", RegexOption.IGNORE_CASE)
    private val BROWSER = Regex("chrome|firefox|safari|edge|opera|browser", RegexOption.IGNORE_CASE)

    private fun kind(device: ComputerDevice): DeviceKind = when {
        BROWSER.containsMatchIn(device.name) -> DeviceKind.Browser
        PHONE.containsMatchIn(device.platform) || PHONE.containsMatchIn(device.name) -> DeviceKind.Phone
        else -> DeviceKind.Computer
    }

    /** What to say about [result], or null when it did what was asked. */
    fun error(result: DeviceResult): String? = when (result) {
        DeviceResult.Done, DeviceResult.WrongCode -> null
        DeviceResult.Gone -> DevicesCopy.GONE
        DeviceResult.NotAllowed -> DevicesCopy.LOST_ACCESS
        DeviceResult.ViewOnlyPolicy -> DevicesCopy.COMPUTER_VIEW_ONLY
        is DeviceResult.Failed -> result.message ?: DevicesCopy.NOT_ANSWERED
    }
}
