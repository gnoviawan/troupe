package dev.usetroupe.android.session

import dev.usetroupe.android.core.data.session.ChangesRefusalKind
import dev.usetroupe.android.core.data.session.ChangesRequestResult
import dev.usetroupe.android.core.model.DeviceAccess
import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.core.net.ws.AuthenticatedSession
import dev.usetroupe.android.feature.hosts.ChangesRefusal
import dev.usetroupe.android.feature.hosts.ChangesRequestStatus
import dev.usetroupe.android.feature.hosts.DeviceChangesBannerUi

/** Where THIS device's request to make changes on one host stands. */
sealed interface ChangesStatus {
    /** Not a view-only Troupe Connect device, or nothing to show. */
    data object None : ChangesStatus

    /** View only with no open request: offer "Ask to make changes". */
    data object Available : ChangesStatus

    /** `devices.request_changes` is on its way. */
    data object Asking : ChangesStatus

    /** View only for now; [code] is the code the owner checks on the computer. */
    data class Requested(val code: String) : ChangesStatus {
        override fun toString(): String = "Requested(code=<redacted>)"
    }

    /** The host said no for now. */
    data class Refused(val kind: ChangesRefusalKind) : ChangesStatus

    /** The owner approved: show the one-time snackbar, then acknowledge. */
    data object Approved : ChangesStatus
}

/**
 * THIS device's request to make changes on one host, as a value: every transition returns the
 * next one, and a transition that does not apply returns the value unchanged. Mirrors the PWA's
 * `src/renderer/lib/device-changes-request.ts` and Rune's `model::device_changes::ThisDeviceChanges`.
 *
 * [deviceId] is the device the status belongs to: a code is kept only for it, so a re-paired
 * device starts over. [refreshing] is true while the shown code is checked again with the host.
 */
data class DeviceChanges(
    val status: ChangesStatus = ChangesStatus.None,
    val hostName: String? = null,
    val deviceId: DeviceId? = null,
    val refreshing: Boolean = false,
) {
    /** "Ask to make changes" is offered: nothing open, or a refusal that may lift. */
    val canAsk: Boolean
        get() = status == ChangesStatus.Available || (status is ChangesStatus.Refused && status.kind.canAskAgain)

    /** A `devices.request_changes` answer is awaited: asking, or re-checking the shown code. */
    val awaitsAnswer: Boolean
        get() = status == ChangesStatus.Asking || (refreshing && status is ChangesStatus.Requested)

    /**
     * Update from a signed `authenticate` reply (`payloads.rs` `DeviceAuthenticateReply`). The
     * owner's answer arrives this way: approving or declining closes the device's sockets with
     * `1012` and the next sign-in states the new access (`src-tauri/src/web/auth/devices.rs`
     * `cancel_device_sockets_except`). An open request whose reply carries no code (a later
     * sign-in) keeps the code this device holds and checks it again, or asks for one.
     */
    fun noteAuthenticated(session: AuthenticatedSession): DeviceChanges {
        val sameDevice = deviceId == session.device.id
        val base = DeviceChanges(
            hostName = session.host.displayName.ifBlank { null } ?: hostName,
            deviceId = session.device.id,
        )
        val changes = session.changes
        val code = changes.code
        return when (session.device.access) {
            // Only the device the request was open on was approved; a host where this device
            // already had full control is not news.
            DeviceAccess.FullControl -> {
                val wasOpen = status is ChangesStatus.Requested || status == ChangesStatus.Asking
                if ((sameDevice && wasOpen) || status == ChangesStatus.Approved) base.copy(status = ChangesStatus.Approved) else base
            }
            DeviceAccess.ViewOnly -> when {
                changes.requested && code != null -> base.copy(status = ChangesStatus.Requested(code))
                changes.requested && sameDevice && status is ChangesStatus.Requested ->
                    base.copy(status = status, refreshing = true)
                changes.requested -> base.copy(status = ChangesStatus.Asking)
                // Only a Troupe Connect device can ask; a paired view-only device has nothing to show.
                !changes.canRequest -> base
                // A refusal that may lift by itself stays until this device asks again.
                sameDevice && status is ChangesStatus.Refused && status.kind.canAskAgain -> base.copy(status = status)
                else -> base.copy(status = ChangesStatus.Available)
            }
            else -> base
        }
    }

    /** "Ask to make changes": [ChangesStatus.Asking] when this device may ask now. */
    fun beginAsk(): DeviceChanges = if (canAsk) copy(status = ChangesStatus.Asking, refreshing = false) else this

    /** The answer to `devices.request_changes`. A failed re-check keeps the shown code. */
    fun applyResult(result: ChangesRequestResult): DeviceChanges = when {
        !awaitsAnswer -> this
        result is ChangesRequestResult.Requested -> copy(status = ChangesStatus.Requested(result.code), refreshing = false)
        status == ChangesStatus.Asking && result is ChangesRequestResult.Refused ->
            copy(status = ChangesStatus.Refused(result.kind), refreshing = false)
        else -> copy(refreshing = false)
    }

    /** The approval snackbar was shown. */
    fun acknowledgeApproved(): DeviceChanges = if (status == ChangesStatus.Approved) copy(status = ChangesStatus.None) else this

    fun toUi(): DeviceChangesBannerUi = DeviceChangesBannerUi(
        status = when (status) {
            ChangesStatus.None -> ChangesRequestStatus.None
            ChangesStatus.Available -> ChangesRequestStatus.Available
            ChangesStatus.Asking -> ChangesRequestStatus.Asking
            is ChangesStatus.Requested -> ChangesRequestStatus.Requested
            is ChangesStatus.Refused -> ChangesRequestStatus.Refused
            ChangesStatus.Approved -> ChangesRequestStatus.Approved
        },
        code = (status as? ChangesStatus.Requested)?.code,
        hostName = hostName,
        refusal = (status as? ChangesStatus.Refused)?.kind?.let(::refusalUi),
    )

    private companion object {
        fun refusalUi(kind: ChangesRefusalKind): ChangesRefusal = when (kind) {
            ChangesRefusalKind.Denied -> ChangesRefusal.Denied
            ChangesRefusalKind.TooSoon -> ChangesRefusal.TooSoon
            ChangesRefusalKind.HostViewOnly -> ChangesRefusal.HostViewOnly
            ChangesRefusalKind.AdminViewOnly -> ChangesRefusal.AdminViewOnly
            ChangesRefusalKind.Busy -> ChangesRefusal.Busy
            ChangesRefusalKind.Failed -> ChangesRefusal.Failed
        }
    }
}
