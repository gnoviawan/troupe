package dev.usetroupe.android.core.model

import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.ListSerializer
import kotlin.jvm.JvmInline

// Who may open a computer (`crates/troupe-protocol/src/ws/payloads.rs`, `src-tauri/src/web/ws/devices.rs`,
// `src-tauri/src/web/ws/pairing.rs`). The host sends all of it only to an approved full-control device.

private const val REDACTED = "<redacted>"

/** How a device came to the computer (`payloads.rs` `DeviceOrigin`). Absent on the wire means [Paired]. */
@JvmInline
@Serializable
value class DeviceOrigin(val value: String) {
    override fun toString(): String = value

    companion object {
        val Paired = DeviceOrigin("paired")
        val LegacyEnrolled = DeviceOrigin("legacy-enrolled")
        val Connect = DeviceOrigin("connect")

        /** An old access link. Its access cannot change; it can only be removed. */
        val Compat = DeviceOrigin("compat")
    }
}

/**
 * One device of the computer (`payloads.rs` `DevicePublic`). [name] and [platform] are what the device
 * says about itself, so never show them as proof of who it is.
 */
@Serializable
data class DevicePublic(
    val id: DeviceId,
    val name: String,
    val platform: String,
    val firstSeen: Long,
    val lastSeen: Long,
    val access: DeviceAccess,
    val approval: DeviceApproval,
    val revoked: Boolean,
    val origin: DeviceOrigin = DeviceOrigin.Paired,
    val compat: Boolean = false,
    val requiresTokenRotation: Boolean = false,
    val canApprove: Boolean? = null,
    val changesRequested: Boolean = false,
)

/** `devices.approve`. The host compares [approvalCode], six digits, with the one it gave the device. */
@Serializable
data class DevicesApprovePayload(val deviceId: DeviceId, val approvalCode: String, val access: DeviceAccess) {
    override fun toString(): String = "DevicesApprovePayload(deviceId=$deviceId, approvalCode=$REDACTED, access=$access)"
}

@Serializable
data class DevicesSetAccessPayload(val deviceId: DeviceId, val access: DeviceAccess)

/** The payload of `devices.reject` and `devices.revoke`, and what this app reads of their replies. */
@Serializable
data class DeviceIdPayload(val deviceId: DeviceId)

@Serializable
data class PairingCreatePayload(val access: DeviceAccess)

/** `pairing.create` reply. [url] lets one device in for two minutes, so it is never logged. */
@Serializable
data class PairingCreateReply(val url: String, val expiresAt: Long) {
    override fun toString(): String = "PairingCreateReply(url=$REDACTED, expiresAt=$expiresAt)"
}

/**
 * `device.paired`: a device waits for a yes, or asks to make changes. The only place the host sends the
 * code; `devices.list` does not have it.
 */
@Serializable
data class DevicePairedEvent(val device: DevicePublic, val approvalCode: String? = null, val legacy: Boolean = false) {
    override fun toString(): String =
        "DevicePairedEvent(device=${device.id}, approvalCode=${approvalCode?.let { REDACTED }}, legacy=$legacy)"
}

/** The requests about devices. None is ledgered (`command_ledger/class.rs`), so none has a command id. */
object DeviceMethods {
    val List = WsMethod(WsRequestType("devices.list"), Empty.serializer(), ListSerializer(DevicePublic.serializer()))

    val Approve = WsMethod(WsRequestType("devices.approve"), DevicesApprovePayload.serializer(), DevicePublic.serializer())

    /** Turns a waiting device away. One that asked to make changes stays at View only. */
    val Reject = WsMethod(WsRequestType("devices.reject"), DeviceIdPayload.serializer(), DeviceIdPayload.serializer())

    val SetAccess = WsMethod(WsRequestType("devices.set_access"), DevicesSetAccessPayload.serializer(), DevicePublic.serializer())

    val Revoke = WsMethod(WsRequestType("devices.revoke"), DeviceIdPayload.serializer(), DeviceIdPayload.serializer())

    val CreatePairing = WsMethod(WsRequestType("pairing.create"), PairingCreatePayload.serializer(), PairingCreateReply.serializer())
}

/** The host-wide events about devices (`names.rs`). They carry no session. */
object DeviceEvents {
    val Paired = WsEventType("device.paired")
    val Approved = WsEventType("device.approved")
    val Revoked = WsEventType("device.revoked")
    val Enrolled = WsEventType("device.enrolled")

    val all = setOf(Paired, Approved, Revoked, Enrolled)

    fun paired(event: WsEvent): DevicePairedEvent? =
        if (event.type != Paired) null else runCatching { TroupeJson.decodeFromJsonElement(DevicePairedEvent.serializer(), event.payload) }.getOrNull()
}
